use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::fd::{FromRawFd, OwnedFd};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{mpsc, Arc};
use std::time::{Duration, Instant};
use std::{env, ffi::CStr, fs, io, mem, ptr, thread};

use nusb::transfer::{Bulk, In, Out};
use nusb::MaybeFuture;

use crate::{chip, Result};

const SPEEDS: &[(libc::speed_t, u32)] = &[
    (libc::B300, 300), (libc::B600, 600), (libc::B1800, 1800),
    (libc::B1200, 1200), (libc::B2400, 2400), (libc::B4800, 4800),
    (libc::B9600, 9600), (libc::B19200, 19200), (libc::B38400, 38400),
    (libc::B57600, 57600), (libc::B115200, 115200), (libc::B230400, 230400),
    (libc::B460800, 460800), (libc::B921600, 921600),
    (libc::B1500000, 1500000), (libc::B2000000, 2000000),
    (libc::B500000, 500000), (libc::B576000, 576000),
    (libc::B1000000, 1000000), (libc::B1152000, 1152000),
    (libc::B2500000, 2500000), (libc::B3000000, 3000000),
];

fn check(r: libc::c_int) -> io::Result<libc::c_int> {
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r) }
}

/// Returns (master, slave, slave path)
fn open_pty() -> Result<(libc::c_int, libc::c_int, String)> {
    unsafe {
        let (mut master, mut slave) = (0, 0);
        check(libc::openpty(&mut master, &mut slave, ptr::null_mut(),
                            ptr::null_mut(), ptr::null_mut()))?;
        let mut t: libc::termios = mem::zeroed();
        check(libc::tcgetattr(slave, &mut t))?;
        libc::cfmakeraw(&mut t);
        libc::cfsetispeed(&mut t, libc::B115200);
        libc::cfsetospeed(&mut t, libc::B115200);
        check(libc::tcsetattr(slave, libc::TCSANOW, &t))?;
        let mut name = [0 as libc::c_char; 128];
        if libc::ttyname_r(slave, name.as_mut_ptr(), name.len()) != 0 {
            return Err("cannot get pty name".into());
        }
        let path = CStr::from_ptr(name.as_ptr()).to_str()?.to_string();
        Ok((master, slave, path))
    }
}

fn pty_speed(slave: libc::c_int) -> Option<u32> {
    let speed = unsafe {
        let mut t: libc::termios = mem::zeroed();
        check(libc::tcgetattr(slave, &mut t)).ok()?;
        libc::cfgetospeed(&t)
    };
    SPEEDS.iter().find(|s| s.0 == speed).map(|s| s.1)
}

fn write_all(fd: libc::c_int, mut data: &[u8]) -> io::Result<()> {
    while !data.is_empty() {
        let n = unsafe { libc::write(fd, data.as_ptr().cast(), data.len()) };
        if n < 0 {
            return Err(io::Error::last_os_error());
        }
        data = &data[n as usize..];
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<i32> {
    let port_file = env::var("TTYUSB_PORT_FILE")?;
    let parent: libc::pid_t = env::var("TTYUSB_PARENT")?.parse()?;
    let fd: i32 = args.first().ok_or("no USB file descriptor")?.parse()?;

    // Safety: termux-usb passes us ownership of this open descriptor
    let fd = unsafe { OwnedFd::from_raw_fd(fd) };
    let device = nusb::Device::from_fd(fd).wait()?;
    let desc = device.device_descriptor();
    let chip = chip::detect(&device)?;
    let (control, data_number) = chip.interfaces();
    let usb = device.detach_and_claim_interface(control).wait()?;
    // CDC-ACM moves the data on a second interface
    let data_usb = if data_number == control {
        usb.clone()
    } else {
        device.detach_and_claim_interface(data_number).wait()?
    };

    // Event log, off unless TTYUSB_DEBUG=1
    let debug = env::var("TTYUSB_DEBUG").is_ok_and(|v| v == "1");
    let start = Instant::now();
    let log = move |event: std::fmt::Arguments| {
        if debug {
            eprintln!("[{:.3}] {event}", start.elapsed().as_secs_f64());
        }
    };

    let (master, slave, path) = open_pty()?;
    log(format_args!("adapter {:04x}:{:04x} on {path}", desc.vendor_id(), desc.product_id()));
    chip.init(&usb)?;
    chip.set_baud(&usb, 115200)?;
    chip.set_lines(&usb, false, false)?;

    let (addr_in, addr_out, size) = chip.endpoints(&data_usb)?;

    // USB to pty: keep many reads queued so the chip never overflows
    let mut ep_in = data_usb.endpoint::<Bulk, In>(addr_in)?;
    for _ in 0..64 {
        let buf = ep_in.allocate(size);
        ep_in.submit(buf);
    }
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let skip = chip.status_bytes();
    thread::spawn(move || loop {
        let Some(done) = ep_in.wait_next_complete(Duration::from_secs(1)) else {
            continue;
        };
        if let Err(e) = done.status {
            eprintln!("USB read error: {e}");
            std::process::exit(1);
        }
        let data = done.buffer.get(skip..).unwrap_or_default().to_vec();
        ep_in.submit(done.buffer);
        if !data.is_empty() {
            let _ = tx.send(data);
        }
    });
    thread::spawn(move || {
        for data in rx {
            log(format_args!("rx {} bytes", data.len()));
            if let Err(e) = write_all(master, &data) {
                eprintln!("pty write error: {e}");
                std::process::exit(1);
            }
        }
    });

    // Line, break and custom speed requests from ttyusb-proot
    let server = TcpListener::bind("127.0.0.1:2218")?;
    let (lines_chip, lines_usb) = (Arc::clone(&chip), usb.clone());
    let custom = Arc::new(AtomicU32::new(0));
    let requested = Arc::clone(&custom);
    thread::spawn(move || {
        for mut conn in server.incoming().flatten() {
            let mut msg = [0u8; 9]; // command, 7 digits, newline
            if conn.read_exact(&mut msg).is_err() {
                continue;
            }
            let number = std::str::from_utf8(&msg[1..8]).ok();
            let Some(value) = number.and_then(|n| n.parse::<u32>().ok()) else {
                continue;
            };
            match msg[0] {
                b'L' => log(format_args!("DTR={} RTS={}", value & 1, value >> 1 & 1)),
                b'B' => log(format_args!("break {}", if value != 0 { "on" } else { "off" })),
                b'S' => log(format_args!("custom speed requested: {value}")),
                _ => {}
            }
            let done = match msg[0] {
                b'L' => lines_chip.set_lines(&lines_usb, value & 1 != 0, value & 2 != 0),
                b'B' => lines_chip.set_break(&lines_usb, value != 0),
                b'S' => {
                    requested.store(value, Ordering::SeqCst);
                    Ok(())
                }
                _ => continue,
            };
            match done {
                Ok(()) => drop(conn.write_all(b"k")),
                Err(e) => eprintln!("USB control error: {e}"),
            }
        }
    });

    let tmp = format!("{port_file}.tmp");
    fs::write(&tmp, &path)?;
    fs::rename(&tmp, &port_file)?;

    // pty to USB, baud changes, and exit when the launcher is gone
    let mut ep_out = data_usb.endpoint::<Bulk, Out>(addr_out)?;
    let mut baud = 115200;
    let mut data = [0u8; 4096];
    while unsafe { libc::kill(parent, 0) } == 0 {
        let mut p = libc::pollfd { fd: master, events: libc::POLLIN, revents: 0 };
        let ready = unsafe { libc::poll(&mut p, 1, 10) };
        // A custom rate has no termios code, so it comes from ttyusb-proot
        let new = pty_speed(slave).unwrap_or_else(|| custom.load(Ordering::SeqCst));
        if new != 0 && new != baud {
            log(format_args!("baud {baud} -> {new}"));
            // A rate the chip rejects must not stop the bridge
            if let Err(e) = chip.set_baud(&usb, new) {
                eprintln!("cannot set {new} baud: {e}");
            }
            baud = new;
        }
        if ready > 0 {
            let n = unsafe { libc::read(master, data.as_mut_ptr().cast(), data.len()) };
            if n <= 0 {
                break;
            }
            log(format_args!("tx {n} bytes"));
            ep_out.submit(data[..n as usize].to_vec().into());
            ep_out
                .wait_next_complete(Duration::from_secs(5))
                .ok_or("USB write timed out")?
                .status?;
        }
    }
    Ok(0)
}
