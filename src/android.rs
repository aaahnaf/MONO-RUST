//! Runtime permission for reading music files.
use jni::{JNIEnv, JavaVM, objects::{JObject, JValue}};

fn with_env<R>(f: impl FnOnce(&mut JNIEnv, &JObject) -> jni::errors::Result<R>) -> Option<R> {
    let c = ndk_context::android_context();
    let vm = unsafe { JavaVM::from_raw(c.vm().cast()) }.ok()?;
    let mut env = vm.attach_current_thread().ok()?;
    let activity = unsafe { JObject::from_raw(c.context().cast()) };
    f(&mut env, &activity).ok()
}

fn permission(env: &mut JNIEnv) -> jni::errors::Result<String> {
    let sdk = env.get_static_field("android/os/Build$VERSION", "SDK_INT", "I")?.i()?;
    Ok(if sdk >= 33 { "android.permission.READ_MEDIA_AUDIO" } else { "android.permission.READ_EXTERNAL_STORAGE" }.into())
}

pub fn has_permission() -> bool {
    with_env(|env, act| {
        let perm = permission(env)?;
        let name = env.new_string(perm)?;
        let r = env.call_method(act, "checkSelfPermission", "(Ljava/lang/String;)I", &[JValue::Object(&name)])?.i()?;
        Ok(r == 0)
    })
    .unwrap_or(false)
}

pub fn request_permission() {
    with_env(|env, act| {
        let perm = permission(env)?;
        let name = env.new_string(perm)?;
        let arr = env.new_object_array(1, "java/lang/String", &name)?;
        env.call_method(act, "requestPermissions", "([Ljava/lang/String;I)V", &[JValue::Object(&arr), JValue::Int(7)])?;
        Ok(())
    });
}
