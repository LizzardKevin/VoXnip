//! The optional process owns the controls. Only the pin thread changes
//! window styles, so losing the process can never strand a click-through pin.
use super::*;
use crate::plugins::{self, Kind};
use std::process::Child;

pub(super) const CHANGE: u32 = WM_APP + 2;
pub(super) const WATCH: usize = 2;

pub(super) struct Session {
    hwnd: HWND,
    child: Child,
    original: u8,
}

unsafe fn apply(hwnd: HWND, alpha: u8, through: bool) -> bool {
    let style = GetWindowLongW(hwnd, GWL_EXSTYLE) as u32;
    let next = if through {
        style | WS_EX_TRANSPARENT
    } else {
        style & !WS_EX_TRANSPARENT
    };
    if next != style && SetWindowLongW(hwnd, GWL_EXSTYLE, next as i32) == 0 {
        return false;
    }
    view::set_opacity(hwnd, alpha)
}

impl Session {
    pub(super) unsafe fn start(hwnd: HWND, options: &Options) -> Result<Self, String> {
        let original = options.editor.pin_alpha;
        let args = [
            (hwnd as usize).to_string(),
            std::process::id().to_string(),
            original.to_string(),
            options.lang.clone(),
        ];
        let child = if plugins::available(Kind::PinPlus) {
            let mut command = plugins::launch(Kind::PinPlus)?;
            command.args(args);
            command.start()
        } else {
            std::env::current_exe().and_then(|exe| {
                std::process::Command::new(exe)
                    .arg("--pin-options")
                    .args(args)
                    .spawn()
            })
        }
        .map_err(|_| menu::failure(&options.lang))?;
        let session = Self {
            hwnd,
            child,
            original,
        };
        if SetTimer(hwnd, WATCH, 100, None) == 0 {
            return Err(menu::failure(&options.lang).into());
        }
        Ok(session)
    }

    pub(super) fn running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }

    pub(super) unsafe fn update(&self, pid: usize, value: isize) -> bool {
        let alpha = value.unsigned_abs();
        if pid != self.child.id() as usize || !(30..=100).contains(&alpha) {
            return true;
        }
        // A negative percentage enables click-through.
        apply(self.hwnd, alpha as u8, value < 0)
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        unsafe {
            KillTimer(self.hwnd, WATCH);
            apply(self.hwnd, self.original, false);
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn temporary_effects_do_not_change_placement_or_other_pins() {
        let options = crate::config::Config::default().options();
        let image = Image {
            width: 20,
            height: 20,
            pixels: vec![0; 400],
        };
        unsafe {
            let pin = Window::new(&image, &options, 0, 0).unwrap();
            let other = Window::new(&image, &options, 0, 0).unwrap();
            let style = |h| GetWindowLongW(h, GWL_EXSTYLE) as u32;
            let alpha = |h| {
                let mut a = 0;
                assert_ne!(
                    GetLayeredWindowAttributes(h, null_mut(), &mut a, null_mut()),
                    0
                );
                a
            };
            let initial = (style(pin.0), alpha(pin.0));
            let child = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", "no-test-selected"])
                .stdout(std::process::Stdio::null())
                .spawn()
                .unwrap();
            let pid = child.id() as usize;
            let mut session = Session {
                hwnd: pin.0,
                child,
                original: options.editor.pin_alpha,
            };
            for (sender, value) in [(pid + 1, -30), (pid, -29), (pid, isize::MIN), (pid, 101)] {
                assert!(session.update(sender, value));
                assert_eq!((style(pin.0), alpha(pin.0)), initial);
            }
            assert!(session.update(pid, -30));
            assert_eq!(style(pin.0), initial.0 | WS_EX_TRANSPARENT);
            assert_eq!(alpha(pin.0), 77);
            assert_eq!((style(other.0), alpha(other.0)), initial);
            session.child.wait().unwrap();
            assert!(!session.running());
            drop(session);
            assert_eq!((style(pin.0), alpha(pin.0)), initial);
        }
    }
}
