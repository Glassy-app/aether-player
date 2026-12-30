//! Link configuration for libmpv.
//!
//! libmpv2-sys emits `cargo:rustc-link-lib=mpv` but no search path, so the
//! location of the import library is decided here:
//!
//! * Windows builds link against the vendored import lib in
//!   `third_party/mpv/x86_64-pc-windows/` (from the official mpv release).
//! * Host development builds honor `AETHER_MPV_LIB_DIR` (a directory
//!   containing `libmpv.so` / `mpv.pc`).

use std::env;
use std::path::PathBuf;

fn manifest_dir() -> PathBuf {
    PathBuf::from(env::var("CARGO_MANIFEST_DIR").expect("CARGO_MANIFEST_DIR not set"))
}

fn main() {
    let target = env::var("TARGET").unwrap_or_default();

    if target.contains("windows") {
        let dir = manifest_dir()
            .join("../../third_party/mpv/x86_64-pc-windows")
            .canonicalize()
            .expect("vendored libmpv import library is missing");
        println!("cargo:rustc-link-search=native={}", dir.display());
        println!("cargo:rerun-if-changed={}", dir.join("libmpv.dll.a").display());
    }

    if let Ok(dir) = env::var("AETHER_MPV_LIB_DIR") {
        println!("cargo:rustc-link-search=native={}", dir);
        println!("cargo:rerun-if-env-changed=AETHER_MPV_LIB_DIR");
    }
}
