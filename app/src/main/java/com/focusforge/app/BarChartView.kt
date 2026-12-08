package com.focusforge.app

import android.content.Context
import android.graphics.Canvas
import android.graphics.Paint
import android.util.AttributeSet
import android.view.View
import kotlin.math.max

/**
 * Tiny dependency-free bar chart: for each of the last 7 days it draws
 * focus minutes (brand) next to screen minutes (muted).
 */
class BarChartView @JvmOverloads constructor(
    context: Context, attrs: AttributeSet? = null
) : View(context, attrs) {

    data class Day(val label: String, val focus: Int, val screen: Int)

    private var data: List<Day> = emptyList()

    private val focusPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = context.resources.getColor(R.color.brand, null)
    }
    private val screenPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = context.resources.getColor(R.color.divider, null)
    }
    private val textPaint = Paint(Paint.ANTI_ALIAS_FLAG).apply {
        color = context.resources.getColor(R.color.text_secondary, null)
        textSize = 30f
        textAlign = Paint.Align.CENTER
    }

    fun setData(days: List<Day>) {
        data = days
        invalidate()
    }

    override fun onDraw(canvas: Canvas) {
        super.onDraw(canvas)
        if (data.isEmpty()) return
        val w = width.toFloat()
        val h = height.toFloat()
        val labelSpace = 46f
        val chartH = h - labelSpace
        val slot = w / data.size
        val barW = slot * 0.26f
        val maxV = max(
            1f,
            data.maxOf { max(it.focus.toFloat(), it.screen.toFloat()) }
        )

        data.forEachIndexed { i, d ->
            val cx = slot * i + slot / 2f
            val fh = (d.focus / maxV) * (chartH - 20f)
            val sh = (d.screen / maxV) * (chartH - 20f)
            canvas.drawRoundRect(
                cx - barW - 4f, chartH - fh, cx - 4f, chartH, 8f, 8f, focusPaint
            )
            canvas.drawRoundRect(
                cx + 4f, chartH - sh, cx + barW + 4f, chartH, 8f, 8f, screenPaint
            )
            canvas.drawText(d.label, cx, h - 8f, textPaint)
        }
    }
}
