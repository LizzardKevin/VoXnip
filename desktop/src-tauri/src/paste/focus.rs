use super::Destination;
use windows_sys::Win32::{
    Foundation::HWND,
    System::Threading::GetCurrentProcessId,
    UI::{
        Controls::{EM_GETPASSWORDCHAR, EM_GETSEL},
        Input::KeyboardAndMouse::IsWindowEnabled,
        WindowsAndMessaging::*,
    },
};

// Numeric identities only. No window is owned by the capture thread.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Focus {
    top: usize,
    thread: u32,
    pub process: u32,
    child: usize,
    child_thread: u32,
    pub native: bool,
    caret: Option<(i32, i32)>,
}

impl Focus {
    pub(super) fn unobstructed_host(self) -> Option<usize> {
        // Weixin's search field publishes a native caret; the painted
        // composer does not. Never downgrade a child or changed focus.
        (self.child == self.top && self.caret.is_none() && Self::current()? == self)
            .then_some(self.top)
    }

    pub fn current() -> Option<Self> {
        let focus = Self::inspect(unsafe { GetForegroundWindow() })?;
        (focus.process != unsafe { GetCurrentProcessId() }).then_some(focus)
    }

    fn inspect(top: HWND) -> Option<Self> {
        unsafe {
            let mut process = 0;
            let thread = GetWindowThreadProcessId(top, &mut process);
            if top.is_null()
                || thread == 0
                || process == 0
                || IsIconic(top) != 0
                || IsWindowVisible(top) == 0
                || IsWindowEnabled(top) == 0
            {
                return None;
            }
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            if GetGUIThreadInfo(thread, &mut info) == 0
                || info.hwndActive != top
                || info.hwndFocus.is_null()
                || !info.hwndCapture.is_null()
                || info.flags
                    & (GUI_INMOVESIZE | GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE)
                    != 0
            {
                return None;
            }
            let child = info.hwndFocus;
            let mut child_process = 0;
            let child_thread = GetWindowThreadProcessId(child, &mut child_process);
            if child_thread == 0
                || child_process != process
                || GetAncestor(child, GA_ROOT) != top
                || IsWindowEnabled(child) == 0
                || IsWindowVisible(child) == 0
            {
                return None;
            }
            let mut class = [0; 256];
            let len = RealGetWindowClassW(child, class.as_mut_ptr(), class.len() as u32) as usize;
            if len == 0 || len >= class.len() - 1 {
                return None;
            }
            let class = String::from_utf16(&class[..len]).ok()?.to_ascii_lowercase();
            if terminal(&class) {
                return None;
            }
            let native = native_edit(&class);
            let caret = (info.hwndCaret == child && info.rcCaret.bottom > info.rcCaret.top)
                .then_some((info.rcCaret.left, info.rcCaret.top));
            if native && (caret.is_none() || !writable_style(GetWindowLongW(child, GWL_STYLE))) {
                return None;
            }
            Some(Self {
                top: top as usize,
                thread,
                process,
                child: child as usize,
                child_thread,
                native,
                caret,
            })
        }
    }

    // A Qt chat input may publish a Win32 caret only during UIA queries.
    // Its own collapsed range is checked by Automation::same before pasting.
    fn matches(self, actual: Self, kind: Destination) -> bool {
        if kind == Destination::Chat
            && !self.native
            && (self.caret.is_none() || actual.caret.is_none())
        {
            Self {
                caret: None,
                ..self
            } == Self {
                caret: None,
                ..actual
            }
        } else {
            self == actual
        }
    }
    pub fn is_current(self, kind: Destination) -> bool {
        Self::current().is_some_and(|actual| self.matches(actual, kind))
    }

    // A window processing WM_CLIPBOARDUPDATE may not have received its
    // activation message yet. A different window/control is never pending.
    pub fn awaiting_activation(self) -> bool {
        unsafe {
            let top = self.top as HWND;
            let foreground = GetForegroundWindow();
            let mut pid = 0;
            let mut info = GUITHREADINFO {
                cbSize: size_of::<GUITHREADINFO>() as u32,
                ..Default::default()
            };
            (foreground.is_null() || foreground == top)
                && GetWindowThreadProcessId(top, &mut pid) == self.thread
                && pid == self.process
                && IsWindowVisible(top) != 0
                && IsIconic(top) == 0
                && GetGUIThreadInfo(self.thread, &mut info) != 0
                && (info.hwndActive.is_null() || info.hwndActive == top)
                && info.hwndFocus.is_null()
                && info.hwndCapture.is_null()
                && info.flags
                    & (GUI_INMOVESIZE | GUI_INMENUMODE | GUI_POPUPMENUMODE | GUI_SYSTEMMENUMODE)
                    == 0
        }
    }

    // Query only metadata. Never replace a selection, or paste into an edit
    // that turned on masking with EM_SETPASSWORDCHAR after creation.
    pub fn can_insert(self) -> bool {
        self.query(EM_GETPASSWORDCHAR) == Some(0)
            && self.query(EM_GETSEL).is_some_and(|selection| {
                let range = selection as u32;
                range != u32::MAX && range as u16 == (range >> 16) as u16
            })
    }

    fn query(self, message: u32) -> Option<usize> {
        let mut result = 0;
        let ok = unsafe {
            SendMessageTimeoutW(
                self.child as HWND,
                message,
                0,
                0,
                SMTO_ABORTIFHUNG | SMTO_BLOCK | SMTO_ERRORONEXIT,
                30,
                &mut result,
            )
        };
        (ok != 0).then_some(result)
    }
}

pub(super) fn writable_style(style: i32) -> bool {
    style != 0 && style & (ES_READONLY | ES_PASSWORD) == 0
}

pub(super) fn native_edit(class: &str) -> bool {
    let control = class
        .strip_prefix("windowsforms10.")
        .and_then(|tail| tail.split('.').next())
        .unwrap_or(class);
    matches!(
        control,
        "edit"
            | "richedit"
            | "richedit20a"
            | "richedit20w"
            | "richedit50w"
            | "richedit60w"
            | "richeditd2d"
            | "richeditd2dpt"
    )
}

// Some terminal emulators expose a helper textbox to accessibility clients.
pub(super) fn terminal(class: &str) -> bool {
    ["terminal", "consolewindow", "termcontrol", "xterm"]
        .iter()
        .any(|word| class.contains(word))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paste::{State, Target};
    use std::{
        ptr::{null, null_mut},
        sync::mpsc::channel,
    };
    use windows_sys::{core::w, Win32::UI::Controls::EM_SETPASSWORDCHAR};

    const FIELD: Focus = Focus {
        top: 10,
        thread: 20,
        process: 30,
        child: 40,
        child_thread: 20,
        native: true,
        caret: Some((0, 1)),
    };

    #[test]
    fn another_control_or_reused_handle_is_not_the_original_target() {
        for changed in [
            Focus { top: 11, ..FIELD },
            Focus {
                process: 31,
                ..FIELD
            },
            Focus {
                thread: 21,
                ..FIELD
            },
            Focus { child: 41, ..FIELD },
            Focus {
                child_thread: 21,
                ..FIELD
            },
            Focus {
                caret: None,
                ..FIELD
            },
            Focus {
                caret: Some((8, 1)),
                ..FIELD
            },
        ] {
            assert_ne!(FIELD, changed);
        }
    }

    #[test]
    fn transient_caret_only_allowed_with_a_qt_chat_range() {
        let field = Focus {
            native: false,
            ..FIELD
        };
        let pending = Focus {
            caret: None,
            ..field
        };
        assert!(field.matches(pending, Destination::Chat));
        assert!(pending.matches(field, Destination::Chat));
        assert!(!field.matches(pending, Destination::Ordinary));
        assert!(!field.matches(pending, Destination::Assistant));
        assert!(!field.matches(
            Focus {
                caret: Some((7, 8)),
                ..field
            },
            Destination::Chat
        ));
        assert!(!field.matches(
            Focus {
                child: 41,
                ..pending
            },
            Destination::Chat
        ));
        assert!(!FIELD.matches(
            Focus {
                caret: None,
                ..FIELD
            },
            Destination::Chat
        ));
    }

    #[test]
    fn a_late_probe_cannot_arm_the_overlay_or_write_to_the_next_capture() {
        let (probe, ready) = channel();
        let (finish, commands) = channel();
        let mut target = Target {
            focus: FIELD,
            state: State::Probing(ready, finish),
        };
        target.seal(|_| panic!("expired probe must not inspect pixels"));
        assert!(probe
            .send(super::super::Discovery::Known(Destination::Assistant))
            .is_err());
        target.paste_if_unchanged(123, String::new(), false);
        assert!(commands.recv().is_err());
    }

    #[test]
    fn message_only_edit_detects_a_dynamically_set_password_mask() {
        unsafe {
            let edit = CreateWindowExW(
                WS_EX_NOACTIVATE,
                w!("EDIT"),
                w!("abcdef"),
                WS_CHILD,
                0,
                0,
                80,
                25,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                null(),
            );
            assert!(!edit.is_null());
            let field = Focus {
                child: edit as usize,
                ..FIELD
            };
            let plain = field.can_insert();
            SendMessageW(edit, windows_sys::Win32::UI::Controls::EM_SETSEL, 1, 4);
            let selected = field.can_insert();
            SendMessageW(edit, windows_sys::Win32::UI::Controls::EM_SETSEL, 4, 4);
            let collapsed = field.can_insert();
            SendMessageW(edit, EM_SETPASSWORDCHAR, b'*' as usize, 0);
            let protected = field.can_insert();
            DestroyWindow(edit);
            assert!(plain);
            assert!(!selected);
            assert!(collapsed);
            assert!(!protected);
        }
    }
}
