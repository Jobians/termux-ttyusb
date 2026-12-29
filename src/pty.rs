//! The pseudo-terminal that stands for the serial port.
use std::os::fd::{FromRawFd, OwnedFd};
use std::{ffi::CStr, io, mem, ptr};

use crate::Result;

const SPEEDS: &[(libc::speed_t, u32)] = &[
    (libc::B300, 300), (libc::B600, 600), (libc::B1200, 1200),
    (libc::B1800, 1800), (libc::B2400, 2400), (libc::B4800, 4800),
    (libc::B9600, 9600), (libc::B19200, 19200), (libc::B38400, 38400),
    (libc::B57600, 57600), (libc::B115200, 115200), (libc::B230400, 230400),
    (libc::B460800, 460800), (libc::B500000, 500000), (libc::B576000, 576000),
    (libc::B921600, 921600), (libc::B1000000, 1000000), (libc::B1152000, 1152000),
    (libc::B1500000, 1500000), (libc::B2000000, 2000000),
    (libc::B2500000, 2500000), (libc::B3000000, 3000000),
];

fn check(r: libc::c_int) -> io::Result<libc::c_int> {
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r) }
}

pub(crate) struct Pty {
    pub master: OwnedFd,
    pub slave: OwnedFd,
    /// Path of the slave side
    pub path: String,
}

pub(crate) fn open() -> Result<Pty> {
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
        Ok(Pty { master: owned.0, slave: owned.1, path })
    }
}

/// The speed set on the pty, if it has a standard termios code
pub(crate) fn speed(slave: libc::c_int) -> Option<u32> {
    let speed = unsafe {
        let mut t: libc::termios = mem::zeroed();
        check(libc::tcgetattr(slave, &mut t)).ok()?;
        libc::cfgetospeed(&t)
    };
    SPEEDS.iter().find(|s| s.0 == speed).map(|s| s.1)
}

/// Waits up to 10 ms for the descriptor to be ready
pub(crate) fn wait_fd(fd: libc::c_int, events: libc::c_short) -> bool {
    let mut p = libc::pollfd { fd, events, revents: 0 };
    unsafe { libc::poll(&mut p, 1, 10) > 0 }
}

/// Writes to a non-blocking descriptor for as long as `running` returns true
pub(crate) fn write_all(fd: libc::c_int, mut data: &[u8], running: impl Fn() -> bool)
                        -> io::Result<()> {
    while !data.is_empty() && running() {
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
