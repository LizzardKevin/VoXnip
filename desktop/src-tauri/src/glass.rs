//! A compositor-owned view of the windows behind Settings. No screen copies.
mod lens;
use std::{
    cell::RefCell,
    sync::atomic::{AtomicBool, Ordering},
};
use windows::{
    core::{Interface, Result},
    System::{DispatcherQueue, DispatcherQueueController},
    Win32::{
        Foundation::{E_FAIL, HWND},
        Graphics::Dwm::{DwmSetWindowAttribute, DWMWA_USE_HOSTBACKDROPBRUSH},
        System::WinRT::{
            Composition::ICompositorDesktopInterop, CreateDispatcherQueueController,
            DispatcherQueueOptions, DQTAT_COM_STA, DQTYPE_THREAD_CURRENT,
        },
    },
    UI::Composition::{
        CompositionRoundedRectangleGeometry, CompositionVisualSurface, Compositor,
        Desktop::DesktopWindowTarget, SpriteVisual,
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
    last: Option<(u32, u32, f32)>,
    stencil: SpriteVisual,
    aperture: CompositionRoundedRectangleGeometry,
    surface: CompositionVisualSurface,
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
        // This offscreen visual contains only the shape of the lens. The
        // desktop itself stays in the compositor at all times.
        let stencil = compositor.CreateSpriteVisual()?;
        let aperture = compositor.CreateRoundedRectangleGeometry()?;
        stencil.SetClip(&compositor.CreateGeometricClipWithGeometry(&aperture)?)?;
        stencil.SetBrush(&compositor.CreateColorBrushWithColor(windows::UI::Color {
            A: 255,
            R: 255,
            G: 255,
            B: 255,
        })?)?;
        let surface = compositor.CreateVisualSurface()?;
        surface.SetSourceVisual(&stencil)?;

        target.SetRoot(&sprite)?;
        Ok(Self {
            target,
            sprite,
            last: None,
            stencil,
            aperture,
            surface,
            mask,
        })
    }

    fn size(&mut self, window: &tauri::WebviewWindow) -> Result<()> {
        let s = window.inner_size().map_err(|_| E_FAIL)?;
        if s.width == 0 || s.height == 0 {
            return Ok(());
        }
        let radius = env!("SETTINGS_RADIUS").parse::<f32>().unwrap()
            * window.scale_factor().map_err(|_| E_FAIL)? as f32;
        let next = (s.width, s.height, radius);
        if self.last == Some(next) {
            return Ok(());
        }
        let size = Vector2 {
            X: s.width as f32,
            Y: s.height as f32,
        };
        let inset = radius * lens::APERTURE_INSET;
        // Rebuild the effect only when crossing to a different scale factor.
        if self.last.is_none_or(|(_, _, old)| old != radius) {
            let brush = lens::brush(&self.sprite.Compositor()?, &self.surface, radius)?;
            self.sprite.SetBrush(&brush)?;
            self.aperture.SetOffset(Vector2 { X: inset, Y: inset })?;
            self.aperture.SetCornerRadius(Vector2 {
                X: radius - inset,
                Y: radius - inset,
            })?;
            self.mask.SetCornerRadius(Vector2 {
                X: radius,
                Y: radius,
            })?;
        }
        self.aperture.SetSize(Vector2 {
            X: size.X - 2. * inset,
            Y: size.Y - 2. * inset,
        })?;
        self.stencil.SetSize(size)?;
        self.surface.SetSourceSize(size)?;
        self.mask.SetSize(size)?;
        self.sprite.SetSize(size)?;
        self.last = Some(next);
        Ok(())
    }
}

pub fn close() {
    LAYER.with(|layer| layer.take());
}

pub fn resize(window: &tauri::WebviewWindow) {
    LAYER.with(|layer| {
        if let Some(view) = layer.borrow_mut().as_mut() {
            let _ = view.size(window);
        }
    });
}

// Settings can detect a slow compositor before the next capture. Its
// decision outlives the WebView, but never changes the saved preference.
#[derive(Default)]
pub struct Material {
    fallback: AtomicBool,
}
impl Material {
    fn observe(&self, system_effects: bool, visible: bool) {
        self.fallback
            .store(system_effects && !visible, Ordering::Release);
    }
    pub fn for_capture(&self, requested: bool, system_effects: bool) -> bool {
        requested && system_effects && !self.fallback.load(Ordering::Acquire)
    }
}

#[tauri::command]
pub fn set_glass(
    window: tauri::WebviewWindow,
    enabled: bool,
    desktop: tauri::State<'_, crate::Desktop>,
) -> bool {
    let allowed = crate::system::allow_glass();
    let visible = apply(&window, enabled && allowed);
    desktop.material.observe(allowed, visible);
    visible
}

fn apply(window: &tauri::WebviewWindow, enabled: bool) -> bool {
    LAYER.with(|layer| {
        let mut current = layer.borrow_mut();
        if !enabled {
            current.take();
            return false;
        }
        if current.is_none() {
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
        if current
            .as_mut()
            .is_some_and(|layer| layer.size(window).is_ok())
        {
            true
        } else {
            current.take();
            false
        }
    })
}

#[test]
fn both_surfaces_respect_performance_and_windows_transparency_settings() {
    let material = Material::default();
    assert!(material.for_capture(true, true));
    assert!(!material.for_capture(false, true));
    assert!(!material.for_capture(true, false));
    material.observe(true, false);
    assert!(!material.for_capture(true, true));
    material.observe(true, true);
    assert!(material.for_capture(true, true));
    material.observe(false, false);
    assert!(!material.for_capture(true, false));
    assert!(material.for_capture(true, true));
}
