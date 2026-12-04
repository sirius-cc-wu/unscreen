package com.unscreen;

import android.app.NotificationChannel;
import android.app.NotificationManager;
import android.app.PendingIntent;
import android.content.BroadcastReceiver;
import android.content.Context;
import android.content.Intent;
import android.media.Ringtone;
import android.media.RingtoneManager;
import android.net.Uri;
import android.os.Build;
import android.os.PowerManager;
import android.os.VibrationEffect;
import android.os.Vibrator;
import android.os.VibratorManager;
import androidx.core.app.NotificationManagerCompat;
import androidx.core.content.ContextCompat;

public class CompletionAlarmReceiver extends BroadcastReceiver {
    public static final String CHANNEL_ID = "unscreen_completion_channel_v2";
    public static final int NOTIFICATION_ID = 1001;
    public static final String ACTION_SESSION_COMPLETED = "com.unscreen.ACTION_SESSION_COMPLETED";
    public static final String ACTION_STOP_WAKEUP_ALARM = "com.unscreen.ACTION_STOP_WAKEUP_ALARM";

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

        // If app is currently foregrounded, live UI tick handles sensory feedback (ADR-001 INV-04)
        if (MainActivity.IS_FOREGROUNDED) {
            return;
        }

        boolean wakeUpAlarm = intent != null && intent.getBooleanExtra("wake_up_alarm", false);
        if (wakeUpAlarm) {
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
            return;
        }

        PowerManager powerManager = (PowerManager) context.getSystemService(Context.POWER_SERVICE);
        if (powerManager != null) {
            PowerManager.WakeLock wakeLock = powerManager.newWakeLock(
                PowerManager.PARTIAL_WAKE_LOCK,
                "unscreen:completion_alarm_wakelock"
            );
            wakeLock.acquire(5000); // 5 seconds partial wake lock (releases automatically)
        }

        NotificationManager notificationManager =
            (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
        if (notificationManager != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
            notificationManager.deleteNotificationChannel("unscreen_completion_channel");
        }

        NotificationChannel registered = (notificationManager != null && Build.VERSION.SDK_INT >= Build.VERSION_CODES.O)
            ? notificationManager.getNotificationChannel(CHANNEL_ID)
            : null;
        boolean channelAudible = (registered == null || (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O && registered.getImportance() >= NotificationManager.IMPORTANCE_DEFAULT));

        if (NotificationManagerCompat.from(context).areNotificationsEnabled() && channelAudible) {
            postNotification(context);
        } else {
            triggerVibration(context);
            playNotificationSound(context);
            if (NotificationManagerCompat.from(context).areNotificationsEnabled()) {
                postNotification(context);
            }
        }
    }

    private void triggerVibration(Context context) {
        try {
            Vibrator vibrator = null;
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.S) {
                VibratorManager vibratorManager =
                    (VibratorManager) context.getSystemService(Context.VIBRATOR_MANAGER_SERVICE);
                if (vibratorManager != null) {
                    vibrator = vibratorManager.getDefaultVibrator();
                }
            }
            if (vibrator == null) {
                vibrator = (Vibrator) context.getSystemService(Context.VIBRATOR_SERVICE);
            }

            if (vibrator != null && vibrator.hasVibrator()) {
                long[] pattern = {0, 250, 150, 250};
                if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                    VibrationEffect effect = VibrationEffect.createWaveform(pattern, -1);
                    vibrator.vibrate(effect);
                } else {
                    vibrator.vibrate(pattern, -1);
                }
            }
        } catch (Exception e) {
            // Suppress vibration errors
        }
    }

    private void playNotificationSound(Context context) {
        try {
            Uri soundUri = RingtoneManager.getDefaultUri(RingtoneManager.TYPE_NOTIFICATION);
            if (soundUri != null) {
                Ringtone ringtone = RingtoneManager.getRingtone(context, soundUri);
                if (ringtone != null) {
                    ringtone.play();
                }
            }
        } catch (Exception e) {
            // Suppress audio playback errors
        }
    }

    private void postNotification(Context context) {
        try {
            NotificationManager notificationManager =
                (NotificationManager) context.getSystemService(Context.NOTIFICATION_SERVICE);
            if (notificationManager == null) {
                return;
            }

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                CharSequence name = "Focus Session Alerts";
                String description = "Notifies when a focus session completes";
                int importance = NotificationManager.IMPORTANCE_HIGH;
                NotificationChannel channel = new NotificationChannel(CHANNEL_ID, name, importance);
                channel.setDescription(description);
                channel.enableVibration(true);
                notificationManager.createNotificationChannel(channel);
            }

            Intent openIntent = new Intent(context, MainActivity.class);
            openIntent.setFlags(Intent.FLAG_ACTIVITY_NEW_TASK | Intent.FLAG_ACTIVITY_CLEAR_TOP);
            PendingIntent contentPendingIntent = PendingIntent.getActivity(
                context,
                0,
                openIntent,
                PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE
            );

            android.app.Notification.Builder builder;
            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.O) {
                builder = new android.app.Notification.Builder(context, CHANNEL_ID);
            } else {
                builder = new android.app.Notification.Builder(context);
            }

            builder.setSmallIcon(R.drawable.ic_notification)
                .setContentTitle("Focus Session Complete")
                .setContentText("Well done! Your focus session has concluded.")
                .setContentIntent(contentPendingIntent)
                .setAutoCancel(true);

            if (Build.VERSION.SDK_INT >= Build.VERSION_CODES.LOLLIPOP) {
                builder.setPriority(android.app.Notification.PRIORITY_HIGH);
            }

            notificationManager.notify(NOTIFICATION_ID, builder.build());
        } catch (Exception e) {
            // Suppress notification errors
        }
    }
}
