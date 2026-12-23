//! Remember an editor before the overlay takes focus. A dropped or unconfirmed
//! target can never inject keys. Nothing here activates a window or reads text.
mod automation;
mod focus;
mod input;
mod weixin;

use crate::shortcuts::activity;
use automation::{Automation, Lookup};
use focus::Focus;
use std::{
    sync::{
        atomic::{AtomicUsize, Ordering},
        mpsc::{channel, sync_channel, Receiver, Sender, SyncSender},
        OnceLock,
    },
    thread,
    time::{Duration, Instant},
};

static CAPTURE: AtomicUsize = AtomicUsize::new(0);
// Qt may first expose the host, Electron may need an accessibility roundtrip.
// This limit applies only to the part of the probe not overlapped by capture.
const SAMPLE_BUDGET: Duration = Duration::from_millis(65);
const PASTE_DEADLINE: Duration = Duration::from_millis(150);

pub struct Target {
    focus: Focus,
    state: State,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Destination {
    Ordinary,
    Chat,
    Assistant,
}

enum State {
    Probing(Receiver<Discovery>, Sender<Completion>),
    Confirmed(Sender<Completion>, Destination),
    Cancelled,
}

enum Discovery {
    Known(Destination),
    Weixin(Sender<weixin::Composer>),
}

struct Probe {
    capture: usize,
    focus: Focus,
    ready: Sender<Discovery>,
    finish: Receiver<Completion>,
}

struct Completion {
    notes: String,
    files: bool,
    sequence: u32,
    last_input: u32,
    chat_actions: Option<usize>,
    started: Instant,
}

impl Completion {
    fn timely(&self, last_input: Option<u32>) -> bool {
        self.started.elapsed() <= PASTE_DEADLINE
            && last_input.is_some()
            && match self.chat_actions {
                Some(before) => activity::actions() == Some(before),
                None => last_input == Some(self.last_input),
            }
    }

    // Clipboard viewers briefly open a fresh image to read its formats.
    // Wait only within the original deadline, on the probe worker. Never
    // send a chord until the identifier, focus and user input are rechecked.
    fn ready(
        &self,
        active: impl Fn() -> bool,
        same_editor: impl Fn() -> bool,
        mut clipboard: impl FnMut() -> input::Clipboard,
    ) -> bool {
        use input::Clipboard::*;
        while self.started.elapsed() < PASTE_DEADLINE && active() {
            match clipboard() {
                Changed => return false,
                Busy => {}
                Ready => {
                    if !same_editor() || !active() {
                        return false;
                    }
                    match clipboard() {
                        Changed => return false,
                        Ready => return self.started.elapsed() < PASTE_DEADLINE,
                        Busy => {}
                    }
                }
            }
            thread::sleep(Duration::from_millis(5));
        }
        false
    }
}

impl Target {
    /// Called before freezing the desktop. The capture thread never calls UIA.
    pub fn remember() -> Option<Self> {
        let capture = CAPTURE.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
        let focus = Focus::current()?;
        let (ready_tx, ready) = channel();
        let (finish, finish_rx) = channel();
        worker()?
            .try_send(Probe {
                capture,
                focus,
                ready: ready_tx,
                finish: finish_rx,
            })
            .ok()?;
        Some(Self {
            focus,
            state: State::Probing(ready, finish),
        })
    }

    /// Sample only while the previous editor still owns keyboard focus.
    pub fn seal(
        &mut self,
        crop: impl FnOnce(windows_sys::Win32::Foundation::RECT) -> Option<Vec<u32>>,
    ) {
        if let State::Probing(ready, finish) = std::mem::replace(&mut self.state, State::Cancelled)
        {
            let destination = match ready.recv_timeout(SAMPLE_BUDGET) {
                Ok(Discovery::Known(kind)) => kind,
                Ok(Discovery::Weixin(reply)) => {
                    let Some(composer) = weixin::Composer::remember(self.focus, crop) else {
                        return;
                    };
                    if reply.send(composer).is_err() {
                        return;
                    }
                    Destination::Chat
                }
                Err(_) => return,
            };
            if self.focus.is_current(destination) {
                self.state = State::Confirmed(finish, destination);
            }
        }
    }

    pub fn destination(&self) -> Option<Destination> {
        match self.state {
            State::Confirmed(_, dest) => Some(dest),
            _ => None,
        }
    }

    /// Consume the one opportunity after the overlay has relinquished focus.
    pub fn paste_if_unchanged(self, sequence: u32, notes: String, files: bool) {
        let State::Confirmed(finish, destination) = self.state else {
            return;
        };
        if (files && destination != Destination::Assistant)
            || sequence == 0
            || !(self.focus.is_current(destination) || self.focus.awaiting_activation())
        {
            return;
        }
        if let Some(last_input) = input::last_input() {
            let _ = finish.send(Completion {
                files,
                notes: if destination == Destination::Assistant {
                    notes
                } else {
                    String::new()
                },
                sequence,
                last_input,
                chat_actions: if destination == Destination::Chat {
                    activity::actions()
                } else {
                    None
                },
                started: Instant::now(),
            });
        }
    }
}

pub fn warm_up() {
    let _ = worker();
}

// At most one provider call in flight. A hung application cannot accumulate
// worker threads or queue up old paste attempts.
fn worker() -> Option<&'static SyncSender<Probe>> {
    static WORKER: OnceLock<Option<SyncSender<Probe>>> = OnceLock::new();
    WORKER
        .get_or_init(|| {
            let (tx, rx) = sync_channel::<Probe>(1);
            thread::Builder::new()
                .name("paste-focus".into())
                .spawn(move || {
                    let mut automation = Automation::new();
                    for probe in rx {
                        probe.run(&mut automation);
                    }
                })
                .ok()?;
            Some(tx)
        })
        .as_ref()
}

impl Probe {
    fn run(self, automation: &mut Option<Automation>) -> Option<()> {
        let current =
            |kind| self.capture == CAPTURE.load(Ordering::Relaxed) && self.focus.is_current(kind);
        // UIA can create or withdraw a Qt caret during this first query.
        // Require the same window now and check the actual editor policy below.
        current(Destination::Chat).then_some(())?;
        let editor = if self.focus.native {
            self.focus.can_insert().then_some(())?;
            None
        } else {
            if automation.is_none() {
                *automation = Automation::new();
            }
            let client = automation.as_ref()?;
            match client.lookup(self.focus.process)? {
                Lookup::Editor(field) => Some((client, field)),
                Lookup::OpaqueWeixin => None,
                Lookup::ActivatingChat => return None,
            }
        };
        let destination = match &editor {
            None if !self.focus.native => Destination::Chat,
            Some((_, field)) if field.is_chat() => Destination::Chat,
            Some((client, field))
                if client.is_composer(field) && input::agent_process(self.focus.process) =>
            {
                Destination::Assistant
            }
            _ => Destination::Ordinary,
        };
        current(destination).then_some(())?;
        let _watch = if destination == Destination::Chat {
            activity::Watch::start()
        } else {
            None
        };
        // After handing off to seal(), the overlay may own focus immediately.
        // Complete every foreground check and arm the input watch first.
        let painted = if editor.is_none() && !self.focus.native {
            let (reply, receiver) = channel();
            self.ready.send(Discovery::Weixin(reply)).ok()?;
            Some(receiver.recv().ok()?)
        } else {
            self.ready.send(Discovery::Known(destination)).ok()?;
            None
        };
        let done = self.finish.recv().ok()?; // Disconnected on cancellation.
        let active = || {
            self.capture == CAPTURE.load(Ordering::Relaxed)
                && done.timely(input::last_input())
                && input::idle()
        };
        let same_editor = || match &editor {
            Some((client, original)) => {
                // Activation can expose the host or an incomplete accessibility
                // tree for one turn. Wait for the original chat control to be
                // stable, without ever retrying a paste or accepting a new field.
                let mut confirmed = false;
                loop {
                    match client.lookup(self.focus.process) {
                        Some(Lookup::Editor(now)) => {
                            if !client.same(original, &now) {
                                break false;
                            }
                            if !original.is_chat() || confirmed {
                                break true;
                            }
                            confirmed = true;
                        }
                        _ if original.is_chat() && done.chat_actions.is_some() => confirmed = false,
                        _ => break false,
                    }
                    if !active() || !current(destination) {
                        break false;
                    }
                    thread::sleep(Duration::from_millis(5));
                }
            }
            None => match &painted {
                Some(composer) => {
                    // The compositor may still display the previous overlay
                    // for one frame after activation. Only recheck, never re-paste.
                    while active() && current(destination) {
                        unsafe {
                            windows_sys::Win32::Graphics::Dwm::DwmFlush();
                        }
                        if composer.restored(self.focus) {
                            return true;
                        }
                    }
                    false
                }
                None => self.focus.can_insert(),
            },
        };
        let mut restored = false;
        if done.ready(active, same_editor, || {
            let state = input::image_state(done.sequence, done.files);
            if self.focus.is_current(destination) {
                restored = true;
                state
            } else if !restored
                && state != input::Clipboard::Changed
                && self.focus.awaiting_activation()
            {
                input::Clipboard::Busy
            } else {
                input::Clipboard::Changed
            }
        }) {
            input::paste(&done.notes);
        }
        Some(())
    }
}

#[cfg(test)]
mod tests;
