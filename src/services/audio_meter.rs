// Based on D-Island by h7 (ibuildrigs) - https://github.com/H7gamer/d-island
// Licensed under the D-Island License 1.0; see LICENSE.txt and NOTICE.txt.

use windows::Win32::Media::Audio::Endpoints::IAudioMeterInformation;
use windows::Win32::Media::Audio::{
    eMultimedia, eRender, IMMDeviceEnumerator, MMDeviceEnumerator,
};
use windows::Win32::System::Com::{CoCreateInstance, CLSCTX_ALL};

pub struct AudioMeter {
    enumerator: Option<IMMDeviceEnumerator>,
    meter: Option<IAudioMeterInformation>,
    device_id: Option<String>,
    reads_since_check: u32,
}

impl AudioMeter {
    pub fn new() -> Self {
        Self {
            enumerator: None,
            meter: None,
            device_id: None,
            reads_since_check: 0,
        }
    }

    pub fn read(&mut self) -> (f32, f32) {
        self.ensure_meter();
        let Some(meter) = &self.meter else {
            return (0.0, 0.0);
        };
        unsafe {
            if let Ok(count) = meter.GetMeteringChannelCount() {
                if count >= 2 {
                    let mut channels = [0.0f32; 2];
                    if meter.GetChannelsPeakValues(&mut channels).is_ok() {
                        return (channels[0], channels[1]);
                    }
                }
            }
            match meter.GetPeakValue() {
                Ok(p) => (p, p),
                Err(_) => {
                    self.release();
                    (0.0, 0.0)
                }
            }
        }
    }

    fn ensure_meter(&mut self) {
        if self.meter.is_some() && self.reads_since_check < 30 {
            self.reads_since_check += 1;
            return;
        }
        self.reads_since_check = 0;
        unsafe {
            if self.enumerator.is_none() {
                self.enumerator =
                    CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok();
            }
            let Some(enumerator) = &self.enumerator else {
                self.release();
                return;
            };
            let Ok(device) = enumerator.GetDefaultAudioEndpoint(eRender, eMultimedia) else {
                self.release();
                return;
            };
            let Ok(id_pwstr) = device.GetId() else {
                self.release();
                return;
            };
            let id = id_pwstr.to_string().unwrap_or_default();
            windows::Win32::System::Com::CoTaskMemFree(Some(id_pwstr.0 as *const _));

            if self.meter.is_some() && self.device_id.as_deref() == Some(id.as_str()) {
                return;
            }
            self.release();
            if let Ok(meter) = device.Activate::<IAudioMeterInformation>(CLSCTX_ALL, None) {
                self.meter = Some(meter);
                self.device_id = Some(id);
            }
        }
    }

    fn release(&mut self) {
        self.meter = None;
        self.device_id = None;
    }
}
