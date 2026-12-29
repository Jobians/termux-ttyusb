use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use crate::Result;

const USAGE: &str = "usage: ttyusb [-d /dev/bus/usb/BBB/DDD] COMMAND [ARGS...]";

extern "C" fn ignore(_: libc::c_int) {}

fn find_device() -> Result<String> {
    let out = Command::new("termux-usb").arg("-l").output()?;
    let text = String::from_utf8_lossy(&out.stdout);
    let found: Vec<&str> = text.split('"').filter(|s| s.starts_with("/dev/")).collect();
    match found[..] {
        [one] => Ok(one.to_string()),
        [] => Err("no USB device found".into()),
        _ => Err(format!("several devices, choose with -d: {found:?}").into()),
    }
}

fn wait_for_port(file: &std::path::Path, bridge: &mut Child) -> Option<String> {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(60) {
        if let Ok(port) = fs::read_to_string(file) {
            return Some(port);
        }
        if bridge.try_wait().ok()?.is_some() {
            // the bridge may outlive termux-usb, so allow it a moment
            thread::sleep(Duration::from_secs(3));
            return fs::read_to_string(file).ok();
        }
        thread::sleep(Duration::from_millis(100));
    }
    None
}

pub fn run(mut args: Vec<String>) -> Result<i32> {
    let mut device = None;
    if args.len() >= 2 && args[0] == "-d" {
        device = Some(args.remove(1));
        args.remove(0);
    }
    if args.is_empty() || args[0] == "-h" || args[0] == "--help" {
        println!("{USAGE}");
        return Ok(0);
    }
    let me = env::current_exe()?;
    let proot = me.with_file_name("ttyusb-proot");
    let device = match device {
        Some(d) => d,
        None => find_device()?,
    };
    // An older ttyusb-proot would still use TCP and fail halfway through
    if !fs::read(&proot)?.windows(13).any(|w| w == b"TTYUSB_SOCKET") {
        return Err("ttyusb-proot is out of date, run proot/build.sh again".into());
    }

    let pid = std::process::id();
    let port_file = env::temp_dir().join(format!("ttyusb-{pid}.port"));
    let socket = env::temp_dir().join(format!("ttyusb-{pid}.sock"));
    let log_file = env::temp_dir().join("ttyusb.log");
    let _ = fs::remove_file(&port_file);
    let _ = fs::remove_file(&socket);
    let log = fs::File::create(&log_file)?;

    let mut bridge = Command::new("termux-usb")
        .args(["-r", "-e"])
        .arg(&me)
        .arg(&device)
        .env("TTYUSB_PORT_FILE", &port_file)
        .env("TTYUSB_SOCKET", &socket)
        .env("TTYUSB_PARENT", pid.to_string())
        .stdin(Stdio::null())
        .stdout(log.try_clone()?)
        .stderr(log)
        .process_group(0) // Ctrl+C must only reach the tool
        .spawn()?;

    let Some(port) = wait_for_port(&port_file, &mut bridge) else {
        let text = fs::read_to_string(&log_file).unwrap_or_default();
        return Err(format!("bridge did not start:\n{text}").into());
    };

    // A handler (unlike SIG_IGN) is reset in the child
    let handler: extern "C" fn(libc::c_int) = ignore;
    unsafe { libc::signal(libc::SIGINT, handler as libc::sighandler_t) };

    let status = Command::new(&proot)
        .arg("-b")
        .arg(format!("{port}:/dev/ttyUSB0"))
        .args(&args)
        .env("FAKE_TTY", &port)
        .env("TTYUSB_SOCKET", &socket)
        .env("PROOT_TMP_DIR", env::temp_dir())
        .status();

    unsafe { libc::kill(-(bridge.id() as libc::pid_t), libc::SIGTERM) };
    let _ = fs::remove_file(&port_file);

    let status = status.map_err(|e| format!("cannot run {}: {e}", proot.display()))?;
    if !status.success() {
        eprintln!("ttyusb: tool failed, bridge log is in {}", log_file.display());
    }
    Ok(status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0)))
}
