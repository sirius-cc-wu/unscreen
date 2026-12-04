package com.unscreen

import android.graphics.Color
import android.graphics.drawable.GradientDrawable
import android.os.Bundle
import android.util.TypedValue
import android.view.Gravity
import android.view.WindowManager
import android.widget.Button
import android.widget.LinearLayout
import android.widget.TextView
import androidx.activity.OnBackPressedCallback
import androidx.appcompat.app.AppCompatActivity

class WakeupAlarmActivity : AppCompatActivity() {
    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)

        if (!WakeupAlarmService.isRinging()) {
            finish()
            return
        }

        WakeupAlarmService.registerActivity(this)

        setShowWhenLocked(true)
        setTurnScreenOn(true)
        window.addFlags(WindowManager.LayoutParams.FLAG_KEEP_SCREEN_ON)

        onBackPressedDispatcher.addCallback(
            this,
            object : OnBackPressedCallback(true) {
                override fun handleOnBackPressed() {
                    // Back navigation is disabled while an active wake-up alarm is ringing.
                }
            }
        )

        val density = resources.displayMetrics.density
        val padH = (24 * density).toInt()
        val padV = (48 * density).toInt()

        val root = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            gravity = Gravity.CENTER
            setBackgroundColor(Color.BLACK)
            setPadding(padH, padV, padH, padV)
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.MATCH_PARENT,
                LinearLayout.LayoutParams.MATCH_PARENT
            )
        }

        val statusView = TextView(this).apply {
            text = "Focus Complete"
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 28f)
            gravity = Gravity.CENTER
            layoutParams = LinearLayout.LayoutParams(
                LinearLayout.LayoutParams.WRAP_CONTENT,
                LinearLayout.LayoutParams.WRAP_CONTENT
            ).apply {
                bottomMargin = (40 * density).toInt()
            }
        }

        val stopButtonBackground = GradientDrawable().apply {
            setColor(Color.BLACK)
            setStroke((1 * density).toInt().coerceAtLeast(1), Color.parseColor("#444444"))
            cornerRadius = 24 * density
        }

        val stopButton = Button(this).apply {
            text = "Stop"
            isAllCaps = false
            setTextColor(Color.WHITE)
            setTextSize(TypedValue.COMPLEX_UNIT_SP, 20f)
            background = stopButtonBackground
            setPadding((40 * density).toInt(), (14 * density).toInt(), (40 * density).toInt(), (14 * density).toInt())
            setOnClickListener {
                WakeupAlarmService.stop(this@WakeupAlarmActivity)
            }
        }

        root.addView(statusView)
        root.addView(stopButton)
        setContentView(root)
    }

    override fun onResume() {
        super.onResume()
        if (!WakeupAlarmService.isRinging()) {
            finish()
            return
        }
    }

    override fun onDestroy() {
        WakeupAlarmService.unregisterActivity(this)
        super.onDestroy()
    }
}
