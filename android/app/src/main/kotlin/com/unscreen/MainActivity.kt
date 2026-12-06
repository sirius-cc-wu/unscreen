package com.unscreen

import android.content.Intent
import android.os.Bundle
import android.webkit.WebView
import androidx.activity.result.contract.ActivityResultContracts
import dev.dioxus.main.WryActivity

class MainActivity : WryActivity() {
    companion object {
        @JvmField @Volatile var IS_FOREGROUNDED: Boolean = false
        @Volatile private var processCreated: Boolean = false
    }

    private var webViewRef: WebView? = null

    private external fun nativeSetForeground(foreground: Boolean)
    private external fun nativeOnHomePressed()
    private external fun nativeOnBackPressed()

    private val requestPermissionLauncher = registerForActivityResult(
        ActivityResultContracts.RequestPermission()
    ) { _ -> }

    override fun onCreate(savedInstanceState: Bundle?) {
        if (processCreated) {
            android.util.Log.i("Unscreen", "R6_RESTART")
            val intent = packageManager.getLaunchIntentForPackage(packageName)
            intent?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TASK)
            intent?.let(::startActivity)
            android.os.Process.killProcess(android.os.Process.myPid())
            return
        }
        processCreated = true
        super.onCreate(savedInstanceState)

        if (android.os.Build.VERSION.SDK_INT >= android.os.Build.VERSION_CODES.TIRAMISU) {
            requestPermissionLauncher.launch(android.Manifest.permission.POST_NOTIFICATIONS)
        }
    }

    override fun onWebViewCreate(webView: WebView) {
        super.onWebViewCreate(webView)
        webViewRef = webView
        if (!IS_FOREGROUNDED) {
            webView.onPause()
        }
    }

    override fun onResume() {
        IS_FOREGROUNDED = true
        nativeSetForeground(true)
        super.onResume()
        webViewRef?.onResume()
        if (WakeupAlarmService.isRinging()) {
            val alarmIntent = Intent(this, WakeupAlarmActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
            }
            startActivity(alarmIntent)
        }
    }

    override fun onPause() {
        IS_FOREGROUNDED = false
        nativeSetForeground(false)
        // WryActivity.onPause() must dispatch Event::Suspended before pausing Chromium via
        // webViewRef?.onPause() (mirroring onResume()).
        super.onPause()
        webViewRef?.onPause()
    }

    override fun onNewIntent(intent: Intent) {
        super.onNewIntent(intent)
        setIntent(intent)
        nativeOnHomePressed()
    }

    @Suppress("DEPRECATION")
    override fun onBackPressed() {
        nativeOnBackPressed()
    }

    override fun onDestroy() {
        super.onDestroy()
        if (isFinishing) {
            android.os.Process.killProcess(android.os.Process.myPid())
        }
    }
}
