//! Browser build of the FocusForge engine.
//!
//! `focusforge_core` is compiled as an rlib; this crate turns it into a
//! static archive so `emcc` can link it into a MODULARIZE'd module exposing
//! `ff_alloc` / `ff_call` / `ff_result_len` / `ff_free`.

pub use focusforge_core::*;
