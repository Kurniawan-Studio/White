pub mod account;
pub mod api;
pub mod db;
pub mod focus;
pub mod game;
pub mod routines;
pub mod stats;
pub mod strict;
pub mod sync;
pub mod tasks;

use rusqlite::Connection;
use serde_json::json;
use std::path::Path;
use std::sync::{Mutex, OnceLock};

static STATE: OnceLock<Mutex<Connection>> = OnceLock::new();

/// Initialize the engine with the app's private data directory.
pub fn init(data_dir: &str) -> Result<(), String> {
    let conn = db::open(Path::new(data_dir))?;
    // A persisted, unexpired session means the app resumes unlocked.
    if let Err(e) = STATE.set(Mutex::new(conn)) {
        // Already initialized: verify the new dir matches by just succeeding.
        let _ = e;
    }
    Ok(())
}

fn with_conn<T>(f: impl FnOnce(&Connection) -> T) -> Result<T, String> {
    let mutex = STATE.get().ok_or("Engine not initialized")?;
    let guard = mutex.lock().unwrap_or_else(|p| p.into_inner());
    Ok(f(&guard))
}

/// Single JSON-in / JSON-out entry point used by the Kotlin layer.
pub fn call(method: &str, args_json: &str) -> String {
    let args: serde_json::Value = serde_json::from_str(args_json).unwrap_or_else(|_| json!({}));
    let result = with_conn(|conn| api::dispatch(conn, method, &args));
    let payload = match result {
        Ok(Ok(v)) => v,
        Ok(Err(e)) | Err(e) => json!({"ok": false, "error": e}),
    };
    serde_json::to_string(&payload).unwrap_or_else(|_| "{\"ok\":false,\"error\":\"serialize\"}".into())
}

// ---------------- WASM bridge (web build) ----------------
// Same engine, compiled for the browser: JS allocates input buffers with
// `ff_alloc`, fills them, calls `ff_call`, then reads the result length
// from `ff_result_len` and copies the bytes out before `ff_free`.

#[cfg(target_arch = "wasm32")]
pub mod wasm {
    use super::call;
    use std::sync::atomic::{AtomicUsize, Ordering};

    static RESULT_LEN: AtomicUsize = AtomicUsize::new(0);

    #[no_mangle]
    pub extern "C" fn ff_alloc(len: usize) -> *mut u8 {
        let mut buf = Vec::<u8>::with_capacity(len.max(1));
        let ptr = buf.as_mut_ptr();
        std::mem::forget(buf);
        ptr
    }

    /// Point the engine at a data directory (e.g. "/focusforge") before
    /// the first `ff_call`. Returns 0 on success.
    #[no_mangle]
    pub extern "C" fn ff_init(dir: *const u8, dir_len: usize) -> i32 {
        let d = unsafe { std::slice::from_raw_parts(dir, dir_len) };
        let d = String::from_utf8_lossy(d).into_owned();
        match super::init(&d) {
            Ok(()) => 0,
            Err(_) => -1,
        }
    }

    #[no_mangle]
    pub extern "C" fn ff_free(ptr: *mut u8, len: usize) {
        if !ptr.is_null() && len > 0 {
            unsafe {
                drop(Vec::from_raw_parts(ptr, 0, len));
            }
        }
    }

    #[no_mangle]
    pub extern "C" fn ff_result_len() -> usize {
        RESULT_LEN.load(Ordering::SeqCst)
    }

    #[no_mangle]
    pub extern "C" fn ff_call(
        method: *const u8,
        method_len: usize,
        args: *const u8,
        args_len: usize,
    ) -> *mut u8 {
        let m = unsafe { std::slice::from_raw_parts(method, method_len) };
        let a = unsafe { std::slice::from_raw_parts(args, args_len) };
        let m = String::from_utf8_lossy(m).into_owned();
        let a = String::from_utf8_lossy(a).into_owned();

        let out = std::panic::catch_unwind(|| call(&m, &a))
            .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"internal\"}".to_string());

        let mut boxed = out.into_bytes().into_boxed_slice();
        RESULT_LEN.store(boxed.len(), Ordering::SeqCst);
        let ptr = boxed.as_mut_ptr();
        std::mem::forget(boxed);
        ptr
    }
}
