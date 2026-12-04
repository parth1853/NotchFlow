// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::color_tools::{parse_hex_color, Rgb};
use crate::services::quick_apps::{self, InstalledApp};
use crate::services::updater::{self, UpdateState};
use crate::services::{hotkey, startup, weather};
use crate::settings::{
    AccentSource, Alarm, AppSettings, ClockFormat, GlassEngine, IdleStyle, IslandMaterial,
    IslandMode, PageNavigation, SurfaceStyle, TemperatureUnit,
};
use crate::ui::d2d::{
    d2d_color, draw_glyph, draw_text_fmt, solid_brush, D2dShared, TextAlign, TextWeight,
    WindowSurface,
};
use crate::ui::text_input::TextInput;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{D2D1_ELLIPSE, D2D1_ROUNDED_RECT, ID2D1DeviceContext};
use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_IMMERSIVE_DARK_MODE};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetKeyState, ReleaseCapture, SetCapture, VK_CONTROL, VK_ESCAPE, VK_LWIN, VK_MENU, VK_RWIN,
    VK_SHIFT,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetClientRect, GetSystemMetrics, LoadCursorW,
    PostMessageW, RegisterClassExW, SetForegroundWindow, SetTimer, KillTimer, ShowWindow,
    IDC_ARROW, SM_CXSCREEN, SM_CYSCREEN, SW_SHOWNORMAL, WM_APP, WM_CHAR, WM_CLOSE, WM_DESTROY,
    WM_KEYDOWN, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_PAINT, WM_SIZE,
    WM_SYSKEYDOWN, WM_TIMER, WNDCLASSEXW, WS_OVERLAPPEDWINDOW,
};
use windows_numerics::Vector2;

pub const WM_APP_SETTINGS_CHANGED: u32 = WM_APP + 50;
pub const WM_APP_SETTINGS_CHECK_UPDATE: u32 = WM_APP + 51;
pub const WM_APP_SETTINGS_INSTALL_UPDATE: u32 = WM_APP + 52;
pub const WM_APP_SETTINGS_OPEN_WHATS_NEW: u32 = WM_APP + 53;
pub const WM_APP_SETTINGS_CHECK_NOTIF: u32 = WM_APP + 54;
const WM_APP_CITIES_LOADED: u32 = WM_APP + 55;
const WM_APP_APPS_LOADED: u32 = WM_APP + 56;
pub const WM_APP_SETTINGS_QUIT: u32 = WM_APP + 57;

const SAVE_TIMER_ID: usize = 9001;
const CARET_TIMER_ID: usize = 9002;
const SIDEBAR_W: f32 = 168.0;
const BOTTOM_H: f32 = 52.0;

const SWATCHES: [&str; 12] = [
    "#0A84FF", "#5E5CE6", "#BF5AF2", "#FF375F", "#FF9F0A", "#FFD60A", "#30D158", "#64D2FF",
    "#FF6B6B", "#A8FF78", "#00E5FF", "#E040FB",
];

#[derive(Debug, Clone)]
pub struct SettingsLiveInfo {
    pub glass_status: String,
    pub notif_status: String,
    pub update_state: UpdateState,
    pub update_version: Option<String>,
    pub update_error: Option<String>,
}

impl Default for SettingsLiveInfo {
    fn default() -> Self {
        Self {
            glass_status: "Auto".into(),
            notif_status: String::new(),
            update_state: UpdateState::Idle,
            update_version: None,
            update_error: None,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ActiveField {
    None,
    CustomHex,
    IcsUrl,
    CitySearch,
    AppSearch,
    AlarmTime(usize),
    AlarmLabel(usize),
}

#[derive(Clone)]
enum HitAction {
    NavScroll(f32),
    ResetDefaults,
    CloseWindow,
    Toggle(ToggleId),
    SetMode(IslandMode),
    SetMaterial(IslandMaterial),
    SetSurfaceStyle(SurfaceStyle),
    SetGlassEngine(GlassEngine),
    ApplyAnimPreset(f64, f64),
    QuitApp,
    SetAccent(AccentSource),
    SetCustomHex(String),
    SetFont(String),
    SetClockFormat(ClockFormat),
    SetIdleStyle(IdleStyle),
    SetPageNav(PageNavigation),
    SetTempUnit(TemperatureUnit),
    Slider { id: SliderId, rect: D2D_RECT_F, min: f64, max: f64, step: f64 },
    FocusField(ActiveField),
    AddIcsUrl,
    RemoveIcsUrl(usize),
    SearchCities,
    PickCity(usize),
    AddAlarm,
    ToggleAlarmEnabled(usize),
    ToggleAlarmDaily(usize),
    RemoveAlarm(usize),
    MoveQuickApp(usize, i32),
    RemoveQuickApp(usize),
    AddQuickApp(String),
    ToggleHotkeyRecord,
    ClearHotkey,
    ToggleStartup,
    CheckUpdates,
    InstallUpdate,
    OpenUpdatesPage,
    RequestNotifPerm,
    OpenGithub,
    OpenDataFolder,
    OpenWhatsNew,
}

#[derive(Clone, Copy)]
enum ToggleId {
    TextShadow,
    ColorfulIcons,
    GradientAccent,
    ShowClockInExpanded,
    ShowQuitButton,
    AutoHideIdle,
    AdaptiveBackground,
    SolidWhenExpanded,
    ShowSeconds,
    ShowDateWhenIdle,
    ExpandOnHover,
    NotificationsEnabled,
    NotificationsHideText,
    PrivacyIndicator,
    ShelfEnabled,
    ShelfKeepAfterDrag,
    CalendarEnabled,
    WindowsCalendar,
    WeatherEnabled,
    WeatherDeviceLoc,
    WeatherIdlePill,
    ShowArtBanner,
    MotionArtwork,
    ClickOpensMedia,
    RealWaveform,
    WallpaperControls,
    MuteWallpaper,
    ShowSecondActivity,
    StatusAlerts,
    TodoEnabled,
    NotesEnabled,
    DeviceAlerts,
    LockKeyAlerts,
    FocusAlerts,
    CopyAlerts,
    PasteAlerts,
    ClipboardPreview,
    HideVolumeFlyout,
    CheckUpdates,
    AutoInstallUpdates,
}

#[derive(Clone, Copy)]
enum SliderId {
    BgOpacity,
    GlassBlur,
    GlassTint,
    GlassShine,
    Scale,
    ExpandedWidth,
    Roundness,
    OutlineWidth,
    OutlineOpacity,
    ShadowStrength,
    DesktopOpacity,
    BgTint,
    HoverDelay,
    CollapseDelay,
    AutoHideDelay,
    AnimSpeed,
    Bounciness,
    NotifDuration,
    CalReminder,
    QuickAppSize,
    OsdDuration,
    AlertDuration,
    TopOffset,
}

struct HitZone {
    id: usize,
    rect: D2D_RECT_F,
    action: HitAction,
    is_sidebar: bool,
    is_footer: bool,
}

struct SettingsState {
    hwnd: HWND,
    island_hwnd: HWND,
    shared: Rc<RefCell<D2dShared>>,
    surface: WindowSurface,
    settings: Rc<RefCell<AppSettings>>,
    live_info: Rc<RefCell<SettingsLiveInfo>>,

    client_w: f32,
    client_h: f32,
    scroll_y: f32,
    max_scroll: f32,
    nav_scroll_y: f32,
    nav_max_scroll: f32,
    hover_id: Option<usize>,
    dragging_slider: Option<(SliderId, D2D_RECT_F, f64, f64, f64)>,

    hits: Vec<HitZone>,
    section_tops: Vec<(String, f32)>,

    active_field: ActiveField,
    hex_input: TextInput,
    ics_input: TextInput,
    city_input: TextInput,
    app_search_input: TextInput,
    alarm_time_inputs: Vec<TextInput>,
    alarm_label_inputs: Vec<TextInput>,

    city_results: Vec<weather::Place>,
    city_searching: bool,
    pending_cities: Arc<Mutex<Option<Vec<weather::Place>>>>,

    installed_apps: Option<Vec<InstalledApp>>,
    pending_apps: Arc<Mutex<Option<Vec<InstalledApp>>>>,

    recording_hotkey: bool,
    startup_enabled: bool,
    last_paint: Instant,
}

pub struct SettingsWindow {
    pub hwnd: HWND,
}

static CLASS_REG: std::sync::Once = std::sync::Once::new();

impl SettingsWindow {
    pub fn open(
        island_hwnd: HWND,
        shared: Rc<RefCell<D2dShared>>,
        settings: Rc<RefCell<AppSettings>>,
        live_info: Rc<RefCell<SettingsLiveInfo>>,
    ) -> Option<Self> {
        unsafe {
            let hinst = GetModuleHandleW(None).ok()?;
            let cls = w!("DislandRustSettingsWindow");
            CLASS_REG.call_once(|| {
                let wc = WNDCLASSEXW {
                    cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                    lpszClassName: cls,
                    hInstance: hinst.into(),
                    hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                    lpfnWndProc: Some(wnd_proc),
                    ..Default::default()
                };
                RegisterClassExW(&wc);
            });

            let sw = GetSystemMetrics(SM_CXSCREEN);
            let sh = GetSystemMetrics(SM_CYSCREEN);
            let w = 700;
            let h = 780;
            let x = (sw - w) / 2;
            let y = (sh - h) / 2;

            let hwnd = CreateWindowExW(
                Default::default(),
                cls,
                w!("Disland Rust Settings"),
                WS_OVERLAPPEDWINDOW,
                x,
                y,
                w,
                h,
                None,
                None,
                Some(hinst.into()),
                None,
            )
            .ok()?;

            let dark: i32 = 1;
            let _ = DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_IMMERSIVE_DARK_MODE,
                &dark as *const i32 as *const _,
                std::mem::size_of::<i32>() as u32,
            );

            let mut cr = RECT::default();
            let _ = GetClientRect(hwnd, &mut cr);
            let cw = (cr.right - cr.left).max(1) as u32;
            let ch = (cr.bottom - cr.top).max(1) as u32;

            let surface = match WindowSurface::new_hwnd(&shared.borrow(), hwnd, cw, ch) {
                Ok(s) => s,
                Err(_) => {
                    let _ = DestroyWindow(hwnd);
                    return None;
                }
            };

            let dpi = GetDpiForWindow(hwnd).max(96) as f32;
            let scale = dpi / 96.0;

            let mut hex_input = TextInput::new(false, 24);
            hex_input.set_text(settings.borrow().custom_accent.clone());
            let mut alarm_time_inputs = Vec::new();
            let mut alarm_label_inputs = Vec::new();
            for a in &settings.borrow().alarms {
                let mut ti = TextInput::new(false, 8);
                ti.set_text(a.time.clone());
                alarm_time_inputs.push(ti);
                let mut li = TextInput::new(false, 48);
                li.set_text(a.label.clone());
                alarm_label_inputs.push(li);
            }

            let pending_apps = Arc::new(Mutex::new(None));
            let pending_apps_bg = pending_apps.clone();
            let hwnd_raw = hwnd.0 as isize;
            std::thread::Builder::new()
                .name("settings-apps-list".into())
                .spawn(move || {
                    let apps = quick_apps::list_installed_apps();
                    if let Ok(mut g) = pending_apps_bg.lock() {
                        *g = Some(apps);
                    }
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_APPS_LOADED,
                        Default::default(),
                        Default::default(),
                    );
                })
                .ok();

            let state = Box::new(SettingsState {
                hwnd,
                island_hwnd,
                shared,
                surface,
                settings,
                live_info,
                client_w: cw as f32 / scale,
                client_h: ch as f32 / scale,
                scroll_y: 0.0,
                max_scroll: 0.0,
                nav_scroll_y: 0.0,
                nav_max_scroll: 0.0,
                hover_id: None,
                dragging_slider: None,
                hits: Vec::new(),
                section_tops: Vec::new(),
                active_field: ActiveField::None,
                hex_input,
                ics_input: TextInput::new(false, 512),
                city_input: TextInput::new(false, 80),
                app_search_input: TextInput::new(false, 64),
                alarm_time_inputs,
                alarm_label_inputs,
                city_results: Vec::new(),
                city_searching: false,
                pending_cities: Arc::new(Mutex::new(None)),
                installed_apps: None,
                pending_apps,
                recording_hotkey: false,
                startup_enabled: startup::is_enabled(),
                last_paint: Instant::now(),
            });

            windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                Box::into_raw(state) as isize,
            );

            let _ = SetTimer(Some(hwnd), CARET_TIMER_ID, 400, None);
            let _ = ShowWindow(hwnd, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(hwnd);
            Some(Self { hwnd })
        }
    }

    pub fn focus_existing(&self) {
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOWNORMAL);
            let _ = SetForegroundWindow(self.hwnd);
        }
    }

    pub fn invalidate(&self) {
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    pub fn dump_png(&self, path: &std::path::Path) -> bool {
        unsafe {
            let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                self.hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
            ) as *mut SettingsState;
            if ptr.is_null() {
                return false;
            }
            let st = &mut *ptr;
            st.paint();
            st.paint();
            if let Some((bgra, w, h)) = st.surface.capture_bgra() {
                return crate::ui::d2d::save_png_file(path, &bgra, w, h, false, None);
            }
        }
        false
    }
}

impl SettingsState {
    fn invalidate(&self) {
        unsafe {
            let _ = windows::Win32::Graphics::Gdi::InvalidateRect(Some(self.hwnd), None, false);
        }
    }

    fn notify_change(&self) {
        unsafe {
            let _ = PostMessageW(
                Some(self.island_hwnd),
                WM_APP_SETTINGS_CHANGED,
                Default::default(),
                Default::default(),
            );
            let _ = SetTimer(Some(self.hwnd), SAVE_TIMER_ID, 400, None);
        }
    }

    fn set_focus_field(&mut self, field: ActiveField) {
        self.active_field = field;
        self.hex_input.focused = matches!(field, ActiveField::CustomHex);
        self.ics_input.focused = matches!(field, ActiveField::IcsUrl);
        self.city_input.focused = matches!(field, ActiveField::CitySearch);
        self.app_search_input.focused = matches!(field, ActiveField::AppSearch);
        for (i, ti) in self.alarm_time_inputs.iter_mut().enumerate() {
            ti.focused = matches!(field, ActiveField::AlarmTime(j) if i == j);
        }
        for (i, li) in self.alarm_label_inputs.iter_mut().enumerate() {
            li.focused = matches!(field, ActiveField::AlarmLabel(j) if i == j);
        }
    }

    fn active_input_mut(&mut self) -> Option<&mut TextInput> {
        match self.active_field {
            ActiveField::None => None,
            ActiveField::CustomHex => Some(&mut self.hex_input),
            ActiveField::IcsUrl => Some(&mut self.ics_input),
            ActiveField::CitySearch => Some(&mut self.city_input),
            ActiveField::AppSearch => Some(&mut self.app_search_input),
            ActiveField::AlarmTime(i) => self.alarm_time_inputs.get_mut(i),
            ActiveField::AlarmLabel(i) => self.alarm_label_inputs.get_mut(i),
        }
    }

    fn sync_alarm_inputs_len(&mut self) {
        let alarms = self.settings.borrow().alarms.clone();
        self.alarm_time_inputs.clear();
        self.alarm_label_inputs.clear();
        for a in alarms {
            let mut ti = TextInput::new(false, 8);
            ti.set_text(a.time);
            self.alarm_time_inputs.push(ti);
            let mut li = TextInput::new(false, 48);
            li.set_text(a.label);
            self.alarm_label_inputs.push(li);
        }
    }

    fn paint(&mut self) {
        let dpi = unsafe { GetDpiForWindow(self.hwnd).max(96) as f32 };
        let scale = dpi / 96.0;
        let mut cr = RECT::default();
        unsafe {
            let _ = GetClientRect(self.hwnd, &mut cr);
        }
        let cw_px = (cr.right - cr.left).max(1) as u32;
        let ch_px = (cr.bottom - cr.top).max(1) as u32;
        self.client_w = cw_px as f32 / scale;
        self.client_h = ch_px as f32 / scale;
        if cw_px != self.surface.width_px || ch_px != self.surface.height_px {
            self.surface.resize(cw_px, ch_px);
        }
        if !self.surface.begin_draw(dpi) {
            return;
        }

        self.hits.clear();
        self.section_tops.clear();
        let dc = self.surface.dc.clone();
        let now = Instant::now();
        self.last_paint = now;

        // Paint backgrounds
        let bg_main = d2d_color(Rgb::new(0x1C, 0x1C, 0x1E), 1.0);
        let bg_side = d2d_color(Rgb::new(0x16, 0x16, 0x18), 1.0);
        let border_col = d2d_color(Rgb::new(0x24, 0x24, 0x28), 1.0);
        let hover_col = d2d_color(Rgb::new(0x24, 0x24, 0x28), 1.0);
        let selected_col = d2d_color(Rgb::new(0x2C, 0x2C, 0x2E), 1.0);
        let accent_col = d2d_color(Rgb::new(0x0A, 0x84, 0xFF), 1.0);
        let text_primary = d2d_color(Rgb::WHITE, 0.96);
        let text_secondary = d2d_color(Rgb::WHITE, 0.62);
        let text_faint = d2d_color(Rgb::WHITE, 0.42);
        let danger_col = d2d_color(Rgb::new(0xFF, 0x45, 0x3A), 1.0);
        let warn_col = d2d_color(Rgb::new(0xFF, 0x9F, 0x0A), 1.0);
        let ok_col = d2d_color(Rgb::new(0x30, 0xD1, 0x58), 1.0);

        unsafe {
            if let Some(b) = solid_brush(&dc, bg_main) {
                dc.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: self.client_w,
                        bottom: self.client_h,
                    },
                    &b,
                );
            }
            if let Some(b) = solid_brush(&dc, bg_side) {
                dc.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: 0.0,
                        right: SIDEBAR_W,
                        bottom: self.client_h - BOTTOM_H,
                    },
                    &b,
                );
                dc.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: self.client_h - BOTTOM_H,
                        right: self.client_w,
                        bottom: self.client_h,
                    },
                    &b,
                );
            }
            if let Some(b) = solid_brush(&dc, border_col) {
                dc.FillRectangle(
                    &D2D_RECT_F {
                        left: SIDEBAR_W - 1.0,
                        top: 0.0,
                        right: SIDEBAR_W,
                        bottom: self.client_h - BOTTOM_H,
                    },
                    &b,
                );
                dc.FillRectangle(
                    &D2D_RECT_F {
                        left: 0.0,
                        top: self.client_h - BOTTOM_H,
                        right: self.client_w,
                        bottom: self.client_h - BOTTOM_H + 1.0,
                    },
                    &b,
                );
            }
        }

        let content_h = (self.client_h - BOTTOM_H).max(1.0);
        let content_x = SIDEBAR_W + 24.0;
        let content_w = (self.client_w - SIDEBAR_W - 56.0).max(220.0);

        // Build and draw scrollable main content clipped to main viewport
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F {
                    left: SIDEBAR_W,
                    top: 0.0,
                    right: self.client_w,
                    bottom: content_h,
                },
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }

        let settings_snap = self.settings.borrow().clone();
        let live_snap = self.live_info.borrow().clone();
        let mut y = 8.0 - self.scroll_y;
        let mut next_id = 1usize;

        let shared_rc = self.shared.clone();
        let mut sh = shared_rc.borrow_mut();

        // Helper closures via struct/macro-like inline calls
        let draw_section = |y: &mut f32,
                            title: &str,
                            nav_title: &str,
                            tops: &mut Vec<(String, f32)>,
                            scroll_y: f32,
                            sh: &mut D2dShared| {
            *y += 18.0;
            tops.push((nav_title.to_string(), (*y + scroll_y - 12.0).max(0.0)));
            if let Some(fmt) = sh.text_format(
                "Segoe UI Variable Text",
                12.0,
                TextWeight::SemiBold,
                TextAlign::Left,
                false,
                false,
            ) {
                draw_text_fmt(
                    &dc,
                    sh,
                    title,
                    &fmt,
                    D2D_RECT_F {
                        left: content_x,
                        top: *y,
                        right: content_x + content_w,
                        bottom: *y + 20.0,
                    },
                    text_secondary,
                    false,
                    false,
                );
            }
            *y += 24.0;
        };

        let draw_note = |y: &mut f32, text: &str, col: D2D1_COLOR_F, sh: &mut D2dShared| {
            if let Some(fmt) = sh.text_format(
                "Segoe UI Variable Text",
                12.0,
                TextWeight::Normal,
                TextAlign::Left,
                false,
                true,
            ) {
                let (_, h) = sh.measure_text(text, &fmt, content_w, 400.0);
                let h = h.max(16.0);
                draw_text_fmt(
                    &dc,
                    sh,
                    text,
                    &fmt,
                    D2D_RECT_F {
                        left: content_x,
                        top: *y,
                        right: content_x + content_w,
                        bottom: *y + h + 2.0,
                    },
                    col,
                    false,
                    false,
                );
                *y += h + 6.0;
            }
        };

        let hover_id = self.hover_id;
        let dragging_slider = self.dragging_slider.map(|d| d.0);

        // Local mutable helper functions using hits/next_id
        macro_rules! check_row {
            ($label:expr, $checked:expr, $tid:expr) => {{
                let id = next_id;
                next_id += 1;
                let row_h = 28.0;
                let r = D2D_RECT_F {
                    left: content_x,
                    top: y,
                    right: content_x + content_w,
                    bottom: y + row_h,
                };
                let is_hov = hover_id == Some(id);
                if is_hov {
                    if let Some(hb) = solid_brush(&dc, d2d_color(Rgb::WHITE, 0.05)) {
                        unsafe {
                            dc.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT { rect: r, radiusX: 6.0, radiusY: 6.0 },
                                &hb,
                            );
                        }
                    }
                }
                let box_r = D2D_RECT_F {
                    left: content_x + 2.0,
                    top: y + 6.0,
                    right: content_x + 18.0,
                    bottom: y + 22.0,
                };
                unsafe {
                    if $checked {
                        if let Some(ab) = solid_brush(&dc, accent_col) {
                            dc.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT { rect: box_r, radiusX: 4.0, radiusY: 4.0 },
                                &ab,
                            );
                        }
                        draw_glyph(&dc, &mut sh, "\u{E73E}", box_r, 11.0, d2d_color(Rgb::WHITE, 1.0), false);
                    } else if let Some(rb) = solid_brush(&dc, d2d_color(Rgb::WHITE, 0.35)) {
                        dc.DrawRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: box_r, radiusX: 4.0, radiusY: 4.0 },
                            &rb,
                            1.2,
                            None,
                        );
                    }
                }
                if let Some(fmt) = sh.text_format(
                    "Segoe UI Variable Text",
                    13.0,
                    TextWeight::Normal,
                    TextAlign::Left,
                    true,
                    false,
                ) {
                    draw_text_fmt(
                        &dc,
                        &sh,
                        $label,
                        &fmt,
                        D2D_RECT_F {
                            left: content_x + 26.0,
                            top: y,
                            right: content_x + content_w - 4.0,
                            bottom: y + row_h,
                        },
                        text_primary,
                        false,
                        false,
                    );
                }
                self.hits.push(HitZone {
                    id,
                    rect: r,
                    action: HitAction::Toggle($tid),
                    is_sidebar: false,
                    is_footer: false,
                });
                y += row_h + 2.0;
            }};
        }

        macro_rules! slider_row {
            ($label:expr, $val:expr, $min:expr, $max:expr, $step:expr, $val_str:expr, $sid:expr) => {{
                let id = next_id;
                next_id += 1;
                let row_h = 30.0;
                if let Some(fmt) = sh.text_format(
                    "Segoe UI Variable Text",
                    13.0,
                    TextWeight::Normal,
                    TextAlign::Left,
                    true,
                    false,
                ) {
                    draw_text_fmt(
                        &dc,
                        &sh,
                        $label,
                        &fmt,
                        D2D_RECT_F {
                            left: content_x,
                            top: y,
                            right: content_x + 150.0,
                            bottom: y + row_h,
                        },
                        text_primary,
                        false,
                        false,
                    );
                }
                let track = D2D_RECT_F {
                    left: content_x + 158.0,
                    top: y + 4.0,
                    right: content_x + content_w - 70.0,
                    bottom: y + row_h - 4.0,
                };
                let t = (($val - $min) / ($max - $min)).clamp(0.0, 1.0) as f32;
                let track_mid_y = (track.top + track.bottom) * 0.5;
                let knob_x = track.left + (track.right - track.left) * t;
                unsafe {
                    if let Some(tb) = solid_brush(&dc, d2d_color(Rgb::WHITE, 0.16)) {
                        dc.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: track.left,
                                    top: track_mid_y - 2.0,
                                    right: track.right,
                                    bottom: track_mid_y + 2.0,
                                },
                                radiusX: 2.0,
                                radiusY: 2.0,
                            },
                            &tb,
                        );
                    }
                    if let Some(ab) = solid_brush(&dc, accent_col) {
                        dc.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: track.left,
                                    top: track_mid_y - 2.0,
                                    right: knob_x.max(track.left + 2.0),
                                    bottom: track_mid_y + 2.0,
                                },
                                radiusX: 2.0,
                                radiusY: 2.0,
                            },
                            &ab,
                        );
                    }
                    let kr = if hover_id == Some(id) || matches!(dragging_slider, Some(d) if std::mem::discriminant(&d) == std::mem::discriminant(&$sid)) {
                        7.5
                    } else {
                        6.0
                    };
                    if let Some(kb) = solid_brush(&dc, d2d_color(Rgb::WHITE, 0.96)) {
                        dc.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: Vector2 { X: knob_x, Y: track_mid_y },
                                radiusX: kr,
                                radiusY: kr,
                            },
                            &kb,
                        );
                    }
                }
                if let Some(fmt_r) = sh.text_format(
                    "Segoe UI Variable Text",
                    12.5,
                    TextWeight::Normal,
                    TextAlign::Right,
                    true,
                    false,
                ) {
                    draw_text_fmt(
                        &dc,
                        &sh,
                        &$val_str,
                        &fmt_r,
                        D2D_RECT_F {
                            left: content_x + content_w - 66.0,
                            top: y,
                            right: content_x + content_w,
                            bottom: y + row_h,
                        },
                        text_secondary,
                        true,
                        false,
                    );
                }
                self.hits.push(HitZone {
                    id,
                    rect: track,
                    action: HitAction::Slider {
                        id: $sid,
                        rect: track,
                        min: $min,
                        max: $max,
                        step: $step,
                    },
                    is_sidebar: false,
                    is_footer: false,
                });
                y += row_h + 2.0;
            }};
        }

        macro_rules! choice_row {
            ($label:expr, $options:expr) => {{
                let mut cx = if let Some(lbl) = $label {
                    if let Some(fmt) = sh.text_format(
                        "Segoe UI Variable Text",
                        13.0,
                        TextWeight::Normal,
                        TextAlign::Left,
                        true,
                        false,
                    ) {
                        draw_text_fmt(
                            &dc,
                            &sh,
                            lbl,
                            &fmt,
                            D2D_RECT_F {
                                left: content_x,
                                top: y,
                                right: content_x + 150.0,
                                bottom: y + 28.0,
                            },
                            text_primary,
                            false,
                            false,
                        );
                    }
                    content_x + 154.0
                } else {
                    content_x
                };
                let start_x = cx;
                let max_x = content_x + content_w;
                for (opt_label, is_sel, act) in $options {
                    let id = next_id;
                    next_id += 1;
                    let tw = if let Some(fmt) = sh.text_format(
                        "Segoe UI Variable Text",
                        12.5,
                        TextWeight::Normal,
                        TextAlign::Center,
                        true,
                        false,
                    ) {
                        sh.measure_text(opt_label, &fmt, 220.0, 26.0).0 + 20.0
                    } else {
                        72.0
                    };
                    if cx + tw > max_x && cx > start_x {
                        cx = start_x;
                        y += 30.0;
                    }
                    let btn = D2D_RECT_F {
                        left: cx,
                        top: y + 1.0,
                        right: cx + tw,
                        bottom: y + 27.0,
                    };
                    let bg = if is_sel {
                        accent_col
                    } else if hover_id == Some(id) {
                        d2d_color(Rgb::WHITE, 0.14)
                    } else {
                        d2d_color(Rgb::WHITE, 0.08)
                    };
                    unsafe {
                        if let Some(bb) = solid_brush(&dc, bg) {
                            dc.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT { rect: btn, radiusX: 7.0, radiusY: 7.0 },
                                &bb,
                            );
                        }
                    }
                    if let Some(fmt) = sh.text_format(
                        "Segoe UI Variable Text",
                        12.5,
                        if is_sel { TextWeight::SemiBold } else { TextWeight::Normal },
                        TextAlign::Center,
                        true,
                        false,
                    ) {
                        draw_text_fmt(
                            &dc,
                            &sh,
                            opt_label,
                            &fmt,
                            btn,
                            if is_sel { d2d_color(Rgb::WHITE, 1.0) } else { text_primary },
                            false,
                            false,
                        );
                    }
                    self.hits.push(HitZone {
                        id,
                        rect: btn,
                        action: act,
                        is_sidebar: false,
                        is_footer: false,
                    });
                    cx += tw + 6.0;
                }
                y += 32.0;
            }};
        }

        macro_rules! action_btn {
            ($rect:expr, $label:expr, $bg:expr, $fg:expr, $act:expr) => {{
                let id = next_id;
                next_id += 1;
                let col = if hover_id == Some(id) {
                    D2D1_COLOR_F {
                        r: ($bg.r + 0.06).min(1.0),
                        g: ($bg.g + 0.06).min(1.0),
                        b: ($bg.b + 0.06).min(1.0),
                        a: $bg.a,
                    }
                } else {
                    $bg
                };
                unsafe {
                    if let Some(bb) = solid_brush(&dc, col) {
                        dc.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: $rect, radiusX: 7.0, radiusY: 7.0 },
                            &bb,
                        );
                    }
                }
                if let Some(fmt) = sh.text_format(
                    "Segoe UI Variable Text",
                    12.5,
                    TextWeight::SemiBold,
                    TextAlign::Center,
                    true,
                    false,
                ) {
                    draw_text_fmt(&dc, &sh, $label, &fmt, $rect, $fg, false, false);
                }
                self.hits.push(HitZone {
                    id,
                    rect: $rect,
                    action: $act,
                    is_sidebar: false,
                    is_footer: false,
                });
            }};
        }

        // 1. APPEARANCE
        draw_section(&mut y, "APPEARANCE", "Appearance", &mut self.section_tops, self.scroll_y, &mut sh);
        choice_row!(
            Some("Mode"),
            [
                ("Dynamic Island", settings_snap.mode == IslandMode::DynamicIsland, HitAction::SetMode(IslandMode::DynamicIsland)),
                ("Notch", settings_snap.mode == IslandMode::Notch, HitAction::SetMode(IslandMode::Notch)),
            ]
        );
        choice_row!(
            Some("Material"),
            [
                ("Opaque", settings_snap.material == IslandMaterial::Opaque, HitAction::SetMaterial(IslandMaterial::Opaque)),
                ("Translucent", settings_snap.material == IslandMaterial::Translucent, HitAction::SetMaterial(IslandMaterial::Translucent)),
                ("Liquid Glass", settings_snap.material == IslandMaterial::LiquidGlass, HitAction::SetMaterial(IslandMaterial::LiquidGlass)),
            ]
        );
        match settings_snap.material {
            IslandMaterial::Opaque => {
                draw_note(&mut y, "Solid black background.", text_faint, &mut sh);
            }
            IslandMaterial::Translucent => {
                slider_row!(
                    "Opacity",
                    settings_snap.background_opacity,
                    0.25,
                    0.95,
                    0.05,
                    format!("{:.0}%", settings_snap.background_opacity * 100.0),
                    SliderId::BgOpacity
                );
            }
            IslandMaterial::LiquidGlass => {
                slider_row!(
                    "Blur",
                    settings_snap.glass_blur,
                    0.0,
                    1.0,
                    0.05,
                    format!("{:.0}%", settings_snap.glass_blur * 100.0),
                    SliderId::GlassBlur
                );
                choice_row!(
                    Some("Engine"),
                    [
                        ("Auto", settings_snap.glass_engine == GlassEngine::Auto, HitAction::SetGlassEngine(GlassEngine::Auto)),
                        ("GPU", settings_snap.glass_engine == GlassEngine::Gpu, HitAction::SetGlassEngine(GlassEngine::Gpu)),
                        ("Wallpaper Cache", settings_snap.glass_engine == GlassEngine::WallpaperCache, HitAction::SetGlassEngine(GlassEngine::WallpaperCache)),
                        ("Screen Capture", settings_snap.glass_engine == GlassEngine::ScreenCapture, HitAction::SetGlassEngine(GlassEngine::ScreenCapture)),
                    ]
                );
                draw_note(&mut y, &live_snap.glass_status, text_faint, &mut sh);
                slider_row!(
                    "Tint",
                    settings_snap.glass_tint,
                    0.0,
                    0.40,
                    0.02,
                    format!("{:.0}%", settings_snap.glass_tint * 100.0),
                    SliderId::GlassTint
                );
                slider_row!(
                    "Glass shine",
                    settings_snap.glass_shine,
                    0.0,
                    0.80,
                    0.05,
                    format!("{:.0}%", settings_snap.glass_shine * 100.0),
                    SliderId::GlassShine
                );
            }
        }
        choice_row!(
            Some("Surface style"),
            [
                ("Material Tonal", settings_snap.surface_style == SurfaceStyle::MaterialTonal, HitAction::SetSurfaceStyle(SurfaceStyle::MaterialTonal)),
                ("Classic Black", settings_snap.surface_style == SurfaceStyle::ClassicBlack, HitAction::SetSurfaceStyle(SurfaceStyle::ClassicBlack)),
                ("Frosted Edge", settings_snap.surface_style == SurfaceStyle::FrostedEdge, HitAction::SetSurfaceStyle(SurfaceStyle::FrostedEdge)),
            ]
        );
        check_row!("Text shadow", settings_snap.text_shadow, ToggleId::TextShadow);
        check_row!("Colorful vector icons", settings_snap.colorful_icons, ToggleId::ColorfulIcons);
        check_row!("Gradient accents", settings_snap.gradient_accent, ToggleId::GradientAccent);
        check_row!("Bottom time capsule when expanded", settings_snap.show_clock_in_expanded, ToggleId::ShowClockInExpanded);
        check_row!("Quick Quit button in island", settings_snap.show_quit_button, ToggleId::ShowQuitButton);
        slider_row!("Scale", settings_snap.island_scale, 0.70, 1.40, 0.05, format!("{:.2}x", settings_snap.island_scale), SliderId::Scale);
        slider_row!("Expanded width", settings_snap.expanded_width, 380.0, 500.0, 10.0, format!("{:.0} px", settings_snap.expanded_width), SliderId::ExpandedWidth);
        slider_row!("Corner roundness", settings_snap.corner_roundness, 0.25, 1.50, 0.05, format!("{:.2}x", settings_snap.corner_roundness), SliderId::Roundness);
        slider_row!("Outline width", settings_snap.outline_width, 0.0, 3.0, 0.25, format!("{:.2}px", settings_snap.outline_width), SliderId::OutlineWidth);
        slider_row!("Outline opacity", settings_snap.outline_opacity, 0.0, 0.80, 0.05, format!("{:.0}%", settings_snap.outline_opacity * 100.0), SliderId::OutlineOpacity);
        slider_row!("Shadow strength", settings_snap.shadow_strength, 0.0, 1.0, 0.05, format!("{:.0}%", settings_snap.shadow_strength * 100.0), SliderId::ShadowStrength);

        // 2. ADAPTIVE BACKGROUND
        draw_section(&mut y, "ADAPTIVE BACKGROUND", "Adaptive Background", &mut self.section_tops, self.scroll_y, &mut sh);
        check_row!("Adapt to desktop & fullscreen windows", settings_snap.adaptive_background, ToggleId::AdaptiveBackground);
        slider_row!("Desktop opacity", settings_snap.desktop_opacity, 0.0, 1.0, 0.05, format!("{:.0}%", settings_snap.desktop_opacity * 100.0), SliderId::DesktopOpacity);
        check_row!("Solid black when expanded", settings_snap.solid_when_expanded, ToggleId::SolidWhenExpanded);

        // 3. COLORS
        draw_section(&mut y, "COLORS", "Colors", &mut self.section_tops, self.scroll_y, &mut sh);
        choice_row!(
            Some("Accent source"),
            [
                ("Auto", settings_snap.accent_source == AccentSource::Auto, HitAction::SetAccent(AccentSource::Auto)),
                ("Wallpaper", settings_snap.accent_source == AccentSource::Wallpaper, HitAction::SetAccent(AccentSource::Wallpaper)),
                ("Media App", settings_snap.accent_source == AccentSource::MediaApp, HitAction::SetAccent(AccentSource::MediaApp)),
                ("Custom", settings_snap.accent_source == AccentSource::Custom, HitAction::SetAccent(AccentSource::Custom)),
                ("Monochrome", settings_snap.accent_source == AccentSource::Monochrome, HitAction::SetAccent(AccentSource::Monochrome)),
            ]
        );
        // Swatch row + custom hex input (wrap cleanly when swatches fill row)
        {
            let mut sx = content_x;
            for hex in SWATCHES {
                if sx + 28.0 > content_x + content_w {
                    sx = content_x;
                    y += 32.0;
                }
                let id = next_id;
                next_id += 1;
                let sr = D2D_RECT_F {
                    left: sx,
                    top: y + 2.0,
                    right: sx + 26.0,
                    bottom: y + 28.0,
                };
                let rgb = parse_hex_color(hex).unwrap_or(Rgb::WHITE);
                let is_sel = settings_snap.accent_source == AccentSource::Custom
                    && settings_snap.custom_accent.eq_ignore_ascii_case(hex);
                unsafe {
                    if is_sel || hover_id == Some(id) {
                        if let Some(hb) = solid_brush(&dc, d2d_color(Rgb::WHITE, if is_sel { 0.8 } else { 0.25 })) {
                            dc.DrawRoundedRectangle(
                                &D2D1_ROUNDED_RECT { rect: sr, radiusX: 13.0, radiusY: 13.0 },
                                &hb,
                                1.5,
                                None,
                            );
                        }
                    }
                    if let Some(sb) = solid_brush(&dc, d2d_color(rgb, 1.0)) {
                        dc.FillEllipse(
                            &D2D1_ELLIPSE {
                                point: Vector2 { X: sx + 13.0, Y: y + 15.0 },
                                radiusX: 9.0,
                                radiusY: 9.0,
                            },
                            &sb,
                        );
                    }
                }
                self.hits.push(HitZone {
                    id,
                    rect: sr,
                    action: HitAction::SetCustomHex(hex.to_string()),
                    is_sidebar: false,
                    is_footer: false,
                });
                sx += 31.0;
            }
            if sx + 108.0 > content_x + content_w {
                sx = content_x;
                y += 32.0;
            }
            let hex_box = D2D_RECT_F {
                left: sx + 6.0,
                top: y + 2.0,
                right: sx + 104.0,
                bottom: y + 28.0,
            };
            self.draw_input_box(&dc, &mut sh, hex_box, "#RRGGBB", ActiveField::CustomHex, &mut next_id, now);
            y += 34.0;
        }
        slider_row!("Background tint", settings_snap.background_tint, 0.0, 0.60, 0.02, format!("{:.0}%", settings_snap.background_tint * 100.0), SliderId::BgTint);

        // 4. TEXT & CLOCK
        draw_section(&mut y, "TEXT & CLOCK", "Text & Clock", &mut self.section_tops, self.scroll_y, &mut sh);
        choice_row!(
            Some("Font"),
            [
                ("Segoe UI Variable", settings_snap.font_family == "Segoe UI Variable Text", HitAction::SetFont("Segoe UI Variable Text".into())),
                ("Segoe UI", settings_snap.font_family == "Segoe UI", HitAction::SetFont("Segoe UI".into())),
                ("Bahnschrift", settings_snap.font_family == "Bahnschrift", HitAction::SetFont("Bahnschrift".into())),
                ("Cascadia Mono", settings_snap.font_family == "Cascadia Mono", HitAction::SetFont("Cascadia Mono".into())),
            ]
        );
        choice_row!(
            Some("Clock format"),
            [
                ("System", settings_snap.clock_format == ClockFormat::System, HitAction::SetClockFormat(ClockFormat::System)),
                ("12-hour", settings_snap.clock_format == ClockFormat::TwelveHour, HitAction::SetClockFormat(ClockFormat::TwelveHour)),
                ("24-hour", settings_snap.clock_format == ClockFormat::TwentyFourHour, HitAction::SetClockFormat(ClockFormat::TwentyFourHour)),
            ]
        );
        check_row!("Show seconds", settings_snap.show_seconds, ToggleId::ShowSeconds);
        check_row!("Show date when idle", settings_snap.show_date_when_idle, ToggleId::ShowDateWhenIdle);
        choice_row!(
            Some("Idle style"),
            [
                ("Clock", settings_snap.idle_style == IdleStyle::Clock, HitAction::SetIdleStyle(IdleStyle::Clock)),
                ("Minimal", settings_snap.idle_style == IdleStyle::Minimal, HitAction::SetIdleStyle(IdleStyle::Minimal)),
            ]
        );

        // 5. ANIMATION
        draw_section(&mut y, "ANIMATION", "Animation", &mut self.section_tops, self.scroll_y, &mut sh);
        check_row!("Expand on hover", settings_snap.expand_on_hover, ToggleId::ExpandOnHover);
        slider_row!("Hover delay", settings_snap.hover_delay_ms as f64, 0.0, 500.0, 20.0, format!("{} ms", settings_snap.hover_delay_ms), SliderId::HoverDelay);
        slider_row!("Collapse delay", settings_snap.collapse_delay_ms as f64, 0.0, 1000.0, 50.0, format!("{} ms", settings_snap.collapse_delay_ms), SliderId::CollapseDelay);
        check_row!("Auto-hide idle pill (hover top edge to reveal)", settings_snap.auto_hide_idle, ToggleId::AutoHideIdle);
        slider_row!("Auto-hide delay", settings_snap.auto_hide_delay_ms as f64, 300.0, 5000.0, 100.0, format!("{} ms", settings_snap.auto_hide_delay_ms), SliderId::AutoHideDelay);
        slider_row!("Animation speed", settings_snap.animation_speed, 0.50, 2.00, 0.05, format!("{:.2}x", settings_snap.animation_speed), SliderId::AnimSpeed);
        slider_row!("Bounciness", settings_snap.bounciness, 0.0, 0.95, 0.05, format!("{:.0}%", settings_snap.bounciness * 100.0), SliderId::Bounciness);
        choice_row!(
            Some("Presets"),
            [
                ("Apple Spring", (settings_snap.animation_speed - 1.0).abs() < 0.03 && (settings_snap.bounciness - 0.42).abs() < 0.03, HitAction::ApplyAnimPreset(1.0, 0.42)),
                ("Bouncy", (settings_snap.animation_speed - 1.05).abs() < 0.03 && (settings_snap.bounciness - 0.72).abs() < 0.03, HitAction::ApplyAnimPreset(1.05, 0.72)),
                ("Snappy", (settings_snap.animation_speed - 1.35).abs() < 0.03 && (settings_snap.bounciness - 0.20).abs() < 0.03, HitAction::ApplyAnimPreset(1.35, 0.20)),
                ("Silk", (settings_snap.animation_speed - 0.85).abs() < 0.03 && (settings_snap.bounciness - 0.30).abs() < 0.03, HitAction::ApplyAnimPreset(0.85, 0.30)),
            ]
        );

        // 6. NOTIFICATIONS
        draw_section(&mut y, "NOTIFICATIONS", "Notifications", &mut self.section_tops, self.scroll_y, &mut sh);
        check_row!("Mirror Windows notifications", settings_snap.notifications_enabled, ToggleId::NotificationsEnabled);
        check_row!("Hide message text on collapsed banner", settings_snap.notifications_hide_text, ToggleId::NotificationsHideText);
        slider_row!("Banner duration", settings_snap.notification_seconds, 2.0, 12.0, 0.5, format!("{:.1} s", settings_snap.notification_seconds), SliderId::NotifDuration);
        if !live_snap.notif_status.is_empty() {
            draw_note(&mut y, &live_snap.notif_status, text_faint, &mut sh);
        }
        action_btn!(
            D2D_RECT_F { left: content_x, top: y, right: content_x + 190.0, bottom: y + 26.0 },
            "Check notification access",
            d2d_color(Rgb::WHITE, 0.10),
            text_primary,
            HitAction::RequestNotifPerm
        );
        y += 32.0;

        // 7. PRIVACY
        draw_section(&mut y, "PRIVACY & NAVIGATION", "Privacy", &mut self.section_tops, self.scroll_y, &mut sh);
        check_row!("Show camera & microphone indicator", settings_snap.privacy_indicator, ToggleId::PrivacyIndicator);
        choice_row!(
            Some("Page navigation"),
            [
                ("Tabs", settings_snap.page_navigation == PageNavigation::Tabs, HitAction::SetPageNav(PageNavigation::Tabs)),
                ("Dots", settings_snap.page_navigation == PageNavigation::Dots, HitAction::SetPageNav(PageNavigation::Dots)),
            ]
        );

        // 8. FILE SHELF
        draw_section(&mut y, "FILE SHELF", "File Shelf", &mut self.section_tops, self.scroll_y, &mut sh);
        check_row!("Enable drag & drop file shelf", settings_snap.shelf_enabled, ToggleId::ShelfEnabled);
        check_row!("Keep files on shelf after dragging out", settings_snap.shelf_keep_after_drag, ToggleId::ShelfKeepAfterDrag);

        // 9. CALENDAR
        draw_section(&mut y, "CALENDAR", "Calendar", &mut self.section_tops, self.scroll_y, &mut sh);
        check_row!("Enable calendar", settings_snap.calendar_enabled, ToggleId::CalendarEnabled);
        check_row!("Include Windows Calendar", settings_snap.windows_calendar, ToggleId::WindowsCalendar);
        let rem_str = if settings_snap.calendar_reminder_minutes <= 0 {
            "Off".into()
        } else {
            format!("{} min", settings_snap.calendar_reminder_minutes)
        };
        slider_row!("Reminder lead time", settings_snap.calendar_reminder_minutes as f64, 0.0, 30.0, 1.0, rem_str, SliderId::CalReminder);
        for (idx, url) in settings_snap.calendar_ics_urls.iter().enumerate() {
            let row = D2D_RECT_F { left: content_x, top: y, right: content_x + content_w - 72.0, bottom: y + 24.0 };
            if let Some(fmt) = sh.text_format("Segoe UI Variable Text", 12.0, TextWeight::Normal, TextAlign::Left, true, false) {
                draw_text_fmt(&dc, &sh, url, &fmt, row, text_secondary, false, false);
            }
            action_btn!(
                D2D_RECT_F { left: content_x + content_w - 66.0, top: y, right: content_x + content_w, bottom: y + 24.0 },
                "Remove",
                d2d_color(Rgb::WHITE, 0.10),
                danger_col,
                HitAction::RemoveIcsUrl(idx)
            );
            y += 28.0;
        }
        {
            let inp_r = D2D_RECT_F { left: content_x, top: y, right: content_x + content_w - 68.0, bottom: y + 26.0 };
            self.draw_input_box(&dc, &mut sh, inp_r, "https://... (.ics / webcal:// feed)", ActiveField::IcsUrl, &mut next_id, now);
            action_btn!(
                D2D_RECT_F { left: content_x + content_w - 62.0, top: y, right: content_x + content_w, bottom: y + 26.0 },
                "Add",
                accent_col,
                d2d_color(Rgb::WHITE, 1.0),
                HitAction::AddIcsUrl
            );
            y += 32.0;
        }

        // 10. WEATHER
        draw_section(&mut y, "WEATHER", "Weather", &mut self.section_tops, self.scroll_y, &mut sh);
        check_row!("Enable weather", settings_snap.weather_enabled, ToggleId::WeatherEnabled);
        check_row!("Use Windows device location", settings_snap.weather_use_device_location, ToggleId::WeatherDeviceLoc);
        check_row!("Show temperature in idle pill", settings_snap.weather_in_idle_pill, ToggleId::WeatherIdlePill);
        choice_row!(
            Some("Temperature unit"),
            [
                ("Auto", settings_snap.temperature_unit == TemperatureUnit::Auto, HitAction::SetTempUnit(TemperatureUnit::Auto)),
                ("°C", settings_snap.temperature_unit == TemperatureUnit::Celsius, HitAction::SetTempUnit(TemperatureUnit::Celsius)),
                ("°F", settings_snap.temperature_unit == TemperatureUnit::Fahrenheit, HitAction::SetTempUnit(TemperatureUnit::Fahrenheit)),
            ]
        );
        if let Some(ref place) = settings_snap.weather_place {
            if !settings_snap.weather_use_device_location {
                draw_note(&mut y, &format!("Pinned city: {place}"), text_secondary, &mut sh);
            }
        }
        {
            let inp_r = D2D_RECT_F { left: content_x, top: y, right: content_x + content_w - 76.0, bottom: y + 26.0 };
            self.draw_input_box(&dc, &mut sh, inp_r, "Search city...", ActiveField::CitySearch, &mut next_id, now);
            action_btn!(
                D2D_RECT_F { left: content_x + content_w - 70.0, top: y, right: content_x + content_w, bottom: y + 26.0 },
                if self.city_searching { "..." } else { "Search" },
                d2d_color(Rgb::WHITE, 0.12),
                text_primary,
                HitAction::SearchCities
            );
            y += 30.0;
        }
        for (i, place) in self.city_results.clone().iter().enumerate() {
            let label = if place.detail.is_empty() {
                place.name.clone()
            } else {
                format!("{}  ({})", place.name, place.detail)
            };
            action_btn!(
                D2D_RECT_F { left: content_x, top: y, right: content_x + content_w, bottom: y + 24.0 },
                &label,
                d2d_color(Rgb::WHITE, 0.06),
                text_primary,
                HitAction::PickCity(i)
            );
            y += 27.0;
        }

        // 11. MEDIA
        draw_section(&mut y, "MEDIA & WALLPAPER ENGINE", "Media", &mut self.section_tops, self.scroll_y, &mut sh);
        check_row!("Show artwork background tint banner", settings_snap.show_art_banner, ToggleId::ShowArtBanner);
        check_row!("Animated Apple Music motion artwork", settings_snap.motion_artwork, ToggleId::MotionArtwork);
        check_row!("Click album art to open media app", settings_snap.click_opens_media_app, ToggleId::ClickOpensMedia);
        check_row!("Real-time audio waveform equalizer", settings_snap.real_waveform, ToggleId::RealWaveform);
        check_row!("Wallpaper Engine controls", settings_snap.wallpaper_engine_controls, ToggleId::WallpaperControls);
        check_row!("Mute Wallpaper Engine while media plays", settings_snap.mute_wallpaper_during_media, ToggleId::MuteWallpaper);

        // 12. ACTIVITIES
        draw_section(&mut y, "ACTIVITIES & ALARMS", "Activities", &mut self.section_tops, self.scroll_y, &mut sh);
        check_row!("Show second activity bubble", settings_snap.show_second_activity, ToggleId::ShowSecondActivity);
        check_row!("Show status alerts (mic mute, battery saver, offline, VPN)", settings_snap.status_alerts, ToggleId::StatusAlerts);
        check_row!("Show To-Do page", settings_snap.todo_enabled, ToggleId::TodoEnabled);
        check_row!("Show Notes page", settings_snap.notes_enabled, ToggleId::NotesEnabled);
        for (i, alarm) in settings_snap.alarms.iter().enumerate() {
            let on_col = if alarm.enabled { ok_col } else { d2d_color(Rgb::WHITE, 0.14) };
            action_btn!(
                D2D_RECT_F { left: content_x, top: y, right: content_x + 42.0, bottom: y + 26.0 },
                if alarm.enabled { "On" } else { "Off" },
                on_col,
                d2d_color(Rgb::WHITE, 1.0),
                HitAction::ToggleAlarmEnabled(i)
            );
            let t_rect = D2D_RECT_F { left: content_x + 48.0, top: y, right: content_x + 114.0, bottom: y + 26.0 };
            self.draw_input_box(&dc, &mut sh, t_rect, "07:00", ActiveField::AlarmTime(i), &mut next_id, now);
            let l_rect = D2D_RECT_F { left: content_x + 120.0, top: y, right: content_x + content_w - 108.0, bottom: y + 26.0 };
            self.draw_input_box(&dc, &mut sh, l_rect, "Label", ActiveField::AlarmLabel(i), &mut next_id, now);
            action_btn!(
                D2D_RECT_F { left: content_x + content_w - 102.0, top: y, right: content_x + content_w - 48.0, bottom: y + 26.0 },
                if alarm.daily { "Daily" } else { "Once" },
                if alarm.daily { accent_col } else { d2d_color(Rgb::WHITE, 0.10) },
                d2d_color(Rgb::WHITE, 1.0),
                HitAction::ToggleAlarmDaily(i)
            );
            action_btn!(
                D2D_RECT_F { left: content_x + content_w - 42.0, top: y, right: content_x + content_w, bottom: y + 26.0 },
                "Del",
                d2d_color(Rgb::WHITE, 0.10),
                danger_col,
                HitAction::RemoveAlarm(i)
            );
            y += 30.0;
        }
        action_btn!(
            D2D_RECT_F { left: content_x, top: y, right: content_x + 110.0, bottom: y + 26.0 },
            "+ Add alarm",
            d2d_color(Rgb::WHITE, 0.10),
            text_primary,
            HitAction::AddAlarm
        );
        y += 32.0;

        // 13. QUICK APPS
        draw_section(&mut y, "QUICK APPS", "Quick Apps", &mut self.section_tops, self.scroll_y, &mut sh);
        slider_row!("Icon size", settings_snap.quick_app_icon_size, 18.0, 40.0, 2.0, format!("{:.0} px", settings_snap.quick_app_icon_size), SliderId::QuickAppSize);
        let n_apps = settings_snap.quick_apps.len();
        for (i, app_id) in settings_snap.quick_apps.iter().enumerate() {
            let name = quick_apps::get_name(app_id).unwrap_or_else(|| app_id.clone());
            if let Some(frame) = quick_apps::get_icon(app_id, 20) {
                if let Some(bmp) = self.surface.bitmap_for_frame(&frame) {
                    unsafe {
                        let dest = D2D_RECT_F { left: content_x + 2.0, top: y + 3.0, right: content_x + 22.0, bottom: y + 23.0 };
                        windows::Win32::Graphics::Direct2D::ID2D1RenderTarget::DrawBitmap(
                            &dc,
                            &bmp,
                            Some(&dest),
                            1.0,
                            windows::Win32::Graphics::Direct2D::D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                            None,
                        );
                    }
                }
            }
            if let Some(fmt) = sh.text_format("Segoe UI Variable Text", 12.5, TextWeight::Normal, TextAlign::Left, true, false) {
                draw_text_fmt(
                    &dc,
                    &sh,
                    &name,
                    &fmt,
                    D2D_RECT_F { left: content_x + 28.0, top: y, right: content_x + content_w - 110.0, bottom: y + 26.0 },
                    text_primary,
                    false,
                    false,
                );
            }
            if i > 0 {
                action_btn!(
                    D2D_RECT_F { left: content_x + content_w - 102.0, top: y + 1.0, right: content_x + content_w - 72.0, bottom: y + 25.0 },
                    "Up",
                    d2d_color(Rgb::WHITE, 0.08),
                    text_primary,
                    HitAction::MoveQuickApp(i, -1)
                );
            }
            if i + 1 < n_apps {
                action_btn!(
                    D2D_RECT_F { left: content_x + content_w - 68.0, top: y + 1.0, right: content_x + content_w - 38.0, bottom: y + 25.0 },
                    "Dn",
                    d2d_color(Rgb::WHITE, 0.08),
                    text_primary,
                    HitAction::MoveQuickApp(i, 1)
                );
            }
            action_btn!(
                D2D_RECT_F { left: content_x + content_w - 34.0, top: y + 1.0, right: content_x + content_w, bottom: y + 25.0 },
                "×",
                d2d_color(Rgb::WHITE, 0.08),
                danger_col,
                HitAction::RemoveQuickApp(i)
            );
            y += 28.0;
        }
        // App search box & matching results (up to 6 visible rows)
        if settings_snap.quick_apps.len() < AppSettings::MAX_QUICK_APPS {
            let search_r = D2D_RECT_F { left: content_x, top: y + 2.0, right: content_x + content_w, bottom: y + 28.0 };
            self.draw_input_box(&dc, &mut sh, search_r, "Add app (type to filter installed apps)...", ActiveField::AppSearch, &mut next_id, now);
            y += 32.0;
            if let Some(ref apps) = self.installed_apps {
                let q = self.app_search_input.text.trim().to_ascii_lowercase();
                let mut shown = 0usize;
                for app in apps {
                    if settings_snap.quick_apps.contains(&app.id) {
                        continue;
                    }
                    if !q.is_empty() && !app.name.to_ascii_lowercase().contains(&q) {
                        continue;
                    }
                    action_btn!(
                        D2D_RECT_F { left: content_x, top: y, right: content_x + content_w, bottom: y + 24.0 },
                        &format!("+ {}", app.name),
                        d2d_color(Rgb::WHITE, 0.05),
                        text_secondary,
                        HitAction::AddQuickApp(app.id.clone())
                    );
                    y += 26.0;
                    shown += 1;
                    if shown >= 6 {
                        break;
                    }
                }
            } else {
                draw_note(&mut y, "Loading installed apps...", text_faint, &mut sh);
            }
        }

        // 14. ALERTS
        draw_section(&mut y, "ALERTS", "Alerts", &mut self.section_tops, self.scroll_y, &mut sh);
        slider_row!("OSD duration", settings_snap.osd_seconds, 0.5, 5.0, 0.25, format!("{:.2} s", settings_snap.osd_seconds), SliderId::OsdDuration);
        slider_row!("System alert duration", settings_snap.alert_seconds, 1.0, 8.0, 0.5, format!("{:.1} s", settings_snap.alert_seconds), SliderId::AlertDuration);
        check_row!("Device connect / disconnect alerts", settings_snap.device_alerts, ToggleId::DeviceAlerts);
        check_row!("Caps / Num / Scroll Lock alerts", settings_snap.lock_key_alerts, ToggleId::LockKeyAlerts);
        check_row!("Focus Assist / Do Not Disturb alerts", settings_snap.focus_alerts, ToggleId::FocusAlerts);
        check_row!("Copy alerts", settings_snap.copy_alerts, ToggleId::CopyAlerts);
        check_row!("Paste alerts", settings_snap.paste_alerts, ToggleId::PasteAlerts);
        check_row!("Clipboard preview in Copy alerts", settings_snap.clipboard_preview, ToggleId::ClipboardPreview);

        // 15. HOTKEYS
        draw_section(&mut y, "HOTKEYS", "Hotkeys", &mut self.section_tops, self.scroll_y, &mut sh);
        check_row!("Hide Windows volume flyout", settings_snap.hide_volume_flyout, ToggleId::HideVolumeFlyout);
        {
            if let Some(fmt) = sh.text_format("Segoe UI Variable Text", 13.0, TextWeight::Normal, TextAlign::Left, true, false) {
                draw_text_fmt(
                    &dc,
                    &sh,
                    "Toggle Island",
                    &fmt,
                    D2D_RECT_F { left: content_x, top: y, right: content_x + 150.0, bottom: y + 28.0 },
                    text_primary,
                    false,
                    false,
                );
            }
            let hk_lbl = if self.recording_hotkey {
                "Press shortcut (Esc cancels)...".to_string()
            } else if settings_snap.toggle_hotkey.is_empty() {
                "None (click to set)".to_string()
            } else {
                settings_snap.toggle_hotkey.clone()
            };
            action_btn!(
                D2D_RECT_F { left: content_x + 154.0, top: y + 1.0, right: content_x + content_w - 64.0, bottom: y + 27.0 },
                &hk_lbl,
                if self.recording_hotkey { accent_col } else { d2d_color(Rgb::WHITE, 0.09) },
                d2d_color(Rgb::WHITE, 1.0),
                HitAction::ToggleHotkeyRecord
            );
            action_btn!(
                D2D_RECT_F { left: content_x + content_w - 58.0, top: y + 1.0, right: content_x + content_w, bottom: y + 27.0 },
                "Clear",
                d2d_color(Rgb::WHITE, 0.09),
                text_secondary,
                HitAction::ClearHotkey
            );
            y += 32.0;
            if let Some(ref prob) = settings_snap.hotkey_problem {
                draw_note(&mut y, prob, warn_col, &mut sh);
            }
        }

        // 16. POSITION
        draw_section(&mut y, "POSITION", "Position", &mut self.section_tops, self.scroll_y, &mut sh);
        slider_row!("Top offset", settings_snap.top_offset, -20.0, 120.0, 1.0, format!("{:.0} px", settings_snap.top_offset), SliderId::TopOffset);

        // 17. SYSTEM
        draw_section(&mut y, "SYSTEM", "System", &mut self.section_tops, self.scroll_y, &mut sh);
        {
            let id = next_id;
            next_id += 1;
            let row_h = 28.0;
            let r = D2D_RECT_F { left: content_x, top: y, right: content_x + content_w, bottom: y + row_h };
            let box_r = D2D_RECT_F { left: content_x + 2.0, top: y + 6.0, right: content_x + 18.0, bottom: y + 22.0 };
            unsafe {
                if self.startup_enabled {
                    if let Some(ab) = solid_brush(&dc, accent_col) {
                        dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: box_r, radiusX: 4.0, radiusY: 4.0 }, &ab);
                    }
                    draw_glyph(&dc, &mut sh, "\u{E73E}", box_r, 11.0, d2d_color(Rgb::WHITE, 1.0), false);
                } else if let Some(rb) = solid_brush(&dc, d2d_color(Rgb::WHITE, 0.35)) {
                    dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: box_r, radiusX: 4.0, radiusY: 4.0 }, &rb, 1.2, None);
                }
            }
            if let Some(fmt) = sh.text_format("Segoe UI Variable Text", 13.0, TextWeight::Normal, TextAlign::Left, true, false) {
                draw_text_fmt(&dc, &sh, "Start Disland Rust with Windows", &fmt, D2D_RECT_F { left: content_x + 26.0, top: y, right: content_x + content_w, bottom: y + row_h }, text_primary, false, false);
            }
            self.hits.push(HitZone { id, rect: r, action: HitAction::ToggleStartup, is_sidebar: false, is_footer: false });
            y += row_h + 2.0;
        }

        // 18. UPDATES
        draw_section(&mut y, "UPDATES", "Updates", &mut self.section_tops, self.scroll_y, &mut sh);
        check_row!("Check for updates automatically", settings_snap.check_for_updates, ToggleId::CheckUpdates);
        check_row!("Automatically download updates", settings_snap.auto_install_updates, ToggleId::AutoInstallUpdates);
        {
            let status_txt = match live_snap.update_state {
                UpdateState::Idle => format!("Current version: v{}", updater::UpdateService::current_version_str()),
                UpdateState::Checking => "Checking GitHub releases...".into(),
                UpdateState::UpToDate => format!("Up to date (v{})", updater::UpdateService::current_version_str()),
                UpdateState::Available => format!("Update available: v{}", live_snap.update_version.as_deref().unwrap_or("?")),
                UpdateState::Downloading => "Downloading update...".into(),
                UpdateState::ReadyToInstall => format!("Ready to install: v{}", live_snap.update_version.as_deref().unwrap_or("?")),
                UpdateState::Installing => "Starting installer...".into(),
                UpdateState::Failed => live_snap.update_error.clone().unwrap_or_else(|| "Update check failed".into()),
            };
            draw_note(&mut y, &status_txt, text_secondary, &mut sh);
            let mut bx = content_x;
            action_btn!(
                D2D_RECT_F { left: bx, top: y, right: bx + 110.0, bottom: y + 26.0 },
                "Check now",
                d2d_color(Rgb::WHITE, 0.10),
                text_primary,
                HitAction::CheckUpdates
            );
            bx += 118.0;
            if live_snap.update_state == UpdateState::ReadyToInstall {
                action_btn!(
                    D2D_RECT_F { left: bx, top: y, right: bx + 120.0, bottom: y + 26.0 },
                    "Install update",
                    ok_col,
                    d2d_color(Rgb::WHITE, 1.0),
                    HitAction::InstallUpdate
                );
                bx += 128.0;
            }
            action_btn!(
                D2D_RECT_F { left: bx, top: y, right: bx + 110.0, bottom: y + 26.0 },
                "Releases",
                d2d_color(Rgb::WHITE, 0.08),
                text_secondary,
                HitAction::OpenUpdatesPage
            );
            y += 32.0;
        }

        // 19. ABOUT (Mandatory D-Island License 1.0 attribution!)
        draw_section(&mut y, "ABOUT", "About", &mut self.section_tops, self.scroll_y, &mut sh);
        draw_note(
            &mut y,
            &format!("Disland Rust v{}", updater::UpdateService::current_version_str()),
            text_primary,
            &mut sh,
        );
        draw_note(
            &mut y,
            "Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island",
            text_secondary,
            &mut sh,
        );
        draw_note(
            &mut y,
            "Native Rust + Direct2D + DirectComposition rewrite. Licensed under the D-Island License 1.0.",
            text_faint,
            &mut sh,
        );
        {
            action_btn!(
                D2D_RECT_F { left: content_x, top: y, right: content_x + 116.0, bottom: y + 26.0 },
                "Open GitHub",
                d2d_color(Rgb::WHITE, 0.09),
                text_primary,
                HitAction::OpenGithub
            );
            action_btn!(
                D2D_RECT_F { left: content_x + 124.0, top: y, right: content_x + 250.0, bottom: y + 26.0 },
                "Settings Folder",
                d2d_color(Rgb::WHITE, 0.09),
                text_primary,
                HitAction::OpenDataFolder
            );
            action_btn!(
                D2D_RECT_F { left: content_x + 258.0, top: y, right: content_x + 360.0, bottom: y + 26.0 },
                "What's New",
                d2d_color(Rgb::WHITE, 0.09),
                text_primary,
                HitAction::OpenWhatsNew
            );
            y += 42.0;
        }

        let total_content_h = y + self.scroll_y;
        self.max_scroll = (total_content_h - content_h).max(0.0);
        if self.scroll_y > self.max_scroll {
            self.scroll_y = self.max_scroll;
        }

        // Main scrollbar indicator
        if self.max_scroll > 0.0 {
            let track_h = content_h - 16.0;
            let ratio = (content_h / total_content_h).clamp(0.08, 1.0);
            let thumb_h = (track_h * ratio).max(28.0);
            let prog = (self.scroll_y / self.max_scroll).clamp(0.0, 1.0);
            let thumb_y = 8.0 + (track_h - thumb_h) * prog;
            unsafe {
                if let Some(sb) = solid_brush(&dc, d2d_color(Rgb::WHITE, 0.22)) {
                    dc.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: self.client_w - 8.0,
                                top: thumb_y,
                                right: self.client_w - 3.0,
                                bottom: thumb_y + thumb_h,
                            },
                            radiusX: 2.5,
                            radiusY: 2.5,
                        },
                        &sb,
                    );
                }
            }
        }

        unsafe {
            dc.PopAxisAlignedClip();
        }

        // Left Sidebar Navigation (19 sections)
        unsafe {
            dc.PushAxisAlignedClip(
                &D2D_RECT_F { left: 0.0, top: 0.0, right: SIDEBAR_W - 1.0, bottom: content_h },
                windows::Win32::Graphics::Direct2D::D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
            );
        }
        let mut active_idx = 0usize;
        if self.scroll_y >= self.max_scroll - 1.0 && !self.section_tops.is_empty() {
            active_idx = self.section_tops.len() - 1;
        } else {
            for (i, &(_, top)) in self.section_tops.iter().enumerate() {
                if top - self.scroll_y > 60.0 {
                    break;
                }
                active_idx = i;
            }
        }
        let nav_total_h = self.section_tops.len() as f32 * 30.0 + 24.0;
        self.nav_max_scroll = (nav_total_h - content_h).max(0.0);
        if self.nav_scroll_y > self.nav_max_scroll {
            self.nav_scroll_y = self.nav_max_scroll;
        }
        let mut ny = 12.0 - self.nav_scroll_y;
        for (i, (label, target_y)) in self.section_tops.clone().into_iter().enumerate() {
            let id = next_id;
            next_id += 1;
            let nr = D2D_RECT_F {
                left: 8.0,
                top: ny,
                right: SIDEBAR_W - 9.0,
                bottom: ny + 28.0,
            };
            let bg = if i == active_idx {
                Some(selected_col)
            } else if hover_id == Some(id) {
                Some(hover_col)
            } else {
                None
            };
            if let Some(c) = bg {
                unsafe {
                    if let Some(bb) = solid_brush(&dc, c) {
                        dc.FillRoundedRectangle(
                            &D2D1_ROUNDED_RECT { rect: nr, radiusX: 6.0, radiusY: 6.0 },
                            &bb,
                        );
                    }
                }
            }
            if let Some(fmt) = sh.text_format(
                "Segoe UI Variable Text",
                12.5,
                if i == active_idx { TextWeight::SemiBold } else { TextWeight::Normal },
                TextAlign::Left,
                true,
                false,
            ) {
                draw_text_fmt(
                    &dc,
                    &sh,
                    &label,
                    &fmt,
                    D2D_RECT_F {
                        left: nr.left + 10.0,
                        top: nr.top,
                        right: nr.right - 6.0,
                        bottom: nr.bottom,
                    },
                    if i == active_idx { text_primary } else { text_secondary },
                    false,
                    false,
                );
            }
            self.hits.push(HitZone {
                id,
                rect: nr,
                action: HitAction::NavScroll(target_y),
                is_sidebar: true,
                is_footer: false,
            });
            ny += 30.0;
        }
        unsafe {
            dc.PopAxisAlignedClip();
        }

        // Fixed Bottom Bar
        let fy = self.client_h - BOTTOM_H;
        if let Some(fmt) = sh.text_format(
            "Segoe UI Variable Text",
            11.5,
            TextWeight::Normal,
            TextAlign::Left,
            true,
            false,
        ) {
            draw_text_fmt(
                &dc,
                &sh,
                "Based on D-Island by h7 (ibuildrigs) · H7gamer/d-island",
                &fmt,
                D2D_RECT_F {
                    left: 16.0,
                    top: fy + 10.0,
                    right: self.client_w - 344.0,
                    bottom: self.client_h - 10.0,
                },
                text_faint,
                false,
                false,
            );
        }
        let quit_r = D2D_RECT_F {
            left: self.client_w - 332.0,
            top: fy + 11.0,
            right: self.client_w - 236.0,
            bottom: fy + 41.0,
        };
        let reset_r = D2D_RECT_F {
            left: self.client_w - 226.0,
            top: fy + 11.0,
            right: self.client_w - 92.0,
            bottom: fy + 41.0,
        };
        let close_r = D2D_RECT_F {
            left: self.client_w - 84.0,
            top: fy + 11.0,
            right: self.client_w - 16.0,
            bottom: fy + 41.0,
        };
        for (btn_r, lbl, bg, act) in [
            (quit_r, "Quit App", d2d_color(Rgb::new(239, 68, 68), 0.78), HitAction::QuitApp),
            (reset_r, "Reset to defaults", d2d_color(Rgb::WHITE, 0.08), HitAction::ResetDefaults),
            (close_r, "Close", accent_col, HitAction::CloseWindow),
        ] {
            let id = next_id;
            next_id += 1;
            let col = if hover_id == Some(id) {
                D2D1_COLOR_F {
                    r: (bg.r + 0.08).min(1.0),
                    g: (bg.g + 0.08).min(1.0),
                    b: (bg.b + 0.08).min(1.0),
                    a: bg.a,
                }
            } else {
                bg
            };
            unsafe {
                if let Some(bb) = solid_brush(&dc, col) {
                    dc.FillRoundedRectangle(
                        &D2D1_ROUNDED_RECT { rect: btn_r, radiusX: 7.0, radiusY: 7.0 },
                        &bb,
                    );
                }
            }
            if let Some(fmt) = sh.text_format(
                "Segoe UI Variable Text",
                12.5,
                TextWeight::SemiBold,
                TextAlign::Center,
                true,
                false,
            ) {
                draw_text_fmt(&dc, &sh, lbl, &fmt, btn_r, d2d_color(Rgb::WHITE, 1.0), false, false);
            }
            self.hits.push(HitZone {
                id,
                rect: btn_r,
                action: act,
                is_sidebar: false,
                is_footer: true,
            });
        }

        drop(sh);
        self.surface.end_draw(&self.shared.borrow());
    }

    fn draw_input_box(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &mut D2dShared,
        rect: D2D_RECT_F,
        placeholder: &str,
        field: ActiveField,
        next_id: &mut usize,
        now: Instant,
    ) {
        let id = *next_id;
        *next_id += 1;
        let active = self.active_field == field;
        unsafe {
            if let Some(bg) = solid_brush(dc, d2d_color(Rgb::new(0x10, 0x10, 0x12), 1.0)) {
                dc.FillRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect, radiusX: 6.0, radiusY: 6.0 },
                    &bg,
                );
            }
            let rim_col = if active {
                d2d_color(Rgb::new(0x0A, 0x84, 0xFF), 0.9)
            } else {
                d2d_color(Rgb::WHITE, 0.16)
            };
            if let Some(rb) = solid_brush(dc, rim_col) {
                dc.DrawRoundedRectangle(
                    &D2D1_ROUNDED_RECT { rect, radiusX: 6.0, radiusY: 6.0 },
                    &rb,
                    if active { 1.3 } else { 1.0 },
                    None,
                );
            }
        }
        let inner = D2D_RECT_F {
            left: rect.left + 8.0,
            top: rect.top + 3.0,
            right: rect.right - 8.0,
            bottom: rect.bottom - 3.0,
        };
        match field {
            ActiveField::CustomHex => self.hex_input.draw(dc, sh, "Segoe UI Variable Text", 12.5, inner, placeholder, now),
            ActiveField::IcsUrl => self.ics_input.draw(dc, sh, "Segoe UI Variable Text", 12.5, inner, placeholder, now),
            ActiveField::CitySearch => self.city_input.draw(dc, sh, "Segoe UI Variable Text", 12.5, inner, placeholder, now),
            ActiveField::AppSearch => self.app_search_input.draw(dc, sh, "Segoe UI Variable Text", 12.5, inner, placeholder, now),
            ActiveField::AlarmTime(i) => {
                if let Some(inp) = self.alarm_time_inputs.get_mut(i) {
                    inp.draw(dc, sh, "Cascadia Mono", 12.5, inner, placeholder, now);
                }
            }
            ActiveField::AlarmLabel(i) => {
                if let Some(inp) = self.alarm_label_inputs.get_mut(i) {
                    inp.draw(dc, sh, "Segoe UI Variable Text", 12.5, inner, placeholder, now);
                }
            }
            ActiveField::None => {}
        }
        self.hits.push(HitZone {
            id,
            rect,
            action: HitAction::FocusField(field),
            is_sidebar: false,
            is_footer: false,
        });
    }

    fn apply_slider(&mut self, sid: SliderId, rect: D2D_RECT_F, min: f64, max: f64, step: f64, x: f32) {
        let w = (rect.right - rect.left).max(1.0);
        let t = ((x - rect.left) / w).clamp(0.0, 1.0) as f64;
        let raw = min + t * (max - min);
        let snapped = ((raw / step).round() * step).clamp(min, max);
        {
            let mut s = self.settings.borrow_mut();
            match sid {
                SliderId::BgOpacity => s.background_opacity = snapped,
                SliderId::GlassBlur => s.glass_blur = snapped,
                SliderId::GlassTint => s.glass_tint = snapped,
                SliderId::GlassShine => s.glass_shine = snapped,
                SliderId::Scale => s.island_scale = snapped,
                SliderId::ExpandedWidth => s.expanded_width = snapped,
                SliderId::Roundness => s.corner_roundness = snapped,
                SliderId::OutlineWidth => s.outline_width = snapped,
                SliderId::OutlineOpacity => s.outline_opacity = snapped,
                SliderId::ShadowStrength => s.shadow_strength = snapped,
                SliderId::DesktopOpacity => s.desktop_opacity = snapped,
                SliderId::BgTint => s.background_tint = snapped,
                SliderId::HoverDelay => s.hover_delay_ms = snapped.round() as i32,
                SliderId::CollapseDelay => s.collapse_delay_ms = snapped.round() as i32,
                SliderId::AutoHideDelay => s.auto_hide_delay_ms = snapped.round() as i32,
                SliderId::AnimSpeed => s.animation_speed = snapped,
                SliderId::Bounciness => s.bounciness = snapped,
                SliderId::NotifDuration => s.notification_seconds = snapped,
                SliderId::CalReminder => s.calendar_reminder_minutes = snapped.round() as i32,
                SliderId::QuickAppSize => s.quick_app_icon_size = snapped,
                SliderId::OsdDuration => s.osd_seconds = snapped,
                SliderId::AlertDuration => s.alert_seconds = snapped,
                SliderId::TopOffset => s.top_offset = snapped,
            }
        }
        self.notify_change();
        self.invalidate();
    }

    fn handle_click(&mut self, x: f32, y: f32) {
        let hit = self.hits.iter().rev().find(|h| {
            let in_box = x >= h.rect.left && x <= h.rect.right && y >= h.rect.top && y <= h.rect.bottom;
            if !in_box {
                return false;
            }
            if h.is_footer {
                true
            } else if h.is_sidebar {
                y < self.client_h - BOTTOM_H && x < SIDEBAR_W
            } else {
                y < self.client_h - BOTTOM_H && x >= SIDEBAR_W
            }
        });
        let Some(action) = hit.map(|h| h.action.clone()) else {
            self.set_focus_field(ActiveField::None);
            self.invalidate();
            return;
        };

        if !matches!(action, HitAction::FocusField(_)) {
            self.set_focus_field(ActiveField::None);
        }
        if !matches!(action, HitAction::ToggleHotkeyRecord) {
            self.recording_hotkey = false;
        }

        match action {
            HitAction::NavScroll(target_y) => {
                self.scroll_y = target_y.clamp(0.0, self.max_scroll);
                self.invalidate();
            }
            HitAction::ResetDefaults => {
                self.settings.borrow_mut().reset_to_defaults();
                self.hex_input.set_text(self.settings.borrow().custom_accent.clone());
                self.sync_alarm_inputs_len();
                self.settings.borrow().save();
                self.notify_change();
                self.invalidate();
            }
            HitAction::CloseWindow => {
                self.settings.borrow().save();
                unsafe {
                    let _ = DestroyWindow(self.hwnd);
                }
            }
            HitAction::Toggle(tid) => {
                {
                    let mut s = self.settings.borrow_mut();
                    match tid {
                        ToggleId::TextShadow => s.text_shadow = !s.text_shadow,
                        ToggleId::ColorfulIcons => s.colorful_icons = !s.colorful_icons,
                        ToggleId::GradientAccent => s.gradient_accent = !s.gradient_accent,
                        ToggleId::ShowClockInExpanded => s.show_clock_in_expanded = !s.show_clock_in_expanded,
                        ToggleId::ShowQuitButton => s.show_quit_button = !s.show_quit_button,
                        ToggleId::AutoHideIdle => s.auto_hide_idle = !s.auto_hide_idle,
                        ToggleId::AdaptiveBackground => s.adaptive_background = !s.adaptive_background,
                        ToggleId::SolidWhenExpanded => s.solid_when_expanded = !s.solid_when_expanded,
                        ToggleId::ShowSeconds => s.show_seconds = !s.show_seconds,
                        ToggleId::ShowDateWhenIdle => s.show_date_when_idle = !s.show_date_when_idle,
                        ToggleId::ExpandOnHover => s.expand_on_hover = !s.expand_on_hover,
                        ToggleId::NotificationsEnabled => s.notifications_enabled = !s.notifications_enabled,
                        ToggleId::NotificationsHideText => s.notifications_hide_text = !s.notifications_hide_text,
                        ToggleId::PrivacyIndicator => s.privacy_indicator = !s.privacy_indicator,
                        ToggleId::ShelfEnabled => s.shelf_enabled = !s.shelf_enabled,
                        ToggleId::ShelfKeepAfterDrag => s.shelf_keep_after_drag = !s.shelf_keep_after_drag,
                        ToggleId::CalendarEnabled => s.calendar_enabled = !s.calendar_enabled,
                        ToggleId::WindowsCalendar => s.windows_calendar = !s.windows_calendar,
                        ToggleId::WeatherEnabled => s.weather_enabled = !s.weather_enabled,
                        ToggleId::WeatherDeviceLoc => s.weather_use_device_location = !s.weather_use_device_location,
                        ToggleId::WeatherIdlePill => s.weather_in_idle_pill = !s.weather_in_idle_pill,
                        ToggleId::ShowArtBanner => s.show_art_banner = !s.show_art_banner,
                        ToggleId::MotionArtwork => s.motion_artwork = !s.motion_artwork,
                        ToggleId::ClickOpensMedia => s.click_opens_media_app = !s.click_opens_media_app,
                        ToggleId::RealWaveform => s.real_waveform = !s.real_waveform,
                        ToggleId::WallpaperControls => s.wallpaper_engine_controls = !s.wallpaper_engine_controls,
                        ToggleId::MuteWallpaper => s.mute_wallpaper_during_media = !s.mute_wallpaper_during_media,
                        ToggleId::ShowSecondActivity => s.show_second_activity = !s.show_second_activity,
                        ToggleId::StatusAlerts => s.status_alerts = !s.status_alerts,
                        ToggleId::TodoEnabled => s.todo_enabled = !s.todo_enabled,
                        ToggleId::NotesEnabled => s.notes_enabled = !s.notes_enabled,
                        ToggleId::DeviceAlerts => s.device_alerts = !s.device_alerts,
                        ToggleId::LockKeyAlerts => s.lock_key_alerts = !s.lock_key_alerts,
                        ToggleId::FocusAlerts => s.focus_alerts = !s.focus_alerts,
                        ToggleId::CopyAlerts => s.copy_alerts = !s.copy_alerts,
                        ToggleId::PasteAlerts => s.paste_alerts = !s.paste_alerts,
                        ToggleId::ClipboardPreview => s.clipboard_preview = !s.clipboard_preview,
                        ToggleId::HideVolumeFlyout => s.hide_volume_flyout = !s.hide_volume_flyout,
                        ToggleId::CheckUpdates => s.check_for_updates = !s.check_for_updates,
                        ToggleId::AutoInstallUpdates => s.auto_install_updates = !s.auto_install_updates,
                    }
                }
                self.notify_change();
                self.invalidate();
            }
            HitAction::SetMode(m) => {
                self.settings.borrow_mut().mode = m;
                self.notify_change();
                self.invalidate();
            }
            HitAction::SetMaterial(m) => {
                self.settings.borrow_mut().material = m;
                self.notify_change();
                self.invalidate();
            }
            HitAction::SetSurfaceStyle(st) => {
                self.settings.borrow_mut().surface_style = st;
                self.notify_change();
                self.invalidate();
            }
            HitAction::SetGlassEngine(e) => {
                self.settings.borrow_mut().glass_engine = e;
                self.notify_change();
                self.invalidate();
            }
            HitAction::ApplyAnimPreset(speed, bounce) => {
                {
                    let mut s = self.settings.borrow_mut();
                    s.animation_speed = speed;
                    s.bounciness = bounce;
                }
                self.notify_change();
                self.invalidate();
            }
            HitAction::QuitApp => {
                self.settings.borrow().save();
                unsafe {
                    let _ = PostMessageW(Some(self.island_hwnd), WM_APP_SETTINGS_QUIT, WPARAM(0), LPARAM(0));
                    let _ = DestroyWindow(self.hwnd);
                }
            }
            HitAction::SetAccent(a) => {
                self.settings.borrow_mut().accent_source = a;
                self.notify_change();
                self.invalidate();
            }
            HitAction::SetCustomHex(hex) => {
                {
                    let mut s = self.settings.borrow_mut();
                    s.custom_accent = hex.clone();
                    s.accent_source = AccentSource::Custom;
                }
                self.hex_input.set_text(hex);
                self.notify_change();
                self.invalidate();
            }
            HitAction::SetFont(f) => {
                self.settings.borrow_mut().font_family = f;
                self.notify_change();
                self.invalidate();
            }
            HitAction::SetClockFormat(c) => {
                self.settings.borrow_mut().clock_format = c;
                self.notify_change();
                self.invalidate();
            }
            HitAction::SetIdleStyle(i) => {
                self.settings.borrow_mut().idle_style = i;
                self.notify_change();
                self.invalidate();
            }
            HitAction::SetPageNav(p) => {
                self.settings.borrow_mut().page_navigation = p;
                self.notify_change();
                self.invalidate();
            }
            HitAction::SetTempUnit(u) => {
                self.settings.borrow_mut().temperature_unit = u;
                self.notify_change();
                self.invalidate();
            }
            HitAction::Slider { id, rect, min, max, step } => {
                self.dragging_slider = Some((id, rect, min, max, step));
                unsafe {
                    SetCapture(self.hwnd);
                }
                self.apply_slider(id, rect, min, max, step, x);
            }
            HitAction::FocusField(field) => {
                self.set_focus_field(field);
                if let Some(inp) = match field {
                    ActiveField::CustomHex => Some(&mut self.hex_input),
                    ActiveField::IcsUrl => Some(&mut self.ics_input),
                    ActiveField::CitySearch => Some(&mut self.city_input),
                    ActiveField::AppSearch => Some(&mut self.app_search_input),
                    ActiveField::AlarmTime(i) => self.alarm_time_inputs.get_mut(i),
                    ActiveField::AlarmLabel(i) => self.alarm_label_inputs.get_mut(i),
                    ActiveField::None => None,
                } {
                    inp.last_blink = Instant::now();
                }
                self.invalidate();
            }
            HitAction::AddIcsUrl => {
                let raw = self.ics_input.text.trim().to_string();
                if raw.starts_with("http://") || raw.starts_with("https://") || raw.starts_with("webcal://") {
                    let mut s = self.settings.borrow_mut();
                    if !s.calendar_ics_urls.contains(&raw) {
                        s.calendar_ics_urls.push(raw);
                    }
                    self.ics_input.clear();
                    drop(s);
                    self.notify_change();
                    self.invalidate();
                }
            }
            HitAction::RemoveIcsUrl(idx) => {
                {
                    let mut s = self.settings.borrow_mut();
                    if idx < s.calendar_ics_urls.len() {
                        s.calendar_ics_urls.remove(idx);
                    }
                }
                self.notify_change();
                self.invalidate();
            }
            HitAction::SearchCities => self.trigger_city_search(),
            HitAction::PickCity(i) => {
                if let Some(p) = self.city_results.get(i).cloned() {
                    {
                        let mut s = self.settings.borrow_mut();
                        s.weather_place = Some(p.name);
                        s.weather_latitude = Some(p.latitude);
                        s.weather_longitude = Some(p.longitude);
                        s.weather_use_device_location = false;
                    }
                    self.city_results.clear();
                    self.notify_change();
                    self.invalidate();
                }
            }
            HitAction::AddAlarm => {
                {
                    self.settings.borrow_mut().alarms.push(Alarm::default());
                }
                self.sync_alarm_inputs_len();
                self.notify_change();
                self.invalidate();
            }
            HitAction::ToggleAlarmEnabled(i) => {
                {
                    let mut s = self.settings.borrow_mut();
                    if let Some(a) = s.alarms.get_mut(i) {
                        a.enabled = !a.enabled;
                    }
                }
                self.notify_change();
                self.invalidate();
            }
            HitAction::ToggleAlarmDaily(i) => {
                {
                    let mut s = self.settings.borrow_mut();
                    if let Some(a) = s.alarms.get_mut(i) {
                        a.daily = !a.daily;
                    }
                }
                self.notify_change();
                self.invalidate();
            }
            HitAction::RemoveAlarm(i) => {
                {
                    let mut s = self.settings.borrow_mut();
                    if i < s.alarms.len() {
                        s.alarms.remove(i);
                    }
                }
                self.sync_alarm_inputs_len();
                self.notify_change();
                self.invalidate();
            }
            HitAction::MoveQuickApp(i, delta) => {
                {
                    let mut s = self.settings.borrow_mut();
                    let j = i as i32 + delta;
                    if j >= 0 && (j as usize) < s.quick_apps.len() {
                        s.quick_apps.swap(i, j as usize);
                    }
                }
                self.notify_change();
                self.invalidate();
            }
            HitAction::RemoveQuickApp(i) => {
                {
                    let mut s = self.settings.borrow_mut();
                    if i < s.quick_apps.len() {
                        s.quick_apps.remove(i);
                    }
                }
                self.notify_change();
                self.invalidate();
            }
            HitAction::AddQuickApp(id) => {
                {
                    let mut s = self.settings.borrow_mut();
                    if s.quick_apps.len() < AppSettings::MAX_QUICK_APPS && !s.quick_apps.contains(&id) {
                        s.quick_apps.push(id);
                    }
                }
                self.notify_change();
                self.invalidate();
            }
            HitAction::ToggleHotkeyRecord => {
                self.recording_hotkey = !self.recording_hotkey;
                self.invalidate();
            }
            HitAction::ClearHotkey => {
                self.recording_hotkey = false;
                self.settings.borrow_mut().toggle_hotkey.clear();
                self.notify_change();
                self.invalidate();
            }
            HitAction::ToggleStartup => {
                self.startup_enabled = !self.startup_enabled;
                startup::set_enabled(self.startup_enabled);
                self.invalidate();
            }
            HitAction::CheckUpdates => unsafe {
                let _ = PostMessageW(Some(self.island_hwnd), WM_APP_SETTINGS_CHECK_UPDATE, Default::default(), Default::default());
            },
            HitAction::InstallUpdate => unsafe {
                let _ = PostMessageW(Some(self.island_hwnd), WM_APP_SETTINGS_INSTALL_UPDATE, Default::default(), Default::default());
            },
            HitAction::OpenUpdatesPage => {
                quick_apps::open_path(&format!("https://github.com/{}/releases", updater::REPOSITORY));
            }
            HitAction::RequestNotifPerm => unsafe {
                let _ = PostMessageW(Some(self.island_hwnd), WM_APP_SETTINGS_CHECK_NOTIF, Default::default(), Default::default());
            },
            HitAction::OpenGithub => {
                quick_apps::open_path(&format!("https://github.com/{}", updater::REPOSITORY));
            }
            HitAction::OpenDataFolder => {
                quick_apps::open_path(&AppSettings::appdata_dir().to_string_lossy());
            }
            HitAction::OpenWhatsNew => unsafe {
                let _ = PostMessageW(Some(self.island_hwnd), WM_APP_SETTINGS_OPEN_WHATS_NEW, Default::default(), Default::default());
            },
        }
    }

    fn trigger_city_search(&mut self) {
        let q = self.city_input.text.trim().to_string();
        if q.is_empty() || self.city_searching {
            return;
        }
        self.city_searching = true;
        let out = self.pending_cities.clone();
        let hwnd_raw = self.hwnd.0 as isize;
        std::thread::Builder::new()
            .name("city-search".into())
            .spawn(move || {
                let res = weather::search_cities(&q);
                if let Ok(mut g) = out.lock() {
                    *g = Some(res);
                }
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_CITIES_LOADED,
                        Default::default(),
                        Default::default(),
                    );
                }
            })
            .ok();
        self.invalidate();
    }

    fn on_text_field_changed(&mut self) {
        match self.active_field {
            ActiveField::CustomHex => {
                let txt = self.hex_input.text.trim().to_string();
                if parse_hex_color(&txt).is_some() {
                    let mut s = self.settings.borrow_mut();
                    s.custom_accent = txt;
                    s.accent_source = AccentSource::Custom;
                    drop(s);
                    self.notify_change();
                }
            }
            ActiveField::AlarmTime(i) => {
                let txt = self.alarm_time_inputs[i].text.trim().to_string();
                let mut s = self.settings.borrow_mut();
                if let Some(a) = s.alarms.get_mut(i) {
                    a.time = txt;
                }
                drop(s);
                self.notify_change();
            }
            ActiveField::AlarmLabel(i) => {
                let txt = self.alarm_label_inputs[i].text.clone();
                let mut s = self.settings.borrow_mut();
                if let Some(a) = s.alarms.get_mut(i) {
                    a.label = txt;
                }
                drop(s);
                self.notify_change();
            }
            ActiveField::IcsUrl | ActiveField::CitySearch | ActiveField::AppSearch | ActiveField::None => {}
        }
    }
}

unsafe extern "system" fn wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = windows::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
        hwnd,
        windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
    ) as *mut SettingsState;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;
    let dpi = GetDpiForWindow(hwnd).max(96) as f32;
    let scale = dpi / 96.0;
    let lp_x = ((lparam.0 & 0xFFFF) as i16) as f32 / scale;
    let lp_y = (((lparam.0 >> 16) & 0xFFFF) as i16) as f32 / scale;

    match msg {
        WM_PAINT => {
            let _ = windows::Win32::Graphics::Gdi::ValidateRect(Some(hwnd), None);
            st.paint();
            LRESULT(0)
        }
        WM_SIZE => {
            st.invalidate();
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == SAVE_TIMER_ID {
                let _ = KillTimer(Some(hwnd), SAVE_TIMER_ID);
                st.settings.borrow().save();
            } else if wparam.0 == CARET_TIMER_ID && st.active_field != ActiveField::None {
                st.invalidate();
            }
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            if let Some((id, rect, min, max, step)) = st.dragging_slider {
                st.apply_slider(id, rect, min, max, step, lp_x);
                return LRESULT(0);
            }
            let new_hov = st
                .hits
                .iter()
                .rev()
                .find(|h| {
                    lp_x >= h.rect.left
                        && lp_x <= h.rect.right
                        && lp_y >= h.rect.top
                        && lp_y <= h.rect.bottom
                })
                .map(|h| h.id);
            if new_hov != st.hover_id {
                st.hover_id = new_hov;
                st.invalidate();
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            st.handle_click(lp_x, lp_y);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if st.dragging_slider.take().is_some() {
                let _ = ReleaseCapture();
                st.settings.borrow().save();
            }
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam.0 >> 16) as i16) as f32;
            let mut pt = windows::Win32::Foundation::POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
            let cx = pt.x as f32 / scale;
            if cx < SIDEBAR_W {
                st.nav_scroll_y = (st.nav_scroll_y - delta * 0.45).clamp(0.0, st.nav_max_scroll);
            } else {
                st.scroll_y = (st.scroll_y - delta * 0.65).clamp(0.0, st.max_scroll);
            }
            st.invalidate();
            LRESULT(0)
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam.0 as u32;
            if st.recording_hotkey {
                if vk == VK_ESCAPE.0 as u32 {
                    st.recording_hotkey = false;
                    st.invalidate();
                    return LRESULT(0);
                }
                // Ignore standalone modifier keys
                if matches!(vk, 0x10 | 0x11 | 0x12 | 0xA0..=0xA5 | 0x5B | 0x5C) {
                    return LRESULT(0);
                }
                let mods = hotkey::Modifiers {
                    ctrl: GetKeyState(VK_CONTROL.0 as i32) < 0,
                    alt: GetKeyState(VK_MENU.0 as i32) < 0,
                    shift: GetKeyState(VK_SHIFT.0 as i32) < 0,
                    win: GetKeyState(VK_LWIN.0 as i32) < 0 || GetKeyState(VK_RWIN.0 as i32) < 0,
                };
                if mods.any() {
                    let s = hotkey::format_hotkey(mods, vk);
                    st.settings.borrow_mut().toggle_hotkey = s;
                    st.recording_hotkey = false;
                    st.notify_change();
                    st.invalidate();
                }
                return LRESULT(0);
            }
            let hwnd_c = hwnd;
            if let Some(inp) = st.active_input_mut() {
                let (changed, enter) = inp.handle_keydown(vk as u16, hwnd_c);
                if changed {
                    st.on_text_field_changed();
                }
                if enter {
                    match st.active_field {
                        ActiveField::IcsUrl => {
                            let raw = st.ics_input.text.trim().to_string();
                            if raw.starts_with("http://") || raw.starts_with("https://") || raw.starts_with("webcal://") {
                                let mut s = st.settings.borrow_mut();
                                if !s.calendar_ics_urls.contains(&raw) {
                                    s.calendar_ics_urls.push(raw);
                                }
                                st.ics_input.clear();
                                drop(s);
                                st.notify_change();
                            }
                        }
                        ActiveField::CitySearch => st.trigger_city_search(),
                        _ => {}
                    }
                }
                st.invalidate();
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if st.recording_hotkey {
                return LRESULT(0);
            }
            if let Some(ch) = char::from_u32(wparam.0 as u32) {
                if let Some(inp) = st.active_input_mut() {
                    if inp.handle_char(ch) {
                        st.on_text_field_changed();
                        st.invalidate();
                    }
                }
            }
            LRESULT(0)
        }
        WM_APP_CITIES_LOADED => {
            st.city_searching = false;
            if let Ok(mut g) = st.pending_cities.lock() {
                if let Some(res) = g.take() {
                    st.city_results = res;
                }
            }
            st.invalidate();
            LRESULT(0)
        }
        WM_APP_APPS_LOADED => {
            if let Ok(mut g) = st.pending_apps.lock() {
                if let Some(apps) = g.take() {
                    st.installed_apps = Some(apps);
                }
            }
            st.invalidate();
            LRESULT(0)
        }
        WM_CLOSE => {
            st.settings.borrow().save();
            let _ = DestroyWindow(hwnd);
            LRESULT(0)
        }
        WM_DESTROY => {
            let _ = KillTimer(Some(hwnd), SAVE_TIMER_ID);
            let _ = KillTimer(Some(hwnd), CARET_TIMER_ID);
            windows::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                0,
            );
            drop(Box::from_raw(ptr));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}
