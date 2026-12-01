// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::color_tools::{self, Rgb};
use crate::services::artwork::Artwork;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;
use windows::core::{w, PWSTR};
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_CURRENT_USER, KEY_READ,
};
use windows::Win32::System::Threading::{
    CreateProcessW, OpenProcess, QueryFullProcessImageNameW, CREATE_NO_WINDOW, PROCESS_INFORMATION,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, STARTUPINFOW,
};

#[derive(Debug, Clone)]
pub struct WallpaperTheme {
    pub title: String,
    pub accent: Option<Rgb>,
    pub preview: Option<Arc<Artwork>>,
}

pub struct WallpaperEngineService {
    pub is_running: bool,
    pub is_paused: bool,
    pub is_muted: bool,
    pub theme: Option<WallpaperTheme>,
    exe_path: Option<PathBuf>,
    config_stamp: Option<SystemTime>,
    project_dir: Option<PathBuf>,
}

impl WallpaperEngineService {
    pub fn new() -> Self {
        Self {
            is_running: false,
            is_paused: false,
            is_muted: false,
            theme: None,
            exe_path: None,
            config_stamp: None,
            project_dir: None,
        }
    }

    pub fn poll(&mut self) -> bool {
        let found = find_wallpaper_engine_process();
        let running = found.is_some();
        if let Some(p) = found {
            if !p.as_os_str().is_empty() {
                self.exe_path = Some(p);
            } else if self.exe_path.is_none() {
                self.exe_path = find_in_steam();
            }
        }
        let mut changed = running != self.is_running;
        self.is_running = running;

        if !running && changed {
            self.is_paused = false;
            self.is_muted = false;
            self.theme = None;
            self.project_dir = None;
            self.config_stamp = None;
        } else if running {
            if self.check_selected_wallpaper() {
                changed = true;
            }
        }
        changed
    }

    pub fn toggle_pause(&mut self) -> bool {
        let cmd = if self.is_paused { "play" } else { "pause" };
        if self.send(cmd) {
            self.is_paused = !self.is_paused;
            true
        } else {
            false
        }
    }

    pub fn toggle_mute(&mut self) -> bool {
        self.set_muted(!self.is_muted)
    }

    pub fn set_muted(&mut self, muted: bool) -> bool {
        if muted == self.is_muted {
            return false;
        }
        if self.send(if muted { "mute" } else { "unmute" }) {
            self.is_muted = muted;
            true
        } else {
            false
        }
    }

    pub fn next(&self) {
        let _ = self.send("nextWallpaper");
    }

    fn send(&self, command: &str) -> bool {
        if !self.is_running {
            return false;
        }
        let Some(exe) = &self.exe_path else {
            return false;
        };
        let cmdline = format!("\"{}\" -control {command}", exe.display());
        let mut cmd_w: Vec<u16> = cmdline.encode_utf16().chain(std::iter::once(0)).collect();
        let si = STARTUPINFOW {
            cb: std::mem::size_of::<STARTUPINFOW>() as u32,
            ..Default::default()
        };
        let mut pi = PROCESS_INFORMATION::default();
        unsafe {
            let ok = CreateProcessW(
                None,
                Some(PWSTR(cmd_w.as_mut_ptr())),
                None,
                None,
                false,
                CREATE_NO_WINDOW,
                None,
                None,
                &si,
                &mut pi,
            )
            .is_ok();
            if ok {
                let _ = CloseHandle(pi.hThread);
                let _ = CloseHandle(pi.hProcess);
            }
            ok
        }
    }

    fn check_selected_wallpaper(&mut self) -> bool {
        let Some(exe) = &self.exe_path else {
            return false;
        };
        let Some(dir) = exe.parent() else {
            return false;
        };
        let config = dir.join("config.json");
        let Ok(meta) = fs::metadata(&config) else {
            return false;
        };
        let Ok(stamp) = meta.modified() else {
            return false;
        };
        if self.config_stamp == Some(stamp) {
            return false;
        }
        let Some(proj_dir) = read_selected_wallpaper_dir(&config) else {
            return false;
        };
        self.config_stamp = Some(stamp);
        if self.project_dir.as_ref() == Some(&proj_dir) {
            return false;
        }
        self.project_dir = Some(proj_dir.clone());
        self.theme = Some(load_theme(&proj_dir));
        true
    }
}

fn find_wallpaper_engine_process() -> Option<PathBuf> {
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0).ok()?;
        let mut entry = PROCESSENTRY32W {
            dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut result = None;
        if Process32FirstW(snap, &mut entry).is_ok() {
            loop {
                let end = entry
                    .szExeFile
                    .iter()
                    .position(|&c| c == 0)
                    .unwrap_or(entry.szExeFile.len());
                let name = String::from_utf16_lossy(&entry.szExeFile[..end]);
                if name.eq_ignore_ascii_case("wallpaper64.exe")
                    || name.eq_ignore_ascii_case("wallpaper32.exe")
                {
                    let path = process_path(entry.th32ProcessID).unwrap_or_default();
                    result = Some(path);
                    break;
                }
                if Process32NextW(snap, &mut entry).is_err() {
                    break;
                }
            }
        }
        let _ = CloseHandle(snap);
        result
    }
}

fn process_path(pid: u32) -> Option<PathBuf> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let out = if QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok()
        {
            Some(PathBuf::from(String::from_utf16_lossy(&buf[..len as usize])))
        } else {
            None
        };
        let _ = CloseHandle(handle);
        out
    }
}

fn find_in_steam() -> Option<PathBuf> {
    unsafe {
        let mut hkey = HKEY::default();
        if RegOpenKeyExW(
            HKEY_CURRENT_USER,
            w!(r"Software\Valve\Steam"),
            Some(0),
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return None;
        }
        let mut buf = [0u16; 512];
        let mut bytes = (buf.len() * 2) as u32;
        let ok = RegQueryValueExW(
            hkey,
            w!("SteamPath"),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut bytes),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if !ok {
            return None;
        }
        let s = String::from_utf16_lossy(&buf[..(bytes as usize / 2)])
            .trim_end_matches('\0')
            .to_string();
        let p = PathBuf::from(s)
            .join("steamapps")
            .join("common")
            .join("wallpaper_engine")
            .join("wallpaper64.exe");
        if p.exists() {
            Some(p)
        } else {
            None
        }
    }
}

fn read_selected_wallpaper_dir(config_path: &Path) -> Option<PathBuf> {
    let text = fs::read_to_string(config_path).ok()?;
    let val: serde_json::Value = serde_json::from_str(&text).ok()?;
    let obj = val.as_object()?;
    for (_, user) in obj {
        let Some(sel) = user
            .get("general")
            .and_then(|g| g.get("wallpaperconfig"))
            .and_then(|wc| wc.get("selectedwallpapers"))
            .and_then(|s| s.as_object())
        else {
            continue;
        };
        let monitor = sel
            .get("Monitor0")
            .or_else(|| sel.values().next());
        if let Some(file_str) = monitor.and_then(|m| m.get("file")).and_then(|f| f.as_str()) {
            if !file_str.is_empty() {
                if let Some(parent) = Path::new(file_str).parent() {
                    return Some(parent.to_path_buf());
                }
            }
        }
    }
    None
}

fn load_theme(dir: &Path) -> WallpaperTheme {
    let mut title = "Wallpaper".to_string();
    let mut scheme: Option<Rgb> = None;
    let mut preview_name: Option<String> = None;

    if let Ok(raw) = fs::read_to_string(dir.join("project.json")) {
        if let Ok(doc) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(t) = doc.get("title").and_then(|v| v.as_str()) {
                if !t.is_empty() {
                    title = t.to_string();
                }
            }
            if let Some(p) = doc.get("preview").and_then(|v| v.as_str()) {
                preview_name = Some(p.to_string());
            }
            if let Some(v) = doc
                .get("general")
                .and_then(|g| g.get("properties"))
                .and_then(|p| p.get("schemecolor"))
                .and_then(|s| s.get("value"))
                .and_then(|v| v.as_str())
            {
                scheme = parse_scheme_color(v);
            }
        }
    }

    let preview = preview_name.and_then(|name| {
        let p = dir.join(name);
        fs::read(&p).ok().and_then(|bytes| Artwork::decode(&bytes, 128))
    });

    let accent = match scheme {
        Some(sc) if color_tools::is_vivid(sc) => Some(sc),
        _ => preview
            .as_ref()
            .and_then(|art| color_tools::vibrant_from_bgra(&art.still.pixels, art.still.width, art.still.height)),
    };

    WallpaperTheme {
        title,
        accent: accent.map(color_tools::readable),
        preview,
    }
}

fn parse_scheme_color(val: &str) -> Option<Rgb> {
    let parts: Vec<&str> = val.split_whitespace().collect();
    if parts.len() < 3 {
        return None;
    }
    let r = (parts[0].parse::<f64>().ok()?.clamp(0.0, 1.0) * 255.0).round() as u8;
    let g = (parts[1].parse::<f64>().ok()?.clamp(0.0, 1.0) * 255.0).round() as u8;
    let b = (parts[2].parse::<f64>().ok()?.clamp(0.0, 1.0) * 255.0).round() as u8;
    Some(Rgb::new(r, g, b))
}
