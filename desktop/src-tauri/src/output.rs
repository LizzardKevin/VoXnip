//! Only flattened, opaque pixels may leave the editor. This type has no access to
//! the original desktop, annotation layers, text inputs or history.
mod clipboard;
#[cfg(test)]
mod tests;

pub use clipboard::{copy_files, copy_hex, copy_text, sequence};
use std::{
    fs,
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
};
use windows_sys::Win32::{Foundation::HWND, System::SystemInformation::GetLocalTime};

/// Top-down Windows pixel order, 0xffRRGGBB. Coordinates are always physical.
pub struct Image {
    pub width: i32,
    pub height: i32,
    pub pixels: Vec<u32>,
}

/// Only PNG bytes cross the image component boundary. The receiving function
/// does not get the original desktop, editable document, microphone or HWND.
pub trait PngReceiver {
    type Output;
    fn receive(&self, png: &[u8]) -> Result<Self::Output, String>;
}

impl PngReceiver for Path {
    type Output = PathBuf;
    fn receive(&self, png: &[u8]) -> Result<Self::Output, String> {
        save_new(self, &file_stem(), png)
    }
}

/// Pins retain an original Image for editing. Only a completed composition
/// has the capability to publish an image.
pub struct Rendered(pub Image);
impl std::ops::Deref for Rendered {
    type Target = Image;
    fn deref(&self) -> &Image {
        &self.0
    }
}

pub struct Receipt<T> {
    /// Reuse precisely the flattened bytes passed to the file and clipboard.
    pub png: Vec<u8>,
    pub sequence: Option<u32>,
    pub delivered: Option<T>,
    /// The file is already on disk even when the clipboard is busy.
    pub copy_error: Option<String>,
}

impl Image {
    pub(crate) fn png(&self) -> Result<Vec<u8>, String> {
        let mut rgb = Vec::with_capacity(self.pixels.len() * 3);
        for &pixel in &self.pixels {
            let [_, r, g, b] = pixel.to_be_bytes();
            rgb.extend_from_slice(&[r, g, b]);
        }
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, self.width as u32, self.height as u32);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        encoder.set_filter(png::Filter::Sub);
        let mut writer = encoder.write_header().map_err(|e| e.to_string())?;
        writer.write_image_data(&rgb).map_err(|e| e.to_string())?;
        writer.finish().map_err(|e| e.to_string())?;
        Ok(bytes)
    }

    fn write_bottom_up(&self, data: &mut [u32]) {
        let width = self.width as usize;
        for (src, dst) in self
            .pixels
            .chunks_exact(width)
            .zip(data.chunks_exact_mut(width).rev())
        {
            dst.copy_from_slice(src);
        }
    }
}

impl Rendered {
    /// Clipboard and the selected receiver share one encoder pass.
    pub fn finish<R: PngReceiver + ?Sized>(
        &self,
        owner: HWND,
        expected: Option<u32>,
        receiver: Option<&R>,
    ) -> Result<Receipt<R::Output>, String> {
        if self.width <= 0
            || self.height <= 0
            || self.pixels.len() != self.width as usize * self.height as usize
        {
            return Err("无效的截图尺寸。".into());
        }
        if expected.is_some_and(|seq| !ours_to_replace(seq, sequence())) {
            // A newer copy has priority over *both* automatic destinations.
            // publish() repeats the check with the clipboard open.
            return Ok(Receipt {
                png: Vec::new(),
                sequence: None,
                delivered: None,
                copy_error: None,
            });
        }
        let png = self.png()?;
        deliver(png, receiver, expected, |bytes, seq| {
            clipboard::publish(owner, self, bytes, seq)
        })
    }
}

fn deliver<R: PngReceiver + ?Sized>(
    png: Vec<u8>,
    receiver: Option<&R>,
    expected: Option<u32>,
    publish: impl FnOnce(&[u8], u32) -> Result<Option<u32>, String>,
) -> Result<Receipt<R::Output>, String> {
    let saved = receiver.map(|sink| sink.receive(&png)).transpose();
    // Only manual saves require a writable folder. Copy and smart paste
    // still work when a portable profile points at a disconnected drive.
    let delivered = if expected.is_some() {
        saved.unwrap_or(None)
    } else {
        saved?
    };
    let (sequence, copy_error) = match expected {
        Some(seq) => match publish(&png, seq) {
            Ok(sequence) => (sequence, None),
            Err(e) if delivered.is_some() => (None, Some(e)),
            Err(e) => return Err(e),
        },
        None => (None, None),
    };
    Ok(Receipt {
        png,
        sequence,
        delivered,
        copy_error,
    })
}

pub(crate) fn file_stem() -> String {
    let mut t = windows_sys::Win32::Foundation::SYSTEMTIME::default();
    unsafe { GetLocalTime(&mut t) };
    format!(
        "VoXnip_{:04}{:02}{:02}_{:02}{:02}{:02}_{:03}",
        t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond, t.wMilliseconds
    )
}

fn save_new(dir: &Path, stem: &str, png: &[u8]) -> Result<PathBuf, String> {
    fs::create_dir_all(dir).map_err(|e| format!("无法创建截图目录 {}，{e}", dir.display()))?;
    for suffix in 0u32.. {
        let path = dir.join(if suffix == 0 {
            format!("{stem}.png")
        } else {
            format!("{stem}_{suffix}.png")
        });
        let mut file = match fs::File::create_new(&path) {
            Ok(file) => file,
            Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("无法保存 {}，{e}", path.display())),
        };
        if let Err(e) = file.write_all(png) {
            drop(file);
            // This call exclusively created the incomplete file.
            let _ = fs::remove_file(&path);
            return Err(format!("无法写入截图，{e}"));
        }
        return Ok(path);
    }
    Err("截图文件重名。".into())
}

fn ours_to_replace(expected: u32, actual: u32) -> bool {
    expected != 0 && expected == actual
}
