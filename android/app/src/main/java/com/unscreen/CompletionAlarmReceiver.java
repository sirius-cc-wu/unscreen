package com.unscreen;

import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.media.AudioAttributes;
import android.os.Build;
import android.os.PowerManager;
import android.os.VibrationAttributes;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.os.VibratorManager;
import android.util.Log;
import androidx.core.app.NotificationCompat;
import androidx.core.app.NotificationManagerCompat;
import androidx.core.content.ContextCompat;

public class CompletionAlarmReceiver extends BroadcastReceiver {
    public static final String CHANNEL_ID = "unscreen_completion_channel_v3";
    public static final int NOTIFICATION_ID = 1001;
    public static final String ACTION_SESSION_COMPLETED = "com.unscreen.ACTION_SESSION_COMPLETED";
    public static final String ACTION_STOP_WAKEUP_ALARM = "com.unscreen.ACTION_STOP_WAKEUP_ALARM";
    private static final int VIBRATION_NO_REPEAT = -1;
    private static final long[] GENTLE_WAVEFORM = {0L, 350L, 150L, 350L, 150L, 500L};

    public static void ensureCompletionChannel(NotificationManager notificationManager) {
        if (notificationManager == null || Build.VERSION.SDK_INT < Build.VERSION_CODES.O) {
            return;
        }
        notificationManager.deleteNotificationChannel("unscreen_completion_channel");
        notificationManager.deleteNotificationChannel("unscreen_completion_channel_v2");
        NotificationChannel channel = new NotificationChannel(
            CHANNEL_ID,
            "Focus Session Alerts",
            NotificationManager.IMPORTANCE_HIGH
        );
        channel.setDescription("Notifies when a focus session completes");
        channel.setSound(null, null);
        channel.enableVibration(false);
        notificationManager.createNotificationChannel(channel);
    }

    @Override
    public void onReceive(Context context, Intent intent) {
        String action = intent != null ? intent.getAction() : null;
        if (ACTION_STOP_WAKEUP_ALARM.equals(action)) {
            WakeupAlarmService.stop(context);
            return;
        }
        if (!ACTION_SESSION_COMPLETED.equals(action)) {
            return;
        }
        if (MainActivity.IS_FOREGROUNDED) {
            return;
        }

        if (intent.getBooleanExtra("wake_up_alarm", false)) {
            startWakeupAlarmService(context, intent);
            return;
        }

        acquireGentleWakeLock(context);
        triggerVibration(context);

        if (NotificationManagerCompat.from(context).areNotificationsEnabled()) {
            postNotification(context);
        }
    }

    private void startWakeupAlarmService(Context context, Intent intent) {
        long sessionId = intent.getLongExtra(WakeupAlarmService.EXTRA_SESSION_ID, -1L);
        if (sessionId == -1L
            || sessionId == WakeupAlarmService.activeSessionId
            || sessionId == WakeupAlarmService.lastStoppedSessionId) {
            return;
        }
        Intent serviceIntent = new Intent(context, WakeupAlarmService.class);
        serviceIntent.setAction(WakeupAlarmService.ACTION_START_WAKEUP_ALARM);
        serviceIntent.putExtra(WakeupAlarmService.EXTRA_SESSION_ID, sessionId);
        serviceIntent.putExtra(WakeupAlarmService.EXTRA_STARTED_AS_FOREGROUND, true);
        ContextCompat.startForegroundService(context, serviceIntent);
    }

    private void acquireGentleWakeLock(Context context) {
        PowerManager powerManager = (PowerManager) context.getSystemService(Context.POWER_SERVICE);
        if (powerManager == null) {
            return;
        }
        PowerManager.WakeLock wakeLock = powerManager.newWakeLock(
            PowerManager.PARTIAL_WAKE_LOCK,
            "unscreen:completion_alarm_wakelock"
        );
        wakeLock.acquire(5000);
    }

    @SuppressWarnings("deprecation")
    private Vibrator resolveVibrator(Context context) {
        if (Build.VERSION.SDK_INT < Build.VERSION_CODES.S) {
            return (Vibrator) context.getSystemService(Context.VIBRATOR_SERVICE);
        }
        VibratorManager vibratorManager =
            (VibratorManager) context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE);
        Vibrator vibrator = vibratorManager != null ? vibratorManager.getDefaultVibrator() : null;
        if (vibrator != null) {
            return vibrator;
        }
        return (Vibrator) context.getSystemService(Context.VIBRATOR_SERVICE);
    }

    @SuppressWarnings("deprecation")
    private void triggerVibration(Context context) {
        try {
            Vibrator vibrator = resolveVibrator(context);
            if (vibrator == null || !vibrator.hasVibrator()) {
                return;
            }

            VibrationEffect effect =
                VibrationEffect.createWaveform(GENTLE_WAVEFORM, VIBRATION_NO_REPEAT);
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.TIRAMISU) {
                VibrationAttributes attrs = new VibrationAttributes.Builder()
                    .setUsage(VibrationAttributes.USAGE_ALARM)
                    .build();
                vibrator.vibrate(effect, attrs);
            } else {
                AudioAttributes attrs = new AudioAttributes.Builder()
                    .setUsage(AudioAttributes.USAGE_ALARM)
                    .setContentType(AudioAttributes.CONTENT_TYPE_SONIFICATION)
                    .build();
                vibrator.vibrate(effect, attrs);
            }
        } catch (Exception e) {
            Log.w("Unscreen", "Failed to trigger completion vibration", e);
        }
    }

    private void postNotification(Context context) {
        try {
            NotificationManager notificationManager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
            if (notificationManager == null) {
                return;
            }

            ensureCompletionChannel(notificationManager);

            Intent openIntent = new Intent(context, MainActivity.class);
            openIntent.setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP);
            PendingIntent contentPendingIntent = PendingIntent.getActivity(
                context,
                0,
                openIntent,
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE
            );

            NotificationCompat.Builder builder = new NotificationCompat.Builder(context, CHANNEL_ID)
                .setSmallIcon(R.drawable.ic_notification)
                .setContentTitle("Focus Session Complete")
                .setContentText("Well done! Your focus session has concluded.")
                .setContentIntent(contentPendingIntent)
                .setAutoCancel(true)
                .setPriority(NotificationCompat.PRIORITY_HIGH);

            notificationManager.notify(NOTIFICATION_ID, builder.build());
        } catch (Exception e) {
            Log.w("Unscreen", "Failed to post completion notification", e);
        }
    }
}
