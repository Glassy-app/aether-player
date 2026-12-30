//! Headless engine verification probe (host development only).
//!
//! Plays a raw video file through the *real* mpv decode pipeline with
//! vo=null/ao=null, exercises seek / tracks / properties / EQ / playlist
//! commands and asserts sane results. Exit code 0 = PASS.

use aether_core::types::TrackKind;
use aether_engine::{EngineOptions, MpvEngine};
use std::sync::mpsc;
use std::time::{Duration, Instant};

fn main() {
    let video = std::env::args()
        .nth(1)
        .expect("usage: engine_probe <raw-video> <raw-audio>");
    let audio = std::env::args()
        .nth(2)
        .expect("usage: engine_probe <raw-video> <raw-audio>");

    let (tx, rx) = mpsc::channel();
    let engine = MpvEngine::new(
        EngineOptions {
            hwdec: "no".into(),
            demuxer_cache_mb: 32,
            default_volume: 80.0,
            extra_mpv_options: vec!["vo=null".into(), "ao=null".into()],
            ..Default::default()
        },
        tx,
    )
    .expect("engine init");

    println!("engine created OK");

    // --- video pass -----------------------------------------------------
    // File-local options set as properties apply to the *next* loadfile.
    engine.set_demuxer_rawvideo();
    engine.open_file(&video).expect("loadfile");
    wait_for(&rx, 6.0, |ev| matches!(ev, aether_core::events::EngineEvent::FileLoaded { .. }))
        .expect("file loaded");
    let duration = engine.get_duration().expect("duration");
    assert!(
        (4.5..=5.5).contains(&duration),
        "unexpected duration {duration}"
    );
    println!("PASS duration = {duration:.2}s");

    let tracks = engine.get_tracks();
    assert_eq!(
        tracks.iter().filter(|t| t.kind == TrackKind::Video).count(),
        1,
        "expected exactly 1 video track"
    );
    println!(
        "PASS tracks = {:?}",
        tracks
            .iter()
            .map(|t| format!("{}#{} {}", t.kind.as_str(), t.id, t.codec))
            .collect::<Vec<_>>()
    );

    // real decode: let it play 1.2 s
    let t0 = Instant::now();
    while Instant::now() - t0 < Duration::from_millis(1200) {
        std::thread::sleep(Duration::from_millis(50));
    }
    let pos = engine.get_position().expect("time-pos");
    assert!(pos > 0.8, "playback did not advance: {pos}");
    println!("PASS playback advanced to {pos:.2}s");

    // seek
    engine.seek_absolute(3.0, true);
    std::thread::sleep(Duration::from_millis(400));
    let pos = engine.get_position().expect("time-pos after seek");
    assert!((2.4..=3.6).contains(&pos), "seek landed at {pos}");
    println!("PASS seek -> {pos:.2}s");

    // eq properties round-trip
    engine.set_brightness(25.0).expect("brightness");
    assert!((engine.get_eq("brightness") - 25.0).abs() < 0.01, "eq roundtrip");
    engine.set_brightness(0.0).expect("brightness reset");
    println!("PASS eq roundtrip");

    // speed / volume
    engine.set_speed(2.0);
    assert!((engine.get_speed() - 2.0).abs() < 0.01);
    engine.set_speed(1.0);
    engine.set_volume(50.0);
    assert!((engine.get_volume() - 50.0).abs() < 0.01);
    engine.set_volume(80.0);
    println!("PASS speed/volume");

    let info = engine.get_media_info();
    assert!(!info.video.codec.is_empty(), "video codec missing");
    assert!(info.video.width > 0 && info.video.height > 0);
    println!(
        "PASS media_info: {}x{} {} {:.1}fps fmt={} container={} hwdec={}",
        info.video.width,
        info.video.height,
        info.video.codec,
        info.video.fps,
        info.file_format,
        info.container_format,
        info.video.hwdec
    );

    // playlist ops
    engine.append_to_playlist(&[video.clone()]).ok();
    let pl = engine.get_playlist();
    assert!(pl.len() >= 2, "playlist append failed: {}", pl.len());
    engine.remove_playlist_entry(1).ok();
    println!("PASS playlist append/remove");

    // --- audio pass ------------------------------------------------------
    engine.stop();
    std::thread::sleep(Duration::from_millis(300));
    engine.set_demuxer_rawaudio();
    engine.open_file(&audio).expect("loadfile audio");
    wait_for(&rx, 6.0, |ev| {
        matches!(ev, aether_core::events::EngineEvent::FileLoaded { .. })
    })
    .expect("audio loaded");
    let tracks = engine.get_tracks();
    let audio_tracks = tracks.iter().filter(|t| t.kind == TrackKind::Audio).count();
    assert_eq!(audio_tracks, 1, "expected 1 audio track");
    let info = engine.get_media_info();
    assert_eq!(info.audio.len(), 1);
    assert_eq!(info.audio[0].sample_rate, 44100, "sample rate");
    println!(
        "PASS audio: {} {}Hz {}",
        info.audio[0].codec, info.audio[0].sample_rate, info.audio[0].channels
    );

    // select audio track by id
    engine.select_audio(Some(1)).expect("select audio");
    println!("PASS audio track select");

    engine.shutdown();
    println!("ALL ENGINE PROBES PASSED");
}

fn wait_for<F: Fn(&aether_core::events::EngineEvent) -> bool>(
    rx: &mpsc::Receiver<aether_core::events::EngineEvent>,
    timeout_s: f64,
    pred: F,
) -> Option<aether_core::events::EngineEvent> {
    let deadline = Instant::now() + Duration::from_secs_f64(timeout_s);
    while Instant::now() < deadline {
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(ev) if pred(&ev) => return Some(ev),
            Ok(_) => {}
            Err(_) => {}
        }
    }
    None
}
