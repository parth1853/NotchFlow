// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::settings::{Alarm, AppSettings};
use chrono::{DateTime, Duration, Local, NaiveTime, TimeZone};
use std::collections::HashMap;
use std::path::PathBuf;
use windows::core::PCWSTR;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};

pub struct AlarmService {
    last_check: DateTime<Local>,
    rung_at: HashMap<String, DateTime<Local>>,
}

impl AlarmService {
    pub fn new() -> Self {
        Self {
            last_check: Local::now(),
            rung_at: HashMap::new(),
        }
    }

    pub fn reschedule(&mut self) {
        self.last_check = Local::now();
    }

    pub fn check(&mut self, settings: &mut AppSettings) -> Option<Alarm> {
        let now = Local::now();
        let mut fired: Option<Alarm> = None;
        let mut changed = false;

        for alarm in settings.alarms.iter_mut() {
            if !alarm.enabled {
                continue;
            }
            let (hh, mm) = alarm.hour_min();
            let Some(nt) = NaiveTime::from_hms_opt(hh, mm, 0) else {
                continue;
            };
            let today_dt = now.date_naive().and_time(nt);
            let Some(mut due) = Local.from_local_datetime(&today_dt).earliest() else {
                continue;
            };
            if due > now {
                due -= Duration::days(1);
            }
            if due <= self.last_check || now - due > Duration::minutes(10) {
                continue;
            }
            let key = format!("{}|{}", alarm.time, alarm.label);
            if self.rung_at.get(&key) == Some(&due) {
                continue;
            }
            self.rung_at.insert(key, due);
            let clone = alarm.clone();
            if !alarm.daily {
                alarm.enabled = false;
                changed = true;
            }
            fired = Some(clone);
            break;
        }
        self.last_check = now;
        if changed {
            settings.save();
        }
        fired
    }
}

pub fn play_alarm_loop() {
    let win_dir = std::env::var_os("WINDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"));
    let wav = win_dir.join("Media").join("Alarm01.wav");
    if wav.exists() {
        let wide: Vec<u16> = wav
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        // SND_FILENAME (0x20000) | SND_ASYNC (0x1) | SND_LOOP (0x8) | SND_NODEFAULT (0x2)
        call_play_sound(Some(&wide), 0x0002_000B);
    } else {
        play_exclamation();
    }
}

pub fn stop_alarm_sound() {
    call_play_sound(None, 0);
}

pub fn play_exclamation() {
    use windows::Win32::System::Diagnostics::Debug::MessageBeep;
    use windows::Win32::UI::WindowsAndMessaging::MESSAGEBOX_STYLE;
    unsafe {
        let _ = MessageBeep(MESSAGEBOX_STYLE(0x0000_0030));
    }
}

fn call_play_sound(path: Option<&[u16]>, flags: u32) {
    type PlaySoundWFn = unsafe extern "system" fn(PCWSTR, usize, u32) -> i32;
    unsafe {
        if let Ok(winmm) = LoadLibraryW(windows::core::w!("winmm.dll")) {
            if let Some(p) = GetProcAddress(winmm, windows::core::PCSTR(c"PlaySoundW".as_ptr() as _))
            {
                let f: PlaySoundWFn = std::mem::transmute(p);
                let ptr = path.map(|s| PCWSTR(s.as_ptr())).unwrap_or(PCWSTR::null());
                let _ = f(ptr, 0, flags);
            }
        }
    }
}
