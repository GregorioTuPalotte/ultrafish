//! `key = value` file at $XDG_CONFIG_HOME/fish-style-hud/config. Unknown keys are reported.
use crate::classify::Tag;
use std::{env, fs, path::PathBuf, time::Duration};

pub struct Config {
    pub compact: bool,
    pub combo_window: Duration,
    pub notice: Duration,
    pub points: [u32; 12],
    pub ranks: Vec<(u64, String)>,
}

impl Default for Config {
    fn default() -> Self {
        let ranks = [(0, "DORMANT"), (100, "DECENT"), (500, "CLEAN"), (1500, "BRUTAL"),
                     (4000, "ANARCHIC"), (10000, "SUPREME"), (25000, "UNCHAINED")];
        Config {
            compact: false,
            combo_window: Duration::from_secs(30),
            notice: Duration::from_secs(4),
            // same order as Tag::ALL
            points: [10, 5, 20, 20, 15, 15, 15, 20, 10, 25, 15, 10],
            ranks: ranks.iter().map(|(n, s)| (*n, s.to_string())).collect(),
        }
    }
}

impl Config {
    pub fn path() -> Option<PathBuf> {
        let base = env::var_os("XDG_CONFIG_HOME").map(PathBuf::from)
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
        Some(base.join("fish-style-hud/config"))
    }

    pub fn load() -> (Config, Vec<String>) {
        let text = Self::path().and_then(|p| fs::read_to_string(p).ok()).unwrap_or_default();
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> (Config, Vec<String>) {
        let mut c = Config::default();
        let mut bad = Vec::new();
        let mut ranks = Vec::new();
        for (n, raw) in text.lines().enumerate() {
            let l = raw.trim();
            if l.is_empty() || l.starts_with('#') { continue; }
            let ok = l.split_once('=').and_then(|(k, v)| {
                let (k, v) = (k.trim(), v.trim());
                match k {
                    "compact" => c.compact = v.parse().ok()?,
                    "combo_window" => c.combo_window = Duration::from_secs(v.parse().ok()?),
                    "notice_seconds" => c.notice = Duration::from_secs(v.parse().ok()?),
                    "rank" => {
                        let (at, name) = v.split_once(' ')?;
                        ranks.push((at.parse().ok()?, name.trim().chars().filter(|ch| !ch.is_control()).collect()));
                    }
                    _ => {
                        let label = k.strip_prefix("points.")?;
                        let i = Tag::ALL.iter().position(|t| t.label() == label)?;
                        c.points[i] = v.parse::<u32>().ok()?.min(10_000);
                    }
                }
                Some(())
            });
            if ok.is_none() { bad.push(format!("config line {}: {l}", n + 1)); }
        }
        if !ranks.is_empty() {
            ranks.sort();
            c.ranks = ranks;
        }
        (c, bad)
    }
}
