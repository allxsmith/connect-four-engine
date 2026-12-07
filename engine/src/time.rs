//! A monotonic clock that also works in the browser.
//!
//! `std::time::Instant` panics on `wasm32-unknown-unknown`, which has no
//! clock of its own. Everywhere else this is simply `std::time::Instant`; in
//! the WebAssembly build it reads the page's `performance.now()` through one
//! function the module imports, `env.c4_now_ms` (see `web/src/lib.rs` and
//! the web worker on the docs site). The search and the opening rules use this
//! type, so time limits work the same in both builds.

#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub use std::time::Instant;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
pub use web::Instant;

#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod web {
    use std::ops::Add;
    use std::time::Duration;

    #[link(wasm_import_module = "env")]
    extern "C" {
        /// Milliseconds from a fixed start, never going backwards
        /// (`performance.now()` in the browser).
        fn c4_now_ms() -> f64;
    }

    /// A point in time, as milliseconds from the host's clock origin.
    #[derive(Clone, Copy, Debug, PartialEq, PartialOrd)]
    pub struct Instant(f64);

    impl Instant {
        pub fn now() -> Instant {
            // SAFETY: a plain function import with no arguments.
            Instant(unsafe { c4_now_ms() })
        }

        pub fn duration_since(&self, earlier: Instant) -> Duration {
            Duration::from_secs_f64(((self.0 - earlier.0) / 1000.0).max(0.0))
        }

        pub fn elapsed(&self) -> Duration {
            Instant::now().duration_since(*self)
        }
    }

    impl Add<Duration> for Instant {
        type Output = Instant;
        fn add(self, d: Duration) -> Instant {
            Instant(self.0 + d.as_secs_f64() * 1000.0)
        }
    }
}
