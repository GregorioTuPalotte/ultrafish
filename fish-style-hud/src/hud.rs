//! Draws the dock: a box in the right corner of the reserved rows. ASCII text only,
//! so every char is one column.
use crate::{config::Config, score::Game};

pub const WIDTH: u16 = 24;

pub fn height(compact: bool) -> u16 { if compact { 3 } else { 6 } }

fn fit(s: &str, n: usize) -> String {
    let t: String = s.chars().take(n).map(|c| if c.is_ascii() && !c.is_ascii_control() { c } else { '?' }).collect();
    format!("{t:<n$}")
}

fn thousands(n: u64) -> String {
    let s = n.to_string();
    let mut out = String::new();
    for (i, c) in s.chars().enumerate() {
        if i > 0 && (s.len() - i).is_multiple_of(3) { out.push(','); }
        out.push(c);
    }
    out
}

const BG: &str = "\x1b[0;48;5;234;38;5;255m";
const RED: &str = "\x1b[1;38;5;196m";
const YEL: &str = "\x1b[1;38;5;220m";
const CYA: &str = "\x1b[38;5;45m";

/// The box rows, each WIDTH columns wide.
pub fn rows(g: &Game, cfg: &Config, compact: bool) -> Vec<String> {
    const IN: usize = WIDTH as usize - 4;
    let row = |color: &str, text: &str| format!("{BG}│ {color}{}{BG} │\x1b[0m", fit(text, IN));
    let title = fit(g.rank(cfg), g.rank(cfg).chars().count().min(IN - 1));
    let top = format!("{BG}┌─ {RED}{title}{BG} {}┐\x1b[0m", "─".repeat(IN - 1 - title.len()));
    let bottom = format!("{BG}└{}┘\x1b[0m", "─".repeat(WIDTH as usize - 2));
    let combo = if g.combo.level > 1 { format!("x{}", g.combo.level) } else { String::new() };
    let score = format!("STYLE {:>w$} {combo:>2}", thousands(g.score), w = IN - 9);
    let notice = g.notice.as_ref().map_or("", |n| n.0.as_str());
    if compact {
        return vec![top, row(YEL, &score), bottom];
    }
    // Most recent classifications, packed into two lines.
    let mut lines = [String::new(), String::new()];
    let mut i = 0;
    for t in &g.tags {
        let w = format!("+{}", t.label());
        if !lines[i].is_empty() && lines[i].len() + 1 + w.len() > IN {
            if i == 1 { break; }
            i = 1;
        }
        if !lines[i].is_empty() { lines[i].push(' '); }
        lines[i].push_str(&w);
    }
    vec![top, row(YEL, &score), row(CYA, &lines[0]), row(CYA, &lines[1]), row(RED, notice), bottom]
}

/// Paints the whole dock below `child_rows`, preserving the cursor.
pub fn draw(out: &mut Vec<u8>, g: &Game, cfg: &Config, child_rows: u16, cols: u16, compact: bool) {
    out.extend_from_slice(b"\x1b7\x1b[0m");
    for (i, r) in rows(g, cfg, compact).iter().enumerate() {
        let y = child_rows + 1 + i as u16;
        let x = cols - WIDTH + 1;
        out.extend_from_slice(format!("\x1b[{y};1H\x1b[2K\x1b[{y};{x}H{r}").as_bytes());
    }
    out.extend_from_slice(b"\x1b8");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_row_has_the_same_width() {
        let (mut g, c) = (Game::default(), Config::default());
        g.score = u64::MAX;
        g.record("cat a | grep b | sort > c; ps; curl x", 0, std::time::Instant::now(), &c);
        for compact in [false, true] {
            for r in rows(&g, &c, compact) {
                let mut esc = false;
                let n = r.chars().filter(|&ch| {
                    if ch == '\x1b' { esc = true; }
                    let visible = !esc;
                    if ch == 'm' { esc = false; }
                    visible
                }).count();
                assert_eq!(n, WIDTH as usize, "{r:?}");
            }
        }
    }
}
