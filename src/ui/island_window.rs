// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::color_tools::{self, Rgb};
use crate::gpu_blur::GpuBlurBackdrop;
use crate::screen_capture::ScreenCapture;
use crate::services::alarms::{self, AlarmService};
use crate::services::audio_meter::AudioMeter;
use crate::services::battery::{BatteryAlert, BatteryService};
use crate::services::brightness::{BrightnessService, WM_APP_BRIGHTNESS};
use crate::services::calendar::{CalendarService, WM_APP_CALENDAR_UPDATED};
use crate::services::clipboard::{ClipboardKind, ClipboardWatcher};
use crate::services::devices::{DeviceKind, DeviceService, WM_APP_DEVICE_EVENT};
use crate::services::focus::{FocusService, WM_APP_FOCUS_CHANGED};
use crate::services::hotkey::{self, Hotkey};
use crate::services::keyboard::{KeyboardEvent, KeyboardWatcher, LockKey};
use crate::services::media::{MediaService, WM_APP_MEDIA_CHANGED, WM_APP_MEDIA_TIMELINE};
use crate::services::motion_artwork::{MotionArtworkService, WM_APP_MOTION_READY};
use crate::services::notes::NotesService;
use crate::services::notifications::{NotificationService, WM_APP_NOTIFICATIONS_POKE};
use crate::services::package_identity;
use crate::services::privacy::{PrivacyService, WM_APP_PRIVACY_CHANGED};
use crate::services::quick_apps;
use crate::services::shelf::ShelfService;
use crate::services::startup;
use crate::services::status::{StatusKind, StatusService, WM_APP_STATUS_POKE};
use crate::services::stopwatch::StopwatchService;
use crate::services::timer::TimerService;
use crate::services::updater::{UpdateService, WM_APP_UPDATE_STATE};
use crate::services::volume::{VolumeService, WM_APP_DEFAULT_AUDIO_CHANGED, WM_APP_VOLUME_CHANGED};
use crate::services::volume_keys::{VolumeKeyHook, WM_APP_VOLUME_KEY};
use crate::services::wallpaper::WallpaperEngineService;
use crate::services::weather::{WeatherService, WM_APP_WEATHER_UPDATED};
use crate::settings::{
    AccentSource, AppSettings, ClockFormat, GlassEngine, IdleStyle, IslandMaterial, IslandMode,
    PageNavigation, SurfaceStyle,
};
use crate::spring::Spring;
use crate::state::{IslandView, StateController, TransientPriority};
use crate::tray::{TrayAction, TrayIcon, WM_TRAY_CALLBACK};
use crate::ui::d2d::{
    build_island_geometry, d2d_color, draw_glyph, draw_text_fmt, draw_weather_icon,
    make_linear_gradient, solid_brush, D2dShared, TextAlign, TextWeight, WindowSurface,
};
use crate::ui::ole_drag::{
    self, DropRegistration, ShelfDropQueue, WM_APP_SHELF_DRAG_LEAVE, WM_APP_SHELF_DRAG_OVER,
    WM_APP_SHELF_DROP,
};
use crate::ui::settings_window::{
    SettingsLiveInfo, SettingsWindow, WM_APP_SETTINGS_CHANGED, WM_APP_SETTINGS_CHECK_NOTIF,
    WM_APP_SETTINGS_CHECK_UPDATE, WM_APP_SETTINGS_INSTALL_UPDATE, WM_APP_SETTINGS_OPEN_WHATS_NEW,
    WM_APP_SETTINGS_QUIT,
};
use crate::ui::text_input::TextInput;
use crate::ui::whats_new_window::WhatsNewWindow;
use crate::window_watcher::{self, WindowEventWatcher, WM_APP_WIN_EVENT};
use chrono::{Local, Timelike};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::Ordering;
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::w;
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, WPARAM};
use windows::Win32::Graphics::Direct2D::Common::{D2D1_COLOR_F, D2D_RECT_F};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_ELLIPSE,
    D2D1_LAYER_PARAMETERS1, D2D1_ROUNDED_RECT, ID2D1DeviceContext, ID2D1RenderTarget,
};
use windows::Win32::Graphics::Gdi::{
    GetMonitorInfoW, MonitorFromPoint, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress, LoadLibraryW};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    ReleaseCapture, SetCapture, VK_ESCAPE, VK_VOLUME_DOWN, VK_VOLUME_MUTE, VK_VOLUME_UP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, GetCursorPos, GetForegroundWindow,
    GetWindowLongPtrW, IsWindow, LoadCursorW, PostQuitMessage, RegisterClassExW,
    SetForegroundWindow, SetTimer, SetWindowDisplayAffinity, SetWindowLongPtrW, SetWindowPos,
    ShowWindow, GWL_EXSTYLE, HTCLIENT, HTTRANSPARENT, IDC_ARROW, MA_ACTIVATE, MA_NOACTIVATE,
    SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOOWNERZORDER, SWP_NOSIZE, SWP_NOZORDER,
    SW_HIDE, SW_SHOWNOACTIVATE, WINDOW_DISPLAY_AFFINITY, WM_APP, WM_CHAR, WM_CLIPBOARDUPDATE,
    WM_DESTROY, WM_HOTKEY, WM_INPUT, WM_KEYDOWN, WM_LBUTTONDBLCLK, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_MOUSEWHEEL, WM_NCHITTEST, WM_PAINT, WM_RBUTTONUP, WM_TIMER,
    WNDCLASSEXW, WS_EX_NOACTIVATE, WS_EX_NOREDIRECTIONBITMAP, WS_EX_TOOLWINDOW, WS_EX_TOPMOST,
    WS_EX_TRANSPARENT, WS_POPUP,
};
use windows_numerics::{Matrix3x2, Vector2};

pub const WM_APP_OPEN_SETTINGS: u32 = WM_APP + 60;
const TICK_TIMER_ID: usize = 1001;
const HOTKEY_ID: i32 = 1;

const BASE_STIFFNESS: f64 = 420.0;
const COMPACT_WIN_H: f64 = 90.0;
const ISLAND_TOP_MARGIN: f64 = 8.0;
const ISLAND_EXP_RADIUS: f64 = 32.0;
const NOTCH_COMPACT_RADIUS: f64 = 14.0;
const NOTCH_EXP_RADIUS: f64 = 26.0;
const LEAVE_POLL_MS: u64 = 50;
const MAX_GLASS_BLUR: f32 = 40.0;

const ORANGE: Rgb = Rgb::new(0xFF, 0x9F, 0x0A);
const GREEN: Rgb = Rgb::new(0x30, 0xD1, 0x58);
const CYAN: Rgb = Rgb::new(0x64, 0xD2, 0xFF);
const RED: Rgb = Rgb::new(0xFF, 0x45, 0x3A);
const PURPLE: Rgb = Rgb::new(0xBF, 0x5A, 0xF2);
const BLUE: Rgb = Rgb::new(0x0A, 0x84, 0xFF);
const ART_BG: Rgb = Rgb::new(0x2C, 0x2C, 0x2E);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExpandedPage {
    Home,
    Notifications,
    Calendar,
    Todo,
    Notes,
    Shelf,
    Weather,
    Apps,
    Wallpaper,
}

impl ExpandedPage {
    fn label(self) -> &'static str {
        match self {
            Self::Home => "Home",
            Self::Notifications => "Alerts",
            Self::Calendar => "Calendar",
            Self::Todo => "To-Do",
            Self::Notes => "Notes",
            Self::Shelf => "Shelf",
            Self::Weather => "Weather",
            Self::Apps => "Apps",
            Self::Wallpaper => "Wallpaper",
        }
    }

    fn glyph(self) -> &'static str {
        match self {
            Self::Home => "\u{E80F}",
            Self::Notifications => "\u{EA8F}",
            Self::Calendar => "\u{E787}",
            Self::Todo => "\u{E762}",
            Self::Notes => "\u{E70B}",
            Self::Shelf => "\u{E8B7}",
            Self::Weather => "\u{E753}",
            Self::Apps => "\u{E71D}",
            Self::Wallpaper => "\u{E91B}",
        }
    }

    fn color(self) -> Rgb {
        match self {
            Self::Home => BLUE,
            Self::Notifications => ORANGE,
            Self::Calendar => RED,
            Self::Todo => GREEN,
            Self::Notes => CYAN,
            Self::Shelf => PURPLE,
            Self::Weather => Rgb::new(0xFF, 0xD6, 0x0A),
            Self::Apps => BLUE,
            Self::Wallpaper => PURPLE,
        }
    }
}

#[derive(Clone)]
struct InfoBanner {
    glyph: &'static str,
    color: Rgb,
    title: String,
    detail: Option<String>,
}

#[derive(Clone)]
enum HitAct {
    PillClick,
    MediaArtClick,
    DismissTransient,
    StopAlarmOrTimer,
    SecondBubbleClick,
    SelectPage(ExpandedPage),
    OpenSettings,
    QuitApp,
    MediaPrev,
    MediaPlayPause,
    MediaNext,
    MediaSeek(D2D_RECT_F),
    VolumeSlider(D2D_RECT_F),
    TimerPreset(u64),
    TimerAddMin,
    TimerPause,
    TimerCancel,
    StopwatchToggle,
    StopwatchReset,
    DismissNotif(u32),
    ClearNotifs,
    CalendarRefresh,
    OpenUrl(String),
    FocusTodo,
    AddTodo,
    ToggleTodo(String),
    RemoveTodo(String),
    ClearDoneTodos,
    FocusNotes,
    CopyNotes,
    ShelfItem(usize, String),
    ShelfRemove(String),
    ShelfClear,
    WeatherRefresh,
    LaunchApp(String),
    WallpaperPause,
    WallpaperMute,
}

struct HitBox {
    id: usize,
    rect: D2D_RECT_F,
    act: HitAct,
}

#[derive(Default)]
struct PageScrolls {
    notifs: f32,
    notifs_max: f32,
    calendar: f32,
    calendar_max: f32,
    todo: f32,
    todo_max: f32,
    shelf: f32,
    shelf_max: f32,
}

pub struct IslandWindow {
    hwnd: HWND,
    shared: Rc<RefCell<D2dShared>>,
    surface: WindowSurface,
    settings: Rc<RefCell<AppSettings>>,
    live_info: Rc<RefCell<SettingsLiveInfo>>,

    // Window layout
    monitor_rect: RECT,
    scale_dpi: f32,
    base_w_dip: f64,
    win_h_dip: f64,
    pill_bounds: D2D_RECT_F,
    bubble_bounds: Option<D2D_RECT_F>,

    // State & physics
    ctrl: StateController,
    hidden: bool,
    current_page: ExpandedPage,
    spring_w: Spring,
    spring_h: Spring,
    spring_r: Spring,
    spring_notch: Spring,
    spring_expand: Spring,
    adaptive_opacity: f64,
    adaptive_target: f64,
    auto_hidden: bool,
    last_activity_at: Instant,
    tick_interval_ms: u32,
    last_frame_at: Instant,

    // Hover & drag tracking
    pointer_inside: bool,
    mouse_tracked: bool,
    click_through: bool,
    hover_expand_at: Option<Instant>,
    hover_collapse_at: Option<Instant>,
    drag_volume: Option<D2D_RECT_F>,
    drag_seek: Option<D2D_RECT_F>,
    shelf_drag_candidate: Option<(String, POINT)>,
    scrolls: PageScrolls,
    scrollable_area: Option<(ExpandedPage, D2D_RECT_F)>,
    last_wheel_at: Instant,
    last_wheel_flip_at: Instant,
    wheel_accum: f32,

    // Backdrop blur
    gpu_blur: Option<GpuBlurBackdrop>,
    gpu_blur_tried: bool,
    gpu_blur_probe_failed: bool,
    capture: ScreenCapture,
    exclude_from_capture: bool,
    is_app_behind: bool,
    is_fullscreen_behind: bool,

    // Equalizer & info state
    eq_bars: [f32; 4],
    brightness_pct: i32,
    info_banner: Option<InfoBanner>,
    battery_banner: Option<(BatteryAlert, i32)>,
    active_notif_banner: Option<crate::services::notifications::IslandNotification>,
    alarm_ringing_label: Option<String>,
    shelf_drop_hover: bool,
    prev_fg_hwnd: Option<HWND>,
    typing_active: bool,

    // Page inputs & caches
    todo_input: TextInput,
    note_input: TextInput,
    shelf_icons: HashMap<String, Option<Arc<crate::services::artwork::DecodedFrame>>>,
    hover_id: Option<usize>,
    hits: Vec<HitBox>,

    // Child windows
    settings_win: Option<SettingsWindow>,
    whats_new_win: Option<WhatsNewWindow>,

    // Services
    tray: Option<TrayIcon>,
    win_watcher: Option<WindowEventWatcher>,
    drop_queue: Arc<ShelfDropQueue>,
    _drop_reg: Option<DropRegistration>,
    hotkey: Hotkey,
    volume: VolumeService,
    volume_keys: VolumeKeyHook,
    brightness: Option<BrightnessService>,
    battery: BatteryService,
    audio_meter: AudioMeter,
    media: MediaService,
    motion_art: MotionArtworkService,
    privacy: PrivacyService,
    timer: TimerService,
    stopwatch: StopwatchService,
    alarms: AlarmService,
    status: StatusService,
    focus: FocusService,
    clipboard: ClipboardWatcher,
    keyboard: KeyboardWatcher,
    devices: DeviceService,
    notes: NotesService,
    shelf: ShelfService,
    calendar: CalendarService,
    notifications: NotificationService,
    weather: WeatherService,
    wallpaper: WallpaperEngineService,
    updater: UpdateService,

    last_slow_poll: Instant,
    last_wallpaper_poll: Instant,
    last_clock_key: u32,
    needs_redraw: bool,
}

static ISLAND_CLASS_ONCE: std::sync::Once = std::sync::Once::new();

impl IslandWindow {
    pub fn create_and_run(open_settings_at_start: bool) {
        enable_hi_res_timer();
        let mut settings = AppSettings::load();

        // Check GPU blur crash recovery probe
        let probe_failed = settings.gpu_blur_probe.as_deref() == Some("started");
        if probe_failed {
            settings.gpu_blur_probe = Some("failed".into());
            settings.save();
        }
        let is_gpu_probe_bad = probe_failed || settings.gpu_blur_probe.as_deref() == Some("failed");

        let shared = match D2dShared::new() {
            Ok(s) => Rc::new(RefCell::new(s)),
            Err(e) => {
                crate::log_error(&format!("Direct2D init failed: {e}"));
                return;
            }
        };

        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let cls = w!("NotchFlowIslandWindow");
        ISLAND_CLASS_ONCE.call_once(|| unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpszClassName: cls,
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpfnWndProc: Some(island_wnd_proc),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        });

        let ex_style = WS_EX_TOPMOST
            | WS_EX_TOOLWINDOW
            | WS_EX_NOACTIVATE
            | WS_EX_TRANSPARENT
            | WS_EX_NOREDIRECTIONBITMAP;
        let hwnd = match unsafe {
            CreateWindowExW(
                ex_style,
                cls,
                w!("NotchFlow"),
                WS_POPUP | windows::Win32::UI::WindowsAndMessaging::WS_VISIBLE,
                0,
                0,
                460,
                90,
                None,
                None,
                Some(hinst.into()),
                None,
            )
        } {
            Ok(h) => h,
            Err(e) => {
                crate::log_error(&format!("CreateWindowExW failed: {e}"));
                return;
            }
        };

        let dpi = unsafe { GetDpiForWindow(hwnd).max(96) as f32 };
        let scale = dpi / 96.0;
        let base_w = ((settings.expanded_width.clamp(380.0, 500.0) + 48.0).max(460.0) * settings.island_scale.max(1.0)).ceil();
        let surface = match WindowSurface::new(
            &shared.borrow(),
            hwnd,
            (base_w as f32 * scale).round() as u32,
            (COMPACT_WIN_H as f32 * scale).round() as u32,
        ) {
            Ok(s) => s,
            Err(e) => {
                crate::log_error(&format!("WindowSurface init failed: {e}"));
                unsafe {
                    let _ = DestroyWindow(hwnd);
                }
                return;
            }
        };

        let tray = TrayIcon::new(hwnd).ok();
        let win_watcher = Some(WindowEventWatcher::start(hwnd));
        let drop_queue = Arc::new(ShelfDropQueue::default());
        let drop_reg = DropRegistration::register(hwnd, drop_queue.clone());

        let mut hotkey = Hotkey::new(HOTKEY_ID);
        hotkey.attach(hwnd);
        settings.hotkey_problem = hotkey.set(&settings.toggle_hotkey);

        let mut volume = VolumeService::new(hwnd);
        volume.start();
        let battery = BatteryService::new();
        let mut volume_keys = VolumeKeyHook::new(hwnd);
        volume_keys.set_enabled(settings.hide_volume_flyout);

        let brightness = Some(BrightnessService::start(hwnd));
        let mut media = MediaService::new(hwnd);
        media.start_async();
        let mut privacy = PrivacyService::new(hwnd);
        privacy.start();
        let mut status = StatusService::new(hwnd);
        status.start();
        let mut focus = FocusService::new();
        focus.start(hwnd);
        let mut clipboard = ClipboardWatcher::new();
        clipboard.enabled = settings.copy_alerts;
        clipboard.read_text = settings.clipboard_preview;
        clipboard.attach(hwnd);

        let mut keyboard = KeyboardWatcher::new();
        keyboard.lock_keys_enabled = settings.lock_key_alerts;
        keyboard.paste_enabled = settings.paste_alerts;
        if settings.hotkey_problem.is_some() {
            keyboard.shortcut = hotkey::parse_hotkey(&settings.toggle_hotkey);
        }
        keyboard.attach(hwnd);

        let mut devices = DeviceService::new(hwnd);
        if settings.device_alerts {
            devices.start();
        }
        let notes = NotesService::load();
        let mut shelf = ShelfService::load();
        shelf.remove_missing();
        let mut calendar = CalendarService::new(hwnd);
        if settings.calendar_enabled {
            calendar.start(&settings);
        }
        let mut notifications = NotificationService::new(hwnd);
        if settings.notifications_enabled {
            notifications.start();
        }
        let mut weather = WeatherService::new(hwnd);
        if settings.weather_enabled {
            weather.start(&settings);
        }
        let mut updater = UpdateService::new(hwnd);
        if UpdateService::should_auto_check(&settings) {
            updater.check(&settings, false);
        }

        let mut note_input = TextInput::new(true, 20000);
        note_input.set_text(notes.note().to_string());
        let todo_input = TextInput::new(false, 300);

        let mut ctrl = StateController::new();
        ctrl.media_playing = media.current().is_some_and(|m| m.is_playing);

        let stiffness = BASE_STIFFNESS * settings.animation_speed.max(0.25);
        let damping = (2.0 * stiffness.sqrt()) * (1.0 - settings.bounciness * 0.55).max(0.2);

        let init_notch = if settings.mode == IslandMode::Notch { 1.0 } else { 0.0 };
        let init_r = if settings.mode == IslandMode::Notch {
            NOTCH_COMPACT_RADIUS
        } else {
            17.0
        };
        let init_w = 150.0;
        let init_h = 34.0;

        let settings_rc = Rc::new(RefCell::new(settings));
        let live_info = Rc::new(RefCell::new(SettingsLiveInfo::default()));

        let mut island = Box::new(Self {
            hwnd,
            shared,
            surface,
            settings: settings_rc,
            live_info,
            monitor_rect: RECT::default(),
            scale_dpi: scale,
            base_w_dip: base_w,
            win_h_dip: COMPACT_WIN_H,
            pill_bounds: D2D_RECT_F::default(),
            bubble_bounds: None,
            ctrl,
            hidden: false,
            current_page: ExpandedPage::Home,
            spring_w: Spring::new(init_w, stiffness, damping),
            spring_h: Spring::new(init_h, stiffness, damping),
            spring_r: Spring::new(init_r, stiffness, damping),
            spring_notch: Spring::new(init_notch, stiffness, damping),
            spring_expand: Spring::new(0.0, stiffness, damping * 0.90),
            adaptive_opacity: 1.0,
            adaptive_target: 1.0,
            auto_hidden: false,
            last_activity_at: Instant::now(),
            tick_interval_ms: 16,
            last_frame_at: Instant::now(),
            pointer_inside: false,
            mouse_tracked: false,
            click_through: true,
            hover_expand_at: None,
            hover_collapse_at: None,
            drag_volume: None,
            drag_seek: None,
            shelf_drag_candidate: None,
            scrolls: PageScrolls::default(),
            scrollable_area: None,
            last_wheel_at: Instant::now(),
            last_wheel_flip_at: Instant::now(),
            wheel_accum: 0.0,
            gpu_blur: None,
            gpu_blur_tried: false,
            gpu_blur_probe_failed: is_gpu_probe_bad,
            capture: ScreenCapture::new(),
            exclude_from_capture: false,
            is_app_behind: false,
            is_fullscreen_behind: false,
            eq_bars: [0.2; 4],
            brightness_pct: 50,
            info_banner: None,
            battery_banner: None,
            active_notif_banner: None,
            alarm_ringing_label: None,
            shelf_drop_hover: false,
            prev_fg_hwnd: None,
            typing_active: false,
            todo_input,
            note_input,
            shelf_icons: HashMap::new(),
            hover_id: None,
            hits: Vec::new(),
            settings_win: None,
            whats_new_win: None,
            tray,
            win_watcher,
            drop_queue,
            _drop_reg: drop_reg,
            hotkey,
            volume,
            volume_keys,
            brightness,
            battery,
            audio_meter: AudioMeter::new(),
            media,
            motion_art: MotionArtworkService::new(hwnd),
            privacy,
            timer: TimerService::new(),
            stopwatch: StopwatchService::new(),
            alarms: AlarmService::new(),
            status,
            focus,
            clipboard,
            keyboard,
            devices,
            notes,
            shelf,
            calendar,
            notifications,
            weather,
            wallpaper: WallpaperEngineService::new(),
            updater,
            last_slow_poll: Instant::now() - Duration::from_secs(10),
            last_wallpaper_poll: Instant::now() - Duration::from_secs(10),
            last_clock_key: u32::MAX,
            needs_redraw: true,
        });

        island.refresh_monitor_and_position();
        island.update_adaptive_state();
        island.update_backdrop_mode();
        island.update_live_info();
        window_watcher::keep_on_top(island.hwnd, island.gpu_blur.as_ref().map(|g| g.hwnd()), true);
        island.paint(Instant::now());

        // What's New dialog after update
        let cur_ver = UpdateService::current_version_str();
        {
            let mut s = island.settings.borrow_mut();
            let prev = s.last_run_version.clone();
            if prev.as_deref() != Some(&cur_ver) {
                if prev.is_some() {
                    let updated_from = prev.as_deref().and_then(crate::services::updater::parse_version);
                    island.whats_new_win = WhatsNewWindow::open(island.shared.clone(), updated_from).ok();
                }
                s.last_run_version = Some(cur_ver);
                s.save();
            }
        }

        if open_settings_at_start {
            island.open_settings();
        }

        unsafe {
            SetWindowLongPtrW(
                hwnd,
                windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA,
                Box::into_raw(island) as isize,
            );
            let _ = SetTimer(Some(hwnd), TICK_TIMER_ID, 16, None);
        }

        let mut msg = windows::Win32::UI::WindowsAndMessaging::MSG::default();
        unsafe {
            while windows::Win32::UI::WindowsAndMessaging::GetMessageW(&mut msg, None, 0, 0).as_bool() {
                let _ = windows::Win32::UI::WindowsAndMessaging::TranslateMessage(&msg);
                windows::Win32::UI::WindowsAndMessaging::DispatchMessageW(&msg);
            }
        }
    }

    fn refresh_monitor_and_position(&mut self) {
        unsafe {
            let pt = POINT { x: 0, y: 0 };
            let hmon = MonitorFromPoint(pt, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..Default::default()
            };
            if GetMonitorInfoW(hmon, &mut mi).as_bool() {
                self.monitor_rect = mi.rcMonitor;
            }
            let dpi = GetDpiForWindow(self.hwnd).max(96) as f32;
            self.scale_dpi = dpi / 96.0;
        }
        self.apply_window_geometry(true);
    }

    fn expanded_width(&self, s: &AppSettings) -> f64 {
        s.expanded_width.clamp(380.0, 500.0)
    }

    fn point_in_interactive_region(&self, lx: f32, ly: f32) -> bool {
        if self.hidden || (self.auto_hidden && !self.ctrl.is_expanded) {
            return false;
        }
        let pad = if self.ctrl.is_expanded { 4.0 } else { 1.5 };
        let in_pill = lx >= self.pill_bounds.left - pad
            && lx <= self.pill_bounds.right + pad
            && ly >= self.pill_bounds.top - pad
            && ly <= self.pill_bounds.bottom + pad;
        let in_bub = self.bubble_bounds.is_some_and(|b| {
            lx >= b.left - 2.0 && lx <= b.right + 2.0 && ly >= b.top - 2.0 && ly <= b.bottom + 2.0
        });
        in_pill || in_bub
    }

    fn sync_click_through(&mut self, in_target: bool) {
        let dragging = self.drag_volume.is_some()
            || self.drag_seek.is_some()
            || self.shelf_drag_candidate.is_some()
            || self.shelf_drop_hover;
        let want_click_through = !dragging && !in_target;
        if want_click_through != self.click_through {
            self.click_through = want_click_through;
            unsafe {
                let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
                let new_ex = if want_click_through {
                    ex | (WS_EX_TRANSPARENT.0 as isize)
                } else {
                    ex & !(WS_EX_TRANSPARENT.0 as isize)
                };
                if new_ex != ex {
                    SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, new_ex);
                    let _ = SetWindowPos(
                        self.hwnd,
                        None,
                        0,
                        0,
                        0,
                        0,
                        SWP_NOMOVE
                            | SWP_NOSIZE
                            | SWP_NOZORDER
                            | SWP_NOACTIVATE
                            | SWP_NOOWNERZORDER
                            | SWP_FRAMECHANGED,
                    );
                }
            }
        }
    }

    fn quit_app(&mut self) {
        self.notes.flush();
        self.settings.borrow().save();
        unsafe {
            let _ = DestroyWindow(self.hwnd);
            PostQuitMessage(0);
        }
    }

    fn icon_color(&self, s: &AppSettings, vibrant: Rgb, fallback: D2D1_COLOR_F) -> D2D1_COLOR_F {
        if s.colorful_icons {
            d2d_color(vibrant, 0.96)
        } else {
            fallback
        }
    }

    fn card_brush_color(&self, s: &AppSettings) -> D2D1_COLOR_F {
        match s.surface_style {
            SurfaceStyle::MaterialTonal => d2d_color(Rgb::new(36, 40, 52), 0.62),
            SurfaceStyle::ClassicBlack => d2d_color(Rgb::WHITE, 0.06),
            SurfaceStyle::FrostedEdge => d2d_color(Rgb::WHITE, 0.10),
        }
    }

    fn apply_window_geometry(&mut self, force: bool) {
        let s = self.settings.borrow().clone();
        self.base_w_dip = ((self.expanded_width(&s) + 48.0).max(460.0) * s.island_scale.max(1.0)).ceil();
        let notch_t = self.spring_notch.value.clamp(0.0, 1.0);
        let pill_top = crate::ui::d2d::pill_top(notch_t, ISLAND_TOP_MARGIN);
        let needed_h = pill_top + self.spring_h.value.max(self.spring_h.target) + 30.0;
        let stepped_h = ((needed_h / 20.0).ceil() * 20.0).max(COMPACT_WIN_H);
        if !force && (stepped_h - self.win_h_dip).abs() < 0.5 && self.surface.width_px == (self.base_w_dip as f32 * self.scale_dpi).round() as u32 {
            return;
        }
        self.win_h_dip = stepped_h;
        let px_w = (self.base_w_dip as f32 * self.scale_dpi).round() as i32;
        let px_h = (self.win_h_dip as f32 * self.scale_dpi).round() as i32;
        let mon_w = self.monitor_rect.right - self.monitor_rect.left;
        let x = self.monitor_rect.left + (mon_w - px_w) / 2;
        let y = self.monitor_rect.top + (s.top_offset as f32 * self.scale_dpi).round() as i32;
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                None,
                x,
                y,
                px_w,
                px_h,
                SWP_NOACTIVATE | SWP_NOZORDER | SWP_NOOWNERZORDER,
            );
        }
        self.surface.resize(px_w.max(1) as u32, px_h.max(1) as u32);
        if let Some(ref mut gpu) = self.gpu_blur {
            gpu.set_bounds(RECT {
                left: x,
                top: y,
                right: x + px_w,
                bottom: y + px_h,
            });
            window_watcher::keep_on_top(self.hwnd, Some(gpu.hwnd()), true);
        }
    }

    fn update_backdrop_mode(&mut self) {
        let s = self.settings.borrow().clone();
        let wants_glass = s.material == IslandMaterial::LiquidGlass && !self.hidden && !self.auto_hidden;
        if wants_glass
            && matches!(s.glass_engine, GlassEngine::Auto | GlassEngine::Gpu)
            && !(s.glass_engine == GlassEngine::Auto && self.gpu_blur_probe_failed)
        {
            if self.gpu_blur.is_none() && !self.gpu_blur_tried {
                self.gpu_blur_tried = true;
                let probe_needed = s.gpu_blur_probe.is_none();
                if probe_needed {
                    let mut sm = self.settings.borrow_mut();
                    sm.gpu_blur_probe = Some("started".into());
                    sm.save();
                }
                match GpuBlurBackdrop::new() {
                    Ok(mut gb) => {
                        gb.exclude(self.hwnd);
                        self.gpu_blur = Some(gb);
                        self.apply_window_geometry(true);
                        if probe_needed {
                            let mut sm = self.settings.borrow_mut();
                            sm.gpu_blur_probe = Some("passed".into());
                            sm.save();
                        }
                    }
                    Err(_) => {
                        self.gpu_blur_probe_failed = true;
                        let mut sm = self.settings.borrow_mut();
                        sm.gpu_blur_probe = Some("failed".into());
                        sm.save();
                    }
                }
            }
        }

        let using_gpu = wants_glass
            && self.gpu_blur.is_some()
            && matches!(s.glass_engine, GlassEngine::Auto | GlassEngine::Gpu)
            && !(s.glass_engine == GlassEngine::Auto && self.gpu_blur_probe_failed);
        if let Some(ref mut gb) = self.gpu_blur {
            gb.set_visible(using_gpu);
            if using_gpu {
                window_watcher::keep_on_top(self.hwnd, Some(gb.hwnd()), true);
            }
        }

        // Exclude our window from BitBlt ScreenCapture only when using live ScreenCapture fallback
        let want_excl = wants_glass && !using_gpu && s.glass_engine != GlassEngine::WallpaperCache;
        if want_excl != self.exclude_from_capture {
            self.exclude_from_capture = want_excl;
            unsafe {
                let _ = SetWindowDisplayAffinity(
                    self.hwnd,
                    WINDOW_DISPLAY_AFFINITY(if want_excl { 0x11 } else { 0x00 }),
                );
            }
        }
    }

    fn update_live_info(&self) {
        let s = self.settings.borrow();
        let glass_status = match s.glass_engine {
            GlassEngine::ScreenCapture => "Screen Capture blur active (selected in settings)".to_string(),
            GlassEngine::WallpaperCache => "Wallpaper Cache blur active (zero GPU overhead)".to_string(),
            GlassEngine::Gpu | GlassEngine::Auto => {
                if self.gpu_blur.is_some() {
                    "GPU Liquid Glass active (DirectComposition blur)".to_string()
                } else if self.gpu_blur_probe_failed {
                    "GPU blur unavailable — using Screen Capture fallback".to_string()
                } else {
                    "GPU blur activates when Liquid Glass material is selected".to_string()
                }
            }
        };
        let mut info = self.live_info.borrow_mut();
        info.glass_status = glass_status;
        info.notif_status = self
            .notifications
            .problem
            .clone()
            .unwrap_or_else(|| format!("Mode: {}", self.notifications.mode_text()));
        info.update_state = self.updater.state;
        info.update_version = self.updater.latest.as_ref().map(|u| u.version_str.clone());
        info.update_error = self.updater.error.clone();
    }

    fn update_adaptive_state(&mut self) {
        let mon_w = self.monitor_rect.right - self.monitor_rect.left;
        let check_w = (460.0 * self.scale_dpi).round() as i32;
        let left = self.monitor_rect.left + (mon_w - check_w) / 2;
        let strip_y = self.monitor_rect.top + (56.0 * self.scale_dpi) as i32;
        let behind = window_watcher::is_app_behind(RECT {
            left,
            top: self.monitor_rect.top,
            right: left + check_w,
            bottom: strip_y,
        });
        self.is_app_behind = behind;
        self.is_fullscreen_behind = false;
        let s = self.settings.borrow();
        self.adaptive_target = if !s.adaptive_background {
            1.0
        } else if behind {
            1.0
        } else if self.ctrl.is_expanded && s.solid_when_expanded {
            1.0
        } else {
            s.desktop_opacity.clamp(0.0, 1.0)
        };
        if let Some(ref mut gb) = self.gpu_blur {
            gb.sync_windows();
        }
    }

    fn open_settings(&mut self) {
        if let Some(ref sw) = self.settings_win {
            if unsafe { IsWindow(Some(sw.hwnd)).as_bool() } {
                sw.focus_existing();
                return;
            }
            self.settings_win = None;
        }
        self.update_live_info();
        self.settings_win = SettingsWindow::open(
            self.hwnd,
            self.shared.clone(),
            self.settings.clone(),
            self.live_info.clone(),
        );
    }

    fn begin_typing(&mut self) {
        if self.typing_active {
            return;
        }
        unsafe {
            let fg = GetForegroundWindow();
            if !fg.0.is_null() && fg != self.hwnd {
                self.prev_fg_hwnd = Some(fg);
            }
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, ex & !(WS_EX_NOACTIVATE.0 as isize));
            let _ = SetForegroundWindow(self.hwnd);
        }
        self.typing_active = true;
    }

    fn end_typing(&mut self, restore_focus: bool) {
        if !self.typing_active {
            return;
        }
        self.typing_active = false;
        self.todo_input.focused = false;
        self.note_input.focused = false;
        unsafe {
            let ex = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, ex | (WS_EX_NOACTIVATE.0 as isize));
            if restore_focus {
                if let Some(prev) = self.prev_fg_hwnd.take() {
                    if IsWindow(Some(prev)).as_bool() {
                        let _ = SetForegroundWindow(prev);
                    }
                }
            }
        }
        self.prev_fg_hwnd = None;
    }

    fn enabled_pages(&self) -> Vec<ExpandedPage> {
        let s = self.settings.borrow();
        let mut pages = vec![ExpandedPage::Home];
        if s.notifications_enabled {
            pages.push(ExpandedPage::Notifications);
        }
        if s.calendar_enabled {
            pages.push(ExpandedPage::Calendar);
        }
        if s.todo_enabled {
            pages.push(ExpandedPage::Todo);
        }
        if s.notes_enabled {
            pages.push(ExpandedPage::Notes);
        }
        if s.shelf_enabled {
            pages.push(ExpandedPage::Shelf);
        }
        if s.weather_enabled {
            pages.push(ExpandedPage::Weather);
        }
        pages.push(ExpandedPage::Apps);
        if s.wallpaper_engine_controls {
            pages.push(ExpandedPage::Wallpaper);
        }
        pages
    }

    fn expanded_height(&self) -> f64 {
        let base = match self.current_page {
            ExpandedPage::Home => 196.0,
            ExpandedPage::Notifications => 260.0,
            ExpandedPage::Calendar => 240.0,
            ExpandedPage::Todo => 250.0,
            ExpandedPage::Notes => 240.0,
            ExpandedPage::Shelf => 240.0,
            ExpandedPage::Weather => 240.0,
            ExpandedPage::Apps => 190.0,
            ExpandedPage::Wallpaper => 180.0,
        };
        let extra_ring = if self.ctrl.is_expanded && self.has_ringing() && self.current_page == ExpandedPage::Home {
            34.0
        } else {
            0.0
        };
        let extra_capsule = if self.settings.borrow().show_clock_in_expanded {
            30.0
        } else {
            0.0
        };
        base + extra_ring + extra_capsule
    }

    fn has_ringing(&self) -> bool {
        self.alarm_ringing_label.is_some()
            || self.ctrl.transient() == Some(IslandView::TimerDone)
    }

    fn stop_ringing(&mut self) {
        alarms::stop_alarm_sound();
        self.alarm_ringing_label = None;
        if self.ctrl.transient() == Some(IslandView::TimerDone) {
            self.ctrl.dismiss_transient();
        }
        self.needs_redraw = true;
    }

    fn expand(&mut self) {
        if self.hidden {
            return;
        }
        self.auto_hidden = false;
        self.last_activity_at = Instant::now();
        if self.ctrl.is_expanded {
            return;
        }
        self.ctrl.is_expanded = true;
        self.hover_expand_at = None;
        self.hover_collapse_at = None;
        self.ctrl.dismiss_transient();
        self.update_adaptive_state();
        self.update_backdrop_mode();
        self.needs_redraw = true;
    }

    fn collapse(&mut self) {
        if !self.ctrl.is_expanded {
            return;
        }
        self.ctrl.is_expanded = false;
        self.last_activity_at = Instant::now();
        self.hover_expand_at = None;
        self.hover_collapse_at = None;
        self.end_typing(true);
        self.notes.flush();
        self.update_adaptive_state();
        self.needs_redraw = true;
    }

    fn toggle_hidden(&mut self) {
        self.hidden = !self.hidden;
        if self.hidden {
            self.collapse();
        } else {
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
            }
            window_watcher::keep_on_top(self.hwnd, self.gpu_blur.as_ref().map(|g| g.hwnd()), true);
        }
        self.update_backdrop_mode();
        self.needs_redraw = true;
    }

    fn compute_collapsed_size(&mut self, view: IslandView) -> (f64, f64, f64) {
        let s = self.settings.borrow().clone();
        let is_notch = s.mode == IslandMode::Notch;
        let (w, h) = match view {
            IslandView::Clock => {
                if s.idle_style == IdleStyle::Minimal {
                    (110.0, 26.0)
                } else {
                    let clock_str = self.format_clock_text(&s);
                    let w_str = self.idle_weather_suffix(&s);
                    let full = if w_str.is_empty() {
                        clock_str
                    } else {
                        format!("{clock_str}  {w_str}")
                    };
                    let tw = {
                        let mut sh = self.shared.borrow_mut();
                        if let Some(fmt) = sh.text_format(
                            &s.font_family,
                            13.0,
                            TextWeight::SemiBold,
                            TextAlign::Center,
                            true,
                            false,
                        ) {
                            sh.measure_text(&full, &fmt, 260.0, 30.0).0 as f64
                        } else {
                            64.0
                        }
                    };
                    ((tw + 44.0).max(150.0), 34.0)
                }
            }
            IslandView::Media => (300.0, 36.0),
            IslandView::Timer | IslandView::Stopwatch => (210.0, 36.0),
            IslandView::Volume | IslandView::Brightness | IslandView::Battery | IslandView::TimerDone => (320.0, 44.0),
            IslandView::Info => {
                let text = self
                    .info_banner
                    .as_ref()
                    .map(|b| match &b.detail {
                        Some(d) => format!("{}  {}", b.title, d),
                        None => b.title.clone(),
                    })
                    .unwrap_or_default();
                let tw = {
                    let mut sh = self.shared.borrow_mut();
                    if let Some(fmt) = sh.text_format(
                        &s.font_family,
                        12.5,
                        TextWeight::SemiBold,
                        TextAlign::Left,
                        true,
                        false,
                    ) {
                        sh.measure_text(&text, &fmt, 280.0, 30.0).0 as f64
                    } else {
                        150.0
                    }
                };
                ((tw + 66.0).clamp(230.0, 340.0), 44.0)
            }
            IslandView::Notification => (370.0, 58.0),
        };
        let base_r = if is_notch {
            NOTCH_COMPACT_RADIUS
        } else {
            h * 0.5
        };
        (w, h, base_r * s.corner_roundness.clamp(0.25, 1.5))
    }

    fn format_clock_text(&self, s: &AppSettings) -> String {
        let now = Local::now();
        let time = match (s.clock_format, s.show_seconds) {
            (ClockFormat::TwentyFourHour, true) => now.format("%H:%M:%S").to_string(),
            (ClockFormat::TwentyFourHour, false) => now.format("%H:%M").to_string(),
            (ClockFormat::TwelveHour | ClockFormat::System, true) => {
                now.format("%-I:%M:%S %p").to_string()
            }
            (ClockFormat::TwelveHour | ClockFormat::System, false) => {
                now.format("%-I:%M %p").to_string()
            }
        };
        if s.show_date_when_idle {
            format!("{} · {}", now.format("%a %d"), time)
        } else {
            time
        }
    }

    fn idle_weather_suffix(&self, s: &AppSettings) -> String {
        if !s.weather_enabled || !s.weather_in_idle_pill {
            return String::new();
        }
        let Some(ref rep) = self.weather.current else {
            return String::new();
        };
        let unit = if rep.fahrenheit { "F" } else { "C" };
        format!("{}°{unit}", rep.temperature.round() as i32)
    }

    fn active_accent(&self) -> Rgb {
        let s = self.settings.borrow();
        match s.accent_source {
            AccentSource::Monochrome => Rgb::WHITE,
            AccentSource::Custom => {
                color_tools::parse_hex_color(&s.custom_accent).unwrap_or(BLUE)
            }
            AccentSource::MediaApp => self
                .media
                .current()
                .map(|m| m.accent)
                .unwrap_or(BLUE),
            AccentSource::Wallpaper => self
                .wallpaper
                .theme
                .as_ref()
                .and_then(|t| t.accent)
                .unwrap_or(BLUE),
            AccentSource::Auto => {
                if let Some(m) = self.media.current() {
                    if m.is_playing || m.art.is_some() {
                        if let Some(ref art) = m.art {
                            if let Some(c) = color_tools::vibrant_from_bgra(
                                &art.still.pixels,
                                art.still.width,
                                art.still.height,
                            ) {
                                return c;
                            }
                        }
                        return m.accent;
                    }
                }
                self.wallpaper
                    .theme
                    .as_ref()
                    .and_then(|t| t.accent)
                    .unwrap_or(BLUE)
            }
        }
    }

    fn show_info_alert(&mut self, glyph: &'static str, color: Rgb, title: String, detail: Option<String>, priority: i32, dur_secs: f64) {
        self.info_banner = Some(InfoBanner { glyph, color, title, detail });
        self.ctrl.show_transient(
            IslandView::Info,
            priority,
            Duration::from_secs_f64(dur_secs.clamp(0.5, 15.0)),
        );
        self.needs_redraw = true;
    }

    fn tick(&mut self) {
        let now = Instant::now();
        let dt = now.duration_since(self.last_frame_at).as_secs_f64().clamp(0.001, 0.05);
        self.last_frame_at = now;

        // Poll services
        if WindowEventWatcher::take_pending() {
            self.update_adaptive_state();
            if self.is_app_behind {
                window_watcher::keep_on_top(self.hwnd, self.gpu_blur.as_ref().map(|g| g.hwnd()), true);
            }
            self.needs_redraw = true;
        }

        if let Some((alert, pct)) = self.battery.poll() {
            let s = self.settings.borrow().clone();
            let prio = if matches!(alert, BatteryAlert::Low | BatteryAlert::Critical) {
                TransientPriority::LOW_BATTERY
            } else {
                TransientPriority::BATTERY
            };
            self.battery_banner = Some((alert, pct));
            self.ctrl.show_transient(
                IslandView::Battery,
                prio,
                Duration::from_secs_f64(s.alert_seconds),
            );
            self.needs_redraw = true;
        }

        let (m_changed, t_changed) = self.media.poll();
        if m_changed || t_changed {
            let playing = self.media.current().is_some_and(|m| m.is_playing);
            self.ctrl.media_playing = playing;
            let s = self.settings.borrow().clone();
            if let Some(m) = self.media.current() {
                self.motion_art
                    .update(s.motion_artwork && s.show_art_banner, &m.artist, &m.album, &m.title);
                self.motion_art.set_playing(m.is_playing);
            } else {
                self.motion_art.update(false, "", "", "");
            }
            if s.mute_wallpaper_during_media && self.wallpaper.is_running {
                if playing && !self.wallpaper.is_muted {
                    let _ = self.wallpaper.toggle_mute();
                } else if !playing && self.wallpaper.is_muted {
                    let _ = self.wallpaper.toggle_mute();
                }
            }
            self.needs_redraw = true;
        }

        if self.motion_art.poll_ready() {
            self.needs_redraw = true;
        }

        if self.privacy.poll().is_some() {
            self.needs_redraw = true;
        }

        if self.timer.poll_finished() {
            self.ctrl.timer_active = false;
            alarms::play_alarm_loop();
            self.ctrl.show_transient(
                IslandView::TimerDone,
                TransientPriority::TIMER_DONE,
                Duration::from_secs(30),
            );
            self.needs_redraw = true;
        } else {
            self.ctrl.timer_active = self.timer.is_active;
        }
        self.ctrl.stopwatch_active = self.stopwatch.is_active;

        {
            let mut s = self.settings.borrow_mut();
            if let Some(alarm) = self.alarms.check(&mut s) {
                drop(s);
                alarms::play_alarm_loop();
                self.alarm_ringing_label = Some(if alarm.label.is_empty() {
                    format!("Alarm {}", alarm.time)
                } else {
                    alarm.label
                });
                self.ctrl.show_transient(
                    IslandView::TimerDone,
                    TransientPriority::ALARM,
                    Duration::from_secs(45),
                );
                self.needs_redraw = true;
            }
        }

        let alert_sec = self.settings.borrow().alert_seconds;
        let show_status = self.settings.borrow().status_alerts;
        for ch in self.status.poll(now) {
            if !show_status {
                continue;
            }
            let (g, c, t) = match ch.kind {
                StatusKind::MicMuted => ("\u{EC54}", RED, "Microphone muted"),
                StatusKind::MicUnmuted => ("\u{E720}", GREEN, "Microphone unmuted"),
                StatusKind::EnergySaverOn => ("\u{EBB6}", ORANGE, "Battery Saver on"),
                StatusKind::EnergySaverOff => ("\u{E83E}", GREEN, "Battery Saver off"),
                StatusKind::WifiConnected => ("\u{E701}", BLUE, "Wi-Fi connected"),
                StatusKind::WifiDisconnected => ("\u{E871}", ORANGE, "Wi-Fi disconnected"),
                StatusKind::VpnConnected => ("\u{E705}", CYAN, "VPN connected"),
                StatusKind::VpnDisconnected => ("\u{E705}", ORANGE, "VPN disconnected"),
                StatusKind::Offline => ("\u{E871}", RED, "No internet"),
            };
            self.show_info_alert(g, c, t.to_string(), ch.detail, TransientPriority::DEVICE, alert_sec);
        }

        if let Some(ce) = self.clipboard.poll_settled(now) {
            if self.settings.borrow().copy_alerts {
                let label = match ce.kind {
                    ClipboardKind::Text => "Copied text",
                    ClipboardKind::Image => "Copied image",
                    ClipboardKind::Files => "Copied files",
                    ClipboardKind::Other => "Copied",
                };
                self.show_info_alert(
                    "\u{E8C8}",
                    CYAN,
                    label.to_string(),
                    ce.preview,
                    TransientPriority::CLIPBOARD,
                    alert_sec,
                );
            }
        }

        if self.settings.borrow().device_alerts {
            for ev in self.devices.poll_events() {
                let g = match ev.kind {
                    DeviceKind::Headphones => "\u{E7F6}",
                    DeviceKind::Speaker => "\u{E767}",
                    DeviceKind::Mouse => "\u{E962}",
                    DeviceKind::Keyboard => "\u{E765}",
                    DeviceKind::GameController => "\u{E7FC}",
                    DeviceKind::Phone => "\u{E8EA}",
                    DeviceKind::Storage => "\u{E88E}",
                    DeviceKind::Monitor => "\u{E7F4}",
                    DeviceKind::Camera => "\u{E714}",
                    DeviceKind::Other => "\u{E839}",
                };
                let verb = if ev.connected { "Connected" } else { "Disconnected" };
                let detail = match (ev.connected, ev.battery) {
                    (true, Some(b)) => Some(format!("{verb} · {b}%")),
                    _ => Some(verb.to_string()),
                };
                self.show_info_alert(
                    g,
                    if ev.connected { GREEN } else { ORANGE },
                    ev.name,
                    detail,
                    TransientPriority::DEVICE,
                    alert_sec,
                );
            }
        }

        self.notes.poll_save(now);

        if self.settings.borrow().calendar_enabled {
            let mut rem_min = self.settings.borrow().calendar_reminder_minutes;
            let (cal_upd, rem) = self.calendar.poll(now, &self.settings.borrow());
            if cal_upd {
                self.needs_redraw = true;
            }
            if let Some(item) = rem {
                rem_min = rem_min.max(1);
                self.show_info_alert(
                    "\u{E787}",
                    BLUE,
                    item.title,
                    Some(format!("Starts in {rem_min} min")),
                    TransientPriority::CALENDAR,
                    alert_sec.max(5.0),
                );
            }
        }

        if self.settings.borrow().notifications_enabled {
            let notif_dur = self.settings.borrow().notification_seconds;
            let (n_chg, arrived) = self.notifications.poll(now);
            if n_chg {
                self.needs_redraw = true;
            }
            if let Some(n) = arrived.into_iter().last() {
                self.active_notif_banner = Some(n);
                self.ctrl.show_transient(
                    IslandView::Notification,
                    TransientPriority::NOTIFICATION,
                    Duration::from_secs_f64(notif_dur),
                );
                self.needs_redraw = true;
            }
        }

        if self.settings.borrow().weather_enabled {
            if self.weather.poll(now, &mut self.settings.borrow_mut()) {
                self.needs_redraw = true;
            }
        }

        if now.duration_since(self.last_wallpaper_poll) >= Duration::from_secs(2) {
            self.last_wallpaper_poll = now;
            if self.settings.borrow().wallpaper_engine_controls
                || self.settings.borrow().accent_source == AccentSource::Wallpaper
            {
                if self.wallpaper.poll() {
                    self.needs_redraw = true;
                }
            }
        }

        {
            let mut s = self.settings.borrow_mut();
            if self.updater.poll(&mut s) {
                drop(s);
                self.update_live_info();
                if let Some(ref sw) = self.settings_win {
                    sw.invalidate();
                }
            }
        }

        if self.ctrl.expire_if_due(now) {
            self.needs_redraw = true;
        }

        // Hover timers, leave polling & OS-level WS_EX_TRANSPARENT click-through sync
        let mut near_top_zone = false;
        {
            let mut pt = POINT::default();
            if unsafe { GetCursorPos(&mut pt) }.is_ok() {
                let mon_cx = (self.monitor_rect.left + self.monitor_rect.right) / 2;
                let top_h = ((140.0 + self.settings.borrow().top_offset.max(0.0) as f32) * self.scale_dpi) as i32;
                near_top_zone = (pt.x - mon_cx).abs() <= (360.0 * self.scale_dpi) as i32
                    && pt.y >= self.monitor_rect.top
                    && pt.y <= self.monitor_rect.top + top_h;

                let mut wr = RECT::default();
                unsafe {
                    let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(
                        self.hwnd, &mut wr,
                    );
                }
                let lx = (pt.x - wr.left) as f32 / self.scale_dpi;
                let ly = (pt.y - wr.top) as f32 / self.scale_dpi;
                let in_target = self.point_in_interactive_region(lx, ly);

                self.sync_click_through(in_target);

                if in_target {
                    self.last_activity_at = now;
                    if !self.pointer_inside {
                        self.pointer_inside = true;
                        self.hover_collapse_at = None;
                        let s = self.settings.borrow();
                        if !self.ctrl.is_expanded && s.expand_on_hover && self.hover_expand_at.is_none() {
                            self.hover_expand_at = Some(now + Duration::from_millis(s.hover_delay_ms.max(0) as u64));
                        }
                    }
                } else if self.drag_volume.is_none() && self.drag_seek.is_none() {
                    self.pointer_inside = false;
                    self.hover_expand_at = None;
                    if self.ctrl.is_expanded && !self.typing_active && self.hover_collapse_at.is_none() {
                        let ms = self.settings.borrow().collapse_delay_ms.max(0) as u64;
                        self.hover_collapse_at = Some(now + Duration::from_millis(ms));
                    }
                }
            }
        }
        if let Some(t) = self.hover_expand_at {
            if now >= t && self.pointer_inside {
                self.hover_expand_at = None;
                self.expand();
            }
        }
        if let Some(t) = self.hover_collapse_at {
            if now >= t && !self.pointer_inside {
                self.hover_collapse_at = None;
                self.collapse();
            }
        }

        // Equalizer step
        let media_playing = self.ctrl.media_playing;
        if media_playing {
            let s = self.settings.borrow().clone();
            let (l, r) = if s.real_waveform {
                self.audio_meter.read()
            } else {
                (0.0, 0.0)
            };
            let db_map = |v: f32| -> f32 {
                if v <= 0.0001 {
                    return 0.0;
                }
                let db = 20.0 * v.log10();
                ((db + 48.0) / 48.0).clamp(0.0, 1.0)
            };
            let nl = db_map(l);
            let nr = db_map(r);
            let t = now.elapsed().as_secs_f32() + 10.0;
            let targets = [nl, 0.6 * nl + 0.4 * nr, 0.4 * nl + 0.6 * nr, nr];
            for i in 0..4 {
                let tgt = if nl < 0.01 && nr < 0.01 {
                    0.18 + 0.14 * (t * (4.0 + i as f32 * 1.4) + i as f32 * 1.2).sin().abs()
                } else {
                    let wobble = 0.82 + 0.18 * (t * (7.3 + 2.9 * i as f32) + i as f32 * 1.7).sin();
                    (targets[i] * wobble).clamp(0.12, 1.0)
                };
                if tgt > self.eq_bars[i] {
                    self.eq_bars[i] += (tgt - self.eq_bars[i]) * 0.65;
                } else {
                    let decay = 0.18 + 0.05 * i as f32;
                    self.eq_bars[i] += (tgt - self.eq_bars[i]) * decay;
                }
            }
            self.needs_redraw = true;
        }

        // Animation targets & spring step
        let s = self.settings.borrow().clone();
        if self.auto_hidden && !self.ctrl.is_expanded && !self.hidden {
            let mut pt = POINT::default();
            unsafe {
                if GetCursorPos(&mut pt).is_ok() {
                    let mon_cx = (self.monitor_rect.left + self.monitor_rect.right) / 2;
                    let zone_half = (135.0 * self.scale_dpi) as i32;
                    let zone_h = ((16.0 + s.top_offset.max(0.0) as f32) * self.scale_dpi) as i32;
                    if (pt.x - mon_cx).abs() <= zone_half && pt.y >= self.monitor_rect.top && pt.y <= self.monitor_rect.top + zone_h {
                        self.auto_hidden = false;
                        self.last_activity_at = now;
                        self.update_backdrop_mode();
                        self.needs_redraw = true;
                    }
                }
            }
        }
        let view_now = self.ctrl.current_view();
        if !s.auto_hide_idle || self.ctrl.is_expanded || view_now != IslandView::Clock || self.hidden || self.pointer_inside {
            if view_now != IslandView::Clock || self.ctrl.is_expanded || self.pointer_inside {
                self.last_activity_at = now;
            }
            if self.auto_hidden {
                self.auto_hidden = false;
                self.update_backdrop_mode();
                self.needs_redraw = true;
            }
        } else if !self.auto_hidden
            && now.duration_since(self.last_activity_at) >= Duration::from_millis(s.auto_hide_delay_ms.max(300) as u64)
        {
            self.auto_hidden = true;
            self.update_backdrop_mode();
            self.needs_redraw = true;
        }

        let stiffness = BASE_STIFFNESS * s.animation_speed.max(0.25);
        let damping = (2.0 * stiffness.sqrt()) * (1.0 - s.bounciness * 0.55).max(0.2);
        for sp in [&mut self.spring_w, &mut self.spring_h, &mut self.spring_r, &mut self.spring_notch] {
            sp.stiffness = stiffness;
            sp.damping = damping;
        }
        self.spring_expand.stiffness = stiffness * 0.95;
        self.spring_expand.damping = damping * 0.88;
        self.spring_expand.target = if self.ctrl.is_expanded { 1.0 } else { 0.0 };

        let is_notch = s.mode == IslandMode::Notch;
        if self.hidden {
            self.spring_w.target = 0.0;
            self.spring_h.target = 0.0;
            self.spring_r.target = 0.0;
            self.spring_notch.target = if is_notch { 1.0 } else { 0.0 };
        } else if self.auto_hidden && !self.ctrl.is_expanded {
            self.spring_w.target = 76.0;
            self.spring_h.target = 4.0;
            self.spring_r.target = 2.0;
            self.spring_notch.target = if is_notch { 1.0 } else { 0.0 };
        } else if self.ctrl.is_expanded {
            self.spring_w.target = self.expanded_width(&s);
            self.spring_h.target = self.expanded_height();
            self.spring_r.target = (if is_notch {
                NOTCH_EXP_RADIUS
            } else {
                ISLAND_EXP_RADIUS
            }) * s.corner_roundness.clamp(0.25, 1.5);
            self.spring_notch.target = if is_notch { 1.0 } else { 0.0 };
        } else {
            let (cw, ch, cr) = self.compute_collapsed_size(view_now);
            self.spring_w.target = cw;
            self.spring_h.target = ch;
            self.spring_r.target = cr;
            self.spring_notch.target = if is_notch { 1.0 } else { 0.0 };
        }

        let mut animating = !self.spring_w.is_settled()
            || !self.spring_h.is_settled()
            || !self.spring_r.is_settled()
            || !self.spring_notch.is_settled()
            || !self.spring_expand.is_settled()
            || (self.adaptive_opacity - self.adaptive_target).abs() > 0.005;

        self.spring_w.step(dt);
        self.spring_h.step(dt);
        self.spring_r.step(dt);
        self.spring_notch.step(dt);
        self.spring_expand.step(dt);
        self.adaptive_opacity += (self.adaptive_target - self.adaptive_opacity) * (dt * 14.0).clamp(0.0, 1.0);

        if self.motion_art.is_ready() && self.ctrl.media_playing && s.motion_artwork {
            if self.motion_art.step_frame(now).is_some() {
                animating = true;
            }
        }
        if self.media.current().and_then(|m| m.art.as_ref()).is_some_and(|a| a.is_animated()) {
            animating = true;
        }
        if self.timer.is_active || self.stopwatch.is_running || self.typing_active {
            animating = true;
        }
        if !self.ctrl.is_expanded && self.ctrl.current_view() == IslandView::Clock {
            let now_dt = Local::now();
            let clk_key = if s.show_seconds {
                now_dt.num_seconds_from_midnight()
            } else {
                now_dt.hour() * 60 + now_dt.minute()
            };
            if clk_key != self.last_clock_key {
                self.last_clock_key = clk_key;
                self.needs_redraw = true;
            }
        }

        self.apply_window_geometry(false);

        let want_ms = if animating || near_top_zone { 8 } else { 16 };
        if want_ms != self.tick_interval_ms {
            self.tick_interval_ms = want_ms;
            unsafe {
                let _ = SetTimer(Some(self.hwnd), TICK_TIMER_ID, want_ms, None);
            }
        }

        if self.needs_redraw || animating {
            self.needs_redraw = false;
            self.paint(now);
        }
    }

    fn paint(&mut self, now: Instant) {
        if self.hidden && self.spring_h.value < 1.0 {
            if let Some(ref mut gb) = self.gpu_blur {
                gb.set_visible(false);
            }
            unsafe {
                let _ = ShowWindow(self.hwnd, SW_HIDE);
            }
            return;
        }

        let s = self.settings.borrow().clone();
        let w = self.spring_w.value.max(1.0);
        let h = self.spring_h.value.max(1.0);
        let r = self.spring_r.value.clamp(0.0, (w.min(h)) * 0.5);
        let notch_t = self.spring_notch.value.clamp(0.0, 1.0);
        let scale = s.island_scale.clamp(0.7, 1.4) as f32;
        let top = crate::ui::d2d::pill_top(notch_t, ISLAND_TOP_MARGIN);

        // Compute visual bounding rect for hit testing (account for IslandScale around top-center)
        let left_dip = (self.base_w_dip - w) * 0.5;
        let cx_win = (self.base_w_dip * 0.5) as f32;
        let cy_win = top as f32;
        let s_f = scale;
        let map_x = |lx: f64| cx_win + ((lx as f32 - cx_win) * s_f);
        let map_y = |ly: f64| cy_win + ((ly as f32 - cy_win) * s_f);

        self.pill_bounds = D2D_RECT_F {
            left: map_x(left_dip),
            top: map_y(top),
            right: map_x(left_dip + w),
            bottom: map_y(top + h),
        };

        // Update GPU backdrop shape before drawing overlay
        let using_gpu = !self.auto_hidden
            && s.material == IslandMaterial::LiquidGlass
            && self.gpu_blur.is_some()
            && matches!(s.glass_engine, GlassEngine::Auto | GlassEngine::Gpu)
            && !(s.glass_engine == GlassEngine::Auto && self.gpu_blur_probe_failed);
        let using_wp_cache = !self.auto_hidden
            && s.material == IslandMaterial::LiquidGlass
            && !using_gpu
            && s.glass_engine == GlassEngine::WallpaperCache;

        if using_wp_cache {
            self.surface.ensure_wallpaper_blur((s.glass_blur as f32) * MAX_GLASS_BLUR);
        }

        let mut wr_screen = RECT::default();
        if using_wp_cache || (s.material == IslandMaterial::LiquidGlass && !using_gpu) {
            unsafe {
                let _ = windows::Win32::UI::WindowsAndMessaging::GetWindowRect(self.hwnd, &mut wr_screen);
            }
        }
        let screen_pill_rect = RECT {
            left: wr_screen.left + (self.pill_bounds.left * self.scale_dpi) as i32,
            top: wr_screen.top + (self.pill_bounds.top * self.scale_dpi) as i32,
            right: wr_screen.left + (self.pill_bounds.right * self.scale_dpi).ceil() as i32,
            bottom: wr_screen.top + (self.pill_bounds.bottom * self.scale_dpi).ceil() as i32,
        };

        if using_gpu {
            let extra = (r * crate::ui::d2d::morph_square(notch_t)) as f32 * s_f;
            let bx = self.pill_bounds.left * self.scale_dpi;
            let by = (self.pill_bounds.top * self.scale_dpi) - extra * self.scale_dpi;
            let bw = (self.pill_bounds.right - self.pill_bounds.left) * self.scale_dpi;
            let bh = (self.pill_bounds.bottom - self.pill_bounds.top) * self.scale_dpi + extra * self.scale_dpi;
            let br = (r as f32) * s_f * self.scale_dpi;
            if let Some(ref mut gb) = self.gpu_blur {
                gb.set_shape(
                    bx,
                    by,
                    bw,
                    bh,
                    br,
                    (s.glass_blur as f32) * MAX_GLASS_BLUR,
                    self.adaptive_opacity as f32,
                );
            }
        }

        // Capture background BEFORE BeginDraw if ScreenCapture Liquid Glass is active
        let capture_pixels = if !self.auto_hidden
            && s.material == IslandMaterial::LiquidGlass
            && !using_gpu
            && !using_wp_cache
        {
            let cx = screen_pill_rect.left;
            let cy = screen_pill_rect.top;
            let cw = screen_pill_rect.right - screen_pill_rect.left;
            let ch = screen_pill_rect.bottom - screen_pill_rect.top;
            self.capture
                .capture(cx, cy, cw, ch)
                .map(|sl| (sl.to_vec(), cw as u32, ch as u32))
        } else {
            None
        };

        let eff_dpi = 96.0 * self.scale_dpi;
        if !self.surface.begin_draw(eff_dpi) {
            return;
        }

        self.hits.clear();
        self.scrollable_area = None;
        let dc = self.surface.dc.clone();
        let shared_rc = self.shared.clone();
        let mut sh = shared_rc.borrow_mut();

        let accent = self.active_accent();

        // Build island geometry in unscaled base_w space, apply island_scale matrix around (cx_win, cy_win)
        let geom = build_island_geometry(
            &sh.d2d_factory,
            self.base_w_dip,
            w,
            h,
            r,
            notch_t,
            s.corner_roundness,
            ISLAND_TOP_MARGIN,
        );

        let mat = Matrix3x2::translation(-cx_win, -cy_win)
            * Matrix3x2::scale(s_f, s_f)
            * Matrix3x2::translation(cx_win, cy_win);
        unsafe {
            dc.SetTransform(&mat);
        }

        let vis_alpha = if self.auto_hidden && !self.ctrl.is_expanded {
            0.04
        } else {
            self.adaptive_opacity
        };

        if let Some(ref g) = geom {
            // Optional shadow under pill
            if s.shadow_strength > 0.01 && !self.auto_hidden {
                unsafe {
                    if let Some(sh_b) = solid_brush(
                        &dc,
                        D2D1_COLOR_F {
                            r: 0.0,
                            g: 0.0,
                            b: 0.0,
                            a: (0.45 * s.shadow_strength * vis_alpha) as f32,
                        },
                    ) {
                        dc.DrawGeometry(g, &sh_b, 4.0, None);
                    }
                }
            }

            // Fill clipped interior
            let fill_alpha = match s.material {
                IslandMaterial::Opaque => 1.0 * vis_alpha,
                IslandMaterial::Translucent => s.background_opacity * vis_alpha,
                IslandMaterial::LiquidGlass => s.glass_tint * vis_alpha,
            } as f32;

            unsafe {
                if let Some(lyr) = dc.CreateLayer(None).ok() {
                    let lp = D2D1_LAYER_PARAMETERS1 {
                        contentBounds: D2D_RECT_F {
                            left: left_dip as f32 - 16.0,
                            top: top as f32,
                            right: (left_dip + w) as f32 + 16.0,
                            bottom: (top + h) as f32 + 2.0,
                        },
                        geometricMask: std::mem::ManuallyDrop::new(Some(g.clone())),
                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                        maskTransform: Matrix3x2::identity(),
                        opacity: 1.0,
                        ..Default::default()
                    };
                    dc.PushLayer(&lp, &lyr);
                    drop(std::mem::ManuallyDrop::into_inner(lp.geometricMask));

                    let pill_dip_rect = D2D_RECT_F {
                        left: left_dip as f32,
                        top: top as f32,
                        right: (left_dip + w) as f32,
                        bottom: (top + h) as f32,
                    };

                    // Cached wallpaper blur or Screen Capture blur layer inside geometry
                    if using_wp_cache {
                        self.surface.draw_wallpaper_blurred(
                            screen_pill_rect,
                            self.monitor_rect,
                            pill_dip_rect,
                            vis_alpha as f32,
                        );
                    } else if let Some((ref px, pw, ph)) = capture_pixels {
                        self.surface.draw_capture_blurred(
                            px,
                            pw,
                            ph,
                            pill_dip_rect,
                            (s.glass_blur as f32) * MAX_GLASS_BLUR,
                            vis_alpha as f32,
                        );
                    }

                    // Base surface tint (Material Tonal vs Classic Obsidian Black vs Frosted Edge)
                    let base_rgb = match s.surface_style {
                        SurfaceStyle::MaterialTonal => Rgb::new(20, 22, 29),
                        SurfaceStyle::ClassicBlack | SurfaceStyle::FrostedEdge => Rgb::BLACK,
                    };
                    if let Some(bg_b) = solid_brush(
                        &dc,
                        d2d_color(base_rgb, fill_alpha),
                    ) {
                        dc.FillGeometry(g, &bg_b, None);
                    }

                    // Accent wash (Material gradient or flat tint)
                    let tint_strength = (s.background_tint * vis_alpha) as f32;
                    if s.gradient_accent && (self.ctrl.is_expanded || self.ctrl.media_playing || tint_strength > 0.01) {
                        let a_top = (0.14 + tint_strength * 0.60).min(0.45);
                        if let Some(gb) = make_linear_gradient(
                            &dc,
                            Vector2 { X: left_dip as f32, Y: top as f32 },
                            Vector2 { X: (left_dip + w) as f32, Y: (top + h) as f32 },
                            &[
                                (0.0, d2d_color(accent, a_top * (vis_alpha as f32))),
                                (0.55, d2d_color(accent, (a_top * 0.25) * (vis_alpha as f32))),
                                (1.0, d2d_color(accent, 0.0)),
                            ],
                        ) {
                            dc.FillGeometry(g, &gb, None);
                        }
                    } else if s.background_tint > 0.01 && (self.ctrl.is_expanded || self.ctrl.media_playing) {
                        if let Some(tb) = solid_brush(
                            &dc,
                            d2d_color(accent, (s.background_tint * 0.45 * vis_alpha) as f32),
                        ) {
                            dc.FillGeometry(g, &tb, None);
                        }
                    }

                    // Glass specular highlight (Liquid Glass or Frosted Edge)
                    if (s.material == IslandMaterial::LiquidGlass || s.surface_style == SurfaceStyle::FrostedEdge)
                        && (s.glass_shine > 0.01 || s.surface_style == SurfaceStyle::FrostedEdge)
                    {
                        let shine_str = if s.material == IslandMaterial::LiquidGlass {
                            s.glass_shine.max(0.15)
                        } else {
                            0.25
                        };
                        if let Some(shine_b) = make_linear_gradient(
                            &dc,
                            Vector2 { X: left_dip as f32, Y: top as f32 },
                            Vector2 { X: (left_dip + w * 0.45) as f32, Y: (top + h) as f32 },
                            &[
                                (0.0, d2d_color(Rgb::WHITE, (shine_str * 0.42 * vis_alpha) as f32)),
                                (0.4, d2d_color(Rgb::WHITE, (shine_str * 0.08 * vis_alpha) as f32)),
                                (1.0, d2d_color(Rgb::WHITE, 0.0)),
                            ],
                        ) {
                            dc.FillGeometry(g, &shine_b, None);
                        }
                    }

                    // Drop-file highlight
                    if self.shelf_drop_hover {
                        if let Some(db) = solid_brush(&dc, d2d_color(BLUE, 0.28)) {
                            dc.FillGeometry(g, &db, None);
                        }
                    }

                    // Draw content inside clipped island bounds (hidden when tucked away in auto_hidden)
                    if !(self.auto_hidden && !self.ctrl.is_expanded) {
                        let box_rect = pill_dip_rect;
                        if self.ctrl.is_expanded {
                            let exp_t = self.spring_expand.value as f32;
                            let fade = exp_t.clamp(0.0, 1.0);
                            if fade > 0.02 {
                                if let Ok(c_lyr) = dc.CreateLayer(None) {
                                    let c_lp = D2D1_LAYER_PARAMETERS1 {
                                        contentBounds: box_rect,
                                        maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                        maskTransform: Matrix3x2::identity(),
                                        opacity: fade,
                                        ..Default::default()
                                    };
                                    dc.PushLayer(&c_lp, &c_lyr);
                                    let cx_b = (box_rect.left + box_rect.right) * 0.5;
                                    let cy_b = box_rect.top + 16.0;
                                    let c_scale = (0.93 + 0.07 * exp_t).clamp(0.88, 1.06);
                                    let slide_y = (1.0 - exp_t) * -10.0;
                                    let c_mat = Matrix3x2::translation(-cx_b, -cy_b)
                                        * Matrix3x2::scale(c_scale, c_scale)
                                        * Matrix3x2::translation(cx_b, cy_b + slide_y)
                                        * mat;
                                    dc.SetTransform(&c_mat);
                                    self.draw_expanded(&dc, &mut sh, box_rect, accent, &s, now);
                                    dc.SetTransform(&mat);
                                    dc.PopLayer();
                                } else {
                                    self.draw_expanded(&dc, &mut sh, box_rect, accent, &s, now);
                                }
                            }
                        } else {
                            self.draw_collapsed(&dc, &mut sh, box_rect, accent, &s, now);
                        }
                    }

                    dc.PopLayer();
                }
            }

            // Outline stroke
            if s.outline_width > 0.05 && s.outline_opacity > 0.01 && !self.auto_hidden {
                unsafe {
                    let outline_col = if s.surface_style == SurfaceStyle::FrostedEdge {
                        accent
                    } else {
                        Rgb::WHITE
                    };
                    if let Some(ob) = solid_brush(
                        &dc,
                        d2d_color(outline_col, (s.outline_opacity * vis_alpha) as f32),
                    ) {
                        dc.DrawGeometry(g, &ob, s.outline_width as f32, None);
                    }
                }
            }
        }

        // Second activity bubble & Privacy dot outside main pill
        self.bubble_bounds = None;
        if !self.ctrl.is_expanded && !self.hidden {
            let mut right_edge = (left_dip + w) as f32;
            if s.show_second_activity {
                if let Some(sec) = self.ctrl.secondary_view() {
                    let bsize = h.max(26.0) as f32;
                    let bx = right_edge + 7.0;
                    let by = top as f32 + ((h as f32 - bsize) * 0.5);
                    let br = D2D_RECT_F { left: bx, top: by, right: bx + bsize, bottom: by + bsize };
                    unsafe {
                        if let Some(bb) = solid_brush(&dc, D2D1_COLOR_F { r: 0.0, g: 0.0, b: 0.0, a: (0.9 * self.adaptive_opacity) as f32 }) {
                            dc.FillRoundedRectangle(
                                &D2D1_ROUNDED_RECT { rect: br, radiusX: bsize * 0.5, radiusY: bsize * 0.5 },
                                &bb,
                            );
                        }
                    }
                    if sec == IslandView::Media {
                        if let Some(m) = self.media.current() {
                            if let Some(ref art) = m.art {
                                let still = Arc::new(art.still.clone());
                                if let Some(bmp) = self.surface.bitmap_for_frame(&still) {
                                    unsafe {
                                        let inset = D2D_RECT_F { left: bx + 4.0, top: by + 4.0, right: bx + bsize - 4.0, bottom: by + bsize - 4.0 };
                                        ID2D1RenderTarget::DrawBitmap(&dc, &bmp, Some(&inset), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                                    }
                                }
                            } else {
                                draw_glyph(&dc, &mut sh, "\u{E8D6}", br, 13.0, d2d_color(accent, 1.0), false);
                            }
                        }
                    } else {
                        let col = if sec == IslandView::Timer { ORANGE } else { CYAN };
                        draw_glyph(&dc, &mut sh, "\u{E916}", br, 13.0, d2d_color(col, 1.0), false);
                    }
                    self.push_hit(br, HitAct::SecondBubbleClick);
                    self.bubble_bounds = Some(D2D_RECT_F {
                        left: map_x(bx as f64),
                        top: map_y(by as f64),
                        right: map_x((bx + bsize) as f64),
                        bottom: map_y((by + bsize) as f64),
                    });
                    right_edge = bx + bsize;
                }
            }

            if s.privacy_indicator {
                let pr = self.privacy.current();
                if pr.camera_in_use() || pr.mic_in_use() {
                    let dot_col = if pr.camera_in_use() { GREEN } else { ORANGE };
                    let dx = right_edge + 10.5;
                    let dy = top as f32 + (h as f32) * 0.5;
                    unsafe {
                        if let Some(db) = solid_brush(&dc, d2d_color(dot_col, 1.0)) {
                            dc.FillEllipse(
                                &D2D1_ELLIPSE {
                                    point: Vector2 { X: dx, Y: dy },
                                    radiusX: 3.5,
                                    radiusY: 3.5,
                                },
                                &db,
                            );
                        }
                    }
                }
            }
        }

        unsafe {
            dc.SetTransform(&Matrix3x2::identity());
        }

        // Convert HitBoxes from unscaled D2D coords to window DIPs for pointer hit testing
        for hb in &mut self.hits {
            hb.rect.left = cx_win + (hb.rect.left - cx_win) * s_f;
            hb.rect.top = cy_win + (hb.rect.top - cy_win) * s_f;
            hb.rect.right = cx_win + (hb.rect.right - cx_win) * s_f;
            hb.rect.bottom = cy_win + (hb.rect.bottom - cy_win) * s_f;
        }

        drop(sh);
        self.surface.end_draw(&shared_rc.borrow());
    }

    fn push_hit(&mut self, rect: D2D_RECT_F, act: HitAct) {
        let id = self.hits.len() + 1;
        self.hits.push(HitBox { id, rect, act });
    }

    fn draw_collapsed(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &mut D2dShared,
        rect: D2D_RECT_F,
        accent: Rgb,
        s: &AppSettings,
        now: Instant,
    ) {
        let white = d2d_color(Rgb::WHITE, 0.96);
        let sec = d2d_color(Rgb::WHITE, 0.6);
        let shadow = s.text_shadow;
        let view = self.ctrl.current_view();

        match view {
            IslandView::Clock => {
                if s.idle_style == IdleStyle::Minimal {
                    if let Some(fmt) = sh.text_format(&s.font_family, 11.5, TextWeight::SemiBold, TextAlign::Center, true, false) {
                        draw_text_fmt(dc, sh, &self.format_clock_text(s), &fmt, rect, sec, true, shadow);
                    }
                } else {
                    let clock = self.format_clock_text(s);
                    let wx = self.idle_weather_suffix(s);
                    let txt = if wx.is_empty() { clock } else { format!("{clock}  {wx}") };
                    if let Some(fmt) = sh.text_format(&s.font_family, 13.0, TextWeight::SemiBold, TextAlign::Center, true, false) {
                        draw_text_fmt(dc, sh, &txt, &fmt, rect, white, true, shadow);
                    }
                }
                self.push_hit(rect, HitAct::PillClick);
            }
            IslandView::Media => {
                let art_r = D2D_RECT_F {
                    left: rect.left + 8.0,
                    top: rect.top + 6.0,
                    right: rect.left + 32.0,
                    bottom: rect.top + 30.0,
                };
                self.draw_media_art_box(dc, sh, art_r, 6.0, s.motion_artwork, now);
                if s.click_opens_media_app {
                    self.push_hit(art_r, HitAct::MediaArtClick);
                }
                let title = self
                    .media
                    .current()
                    .map(|m| if m.title.is_empty() { m.app_name.clone() } else { m.title.clone() })
                    .unwrap_or_else(|| "Playing".into());
                let tr = D2D_RECT_F {
                    left: art_r.right + 10.0,
                    top: rect.top,
                    right: rect.right - 34.0,
                    bottom: rect.bottom,
                };
                if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::SemiBold, TextAlign::Left, true, false) {
                    draw_text_fmt(dc, sh, &title, &fmt, tr, white, false, shadow);
                }
                // 4-bar equalizer
                let ex = rect.right - 26.0;
                let base_y = rect.top + 25.0;
                for i in 0..4 {
                    let bh = (self.eq_bars[i] * 14.0).max(3.0);
                    let bx = ex + i as f32 * 5.0;
                    let br = D2D_RECT_F { left: bx, top: base_y - bh, right: bx + 3.0, bottom: base_y };
                    unsafe {
                        if let Some(eb) = solid_brush(dc, d2d_color(accent, 1.0)) {
                            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: br, radiusX: 1.5, radiusY: 1.5 }, &eb);
                        }
                    }
                }
                self.push_hit(rect, HitAct::PillClick);
            }
            IslandView::Timer => {
                draw_glyph(dc, sh, "\u{E916}", D2D_RECT_F { left: rect.left + 12.0, top: rect.top, right: rect.left + 30.0, bottom: rect.bottom }, 14.0, d2d_color(ORANGE, 1.0), shadow);
                if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::SemiBold, TextAlign::Left, true, false) {
                    draw_text_fmt(dc, sh, "Timer", &fmt, D2D_RECT_F { left: rect.left + 36.0, top: rect.top, right: rect.left + 110.0, bottom: rect.bottom }, sec, false, shadow);
                }
                let rem = TimerService::format(self.timer.remaining());
                if let Some(fmt) = sh.text_format(&s.font_family, 14.0, TextWeight::Bold, TextAlign::Right, true, false) {
                    draw_text_fmt(dc, sh, &rem, &fmt, D2D_RECT_F { left: rect.left + 100.0, top: rect.top, right: rect.right - 14.0, bottom: rect.bottom }, d2d_color(ORANGE, 1.0), true, shadow);
                }
                self.push_hit(rect, HitAct::PillClick);
            }
            IslandView::Stopwatch => {
                draw_glyph(dc, sh, "\u{E916}", D2D_RECT_F { left: rect.left + 12.0, top: rect.top, right: rect.left + 30.0, bottom: rect.bottom }, 14.0, d2d_color(CYAN, 1.0), shadow);
                if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::SemiBold, TextAlign::Left, true, false) {
                    draw_text_fmt(dc, sh, "Stopwatch", &fmt, D2D_RECT_F { left: rect.left + 36.0, top: rect.top, right: rect.left + 120.0, bottom: rect.bottom }, sec, false, shadow);
                }
                let el = StopwatchService::format(self.stopwatch.elapsed(), true);
                if let Some(fmt) = sh.text_format(&s.font_family, 13.5, TextWeight::Bold, TextAlign::Right, true, false) {
                    draw_text_fmt(dc, sh, &el, &fmt, D2D_RECT_F { left: rect.left + 110.0, top: rect.top, right: rect.right - 14.0, bottom: rect.bottom }, d2d_color(CYAN, 1.0), true, shadow);
                }
                self.push_hit(rect, HitAct::PillClick);
            }
            IslandView::Volume | IslandView::Brightness => {
                let is_vol = view == IslandView::Volume;
                let (glyph, label, pct, col) = if is_vol {
                    let muted = self.volume.muted();
                    let p = (self.volume.level() * 100.0).round() as i32;
                    (if muted || p == 0 { "\u{E74F}" } else { "\u{E767}" }, if muted { "Muted" } else { "Volume" }, p, accent)
                } else {
                    ("\u{E706}", "Brightness", self.brightness_pct, ORANGE)
                };
                draw_glyph(dc, sh, glyph, D2D_RECT_F { left: rect.left + 14.0, top: rect.top, right: rect.left + 34.0, bottom: rect.bottom }, 15.0, d2d_color(col, 1.0), shadow);
                if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::SemiBold, TextAlign::Left, true, false) {
                    draw_text_fmt(dc, sh, label, &fmt, D2D_RECT_F { left: rect.left + 40.0, top: rect.top, right: rect.left + 118.0, bottom: rect.bottom }, white, false, shadow);
                }
                let bar = D2D_RECT_F { left: rect.left + 122.0, top: rect.top + 19.0, right: rect.right - 52.0, bottom: rect.top + 25.0 };
                let fill_w = (bar.right - bar.left) * (pct as f32 / 100.0).clamp(0.0, 1.0);
                unsafe {
                    if let Some(tb) = solid_brush(dc, d2d_color(Rgb::WHITE, 0.16)) {
                        dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: bar, radiusX: 3.0, radiusY: 3.0 }, &tb);
                    }
                    if let Some(fb) = solid_brush(dc, d2d_color(col, 1.0)) {
                        dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { right: (bar.left + fill_w).max(bar.left + 2.0), ..bar }, radiusX: 3.0, radiusY: 3.0 }, &fb);
                    }
                }
                if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::SemiBold, TextAlign::Right, true, false) {
                    draw_text_fmt(dc, sh, &format!("{pct}%"), &fmt, D2D_RECT_F { left: rect.right - 48.0, top: rect.top, right: rect.right - 14.0, bottom: rect.bottom }, sec, true, shadow);
                }
                self.push_hit(rect, HitAct::DismissTransient);
            }
            IslandView::Battery => {
                let (alert, pct) = self.battery_banner.unwrap_or((BatteryAlert::PluggedIn, 100));
                let (col, title) = match alert {
                    BatteryAlert::PluggedIn => (GREEN, "Charging"),
                    BatteryAlert::Unplugged => (Rgb::WHITE, "On battery"),
                    BatteryAlert::Low => (ORANGE, "Low battery"),
                    BatteryAlert::Critical => (RED, "Critical battery"),
                };
                draw_glyph(dc, sh, "\u{E83F}", D2D_RECT_F { left: rect.left + 14.0, top: rect.top, right: rect.left + 34.0, bottom: rect.bottom }, 15.0, d2d_color(col, 1.0), shadow);
                if let Some(fmt) = sh.text_format(&s.font_family, 13.0, TextWeight::SemiBold, TextAlign::Left, true, false) {
                    draw_text_fmt(dc, sh, title, &fmt, D2D_RECT_F { left: rect.left + 40.0, top: rect.top, right: rect.right - 80.0, bottom: rect.bottom }, white, false, shadow);
                }
                if let Some(fmt) = sh.text_format(&s.font_family, 13.5, TextWeight::Bold, TextAlign::Right, true, false) {
                    draw_text_fmt(dc, sh, &format!("{pct}%"), &fmt, D2D_RECT_F { left: rect.right - 76.0, top: rect.top, right: rect.right - 16.0, bottom: rect.bottom }, d2d_color(col, 1.0), true, shadow);
                }
                self.push_hit(rect, HitAct::DismissTransient);
            }
            IslandView::TimerDone => {
                let title = self.alarm_ringing_label.as_deref().unwrap_or("Timer finished");
                draw_glyph(dc, sh, "\u{EA8F}", D2D_RECT_F { left: rect.left + 14.0, top: rect.top, right: rect.left + 34.0, bottom: rect.bottom }, 15.0, d2d_color(ORANGE, 1.0), shadow);
                if let Some(fmt) = sh.text_format(&s.font_family, 13.0, TextWeight::SemiBold, TextAlign::Left, true, false) {
                    draw_text_fmt(dc, sh, title, &fmt, D2D_RECT_F { left: rect.left + 40.0, top: rect.top, right: rect.right - 76.0, bottom: rect.bottom }, white, false, shadow);
                }
                let stop_r = D2D_RECT_F { left: rect.right - 68.0, top: rect.top + 9.0, right: rect.right - 12.0, bottom: rect.bottom - 9.0 };
                unsafe {
                    if let Some(rb) = solid_brush(dc, d2d_color(RED, 1.0)) {
                        dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: stop_r, radiusX: 13.0, radiusY: 13.0 }, &rb);
                    }
                }
                if let Some(fmt) = sh.text_format(&s.font_family, 12.0, TextWeight::Bold, TextAlign::Center, true, false) {
                    draw_text_fmt(dc, sh, "Stop", &fmt, stop_r, d2d_color(Rgb::WHITE, 1.0), false, false);
                }
                self.push_hit(stop_r, HitAct::StopAlarmOrTimer);
            }
            IslandView::Info => {
                if let Some(b) = self.info_banner.clone() {
                    draw_glyph(dc, sh, b.glyph, D2D_RECT_F { left: rect.left + 14.0, top: rect.top, right: rect.left + 34.0, bottom: rect.bottom }, 15.0, d2d_color(b.color, 1.0), shadow);
                    let tr = D2D_RECT_F { left: rect.left + 42.0, top: rect.top + 6.0, right: rect.right - 14.0, bottom: rect.bottom - 6.0 };
                    if let Some(ref d) = b.detail {
                        if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::SemiBold, TextAlign::Left, false, false) {
                            draw_text_fmt(dc, sh, &b.title, &fmt, D2D_RECT_F { bottom: rect.top + 22.0, ..tr }, white, false, shadow);
                        }
                        if let Some(fmt2) = sh.text_format(&s.font_family, 11.0, TextWeight::Normal, TextAlign::Left, false, false) {
                            draw_text_fmt(dc, sh, d, &fmt2, D2D_RECT_F { top: rect.top + 22.0, ..tr }, sec, false, shadow);
                        }
                    } else if let Some(fmt) = sh.text_format(&s.font_family, 13.0, TextWeight::SemiBold, TextAlign::Left, true, false) {
                        draw_text_fmt(dc, sh, &b.title, &fmt, rect_pad_left(rect, 42.0), white, false, shadow);
                    }
                }
                self.push_hit(rect, HitAct::DismissTransient);
            }
            IslandView::Notification => {
                if let Some(n) = self.active_notif_banner.clone() {
                    let ir = D2D_RECT_F { left: rect.left + 14.0, top: rect.top + 13.0, right: rect.left + 46.0, bottom: rect.top + 45.0 };
                    if let Some(ref icon) = n.app_icon {
                        if let Some(bmp) = self.surface.bitmap_for_frame(icon) {
                            unsafe {
                                ID2D1RenderTarget::DrawBitmap(dc, &bmp, Some(&ir), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                            }
                        }
                    } else {
                        draw_glyph(dc, sh, "\u{EA8F}", ir, 18.0, d2d_color(BLUE, 1.0), shadow);
                    }
                    let head = if n.title.is_empty() || s.notifications_hide_text {
                        n.app_name.clone()
                    } else {
                        format!("{} · {}", n.app_name, n.title)
                    };
                    let body = if s.notifications_hide_text {
                        "New notification".to_string()
                    } else if !n.body.is_empty() {
                        n.body.clone()
                    } else {
                        n.title.clone()
                    };
                    if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::SemiBold, TextAlign::Left, false, false) {
                        draw_text_fmt(dc, sh, &head, &fmt, D2D_RECT_F { left: rect.left + 56.0, top: rect.top + 10.0, right: rect.right - 16.0, bottom: rect.top + 29.0 }, white, false, shadow);
                    }
                    if let Some(fmt) = sh.text_format(&s.font_family, 11.5, TextWeight::Normal, TextAlign::Left, false, false) {
                        draw_text_fmt(dc, sh, &body, &fmt, D2D_RECT_F { left: rect.left + 56.0, top: rect.top + 29.0, right: rect.right - 16.0, bottom: rect.bottom - 8.0 }, sec, false, shadow);
                    }
                }
                self.push_hit(rect, HitAct::SelectPage(ExpandedPage::Notifications));
            }
        }
    }

    fn draw_media_art_box(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &D2dShared,
        rect: D2D_RECT_F,
        radius: f32,
        motion_artwork: bool,
        now: Instant,
    ) {
        let motion_frame = if self.ctrl.media_playing && motion_artwork {
            self.motion_art.current_frame()
        } else {
            None
        };
        let still_or_gif = self.media.current().and_then(|m| {
            m.art.as_ref().map(|a| {
                if let (Some(frames), Some(delays)) = (&a.frames, &a.delays) {
                    if !frames.is_empty() {
                        let total_ms: u64 = delays.iter().map(|d| d.as_millis() as u64).sum::<u64>().max(1);
                        let mut rem = (now.elapsed().as_millis() as u64) % total_ms;
                        for (f, d) in frames.iter().zip(delays.iter()) {
                            let ms = d.as_millis() as u64;
                            if rem < ms {
                                return f.clone();
                            }
                            rem -= ms;
                        }
                        return frames[0].clone();
                    }
                }
                a.still.clone()
            })
        });

        let frame = motion_frame.or(still_or_gif.map(Arc::new));
        if let Some(fr) = frame {
            if let Some(bmp) = self.surface.bitmap_for_frame(&fr) {
                unsafe {
                    if let Ok(rg) = sh.d2d_factory.CreateRoundedRectangleGeometry(
                        &D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius },
                    ) {
                        if let Ok(lyr) = dc.CreateLayer(None) {
                            let lp = D2D1_LAYER_PARAMETERS1 {
                                contentBounds: rect,
                                geometricMask: std::mem::ManuallyDrop::new(Some(rg.into())),
                                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                                maskTransform: Matrix3x2::identity(),
                                opacity: 1.0,
                                ..Default::default()
                            };
                            dc.PushLayer(&lp, &lyr);
                            drop(std::mem::ManuallyDrop::into_inner(lp.geometricMask));
                            ID2D1RenderTarget::DrawBitmap(dc, &bmp, Some(&rect), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                            dc.PopLayer();
                            return;
                        }
                    }
                }
            }
        }
        unsafe {
            if let Some(ab) = solid_brush(dc, d2d_color(ART_BG, 1.0)) {
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: radius, radiusY: radius }, &ab);
            }
        }
    }

    fn draw_expanded(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &mut D2dShared,
        rect: D2D_RECT_F,
        accent: Rgb,
        s: &AppSettings,
        now: Instant,
    ) {
        let white = d2d_color(Rgb::WHITE, 0.96);
        let sec = d2d_color(Rgb::WHITE, 0.6);
        let faint = d2d_color(Rgb::WHITE, 0.4);
        let shadow = s.text_shadow;

        // Top navigation bar + privacy chip + settings gear + optional quick quit
        let bar_y = rect.top + 10.0;
        let bar_h = 26.0;
        let mut cur_right = rect.right - 12.0;

        if s.show_quit_button {
            let quit_r = D2D_RECT_F {
                left: cur_right - 26.0,
                top: bar_y,
                right: cur_right,
                bottom: bar_y + bar_h,
            };
            unsafe {
                if let Some(qb) = solid_brush(dc, d2d_color(RED, 0.16)) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: quit_r, radiusX: 13.0, radiusY: 13.0 }, &qb);
                }
            }
            draw_glyph(dc, sh, "\u{E7E8}", quit_r, 12.5, self.icon_color(s, RED, white), false);
            self.push_hit(quit_r, HitAct::QuitApp);
            cur_right = quit_r.left - 6.0;
        }

        let gear_r = D2D_RECT_F {
            left: cur_right - 26.0,
            top: bar_y,
            right: cur_right,
            bottom: bar_y + bar_h,
        };
        unsafe {
            if let Some(gb) = solid_brush(dc, d2d_color(Rgb::WHITE, 0.08)) {
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: gear_r, radiusX: 13.0, radiusY: 13.0 }, &gb);
            }
        }
        draw_glyph(dc, sh, "\u{E713}", gear_r, 13.0, self.icon_color(s, CYAN, white), false);
        self.push_hit(gear_r, HitAct::OpenSettings);

        let mut right_limit = gear_r.left - 6.0;
        let pr = self.privacy.current().clone();
        if s.privacy_indicator && (pr.camera_in_use() || pr.mic_in_use()) {
            let (col, label) = if pr.camera_in_use() {
                (GREEN, pr.camera_apps.first().cloned().unwrap_or_else(|| "Cam".into()))
            } else {
                (ORANGE, pr.microphone_apps.first().cloned().unwrap_or_else(|| "Mic".into()))
            };
            let chip_w = 72.0;
            let chip_r = D2D_RECT_F {
                left: right_limit - chip_w,
                top: bar_y + 2.0,
                right: right_limit,
                bottom: bar_y + bar_h - 2.0,
            };
            unsafe {
                if let Some(cb) = solid_brush(dc, d2d_color(col, 0.18)) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: chip_r, radiusX: 11.0, radiusY: 11.0 }, &cb);
                }
            }
            if let Some(fmt) = sh.text_format(&s.font_family, 10.5, TextWeight::SemiBold, TextAlign::Center, true, false) {
                draw_text_fmt(dc, sh, &label, &fmt, chip_r, d2d_color(col, 1.0), false, false);
            }
            right_limit = chip_r.left - 6.0;
        }

        let pages = self.enabled_pages();
        if s.page_navigation == PageNavigation::Dots {
            let total_w = pages.len() as f32 * 14.0;
            let start_x = rect.left + 16.0;
            for (i, &p) in pages.iter().enumerate() {
                let x = start_x + i as f32 * 14.0;
                let dr = D2D_RECT_F { left: x, top: bar_y + 6.0, right: x + 10.0, bottom: bar_y + 20.0 };
                let sel = p == self.current_page;
                unsafe {
                    if let Some(db) = solid_brush(dc, d2d_color(if sel { Rgb::WHITE } else { Rgb::WHITE }, if sel { 0.95 } else { 0.28 })) {
                        dc.FillEllipse(&D2D1_ELLIPSE { point: Vector2 { X: x + 5.0, Y: bar_y + 13.0 }, radiusX: if sel { 4.0 } else { 3.0 }, radiusY: if sel { 4.0 } else { 3.0 } }, &db);
                    }
                }
                self.push_hit(dr, HitAct::SelectPage(p));
            }
            let _ = total_w;
        } else {
            let mut tx = rect.left + 14.0;
            for &p in &pages {
                let sel = p == self.current_page;
                let w = if sel { 74.0 } else { 26.0 };
                if tx + w > right_limit {
                    break;
                }
                let tr = D2D_RECT_F { left: tx, top: bar_y, right: tx + w, bottom: bar_y + bar_h };
                if sel {
                    unsafe {
                        let tab_bg = if s.gradient_accent {
                            d2d_color(accent, 0.24)
                        } else {
                            d2d_color(Rgb::WHITE, 0.14)
                        };
                        if let Some(tb) = solid_brush(dc, tab_bg) {
                            dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: tr, radiusX: 13.0, radiusY: 13.0 }, &tb);
                        }
                    }
                    draw_glyph(dc, sh, p.glyph(), D2D_RECT_F { left: tx + 5.0, top: bar_y, right: tx + 23.0, bottom: bar_y + bar_h }, 12.0, self.icon_color(s, p.color(), white), false);
                    if let Some(fmt) = sh.text_format(&s.font_family, 11.5, TextWeight::SemiBold, TextAlign::Left, true, false) {
                        draw_text_fmt(dc, sh, p.label(), &fmt, D2D_RECT_F { left: tx + 24.0, top: bar_y, right: tx + w - 4.0, bottom: bar_y + bar_h }, white, false, false);
                    }
                } else {
                    draw_glyph(dc, sh, p.glyph(), tr, 12.5, self.icon_color(s, p.color(), sec), false);
                }
                self.push_hit(tr, HitAct::SelectPage(p));
                tx += w + 3.0;
            }
        }

        let bottom_reserve = if s.show_clock_in_expanded { 38.0 } else { 14.0 };
        let body = D2D_RECT_F {
            left: rect.left + 16.0,
            top: bar_y + bar_h + 8.0,
            right: rect.right - 16.0,
            bottom: rect.bottom - bottom_reserve,
        };

        match self.current_page {
            ExpandedPage::Home => self.draw_home_page(dc, sh, body, accent, s, white, sec, faint, shadow, now),
            ExpandedPage::Notifications => self.draw_notifications_page(dc, sh, body, accent, s, white, sec, faint),
            ExpandedPage::Calendar => self.draw_calendar_page(dc, sh, body, s, white, sec, faint),
            ExpandedPage::Todo => self.draw_todo_page(dc, sh, body, accent, s, white, faint, now),
            ExpandedPage::Notes => self.draw_notes_page(dc, sh, body, accent, s, white, sec, now),
            ExpandedPage::Shelf => self.draw_shelf_page(dc, sh, body, accent, s, white, sec, faint),
            ExpandedPage::Weather => self.draw_weather_page(dc, sh, body, s, white, sec, faint),
            ExpandedPage::Apps => self.draw_apps_page(dc, sh, body, s, white, faint),
            ExpandedPage::Wallpaper => self.draw_wallpaper_page(dc, sh, body, s, white, sec, faint),
        }

        // Bottom Time Capsule bar (re-uses the collapsed capsule cleanly at bottom of expanded panel)
        if s.show_clock_in_expanded {
            let cap_w = ((rect.right - rect.left) - 48.0).clamp(180.0, 290.0);
            let cap_cx = (rect.left + rect.right) * 0.5;
            let cap_r = D2D_RECT_F {
                left: cap_cx - cap_w * 0.5,
                top: rect.bottom - 30.0,
                right: cap_cx + cap_w * 0.5,
                bottom: rect.bottom - 8.0,
            };
            let cap_bg = if s.surface_style == SurfaceStyle::MaterialTonal {
                d2d_color(Rgb::new(32, 36, 46), 0.72)
            } else {
                d2d_color(Rgb::WHITE, 0.08)
            };
            unsafe {
                if let Some(cb) = solid_brush(dc, cap_bg) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cap_r, radiusX: 11.0, radiusY: 11.0 }, &cb);
                }
            }
            let clock = self.format_clock_text(s);
            let wx = self.idle_weather_suffix(s);
            let bat = BatteryService::current_percent()
                .map(|(pct, chg)| if chg { format!("⚡ {pct}%") } else { format!("{pct}%") })
                .unwrap_or_default();
            let mut parts = vec![clock];
            if !wx.is_empty() {
                parts.push(wx);
            }
            if !bat.is_empty() {
                parts.push(bat);
            }
            let capsule_txt = parts.join("  ·  ");
            if let Some(fmt) = sh.text_format(&s.font_family, 11.5, TextWeight::SemiBold, TextAlign::Center, true, false) {
                draw_text_fmt(dc, sh, &capsule_txt, &fmt, cap_r, d2d_color(Rgb::WHITE, 0.88), true, shadow);
            }
            self.push_hit(cap_r, HitAct::PillClick);
        }
    }

    fn draw_home_page(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &mut D2dShared,
        body: D2D_RECT_F,
        accent: Rgb,
        s: &AppSettings,
        white: D2D1_COLOR_F,
        sec: D2D1_COLOR_F,
        faint: D2D1_COLOR_F,
        shadow: bool,
        now: Instant,
    ) {
        let mut top_y = body.top;
        if self.has_ringing() {
            let ring_r = D2D_RECT_F { left: body.left, top: top_y, right: body.right, bottom: top_y + 28.0 };
            unsafe {
                if let Some(rb) = solid_brush(dc, d2d_color(RED, 0.25)) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: ring_r, radiusX: 12.0, radiusY: 12.0 }, &rb);
                }
            }
            let lbl = self.alarm_ringing_label.clone().unwrap_or_else(|| "Timer Done!".into());
            if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::SemiBold, TextAlign::Left, true, false) {
                draw_text_fmt(dc, sh, &lbl, &fmt, D2D_RECT_F { left: body.left + 12.0, right: body.right - 72.0, ..ring_r }, white, false, shadow);
            }
            let stop_r = D2D_RECT_F { left: body.right - 66.0, top: top_y + 3.0, right: body.right - 4.0, bottom: top_y + 25.0 };
            unsafe {
                if let Some(sb) = solid_brush(dc, d2d_color(RED, 1.0)) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: stop_r, radiusX: 11.0, radiusY: 11.0 }, &sb);
                }
            }
            if let Some(fmt) = sh.text_format(&s.font_family, 11.5, TextWeight::Bold, TextAlign::Center, true, false) {
                draw_text_fmt(dc, sh, "Stop", &fmt, stop_r, d2d_color(Rgb::WHITE, 1.0), false, false);
            }
            self.push_hit(stop_r, HitAct::StopAlarmOrTimer);
            top_y += 34.0;
        }

        // Top media row
        let media_h = 84.0;
        let media_r = D2D_RECT_F { left: body.left, top: top_y, right: body.right, bottom: top_y + media_h };
        let card_col = self.card_brush_color(s);
        unsafe {
            if let Some(card) = solid_brush(dc, card_col) {
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: media_r, radiusX: 16.0, radiusY: 16.0 }, &card);
            }
        }

        let art_r = D2D_RECT_F { left: media_r.left + 10.0, top: media_r.top + 10.0, right: media_r.left + 74.0, bottom: media_r.top + 74.0 };
        self.draw_media_art_box(dc, sh, art_r, 12.0, s.motion_artwork, now);
        self.push_hit(art_r, HitAct::MediaArtClick);

        if let Some(m) = self.media.current().cloned() {
            let tx = art_r.right + 12.0;
            let info_right = media_r.right - 12.0;
            if let Some(fmt) = sh.text_format(&s.font_family, 14.0, TextWeight::SemiBold, TextAlign::Left, false, false) {
                let t = if m.title.is_empty() { m.app_name.clone() } else { m.title.clone() };
                draw_text_fmt(dc, sh, &t, &fmt, D2D_RECT_F { left: tx, top: media_r.top + 10.0, right: info_right, bottom: media_r.top + 30.0 }, white, false, shadow);
            }
            if let Some(fmt) = sh.text_format(&s.font_family, 12.0, TextWeight::Normal, TextAlign::Left, false, false) {
                draw_text_fmt(dc, sh, &m.artist, &fmt, D2D_RECT_F { left: tx, top: media_r.top + 30.0, right: info_right, bottom: media_r.top + 48.0 }, sec, false, shadow);
            }
            // Progress bar
            let pos = m.estimate_position(now);
            let prog = if m.duration.as_secs_f32() > 0.1 {
                (pos.as_secs_f32() / m.duration.as_secs_f32()).clamp(0.0, 1.0)
            } else {
                0.0
            };
            let seek_r = D2D_RECT_F { left: tx, top: media_r.top + 52.0, right: info_right - 110.0, bottom: media_r.top + 64.0 };
            let mid = (seek_r.top + seek_r.bottom) * 0.5;
            unsafe {
                if let Some(tb) = solid_brush(dc, d2d_color(Rgb::WHITE, 0.18)) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: seek_r.left, top: mid - 2.0, right: seek_r.right, bottom: mid + 2.0 }, radiusX: 2.0, radiusY: 2.0 }, &tb);
                }
                if let Some(fb) = solid_brush(dc, d2d_color(accent, 1.0)) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: seek_r.left, top: mid - 2.0, right: (seek_r.left + (seek_r.right - seek_r.left) * prog).max(seek_r.left + 2.0), bottom: mid + 2.0 }, radiusX: 2.0, radiusY: 2.0 }, &fb);
                }
            }
            if m.can_seek {
                self.push_hit(seek_r, HitAct::MediaSeek(seek_r));
            }
            // Transport buttons (Prev / PlayPause / Next)
            let bx0 = info_right - 98.0;
            for (i, (g, act)) in [
                ("\u{E892}", HitAct::MediaPrev),
                (if m.is_playing { "\u{E769}" } else { "\u{E768}" }, HitAct::MediaPlayPause),
                ("\u{E893}", HitAct::MediaNext),
            ]
            .into_iter()
            .enumerate()
            {
                let br = D2D_RECT_F {
                    left: bx0 + i as f32 * 33.0,
                    top: media_r.top + 46.0,
                    right: bx0 + i as f32 * 33.0 + 28.0,
                    bottom: media_r.top + 74.0,
                };
                draw_glyph(dc, sh, g, br, if i == 1 { 15.0 } else { 13.0 }, white, false);
                self.push_hit(br, act);
            }
        } else {
            let tx = art_r.right + 14.0;
            if let Some(fmt) = sh.text_format(&s.font_family, 13.5, TextWeight::SemiBold, TextAlign::Left, true, false) {
                draw_text_fmt(dc, sh, "Nothing playing", &fmt, D2D_RECT_F { left: tx, top: media_r.top + 14.0, right: media_r.right - 12.0, bottom: media_r.top + 44.0 }, sec, false, shadow);
            }
            if let Some(fmt) = sh.text_format(&s.font_family, 12.0, TextWeight::Normal, TextAlign::Left, true, false) {
                let clock = self.format_clock_text(s);
                draw_text_fmt(dc, sh, &clock, &fmt, D2D_RECT_F { left: tx, top: media_r.top + 40.0, right: media_r.right - 12.0, bottom: media_r.top + 66.0 }, faint, true, shadow);
            }
        }

        // Bottom controls strip: Timer + Stopwatch + Volume slider
        let row2_y = top_y + media_h + 10.0;
        let vol_r = D2D_RECT_F { left: body.left, top: row2_y, right: body.right, bottom: row2_y + 24.0 };
        draw_glyph(dc, sh, if self.volume.muted() { "\u{E74F}" } else { "\u{E767}" }, D2D_RECT_F { right: vol_r.left + 22.0, ..vol_r }, 13.0, d2d_color(accent, 1.0), false);
        let vtrack = D2D_RECT_F { left: vol_r.left + 28.0, top: row2_y + 4.0, right: vol_r.right - 42.0, bottom: row2_y + 20.0 };
        let vmid = (vtrack.top + vtrack.bottom) * 0.5;
        let vfill = (vtrack.right - vtrack.left) * self.volume.level().clamp(0.0, 1.0);
        unsafe {
            if let Some(tb) = solid_brush(dc, d2d_color(Rgb::WHITE, 0.16)) {
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { top: vmid - 2.0, bottom: vmid + 2.0, ..vtrack }, radiusX: 2.0, radiusY: 2.0 }, &tb);
            }
            if let Some(fb) = solid_brush(dc, d2d_color(accent, 1.0)) {
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { top: vmid - 2.0, bottom: vmid + 2.0, right: (vtrack.left + vfill).max(vtrack.left + 2.0), ..vtrack }, radiusX: 2.0, radiusY: 2.0 }, &fb);
            }
        }
        if let Some(fmt) = sh.text_format(&s.font_family, 11.5, TextWeight::SemiBold, TextAlign::Right, true, false) {
            let pct = (self.volume.level() * 100.0).round() as i32;
            draw_text_fmt(dc, sh, &format!("{pct}%"), &fmt, D2D_RECT_F { left: vtrack.right + 4.0, ..vol_r }, sec, true, false);
        }
        self.push_hit(vtrack, HitAct::VolumeSlider(vtrack));

        // Timer & Stopwatch row
        let row3_y = row2_y + 28.0;
        let mut tx = body.left;
        if self.timer.is_active {
            let rem = TimerService::format(self.timer.remaining());
            if let Some(fmt) = sh.text_format(&s.font_family, 13.0, TextWeight::Bold, TextAlign::Left, true, false) {
                draw_text_fmt(dc, sh, &format!("Timer {rem}"), &fmt, D2D_RECT_F { left: tx, top: row3_y, right: tx + 110.0, bottom: row3_y + 24.0 }, d2d_color(ORANGE, 1.0), true, false);
            }
            tx += 108.0;
            for (lbl, act) in [
                (if self.timer.is_paused { "Go" } else { "||" }, HitAct::TimerPause),
                ("+1m", HitAct::TimerAddMin),
                ("×", HitAct::TimerCancel),
            ] {
                let r = D2D_RECT_F { left: tx, top: row3_y + 1.0, right: tx + 32.0, bottom: row3_y + 23.0 };
                self.draw_pill_btn(dc, sh, &s.font_family, r, lbl, d2d_color(Rgb::WHITE, 0.1), white, act);
                tx += 35.0;
            }
        } else {
            for (lbl, sec_val) in [("1m", 60), ("5m", 300), ("10m", 600)] {
                let r = D2D_RECT_F { left: tx, top: row3_y + 1.0, right: tx + 38.0, bottom: row3_y + 23.0 };
                self.draw_pill_btn(dc, sh, &s.font_family, r, lbl, d2d_color(ORANGE, 0.18), d2d_color(ORANGE, 1.0), HitAct::TimerPreset(sec_val));
                tx += 42.0;
            }
        }

        // Stopwatch on right side of row3
        let sw_right = body.right;
        if self.stopwatch.is_active {
            let r_rst = D2D_RECT_F { left: sw_right - 30.0, top: row3_y + 1.0, right: sw_right, bottom: row3_y + 23.0 };
            self.draw_pill_btn(dc, sh, &s.font_family, r_rst, "×", d2d_color(Rgb::WHITE, 0.1), white, HitAct::StopwatchReset);
            let r_tog = D2D_RECT_F { left: r_rst.left - 36.0, top: row3_y + 1.0, right: r_rst.left - 4.0, bottom: row3_y + 23.0 };
            self.draw_pill_btn(dc, sh, &s.font_family, r_tog, if self.stopwatch.is_running { "||" } else { "Go" }, d2d_color(CYAN, 0.2), d2d_color(CYAN, 1.0), HitAct::StopwatchToggle);
            let el = StopwatchService::format(self.stopwatch.elapsed(), true);
            if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::Bold, TextAlign::Right, true, false) {
                draw_text_fmt(dc, sh, &el, &fmt, D2D_RECT_F { left: r_tog.left - 80.0, top: row3_y, right: r_tog.left - 6.0, bottom: row3_y + 24.0 }, d2d_color(CYAN, 1.0), true, false);
            }
        } else {
            let r_sw = D2D_RECT_F { left: sw_right - 84.0, top: row3_y + 1.0, right: sw_right, bottom: row3_y + 23.0 };
            self.draw_pill_btn(dc, sh, &s.font_family, r_sw, "Stopwatch", d2d_color(CYAN, 0.16), d2d_color(CYAN, 1.0), HitAct::StopwatchToggle);
        }
    }

    fn draw_pill_btn(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &mut D2dShared,
        font: &str,
        rect: D2D_RECT_F,
        label: &str,
        bg: D2D1_COLOR_F,
        fg: D2D1_COLOR_F,
        act: HitAct,
    ) {
        unsafe {
            if let Some(b) = solid_brush(dc, bg) {
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect, radiusX: 8.0, radiusY: 8.0 }, &b);
            }
        }
        if let Some(fmt) = sh.text_format(font, 11.5, TextWeight::SemiBold, TextAlign::Center, true, false) {
            draw_text_fmt(dc, sh, label, &fmt, rect, fg, false, false);
        }
        self.push_hit(rect, act);
    }

    fn draw_notifications_page(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &mut D2dShared,
        body: D2D_RECT_F,
        _accent: Rgb,
        s: &AppSettings,
        white: D2D1_COLOR_F,
        sec: D2D1_COLOR_F,
        faint: D2D1_COLOR_F,
    ) {
        if !package_identity::has_identity() {
            if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::Normal, TextAlign::Center, true, true) {
                draw_text_fmt(dc, sh, "Notification mirroring requires sparse package identity setup (Settings > Notifications).", &fmt, body, sec, false, false);
            }
            return;
        }
        if self.notifications.items.is_empty() {
            let msg = self.notifications.problem.as_deref().unwrap_or("No notifications");
            if let Some(fmt) = sh.text_format(&s.font_family, 13.0, TextWeight::Normal, TextAlign::Center, true, true) {
                draw_text_fmt(dc, sh, msg, &fmt, body, faint, false, false);
            }
            return;
        }
        let clr_r = D2D_RECT_F { left: body.right - 68.0, top: body.top, right: body.right, bottom: body.top + 22.0 };
        self.draw_pill_btn(dc, sh, &s.font_family, clr_r, "Clear all", d2d_color(Rgb::WHITE, 0.1), white, HitAct::ClearNotifs);

        let list_r = D2D_RECT_F { top: body.top + 28.0, ..body };
        self.scrollable_area = Some((ExpandedPage::Notifications, list_r));
        unsafe {
            dc.PushAxisAlignedClip(&list_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let items = self.notifications.items.clone();
        let mut y = list_r.top - self.scrolls.notifs;
        for n in &items {
            let row = D2D_RECT_F { left: list_r.left, top: y, right: list_r.right, bottom: y + 48.0 };
            unsafe {
                if let Some(cb) = solid_brush(dc, d2d_color(Rgb::WHITE, 0.06)) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: row, radiusX: 10.0, radiusY: 10.0 }, &cb);
                }
            }
            if let Some(fmt) = sh.text_format(&s.font_family, 12.0, TextWeight::SemiBold, TextAlign::Left, false, false) {
                let hdr = format!("{} · {}", n.app_name, n.title);
                draw_text_fmt(dc, sh, &hdr, &fmt, D2D_RECT_F { left: row.left + 10.0, top: row.top + 6.0, right: row.right - 30.0, bottom: row.top + 24.0 }, white, false, false);
            }
            if let Some(fmt) = sh.text_format(&s.font_family, 11.5, TextWeight::Normal, TextAlign::Left, false, false) {
                draw_text_fmt(dc, sh, &n.body, &fmt, D2D_RECT_F { left: row.left + 10.0, top: row.top + 24.0, right: row.right - 30.0, bottom: row.bottom - 4.0 }, sec, false, false);
            }
            let x_r = D2D_RECT_F { left: row.right - 26.0, top: row.top + 12.0, right: row.right - 4.0, bottom: row.top + 34.0 };
            self.draw_pill_btn(dc, sh, &s.font_family, x_r, "×", d2d_color(Rgb::WHITE, 0.08), sec, HitAct::DismissNotif(n.id));
            y += 54.0;
        }
        let content_h = y + self.scrolls.notifs - list_r.top;
        self.scrolls.notifs_max = (content_h - (list_r.bottom - list_r.top)).max(0.0);
        unsafe {
            dc.PopAxisAlignedClip();
        }
    }

    fn draw_calendar_page(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &mut D2dShared,
        body: D2D_RECT_F,
        s: &AppSettings,
        white: D2D1_COLOR_F,
        sec: D2D1_COLOR_F,
        faint: D2D1_COLOR_F,
    ) {
        let ref_r = D2D_RECT_F { left: body.right - 66.0, top: body.top, right: body.right, bottom: body.top + 22.0 };
        self.draw_pill_btn(dc, sh, &s.font_family, ref_r, "Refresh", d2d_color(Rgb::WHITE, 0.1), white, HitAct::CalendarRefresh);
        if self.calendar.items.is_empty() {
            let msg = if !CalendarService::has_sources(s) {
                "Add a calendar .ics feed in Settings > Calendar"
            } else {
                self.calendar.problem.as_deref().unwrap_or("No upcoming events in the next 7 days")
            };
            if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::Normal, TextAlign::Center, true, true) {
                draw_text_fmt(dc, sh, msg, &fmt, D2D_RECT_F { top: body.top + 24.0, ..body }, faint, false, false);
            }
            return;
        }
        let list_r = D2D_RECT_F { top: body.top + 28.0, ..body };
        self.scrollable_area = Some((ExpandedPage::Calendar, list_r));
        unsafe {
            dc.PushAxisAlignedClip(&list_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let now_dt = Local::now();
        let items = self.calendar.items.clone();
        let mut y = list_r.top - self.scrolls.calendar;
        for it in &items {
            let row = D2D_RECT_F { left: list_r.left, top: y, right: list_r.right, bottom: y + 40.0 };
            unsafe {
                if let Some(cb) = solid_brush(dc, d2d_color(Rgb::WHITE, 0.06)) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: row, radiusX: 10.0, radiusY: 10.0 }, &cb);
                }
                let bar_c = it.color.unwrap_or(BLUE);
                if let Some(bb) = solid_brush(dc, d2d_color(bar_c, 1.0)) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: D2D_RECT_F { left: row.left + 8.0, top: row.top + 8.0, right: row.left + 11.0, bottom: row.bottom - 8.0 }, radiusX: 1.5, radiusY: 1.5 }, &bb);
                }
            }
            let right_lim = if it.join_url.is_some() { row.right - 58.0 } else { row.right - 10.0 };
            if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::SemiBold, TextAlign::Left, false, false) {
                draw_text_fmt(dc, sh, &it.title, &fmt, D2D_RECT_F { left: row.left + 18.0, top: row.top + 5.0, right: right_lim, bottom: row.top + 22.0 }, white, false, false);
            }
            let when = if it.is_now(now_dt) {
                format!("Now · ends {}", it.end.format("%H:%M"))
            } else if it.all_day {
                format!("{} · All day", it.start.format("%a %d"))
            } else {
                format!("{} {} - {}", it.start.format("%a"), it.start.format("%H:%M"), it.end.format("%H:%M"))
            };
            if let Some(fmt) = sh.text_format(&s.font_family, 11.0, TextWeight::Normal, TextAlign::Left, false, false) {
                draw_text_fmt(dc, sh, &when, &fmt, D2D_RECT_F { left: row.left + 18.0, top: row.top + 22.0, right: right_lim, bottom: row.bottom - 4.0 }, if it.is_now(now_dt) { d2d_color(GREEN, 1.0) } else { sec }, true, false);
            }
            if let Some(ref url) = it.join_url {
                let jr = D2D_RECT_F { left: row.right - 54.0, top: row.top + 9.0, right: row.right - 6.0, bottom: row.top + 31.0 };
                self.draw_pill_btn(dc, sh, &s.font_family, jr, "Join", d2d_color(BLUE, 0.9), d2d_color(Rgb::WHITE, 1.0), HitAct::OpenUrl(url.clone()));
            }
            y += 46.0;
        }
        let content_h = y + self.scrolls.calendar - list_r.top;
        self.scrolls.calendar_max = (content_h - (list_r.bottom - list_r.top)).max(0.0);
        unsafe {
            dc.PopAxisAlignedClip();
        }
    }

    fn draw_todo_page(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &mut D2dShared,
        body: D2D_RECT_F,
        accent: Rgb,
        s: &AppSettings,
        white: D2D1_COLOR_F,
        faint: D2D1_COLOR_F,
        now: Instant,
    ) {
        let inp_r = D2D_RECT_F { left: body.left, top: body.top, right: body.right - 56.0, bottom: body.top + 28.0 };
        unsafe {
            if let Some(bg) = solid_brush(dc, d2d_color(Rgb::WHITE, 0.08)) {
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: inp_r, radiusX: 8.0, radiusY: 8.0 }, &bg);
            }
        }
        let inner = D2D_RECT_F { left: inp_r.left + 8.0, top: inp_r.top + 4.0, right: inp_r.right - 8.0, bottom: inp_r.bottom - 4.0 };
        self.todo_input.draw(dc, sh, &s.font_family, 12.5, inner, "Add a to-do item...", now);
        self.push_hit(inp_r, HitAct::FocusTodo);

        let add_r = D2D_RECT_F { left: body.right - 50.0, top: body.top, right: body.right, bottom: body.top + 28.0 };
        self.draw_pill_btn(dc, sh, &s.font_family, add_r, "Add", d2d_color(accent, 1.0), d2d_color(Rgb::WHITE, 1.0), HitAct::AddTodo);

        let list_r = D2D_RECT_F { top: body.top + 34.0, bottom: body.bottom - 24.0, ..body };
        self.scrollable_area = Some((ExpandedPage::Todo, list_r));
        unsafe {
            dc.PushAxisAlignedClip(&list_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let todos: Vec<_> = self.notes.todos_ordered().into_iter().cloned().collect();
        let mut y = list_r.top - self.scrolls.todo;
        for t in &todos {
            let chk_r = D2D_RECT_F { left: list_r.left, top: y + 4.0, right: list_r.left + 20.0, bottom: y + 24.0 };
            unsafe {
                if t.done {
                    if let Some(ab) = solid_brush(dc, d2d_color(GREEN, 1.0)) {
                        dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: chk_r, radiusX: 6.0, radiusY: 6.0 }, &ab);
                    }
                    draw_glyph(dc, sh, "\u{E73E}", chk_r, 11.0, d2d_color(Rgb::WHITE, 1.0), false);
                } else if let Some(rb) = solid_brush(dc, d2d_color(Rgb::WHITE, 0.35)) {
                    dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: chk_r, radiusX: 6.0, radiusY: 6.0 }, &rb, 1.2, None);
                }
            }
            self.push_hit(chk_r, HitAct::ToggleTodo(t.id.clone()));

            if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::Normal, TextAlign::Left, true, false) {
                draw_text_fmt(dc, sh, &t.text, &fmt, D2D_RECT_F { left: chk_r.right + 8.0, top: y, right: list_r.right - 28.0, bottom: y + 28.0 }, if t.done { faint } else { white }, false, false);
            }
            let del_r = D2D_RECT_F { left: list_r.right - 24.0, top: y + 3.0, right: list_r.right, bottom: y + 25.0 };
            self.draw_pill_btn(dc, sh, &s.font_family, del_r, "×", d2d_color(Rgb::WHITE, 0.08), faint, HitAct::RemoveTodo(t.id.clone()));
            y += 30.0;
        }
        let content_h = y + self.scrolls.todo - list_r.top;
        self.scrolls.todo_max = (content_h - (list_r.bottom - list_r.top)).max(0.0);
        unsafe {
            dc.PopAxisAlignedClip();
        }

        if self.notes.done_count() > 0 {
            let clr_r = D2D_RECT_F { left: body.right - 84.0, top: body.bottom - 20.0, right: body.right, bottom: body.bottom };
            self.draw_pill_btn(dc, sh, &s.font_family, clr_r, "Clear done", d2d_color(Rgb::WHITE, 0.08), faint, HitAct::ClearDoneTodos);
        }
    }

    fn draw_notes_page(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &mut D2dShared,
        body: D2D_RECT_F,
        _accent: Rgb,
        s: &AppSettings,
        white: D2D1_COLOR_F,
        sec: D2D1_COLOR_F,
        now: Instant,
    ) {
        let ed_r = D2D_RECT_F { bottom: body.bottom - 28.0, ..body };
        unsafe {
            if let Some(bg) = solid_brush(dc, d2d_color(Rgb::WHITE, 0.07)) {
                dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: ed_r, radiusX: 12.0, radiusY: 12.0 }, &bg);
            }
        }
        let inner = D2D_RECT_F { left: ed_r.left + 10.0, top: ed_r.top + 8.0, right: ed_r.right - 10.0, bottom: ed_r.bottom - 8.0 };
        self.note_input.draw(dc, sh, &s.font_family, 12.5, inner, "Click to write a quick note...", now);
        self.push_hit(ed_r, HitAct::FocusNotes);

        let chars = self.note_input.text.chars().count();
        if let Some(fmt) = sh.text_format(&s.font_family, 11.0, TextWeight::Normal, TextAlign::Left, true, false) {
            draw_text_fmt(dc, sh, &format!("{chars} chars"), &fmt, D2D_RECT_F { left: body.left + 4.0, top: body.bottom - 22.0, right: body.right - 70.0, bottom: body.bottom }, sec, true, false);
        }
        let copy_r = D2D_RECT_F { left: body.right - 64.0, top: body.bottom - 22.0, right: body.right, bottom: body.bottom };
        self.draw_pill_btn(dc, sh, &s.font_family, copy_r, "Copy", d2d_color(Rgb::WHITE, 0.1), white, HitAct::CopyNotes);
    }

    fn draw_shelf_page(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &mut D2dShared,
        body: D2D_RECT_F,
        _accent: Rgb,
        s: &AppSettings,
        white: D2D1_COLOR_F,
        sec: D2D1_COLOR_F,
        faint: D2D1_COLOR_F,
    ) {
        if self.shelf.items().is_empty() {
            unsafe {
                if let Some(rb) = solid_brush(dc, d2d_color(Rgb::WHITE, 0.22)) {
                    dc.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: body, radiusX: 14.0, radiusY: 14.0 }, &rb, 1.2, None);
                }
            }
            if let Some(fmt) = sh.text_format(&s.font_family, 13.0, TextWeight::Normal, TextAlign::Center, true, true) {
                draw_text_fmt(dc, sh, "Drop files onto the island to stash them here\nDrag them out to any app", &fmt, body, sec, false, false);
            }
            return;
        }
        let clr_r = D2D_RECT_F { left: body.right - 60.0, top: body.top, right: body.right, bottom: body.top + 22.0 };
        self.draw_pill_btn(dc, sh, &s.font_family, clr_r, "Clear", d2d_color(Rgb::WHITE, 0.1), white, HitAct::ShelfClear);

        let list_r = D2D_RECT_F { top: body.top + 28.0, ..body };
        self.scrollable_area = Some((ExpandedPage::Shelf, list_r));
        unsafe {
            dc.PushAxisAlignedClip(&list_r, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
        }
        let items = self.shelf.items().to_vec();
        let mut y = list_r.top - self.scrolls.shelf;
        for (i, path) in items.iter().enumerate() {
            let row = D2D_RECT_F { left: list_r.left, top: y, right: list_r.right - 30.0, bottom: y + 32.0 };
            unsafe {
                if let Some(cb) = solid_brush(dc, d2d_color(Rgb::WHITE, 0.06)) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: row, radiusX: 8.0, radiusY: 8.0 }, &cb);
                }
            }
            let icon_entry = self
                .shelf_icons
                .entry(path.clone())
                .or_insert_with(|| quick_apps::get_file_image(path, 24))
                .clone();
            if let Some(ref fr) = icon_entry {
                if let Some(bmp) = self.surface.bitmap_for_frame(fr) {
                    unsafe {
                        let ir = D2D_RECT_F { left: row.left + 6.0, top: row.top + 5.0, right: row.left + 28.0, bottom: row.top + 27.0 };
                        ID2D1RenderTarget::DrawBitmap(dc, &bmp, Some(&ir), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                    }
                }
            }
            let name = Path::new(path).file_name().and_then(|n| n.to_str()).unwrap_or(path);
            if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::Normal, TextAlign::Left, true, false) {
                draw_text_fmt(dc, sh, name, &fmt, D2D_RECT_F { left: row.left + 34.0, right: row.right - 8.0, ..row }, white, false, false);
            }
            self.push_hit(row, HitAct::ShelfItem(i, path.clone()));

            let rem_r = D2D_RECT_F { left: list_r.right - 26.0, top: y + 4.0, right: list_r.right, bottom: y + 28.0 };
            self.draw_pill_btn(dc, sh, &s.font_family, rem_r, "×", d2d_color(Rgb::WHITE, 0.08), faint, HitAct::ShelfRemove(path.clone()));
            y += 36.0;
        }
        let content_h = y + self.scrolls.shelf - list_r.top;
        self.scrolls.shelf_max = (content_h - (list_r.bottom - list_r.top)).max(0.0);
        unsafe {
            dc.PopAxisAlignedClip();
        }
    }

    fn draw_weather_page(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &mut D2dShared,
        body: D2D_RECT_F,
        s: &AppSettings,
        white: D2D1_COLOR_F,
        sec: D2D1_COLOR_F,
        faint: D2D1_COLOR_F,
    ) {
        let ref_r = D2D_RECT_F { left: body.right - 66.0, top: body.top, right: body.right, bottom: body.top + 22.0 };
        self.draw_pill_btn(dc, sh, &s.font_family, ref_r, "Refresh", d2d_color(Rgb::WHITE, 0.1), white, HitAct::WeatherRefresh);

        let Some(rep) = self.weather.current.clone() else {
            let msg = self.weather.problem.as_deref().unwrap_or("Loading weather...");
            if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::Normal, TextAlign::Center, true, true) {
                draw_text_fmt(dc, sh, msg, &fmt, body, faint, false, false);
            }
            return;
        };

        draw_weather_icon(dc, sh, rep.kind, rep.is_day, body.left + 4.0, body.top + 4.0, 44.0);
        let unit = if rep.fahrenheit { "°F" } else { "°C" };
        if let Some(fmt) = sh.text_format(&s.font_family, 26.0, TextWeight::Light, TextAlign::Left, true, false) {
            draw_text_fmt(dc, sh, &format!("{}{unit}", rep.temperature.round() as i32), &fmt, D2D_RECT_F { left: body.left + 58.0, top: body.top, right: body.left + 170.0, bottom: body.top + 38.0 }, white, true, false);
        }
        if let Some(fmt) = sh.text_format(&s.font_family, 13.0, TextWeight::SemiBold, TextAlign::Left, false, false) {
            draw_text_fmt(dc, sh, &rep.place, &fmt, D2D_RECT_F { left: body.left + 172.0, top: body.top + 2.0, right: body.right - 74.0, bottom: body.top + 22.0 }, white, false, false);
        }
        if let Some(fmt) = sh.text_format(&s.font_family, 11.5, TextWeight::Normal, TextAlign::Left, false, false) {
            let sub = format!("{} · Feels {}°", rep.condition, rep.feels_like.round() as i32);
            draw_text_fmt(dc, sh, &sub, &fmt, D2D_RECT_F { left: body.left + 172.0, top: body.top + 22.0, right: body.right - 10.0, bottom: body.top + 40.0 }, sec, false, false);
        }

        // Hourly strip (6 slots)
        let hy = body.top + 56.0;
        let col_w = (body.right - body.left) / 6.0;
        for (i, h_item) in rep.hours.iter().take(6).enumerate() {
            let cx = body.left + i as f32 * col_w;
            if let Some(fmt) = sh.text_format(&s.font_family, 11.0, TextWeight::Normal, TextAlign::Center, true, false) {
                draw_text_fmt(dc, sh, &format!("{:02}:00", h_item.time.hour()), &fmt, D2D_RECT_F { left: cx, top: hy, right: cx + col_w, bottom: hy + 16.0 }, faint, true, false);
            }
            draw_weather_icon(dc, sh, h_item.kind, h_item.is_day, cx + (col_w - 20.0) * 0.5, hy + 20.0, 20.0);
            if let Some(fmt) = sh.text_format(&s.font_family, 12.0, TextWeight::SemiBold, TextAlign::Center, true, false) {
                draw_text_fmt(dc, sh, &format!("{}°", h_item.temperature.round() as i32), &fmt, D2D_RECT_F { left: cx, top: hy + 44.0, right: cx + col_w, bottom: hy + 62.0 }, white, true, false);
            }
        }

        // Daily rows (3-4 days)
        let mut dy = hy + 70.0;
        for d_item in rep.days.iter().take(3) {
            let row = D2D_RECT_F { left: body.left, top: dy, right: body.right, bottom: dy + 22.0 };
            if let Some(fmt) = sh.text_format(&s.font_family, 11.5, TextWeight::Normal, TextAlign::Left, true, false) {
                draw_text_fmt(dc, sh, &d_item.date.format("%a %d").to_string(), &fmt, D2D_RECT_F { right: row.left + 90.0, ..row }, sec, false, false);
            }
            draw_weather_icon(dc, sh, d_item.kind, true, row.left + 120.0, dy + 2.0, 18.0);
            if let Some(fmt) = sh.text_format(&s.font_family, 11.5, TextWeight::SemiBold, TextAlign::Right, true, false) {
                draw_text_fmt(dc, sh, &format!("{}° / {}°", d_item.min.round() as i32, d_item.max.round() as i32), &fmt, D2D_RECT_F { left: row.right - 100.0, ..row }, white, true, false);
            }
            dy += 23.0;
        }
    }

    fn draw_apps_page(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &mut D2dShared,
        body: D2D_RECT_F,
        s: &AppSettings,
        white: D2D1_COLOR_F,
        faint: D2D1_COLOR_F,
    ) {
        if s.quick_apps.is_empty() {
            if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::Normal, TextAlign::Center, true, true) {
                draw_text_fmt(dc, sh, "Pin quick apps in Settings > Quick Apps", &fmt, body, faint, false, false);
            }
            return;
        }
        let icon_sz = s.quick_app_icon_size.clamp(18.0, 40.0) as f32;
        let cell_w = 72.0;
        let cell_h = icon_sz + 28.0;
        let cols = ((body.right - body.left) / cell_w).floor().max(1.0) as usize;
        for (i, id) in s.quick_apps.iter().enumerate() {
            let col = i % cols;
            let row = i / cols;
            let cx = body.left + col as f32 * cell_w;
            let cy = body.top + row as f32 * cell_h;
            if cy + cell_h > body.bottom + 8.0 {
                break;
            }
            let cell = D2D_RECT_F { left: cx, top: cy, right: cx + cell_w - 4.0, bottom: cy + cell_h - 4.0 };
            unsafe {
                if let Some(bg) = solid_brush(dc, d2d_color(Rgb::WHITE, 0.06)) {
                    dc.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: cell, radiusX: 10.0, radiusY: 10.0 }, &bg);
                }
            }
            if let Some(fr) = quick_apps::get_icon(id, icon_sz.round() as i32) {
                if let Some(bmp) = self.surface.bitmap_for_frame(&fr) {
                    unsafe {
                        let ix = cell.left + ((cell.right - cell.left) - icon_sz) * 0.5;
                        let ir = D2D_RECT_F { left: ix, top: cell.top + 6.0, right: ix + icon_sz, bottom: cell.top + 6.0 + icon_sz };
                        ID2D1RenderTarget::DrawBitmap(dc, &bmp, Some(&ir), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                    }
                }
            }
            let name = quick_apps::get_name(id).unwrap_or_else(|| id.clone());
            if let Some(fmt) = sh.text_format(&s.font_family, 10.5, TextWeight::Normal, TextAlign::Center, true, false) {
                draw_text_fmt(dc, sh, &name, &fmt, D2D_RECT_F { left: cell.left + 4.0, top: cell.top + icon_sz + 8.0, right: cell.right - 4.0, bottom: cell.bottom - 2.0 }, white, false, false);
            }
            self.push_hit(cell, HitAct::LaunchApp(id.clone()));
        }
    }

    fn draw_wallpaper_page(
        &mut self,
        dc: &ID2D1DeviceContext,
        sh: &mut D2dShared,
        body: D2D_RECT_F,
        s: &AppSettings,
        white: D2D1_COLOR_F,
        sec: D2D1_COLOR_F,
        faint: D2D1_COLOR_F,
    ) {
        if !self.wallpaper.is_running {
            if let Some(fmt) = sh.text_format(&s.font_family, 12.5, TextWeight::Normal, TextAlign::Center, true, true) {
                draw_text_fmt(dc, sh, "Wallpaper Engine is not running", &fmt, body, faint, false, false);
            }
            return;
        }
        let preview_r = D2D_RECT_F { left: body.left, top: body.top + 8.0, right: body.left + 144.0, bottom: body.top + 96.0 };
        if let Some(ref th) = self.wallpaper.theme {
            if let Some(ref art) = th.preview {
                let still = Arc::new(art.still.clone());
                if let Some(bmp) = self.surface.bitmap_for_frame(&still) {
                    unsafe {
                        ID2D1RenderTarget::DrawBitmap(dc, &bmp, Some(&preview_r), 1.0, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None);
                    }
                }
            }
            if let Some(fmt) = sh.text_format(&s.font_family, 13.5, TextWeight::SemiBold, TextAlign::Left, false, true) {
                draw_text_fmt(dc, sh, &th.title, &fmt, D2D_RECT_F { left: preview_r.right + 14.0, top: body.top + 10.0, right: body.right, bottom: body.top + 54.0 }, white, false, false);
            }
        } else if let Some(fmt) = sh.text_format(&s.font_family, 13.0, TextWeight::SemiBold, TextAlign::Left, true, false) {
            draw_text_fmt(dc, sh, "Wallpaper Engine active", &fmt, D2D_RECT_F { left: body.left, top: body.top + 10.0, right: body.right, bottom: body.top + 40.0 }, sec, false, false);
        }

        let b1 = D2D_RECT_F { left: preview_r.right + 14.0, top: body.top + 64.0, right: preview_r.right + 114.0, bottom: body.top + 94.0 };
        let b2 = D2D_RECT_F { left: b1.right + 8.0, top: body.top + 64.0, right: b1.right + 108.0, bottom: body.top + 94.0 };
        self.draw_pill_btn(dc, sh, &s.font_family, b1, if self.wallpaper.is_paused { "Resume" } else { "Pause" }, d2d_color(Rgb::WHITE, 0.12), white, HitAct::WallpaperPause);
        self.draw_pill_btn(dc, sh, &s.font_family, b2, if self.wallpaper.is_muted { "Unmute" } else { "Mute" }, d2d_color(Rgb::WHITE, 0.12), white, HitAct::WallpaperMute);
    }

    fn apply_volume_slider(&mut self, rect: D2D_RECT_F, x: f32) {
        let frac = ((x - rect.left) / (rect.right - rect.left).max(1.0)).clamp(0.0, 1.0);
        self.volume.set_level(frac);
        self.needs_redraw = true;
    }

    fn apply_seek_slider(&mut self, rect: D2D_RECT_F, x: f32) {
        if let Some(m) = self.media.current() {
            if m.duration > Duration::ZERO {
                let frac = ((x - rect.left) / (rect.right - rect.left).max(1.0)).clamp(0.0, 1.0) as f64;
                let target = Duration::from_secs_f64(m.duration.as_secs_f64() * frac);
                self.media.seek(target);
                self.needs_redraw = true;
            }
        }
    }

    fn handle_click(&mut self, x: f32, y: f32) {
        let Some(act) = self
            .hits
            .iter()
            .rev()
            .find(|h| x >= h.rect.left && x <= h.rect.right && y >= h.rect.top && y <= h.rect.bottom)
            .map(|h| h.act.clone())
        else {
            return;
        };

        if !matches!(act, HitAct::FocusTodo | HitAct::FocusNotes) {
            self.end_typing(false);
        }

        match act {
            HitAct::PillClick => self.expand(),
            HitAct::MediaArtClick => {
                if let Some(m) = self.media.current() {
                    if !m.app_id.is_empty() && !self.ctrl.is_expanded {
                        quick_apps::launch(&m.app_id);
                    } else {
                        self.expand();
                    }
                }
            }
            HitAct::DismissTransient => {
                self.ctrl.dismiss_transient();
                self.needs_redraw = true;
            }
            HitAct::StopAlarmOrTimer => self.stop_ringing(),
            HitAct::SecondBubbleClick => self.expand(),
            HitAct::SelectPage(p) => {
                self.expand();
                self.current_page = p;
                self.needs_redraw = true;
            }
            HitAct::OpenSettings => self.open_settings(),
            HitAct::QuitApp => self.quit_app(),
            HitAct::MediaPrev => self.media.previous(),
            HitAct::MediaPlayPause => self.media.toggle_play_pause(),
            HitAct::MediaNext => self.media.next(),
            HitAct::MediaSeek(r) => {
                self.drag_seek = Some(r);
                unsafe {
                    SetCapture(self.hwnd);
                }
                self.apply_seek_slider(r, x);
            }
            HitAct::VolumeSlider(r) => {
                self.drag_volume = Some(r);
                unsafe {
                    SetCapture(self.hwnd);
                }
                self.apply_volume_slider(r, x);
            }
            HitAct::TimerPreset(sec) => {
                self.timer.start(Duration::from_secs(sec));
                self.needs_redraw = true;
            }
            HitAct::TimerAddMin => {
                self.timer.add(Duration::from_secs(60));
                self.needs_redraw = true;
            }
            HitAct::TimerPause => {
                self.timer.toggle_pause();
                self.needs_redraw = true;
            }
            HitAct::TimerCancel => {
                self.timer.cancel();
                self.needs_redraw = true;
            }
            HitAct::StopwatchToggle => {
                if self.stopwatch.is_active {
                    self.stopwatch.toggle_pause();
                } else {
                    self.stopwatch.start();
                }
                self.needs_redraw = true;
            }
            HitAct::StopwatchReset => {
                self.stopwatch.reset();
                self.needs_redraw = true;
            }
            HitAct::DismissNotif(id) => self.notifications.dismiss(id),
            HitAct::ClearNotifs => self.notifications.clear_all(),
            HitAct::CalendarRefresh => {
                let s = self.settings.borrow().clone();
                self.calendar.refresh(&s);
            }
            HitAct::OpenUrl(url) => quick_apps::open_path(&url),
            HitAct::FocusTodo => {
                self.begin_typing();
                self.todo_input.focused = true;
                self.todo_input.last_blink = Instant::now();
                self.needs_redraw = true;
            }
            HitAct::AddTodo => {
                let txt = self.todo_input.text.clone();
                if self.notes.add_todo(&txt) {
                    self.todo_input.clear();
                    self.needs_redraw = true;
                }
            }
            HitAct::ToggleTodo(id) => {
                self.notes.toggle_done(&id);
                self.needs_redraw = true;
            }
            HitAct::RemoveTodo(id) => {
                self.notes.remove_todo(&id);
                self.needs_redraw = true;
            }
            HitAct::ClearDoneTodos => {
                self.notes.clear_done();
                self.needs_redraw = true;
            }
            HitAct::FocusNotes => {
                self.begin_typing();
                self.note_input.focused = true;
                self.note_input.last_blink = Instant::now();
                self.needs_redraw = true;
            }
            HitAct::CopyNotes => {
                crate::services::clipboard::set_clipboard_text(self.hwnd, &self.note_input.text);
            }
            HitAct::ShelfItem(_, path) => {
                quick_apps::open_path(&path);
            }
            HitAct::ShelfRemove(path) => {
                self.shelf.remove(&path);
                self.needs_redraw = true;
            }
            HitAct::ShelfClear => {
                self.shelf.clear();
                self.needs_redraw = true;
            }
            HitAct::WeatherRefresh => {
                let s = self.settings.borrow().clone();
                self.weather.refresh(&s);
            }
            HitAct::LaunchApp(id) => quick_apps::launch(&id),
            HitAct::WallpaperPause => {
                let _ = self.wallpaper.toggle_pause();
                self.needs_redraw = true;
            }
            HitAct::WallpaperMute => {
                let _ = self.wallpaper.toggle_mute();
                self.needs_redraw = true;
            }
        }
    }

    fn apply_settings_update(&mut self) {
        let s = self.settings.borrow().clone();
        self.volume_keys.set_enabled(s.hide_volume_flyout);
        self.clipboard.enabled = s.copy_alerts;
        self.clipboard.read_text = s.clipboard_preview;
        self.clipboard.update();

        let err = self.hotkey.set(&s.toggle_hotkey);
        self.settings.borrow_mut().hotkey_problem = err.clone();
        self.keyboard.lock_keys_enabled = s.lock_key_alerts;
        self.keyboard.paste_enabled = s.paste_alerts;
        self.keyboard.shortcut = if err.is_some() {
            hotkey::parse_hotkey(&s.toggle_hotkey)
        } else {
            None
        };
        self.keyboard.update();

        if s.device_alerts {
            self.devices.start();
        } else {
            self.devices.stop();
        }
        if s.calendar_enabled {
            self.calendar.start(&s);
            self.calendar.refresh(&s);
        } else {
            self.calendar.stop();
        }
        if s.notifications_enabled {
            self.notifications.start();
        } else {
            self.notifications.stop();
        }
        if s.weather_enabled {
            self.weather.start(&s);
            self.weather.refresh(&s);
        } else {
            self.weather.stop();
        }

        if let Some(m) = self.media.current() {
            self.motion_art
                .update(s.motion_artwork && s.show_art_banner, &m.artist, &m.album, &m.title);
        } else {
            self.motion_art.update(false, "", "", "");
        }

        if !self.enabled_pages().contains(&self.current_page) {
            self.current_page = ExpandedPage::Home;
        }
        self.apply_window_geometry(true);
        self.update_adaptive_state();
        self.update_backdrop_mode();
        self.update_live_info();
        self.needs_redraw = true;
    }

    fn handle_tray_action(&mut self, act: TrayAction) {
        match act {
            TrayAction::OpenSettings => self.open_settings(),
            TrayAction::ToggleHide => self.toggle_hidden(),
            TrayAction::ToggleHideVolumeFlyout => {
                {
                    let mut s = self.settings.borrow_mut();
                    s.hide_volume_flyout = !s.hide_volume_flyout;
                    s.save();
                }
                self.apply_settings_update();
            }
            TrayAction::ToggleStartup => {
                startup::set_enabled(!startup::is_enabled());
            }
            TrayAction::Exit => unsafe {
                self.notes.flush();
                self.settings.borrow().save();
                let _ = DestroyWindow(self.hwnd);
                PostQuitMessage(0);
            },
        }
    }
}

fn rect_pad_left(r: D2D_RECT_F, left_pad: f32) -> D2D_RECT_F {
    D2D_RECT_F { left: r.left + left_pad, ..r }
}

unsafe extern "system" fn island_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA)
        as *mut IslandWindow;
    if ptr.is_null() {
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let st = &mut *ptr;
    let lp_x = ((lparam.0 & 0xFFFF) as i16) as f32 / st.scale_dpi;
    let lp_y = (((lparam.0 >> 16) & 0xFFFF) as i16) as f32 / st.scale_dpi;

    match msg {
        WM_MOUSEACTIVATE => LRESULT(if st.typing_active { MA_ACTIVATE } else { MA_NOACTIVATE } as isize),
        WM_NCHITTEST => {
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
            let x = pt.x as f32 / st.scale_dpi;
            let y = pt.y as f32 / st.scale_dpi;
            LRESULT(if st.point_in_interactive_region(x, y) { HTCLIENT as i32 } else { HTTRANSPARENT } as isize)
        }
        WM_TIMER => {
            if wparam.0 == TICK_TIMER_ID {
                st.tick();
            }
            LRESULT(0)
        }
        WM_PAINT => {
            let _ = windows::Win32::Graphics::Gdi::ValidateRect(Some(hwnd), None);
            st.paint(Instant::now());
            LRESULT(0)
        }
        WM_MOUSEMOVE => {
            st.last_activity_at = Instant::now();
            st.auto_hidden = false;
            if !st.pointer_inside {
                st.pointer_inside = true;
                st.hover_collapse_at = None;
                let s = st.settings.borrow();
                if !st.ctrl.is_expanded && s.expand_on_hover {
                    st.hover_expand_at = Some(Instant::now() + Duration::from_millis(s.hover_delay_ms.max(0) as u64));
                }
            }
            if let Some(r) = st.drag_volume {
                st.apply_volume_slider(r, lp_x);
                return LRESULT(0);
            }
            if let Some(r) = st.drag_seek {
                st.apply_seek_slider(r, lp_x);
                return LRESULT(0);
            }
            if let Some((ref path, start_pt)) = st.shelf_drag_candidate.clone() {
                let mut cur = POINT::default();
                let _ = GetCursorPos(&mut cur);
                if (cur.x - start_pt.x).abs() > 6 || (cur.y - start_pt.y).abs() > 6 {
                    st.shelf_drag_candidate = None;
                    st.drop_queue.dragging_out.store(true, Ordering::SeqCst);
                    let dragged = ole_drag::do_drag_drop_files(vec![path.clone()]);
                    st.drop_queue.dragging_out.store(false, Ordering::SeqCst);
                    if dragged && !st.settings.borrow().shelf_keep_after_drag {
                        st.shelf.remove(&path);
                        st.needs_redraw = true;
                    }
                }
            }
            let new_hov = st.hits.iter().rev().find(|h| lp_x >= h.rect.left && lp_x <= h.rect.right && lp_y >= h.rect.top && lp_y <= h.rect.bottom).map(|h| h.id);
            if new_hov != st.hover_id {
                st.hover_id = new_hov;
            }
            LRESULT(0)
        }
        WM_LBUTTONDOWN => {
            if st.ctrl.is_expanded && st.current_page == ExpandedPage::Shelf {
                if let Some(h) = st.hits.iter().rev().find(|h| lp_x >= h.rect.left && lp_x <= h.rect.right && lp_y >= h.rect.top && lp_y <= h.rect.bottom) {
                    if let HitAct::ShelfItem(_, ref p) = h.act {
                        let mut pt = POINT::default();
                        let _ = GetCursorPos(&mut pt);
                        st.shelf_drag_candidate = Some((p.clone(), pt));
                        return LRESULT(0);
                    }
                }
            }
            st.handle_click(lp_x, lp_y);
            LRESULT(0)
        }
        WM_LBUTTONUP => {
            if st.drag_volume.take().is_some() || st.drag_seek.take().is_some() {
                let _ = ReleaseCapture();
            }
            if let Some((_, _)) = st.shelf_drag_candidate.take() {
                st.handle_click(lp_x, lp_y);
            }
            LRESULT(0)
        }
        WM_RBUTTONUP => {
            st.collapse();
            LRESULT(0)
        }
        WM_LBUTTONDBLCLK => {
            st.open_settings();
            LRESULT(0)
        }
        WM_MOUSEWHEEL => {
            if !st.ctrl.is_expanded {
                return LRESULT(0);
            }
            let delta = ((wparam.0 >> 16) as i16) as f32;
            let now = Instant::now();
            // Scroll list first if cursor inside scrollable list
            let mut pt = POINT {
                x: (lparam.0 & 0xFFFF) as i16 as i32,
                y: ((lparam.0 >> 16) & 0xFFFF) as i16 as i32,
            };
            let _ = windows::Win32::Graphics::Gdi::ScreenToClient(hwnd, &mut pt);
            let lx = pt.x as f32 / st.scale_dpi;
            let ly = pt.y as f32 / st.scale_dpi;
            if let Some((pg, rect)) = st.scrollable_area {
                if lx >= rect.left && lx <= rect.right && ly >= rect.top && ly <= rect.bottom {
                    let (cur, max_s) = match pg {
                        ExpandedPage::Notifications => (&mut st.scrolls.notifs, st.scrolls.notifs_max),
                        ExpandedPage::Calendar => (&mut st.scrolls.calendar, st.scrolls.calendar_max),
                        ExpandedPage::Todo => (&mut st.scrolls.todo, st.scrolls.todo_max),
                        ExpandedPage::Shelf => (&mut st.scrolls.shelf, st.scrolls.shelf_max),
                        _ => (&mut st.scrolls.notifs, 0.0),
                    };
                    if max_s > 0.5 && ((delta < 0.0 && *cur < max_s - 0.5) || (delta > 0.0 && *cur > 0.5)) {
                        *cur = (*cur - delta * 0.45).clamp(0.0, max_s);
                        st.needs_redraw = true;
                        return LRESULT(0);
                    }
                }
            }
            // Page switch on mouse notch or touchpad swipe
            if now.duration_since(st.last_wheel_at) > Duration::from_millis(260) {
                st.wheel_accum = 0.0;
            }
            st.last_wheel_at = now;
            st.wheel_accum += delta;
            let is_notch = (delta as i32 % 120) == 0;
            let min_cool = if is_notch { 100 } else { 250 };
            if now.duration_since(st.last_wheel_flip_at) >= Duration::from_millis(min_cool)
                && (is_notch || st.wheel_accum.abs() >= 90.0)
            {
                let pages = st.enabled_pages();
                if let Some(pos) = pages.iter().position(|&p| p == st.current_page) {
                    let next = if st.wheel_accum < 0.0 {
                        (pos + 1) % pages.len()
                    } else {
                        (pos + pages.len() - 1) % pages.len()
                    };
                    st.current_page = pages[next];
                    st.wheel_accum = 0.0;
                    st.last_wheel_flip_at = now;
                    st.end_typing(true);
                    st.needs_redraw = true;
                }
            }
            LRESULT(0)
        }
        WM_KEYDOWN => {
            let vk = wparam.0 as u16;
            if vk == VK_ESCAPE.0 && st.ctrl.is_expanded {
                st.collapse();
                return LRESULT(0);
            }
            if st.typing_active {
                let hwnd_c = hwnd;
                if st.todo_input.focused {
                    let (ch, enter) = st.todo_input.handle_keydown(vk, hwnd_c);
                    if ch {
                        st.needs_redraw = true;
                    }
                    if enter {
                        let txt = st.todo_input.text.clone();
                        if st.notes.add_todo(&txt) {
                            st.todo_input.clear();
                        }
                        st.needs_redraw = true;
                    }
                } else if st.note_input.focused {
                    let (ch, _) = st.note_input.handle_keydown(vk, hwnd_c);
                    if ch {
                        st.notes.set_note(st.note_input.text.clone());
                        st.needs_redraw = true;
                    }
                }
            }
            LRESULT(0)
        }
        WM_CHAR => {
            if st.typing_active {
                if let Some(ch) = char::from_u32(wparam.0 as u32) {
                    if st.todo_input.focused && st.todo_input.handle_char(ch) {
                        st.needs_redraw = true;
                    } else if st.note_input.focused && st.note_input.handle_char(ch) {
                        st.notes.set_note(st.note_input.text.clone());
                        st.needs_redraw = true;
                    }
                }
            }
            LRESULT(0)
        }
        WM_HOTKEY => {
            if wparam.0 as i32 == HOTKEY_ID {
                st.toggle_hidden();
            }
            LRESULT(0)
        }
        WM_INPUT => {
            for ev in st.keyboard.handle_wm_input(lparam.0) {
                match ev {
                    KeyboardEvent::ShortcutPressed => st.toggle_hidden(),
                    KeyboardEvent::PasteShortcut => {
                        let s = st.settings.borrow().clone();
                        if s.paste_alerts {
                            st.show_info_alert("\u{E77F}", BLUE, "Pasted".into(), None, TransientPriority::CLIPBOARD, s.alert_seconds);
                        }
                    }
                    KeyboardEvent::LockToggled(k, on) => {
                        let s = st.settings.borrow().clone();
                        if s.lock_key_alerts {
                            let label = match k {
                                LockKey::CapsLock => if on { "Caps Lock on" } else { "Caps Lock off" },
                                LockKey::NumLock => if on { "Num Lock on" } else { "Num Lock off" },
                            };
                            st.show_info_alert("\u{E72E}", if on { GREEN } else { ORANGE }, label.into(), None, TransientPriority::LOCK_KEY, s.alert_seconds);
                        }
                    }
                }
            }
            LRESULT(0)
        }
        WM_CLIPBOARDUPDATE => {
            st.clipboard.on_clipboard_update();
            LRESULT(0)
        }
        WM_TRAY_CALLBACK => {
            let startup_on = startup::is_enabled();
            let s = st.settings.borrow().clone();
            if let Some(ref tray) = st.tray {
                if let Some(act) = tray.handle_message(lparam.0 as usize, st.hidden, s.hide_volume_flyout, startup_on, &s.toggle_hotkey) {
                    st.handle_tray_action(act);
                }
            }
            LRESULT(0)
        }
        WM_APP_WIN_EVENT => {
            st.update_adaptive_state();
            if st.is_app_behind {
                window_watcher::keep_on_top(hwnd, st.gpu_blur.as_ref().map(|g| g.hwnd()), false);
            }
            st.needs_redraw = true;
            LRESULT(0)
        }
        WM_APP_VOLUME_CHANGED => {
            if st.volume.poll_changed().is_some() {
                let dur = Duration::from_secs_f64(st.settings.borrow().osd_seconds.clamp(0.5, 5.0));
                st.ctrl.show_transient(IslandView::Volume, TransientPriority::OSD, dur);
                st.needs_redraw = true;
            }
            LRESULT(0)
        }
        WM_APP_DEFAULT_AUDIO_CHANGED => {
            st.volume.attach_default_endpoint();
            LRESULT(0)
        }
        WM_APP_VOLUME_KEY => {
            let vk = wparam.0 as u16;
            if vk == VK_VOLUME_MUTE.0 {
                st.volume.toggle_mute();
            } else if vk == VK_VOLUME_UP.0 {
                st.volume.step_up();
            } else if vk == VK_VOLUME_DOWN.0 {
                st.volume.step_down();
            }
            let dur = Duration::from_secs_f64(st.settings.borrow().osd_seconds.clamp(0.5, 5.0));
            st.ctrl.show_transient(IslandView::Volume, TransientPriority::OSD, dur);
            st.needs_redraw = true;
            LRESULT(0)
        }
        WM_APP_BRIGHTNESS => {
            st.brightness_pct = (wparam.0 as i32).clamp(0, 100);
            let dur = Duration::from_secs_f64(st.settings.borrow().osd_seconds.clamp(0.5, 5.0));
            st.ctrl.show_transient(IslandView::Brightness, TransientPriority::OSD, dur);
            st.needs_redraw = true;
            LRESULT(0)
        }
        WM_APP_FOCUS_CHANGED => {
            let s = st.settings.borrow().clone();
            if s.focus_alerts {
                let (title, col) = if st.focus.is_on() {
                    ("Focus Assist on", PURPLE)
                } else {
                    ("Focus Assist off", GREEN)
                };
                st.show_info_alert("\u{E708}", col, title.into(), None, TransientPriority::FOCUS, s.alert_seconds);
            }
            LRESULT(0)
        }
        WM_APP_SHELF_DRAG_OVER => {
            if st.settings.borrow().shelf_enabled {
                st.shelf_drop_hover = true;
                st.expand();
                st.current_page = ExpandedPage::Shelf;
                st.needs_redraw = true;
            }
            LRESULT(0)
        }
        WM_APP_SHELF_DRAG_LEAVE => {
            st.shelf_drop_hover = false;
            st.needs_redraw = true;
            LRESULT(0)
        }
        WM_APP_SHELF_DROP => {
            st.shelf_drop_hover = false;
            if st.settings.borrow().shelf_enabled {
                let paths: Vec<String> = st
                    .drop_queue
                    .dropped_paths
                    .lock()
                    .map(|mut g| g.drain(..).collect())
                    .unwrap_or_default();
                if !paths.is_empty() {
                    st.shelf.add(&paths);
                    st.expand();
                    st.current_page = ExpandedPage::Shelf;
                }
                st.needs_redraw = true;
            }
            LRESULT(0)
        }
        WM_APP_PRIVACY_CHANGED | WM_APP_STATUS_POKE | WM_APP_MEDIA_CHANGED | WM_APP_MEDIA_TIMELINE
        | WM_APP_DEVICE_EVENT | WM_APP_WEATHER_UPDATED | WM_APP_CALENDAR_UPDATED
        | WM_APP_NOTIFICATIONS_POKE | WM_APP_MOTION_READY => {
            st.needs_redraw = true;
            LRESULT(0)
        }
        WM_APP_UPDATE_STATE => {
            let mut s = st.settings.borrow_mut();
            let _ = st.updater.poll(&mut s);
            drop(s);
            st.update_live_info();
            if let Some(ref sw) = st.settings_win {
                sw.invalidate();
            }
            LRESULT(0)
        }
        WM_APP_SETTINGS_CHANGED => {
            st.apply_settings_update();
            LRESULT(0)
        }
        WM_APP_SETTINGS_CHECK_UPDATE => {
            let s = st.settings.borrow().clone();
            st.updater.check(&s, true);
            st.update_live_info();
            if let Some(ref sw) = st.settings_win {
                sw.invalidate();
            }
            LRESULT(0)
        }
        WM_APP_SETTINGS_INSTALL_UPDATE => {
            let _ = st.updater.install();
            st.update_live_info();
            if let Some(ref sw) = st.settings_win {
                sw.invalidate();
            }
            LRESULT(0)
        }
        WM_APP_SETTINGS_OPEN_WHATS_NEW => {
            st.whats_new_win = WhatsNewWindow::open(st.shared.clone(), None).ok();
            LRESULT(0)
        }
        WM_APP_SETTINGS_CHECK_NOTIF => {
            st.notifications.start();
            st.update_live_info();
            if let Some(ref sw) = st.settings_win {
                sw.invalidate();
            }
            LRESULT(0)
        }
        WM_APP_SETTINGS_QUIT => {
            st.quit_app();
            LRESULT(0)
        }
        WM_APP_OPEN_SETTINGS => {
            st.open_settings();
            LRESULT(0)
        }
        WM_DESTROY => {
            st.end_typing(false);
            st.notes.flush();
            st.settings.borrow().save();
            SetWindowLongPtrW(hwnd, windows::Win32::UI::WindowsAndMessaging::GWLP_USERDATA, 0);
            drop(Box::from_raw(ptr));
            LRESULT(0)
        }
        _ => DefWindowProcW(hwnd, msg, wparam, lparam),
    }
}

fn enable_hi_res_timer() {
    unsafe {
        if let Ok(hmod) = LoadLibraryW(w!("winmm.dll")) {
            if let Some(proc_fn) = GetProcAddress(hmod, windows::core::s!("timeBeginPeriod")) {
                let func: extern "system" fn(u32) -> u32 = std::mem::transmute(proc_fn);
                let _ = func(1);
            }
        }
    }
}

impl IslandWindow {
    /// Renders clean showcase screenshots into `out_dir` and exits without blocking.
    pub fn dump_screenshots(out_dir: &Path) -> bool {
        use crate::settings::IslandMode;
        let _ = std::fs::create_dir_all(out_dir);
        let shared = match D2dShared::new() {
            Ok(s) => Rc::new(RefCell::new(s)),
            Err(_) => return false,
        };
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let cls = w!("NotchFlowIslandWindow");
        ISLAND_CLASS_ONCE.call_once(|| unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpszClassName: cls,
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpfnWndProc: Some(island_wnd_proc),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        });
        let ex_style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
        let Ok(hwnd) = (unsafe {
            CreateWindowExW(
                ex_style,
                cls,
                w!("NotchFlow"),
                WS_POPUP,
                0,
                0,
                500,
                320,
                None,
                None,
                Some(hinst.into()),
                None,
            )
        }) else {
            return false;
        };
        let mut settings = AppSettings::default();
        settings.mode = IslandMode::DynamicIsland;
        settings.material = IslandMaterial::LiquidGlass;
        settings.glass_engine = GlassEngine::WallpaperCache;
        settings.surface_style = SurfaceStyle::MaterialTonal;
        settings.colorful_icons = true;
        settings.gradient_accent = true;
        settings.show_clock_in_expanded = true;
        settings.show_quit_button = true;
        settings.shadow_strength = 0.45;
        settings.outline_opacity = 0.24;

        let scale = 1.0f32;
        let base_w = 480.0f64;
        let Ok(surface) = WindowSurface::new(&shared.borrow(), hwnd, 480, 320) else {
            unsafe { let _ = DestroyWindow(hwnd); }
            return false;
        };
        let settings_rc = Rc::new(RefCell::new(settings.clone()));
        let live_info = Rc::new(RefCell::new(SettingsLiveInfo {
            glass_status: "Wallpaper Cache blur active (zero GPU overhead)".into(),
            notif_status: "Mode: Active".into(),
            update_state: crate::services::updater::UpdateState::UpToDate,
            update_version: Some("v1.3.0".into()),
            update_error: None,
        }));
        let mut island = Self {
            hwnd,
            shared: shared.clone(),
            surface,
            settings: settings_rc.clone(),
            live_info: live_info.clone(),
            monitor_rect: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
            scale_dpi: scale,
            base_w_dip: base_w,
            win_h_dip: 320.0,
            pill_bounds: D2D_RECT_F::default(),
            bubble_bounds: None,
            ctrl: StateController::new(),
            hidden: false,
            current_page: ExpandedPage::Home,
            spring_w: Spring::new(200.0, 420.0, 30.0),
            spring_h: Spring::new(34.0, 420.0, 30.0),
            spring_r: Spring::new(17.0, 420.0, 30.0),
            spring_notch: Spring::new(0.0, 420.0, 30.0),
            spring_expand: Spring::new(0.0, 420.0, 30.0),
            adaptive_opacity: 1.0,
            adaptive_target: 1.0,
            auto_hidden: false,
            last_activity_at: Instant::now(),
            tick_interval_ms: 16,
            last_frame_at: Instant::now(),
            pointer_inside: false,
            mouse_tracked: false,
            click_through: true,
            hover_expand_at: None,
            hover_collapse_at: None,
            drag_volume: None,
            drag_seek: None,
            shelf_drag_candidate: None,
            scrolls: PageScrolls::default(),
            scrollable_area: None,
            last_wheel_at: Instant::now(),
            last_wheel_flip_at: Instant::now(),
            wheel_accum: 0.0,
            gpu_blur: None,
            gpu_blur_tried: true,
            gpu_blur_probe_failed: false,
            capture: ScreenCapture::new(),
            exclude_from_capture: false,
            is_app_behind: false,
            is_fullscreen_behind: false,
            eq_bars: [0.65, 0.90, 0.50, 0.78],
            brightness_pct: 70,
            info_banner: None,
            battery_banner: None,
            active_notif_banner: None,
            alarm_ringing_label: None,
            shelf_drop_hover: false,
            prev_fg_hwnd: None,
            typing_active: false,
            todo_input: TextInput::new(false, 64),
            note_input: TextInput::new(true, 512),
            shelf_icons: HashMap::new(),
            hover_id: None,
            hits: Vec::new(),
            settings_win: None,
            whats_new_win: None,
            tray: None,
            win_watcher: None,
            drop_queue: Arc::new(ShelfDropQueue::default()),
            _drop_reg: None,
            hotkey: Hotkey::new(HOTKEY_ID),
            volume: VolumeService::new(hwnd),
            volume_keys: VolumeKeyHook::new(hwnd),
            brightness: None,
            battery: BatteryService::new(),
            audio_meter: AudioMeter::new(),
            media: MediaService::new(hwnd),
            motion_art: MotionArtworkService::new(hwnd),
            privacy: PrivacyService::new(hwnd),
            timer: TimerService::new(),
            stopwatch: StopwatchService::new(),
            alarms: AlarmService::new(),
            status: StatusService::new(hwnd),
            focus: FocusService::new(),
            clipboard: ClipboardWatcher::new(),
            keyboard: KeyboardWatcher::new(),
            devices: DeviceService::new(hwnd),
            notes: NotesService::load(),
            shelf: ShelfService::load(),
            calendar: CalendarService::new(hwnd),
            notifications: NotificationService::new(hwnd),
            weather: WeatherService::new(hwnd),
            wallpaper: WallpaperEngineService::new(),
            updater: UpdateService::new(hwnd),
            last_slow_poll: Instant::now(),
            last_wallpaper_poll: Instant::now(),
            last_clock_key: u32::MAX,
            needs_redraw: true,
        };

        // 1. Collapsed pill screenshot (paint twice so flip-sequential backbuffer has frame)
        let (cw, ch, cr) = island.compute_collapsed_size(IslandView::Clock);
        island.spring_w.value = cw;
        island.spring_h.value = ch;
        island.spring_r.value = cr;
        island.spring_notch.value = 0.0;
        island.spring_expand.value = 0.0;
        island.ctrl.is_expanded = false;
        island.surface.resize(480, 96);
        island.win_h_dip = 96.0;
        island.paint(Instant::now());
        island.paint(Instant::now());
        let ok1 = island.surface.capture_bgra().is_some_and(|(bgra, w, h)| {
            crate::ui::d2d::save_png_file(
                &out_dir.join("island-collapsed.png"),
                &bgra,
                w,
                h,
                true,
                Some((70, 0, 340, 72)),
            )
        });

        // 2. Expanded Home screenshot
        island.ctrl.is_expanded = true;
        let eh = island.expanded_height();
        let ew = island.expanded_width(&settings);
        island.spring_w.value = ew;
        island.spring_h.value = eh;
        island.spring_r.value = ISLAND_EXP_RADIUS;
        island.spring_expand.value = 1.0;
        island.surface.resize(480, (eh as u32) + 32);
        island.win_h_dip = eh + 32.0;
        island.paint(Instant::now());
        island.paint(Instant::now());
        let ok2 = island.surface.capture_bgra().is_some_and(|(bgra, w, h)| {
            crate::ui::d2d::save_png_file(
                &out_dir.join("island-expanded.png"),
                &bgra,
                w,
                h,
                true,
                None,
            )
        });

        // 3. Settings screenshot
        let ok3 = if let Some(sw) = SettingsWindow::open(hwnd, shared, settings_rc, live_info) {
            let res = sw.dump_png(&out_dir.join("settings.png"));
            unsafe { let _ = DestroyWindow(sw.hwnd); }
            res
        } else {
            false
        };

        unsafe { let _ = DestroyWindow(hwnd); }
        ok1 && ok2 && ok3
    }

    /// Renders smooth 30fps Direct2D showcase PNG sequences into `out_dir/showcase` and `out_dir/morph`.
    pub fn dump_demo_frames(out_dir: &Path) -> bool {
        use crate::services::artwork::{Artwork, DecodedFrame};
        use crate::services::media::MediaInfo;
        let showcase_dir = out_dir.join("showcase");
        let morph_dir = out_dir.join("morph");
        let _ = std::fs::create_dir_all(&showcase_dir);
        let _ = std::fs::create_dir_all(&morph_dir);

        let shared = match D2dShared::new() {
            Ok(s) => Rc::new(RefCell::new(s)),
            Err(_) => return false,
        };
        let hinst = unsafe { GetModuleHandleW(None).unwrap_or_default() };
        let cls = w!("NotchFlowIslandWindow");
        ISLAND_CLASS_ONCE.call_once(|| unsafe {
            let wc = WNDCLASSEXW {
                cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
                lpszClassName: cls,
                hInstance: hinst.into(),
                hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(),
                lpfnWndProc: Some(island_wnd_proc),
                ..Default::default()
            };
            RegisterClassExW(&wc);
        });
        let ex_style = WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_NOREDIRECTIONBITMAP;
        let Ok(hwnd) = (unsafe {
            CreateWindowExW(
                ex_style,
                cls,
                w!("NotchFlow"),
                WS_POPUP,
                0,
                0,
                520,
                290,
                None,
                None,
                Some(hinst.into()),
                None,
            )
        }) else {
            return false;
        };
        let Ok(surface) = WindowSurface::new(&shared.borrow(), hwnd, 520, 290) else {
            unsafe { let _ = DestroyWindow(hwnd); }
            return false;
        };

        let mut settings = AppSettings::default();
        settings.mode = IslandMode::DynamicIsland;
        settings.material = IslandMaterial::LiquidGlass;
        settings.glass_engine = GlassEngine::WallpaperCache;
        settings.surface_style = SurfaceStyle::MaterialTonal;
        settings.colorful_icons = true;
        settings.gradient_accent = true;
        settings.show_clock_in_expanded = true;
        settings.show_quit_button = true;
        settings.shadow_strength = 0.50;
        settings.outline_opacity = 0.28;
        settings.outline_width = 1.0;

        let settings_rc = Rc::new(RefCell::new(settings.clone()));
        let live_info = Rc::new(RefCell::new(SettingsLiveInfo::default()));
        let mut island = Self {
            hwnd,
            shared: shared.clone(),
            surface,
            settings: settings_rc.clone(),
            live_info,
            monitor_rect: RECT { left: 0, top: 0, right: 1920, bottom: 1080 },
            scale_dpi: 1.0,
            base_w_dip: 520.0,
            win_h_dip: 290.0,
            pill_bounds: D2D_RECT_F::default(),
            bubble_bounds: None,
            ctrl: StateController::new(),
            hidden: false,
            current_page: ExpandedPage::Home,
            spring_w: Spring::new(150.0, 420.0, 28.0),
            spring_h: Spring::new(34.0, 420.0, 28.0),
            spring_r: Spring::new(17.0, 420.0, 28.0),
            spring_notch: Spring::new(0.0, 420.0, 28.0),
            spring_expand: Spring::new(0.0, 400.0, 24.0),
            adaptive_opacity: 1.0,
            adaptive_target: 1.0,
            auto_hidden: false,
            last_activity_at: Instant::now(),
            tick_interval_ms: 8,
            last_frame_at: Instant::now(),
            pointer_inside: false,
            mouse_tracked: false,
            click_through: true,
            hover_expand_at: None,
            hover_collapse_at: None,
            drag_volume: None,
            drag_seek: None,
            shelf_drag_candidate: None,
            scrolls: PageScrolls::default(),
            scrollable_area: None,
            last_wheel_at: Instant::now(),
            last_wheel_flip_at: Instant::now(),
            wheel_accum: 0.0,
            gpu_blur: None,
            gpu_blur_tried: true,
            gpu_blur_probe_failed: false,
            capture: ScreenCapture::new(),
            exclude_from_capture: false,
            is_app_behind: false,
            is_fullscreen_behind: false,
            eq_bars: [0.35, 0.72, 0.48, 0.85],
            brightness_pct: 75,
            info_banner: None,
            battery_banner: None,
            active_notif_banner: None,
            alarm_ringing_label: None,
            shelf_drop_hover: false,
            prev_fg_hwnd: None,
            typing_active: false,
            todo_input: TextInput::new(false, 64),
            note_input: TextInput::new(true, 512),
            shelf_icons: HashMap::new(),
            hover_id: None,
            hits: Vec::new(),
            settings_win: None,
            whats_new_win: None,
            tray: None,
            win_watcher: None,
            drop_queue: Arc::new(ShelfDropQueue::default()),
            _drop_reg: None,
            hotkey: Hotkey::new(HOTKEY_ID),
            volume: VolumeService::new(hwnd),
            volume_keys: VolumeKeyHook::new(hwnd),
            brightness: None,
            battery: BatteryService::new(),
            audio_meter: AudioMeter::new(),
            media: MediaService::new(hwnd),
            motion_art: MotionArtworkService::new(hwnd),
            privacy: PrivacyService::new(hwnd),
            timer: TimerService::new(),
            stopwatch: StopwatchService::new(),
            alarms: AlarmService::new(),
            status: StatusService::new(hwnd),
            focus: FocusService::new(),
            clipboard: ClipboardWatcher::new(),
            keyboard: KeyboardWatcher::new(),
            devices: DeviceService::new(hwnd),
            notes: NotesService::load(),
            shelf: ShelfService::load(),
            calendar: CalendarService::new(hwnd),
            notifications: NotificationService::new(hwnd),
            weather: WeatherService::new(hwnd),
            wallpaper: WallpaperEngineService::new(),
            updater: UpdateService::new(hwnd),
            last_slow_poll: Instant::now(),
            last_wallpaper_poll: Instant::now(),
            last_clock_key: u32::MAX,
            needs_redraw: true,
        };

        // Create vibrant synthetic album cover artwork (96x96 premultiplied BGRA)
        let mut art_px = vec![0u8; 96 * 96 * 4];
        for y in 0..96u32 {
            for x in 0..96u32 {
                let fx = x as f32 / 95.0;
                let fy = y as f32 / 95.0;
                let dx = fx - 0.5;
                let dy = fy - 0.5;
                let dist = (dx * dx + dy * dy).sqrt();
                let ring = (1.0 - ((dist - 0.28).abs() * 14.0).clamp(0.0, 1.0)) * 0.55;
                let r = ((120.0 + 135.0 * fx + 80.0 * ring).clamp(0.0, 255.0)) as u8;
                let g = ((40.0 + 160.0 * fy + 110.0 * ring).clamp(0.0, 255.0)) as u8;
                let b = ((210.0 - 90.0 * fx + 45.0 * fy).clamp(0.0, 255.0)) as u8;
                let i = ((y * 96 + x) * 4) as usize;
                art_px[i] = b;
                art_px[i + 1] = g;
                art_px[i + 2] = r;
                art_px[i + 3] = 255;
            }
        }
        let demo_art = Arc::new(Artwork {
            still: DecodedFrame { width: 96, height: 96, pixels: art_px },
            frames: None,
            delays: None,
        });
        let demo_track = MediaInfo {
            app_id: String::new(),
            app_name: "Spotify".into(),
            accent: Rgb::new(0x1D, 0xB9, 0x54),
            title: "Midnight City".into(),
            artist: "M83".into(),
            album: "Hurry Up, We're Dreaming".into(),
            art: Some(demo_art),
            is_playing: true,
            can_previous: true,
            can_next: true,
            can_seek: true,
            position: Duration::from_secs(92),
            duration: Duration::from_secs(243),
            position_updated_at: Instant::now(),
        };

        let step_and_save = |isl: &mut Self, dir: &Path, idx: usize, dt: f64| -> bool {
            let s = isl.settings.borrow().clone();
            let stiffness = BASE_STIFFNESS * s.animation_speed.max(0.25);
            let damping = (2.0 * stiffness.sqrt()) * (1.0 - s.bounciness * 0.55).max(0.2);
            for sp in [&mut isl.spring_w, &mut isl.spring_h, &mut isl.spring_r, &mut isl.spring_notch] {
                sp.stiffness = stiffness;
                sp.damping = damping;
            }
            isl.spring_expand.stiffness = stiffness * 0.95;
            isl.spring_expand.damping = damping * 0.88;
            isl.spring_expand.target = if isl.ctrl.is_expanded { 1.0 } else { 0.0 };

            let is_notch = s.mode == IslandMode::Notch;
            isl.spring_notch.target = if is_notch { 1.0 } else { 0.0 };
            if isl.auto_hidden && !isl.ctrl.is_expanded {
                isl.spring_w.target = 76.0;
                isl.spring_h.target = 4.0;
                isl.spring_r.target = 2.0;
            } else if isl.ctrl.is_expanded {
                isl.spring_w.target = isl.expanded_width(&s);
                isl.spring_h.target = isl.expanded_height();
                isl.spring_r.target = (if is_notch { NOTCH_EXP_RADIUS } else { ISLAND_EXP_RADIUS }) * s.corner_roundness;
            } else {
                let (cw, ch, cr) = isl.compute_collapsed_size(isl.ctrl.current_view());
                isl.spring_w.target = cw;
                isl.spring_h.target = ch;
                isl.spring_r.target = cr;
            }
            isl.spring_w.step(dt);
            isl.spring_h.step(dt);
            isl.spring_r.step(dt);
            isl.spring_notch.step(dt);
            isl.spring_expand.step(dt);
            isl.paint(Instant::now());
            isl.paint(Instant::now());
            isl.surface.capture_bgra().is_some_and(|(bgra, w, h)| {
                crate::ui::d2d::save_png_file(
                    &dir.join(format!("frame_{idx:04}.png")),
                    &bgra,
                    w,
                    h,
                    true,
                    Some((20, 0, 480, 278)),
                )
            })
        };

        let dt = 1.0 / 30.0;

        // Sequence 1: Showcase (Clock -> Media+Equalizer -> Springy Expand + Tabs -> Collapse)
        let (cw0, ch0, cr0) = island.compute_collapsed_size(IslandView::Clock);
        island.spring_w.value = cw0;
        island.spring_h.value = ch0;
        island.spring_r.value = cr0;
        for f in 0..170usize {
            let t = f as f32 / 30.0;
            for i in 0..4 {
                island.eq_bars[i] = 0.28 + 0.68 * ((t * (5.2 + i as f32 * 1.7) + i as f32 * 1.1).sin() * 0.5 + 0.5);
            }
            if f == 16 {
                island.media.set_demo_track(Some(demo_track.clone()));
                island.ctrl.media_playing = true;
            } else if f == 34 {
                island.ctrl.timer_active = true;
            } else if f == 52 {
                island.ctrl.is_expanded = true;
                island.current_page = ExpandedPage::Home;
            } else if f == 92 {
                island.current_page = ExpandedPage::Weather;
            } else if f == 116 {
                island.current_page = ExpandedPage::Apps;
            } else if f == 136 {
                island.current_page = ExpandedPage::Home;
                island.ctrl.is_expanded = false;
            } else if f == 156 {
                island.ctrl.timer_active = false;
            }
            if !step_and_save(&mut island, &showcase_dir, f, dt) {
                unsafe { let _ = DestroyWindow(hwnd); }
                return false;
            }
        }

        // Sequence 2: Morph (Pill -> Notch -> Gradient Swatches -> Auto-Hide Peek)
        island.ctrl.is_expanded = false;
        island.ctrl.timer_active = false;
        island.ctrl.media_playing = false;
        island.media.set_demo_track(None);
        island.auto_hidden = false;
        let (cw1, ch1, cr1) = island.compute_collapsed_size(IslandView::Clock);
        island.spring_w.value = cw1;
        island.spring_h.value = ch1;
        island.spring_r.value = cr1;
        island.spring_notch.value = 0.0;
        island.spring_expand.value = 0.0;
        let swatches = ["#0A84FF", "#BF5AF2", "#30D158", "#FF9F0A"];
        for f in 0..130usize {
            match f {
                12 => {
                    let mut sm = island.settings.borrow_mut();
                    sm.mode = IslandMode::Notch;
                }
                28 => {
                    island.ctrl.is_expanded = true;
                    island.current_page = ExpandedPage::Home;
                }
                44 | 56 | 68 | 80 => {
                    let idx = (f - 44) / 12;
                    let mut sm = island.settings.borrow_mut();
                    sm.accent_source = AccentSource::Custom;
                    sm.custom_accent = swatches[idx].to_string();
                    sm.surface_style = match idx % 3 {
                        0 => SurfaceStyle::MaterialTonal,
                        1 => SurfaceStyle::FrostedEdge,
                        _ => SurfaceStyle::MaterialTonal,
                    };
                }
                88 => {
                    island.ctrl.is_expanded = false;
                    let mut sm = island.settings.borrow_mut();
                    sm.mode = IslandMode::DynamicIsland;
                    sm.custom_accent = "#0A84FF".into();
                }
                100 => {
                    island.auto_hidden = true;
                }
                114 => {
                    island.auto_hidden = false;
                }
                _ => {}
            }
            if !step_and_save(&mut island, &morph_dir, f, dt) {
                unsafe { let _ = DestroyWindow(hwnd); }
                return false;
            }
        }

        unsafe { let _ = DestroyWindow(hwnd); }
        true
    }
}
