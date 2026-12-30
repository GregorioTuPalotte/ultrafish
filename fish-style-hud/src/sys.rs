//! Minimal Linux FFI (PTY, termios, poll, signals). Linux only, x86_64/aarch64.
use std::ffi::{c_char, c_int, c_ulong, c_void, CStr};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::fd::{FromRawFd, RawFd};
use std::os::unix::fs::OpenOptionsExt;
use std::sync::atomic::{AtomicBool, Ordering};

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Debug)]
pub struct Winsize { pub rows: u16, pub cols: u16, pub xpixel: u16, pub ypixel: u16 }

#[repr(C)]
pub struct PollFd { pub fd: c_int, pub events: i16, pub revents: i16 }

pub const POLLIN: i16 = 0x1;
pub const POLLOUT: i16 = 0x4;
pub const POLLERR: i16 = 0x8;
pub const POLLHUP: i16 = 0x10;

const TIOCGWINSZ: c_ulong = 0x5413;
const TIOCSWINSZ: c_ulong = 0x5414;
const TIOCSCTTY: c_ulong = 0x540E;
const O_RDWR: c_int = 2;
const O_NOCTTY: c_int = 0o400;
const O_NONBLOCK: c_int = 0o4000;
const F_GETFL: c_int = 3;
const F_SETFL: c_int = 4;

/// Larger than glibc's and musl's `struct termios` (60 bytes), suitably aligned.
#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub struct Termios([u8; 256]);

extern "C" {
    fn ioctl(fd: c_int, req: c_ulong, ...) -> c_int;
    fn posix_openpt(flags: c_int) -> c_int;
    fn grantpt(fd: c_int) -> c_int;
    fn unlockpt(fd: c_int) -> c_int;
    fn ptsname_r(fd: c_int, buf: *mut c_char, len: usize) -> c_int;
    fn tcgetattr(fd: c_int, t: *mut Termios) -> c_int;
    fn tcsetattr(fd: c_int, act: c_int, t: *const Termios) -> c_int;
    fn cfmakeraw(t: *mut Termios);
    fn poll(fds: *mut PollFd, n: c_ulong, timeout: c_int) -> c_int;
    fn signal(sig: c_int, handler: usize) -> usize;
    fn setsid() -> c_int;
    fn fcntl(fd: c_int, cmd: c_int, ...) -> c_int;
    fn read(fd: c_int, buf: *mut c_void, n: usize) -> isize;
    fn write(fd: c_int, buf: *const c_void, n: usize) -> isize;
    fn isatty(fd: c_int) -> c_int;
}

fn check(r: c_int) -> io::Result<c_int> {
    if r < 0 { Err(io::Error::last_os_error()) } else { Ok(r) }
}

pub fn is_tty(fd: RawFd) -> bool { unsafe { isatty(fd) == 1 } }

pub fn get_winsize(fd: RawFd) -> io::Result<Winsize> {
    let mut w = Winsize::default();
    check(unsafe { ioctl(fd, TIOCGWINSZ, &mut w as *mut Winsize) })?;
    Ok(w)
}

pub fn set_winsize(fd: RawFd, w: Winsize) {
    unsafe { ioctl(fd, TIOCSWINSZ, &w as *const Winsize) };
}

/// Returns (master, slave).
pub fn open_pty(size: Winsize) -> io::Result<(File, File)> {
    unsafe {
        let m = check(posix_openpt(O_RDWR | O_NOCTTY))?;
        let master = File::from_raw_fd(m);
        check(grantpt(m))?;
        check(unlockpt(m))?;
        let mut name = [0 as c_char; 128];
        if ptsname_r(m, name.as_mut_ptr(), name.len()) != 0 {
            return Err(io::Error::last_os_error());
        }
        let path = CStr::from_ptr(name.as_ptr()).to_string_lossy().into_owned();
        let slave = OpenOptions::new().read(true).write(true).custom_flags(O_NOCTTY).open(path)?;
        set_winsize(m, size);
        // std opens with CLOEXEC; do the same for the master so the child never holds it.
        fcntl(m, 2 /* F_SETFD */, 1 /* FD_CLOEXEC */);
        Ok((master, slave))
    }
}

/// Call in the child after fork: new session, stdin becomes the controlling tty.
pub fn make_controlling_tty() -> io::Result<()> {
    unsafe {
        check(setsid())?;
        check(ioctl(0, TIOCSCTTY, 0 as c_int))?;
    }
    Ok(())
}

pub fn set_nonblocking(fd: RawFd) -> io::Result<()> {
    unsafe {
        let f = check(fcntl(fd, F_GETFL))?;
        check(fcntl(fd, F_SETFL, f | O_NONBLOCK))?;
    }
    Ok(())
}

/// Raw mode for as long as the guard lives.
pub struct RawMode { fd: RawFd, saved: Termios }

impl RawMode {
    pub fn enable(fd: RawFd) -> io::Result<Self> {
        let mut saved = Termios([0; 256]);
        check(unsafe { tcgetattr(fd, &mut saved) })?;
        let mut raw = saved;
        unsafe { cfmakeraw(&mut raw) };
        check(unsafe { tcsetattr(fd, 0, &raw) })?;
        Ok(RawMode { fd, saved })
    }
}

impl Drop for RawMode {
    fn drop(&mut self) {
        unsafe { tcsetattr(self.fd, 0, &self.saved) };
    }
}

pub static RESIZED: AtomicBool = AtomicBool::new(false);
pub static TERMINATE: AtomicBool = AtomicBool::new(false);

extern "C" fn on_winch(_: c_int) { RESIZED.store(true, Ordering::SeqCst); }
extern "C" fn on_term(_: c_int) { TERMINATE.store(true, Ordering::SeqCst); }

pub fn install_signals() {
    unsafe {
        signal(28, on_winch as extern "C" fn(c_int) as usize); // SIGWINCH
        signal(15, on_term as extern "C" fn(c_int) as usize); // SIGTERM
        signal(1, on_term as extern "C" fn(c_int) as usize); // SIGHUP
    }
}

pub fn poll_fds(fds: &mut [PollFd], timeout_ms: i32) -> i32 {
    unsafe { poll(fds.as_mut_ptr(), fds.len() as c_ulong, timeout_ms) }
}

pub fn read_fd(fd: RawFd, buf: &mut [u8]) -> io::Result<usize> {
    let n = unsafe { read(fd, buf.as_mut_ptr().cast(), buf.len()) };
    if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n as usize) }
}

pub fn write_some(fd: RawFd, buf: &[u8]) -> io::Result<usize> {
    let n = unsafe { write(fd, buf.as_ptr().cast(), buf.len()) };
    if n < 0 { Err(io::Error::last_os_error()) } else { Ok(n as usize) }
}

/// Blocking write of the whole buffer to the real terminal (tolerates EAGAIN/EINTR).
pub fn write_all(fd: RawFd, mut buf: &[u8]) -> io::Result<()> {
    while !buf.is_empty() {
        match write_some(fd, buf) {
            Ok(n) => buf = &buf[n..],
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                poll_fds(&mut [PollFd { fd, events: POLLOUT, revents: 0 }], 100);
            }
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
