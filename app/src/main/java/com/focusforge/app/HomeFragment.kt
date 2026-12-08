package com.focusforge.app

import android.os.Bundle
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.LinearLayout
import android.widget.ProgressBar
import android.widget.TextView
import androidx.fragment.app.Fragment
import com.google.android.material.progressindicator.LinearProgressIndicator

class HomeFragment : Fragment() {

    private lateinit var levelBadge: TextView
    private lateinit var username: TextView
    private lateinit var levelLabel: TextView
    private lateinit var xpBar: LinearProgressIndicator
    private lateinit var xpLabel: TextView
    private lateinit var streak: TextView
    private lateinit var score: TextView
    private lateinit var achCount: TextView
    private lateinit var missionsContainer: LinearLayout
    private lateinit var recsContainer: LinearLayout

    override fun onCreateView(
        inflater: LayoutInflater, container: ViewGroup?, savedInstanceState: Bundle?
    ): View = inflater.inflate(R.layout.fragment_home, container, false)

    override fun onViewCreated(view: View, savedInstanceState: Bundle?) {
        levelBadge = view.findViewById(R.id.levelBadge)
        username = view.findViewById(R.id.username)
        levelLabel = view.findViewById(R.id.levelLabel)
        xpBar = view.findViewById(R.id.xpBar)
        xpLabel = view.findViewById(R.id.xpLabel)
        streak = view.findViewById(R.id.streak)
        score = view.findViewById(R.id.score)
        achCount = view.findViewById(R.id.achCount)
        missionsContainer = view.findViewById(R.id.missionsContainer)
        recsContainer = view.findViewById(R.id.recsContainer)

        view.findViewById<View>(R.id.addTaskBtn).setOnClickListener {
            (activity as? MainActivity)?.let { it.showTaskDialog() }
        }
        view.findViewById<View>(R.id.startFocusBtn).setOnClickListener {
            (activity as? MainActivity)?.let { m ->
                m.findViewById<com.google.android.material.bottomnavigation.BottomNavigationView>(
                    R.id.bottomNav
                )?.selectedItemId = R.id.nav_focus
            }
        }
    }

    override fun onResume() {
        super.onResume()
        refresh()
    }

    fun refresh() {
        Ui.bg({ RustCore.call("gamification.profile") }) { p ->
            if (view == null) return@bg
            levelBadge.text = p.optLong("level", 1).toString()
            username.text = p.optString("username", "—")
            levelLabel.text = "Level ${p.optLong("level", 1)}"
            val into = p.optLong("xp_into_level", 0)
            val need = p.optLong("xp_needed", 100).coerceAtLeast(1)
            xpBar.max = need.toInt()
            xpBar.progress = into.toInt()
            xpLabel.text = "$into / $need XP to next level"
            streak.text = "🔥 ${p.optLong("streak", 0)} day streak"
            score.text = "⭐ ${p.optLong("productivity_score", 0)}/100 today"
            achCount.text =
                "🏅 ${p.optLong("achievements_unlocked", 0)}/${p.optLong("achievements_total", 0)}"
        }

        Ui.bg({ RustCore.call("gamification.missions") }) { m ->
            if (view == null) return@bg
            missionsContainer.removeAllViews()
            val arr = m.optJSONArray("missions") ?: return@bg
            for (i in 0 until arr.length()) {
                val item = arr.getJSONObject(i)
                val v = layoutInflater.inflate(R.layout.item_mission, missionsContainer, false)
                v.findViewById<TextView>(R.id.missionTitle).text = item.optString("title")
                val prog = item.optLong("progress", 0)
                val target = item.optLong("target", 1).coerceAtLeast(1)
                v.findViewById<TextView>(R.id.missionStatus).text =
                    if (item.optBoolean("done", false)) "✓ done +${item.optLong("reward", 0)} XP"
                    else "$prog/$target • +${item.optLong("reward", 0)} XP"
                val bar = v.findViewById<LinearProgressIndicator>(R.id.missionBar)
                bar.max = target.toInt()
                bar.progress = prog.toInt()
                if (item.optBoolean("done", false)) bar.setIndicatorColor(
                    resources.getColor(R.color.good, null)
                )
                missionsContainer.addView(v)
            }
        }

        Ui.bg({ RustCore.call("recommend.list") }) { r ->
            if (view == null) return@bg
            recsContainer.removeAllViews()
            val arr = r.optJSONArray("recommendations") ?: return@bg
            for (i in 0 until arr.length()) {
                val item = arr.getJSONObject(i)
                val v = layoutInflater.inflate(R.layout.item_recommend, recsContainer, false)
                v.findViewById<TextView>(R.id.recTitle).text = item.optString("title")
                v.findViewById<TextView>(R.id.recDetail).text = item.optString("detail")
                v.setOnClickListener {
                    when (item.optString("action")) {
                        "tasks" -> selectTab(R.id.nav_tasks)
                        "focus" -> selectTab(R.id.nav_focus)
                        "strict" -> selectTab(R.id.nav_more)
                    }
                }
                recsContainer.addView(v)
            }
        }
    }

    private fun selectTab(id: Int) {
        activity?.findViewById<com.google.android.material.bottomnavigation.BottomNavigationView>(
            R.id.bottomNav
        )?.selectedItemId = id
    }
}
