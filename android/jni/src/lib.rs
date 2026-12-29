//! JNI functions of io.ttyusb.TtyUsb
use std::os::fd::{FromRawFd, OwnedFd};
use std::path::Path;

use jni::objects::{JClass, JString};
use jni::sys::{jint, jlong, jstring};
use jni::JNIEnv;
use ttyusb::bridge::{self, Bridge};

#[no_mangle]
pub extern "system" fn Java_io_ttyusb_TtyUsb_nativeStart<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, fd: jint, socket: JString<'l>,
) -> jlong {
    // Safety: Java detached this descriptor, so it is ours to close
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let result = env
        .get_string(&socket)
        .map(String::from)
        .map_err(|e| e.to_string())
        .and_then(|s| bridge::start(fd, Path::new(&s), false).map_err(|e| e.to_string()));
    match result {
        Ok(bridge) => Box::into_raw(Box::new(bridge)) as jlong,
        Err(e) => {
            let _ = env.throw_new("java/io/IOException", e);
            0
        }
    }
}

#[no_mangle]
pub extern "system" fn Java_io_ttyusb_TtyUsb_nativePort<'l>(
    env: JNIEnv<'l>, _: JClass<'l>, handle: jlong,
) -> jstring {
    // Safety: TtyUsb passes a live handle from nativeStart
    let bridge = unsafe { &*(handle as *const Bridge) };
    env.new_string(bridge.port())
        .map_or(std::ptr::null_mut(), |s| s.into_raw())
}

#[no_mangle]
pub extern "system" fn Java_io_ttyusb_TtyUsb_nativeStop<'l>(
    mut env: JNIEnv<'l>, _: JClass<'l>, handle: jlong,
) {
    // Safety: TtyUsb passes each handle here only once
    let bridge = unsafe { Box::from_raw(handle as *mut Bridge) };
    if let Err(e) = bridge.stop() {
        let _ = env.throw_new("java/io/IOException", e.to_string());
    }
}
