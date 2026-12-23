//! No test calls SendInput or opens the system clipboard.
use super::*;
use crate::shortcuts::PASTE_INPUT_TAG;
use windows::Win32::System::Ole::{
    CF_BITMAP, CF_DIB, CF_DIBV5, CF_OEMTEXT, CF_TEXT, CF_UNICODETEXT,
};
use windows_sys::Win32::UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*};

#[test]
fn recognizes_supported_native_classes_without_treating_web_hosts_as_editors() {
    for class in [
        "edit",
        "richedit20w",
        "richedit50w",
        "windowsforms10.richedit20w.app.0.123",
    ] {
        assert!(focus::native_edit(class));
    }
    for class in ["button", "richeditor", "chrome_renderwidgethosthwnd", ""] {
        assert!(!focus::native_edit(class));
    }
}

#[test]
fn rejects_protected_or_unknown_native_styles() {
    let edit = WS_CHILD as i32;
    assert!(focus::writable_style(edit));
    for style in [
        0,
        edit | ES_READONLY,
        edit | ES_PASSWORD,
        edit | ES_PASSWORD | ES_MULTILINE,
    ] {
        assert!(!focus::writable_style(style));
    }
}

#[test]
fn rejects_console_and_terminal_helper_controls() {
    for class in [
        "consolewindowclass",
        "termcontrol",
        "terminalcontrol",
        "xterm-helper-textarea",
    ] {
        assert!(focus::terminal(class));
    }
    assert!(!focus::terminal("prosemirror"));
}

#[test]
fn requires_a_bitmap_without_plain_text() {
    for image in [CF_DIB, CF_DIBV5, CF_BITMAP] {
        assert!(input::image_only(|id| id == image));
        for text in [CF_OEMTEXT, CF_TEXT, CF_UNICODETEXT] {
            assert!(!input::image_only(|id| id == text || id == image));
        }
    }
    assert!(!input::image_only(|_| false));
}

#[test]
fn never_uses_a_newer_or_busy_clipboard() {
    use input::Clipboard::*;
    assert_eq!(input::clipboard_state(17, true, 17), Ready);
    assert_eq!(input::clipboard_state(17, true, 18), Changed);
    assert_eq!(input::clipboard_state(17, false, 17), Busy);
    assert_eq!(input::clipboard_state(17, false, 18), Changed);
    assert_eq!(input::clipboard_state(0, true, 0), Changed);
}

#[test]
fn short_reader_delays_paste_but_never_defeats_focus_input_or_sequence_checks() {
    use input::Clipboard::*;
    use std::cell::Cell;
    let done = || Completion {
        notes: String::new(),
        files: false,
        sequence: 7,
        last_input: 1,
        chat_actions: None,
        started: Instant::now(),
    };
    let checks = Cell::new(0);
    let mut state = [Busy, Ready, Busy, Ready, Ready].into_iter();
    assert!(done().ready(
        || true,
        || {
            checks.set(checks.get() + 1);
            true
        },
        || state.next().unwrap()
    ));
    assert_eq!(checks.get(), 2);
    let mut state = [Busy, Changed].into_iter();
    assert!(!done().ready(|| true, || true, || state.next().unwrap()));
    assert!(!done().ready(|| true, || false, || Ready));
    let foreground = Cell::new(true);
    assert!(!done().ready(
        || foreground.get(),
        || true,
        || {
            foreground.set(false);
            Busy
        }
    ));
    let mut expired = done();
    expired.started -= PASTE_DEADLINE;
    assert!(!expired.ready(|| true, || true, || Ready));
}

#[test]
fn user_activity_and_slow_providers_cancel_a_pending_paste() {
    let mut done = Completion {
        notes: String::new(),
        files: false,
        sequence: 9,
        last_input: 42,
        chat_actions: None,
        started: Instant::now(),
    };
    assert!(done.timely(Some(42)));
    assert!(!done.timely(None));
    assert!(!done.timely(Some(43)));
    done.started -= PASTE_DEADLINE + Duration::from_secs(1);
    assert!(!done.timely(Some(42)));
}

#[test]
fn one_tagged_paste_and_never_an_enter_even_after_a_partial_write() {
    let up = KEYEVENTF_KEYUP;
    let expected = [(VK_CONTROL, 0), (VK_V, 0), (VK_V, up), (VK_CONTROL, up)];
    for inserted in 0..=4 {
        let mut calls = Vec::new();
        input::dispatch("", |events| {
            calls.push(
                events
                    .iter()
                    .map(|event| {
                        assert_eq!(event.r#type, INPUT_KEYBOARD);
                        let key = unsafe { event.Anonymous.ki };
                        assert_eq!(key.dwExtraInfo, PASTE_INPUT_TAG);
                        (key.wVk, key.dwFlags)
                    })
                    .collect::<Vec<_>>(),
            );
            inserted
        });
        assert_eq!(calls[0], expected);
        match inserted {
            0 | 4 => assert_eq!(calls.len(), 1),
            1 | 3 => assert_eq!(calls[1..], [expected[3..].to_vec()]),
            2 => assert_eq!(calls[1..], [expected[2..].to_vec()]),
            _ => unreachable!(),
        }
    }
}

#[test]
fn draft_is_one_ordered_transaction_without_submit_or_clipboard_changes() {
    for cut in [0, 1, 2, 3, 4, 5, 23, 42] {
        let mut chunks = vec![];
        input::dispatch("① 标题\r\n② SaveButton\t🚀\u{1b}", |events| {
            chunks.push(
                events
                    .iter()
                    .map(|e| {
                        let k = unsafe { e.Anonymous.ki };
                        assert_eq!(k.dwExtraInfo, PASTE_INPUT_TAG);
                        assert_ne!(k.wVk, VK_RETURN);
                        (k.wVk, k.wScan, k.dwFlags)
                    })
                    .collect::<Vec<_>>(),
            );
            cut
        });
        let draft = &chunks[0][4..];
        let mut units = vec![];
        for [down, up] in draft.as_chunks::<2>().0 {
            assert_eq!(*down, (0, down.1, KEYEVENTF_UNICODE));
            assert_eq!(*up, (0, down.1, KEYEVENTF_UNICODE | KEYEVENTF_KEYUP));
            units.push(down.1);
        }
        assert_eq!(
            String::from_utf16(&units).unwrap(),
            "① 标题\u{2028}② SaveButton 🚀"
        );
        assert!(chunks
            .iter()
            .skip(1)
            .flatten()
            .all(|i| i.2 == KEYEVENTF_KEYUP));
    }
}
