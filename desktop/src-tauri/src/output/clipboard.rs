use super::{ours_to_replace, Image};
use std::slice;
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{GlobalFree, HGLOBAL, HWND},
        Graphics::Gdi::{BITMAPINFOHEADER, BI_RGB},
        System::{DataExchange::*, Memory::*},
    },
};

const CF_DIB: u32 = 8;
const MEMORY: &str = "内存不足，无法准备截图。";

pub fn sequence() -> u32 {
    unsafe { GetClipboardSequenceNumber() }
}

/// The clipboard owns a block only after a successful SetClipboardData.
struct Block(HGLOBAL);

impl Block {
    unsafe fn new(size: usize, write: impl FnOnce(*mut u8)) -> Result<Self, String> {
        let block = Self(GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, size));
        if block.0.is_null() {
            return Err(MEMORY.into());
        }
        let ptr = GlobalLock(block.0);
        if ptr.is_null() {
            return Err(MEMORY.into());
        }
        write(ptr.cast());
        GlobalUnlock(block.0);
        Ok(block)
    }
    unsafe fn image(image: &Image) -> Result<Self, String> {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: image.width,
            biHeight: image.height,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            ..Default::default()
        };
        Self::new(size_of_val(&header) + image.pixels.len() * 4, |ptr| {
            let head = ptr.cast::<BITMAPINFOHEADER>();
            head.write(header);
            image.write_bottom_up(slice::from_raw_parts_mut(
                head.add(1).cast(),
                image.pixels.len(),
            ));
        })
    }
    unsafe fn transfer(self, format: u32) -> Result<(), String> {
        if SetClipboardData(format, self.0).is_null() {
            return Err("无法将截图复制到剪贴板。".into());
        }
        std::mem::forget(self);
        Ok(())
    }
}
impl Drop for Block {
    fn drop(&mut self) {
        if !self.0.is_null() {
            unsafe {
                GlobalFree(self.0);
            }
        }
    }
}

struct Open;
impl Drop for Open {
    fn drop(&mut self) {
        unsafe {
            CloseClipboard();
        }
    }
}

pub fn copy_hex(owner: HWND, rgb: u32, expected: u32) -> Result<Option<u32>, String> {
    copy_text(owner, &format!("#{:06X}", rgb & 0xffffff), expected)
}

pub fn copy_text(owner: HWND, value: &str, expected: u32) -> Result<Option<u32>, String> {
    const CF_UNICODETEXT: u32 = 13;
    let text: Vec<u16> = value
        .replace("\r\n", "\n")
        .replace('\n', "\r\n")
        .encode_utf16()
        .chain([0])
        .collect();
    unsafe {
        let block = Block::new(text.len() * 2, |ptr| {
            std::ptr::copy_nonoverlapping(text.as_ptr(), ptr.cast(), text.len())
        })?;
        replace(owner, expected, || block.transfer(CF_UNICODETEXT))
    }
}

// CF_HDROP is one DROPFILES header and a double-NUL terminated list of
// absolute UTF-16 paths. Keeping the file list separate from CF_DIB lets
// Chromium expose both attachments instead of synthesizing one pasted PNG.
fn file_list(paths: &[std::path::PathBuf]) -> Result<Vec<u8>, String> {
    use std::os::windows::ffi::OsStrExt;
    if paths.is_empty() || paths.iter().any(|p| !p.is_absolute()) {
        return Err("附件路径无效".into());
    }
    let mut bytes = vec![0u8; 20];
    bytes[0..4].copy_from_slice(&20u32.to_le_bytes());
    bytes[16] = 1;
    for path in paths {
        for unit in path.as_os_str().encode_wide() {
            if unit == 0 {
                return Err("附件路径无效".into());
            }
            bytes.extend_from_slice(&unit.to_le_bytes());
        }
        bytes.extend_from_slice(&[0, 0]);
    }
    bytes.extend_from_slice(&[0, 0]);
    Ok(bytes)
}

pub fn copy_files(
    owner: HWND,
    paths: &[std::path::PathBuf],
    expected: u32,
) -> Result<Option<u32>, String> {
    if !paths.iter().all(|path| path.is_file()) {
        return Err("附件不存在".into());
    }
    let bytes = file_list(paths)?;
    unsafe {
        let block = Block::new(bytes.len(), |ptr| {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len())
        })?;
        replace(owner, expected, || block.transfer(15))
    }
}

pub(super) fn publish(
    owner: HWND,
    image: &Image,
    png: &[u8],
    expected: u32,
) -> Result<Option<u32>, String> {
    unsafe {
        let format = RegisterClipboardFormatW(w!("PNG"));
        if format == 0 {
            return Err("无法注册剪贴板 PNG 格式。".into());
        }
        let dib = Block::image(image)?;
        let compressed = Block::new(png.len(), |dst| {
            std::ptr::copy_nonoverlapping(png.as_ptr(), dst, png.len())
        })?;
        replace(owner, expected, || {
            dib.transfer(CF_DIB)?;
            compressed.transfer(format)
        })
    }
}

fn replace(
    owner: HWND,
    expected: u32,
    transfer: impl FnOnce() -> Result<(), String>,
) -> Result<Option<u32>, String> {
    unsafe {
        if owner.is_null() || OpenClipboard(owner) == 0 {
            return Err("剪贴板正被占用，请稍后再试。".into());
        }
        let opened = Open;
        // Check under the same lock as the write. Do not overwrite a later copy.
        if !ours_to_replace(expected, sequence()) {
            return Ok(None);
        }
        if EmptyClipboard() == 0 {
            return Err("无法更新剪贴板。".into());
        }
        #[cfg(feature = "acceptance")]
        mark_test_copy()?;
        transfer()?;
        // CloseClipboard can synthesize more formats and advance the sequence.
        // Only adopt that final number if this HWND is still the owner. A copy
        // from another app during the handover must never become our paste.
        drop(opened);
        let final_sequence = sequence();
        let still_ours =
            GetClipboardOwner() == owner && ours_to_replace(final_sequence, sequence());
        Ok(still_ours.then_some(final_sequence))
    }
}

#[cfg(feature = "acceptance")]
unsafe fn mark_test_copy() -> Result<(), String> {
    let name: Vec<_> = format!("VoXnip.Acceptance.{}\0", std::process::id())
        .encode_utf16()
        .collect();
    for id in [
        w!("ExcludeClipboardContentFromMonitorProcessing"),
        w!("CanIncludeInClipboardHistory"),
        w!("CanUploadToCloudClipboard"),
        name.as_ptr(),
    ] {
        let format = RegisterClipboardFormatW(id);
        if format == 0 {
            return Err("无法设置测试截图的剪贴板标记。".into());
        }
        Block::new(4, |_| {})?.transfer(format)?;
    }
    Ok(())
}
