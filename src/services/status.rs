// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use windows::core::{implement, GUID};
use windows::Networking::Connectivity::{
    NetworkConnectivityLevel, NetworkInformation, NetworkStatusChangedEventHandler,
};
use windows::System::Power::{EnergySaverStatus, PowerManager};
use windows::Win32::Foundation::HWND;
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eCapture, eCommunications, IMMDeviceEnumerator, MMDeviceEnumerator,
    AUDIO_VOLUME_NOTIFICATION_DATA,
};
use windows::Win32::NetworkManagement::IpHelper::{
    GetAdaptersAddresses, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER,
    GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::AF_UNSPEC;
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_STATUS_POKE: u32 = WM_APP + 26;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StatusKind {
    MicMuted,
    MicUnmuted,
    EnergySaverOn,
    EnergySaverOff,
    WifiConnected,
    WifiDisconnected,
    VpnConnected,
    VpnDisconnected,
    Offline,
}

#[derive(Debug, Clone)]
pub struct StatusChange {
    pub kind: StatusKind,
    pub detail: Option<String>,
}

#[implement(IAudioEndpointVolumeCallback)]
struct MicMuteCallback {
    hwnd_raw: isize,
    mic_muted: Arc<AtomicBool>,
    mic_dirty: Arc<AtomicBool>,
}

impl IAudioEndpointVolumeCallback_Impl for MicMuteCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if !pnotify.is_null() {
            let muted = unsafe { (*pnotify).bMuted.as_bool() };
            self.mic_muted.store(muted, Ordering::SeqCst);
            self.mic_dirty.store(true, Ordering::SeqCst);
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd_raw as *mut _)),
                    WM_APP_STATUS_POKE,
                    Default::default(),
                    Default::default(),
                );
            }
        }
        Ok(())
    }
}

pub struct StatusService {
    hwnd: HWND,
    started: bool,
    enumerator: Option<IMMDeviceEnumerator>,
    mic: Option<IAudioEndpointVolume>,
    mute_cb: Option<IAudioEndpointVolumeCallback>,
    mic_muted_atomic: Arc<AtomicBool>,
    mic_dirty: Arc<AtomicBool>,
    last_mic_muted: Option<bool>,
    energy_dirty: Arc<AtomicBool>,
    energy_token: Option<i64>,
    last_energy_saver: Option<bool>,
    net_dirty: Arc<AtomicBool>,
    net_settle_until: Option<Instant>,
    net_token: Option<i64>,
    wifi: Option<String>,
    vpn: Option<String>,
    online: bool,
}

impl StatusService {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            started: false,
            enumerator: None,
            mic: None,
            mute_cb: None,
            mic_muted_atomic: Arc::new(AtomicBool::new(false)),
            mic_dirty: Arc::new(AtomicBool::new(false)),
            last_mic_muted: None,
            energy_dirty: Arc::new(AtomicBool::new(false)),
            energy_token: None,
            last_energy_saver: None,
            net_dirty: Arc::new(AtomicBool::new(false)),
            net_settle_until: None,
            net_token: None,
            wifi: None,
            vpn: None,
            online: false,
        }
    }

    pub fn energy_saver_on() -> bool {
        PowerManager::EnergySaverStatus()
            .map(|s| s == EnergySaverStatus::On)
            .unwrap_or(false)
    }

    pub fn start(&mut self) {
        if self.started {
            return;
        }
        self.started = true;
        let hwnd_raw = self.hwnd.0 as isize;

        unsafe {
            if let Ok(enumr) = CoCreateInstance::<_, IMMDeviceEnumerator>(
                &MMDeviceEnumerator,
                None,
                CLSCTX_ALL,
            ) {
                if let Ok(dev) = enumr.GetDefaultAudioEndpoint(eCapture, eCommunications) {
                    if let Ok(mic) = dev.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) {
                        let muted = mic.GetMute().map(|b| b.as_bool()).unwrap_or(false);
                        self.last_mic_muted = Some(muted);
                        self.mic_muted_atomic.store(muted, Ordering::SeqCst);
                        let cb: IAudioEndpointVolumeCallback = MicMuteCallback {
                            hwnd_raw,
                            mic_muted: self.mic_muted_atomic.clone(),
                            mic_dirty: self.mic_dirty.clone(),
                        }
                        .into();
                        if mic.RegisterControlChangeNotify(&cb).is_ok() {
                            self.mute_cb = Some(cb);
                        }
                        self.mic = Some(mic);
                    }
                }
                self.enumerator = Some(enumr);
            }
        }

        self.last_energy_saver = Some(Self::energy_saver_on());
        let ed = self.energy_dirty.clone();
        if let Ok(tok) = PowerManager::EnergySaverStatusChanged(&windows::Foundation::EventHandler::new(
            move |_, _| {
                ed.store(true, Ordering::SeqCst);
                unsafe {
                    let _ = PostMessageW(
                        Some(HWND(hwnd_raw as *mut _)),
                        WM_APP_STATUS_POKE,
                        Default::default(),
                        Default::default(),
                    );
                }
                Ok(())
            },
        )) {
            self.energy_token = Some(tok);
        }

        let _ = self.read_network(false);
        let nd = self.net_dirty.clone();
        if let Ok(tok) =
            NetworkInformation::NetworkStatusChanged(&NetworkStatusChangedEventHandler::new(
                move |_| {
                    nd.store(true, Ordering::SeqCst);
                    unsafe {
                        let _ = PostMessageW(
                            Some(HWND(hwnd_raw as *mut _)),
                            WM_APP_STATUS_POKE,
                            Default::default(),
                            Default::default(),
                        );
                    }
                    Ok(())
                },
            ))
        {
            self.net_token = Some(tok);
        }
    }

    pub fn stop(&mut self) {
        if !self.started {
            return;
        }
        self.started = false;
        if let Some(tok) = self.net_token.take() {
            let _ = NetworkInformation::RemoveNetworkStatusChanged(tok);
        }
        if let Some(tok) = self.energy_token.take() {
            let _ = PowerManager::RemoveEnergySaverStatusChanged(tok);
        }
        if let (Some(mic), Some(cb)) = (self.mic.take(), self.mute_cb.take()) {
            unsafe {
                let _ = mic.UnregisterControlChangeNotify(&cb);
            }
        }
        self.enumerator = None;
        self.net_settle_until = None;
    }

    pub fn poll(&mut self, now: Instant) -> Vec<StatusChange> {
        let mut out = Vec::new();
        if !self.started {
            return out;
        }
        if self.mic_dirty.swap(false, Ordering::SeqCst) {
            let muted = self.mic_muted_atomic.load(Ordering::SeqCst);
            if self.last_mic_muted != Some(muted) {
                self.last_mic_muted = Some(muted);
                out.push(StatusChange {
                    kind: if muted {
                        StatusKind::MicMuted
                    } else {
                        StatusKind::MicUnmuted
                    },
                    detail: None,
                });
            }
        }
        if self.energy_dirty.swap(false, Ordering::SeqCst) {
            let on = Self::energy_saver_on();
            if self.last_energy_saver != Some(on) {
                self.last_energy_saver = Some(on);
                out.push(StatusChange {
                    kind: if on {
                        StatusKind::EnergySaverOn
                    } else {
                        StatusKind::EnergySaverOff
                    },
                    detail: None,
                });
            }
        }
        if self.net_dirty.swap(false, Ordering::SeqCst) {
            self.net_settle_until = Some(now + Duration::from_millis(1500));
        }
        if let Some(due) = self.net_settle_until {
            if now >= due {
                self.net_settle_until = None;
                out.extend(self.read_network(true));
            }
        }
        out
    }

    fn read_network(&mut self, report: bool) -> Vec<StatusChange> {
        let mut out = Vec::new();
        let mut wifi: Option<String> = None;
        let mut online = false;

        if let Ok(profile) = NetworkInformation::GetInternetConnectionProfile() {
            if let Ok(level) = profile.GetNetworkConnectivityLevel() {
                online = level == NetworkConnectivityLevel::InternetAccess;
            }
        }
        if let Ok(profiles) = NetworkInformation::GetConnectionProfiles() {
            for p in profiles {
                let is_wlan = p.IsWlanConnectionProfile().unwrap_or(false);
                let level = p
                    .GetNetworkConnectivityLevel()
                    .unwrap_or(NetworkConnectivityLevel::None);
                if !is_wlan || level == NetworkConnectivityLevel::None {
                    continue;
                }
                let ssid = p
                    .WlanConnectionProfileDetails()
                    .ok()
                    .and_then(|d| d.GetConnectedSsid().ok())
                    .map(|s| s.to_string())
                    .filter(|s| !s.is_empty());
                let name = ssid.or_else(|| p.ProfileName().ok().map(|s| s.to_string()));
                if let Some(n) = name {
                    wifi = Some(n);
                    break;
                }
            }
        }

        let vpn = detect_active_vpn();

        let old_wifi = self.wifi.clone();
        let old_vpn = self.vpn.clone();
        let was_online = self.online;
        self.wifi = wifi.clone();
        self.vpn = vpn.clone();
        self.online = online;

        if !report {
            return out;
        }
        if vpn != old_vpn {
            out.push(match vpn {
                Some(v) => StatusChange {
                    kind: StatusKind::VpnConnected,
                    detail: Some(v),
                },
                None => StatusChange {
                    kind: StatusKind::VpnDisconnected,
                    detail: old_vpn,
                },
            });
        }
        if wifi != old_wifi {
            out.push(match wifi {
                Some(w) => StatusChange {
                    kind: StatusKind::WifiConnected,
                    detail: Some(w),
                },
                None => StatusChange {
                    kind: StatusKind::WifiDisconnected,
                    detail: old_wifi,
                },
            });
        } else if was_online && !online && wifi.is_none() {
            out.push(StatusChange {
                kind: StatusKind::Offline,
                detail: None,
            });
        }
        out
    }
}

impl Drop for StatusService {
    fn drop(&mut self) {
        self.stop();
    }
}

fn detect_active_vpn() -> Option<String> {
    let flags = GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 16 * 1024u32;
    let mut buf = vec![0u8; size as usize];
    unsafe {
        let ptr = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        if GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(ptr), &mut size) != 0 {
            buf.resize(size as usize, 0);
            let ptr2 = buf.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
            if GetAdaptersAddresses(AF_UNSPEC.0 as u32, flags, None, Some(ptr2), &mut size) != 0 {
                return None;
            }
        }
        let mut cur = buf.as_ptr() as *const IP_ADAPTER_ADDRESSES_LH;
        while !cur.is_null() {
            let a = &*cur;
            if a.OperStatus == IfOperStatusUp {
                let if_type = a.IfType;
                let desc = pwstr_to_string(a.Description);
                let name = pwstr_to_string(a.FriendlyName);
                let dl = desc.to_ascii_lowercase();
                let is_ppp = if_type == 23; // IF_TYPE_PPP
                let is_tunnel = if_type == 131 // IF_TYPE_TUNNEL
                    && !dl.contains("teredo")
                    && !dl.contains("6to4")
                    && !dl.contains("isatap");
                let is_named_vpn = dl.contains("vpn")
                    || dl.contains("wireguard")
                    || dl.contains("tap-windows");
                if is_ppp || is_tunnel || is_named_vpn {
                    return Some(if name.is_empty() { desc } else { name });
                }
            }
            cur = a.Next;
        }
    }
    None
}

unsafe fn pwstr_to_string(p: windows::core::PWSTR) -> String {
    if p.0.is_null() {
        String::new()
    } else {
        p.to_string().unwrap_or_default()
    }
}

// Keep unused GUID import away from warnings
const _: fn() = || {
    let _ = GUID::zeroed();
};
