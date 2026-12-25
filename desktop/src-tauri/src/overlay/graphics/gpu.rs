//! One hardware device per capture. GDI displays the first frame immediately,
//! without waiting for the driver. Only the capture thread uses the context.
mod lens;
use super::Area;
use std::sync::mpsc::{self, Receiver};
use windows::{
    core::{Error, Result},
    Win32::{
        Foundation::HMODULE,
        Graphics::{Direct3D::*, Direct3D11::*, Dxgi::Common::*},
    },
};

pub(super) struct Device {
    device: ID3D11Device,
    ctx: ID3D11DeviceContext,
    lens: Option<lens::Pipeline>,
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
    // Drain the queue once per benchmark batch, outside individual frame timings.
    #[cfg(test)]
    pub(super) unsafe fn finish(&self) -> Result<()> {
        let mut query = None;
        self.device.CreateQuery(
            &D3D11_QUERY_DESC {
                Query: D3D11_QUERY_EVENT,
                MiscFlags: 0,
            },
            Some(&mut query),
        )?;
        let query = query.ok_or_else(Error::empty)?;
        self.ctx.End(&query);
        self.ctx.Flush();
        let begin = std::time::Instant::now();
        let mut ready = 0u32;
        while ready == 0 {
            self.ctx
                .GetData(&query, Some(std::ptr::addr_of_mut!(ready).cast()), 4, 0)?;
            assert!(begin.elapsed().as_secs() < 5, "计时前显卡队列未能清空");
            std::thread::yield_now();
        }
        Ok(())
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
        })
    }
}
