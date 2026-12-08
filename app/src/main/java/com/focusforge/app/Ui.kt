package com.focusforge.app

import android.os.Handler
import android.os.Looper
import org.json.JSONObject
import java.util.concurrent.Executors

/** Small helper so every Rust call happens off the main thread. */
object Ui {
    private val executor = Executors.newSingleThreadExecutor()
    private val main = Handler(Looper.getMainLooper())

    fun bg(work: () -> JSONObject, done: (JSONObject) -> Unit) {
        executor.execute {
            val result = try {
                work()
            } catch (t: Throwable) {
                JSONObject().put("ok", false).put("error", t.message ?: "error")
            }
            main.post { done(result) }
        }
    }

    /** Run a quick local read on the background executor. */
    fun io(work: () -> Unit) {
        executor.execute {
            try { work() } catch (_: Throwable) {}
        }
    }

    fun toastError(res: JSONObject): String = res.optString("error", "Something went wrong")
}
