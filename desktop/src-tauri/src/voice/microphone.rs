//! WASAPI shared mode. Creation, all reads and release stay on the same worker.
use super::{Input, RATE};
use std::ptr;
use windows::{
    core::{Result as WinResult, PCWSTR},
    Win32::{
        Devices::FunctionDiscovery::PKEY_Device_FriendlyName, Media::Audio::*, System::Com::*,
    },
};

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

pub(super) struct Microphone {
    capture: IAudioCaptureClient,
    client: IAudioClient,
    // Must outlive both WASAPI interfaces.
    _apartment: Apartment,
}

fn unavailable(_: windows::core::Error) -> String {
    "microphone".into()
}

impl Apartment {
    fn init() -> WinResult<Self> {
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self)
    }

    fn devices(&self) -> WinResult<IMMDeviceEnumerator> {
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
    }

    fn client(&self, flow: EDataFlow, id: &str) -> WinResult<IAudioClient> {
        let devices = self.devices()?;
        unsafe {
            let device = if id.is_empty() {
                devices.GetDefaultAudioEndpoint(flow, eConsole)?
            } else {
                let wide: Vec<u16> = id.encode_utf16().chain([0]).collect();
                devices.GetDevice(PCWSTR(wide.as_ptr()))?
            };
            let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
            // Request the recognizer's exact format; Windows mixes and resamples.
            let format = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM as u16,
                nChannels: 1,
                nSamplesPerSec: RATE as u32,
                nAvgBytesPerSec: RATE as u32 * 2,
                nBlockAlign: 2,
                wBitsPerSample: 16,
                cbSize: 0,
            };
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY,
                1_000_000, // 100 ms in 100 ns units.
                0,
                &format,
                None,
            )?;
            Ok(client)
        }
    }
}

#[derive(serde::Serialize)]
pub struct Device {
    id: String,
    name: String,
}

fn describe(device: IMMDevice) -> WinResult<Device> {
    unsafe {
        let properties = device.OpenPropertyStore(STGM_READ)?;
        let name = properties.GetValue(&PKEY_Device_FriendlyName)?.to_string();
        let raw = device.GetId()?;
        let id = raw.to_string();
        CoTaskMemFree(Some(raw.0.cast()));
        Ok(Device {
            id: id.map_err(|_| windows::core::Error::empty())?,
            name,
        })
    }
}

pub(super) fn devices() -> Result<Vec<Device>, String> {
    let apartment = Apartment::init().map_err(unavailable)?;
    unsafe {
        let inputs = apartment
            .devices()
            .and_then(|devices| devices.EnumAudioEndpoints(eCapture, DEVICE_STATE_ACTIVE))
            .map_err(unavailable)?;
        Ok((0..inputs.GetCount().map_err(unavailable)?)
            .filter_map(|i| inputs.Item(i).and_then(describe).ok())
            .filter(|d| !d.name.is_empty() && !d.id.is_empty())
            .collect())
    }
}

pub(super) fn open(id: &str) -> Result<Microphone, String> {
    let apartment = Apartment::init().map_err(unavailable)?;
    let client = apartment.client(eCapture, id).map_err(unavailable)?;
    Ok(Microphone {
        capture: unsafe { client.GetService() }.map_err(unavailable)?,
        client,
        _apartment: apartment,
    })
}

impl Input for Microphone {
    fn start(&mut self) -> Result<(), String> {
        unsafe { self.client.Start() }.map_err(unavailable)
    }

    fn stop(&mut self) -> Result<(), String> {
        unsafe { self.client.Stop() }.map_err(unavailable)
    }

    fn drain(&mut self, audio: &mut Vec<f32>) -> Result<(), String> {
        unsafe {
            while self.capture.GetNextPacketSize().map_err(unavailable)? != 0 {
                let (mut data, mut frames, mut flags) = (ptr::null_mut(), 0, 0);
                self.capture
                    .GetBuffer(&mut data, &mut frames, &mut flags, None, None)
                    .map_err(unavailable)?;
                if frames == 0 {
                    break;
                }
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                    audio.resize(audio.len() + frames as usize, 0.0);
                } else if !data.is_null() {
                    // The packet is borrowed only until ReleaseBuffer. Reading
                    // bytes also handles drivers that return unaligned PCM.
                    let bytes = std::slice::from_raw_parts(data, frames as usize * 2);
                    audio.extend(
                        bytes
                            .as_chunks::<2>()
                            .0
                            .iter()
                            .map(|&x| i16::from_le_bytes(x) as f32 / 32768.0),
                    );
                } else {
                    let _ = self.capture.ReleaseBuffer(frames);
                    return Err("microphone".into());
                }
                self.capture.ReleaseBuffer(frames).map_err(unavailable)?;
            }
        }
        Ok(())
    }
}

// Play only the recorded samples through a private shared-mode stream. Stop
// and release this stream on cancellation, without touching the system volume.
pub(super) fn play(audio: &[f32], cancelled: impl Fn() -> bool) -> Result<(), String> {
    let playback = |_: windows::core::Error| "playback";
    let apartment = Apartment::init().map_err(playback)?;
    let client = apartment.client(eRender, "").map_err(playback)?;
    unsafe {
        let output: IAudioRenderClient = client.GetService().map_err(playback)?;
        let capacity = client.GetBufferSize().map_err(playback)? as usize;
        let mut sent = 0;
        let mut started = false;
        loop {
            if cancelled() {
                if started {
                    let _ = client.Stop();
                }
                return Err("cancelled".into());
            }
            let queued = client.GetCurrentPadding().map_err(playback)? as usize;
            if sent == audio.len() && queued == 0 {
                return client.Stop().map_err(|_| "playback".into());
            }
            let frames = (audio.len() - sent).min(capacity.saturating_sub(queued));
            if frames > 0 {
                let buffer = output.GetBuffer(frames as u32).map_err(playback)?;
                for (i, &value) in audio[sent..sent + frames].iter().enumerate() {
                    let sample = (value * 32768.).round() as i16;
                    buffer.add(2 * i).cast::<i16>().write_unaligned(sample);
                }
                output.ReleaseBuffer(frames as u32, 0).map_err(playback)?;
                sent += frames;
            }
            if !started {
                client.Start().map_err(playback)?;
                started = true;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }
}
