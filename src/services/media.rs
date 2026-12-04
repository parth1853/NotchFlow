// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::color_tools::Rgb;
use crate::services::artwork::Artwork;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::HSTRING;
use windows::Foundation::TypedEventHandler;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as SessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus as PlaybackStatus,
};
use windows::Storage::Streams::{Buffer, InputStreamOptions};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_MEDIA_CHANGED: u32 = WM_APP + 27;
pub const WM_APP_MEDIA_TIMELINE: u32 = WM_APP + 28;

const SPOTIFY_GREEN: Rgb = Rgb::new(0x1D, 0xB9, 0x54);
const APPLE_MUSIC_RED: Rgb = Rgb::new(0xFA, 0x2D, 0x48);
const DEFAULT_ACCENT: Rgb = Rgb::new(0x30, 0xD1, 0x58);

#[derive(Debug, Clone)]
pub struct MediaInfo {
    pub app_id: String,
    pub app_name: String,
    pub accent: Rgb,
    pub title: String,
    pub artist: String,
    pub album: String,
    pub art: Option<Arc<Artwork>>,
    pub is_playing: bool,
    pub can_previous: bool,
    pub can_next: bool,
    pub can_seek: bool,
    pub position: Duration,
    pub duration: Duration,
    pub position_updated_at: Instant,
}

impl MediaInfo {
    pub fn estimate_position(&self, now: Instant) -> Duration {
        let mut pos = self.position;
        if self.is_playing {
            let elapsed = now.saturating_duration_since(self.position_updated_at);
            if elapsed < self.duration {
                pos += elapsed;
            }
        }
        pos.min(self.duration)
    }
}

struct WatchedSession {
    session: Session,
    playback_tok: i64,
}

pub struct MediaService {
    hwnd: HWND,
    manager: Option<SessionManager>,
    watched: Vec<WatchedSession>,
    selected: Option<Session>,
    selected_props_tok: Option<i64>,
    selected_time_tok: Option<i64>,
    art_key: Option<String>,
    art: Option<Arc<Artwork>>,
    version: u64,
    current: Option<MediaInfo>,
    sessions_dirty: Arc<AtomicBool>,
    selection_dirty: Arc<AtomicBool>,
    props_dirty: Arc<AtomicBool>,
    timeline_dirty: Arc<AtomicBool>,
    pending_result: Arc<Mutex<Option<(u64, Option<MediaInfo>, Option<(String, Option<Arc<Artwork>>)>)>>>,
}

impl MediaService {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            manager: None,
            watched: Vec::new(),
            selected: None,
            selected_props_tok: None,
            selected_time_tok: None,
            art_key: None,
            art: None,
            version: 0,
            current: None,
            sessions_dirty: Arc::new(AtomicBool::new(false)),
            selection_dirty: Arc::new(AtomicBool::new(false)),
            props_dirty: Arc::new(AtomicBool::new(false)),
            timeline_dirty: Arc::new(AtomicBool::new(false)),
            pending_result: Arc::new(Mutex::new(None)),
        }
    }

    pub fn current(&self) -> Option<&MediaInfo> {
        self.current.as_ref()
    }

    pub fn set_demo_track(&mut self, info: Option<MediaInfo>) {
        self.current = info;
    }

    pub fn start_async(&mut self) {
        let hwnd_raw = self.hwnd.0 as isize;
        let dirty = self.sessions_dirty.clone();
        std::thread::Builder::new()
            .name("gsmtc-init".into())
            .spawn(move || {
                if let Ok(op) = SessionManager::RequestAsync() {
                    if let Ok(mgr) = op.join() {
                        if let Ok(mut g) = MANAGER_SLOT.lock() {
                            *g = Some(mgr);
                        }
                        dirty.store(true, Ordering::SeqCst);
                        unsafe {
                            let _ = PostMessageW(
                                Some(HWND(hwnd_raw as *mut _)),
                                WM_APP_MEDIA_CHANGED,
                                Default::default(),
                                Default::default(),
                            );
                        }
                    }
                }
            })
            .ok();
    }

    /// Returns `(metadata_changed, timeline_changed)`.
    pub fn poll(&mut self) -> (bool, bool) {
        let mut meta_changed = false;
        let mut time_changed = false;

        if self.manager.is_none() {
            if let Ok(mut g) = MANAGER_SLOT.lock() {
                if let Some(mgr) = g.take() {
                    self.attach_manager(mgr);
                }
            }
        }

        if self.sessions_dirty.swap(false, Ordering::SeqCst) {
            self.watch_sessions();
        } else if self.selection_dirty.swap(false, Ordering::SeqCst) {
            self.select_session();
        } else if self.props_dirty.swap(false, Ordering::SeqCst) {
            self.trigger_refresh();
        }

        if self.timeline_dirty.swap(false, Ordering::SeqCst) {
            if let (Some(sel), Some(cur)) = (&self.selected, &mut self.current) {
                if let Ok(tl) = sel.GetTimelineProperties() {
                    let start = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
                    let end = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
                    let pos = tl.Position().map(|t| t.Duration).unwrap_or(0);
                    cur.duration = ticks_to_dur((end - start).max(0));
                    cur.position = ticks_to_dur((pos - start).max(0));
                    cur.position_updated_at = Instant::now();
                    time_changed = true;
                }
            }
        }

        if let Ok(mut g) = self.pending_result.lock() {
            if let Some((ver, info, new_art)) = g.take() {
                if ver == self.version {
                    if let Some((k, a)) = new_art {
                        self.art_key = Some(k);
                        self.art = a;
                    }
                    self.current = info;
                    meta_changed = true;
                }
            }
        }

        (meta_changed, time_changed)
    }

    fn attach_manager(&mut self, mgr: SessionManager) {
        let hwnd_raw = self.hwnd.0 as isize;
        let sel_d = self.selection_dirty.clone();
        let _ = mgr.CurrentSessionChanged(&TypedEventHandler::new(move |_, _| {
            sel_d.store(true, Ordering::SeqCst);
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_APP_MEDIA_CHANGED,
                    Default::default(),
                    Default::default(),
                );
            }
            Ok(())
        }));

        let ses_d = self.sessions_dirty.clone();
        let _ = mgr.SessionsChanged(&TypedEventHandler::new(move |_, _| {
            ses_d.store(true, Ordering::SeqCst);
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(hwnd_raw as *mut _)),
                    WM_APP_MEDIA_CHANGED,
                    Default::default(),
                    Default::default(),
                );
            }
            Ok(())
        }));

        self.manager = Some(mgr);
        self.watch_sessions();
    }

    fn watch_sessions(&mut self) {
        self.unwatch_all();
        let Some(mgr) = &self.manager else {
            return;
        };
        let hwnd_raw = self.hwnd.0 as isize;
        if let Ok(sessions) = mgr.GetSessions() {
            for s in sessions {
                let sel_d = self.selection_dirty.clone();
                if let Ok(tok) = s.PlaybackInfoChanged(&TypedEventHandler::new(move |_, _| {
                    sel_d.store(true, Ordering::SeqCst);
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(hwnd_raw as *mut _)),
                            WM_APP_MEDIA_CHANGED,
                            Default::default(),
                            Default::default(),
                        );
                    }
                    Ok(())
                })) {
                    self.watched.push(WatchedSession {
                        session: s,
                        playback_tok: tok,
                    });
                }
            }
        }
        self.select_session();
    }

    fn unwatch_all(&mut self) {
        for w in self.watched.drain(..) {
            let _ = w.session.RemovePlaybackInfoChanged(w.playback_tok);
        }
    }

    fn select_session(&mut self) {
        self.unsubscribe_selected();
        let next = self.pick_session();
        if let Some(ref s) = next {
            let hwnd_raw = self.hwnd.0 as isize;
            let pd = self.props_dirty.clone();
            self.selected_props_tok = s
                .MediaPropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    pd.store(true, Ordering::SeqCst);
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(hwnd_raw as *mut _)),
                            WM_APP_MEDIA_CHANGED,
                            Default::default(),
                            Default::default(),
                        );
                    }
                    Ok(())
                }))
                .ok();
            let td = self.timeline_dirty.clone();
            self.selected_time_tok = s
                .TimelinePropertiesChanged(&TypedEventHandler::new(move |_, _| {
                    td.store(true, Ordering::SeqCst);
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(hwnd_raw as *mut _)),
                            WM_APP_MEDIA_TIMELINE,
                            Default::default(),
                            Default::default(),
                        );
                    }
                    Ok(())
                }))
                .ok();
        }
        self.selected = next;
        self.trigger_refresh();
    }

    fn unsubscribe_selected(&mut self) {
        if let Some(s) = self.selected.take() {
            if let Some(t) = self.selected_props_tok.take() {
                let _ = s.RemoveMediaPropertiesChanged(t);
            }
            if let Some(t) = self.selected_time_tok.take() {
                let _ = s.RemoveTimelinePropertiesChanged(t);
            }
        }
    }

    fn pick_session(&self) -> Option<Session> {
        let mgr = self.manager.as_ref()?;
        let list = mgr.GetSessions().ok()?;
        let sessions: Vec<Session> = list.into_iter().filter(|s| !is_ignored(s)).collect();
        if sessions.is_empty() {
            return None;
        }
        let current = mgr
            .GetCurrentSession()
            .ok()
            .filter(|s| !is_ignored(s));
        if let Some(ref c) = current {
            if is_playing(c) {
                return Some(c.clone());
            }
        }
        let shown_id = self
            .selected
            .as_ref()
            .and_then(|s| s.SourceAppUserModelId().ok())
            .map(|s| s.to_string());
        let shown = shown_id.and_then(|id| {
            sessions
                .iter()
                .find(|s| s.SourceAppUserModelId().ok().map(|x| x.to_string()) == Some(id.clone()))
                .cloned()
        });
        if let Some(ref sh) = shown {
            if is_playing(sh) {
                return Some(sh.clone());
            }
        }
        sessions
            .iter()
            .find(|s| is_playing(s))
            .cloned()
            .or(shown)
            .or(current)
            .or_else(|| sessions.into_iter().next())
    }

    fn trigger_refresh(&mut self) {
        self.version += 1;
        let ver = self.version;
        let Some(session) = self.selected.clone() else {
            if let Ok(mut g) = self.pending_result.lock() {
                *g = Some((ver, None, None));
            }
            unsafe {
                let _ = PostMessageW(Some(self.hwnd), WM_APP_MEDIA_CHANGED, Default::default(), Default::default());
            }
            return;
        };

        let cached_key = self.art_key.clone();
        let cached_art = self.art.clone();
        let out = self.pending_result.clone();
        let hwnd_raw = self.hwnd.0 as isize;

        std::thread::Builder::new()
            .name("gsmtc-refresh".into())
            .spawn(move || {
                let Ok(op) = session.TryGetMediaPropertiesAsync() else {
                    return;
                };
                let Ok(props) = op.join() else {
                    return;
                };
                let app_id = session
                    .SourceAppUserModelId()
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                let title = props.Title().map(|s| s.to_string()).unwrap_or_default();
                let mut artist = props.Artist().map(|s| s.to_string()).unwrap_or_default();
                let mut album = props
                    .AlbumTitle()
                    .map(|s| s.to_string())
                    .unwrap_or_default();
                if is_apple_music(&app_id) && album.is_empty() {
                    if let Some(idx) = artist.find(" — ") {
                        album = artist[idx + " — ".len()..].to_string();
                        artist = artist[..idx].to_string();
                    }
                }

                let thumb_ref = props.Thumbnail().ok();
                let key = format!("{app_id}|{title}|{artist}|{album}|{}", thumb_ref.is_some());
                let (art, new_art) = if cached_key.as_deref() == Some(key.as_str()) {
                    (cached_art, None)
                } else {
                    let decoded = thumb_ref.and_then(|r| load_thumbnail(&r));
                    (decoded.clone(), Some((key, decoded)))
                };

                let playback = session.GetPlaybackInfo().ok();
                let timeline = session.GetTimelineProperties().ok();
                let is_playing = playback
                    .as_ref()
                    .and_then(|p| p.PlaybackStatus().ok())
                    == Some(PlaybackStatus::Playing);
                let controls = playback.as_ref().and_then(|p| p.Controls().ok());
                let can_prev = controls
                    .as_ref()
                    .and_then(|c| c.IsPreviousEnabled().ok())
                    .unwrap_or(false);
                let can_next = controls
                    .as_ref()
                    .and_then(|c| c.IsNextEnabled().ok())
                    .unwrap_or(false);
                let can_seek = controls
                    .as_ref()
                    .and_then(|c| c.IsPlaybackPositionEnabled().ok())
                    .unwrap_or(false);

                let (pos, dur) = if let Some(tl) = timeline {
                    let s = tl.StartTime().map(|t| t.Duration).unwrap_or(0);
                    let e = tl.EndTime().map(|t| t.Duration).unwrap_or(0);
                    let p = tl.Position().map(|t| t.Duration).unwrap_or(0);
                    (ticks_to_dur((p - s).max(0)), ticks_to_dur((e - s).max(0)))
                } else {
                    (Duration::ZERO, Duration::ZERO)
                };

                let info = MediaInfo {
                    app_name: friendly_app_name(&app_id),
                    accent: accent_for(&app_id),
                    app_id,
                    title,
                    artist,
                    album,
                    art,
                    is_playing,
                    can_previous: can_prev,
                    can_next: can_next,
                    can_seek,
                    position: pos,
                    duration: dur,
                    position_updated_at: Instant::now(),
                };

                if let Ok(mut g) = out.lock() {
                    *g = Some((ver, Some(info), new_art));
                }
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_MEDIA_CHANGED,
                        Default::default(),
                        Default::default(),
                    );
                }
            })
            .ok();
    }

    pub fn toggle_play_pause(&self) {
        if let Some(s) = self.selected.clone() {
            std::thread::spawn(move || {
                if let Ok(op) = s.TryTogglePlayPauseAsync() {
                    let _ = op.join();
                }
            });
        }
    }

    pub fn next(&self) {
        if let Some(s) = self.selected.clone() {
            std::thread::spawn(move || {
                if let Ok(op) = s.TrySkipNextAsync() {
                    let _ = op.join();
                }
            });
        }
    }

    pub fn previous(&self) {
        if let Some(s) = self.selected.clone() {
            std::thread::spawn(move || {
                if let Ok(op) = s.TrySkipPreviousAsync() {
                    let _ = op.join();
                }
            });
        }
    }

    pub fn seek(&self, position: Duration) {
        if let Some(s) = self.selected.clone() {
            std::thread::spawn(move || {
                let start = s
                    .GetTimelineProperties()
                    .ok()
                    .and_then(|tl| tl.StartTime().ok())
                    .map(|t| t.Duration)
                    .unwrap_or(0);
                let target_ticks = start + (position.as_nanos() / 100) as i64;
                if let Ok(op) = s.TryChangePlaybackPositionAsync(target_ticks) {
                    let _ = op.join();
                }
            });
        }
    }
}

impl Drop for MediaService {
    fn drop(&mut self) {
        self.unwatch_all();
        self.unsubscribe_selected();
        self.manager = None;
    }
}

static MANAGER_SLOT: Mutex<Option<SessionManager>> = Mutex::new(None);

fn ticks_to_dur(ticks: i64) -> Duration {
    if ticks <= 0 {
        Duration::ZERO
    } else {
        Duration::from_nanos(ticks as u64 * 100)
    }
}

fn is_ignored(s: &Session) -> bool {
    s.SourceAppUserModelId()
        .map(|id| id.to_string().to_ascii_lowercase().contains("wallpaper"))
        .unwrap_or(true)
}

fn is_playing(s: &Session) -> bool {
    s.GetPlaybackInfo()
        .ok()
        .and_then(|p| p.PlaybackStatus().ok())
        == Some(PlaybackStatus::Playing)
}

fn is_spotify(app_id: &str) -> bool {
    app_id.to_ascii_lowercase().contains("spotify")
}

fn is_apple_music(app_id: &str) -> bool {
    let l = app_id.to_ascii_lowercase();
    l.contains("applemusic") || l.contains("itunes")
}

fn accent_for(app_id: &str) -> Rgb {
    if is_spotify(app_id) {
        SPOTIFY_GREEN
    } else if is_apple_music(app_id) {
        APPLE_MUSIC_RED
    } else {
        DEFAULT_ACCENT
    }
}

fn friendly_app_name(app_id: &str) -> String {
    let l = app_id.to_ascii_lowercase();
    if is_spotify(app_id) {
        return "Spotify".into();
    }
    if is_apple_music(app_id) {
        return "Apple Music".into();
    }
    if l.contains("zunemusic") {
        return "Media Player".into();
    }
    if l.contains("chrome") {
        return "Chrome".into();
    }
    if l.contains("msedge") {
        return "Edge".into();
    }
    if l.contains("firefox") {
        return "Firefox".into();
    }
    let mut name = app_id.split('!').next().unwrap_or("");
    if name.to_ascii_lowercase().ends_with(".exe") && name.len() > 4 {
        name = &name[..name.len() - 4];
    }
    if let Some(u) = name.find('_') {
        name = &name[..u];
    }
    if let Some(d) = name.rfind('.') {
        if d + 1 < name.len() {
            name = &name[d + 1..];
        }
    }
    if name.is_empty() {
        "Media".into()
    } else {
        name.to_string()
    }
}

fn load_thumbnail(
    reference: &windows::Storage::Streams::IRandomAccessStreamReference,
) -> Option<Arc<Artwork>> {
    let stream = reference.OpenReadAsync().ok()?.join().ok()?;
    let size = stream.Size().ok()? as u32;
    if size == 0 || size > 16 * 1024 * 1024 {
        return None;
    }
    let buf = Buffer::Create(size).ok()?;
    let read_buf = stream
        .ReadAsync(&buf, size, InputStreamOptions::None)
        .ok()?
        .join()
        .ok()?;
    let len = read_buf.Length().ok()? as usize;
    let reader = windows::Storage::Streams::DataReader::FromBuffer(&read_buf).ok()?;
    let mut bytes = vec![0u8; len];
    reader.ReadBytes(&mut bytes).ok()?;
    Artwork::decode(&bytes, 480)
}

// Re-export HSTRING suppression if needed
const _: fn() = || {
    let _ = HSTRING::new();
};
