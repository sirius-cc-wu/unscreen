//! Android platform adapter utilizing JNI to interact with Android system services.
//!
//! Enforces:
//! - ADR-001 & ADR-002 INV-04 (Alarm Port, Permissions & Sensory Isolation)
//! - AlarmManager.setExactAndAllowWhileIdle with PendingIntent.FLAG_UPDATE_CURRENT | PendingIntent.FLAG_IMMUTABLE
//! - Non-jarring 3-pulse USAGE_ALARM haptics via VibratorManager / Vibrator
//! - Notification cancellation via NotificationManager
//! - Storage resolution via Context.getFilesDir()
//! - Safe single-operation JNI discipline with fail-closed exception handling
//! - Process-wide OnceLock JavaVM and Application Context caching

use jni::objects::{GlobalRef, JObject, JValue};
use jni::JavaVM;
use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Mutex, OnceLock};
use unscreen_core::{
    enqueue_nav_event, requeue_nav_event, CompletionAlarmMode, InstalledApp, LauncherNavEvent,
    PlatformError, PlatformServices, SessionId,
};

/// Constant request code for completion alarm PendingIntent to ensure matching intent filters.
const ALARM_REQUEST_CODE: i32 = 1001;

/// Constant request code for `AlarmClockInfo` showIntent targeting `MainActivity`.
const SHOW_ALARM_REQUEST_CODE: i32 = 1004;

/// Android API level 31 (Android 12 / S).
const ANDROID_API_S: i32 = 31;

/// Android API level 33 (Android 13 / Tiramisu).
const ANDROID_API_TIRAMISU: i32 = 33;

/// Android API level 34 (Android 14 / Upside Down Cake).
const ANDROID_API_UPSIDE_DOWN_CAKE: i32 = 34;

/// Repeat index passed to `VibrationEffect.createWaveform` to play once without looping.
const VIBRATION_NO_REPEAT: i32 = -1;

/// Intent flags for launching an external app from ApplicationContext (`FLAG_ACTIVITY_NEW_TASK | FLAG_ACTIVITY_RESET_TASK_IF_NEEDED`).
const LAUNCH_FLAGS: i32 = 0x10000000 | 0x00200000;

/// Process-wide foreground lifecycle tracker synchronized via JNI hook.
static IS_FOREGROUND: AtomicBool = AtomicBool::new(true);

/// Process-wide queue of launcher navigation and lifecycle events from `MainActivity`.
static NAV_EVENTS: Mutex<VecDeque<LauncherNavEvent>> = Mutex::new(VecDeque::new());

/// Process-wide async notifier woken whenever a new `LauncherNavEvent` is queued.
static NAV_NOTIFY: OnceLock<tokio::sync::Notify> = OnceLock::new();

/// Process-wide cache for JavaVM and Application Context GlobalRef.
static ANDROID_CTX: OnceLock<(JavaVM, GlobalRef)> = OnceLock::new();

/// Returns the process-wide `Notify` woken when `MainActivity` queues a `LauncherNavEvent`.
pub fn nav_notify() -> &'static tokio::sync::Notify {
    NAV_NOTIFY.get_or_init(tokio::sync::Notify::new)
}

/// Enqueues a navigation/lifecycle event, capping the queue at `MAX_NAV_EVENTS`, and wakes listeners if foregrounded.
fn push_nav_event(event: LauncherNavEvent) {
    let mut queue = NAV_EVENTS.lock().unwrap_or_else(|e| e.into_inner());
    enqueue_nav_event(&mut queue, event);
    let is_fg = IS_FOREGROUND.load(Ordering::Acquire);
    drop(queue);
    if is_fg {
        nav_notify().notify_one();
    }
}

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
    let is_fg = foreground != 0;
    let mut queue = NAV_EVENTS.lock().unwrap_or_else(|e| e.into_inner());
    let prev = IS_FOREGROUND.swap(is_fg, Ordering::AcqRel);
    if prev != is_fg {
        enqueue_nav_event(
            &mut queue,
            if is_fg {
                LauncherNavEvent::Resume
            } else {
                LauncherNavEvent::Pause
            },
        );
    }
    drop(queue);
    if is_fg {
        nav_notify().notify_one();
    }
}

/// JNI native hook called from `MainActivity.onNewIntent()` when the Android Home button is pressed.
#[no_mangle]
pub extern "system" fn Java_com_unscreen_MainActivity_nativeOnHomePressed(
    _env: jni::JNIEnv,
    _this: jni::objects::JObject,
) {
    push_nav_event(LauncherNavEvent::Home);
}

/// JNI native hook called from `MainActivity.onBackPressed()`.
#[no_mangle]
pub extern "system" fn Java_com_unscreen_MainActivity_nativeOnBackPressed(
    _env: jni::JNIEnv,
    _this: jni::objects::JObject,
) {
    push_nav_event(LauncherNavEvent::Back);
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
    let global_ctx = env.with_local_frame(16, |local_env| {
        let app_context_val = jcall(local_env, |e| {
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

        jcall(local_env, |e| e.new_global_ref(app_context_obj))
    })?;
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

    env.with_local_frame(64, |local_env| f(local_env, app_ctx.as_obj()))
}

/// Shared intent builder creating explicit Intent via `setClassName` (never `find_class` on `com.unscreen.*`).
fn build_intent_for_class<'local>(
    env: &mut jni::JNIEnv<'local>,
    context: &JObject,
    class_name: &str,
    action: Option<&str>,
) -> Result<JObject<'local>, AndroidJniError> {
    let intent_class = jcall(env, |e| e.find_class("android/content/Intent"))?;
    let intent = jcall(env, |e| e.new_object(&intent_class, "()V", &[]))?;

    let class_str = jcall(env, |e| e.new_string(class_name))?;
    let _ = jcall(env, |e| {
        e.call_method(
            &intent,
            "setClassName",
            "(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;",
            &[JValue::Object(context), JValue::Object(&class_str.into())],
        )
    })?;

    if let Some(action_name) = action {
        let action_str = jcall(env, |e| e.new_string(action_name))?;
        let _ = jcall(env, |e| {
            e.call_method(
                &intent,
                "setAction",
                "(Ljava/lang/String;)Landroid/content/Intent;",
                &[JValue::Object(&action_str.into())],
            )
        })?;
    }

    Ok(intent)
}

/// Shared intent builder creating explicit Intent directed at `CompletionAlarmReceiver`.
fn build_alarm_intent<'local>(
    env: &mut jni::JNIEnv<'local>,
    context: &JObject,
) -> Result<JObject<'local>, AndroidJniError> {
    build_intent_for_class(
        env,
        context,
        "com.unscreen.CompletionAlarmReceiver",
        Some("com.unscreen.ACTION_SESSION_COMPLETED"),
    )
}

/// Fetches an Android system service by name via `Context.getSystemService(String)`.
fn get_system_service<'local>(
    env: &mut jni::JNIEnv<'local>,
    context: &JObject,
    service_name: &str,
) -> Result<JObject<'local>, AndroidJniError> {
    let service_str = jcall(env, |e| e.new_string(service_name))?;
    let service = jcall(env, |e| {
        e.call_method(
            context,
            "getSystemService",
            "(Ljava/lang/String;)Ljava/lang/Object;",
            &[JValue::Object(&service_str.into())],
        )
    })?
    .l()?;
    Ok(service)
}

/// Resolves Android's `AlarmManager` system service, failing closed if null.
fn get_alarm_manager<'local>(
    env: &mut jni::JNIEnv<'local>,
    context: &JObject,
) -> Result<JObject<'local>, AndroidJniError> {
    let alarm_manager = get_system_service(env, context, "alarm")?;

    if alarm_manager.as_raw().is_null() {
        return Err(AndroidJniError::Init("AlarmManager service is null".into()));
    }

    Ok(alarm_manager)
}

/// Cancels any existing slot `1001` broadcast `PendingIntent` if present.
fn cancel_existing_alarm_slot(
    env: &mut jni::JNIEnv,
    context: &JObject,
    alarm_manager: &JObject,
    pending_intent_class: &jni::objects::JClass,
) -> Result<(), AndroidJniError> {
    let lookup_intent = build_alarm_intent(env, context)?;

    // PendingIntent.FLAG_NO_CREATE (0x20000000) | PendingIntent.FLAG_IMMUTABLE (0x04000000)
    let no_create_flags = 0x20000000i32 | 0x04000000i32;
    let existing_pi = jcall(env, |e| {
        e.call_static_method(
            pending_intent_class,
            "getBroadcast",
            "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;",
            &[
                JValue::Object(context),
                JValue::Int(ALARM_REQUEST_CODE),
                JValue::Object(&lookup_intent),
                JValue::Int(no_create_flags),
            ],
        )
    })?
    .l()?;

    if !existing_pi.as_raw().is_null() {
        jcall(env, |e| {
            e.call_method(
                alarm_manager,
                "cancel",
                "(Landroid/app/PendingIntent;)V",
                &[JValue::Object(&existing_pi)],
            )
        })?;

        jcall(env, |e| e.call_method(&existing_pi, "cancel", "()V", &[]))?;
    }

    Ok(())
}

/// Finite 3-pulse vibration waveform for baseline Gentle completion (`AW7`).
const GENTLE_WAVEFORM: [i64; 6] = [0, 350, 150, 350, 150, 500];

/// Reads `android.os.Build.VERSION.SDK_INT`.
fn read_sdk_int(env: &mut jni::JNIEnv) -> Result<i32, AndroidJniError> {
    let build_version_class = jcall(env, |e| e.find_class("android/os/Build$VERSION"))?;
    let sdk_int = jcall(env, |e| {
        e.get_static_field(&build_version_class, "SDK_INT", "I")
    })?
    .i()?;
    Ok(sdk_int)
}

/// Resolves the default `Vibrator` from `VibratorManager` on API 31+.
fn get_vibrator_from_manager<'local>(
    env: &mut jni::JNIEnv<'local>,
    context: &JObject,
) -> Result<Option<JObject<'local>>, AndroidJniError> {
    let vibrator_manager = get_system_service(env, context, "vibrator_manager")?;
    if vibrator_manager.as_raw().is_null() {
        return Ok(None);
    }

    let vibrator = jcall(env, |e| {
        e.call_method(
            &vibrator_manager,
            "getDefaultVibrator",
            "()Landroid/os/Vibrator;",
            &[],
        )
    })?
    .l()?;
    if vibrator.as_raw().is_null() {
        return Ok(None);
    }

    Ok(Some(vibrator))
}

/// Resolves the device `Vibrator` via `VibratorManager` on API 31+ with `VIBRATOR_SERVICE` fallback.
fn get_vibrator<'local>(
    env: &mut jni::JNIEnv<'local>,
    context: &JObject,
    sdk_int: i32,
) -> Result<JObject<'local>, AndroidJniError> {
    if sdk_int >= ANDROID_API_S {
        if let Some(vibrator) = get_vibrator_from_manager(env, context)? {
            return Ok(vibrator);
        }
    }

    get_system_service(env, context, "vibrator")
}

/// Builds the non-looping 3-pulse `VibrationEffect` waveform.
fn create_gentle_vibration_effect<'local>(
    env: &mut jni::JNIEnv<'local>,
) -> Result<JObject<'local>, AndroidJniError> {
    let pattern = jcall(env, |e| e.new_long_array(GENTLE_WAVEFORM.len() as i32))?;
    jcall(env, |e| {
        e.set_long_array_region(&pattern, 0, &GENTLE_WAVEFORM)
    })?;
    let effect_class = jcall(env, |e| e.find_class("android/os/VibrationEffect"))?;
    let pattern_obj: JObject = pattern.into();
    let effect = jcall(env, |e| {
        e.call_static_method(
            &effect_class,
            "createWaveform",
            "([JI)Landroid/os/VibrationEffect;",
            &[
                JValue::Object(&pattern_obj),
                JValue::Int(VIBRATION_NO_REPEAT),
            ],
        )
    })?
    .l()?;
    Ok(effect)
}

/// Dispatches `effect` using `VibrationAttributes` (`USAGE_ALARM`) on API 33+.
fn vibrate_with_vibration_attributes(
    env: &mut jni::JNIEnv,
    vibrator: &JObject,
    effect: &JObject,
) -> Result<(), AndroidJniError> {
    let attrs_class = jcall(env, |e| e.find_class("android/os/VibrationAttributes"))?;
    let usage_alarm = jcall(env, |e| {
        e.get_static_field(&attrs_class, "USAGE_ALARM", "I")
    })?
    .i()?;
    let builder_class = jcall(env, |e| {
        e.find_class("android/os/VibrationAttributes$Builder")
    })?;
    let builder = jcall(env, |e| e.new_object(&builder_class, "()V", &[]))?;
    let _ = jcall(env, |e| {
        e.call_method(
            &builder,
            "setUsage",
            "(I)Landroid/os/VibrationAttributes$Builder;",
            &[JValue::Int(usage_alarm)],
        )
    })?;
    let attrs = jcall(env, |e| {
        e.call_method(&builder, "build", "()Landroid/os/VibrationAttributes;", &[])
    })?
    .l()?;
    let _ = jcall(env, |e| {
        e.call_method(
            vibrator,
            "vibrate",
            "(Landroid/os/VibrationEffect;Landroid/os/VibrationAttributes;)V",
            &[JValue::Object(effect), JValue::Object(&attrs)],
        )
    })?;
    Ok(())
}

/// Dispatches `effect` using `AudioAttributes` (`USAGE_ALARM`) on API 30–32.
fn vibrate_with_audio_attributes(
    env: &mut jni::JNIEnv,
    vibrator: &JObject,
    effect: &JObject,
) -> Result<(), AndroidJniError> {
    let attrs_class = jcall(env, |e| e.find_class("android/media/AudioAttributes"))?;
    let usage_alarm = jcall(env, |e| {
        e.get_static_field(&attrs_class, "USAGE_ALARM", "I")
    })?
    .i()?;
    let content_type = jcall(env, |e| {
        e.get_static_field(&attrs_class, "CONTENT_TYPE_SONIFICATION", "I")
    })?
    .i()?;
    let builder_class = jcall(env, |e| {
        e.find_class("android/media/AudioAttributes$Builder")
    })?;
    let builder = jcall(env, |e| e.new_object(&builder_class, "()V", &[]))?;
    let _ = jcall(env, |e| {
        e.call_method(
            &builder,
            "setUsage",
            "(I)Landroid/media/AudioAttributes$Builder;",
            &[JValue::Int(usage_alarm)],
        )
    })?;
    let _ = jcall(env, |e| {
        e.call_method(
            &builder,
            "setContentType",
            "(I)Landroid/media/AudioAttributes$Builder;",
            &[JValue::Int(content_type)],
        )
    })?;
    let attrs = jcall(env, |e| {
        e.call_method(&builder, "build", "()Landroid/media/AudioAttributes;", &[])
    })?
    .l()?;
    let _ = jcall(env, |e| {
        e.call_method(
            vibrator,
            "vibrate",
            "(Landroid/os/VibrationEffect;Landroid/media/AudioAttributes;)V",
            &[JValue::Object(effect), JValue::Object(&attrs)],
        )
    })?;
    Ok(())
}

/// Dispatches `effect` with `USAGE_ALARM` attributes via `VibrationAttributes` (API 33+) or `AudioAttributes` (API 30–32).
fn vibrate_with_alarm_usage(
    env: &mut jni::JNIEnv,
    vibrator: &JObject,
    effect: &JObject,
    sdk_int: i32,
) -> Result<(), AndroidJniError> {
    if sdk_int >= ANDROID_API_TIRAMISU {
        return vibrate_with_vibration_attributes(env, vibrator, effect);
    }

    vibrate_with_audio_attributes(env, vibrator, effect)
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
    .map_err(|e| PlatformError::Storage(format!("get_files_dir: {e}")))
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
    /// Schedules an exact OS alarm using `AlarmManager.setAlarmClock()` (`WakeUp`) or
    /// `AlarmManager.setExactAndAllowWhileIdle()` (`Gentle`).
    /// Pre-constructs all replacement JNI objects before cancelling slot `1001`.
    fn schedule_completion_alarm(
        &self,
        session_id: SessionId,
        target_epoch_secs: u64,
        mode: CompletionAlarmMode,
    ) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            // 1. Pre-construct replacement Intent, extras, AlarmManager, and AlarmClockInfo BEFORE cancelling slot 1001.
            let intent = build_alarm_intent(env, context)?;

            let session_id_key = jcall(env, |e| e.new_string("session_id"))?;
            let _ = jcall(env, |e| {
                e.call_method(
                    &intent,
                    "putExtra",
                    "(Ljava/lang/String;J)Landroid/content/Intent;",
                    &[
                        JValue::Object(&session_id_key.into()),
                        JValue::Long(session_id as i64),
                    ],
                )
            })?;

            let wake_up_key = jcall(env, |e| e.new_string("wake_up_alarm"))?;
            let wake_up_flag = u8::from(mode == CompletionAlarmMode::WakeUp);
            let _ = jcall(env, |e| {
                e.call_method(
                    &intent,
                    "putExtra",
                    "(Ljava/lang/String;Z)Landroid/content/Intent;",
                    &[
                        JValue::Object(&wake_up_key.into()),
                        JValue::Bool(wake_up_flag),
                    ],
                )
            })?;

            let pending_intent_class =
                jcall(env, |e| e.find_class("android/app/PendingIntent"))?;

            let alarm_manager = get_alarm_manager(env, context)?;

            let target_millis = (target_epoch_secs as i64).saturating_mul(1000);
            // PendingIntent.FLAG_UPDATE_CURRENT (0x08000000) | PendingIntent.FLAG_IMMUTABLE (0x04000000)
            let update_flags = 0x08000000i32 | 0x04000000i32;

            let alarm_clock_info = if mode == CompletionAlarmMode::WakeUp {
                let show_intent =
                    build_intent_for_class(env, context, "com.unscreen.MainActivity", None)?;
                let show_pending_intent = jcall(env, |e| {
                    e.call_static_method(
                        &pending_intent_class,
                        "getActivity",
                        "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;",
                        &[
                            JValue::Object(context),
                            JValue::Int(SHOW_ALARM_REQUEST_CODE),
                            JValue::Object(&show_intent),
                            JValue::Int(update_flags),
                        ],
                    )
                })?
                .l()?;

                let alarm_clock_info_class =
                    jcall(env, |e| e.find_class("android/app/AlarmManager$AlarmClockInfo"))?;
                let info = jcall(env, |e| {
                    e.new_object(
                        &alarm_clock_info_class,
                        "(JLandroid/app/PendingIntent;)V",
                        &[
                            JValue::Long(target_millis),
                            JValue::Object(&show_pending_intent),
                        ],
                    )
                })?;
                Some(info)
            } else {
                None
            };

            // 2. Cancel existing slot 1001 alarm + PendingIntent (clears any previous setAlarmClock badge).
            cancel_existing_alarm_slot(env, context, &alarm_manager, &pending_intent_class)?;

            // 3. Create new broadcast PendingIntent for slot 1001 and schedule the requested alarm mode.
            let pending_intent = jcall(env, |e| {
                e.call_static_method(
                    &pending_intent_class,
                    "getBroadcast",
                    "(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;",
                    &[
                        JValue::Object(context),
                        JValue::Int(ALARM_REQUEST_CODE),
                        JValue::Object(&intent),
                        JValue::Int(update_flags),
                    ],
                )
            })?
            .l()?;

            if let Some(info) = alarm_clock_info {
                let _ = jcall(env, |e| {
                    e.call_method(
                        &alarm_manager,
                        "setAlarmClock",
                        "(Landroid/app/AlarmManager$AlarmClockInfo;Landroid/app/PendingIntent;)V",
                        &[JValue::Object(&info), JValue::Object(&pending_intent)],
                    )
                })?;
            } else {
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
            }

            Ok(())
        })
        .map_err(|e| PlatformError::Alarm(format!("schedule_completion_alarm: {e}")))
    }

    /// Starts `WakeupAlarmService` from foreground context (`started_as_foreground = false`).
    fn start_wakeup_alarm(&self, session_id: SessionId) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let intent = build_intent_for_class(
                env,
                context,
                "com.unscreen.WakeupAlarmService",
                Some("com.unscreen.ACTION_START_WAKEUP_ALARM"),
            )?;

            let session_id_key = jcall(env, |e| e.new_string("session_id"))?;
            let _ = jcall(env, |e| {
                e.call_method(
                    &intent,
                    "putExtra",
                    "(Ljava/lang/String;J)Landroid/content/Intent;",
                    &[
                        JValue::Object(&session_id_key.into()),
                        JValue::Long(session_id as i64),
                    ],
                )
            })?;

            let fg_key = jcall(env, |e| e.new_string("started_as_foreground"))?;
            let _ = jcall(env, |e| {
                e.call_method(
                    &intent,
                    "putExtra",
                    "(Ljava/lang/String;Z)Landroid/content/Intent;",
                    &[JValue::Object(&fg_key.into()), JValue::Bool(0)],
                )
            })?;

            let _ = jcall(env, |e| {
                e.call_method(
                    context,
                    "startService",
                    "(Landroid/content/Intent;)Landroid/content/ComponentName;",
                    &[JValue::Object(&intent)],
                )
            })?;

            Ok(())
        })
        .map_err(|e| PlatformError::Alarm(format!("start_wakeup_alarm: {e}")))
    }

    /// Stops `WakeupAlarmService` via `Context.stopService`.
    fn stop_wakeup_alarm(&self) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let intent =
                build_intent_for_class(env, context, "com.unscreen.WakeupAlarmService", None)?;
            let _ = jcall(env, |e| {
                e.call_method(
                    context,
                    "stopService",
                    "(Landroid/content/Intent;)Z",
                    &[JValue::Object(&intent)],
                )
            })?;
            Ok(())
        })
        .map_err(|e| PlatformError::Alarm(format!("stop_wakeup_alarm: {e}")))
    }

    /// Best-effort check on Android 14+ (API 34+) to open full-screen intent settings if not yet granted.
    fn ensure_full_screen_intent_permission(&self) {
        let _ = with_env_and_context(|env, context| {
            if read_sdk_int(env)? < ANDROID_API_UPSIDE_DOWN_CAKE {
                return Ok(());
            }

            let notification_manager = get_system_service(env, context, "notification")?;
            if notification_manager.as_raw().is_null() {
                return Ok(());
            }

            let can_use = jcall(env, |e| {
                e.call_method(&notification_manager, "canUseFullScreenIntent", "()Z", &[])
            })?
            .z()?;
            if can_use {
                return Ok(());
            }

            let pkg_obj = jcall(env, |e| {
                e.call_method(context, "getPackageName", "()Ljava/lang/String;", &[])
            })?
            .l()?;
            if pkg_obj.as_raw().is_null() {
                return Ok(());
            }
            let pkg_jstr: jni::objects::JString = pkg_obj.into();
            let package_name: String = jcall(env, |e| e.get_string(&pkg_jstr))?.into();
            if package_name.is_empty() {
                return Ok(());
            }

            let uri_class = jcall(env, |e| e.find_class("android/net/Uri"))?;
            let uri_str = jcall(env, |e| e.new_string(format!("package:{package_name}")))?;
            let uri = jcall(env, |e| {
                e.call_static_method(
                    &uri_class,
                    "parse",
                    "(Ljava/lang/String;)Landroid/net/Uri;",
                    &[JValue::Object(&uri_str.into())],
                )
            })?
            .l()?;
            if uri.as_raw().is_null() {
                return Ok(());
            }

            let intent_class = jcall(env, |e| e.find_class("android/content/Intent"))?;
            let action_str = jcall(env, |e| {
                e.new_string("android.settings.MANAGE_APP_USE_FULL_SCREEN_INTENT")
            })?;
            let intent = jcall(env, |e| {
                e.new_object(
                    &intent_class,
                    "(Ljava/lang/String;Landroid/net/Uri;)V",
                    &[JValue::Object(&action_str.into()), JValue::Object(&uri)],
                )
            })?;

            // Intent.FLAG_ACTIVITY_NEW_TASK (0x10000000) is required when starting an Activity from ApplicationContext.
            let _ = jcall(env, |e| {
                e.call_method(
                    &intent,
                    "addFlags",
                    "(I)Landroid/content/Intent;",
                    &[JValue::Int(0x10000000i32)],
                )
            })?;

            jcall(env, |e| {
                e.call_method(
                    context,
                    "startActivity",
                    "(Landroid/content/Intent;)V",
                    &[JValue::Object(&intent)],
                )
            })?;

            Ok(())
        });
    }

    /// Cancels scheduled completion alarm using `PendingIntent.FLAG_NO_CREATE | PendingIntent.FLAG_IMMUTABLE`.
    fn cancel_completion_alarm(&self) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let pending_intent_class = jcall(env, |e| e.find_class("android/app/PendingIntent"))?;
            let alarm_manager = get_alarm_manager(env, context)?;

            cancel_existing_alarm_slot(env, context, &alarm_manager, &pending_intent_class)?;

            Ok(())
        })
        .map_err(|e| PlatformError::Alarm(format!("cancel_completion_alarm: {e}")))
    }

    /// Triggers finite 3-pulse `USAGE_ALARM` haptic feedback via Android `VibratorManager` / `Vibrator`.
    fn trigger_haptic(&self) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let sdk_int = read_sdk_int(env)?;
            let vibrator = get_vibrator(env, context, sdk_int)?;
            if vibrator.as_raw().is_null() {
                return Ok(());
            }

            let has_vibrator =
                jcall(env, |e| e.call_method(&vibrator, "hasVibrator", "()Z", &[]))?.z()?;
            if !has_vibrator {
                return Ok(());
            }

            let effect = create_gentle_vibration_effect(env)?;
            vibrate_with_alarm_usage(env, &vibrator, &effect, sdk_int)
        })
        .map_err(|e| PlatformError::Haptics(format!("trigger_haptic: {e}")))
    }

    /// Cancels heads-up notification via `NotificationManager`.
    fn cancel_notification(&self) -> Result<(), PlatformError> {
        with_env_and_context(|env, context| {
            let notification_manager = get_system_service(env, context, "notification")?;

            if !notification_manager.as_raw().is_null() {
                // Cancel notification ID 1001 (matching CompletionAlarmReceiver.NOTIFICATION_ID)
                jcall(env, |e| {
                    e.call_method(
                        &notification_manager,
                        "cancel",
                        "(I)V",
                        &[JValue::Int(1001)],
                    )
                })?;
            }

            Ok(())
        })
        .map_err(|e| PlatformError::Notification(format!("cancel_notification: {e}")))
    }

    fn is_foreground(&self) -> bool {
        IS_FOREGROUND.load(Ordering::Acquire)
    }

    fn requeue_nav_event(&self, event: LauncherNavEvent) {
        let mut queue = NAV_EVENTS.lock().unwrap_or_else(|e| e.into_inner());
        requeue_nav_event(&mut queue, event);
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

    /// Queries launchable activities via `PackageManager.queryIntentActivities` (`ACTION_MAIN` + `CATEGORY_LAUNCHER`).
    fn list_installed_apps(&self) -> Result<Vec<InstalledApp>, PlatformError> {
        with_env_and_context(|env, context| {
            let pm = jcall(env, |e| {
                e.call_method(
                    context,
                    "getPackageManager",
                    "()Landroid/content/pm/PackageManager;",
                    &[],
                )
            })?
            .l()?;
            if pm.as_raw().is_null() {
                return Err(AndroidJniError::Init(
                    "getPackageManager returned null".into(),
                ));
            }

            let intent_class = jcall(env, |e| e.find_class("android/content/Intent"))?;
            let action_str = jcall(env, |e| e.new_string("android.intent.action.MAIN"))?;
            let intent = jcall(env, |e| {
                e.new_object(
                    &intent_class,
                    "(Ljava/lang/String;)V",
                    &[JValue::Object(&action_str.into())],
                )
            })?;
            let category_str = jcall(env, |e| e.new_string("android.intent.category.LAUNCHER"))?;
            let _ = jcall(env, |e| {
                e.call_method(
                    &intent,
                    "addCategory",
                    "(Ljava/lang/String;)Landroid/content/Intent;",
                    &[JValue::Object(&category_str.into())],
                )
            })?;

            let list = jcall(env, |e| {
                e.call_method(
                    &pm,
                    "queryIntentActivities",
                    "(Landroid/content/Intent;I)Ljava/util/List;",
                    &[JValue::Object(&intent), JValue::Int(0)],
                )
            })?
            .l()?;
            if list.as_raw().is_null() {
                return Ok(Vec::new());
            }

            let size = jcall(env, |e| e.call_method(&list, "size", "()I", &[]))?.i()?;
            let mut apps = Vec::with_capacity(size.max(0) as usize);

            for idx in 0..size {
                // Isolate each ResolveInfo lookup in its own local ref frame so a single
                // malformed/null entry cannot fail the entire app list or exhaust local refs.
                let entry_res: Result<Option<InstalledApp>, AndroidJniError> = env
                    .with_local_frame(16, |iter_env| {
                        let resolve_info = jcall(iter_env, |e| {
                            e.call_method(
                                &list,
                                "get",
                                "(I)Ljava/lang/Object;",
                                &[JValue::Int(idx)],
                            )
                        })?
                        .l()?;
                        if resolve_info.as_raw().is_null() {
                            return Ok(None);
                        }

                        let activity_info = jcall(iter_env, |e| {
                            e.get_field(
                                &resolve_info,
                                "activityInfo",
                                "Landroid/content/pm/ActivityInfo;",
                            )
                        })?
                        .l()?;
                        if activity_info.as_raw().is_null() {
                            return Ok(None);
                        }

                        let pkg_obj = jcall(iter_env, |e| {
                            e.get_field(&activity_info, "packageName", "Ljava/lang/String;")
                        })?
                        .l()?;
                        if pkg_obj.as_raw().is_null() {
                            return Ok(None);
                        }
                        let pkg_jstr: jni::objects::JString = pkg_obj.into();
                        let package_name: String =
                            jcall(iter_env, |e| e.get_string(&pkg_jstr))?.into();
                        if package_name.is_empty() {
                            return Ok(None);
                        }

                        let act_obj = jcall(iter_env, |e| {
                            e.get_field(&activity_info, "name", "Ljava/lang/String;")
                        })?
                        .l()?;
                        if act_obj.as_raw().is_null() {
                            return Ok(None);
                        }
                        let act_jstr: jni::objects::JString = act_obj.into();
                        let activity_name: String =
                            jcall(iter_env, |e| e.get_string(&act_jstr))?.into();
                        if activity_name.is_empty() {
                            return Ok(None);
                        }

                        let label =
                            read_resolve_info_label(iter_env, &resolve_info, &pm, &package_name);

                        Ok(Some(InstalledApp {
                            package_name,
                            activity_name,
                            label,
                        }))
                    });

                if let Ok(Some(app)) = entry_res {
                    apps.push(app);
                }
            }

            Ok(apps)
        })
        .map_err(|e| PlatformError::Launcher(format!("list_installed_apps: {e}")))
    }

    /// Launches an installed app activity with `ACTION_MAIN`, `CATEGORY_LAUNCHER`, and task-reset flags.
    fn launch_app(&self, package_name: &str, activity_name: &str) -> Result<(), PlatformError> {
        if package_name.trim().is_empty() || activity_name.trim().is_empty() {
            return Err(PlatformError::Launcher(
                "launch_app: package_name and activity_name must be non-empty".into(),
            ));
        }

        with_env_and_context(|env, context| {
            let intent_class = jcall(env, |e| e.find_class("android/content/Intent"))?;
            let action_str = jcall(env, |e| e.new_string("android.intent.action.MAIN"))?;
            let intent = jcall(env, |e| {
                e.new_object(
                    &intent_class,
                    "(Ljava/lang/String;)V",
                    &[JValue::Object(&action_str.into())],
                )
            })?;

            let category_str = jcall(env, |e| e.new_string("android.intent.category.LAUNCHER"))?;
            let _ = jcall(env, |e| {
                e.call_method(
                    &intent,
                    "addCategory",
                    "(Ljava/lang/String;)Landroid/content/Intent;",
                    &[JValue::Object(&category_str.into())],
                )
            })?;

            let component_class = jcall(env, |e| e.find_class("android/content/ComponentName"))?;
            let pkg_str = jcall(env, |e| e.new_string(package_name))?;
            let act_str = jcall(env, |e| e.new_string(activity_name))?;
            let component = jcall(env, |e| {
                e.new_object(
                    &component_class,
                    "(Ljava/lang/String;Ljava/lang/String;)V",
                    &[
                        JValue::Object(&pkg_str.into()),
                        JValue::Object(&act_str.into()),
                    ],
                )
            })?;

            let _ = jcall(env, |e| {
                e.call_method(
                    &intent,
                    "setComponent",
                    "(Landroid/content/ComponentName;)Landroid/content/Intent;",
                    &[JValue::Object(&component)],
                )
            })?;

            let _ = jcall(env, |e| {
                e.call_method(
                    &intent,
                    "addFlags",
                    "(I)Landroid/content/Intent;",
                    &[JValue::Int(LAUNCH_FLAGS)],
                )
            })?;

            jcall(env, |e| {
                e.call_method(
                    context,
                    "startActivity",
                    "(Landroid/content/Intent;)V",
                    &[JValue::Object(&intent)],
                )
            })?;

            Ok(())
        })
        .map_err(|e| PlatformError::Launcher(format!("launch_app: {e}")))
    }

    /// Pops the next queued navigation or lifecycle event if foregrounded, recovering poisoned locks safely.
    fn poll_nav_event(&self) -> Option<LauncherNavEvent> {
        let mut queue = NAV_EVENTS.lock().unwrap_or_else(|e| e.into_inner());
        if !IS_FOREGROUND.load(Ordering::Acquire) {
            return None;
        }
        queue.pop_front()
    }
}

/// Reads `ResolveInfo.loadLabel(pm).toString()`, falling back to `fallback_package_name` if null/empty/throwing.
fn read_resolve_info_label(
    env: &mut jni::JNIEnv,
    resolve_info: &JObject,
    pm: &JObject,
    fallback_package_name: &str,
) -> String {
    let res: Result<String, AndroidJniError> = (|| {
        let label_cs = jcall(env, |e| {
            e.call_method(
                resolve_info,
                "loadLabel",
                "(Landroid/content/pm/PackageManager;)Ljava/lang/CharSequence;",
                &[JValue::Object(pm)],
            )
        })?
        .l()?;
        if label_cs.as_raw().is_null() {
            return Ok(fallback_package_name.to_string());
        }

        let label_str_obj = jcall(env, |e| {
            e.call_method(&label_cs, "toString", "()Ljava/lang/String;", &[])
        })?
        .l()?;
        if label_str_obj.as_raw().is_null() {
            return Ok(fallback_package_name.to_string());
        }

        let label_jstr: jni::objects::JString = label_str_obj.into();
        let label: String = jcall(env, |e| e.get_string(&label_jstr))?.into();
        if label.trim().is_empty() {
            Ok(fallback_package_name.to_string())
        } else {
            Ok(label)
        }
    })();

    res.unwrap_or_else(|_| fallback_package_name.to_string())
}
