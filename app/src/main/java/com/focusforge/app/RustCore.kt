package com.focusforge.app

import org.json.JSONObject

/**
 * The single JNI bridge to the Rust core. Everything flows through
 * [call]: one JSON in, one JSON out. The Rust side owns ALL business
 * logic (tasks, deadlines, XP, streaks, focus sessions, PIN hashing,
 * sync). Kotlin only renders and collects device data.
 */
object RustCore {
    init {
        System.loadLibrary("focusforge_core")
    }

    private external fun nativeInit(dataDir: String): String
    private external fun nativeCall(method: String, argsJson: String): String

    fun init(dataDir: String): JSONObject = try {
        JSONObject(nativeInit(dataDir))
    } catch (t: Throwable) {
        JSONObject().put("ok", false).put("error", t.message ?: "init failed")
    }

    fun call(method: String, args: JSONObject = JSONObject()): JSONObject = try {
        JSONObject(nativeCall(method, args.toString()))
    } catch (t: Throwable) {
        JSONObject().put("ok", false).put("error", t.message ?: "call failed")
    }
}
