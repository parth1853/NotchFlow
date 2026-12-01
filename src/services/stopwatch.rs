// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::time::{Duration, Instant};

pub struct StopwatchService {
    pub is_active: bool,
    pub is_running: bool,
    accumulated: Duration,
    started_at: Option<Instant>,
}

impl StopwatchService {
    pub fn new() -> Self {
        Self {
            is_active: false,
            is_running: false,
            accumulated: Duration::ZERO,
            started_at: None,
        }
    }

    pub fn elapsed(&self) -> Duration {
        match (self.is_running, self.started_at) {
            (true, Some(t)) => self.accumulated + t.elapsed(),
            _ => self.accumulated,
        }
    }

    pub fn start(&mut self) {
        self.is_active = true;
        if !self.is_running {
            self.started_at = Some(Instant::now());
            self.is_running = true;
        }
    }

    pub fn toggle_pause(&mut self) {
        if !self.is_active {
            return;
        }
        if self.is_running {
            if let Some(t) = self.started_at.take() {
                self.accumulated += t.elapsed();
            }
            self.is_running = false;
        } else {
            self.started_at = Some(Instant::now());
            self.is_running = true;
        }
    }

    pub fn reset(&mut self) {
        self.is_active = false;
        self.is_running = false;
        self.accumulated = Duration::ZERO;
        self.started_at = None;
    }

    pub fn format(d: Duration, tenths: bool) -> String {
        let total_secs = d.as_secs();
        let h = total_secs / 3600;
        let m = (total_secs / 60) % 60;
        let s = total_secs % 60;
        let base = if h > 0 {
            format!("{h}:{m:02}:{s:02}")
        } else {
            format!("{m:02}:{s:02}")
        };
        if tenths {
            format!("{base}.{}", (d.subsec_millis() / 100) % 10)
        } else {
            base
        }
    }
}
