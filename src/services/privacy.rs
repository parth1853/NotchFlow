// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use windows::core::{implement, w, Interface, BOOL, PCSTR, PCWSTR};
use windows::Win32::Foundation::{CloseHandle, HWND, LPARAM, WPARAM};
use windows::Win32::Media::Audio::{
    eCapture, IAudioSessionControl, IAudioSessionControl2, IAudioSessionEvents,
    IAudioSessionEvents_Impl, IAudioSessionManager2, IAudioSessionNotification,
    IAudioSessionNotification_Impl, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, AudioSessionDisconnectReason,
    AudioSessionState, AudioSessionStateActive, AudioSessionStateExpired, DEVICE_STATE,
    DEVICE_STATE_ACTIVE, EDataFlow, ERole,
};
use windows::Win32::Media::MediaFoundation::{
    IMFSensorActivitiesReport, IMFSensorActivitiesReportCallback,
    IMFSensorActivitiesReportCallback_Impl, IMFSensorActivityMonitor,
    MFCreateSensorActivityMonitor, MFShutdown, MFStartup, MFSTARTUP_LITE, MF_VERSION,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Threading::{
    GetCurrentProcessId, OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32,
    PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};
use windows::Win32::Foundation::PROPERTYKEY;

pub const WM_APP_PRIVACY_CHANGED: u32 = WM_APP + 25;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct SensorUse {
    pub microphone_apps: Vec<String>,
    pub camera_apps: Vec<String>,
}

impl SensorUse {
    pub fn mic_in_use(&self) -> bool {
        !self.microphone_apps.is_empty()
    }
    pub fn camera_in_use(&self) -> bool {
        !self.camera_apps.is_empty()
    }
}

pub struct PrivacyService {
    hwnd: HWND,
    own_pid: u32,
    running: bool,
    current: SensorUse,
    dirty: Arc<AtomicBool>,
    names_cache: HashMap<u32, String>,
    mic: Option<MicrophoneWatcher>,
    cam: Option<CameraWatcher>,
}

impl PrivacyService {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            own_pid: unsafe { GetCurrentProcessId() },
            running: false,
            current: SensorUse::default(),
            dirty: Arc::new(AtomicBool::new(false)),
            names_cache: HashMap::new(),
            mic: None,
            cam: None,
        }
    }

    pub fn current(&self) -> &SensorUse {
        &self.current
    }

    pub fn start(&mut self) {
        if self.running {
            return;
        }
        self.running = true;
        self.mic = MicrophoneWatcher::new(self.hwnd, self.dirty.clone()).ok();
        self.cam = CameraWatcher::new(self.hwnd, self.dirty.clone()).ok();
        self.current = self.read();
    }

    pub fn stop(&mut self) {
        if !self.running {
            return;
        }
        self.running = false;
        self.mic = None;
        self.cam = None;
        self.current = SensorUse::default();
    }

    pub fn poll(&mut self) -> Option<(SensorUse, SensorUse)> {
        if !self.running || !self.dirty.swap(false, Ordering::SeqCst) {
            return None;
        }
        let next = self.read();
        if next == self.current {
            return None;
        }
        let old = std::mem::replace(&mut self.current, next.clone());
        Some((old, next))
    }

    fn read(&mut self) -> SensorUse {
        let mic_pids = self
            .mic
            .as_mut()
            .map(|m| m.active_pids())
            .unwrap_or_default();
        let cam_pids = self.cam.as_ref().map(|c| c.active_pids()).unwrap_or_default();
        SensorUse {
            microphone_apps: self.names(&mic_pids),
            camera_apps: self.names(&cam_pids),
        }
    }

    fn names(&mut self, pids: &[u32]) -> Vec<String> {
        let mut set = HashSet::new();
        let mut out = Vec::new();
        for &pid in pids {
            if pid == 0 || pid == self.own_pid {
                continue;
            }
            let name = self.process_name(pid);
            if set.insert(name.to_lowercase()) {
                out.push(name);
            }
        }
        out.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
        out
    }

    fn process_name(&mut self, pid: u32) -> String {
        if let Some(cached) = self.names_cache.get(&pid) {
            return cached.clone();
        }
        let mut name = format!("Process {pid}");
        let mut current = pid;
        for _ in 0..4 {
            let Some((path, parent)) = image_path_and_parent(current) else {
                break;
            };
            let fname = Path::new(&path)
                .file_name()
                .and_then(|s| s.to_str())
                .unwrap_or("");
            if fname.eq_ignore_ascii_case("msedgewebview2.exe") && parent != 0 {
                current = parent;
                continue;
            }
            if let Some(desc) = file_description(&path) {
                name = desc;
            } else if let Some(stem) = Path::new(&path).file_stem().and_then(|s| s.to_str()) {
                name = stem.to_string();
            }
            break;
        }
        if self.names_cache.len() > 256 {
            self.names_cache.clear();
        }
        self.names_cache.insert(pid, name.clone());
        name
    }
}

fn poke(hwnd_raw: isize, dirty: &AtomicBool) {
    if !dirty.swap(true, Ordering::SeqCst) {
        unsafe {
            let _ = PostMessageW(
                Some(HWND(hwnd_raw as *mut _)),
                WM_APP_PRIVACY_CHANGED,
                WPARAM(0),
                LPARAM(0),
            );
        }
    }
}

// ---- Microphone watcher

struct SessionEntry {
    session: IAudioSessionControl2,
    events: IAudioSessionEvents,
}

struct MicrophoneWatcher {
    enumerator: IMMDeviceEnumerator,
    notif_client: IMMNotificationClient,
    session_notif: IAudioSessionNotification,
    managers: HashMap<String, IAudioSessionManager2>,
    sessions: Vec<SessionEntry>,
    hwnd_raw: isize,
    dirty: Arc<AtomicBool>,
}

#[implement(IAudioSessionNotification)]
struct MicSessionNotif {
    hwnd_raw: isize,
    dirty: Arc<AtomicBool>,
}

impl IAudioSessionNotification_Impl for MicSessionNotif_Impl {
    fn OnSessionCreated(&self, _: windows_core::Ref<'_, IAudioSessionControl>) -> windows::core::Result<()> {
        poke(self.hwnd_raw, &self.dirty);
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct MicEndpointNotif {
    hwnd_raw: isize,
    dirty: Arc<AtomicBool>,
}

impl IMMNotificationClient_Impl for MicEndpointNotif_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        poke(self.hwnd_raw, &self.dirty);
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        poke(self.hwnd_raw, &self.dirty);
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        poke(self.hwnd_raw, &self.dirty);
        Ok(())
    }
    fn OnDefaultDeviceChanged(&self, _: EDataFlow, _: ERole, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

#[implement(IAudioSessionEvents)]
struct MicSessionEvents {
    hwnd_raw: isize,
    dirty: Arc<AtomicBool>,
}

impl IAudioSessionEvents_Impl for MicSessionEvents_Impl {
    fn OnDisplayNameChanged(&self, _: &PCWSTR, _: *const windows::core::GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnIconPathChanged(&self, _: &PCWSTR, _: *const windows::core::GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnSimpleVolumeChanged(&self, _: f32, _: BOOL, _: *const windows::core::GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnChannelVolumeChanged(&self, _: u32, _: *const f32, _: u32, _: *const windows::core::GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnGroupingParamChanged(&self, _: *const windows::core::GUID, _: *const windows::core::GUID) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnStateChanged(&self, _: AudioSessionState) -> windows::core::Result<()> {
        poke(self.hwnd_raw, &self.dirty);
        Ok(())
    }
    fn OnSessionDisconnected(&self, _: AudioSessionDisconnectReason) -> windows::core::Result<()> {
        poke(self.hwnd_raw, &self.dirty);
        Ok(())
    }
}

impl MicrophoneWatcher {
    fn new(hwnd: HWND, dirty: Arc<AtomicBool>) -> windows::core::Result<Self> {
        let hwnd_raw = hwnd.0 as isize;
        unsafe {
            let enumerator: IMMDeviceEnumerator =
                CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
            let notif_client: IMMNotificationClient = MicEndpointNotif {
                hwnd_raw,
                dirty: dirty.clone(),
            }
            .into();
            enumerator.RegisterEndpointNotificationCallback(&notif_client)?;
            let session_notif: IAudioSessionNotification = MicSessionNotif {
                hwnd_raw,
                dirty: dirty.clone(),
            }
            .into();
            let mut w = Self {
                enumerator,
                notif_client,
                session_notif,
                managers: HashMap::new(),
                sessions: Vec::new(),
                hwnd_raw,
                dirty,
            };
            w.refresh();
            Ok(w)
        }
    }

    fn active_pids(&mut self) -> Vec<u32> {
        self.refresh();
        let mut pids = Vec::new();
        for entry in &self.sessions {
            unsafe {
                if let Ok(state) = entry.session.GetState() {
                    if state == AudioSessionStateActive {
                        if let Ok(pid) = entry.session.GetProcessId() {
                            pids.push(pid);
                        }
                    }
                }
            }
        }
        pids
    }

    fn refresh(&mut self) {
        unsafe {
            let Ok(col) = self
                .enumerator
                .EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE)
            else {
                return;
            };
            let Ok(count) = col.GetCount() else {
                return;
            };
            for i in 0..count {
                let Ok(device) = col.Item(i) else {
                    continue;
                };
                let Ok(id_p) = device.GetId() else {
                    continue;
                };
                let id = id_p.to_string().unwrap_or_default();
                windows::Win32::System::Com::CoTaskMemFree(Some(id_p.0 as *const _));

                if !self.managers.contains_key(&id) {
                    if let Ok(mgr) = device.Activate::<IAudioSessionManager2>(CLSCTX_ALL, None) {
                        let _ = mgr.GetSessionEnumerator();
                        let _ = mgr.RegisterSessionNotification(&self.session_notif);
                        self.managers.insert(id.clone(), mgr);
                    }
                }
                if let Some(mgr) = self.managers.get(&id) {
                    if let Ok(enumr) = mgr.GetSessionEnumerator() {
                        if let Ok(scount) = enumr.GetCount() {
                            for s in 0..scount {
                                let Ok(ctrl) = enumr.GetSession(s) else {
                                    continue;
                                };
                                let Ok(s2) = ctrl.cast::<IAudioSessionControl2>() else {
                                    continue;
                                };
                                if self.sessions.iter().any(|e| same_session(&e.session, &s2)) {
                                    continue;
                                }
                                let events: IAudioSessionEvents = MicSessionEvents {
                                    hwnd_raw: self.hwnd_raw,
                                    dirty: self.dirty.clone(),
                                }
                                .into();
                                let _ = s2.RegisterAudioSessionNotification(&events);
                                self.sessions.push(SessionEntry {
                                    session: s2,
                                    events,
                                });
                            }
                        }
                    }
                }
            }

            self.sessions.retain(|e| {
                let expired = match e.session.GetState() {
                    Ok(st) => st == AudioSessionStateExpired,
                    Err(_) => true,
                };
                if expired {
                    let _ = e.session.UnregisterAudioSessionNotification(&e.events);
                }
                !expired
            });
        }
    }
}

impl Drop for MicrophoneWatcher {
    fn drop(&mut self) {
        unsafe {
            for e in self.sessions.drain(..) {
                let _ = e.session.UnregisterAudioSessionNotification(&e.events);
            }
            for (_, mgr) in self.managers.drain() {
                let _ = mgr.UnregisterSessionNotification(&self.session_notif);
            }
            let _ = self
                .enumerator
                .UnregisterEndpointNotificationCallback(&self.notif_client);
        }
    }
}

unsafe fn same_session(a: &IAudioSessionControl2, b: &IAudioSessionControl2) -> bool {
    let (Ok(xa), Ok(xb)) = (a.GetSessionInstanceIdentifier(), b.GetSessionInstanceIdentifier())
    else {
        return false;
    };
    let sa = xa.to_string().unwrap_or_default();
    let sb = xb.to_string().unwrap_or_default();
    windows::Win32::System::Com::CoTaskMemFree(Some(xa.0 as *const _));
    windows::Win32::System::Com::CoTaskMemFree(Some(xb.0 as *const _));
    sa == sb
}

// ---- Camera watcher

struct CameraWatcher {
    monitor: IMFSensorActivityMonitor,
    _cb: IMFSensorActivitiesReportCallback,
    active: Arc<Mutex<Vec<u32>>>,
}

#[implement(IMFSensorActivitiesReportCallback)]
struct CameraCallback {
    hwnd_raw: isize,
    dirty: Arc<AtomicBool>,
    active: Arc<Mutex<Vec<u32>>>,
}

impl IMFSensorActivitiesReportCallback_Impl for CameraCallback_Impl {
    fn OnActivitiesReport(
        &self,
        report: windows_core::Ref<'_, IMFSensorActivitiesReport>,
    ) -> windows::core::Result<()> {
        let mut pids = Vec::new();
        if let Some(rep) = report.as_ref() {
            unsafe {
                if let Ok(count) = rep.GetCount() {
                    for i in 0..count {
                        if let Ok(dev) = rep.GetActivityReport(i) {
                            if let Ok(pcount) = dev.GetProcessCount() {
                                for p in 0..pcount {
                                    if let Ok(act) = dev.GetProcessActivity(p) {
                                        if act.GetStreamingState().map(|b| b.as_bool()).unwrap_or(false)
                                        {
                                            if let Ok(pid) = act.GetProcessId() {
                                                pids.push(pid);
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
        if let Ok(mut guard) = self.active.lock() {
            *guard = pids;
        }
        poke(self.hwnd_raw, &self.dirty);
        Ok(())
    }
}

impl CameraWatcher {
    fn new(hwnd: HWND, dirty: Arc<AtomicBool>) -> windows::core::Result<Self> {
        let active = Arc::new(Mutex::new(Vec::new()));
        let cb: IMFSensorActivitiesReportCallback = CameraCallback {
            hwnd_raw: hwnd.0 as isize,
            dirty,
            active: active.clone(),
        }
        .into();
        unsafe {
            MFStartup(MF_VERSION, MFSTARTUP_LITE)?;
            let monitor = MFCreateSensorActivityMonitor(&cb)?;
            monitor.Start()?;
            Ok(Self {
                monitor,
                _cb: cb,
                active,
            })
        }
    }

    fn active_pids(&self) -> Vec<u32> {
        self.active
            .lock()
            .map(|g| g.clone())
            .unwrap_or_default()
    }
}

impl Drop for CameraWatcher {
    fn drop(&mut self) {
        unsafe {
            let _ = self.monitor.Stop();
            let _ = MFShutdown();
        }
    }
}

// ---- Process naming helpers

#[repr(C)]
struct ProcessBasicInfo {
    exit_status: isize,
    peb_base: usize,
    affinity: usize,
    base_priority: isize,
    unique_pid: usize,
    inherited_from_pid: usize,
}

fn image_path_and_parent(pid: u32) -> Option<(String, u32)> {
    type NtQueryInformationProcessFn =
        unsafe extern "system" fn(windows::Win32::Foundation::HANDLE, i32, *mut c_void, u32, *mut u32) -> i32;
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
        let mut parent = 0u32;
        if let Ok(ntdll) = LoadLibraryW(w!("ntdll.dll")) {
            if let Some(p) = GetProcAddress(ntdll, PCSTR(c"NtQueryInformationProcess".as_ptr() as _))
            {
                let f: NtQueryInformationProcessFn = std::mem::transmute(p);
                let mut info = std::mem::zeroed::<ProcessBasicInfo>();
                let mut ret = 0u32;
                if f(
                    handle,
                    0,
                    &mut info as *mut ProcessBasicInfo as *mut c_void,
                    std::mem::size_of::<ProcessBasicInfo>() as u32,
                    &mut ret,
                ) == 0
                {
                    parent = info.inherited_from_pid as u32;
                }
            }
        }
        let mut buf = [0u16; 1024];
        let mut len = buf.len() as u32;
        let path = if QueryFullProcessImageNameW(
            handle,
            PROCESS_NAME_WIN32,
            windows::core::PWSTR(buf.as_mut_ptr()),
            &mut len,
        )
        .is_ok()
        {
            Some(String::from_utf16_lossy(&buf[..len as usize]))
        } else {
            None
        };
        let _ = CloseHandle(handle);
        path.map(|p| (p, parent))
    }
}

fn file_description(path: &str) -> Option<String> {
    type GetFileVersionInfoSizeWFn = unsafe extern "system" fn(PCWSTR, *mut u32) -> u32;
    type GetFileVersionInfoWFn = unsafe extern "system" fn(PCWSTR, u32, u32, *mut c_void) -> i32;
    type VerQueryValueWFn =
        unsafe extern "system" fn(*const c_void, PCWSTR, *mut *mut c_void, *mut u32) -> i32;

    let path_w: Vec<u16> = path.encode_utf16().chain(std::iter::once(0)).collect();
    unsafe {
        let ver = LoadLibraryW(w!("version.dll")).ok()?;
        let get_size: GetFileVersionInfoSizeWFn = std::mem::transmute(GetProcAddress(
            ver,
            PCSTR(c"GetFileVersionInfoSizeW".as_ptr() as _),
        )?);
        let get_info: GetFileVersionInfoWFn = std::mem::transmute(GetProcAddress(
            ver,
            PCSTR(c"GetFileVersionInfoW".as_ptr() as _),
        )?);
        let query: VerQueryValueWFn = std::mem::transmute(GetProcAddress(
            ver,
            PCSTR(c"VerQueryValueW".as_ptr() as _),
        )?);

        let mut handle = 0u32;
        let size = get_size(PCWSTR(path_w.as_ptr()), &mut handle);
        if size == 0 {
            return None;
        }
        let mut data = vec![0u8; size as usize];
        if get_info(
            PCWSTR(path_w.as_ptr()),
            0,
            size,
            data.as_mut_ptr() as *mut c_void,
        ) == 0
        {
            return None;
        }
        let mut trans_ptr: *mut c_void = std::ptr::null_mut();
        let mut trans_len = 0u32;
        let sub = if query(
            data.as_ptr() as *const c_void,
            w!(r"\VarFileInfo\Translation"),
            &mut trans_ptr,
            &mut trans_len,
        ) != 0
            && trans_len >= 4
            && !trans_ptr.is_null()
        {
            let lang = *(trans_ptr as *const u16);
            let cp = *(trans_ptr as *const u16).add(1);
            format!(r"\StringFileInfo\{lang:04X}{cp:04X}\FileDescription")
        } else {
            r"\StringFileInfo\040904B0\FileDescription".to_string()
        };
        let sub_w: Vec<u16> = sub.encode_utf16().chain(std::iter::once(0)).collect();
        let mut val_ptr: *mut c_void = std::ptr::null_mut();
        let mut val_len = 0u32;
        if query(
            data.as_ptr() as *const c_void,
            PCWSTR(sub_w.as_ptr()),
            &mut val_ptr,
            &mut val_len,
        ) != 0
            && !val_ptr.is_null()
            && val_len > 1
        {
            let slice = std::slice::from_raw_parts(val_ptr as *const u16, val_len as usize);
            let s = String::from_utf16_lossy(slice)
                .trim_end_matches('\0')
                .trim()
                .to_string();
            if !s.is_empty() {
                return Some(s);
            }
        }
        None
    }
}
