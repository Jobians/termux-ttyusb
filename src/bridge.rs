//! Connects a USB serial adapter to a pty. Never exits the process.
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{ffi::CStr, fs, io, mem, ptr};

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
fn open_pty() -> Result<(OwnedFd, OwnedFd, String)> {
    unsafe {
        let (mut master, mut slave) = (0, 0);
        check(libc::openpty(&mut master, &mut slave, ptr::null_mut(),
                            ptr::null_mut(), ptr::null_mut()))?;
        // Owned at once, so that every error path closes them
        let owned = (OwnedFd::from_raw_fd(master), OwnedFd::from_raw_fd(slave));
        // Non-blocking, so that a full pty cannot delay shutdown
        let flags = check(libc::fcntl(master, libc::F_GETFL))?;
        check(libc::fcntl(master, libc::F_SETFL, flags | libc::O_NONBLOCK))?;
        for fd in [master, slave] {
            check(libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC))?;
        }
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
        Ok((owned.0, owned.1, path))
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

/// Shared by the worker threads: the stop flag and the first failure
#[derive(Default)]
struct State {
    stop: AtomicBool,
    error: OnceLock<String>,
}

impl State {
    fn running(&self) -> bool {
        !self.stop.load(Ordering::SeqCst)
    }
    fn fail(&self, error: String) {
        let _ = self.error.set(error);
        self.stop.store(true, Ordering::SeqCst);
    }
}

fn wait_fd(fd: libc::c_int, events: libc::c_short) -> bool {
    let mut p = libc::pollfd { fd, events, revents: 0 };
    unsafe { libc::poll(&mut p, 1, 10) > 0 }
}

fn write_all(fd: libc::c_int, mut data: &[u8], state: &State) -> io::Result<()> {
    while !data.is_empty() && state.running() {
        let n = unsafe { libc::write(fd, data.as_ptr().cast(), data.len()) };
        if n >= 0 {
            data = &data[n as usize..];
            continue;
        }
        let e = io::Error::last_os_error();
        match e.kind() {
            io::ErrorKind::WouldBlock => drop(wait_fd(fd, libc::POLLOUT)),
            io::ErrorKind::Interrupted => {}
            _ => return Err(e),
        }
    }
    Ok(())
}

/// A running bridge. Dropping it stops the threads and releases the adapter.
pub struct Bridge {
    port: String,
    socket: PathBuf,
    state: Arc<State>,
    threads: Vec<JoinHandle<()>>,
    // Closed only after the threads are joined
    _master: OwnedFd,
    _slave: OwnedFd,
}

impl Bridge {
    /// Path of the pty that stands for the serial port
    pub fn port(&self) -> &str {
        &self.port
    }

    /// False once a worker thread has failed
    pub fn is_running(&self) -> bool {
        self.state.running()
    }

    /// Stops the bridge and reports why it failed, if it did
    pub fn stop(mut self) -> Result<()> {
        self.shut_down();
        match self.state.error.get() {
            Some(e) => Err(e.clone().into()),
            None => Ok(()),
        }
    }

    fn shut_down(&mut self) {
        self.state.stop.store(true, Ordering::SeqCst);
        for t in self.threads.drain(..) {
            if t.join().is_err() {
                self.state.fail("bridge thread panicked".into());
            }
        }
    }
}

impl Drop for Bridge {
    fn drop(&mut self) {
        self.shut_down();
        let _ = fs::remove_file(&self.socket);
    }
}

/// One request: command, 7 digits, newline
fn request(conn: &mut UnixStream) -> Option<(u8, u32)> {
    conn.set_nonblocking(false).ok()?;
    conn.set_read_timeout(Some(Duration::from_secs(1))).ok()?;
    conn.set_write_timeout(Some(Duration::from_secs(1))).ok()?;
    let mut msg = [0u8; 9];
    conn.read_exact(&mut msg).ok()?;
    let value = std::str::from_utf8(&msg[1..8]).ok()?.parse().ok()?;
    Some((msg[0], value))
}

/// Takes ownership of an open USB device descriptor. `socket` is where
/// ttyusb-proot sends requests; it must be in a directory private to the app.
pub fn start(fd: OwnedFd, socket: &Path, debug: bool) -> Result<Bridge> {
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

    // Event log
    let started = Instant::now();
    let log = move |event: std::fmt::Arguments| {
        if debug {
            eprintln!("[{:.3}] {event}", started.elapsed().as_secs_f64());
        }
    };

    let (master, slave, path) = open_pty()?;
    log(format_args!("adapter {:04x}:{:04x} on {path}", desc.vendor_id(), desc.product_id()));
    chip.init(&usb)?;
    chip.set_baud(&usb, 115200)?;
    chip.set_lines(&usb, false, false)?;

    let (addr_in, addr_out, size) = chip.endpoints(&data_usb)?;
    let mut ep_in = data_usb.endpoint::<Bulk, In>(addr_in)?;
    let mut ep_out = data_usb.endpoint::<Bulk, Out>(addr_out)?;

    let server = UnixListener::bind(socket)
        .map_err(|e| format!("cannot create {}: {e}", socket.display()))?;
    // From here on, dropping `bridge` cleans up after an error
    let mut bridge = Bridge {
        port: path,
        socket: socket.to_path_buf(),
        state: Arc::default(),
        threads: Vec::new(),
        _master: master,
        _slave: slave,
    };
    fs::set_permissions(socket, fs::Permissions::from_mode(0o600))?;
    server.set_nonblocking(true)?;
    let master = bridge._master.as_raw_fd();
    let slave = bridge._slave.as_raw_fd();

    // USB to pty: keep many reads queued so the chip never overflows
    for _ in 0..64 {
        let buf = ep_in.allocate(size);
        ep_in.submit(buf);
    }
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let skip = chip.status_bytes();
    let state = Arc::clone(&bridge.state);
    bridge.threads.push(thread::spawn(move || {
        while state.running() {
            let Some(done) = ep_in.wait_next_complete(Duration::from_millis(100)) else {
                continue;
            };
            if let Err(e) = done.status {
                state.fail(format!("USB read error: {e}"));
                break;
            }
            let data = done.buffer.get(skip..).unwrap_or_default().to_vec();
            ep_in.submit(done.buffer);
            if !data.is_empty() {
                let _ = tx.send(data);
            }
        }
        // Finish every transfer, so that the interface can be claimed again
        ep_in.cancel_all();
        while ep_in.pending() > 0 {
            if ep_in.wait_next_complete(Duration::from_secs(1)).is_none() {
                break;
            }
        }
    }));
    let state = Arc::clone(&bridge.state);
    bridge.threads.push(thread::spawn(move || {
        // Ends when the reader drops the sender
        for data in rx {
            log(format_args!("rx {} bytes", data.len()));
            if let Err(e) = write_all(master, &data, &state) {
                state.fail(format!("pty write error: {e}"));
                break;
            }
        }
    }));

    // Line, break and custom speed requests from ttyusb-proot
    let (lines_chip, lines_usb) = (Arc::clone(&chip), usb.clone());
    let custom = Arc::new(AtomicU32::new(0));
    let requested = Arc::clone(&custom);
    let state = Arc::clone(&bridge.state);
    bridge.threads.push(thread::spawn(move || {
        while state.running() {
            let mut conn = match server.accept() {
                Ok((conn, _)) => conn,
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    wait_fd(server.as_raw_fd(), libc::POLLIN);
                    continue;
                }
                Err(e) => {
                    state.fail(format!("socket error: {e}"));
                    break;
                }
            };
            let Some((command, value)) = request(&mut conn) else {
                continue;
            };
            let done = match command {
                b'L' => {
                    log(format_args!("DTR={} RTS={}", value & 1, value >> 1 & 1));
                    lines_chip.set_lines(&lines_usb, value & 1 != 0, value & 2 != 0)
                }
                b'B' => {
                    log(format_args!("break {}", if value != 0 { "on" } else { "off" }));
                    lines_chip.set_break(&lines_usb, value != 0)
                }
                b'S' => {
                    log(format_args!("custom speed requested: {value}"));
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
    }));

    // pty to USB and baud changes
    let state = Arc::clone(&bridge.state);
    bridge.threads.push(thread::spawn(move || {
        let mut baud = 115200;
        let mut data = [0u8; 4096];
        while state.running() {
            let ready = wait_fd(master, libc::POLLIN);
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
            if !ready {
                continue;
            }
            let n = unsafe { libc::read(master, data.as_mut_ptr().cast(), data.len()) };
            if n <= 0 {
                let e = io::Error::last_os_error();
                if n < 0 && e.kind() == io::ErrorKind::WouldBlock {
                    continue;
                }
                state.fail(format!("pty read error: {e}"));
                break;
            }
            log(format_args!("tx {n} bytes"));
            ep_out.submit(data[..n as usize].to_vec().into());
            let sent = match ep_out.wait_next_complete(Duration::from_secs(5)) {
                Some(done) => done.status.map_err(|e| format!("USB write error: {e}")),
                None => Err("USB write timed out".to_string()),
            };
            if let Err(e) = sent {
                state.fail(e);
                break;
            }
        }
        ep_out.cancel_all();
        while ep_out.pending() > 0 {
            if ep_out.wait_next_complete(Duration::from_secs(1)).is_none() {
                break;
            }
        }
    }));

    Ok(bridge)
}
