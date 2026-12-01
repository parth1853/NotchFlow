// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::time::{Duration, Instant};

pub struct TimerService {
    pub is_active: bool,
    pub is_paused: bool,
    end_at: Instant,
    paused_remaining: Duration,
}

impl TimerService {
    pub fn new() -> Self {
        Self {
            is_active: false,
            is_paused: false,
            end_at: Instant::now(),
            paused_remaining: Duration::ZERO,
        }
    }

    pub fn remaining(&self) -> Duration {
        if !self.is_active {
            Duration::ZERO
        } else if self.is_paused {
            self.paused_remaining
        } else {
            self.end_at.saturating_duration_since(Instant::now())
        }
    }

    pub fn start(&mut self, duration: Duration) {
        self.end_at = Instant::now() + duration;
        self.is_active = true;
        self.is_paused = false;
    }

    pub fn toggle_pause(&mut self) {
        if !self.is_active {
            return;
        }
        if self.is_paused {
            self.end_at = Instant::now() + self.paused_remaining;
            self.is_paused = false;
        } else {
            self.paused_remaining = self.remaining();
            self.is_paused = true;
        }
    }

    pub fn add(&mut self, amount: Duration) {
        if !self.is_active {
            return;
        }
        if self.is_paused {
            self.paused_remaining += amount;
        } else {
            self.end_at += amount;
        }
    }

    pub fn cancel(&mut self) {
        self.is_active = false;
        self.is_paused = false;
    }

    /// Returns `true` if the timer just finished.
    pub fn poll_finished(&mut self) -> bool {
        if !self.is_active || self.is_paused {
            return false;
        }
        if Instant::now() >= self.end_at {
            self.is_active = false;
            return true;
        }
        false
    }

    pub fn format(d: Duration) -> String {
        let total = d.as_secs_f64().ceil() as u64;
        let h = total / 3600;
        let m = (total / 60) % 60;
        let s = total % 60;
        if h > 0 {
            format!("{h}:{m:02}:{s:02}")
        } else {
            format!("{m:02}:{s:02}")
        }
    }
}
