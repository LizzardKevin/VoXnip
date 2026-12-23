use std::mem::{size_of, size_of_val};
use windows::{
    core::PSTR,
    Win32::Media::{Audio::*, MMSYSERR_NOERROR},
};

const HEADER_SIZE: u32 = size_of::<WAVEHDR>() as u32;
const FORMAT: WAVEFORMATEX = WAVEFORMATEX {
    wFormatTag: WAVE_FORMAT_PCM as u16,
    nChannels: 1,
    nSamplesPerSec: 16_000,
    nAvgBytesPerSec: 32_000,
    nBlockAlign: 2,
    wBitsPerSample: 16,
    cbSize: 0,
};

struct Buffer {
    header: WAVEHDR,
    _samples: Vec<i16>,
}

/// A single preview. Dropping it stops only its own output stream.
#[must_use = "Keep the playback alive until the preview stops"]
pub struct Playback {
    output: HWAVEOUT,
    buffer: *mut Buffer,
}

impl Playback {
    /// Play 16 kHz mono samples asynchronously after an explicit preview request.
    pub fn start(samples: &[i16]) -> Result<Self, String> {
        if samples.is_empty() {
            return Err("这段回放没有声音。".into());
        }
        let bytes = u32::try_from(size_of_val(samples)).map_err(|_| "这段录音太长，无法预览。")?;
        let mut data = samples.to_vec();
        let buffer = Box::new(Buffer {
            header: WAVEHDR {
                lpData: PSTR(data.as_mut_ptr().cast()),
                dwBufferLength: bytes,
                ..Default::default()
            },
            _samples: data,
        });
        let mut output = HWAVEOUT::default();
        unsafe {
            if waveOutOpen(
                Some(&mut output),
                WAVE_MAPPER,
                &FORMAT,
                None,
                None,
                CALLBACK_NULL,
            ) != MMSYSERR_NOERROR
            {
                return Err("无法播放录音，请检查声音输出设备。".into());
            }
            // Windows retains both addresses and updates header flags until unprepare.
            let buffer = Box::into_raw(buffer);
            let playback = Self { output, buffer };
            let header = &raw mut (*buffer).header;
            if waveOutPrepareHeader(output, header, HEADER_SIZE) != MMSYSERR_NOERROR
                || waveOutWrite(output, header, HEADER_SIZE) != MMSYSERR_NOERROR
            {
                return Err("无法播放这段录音。".into());
            }
            Ok(playback)
        }
    }
}

impl Drop for Playback {
    fn drop(&mut self) {
        unsafe {
            waveOutReset(self.output);
            let header = &raw mut (*self.buffer).header;
            let result = waveOutUnprepareHeader(self.output, header, HEADER_SIZE);
            waveOutClose(self.output);
            // Do not free driver-owned memory if Windows failed to return the buffer.
            if result == MMSYSERR_NOERROR {
                drop(Box::from_raw(self.buffer));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{thread, time::Duration};
    use windows::Win32::Media::{MMTIME, TIME_SAMPLES};

    #[test]
    fn empty_input_does_not_open_a_device() {
        assert!(Playback::start(&[]).is_err());
    }

    fn position(playback: &Playback) -> u32 {
        let mut time = MMTIME {
            wType: TIME_SAMPLES,
            ..Default::default()
        };
        unsafe {
            assert_eq!(
                waveOutGetPosition(playback.output, &mut time, size_of::<MMTIME>() as u32),
                MMSYSERR_NOERROR
            );
            let format = time.wType;
            assert_eq!(format, TIME_SAMPLES);
            time.u.sample
        }
    }

    #[test]
    #[ignore = "requires an audio output device, submits only silence"]
    fn stopping_one_preview_keeps_the_other_running() {
        let silence = vec![0; 16000 * 5];
        let first = Playback::start(&silence).unwrap();
        let second = Playback::start(&silence).unwrap();
        drop(silence);
        assert_ne!(first.output, second.output);
        thread::sleep(Duration::from_millis(200));
        let before = position(&second);
        assert!(position(&first) > 0 && before > 0);
        drop(first);
        thread::sleep(Duration::from_millis(200));
        assert!(position(&second) > before);
    }
}
