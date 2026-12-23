//! Bind only screenshot commands to an active capture before its first click.
use super::*;

static CAPTURE: AtomicIsize = AtomicIsize::new(0);
static ORIGIN: AtomicIsize = AtomicIsize::new(0);
pub fn capture_active(hwnd: isize, previous: isize) {
    ORIGIN.store(previous, Ordering::Release);
    CAPTURE.store(hwnd, Ordering::Release);
}

fn preselect_chord(key: u16, mask: u8) -> bool {
    matches!(
        (key, mask),
        (
            VK_C | VK_ESCAPE | VK_RETURN | VK_LEFT | VK_RIGHT | VK_UP | VK_DOWN,
            0
        ) | (VK_A | VK_Z | VK_Y | VK_C | VK_S, CTRL)
    ) || (key == VK_Z && mask == CTRL | SHIFT)
}

fn local_edit_key(key: u16, mask: u8) -> bool {
    mask == CTRL && matches!(key, VK_A | VK_C | VK_S | VK_V | VK_X | VK_Y | VK_Z | VK_0)
}

pub(super) fn press(key: u16) -> Option<bool> {
    let capture = CAPTURE.load(Ordering::Acquire);
    if !matches!(
        key,
        VK_Z | VK_C
            | VK_ESCAPE
            | VK_RETURN
            | VK_A
            | VK_LEFT
            | VK_RIGHT
            | VK_DOWN
            | VK_UP
            | VK_Y
            | VK_S
            | VK_V
            | VK_X
            | VK_0
    ) {
        return None;
    }
    let mask = modifiers();
    if capture == 0 && !(local_edit_key(key, mask) || key == VK_Z && mask == CTRL | SHIFT) {
        return None;
    }
    let foreground = unsafe { GetForegroundWindow() };
    // Even when a custom capture shortcut equals Ctrl+Z, normal editing
    // shortcuts belong to this foreground document or native EDIT child.
    if local_edit_key(key, mask)
        && !foreground.is_null()
        && (foreground as isize == capture || crate::pin::owns(foreground))
    {
        return Some(FILTER.with(|f| f.borrow().held.contains(&key)));
    }
    let (target, message, param) = if key == VK_Z
        && mask == CTRL | SHIFT
        && !foreground.is_null()
        && (capture == foreground as isize || crate::pin::owns(foreground))
    {
        // Some IMEs register this chord system-wide. Route only when the editor
        // or a pin belonging to this process is in the foreground.
        (foreground, EDIT_REDO, 0)
    } else if capture != 0
        && foreground as isize != capture
        && !foreground.is_null()
        && foreground as isize == ORIGIN.load(Ordering::Acquire)
        && preselect_chord(key, mask)
    {
        let mapped = if key == VK_Z && mask == CTRL | SHIFT {
            VK_Y
        } else {
            key
        };
        (capture as _, PRESELECT, mapped as usize)
    } else {
        return None;
    };
    Some(FILTER.with(|f| {
        let mut filter = f.borrow_mut();
        if filter.held.contains(&key) {
            return true;
        }
        if unsafe { PostMessageW(target, message, param, (mask & CTRL != 0) as isize) } == 0 {
            return false;
        }
        if message == PRESELECT && matches!(key, VK_RETURN | VK_C | VK_S) {
            filter.release = Some((key, capture));
        }
        filter.held.push(key);
        true
    }))
}

pub(super) fn release(filter: &mut Filter, key: u16) {
    if filter.release.is_some_and(|(down, _)| down == key) {
        if let Some((_, target)) = filter.release.take() {
            let fg = unsafe { GetForegroundWindow() } as isize;
            if target == CAPTURE.load(Ordering::Acquire)
                && fg != 0
                && (fg == target || fg == ORIGIN.load(Ordering::Acquire))
            {
                unsafe {
                    PostMessageW(target as _, PRESELECT_UP, key as usize, 0);
                }
            }
        }
    }
}

#[test]
fn preselection_forwarding_is_limited_to_capture_commands() {
    assert!(preselect_chord(VK_C, 0));
    assert!(!preselect_chord(VK_M, SHIFT));
    assert!(preselect_chord(VK_A, CTRL));
    for key in [VK_Z, VK_Y, VK_C, VK_S] {
        assert!(preselect_chord(key, CTRL));
    }
    assert!(preselect_chord(VK_Z, CTRL | SHIFT));
    assert!(preselect_chord(VK_RETURN, 0));
    for (key, mask) in [
        (VK_C, ALT),
        (VK_M, 0),
        (VK_A, ALT),
        (VK_S, WIN | SHIFT),
        (VK_T, 0),
        (VK_V, CTRL),
    ] {
        assert!(!preselect_chord(key, mask));
    }
}
