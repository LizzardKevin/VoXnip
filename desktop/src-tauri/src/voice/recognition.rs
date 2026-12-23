use super::{pack, Decoder, Transcript, MIN_PEAK, MIN_SAMPLES, RATE};
use std::{
    ffi::{c_char, c_void, CStr, CString},
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr,
};
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE},
    System::LibraryLoader::{
        GetModuleHandleW, GetProcAddress, LoadLibraryExW, LOAD_LIBRARY_SEARCH_SYSTEM32,
    },
};

// SherpaOnnxOfflineRecognizerConfig, sherpa-onnx-core 2.0.4 win_amd64.
// Offsets and sizeof are from the wheel's c-api.h. Omitted model families
// and decoder options must be zeroed. pack::verify pins this exact ABI.
#[repr(C)]
struct Config {
    sample_rate: i32,
    feature_dim: i32,
    _other_models: [u8; 96],
    tokens: *const c_char,
    threads: i32,
    debug: i32,
    provider: *const c_char,
    _model_options: [u8; 32],
    model: *const c_char,
    language: *const c_char,
    use_itn: i32,
    _rest_of_models_and_lm: [u8; 364],
    decoding_method: *const c_char,
    _other_options: [u8; 88],
}

#[cfg(target_arch = "x86_64")]
const _: () = {
    assert!(std::mem::size_of::<Config>() == 640);
    assert!(std::mem::offset_of!(Config, tokens) == 104);
    assert!(std::mem::offset_of!(Config, model) == 160);
    assert!(std::mem::offset_of!(Config, decoding_method) == 544);
};

struct Library(HMODULE);

impl Library {
    fn load(folder: &Path, name: &str) -> Result<Self, String> {
        let path: Vec<u16> = folder
            .join(name)
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        // Preload the verified runtime by absolute path. Resolve all other
        // dependencies from System32 only, never the user's import directory.
        let handle =
            unsafe { LoadLibraryExW(path.as_ptr(), ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32) };
        if handle.is_null() {
            return Err("unavailable".into());
        }
        let dll = Self(handle);
        let basename: Vec<u16> = name.encode_utf16().chain([0]).collect();
        if unsafe { GetModuleHandleW(basename.as_ptr()) } != handle {
            return Err("unavailable".into());
        }
        Ok(dll)
    }
}

impl Drop for Library {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}

type Handle = *const c_void;
type Destroy = unsafe extern "C" fn(Handle);

struct Owned(Handle, Destroy);

impl Owned {
    fn new(handle: Handle, destroy: Destroy) -> Result<Self, String> {
        if handle.is_null() {
            Err("failed".into())
        } else {
            Ok(Self(handle, destroy))
        }
    }
}

impl Drop for Owned {
    fn drop(&mut self) {
        unsafe {
            (self.1)(self.0);
        }
    }
}

fn audible(samples: &[f32]) -> bool {
    // SenseVoice can turn a lone click or stationary noise into a short word.
    // Look for at least 60 ms of changing energy before decoding a segment.
    const FRAME: usize = RATE / 50;
    let (mut active, mut total, mut peak) = (0, 0.0, 0.0_f32);
    for frame in samples.as_chunks::<FRAME>().0 {
        let mean = frame.iter().sum::<f32>() / FRAME as f32;
        let power = frame.iter().map(|x| (x - mean).powi(2)).sum::<f32>() / FRAME as f32;
        if power > MIN_PEAK * MIN_PEAK {
            active += 1;
            total += power;
            peak = peak.max(power);
        }
    }
    samples.len() >= MIN_SAMPLES && active >= 3 && peak * active as f32 > 1.5 * total
}

pub(super) fn append_segment(text: &mut String, part: &str) {
    let part = part.trim();
    if text.ends_with(|x: char| x.is_ascii_alphanumeric() || ".?!,".contains(x))
        && part.starts_with(|x: char| x.is_ascii_alphanumeric())
    {
        text.push(' ');
    }
    text.push_str(part);
}

pub(super) const MAX_SEGMENT: usize = 28 * RATE;

// Match the offline prototype's long-utterance behavior. Cut in the quietest
// 100 ms of seconds 20–28 rather than in the middle of a word.
pub(super) fn segment_len(samples: &[f32]) -> usize {
    if samples.len() <= MAX_SEGMENT {
        return samples.len();
    }
    const WINDOW: usize = RATE / 10;
    let mut best = (f32::INFINITY, 0);
    for offset in (20 * RATE..MAX_SEGMENT).step_by(WINDOW) {
        let energy: f32 = samples[offset..offset + WINDOW].iter().map(|x| x * x).sum();
        if energy < best.0 {
            best = (energy, offset + WINDOW / 2);
        }
    }
    best.1
}

// Drop order matters: destroy the recognizer while both modules are loaded.
pub(super) struct Engine {
    recognizer: Owned,
    stream: unsafe extern "C" fn(Handle) -> Handle,
    free_stream: Destroy,
    accept: unsafe extern "C" fn(Handle, i32, *const f32, i32),
    decode_stream: unsafe extern "C" fn(Handle, Handle),
    result: unsafe extern "C" fn(Handle) -> Handle,
    free_result: Destroy,
    _api: Library,
    _runtime: Library,
    _files: Vec<std::fs::File>,
}

impl Engine {
    pub(super) fn load(folder: &Path, language: &str) -> Result<Self, String> {
        let _files = pack::verify(folder, false).map_err(|_| "unavailable")?;
        let _runtime = Library::load(folder, "onnxruntime.dll")?;
        let api = Library::load(folder, "sherpa-onnx-c-api.dll")?;
        let path = |name: &str| {
            CString::new(folder.join(name).to_str().ok_or("unavailable")?)
                .map_err(|_| "unavailable")
        };
        let model = path("model.int8.onnx")?;
        let tokens = path("tokens.txt")?;
        let language = CString::new(language).map_err(|_| "failed")?;
        // SAFETY: exact DLL bytes checked above. All pointers are scoped to this
        // worker. Results, streams and recognizer are destroyed before the module.
        unsafe {
            macro_rules! symbol {
                ($name:literal, $ty:ty) => {{
                    let function =
                        GetProcAddress(api.0, concat!("SherpaOnnx", $name, "\0").as_ptr())
                            .ok_or("unavailable")?;
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $ty>(function)
                }};
            }
            let create = symbol!(
                "CreateOfflineRecognizer",
                unsafe extern "C" fn(*const Config) -> Handle
            );
            let destroy = symbol!("DestroyOfflineRecognizer", Destroy);
            let stream = symbol!(
                "CreateOfflineStream",
                unsafe extern "C" fn(Handle) -> Handle
            );
            let free_stream = symbol!("DestroyOfflineStream", Destroy);
            let accept = symbol!(
                "AcceptWaveformOffline",
                unsafe extern "C" fn(Handle, i32, *const f32, i32)
            );
            let decode = symbol!("DecodeOfflineStream", unsafe extern "C" fn(Handle, Handle));
            let result = symbol!(
                "GetOfflineStreamResult",
                unsafe extern "C" fn(Handle) -> Handle
            );
            let free_result = symbol!("DestroyOfflineRecognizerResult", Destroy);
            let config = Config {
                sample_rate: RATE as i32,
                feature_dim: 80,
                tokens: tokens.as_ptr(),
                threads: 4,
                provider: c"cpu".as_ptr(),
                model: model.as_ptr(),
                language: language.as_ptr(),
                use_itn: 1,
                decoding_method: c"greedy_search".as_ptr(),
                ..std::mem::zeroed()
            };
            let recognizer = Owned::new(create(&config), destroy)?;
            Ok(Self {
                recognizer,
                stream,
                free_stream,
                accept,
                decode_stream: decode,
                result,
                free_result,
                _api: api,
                _runtime,
                _files,
            })
        }
    }
}

impl Decoder for Engine {
    fn decode(&self, mut samples: &[f32]) -> Transcript {
        // The API owns each stream/result until its matching destroy call.
        unsafe {
            let mut text = String::new();
            while !samples.is_empty() {
                let (part, tail) = samples.split_at(segment_len(samples));
                samples = tail;
                if !audible(part) {
                    continue;
                }
                let s = Owned::new((self.stream)(self.recognizer.0), self.free_stream)?;
                (self.accept)(s.0, RATE as i32, part.as_ptr(), part.len() as i32);
                (self.decode_stream)(self.recognizer.0, s.0);
                let r = Owned::new((self.result)(s.0), self.free_result)?;
                // First field of SherpaOnnxOfflineRecognizerResult is const char *text.
                let utf8 = *r.0.cast::<*const c_char>();
                if utf8.is_null() {
                    return Err("failed".into());
                }
                append_segment(
                    &mut text,
                    CStr::from_ptr(utf8).to_str().map_err(|_| "failed")?,
                );
            }
            if text.chars().any(char::is_alphanumeric) {
                Ok(text)
            } else {
                Err("silent".into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn non_speech_does_not_become_a_note() {
        let mut click = vec![0.0; RATE];
        click[RATE / 2] = 0.95;
        let mut seed = 1u32;
        let noise: Vec<_> = (0..RATE)
            .map(|_| {
                seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
                (seed as i32) as f32 / i32::MAX as f32 / 100.0
            })
            .collect();
        let mut tone: Vec<_> = (0..RATE)
            .map(|i| (std::f32::consts::TAU * 440.0 * i as f32 / RATE as f32).sin() * 0.2)
            .collect();
        assert!(!audible(&click));
        assert!(!audible(&noise));
        assert!(!audible(&tone));
        for x in &mut tone[..RATE / 3] {
            *x *= 0.1;
        }
        for x in &mut tone[RATE / 2..] {
            *x *= 0.1;
        }
        assert!(audible(&tone));
    }

    #[test]
    fn english_segments_keep_word_boundaries_without_spacing_chinese() {
        let mut text = String::new();
        for part in [" Draw the ", " circle. ", " Adjust it. ", " 截 ", " 语 "] {
            append_segment(&mut text, part);
        }
        assert_eq!(text, "Draw the circle. Adjust it.截语");
    }

    #[test]
    fn long_notes_split_at_a_quiet_point_without_losing_samples() {
        let mut note = vec![0.25; 40 * RATE];
        note[23 * RATE..23 * RATE + RATE / 10].fill(0.0);
        let cut = segment_len(&note);
        assert_eq!(cut, 23 * RATE + RATE / 20);
        assert_eq!(cut + segment_len(&note[cut..]), note.len());
    }
}
