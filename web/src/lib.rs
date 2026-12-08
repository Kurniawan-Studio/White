//! Browser build of the White engine.
//!
//! `white_core` is compiled as an rlib; this crate turns it into a
//! static archive so `emcc` can link it into a MODULARIZE'd module exposing
//! `ff_alloc` / `ff_call` / `ff_result_len` / `ff_free`.

pub use white_core::*;
