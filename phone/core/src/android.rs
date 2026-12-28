//! The door for Kotlin (ro.noraz.nremote.Core).

use std::{ffi::{CString, c_char, c_int}, sync::Once};

use jni::{JNIEnv, objects::{JClass, JObject, JString}, sys::{jbyteArray, jstring}};

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

pub fn log(s: &str) {
    if let Ok(t) = CString::new(s.replace('\0', " ")) {
        unsafe { __android_log_write(4, c"Nremote".as_ptr(), t.as_ptr()) };
    }
}

fn text(env: &mut JNIEnv, s: &JString) -> String {
    env.get_string(s).map(|s| s.into()).unwrap_or_default()
}

fn give(env: &mut JNIEnv, s: &str) -> jstring {
    env.new_string(s).map(|s| s.into_raw()).unwrap_or(std::ptr::null_mut())
}

/// Empty when all is well, otherwise what went wrong.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_noraz_nremote_Core_start(mut env: JNIEnv, _: JClass, context: JObject, dir: JString, key: JString, name: JString) -> jstring {
    // The system's DNS servers are only known on the Java side.
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        if let (Ok(vm), Ok(c)) = (env.get_java_vm(), env.new_global_ref(&context)) {
            unsafe { iroh::dns::install_android_jni_context(vm.get_java_vm_pointer().cast(), c.as_obj().as_raw().cast()) };
            std::mem::forget(c);
        }
    });
    let (dir, key, name) = (text(&mut env, &dir), text(&mut env, &key), text(&mut env, &name));
    let r = std::panic::catch_unwind(|| crate::start(&dir, &key, &name));
    let e = match r {
        Ok(Ok(())) => String::new(),
        Ok(Err(e)) => format!("{e:#}"),
        Err(_) => "panic".into(),
    };
    give(&mut env, &e)
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_noraz_nremote_Core_stop(_: JNIEnv, _: JClass) {
    let _ = std::panic::catch_unwind(crate::stop);
}

/// Null when there is nothing for a while.
#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_noraz_nremote_Core_next(env: JNIEnv, _: JClass) -> jbyteArray {
    crate::next().and_then(|b| env.byte_array_from_slice(&b).ok()).map(|a| a.into_raw()).unwrap_or(std::ptr::null_mut())
}

#[unsafe(no_mangle)]
pub extern "system" fn Java_ro_noraz_nremote_Core_call(mut env: JNIEnv, _: JClass, q: JString) -> jstring {
    let q = text(&mut env, &q);
    let a = crate::call(&q);
    give(&mut env, &a)
}
