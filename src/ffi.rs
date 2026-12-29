//! The Android API. BoltFFI generates the Kotlin and JNI code from this.
use std::os::fd::{FromRawFd, OwnedFd};
use std::path::Path;
use std::sync::Mutex;

use boltffi::*;

use crate::bridge::{self, Bridge};

#[export]
pub struct SerialBridge {
    port: String,
    bridge: Mutex<Option<Bridge>>,
}

#[export]
impl SerialBridge {
    /// Takes ownership of `fd`, which the caller must have detached
    pub fn new(fd: i32, socket: String) -> Result<Self, String> {
        // Safety: the descriptor was detached, so it is ours to close
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        let bridge = bridge::start(fd, Path::new(&socket), false).map_err(|e| e.to_string())?;
        Ok(Self {
            port: bridge.port().to_string(),
            bridge: Mutex::new(Some(bridge)),
        })
    }

    pub fn port(&self) -> String {
        self.port.clone()
    }

    /// Stops the bridge and reports why it failed, if it did
    pub fn stop(&self) -> Result<(), String> {
        let bridge = self.bridge.lock().map_err(|e| e.to_string())?.take();
        bridge.map_or(Ok(()), |b| b.stop().map_err(|e| e.to_string()))
    }
}
