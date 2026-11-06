//! Android platform adapter utilizing JNI to interact with Android system services.
//!
//! Enforces:
//! - ADR-001 & ADR-002 INV-04 (Alarm Port, Permissions & Sensory Isolation)
//! - AlarmManager.setExactAndAllowWhileIdle with PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE
//! - Non-jarring haptics via Vibrator
//! - Ringtone chime via RingtoneManager
//! - Notification cancellation via NotificationManager
//! - Storage resolution via Context.getFilesDir()
//! - Safe single-operation JNI discipline with fail-closed exception handling
//! - Process-wide OnceLock JavaVM and Application Context caching

use jni::objects::{GlobalRef, JObject, JValue};
use jni::JavaVM;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::OnceLock;
use unscreen_core::{PlatformError, PlatformServices, SessionId};

/// Constant request code for completion alarm PendingIntent to ensure matching intent filters.
const ALARM_REQUEST_CODE: i32 = 1001;

/// Process-wide foreground lifecycle tracker synchronized via JNI hook.
static IS_FOREGROUND: AtomicBool = AtomicBool::new(true);

/// Process-wide cache for JavaVM and Application Context GlobalRef.
static ANDROID_CTX: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

/// Internal error wrapper for Android JNI operations.
#[derive(Debug, thiserror::Error)]
pub enum AndroidJniError {
    #[error("JNI call failed: {0}")]
    Jni(#[from] jni::errors::Error),
    #[error("Java exception was thrown during execution")]
    JavaException,
    #[error("Context or VM initialization failed: {0}")]
    Init(String),
}

/// JNI native hook called from `MainActivity.onResume()` and `MainActivity.onPause()`.
#[no_mangle]
pub extern "system" fn Java_com_unscreen_MainActivity_nativeSetForeground(
    _env: jni::JNIEnv,
    _this: jni::objects::JObject,
    foreground: jni::sys::jboolean,
) {
    IS_FOREGROUND.store(foreground != 0, Ordering::Release);
}

/// Single-operation safe JNI helper wrapping exactly one call, fail-closed on pending exceptions.
fn jcall<'local, T, F>(env: &mut jni::JNIEnv<'local>, f: F) -> Result<T, AndroidJniError>
where
    F: FnOnce(&mut jni::JNIEnv<'local>) -> Result<T, jni::errors::Error>,
{
    let res = f(env);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_describe();
        let _ = env.exception_clear();
        if res.is_ok() {
            return Err(AndroidJniError::JavaException);
        }
    }
    res.map_err(AndroidJniError::from)
}

/// Resolves or initializes the cached JavaVM and Application Context.
fn get_or_init_context() -> Result<&'static (JavaVM, GlobalRef), AndroidJniError> {
    if let Some(ctx) = ANDROID_CTX.get() {
        return Ok(ctx);
    }

    let ndk_ctx = ndk_context::android_context();
    let vm_ptr = ndk_ctx.vm() as *mut jni::sys::JavaVM;
    let context_ptr = ndk_ctx.context() as jni::sys::jobject;

    if vm_ptr.is_null() || context_ptr.is_null() {
        return Err(AndroidJniError::Init(
            "Android VM or context is null".into(),
        ));
    }

    let vm = unsafe { JavaVM::from_raw(vm_ptr) }
        .map_err(|e| AndroidJniError::Init(format!("Failed to get JavaVM: {e}")))?;

    let mut env = vm
        .attach_current_thread()
        .map_err(|e| AndroidJniError::Init(format!("Failed to attach thread: {e}")))?;

    let raw_context = unsafe { JObject::from_raw(context_ptr) };
    let app_context_val = jcall(&mut env, |e| {
        e.call_method(
            &raw_context,
            "getApplicationContext",
            "()Landroid/content/Context;",
            &[],
        )
    })?;
    let app_context_obj = app_context_val.l()?;
    if app_context_obj.as_raw().is_null() {
        return Err(AndroidJniError::Init(
            "getApplicationContext returned null".into(),
        ));
    }

    let global_ctx = jcall(&mut env, |e| e.new_global_ref(app_context_obj))?;
    drop(env);
    let _ = ANDROID_CTX.set((vm, global_ctx));

    ANDROID_CTX
        .get()
        .ok_or_else(|| AndroidJniError::Init("Failed to get initialized Android context".into()))
}

/// Executes a closure with attached JNIEnv and cached Application Context inside a local reference frame.
fn with_env_and_context<F, R>(f: F) -> Result<R, AndroidJniError>
where
    F: FnOnce(&mut jni::JNIEnv, &JObject) -> Result<R, AndroidJniError>,
{
    let (vm, app_ctx) = get_or_init_context()?;
    let mut env = vm
        .attach_current_thread()
        .map_err(|e| AndroidJniError::Init(format!("Failed to attach thread: {e}")))?;

    env.with_local_frame(32, |local_env| f(local_env, app_ctx.as_obj()))
}

/// Shared intent builder creating explicit Intent directed at `CompletionAlarmReceiver`.
fn build_alarm_intent<'local>(
    env: &mut jni::JNIEnv<'local>,
    context: &JObject,
) -> Result<JObject<'local>, AndroidJniError> {
    let intent_class = jcall(env, |e| e.find_class("android/content/Intent"))?;
    let intent = jcall(env, |e| e.new_object(&intent_class, "()V", &[]))?;

    let class_name = jcall(env, |e| {
        e.new_string("com.unscreen.CompletionAlarmReceiver")
    })?;
    let _ = jcall(env, |e| {
        e.call_method(
            &intent,
            "setClassName",
            "(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;",
            &[JValue::Object(context), JValue::Object(&class_name.into())],
        )
    })?;

    let action_str = jcall(env, |e| {
        e.new_string("com.unscreen.ACTION_SESSION_COMPLETED")
    })?;
    let _ = jcall(env, |e| {
        e.call_method(
            &intent,
            "setAction",
            "(Ljava/lang/String;)Landroid/content/Intent;",
            &[JValue::Object(&action_str.into())],
        )
    })?;

    Ok(intent)
}

/// Resolves the internal storage directory on Android (`Context.getFilesDir()`).
pub fn get_files_dir() -> Result<PathBuf, PlatformError> {
    with_env_and_context(|env, context| {
        let files_dir = jcall(env, |e| {
            e.call_method(context, "getFilesDir", "()Ljava/io/File;", &[])
        })?
        .l()?;

        let path_obj = jcall(env, |e| {
            e.call_method(&files_dir, "getAbsolutePath", "()Ljava/lang/String;", &[])
        })?
        .l()?;

        let jstr: jni::objects::JString = path_obj.into();
        let path_str: String = jcall(env, |e| e.get_string(&jstr))?.into();

        Ok(PathBuf::from(path_str))
    })
    .map_err(|e| PlatformError::Alarm(format!("get_files_dir: {e}")))
}

/// Android platform adapter implementing `PlatformServices`.
#[derive(Debug, Default, Clone)]
pub struct AndroidPlatformServices;

impl AndroidPlatformServices {
    pub fn new() -> Self {
        Self
    }

    /// Queries whether the application is currently foregrounded.
    pub fn is_foreground(&self) -> bool {
        IS_FOREGROUND.load(Ordering::Acquire)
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
            let intent = build_alarm_intent(env, context)?;

            let extra_key = jcall(env, |e| e.new_string("session_id"))?;
            let _ = jcall(env, |e| {
                e.call_method(
                    &intent,
                    "putExtra",
                    "(Ljava/lang/String;J)Landroid/content/Intent;",
                    &[
                        JValue::Object(&extra_key.into()),
                        JValue::Long(session_id as i64),
                    ],
                )
            })?;

            // PendingIntent.FLAG_UPDATE_CURRENT (0x08000000) | PendingIntent.FLAG_IMMUTABLE (0x04000000)
            let flags = 0x08000000i32 | 0x04000000i32;
            let pending_intent_class =
                jcall(env, |e| e.find_class("android/app/PendingIntent"))?;

            let pending_intent = jcall(env, |e| {
                e.call_static_method(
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
            })?
            .l()?;

            let alarm_service_str = jcall(env, |e| e.new_string("alarm"))?;
            let alarm_manager = jcall(env, |e| {
                e.call_method(
                    context,
                    "getSystemService",
                    "(Ljava/lang/String;)Ljava/lang/Object;",
                    &[JValue::Object(&alarm_service_str.into())],
                )
            })?
            .l()?;

            let target_millis = (target_epoch_secs as i64) * 1000;
            let rtc_wakeup = 0i32; // AlarmManager.RTC_WAKEUP

            let _ = jcall(env, |e| {
                e.call_method(
                    &alarm_manager,
                    "setExactAndAllowWhileIdle",
                    "(IJLandroid/app/PendingIntent;)V",
                    &[
                        JValue::Int(rtc_wakeup),
                        JValue::Long(target_millis),
                        JValue::Object(&pending_intent),
                    ],
                )
            })?;

            Ok(())
        })
        .map_err(|e| PlatformError::Alarm(format!("schedule_completion_alarm: {e}")))
    }

    /// Cancels scheduled completion alarm using `PendingIntent.FLAG_NO_CREATE | PendingIntent.FLAG_IMMUTABLE`.
    fn cancel_completion_alarm(&self) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let intent = build_alarm_intent(env, context)?;

            // PendingIntent.FLAG_NO_CREATE (0x20000000) | PendingIntent.FLAG_IMMUTABLE (0x04000000)
            let flags = 0x20000000i32 | 0x04000000i32;
            let pending_intent_class =
                jcall(env, |e| e.find_class("android/app/PendingIntent"))?;

            let pending_intent = jcall(env, |e| {
                e.call_static_method(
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
            })?
            .l()?;

            if !pending_intent.as_raw().is_null() {
                let alarm_service_str = jcall(env, |e| e.new_string("alarm"))?;
                let alarm_manager = jcall(env, |e| {
                    e.call_method(
                        context,
                        "getSystemService",
                        "(Ljava/lang/String;)Ljava/lang/Object;",
                        &[JValue::Object(&alarm_service_str.into())],
                    )
                })?
                .l()?;

                let _ = jcall(env, |e| {
                    e.call_method(
                        &alarm_manager,
                        "cancel",
                        "(Landroid/app/PendingIntent;)V",
                        &[JValue::Object(&pending_intent)],
                    )
                });

                let _ = jcall(env, |e| {
                    e.call_method(&pending_intent, "cancel", "()V", &[])
                });
            }

            Ok(())
        })
        .map_err(|e| PlatformError::Alarm(format!("cancel_completion_alarm: {e}")))
    }

    /// Triggers non-jarring haptic feedback via Android Vibrator service.
    fn trigger_haptic(&self) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let vibrator_service_str = jcall(env, |e| e.new_string("vibrator"))?;
            let vibrator = jcall(env, |e| {
                e.call_method(
                    context,
                    "getSystemService",
                    "(Ljava/lang/String;)Ljava/lang/Object;",
                    &[JValue::Object(&vibrator_service_str.into())],
                )
            })?
            .l()?;

            if !vibrator.as_raw().is_null() {
                let _ = jcall(env, |e| {
                    e.call_method(&vibrator, "vibrate", "(J)V", &[JValue::Long(400)])
                });
            }

            Ok(())
        })
        .map_err(|e| PlatformError::Haptics(format!("trigger_haptic: {e}")))
    }

    /// Plays subtle completion notification chime via `RingtoneManager`.
    fn play_completion_sound(&self) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let ringtone_manager_class =
                jcall(env, |e| e.find_class("android/media/RingtoneManager"))?;

            // RingtoneManager.TYPE_NOTIFICATION = 2
            let uri = jcall(env, |e| {
                e.call_static_method(
                    &ringtone_manager_class,
                    "getDefaultUri",
                    "(I)Landroid/net/Uri;",
                    &[JValue::Int(2)],
                )
            })?
            .l()?;

            if !uri.as_raw().is_null() {
                let ringtone = jcall(env, |e| {
                    e.call_static_method(
                        &ringtone_manager_class,
                        "getRingtone",
                        "(Landroid/content/Context;Landroid/net/Uri;)Landroid/media/Ringtone;",
                        &[JValue::Object(context), JValue::Object(&uri)],
                    )
                })?
                .l()?;

                if !ringtone.as_raw().is_null() {
                    let _ = jcall(env, |e| e.call_method(&ringtone, "play", "()V", &[]));
                }
            }

            Ok(())
        })
        .map_err(|e| PlatformError::Audio(format!("play_completion_sound: {e}")))
    }

    /// Cancels heads-up notification via `NotificationManager`.
    fn cancel_notification(&self) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let notification_service_str = jcall(env, |e| e.new_string("notification"))?;
            let notification_manager = jcall(env, |e| {
                e.call_method(
                    context,
                    "getSystemService",
                    "(Ljava/lang/String;)Ljava/lang/Object;",
                    &[JValue::Object(&notification_service_str.into())],
                )
            })?
            .l()?;

            if !notification_manager.as_raw().is_null() {
                // Cancel notification ID 1001 (matching CompletionAlarmReceiver.NOTIFICATION_ID)
                let _ = jcall(env, |e| {
                    e.call_method(
                        &notification_manager,
                        "cancel",
                        "(I)V",
                        &[JValue::Int(1001)],
                    )
                });
            }

            Ok(())
        })
        .map_err(|e| PlatformError::Notification(format!("cancel_notification: {e}")))
    }

    fn is_foreground(&self) -> bool {
        self.is_foreground()
    }

    fn local_timezone_offset_secs(&self, epoch_secs: u64) -> i32 {
        let offset_res = with_env_and_context(|env, _context| {
            let tz_class = jcall(env, |e| e.find_class("java/util/TimeZone"))?;
            let tz = jcall(env, |e| {
                e.call_static_method(&tz_class, "getDefault", "()Ljava/util/TimeZone;", &[])
            })?
            .l()?;

            let epoch_millis = (epoch_secs as i64).saturating_mul(1000);
            let offset_millis = jcall(env, |e| {
                e.call_method(&tz, "getOffset", "(J)I", &[JValue::Long(epoch_millis)])
            })?
            .i()?;

            Ok(offset_millis / 1000)
        });
        offset_res.unwrap_or(0)
    }
}
