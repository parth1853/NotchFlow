// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::Arc;
use windows::core::{implement, GUID, PCWSTR};
use windows::Win32::Foundation::{HWND, PROPERTYKEY};
use windows::Win32::Media::Audio::Endpoints::{
    IAudioEndpointVolume, IAudioEndpointVolumeCallback, IAudioEndpointVolumeCallback_Impl,
};
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, EDataFlow, ERole, IMMDeviceEnumerator, IMMNotificationClient,
    IMMNotificationClient_Impl, MMDeviceEnumerator, AUDIO_VOLUME_NOTIFICATION_DATA, DEVICE_STATE,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_VOLUME_CHANGED: u32 = WM_APP + 20;
pub const WM_APP_DEFAULT_AUDIO_CHANGED: u32 = WM_APP + 21;

pub struct VolumeService {
    hwnd: HWND,
    enumerator: Option<IMMDeviceEnumerator>,
    endpoint: Option<IAudioEndpointVolume>,
    volume_cb: Option<IAudioEndpointVolumeCallback>,
    device_cb: Option<IMMNotificationClient>,
    last_level: f32,
    last_muted: bool,
    shared: Arc<VolumeShared>,
}

struct VolumeShared {
    level_bits: AtomicU32,
    muted: AtomicBool,
}

#[implement(IAudioEndpointVolumeCallback)]
struct VolumeCallback {
    hwnd: isize,
    shared: Arc<VolumeShared>,
}

impl IAudioEndpointVolumeCallback_Impl for VolumeCallback_Impl {
    fn OnNotify(&self, pnotify: *mut AUDIO_VOLUME_NOTIFICATION_DATA) -> windows::core::Result<()> {
        if !pnotify.is_null() {
            let data = unsafe { &*pnotify };
            self.shared
                .level_bits
                .store(data.fMasterVolume.to_bits(), Ordering::SeqCst);
            self.shared
                .muted
                .store(data.bMuted.as_bool(), Ordering::SeqCst);
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_APP_VOLUME_CHANGED,
                    Default::default(),
                    Default::default(),
                );
            }
        }
        Ok(())
    }
}

#[implement(IMMNotificationClient)]
struct DeviceClient {
    hwnd: isize,
}

impl IMMNotificationClient_Impl for DeviceClient_Impl {
    fn OnDeviceStateChanged(&self, _: &PCWSTR, _: DEVICE_STATE) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceAdded(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDeviceRemoved(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }
    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        _: &PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == eRender && role == eMultimedia {
            unsafe {
                let _ = PostMessageW(
                    Some(HWND(self.hwnd as *mut _)),
                    WM_APP_DEFAULT_AUDIO_CHANGED,
                    Default::default(),
                    Default::default(),
                );
            }
        }
        Ok(())
    }
    fn OnPropertyValueChanged(&self, _: &PCWSTR, _: &PROPERTYKEY) -> windows::core::Result<()> {
        Ok(())
    }
}

impl VolumeService {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            enumerator: None,
            endpoint: None,
            volume_cb: None,
            device_cb: None,
            last_level: -1.0,
            last_muted: false,
            shared: Arc::new(VolumeShared {
                level_bits: AtomicU32::new(0),
                muted: AtomicBool::new(false),
            }),
        }
    }

    pub fn start(&mut self) {
        unsafe {
            let Ok(enumr) = CoCreateInstance::<_, IMMDeviceEnumerator>(
                &MMDeviceEnumerator,
                None,
                CLSCTX_ALL,
            ) else {
                return;
            };
            let client: IMMNotificationClient = DeviceClient {
                hwnd: self.hwnd.0 as isize,
            }
            .into();
            if enumr.RegisterEndpointNotificationCallback(&client).is_ok() {
                self.device_cb = Some(client);
            }
            self.enumerator = Some(enumr);
        }
        self.attach_default_endpoint();
    }

    pub fn attach_default_endpoint(&mut self) {
        self.detach_endpoint();
        let Some(enumr) = &self.enumerator else {
            return;
        };
        unsafe {
            let Ok(device) = enumr.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
                return;
            };
            let Ok(endpoint) = device.Activate::<IAudioEndpointVolume>(CLSCTX_ALL, None) else {
                return;
            };
            let cb: IAudioEndpointVolumeCallback = VolumeCallback {
                hwnd: self.hwnd.0 as isize,
                shared: self.shared.clone(),
            }
            .into();
            if endpoint.RegisterControlChangeNotify(&cb).is_ok() {
                self.volume_cb = Some(cb);
            }
            self.last_level = endpoint.GetMasterVolumeLevelScalar().unwrap_or(0.0);
            self.last_muted = endpoint.GetMute().map(|b| b.as_bool()).unwrap_or(false);
            self.endpoint = Some(endpoint);
        }
    }

    pub fn poll_changed(&mut self) -> Option<(f32, bool)> {
        let level = f32::from_bits(self.shared.level_bits.load(Ordering::SeqCst));
        let muted = self.shared.muted.load(Ordering::SeqCst);
        if (level - self.last_level).abs() < 0.0005 && muted == self.last_muted {
            return None;
        }
        self.last_level = level;
        self.last_muted = muted;
        Some((level, muted))
    }

    pub fn level(&self) -> f32 {
        self.endpoint
            .as_ref()
            .and_then(|e| unsafe { e.GetMasterVolumeLevelScalar().ok() })
            .unwrap_or(0.0)
    }

    pub fn muted(&self) -> bool {
        self.endpoint
            .as_ref()
            .and_then(|e| unsafe { e.GetMute().ok().map(|b| b.as_bool()) })
            .unwrap_or(false)
    }

    pub fn step_up(&self) {
        if let Some(ep) = &self.endpoint {
            unsafe {
                let _ = ep.SetMute(false, &GUID::zeroed());
                let _ = ep.VolumeStepUp(&GUID::zeroed());
            }
        }
    }

    pub fn step_down(&self) {
        if let Some(ep) = &self.endpoint {
            unsafe {
                let _ = ep.VolumeStepDown(&GUID::zeroed());
            }
        }
    }

    pub fn toggle_mute(&self) {
        if let Some(ep) = &self.endpoint {
            let m = self.muted();
            unsafe {
                let _ = ep.SetMute(!m, &GUID::zeroed());
            }
        }
    }

    pub fn set_level(&self, level: f32) {
        if let Some(ep) = &self.endpoint {
            unsafe {
                let _ = ep.SetMasterVolumeLevelScalar(level.clamp(0.0, 1.0), &GUID::zeroed());
            }
        }
    }

    fn detach_endpoint(&mut self) {
        if let (Some(ep), Some(cb)) = (self.endpoint.take(), self.volume_cb.take()) {
            unsafe {
                let _ = ep.UnregisterControlChangeNotify(&cb);
            }
        }
        self.endpoint = None;
        self.volume_cb = None;
    }
}

impl Drop for VolumeService {
    fn drop(&mut self) {
        self.detach_endpoint();
        if let (Some(enumr), Some(cb)) = (self.enumerator.take(), self.device_cb.take()) {
            unsafe {
                let _ = enumr.UnregisterEndpointNotificationCallback(&cb);
            }
        }
    }
}
