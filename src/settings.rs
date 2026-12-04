// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IslandMode {
    DynamicIsland,
    Notch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IslandMaterial {
    Opaque,
    Translucent,
    LiquidGlass,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum GlassEngine {
    Auto,
    Gpu,
    ScreenCapture,
    WallpaperCache,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SurfaceStyle {
    MaterialTonal,
    ClassicBlack,
    FrostedEdge,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AccentSource {
    Auto,
    Wallpaper,
    MediaApp,
    Custom,
    Monochrome,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClockFormat {
    System,
    TwelveHour,
    TwentyFourHour,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IdleStyle {
    Clock,
    Minimal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum PageNavigation {
    Tabs,
    Dots,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TemperatureUnit {
    Auto,
    Celsius,
    Fahrenheit,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct Alarm {
    pub time: String,
    pub enabled: bool,
    pub daily: bool,
    pub label: String,
}

impl Default for Alarm {
    fn default() -> Self {
        Self {
            time: "07:00".to_string(),
            enabled: true,
            daily: false,
            label: String::new(),
        }
    }
}

impl Alarm {
    /// Parses "HH:MM" into (hour, minute), falling back to (7, 0).
    pub fn hour_min(&self) -> (u32, u32) {
        let mut parts = self.time.trim().split(':');
        if let (Some(h), Some(m)) = (parts.next(), parts.next()) {
            if let (Ok(hh), Ok(mm)) = (h.parse::<u32>(), m.parse::<u32>()) {
                if hh < 24 && mm < 60 {
                    return (hh, mm);
                }
            }
        }
        (7, 0)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase", default)]
pub struct AppSettings {
    // Shape & material
    pub mode: IslandMode,
    pub material: IslandMaterial,
    pub background_opacity: f64,
    pub glass_tint: f64,
    pub glass_blur: f64,
    pub glass_engine: GlassEngine,
    pub gpu_blur_probe: Option<String>,
    pub glass_shine: f64,
    pub text_shadow: bool,
    pub island_scale: f64,
    pub corner_roundness: f64,
    pub outline_width: f64,
    pub outline_opacity: f64,
    pub shadow_strength: f64,

    // Adaptive background
    pub adaptive_background: bool,
    pub desktop_opacity: f64,
    pub solid_when_expanded: bool,

    // Colors
    pub accent_source: AccentSource,
    pub custom_accent: String,
    pub background_tint: f64,

    // Text & clock
    pub font_family: String,
    pub clock_format: ClockFormat,
    pub show_seconds: bool,
    pub show_date_when_idle: bool,
    pub idle_style: IdleStyle,

    // Interaction & animation
    pub expand_on_hover: bool,
    pub hover_delay_ms: i32,
    pub collapse_delay_ms: i32,
    pub animation_speed: f64,
    pub bounciness: f64,

    // Media & Wallpaper Engine
    pub show_art_banner: bool,
    pub motion_artwork: bool,
    pub wallpaper_engine_controls: bool,
    pub mute_wallpaper_during_media: bool,
    #[serde(skip_serializing)]
    pub theme_from_wallpaper: Option<bool>,

    // Alerts, position, system
    pub osd_seconds: f64,
    pub alert_seconds: f64,
    pub top_offset: f64,
    pub hide_volume_flyout: bool,
    pub toggle_hotkey: String,
    #[serde(skip)]
    pub hotkey_problem: Option<String>,
    pub device_alerts: bool,
    pub lock_key_alerts: bool,
    pub focus_alerts: bool,
    pub copy_alerts: bool,
    pub paste_alerts: bool,
    pub clipboard_preview: bool,

    // Quick apps
    pub quick_apps: Vec<String>,

    // Updates
    pub check_for_updates: bool,
    pub auto_install_updates: bool,
    pub last_update_check: Option<String>,
    pub last_run_version: Option<String>,

    // Activities
    pub click_opens_media_app: bool,
    pub show_second_activity: bool,
    pub real_waveform: bool,
    pub alarms: Vec<Alarm>,
    pub status_alerts: bool,

    // Notes & To-Do
    pub todo_enabled: bool,
    pub notes_enabled: bool,

    // File shelf
    pub shelf_enabled: bool,
    pub shelf_keep_after_drag: bool,

    // Calendar
    pub calendar_enabled: bool,
    pub calendar_ics_urls: Vec<String>,
    pub windows_calendar: bool,
    pub calendar_reminder_minutes: i32,

    // Notifications
    pub notifications_enabled: bool,
    pub notifications_hide_text: bool,
    pub notification_seconds: f64,

    // Weather
    pub weather_enabled: bool,
    pub weather_use_device_location: bool,
    pub weather_place: Option<String>,
    pub weather_device_place: Option<String>,
    pub weather_device_place_key: Option<String>,
    pub weather_latitude: Option<f64>,
    pub weather_longitude: Option<f64>,
    pub temperature_unit: TemperatureUnit,
    pub weather_in_idle_pill: bool,

    // Expanded pages & privacy
    pub page_navigation: PageNavigation,
    pub privacy_indicator: bool,
    pub quick_app_icon_size: f64,

    // Material UI, layout & auto-hide touches
    pub surface_style: SurfaceStyle,
    pub colorful_icons: bool,
    pub gradient_accent: bool,
    pub expanded_width: f64,
    pub show_clock_in_expanded: bool,
    pub show_quit_button: bool,
    pub auto_hide_idle: bool,
    pub auto_hide_delay_ms: i32,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            mode: IslandMode::DynamicIsland,
            material: IslandMaterial::Opaque,
            background_opacity: 0.7,
            glass_tint: 0.12,
            glass_blur: 0.35,
            glass_engine: GlassEngine::Auto,
            gpu_blur_probe: None,
            glass_shine: 0.3,
            text_shadow: true,
            island_scale: 1.0,
            corner_roundness: 1.0,
            outline_width: 0.0,
            outline_opacity: 0.25,
            shadow_strength: 0.0,
            adaptive_background: true,
            desktop_opacity: 0.15,
            solid_when_expanded: true,
            accent_source: AccentSource::Auto,
            custom_accent: "#0A84FF".to_string(),
            background_tint: 0.18,
            font_family: "Segoe UI Variable Text".to_string(),
            clock_format: ClockFormat::System,
            show_seconds: false,
            show_date_when_idle: false,
            idle_style: IdleStyle::Clock,
            expand_on_hover: true,
            hover_delay_ms: 120,
            collapse_delay_ms: 250,
            animation_speed: 1.0,
            bounciness: 0.35,
            show_art_banner: true,
            motion_artwork: false,
            wallpaper_engine_controls: true,
            mute_wallpaper_during_media: false,
            theme_from_wallpaper: None,
            osd_seconds: 2.0,
            alert_seconds: 3.0,
            top_offset: 0.0,
            hide_volume_flyout: false,
            toggle_hotkey: "Ctrl+Alt+I".to_string(),
            hotkey_problem: None,
            device_alerts: true,
            lock_key_alerts: true,
            focus_alerts: true,
            copy_alerts: true,
            paste_alerts: true,
            clipboard_preview: true,
            quick_apps: vec![
                "Microsoft.Windows.Explorer".to_string(),
                "windows.immersivecontrolpanel_cw5n1h2txyewy!microsoft.windows.immersivecontrolpanel"
                    .to_string(),
            ],
            check_for_updates: true,
            auto_install_updates: true,
            last_update_check: None,
            last_run_version: None,
            click_opens_media_app: false,
            show_second_activity: true,
            real_waveform: true,
            alarms: Vec::new(),
            status_alerts: true,
            todo_enabled: true,
            notes_enabled: true,
            shelf_enabled: true,
            shelf_keep_after_drag: false,
            calendar_enabled: true,
            calendar_ics_urls: Vec::new(),
            windows_calendar: true,
            calendar_reminder_minutes: 5,
            notifications_enabled: true,
            notifications_hide_text: false,
            notification_seconds: 5.0,
            weather_enabled: true,
            weather_use_device_location: true,
            weather_place: None,
            weather_device_place: None,
            weather_device_place_key: None,
            weather_latitude: None,
            weather_longitude: None,
            temperature_unit: TemperatureUnit::Auto,
            weather_in_idle_pill: true,
            page_navigation: PageNavigation::Tabs,
            privacy_indicator: true,
            quick_app_icon_size: 26.0,
            surface_style: SurfaceStyle::MaterialTonal,
            colorful_icons: true,
            gradient_accent: true,
            expanded_width: 420.0,
            show_clock_in_expanded: true,
            show_quit_button: true,
            auto_hide_idle: false,
            auto_hide_delay_ms: 1500,
        }
    }
}

impl AppSettings {
    pub const MAX_QUICK_APPS: usize = 16;

    pub fn appdata_dir() -> PathBuf {
        let base = std::env::var_os("APPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("DIsland")
    }

    pub fn local_appdata_dir() -> PathBuf {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("."));
        base.join("DIsland")
    }

    pub fn file_path() -> PathBuf {
        Self::appdata_dir().join("settings.json")
    }

    pub fn load() -> Self {
        let path = Self::file_path();
        let Ok(json) = fs::read_to_string(&path) else {
            return Self::default();
        };
        let Ok(mut settings) = serde_json::from_str::<Self>(&json) else {
            return Self::default();
        };
        if !json.contains("\"Material\"")
            && json.contains("\"BackgroundOpacity\"")
            && settings.background_opacity < 1.0
        {
            settings.material = IslandMaterial::Translucent;
        }
        if !json.contains("\"GlassBlur\"") && (settings.glass_tint - 0.3).abs() < 0.001 {
            settings.glass_tint = Self::default().glass_tint;
        }
        if settings.theme_from_wallpaper == Some(false) && !json.contains("\"AccentSource\"") {
            settings.accent_source = AccentSource::MediaApp;
        }
        settings.theme_from_wallpaper = None;
        settings
    }

    pub fn save(&self) {
        let path = Self::file_path();
        if let Some(dir) = path.parent() {
            let _ = fs::create_dir_all(dir);
        }
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = fs::write(path, json);
        }
    }

    pub fn reset_to_defaults(&mut self) {
        let d = Self::default();
        self.mode = d.mode;
        self.material = d.material;
        self.background_opacity = d.background_opacity;
        self.glass_tint = d.glass_tint;
        self.glass_blur = d.glass_blur;
        self.glass_engine = d.glass_engine;
        self.glass_shine = d.glass_shine;
        self.text_shadow = d.text_shadow;
        self.island_scale = d.island_scale;
        self.corner_roundness = d.corner_roundness;
        self.outline_width = d.outline_width;
        self.outline_opacity = d.outline_opacity;
        self.shadow_strength = d.shadow_strength;
        self.adaptive_background = d.adaptive_background;
        self.desktop_opacity = d.desktop_opacity;
        self.solid_when_expanded = d.solid_when_expanded;
        self.accent_source = d.accent_source;
        self.custom_accent = d.custom_accent;
        self.background_tint = d.background_tint;
        self.font_family = d.font_family;
        self.clock_format = d.clock_format;
        self.show_seconds = d.show_seconds;
        self.show_date_when_idle = d.show_date_when_idle;
        self.idle_style = d.idle_style;
        self.expand_on_hover = d.expand_on_hover;
        self.hover_delay_ms = d.hover_delay_ms;
        self.collapse_delay_ms = d.collapse_delay_ms;
        self.animation_speed = d.animation_speed;
        self.bounciness = d.bounciness;
        self.show_art_banner = d.show_art_banner;
        self.wallpaper_engine_controls = d.wallpaper_engine_controls;
        self.osd_seconds = d.osd_seconds;
        self.alert_seconds = d.alert_seconds;
        self.top_offset = d.top_offset;
        self.quick_app_icon_size = d.quick_app_icon_size;
        self.page_navigation = d.page_navigation;
        self.surface_style = d.surface_style;
        self.colorful_icons = d.colorful_icons;
        self.gradient_accent = d.gradient_accent;
        self.expanded_width = d.expanded_width;
        self.show_clock_in_expanded = d.show_clock_in_expanded;
        self.show_quit_button = d.show_quit_button;
        self.auto_hide_idle = d.auto_hide_idle;
        self.auto_hide_delay_ms = d.auto_hide_delay_ms;
    }
}
