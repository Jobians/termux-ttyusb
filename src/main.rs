mod launcher;

use std::os::fd::{FromRawFd, OwnedFd};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use std::{env, fs, thread};

use ttyusb::{bridge, Result};

static TERMINATED: AtomicBool = AtomicBool::new(false);

extern "C" fn terminate(_: libc::c_int) {
    TERMINATED.store(true, Ordering::SeqCst);
}

/// The Termux side of the bridge: runs until the launcher is gone
fn run_bridge(args: &[String]) -> Result<i32> {
    let port_file = env::var("TTYUSB_PORT_FILE")?;
    let socket = PathBuf::from(env::var_os("TTYUSB_SOCKET").ok_or("TTYUSB_SOCKET is not set")?);
    let parent: libc::pid_t = env::var("TTYUSB_PARENT")?.parse()?;
    let debug = env::var("TTYUSB_DEBUG").is_ok_and(|v| v == "1");
    let fd: i32 = args.first().ok_or("no USB file descriptor")?.parse()?;
    // Safety: termux-usb passes us ownership of this open descriptor
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };

    let handler: extern "C" fn(libc::c_int) = terminate;
    unsafe { libc::signal(libc::SIGTERM, handler as libc::sighandler_t) };

    let bridge = bridge::start(fd, &socket, debug)?;
    let tmp = format!("{port_file}.tmp");
    fs::write(&tmp, bridge.port())?;
    fs::rename(&tmp, &port_file)?;

    while bridge.is_running()
        && !TERMINATED.load(Ordering::SeqCst)
        && unsafe { libc::kill(parent, 0) } == 0
    {
        thread::sleep(Duration::from_millis(50));
    }
    bridge.stop()?;
    Ok(0)
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    // termux-usb runs this same program again, with the USB fd as argument
    let result = if env::var_os("TTYUSB_PORT_FILE").is_some() {
        run_bridge(&args)
    } else {
        launcher::run(args)
    };
    match result {
        Ok(code) => std::process::exit(code),
        Err(e) => {
            eprintln!("ttyusb: {e}");
            std::process::exit(1);
        }
    }
}
