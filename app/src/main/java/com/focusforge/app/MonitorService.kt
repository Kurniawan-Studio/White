package com.focusforge.app

import android.app.Notification
import android.app.Service
import android.app.usage.UsageEvents
import android.app.usage.UsageStatsManager
import android.content.Intent
import android.graphics.PixelFormat
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.provider.Settings
import android.view.Gravity
import android.view.LayoutInflater
import android.view.View
import android.view.WindowManager
import android.widget.Button
import android.widget.TextView
import androidx.core.app.NotificationCompat
import org.json.JSONArray
import org.json.JSONObject
import java.util.Calendar

/**
 * Foreground service that keeps the strict machinery alive:
 *  - ticks the Rust focus engine (auto-finalises finished sessions, updates
 *    the countdown notification),
 *  - watches the foreground app and overlays the blocker when a blacklisted
 *    app opens (records a distraction violation),
 *  - aggregates real screen time into the Rust database every few minutes,
 *  - announces mission completions / level ups / streak risk.
 */
class MonitorService : Service() {

    private val handler = Handler(Looper.getMainLooper())
    private lateinit var wm: WindowManager
    private var overlay: View? = null
    private var overlayPkg: String? = null

    private var focusActive = false
    private var lastViolationAt = 0L
    private var episodeDismissedFor: String? = null
    private var lastUsagePush = 0L
    private var lastRewardCheck = 0L
    private var warnedUsageAccess = 0L
    private var running = false

    private val tick = object : Runnable {
        override fun run() {
            if (!running) return
            Ui.bg({ RustCore.call("focus.status") }) { st -> handleFocus(st) }
            Ui.bg({ checkStrictAndUsage() }) { res ->
                if (res.optBoolean("show_notice", false)) maybeWarnUsageAccess()
            }
            Ui.io { checkRewards() }
            handler.postDelayed(this, if (focusActive) 1000L else 5000L)
        }
    }

    override fun onCreate() {
        super.onCreate()
        wm = getSystemService(WindowManager::class.java)
        startForeground(1, buildNotification("FocusForge is watching", "Ready"))
    }

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        if (!running) {
            running = true
            handler.postDelayed(tick, 1000)
        }
        return START_STICKY
    }

    override fun onDestroy() {
        running = false
        handler.removeCallbacksAndMessages(null)
        hideOverlay()
        super.onDestroy()
    }

    override fun onBind(intent: Intent?): IBinder? = null

    // ---------------- focus timer ----------------

    private fun handleFocus(st: JSONObject) {
        if (st.optBoolean("active", false)) {
            focusActive = true
            val remaining = st.optLong("remaining_secs", 0)
            val mins = remaining / 60
            val secs = remaining % 60
            updateNotification(
                "Focus session running",
                String.format("%d:%02d left", mins, secs)
            )
        } else if (st.has("completed")) {
            focusActive = false
            NotifHelper.notifyFocusResult(
                this,
                st.optLong("focus_minutes", 0),
                st.optLong("xp_gained", 0),
                st.optLong("violations", 0),
                st.optBoolean("completed", false)
            )
            NotifHelper.scheduleTaskReminders(this)
            updateNotification("FocusForge", "Session finished — nice work")
        } else {
            focusActive = false
            updateNotification("FocusForge", "Monitoring active")
        }
    }

    // ---------------- strict mode + usage ----------------

    private fun checkStrictAndUsage(): JSONObject {
        val out = JSONObject()
        val now = System.currentTimeMillis()

        // --- strict mode / distraction blocking ---
        try {
            val strict = RustCore.call("strict.get")
            val enabled = strict.optBoolean("enabled", false)
            val focusStrict = focusActive

            if (enabled) {
                val pkg = foregroundPackage()
                if (pkg != null && pkg != packageName) {
                    val check = RustCore.call(
                        "strict.check",
                        JSONObject().put("pkg", pkg).put("focus_active", focusStrict)
                    )
                    if (check.optBoolean("blocked", false)) {
                        if (episodeDismissedFor != pkg) {
                            handler.post { showOverlay(pkg) }
                            if (now - lastViolationAt > 60_000) {
                                lastViolationAt = now
                                RustCore.call(
                                    "focus.violation",
                                    JSONObject().put("pkg", pkg).put("seconds", 60)
                                )
                            }
                        }
                    } else {
                        if (overlayPkg == pkg || pkg == packageName) {
                            handler.post { hideOverlay() }
                        }
                        if (episodeDismissedFor != null && episodeDismissedFor != pkg) {
                            episodeDismissedFor = null
                        }
                        if (pkg == packageName) episodeDismissedFor = null
                    }
                } else {
                    handler.post { hideOverlay() }
                    if (pkg == packageName) episodeDismissedFor = null
                }
            }
        } catch (_: Throwable) {
        }

        // --- screen-time aggregation every 5 minutes ---
        if (now - lastUsagePush > 5 * 60_000) {
            lastUsagePush = now
            val entries = collectUsageToday()
            if (entries.length() > 0) {
                RustCore.call("usage.record", JSONObject().put("entries", entries))
            }
            if (!hasUsageAccess()) out.put("show_notice", true)
        }
        return out
    }

    private fun foregroundPackage(): String? {
        return try {
            val usm = getSystemService(UsageStatsManager::class.java)
            val events = usm.queryEvents(System.currentTimeMillis() - 8000, System.currentTimeMillis())
            var pkg: String? = null
            val e = UsageEvents.Event()
            while (events.hasNextEvent()) {
                events.getNextEvent(e)
                if (e.eventType == UsageEvents.Event.MOVE_TO_FOREGROUND && e.packageName != null) {
                    pkg = e.packageName
                }
            }
            pkg
        } catch (_: Throwable) {
            null
        }
    }

    private fun hasUsageAccess(): Boolean = try {
        val appOps = getSystemService(android.app.AppOpsManager::class.java)
        val mode = appOps.checkOpNoThrow(
            android.app.AppOpsManager.OPSTR_GET_USAGE_STATS,
            android.os.Process.myUid(),
            packageName
        )
        mode == android.app.AppOpsManager.MODE_ALLOWED
    } catch (_: Throwable) {
        false
    }

    private fun collectUsageToday(): JSONArray {
        val out = JSONArray()
        try {
            val cal = Calendar.getInstance().apply {
                set(Calendar.HOUR_OF_DAY, 0); set(Calendar.MINUTE, 0)
                set(Calendar.SECOND, 0); set(Calendar.MILLISECOND, 0)
            }
            val dayStart = cal.timeInMillis
            val now = System.currentTimeMillis()
            val usm = getSystemService(UsageStatsManager::class.java)
            val events = usm.queryEvents(dayStart, now)

            val totals = HashMap<String, Long>()
            var fgPkg: String? = null
            var fgStart = 0L
            val e = UsageEvents.Event()
            while (events.hasNextEvent()) {
                events.getNextEvent(e)
                val pkg = e.packageName ?: continue
                when (e.eventType) {
                    UsageEvents.Event.MOVE_TO_FOREGROUND -> {
                        fgPkg = pkg
                        fgStart = e.timeStamp
                    }
                    UsageEvents.Event.MOVE_TO_BACKGROUND -> {
                        if (fgPkg != null && fgPkg == pkg) {
                            totals[pkg] = (totals[pkg] ?: 0L) + (e.timeStamp - fgStart)
                            fgPkg = null
                        }
                    }
                }
            }
            if (fgPkg != null) {
                totals[fgPkg] = (totals[fgPkg] ?: 0L) + (now - fgStart)
            }
            val date = java.text.SimpleDateFormat("yyyy-MM-dd", java.util.Locale.US)
                .format(java.util.Date(dayStart))
            for ((pkg, millis) in totals) {
                val minutes = millis / 60_000
                if (minutes >= 1) {
                    out.put(
                        JSONObject().put("pkg", pkg).put("minutes", minutes).put("date", date)
                    )
                }
            }
        } catch (_: Throwable) {
        }
        return out
    }

    private fun maybeWarnUsageAccess() {
        val now = System.currentTimeMillis()
        if (now - warnedUsageAccess < 60 * 60_000) return
        warnedUsageAccess = now
        NotifHelper.post(
            this, 3001, "reminders",
            "Screen-time access needed",
            "Tap to grant Usage Access so FocusForge can track time and block distractions."
        )
    }

    // ---------------- rewards / missions announcements ----------------

    private fun checkRewards() {
        val now = System.currentTimeMillis()
        if (now - lastRewardCheck < 60_000) return
        lastRewardCheck = now
        val sp = NotifHelper.prefs(this)

        try {
            val missions = RustCore.call("gamification.missions")
            val date = missions.optString("date", "")
            val doneKeys = HashSet<String>()
            val arr = missions.optJSONArray("missions") ?: JSONArray()
            for (i in 0 until arr.length()) {
                val m = arr.getJSONObject(i)
                if (m.optBoolean("done", false)) doneKeys.add(m.optString("key"))
            }
            val prevKey = "done_$date"
            val prevRaw = sp.getString(prevKey, null)
            if (prevRaw != null) {
                val prev = HashSet<String>()
                val pa = JSONArray(prevRaw)
                for (i in 0 until pa.length()) prev.add(pa.getString(i))
                for (k in doneKeys) {
                    if (!prev.contains(k)) {
                        val title = arr.let {
                            for (i in 0 until it.length()) {
                                val m = it.getJSONObject(i)
                                if (m.optString("key") == k) return@let m.optString("title")
                            }
                            k
                        }
                        NotifHelper.notifyMission(this, title)
                    }
                }
            }
            val ja = JSONArray()
            for (k in doneKeys) ja.put(k)
            sp.edit().putString(prevKey, ja.toString()).apply()

            val prof = RustCore.call("gamification.profile")
            val level = prof.optLong("level", 1)
            val lastLevel = sp.getLong("last_level", 0)
            if (lastLevel in 1 until level) NotifHelper.notifyLevelUp(this, level)
            sp.edit().putLong("last_level", level).apply()

            if (prof.optBoolean("streak_at_risk", false)) {
                val today = java.text.SimpleDateFormat("yyyy-MM-dd", java.util.Locale.US)
                    .format(java.util.Date())
                if (sp.getString("streak_warned", "") != today) {
                    NotifHelper.notifyStreakRisk(this, prof.optLong("streak", 0))
                    sp.edit().putString("streak_warned", today).apply()
                }
            }
        } catch (_: Throwable) {
        }
    }

    // ---------------- blocker overlay ----------------

    private fun showOverlay(pkg: String) {
        if (overlay != null) return
        try {
            val v = LayoutInflater.from(this).inflate(R.layout.overlay_block, null)
            v.findViewById<TextView>(R.id.blockMsg).text =
                "Distraction blocked by Strict Mode"
            v.findViewById<TextView>(R.id.blockPkg).text = friendlyName(pkg)
            v.findViewById<Button>(R.id.blockBack).setOnClickListener {
                episodeDismissedFor = pkg
                hideOverlay()
            }
            val params = WindowManager.LayoutParams(
                WindowManager.LayoutParams.MATCH_PARENT,
                WindowManager.LayoutParams.MATCH_PARENT,
                WindowManager.LayoutParams.TYPE_APPLICATION_OVERLAY,
                WindowManager.LayoutParams.FLAG_DIM_BEHIND,
                PixelFormat.TRANSLUCENT
            ).apply {
                dimAmount = 0.94f
                gravity = Gravity.CENTER
            }
            wm.addView(v, params)
            overlay = v
            overlayPkg = pkg
        } catch (_: Throwable) {
            // Overlay permission missing — surface it once.
            NotifHelper.post(
                this, 3002, "reminders",
                "Blocking needs permission",
                "Allow \"Display over other apps\" for FocusForge to block distractions."
            )
        }
    }

    private fun hideOverlay() {
        val v = overlay ?: return
        try { wm.removeView(v) } catch (_: Throwable) {}
        overlay = null
        overlayPkg = null
    }

    private fun friendlyName(pkg: String): String = try {
        val pi = packageManager.getApplicationInfo(pkg, 0)
        packageManager.getApplicationLabel(pi).toString()
    } catch (_: Throwable) {
        pkg
    }

    // ---------------- notification ----------------

    private fun buildNotification(title: String, text: String): Notification =
        NotificationCompat.Builder(this, "focus")
            .setSmallIcon(R.drawable.ic_stat)
            .setContentTitle(title)
            .setContentText(text)
            .setOngoing(true)
            .setOnlyAlertOnce(true)
            .build()

    private fun updateNotification(title: String, text: String) {
        try {
            startForeground(1, buildNotification(title, text))
        } catch (_: Throwable) {
        }
    }
}
