// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use windows::Win32::System::Power::{GetSystemPowerStatus, SYSTEM_POWER_STATUS};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BatteryAlert {
    PluggedIn,
    Unplugged,
    Low,
    Critical,
}

pub struct BatteryService {
    initialized: bool,
    last_on_ac: bool,
    warned_low: bool,
    warned_critical: bool,
}

impl BatteryService {
    pub const LOW_THRESHOLD: i32 = 20;
    pub const CRITICAL_THRESHOLD: i32 = 10;

    pub fn new() -> Self {
        Self {
            initialized: false,
            last_on_ac: false,
            warned_low: false,
            warned_critical: false,
        }
    }

    pub fn current_percent() -> Option<(i32, bool)> {
        let mut status = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
            return None;
        }
        let has_battery = status.BatteryFlag != 128
            && status.BatteryFlag != 255
            && status.BatteryLifePercent <= 100;
        if has_battery {
            Some((status.BatteryLifePercent as i32, status.ACLineStatus == 1))
        } else {
            None
        }
    }

    pub fn poll(&mut self) -> Option<(BatteryAlert, i32)> {
        let mut status = SYSTEM_POWER_STATUS::default();
        if unsafe { GetSystemPowerStatus(&mut status) }.is_err() {
            return None;
        }
        let has_battery = status.BatteryFlag != 128
            && status.BatteryFlag != 255
            && status.BatteryLifePercent <= 100;
        if !has_battery {
            return None;
        }
        let on_ac = status.ACLineStatus == 1;
        let percent = status.BatteryLifePercent as i32;

        if !self.initialized {
            self.initialized = true;
            self.last_on_ac = on_ac;
            self.warned_low = !on_ac && percent <= Self::LOW_THRESHOLD;
            self.warned_critical = !on_ac && percent <= Self::CRITICAL_THRESHOLD;
            return None;
        }

        if on_ac != self.last_on_ac {
            self.last_on_ac = on_ac;
            self.warned_low = !on_ac && percent <= Self::LOW_THRESHOLD;
            self.warned_critical = !on_ac && percent <= Self::CRITICAL_THRESHOLD;
            return Some((
                if on_ac {
                    BatteryAlert::PluggedIn
                } else {
                    BatteryAlert::Unplugged
                },
                percent,
            ));
        }

        if on_ac {
            self.warned_low = false;
            self.warned_critical = false;
            return None;
        }

        if percent <= Self::CRITICAL_THRESHOLD && !self.warned_critical {
            self.warned_critical = true;
            self.warned_low = true;
            return Some((BatteryAlert::Critical, percent));
        }
        if percent <= Self::LOW_THRESHOLD && !self.warned_low {
            self.warned_low = true;
            return Some((BatteryAlert::Low, percent));
        }
        if percent > Self::LOW_THRESHOLD {
            self.warned_low = false;
        }
        if percent > Self::CRITICAL_THRESHOLD {
            self.warned_critical = false;
        }
        None
    }
}
