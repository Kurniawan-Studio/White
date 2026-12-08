package com.focusforge.app

import android.app.AlarmManager
import android.app.Notification
import android.app.NotificationManager
import android.app.PendingIntent
import android.content.Context
import android.content.Intent
import android.content.SharedPreferences
import androidx.core.app.NotificationCompat
import org.json.JSONArray
import org.json.JSONObject

/** Local notifications: task reminders, session results, rewards. */
object NotifHelper {

    private const val REMINDER_BASE = 5000

    fun prefs(ctx: Context): SharedPreferences =
        ctx.getSharedPreferences("focusforge", Context.MODE_PRIVATE)

    private fun mgr(ctx: Context): NotificationManager =
        ctx.getSystemService(NotificationManager::class.java)

    fun post(ctx: Context, id: Int, channel: String, title: String, text: String) {
        val n: Notification = NotificationCompat.Builder(ctx, channel)
            .setSmallIcon(R.drawable.ic_stat)
            .setContentTitle(title)
            .setContentText(text)
            .setStyle(NotificationCompat.BigTextStyle().bigText(text))
            .setAutoCancel(true)
            .build()
        try {
            mgr(ctx).notify(id, n)
        } catch (_: Throwable) {
            // Notifications denied — non-fatal.
        }
    }

    /**
     * Re-arm all task reminders for the next 24h. Stale alarms (completed or
     * deleted tasks) are cancelled first, so nothing fires twice.
     */
    fun scheduleTaskReminders(ctx: Context) {
        Ui.io {
            val now = System.currentTimeMillis() / 1000
            val res = RustCore.call(
                "tasks.reminders",
                JSONObject().put("from", now).put("to", now + 86400)
            )
            val list = res.optJSONArray("reminders") ?: JSONArray()

            val am = ctx.getSystemService(AlarmManager::class.java)
            val sp = prefs(ctx)
            val oldIds = JSONArray(sp.getString("scheduled_reminders", "[]") ?: "[]")
            val newIds = JSONArray()

            // Cancel everything we previously scheduled.
            for (i in 0 until oldIds.length()) {
                val id = oldIds.getInt(i)
                am.cancel(reminderIntent(ctx, id))
            }

            for (i in 0 until list.length()) {
                val t = list.getJSONObject(i)
                val id = t.getInt("id")
                val at = t.optLong("reminder_at").takeIf { it > 0 } ?: t.optLong("due_at")
                if (at <= now) continue
                val pi = reminderIntent(ctx, id, t.optString("title", "Task due"))
                try {
                    am.set(AlarmManager.RTC_WAKEUP, at * 1000, pi)
                    newIds.put(id)
                } catch (_: Throwable) {
                }
            }
            sp.edit().putString("scheduled_reminders", newIds.toString()).apply()
        }
    }

    private fun reminderIntent(ctx: Context, id: Int, title: String = ""): PendingIntent {
        val intent = Intent(ctx, ReminderReceiver::class.java).apply {
            putExtra("task_id", id)
            putExtra("title", title)
        }
        return PendingIntent.getBroadcast(
            ctx, REMINDER_BASE + id, intent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )
    }

    fun cancelReminder(ctx: Context, id: Int) {
        ctx.getSystemService(AlarmManager::class.java).cancel(reminderIntent(ctx, id))
    }

    fun notifyTaskDue(ctx: Context, id: Int, title: String) {
        post(
            ctx, REMINDER_BASE + id, "reminders",
            "Deadline coming up", title
        )
    }

    fun notifyFocusResult(ctx: Context, minutes: Long, xp: Long, violations: Long, completed: Boolean) {
        val text = if (completed) {
            "Focus session done: ${minutes} min • +${xp} XP" +
                if (violations > 0) " • $violations distraction(s)" else " • clean run!"
        } else {
            "Focus session ended early: ${minutes} min"
        }
        post(ctx, 2001, "results", if (completed) "Session complete" else "Session ended", text)
    }

    fun notifyAchievement(ctx: Context, title: String, desc: String) {
        post(ctx, 2002, "results", "Achievement unlocked: $title", desc)
    }

    fun notifyMission(ctx: Context, title: String) {
        post(ctx, 2003, "results", "Daily mission complete", title)
    }

    fun notifyLevelUp(ctx: Context, level: Long) {
        post(ctx, 2004, "results", "Level up!", "You reached level $level. Keep the momentum.")
    }

    fun notifyStreakRisk(ctx: Context, streak: Long) {
        post(ctx, 2005, "results", "Streak at risk", "Your $streak-day streak dies today unless you finish one task or focus session.")
    }
}
