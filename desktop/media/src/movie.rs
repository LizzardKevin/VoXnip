use super::Outputs;
use std::path::Path;
use windows::{
    core::{w, Result as WinResult, GUID, HSTRING},
    Win32::{Media::MediaFoundation::*, System::Com::*},
};

const MAX_EDGE: u32 = 2560;
const MIN_EDGE: u32 = 64;
const FPS: u32 = 20;
const STEP_MS: u64 = 1000 / FPS as u64;

struct Session;
impl Session {
    fn start() -> WinResult<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
            if let Err(err) = MFStartup(MF_VERSION, MFSTARTUP_NOSOCKET) {
                CoUninitialize();
                return Err(err);
            }
        }
        Ok(Self)
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            let _ = MFShutdown();
            CoUninitialize();
        }
    }
}

fn video_type(format: GUID, w: u32, h: u32) -> WinResult<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, &format)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, (u64::from(w) << 32) | u64::from(h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, (u64::from(FPS) << 32) | 1)?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, (1 << 32) | 1)?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        if format == MFVideoFormat_H264 {
            t.SetUINT32(&MF_MT_AVG_BITRATE, (w * h * 4).clamp(600_000, 10_000_000))?;
            // No reordered frames: video and audio must both start at zero.
            t.SetUINT32(&MF_MT_MPEG2_PROFILE, eAVEncH264VProfile_Base.0 as u32)?;
        } else {
            t.SetUINT32(&MF_MT_DEFAULT_STRIDE, w * 4)?;
        }
        Ok(t)
    }
}

fn audio_type(format: GUID) -> WinResult<IMFMediaType> {
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Audio)?;
        t.SetGUID(&MF_MT_SUBTYPE, &format)?;
        t.SetUINT32(&MF_MT_AUDIO_NUM_CHANNELS, 1)?;
        t.SetUINT32(&MF_MT_AUDIO_BITS_PER_SAMPLE, 16)?;
        if format == MFAudioFormat_AAC {
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 48000)?;
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 12000)?;
        } else {
            t.SetUINT32(&MF_MT_AUDIO_SAMPLES_PER_SECOND, 16000)?;
            t.SetUINT32(&MF_MT_AUDIO_AVG_BYTES_PER_SECOND, 32000)?;
            t.SetUINT32(&MF_MT_AUDIO_BLOCK_ALIGNMENT, 2)?;
        }
        Ok(t)
    }
}

fn sample(
    writer: &IMFSinkWriter,
    stream: u32,
    ms: u64,
    duration: u64,
    bytes: &[u8],
) -> WinResult<()> {
    unsafe {
        let len = u32::try_from(bytes.len())
            .map_err(|_| windows::core::Error::from(windows::Win32::Foundation::E_INVALIDARG))?;
        let buf = MFCreateMemoryBuffer(len)?;
        let mut dest = std::ptr::null_mut();
        buf.Lock(&mut dest, None, None)?;
        // The newly allocated locked buffer has exactly len writable bytes.
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), dest, bytes.len());
        buf.Unlock()?;
        buf.SetCurrentLength(len)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buf)?;
        sample.SetSampleTime(ms as i64 * 10000)?;
        sample.SetSampleDuration(duration as i64 * 10000)?;
        writer.WriteSample(stream, &sample)
    }
}

// Media Foundation scales RGB input and converts it to 4:2:0 before encoding.
fn output_size(w: u32, h: u32) -> (u32, u32) {
    let edge = w.max(h).max(MAX_EDGE);
    let fit = |v: u32| ((v * MAX_EDGE + edge / 2) / edge).next_multiple_of(2);
    (fit(w), fit(h))
}

fn setup(
    stream: &IMFByteStream,
    w: u32,
    h: u32,
    sound: bool,
) -> WinResult<(IMFSinkWriter, u32, Option<u32>)> {
    unsafe {
        let writer = MFCreateSinkWriterFromURL(w!("clip.mp4"), stream, None)?;
        let (out_w, out_h) = output_size(w, h);
        let video = writer.AddStream(&video_type(MFVideoFormat_H264, out_w, out_h)?)?;
        let audio = if sound {
            Some(writer.AddStream(&audio_type(MFAudioFormat_AAC)?)?)
        } else {
            None
        };
        writer.SetInputMediaType(video, &video_type(MFVideoFormat_RGB32, w, h)?, None)?;
        if let Some(index) = audio {
            writer.SetInputMediaType(index, &audio_type(MFAudioFormat_PCM)?, None)?;
        }
        writer.BeginWriting()?;
        Ok((writer, video, audio))
    }
}

fn media_error(err: windows::core::Error) -> String {
    format!("Windows 无法生成实况回放。{err}")
}

pub(super) fn write<'a>(
    path: &'a Path,
    files: &mut Outputs<'a>,
    width: u32,
    height: u32,
    duration: u64,
    audio: &[i16],
    mut render: impl FnMut(u64, &mut [u32]) -> Result<(), String>,
) -> Result<u64, String> {
    let _session = Session::start().map_err(media_error)?;
    let stream = unsafe {
        MFCreateFile(
            MF_ACCESSMODE_WRITE,
            MF_OPENMODE_FAIL_IF_EXIST,
            MF_FILEFLAGS_NONE,
            &HSTRING::from(path.as_os_str()),
        )
    }
    .map_err(media_error)?;
    files.clip = Some(path);
    // Pad thin strips before downscaling so their aspect ratio is preserved.
    let minimum = MIN_EDGE.max((width.max(height) * MIN_EDGE).div_ceil(MAX_EDGE));
    let w = width.max(minimum);
    let h = height.max(minimum);
    let (writer, video, sound) = setup(&stream, w, h, !audio.is_empty()).map_err(media_error)?;
    let mut frame = vec![0; width as usize * height as usize];
    let mut padded = if width != w || height != h {
        vec![0xff000000; (w * h) as usize]
    } else {
        Vec::new()
    };
    let mut pcm = [0i16; STEP_MS as usize * 16];
    let mut last = 0;
    for ms in (0..duration).step_by(STEP_MS as usize) {
        let len = (duration - ms).min(STEP_MS);
        render(ms, &mut frame)?;
        for (src, dst) in frame
            .chunks_exact(width as usize)
            .zip(padded.chunks_exact_mut(w as usize))
        {
            dst[..src.len()].copy_from_slice(src);
        }
        // A partial last sample can be dropped by the encoder. Keep the last annotation visible.
        let pixels = if padded.is_empty() { &frame } else { &padded };
        sample(&writer, video, ms, STEP_MS, bytemuck::cast_slice(pixels)).map_err(media_error)?;
        if let Some(index) = sound {
            let start = ms as usize * 16;
            let block = &mut pcm[..len as usize * 16];
            let n = block.len().min(audio.len().saturating_sub(start));
            if n != 0 {
                block[..n].copy_from_slice(&audio[start..start + n]);
            }
            block[n..].fill(0);
            sample(&writer, index, ms, len, bytemuck::cast_slice(block)).map_err(media_error)?;
        }
        last = ms;
    }
    unsafe { writer.Finalize() }.map_err(media_error)?;
    Ok(last * 1000)
}
