use crate::shortcuts::PASTE_INPUT_TAG;
use windows::Win32::System::Ole::{
    CF_BITMAP, CF_DIB, CF_DIBV5, CF_OEMTEXT, CF_TEXT, CF_UNICODETEXT, CLIPBOARD_FORMAT,
};
use windows_sys::Win32::{
    System::DataExchange::{
        GetClipboardSequenceNumber, GetOpenClipboardWindow, IsClipboardFormatAvailable,
    },
    UI::Input::KeyboardAndMouse::*,
};

pub(super) fn last_input() -> Option<u32> {
    let mut info = LASTINPUTINFO {
        cbSize: size_of::<LASTINPUTINFO>() as u32,
        dwTime: 0,
    };
    (unsafe { GetLastInputInfo(&mut info) } != 0).then_some(info.dwTime)
}

pub(super) fn idle() -> bool {
    // Async state is required on a thread without the focused input queue.
    (1..=254).all(|key| unsafe { GetAsyncKeyState(key) >= 0 })
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum Clipboard {
    Ready,
    Busy,
    Changed,
}

pub(super) fn image_state(sequence: u32, files: bool) -> Clipboard {
    unsafe {
        let correct = if files {
            IsClipboardFormatAvailable(15) != 0
        } else {
            image_only(|id| IsClipboardFormatAvailable(id.0.into()) != 0)
        };
        if !correct {
            return Clipboard::Changed;
        }
        clipboard_state(
            sequence,
            GetOpenClipboardWindow().is_null(),
            GetClipboardSequenceNumber(),
        )
    }
}

pub(super) fn clipboard_state(expected: u32, free: bool, current: u32) -> Clipboard {
    if expected == 0 || current != expected {
        Clipboard::Changed
    } else if !free {
        Clipboard::Busy
    } else {
        Clipboard::Ready
    }
}

pub(super) fn image_only(available: impl Fn(CLIPBOARD_FORMAT) -> bool) -> bool {
    [CF_DIB, CF_BITMAP, CF_DIBV5].into_iter().any(&available)
        && ![CF_TEXT, CF_OEMTEXT, CF_UNICODETEXT]
            .into_iter()
            .any(available)
}

fn key(code: u16, flags: u32) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT {
                wVk: code,
                dwFlags: flags,
                dwExtraInfo: PASTE_INPUT_TAG,
                ..Default::default()
            },
        },
    }
}

fn assistant_program(path: &str) -> bool {
    let name = path.rsplit(['\\', '/']).next().unwrap_or("");
    [
        "Claude.exe",
        "WorkBuddy.exe",
        "Antigravity.exe",
        "Cursor.exe",
    ]
    .iter()
    .any(|p| name.eq_ignore_ascii_case(p))
}

pub(super) fn agent_process(process: u32) -> bool {
    // A web page with the same editor CSS class is not the Codex app.
    #[cfg(feature = "acceptance")]
    if std::env::var("VOXNIP_TEST_COMPOSER_PID")
        .ok()
        .and_then(|p| p.parse::<u32>().ok())
        == Some(process)
    {
        return true;
    }
    process_matches(process, true, assistant_program)
}

pub(super) fn weixin_process(process: u32) -> bool {
    process_matches(process, false, |path| {
        path.rsplit('\\')
            .next()
            .is_some_and(|name| name.eq_ignore_ascii_case("Weixin.exe"))
    })
}

fn process_matches(process: u32, allow_codex: bool, matches: impl FnOnce(&str) -> bool) -> bool {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Storage::Packaging::Appx::GetPackageFamilyName,
        System::Threading::{
            OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
        },
    };
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, process);
        if handle.is_null() {
            return false;
        }
        let mut name = [0u16; 128];
        let mut n = name.len() as u32;
        let codex = allow_codex
            && GetPackageFamilyName(handle, &mut n, name.as_mut_ptr()) == 0
            && name.get(..n.saturating_sub(1) as usize).is_some_and(|v| {
                v.iter()
                    .copied()
                    .eq("OpenAI.Codex_2p2nqsd0c76g0".encode_utf16())
            });
        let mut path = [0u16; 1024];
        let mut len = path.len() as u32;
        let result = codex
            || (QueryFullProcessImageNameW(handle, 0, path.as_mut_ptr(), &mut len) != 0
                && matches(&String::from_utf16_lossy(&path[..len as usize])));
        CloseHandle(handle);
        result
    }
}

pub(super) fn paste(notes: &str) {
    dispatch(notes, |events| unsafe {
        SendInput(
            events.len() as u32,
            events.as_ptr(),
            size_of::<INPUT>() as i32,
        )
    })
}

pub(super) fn dispatch(notes: &str, mut send: impl FnMut(&[INPUT]) -> u32) {
    let mut chord = vec![
        key(VK_CONTROL, 0),
        key(VK_V, 0),
        key(VK_V, KEYEVENTF_KEYUP),
        key(VK_CONTROL, KEYEVENTF_KEYUP),
    ];
    // Paste a single image and insert the editable notes in the same input
    // batch. No clipboard swaps, Return, Tab, or delayed follow-up keystrokes.
    for unit in notes.encode_utf16() {
        let unit = match unit {
            10 => 0x2028,
            9 => 32,
            0..=31 | 127..=159 => continue,
            _ => unit,
        };
        for flags in [KEYEVENTF_UNICODE, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP] {
            let mut packet = key(0, flags);
            packet.Anonymous.ki.wScan = unit;
            chord.push(packet);
        }
    }
    // Never retry a key-down, even on a short write.
    match send(&chord) {
        1 | 3 => {
            send(&chord[3..4]);
        }
        2 => {
            send(&chord[2..4]);
        }
        _ => {}
    }
}

#[cfg(test)]
#[test]
fn desktop_agent_names_must_be_exact() {
    assert!(assistant_program(r"C:\Apps\Claude.exe"));
    assert!(assistant_program("WORKBUDDY.EXE"));
    for name in [
        "NotClaude.exe",
        "ChatGPT.exe",
        "chrome.exe",
        "Cursor.exe.bak",
    ] {
        assert!(!assistant_program(name));
    }
}
