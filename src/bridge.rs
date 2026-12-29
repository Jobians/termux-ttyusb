//! Connects a USB serial adapter to a pty. Never exits the process.
use std::io::{Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{mpsc, Arc, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{fmt, fs, io};

use nusb::transfer::{Bulk, In, Out};
use nusb::{Endpoint, Interface, MaybeFuture};

use crate::chip::{self, Chip};
use crate::pty::{self, Pty};
use crate::Result;

const INITIAL_BAUD: u32 = 115200;
/// USB reads kept queued, so that the chip never overflows
const QUEUED_READS: usize = 64;

/// Event log on stderr, silent unless debugging
#[derive(Clone, Copy)]
struct Log {
    enabled: bool,
    started: Instant,
}

impl Log {
    fn event(&self, event: fmt::Arguments) {
        if self.enabled {
            eprintln!("[{:.3}] {event}", self.started.elapsed().as_secs_f64());
        }
    }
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

/// A running bridge. Dropping it stops the threads and releases the adapter.
pub struct Bridge {
    socket: PathBuf,
    state: Arc<State>,
    threads: Vec<JoinHandle<()>>,
    // Closed only after the threads are joined
    pty: Pty,
}

impl Bridge {
    fn spawn(&mut self, worker: impl FnOnce(Arc<State>) + Send + 'static) {
        let state = Arc::clone(&self.state);
        self.threads.push(thread::spawn(move || worker(state)));
    }

    /// Path of the pty that stands for the serial port
    pub fn port(&self) -> &str {
        &self.pty.path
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

    let log = Log { enabled: debug, started: Instant::now() };

    let pty = pty::open()?;
    log.event(format_args!("adapter {:04x}:{:04x} on {}",
                           desc.vendor_id(), desc.product_id(), pty.path));
    chip.init(&usb)?;
    chip.set_baud(&usb, INITIAL_BAUD)?;
    chip.set_lines(&usb, false, false)?;

    let (addr_in, addr_out, size) = chip.endpoints(&data_usb)?;
    let mut ep_in = data_usb.endpoint::<Bulk, In>(addr_in)?;
    let ep_out = data_usb.endpoint::<Bulk, Out>(addr_out)?;

    let server = UnixListener::bind(socket)
        .map_err(|e| format!("cannot create {}: {e}", socket.display()))?;
    // From here on, dropping `bridge` cleans up after an error
    let mut bridge = Bridge {
        socket: socket.to_path_buf(),
        state: Arc::default(),
        threads: Vec::new(),
        pty,
    };
    fs::set_permissions(socket, fs::Permissions::from_mode(0o600))?;
    server.set_nonblocking(true)?;
    let master = bridge.pty.master.as_raw_fd();
    let slave = bridge.pty.slave.as_raw_fd();

    for _ in 0..QUEUED_READS {
        let buf = ep_in.allocate(size);
        ep_in.submit(buf);
    }
    let (tx, rx) = mpsc::channel();
    let skip = chip.status_bytes();
    bridge.spawn(move |state| read_usb(ep_in, tx, skip, state));
    bridge.spawn(move |state| write_pty(rx, master, log, state));

    let custom_baud = Arc::new(AtomicU32::new(0));
    let (lines_chip, lines_usb, requested) =
        (Arc::clone(&chip), usb.clone(), Arc::clone(&custom_baud));
    bridge.spawn(move |state| {
        serve_requests(server, lines_chip, lines_usb, requested, log, state)
    });
    bridge.spawn(move |state| {
        write_usb(ep_out, master, slave, chip, usb, custom_baud, log, state)
    });

    Ok(bridge)
}

fn read_usb(mut ep_in: Endpoint<Bulk, In>, tx: mpsc::Sender<Vec<u8>>, skip: usize,
            state: Arc<State>) {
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
}

fn write_pty(rx: mpsc::Receiver<Vec<u8>>, master: libc::c_int, log: Log, state: Arc<State>) {
    // Ends when the reader drops the sender
    for data in rx {
        log.event(format_args!("rx {} bytes", data.len()));
        if let Err(e) = pty::write_all(master, &data, || state.running()) {
            state.fail(format!("pty write error: {e}"));
            break;
        }
    }
}

/// Handles line, break and custom speed requests from ttyusb-proot
fn serve_requests(server: UnixListener, chip: Arc<dyn Chip>, usb: Interface,
                  custom_baud: Arc<AtomicU32>, log: Log, state: Arc<State>) {
    while state.running() {
        let mut conn = match server.accept() {
            Ok((conn, _)) => conn,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                pty::wait_fd(server.as_raw_fd(), libc::POLLIN);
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
                log.event(format_args!("DTR={} RTS={}", value & 1, value >> 1 & 1));
                chip.set_lines(&usb, value & 1 != 0, value & 2 != 0)
            }
            b'B' => {
                log.event(format_args!("break {}", if value != 0 { "on" } else { "off" }));
                chip.set_break(&usb, value != 0)
            }
            b'S' => {
                log.event(format_args!("custom speed requested: {value}"));
                custom_baud.store(value, Ordering::SeqCst);
                Ok(())
            }
            _ => continue,
        };
        match done {
            Ok(()) => drop(conn.write_all(b"k")),
            Err(e) => eprintln!("USB control error: {e}"),
        }
    }
}

/// Copies pty output to the adapter and follows baud rate changes
fn write_usb(mut ep_out: Endpoint<Bulk, Out>, master: libc::c_int, slave: libc::c_int,
             chip: Arc<dyn Chip>, usb: Interface, custom_baud: Arc<AtomicU32>,
             log: Log, state: Arc<State>) {
    let mut baud = INITIAL_BAUD;
    let mut data = [0u8; 4096];
    while state.running() {
        let ready = pty::wait_fd(master, libc::POLLIN);
        // A custom rate has no termios code, so it comes from ttyusb-proot
        let new = pty::speed(slave).unwrap_or_else(|| custom_baud.load(Ordering::SeqCst));
        if new != 0 && new != baud {
            log.event(format_args!("baud {baud} -> {new}"));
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
        log.event(format_args!("tx {n} bytes"));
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
}
