//! A compositor-owned view of the windows behind Settings. No screen copies.
use std::cell::RefCell;
use windows::{
    core::{Interface, Result},
    System::{DispatcherQueue, DispatcherQueueController},
    Win32::{
        Foundation::HWND,
        Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH},
        System::WinRT::{
            Composition::ICompositorDesktopInterop, CreateDispatcherQueueController,
            DispatcherQueueOptions, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
        },
    },
    UI::Composition::{
        CompositionRoundedRectangleGeometry, Compositor, Desktop::DesktopWindowTarget, SpriteVisual,
    },
};
use windows_numerics::Vector2;

thread_local! {
    static QUEUE: RefCell<Option<DispatcherQueueController>> = const {RefCell::new(None)};
    static LAYER: RefCell<Option<Layer>> = const {RefCell::new(None)};
}

struct Layer {
    target: DesktopWindowTarget,
    sprite: SpriteVisual,
    mask: CompositionRoundedRectangleGeometry,
}

impl Drop for Layer {
    fn drop(&mut self) {
        let _ = self.target.Close();
    }
}

impl Layer {
    fn new(hwnd: HWND) -> Result<Self> {
        if DispatcherQueue::GetForCurrentThread().is_err() {
            let queue = unsafe {
                CreateDispatcherQueueController(DispatcherQueueOptions {
                    dwSize: size_of::<DispatcherQueueOptions>() as _,
                    threadType: DQTYPE_THREAD_CURRENT,
                    apartmentType: DQTAT_COM_STA,
                })?
            };
            QUEUE.with(|q| q.replace(Some(queue)));
        }
        unsafe {
            DwmSetWindowAttribute(
                hwnd,
                DWMWA_USE_HOSTBACKDROPBRUSH,
                (&1i32 as *const i32).cast(),
                4,
            )?;
        }
        let compositor = Compositor::new()?;
        let interop: ICompositorDesktopInterop = compositor.cast()?;
        let target = unsafe { interop.CreateDesktopWindowTarget(hwnd, false)? };
        let sprite = compositor.CreateSpriteVisual()?;
        let mask = compositor.CreateRoundedRectangleGeometry()?;
        sprite.SetClip(&compositor.CreateGeometricClipWithGeometry(&mask)?)?;
        sprite.SetBrush(&compositor.CreateHostBackdropBrush()?)?;
        target.SetRoot(&sprite)?;
        Ok(Self {
            target,
            sprite,
            mask,
        })
    }

    fn size(&self, window: &tauri::WebviewWindow) -> tauri::Result<()> {
        let s = window.inner_size()?;
        let radius =
            env!("SETTINGS_RADIUS").parse::<f32>().unwrap() * window.scale_factor()? as f32;
        let size = Vector2 {
            X: s.width as f32,
            Y: s.height as f32,
        };
        let _ = self.mask.SetCornerRadius(Vector2 {
            X: radius,
            Y: radius,
        });
        let _ = self.mask.SetSize(size);
        let _ = self.sprite.SetSize(size);
        Ok(())
    }
}

pub fn close() {
    LAYER.with(|layer| layer.take());
}

pub fn resize(window: &tauri::WebviewWindow) {
    LAYER.with(|layer| {
        if let Some(view) = layer.borrow().as_ref() {
            let _ = view.size(window);
        }
    });
}

#[tauri::command]
pub fn set_glass(window: tauri::WebviewWindow, enabled: bool) -> bool {
    LAYER.with(|layer| {
        let mut current = layer.borrow_mut();
        if enabled && current.is_none() {
            let Ok(hwnd) = window.hwnd() else {
                return false;
            };
            match Layer::new(HWND(hwnd.0)) {
                Ok(result) => *current = Some(result),
                Err(e) => {
                    eprintln!("无法显示玻璃背景 {e}");
                    return false;
                }
            }
        }
        let Some(view) = current.as_ref() else {
            return false;
        };
        view.size(&window).is_ok() && view.sprite.SetIsVisible(enabled).is_ok() && enabled
    })
}
