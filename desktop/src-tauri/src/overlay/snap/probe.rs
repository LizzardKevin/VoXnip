//! Only ask the hovered window for control bounds. UI Automation may wait
//! for another process, so none of its COM objects live on the capture thread.
use super::{area, clip, Area, Point, HWND};
use std::{
    sync::mpsc::{sync_channel, Receiver, SyncSender},
    thread,
    time::{Duration, Instant},
};
use windows::Win32::{
    Foundation::HWND as WindowHandle,
    System::Com::{
        CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
        COINIT_MULTITHREADED,
    },
    UI::Accessibility::*,
};

#[derive(Clone, Copy, PartialEq, Eq)]
struct Request {
    hwnd: usize,
    point: Point,
    client: Area,
}

pub(super) struct Probe {
    send: SyncSender<Request>,
    receive: Receiver<(Request, Vec<Area>)>,
    pending: bool,
    deferred: bool,
    last: Option<(Request, Vec<Area>)>,
    sent: Option<Instant>,
}

impl Probe {
    pub(super) fn start() -> Option<Self> {
        let (send, requests) = sync_channel(1);
        let (results, receive) = sync_channel(1);
        thread::Builder::new()
            .name("snap-controls".into())
            .spawn(move || {
                let Some(client) = Client::new() else {
                    return;
                };
                while let Ok(request) = requests.recv() {
                    let hits = client.find(request);
                    if results.send((request, hits)).is_err() {
                        break;
                    }
                }
            })
            .ok()?;
        Some(Self {
            send,
            receive,
            pending: false,
            deferred: false,
            last: None,
            sent: None,
        })
    }

    pub(super) fn refining(&self) -> bool {
        self.pending || self.deferred
    }

    pub(super) fn at(
        &mut self,
        hwnd: HWND,
        point: Point,
        client: Area,
    ) -> impl Iterator<Item = Area> + '_ {
        let request = Request {
            hwnd: hwnd as usize,
            point,
            client,
        };
        if let Ok(result) = self.receive.try_recv() {
            self.last = Some(result);
            self.pending = false;
        }
        // At most one outstanding lookup. During motion skip intermediate
        // coordinates, then refine the final point on the next hover tick.
        self.deferred = !self.pending && self.last.as_ref().is_none_or(|(q, _)| *q != request);
        if self.deferred
            && self
                .sent
                .is_none_or(|t| t.elapsed() >= Duration::from_millis(50))
        {
            self.deferred = false;
            self.pending = self.send.try_send(request).is_ok();
            self.sent = Some(Instant::now());
        }
        self.last
            .iter()
            .filter(move |(q, _)| q.hwnd == request.hwnd)
            .flat_map(|(_, hits)| hits.iter().copied())
            .filter(move |a| a.contains(point))
    }
}

struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

struct Client {
    automation: IUIAutomation2,
    condition: IUIAutomationCondition,
    cache: IUIAutomationCacheRequest,
    _apartment: Apartment,
}

impl Client {
    fn new() -> Option<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            let apartment = Apartment;
            let automation: IUIAutomation2 =
                CoCreateInstance(&CUIAutomation8, None, CLSCTX_INPROC_SERVER).ok()?;
            automation.SetConnectionTimeout(100).ok()?;
            automation.SetTransactionTimeout(100).ok()?;
            let condition = automation.CreateTrueCondition().ok()?;
            let cache = automation.CreateCacheRequest().ok()?;
            cache.AddProperty(UIA_BoundingRectanglePropertyId).ok()?;
            cache.AddProperty(UIA_IsOffscreenPropertyId).ok()?;
            Some(Self {
                automation,
                condition,
                cache,
                _apartment: apartment,
            })
        }
    }

    fn find(&self, request: Request) -> Vec<Area> {
        let mut hits = Vec::new();
        // A global ElementFromPoint would find our overlay. Start below it
        // and only descend the path containing the pointer, one batch per level.
        let hwnd = WindowHandle(request.hwnd as _);
        let Ok(root) = (unsafe { self.automation.ElementFromHandle(hwnd) }) else {
            return hits;
        };
        // WebView2 can expose an empty input surface and the actual document
        // as identical siblings. Explore ties, with a bounded number of calls.
        let mut stack = vec![(root, request.client)];
        for _ in 0..32 {
            let Some((node, parent)) = stack.pop() else {
                break;
            };
            let start = stack.len();
            let mut best = i64::MAX;
            for (child, rect) in self.children(&node) {
                let Some(hit) = clip(rect, parent) else {
                    continue;
                };
                // Siblings in this batch are already measured. Keep them for
                // instant feedback while the pointer moves to a nearby control.
                hits.push(hit);
                if !hit.contains(request.point) {
                    continue;
                }
                let size = i64::from(hit.width) * i64::from(hit.height);
                if size < best {
                    stack.truncate(start);
                    best = size;
                }
                if size == best {
                    stack.push((child, hit));
                }
            }
        }
        hits
    }

    fn children(
        &self,
        node: &IUIAutomationElement,
    ) -> impl Iterator<Item = (IUIAutomationElement, Area)> {
        let children =
            unsafe { node.FindAllBuildCache(TreeScope_Children, &self.condition, &self.cache) }
                .ok();
        let len = children
            .as_ref()
            .and_then(|list| unsafe { list.Length() }.ok())
            .unwrap_or(0);
        (0..len).filter_map(move |i| unsafe {
            let element = children.as_ref()?.GetElement(i).ok()?;
            let r = element.CachedBoundingRectangle().ok()?;
            let hit = area(r.left, r.top, r.right, r.bottom)?;
            (!element.CachedIsOffscreen().ok()?.as_bool()).then_some((element, hit))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn delayed_bounds_cannot_follow_the_pointer_into_a_different_window() {
        let (send, requests) = sync_channel(1);
        let (results, receive) = sync_channel(1);
        let mut probe = Probe {
            send,
            receive,
            pending: false,
            deferred: false,
            last: None,
            sent: None,
        };
        let client = Area::new(10, 20, 100, 100);
        let first = Area::new(20, 30, 20, 20);
        let next = Area::new(50, 30, 20, 20);
        let hwnd = 1 as HWND;
        let other = 2 as HWND;
        assert_eq!(probe.at(hwnd, Point(25, 35), client).count(), 0);
        let initial = requests.try_recv().unwrap();
        assert_eq!(probe.at(hwnd, Point(55, 35), client).count(), 0);
        assert!(requests.try_recv().is_err());
        results.send((initial, vec![first, next])).unwrap();
        assert_eq!(probe.at(other, Point(25, 35), client).count(), 0);
        assert_eq!(
            probe.at(hwnd, Point(55, 35), client).collect::<Vec<_>>(),
            [next]
        );
    }
}
