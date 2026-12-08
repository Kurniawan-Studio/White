package com.focusforge.app

import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import androidx.fragment.app.Fragment
import com.google.android.material.button.MaterialButton
import com.google.android.material.switchmaterial.SwitchMaterial
import org.json.JSONObject

class FocusFragment : Fragment() {

    private lateinit var state: TextView
    private lateinit var timer: TextView
    private lateinit var info: TextView
    private lateinit var startBtn: MaterialButton
    private lateinit var abortBtn: MaterialButton
    private lateinit var strictSwitch: SwitchMaterial
    private lateinit var statToday: TextView
    private lateinit var statWeek: TextView
    private lateinit var statViolations: TextView
    private lateinit var cooldownText: TextView

    private var selectedMinutes = 25
    private var active = false
    private val handler = Handler(Looper.getMainLooper())

    private val ticker = object : Runnable {
        override fun run() {
            Ui.bg({ RustCore.call("focus.status") }) { st -> handleStatus(st) }
            handler.postDelayed(this, if (active) 1000L else 10_000L)
        }
    }

    override fun onCreateView(
        inflater: LayoutInflater, container: ViewGroup?, savedInstanceState: Bundle?
    ): View = inflater.inflate(R.layout.fragment_focus, container, false)

    override fun onViewCreated(view: View, savedInstanceState: Bundle?) {
        state = view.findViewById(R.id.focusState)
        timer = view.findViewById(R.id.timer)
        info = view.findViewById(R.id.sessionInfo)
        startBtn = view.findViewById(R.id.startBtn)
        abortBtn = view.findViewById(R.id.abortBtn)
        strictSwitch = view.findViewById(R.id.strictSwitch)
        statToday = view.findViewById(R.id.statToday)
        statWeek = view.findViewById(R.id.statWeek)
        statViolations = view.findViewById(R.id.statViolations)
        cooldownText = view.findViewById(R.id.cooldownText)

        val presets = mapOf(
            R.id.p15 to 15, R.id.p25 to 25, R.id.p45 to 45, R.id.p60 to 60
        )
        presets.forEach { (id, mins) ->
            view.findViewById<MaterialButton>(id).setOnClickListener {
                if (active) return@setOnClickListener
                selectedMinutes = mins
                timer.text = String.format(java.util.Locale.getDefault(), "%02d:00", mins)
                state.text = "Ready to focus"
            }
        }

        startBtn.setOnClickListener { start() }
        abortBtn.setOnClickListener { confirmAbort() }
    }

    override fun onResume() {
        super.onResume()
        refresh()
        handler.postDelayed(ticker, 500)
    }

    override fun onPause() {
        handler.removeCallbacks(ticker)
        super.onPause()
    }

    fun refresh() {
        Ui.bg({ RustCore.call("focus.status") }) { handleStatus(it) }
        Ui.bg({ RustCore.call("stats.overview") }) { ov ->
            if (view == null) return@bg
            statToday.text = "${ov.optLong("focus_min_today", 0)} min\ntoday"
            statWeek.text = "${ov.optLong("focus_min_week", 0)} min\nthis week"
            statViolations.text = "${ov.optLong("violations_today", 0)}\ndistractions"
        }
    }

    private fun handleStatus(st: JSONObject) {
        if (view == null) return
        if (st.optBoolean("active", false)) {
            active = true
            val remaining = st.optLong("remaining_secs", 0)
            timer.text = String.format(
                java.util.Locale.getDefault(), "%02d:%02d", remaining / 60, remaining % 60
            )
            state.text = "Focusing… stay strong"
            startBtn.visibility = View.GONE
            abortBtn.visibility = View.VISIBLE
            info.text = "Open apps on your blocklist will be blocked and cost XP."
            cooldownText.visibility = View.GONE
        } else if (st.has("completed")) {
            active = false
            state.text = if (st.optBoolean("completed", false))
                "Session complete 🎉 +${st.optLong("xp_gained", 0)} XP"
            else "Session ended"
            timer.text = String.format(
                java.util.Locale.getDefault(), "%02d:00", selectedMinutes
            )
            startBtn.visibility = View.VISIBLE
            abortBtn.visibility = View.GONE
            info.text = "${st.optLong("focus_minutes", 0)} focused minutes • " +
                "${st.optLong("violations", 0)} distraction(s)"
            refresh()
        } else {
            active = false
            val canStart = st.optBoolean("can_start", true)
            val cd = st.optLong("cooldown_remaining_secs", 0)
            startBtn.isEnabled = canStart
            abortBtn.visibility = View.GONE
            if (!canStart && cd > 0) {
                state.text = "Cooldown"
                cooldownText.visibility = View.VISIBLE
                cooldownText.text =
                    "Rest for ${cd / 60}m ${cd % 60}s — after that you can focus again."
                startBtn.text = "Cooling down…"
            } else {
                state.text = "Ready to focus"
                cooldownText.visibility = View.GONE
                startBtn.text = "▶ Start focus session"
            }
            if (timer.text == "00:00") {
                timer.text = String.format(
                    java.util.Locale.getDefault(), "%02d:00", selectedMinutes
                )
            }
        }
    }

    private fun start() {
        startBtn.isEnabled = false
        Ui.bg({
            RustCore.call(
                "focus.start",
                JSONObject().put("minutes", selectedMinutes).put("strict", strictSwitch.isChecked)
            )
        }) { res ->
            if (view == null) return@bg
            if (res.optBoolean("ok", false)) {
                active = true
                handleStatus(res)
                (activity as? MainActivity)?.startService(
                    android.content.Intent(requireContext(), MonitorService::class.java)
                )
            } else {
                startBtn.isEnabled = true
                state.text = res.optString("error", "Could not start")
            }
            Ui.bg({ RustCore.call("stats.overview") }) { ov ->
                if (view == null) return@bg
                statToday.text = "${ov.optLong("focus_min_today", 0)} min\ntoday"
                statWeek.text = "${ov.optLong("focus_min_week", 0)} min\nthis week"
                statViolations.text = "${ov.optLong("violations_today", 0)}\ndistractions"
            }
        }
    }

    private fun confirmAbort() {
        com.google.android.material.dialog.MaterialAlertDialogBuilder(requireContext())
            .setTitle("Quit this session?")
            .setMessage(
                "This is a strict session. Quitting now costs 15 XP and starts a " +
                    "10-minute cooldown. Your focused time so far is kept."
            )
            .setPositiveButton("Quit anyway") { _, _ ->
                Ui.bg({ RustCore.call("focus.abort", JSONObject().put("force", true)) }) {
                    active = false
                    refresh()
                }
            }
            .setNegativeButton("Keep focusing", null)
            .show()
    }
}
