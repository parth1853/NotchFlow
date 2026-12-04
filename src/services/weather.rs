// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::http;
use crate::settings::{AppSettings, TemperatureUnit};
use chrono::{DateTime, Local, NaiveDate, NaiveDateTime};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, PCWSTR};
use windows::Devices::Geolocation::{GeolocationAccessStatus, Geolocator, PositionAccuracy};
use windows::Win32::Foundation::HWND;
use windows::Win32::Globalization::{GetLocaleInfoEx, LOCALE_IMEASURE};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_WEATHER_UPDATED: u32 = WM_APP + 30;
const USER_AGENT: &str = "NotchFlow/1.3.0 (+https://github.com/parth1853/NotchFlow)";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WeatherKind {
    Clear,
    PartlyCloudy,
    Cloudy,
    Fog,
    Drizzle,
    Rain,
    Snow,
    Thunder,
}

#[derive(Debug, Clone)]
pub struct WeatherHour {
    pub time: NaiveDateTime,
    pub temperature: f64,
    pub kind: WeatherKind,
    pub is_day: bool,
}

#[derive(Debug, Clone)]
pub struct WeatherDay {
    pub date: NaiveDate,
    pub min: f64,
    pub max: f64,
    pub kind: WeatherKind,
}

#[derive(Debug, Clone)]
pub struct WeatherReport {
    pub place: String,
    pub temperature: f64,
    pub feels_like: f64,
    pub kind: WeatherKind,
    pub condition: String,
    pub is_day: bool,
    pub hours: Vec<WeatherHour>,
    pub days: Vec<WeatherDay>,
    pub fahrenheit: bool,
    pub updated: DateTime<Local>,
}

#[derive(Debug, Clone)]
pub struct Place {
    pub name: String,
    pub detail: String,
    pub latitude: f64,
    pub longitude: f64,
}

enum FetchOutcome {
    Report {
        report: WeatherReport,
        cached_place_update: Option<(String, String)>,
    },
    LocationError(String),
    Transient,
    Error(String),
}

pub struct WeatherService {
    hwnd: HWND,
    running: bool,
    pub current: Option<WeatherReport>,
    pub problem: Option<String>,
    last_fetch: Option<Instant>,
    next_retry: Option<Instant>,
    generation: u64,
    pending: Arc<Mutex<Option<(u64, FetchOutcome)>>>,
    dirty: Arc<AtomicBool>,
}

impl WeatherService {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            running: false,
            current: None,
            problem: None,
            last_fetch: None,
            next_retry: None,
            generation: 0,
            pending: Arc::new(Mutex::new(None)),
            dirty: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn start(&mut self, settings: &AppSettings) {
        if self.running {
            return;
        }
        self.running = true;
        self.refresh(settings);
    }

    pub fn stop(&mut self) {
        self.running = false;
        self.generation += 1;
        self.next_retry = None;
    }

    pub fn refresh(&mut self, settings: &AppSettings) {
        if !self.running {
            return;
        }
        self.generation += 1;
        let gen = self.generation;
        self.last_fetch = Some(Instant::now());
        self.next_retry = None;

        let use_device = settings.weather_use_device_location;
        let saved_lat = settings.weather_latitude;
        let saved_lon = settings.weather_longitude;
        let saved_place = settings.weather_place.clone();
        let cached_place_key = settings.weather_device_place_key.clone();
        let cached_place_name = settings.weather_device_place.clone();
        let fahrenheit = use_fahrenheit(settings.temperature_unit);
        let pending = self.pending.clone();
        let dirty = self.dirty.clone();
        let hwnd_raw = self.hwnd.0 as isize;

        std::thread::Builder::new()
            .name("weather-fetch".into())
            .spawn(move || {
                let outcome = fetch_weather(
                    use_device,
                    saved_lat,
                    saved_lon,
                    saved_place,
                    cached_place_key,
                    cached_place_name,
                    fahrenheit,
                );
                if let Ok(mut g) = pending.lock() {
                    *g = Some((gen, outcome));
                }
                dirty.store(true, Ordering::SeqCst);
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_WEATHER_UPDATED,
                        Default::default(),
                        Default::default(),
                    );
                }
            })
            .ok();
    }

    pub fn poll(&mut self, now: Instant, settings: &mut AppSettings) -> bool {
        if !self.running {
            return false;
        }
        let mut changed = false;
        if self.dirty.swap(false, Ordering::SeqCst) {
            if let Ok(mut g) = self.pending.lock() {
                if let Some((gen, outcome)) = g.take() {
                    if gen == self.generation {
                        match outcome {
                            FetchOutcome::Report {
                                report,
                                cached_place_update,
                            } => {
                                if let Some((k, v)) = cached_place_update {
                                    settings.weather_device_place_key = Some(k);
                                    settings.weather_device_place = Some(v);
                                    settings.save();
                                }
                                self.current = Some(report);
                                self.problem = None;
                                self.next_retry = None;
                            }
                            FetchOutcome::LocationError(msg) => {
                                self.problem = Some(msg);
                            }
                            FetchOutcome::Transient => {
                                self.problem = if self.current.is_none() {
                                    Some("Finding your location…".into())
                                } else {
                                    None
                                };
                                self.next_retry = Some(now + Duration::from_secs(60));
                            }
                            FetchOutcome::Error(msg) => {
                                self.problem = if self.current.is_none() {
                                    Some(msg)
                                } else {
                                    None
                                };
                            }
                        }
                        changed = true;
                    }
                }
            }
        }

        if let Some(retry) = self.next_retry {
            if now >= retry {
                self.refresh(settings);
            }
        } else if let Some(last) = self.last_fetch {
            if now.duration_since(last) >= Duration::from_secs(20 * 60) {
                self.refresh(settings);
            }
        }
        changed
    }
}

pub fn use_fahrenheit(unit: TemperatureUnit) -> bool {
    match unit {
        TemperatureUnit::Fahrenheit => true,
        TemperatureUnit::Celsius => false,
        TemperatureUnit::Auto => unsafe {
            let mut buf = [0u16; 8];
            let len = GetLocaleInfoEx(PCWSTR::null(), LOCALE_IMEASURE, Some(&mut buf));
            if len > 0 {
                let s = String::from_utf16_lossy(&buf[..(len as usize - 1)]);
                s.trim() == "1"
            } else {
                false
            }
        },
    }
}

fn fetch_weather(
    use_device: bool,
    saved_lat: Option<f64>,
    saved_lon: Option<f64>,
    saved_place: Option<String>,
    cached_place_key: Option<String>,
    cached_place_name: Option<String>,
    fahrenheit: bool,
) -> FetchOutcome {
    let (lat, lon, place, cached_update) = if !use_device {
        match (saved_lat, saved_lon) {
            (Some(la), Some(lo)) => (la, lo, saved_place.unwrap_or_default(), None),
            _ => {
                return FetchOutcome::LocationError(
                    "Choose a city for weather in Settings".into(),
                )
            }
        }
    } else {
        let Ok(op) = Geolocator::RequestAccessAsync() else {
            return FetchOutcome::Transient;
        };
        let Ok(status) = op.join() else {
            return FetchOutcome::Transient;
        };
        if status != GeolocationAccessStatus::Allowed {
            return FetchOutcome::LocationError(
                "Location is off. Turn it on in Windows, or choose a city in Settings".into(),
            );
        }
        let Ok(locator) = Geolocator::new() else {
            return FetchOutcome::Transient;
        };
        let _ = locator.SetDesiredAccuracy(PositionAccuracy::Default);
        let max_age = windows::Foundation::TimeSpan {
            Duration: 3600 * 10_000_000,
        };
        let timeout = windows::Foundation::TimeSpan {
            Duration: 15 * 10_000_000,
        };
        let Ok(pos_op) = locator.GetGeopositionAsyncWithAgeAndTimeout(max_age, timeout) else {
            return FetchOutcome::Transient;
        };
        let Ok(pos) = pos_op.join() else {
            return FetchOutcome::Transient;
        };
        let Ok(coord) = pos.Coordinate().and_then(|c| c.Point()).and_then(|p| p.Position()) else {
            return FetchOutcome::Transient;
        };
        let lat = (coord.Latitude * 100.0).round() / 100.0;
        let lon = (coord.Longitude * 100.0).round() / 100.0;
        let key = format!("{lat:.2},{lon:.2}");
        if cached_place_key.as_deref() == Some(key.as_str()) {
            if let Some(name) = cached_place_name.filter(|s| !s.is_empty()) {
                (lat, lon, name, None)
            } else if let Some(name) = reverse_geocode(lat, lon) {
                (lat, lon, name.clone(), Some((key, name)))
            } else {
                (lat, lon, "My location".to_string(), None)
            }
        } else if let Some(name) = reverse_geocode(lat, lon) {
            (lat, lon, name.clone(), Some((key, name)))
        } else {
            (lat, lon, "My location".to_string(), None)
        }
    };

    let unit_q = if fahrenheit {
        "&temperature_unit=fahrenheit"
    } else {
        ""
    };
    let url = format!(
        "https://api.open-meteo.com/v1/forecast?latitude={lat:.2}&longitude={lon:.2}\
         &current=temperature_2m,apparent_temperature,weather_code,is_day\
         &hourly=temperature_2m,weather_code,is_day&forecast_hours=13\
         &daily=weather_code,temperature_2m_max,temperature_2m_min&forecast_days=5&timezone=auto{unit_q}"
    );

    let body = match http::get_string(&url, USER_AGENT, 15_000) {
        Ok(s) => s,
        Err(_) => return FetchOutcome::Error("Weather unavailable (no connection?)".into()),
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&body) else {
        return FetchOutcome::Error("Weather data invalid".into());
    };

    let cur = &json["current"];
    let code = cur["weather_code"].as_i64().unwrap_or(3) as i32;
    let is_day = cur["is_day"].as_i64().unwrap_or(1) == 1;
    let temp = cur["temperature_2m"].as_f64().unwrap_or(0.0);
    let feels = cur["apparent_temperature"].as_f64().unwrap_or(temp);

    let mut hours = Vec::new();
    if let (Some(times), Some(temps), Some(codes), Some(days_flag)) = (
        json["hourly"]["time"].as_array(),
        json["hourly"]["temperature_2m"].as_array(),
        json["hourly"]["weather_code"].as_array(),
        json["hourly"]["is_day"].as_array(),
    ) {
        for i in 1..times.len() {
            if let Some(ts) = times[i].as_str() {
                if let Ok(dt) = NaiveDateTime::parse_from_str(ts, "%Y-%m-%dT%H:%M") {
                    hours.push(WeatherHour {
                        time: dt,
                        temperature: temps.get(i).and_then(|v| v.as_f64()).unwrap_or(temp),
                        kind: classify(codes.get(i).and_then(|v| v.as_i64()).unwrap_or(3) as i32),
                        is_day: days_flag.get(i).and_then(|v| v.as_i64()).unwrap_or(1) == 1,
                    });
                }
            }
        }
    }

    let mut days = Vec::new();
    if let (Some(dates), Some(mins), Some(maxs), Some(codes)) = (
        json["daily"]["time"].as_array(),
        json["daily"]["temperature_2m_min"].as_array(),
        json["daily"]["temperature_2m_max"].as_array(),
        json["daily"]["weather_code"].as_array(),
    ) {
        for i in 0..dates.len() {
            if let Some(ds) = dates[i].as_str() {
                if let Ok(d) = NaiveDate::parse_from_str(ds, "%Y-%m-%d") {
                    days.push(WeatherDay {
                        date: d,
                        min: mins.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0),
                        max: maxs.get(i).and_then(|v| v.as_f64()).unwrap_or(0.0),
                        kind: classify(codes.get(i).and_then(|v| v.as_i64()).unwrap_or(3) as i32),
                    });
                }
            }
        }
    }

    FetchOutcome::Report {
        report: WeatherReport {
            place,
            temperature: temp,
            feels_like: feels,
            kind: classify(code),
            condition: describe(code).to_string(),
            is_day,
            hours,
            days,
            fahrenheit,
            updated: Local::now(),
        },
        cached_place_update: cached_update,
    }
}

fn reverse_geocode(lat: f64, lon: f64) -> Option<String> {
    let url = format!(
        "https://nominatim.openstreetmap.org/reverse?format=jsonv2&zoom=10&addressdetails=1&lat={lat:.2}&lon={lon:.2}&accept-language=en"
    );
    let body = http::get_string(&url, USER_AGENT, 10_000).ok()?;
    let json: serde_json::Value = serde_json::from_str(&body).ok()?;
    let addr = json.get("address")?;
    for key in [
        "city",
        "town",
        "village",
        "municipality",
        "suburb",
        "county",
        "state_district",
        "state",
        "country",
    ] {
        if let Some(s) = addr.get(key).and_then(|v| v.as_str()) {
            if !s.is_empty() {
                return Some(s.to_string());
            }
        }
    }
    None
}

pub fn search_cities(query: &str) -> Vec<Place> {
    let encoded = url_encode(query);
    let url = format!(
        "https://geocoding-api.open-meteo.com/v1/search?count=6&language=en&name={encoded}"
    );
    let Ok(body) = http::get_string(&url, USER_AGENT, 10_000) else {
        return Vec::new();
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&body) else {
        return Vec::new();
    };
    let Some(results) = json.get("results").and_then(|v| v.as_array()) else {
        return Vec::new();
    };
    results
        .iter()
        .filter_map(|r| {
            let name = r.get("name")?.as_str()?.to_string();
            let lat = r.get("latitude")?.as_f64()?;
            let lon = r.get("longitude")?.as_f64()?;
            let mut detail_parts = Vec::new();
            if let Some(a) = r.get("admin1").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                detail_parts.push(a);
            }
            if let Some(c) = r.get("country").and_then(|v| v.as_str()).filter(|s| !s.is_empty()) {
                detail_parts.push(c);
            }
            Some(Place {
                name,
                detail: detail_parts.join(", "),
                latitude: lat,
                longitude: lon,
            })
        })
        .collect()
}

pub fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*b as char);
            }
            b' ' => out.push_str("%20"),
            _ => {
                use std::fmt::Write;
                let _ = write!(&mut out, "%{b:02X}");
            }
        }
    }
    out
}

fn classify(code: i32) -> WeatherKind {
    match code {
        0 => WeatherKind::Clear,
        1 | 2 => WeatherKind::PartlyCloudy,
        3 => WeatherKind::Cloudy,
        45 | 48 => WeatherKind::Fog,
        51..=57 => WeatherKind::Drizzle,
        61..=67 | 80..=82 => WeatherKind::Rain,
        71..=77 | 85 | 86 => WeatherKind::Snow,
        95.. => WeatherKind::Thunder,
        _ => WeatherKind::Cloudy,
    }
}

fn describe(code: i32) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly clear",
        2 => "Partly cloudy",
        3 => "Cloudy",
        45 | 48 => "Fog",
        51 | 53 | 55 => "Drizzle",
        56 | 57 => "Freezing drizzle",
        61 => "Light rain",
        63 => "Rain",
        65 => "Heavy rain",
        66 | 67 => "Freezing rain",
        71 => "Light snow",
        73 => "Snow",
        75 => "Heavy snow",
        77 => "Snow grains",
        80 | 81 => "Showers",
        82 => "Heavy showers",
        85 | 86 => "Snow showers",
        95 => "Thunderstorm",
        c if c >= 96 => "Thunderstorm with hail",
        _ => "Cloudy",
    }
}

const _: fn() = || {
    let _ = w!("");
};
