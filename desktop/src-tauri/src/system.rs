//! Windows per-user integration. Never elevate or change Windows' approval flag.
use std::{
    ffi::OsStr,
    os::windows::ffi::OsStrExt,
    path::Path,
    ptr::{null, null_mut},
};
use windows_sys::core::w;
use windows_sys::Win32::{
    Foundation::{ERROR_FILE_NOT_FOUND, ERROR_SUCCESS},
    Globalization::GetUserDefaultUILanguage,
    System::Registry::*,
    UI::WindowsAndMessaging::{MessageBoxW, MB_ICONERROR, MB_OK},
};

fn wide(s: impl AsRef<OsStr>) -> Vec<u16> {
    s.as_ref().encode_wide().chain([0]).collect()
}

/// The canvas and pin use single-letter commands. Only the edit control
/// inside them should convert those letters to VK_PROCESSKEY.
pub unsafe fn canvas_keyboard(hwnd: windows_sys::Win32::Foundation::HWND) {
    windows_sys::Win32::UI::Input::Ime::ImmAssociateContext(hwnd, null_mut());
}

// WebView2 may leave a square resize grip outside the transparent CSS corners.
// Clip the HWND too, leaving the final antialiased edge to the web view.
pub fn round_settings(window: &tauri::WebviewWindow) {
    use windows_sys::Win32::{
        Foundation::RECT,
        Graphics::Gdi::{CreateRoundRectRgn, DeleteObject, EqualRgn, GetWindowRgn, SetWindowRgn},
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{GetWindowRect, IsIconic},
        },
    };
    let Ok(handle) = window.hwnd() else { return };
    let hwnd = handle.0;
    let mut rect = RECT::default();
    unsafe {
        if IsIconic(hwnd) != 0 || GetWindowRect(hwnd, &mut rect) == 0 {
            return;
        }
        let radius: u32 = env!("SETTINGS_RADIUS").parse().unwrap();
        let diameter = ((radius * 2 - 2) * GetDpiForWindow(hwnd) + 48) as i32 / 96;
        let region = CreateRoundRectRgn(
            0,
            0,
            rect.right - rect.left + 1,
            rect.bottom - rect.top + 1,
            diameter,
            diameter,
        );
        if region.is_null() {
            return;
        }
        let old = CreateRoundRectRgn(0, 0, 1, 1, 0, 0);
        let same = GetWindowRgn(hwnd, old) != 0 && EqualRgn(old, region) != 0;
        DeleteObject(old);
        // Windows owns the new region only when SetWindowRgn succeeds.
        if same || SetWindowRgn(hwnd, region, 1) == 0 {
            DeleteObject(region);
        }
    }
}
pub fn report(text: &str) {
    unsafe {
        MessageBoxW(
            null_mut(),
            wide(text).as_ptr(),
            w!("截语 · VoXnip"),
            MB_OK | MB_ICONERROR,
        );
    }
}

pub fn hide_for_capture(window: &tauri::WebviewWindow) -> Result<(), String> {
    use windows::Win32::Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_TRANSITIONS_FORCEDISABLED};
    // DWM can keep blending out the destroyed WebView over the next desktop frame.
    // Suppress that animation only when this window is closing to take a shot.
    let hwnd = window.hwnd().map_err(|e| e.to_string())?;
    unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_TRANSITIONS_FORCEDISABLED,
            (&1i32 as *const i32).cast(),
            size_of::<i32>() as u32,
        )
        .map_err(|e| e.to_string())?;
    }
    window
        .hide()
        .and_then(|_| window.destroy())
        .map_err(|e| e.to_string())
}

pub fn system_language() -> &'static str {
    match unsafe { GetUserDefaultUILanguage() } & 0x3ff {
        4 => "zh",
        12 => "fr",
        17 => "ja",
        10 => "es",
        18 => "ko",
        _ => "en",
    }
}

/// Report the current process token, not membership of the Administrators group.
pub fn elevated() -> Option<bool> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::{GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    let mut info = TOKEN_ELEVATION::default();
    let mut len = 0;
    let mut token = null_mut();
    unsafe {
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return None;
        }
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            (&mut info as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut len,
        );
        CloseHandle(token);
        (ok != 0).then_some(info.TokenIsElevated != 0)
    }
}

fn read(key: &str, name: &str, flags: u32) -> Result<Option<Vec<u8>>, String> {
    let mut data = vec![0u8; 4096];
    let mut len = data.len() as u32;
    let result = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(key).as_ptr(),
            wide(name).as_ptr(),
            flags,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut len,
        )
    };
    match result {
        ERROR_FILE_NOT_FOUND => Ok(None),
        ERROR_SUCCESS => {
            data.truncate(len as usize);
            Ok(Some(data))
        }
        _ => Err(std::io::Error::from_raw_os_error(result as i32).to_string()),
    }
}

fn preference_off(name: &str) -> bool {
    let key = r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    read(key, name, RRF_RT_REG_DWORD)
        .ok()
        .flatten()
        .is_some_and(|v| v == [0u8; 4])
}

pub fn dark() -> bool {
    preference_off("AppsUseLightTheme")
}

pub fn allow_glass() -> bool {
    use windows_sys::Win32::UI::{
        Accessibility::{HCF_HIGHCONTRASTON, HIGHCONTRASTW},
        WindowsAndMessaging::{SystemParametersInfoW, SPI_GETHIGHCONTRAST},
    };
    let mut contrast = HIGHCONTRASTW {
        cbSize: size_of::<HIGHCONTRASTW>() as u32,
        ..Default::default()
    };
    let queried = unsafe {
        SystemParametersInfoW(
            SPI_GETHIGHCONTRAST,
            contrast.cbSize,
            (&mut contrast as *mut HIGHCONTRASTW).cast(),
            0,
        )
    };
    !(queried != 0 && contrast.dwFlags & HCF_HIGHCONTRASTON != 0
        || preference_off("EnableTransparency"))
}

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const APPROVED: &str = r"Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run";
const NAME: &str = "VoXnip";
fn command(exe: &Path) -> String {
    format!("\"{}\" --background", exe.display())
}
fn current() -> Result<String, String> {
    std::env::current_exe()
        .map(|p| command(&p))
        .map_err(|e| e.to_string())
}
fn entry(run: &str) -> Result<Option<String>, String> {
    Ok(read(run, NAME, RRF_RT_REG_SZ)?.map(|s| {
        let utf16: Vec<_> = s
            .as_chunks::<2>()
            .0
            .iter()
            .copied()
            .map(u16::from_le_bytes)
            .take_while(|&v| v != 0)
            .collect();
        String::from_utf16_lossy(&utf16)
    }))
}

pub fn startup_state() -> Result<&'static str, String> {
    startup_at(RUN, APPROVED)
}

fn startup_at(run: &str, approved: &str) -> Result<&'static str, String> {
    let Some(value) = entry(run)? else {
        return Ok("off");
    };
    if !value.eq_ignore_ascii_case(&current()?) {
        return Ok("different");
    }
    if matches!(
        read(approved, NAME, RRF_RT_REG_BINARY)?.as_deref(),
        Some([3 | 7, ..])
    ) {
        return Ok("disabled");
    }
    Ok("on")
}

pub fn set_startup(enable: bool) -> Result<&'static str, String> {
    if cfg!(feature = "acceptance") {
        return Err("验收程序不能修改登录启动项。".into());
    }
    register_at(RUN, APPROVED, enable)
}

fn register_at(run: &str, approved: &str, enable: bool) -> Result<&'static str, String> {
    if startup_at(run, approved)? == "different" {
        return Err("已有另一位置的 VoXnip 登记了自启。请先从原程序关闭自启。".into());
    }
    let key = wide(run);
    let exe = wide(current()?);
    if enable && exe.len() > 260 {
        return Err("应用路径过长，请将程序放到更短的路径。".into());
    }
    let result = unsafe {
        if enable {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                w!("VoXnip"),
                REG_SZ,
                exe.as_ptr().cast(),
                (exe.len() * 2) as u32,
            )
        } else {
            RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), w!("VoXnip"))
        }
    };
    if result != ERROR_SUCCESS && !(result == ERROR_FILE_NOT_FOUND && !enable) {
        return Err(std::io::Error::from_raw_os_error(result as i32).to_string());
    }
    let actual = startup_at(run, approved)?;
    if enable != matches!(actual, "on" | "disabled") {
        return Err("Windows 未保留此启动设置。".into());
    }
    Ok(actual)
}

pub fn open_startup_panel() {
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            null_mut(),
            w!("open"),
            w!("ms-settings:startupapps"),
            null(),
            null(),
            1,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn process_token_is_queryable() {
        assert!(elevated().is_some());
        assert_eq!(env!("CARGO_PKG_VERSION"), "0.1.1");
    }
    #[test]
    fn register_read_and_remove_in_isolated_keys() {
        let id = std::process::id();
        let run = format!(r"Software\VoXnipTest-{id}-Run");
        let approved = format!(r"Software\VoXnipTest-{id}-Approved");
        assert_eq!(startup_at(&run, &approved).unwrap(), "off");
        assert_eq!(register_at(&run, &approved, true).unwrap(), "on");
        assert_eq!(entry(&run).unwrap().unwrap(), current().unwrap());
        let status = [3u8, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        unsafe {
            assert_eq!(
                RegSetKeyValueW(
                    HKEY_CURRENT_USER,
                    wide(&approved).as_ptr(),
                    w!("VoXnip"),
                    REG_BINARY,
                    status.as_ptr().cast(),
                    status.len() as u32
                ),
                ERROR_SUCCESS
            );
        }
        assert_eq!(startup_at(&run, &approved).unwrap(), "disabled");
        assert_eq!(register_at(&run, &approved, false).unwrap(), "off");
        unsafe {
            for key in [run, approved] {
                assert_eq!(
                    RegDeleteKeyW(HKEY_CURRENT_USER, wide(key).as_ptr()),
                    ERROR_SUCCESS
                );
            }
        }
    }
    #[test]
    fn quotes_exe_and_runs_without_window() {
        assert_eq!(
            command(Path::new(r"E:\截图 软件\截语.exe")),
            r#""E:\截图 软件\截语.exe" --background"#
        );
    }
}
