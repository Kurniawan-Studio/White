package com.focusforge.app

import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.TextView
import androidx.fragment.app.Fragment
import androidx.recyclerview.widget.LinearLayoutManager
import androidx.recyclerview.widget.RecyclerView
import com.google.android.material.floatingactionbutton.FloatingActionButton
import org.json.JSONArray
import org.json.JSONObject

class TasksFragment : Fragment() {

    private lateinit var list: RecyclerView
    private lateinit var empty: TextView
    private lateinit var banner: TextView
    private lateinit var adapter: TaskAdapter
    private val data = ArrayList<JSONObject>()
    private val handler = Handler(Looper.getMainLooper())

    private val ticker = object : Runnable {
        override fun run() {
            adapter.notifyDataSetChanged()
            handler.postDelayed(this, 30_000)
        }
    }

    override fun onCreateView(
        inflater: LayoutInflater, container: ViewGroup?, savedInstanceState: Bundle?
    ): View = inflater.inflate(R.layout.fragment_tasks, container, false)

    override fun onViewCreated(view: View, savedInstanceState: Bundle?) {
        list = view.findViewById(R.id.taskList)
        empty = view.findViewById(R.id.empty)
        banner = view.findViewById(R.id.overdueBanner)
        adapter = TaskAdapter(
            data,
            onComplete = { t -> complete(t) },
            onTap = { t -> (activity as? MainActivity)?.showTaskDialog(t) },
            onLongPress = { t -> options(t) }
        )
        list.layoutManager = LinearLayoutManager(requireContext())
        list.adapter = adapter
        view.findViewById<FloatingActionButton>(R.id.addFab).setOnClickListener {
            (activity as? MainActivity)?.showTaskDialog()
        }
    }

    override fun onResume() {
        super.onResume()
        refresh()
        handler.postDelayed(ticker, 30_000)
    }

    override fun onPause() {
        handler.removeCallbacks(ticker)
        super.onPause()
    }

    fun refresh() {
        Ui.bg({ RustCore.call("tasks.list", JSONObject().put("include_done", true)) }) { res ->
            if (view == null) return@bg
            data.clear()
            val arr = res.optJSONArray("tasks") ?: JSONArray()
            var overdue = 0
            val now = System.currentTimeMillis() / 1000
            for (i in 0 until arr.length()) {
                val t = arr.getJSONObject(i)
                data.add(t)
                if (t.optString("status") == "open" &&
                    t.optLong("due_at", 0) in 1 until now
                ) overdue++
            }
            adapter.notifyDataSetChanged()
            empty.visibility = if (data.isEmpty()) View.VISIBLE else View.GONE
            if (overdue > 0) {
                banner.visibility = View.VISIBLE
                banner.text = "⚠ $overdue overdue task${if (overdue == 1) "" else "s"} — finish the oldest first."
            } else {
                banner.visibility = View.GONE
            }
        }
    }

    private fun complete(t: JSONObject) {
        Ui.bg({ RustCore.call("tasks.complete", JSONObject().put("id", t.optLong("id"))) }) { res ->
            if (!res.optBoolean("ok", false)) return@bg
            val ach = res.optJSONArray("achievements") ?: org.json.JSONArray()
            for (i in 0 until ach.length()) {
                val a = ach.getJSONObject(i)
                context?.let { NotifHelper.notifyAchievement(it, a.optString("title"), a.optString("desc")) }
            }
            NotifHelper.scheduleTaskReminders(requireContext())
            (activity as? MainActivity)?.refreshVisible()
            refresh()
        }
    }

    private fun options(t: JSONObject) {
        val done = t.optString("status") == "done"
        val items = if (done) arrayOf("Reopen task", "Delete task")
        else arrayOf("Edit task", "Delete task")
        com.google.android.material.dialog.MaterialAlertDialogBuilder(requireContext())
            .setTitle(t.optString("title"))
            .setItems(items) { _, which ->
                when (items[which]) {
                    "Edit task" -> (activity as? MainActivity)?.showTaskDialog(t)
                    "Reopen task" -> Ui.bg({
                        RustCore.call("tasks.reopen", JSONObject().put("id", t.optLong("id")))
                    }) { refresh() }
                    "Delete task" -> Ui.bg({
                        RustCore.call("tasks.delete", JSONObject().put("id", t.optLong("id")))
                    }) {
                        NotifHelper.scheduleTaskReminders(requireContext())
                        refresh()
                    }
                }
            }
            .setNegativeButton("Cancel", null)
            .show()
    }
}
