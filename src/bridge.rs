use std::io::{Read, Write};
use std::net::TcpListener;
use std::os::fd::{FromRawFd, OwnedFd};
use std::sync::{mpsc, Arc};
use std::time::Duration;
use std::{env, ffi::CStr, fs, io, mem, ptr, thread};

use nusb::transfer::{Bulk, In, Out};
use nusb::MaybeFuture;

use crate::{chip, Result};

const SPEEDS: &[(libc::speed_t, u32)] = &[
    (libc::B1200, 1200), (libc::B2400, 2400), (libc::B4800, 4800),
    (libc::B9600, 9600), (libc::B19200, 19200), (libc::B38400, 38400),
    (libc::B57600, 57600), (libc::B115200, 115200), (libc::B230400, 230400),
    (libc::B460800, 460800), (libc::B921600, 921600),
    (libc::B1500000, 1500000), (libc::B2000000, 2000000),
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

/// Linux `struct termios2`, which holds the speed as a plain number
#[repr(C)]
struct Termios2 {
    flags: [u32; 4],
    line: u8,
    cc: [u8; 19],
    ispeed: u32,
    ospeed: u32,
}

const TCGETS2: u32 = 0x802C_542A;

fn pty_speed(slave: libc::c_int) -> Option<u32> {
    // Covers every rate, including custom ones such as 74880
    let mut t2: Termios2 = unsafe { mem::zeroed() };
    if unsafe { libc::ioctl(slave, TCGETS2 as _, &mut t2) } == 0 {
        return Some(t2.ospeed);
    }
    // Fall back to the standard rates if the ioctl is refused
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
    let chip = chip::detect(desc.vendor_id(), desc.product_id())?;
    let usb = device.detach_and_claim_interface(0).wait()?;

    let (master, slave, path) = open_pty()?;
    chip.init(&usb)?;
    chip.set_baud(&usb, 115200)?;
    chip.set_lines(&usb, false, false)?;

    let (addr_in, addr_out, size) = chip.endpoints(&usb)?;

    // USB to pty: keep many reads queued so the chip never overflows
    let mut ep_in = usb.endpoint::<Bulk, In>(addr_in)?;
    for _ in 0..64 {
        let buf = ep_in.allocate(size);
        ep_in.submit(buf);
    }
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    thread::spawn(move || loop {
        let Some(done) = ep_in.wait_next_complete(Duration::from_secs(1)) else {
            continue;
        };
        if let Err(e) = done.status {
            eprintln!("USB read error: {e}");
            std::process::exit(1);
        }
        let data = done.buffer.to_vec();
        ep_in.submit(done.buffer);
        let _ = tx.send(data);
    });
    thread::spawn(move || {
        for data in rx {
            if let Err(e) = write_all(master, &data) {
                eprintln!("pty write error: {e}");
                std::process::exit(1);
            }
        }
    });

    // DTR/RTS requests from ttyusb-proot
    let server = TcpListener::bind("127.0.0.1:2218")?;
    let (lines_chip, lines_usb) = (Arc::clone(&chip), usb.clone());
    thread::spawn(move || {
        for mut conn in server.incoming().flatten() {
            let mut msg = [0u8; 4]; // "1 0\n"
            if conn.read_exact(&mut msg).is_err() {
                continue;
            }
            match lines_chip.set_lines(&lines_usb, msg[0] == b'1', msg[2] == b'1') {
                Ok(()) => drop(conn.write_all(b"k")),
                Err(e) => eprintln!("USB control error: {e}"),
            }
        }
    });

    let tmp = format!("{port_file}.tmp");
    fs::write(&tmp, &path)?;
    fs::rename(&tmp, &port_file)?;

    // pty to USB, baud changes, and exit when the launcher is gone
    let mut ep_out = usb.endpoint::<Bulk, Out>(addr_out)?;
    let mut baud = 115200;
    let mut data = [0u8; 4096];
    while unsafe { libc::kill(parent, 0) } == 0 {
        let mut p = libc::pollfd { fd: master, events: libc::POLLIN, revents: 0 };
        let ready = unsafe { libc::poll(&mut p, 1, 10) };
        if let Some(new) = pty_speed(slave).filter(|&b| b != 0 && b != baud) {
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
            ep_out.submit(data[..n as usize].to_vec().into());
            ep_out
                .wait_next_complete(Duration::from_secs(5))
                .ok_or("USB write timed out")?
                .status?;
        }
    }
    Ok(0)
}
