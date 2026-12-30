//! Runs the shell in a PTY that is shorter than the real terminal and owns the rows below it.
use crate::{config::Config, hud, score::Game, stream::{Event, Filter}, sys::{self, Winsize}};
use std::fs::File;
use std::io;
use std::os::fd::AsRawFd;
use std::os::unix::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

const MIN_ROWS: u16 = 12;
const IDLE: Duration = Duration::from_millis(15);
const MAX_STALE: Duration = Duration::from_millis(250);

struct Dock {
    real: Winsize,
    master: File,
    cfg: Config,
    game: Game,
    token: String,
    enabled: bool,
    alt: bool,
    /// Height of the dock currently reserved on screen (0 = none).
    reserved: u16,
    dirty_since: Option<Instant>,
}

impl Dock {
    fn compact(&self) -> bool { self.cfg.compact || self.real.rows < 20 }

    fn wanted(&self) -> u16 {
        if !self.enabled || self.real.rows < MIN_ROWS || self.real.cols < hud::WIDTH { 0 }
        else { hud::height(self.compact()) }
    }

    fn child_size(&self) -> Winsize {
        Winsize { rows: self.real.rows - if self.alt { 0 } else { self.wanted() }, ..self.real }
    }

    fn dirty(&mut self) { self.dirty_since.get_or_insert_with(Instant::now); }

    /// Erases the dock and gives the whole screen back.
    fn release(&mut self, out: &mut Vec<u8>) {
        if self.reserved == 0 { return; }
        out.extend_from_slice(b"\x1b7\x1b[0m");
        for y in (self.real.rows.saturating_sub(self.reserved) + 1)..=self.real.rows {
            out.extend_from_slice(format!("\x1b[{y};1H\x1b[2K").as_bytes());
        }
        out.extend_from_slice(b"\x1b[r\x1b8");
        self.reserved = 0;
    }

    /// Makes room (scrolling only if the cursor is too low) and sets the scroll region.
    fn reserve(&mut self, out: &mut Vec<u8>) {
        let h = self.wanted();
        if h == 0 { return; }
        out.extend_from_slice(b"\x1b7\x1b[r\x1b8");
        out.extend(std::iter::repeat_n(b'\n', h as usize));
        out.extend_from_slice(format!("\x1b[{h}A\x1b7\x1b[1;{}r\x1b8", self.real.rows - h).as_bytes());
        self.reserved = h;
        self.dirty();
    }

    /// Re-applies size and region after anything that changes them.
    fn relayout(&mut self, filter: &mut Filter, out: &mut Vec<u8>) {
        self.release(out);
        if !self.alt { self.reserve(out); }
        filter.limit = (self.reserved > 0).then(|| self.real.rows - self.reserved);
        sys::set_winsize(self.master.as_raw_fd(), self.child_size());
    }

    fn report(&mut self, body: &str, filter: &mut Filter, out: &mut Vec<u8>) {
        let mut p = body.splitn(3, ';');
        if p.next() != Some(self.token.as_str()) { return; }
        match (p.next(), p.next().unwrap_or("")) {
            (Some("cmd"), rest) => {
                if let Some((status, cmd)) = rest.split_once(';') {
                    self.game.record(&percent_decode(cmd), status.parse().unwrap_or(1), Instant::now(), &self.cfg);
                }
            }
            (Some("on"), _) => { self.enabled = true; self.relayout(filter, out); }
            (Some("off"), _) => { self.enabled = false; self.relayout(filter, out); }
            (Some("reset"), _) => self.game.reset(),
            _ => return,
        }
        self.dirty();
    }
}

pub fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        let hex = |c: u8| (c as char).to_digit(16);
        if b[i] == b'%' && i + 2 < b.len() {
            if let (Some(h), Some(l)) = (hex(b[i + 1]), hex(b[i + 2])) {
                out.push((h * 16 + l) as u8);
                i += 3;
                continue;
            }
        }
        out.push(b[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// Returns the child's exit code.
pub fn run(program: &str, args: &[String]) -> io::Result<i32> {
    let (tty_in, tty_out) = (0, 1);
    let real = sys::get_winsize(tty_out)?;
    let (cfg, warnings) = Config::load();
    for w in &warnings { eprintln!("fish-style-hud: ignored {w}"); }
    let nanos = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.subsec_nanos());
    let token = format!("{}-{nanos:x}", std::process::id());

    let (master, slave) = sys::open_pty(real)?;
    let mut dock = Dock { real, master, cfg, game: Game::default(), token, enabled: true,
                          alt: false, reserved: 0, dirty_since: None };
    sys::set_winsize(dock.master.as_raw_fd(), dock.child_size());

    let mut cmd = Command::new(program);
    cmd.args(args)
        .env("FISH_STYLE_HUD", &dock.token)
        .stdin(Stdio::from(slave.try_clone()?))
        .stdout(Stdio::from(slave.try_clone()?))
        .stderr(Stdio::from(slave));
    // SAFETY: only async-signal-safe calls between fork and exec.
    unsafe { cmd.pre_exec(sys::make_controlling_tty) };
    let mut child = cmd.spawn()?;
    drop(cmd); // closes our copies of the slave, so we see EOF

    sys::install_signals();
    let raw = sys::RawMode::enable(tty_in)?;
    let mfd = dock.master.as_raw_fd();
    sys::set_nonblocking(mfd)?;

    let mut filter = Filter::new();
    let mut out = Vec::new();
    let mut pending_input: Vec<u8> = Vec::new();
    let mut buf = [0u8; 8192];
    let mut last_output = Instant::now();
    dock.relayout(&mut filter, &mut out);

    let result: io::Result<()> = loop {
        if !out.is_empty() {
            if let Err(e) = sys::write_all(tty_out, &out) { break Err(e); }
            out.clear();
        }
        if sys::TERMINATE.load(Ordering::SeqCst) { break Ok(()); }
        if sys::RESIZED.swap(false, Ordering::SeqCst) {
            if let Ok(w) = sys::get_winsize(tty_out) {
                if w != dock.real {
                    // Old dock rows are relative to the old height.
                    dock.real.cols = w.cols;
                    let old = dock.real.rows;
                    dock.real.rows = old.min(w.rows);
                    dock.release(&mut out);
                    dock.real = w;
                    dock.relayout(&mut filter, &mut out);
                    continue;
                }
            }
        }

        let now = Instant::now();
        if dock.game.tick(now, &dock.cfg) { dock.dirty(); }
        if let Some(since) = dock.dirty_since {
            let quiet = now - last_output >= IDLE || now - since >= MAX_STALE;
            // Don't clobber a cursor the application saved, unless it never restores it.
            let cursor_free = !filter.cursor_saved || now - since >= MAX_STALE * 4;
            if dock.reserved > 0 && !dock.alt && quiet && cursor_free && filter.at_boundary() {
                let child_rows = dock.real.rows - dock.reserved;
                hud::draw(&mut out, &dock.game, &dock.cfg, child_rows, dock.real.cols, dock.compact());
                dock.dirty_since = None;
                continue;
            }
        }

        let mut timeout = dock.game.next_deadline(&dock.cfg)
            .map_or(500, |d| d.saturating_duration_since(now).as_millis().min(500) as i32 + 1);
        if dock.dirty_since.is_some() && dock.reserved > 0 && !dock.alt { timeout = timeout.min(16); }

        let mut fds = [
            sys::PollFd { fd: if pending_input.len() < 65536 { tty_in } else { -1 }, events: sys::POLLIN, revents: 0 },
            sys::PollFd { fd: mfd, events: sys::POLLIN | if pending_input.is_empty() { 0 } else { sys::POLLOUT }, revents: 0 },
        ];
        if sys::poll_fds(&mut fds, timeout) <= 0 { continue; }

        if fds[0].revents & (sys::POLLIN | sys::POLLHUP | sys::POLLERR) != 0 {
            match sys::read_fd(tty_in, &mut buf) {
                Ok(0) => break Ok(()),
                Ok(n) => pending_input.extend_from_slice(&buf[..n]),
                Err(e) if matches!(e.kind(), io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock) => {}
                Err(e) => break Err(e),
            }
        }
        if !pending_input.is_empty() {
            match sys::write_some(mfd, &pending_input) {
                Ok(n) => { pending_input.drain(..n); }
                Err(e) if matches!(e.kind(), io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock) => {}
                Err(_) => break Ok(()),
            }
        }
        if fds[1].revents & (sys::POLLIN | sys::POLLHUP | sys::POLLERR) != 0 {
            match sys::read_fd(mfd, &mut buf) {
                Ok(0) => break Ok(()),
                Ok(n) => {
                    last_output = Instant::now();
                    let mut filtered = Vec::with_capacity(n + 32);
                    // Events carry their position, so injected bytes land exactly there.
                    let events = filter.feed(&buf[..n], &mut filtered);
                    let mut done = 0;
                    for (at, ev) in events {
                        out.extend_from_slice(&filtered[done..at]);
                        done = at;
                        match ev {
                            Event::Report(body) => dock.report(&body, &mut filter, &mut out),
                            Event::Damage => dock.dirty(),
                            Event::EnterAlt => {
                                dock.alt = true;
                                dock.relayout(&mut filter, &mut out);
                            }
                            Event::LeaveAlt => {
                                dock.alt = false;
                                dock.relayout(&mut filter, &mut out);
                            }
                            Event::Reset => {
                                dock.alt = false;
                                dock.reserved = 0;
                                dock.relayout(&mut filter, &mut out);
                            }
                        }
                    }
                    out.extend_from_slice(&filtered[done..]);
                }
                Err(e) if matches!(e.kind(), io::ErrorKind::Interrupted | io::ErrorKind::WouldBlock) => {}
                Err(_) => break Ok(()), // EIO: the child closed the terminal
            }
        }
    };

    dock.release(&mut out);
    let _ = sys::write_all(tty_out, &out);
    drop(raw);
    drop(dock); // closing the master hangs up a still-running child
    result?;
    let status = child.wait()?;
    Ok(status.code().unwrap_or(1))
}
