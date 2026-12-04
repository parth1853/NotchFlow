// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::http;
use crate::settings::AppSettings;
use chrono::{DateTime, Duration as ChronoDur, Utc};
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, SW_SHOWNORMAL, WM_APP};

pub const WM_APP_UPDATE_STATE: u32 = WM_APP + 34;
pub const REPOSITORY: &str = "parth1853/NotchFlow";
pub const CURRENT_VERSION: (u32, u32, u32) = (1, 3, 0);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UpdateState {
    Idle,
    Checking,
    UpToDate,
    Available,
    Downloading,
    ReadyToInstall,
    Installing,
    Failed,
}

#[derive(Debug, Clone)]
pub struct UpdateInfo {
    pub version: (u32, u32, u32),
    pub version_str: String,
    pub page_url: String,
    pub installer_url: String,
    pub installer_name: String,
    pub checksum_url: String,
}

struct UpdateOutcome {
    state: UpdateState,
    latest: Option<UpdateInfo>,
    error: Option<String>,
    downloaded: Option<PathBuf>,
    checked_at: Option<String>,
}

pub struct UpdateService {
    hwnd: HWND,
    pub state: UpdateState,
    pub latest: Option<UpdateInfo>,
    pub error: Option<String>,
    pub downloaded_installer: Option<PathBuf>,
    pub waiting_for: Option<String>,
    busy: Arc<AtomicBool>,
    dirty: Arc<AtomicBool>,
    pending: Arc<Mutex<Option<UpdateOutcome>>>,
}

impl UpdateService {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            state: UpdateState::Idle,
            latest: None,
            error: None,
            downloaded_installer: None,
            waiting_for: None,
            busy: Arc::new(AtomicBool::new(false)),
            dirty: Arc::new(AtomicBool::new(false)),
            pending: Arc::new(Mutex::new(None)),
        }
    }

    pub fn current_version_str() -> String {
        format!(
            "{}.{}.{}",
            CURRENT_VERSION.0, CURRENT_VERSION.1, CURRENT_VERSION.2
        )
    }

    pub fn is_installed() -> bool {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("unins000.exe").exists()))
            .unwrap_or(false)
    }

    pub fn should_auto_check(settings: &AppSettings) -> bool {
        if !settings.check_for_updates {
            return false;
        }
        if let Some(ref last) = settings.last_update_check {
            if let Ok(dt) = DateTime::parse_from_rfc3339(last) {
                if Utc::now() - dt.with_timezone(&Utc) < ChronoDur::hours(24) {
                    return false;
                }
            }
        }
        true
    }

    pub fn check(&mut self, settings: &AppSettings, manual: bool) {
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        self.state = UpdateState::Checking;
        self.error = None;
        let auto_install = settings.auto_install_updates;
        let installed = Self::is_installed();
        let busy = self.busy.clone();
        let dirty = self.dirty.clone();
        let pending = self.pending.clone();
        let hwnd_raw = self.hwnd.0 as isize;

        std::thread::Builder::new()
            .name("update-check".into())
            .spawn(move || {
                let outcome = run_check(installed, auto_install, manual);
                if let Ok(mut g) = pending.lock() {
                    *g = Some(outcome);
                }
                dirty.store(true, Ordering::SeqCst);
                busy.store(false, Ordering::SeqCst);
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_UPDATE_STATE,
                        Default::default(),
                        Default::default(),
                    );
                }
            })
            .ok();
    }

    pub fn poll(&mut self, settings: &mut AppSettings) -> bool {
        if !self.dirty.swap(false, Ordering::SeqCst) {
            return false;
        }
        if let Ok(mut g) = self.pending.lock() {
            if let Some(out) = g.take() {
                self.state = out.state;
                self.latest = out.latest;
                self.error = out.error;
                self.downloaded_installer = out.downloaded;
                if let Some(ts) = out.checked_at {
                    settings.last_update_check = Some(ts);
                    settings.save();
                }
                return true;
            }
        }
        false
    }

    pub fn install(&mut self) -> bool {
        if self.state != UpdateState::ReadyToInstall {
            return false;
        }
        let Some(ref path) = self.downloaded_installer else {
            return false;
        };
        if !path.exists() {
            return false;
        }
        self.state = UpdateState::Installing;
        let path_w: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let args_w: Vec<u16> =
            "/VERYSILENT /SUPPRESSMSGBOXES /NORESTART /MERGETASKS=\"!identity\""
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
        unsafe {
            ShellExecuteW(
                None,
                w!("open"),
                PCWSTR(path_w.as_ptr()),
                PCWSTR(args_w.as_ptr()),
                None,
                SW_SHOWNORMAL,
            );
        }
        true
    }
}

fn run_check(installed: bool, auto_install: bool, manual: bool) -> UpdateOutcome {
    let ua = format!("NotchFlow/{}", UpdateService::current_version_str());
    let api_url = format!("https://api.github.com/repos/{REPOSITORY}/releases/latest");
    let resp = match http::get_with_headers(
        &api_url,
        &ua,
        &[("Accept", "application/vnd.github+json")],
        20_000,
        4 * 1024 * 1024,
    ) {
        Ok(r) => r,
        Err(_) => {
            return UpdateOutcome {
                state: UpdateState::Failed,
                latest: None,
                error: Some("Couldn't reach GitHub".into()),
                downloaded: None,
                checked_at: None,
            }
        }
    };
    let checked_at = Some(Utc::now().to_rfc3339());
    if resp.status == 404 {
        return UpdateOutcome {
            state: UpdateState::UpToDate,
            latest: None,
            error: None,
            downloaded: None,
            checked_at,
        };
    }
    if !(200..300).contains(&resp.status) {
        return UpdateOutcome {
            state: UpdateState::Failed,
            latest: None,
            error: Some(format!("HTTP {}", resp.status)),
            downloaded: None,
            checked_at,
        };
    }
    let Ok(json) = serde_json::from_slice::<serde_json::Value>(&resp.body) else {
        return UpdateOutcome {
            state: UpdateState::Failed,
            latest: None,
            error: Some("Invalid release response".into()),
            downloaded: None,
            checked_at,
        };
    };
    if json["draft"].as_bool() == Some(true) || json["prerelease"].as_bool() == Some(true) {
        return UpdateOutcome {
            state: UpdateState::UpToDate,
            latest: None,
            error: None,
            downloaded: None,
            checked_at,
        };
    }
    let tag = json["tag_name"].as_str().unwrap_or("");
    let Some(ver) = parse_version(tag.trim_start_matches(['v', 'V'])) else {
        return UpdateOutcome {
            state: UpdateState::UpToDate,
            latest: None,
            error: None,
            downloaded: None,
            checked_at,
        };
    };
    let mut inst_url = None;
    let mut inst_name = None;
    let mut sum_url = None;
    if let Some(assets) = json["assets"].as_array() {
        for a in assets {
            let name = a["name"].as_str().unwrap_or("");
            let url = a["browser_download_url"].as_str().unwrap_or("");
            if is_official_download(url)
                && (name.eq_ignore_ascii_case("NotchFlow.exe") || name.starts_with("NotchFlow-"))
                && name.ends_with(".exe")
            {
                inst_name = Some(name.to_string());
                inst_url = Some(url.to_string());
            }
        }
        if let Some(ref iname) = inst_name {
            let expected_sum = format!("{iname}.sha256");
            for a in assets {
                let name = a["name"].as_str().unwrap_or("");
                let url = a["browser_download_url"].as_str().unwrap_or("");
                if name == expected_sum && is_official_download(url) {
                    sum_url = Some(url.to_string());
                }
            }
        }
    }
    let (Some(installer_url), Some(installer_name), Some(checksum_url)) =
        (inst_url, inst_name, sum_url)
    else {
        return UpdateOutcome {
            state: UpdateState::UpToDate,
            latest: None,
            error: None,
            downloaded: None,
            checked_at,
        };
    };

    let info = UpdateInfo {
        version: ver,
        version_str: format!("{}.{}.{}", ver.0, ver.1, ver.2),
        page_url: json["html_url"]
            .as_str()
            .unwrap_or(&format!("https://github.com/{REPOSITORY}/releases"))
            .to_string(),
        installer_url: installer_url.clone(),
        installer_name: installer_name.clone(),
        checksum_url: checksum_url.clone(),
    };

    if ver <= CURRENT_VERSION {
        return UpdateOutcome {
            state: UpdateState::UpToDate,
            latest: Some(info),
            error: None,
            downloaded: None,
            checked_at,
        };
    }

    if !installed || !(auto_install || manual) {
        return UpdateOutcome {
            state: UpdateState::Available,
            latest: Some(info),
            error: None,
            downloaded: None,
            checked_at,
        };
    }

    // Download & verify SHA-256
    let Ok(sum_text) = http::get_string(&checksum_url, &ua, 20_000) else {
        return UpdateOutcome {
            state: UpdateState::Failed,
            latest: Some(info),
            error: Some("Couldn't reach GitHub".into()),
            downloaded: None,
            checked_at,
        };
    };
    let expected_hex: String = sum_text
        .split_whitespace()
        .find(|tok| tok.len() == 64 && tok.chars().all(|c| c.is_ascii_hexdigit()))
        .unwrap_or("")
        .to_ascii_lowercase();
    if expected_hex.len() != 64 {
        return UpdateOutcome {
            state: UpdateState::Failed,
            latest: Some(info),
            error: Some("The update's checksum file is invalid".into()),
            downloaded: None,
            checked_at,
        };
    }

    let dir = AppSettings::local_appdata_dir().join("Updates");
    if let Ok(entries) = fs::read_dir(&dir) {
        for e in entries.flatten() {
            let _ = fs::remove_file(e.path());
        }
    }
    let target = dir.join(&installer_name);
    let partial = dir.join(format!("{installer_name}.partial"));
    match http::download_to_file_with_sha256(&installer_url, &ua, &partial, 120_000, 400 * 1024 * 1024) {
        Ok(actual) if actual.eq_ignore_ascii_case(&expected_hex) => {
            if fs::rename(&partial, &target).is_ok() {
                UpdateOutcome {
                    state: UpdateState::ReadyToInstall,
                    latest: Some(info),
                    error: None,
                    downloaded: Some(target),
                    checked_at,
                }
            } else {
                let _ = fs::remove_file(&partial);
                UpdateOutcome {
                    state: UpdateState::Failed,
                    latest: Some(info),
                    error: Some("Failed to stage update".into()),
                    downloaded: None,
                    checked_at,
                }
            }
        }
        Ok(_) => {
            let _ = fs::remove_file(&partial);
            UpdateOutcome {
                state: UpdateState::Failed,
                latest: Some(info),
                error: Some("The downloaded update didn't match its checksum and was deleted".into()),
                downloaded: None,
                checked_at,
            }
        }
        Err(_) => {
            let _ = fs::remove_file(&partial);
            UpdateOutcome {
                state: UpdateState::Failed,
                latest: Some(info),
                error: Some("Couldn't reach GitHub".into()),
                downloaded: None,
                checked_at,
            }
        }
    }
}

pub fn parse_version(s: &str) -> Option<(u32, u32, u32)> {
    let mut parts = s.trim().split('.');
    let maj = parts.next()?.parse::<u32>().ok()?;
    let min = parts.next()?.parse::<u32>().ok()?;
    let pat = parts.next().and_then(|p| p.parse::<u32>().ok()).unwrap_or(0);
    Some((maj, min, pat))
}

fn is_official_download(url: &str) -> bool {
    url.starts_with(&format!("https://github.com/{REPOSITORY}/releases/download/"))
}
