//! Owned Windows dialogs. Work on the calling UI thread or in a dedicated STA.
//! None is a normal cancellation and must preserve the existing preference.
use std::path::Path;
use windows::{
    core::{Result as WinResult, HRESULT, HSTRING},
    Win32::{
        Foundation::{ERROR_CANCELLED, HWND},
        System::Com::{
            CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_APARTMENTTHREADED,
        },
        UI::Shell::{
            FileOpenDialog, IFileOpenDialog, IShellItem, SHCreateItemFromParsingName,
            FOS_FORCEFILESYSTEM, FOS_NOCHANGEDIR, FOS_PATHMUSTEXIST, FOS_PICKFOLDERS,
            SIGDN_FILESYSPATH,
        },
    },
};
use windows_sys::Win32::{
    Foundation::HWND as RawWindow, Graphics::Gdi::*, UI::Controls::Dialogs::*,
};

unsafe fn pick_directory(owner: HWND, start: &Path) -> WinResult<Option<String>> {
    let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER)?;
    dialog.SetOptions(
        dialog.GetOptions()?
            | FOS_FORCEFILESYSTEM
            | FOS_PICKFOLDERS
            | FOS_PATHMUSTEXIST
            | FOS_NOCHANGEDIR,
    )?;
    if let Some(dir) = start.ancestors().find(|p| p.is_dir()) {
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(dir.as_os_str()), None)?;
        dialog.SetFolder(&item)?;
    }
    if let Err(e) = dialog.Show(Some(owner)) {
        if e.code() == HRESULT::from_win32(ERROR_CANCELLED.0) {
            return Ok(None);
        }
        return Err(e);
    }
    let ptr = dialog.GetResult()?.GetDisplayName(SIGDN_FILESYSPATH)?;
    let value = ptr.to_string();
    CoTaskMemFree(Some(ptr.0.cast()));
    Ok(Some(value?))
}

#[tauri::command]
pub async fn choose_folder(
    window: tauri::WebviewWindow,
    current: String,
) -> Result<Option<String>, String> {
    let handle = window.hwnd().map_err(|e| e.to_string())?.0 as isize;
    tauri::async_runtime::spawn_blocking(move || unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED)
            .ok()
            .map_err(|e| e.to_string())?;
        let selected = pick_directory(HWND(handle as _), Path::new(&current));
        CoUninitialize();
        selected.map_err(|e| e.to_string())
    })
    .await
    .map_err(|e| e.to_string())?
}

#[tauri::command]
pub fn choose_font(window: tauri::WebviewWindow, current: &str) -> Result<Option<String>, String> {
    let handle = window.hwnd().map_err(|e| e.to_string())?;
    Ok(font(handle.0, current))
}

pub fn font(owner: RawWindow, name: &str) -> Option<String> {
    let mut font = LOGFONTW {
        lfHeight: -18,
        lfCharSet: DEFAULT_CHARSET,
        ..Default::default()
    };
    for (dst, c) in font.lfFaceName.iter_mut().take(31).zip(name.encode_utf16()) {
        *dst = c;
    }
    let mut chooser = CHOOSEFONTW {
        lStructSize: size_of::<CHOOSEFONTW>() as u32,
        hwndOwner: owner,
        lpLogFont: &mut font,
        Flags: CF_SCREENFONTS
            | CF_INITTOLOGFONTSTRUCT
            | CF_FORCEFONTEXIST
            | CF_NOVERTFONTS
            | CF_NOSIZESEL
            | CF_NOSTYLESEL,
        ..Default::default()
    };
    if unsafe { ChooseFontW(&mut chooser) } == 0 {
        return None;
    }
    let n = font.lfFaceName.iter().position(|&c| c == 0)?;
    if n == 0 {
        return None;
    }
    String::from_utf16(&font.lfFaceName[..n]).ok()
}

pub fn choose_file(owner: RawWindow, filter: &str) -> Option<std::path::PathBuf> {
    use std::{ffi::OsString, os::windows::ffi::OsStringExt};
    let mut buffer = vec![0u16; 32768];
    let filter: Vec<u16> = filter.encode_utf16().chain([0, 0]).collect();
    let mut request = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        hwndOwner: owner,
        lpstrFile: buffer.as_mut_ptr(),
        nMaxFile: buffer.len() as u32,
        lpstrFilter: filter.as_ptr(),
        nFilterIndex: 1,
        Flags: OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_NOCHANGEDIR
            | OFN_EXPLORER
            | OFN_DONTADDTORECENT,
        ..Default::default()
    };
    if unsafe { GetOpenFileNameW(&mut request) } == 0 {
        return None;
    }
    let end = buffer.iter().position(|&unit| unit == 0)?;
    Some(OsString::from_wide(&buffer[..end]).into())
}

pub fn color(owner: RawWindow, rgb: u32, palette: [u32; 6]) -> Option<u32> {
    let mut custom = [0xffffff; 16];
    for (dst, c) in custom.iter_mut().zip(palette) {
        *dst = c.swap_bytes() >> 8
    }
    let mut dialog = CHOOSECOLORW {
        lStructSize: size_of::<CHOOSECOLORW>() as u32,
        hwndOwner: owner,
        rgbResult: rgb.swap_bytes() >> 8,
        lpCustColors: custom.as_mut_ptr(),
        Flags: CC_RGBINIT | CC_FULLOPEN,
        ..Default::default()
    };
    (unsafe { ChooseColorW(&mut dialog) } != 0).then(|| dialog.rgbResult.swap_bytes() >> 8)
}
