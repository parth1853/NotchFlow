// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use crate::http;
use crate::services::artwork::DecodedFrame;
use crate::services::weather::url_encode;
use crate::settings::AppSettings;
use chrono::{DateTime, Duration as ChronoDur, Utc};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{w, HSTRING, PCWSTR};
use windows::Media::MediaProperties::{MediaEncodingProfile, VideoEncodingQuality};
use windows::Media::Transcoding::MediaTranscoder;
use windows::Storage::{CreationCollisionOption, StorageFile, StorageFolder};
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::MediaFoundation::{
    IMFSourceReader, MFCreateAttributes, MFCreateSourceReaderFromURL, MFShutdown, MFStartup,
    MFVideoFormat_RGB32, MF_MT_FRAME_SIZE, MF_MT_SUBTYPE, MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MFSTARTUP_LITE, MF_VERSION,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_MOTION_READY: u32 = WM_APP + 33;

const WEB_PLAYER: &str = "https://music.apple.com";
const CATALOG_API: &str = "https://amp-api.music.apple.com/v1/catalog";
const MAX_CACHE_BYTES: u64 = 200 * 1024 * 1024;
const BROWSER_UA: &str =
    "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "PascalCase")]
struct CacheEntry {
    file: Option<String>,
    checked: String,
}

pub struct MotionArtworkService {
    hwnd: HWND,
    current_key: Option<String>,
    generation: u64,
    pending_path: Arc<Mutex<Option<(u64, PathBuf)>>>,
    dirty: Arc<AtomicBool>,
    player: Option<VideoLoopPlayer>,
}

impl MotionArtworkService {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            current_key: None,
            generation: 0,
            pending_path: Arc::new(Mutex::new(None)),
            dirty: Arc::new(AtomicBool::new(false)),
            player: None,
        }
    }

    pub fn is_ready(&self) -> bool {
        self.player.is_some()
    }

    pub fn update(&mut self, enabled: bool, artist: &str, album: &str, title: &str) {
        let key = if !enabled || artist.trim().is_empty() || (album.trim().is_empty() && title.trim().is_empty()) {
            None
        } else {
            Some(format!(
                "{}|{}|{}",
                artist,
                album,
                if album.is_empty() { title } else { "" }
            ))
        };
        if key == self.current_key {
            return;
        }
        self.current_key = key.clone();
        self.generation += 1;
        self.player = None;
        let Some(_) = key else {
            return;
        };

        let gen = self.generation;
        let a = artist.to_string();
        let al = album.to_string();
        let ti = title.to_string();
        let pending = self.pending_path.clone();
        let dirty = self.dirty.clone();
        let hwnd_raw = self.hwnd.0 as isize;

        std::thread::Builder::new()
            .name("motion-art".into())
            .spawn(move || {
                if let Some(path) = get_or_fetch_mp4(&a, &al, &ti) {
                    if let Ok(mut g) = pending.lock() {
                        *g = Some((gen, path));
                    }
                    dirty.store(true, Ordering::SeqCst);
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(hwnd_raw as *mut _)),
                            WM_APP_MOTION_READY,
                            Default::default(),
                            Default::default(),
                        );
                    }
                }
            })
            .ok();
    }

    pub fn poll_ready(&mut self) -> bool {
        if !self.dirty.swap(false, Ordering::SeqCst) {
            return false;
        }
        if let Ok(mut g) = self.pending_path.lock() {
            if let Some((gen, path)) = g.take() {
                if gen == self.generation {
                    self.player = VideoLoopPlayer::open(&path);
                    return self.player.is_some();
                }
            }
        }
        false
    }

    pub fn set_playing(&mut self, playing: bool) {
        if let Some(p) = &mut self.player {
            p.playing = playing;
        }
    }

    /// Returns the next frame if it's time (15 fps loop), or current frame.
    pub fn step_frame(&mut self, now: Instant) -> Option<Arc<DecodedFrame>> {
        self.player.as_mut()?.step(now)
    }

    pub fn current_frame(&self) -> Option<Arc<DecodedFrame>> {
        self.player.as_ref().and_then(|p| p.current.clone())
    }
}

// ---- Media Foundation looping video frame decoder (15 fps)

struct VideoLoopPlayer {
    reader: IMFSourceReader,
    width: u32,
    height: u32,
    playing: bool,
    last_frame_at: Instant,
    current: Option<Arc<DecodedFrame>>,
}

impl VideoLoopPlayer {
    fn open(path: &Path) -> Option<Self> {
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_LITE).ok()?;
            let mut attrs = None;
            MFCreateAttributes(&mut attrs, 1).ok()?;
            if let Some(ref a) = attrs {
                let _ = a.SetUINT32(&MF_READWRITE_ENABLE_HARDWARE_TRANSFORMS, 1);
            }
            let path_w: Vec<u16> = path
                .to_string_lossy()
                .encode_utf16()
                .chain(std::iter::once(0))
                .collect();
            let reader =
                MFCreateSourceReaderFromURL(PCWSTR(path_w.as_ptr()), attrs.as_ref()).ok()?;

            let media_type = windows::Win32::Media::MediaFoundation::MFCreateMediaType().ok()?;
            media_type
                .SetGUID(
                    &windows::Win32::Media::MediaFoundation::MF_MT_MAJOR_TYPE,
                    &windows::Win32::Media::MediaFoundation::MFMediaType_Video,
                )
                .ok()?;
            media_type
                .SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32)
                .ok()?;
            reader
                .SetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32, None, &media_type)
                .ok()?;

            let out_mt = reader
                .GetCurrentMediaType(MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32)
                .ok()?;
            let packed = out_mt.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
            let width = (packed >> 32) as u32;
            let height = (packed & 0xFFFF_FFFF) as u32;
            if width == 0 || height == 0 {
                return None;
            }

            let mut player = Self {
                reader,
                width,
                height,
                playing: false,
                last_frame_at: Instant::now(),
                current: None,
            };
            player.read_next_frame();
            Some(player)
        }
    }

    fn step(&mut self, now: Instant) -> Option<Arc<DecodedFrame>> {
        if self.playing && now.duration_since(self.last_frame_at) >= Duration::from_millis(66) {
            self.last_frame_at = now;
            self.read_next_frame();
        }
        self.current.clone()
    }

    fn read_next_frame(&mut self) {
        unsafe {
            let mut flags = 0u32;
            let mut sample = None;
            if self
                .reader
                .ReadSample(
                    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                    0,
                    None,
                    Some(&mut flags),
                    None,
                    Some(&mut sample),
                )
                .is_err()
            {
                return;
            }
            if (flags & 0x2) != 0 || sample.is_none() {
                // MF_SOURCE_READERF_ENDOFSTREAM -> rewind to 0 and read again
                let mut pos = windows::Win32::System::Com::StructuredStorage::PROPVARIANT::default();
                (*pos.Anonymous.Anonymous).vt = windows::Win32::System::Variant::VT_I8;
                let _ = self.reader.SetCurrentPosition(
                    &windows::core::GUID::zeroed(),
                    &pos,
                );
                let _ = self.reader.ReadSample(
                    MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32,
                    0,
                    None,
                    Some(&mut flags),
                    None,
                    Some(&mut sample),
                );
            }
            let Some(smp) = sample else {
                return;
            };
            let Ok(buf) = smp.ConvertToContiguousBuffer() else {
                return;
            };
            let mut ptr: *mut u8 = std::ptr::null_mut();
            let mut len = 0u32;
            if buf.Lock(&mut ptr, None, Some(&mut len)).is_ok() && !ptr.is_null() {
                let expected = (self.width * self.height * 4) as usize;
                if len as usize >= expected {
                    let mut pixels = std::slice::from_raw_parts(ptr, expected).to_vec();
                    for px in pixels.chunks_exact_mut(4) {
                        px[3] = 255;
                    }
                    self.current = Some(Arc::new(DecodedFrame {
                        width: self.width,
                        height: self.height,
                        pixels,
                    }));
                }
                let _ = buf.Unlock();
            }
        }
    }
}

impl Drop for VideoLoopPlayer {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
        }
    }
}

// ---- Lookup & Cache

fn cache_dir() -> PathBuf {
    AppSettings::local_appdata_dir().join("MotionArt")
}

fn index_path() -> PathBuf {
    cache_dir().join("index.json")
}

static LOOKUP_LOCK: Mutex<()> = Mutex::new(());

fn get_or_fetch_mp4(artist: &str, album: &str, title: &str) -> Option<PathBuf> {
    let key = normalize(&format!(
        "{artist}|{}",
        if album.trim().is_empty() { title } else { album }
    ));
    let _guard = LOOKUP_LOCK.lock().ok()?;
    let mut index: HashMap<String, CacheEntry> = fs::read_to_string(index_path())
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();

    if let Some(entry) = index.get(&key) {
        if let Some(ref f) = entry.file {
            let p = PathBuf::from(f);
            if p.exists() {
                return Some(p);
            }
        } else if let Ok(dt) = DateTime::parse_from_rfc3339(&entry.checked) {
            if Utc::now() - dt.with_timezone(&Utc) < ChronoDur::days(7) {
                return None;
            }
        }
    }

    let file = lookup_and_download(artist, album, title);
    index.insert(
        key,
        CacheEntry {
            file: file.as_ref().map(|p| p.to_string_lossy().to_string()),
            checked: Utc::now().to_rfc3339(),
        },
    );
    let _ = fs::create_dir_all(cache_dir());
    if let Ok(json) = serde_json::to_string(&index) {
        let _ = fs::write(index_path(), json);
    }
    trim_cache();
    file
}

fn lookup_and_download(artist: &str, album: &str, title: &str) -> Option<PathBuf> {
    let album_id = find_album_id("us", artist, album, title)?;
    let playlist = get_motion_playlist("us", &album_id)?;
    let dir = cache_dir();
    let _ = fs::create_dir_all(&dir);
    let dest = dir.join(format!("{album_id}.mp4"));
    if download_loop(&playlist, &dest) {
        Some(dest)
    } else {
        None
    }
}

fn find_album_id(storefront: &str, artist: &str, album: &str, title: &str) -> Option<String> {
    let by_album = !album.trim().is_empty();
    let term = url_encode(&format!("{artist} {}", if by_album { album } else { title }));
    let entity = if by_album { "album" } else { "song" };
    let url = format!(
        "https://itunes.apple.com/search?term={term}&entity={entity}&limit=10&country={storefront}"
    );
    let body = http::get_string(&url, BROWSER_UA, 15_000).ok()?;
    let json: serde_json::Value = serde_json::from_str(&body).ok()?;
    let results = json.get("results")?.as_array()?;
    let want_artist = normalize(artist);
    let want_name = normalize(if by_album { album } else { title });
    let mut fallback = None;

    for item in results {
        let Some(id) = item.get("collectionId").and_then(|v| v.as_i64()) else {
            continue;
        };
        let item_artist = normalize(item.get("artistName").and_then(|v| v.as_str()).unwrap_or(""));
        let item_name = normalize(
            item.get(if by_album {
                "collectionName"
            } else {
                "trackName"
            })
            .and_then(|v| v.as_str())
            .unwrap_or(""),
        );
        if item_artist.is_empty()
            || (!item_artist.contains(&want_artist) && !want_artist.contains(&item_artist))
        {
            continue;
        }
        if item_name == want_name {
            return Some(id.to_string());
        }
        if fallback.is_none()
            && (item_name.contains(&want_name) || want_name.contains(&item_name))
        {
            fallback = Some(id.to_string());
        }
    }
    fallback
}

fn get_motion_playlist(storefront: &str, album_id: &str) -> Option<String> {
    for attempt in 0..2 {
        let token = get_token(attempt > 0)?;
        let url = format!("{CATALOG_API}/{storefront}/albums/{album_id}?extend=editorialVideo");
        let auth = format!("Bearer {token}");
        let resp = http::get_with_headers(
            &url,
            BROWSER_UA,
            &[("Authorization", &auth), ("Origin", WEB_PLAYER)],
            15_000,
            4 * 1024 * 1024,
        )
        .ok()?;
        if resp.status == 401 || resp.status == 403 {
            continue;
        }
        if resp.status == 404 || !(200..300).contains(&resp.status) {
            return None;
        }
        let json: serde_json::Value = serde_json::from_slice(&resp.body).ok()?;
        let data = json.get("data")?.as_array()?;
        let video = data.first()?.get("attributes")?.get("editorialVideo")?;
        for kind in ["motionDetailSquare", "motionSquareVideo1x1"] {
            if let Some(u) = video
                .get(kind)
                .and_then(|e| e.get("video"))
                .and_then(|v| v.as_str())
            {
                if !u.is_empty() {
                    return Some(u.to_string());
                }
            }
        }
        return None;
    }
    None
}

fn get_token(force: bool) -> Option<String> {
    let token_file = cache_dir().join("token.txt");
    if !force {
        if let Ok(saved) = fs::read_to_string(&token_file) {
            let t = saved.trim().to_string();
            if !t.is_empty() {
                return Some(t);
            }
        }
    }
    let html = http::get_string(&format!("{WEB_PLAYER}/us/browse"), BROWSER_UA, 15_000).ok()?;
    let mut pos = 0;
    while let Some(rel) = html[pos..].find("src=\"/assets/index") {
        let start = pos + rel + 5;
        if let Some(end) = html[start..].find('"') {
            let script = &html[start..start + end];
            if script.ends_with(".js") {
                if let Ok(js) =
                    http::get_string(&format!("{WEB_PLAYER}{script}"), BROWSER_UA, 20_000)
                {
                    if let Some(jwt) = find_webplay_jwt(&js) {
                        let _ = fs::create_dir_all(cache_dir());
                        let _ = fs::write(&token_file, &jwt);
                        return Some(jwt);
                    }
                }
            }
            pos = start + end;
        } else {
            break;
        }
    }
    None
}

fn find_webplay_jwt(js: &str) -> Option<String> {
    let mut i = 0;
    while let Some(rel) = js[i..].find("eyJ") {
        let start = i + rel;
        let end = js[start..]
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == '-' || c == '.'))
            .unwrap_or(js.len() - start);
        let tok = &js[start..start + end];
        if tok.split('.').count() == 3 && tok.len() > 40 {
            if tok.starts_with("eyJraWQiOiJXZWJQbGF5S2lk")
                || tok.contains("V2ViUGxheUtpZA")
            {
                return Some(tok.to_string());
            }
        }
        i = start + 3;
    }
    None
}

fn download_loop(master_url: &str, dest: &Path) -> bool {
    let Ok(master) = http::get_string(master_url, BROWSER_UA, 15_000) else {
        return false;
    };
    let lines: Vec<&str> = master.lines().map(str::trim).collect();
    let mut best: Option<(u32, u64, String)> = None;
    for i in 0..lines.len().saturating_sub(1) {
        if !lines[i].starts_with("#EXT-X-STREAM-INF:") {
            continue;
        }
        if !lines[i].to_ascii_lowercase().contains("avc1") {
            continue;
        }
        let w = parse_resolution_w(lines[i]).unwrap_or(0);
        let bw = parse_attr_u64(lines[i], "BANDWIDTH=").unwrap_or(u64::MAX);
        let uri = resolve_url(master_url, lines[i + 1]);
        if w >= 480 {
            let better = best
                .as_ref()
                .is_none_or(|(bw0, b0, _)| (w, bw) < (*bw0, *b0));
            if better {
                best = Some((w, bw, uri));
            }
        }
    }
    let Some((width, _, media_url)) = best else {
        return false;
    };
    let Ok(media) = http::get_string(&media_url, BROWSER_UA, 15_000) else {
        return false;
    };
    let mut init_uri: Option<String> = None;
    let mut segs = Vec::new();
    for line in media.lines().map(str::trim) {
        if line.starts_with("#EXT-X-MAP:") {
            if let Some(s) = line.split("URI=\"").nth(1).and_then(|r| r.split('"').next()) {
                init_uri = Some(resolve_url(&media_url, s));
            }
        } else if !line.is_empty() && !line.starts_with('#') {
            segs.push(resolve_url(&media_url, line));
        }
    }
    let Some(init) = init_uri else {
        return false;
    };
    if segs.is_empty() {
        return false;
    }
    let frag = dest.with_extension("mp4.fmp4");
    {
        let Ok(mut out) = File::create(&frag) else {
            return false;
        };
        for part in std::iter::once(init).chain(segs.into_iter()) {
            let Ok(resp) = http::get_with_headers(&part, BROWSER_UA, &[], 15_000, 32 * 1024 * 1024) else {
                let _ = fs::remove_file(&frag);
                return false;
            };
            if out.write_all(&resp.body).is_err() {
                let _ = fs::remove_file(&frag);
                return false;
            }
        }
    }
    let ok = transcode_to_mp4(&frag, dest, width);
    let _ = fs::remove_file(&frag);
    ok
}

fn transcode_to_mp4(src: &Path, dest: &Path, size: u32) -> bool {
    let Some(parent) = dest.parent() else {
        return false;
    };
    let Ok(input) = StorageFile::GetFileFromPathAsync(&HSTRING::from(src.to_string_lossy().as_ref()))
        .and_then(|op| op.join())
    else {
        return false;
    };
    let Ok(folder) =
        StorageFolder::GetFolderFromPathAsync(&HSTRING::from(parent.to_string_lossy().as_ref()))
            .and_then(|op| op.join())
    else {
        return false;
    };
    let part_name = format!("{}.part", dest.file_name().unwrap_or_default().to_string_lossy());
    let Ok(output) = folder
        .CreateFileAsync(&HSTRING::from(&part_name), CreationCollisionOption::ReplaceExisting)
        .and_then(|op| op.join())
    else {
        return false;
    };
    let Ok(profile) = MediaEncodingProfile::CreateMp4(VideoEncodingQuality::Auto) else {
        return false;
    };
    let _ = profile.SetAudio(None);
    if let Ok(v) = profile.Video() {
        let _ = v.SetWidth(size);
        let _ = v.SetHeight(size);
        let _ = v.SetBitrate(1_200_000);
        if let Ok(fr) = v.FrameRate() {
            let _ = fr.SetNumerator(15);
            let _ = fr.SetDenominator(1);
        }
    }
    let Ok(transcoder) = MediaTranscoder::new() else {
        return false;
    };
    let _ = transcoder.SetHardwareAccelerationEnabled(true);
    let Ok(prep) = transcoder
        .PrepareFileTranscodeAsync(&input, &output, &profile)
        .and_then(|op| op.join())
    else {
        return false;
    };
    if !prep.CanTranscode().unwrap_or(false) {
        return false;
    }
    if prep.TranscodeAsync().and_then(|op| op.join()).is_err() {
        return false;
    }
    let part_path = parent.join(part_name);
    fs::rename(part_path, dest).is_ok()
}

fn resolve_url(base: &str, rel: &str) -> String {
    if rel.starts_with("http://") || rel.starts_with("https://") {
        return rel.to_string();
    }
    if let Some((https, host, port, path)) = http::parse_url(base) {
        let scheme = if https { "https" } else { "http" };
        let port_str = if (https && port == 443) || (!https && port == 80) {
            String::new()
        } else {
            format!(":{port}")
        };
        if rel.starts_with('/') {
            return format!("{scheme}://{host}{port_str}{rel}");
        }
        let dir = path.rsplit_once('/').map(|(d, _)| d).unwrap_or("");
        return format!("{scheme}://{host}{port_str}{dir}/{rel}");
    }
    rel.to_string()
}

fn parse_resolution_w(line: &str) -> Option<u32> {
    let r = line.split("RESOLUTION=").nth(1)?;
    let dims = r.split(',').next()?;
    dims.split('x').next()?.parse::<u32>().ok()
}

fn parse_attr_u64(line: &str, attr: &str) -> Option<u64> {
    let r = line.split(attr).nth(1)?;
    r.split(',').next()?.parse::<u64>().ok()
}

fn normalize(s: &str) -> String {
    let mut cleaned = String::with_capacity(s.len());
    let mut depth = 0i32;
    for ch in s.to_lowercase().chars() {
        if ch == '(' || ch == '[' {
            depth += 1;
            cleaned.push(' ');
        } else if (ch == ')' || ch == ']') && depth > 0 {
            depth -= 1;
            cleaned.push(' ');
        } else if depth == 0 {
            if ch.is_alphanumeric() || ch == '|' {
                cleaned.push(ch);
            } else {
                cleaned.push(' ');
            }
        }
    }
    cleaned.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn trim_cache() {
    let Ok(entries) = fs::read_dir(cache_dir()) else {
        return;
    };
    let mut files: Vec<(std::time::SystemTime, u64, PathBuf)> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            if p.extension().and_then(|s| s.to_str()) != Some("mp4") {
                return None;
            }
            let m = e.metadata().ok()?;
            Some((m.modified().ok()?, m.len(), p))
        })
        .collect();
    files.sort_by(|a, b| b.0.cmp(&a.0));
    let mut total = 0u64;
    for (_, len, path) in files {
        total += len;
        if total > MAX_CACHE_BYTES {
            let _ = fs::remove_file(path);
        }
    }
}

const _: fn() = || {
    let _ = w!("");
};
