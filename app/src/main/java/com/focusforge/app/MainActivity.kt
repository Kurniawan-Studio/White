package com.focusforge.app

import android.content.Intent
import android.os.Bundle
import android.view.View
import android.widget.TextView
import androidx.appcompat.app.AppCompatActivity
import androidx.fragment.app.Fragment
import com.google.android.material.bottomnavigation.BottomNavigationView

class MainActivity : AppCompatActivity() {

    private val fragments = HashMap<Int, Fragment>()

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        // Guard: never enter the app locked.
        Ui.bg({ RustCore.call("account.status") }) { res ->
            if (!res.optBoolean("unlocked", false)) {
                startActivity(Intent(this, AuthActivity::class.java))
                finish()
            }
        }

        setContentView(R.layout.activity_main)
        val nav = findViewById<BottomNavigationView>(R.id.bottomNav)

        nav.setOnItemSelectedListener { item ->
            when (item.itemId) {
                R.id.nav_home -> show(R.id.nav_home) { HomeFragment() }
                R.id.nav_tasks -> show(R.id.nav_tasks) { TasksFragment() }
                R.id.nav_focus -> show(R.id.nav_focus) { FocusFragment() }
                R.id.nav_stats -> show(R.id.nav_stats) { StatsFragment() }
                R.id.nav_more -> show(R.id.nav_more) { MoreFragment() }
            }
            true
        }
        if (savedInstanceState == null) {
            nav.selectedItemId = R.id.nav_home
        }

        NotifHelper.scheduleTaskReminders(this)
        startService(Intent(this, MonitorService::class.java))
    }

    private fun show(id: Int, create: () -> Fragment) {
        val tx = supportFragmentManager.beginTransaction()
        fragments.values.forEach { tx.hide(it) }
        val f = fragments.getOrPut(id) { create() }
        if (!f.isAdded) tx.add(R.id.container, f, id.toString())
        else tx.show(f)
        tx.commit()
    }

    /** Refresh whatever dashboard-ish screen is currently visible. */
    fun refreshVisible() {
        fragments.values.forEach {
            when (it) {
                is HomeFragment -> if (it.isAdded) it.refresh()
                is TasksFragment -> if (it.isAdded) it.refresh()
                is FocusFragment -> if (it.isAdded) it.refresh()
                is StatsFragment -> if (it.isAdded) it.refresh()
                is MoreFragment -> if (it.isAdded) it.refresh()
            }
        }
    }

    /** Create or edit a task with a full deadline + priority + reminder. */
    fun showTaskDialog(existing: org.json.JSONObject? = null) {
        val v = layoutInflater.inflate(R.layout.dialog_task, null)
        val titleInput = v.findViewById<com.google.android.material.textfield.TextInputEditText>(R.id.taskTitle)
        val notesInput = v.findViewById<com.google.android.material.textfield.TextInputEditText>(R.id.taskNotes)
        val prioGroup = v.findViewById<android.widget.RadioGroup>(R.id.priorityGroup)
        val pickDate = v.findViewById<com.google.android.material.button.MaterialButton>(R.id.pickDate)
        val pickTime = v.findViewById<com.google.android.material.button.MaterialButton>(R.id.pickTime)
        val reminder = v.findViewById<com.google.android.material.switchmaterial.SwitchMaterial>(R.id.reminderSwitch)
        val err = v.findViewById<TextView>(R.id.dialogError)
        val save = v.findViewById<com.google.android.material.button.MaterialButton>(R.id.saveTask)

        val cal = java.util.Calendar.getInstance()
        var hasDate = false
        var hour = cal.get(java.util.Calendar.HOUR_OF_DAY)
        var minute = 0

        if (existing != null) {
            titleInput.setText(existing.optString("title"))
            notesInput.setText(existing.optString("notes"))
            when (existing.optInt("priority", 2)) {
                3 -> prioGroup.check(R.id.prioHigh)
                1 -> prioGroup.check(R.id.prioLow)
                else -> prioGroup.check(R.id.prioMid)
            }
            val due = existing.optLong("due_at", 0)
            if (due > 0) {
                hasDate = true
                cal.timeInMillis = due * 1000
                hour = cal.get(java.util.Calendar.HOUR_OF_DAY)
                minute = cal.get(java.util.Calendar.MINUTE)
                pickDate.text = "Date: " + fmtDate(cal)
                pickTime.text = "Time: " + fmtTime(hour, minute)
                reminder.isChecked = existing.optLong("reminder_at", 0) > 0
            }
            save.text = "Update task"
        }

        pickDate.setOnClickListener {
            val dp = android.app.DatePickerDialog(
                this,
                { _, y, m, d ->
                    cal.set(java.util.Calendar.YEAR, y)
                    cal.set(java.util.Calendar.MONTH, m)
                    cal.set(java.util.Calendar.DAY_OF_MONTH, d)
                    hasDate = true
                    pickDate.text = "Date: " + fmtDate(cal)
                },
                cal.get(java.util.Calendar.YEAR),
                cal.get(java.util.Calendar.MONTH),
                cal.get(java.util.Calendar.DAY_OF_MONTH)
            )
            dp.show()
        }
        pickTime.setOnClickListener {
            android.app.TimePickerDialog(this, { _, h, m ->
                hour = h; minute = m
                pickTime.text = "Time: " + fmtTime(h, m)
            }, hour, minute, true).show()
        }

        save.setOnClickListener {
            val t = titleInput.text?.toString()?.trim() ?: ""
            if (t.isEmpty()) {
                err.text = "Please enter what needs to be done."
                err.visibility = View.VISIBLE
                return@setOnClickListener
            }
            err.visibility = View.GONE
            save.isEnabled = false

            val dueAt = if (hasDate) {
                cal.set(java.util.Calendar.HOUR_OF_DAY, hour)
                cal.set(java.util.Calendar.MINUTE, minute)
                cal.set(java.util.Calendar.SECOND, 0)
                cal.timeInMillis / 1000
            } else 0L

            val prio = when (prioGroup.checkedRadioButtonId) {
                R.id.prioHigh -> 3
                R.id.prioLow -> 1
                else -> 2
            }
            val reminderAt = if (reminder.isChecked && dueAt > 0) dueAt - 1800 else 0L

            val args = org.json.JSONObject()
                .put("title", t)
                .put("notes", notesInput.text?.toString() ?: "")
                .put("due_at", dueAt)
                .put("priority", prio)
                .put("reminder_at", reminderAt)
            if (existing != null) args.put("id", existing.optLong("id"))

            Ui.bg({
                RustCore.call(if (existing == null) "tasks.create" else "tasks.update", args)
            }) { res ->
                if (res.optBoolean("ok", false)) {
                    NotifHelper.scheduleTaskReminders(this)
                    refreshVisible()
                    dialogTask?.dismiss()
                } else {
                    save.isEnabled = true
                    err.text = res.optString("error", "Could not save the task.")
                    err.visibility = View.VISIBLE
                }
            }
        }

        dialogTask = com.google.android.material.dialog.MaterialAlertDialogBuilder(this)
            .setTitle(if (existing == null) "New task" else "Edit task")
            .setView(v)
            .setNegativeButton("Cancel", null)
            .create()
        dialogTask?.show()
    }

    private var dialogTask: android.app.Dialog? = null

    private fun fmtDate(cal: java.util.Calendar): String =
        java.text.SimpleDateFormat("d MMM yyyy", java.util.Locale.getDefault()).format(cal.time)

    private fun fmtTime(h: Int, m: Int): String = String.format(java.util.Locale.getDefault(), "%02d:%02d", h, m)

    override fun onDestroy() {
        if (isFinishing) {
            stopService(Intent(this, MonitorService::class.java))
        }
        super.onDestroy()
    }
}
