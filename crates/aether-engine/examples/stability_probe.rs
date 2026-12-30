//! Headless stability probe — attacks the real engine with the exact
//! scenarios behind "random freeze / crash on open" reports:
//!   1. corrupted / unsupported files must fail gracefully (no panic),
//!   2. rapid open-replace cycles must never deadlock or leak events,
//!   3. external audio/subtitle add + track switching on live playback,
//!   4. stop → idle → home transitions,
//!   5. shutdown while playing.
//! Exit code 0 = PASS.

use aether_core::events::EngineEvent;
use aether_engine::{EngineOptions, MpvEngine};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn drain(rx: &mpsc::Receiver<EngineEvent>, ms: u64) -> Vec<EngineEvent> {
    let deadline = Instant::now() + Duration::from_millis(ms);
    let mut out = Vec::new();
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(ev) => out.push(ev),
            Err(_) => {}
        }
    }
    out
}

fn wait_for<F: Fn(&EngineEvent) -> bool>(
    rx: &mpsc::Receiver<EngineEvent>,
    timeout_s: f64,
    pred: F,
) -> Option<EngineEvent> {
    let deadline = Instant::now() + Duration::from_secs_f64(timeout_s);
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(30)) {
            Ok(ev) if pred(&ev) => return Some(ev),
            Ok(_) => {}
            Err(_) => {}
        }
    }
    None
}

fn main() {
    let video = std::env::args().nth(1).expect("usage: stability_probe <good-video> <corrupt-file> <ext-audio> <ext-sub>");
    let corrupt = std::env::args().nth(2).expect("corrupt file path");
    let ext_audio = std::env::args().nth(3).expect("external audio path");
    let ext_sub = std::env::args().nth(4).expect("external subtitle path");

    let (tx, rx) = mpsc::channel();
    let engine = MpvEngine::new(
        EngineOptions {
            hwdec: "no".into(),
            demuxer_cache_mb: 32,
            default_volume: 70.0,
            extra_mpv_options: vec!["vo=null".into(), "ao=null".into()],
            ..Default::default()
        },
        tx,
    )
    .expect("engine init");
    println!("engine created OK");

    // --- 1. corrupted file: must produce an error event, never panic -----
    engine.open_file(&corrupt).expect("loadfile (corrupt) accepted");
    let got_error = wait_for(&rx, 8.0, |ev| {
        matches!(ev, EngineEvent::EndFile { error: Some(_), .. })
            || matches!(ev, EngineEvent::Error(_))
    });
    assert!(got_error.is_some(), "corrupt file produced no error event");
    println!("PASS corrupt file -> graceful error event");

    // --- 2. rapid open/replace cycle: 20 switches in 2 s ------------------
    let t0 = Instant::now();
    for i in 0..20 {
        engine.set_demuxer_rawvideo();
        engine.open_file(&video).expect("loadfile in rapid cycle");
        std::thread::sleep(Duration::from_millis(60));
        drain(&rx, 20);
    }
    assert!(t0.elapsed() < Duration::from_secs(10), "rapid cycle stalled");
    // engine must still answer property queries (no deadlock)
    let vol = engine.get_volume();
    assert!(vol > 0.0, "engine unresponsive after rapid cycle");
    println!("PASS rapid open/replace cycle (20 loads in {:.2}s)", t0.elapsed().as_secs_f64());

    // --- 3. load the good file and wait for FileLoaded --------------------
    engine.set_demuxer_rawvideo();
    engine.open_file(&video).expect("loadfile good");
    wait_for(&rx, 8.0, |ev| matches!(ev, EngineEvent::FileLoaded { .. }))
        .expect("good file loaded");
    engine.play();
    println!("PASS good file loaded + playing");

    // --- 4. external audio + subtitle on live playback --------------------
    engine
        .add_audio_file(&ext_audio, "Ext audio", "eng")
        .expect("add external audio");
    engine
        .add_subtitle_file(&ext_sub, "select", "Ext subs", "eng")
        .expect("add external subtitle");
    std::thread::sleep(Duration::from_millis(400));
    let tracks = engine.get_tracks();
    assert!(tracks.iter().any(|t| t.is_external && t.kind == aether_core::types::TrackKind::Audio),
        "external audio track missing");
    assert!(tracks.iter().any(|t| t.is_external && t.kind == aether_core::types::TrackKind::Sub),
        "external subtitle track missing");
    println!("PASS external audio + subtitle added on live playback");

    // --- 5. track switching rounds ----------------------------------------
    for _ in 0..5 {
        let tracks = engine.get_tracks();
        let subs: Vec<_> = tracks.iter().filter(|t| t.kind == aether_core::types::TrackKind::Sub).collect();
        if let Some(t) = subs.first() {
            let _ = engine.select_subtitle(Some(t.id));
        }
        std::thread::sleep(Duration::from_millis(60));
        drain(&rx, 20);
    }
    assert!(engine.get_position().is_some(), "engine dead after track switching");
    println!("PASS track switching rounds");

    // --- 6. stop → idle ----------------------------------------------------
    engine.stop();
    let idle = wait_for(&rx, 4.0, |ev| matches!(ev, EngineEvent::Idle));
    assert!(idle.is_some(), "no Idle event after stop");
    println!("PASS stop -> idle");

    // --- 7. reopen after stop, then shutdown while playing ------------------
    engine.set_demuxer_rawvideo();
    engine.open_file(&video).expect("reopen after stop");
    wait_for(&rx, 8.0, |ev| matches!(ev, EngineEvent::FileLoaded { .. }))
        .expect("reopened");
    engine.shutdown();
    std::thread::sleep(Duration::from_millis(300));
    println!("PASS shutdown while playing");

    println!("ALL STABILITY PROBES PASSED");
}
