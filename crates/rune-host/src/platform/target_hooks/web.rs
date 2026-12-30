//! Lowered pure-Rust web erasure modules (in-canvas overlays/windows, shared-island runtime,
//! runtime startup, and `ErasedWebApp`) shared with `platform::web` and `platform::web_math`.
#![cfg_attr(not(target_arch = "wasm32"), allow(dead_code))]

use std::sync::atomic::{AtomicBool, Ordering};

// Keep the open queues live. A window or overlay may first be created after the primary frame.
static USED_IN_CANVAS: AtomicBool = AtomicBool::new(false);

#[inline(always)]
fn mark_in_canvas() {
    USED_IN_CANVAS.store(true, Ordering::Release);
}

#[inline(always)]
#[doc(hidden)] pub fn in_canvas_used() -> bool {
    cfg!(feature = "hot") || USED_IN_CANVAS.load(Ordering::Acquire)
}

#[cfg(target_arch = "wasm32")]
#[doc(hidden)] pub mod app;
#[doc(hidden)] pub mod geom;
#[doc(hidden)] pub mod islands;
#[doc(hidden)] pub mod overlay;
#[doc(hidden)] pub mod runtime_start;
#[doc(hidden)] pub mod window;
