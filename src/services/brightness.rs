// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::thread::JoinHandle;
use windows::core::{w, BSTR};
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoInitializeSecurity, CoSetProxyBlanket, CoUninitialize,
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, EOAC_NONE, RPC_C_AUTHN_LEVEL_CALL,
    RPC_C_AUTHN_LEVEL_DEFAULT, RPC_C_IMP_LEVEL_IMPERSONATE,
};
use windows::Win32::System::Rpc::{RPC_C_AUTHN_WINNT, RPC_C_AUTHZ_NONE};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::System::Wmi::{
    IWbemLocator, WbemLocator, WBEM_FLAG_FORWARD_ONLY, WBEM_FLAG_RETURN_IMMEDIATELY,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_BRIGHTNESS: u32 = WM_APP + 23;

pub struct BrightnessService {
    stop: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl BrightnessService {
    pub fn start(hwnd: HWND) -> Self {
        let stop = Arc::new(AtomicBool::new(false));
        let stop_clone = stop.clone();
        let hwnd_raw = hwnd.0 as isize;
        let worker = std::thread::Builder::new()
            .name("brightness-wmi".into())
            .spawn(move || unsafe {
                let hr = CoInitializeEx(None, COINIT_MULTITHREADED);
                let _ = CoInitializeSecurity(
                    None,
                    -1,
                    None,
                    None,
                    RPC_C_AUTHN_LEVEL_DEFAULT,
                    RPC_C_IMP_LEVEL_IMPERSONATE,
                    None,
                    EOAC_NONE,
                    None,
                );
                let _ = run_wmi_loop(hwnd_raw, &stop_clone);
                if hr.is_ok() {
                    CoUninitialize();
                }
            })
            .ok();

        Self { stop, worker }
    }
}

impl Drop for BrightnessService {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = self.worker.take();
    }
}

unsafe fn run_wmi_loop(hwnd_raw: isize, stop: &AtomicBool) -> windows::core::Result<()> {
    let locator: IWbemLocator = CoCreateInstance(&WbemLocator, None, CLSCTX_INPROC_SERVER)?;
    let services = locator.ConnectServer(
        &BSTR::from("root\\WMI"),
        &BSTR::new(),
        &BSTR::new(),
        &BSTR::new(),
        0,
        &BSTR::new(),
        None,
    )?;
    CoSetProxyBlanket(
        &services,
        RPC_C_AUTHN_WINNT,
        RPC_C_AUTHZ_NONE,
        None,
        RPC_C_AUTHN_LEVEL_CALL,
        RPC_C_IMP_LEVEL_IMPERSONATE,
        None,
        EOAC_NONE,
    )?;

    let enumerator = services.ExecNotificationQuery(
        &BSTR::from("WQL"),
        &BSTR::from("SELECT * FROM WmiMonitorBrightnessEvent"),
        WBEM_FLAG_FORWARD_ONLY | WBEM_FLAG_RETURN_IMMEDIATELY,
        None,
    )?;

    while !stop.load(Ordering::SeqCst) {
        let mut objects = [None; 1];
        let mut returned = 0u32;
        let hr = enumerator.Next(1000, &mut objects, &mut returned);
        if hr.is_err() && returned == 0 {
            // Timed out (WBEM_S_TIMEDOUT) or disconnected
            continue;
        }
        if returned > 0 {
            if let Some(obj) = &objects[0] {
                let mut val = VARIANT::default();
                if obj.Get(w!("Brightness"), 0, &mut val, None, None).is_ok() {
                    if let Ok(level) = i32::try_from(&val) {
                        let _ = PostMessageW(
                            Some(HWND(hwnd_raw as *mut _)),
                            WM_APP_BRIGHTNESS,
                            WPARAM(level as usize),
                            LPARAM(0),
                        );
                    }
                }
            }
        }
    }
    Ok(())
}
