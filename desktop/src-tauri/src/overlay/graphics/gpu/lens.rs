//! Two separable Gaussian passes and a refracting lens over an opaque patch.
use super::*;

struct Texture {
    texture: ID3D11Texture2D,
    read: Option<ID3D11ShaderResourceView>,
    write: Option<ID3D11UnorderedAccessView>,
}

impl Texture {
    unsafe fn new(device: &ID3D11Device, info: D3D11_TEXTURE2D_DESC) -> Result<Self> {
        let (mut texture, mut read, mut write) = (None, None, None);
        device.CreateTexture2D(&info, None, Some(&mut texture))?;
        let texture = texture.ok_or_else(Error::empty)?;
        if info.BindFlags & D3D11_BIND_SHADER_RESOURCE.0 as u32 != 0 {
            device.CreateShaderResourceView(&texture, None, Some(&mut read))?;
        }
        if info.BindFlags & D3D11_BIND_UNORDERED_ACCESS.0 as u32 != 0 {
            device.CreateUnorderedAccessView(&texture, None, Some(&mut write))?;
        }
        Ok(Self {
            texture,
            read,
            write,
        })
    }
}

struct Scratch {
    size: (i32, i32),
    source: Texture,
    x: [Texture; 2],
    y: [Texture; 2],
    output: Texture,
    staging: Texture,
}

impl Scratch {
    unsafe fn new(device: &ID3D11Device, w: i32, h: i32) -> Result<Self> {
        let mut input = desc(w, h, DXGI_FORMAT_R8G8B8A8_UNORM);
        input.BindFlags = D3D11_BIND_SHADER_RESOURCE.0 as u32;
        let mut output = input;
        output.BindFlags = D3D11_BIND_UNORDERED_ACCESS.0 as u32;
        let mut staging = input;
        staging.Usage = D3D11_USAGE_STAGING;
        staging.BindFlags = 0;
        staging.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut tmp = desc(w, h, DXGI_FORMAT_R16G16B16A16_FLOAT);
        tmp.BindFlags = input.BindFlags | output.BindFlags;
        let scratch = || Texture::new(device, tmp);
        Ok(Self {
            size: (w, h),
            source: Texture::new(device, input)?,
            x: [scratch()?, scratch()?],
            y: [scratch()?, scratch()?],
            output: Texture::new(device, output)?,
            staging: Texture::new(device, staging)?,
        })
    }
}

pub(super) struct Pipeline {
    shaders: [ID3D11ComputeShader; 3],
    constants: ID3D11Buffer,
    sampler: ID3D11SamplerState,
    params: [[f32; 4]; 35],
    scratch: Option<Scratch>,
}

impl Pipeline {
    unsafe fn new(device: &ID3D11Device) -> Result<Self> {
        let shader = |bytecode: &[u8]| {
            let mut program = None;
            device.CreateComputeShader(bytecode, None, Some(&mut program))?;
            program.ok_or_else(Error::empty)
        };
        let mut sampler = None;
        device.CreateSamplerState(
            &D3D11_SAMPLER_DESC {
                Filter: D3D11_FILTER_MIN_MAG_LINEAR_MIP_POINT,
                AddressU: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressV: D3D11_TEXTURE_ADDRESS_CLAMP,
                AddressW: D3D11_TEXTURE_ADDRESS_CLAMP,
                ComparisonFunc: D3D11_COMPARISON_NEVER,
                MaxAnisotropy: 1,
                ..Default::default()
            },
            Some(&mut sampler),
        )?;
        let mut constants = None;
        let params = [[0f32; 4]; 35];
        device.CreateBuffer(
            &D3D11_BUFFER_DESC {
                ByteWidth: std::mem::size_of_val(&params) as u32,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                ..Default::default()
            },
            None,
            Some(&mut constants),
        )?;
        Ok(Self {
            shaders: [
                shader(include_bytes!(concat!(env!("OUT_DIR"), "/horizontal.cso")))?,
                shader(include_bytes!(concat!(env!("OUT_DIR"), "/vertical.cso")))?,
                shader(include_bytes!(concat!(env!("OUT_DIR"), "/refract.cso")))?,
            ],
            constants: constants.ok_or_else(Error::empty)?,
            sampler: sampler.ok_or_else(Error::empty)?,
            params,
            scratch: None,
        })
    }

    fn kernel(&mut self, glass: &crate::optics::Glass) -> Result<()> {
        if glass.scale == self.params[1][1] {
            return Ok(());
        }
        self.params[1][1] = glass.scale;
        self.params[2..].fill([0.; 4]);
        for (idx, sigma) in glass.sigmas(true).into_iter().enumerate() {
            let weights = crate::optics::gaussian(sigma);
            let n = idx * 2;
            self.params[2][n] = weights[0];
            if idx == 0 {
                self.params[1][3] = ((weights.len() - 1).div_ceil(2)) as f32;
            }
            // Linear interpolation at b/(a+b) combines a pair of taps,
            // so the shader can accumulate both with a single filtered read.
            for (i, pair) in weights[1..].chunks(2).enumerate() {
                let slot = self.params.get_mut(i + 3).ok_or_else(Error::empty)?;
                let b = pair.get(1).copied().unwrap_or(0.);
                slot[n] = pair[0] + b;
                slot[n + 1] = (i * 2 + 1) as f32 + b / slot[n];
            }
        }
        Ok(())
    }
}

impl Device {
    pub(in crate::overlay::graphics) fn glass(
        &mut self,
        pixels: &mut [u32],
        r: Area,
        radius: i32,
        glass: &crate::optics::Glass,
    ) -> Result<()> {
        let (w, h) = (r.width, r.height);
        assert!(w > 0 && h > 0 && (w as usize) * (h as usize) == pixels.len());
        unsafe {
            if self.lens.is_none() {
                self.lens = Some(Pipeline::new(&self.device)?);
            }
            let pipeline = self.lens.as_mut().unwrap();
            pipeline.kernel(glass)?;
            let (width, height) = pipeline.scratch.as_ref().map_or((0, 0), |s| s.size);
            if w > width || h > height {
                pipeline.scratch = Some(Scratch::new(&self.device, width.max(w), height.max(h))?);
            }
            let s = pipeline.scratch.as_ref().unwrap();
            let rect = region(Area::new(0, 0, w, h));
            let params = &mut pipeline.params;
            params[0] = [
                w as f32,
                h as f32,
                1. / s.size.0 as f32,
                1. / s.size.1 as f32,
            ];
            params[1][0] = (radius as f32).min(w.min(h) as f32 / 2.);
            params[1][2] = glass.dark as u8 as f32;
            let ctx = &self.ctx;
            ctx.UpdateSubresource(
                &s.source.texture,
                0,
                Some(&rect),
                pixels.as_ptr().cast(),
                w as u32 * 4,
                0,
            );
            ctx.UpdateSubresource(&pipeline.constants, 0, None, params.as_ptr().cast(), 0, 0);
            ctx.CSSetConstantBuffers(0, Some(&[Some(pipeline.constants.clone())]));
            ctx.CSSetSamplers(0, Some(&[Some(pipeline.sampler.clone())]));
            let pass = |index: usize,
                        pair: Option<&[Texture; 2]>,
                        outputs: [Option<ID3D11UnorderedAccessView>; 2]| {
                ctx.CSSetShader(&pipeline.shaders[index], None);
                ctx.CSSetShaderResources(
                    0,
                    Some(&[
                        s.source.read.clone(),
                        pair.and_then(|t| t[0].read.clone()),
                        pair.and_then(|t| t[1].read.clone()),
                    ]),
                );
                ctx.CSSetUnorderedAccessViews(0, 2, Some(outputs.as_ptr()), None);
                ctx.Dispatch((w as u32).div_ceil(8), (h as u32).div_ceil(8), 1);
                ctx.CSSetUnorderedAccessViews(0, 2, Some([None, None].as_ptr()), None);
            };
            pass(0, None, [s.x[0].write.clone(), s.x[1].write.clone()]);
            pass(1, Some(&s.x), [s.y[0].write.clone(), s.y[1].write.clone()]);
            pass(2, Some(&s.y), [s.output.write.clone(), None]);
            ctx.CSSetShaderResources(0, Some(&[None, None, None]));
            ctx.CopySubresourceRegion(
                &s.staging.texture,
                0,
                0,
                0,
                0,
                &s.output.texture,
                0,
                Some(&rect),
            );
            let mut map = D3D11_MAPPED_SUBRESOURCE::default();
            ctx.Map(&s.staging.texture, 0, D3D11_MAP_READ, 0, Some(&mut map))?;
            for (y, row) in pixels.chunks_exact_mut(w as usize).enumerate() {
                let data = map.pData.cast::<u8>().add(y * map.RowPitch as usize);
                std::ptr::copy_nonoverlapping(data, row.as_mut_ptr().cast(), row.len() * 4);
            }
            ctx.Unmap(&s.staging.texture, 0);
            Ok(())
        }
    }
}
