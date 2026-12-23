//! The hook thread owns a hidden top-level window. A message-only window
//! would miss Windows' power broadcasts when Settings is closed.
use super::*;
use windows_sys::{
    core::w,
    Win32::{
        Foundation::{GetLastError, ERROR_CLASS_ALREADY_EXISTS, HWND},
        System::RemoteDesktop::{
            WTSRegisterSessionNotification, WTSUnRegisterSessionNotification,
            NOTIFY_FOR_THIS_SESSION,
        },
    },
};

pub(super) struct Window(HWND);

impl Window {
    pub(super) fn new() -> Result<Self, String> {
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(events),
                hInstance: GetModuleHandleW(null_mut()),
                lpszClassName: w!("VoXnip.Shortcuts"),
                ..Default::default()
            };
            if RegisterClassW(&class) == 0 && GetLastError() != ERROR_CLASS_ALREADY_EXISTS {
                return Err(std::io::Error::last_os_error().to_string());
            }
            let window = CreateWindowExW(
                WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
                class.lpszClassName,
                null_mut(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                class.hInstance,
                null_mut(),
            );
            if window.is_null() {
                return Err(std::io::Error::last_os_error().to_string());
            }
            // Terminal Services may not be ready yet at sign-in. Power
            // broadcasts and the keyboard must still work in that case.
            WTSRegisterSessionNotification(window, NOTIFY_FOR_THIS_SESSION);
            Ok(Self(window))
        }
    }
}

impl Drop for Window {
    fn drop(&mut self) {
        unsafe {
            WTSUnRegisterSessionNotification(self.0);
            DestroyWindow(self.0);
        }
    }
}

unsafe extern "system" fn events(hwnd: HWND, message: u32, value: usize, data: isize) -> isize {
    match (message, value as u32) {
        (WM_POWERBROADCAST, PBT_APMSUSPEND)
        | (
            WM_WTSSESSION_CHANGE,
            WTS_SESSION_LOCK | WTS_SESSION_LOGOFF | WTS_CONSOLE_DISCONNECT | WTS_REMOTE_DISCONNECT,
        ) => {
            EDITOR.store(0, Ordering::Release);
            crate::overlay::cancel();
        }
        (WM_POWERBROADCAST, PBT_APMRESUMEAUTOMATIC)
        | (WM_WTSSESSION_CHANGE, WTS_SESSION_UNLOCK | WTS_CONSOLE_CONNECT | WTS_REMOTE_CONNECT) => {
            // Finish any in-flight callback before replacing its hook.
            PostThreadMessageW(GetCurrentThreadId(), RESUME, 0, 0);
        }
        (WM_CLOSE, _) => return 0,
        _ => return DefWindowProcW(hwnd, message, value, data),
    }
    1
}
