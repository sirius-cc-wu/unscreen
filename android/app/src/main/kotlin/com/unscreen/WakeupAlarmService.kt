package com.unscreen

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.PendingIntent
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.media.AudioAttributes
import android.media.AudioFocusRequest
import android.media.AudioManager
import android.media.MediaPlayer
import android.media.RingtoneManager
import android.os.Build
import android.os.Handler
import android.os.IBinder
import android.os.Looper
import android.os.PowerManager
import android.os.VibrationAttributes
import android.os.VibrationEffect
import android.os.Vibrator
import android.os.VibratorManager
import androidx.core.app.NotificationCompat
import androidx.core.app.ServiceCompat
import java.lang.ref.WeakReference

class WakeupAlarmService : Service() {
    companion object {
        const val ACTION_START_WAKEUP_ALARM = "com.unscreen.ACTION_START_WAKEUP_ALARM"
        const val EXTRA_SESSION_ID = "session_id"
        const val EXTRA_STARTED_AS_FOREGROUND = "started_as_foreground"
        const val WAKEUP_CHANNEL_ID = "unscreen_wakeup_alarm_channel_v1"
        const val WAKEUP_NOTIFICATION_ID = 1002
        const val WAKEUP_STOP_REQUEST_CODE = 1003
        const val WAKEUP_FULLSCREEN_REQUEST_CODE = 1005

        private const val AUTO_SILENCE_MS = 300_000L
        private const val WAKELOCK_TIMEOUT_MS = 310_000L

        @JvmField @Volatile var activeSessionId: Long = -1L
        @JvmField @Volatile var lastStoppedSessionId: Long = -1L

        @Volatile private var activeActivityRef: WeakReference<WakeupAlarmActivity>? = null
        @Volatile private var activeServiceRef: WeakReference<WakeupAlarmService>? = null

        @JvmStatic
        fun isRinging(): Boolean = activeSessionId != -1L

        @JvmStatic
        fun registerActivity(activity: WakeupAlarmActivity) {
            activeActivityRef = WeakReference(activity)
        }

        @JvmStatic
        fun unregisterActivity(activity: WakeupAlarmActivity) {
            if (activeActivityRef?.get() === activity) {
                activeActivityRef = null
            }
        }

        @JvmStatic
        fun stop(context: Context) {
            val runningService = activeServiceRef?.get()
            if (runningService != null) {
                runningService.releaseResourcesAndStop(postFallbackCompletionNotification = false)
                return
            }

            val stoppingId = activeSessionId
            if (stoppingId != -1L) {
                lastStoppedSessionId = stoppingId
                activeSessionId = -1L
            }

            val notificationManager =
                context.getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
            notificationManager?.cancel(WAKEUP_NOTIFICATION_ID)

            activeActivityRef?.get()?.let { activity ->
                if (!activity.isFinishing && !activity.isDestroyed) {
                    activity.finish()
                }
            }
            activeActivityRef = null

            context.applicationContext.stopService(Intent(context, WakeupAlarmService::class.java))
        }
    }

    private var mediaPlayer: MediaPlayer? = null
    private var vibrator: Vibrator? = null
    private var audioFocusRequest: AudioFocusRequest? = null
    private var wakeLock: PowerManager.WakeLock? = null
    private val mainHandler = Handler(Looper.getMainLooper())
    private var autoSilenceRunnable: Runnable? = null

    override fun onCreate() {
        super.onCreate()
        activeServiceRef = WeakReference(this)
    }

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        val sessionId = intent?.getLongExtra(EXTRA_SESSION_ID, -1L) ?: -1L
        val startedAsForeground = intent?.getBooleanExtra(EXTRA_STARTED_AS_FOREGROUND, false) ?: false

        ensureWakeupChannel()

        // Step 1: Promote startForeground unconditionally first whenever started via startForegroundService.
        var step1PromotedSessionId: Long? = null
        var step1PromotedFullScreen = false
        if (startedAsForeground) {
            val isIdlePlaceholder =
                activeSessionId == -1L && (sessionId == -1L || sessionId == lastStoppedSessionId)
            val notifSessionId = if (isIdlePlaceholder) {
                -1L
            } else if (activeSessionId != -1L) {
                activeSessionId
            } else {
                sessionId
            }
            val includeFullScreen = !isIdlePlaceholder
            val notification = buildOngoingAlarmNotification(
                sessionId = notifSessionId,
                includeFullScreenIntent = includeFullScreen
            )
            ServiceCompat.startForeground(
                this,
                WAKEUP_NOTIFICATION_ID,
                notification,
                ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
            )
            step1PromotedSessionId = notifSessionId
            step1PromotedFullScreen = includeFullScreen
        }

        // Step 2: Reject missing or already-stopped session IDs cleanly.
        if (sessionId == -1L || sessionId == lastStoppedSessionId) {
            if (activeSessionId == -1L) {
                if (startedAsForeground) {
                    ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
                }
                stopSelf(startId)
            }
            return START_NOT_STICKY
        }

        // Step 3: Deduplicate duplicate start commands for the currently ringing session.
        if (sessionId == activeSessionId) {
            return START_NOT_STICKY
        }

        // Step 4: Transition to a genuinely new ringing session.
        if (activeSessionId != -1L) {
            lastStoppedSessionId = activeSessionId
            releaseSensoryResources()
        }

        val alreadyPromotedForSession =
            startedAsForeground && step1PromotedFullScreen && step1PromotedSessionId == sessionId
        if (!alreadyPromotedForSession) {
            val activeNotification =
                buildOngoingAlarmNotification(sessionId = sessionId, includeFullScreenIntent = true)
            if (!startedAsForeground) {
                try {
                    ServiceCompat.startForeground(
                        this,
                        WAKEUP_NOTIFICATION_ID,
                        activeNotification,
                        ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
                    )
                } catch (_: IllegalStateException) {
                    val notificationManager =
                        getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
                    notificationManager?.notify(WAKEUP_NOTIFICATION_ID, activeNotification)
                }
            } else {
                ServiceCompat.startForeground(
                    this,
                    WAKEUP_NOTIFICATION_ID,
                    activeNotification,
                    ServiceInfo.FOREGROUND_SERVICE_TYPE_MEDIA_PLAYBACK
                )
            }
        }

        activeSessionId = sessionId
        acquireWakeLock()
        startAlarmAudio()
        startAlarmVibration()
        scheduleAutoSilence()

        if (MainActivity.IS_FOREGROUNDED) {
            val activityIntent = Intent(this, WakeupAlarmActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                putExtra(EXTRA_SESSION_ID, sessionId)
            }
            startActivity(activityIntent)
        }

        return START_NOT_STICKY
    }

    override fun onDestroy() {
        releaseResourcesAndStop(postFallbackCompletionNotification = false)
        if (activeServiceRef?.get() === this) {
            activeServiceRef = null
        }
        super.onDestroy()
    }

    private fun ensureWakeupChannel() {
        val notificationManager =
            getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
        if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            val channel = NotificationChannel(
                WAKEUP_CHANNEL_ID,
                "Wake-Up Alarm",
                NotificationManager.IMPORTANCE_HIGH
            ).apply {
                description = "Ongoing notification while a focus wake-up alarm is ringing"
                setSound(null, null)
                enableVibration(false)
            }
            notificationManager.createNotificationChannel(channel)
        }
    }

    private fun buildOngoingAlarmNotification(
        sessionId: Long,
        includeFullScreenIntent: Boolean
    ): Notification {
        val stopIntent = Intent(this, CompletionAlarmReceiver::class.java).apply {
            action = CompletionAlarmReceiver.ACTION_STOP_WAKEUP_ALARM
        }
        val stopPendingIntent = PendingIntent.getBroadcast(
            this,
            WAKEUP_STOP_REQUEST_CODE,
            stopIntent,
            PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
        )

        val builder = NotificationCompat.Builder(this, WAKEUP_CHANNEL_ID)
            .setSmallIcon(R.drawable.ic_notification)
            .setContentTitle("Focus Complete")
            .setContentText("Tap Stop to silence alarm")
            .setCategory(NotificationCompat.CATEGORY_ALARM)
            .setPriority(NotificationCompat.PRIORITY_MAX)
            .setVisibility(NotificationCompat.VISIBILITY_PUBLIC)
            .setOngoing(true)
            .setAutoCancel(false)
            .addAction(0, "Stop", stopPendingIntent)

        if (includeFullScreenIntent) {
            // Omit setSilent(true): Android 15/16 VisualInterruptionDecisionProvider suppresses
            // fullScreenIntent when setSilent(true) is set, and WAKEUP_CHANNEL_ID already
            // configures setSound(null, null) and enableVibration(false).
            val fullScreenIntent = Intent(this, WakeupAlarmActivity::class.java).apply {
                addFlags(Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_SINGLE_TOP)
                putExtra(EXTRA_SESSION_ID, sessionId)
            }
            val fullScreenPendingIntent = PendingIntent.getActivity(
                this,
                WAKEUP_FULLSCREEN_REQUEST_CODE,
                fullScreenIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )
            builder.setContentIntent(fullScreenPendingIntent)
            builder.setFullScreenIntent(fullScreenPendingIntent, true)
        } else {
            builder.setSilent(true)
        }

        return builder.build()
    }

    private fun acquireWakeLock() {
        try {
            val powerManager = getSystemService(Context.POWER_SERVICE) as? PowerManager ?: return
            val lock = powerManager.newWakeLock(
                PowerManager.PARTIAL_WAKE_LOCK,
                "unscreen:wakeup_alarm_wakelock"
            )
            lock.acquire(WAKELOCK_TIMEOUT_MS)
            wakeLock = lock
        } catch (_: Exception) {
            // Suppress WakeLock errors so audio/vibration/activity proceed
        }
    }

    private fun startAlarmAudio() {
        val candidateUris = listOfNotNull(
            RingtoneManager.getDefaultUri(RingtoneManager.TYPE_ALARM),
            RingtoneManager.getDefaultUri(RingtoneManager.TYPE_RINGTONE),
            RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION)
        )
        if (candidateUris.isEmpty()) {
            return
        }

        val audioAttributes = AudioAttributes.Builder()
            .setUsage(AudioAttributes.USAGE_ALARM)
            .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
            .build()

        for (uri in candidateUris) {
            var player: MediaPlayer? = null
            try {
                player = MediaPlayer().apply {
                    setAudioAttributes(audioAttributes)
                    setDataSource(this@WakeupAlarmService, uri)
                    isLooping = true
                    prepare()
                    start()
                }
                mediaPlayer = player

                try {
                    val audioManager = getSystemService(Context.AUDIO_SERVICE) as? AudioManager
                    val focusReq =
                        AudioFocusRequest.Builder(AudioManager.AUDIOFOCUS_GAIN_TRANSIENT_EXCLUSIVE)
                            .setAudioAttributes(audioAttributes)
                            .build()
                    audioManager?.requestAudioFocus(focusReq)
                    audioFocusRequest = focusReq
                } catch (_: Exception) {
                }
                return
            } catch (_: Exception) {
                try {
                    player?.release()
                } catch (_: Exception) {
                }
                mediaPlayer = null
            }
        }
    }

    private fun startAlarmVibration() {
        try {
            val vib: Vibrator? = if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                val vm = getSystemService(Context.VIBRATOR_MANAGER_SERVICE) as? VibratorManager
                vm?.defaultVibrator
            } else {
                @Suppress("DEPRECATION")
                getSystemService(Context.VIBRATOR_SERVICE) as? Vibrator
            }
            if (vib == null || !vib.hasVibrator()) {
                return
            }

            val effect = VibrationEffect.createWaveform(longArrayOf(0L, 600L, 400L), 0)
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                val attrs = VibrationAttributes.Builder()
                    .setUsage(VibrationAttributes.USAGE_ALARM)
                    .build()
                vib.vibrate(effect, attrs)
            } else {
                val attrs = AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_ALARM)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build()
                @Suppress("DEPRECATION")
                vib.vibrate(effect, attrs)
            }
            vibrator = vib
        } catch (_: Exception) {
            // Suppress vibration errors so activity/notification remain active
        }
    }

    private fun scheduleAutoSilence() {
        autoSilenceRunnable?.let { mainHandler.removeCallbacks(it) }
        val runnable = Runnable {
            releaseResourcesAndStop(postFallbackCompletionNotification = true)
        }
        autoSilenceRunnable = runnable
        mainHandler.postDelayed(runnable, AUTO_SILENCE_MS)
    }

    private fun releaseSensoryResources() {
        autoSilenceRunnable?.let { mainHandler.removeCallbacks(it) }
        autoSilenceRunnable = null

        try {
            mediaPlayer?.stop()
        } catch (_: Exception) {
        }
        try {
            mediaPlayer?.release()
        } catch (_: Exception) {
        }
        mediaPlayer = null

        try {
            vibrator?.cancel()
        } catch (_: Exception) {
        }
        vibrator = null

        audioFocusRequest?.let { req ->
            try {
                val audioManager = getSystemService(Context.AUDIO_SERVICE) as? AudioManager
                audioManager?.abandonAudioFocusRequest(req)
            } catch (_: Exception) {
            }
        }
        audioFocusRequest = null

        try {
            wakeLock?.let { lock ->
                if (lock.isHeld) {
                    lock.release()
                }
            }
        } catch (_: Exception) {
        }
        wakeLock = null
    }

    private fun releaseResourcesAndStop(postFallbackCompletionNotification: Boolean) {
        releaseSensoryResources()

        val notificationManager =
            getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager
        notificationManager?.cancel(WAKEUP_NOTIFICATION_ID)

        val stoppingId = activeSessionId
        if (stoppingId != -1L) {
            lastStoppedSessionId = stoppingId
            activeSessionId = -1L
        }

        activeActivityRef?.get()?.let { activity ->
            if (!activity.isFinishing && !activity.isDestroyed) {
                activity.finish()
            }
        }
        activeActivityRef = null

        if (postFallbackCompletionNotification) {
            postSilentFallbackCompletionNotification()
        }

        ServiceCompat.stopForeground(this, ServiceCompat.STOP_FOREGROUND_REMOVE)
        stopSelf()
    }

    private fun postSilentFallbackCompletionNotification() {
        try {
            val notificationManager =
                getSystemService(Context.NOTIFICATION_SERVICE) as? NotificationManager ?: return
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                if (notificationManager.getNotificationChannel(CompletionAlarmReceiver.CHANNEL_ID) == null) {
                    val channel = NotificationChannel(
                        CompletionAlarmReceiver.CHANNEL_ID,
                        "Focus Session Alerts",
                        NotificationManager.IMPORTANCE_HIGH
                    ).apply {
                        description = "Notifies when a focus session completes"
                        enableVibration(true)
                    }
                    notificationManager.createNotificationChannel(channel)
                }
            }

            val openIntent = Intent(this, MainActivity::class.java).apply {
                flags = Intent.FLAG_ACTIVITY_NEW_TASK or Intent.FLAG_ACTIVITY_CLEAR_TOP
            }
            val openPendingIntent = PendingIntent.getActivity(
                this,
                0,
                openIntent,
                PendingIntent.FLAG_UPDATE_CURRENT or PendingIntent.FLAG_IMMUTABLE
            )

            val notification = NotificationCompat.Builder(this, CompletionAlarmReceiver.CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle("Focus Session Complete")
                .setContentText("Your focus session has concluded.")
                .setContentIntent(openPendingIntent)
                .setAutoCancel(true)
                .setSilent(true)
                .setPriority(NotificationCompat.PRIORITY_HIGH)
                .build()

            notificationManager.notify(CompletionAlarmReceiver.NOTIFICATION_ID, notification)
        } catch (_: Exception) {
            // Suppress notification errors
        }
    }
}
