// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::time::{Duration, Instant};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum IslandView {
    Clock,
    Media,
    Timer,
    Stopwatch,
    Volume,
    Brightness,
    Battery,
    TimerDone,
    /// Short info alert (device, lock key, Focus, clipboard, status, calendar reminder).
    Info,
    /// Another app's notification.
    Notification,
}

pub struct TransientPriority;

impl TransientPriority {
    pub const OSD: i32 = 1;
    pub const CLIPBOARD: i32 = 1;
    pub const LOCK_KEY: i32 = 1;
    pub const DEVICE: i32 = 2;
    pub const FOCUS: i32 = 2;
    pub const BATTERY: i32 = 2;
    pub const CALENDAR: i32 = 3;
    pub const NOTIFICATION: i32 = 3;
    pub const LOW_BATTERY: i32 = 3;
    pub const TIMER_DONE: i32 = 4;
    pub const ALARM: i32 = 5;
}

/// Decides what the island shows: transient alerts (priority-ordered) > timer > stopwatch > media > clock.
#[derive(Debug)]
pub struct StateController {
    pub timer_active: bool,
    pub stopwatch_active: bool,
    pub media_playing: bool,
    pub is_expanded: bool,
    transient: Option<IslandView>,
    transient_priority: i32,
    transient_until: Option<Instant>,
}

impl StateController {
    pub fn new() -> Self {
        Self {
            timer_active: false,
            stopwatch_active: false,
            media_playing: false,
            is_expanded: false,
            transient: None,
            transient_priority: 0,
            transient_until: None,
        }
    }

    pub fn transient(&self) -> Option<IslandView> {
        self.transient
    }

    pub fn transient_deadline(&self) -> Option<Instant> {
        self.transient_until
    }

    fn activities(&self) -> [Option<IslandView>; 3] {
        let mut out = [None; 3];
        let mut idx = 0;
        if self.timer_active {
            out[idx] = Some(IslandView::Timer);
            idx += 1;
        }
        if self.stopwatch_active {
            out[idx] = Some(IslandView::Stopwatch);
            idx += 1;
        }
        if self.media_playing {
            out[idx] = Some(IslandView::Media);
        }
        out
    }

    pub fn persistent_view(&self) -> IslandView {
        self.activities()[0].unwrap_or(IslandView::Clock)
    }

    pub fn secondary_view(&self) -> Option<IslandView> {
        self.activities()[1]
    }

    pub fn current_view(&self) -> IslandView {
        self.transient.unwrap_or_else(|| self.persistent_view())
    }

    pub fn can_show_transient(&self, priority: i32) -> bool {
        self.transient.is_none() || priority >= self.transient_priority
    }

    pub fn show_transient(&mut self, view: IslandView, priority: i32, duration: Duration) -> bool {
        if !self.can_show_transient(priority) {
            return false;
        }
        self.transient = Some(view);
        self.transient_priority = priority;
        self.transient_until = Some(Instant::now() + duration);
        true
    }

    pub fn dismiss_transient(&mut self) -> bool {
        if self.transient.is_none() {
            return false;
        }
        self.transient = None;
        self.transient_priority = 0;
        self.transient_until = None;
        true
    }

    pub fn expire_if_due(&mut self, now: Instant) -> bool {
        if let Some(until) = self.transient_until {
            if now >= until {
                return self.dismiss_transient();
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn priority_and_secondary_activity() {
        let mut st = StateController::new();
        assert_eq!(st.current_view(), IslandView::Clock);
        st.media_playing = true;
        st.timer_active = true;
        assert_eq!(st.persistent_view(), IslandView::Timer);
        assert_eq!(st.secondary_view(), Some(IslandView::Media));
        assert!(st.show_transient(IslandView::Battery, TransientPriority::BATTERY, Duration::from_secs(3)));
        assert!(!st.show_transient(IslandView::Volume, TransientPriority::OSD, Duration::from_secs(2)));
        assert_eq!(st.current_view(), IslandView::Battery);
        st.dismiss_transient();
        assert_eq!(st.current_view(), IslandView::Timer);
    }
}
