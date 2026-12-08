//! JNI bridge for the Android app.
//!
//! Kotlin calls `nativeInit` / `nativeCall`; everything else lives in
//! `focusforge_core` (shared with the web build).

use focusforge_core::{call, init};
use jni::objects::{JClass, JString};
use jni::JNIEnv;
use serde_json::json;

fn jstr_to_string(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s)
        .map(String::from)
        .unwrap_or_default()
}

#[no_mangle]
pub extern "system" fn Java_com_focusforge_app_RustCore_nativeInit<'local>(
    env: &mut JNIEnv<'local>,
    _class: JClass<'local>,
    data_dir: JString<'local>,
) -> JString<'local> {
    let dir = jstr_to_string(env, &data_dir);
    let out = match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| init(&dir))) {
        Ok(Ok(())) => json!({"ok": true}).to_string(),
        Ok(Err(e)) => json!({"ok": false, "error": e}).to_string(),
        Err(_) => json!({"ok": false, "error": "init panicked"}).to_string(),
    };
    env.new_string(&out).unwrap_or_else(|_| env.new_string("{\"ok\":false}").unwrap())
}

#[no_mangle]
pub extern "system" fn Java_com_focusforge_app_RustCore_nativeCall<'local>(
    env: &mut JNIEnv<'local>,
    _class: JClass<'local>,
    method: JString<'local>,
    args: JString<'local>,
) -> JString<'local> {
    let method = jstr_to_string(env, &method);
    let args = jstr_to_string(env, &args);
    let out =
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| call(&method, &args))) {
            Ok(s) => s,
            Err(_) => json!({"ok": false, "error": "internal error"}).to_string(),
        };
    env.new_string(&out).unwrap_or_else(|_| env.new_string("{\"ok\":false}").unwrap())
}
