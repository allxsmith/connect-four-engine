//! The build for several threads (`wasm32-wasip1-threads`) is a WASI
//! "reactor": a library whose host calls `_initialize` once before anything
//! else. That sets up the main thread's state in the C library (its thread
//! pointer and locks); without it the first allocation hangs. Rust links the
//! reactor start-up file only for binaries, so link it here and export
//! `_initialize`, and set the shared memory's limit. Other targets need
//! nothing.
use std::path::PathBuf;
use std::process::Command;

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let target = std::env::var("TARGET").unwrap_or_default();
    if target != "wasm32-wasip1-threads" {
        return;
    }
    let rustc = std::env::var("RUSTC").unwrap_or_else(|_| "rustc".into());
    let out = Command::new(rustc)
        .args(["--print", "sysroot"])
        .output()
        .expect("rustc --print sysroot");
    let sysroot = String::from_utf8(out.stdout).expect("sysroot is UTF-8");
    let crt: PathBuf = [
        sysroot.trim(),
        "lib",
        "rustlib",
        &target,
        "lib",
        "self-contained",
        "crt1-reactor.o",
    ]
    .iter()
    .collect();
    assert!(crt.exists(), "missing {}", crt.display());
    println!("cargo:rustc-cdylib-link-arg={}", crt.display());
    println!("cargo:rustc-cdylib-link-arg=--export=_initialize");
    // The shared memory's limit, the one web/js/wasi-threads.js asks for
    // (MAXIMUM_PAGES): 512 MB. Browsers reserve the whole of a shared
    // memory's maximum up front, so it should not be larger than needed.
    println!("cargo:rustc-cdylib-link-arg=--max-memory=536870912");
}
