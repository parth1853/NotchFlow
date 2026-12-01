// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::services::artwork::{Artwork, DecodedFrame};
use crate::services::{package_identity, quick_apps};
use chrono::{DateTime, Local, TimeZone, Utc};
use std::collections::{HashMap, HashSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::Foundation::{Size, TypedEventHandler};
use windows::Storage::Streams::{Buffer, DataReader, InputStreamOptions};
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds, UserNotification};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_NOTIFICATIONS_POKE: u32 = WM_APP + 32;

#[derive(Debug, Clone)]
pub struct IslandNotification {
    pub id: u32,
    pub app_name: String,
    pub app_id: String,
    pub title: String,
    pub body: String,
    pub time: DateTime<Local>,
    pub app_icon: Option<Arc<DecodedFrame>>,
}

pub struct NotificationService {
    hwnd: HWND,
    listener: Option<UserNotificationListener>,
    subscribed: bool,
    event_tok: Option<i64>,
    loaded: bool,
    pub items: Vec<IslandNotification>,
    pub problem: Option<String>,
    icons: Arc<Mutex<HashMap<String, Option<Arc<DecodedFrame>>>>>,
    dirty: Arc<AtomicBool>,
    syncing: Arc<AtomicBool>,
    pending: Arc<Mutex<Option<(Vec<IslandNotification>, Vec<IslandNotification>)>>>,
    last_poll: Option<Instant>,
}

impl NotificationService {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            listener: None,
            subscribed: false,
            event_tok: None,
            loaded: false,
            items: Vec::new(),
            problem: None,
            icons: Arc::new(Mutex::new(HashMap::new())),
            dirty: Arc::new(AtomicBool::new(false)),
            syncing: Arc::new(AtomicBool::new(false)),
            pending: Arc::new(Mutex::new(None)),
            last_poll: None,
        }
    }

    pub fn mode_text(&self) -> &'static str {
        if self.listener.is_none() {
            "off"
        } else if self.subscribed {
            "live"
        } else {
            "checking every 2 s"
        }
    }

    pub fn access_status_description() -> &'static str {
        match UserNotificationListener::Current()
            .and_then(|l| l.GetAccessStatus())
        {
            Ok(UserNotificationListenerAccessStatus::Allowed) => "notification access allowed",
            Ok(UserNotificationListenerAccessStatus::Denied) => {
                "notification access denied: allow it in Windows Settings > Privacy & security > Notifications"
            }
            Ok(_) => "Windows will ask for notification access",
            Err(_) => "notification access unknown",
        }
    }

    pub fn start(&mut self) {
        if self.listener.is_some() {
            return;
        }
        if !package_identity::has_identity() {
            self.problem = Some("Needs a one-time setup (Settings > Notifications)".into());
            return;
        }
        let Ok(listener) = UserNotificationListener::Current() else {
            self.problem = Some("Notifications unavailable".into());
            return;
        };
        let Ok(op) = listener.RequestAccessAsync() else {
            self.problem = Some("Notifications unavailable".into());
            return;
        };
        let Ok(access) = op.join() else {
            self.problem = Some("Notifications unavailable".into());
            return;
        };
        if access != UserNotificationListenerAccessStatus::Allowed {
            self.problem = Some(
                "Notification access is off (Windows Settings > Privacy & security > Notifications)"
                    .into(),
            );
            return;
        }

        let hwnd_raw = self.hwnd.0 as isize;
        let dirty = self.dirty.clone();
        match listener.NotificationChanged(&TypedEventHandler::new(move |_, _| {
            dirty.store(true, Ordering::SeqCst);
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_APP_NOTIFICATIONS_POKE,
                    Default::default(),
                    Default::default(),
                );
            }
            Ok(())
        })) {
            Ok(tok) => {
                self.event_tok = Some(tok);
                self.subscribed = true;
            }
            Err(_) => {
                self.subscribed = false;
            }
        }
        self.listener = Some(listener);
        self.problem = None;
        self.trigger_sync();
    }

    pub fn stop(&mut self) {
        if let (Some(l), Some(tok)) = (self.listener.take(), self.event_tok.take()) {
            let _ = l.RemoveNotificationChanged(tok);
        }
        self.listener = None;
        self.subscribed = false;
        self.loaded = false;
        self.items.clear();
    }

    pub fn dismiss(&mut self, id: u32) {
        if let Some(l) = &self.listener {
            let _ = l.RemoveNotification(id);
            self.trigger_sync();
        }
    }

    pub fn clear_all(&mut self) {
        if let Some(l) = &self.listener {
            let _ = l.ClearNotifications();
            self.trigger_sync();
        }
    }

    /// Returns `(list_changed, arrived_notifications)`.
    pub fn poll(&mut self, now: Instant) -> (bool, Vec<IslandNotification>) {
        if self.listener.is_none() {
            return (false, Vec::new());
        }

        let mut list_changed = false;
        let mut arrived_out = Vec::new();
        if let Ok(mut g) = self.pending.lock() {
            if let Some((items, arrived)) = g.take() {
                let old_ids: HashSet<u32> = self.items.iter().map(|i| i.id).collect();
                let new_ids: HashSet<u32> = items.iter().map(|i| i.id).collect();
                if old_ids != new_ids || items.len() != self.items.len() {
                    list_changed = true;
                }
                self.items = items;
                if self.loaded {
                    arrived_out = arrived;
                }
                self.loaded = true;
            }
        }

        if self.dirty.swap(false, Ordering::SeqCst) {
            self.trigger_sync();
        } else if !self.subscribed
            && self
                .last_poll
                .is_none_or(|t| now.duration_since(t) >= Duration::from_secs(2))
        {
            self.trigger_sync();
        }

        (list_changed, arrived_out)
    }

    fn trigger_sync(&mut self) {
        let Some(listener) = self.listener.clone() else {
            return;
        };
        if self.syncing.swap(true, Ordering::SeqCst) {
            self.dirty.store(true, Ordering::SeqCst);
            return;
        }
        self.last_poll = Some(Instant::now());
        let known: HashMap<u32, IslandNotification> =
            self.items.iter().map(|n| (n.id, n.clone())).collect();
        let loaded = self.loaded;
        let icons = self.icons.clone();
        let syncing = self.syncing.clone();
        let pending = self.pending.clone();
        let hwnd_raw = self.hwnd.0 as isize;

        std::thread::Builder::new()
            .name("notif-sync".into())
            .spawn(move || {
                if let Ok(op) = listener.GetNotificationsAsync(NotificationKinds::Toast) {
                    if let Ok(list) = op.join() {
                        let mut items = Vec::new();
                        let mut arrived = Vec::new();
                        for n in list {
                            let Ok(id) = n.Id() else {
                                continue;
                            };
                            if let Some(existing) = known.get(&id) {
                                items.push(existing.clone());
                                continue;
                            }
                            if let Some(item) = read_notification(&n, &icons) {
                                if loaded {
                                    arrived.push(item.clone());
                                }
                                items.push(item);
                            }
                        }
                        items.sort_by(|a, b| b.time.cmp(&a.time));
                        arrived.sort_by(|a, b| a.time.cmp(&b.time));
                        if let Ok(mut g) = pending.lock() {
                            *g = Some((items, arrived));
                        }
                    }
                }
                syncing.store(false, Ordering::SeqCst);
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_NOTIFICATIONS_POKE,
                        Default::default(),
                        Default::default(),
                    );
                }
            })
            .ok();
    }
}

impl Drop for NotificationService {
    fn drop(&mut self) {
        self.stop();
    }
}

fn read_notification(
    n: &UserNotification,
    icons: &Arc<Mutex<HashMap<String, Option<Arc<DecodedFrame>>>>>,
) -> Option<IslandNotification> {
    let id = n.Id().ok()?;
    let notif = n.Notification().ok()?;
    let visual = notif.Visual().ok()?;
    let generic = KnownNotificationBindings::ToastGeneric().ok()?;
    let binding = visual.GetBinding(&generic).ok()?;
    let text_els = binding.GetTextElements().ok()?;
    let mut texts = Vec::new();
    for el in text_els {
        if let Ok(t) = el.Text() {
            let s = t.to_string();
            if !s.trim().is_empty() {
                texts.push(s);
            }
        }
    }
    if texts.is_empty() {
        return None;
    }

    let mut app_name = "App".to_string();
    let mut app_id = String::new();
    if let Ok(info) = n.AppInfo() {
        if let Ok(di) = info.DisplayInfo() {
            if let Ok(dn) = di.DisplayName() {
                app_name = dn.to_string();
            }
        }
        if let Ok(aid) = info.AppUserModelId() {
            app_id = aid.to_string();
        }
    }

    let epoch_diff_secs: i64 = 11_644_473_600;
    let ut = n.CreationTime().map(|t| t.UniversalTime).unwrap_or(0);
    let unix_secs = (ut / 10_000_000) - epoch_diff_secs;
    let time = Utc
        .timestamp_opt(unix_secs, 0)
        .single()
        .unwrap_or_else(Utc::now)
        .with_timezone(&Local);

    let icon = load_icon(n, &app_id, icons);
    let title = texts[0].clone();
    let body = texts[1..].join("\n");

    Some(IslandNotification {
        id,
        app_name,
        app_id,
        title,
        body,
        time,
        app_icon: icon,
    })
}

fn load_icon(
    n: &UserNotification,
    app_id: &str,
    icons: &Arc<Mutex<HashMap<String, Option<Arc<DecodedFrame>>>>>,
) -> Option<Arc<DecodedFrame>> {
    if !app_id.is_empty() {
        if let Ok(g) = icons.lock() {
            if let Some(cached) = g.get(app_id) {
                return cached.clone();
            }
        }
    }
    let mut icon: Option<Arc<DecodedFrame>> = None;
    if let Ok(info) = n.AppInfo() {
        if let Ok(di) = info.DisplayInfo() {
            if let Ok(logo) = di.GetLogo(Size {
                Width: 64.0,
                Height: 64.0,
            }) {
                if let Ok(stream) = logo.OpenReadAsync().and_then(|op| op.join()) {
                    if let Ok(size) = stream.Size() {
                        if size > 0 && size < 4 * 1024 * 1024 {
                            if let Ok(buf) = Buffer::Create(size as u32) {
                                if let Ok(rb) = stream
                                    .ReadAsync(&buf, size as u32, InputStreamOptions::None)
                                    .and_then(|op| op.join())
                                {
                                    if let Ok(len) = rb.Length() {
                                        if let Ok(reader) = DataReader::FromBuffer(&rb) {
                                            let mut bytes = vec![0u8; len as usize];
                                            if reader.ReadBytes(&mut bytes).is_ok() {
                                                if let Some(art) = Artwork::decode(&bytes, 64) {
                                                    icon = Some(Arc::new(quick_apps::fit_logo(
                                                        &art.still, 64,
                                                    )));
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    if icon.is_none() && !app_id.is_empty() {
        icon = quick_apps::get_icon(app_id, 64);
    }
    if !app_id.is_empty() {
        if let Ok(mut g) = icons.lock() {
            g.insert(app_id.to_string(), icon.clone());
        }
    }
    icon
}
