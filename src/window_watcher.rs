// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use windows::core::BOOL;
use windows::Win32::Foundation::{HWND, LPARAM, RECT};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED, DWMWA_EXTENDED_FRAME_BOUNDS};
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent, HWINEVENTHOOK};
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetAncestor, GetClassNameW, GetWindow, GetWindowLongPtrW, GetWindowRect,
    GetWindowThreadProcessId, IsIconic, IsWindowVisible, PostMessageW, SetWindowPos, GA_ROOT,
    GWL_EXSTYLE, GW_HWNDPREV, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER,
    SWP_NOSIZE, WM_APP, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
};

pub const WM_APP_WIN_EVENT: u32 = WM_APP + 10;

const WINEVENT_OUTOFCONTEXT: u32 = 0x0000;
const WINEVENT_SKIPOWNPROCESS: u32 = 0x0002;
const EVENT_SYSTEM_FOREGROUND: u32 = 0x0003;
const EVENT_SYSTEM_MINIMIZESTART: u32 = 0x0016;
const EVENT_SYSTEM_MINIMIZEEND: u32 = 0x0017;
const EVENT_OBJECT_DESTROY: u32 = 0x8001;
const EVENT_OBJECT_SHOW: u32 = 0x8002;
const EVENT_OBJECT_HIDE: u32 = 0x8003;
const EVENT_OBJECT_REORDER: u32 = 0x8004;
const EVENT_OBJECT_LOCATIONCHANGE: u32 = 0x800B;
const EVENT_OBJECT_CLOAKED: u32 = 0x8017;
const EVENT_OBJECT_UNCLOAKED: u32 = 0x8018;
const OBJID_WINDOW: i32 = 0;
const CHILDID_SELF: i32 = 0;

static NOTIFY_HWND: Mutex<isize> = Mutex::new(0);
static EVENT_PENDING: AtomicBool = AtomicBool::new(false);

pub struct WindowEventWatcher {
    hooks: Vec<HWINEVENTHOOK>,
}

impl WindowEventWatcher {
    pub fn start(target_hwnd: HWND) -> Self {
        if let Ok(mut guard) = NOTIFY_HWND.lock() {
            *guard = target_hwnd.0 as isize;
        }
        EVENT_PENDING.store(false, Ordering::SeqCst);

        let mut hooks = Vec::new();
        let ranges = [
            (EVENT_SYSTEM_FOREGROUND, EVENT_SYSTEM_FOREGROUND),
            (EVENT_SYSTEM_MINIMIZESTART, EVENT_SYSTEM_MINIMIZEEND),
            (EVENT_OBJECT_DESTROY, EVENT_OBJECT_REORDER),
            (EVENT_OBJECT_LOCATIONCHANGE, EVENT_OBJECT_LOCATIONCHANGE),
            (EVENT_OBJECT_CLOAKED, EVENT_OBJECT_UNCLOAKED),
        ];
        unsafe {
            for (min, max) in ranges {
                let h = SetWinEventHook(
                    min,
                    max,
                    None,
                    Some(win_event_proc),
                    0,
                    0,
                    WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                );
                if !h.is_invalid() {
                    hooks.push(h);
                }
            }
        }
        Self { hooks }
    }

    pub fn take_pending() -> bool {
        EVENT_PENDING.swap(false, Ordering::SeqCst)
    }
}

impl Drop for WindowEventWatcher {
    fn drop(&mut self) {
        if let Ok(mut guard) = NOTIFY_HWND.lock() {
            *guard = 0;
        }
        unsafe {
            for h in self.hooks.drain(..) {
                let _ = UnhookWinEvent(h);
            }
        }
    }
}

unsafe extern "system" fn win_event_proc(
    _hook: HWINEVENTHOOK,
    event_type: u32,
    hwnd: HWND,
    id_object: i32,
    id_child: i32,
    _thread: u32,
    _time: u32,
) {
    if hwnd.0.is_null() || id_object != OBJID_WINDOW || id_child != CHILDID_SELF {
        return;
    }
    if event_type != EVENT_SYSTEM_FOREGROUND && GetAncestor(hwnd, GA_ROOT) != hwnd {
        return;
    }
    if !EVENT_PENDING.swap(true, Ordering::SeqCst) {
        if let Ok(guard) = NOTIFY_HWND.lock() {
            let target = *guard;
            if target != 0 {
                let _ = PostMessageW(Some(HWND(target as *mut _)), WM_APP_WIN_EVENT, Default::default(), Default::default());
            }
        }
    }
}

pub fn is_shown_on_screen(hwnd: HWND) -> bool {
    unsafe {
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return false;
        }
        let mut cloaked: i32 = 0;
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_CLOAKED,
            &mut cloaked as *mut i32 as *mut _,
            std::mem::size_of::<i32>() as u32,
        )
        .is_ok()
            && cloaked != 0
        {
            return false;
        }
        true
    }
}

pub fn try_get_frame_bounds(hwnd: HWND) -> Option<RECT> {
    unsafe {
        let mut r = RECT::default();
        if DwmGetWindowAttribute(
            hwnd,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            &mut r as *mut RECT as *mut _,
            std::mem::size_of::<RECT>() as u32,
        )
        .is_ok()
        {
            return Some(r);
        }
        if GetWindowRect(hwnd, &mut r).is_ok() {
            return Some(r);
        }
        None
    }
}

pub fn rects_intersect(a: RECT, b: RECT) -> bool {
    a.right > a.left
        && a.bottom > a.top
        && a.left < b.right
        && a.right > b.left
        && a.top < b.bottom
        && a.bottom > b.top
}

pub fn window_class_name(hwnd: HWND) -> String {
    let mut buf = [0u16; 128];
    let len = unsafe { GetClassNameW(hwnd, &mut buf) };
    if len <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..len as usize])
    }
}

/// Checks whether a non-shell app window covers `area` behind the island.
pub fn is_app_behind(area: RECT) -> bool {
    struct Ctx {
        area: RECT,
        own_pid: u32,
        found: bool,
    }
    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        if !IsWindowVisible(hwnd).as_bool() || IsIconic(hwnd).as_bool() {
            return BOOL(1);
        }
        let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE) as u32;
        if (ex & WS_EX_TOOLWINDOW.0) != 0 || (ex & WS_EX_TRANSPARENT.0) != 0 {
            return BOOL(1);
        }
        let Some(r) = try_get_frame_bounds(hwnd) else {
            return BOOL(1);
        };
        if !rects_intersect(r, ctx.area) {
            return BOOL(1);
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        if pid == ctx.own_pid {
            return BOOL(1);
        }
        if !is_shown_on_screen(hwnd) {
            return BOOL(1);
        }
        let cls = window_class_name(hwnd);
        if matches!(
            cls.as_str(),
            "Progman" | "WorkerW" | "Shell_TrayWnd" | "Shell_SecondaryTrayWnd"
        ) {
            return BOOL(1);
        }
        ctx.found = true;
        BOOL(0)
    }

    let mut ctx = Ctx {
        area,
        own_pid: unsafe { GetCurrentProcessId() },
        found: false,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.found
}

/// Checks if the topmost window behind the island is a WinUI 3 window (whose DWM shared thumbnails draw blank).
pub fn is_winui_top_behind(island_hwnd: HWND, gpu_hwnd: Option<HWND>, bounds: RECT) -> bool {
    struct Ctx {
        island: isize,
        gpu: isize,
        bounds: RECT,
        winui: bool,
    }
    unsafe extern "system" fn enum_cb(hwnd: HWND, lparam: LPARAM) -> BOOL {
        let ctx = &mut *(lparam.0 as *mut Ctx);
        let h = hwnd.0 as isize;
        if h == ctx.island || (ctx.gpu != 0 && h == ctx.gpu) || !is_shown_on_screen(hwnd) {
            return BOOL(1);
        }
        let mut r = RECT::default();
        if GetWindowRect(hwnd, &mut r).is_err() || !rects_intersect(r, ctx.bounds) {
            return BOOL(1);
        }
        ctx.winui = window_class_name(hwnd) == "WinUIDesktopWin32WindowClass";
        BOOL(0)
    }

    let mut ctx = Ctx {
        island: island_hwnd.0 as isize,
        gpu: gpu_hwnd.map(|h| h.0 as isize).unwrap_or(0),
        bounds,
        winui: false,
    };
    unsafe {
        let _ = EnumWindows(Some(enum_cb), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.winui
}

pub fn keep_on_top(island_hwnd: HWND, gpu_hwnd: Option<HWND>, force: bool) {
    if island_hwnd.0.is_null() {
        return;
    }
    if !force && !is_covered_from_above(island_hwnd) {
        return;
    }
    let flags = SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOOWNERZORDER;
    unsafe {
        let _ = SetWindowPos(island_hwnd, Some(HWND_TOPMOST), 0, 0, 0, 0, flags);
        if let Some(gpu) = gpu_hwnd {
            if !gpu.0.is_null() {
                let _ = SetWindowPos(gpu, Some(island_hwnd), 0, 0, 0, 0, flags);
            }
        }
    }
}

fn is_covered_from_above(island_hwnd: HWND) -> bool {
    unsafe {
        let mut mine = RECT::default();
        if GetWindowRect(island_hwnd, &mut mine).is_err() {
            return false;
        }
        let mut w = GetWindow(island_hwnd, GW_HWNDPREV);
        while let Ok(prev) = w {
            if prev.0.is_null() {
                break;
            }
            if is_shown_on_screen(prev) {
                let mut r = RECT::default();
                if GetWindowRect(prev, &mut r).is_ok() && rects_intersect(r, mine) {
                    return true;
                }
            }
            w = GetWindow(prev, GW_HWNDPREV);
        }
        false
    }
}
