// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::ffi::c_void;
use std::sync::atomic::{AtomicI32, AtomicIsize, Ordering};
use windows::core::{w, PCSTR};
use windows::Win32::Foundation::HWND;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_FOCUS_CHANGED: u32 = WM_APP + 24;

const QUIET_HOURS_PROFILE: u64 = 0x0D83_063E_A3BF_1C75;

type WnfCallbackFn = unsafe extern "system" fn(
    state_name: u64,
    change_stamp: u32,
    type_id: *const c_void,
    context: *mut c_void,
    buffer: *const c_void,
    buffer_size: u32,
) -> i32;

type NtQueryWnfStateDataFn = unsafe extern "system" fn(
    state_name: *const u64,
    type_id: *const c_void,
    explicit_scope: *const c_void,
    change_stamp: *mut u32,
    buffer: *mut u8,
    buffer_size: *mut u32,
) -> i32;

type RtlSubscribeWnfFn = unsafe extern "system" fn(
    subscription: *mut *mut c_void,
    state_name: u64,
    change_stamp: u32,
    callback: WnfCallbackFn,
    context: *mut c_void,
    type_id: *const c_void,
    serialization_group: u32,
    flags: u32,
) -> i32;

type RtlUnsubscribeWnfFn = unsafe extern "system" fn(subscription: *mut c_void) -> i32;

static TARGET_HWND: AtomicIsize = AtomicIsize::new(0);
static PROFILE: AtomicI32 = AtomicI32::new(-1);

pub struct FocusService {
    subscription: *mut c_void,
    unsubscribe: Option<RtlUnsubscribeWnfFn>,
}

impl FocusService {
    pub fn new() -> Self {
        Self {
            subscription: std::ptr::null_mut(),
            unsubscribe: None,
        }
    }

    pub fn is_on(&self) -> bool {
        PROFILE.load(Ordering::SeqCst) > 0
    }

    pub fn is_user_dnd(&self) -> bool {
        PROFILE.load(Ordering::SeqCst) == 1
    }

    pub fn start(&mut self, hwnd: HWND) {
        if !self.subscription.is_null() {
            return;
        }
        TARGET_HWND.store(hwnd.0 as isize, Ordering::SeqCst);
        unsafe {
            let Ok(ntdll) = LoadLibraryW(w!("ntdll.dll")) else {
                return;
            };
            let Some(q_ptr) = GetProcAddress(ntdll, PCSTR(c"NtQueryWnfStateData".as_ptr() as _))
            else {
                return;
            };
            let Some(s_ptr) = GetProcAddress(
                ntdll,
                PCSTR(c"RtlSubscribeWnfStateChangeNotification".as_ptr() as _),
            ) else {
                return;
            };
            let Some(u_ptr) = GetProcAddress(
                ntdll,
                PCSTR(c"RtlUnsubscribeWnfStateChangeNotification".as_ptr() as _),
            ) else {
                return;
            };

            let query: NtQueryWnfStateDataFn = std::mem::transmute(q_ptr);
            let subscribe: RtlSubscribeWnfFn = std::mem::transmute(s_ptr);
            let unsub: RtlUnsubscribeWnfFn = std::mem::transmute(u_ptr);

            let mut stamp = 0u32;
            let mut buf = [0u8; 4];
            let mut size = 4u32;
            if query(
                &QUIET_HOURS_PROFILE,
                std::ptr::null(),
                std::ptr::null(),
                &mut stamp,
                buf.as_mut_ptr(),
                &mut size,
            ) == 0
                && size >= 4
            {
                PROFILE.store(i32::from_le_bytes(buf), Ordering::SeqCst);
            }

            let mut sub: *mut c_void = std::ptr::null_mut();
            if subscribe(
                &mut sub,
                QUIET_HOURS_PROFILE,
                stamp,
                wnf_callback,
                std::ptr::null_mut(),
                std::ptr::null(),
                0,
                0,
            ) == 0
            {
                self.subscription = sub;
                self.unsubscribe = Some(unsub);
            }
        }
    }

    pub fn stop(&mut self) {
        if !self.subscription.is_null() {
            if let Some(unsub) = self.unsubscribe {
                unsafe {
                    let _ = unsub(self.subscription);
                }
            }
            self.subscription = std::ptr::null_mut();
        }
    }
}

impl Drop for FocusService {
    fn drop(&mut self) {
        self.stop();
        TARGET_HWND.store(0, Ordering::SeqCst);
    }
}

unsafe extern "system" fn wnf_callback(
    _state_name: u64,
    _change_stamp: u32,
    _type_id: *const c_void,
    _context: *mut c_void,
    buffer: *const c_void,
    buffer_size: u32,
) -> i32 {
    if !buffer.is_null() && buffer_size >= 4 {
        let profile = *(buffer as *const i32);
        let prev = PROFILE.swap(profile, Ordering::SeqCst);
        let was_dnd = prev == 1;
        let now_dnd = profile == 1;
        if was_dnd != now_dnd {
            let target = TARGET_HWND.load(Ordering::SeqCst);
            if target != 0 {
                let _ = PostMessageW(
                    Some(HWND(target as *mut _)),
                    WM_APP_FOCUS_CHANGED,
                    windows::Win32::Foundation::WPARAM(now_dnd as usize),
                    Default::default(),
                );
            }
        }
    }
    0
}
