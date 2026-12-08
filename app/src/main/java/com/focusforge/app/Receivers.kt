package com.focusforge.app

import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent

class ReminderReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        val id = intent.getIntExtra("task_id", 0)
        val title = intent.getStringExtra("title") ?: "Task due"
        NotifHelper.notifyTaskDue(context, id, title)
        NotifHelper.scheduleTaskReminders(context)
    }
}

class BootReceiver : BroadcastReceiver() {
    override fun onReceive(context: Context, intent: Intent) {
        if (intent.action == Intent.ACTION_BOOT_COMPLETED) {
            NotifHelper.scheduleTaskReminders(context)
        }
    }
}
