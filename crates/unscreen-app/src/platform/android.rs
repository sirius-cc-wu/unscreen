//! Android platform adapter utilizing JNI to interact with Android system services.
//!
//! Enforces:
//! - ADR-001 INV-04 (Alarm Port, Permissions & Sensory Isolation)
//! - AlarmManager.setExactAndAllowWhileIdle with PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE
//! - Non-jarring haptics via Vibrator
//! - Ringtone chime via RingtoneManager
//! - Notification cancellation via NotificationManager
//! - Storage resolution via Context.getFilesDir()

use jni::objects::JObject;
use jni::objects::JValue;
use jni::JavaVM;
use std::path::PathBuf;
use unscreen_core::{PlatformError, PlatformServices, SessionId};

/// Constant request code for completion alarm PendingIntent to ensure matching intent filters.
const ALARM_REQUEST_CODE: i32 = 1001;

/// Helper executing a closure with attached JNIEnv and the Android Activity/Context from ndk-context.
fn with_env_and_context<F, R>(f: F) -> Result<R, PlatformError>
where
    F: FnOnce(&mut jni::JNIEnv, &JObject) -> Result<R, PlatformError>,
{
    let ctx = ndk_context::android_context();
    let vm_ptr = ctx.vm() as *mut jni::sys::JavaVM;
    let context_ptr = ctx.context() as jni::sys::jobject;

    if vm_ptr.is_null() || context_ptr.is_null() {
        return Err(PlatformError::Alarm("Android VM or context is null".into()));
    }

    let vm = unsafe { JavaVM::from_raw(vm_ptr) }
        .map_err(|e| PlatformError::Alarm(format!("Failed to get JavaVM: {e}")))?;

    let mut env = vm
        .attach_current_thread()
        .map_err(|e| PlatformError::Alarm(format!("Failed to attach thread: {e}")))?;

    let context = unsafe { JObject::from_raw(context_ptr) };

    f(&mut env, &context)
}

/// Resolves the internal storage directory on Android (`Context.getFilesDir()`).
pub fn get_files_dir() -> Result<PathBuf, PlatformError> {
    with_env_and_context(|env, context| {
        let files_dir = env
            .call_method(context, "getFilesDir", "()Ljava/io/File;", &[])
            .map_err(|e| PlatformError::Alarm(format!("getFilesDir: {e}")))?
            .l()
            .map_err(|e| PlatformError::Alarm(format!("filesDir obj: {e}")))?;

        let path_obj = env
            .call_method(&files_dir, "getAbsolutePath", "()Ljava/lang/String;", &[])
            .map_err(|e| PlatformError::Alarm(format!("getAbsolutePath: {e}")))?
            .l()
            .map_err(|e| PlatformError::Alarm(format!("path obj: {e}")))?;

        let jstr: jni::objects::JString = path_obj.into();
        let path_str: String = env
            .get_string(&jstr)
            .map_err(|e| PlatformError::Alarm(format!("get_string: {e}")))?
            .into();

        Ok(PathBuf::from(path_str))
    })
}

/// Android platform adapter implementing `PlatformServices`.
#[derive(Debug, Default, Clone)]
pub struct AndroidPlatformServices;

impl AndroidPlatformServices {
    pub fn new() -> Self {
        Self
    }
}

impl PlatformServices for AndroidPlatformServices {
    /// Schedules an exact OS alarm using `AlarmManager.setExactAndAllowWhileIdle()`.
    /// Uses `PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE` (API 31+).
    fn schedule_completion_alarm(
        &self,
        session_id: SessionId,
        target_epoch_secs: u64,
    ) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let intent_class = env
                .find_class("android/content/Intent")
                .map_err(|e| PlatformError::Alarm(format!("find Intent: {e}")))?;
            let receiver_class = env
                .find_class("com/unscreen/CompletionAlarmReceiver")
                .map_err(|e| PlatformError::Alarm(format!("find CompletionAlarmReceiver: {e}")))?;

            let intent = env
                .new_object(
                    &intent_class,
                    "(Landroid/content/Context;Ljava/lang/Class;)V",
                    &[
                        JValue::Object(context),
                        JValue::Object(&receiver_class.into()),
                    ],
                )
                .map_err(|e| PlatformError::Alarm(format!("new Intent: {e}")))?;

            let action_str = env
                .new_string("com.unscreen.ACTION_SESSION_COMPLETED")
                .map_err(|e| PlatformError::Alarm(format!("new action string: {e}")))?;
            env.call_method(
                &intent,
                "setAction",
                "(Ljava/lang/String;)Landroid/content/Intent;",
                &[JValue::Object(&action_str.into())],
            )
            .map_err(|e| PlatformError::Alarm(format!("setAction: {e}")))?;

            let extra_key = env
                .new_string("session_id")
                .map_err(|e| PlatformError::Alarm(format!("new extra_key string: {e}")))?;
            env.call_method(
                &intent,
                "putExtra",
                "(Ljava/lang/String;J)Landroid/content/Intent;",
                &[
                    JValue::Object(&extra_key.into()),
                    JValue::Long(session_id as i64),
                ],
            )
            .map_err(|e| PlatformError::Alarm(format!("putExtra: {e}")))?;

            // PendingIntent.FLAG_UPDATE_CURRENT (0x08000000) | PendingIntent.FLAG_IMMUTABLE (0x04000000)
            let flags = 0x08000000i32 | 0x04000000i32;
            let pending_intent_class = env
                .find_class("android/app/PendingIntent")
                .map_err(|e| PlatformError::Alarm(format!("find PendingIntent: {e}")))?;

            let pending_intent = env
                .call_static_method(
                    &pending_intent_class,
                    "getBroadcast",
                    "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;",
                    &[
                        JValue::Object(context),
                        JValue::Int(ALARM_REQUEST_CODE),
                        JValue::Object(&intent),
                        JValue::Int(flags),
                    ],
                )
                .map_err(|e| PlatformError::Alarm(format!("getBroadcast: {e}")))?
                .l()
                .map_err(|e| PlatformError::Alarm(format!("pendingIntent obj: {e}")))?;

            let alarm_service_str = env
                .new_string("alarm")
                .map_err(|e| PlatformError::Alarm(format!("new alarm str: {e}")))?;
            let alarm_manager = env
                .call_method(
                    context,
                    "getSystemService",
                    "(Ljava/lang/String;)Ljava/lang/Object;",
                    &[JValue::Object(&alarm_service_str.into())],
                )
                .map_err(|e| PlatformError::Alarm(format!("getSystemService(alarm): {e}")))?
                .l()
                .map_err(|e| PlatformError::Alarm(format!("alarmManager obj: {e}")))?;

            let target_millis = (target_epoch_secs as i64) * 1000;
            let rtc_wakeup = 0i32; // AlarmManager.RTC_WAKEUP

            env.call_method(
                &alarm_manager,
                "setExactAndAllowWhileIdle",
                "(IJLandroid/app/PendingIntent;)V",
                &[
                    JValue::Int(rtc_wakeup),
                    JValue::Long(target_millis),
                    JValue::Object(&pending_intent),
                ],
            )
            .map_err(|e| PlatformError::Alarm(format!("setExactAndAllowWhileIdle: {e}")))?;

            Ok(())
        })
    }

    /// Cancels scheduled completion alarm.
    fn cancel_completion_alarm(&self) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let intent_class = env
                .find_class("android/content/Intent")
                .map_err(|e| PlatformError::Alarm(format!("find Intent: {e}")))?;
            let receiver_class = env
                .find_class("com/unscreen/CompletionAlarmReceiver")
                .map_err(|e| PlatformError::Alarm(format!("find CompletionAlarmReceiver: {e}")))?;

            let intent = env
                .new_object(
                    &intent_class,
                    "(Landroid/content/Context;Ljava/lang/Class;)V",
                    &[
                        JValue::Object(context),
                        JValue::Object(&receiver_class.into()),
                    ],
                )
                .map_err(|e| PlatformError::Alarm(format!("new Intent: {e}")))?;

            let action_str = env
                .new_string("com.unscreen.ACTION_SESSION_COMPLETED")
                .map_err(|e| PlatformError::Alarm(format!("new action string: {e}")))?;
            env.call_method(
                &intent,
                "setAction",
                "(Ljava/lang/String;)Landroid/content/Intent;",
                &[JValue::Object(&action_str.into())],
            )
            .map_err(|e| PlatformError::Alarm(format!("setAction: {e}")))?;

            let flags = 0x08000000i32 | 0x04000000i32;
            let pending_intent_class = env
                .find_class("android/app/PendingIntent")
                .map_err(|e| PlatformError::Alarm(format!("find PendingIntent: {e}")))?;

            let pending_intent = env
                .call_static_method(
                    &pending_intent_class,
                    "getBroadcast",
                    "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;",
                    &[
                        JValue::Object(context),
                        JValue::Int(ALARM_REQUEST_CODE),
                        JValue::Object(&intent),
                        JValue::Int(flags),
                    ],
                )
                .map_err(|e| PlatformError::Alarm(format!("getBroadcast: {e}")))?
                .l()
                .map_err(|e| PlatformError::Alarm(format!("pendingIntent obj: {e}")))?;

            if !pending_intent.as_raw().is_null() {
                let alarm_service_str = env
                    .new_string("alarm")
                    .map_err(|e| PlatformError::Alarm(format!("new alarm str: {e}")))?;
                let alarm_manager = env
                    .call_method(
                        context,
                        "getSystemService",
                        "(Ljava/lang/String;)Ljava/lang/Object;",
                        &[JValue::Object(&alarm_service_str.into())],
                    )
                    .map_err(|e| PlatformError::Alarm(format!("getSystemService(alarm): {e}")))?
                    .l()
                    .map_err(|e| PlatformError::Alarm(format!("alarmManager obj: {e}")))?;

                let _ = env.call_method(
                    &alarm_manager,
                    "cancel",
                    "(Landroid/app/PendingIntent;)V",
                    &[JValue::Object(&pending_intent)],
                );

                let _ = env.call_method(&pending_intent, "cancel", "()V", &[]);
            }

            Ok(())
        })
    }

    /// Triggers non-jarring haptic feedback via Android Vibrator service.
    fn trigger_haptic(&self) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let vibrator_service_str = env
                .new_string("vibrator")
                .map_err(|e| PlatformError::Haptics(format!("new vibrator str: {e}")))?;
            let vibrator = env
                .call_method(
                    context,
                    "getSystemService",
                    "(Ljava/lang/String;)Ljava/lang/Object;",
                    &[JValue::Object(&vibrator_service_str.into())],
                )
                .map_err(|e| PlatformError::Haptics(format!("getSystemService(vibrator): {e}")))?
                .l()
                .map_err(|e| PlatformError::Haptics(format!("vibrator obj: {e}")))?;

            if !vibrator.as_raw().is_null() {
                let _ = env.call_method(&vibrator, "vibrate", "(J)V", &[JValue::Long(400)]);
            }

            Ok(())
        })
    }

    /// Plays subtle completion notification chime via `RingtoneManager`.
    fn play_completion_sound(&self) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let ringtone_manager_class = env
                .find_class("android/media/RingtoneManager")
                .map_err(|e| PlatformError::Audio(format!("find RingtoneManager: {e}")))?;

            // RingtoneManager.TYPE_NOTIFICATION = 2
            let uri = env
                .call_static_method(
                    &ringtone_manager_class,
                    "getDefaultUri",
                    "(I)Landroid/net/Uri;",
                    &[JValue::Int(2)],
                )
                .map_err(|e| PlatformError::Audio(format!("getDefaultUri: {e}")))?
                .l()
                .map_err(|e| PlatformError::Audio(format!("uri obj: {e}")))?;

            if !uri.as_raw().is_null() {
                let ringtone = env
                    .call_static_method(
                        &ringtone_manager_class,
                        "getRingtone",
                        "(Landroid/content/Context;Landroid/net/Uri;)Landroid/media/Ringtone;",
                        &[JValue::Object(context), JValue::Object(&uri)],
                    )
                    .map_err(|e| PlatformError::Audio(format!("getRingtone: {e}")))?
                    .l()
                    .map_err(|e| PlatformError::Audio(format!("ringtone obj: {e}")))?;

                if !ringtone.as_raw().is_null() {
                    let _ = env.call_method(&ringtone, "play", "()V", &[]);
                }
            }

            Ok(())
        })
    }

    /// Cancels heads-up notification via `NotificationManager`.
    fn cancel_notification(&self) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let notification_service_str = env
                .new_string("notification")
                .map_err(|e| PlatformError::Notification(format!("new notification str: {e}")))?;
            let notification_manager = env
                .call_method(
                    context,
                    "getSystemService",
                    "(Ljava/lang/String;)Ljava/lang/Object;",
                    &[JValue::Object(&notification_service_str.into())],
                )
                .map_err(|e| {
                    PlatformError::Notification(format!("getSystemService(notification): {e}"))
                })?
                .l()
                .map_err(|e| {
                    PlatformError::Notification(format!("notificationManager obj: {e}"))
                })?;

            if !notification_manager.as_raw().is_null() {
                // Cancel notification ID 1001 (matching CompletionAlarmReceiver.NOTIFICATION_ID)
                let _ = env.call_method(
                    &notification_manager,
                    "cancel",
                    "(I)V",
                    &[JValue::Int(1001)],
                );
            }

            Ok(())
        })
    }
}
