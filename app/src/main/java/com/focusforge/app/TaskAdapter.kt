package com.focusforge.app

import android.graphics.Paint
import android.view.LayoutInflater
import android.view.View
import android.view.ViewGroup
import android.widget.ImageButton
import android.widget.TextView
import androidx.recyclerview.widget.RecyclerView
import org.json.JSONObject

class TaskAdapter(
    private val data: List<JSONObject>,
    private val onComplete: (JSONObject) -> Unit,
    private val onTap: (JSONObject) -> Unit,
    private val onLongPress: (JSONObject) -> Unit
) : RecyclerView.Adapter<TaskAdapter.VH>() {

    class VH(v: View) : RecyclerView.ViewHolder(v) {
        val title: TextView = v.findViewById(R.id.taskTitle)
        val meta: TextView = v.findViewById(R.id.taskMeta)
        val prio: View = v.findViewById(R.id.prioBar)
        val complete: ImageButton = v.findViewById(R.id.completeBtn)
    }

    override fun onCreateViewHolder(parent: ViewGroup, viewType: Int): VH =
        VH(LayoutInflater.from(parent.context).inflate(R.layout.item_task, parent, false))

    override fun getItemCount(): Int = data.size

    override fun onBindViewHolder(holder: VH, position: Int) {
        val t = data[position]
        val done = t.optString("status") == "done"
        val ctx = holder.itemView.context

        holder.title.text = t.optString("title")
        holder.meta.text = meta(t, done)

        // Priority colour bar
        val color = when (t.optInt("priority", 2)) {
            3 -> R.color.priority_high
            1 -> R.color.priority_low
            else -> R.color.priority_mid
        }
        holder.prio.setBackgroundColor(ctx.resources.getColor(color, null))

        if (done) {
            holder.title.paintFlags = holder.title.paintFlags or Paint.STRIKE_THRU_TEXT_FLAG
            holder.title.alpha = 0.5f
            holder.meta.alpha = 0.5f
            holder.complete.alpha = 1f
            holder.complete.setImageResource(R.drawable.circle_check_filled)
        } else {
            holder.title.paintFlags = holder.title.paintFlags and Paint.STRIKE_THRU_TEXT_FLAG.inv()
            holder.title.alpha = 1f
            holder.meta.alpha = 1f
            holder.complete.setImageResource(R.drawable.circle_check)
        }

        holder.complete.setOnClickListener { if (!done) onComplete(t) }
        holder.itemView.setOnClickListener { onTap(t) }
        holder.itemView.setOnLongClickListener { onLongPress(t); true }
    }

    private fun meta(t: JSONObject, done: Boolean): String {
        if (done) return "Completed ✓"
        val due = t.optLong("due_at", 0)
        if (due <= 0) return "No deadline"
        val now = System.currentTimeMillis() / 1000
        val diff = due - now
        return if (diff < 0) "OVERDUE by ${durations(-diff)}" else "Due in ${durations(diff)}"
    }

    private fun durations(secs: Long): String {
        val d = secs / 86400
        val h = (secs % 86400) / 3600
        val m = (secs % 3600) / 60
        return when {
            d > 0 -> "${d}d ${h}h"
            h > 0 -> "${h}h ${m}m"
            m > 0 -> "${m}m"
            else -> "<1m"
        }
    }
}
