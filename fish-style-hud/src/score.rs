//! Points, bonuses, ranks and achievements.
use crate::{analyzer::analyze, classify::*, combo::{self, Combo}, config::Config};
use std::collections::{HashSet, VecDeque};
use std::time::Instant;

#[derive(Default)]
pub struct Game {
    pub score: u64,
    pub combo: Combo,
    pub tags: Vec<Tag>,
    pub notice: Option<(String, Instant)>,
    recent: VecDeque<String>,
    used: HashSet<String>,
    unlocked: HashSet<&'static str>,
}

impl Game {
    pub fn rank<'a>(&self, cfg: &'a Config) -> &'a str {
        cfg.ranks.iter().rev().find(|r| self.score >= r.0).map_or("-", |r| r.1.as_str())
    }

    fn say(&mut self, msg: impl Into<String>, now: Instant, cfg: &Config) {
        self.notice = Some((msg.into(), now + cfg.notice));
    }

    fn unlock(&mut self, name: &'static str, when: bool, now: Instant, cfg: &Config) {
        if when && self.unlocked.insert(name) {
            self.say(format!("* {name}"), now, cfg);
        }
    }

    /// Scores one finished command line. Returns the points gained.
    pub fn record(&mut self, cmd: &str, status: i32, now: Instant, cfg: &Config) -> u64 {
        let line = analyze(cmd);
        if is_risky(&line) {
            self.combo.reset();
            self.tags.clear();
            self.say("RISKY: NO STYLE", now, cfg);
            return 0;
        }
        if status != 0 {
            self.combo.reset();
            self.tags.clear();
            self.say("FAILED", now, cfg);
            return 0;
        }
        let tags = classify(&line);
        if tags.is_empty() {
            return 0; // neutral: neither feeds nor breaks the combo
        }
        let key = cmd.trim().to_string();
        let repeats = self.recent.iter().filter(|c| **c == key).count() as u32;
        self.recent.push_back(key);
        if self.recent.len() > 8 { self.recent.pop_front(); }

        self.tags = tags.clone();
        if repeats >= 3 {
            self.say("STALE: TRY NEW", now, cfg);
            return 0;
        }
        let base: u64 = tags.iter().map(|t| cfg.points[Tag::ALL.iter().position(|a| a == t).unwrap()] as u64).sum();
        let has = |t| tags.contains(&t);
        let bonus = if has(Tag::Pipe) && (has(Tag::Filter) || has(Tag::Sort)) { 25 } else { 0 };
        let before = self.rank(cfg).to_string();
        let mult = self.combo.hit(tags.len() as u32, now, cfg.combo_window);
        // x1 = 1.0, each extra level adds 0.5; repeats halve.
        let gain = ((base + bonus) * (mult as u64 + 1) / 2) >> repeats;
        self.score = self.score.saturating_add(gain);
        self.say(format!("+{gain}"), now, cfg);

        self.used.extend(line.commands.iter().map(|c| c.name.clone()));
        self.unlock("FIRST PIPE", has(Tag::Pipe), now, cfg);
        self.unlock("PLUMBER", line.pipes >= 2 && has(Tag::Filter), now, cfg);
        self.unlock("EXPLORER", self.used.len() >= 10, now, cfg);
        self.unlock("MAX COMBO", mult == combo::MAX, now, cfg);
        let after = self.rank(cfg);
        if after != before {
            let msg = format!("RANK {after}");
            self.say(msg, now, cfg);
        }
        gain
    }

    pub fn reset(&mut self) { *self = Game::default(); }

    /// Expires notices and combos. Returns true if the HUD changed.
    pub fn tick(&mut self, now: Instant, cfg: &Config) -> bool {
        let mut changed = self.combo.expire(now, cfg.combo_window);
        if self.notice.as_ref().is_some_and(|n| now >= n.1) {
            self.notice = None;
            changed = true;
        }
        changed
    }

    pub fn next_deadline(&self, cfg: &Config) -> Option<Instant> {
        [self.notice.as_ref().map(|n| n.1), self.combo.deadline(cfg.combo_window)].into_iter().flatten().min()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn spec_example_gives_x4() {
        let (mut g, c) = (Game::default(), Config::default());
        assert!(g.record(r"find . -type f | grep '\.c$' | sort", 0, Instant::now(), &c) > 0);
        assert_eq!(g.combo.level, 4);
    }

    #[test]
    fn spam_failure_and_risk_earn_nothing() {
        let (mut g, c, t) = (Game::default(), Config::default(), Instant::now());
        for _ in 0..3 { assert!(g.record("ls", 0, t, &c) > 0); }
        assert_eq!(g.record("ls", 0, t, &c), 0);
        assert_eq!(g.record("cat x", 1, t, &c), 0);
        assert_eq!(g.combo.level, 0);
        assert_eq!(g.record("rm -rf build", 0, t, &c), 0);
    }

    #[test]
    fn combo_expires() {
        let (mut g, c, t) = (Game::default(), Config::default(), Instant::now());
        g.record("ls", 0, t, &c);
        g.tick(t + Duration::from_secs(31), &c);
        assert_eq!(g.combo.level, 0);
    }
}
