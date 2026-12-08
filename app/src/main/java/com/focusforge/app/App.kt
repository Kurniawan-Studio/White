package com.focusforge.app

import android.app.Application
import android.app.NotificationChannel
import android.app.NotificationManager
import android.os.Build

class App : Application() {

    override fun onCreate() {
        super.onCreate()
        val init = RustCore.init(filesDir.absolutePath)
        if (!init.optBoolean("ok", false)) {
            // Surface the real reason once; UI screens show a locked/error state.
            android.util.Log.e("FocusForge", "Rust init failed: ${init.optString("error")}")
        }
        // Let strict mode know our own package so it never blocks ourselves.
        RustCore.call(
            "settings.set",
            org.json.JSONObject().put("key", "own_package").put("value", packageName)
        )
        createChannels()
    }

    private fun createChannels() {
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val nm = getSystemService(NotificationManager::class.java)
            nm.createNotificationChannel(
                NotificationChannel("focus", "Focus sessions", NotificationManager.IMPORTANCE_LOW)
                    .apply { description = "Focus session timer" }
            )
            nm.createNotificationChannel(
                NotificationChannel("reminders", "Task reminders", NotificationManager.IMPORTANCE_HIGH)
                    .apply { description = "Deadline and reminder alerts" }
            )
            nm.createNotificationChannel(
                NotificationChannel("results", "Results & rewards", NotificationManager.IMPORTANCE_DEFAULT)
                    .apply { description = "Session results, XP and achievements" }
            )
        }
    }

    companion object {
        @Volatile
        var unlocked: Boolean = false
    }
}
