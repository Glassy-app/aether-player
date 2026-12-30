//! Hover thumbnails for the seek bar.
//!
//! A dedicated worker owns an *optional second* libmpv handle configured with
//! `vo=image`: it seeks to a 2-second bucket, decodes exactly one frame and
//! writes a PNG. Results are cached on disk keyed by (file, bucket), so moving
//! the mouse over already-visited positions is instant and costs nothing.
//!
//! The worker handle is created on first use and destroyed after the idle
//! timeout, so hovering never leaves memory allocated in the background. The
//! main playback core is never touched — thumbnails cannot stall video.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::time::{Duration, Instant};

use libmpv2::events::Event;
use libmpv2::Mpv;

/// Bucket size for the thumbnail grid, in seconds.
const BUCKET_SECS: f64 = 2.0;

#[derive(Debug)]
pub enum ThumbRequest {
    /// Produce (or fetch from cache) a frame for `path` at `time`.
    Frame { path: String, time: f64 },
    /// Destroy the worker handle and exit.
    Shutdown,
}

#[derive(Debug, Clone)]
pub struct ThumbResult {
    /// Key identifying the source file (hash).
    pub file_key: String,
    /// Bucket start time in seconds (grid-aligned).
    pub bucket: f64,
    /// Path of the PNG on disk.
    pub png: PathBuf,
}

pub struct Thumbnailer {
    tx: Sender<ThumbRequest>,
    results: std::sync::Mutex<Receiver<ThumbResult>>,
}

impl Thumbnailer {
    pub fn spawn(cache_dir: PathBuf, idle_shutdown_ms: u64) -> Self {
        let (tx, rx) = channel::<ThumbRequest>();
        let (rtx, rrx) = channel::<ThumbResult>();
        std::thread::Builder::new()
            .name("aether-thumbs".into())
            .spawn(move || worker(rx, rtx, cache_dir, idle_shutdown_ms))
            .expect("thumbnail thread spawn failed");
        Self {
            tx,
            results: std::sync::Mutex::new(rrx),
        }
    }

    /// Ask for a frame. Cache hits are answered on the next poll.
    pub fn request(&self, path: &str, time: f64) {
        let _ = self.tx.send(ThumbRequest::Frame {
            path: path.to_string(),
            time,
        });
    }

    /// Drain finished results (non-blocking).
    pub fn poll(&self) -> Vec<ThumbResult> {
        let rx = self.results.lock().expect("thumb results mutex poisoned");
        let mut out = Vec::new();
        while let Ok(res) = rx.try_recv() {
            out.push(res);
        }
        out
    }

    pub fn shutdown(&self) {
        let _ = self.tx.send(ThumbRequest::Shutdown);
    }
}

/// FNV-1a hash of the path, used as cache key directory.
fn file_key(path: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in path.as_bytes() {
        hash ^= *b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

fn bucket_for(time: f64) -> f64 {
    (time.max(0.0) / BUCKET_SECS).floor() * BUCKET_SECS
}

fn worker(
    rx: Receiver<ThumbRequest>,
    rtx: Sender<ThumbResult>,
    cache_dir: PathBuf,
    idle_shutdown_ms: u64,
) {
    let mut mpv: Option<Mpv> = None;
    let mut last_used = Instant::now();
    let idle = Duration::from_millis(idle_shutdown_ms.clamp(500, 60_000));

    loop {
        match rx.recv_timeout(Duration::from_millis(150)) {
            Ok(ThumbRequest::Frame { path, time }) => {
                last_used = Instant::now();
                let key = file_key(&path);
                let bucket = bucket_for(time);
                let cache_png = cache_dir.join(&key).join(format!("{bucket:.0}.png"));
                if cache_png.exists() {
                    let _ = rtx.send(ThumbResult {
                        file_key: key,
                        bucket,
                        png: cache_png,
                    });
                    continue;
                }
                let engine = match ensure_handle(&mut mpv, &cache_dir) {
                    Some(m) => m,
                    None => continue,
                };
                if generate_frame(engine, &path, bucket, &cache_png, &cache_dir) {
                    let _ = rtx.send(ThumbResult {
                        file_key: key,
                        bucket,
                        png: cache_png,
                    });
                }
            }
            Ok(ThumbRequest::Shutdown) => break,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                if mpv.is_some() && last_used.elapsed() > idle {
                    // Free the second decoding pipeline completely.
                    mpv = None;
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
        }
    }
}

fn ensure_handle<'a>(mpv: &'a mut Option<Mpv>, cache_dir: &Path) -> Option<&'a Mpv> {
    if mpv.is_none() {
        let outdir = cache_dir.join("tmp");
        let _ = std::fs::create_dir_all(&outdir);
        let created = Mpv::with_initializer(|init| {
            init.set_option("vo", "image")?;
            init.set_option("vo-image-format", "png")?;
            init.set_option("vo-image-outdir", outdir.to_string_lossy().as_ref())?;
            init.set_option("frames", "1")?;
            init.set_option("audio", "no")?;
            init.set_option("sid", "no")?;
            init.set_option("secondary-sid", "no")?;
            init.set_option("hwdec", "no")?;
            init.set_option("hr-seek", "yes")?;
            init.set_option("pause", "no")?;
            Ok(())
        });
        match created {
            Ok(handle) => *mpv = Some(handle),
            Err(e) => {
                log::warn!("thumbnail engine unavailable: {e}");
                return None;
            }
        }
    }
    mpv.as_ref()
}

fn generate_frame(
    engine: &Mpv,
    path: &str,
    bucket: f64,
    cache_png: &Path,
    cache_dir: &Path,
) -> bool {
    let tmp_out = cache_dir.join(format!("tmp-{:?}-{}", std::process::id(), bucket));
    let _ = std::fs::remove_dir_all(&tmp_out);
    if std::fs::create_dir_all(&tmp_out).is_err() {
        return false;
    }

    // File-local options apply to the next loadfile.
    let _ = engine.set_property("vo-image-outdir", tmp_out.to_string_lossy().as_ref());
    let _ = engine.set_property(
        "start",
        format!("{bucket:.3}").as_str(),
    );
    let loaded = engine.command("loadfile", &[path, "replace"]).is_ok();

    let deadline = Instant::now() + Duration::from_secs(12);
    let mut finished = false;
    while Instant::now() < deadline {
        match engine.wait_event(0.1) {
            Some(Ok(Event::EndFile(_))) => {
                finished = true;
                break;
            }
            Some(Ok(Event::Shutdown)) => break,
            Some(Ok(_)) => {}
            Some(Err(_)) => break,
            None => {}
        }
    }

    let mut produced = false;
    if loaded && finished {
        if let Ok(entries) = std::fs::read_dir(&tmp_out) {
            for e in entries.flatten() {
                let p = e.path();
                if p.extension().map(|x| x == "png").unwrap_or(false) {
                    if let Some(parent) = cache_png.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    if std::fs::rename(&p, cache_png).is_ok() {
                        produced = true;
                    }
                    break;
                }
            }
        }
    }
    let _ = std::fs::remove_dir_all(&tmp_out);
    produced
}
