// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::settings::AppSettings;
use std::path::PathBuf;
use windows::core::{w, PCWSTR};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Shell::ShellExecuteW;
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

const APPMODEL_ERROR_NO_PACKAGE: i32 = 15700;

pub fn has_identity() -> bool {
    type GetCurrentPackageFullNameFn = unsafe extern "system" fn(*mut u32, *mut u16) -> i32;
    unsafe {
        let Ok(k32) = LoadLibraryW(w!("kernel32.dll")) else {
            return false;
        };
        let Some(p) = GetProcAddress(
            k32,
            windows::core::PCSTR(c"GetCurrentPackageFullName".as_ptr() as _),
        ) else {
            return false;
        };
        let f: GetCurrentPackageFullNameFn = std::mem::transmute(p);
        let mut len = 0u32;
        f(&mut len, std::ptr::null_mut()) != APPMODEL_ERROR_NO_PACKAGE
    }
}

pub fn setup_script_path() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
        .join("Identity")
        .join("setup-identity.ps1")
}

pub fn setup_log_path() -> PathBuf {
    AppSettings::local_appdata_dir()
        .join("Identity")
        .join("setup.log")
}

pub fn run_setup() {
    let script = setup_script_path();
    let args = format!(
        "-NoProfile -ExecutionPolicy Bypass -File \"{}\" -Restart",
        script.display()
    );
    let args_w: Vec<u16> = args.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            w!("powershell.exe"),
            PCWSTR(args_w.as_ptr()),
            None,
            SW_SHOWNORMAL,
        );
    }
}
