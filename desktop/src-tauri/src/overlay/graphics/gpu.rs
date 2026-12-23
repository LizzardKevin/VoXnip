//! One hardware device per capture. GDI displays the first frame immediately,
//! without waiting for the driver. Only the capture thread uses the context.
mod lens;
use super::{Area, Surface};
use std::sync::mpsc::{self, Receiver};
use windows::{
    core::{Error, Interface, Result},
    Win32::{
        Foundation::{HMODULE, HWND},
        Graphics::{
            Direct3D::*,
            Direct3D11::*,
            Dxgi::{Common::*, *},
        },
    },
};

pub(super) struct Device {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    lens: Option<lens::Pipeline>,
    display: Option<Display>,
}

fn desc(width: i32, height: i32, format: DXGI_FORMAT) -> D3D11_TEXTURE2D_DESC {
    D3D11_TEXTURE2D_DESC {
        Width: width as u32,
        Height: height as u32,
        MipLevels: 1,
        ArraySize: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC {
            Count: 1,
            Quality: 0,
        },
        ..Default::default()
    }
}

fn region(r: Area) -> D3D11_BOX {
    D3D11_BOX {
        left: r.x as u32,
        top: r.y as u32,
        right: r.right() as u32,
        bottom: r.bottom() as u32,
        front: 0,
        back: 1,
    }
}

impl Device {
    #[cfg(test)]
    pub(super) unsafe fn readback(&self, bounds: Area) -> Result<Vec<u32>> {
        let display = self.display.as_ref().ok_or_else(Error::empty)?;
        let mut info = desc(bounds.width, bounds.height, DXGI_FORMAT_B8G8R8A8_UNORM);
        info.Usage = D3D11_USAGE_STAGING;
        info.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut staging = None;
        self.device
            .CreateTexture2D(&info, None, Some(&mut staging))?;
        let texture = staging.unwrap();
        self.ctx.CopyResource(&texture, &display.target);
        let mut map = D3D11_MAPPED_SUBRESOURCE::default();
        self.ctx
            .Map(&texture, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
        let mut result = vec![0u32; (bounds.width * bounds.height) as usize];
        for (i, row) in result.chunks_exact_mut(bounds.width as usize).enumerate() {
            let from = map.pData.cast::<u8>().add(i * map.RowPitch as usize);
            std::ptr::copy_nonoverlapping(from, row.as_mut_ptr().cast(), row.len() * 4);
        }
        self.ctx.Unmap(&texture, 0);
        Ok(result)
    }

    pub(super) fn prepare() -> Option<Receiver<Option<Self>>> {
        let (tx, rx) = mpsc::channel();
        std::thread::Builder::new()
            .name("preview".into())
            .spawn(move || {
                let _ = tx.send(unsafe { Self::open() }.ok());
            })
            .ok()?;
        Some(rx)
    }

    pub(super) unsafe fn open() -> Result<Self> {
        let (mut device, mut ctx) = (None, None);
        D3D11CreateDevice(
            None,
            D3D_DRIVER_TYPE_HARDWARE,
            HMODULE::default(),
            D3D11_CREATE_DEVICE_BGRA_SUPPORT,
            Some(&[D3D_FEATURE_LEVEL_11_0]),
            D3D11_SDK_VERSION,
            Some(&mut device),
            None,
            Some(&mut ctx),
        )?;
        let device = device.ok_or_else(Error::empty)?;
        Ok(Self {
            device,
            ctx: ctx.ok_or_else(Error::empty)?,
            lens: None,
            display: None,
        })
    }

    unsafe fn freeze(&self, bounds: Area, src: &Surface) -> Result<ID3D11Texture2D> {
        let mut texture = None;
        let mut info = desc(bounds.width, bounds.height, DXGI_FORMAT_B8G8R8A8_UNORM);
        info.Usage = D3D11_USAGE_IMMUTABLE;
        info.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
        let pixels = D3D11_SUBRESOURCE_DATA {
            pSysMem: src.pixels.cast(),
            SysMemPitch: bounds.width as u32 * 4,
            SysMemSlicePitch: 0,
        };
        self.device
            .CreateTexture2D(&info, Some(&pixels), Some(&mut texture))?;
        texture.ok_or_else(Error::empty)
    }

    pub(super) unsafe fn present(
        &mut self,
        hwnd: windows_sys::Win32::Foundation::HWND,
        frame: Preview<'_>,
    ) -> Result<()> {
        let first = self.display.is_none();
        let bounds = frame.bounds;
        if first {
            let device: IDXGIDevice = self.device.cast()?;
            let factory: IDXGIFactory2 = device.GetAdapter()?.GetParent()?;
            let hwnd = HWND(hwnd);
            // Bitblt-model sequential preserves pixels between dirty presents
            // and allows a GDI repaint of this HWND after device removal.
            let chain = factory.CreateSwapChainForHwnd(
                &self.device,
                hwnd,
                &DXGI_SWAP_CHAIN_DESC1 {
                    Width: bounds.width as u32,
                    Height: bounds.height as u32,
                    Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    SampleDesc: DXGI_SAMPLE_DESC {
                        Count: 1,
                        Quality: 0,
                    },
                    BufferCount: 1,
                    SwapEffect: DXGI_SWAP_EFFECT_SEQUENTIAL,
                    ..Default::default()
                },
                None,
                None,
            )?;
            factory
                .MakeWindowAssociation(hwnd, DXGI_MWA_NO_ALT_ENTER | DXGI_MWA_NO_WINDOW_CHANGES)?;
            let target = chain.GetBuffer(0)?;
            let shade = self.freeze(bounds, frame.shade)?;
            self.display = Some(Display {
                chain,
                target,
                shade,
                source: None,
            });
        }
        // Raw source is needed only when revealing a bare crop. An annotated
        // or playing crop is uploaded exclusively from the composited DIB.
        if frame.bare.is_some() && self.display.as_ref().is_some_and(|d| d.source.is_none()) {
            let source = self.freeze(bounds, frame.source)?;
            self.display.as_mut().unwrap().source = Some(source);
        }
        let display = self.display.as_ref().unwrap();
        let changed = if first {
            std::slice::from_ref(&bounds)
        } else {
            frame.changed
        };
        let blit = |src: &ID3D11Texture2D, r: Area| {
            let b = region(r);
            self.ctx
                .CopySubresourceRegion(&display.target, 0, b.left, b.top, 0, src, 0, Some(&b));
        };
        let upload = |area: Area| {
            let i = (area.y * bounds.width + area.x) as usize;
            self.ctx.UpdateSubresource(
                &display.target,
                0,
                Some(&region(area)),
                frame.back.pixels.add(i).cast(),
                bounds.width as u32 * 4,
                0,
            );
        };
        for &r in changed {
            if frame.flattened.is_some_and(|a| a.intersection(r).is_some()) {
                upload(r);
            } else {
                let cut = frame.bare.and_then(|a| a.intersection(r));
                if cut != Some(r) {
                    blit(&display.shade, r);
                }
                if let (Some(a), Some(source)) = (cut, display.source.as_ref()) {
                    blit(source, a);
                }
            }
        }
        for &r in frame.ui {
            upload(r);
        }
        if changed.is_empty() {
            return Ok(());
        }
        let mut rects: Vec<_> = changed
            .iter()
            .map(|r| windows::Win32::Foundation::RECT {
                left: r.x,
                top: r.y,
                right: r.right(),
                bottom: r.bottom(),
            })
            .collect();
        display
            .chain
            .Present1(
                0,
                DXGI_PRESENT(0),
                &DXGI_PRESENT_PARAMETERS {
                    DirtyRectsCount: rects.len() as u32,
                    pDirtyRects: rects.as_mut_ptr(),
                    ..Default::default()
                },
            )
            .ok()
    }
}

struct Display {
    chain: IDXGISwapChain1,
    target: ID3D11Texture2D,
    shade: ID3D11Texture2D,
    source: Option<ID3D11Texture2D>,
}

pub(super) struct Preview<'a> {
    pub bounds: Area,
    pub bare: Option<Area>,
    pub flattened: Option<Area>,
    pub source: &'a Surface,
    pub shade: &'a Surface,
    pub back: &'a Surface,
    pub changed: &'a [Area],
    pub ui: &'a [Area],
}
