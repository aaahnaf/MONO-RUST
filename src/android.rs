//! Android glue: permissions, lock-screen/notification updates and remote commands.
#[cfg(target_os = "android")]
use jni::{JNIEnv, JavaVM, objects::{JObject, JValue}};
#[cfg(target_os = "android")]
use std::sync::atomic::{AtomicPtr, Ordering};

/// The Activity. `ndk_context` only holds the Application, which cannot ask for
/// permissions and does not have our `mediaUpdate` method.
#[cfg(target_os = "android")]
static ACTIVITY: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(std::ptr::null_mut());

#[cfg(target_os = "android")]
pub fn set_activity(ptr: *mut std::ffi::c_void) {
    ACTIVITY.store(ptr, Ordering::SeqCst);
}

#[cfg(target_os = "android")]
fn with_env<R>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<R>) -> Option<R> {
    let c = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(c.vm().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let ptr = ACTIVITY.load(Ordering::SeqCst);
    if ptr.is_null() {
        return None;
    }
    let activity = unsafe { JObject::from_raw(ptr.cast()) };
    let r = f(&mut env, &activity);
    if r.is_err() {
        let _ = env.exception_clear();
    }
    r.ok()
}

#[cfg(target_os = "android")]
fn sdk(env: &mut JNIEnv) -> jni::errors::Result<i32> {
    env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()
}

#[cfg(target_os = "android")]
pub fn has_permission() -> bool {
    with_env(|env, act| {
        let name = if sdk(env)? >= 33 { "android.permission.READ_MEDIA_AUDIO" } else { "android.permission.READ_EXTERNAL_STORAGE" };
        let name = env.new_string(name)?;
        Ok(env.call_method(act, "checkSelfPermission", "(Ljava/lang/String;)I", &[JValue::Object(&name)])?.i()? == 0)
    })
    .unwrap_or(false)
}

#[cfg(target_os = "android")]
pub fn request_permission() {
    with_env(|env, act| {
        let names: &[&str] = if sdk(env)? >= 33 {
            &["android.permission.READ_MEDIA_AUDIO", "android.permission.POST_NOTIFICATIONS"]
        } else {
            &["android.permission.READ_EXTERNAL_STORAGE"]
        };
        let arr = env.new_object_array(names.len() as i32, "java/lang/String", JObject::null())?;
        for (i, n) in names.iter().enumerate() {
            let s = env.new_string(*n)?;
            env.set_object_array_element(&arr, i as i32, &s)?;
        }
        env.call_method(act, "requestPermissions", "([Ljava/lang/String;I)V", &[JValue::Object(&arr), JValue::Int(7)])?;
        Ok(())
    });
}

/// Updates the media notification and lock screen controls.
#[cfg(target_os = "android")]
pub fn media_update(title: &str, artist: &str, playing: bool, pos_ms: i64, dur_ms: i64) {
    with_env(|env, act| {
        let (t, a) = (env.new_string(title)?, env.new_string(artist)?);
        env.call_method(
            act,
            "mediaUpdate",
            "(Ljava/lang/String;Ljava/lang/String;ZJJ)V",
            &[JValue::Object(&t), JValue::Object(&a), JValue::Bool(playing as u8), JValue::Long(pos_ms), JValue::Long(dur_ms)],
        )?;
        Ok(())
    });
}

/// Buttons on the lock screen, the notification and headsets arrive here.
#[cfg(target_os = "android")]
#[unsafe(no_mangle)]
pub extern "system" fn Java_com_mono_player_PlayerService_nativeCommand(
    _env: JNIEnv,
    _class: jni::objects::JClass,
    code: jni::sys::jint,
    arg: jni::sys::jlong,
) {
    crate::engine::remote(code, arg);
}

#[cfg(not(target_os = "android"))]
pub fn has_permission() -> bool {
    true
}
#[cfg(not(target_os = "android"))]
pub fn request_permission() {}
#[cfg(not(target_os = "android"))]
pub fn media_update(_: &str, _: &str, _: bool, _: i64, _: i64) {}
