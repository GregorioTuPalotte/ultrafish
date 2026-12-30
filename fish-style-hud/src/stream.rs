//! Watches the child's output. It is NOT a terminal emulator: it only tracks sequence
//! boundaries and the few controls that affect the dock. Everything else passes through.

/// Our private report: ESC ] 7777 ; <token> ; <verb> [; args] BEL
const MARK: &[u8] = b"\x1b]7777;";
const MARK_MAX: usize = 16 * 1024;

#[derive(Debug, PartialEq)]
pub enum Event {
    Report(String),
    /// Something erased (part of) the screen.
    Damage,
    EnterAlt,
    LeaveAlt,
    /// RIS / DECSTR: the scroll region was dropped.
    Reset,
}

#[derive(Clone, Copy, PartialEq)]
enum State { Ground, Esc, EscInter, Csi, Osc, OscEsc, Str, StrEsc }

pub struct Filter {
    state: State,
    seq: Vec<u8>,
    /// True while an OSC may still be ours, so it is held back.
    holding: bool,
    utf8_left: u8,
    pub cursor_saved: bool,
    /// Child's visible rows while the dock is active; None = leave everything alone.
    pub limit: Option<u16>,
    alt: bool,
}

impl Filter {
    pub fn new() -> Self {
        Filter { state: State::Ground, seq: Vec::new(), holding: false, utf8_left: 0,
                 cursor_saved: false, limit: None, alt: false }
    }

    /// Safe to inject our own bytes into the terminal right now?
    pub fn at_boundary(&self) -> bool { self.state == State::Ground && self.utf8_left == 0 }

    /// Processes `input`; appends bytes for the real terminal to `out`.
    /// Returns events tagged with the offset in `out` where they happen.
    pub fn feed(&mut self, input: &[u8], out: &mut Vec<u8>) -> Vec<(usize, Event)> {
        let mut ev = Vec::new();
        for &b in input {
            match self.state {
                State::Ground => {
                    if b == 0x1b {
                        self.state = State::Esc;
                        self.seq.clear();
                        self.seq.push(b);
                        self.utf8_left = 0;
                    } else {
                        self.utf8_left = match b {
                            0xC0..=0xDF => 1,
                            0xE0..=0xEF => 2,
                            0xF0..=0xF7 => 3,
                            0x80..=0xBF => self.utf8_left.saturating_sub(1),
                            _ => 0,
                        };
                        out.push(b);
                    }
                }
                State::Esc => {
                    self.seq.push(b);
                    match b {
                        b'[' => self.state = State::Csi,
                        b']' => { self.state = State::Osc; self.holding = true; }
                        b'P' | b'_' | b'^' | b'X' => { self.state = State::Str; self.flush(out); }
                        0x20..=0x2f => self.state = State::EscInter,
                        _ => {
                            match b {
                                b'7' => self.cursor_saved = true,
                                b'8' => self.cursor_saved = false,
                                _ => {}
                            }
                            self.flush(out);
                            if b == b'c' {
                                self.alt = false;
                                self.cursor_saved = false;
                                ev.push((out.len(), Event::Reset));
                            }
                            self.state = State::Ground;
                        }
                    }
                }
                State::EscInter => {
                    self.seq.push(b);
                    if !(0x20..=0x2f).contains(&b) {
                        self.flush(out);
                        self.state = State::Ground;
                    }
                }
                State::Csi => {
                    self.seq.push(b);
                    if (0x40..=0x7e).contains(&b) {
                        self.csi(out, &mut ev);
                        self.state = State::Ground;
                    } else if self.seq.len() > 256 {
                        self.flush(out);
                        self.state = State::Ground;
                    }
                }
                State::Osc | State::OscEsc => {
                    let end = b == 0x07 || (self.state == State::OscEsc && b == b'\\');
                    self.state = if b == 0x1b { State::OscEsc } else { State::Osc };
                    if self.holding {
                        self.seq.push(b);
                        let n = self.seq.len().min(MARK.len());
                        if self.seq[..n] != MARK[..n] || self.seq.len() > MARK_MAX {
                            self.holding = false;
                            self.flush(out);
                        }
                    } else {
                        out.push(b);
                    }
                    if end || b == 0x18 || b == 0x1a {
                        if self.holding {
                            let body = &self.seq[MARK.len().min(self.seq.len())..];
                            let cut = if b == b'\\' { 2 } else { 1 };
                            let body = &body[..body.len().saturating_sub(cut)];
                            ev.push((out.len(), Event::Report(String::from_utf8_lossy(body).into_owned())));
                            self.seq.clear();
                            self.holding = false;
                        }
                        self.state = State::Ground;
                    }
                }
                State::Str | State::StrEsc => {
                    out.push(b);
                    if self.state == State::StrEsc && b == b'\\' || b == 0x18 || b == 0x1a {
                        self.state = State::Ground;
                    } else {
                        self.state = if b == 0x1b { State::StrEsc } else { State::Str };
                    }
                }
            }
        }
        ev
    }

    fn flush(&mut self, out: &mut Vec<u8>) {
        out.extend_from_slice(&self.seq);
        self.seq.clear();
    }

    fn csi(&mut self, out: &mut Vec<u8>, ev: &mut Vec<(usize, Event)>) {
        let fin = *self.seq.last().unwrap();
        let body = String::from_utf8_lossy(&self.seq[2..self.seq.len() - 1]).into_owned();
        let private = body.starts_with('?');
        let nums: Vec<u16> = body.trim_start_matches('?').split(';')
            .map(|p| p.parse().unwrap_or(0)).collect();
        let plain = body.bytes().all(|c| c.is_ascii_digit() || c == b';');

        if private && (fin == b'h' || fin == b'l') && nums.iter().any(|n| matches!(n, 47 | 1047 | 1049)) {
            let enter = fin == b'h';
            if enter != self.alt {
                self.alt = enter;
                if enter {
                    ev.push((out.len(), Event::EnterAlt)); // before the switch
                    self.flush(out);
                } else {
                    self.flush(out);
                    ev.push((out.len(), Event::LeaveAlt)); // after the switch
                }
                return;
            }
        }
        if body == "!" && fin == b'p' {
            self.flush(out);
            ev.push((out.len(), Event::Reset));
            return;
        }
        if plain {
            match fin {
                b's' if body.is_empty() => self.cursor_saved = true,
                b'u' if body.is_empty() => self.cursor_saved = false,
                _ => {}
            }
        }
        if let (Some(rows), true, false) = (self.limit, plain, self.alt) {
            match fin {
                // The child resetting or changing the region must not reach into the dock.
                b'r' => {
                    let top = nums.first().copied().unwrap_or(0).max(1);
                    let bot = match nums.get(1).copied().unwrap_or(0) { 0 => rows, n => n.min(rows) };
                    out.extend_from_slice(format!("\x1b[{top};{bot}r").as_bytes());
                    self.seq.clear();
                    return;
                }
                // Absolute positioning below the child's last row is clamped.
                b'H' | b'f' | b'd' if nums.first().is_some_and(|&r| r > rows) => {
                    let col = nums.get(1).copied().unwrap_or(1).max(1);
                    let s = if fin == b'd' { format!("\x1b[{rows}d") } else { format!("\x1b[{rows};{col}H") };
                    out.extend_from_slice(s.as_bytes());
                    self.seq.clear();
                    return;
                }
                _ => {}
            }
        }
        self.flush(out);
        if fin == b'J' && !self.alt {
            ev.push((out.len(), Event::Damage));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run(chunks: &[&[u8]]) -> (Vec<u8>, Vec<Event>) {
        let mut f = Filter::new();
        f.limit = Some(18);
        let (mut out, mut ev) = (Vec::new(), Vec::new());
        for c in chunks {
            ev.extend(f.feed(c, &mut out).into_iter().map(|e| e.1));
        }
        (out, ev)
    }

    #[test]
    fn report_is_removed_even_when_split() {
        let (out, ev) = run(&[b"a\x1b]77", b"77;tok;cmd;0;ls\x07b"]);
        assert_eq!(out, b"ab");
        assert_eq!(ev, vec![Event::Report("tok;cmd;0;ls".into())]);
    }

    #[test]
    fn other_osc_passes_through() {
        let s: &[u8] = b"\x1b]0;title\x07\x1b]133;A\x1b\\x";
        assert_eq!(run(&[s]).0, s);
    }

    #[test]
    fn region_and_position_are_clamped() {
        assert_eq!(run(&[b"\x1b[r"]).0, b"\x1b[1;18r");
        assert_eq!(run(&[b"\x1b[999;5H"]).0, b"\x1b[18;5H");
    }

    #[test]
    fn alt_screen_and_clear_are_noticed() {
        let (_, ev) = run(&[b"\x1b[J\x1b[?1049h\x1b[J\x1b[?1049l"]);
        assert_eq!(ev, vec![Event::Damage, Event::EnterAlt, Event::LeaveAlt]);
    }

    #[test]
    fn boundary_tracks_split_utf8() {
        let mut f = Filter::new();
        f.feed(&[0xe2, 0x94], &mut Vec::new());
        assert!(!f.at_boundary());
        f.feed(&[0x80], &mut Vec::new());
        assert!(f.at_boundary());
    }
}
