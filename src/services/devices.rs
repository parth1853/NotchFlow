// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use windows::core::{IInspectable, HSTRING};
use windows::Devices::Enumeration::{
    DeviceInformation, DeviceInformationKind, DeviceInformationUpdate, DeviceWatcher,
    DeviceWatcherStatus,
};
use windows_collections::{IIterable, IMapView};
use windows::Foundation::{IPropertyValue, PropertyType, TypedEventHandler};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{PostMessageW, WM_APP};

pub const WM_APP_DEVICE_EVENT: u32 = WM_APP + 29;

const CONNECTED_KEY: &str = "System.Devices.Connected";
const CATEGORY_KEY: &str = "System.Devices.CategoryIds";
const LOCAL_MACHINE_KEY: &str = "System.Devices.LocalMachine";
const BATTERY_KEY: &str = "{104EA319-6EE2-4701-BD47-8DDBF425BBE5} 2";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeviceKind {
    Other,
    Headphones,
    Speaker,
    Mouse,
    Keyboard,
    GameController,
    Phone,
    Storage,
    Monitor,
    Camera,
}

#[derive(Debug, Clone)]
pub struct DeviceEvent {
    pub name: String,
    pub kind: DeviceKind,
    pub connected: bool,
    pub battery: Option<i32>,
}

struct DeviceEntry {
    name: String,
    kind: DeviceKind,
    connected: bool,
}

struct SharedState {
    devices: HashMap<String, DeviceEntry>,
    recent: HashMap<String, Instant>,
    battery_reported: HashSet<String>,
    ready: bool,
    queue: Vec<DeviceEvent>,
}

pub struct DeviceService {
    hwnd: HWND,
    watcher: Option<DeviceWatcher>,
    shared: Arc<Mutex<SharedState>>,
}

impl DeviceService {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            watcher: None,
            shared: Arc::new(Mutex::new(SharedState {
                devices: HashMap::new(),
                recent: HashMap::new(),
                battery_reported: HashSet::new(),
                ready: false,
                queue: Vec::new(),
            })),
        }
    }

    pub fn start(&mut self) {
        if self.watcher.is_some() {
            return;
        }
        let prop_vec: Vec<HSTRING> = vec![
            HSTRING::from(CONNECTED_KEY),
            HSTRING::from(CATEGORY_KEY),
            HSTRING::from(LOCAL_MACHINE_KEY),
        ];
        let iterable: IIterable<HSTRING> = prop_vec.into();

        let Ok(watcher) = DeviceInformation::CreateWatcherWithKindAqsFilterAndAdditionalProperties(
            &HSTRING::new(),
            &iterable,
            DeviceInformationKind::DeviceContainer,
        ) else {
            return;
        };

        let hwnd_raw = self.hwnd.0 as isize;
        let sh_add = self.shared.clone();
        let _ = watcher.Added(&TypedEventHandler::new(
            move |_, info: windows_core::Ref<'_, DeviceInformation>| {
                if let Some(info) = info.as_ref() {
                    on_added(&sh_add, info, hwnd_raw);
                }
                Ok(())
            },
        ));

        let sh_upd = self.shared.clone();
        let _ = watcher.Updated(&TypedEventHandler::new(
            move |_, upd: windows_core::Ref<'_, DeviceInformationUpdate>| {
                if let Some(upd) = upd.as_ref() {
                    on_updated(&sh_upd, upd, hwnd_raw);
                }
                Ok(())
            },
        ));

        let sh_rem = self.shared.clone();
        let _ = watcher.Removed(&TypedEventHandler::new(
            move |_, upd: windows_core::Ref<'_, DeviceInformationUpdate>| {
                if let Some(upd) = upd.as_ref() {
                    on_removed(&sh_rem, upd, hwnd_raw);
                }
                Ok(())
            },
        ));

        let sh_done = self.shared.clone();
        let _ = watcher.EnumerationCompleted(&TypedEventHandler::new(move |_, _| {
            if let Ok(mut g) = sh_done.lock() {
                g.ready = true;
            }
            Ok(())
        }));

        if watcher.Start().is_ok() {
            self.watcher = Some(watcher);
        }
    }

    pub fn stop(&mut self) {
        if let Some(w) = self.watcher.take() {
            if let Ok(st) = w.Status() {
                if st == DeviceWatcherStatus::Started
                    || st == DeviceWatcherStatus::EnumerationCompleted
                {
                    let _ = w.Stop();
                }
            }
        }
        if let Ok(mut g) = self.shared.lock() {
            g.devices.clear();
            g.ready = false;
            g.queue.clear();
        }
    }

    pub fn poll_events(&self) -> Vec<DeviceEvent> {
        self.shared
            .lock()
            .map(|mut g| std::mem::take(&mut g.queue))
            .unwrap_or_default()
    }
}

impl Drop for DeviceService {
    fn drop(&mut self) {
        self.stop();
    }
}

fn on_added(shared: &Arc<Mutex<SharedState>>, info: &DeviceInformation, hwnd_raw: isize) {
    let Ok(props) = info.Properties() else {
        return;
    };
    if get_bool(&props, LOCAL_MACHINE_KEY) == Some(true) {
        return;
    }
    let cats = get_string_array(&props, CATEGORY_KEY);
    if is_ignored(&cats) {
        return;
    }
    let connected = get_bool(&props, CONNECTED_KEY) == Some(true);
    let raw_name = info.Name().map(|s| s.to_string()).unwrap_or_default();
    let name = if raw_name.trim().is_empty() {
        "Device".to_string()
    } else {
        raw_name
    };
    let kind = classify(&cats);
    let id = info.Id().map(|s| s.to_string()).unwrap_or_default();

    let should_report = {
        let Ok(mut g) = shared.lock() else {
            return;
        };
        g.devices.insert(
            id.clone(),
            DeviceEntry {
                name: name.clone(),
                kind,
                connected,
            },
        );
        connected && g.ready
    };
    if should_report {
        report_async(shared.clone(), id, name, kind, connected, hwnd_raw);
    }
}

fn on_updated(shared: &Arc<Mutex<SharedState>>, upd: &DeviceInformationUpdate, hwnd_raw: isize) {
    let Ok(id) = upd.Id().map(|s| s.to_string()) else {
        return;
    };
    let Ok(props) = upd.Properties() else {
        return;
    };
    let Some(connected) = get_bool(&props, CONNECTED_KEY) else {
        return;
    };

    let report = {
        let Ok(mut g) = shared.lock() else {
            return;
        };
        let Some(dev) = g.devices.get_mut(&id) else {
            return;
        };
        if dev.connected == connected {
            return;
        }
        dev.connected = connected;
        (dev.name.clone(), dev.kind, g.ready)
    };
    if report.2 {
        report_async(shared.clone(), id, report.0, report.1, connected, hwnd_raw);
    }
}

fn on_removed(shared: &Arc<Mutex<SharedState>>, upd: &DeviceInformationUpdate, hwnd_raw: isize) {
    let Ok(id) = upd.Id().map(|s| s.to_string()) else {
        return;
    };
    let Ok(mut g) = shared.lock() else {
        return;
    };
    if let Some(dev) = g.devices.remove(&id) {
        if dev.connected {
            push_event(&mut g, dev.name, dev.kind, false, None, hwnd_raw);
        }
    }
}

fn report_async(
    shared: Arc<Mutex<SharedState>>,
    id: String,
    name: String,
    kind: DeviceKind,
    connected: bool,
    hwnd_raw: isize,
) {
    if !connected {
        if let Ok(mut g) = shared.lock() {
            push_event(&mut g, name, kind, false, None, hwnd_raw);
        }
        return;
    }
    std::thread::spawn(move || {
        let battery = query_battery(&id);
        if let Ok(mut g) = shared.lock() {
            push_event(&mut g, name, kind, true, battery, hwnd_raw);
        }
    });
}

fn query_battery(container_id: &str) -> Option<i32> {
    let aqs = HSTRING::from(format!("System.Devices.ContainerId:=\"{container_id}\""));
    let prop_vec = vec![HSTRING::from(BATTERY_KEY)];
    let iterable: IIterable<HSTRING> = prop_vec.into();
    let op = DeviceInformation::FindAllAsyncWithKindAqsFilterAndAdditionalProperties(
        &aqs,
        &iterable,
        DeviceInformationKind::Device,
    )
    .ok()?;
    let list = op.join().ok()?;
    for d in list {
        if let Ok(props) = d.Properties() {
            if let Some(b) = get_u8(&props, BATTERY_KEY) {
                if b <= 100 {
                    return Some(b as i32);
                }
            }
        }
    }
    None
}

fn push_event(
    g: &mut SharedState,
    name: String,
    kind: DeviceKind,
    connected: bool,
    battery: Option<i32>,
    hwnd_raw: isize,
) {
    if !g.ready {
        return;
    }
    let key = format!("{name}|{connected}");
    let now = Instant::now();
    if let Some(&last) = g.recent.get(&key) {
        if now.duration_since(last) < Duration::from_secs(4)
            && (battery.is_none() || g.battery_reported.contains(&key))
        {
            return;
        }
    }
    g.recent.insert(key.clone(), now);
    if battery.is_some() {
        g.battery_reported.insert(key);
    } else {
        g.battery_reported.remove(&key);
    }
    if g.recent.len() > 64 {
        g.recent
            .retain(|_, t| now.duration_since(*t) <= Duration::from_secs(60));
    }
    g.queue.push(DeviceEvent {
        name,
        kind,
        connected,
        battery,
    });
    unsafe {
        let _ = PostMessageW(
            Some(HWND(hwnd_raw as *mut _)),
            WM_APP_DEVICE_EVENT,
            Default::default(),
            Default::default(),
        );
    }
}

fn is_ignored(cats: &[String]) -> bool {
    cats.iter()
        .any(|c| c.to_ascii_lowercase().starts_with("printfax"))
}

fn classify(cats: &[String]) -> DeviceKind {
    let has = |prefix: &str| {
        let p = prefix.to_ascii_lowercase();
        cats.iter().any(|c| c.to_ascii_lowercase().starts_with(&p))
    };
    if has("Communication.Headset") || has("Audio.Headphone") || has("Audio.Headset") {
        DeviceKind::Headphones
    } else if has("Communication.Phone") || has("Multimedia.PMP") {
        DeviceKind::Phone
    } else if has("Input.Mouse") {
        DeviceKind::Mouse
    } else if has("Input.Keyboard") {
        DeviceKind::Keyboard
    } else if has("Input.Gaming") {
        DeviceKind::GameController
    } else if has("Display") {
        DeviceKind::Monitor
    } else if has("Storage") {
        DeviceKind::Storage
    } else if has("Imaging.Camera") || has("Imaging.Webcam") {
        DeviceKind::Camera
    } else if has("Audio") {
        DeviceKind::Speaker
    } else {
        DeviceKind::Other
    }
}

fn get_bool(props: &IMapView<HSTRING, IInspectable>, key: &str) -> Option<bool> {
    let v = props.Lookup(&HSTRING::from(key)).ok()?;
    let pv: IPropertyValue = windows_core::Interface::cast(&v).ok()?;
    pv.GetBoolean().ok()
}

fn get_u8(props: &IMapView<HSTRING, IInspectable>, key: &str) -> Option<u8> {
    let v = props.Lookup(&HSTRING::from(key)).ok()?;
    let pv: IPropertyValue = windows_core::Interface::cast(&v).ok()?;
    pv.GetUInt8().ok()
}

fn get_string_array(props: &IMapView<HSTRING, IInspectable>, key: &str) -> Vec<String> {
    let Ok(v) = props.Lookup(&HSTRING::from(key)) else {
        return Vec::new();
    };
    let Ok(pv) = windows_core::Interface::cast::<IPropertyValue>(&v) else {
        return Vec::new();
    };
    if pv.Type().ok() != Some(PropertyType::StringArray) {
        return Vec::new();
    }
    let mut arr = windows_core::Array::<HSTRING>::new();
    if pv.GetStringArray(&mut arr).is_ok() {
        arr.iter().map(|s| s.to_string()).collect()
    } else {
        Vec::new()
    }
}
