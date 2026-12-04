// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![allow(dead_code)]

mod color_tools;
mod gpu_blur;
mod http;
mod screen_capture;
mod services;
mod settings;
mod spring;
mod state;
mod tray;
mod ui;
mod window_watcher;

use crate::gpu_blur::GpuBlurBackdrop;
use crate::settings::AppSettings;
use crate::ui::island_window::{IslandWindow, WM_APP_OPEN_SETTINGS};
use chrono::Local;
use std::fs::{self, OpenOptions};
use std::io::Write;
use windows::core::w;
use windows::Win32::Foundation::{CloseHandle, ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Ole::{OleInitialize, OleUninitialize};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::HiDpi::{
    SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW};

pub fn log_error(msg: &str) {
    let dir = AppSettings::appdata_dir();
    let _ = fs::create_dir_all(&dir);
    let path = dir.join("error.log");
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "[{}] {msg}", Local::now().format("%Y-%m-%d %H:%M:%S"));
    }
}

fn main() {
    std::panic::set_hook(Box::new(|info| {
        log_error(&format!("panic: {info}"));
    }));

    unsafe {
        let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    }

    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a.eq_ignore_ascii_case("--probe-gpu-blur")) {
        let code = GpuBlurBackdrop::probe_exit_code();
        std::process::exit(code);
    }
    if let Some(pos) = args.iter().position(|a| a.eq_ignore_ascii_case("--dump-screenshots")) {
        let dir = args
            .get(pos + 1)
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("docs/screenshots"));
        unsafe {
            let ole_ok = OleInitialize(None).is_ok();
            let ok = IslandWindow::dump_screenshots(&dir);
            if ole_ok {
                OleUninitialize();
            }
            std::process::exit(if ok { 0 } else { 1 });
        }
    }
    if let Some(pos) = args.iter().position(|a| a.eq_ignore_ascii_case("--dump-demo-frames")) {
        let dir = args
            .get(pos + 1)
            .map(std::path::PathBuf::from)
            .unwrap_or_else(|| std::path::PathBuf::from("target/demo_frames"));
        unsafe {
            let ole_ok = OleInitialize(None).is_ok();
            let ok = IslandWindow::dump_demo_frames(&dir);
            if ole_ok {
                OleUninitialize();
            }
            std::process::exit(if ok { 0 } else { 1 });
        }
    }

    let open_settings = args.iter().any(|a| a.eq_ignore_ascii_case("--settings"));

    let mutex_handle = unsafe {
        match CreateMutexW(None, false, w!("Local\\NotchFlowSingleInstance")) {
            Ok(h) => {
                if GetLastError() == ERROR_ALREADY_EXISTS {
                    if open_settings {
                        if let Ok(hwnd) = FindWindowW(w!("NotchFlowIslandWindow"), None) {
                            if !hwnd.0.is_null() {
                                let _ = PostMessageW(
                                    Some(hwnd),
                                    WM_APP_OPEN_SETTINGS,
                                    Default::default(),
                                    Default::default(),
                                );
                            }
                        }
                    }
                    let _ = CloseHandle(h);
                    return;
                }
                Some(h)
            }
            Err(_) => None,
        }
    };

    unsafe {
        let ole_ok = OleInitialize(None).is_ok();
        IslandWindow::create_and_run(open_settings);
        if ole_ok {
            OleUninitialize();
        }
        if let Some(h) = mutex_handle {
            let _ = CloseHandle(h);
        }
    }
}
