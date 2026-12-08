package com.focusforge.app

import android.os.Bundle
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.TextView
import androidx.fragment.app.Fragment
import org.json.JSONObject

class StatsFragment : Fragment() {

    private lateinit var scoreValue: TextView
    private lateinit var scoreNote: TextView
    private lateinit var tileFocus: TextView
    private lateinit var tileScreen: TextView
    private lateinit var tileTasks: TextView
    private lateinit var tileViolations: TextView
    private lateinit var chart: BarChartView
    private lateinit var topApps: LinearLayout

    override fun onCreateView(
        inflater: LayoutInflater, container: ViewGroup?, savedInstanceState: Bundle?
    ): View = inflater.inflate(R.layout.fragment_stats, container, false)

    override fun onViewCreated(view: View, savedInstanceState: Bundle?) {
        scoreValue = view.findViewById(R.id.scoreValue)
        scoreNote = view.findViewById(R.id.scoreNote)
        tileFocus = view.findViewById(R.id.tileFocus)
        tileScreen = view.findViewById(R.id.tileScreen)
        tileTasks = view.findViewById(R.id.tileTasks)
        tileViolations = view.findViewById(R.id.tileViolations)
        chart = view.findViewById(R.id.chart)
        topApps = view.findViewById(R.id.topApps)
    }

    override fun onResume() {
        super.onResume()
        refresh()
    }

    fun refresh() {
        Ui.bg({ RustCore.call("stats.overview") }) { ov ->
            if (view == null) return@bg
            val score = ov.optLong("productivity_score", 0)
            scoreValue.text = score.toString()
            scoreNote.text = when {
                score >= 80 -> "Excellent — you're dominating today."
                score >= 60 -> "Good day. One more push to make it great."
                score >= 40 -> "Decent start. Focus sessions lift this fast."
                else -> "Slow day — do one task or one focus session now."
            }
            tileFocus.text = "${ov.optLong("focus_min_today", 0)} min"
            tileScreen.text = "${ov.optLong("screen_min_today", 0)} min"
            tileTasks.text = ov.optLong("tasks_done_today", 0).toString()
            tileViolations.text = ov.optLong("violations_today", 0).toString()

            val days = ArrayList<BarChartView.Day>()
            val arr = ov.optJSONArray("last7") ?: return@bg
            val labels = arrayOf("M", "T", "W", "T", "F", "S", "S")
            for (i in 0 until arr.length()) {
                val d = arr.getJSONObject(i)
                val date = d.optString("date", "")
                val cal = java.text.SimpleDateFormat("yyyy-MM-dd", java.util.Locale.US)
                    .parse(date)
                val dow = cal?.let {
                    val c = java.util.Calendar.getInstance().apply { time = it }
                    c.get(java.util.Calendar.DAY_OF_WEEK)
                } ?: 1
                days.add(
                    BarChartView.Day(
                        labels[dow - 1],
                        d.optInt("focus_min", 0),
                        d.optInt("screen_min", 0)
                    )
                )
            }
            chart.setData(days)
        }

        Ui.bg({ RustCore.call("stats.screen", JSONObject().put("range", "week")) }) { s ->
            if (view == null) return@bg
            topApps.removeAllViews()
            val arr = s.optJSONArray("apps") ?: return@bg
            val total = s.optLong("total_minutes", 0)
            for (i in 0 until arr.length()) {
                val a = arr.getJSONObject(i)
                val pkg = a.optString("pkg")
                val mins = a.optLong("minutes", 0)
                val row = layoutInflater.inflate(R.layout.item_app, topApps, false)
                row.findViewById<TextView>(R.id.appName).text = friendlyName(pkg)
                row.findViewById<TextView>(R.id.appTime).text =
                    if (total > 0) "$mins min • ${(mins * 100 / total)}%" else "$mins min"
                topApps.addView(row)
            }
            if (arr.length() == 0) {
                val row = layoutInflater.inflate(R.layout.item_app, topApps, false)
                row.findViewById<TextView>(R.id.appName).text = "No screen-time data yet"
                row.findViewById<TextView>(R.id.appTime).text =
                    "Grant Usage Access in Settings → focus mode needs it"
                topApps.addView(row)
            }
        }
    }

    private fun friendlyName(pkg: String): String = try {
        val ai = requireContext().packageManager.getApplicationInfo(pkg, 0)
        requireContext().packageManager.getApplicationLabel(ai).toString()
    } catch (_: Throwable) {
        pkg
    }
}
