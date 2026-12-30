//! Combo multiplier: variety inside one line, or a streak of lines inside the time window.
use std::time::{Duration, Instant};

pub const MAX: u32 = 5;

#[derive(Default)]
pub struct Combo { pub level: u32, last: Option<Instant> }

impl Combo {
    pub fn hit(&mut self, variety: u32, now: Instant, window: Duration) -> u32 {
        let alive = self.last.is_some_and(|t| now.duration_since(t) <= window);
        let streak = if alive { self.level + 1 } else { 1 };
        self.level = streak.max(variety).min(MAX);
        self.last = Some(now);
        self.level
    }

    pub fn reset(&mut self) { *self = Combo::default(); }

    /// Returns true if the combo has just run out.
    pub fn expire(&mut self, now: Instant, window: Duration) -> bool {
        if self.last.is_some_and(|t| now.duration_since(t) > window) {
            self.reset();
            return true;
        }
        false
    }

    pub fn deadline(&self, window: Duration) -> Option<Instant> { self.last.map(|t| t + window) }
}
