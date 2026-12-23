//! A small immutable Direct2D effect graph consumed by Windows Composition.
//! The desktop brush cannot be transformed. Restricting its samples to a
//! smaller rounded aperture before blurring pulls edge colours inward.
//! Normalising by the blurred mask keeps brightness constant on a flat field.
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1ColorMatrix, CLSID_D2D1Composite, CLSID_D2D1GaussianBlur, CLSID_D2D1Saturation,
    Common::{
        D2D1_BORDER_MODE_HARD, D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED,
        D2D1_COMPOSITE_MODE_SOURCE_IN,
    },
    D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED,
};
use windows::{
    core::{h, implement, Interface, Result, GUID, HSTRING, PCWSTR},
    Foundation::{IPropertyValue, PropertyValue},
    Graphics::Effects::{
        IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectSource_Impl, IGraphicsEffect_Impl,
    },
    Win32::{
        Foundation::E_INVALIDARG,
        System::WinRT::Graphics::Direct2D::{
            IGraphicsEffectD2D1Interop, IGraphicsEffectD2D1Interop_Impl,
            GRAPHICS_EFFECT_PROPERTY_MAPPING,
        },
    },
    UI::Composition::{
        CompositionEffectBrush, CompositionEffectSourceParameter, CompositionVisualSurface,
        Compositor,
    },
};
// Fractions of the window radius scale both passes with the monitor DPI.
// Keep the rim within the blurred aperture's tail, even on curved corners.
// Normalising an empty mask would leave a dark line along the outside.
pub(super) const APERTURE_INSET: f32 = 0.50;
const RIM_SIGMA: f32 = 0.23;
const BODY_SIGMA: f32 = 0.25;
const FEATHER_SIGMA: f32 = 0.10;

#[implement(IGraphicsEffect, IGraphicsEffectSource, IGraphicsEffectD2D1Interop)]
struct Effect {
    id: GUID,
    inputs: Vec<IGraphicsEffectSource>,
    values: Vec<IPropertyValue>,
}
impl IGraphicsEffectSource_Impl for Effect_Impl {}
impl IGraphicsEffect_Impl for Effect_Impl {
    fn Name(&self) -> Result<HSTRING> {
        Ok(HSTRING::new())
    }
    fn SetName(&self, _: &HSTRING) -> Result<()> {
        Err(E_INVALIDARG.into())
    }
}
impl IGraphicsEffectD2D1Interop_Impl for Effect_Impl {
    fn GetEffectId(&self) -> Result<GUID> {
        Ok(self.id)
    }
    fn GetNamedPropertyMapping(
        &self,
        _: &PCWSTR,
        _: *mut u32,
        _: *mut GRAPHICS_EFFECT_PROPERTY_MAPPING,
    ) -> Result<()> {
        Err(E_INVALIDARG.into())
    }
    fn GetPropertyCount(&self) -> Result<u32> {
        Ok(self.values.len() as u32)
    }
    fn GetProperty(&self, index: u32) -> Result<IPropertyValue> {
        self.values
            .get(index as usize)
            .cloned()
            .ok_or(E_INVALIDARG.into())
    }
    fn GetSource(&self, index: u32) -> Result<IGraphicsEffectSource> {
        self.inputs
            .get(index as usize)
            .cloned()
            .ok_or(E_INVALIDARG.into())
    }
    fn GetSourceCount(&self) -> Result<u32> {
        Ok(self.inputs.len() as u32)
    }
}

fn blur(source: IGraphicsEffectSource, sigma: f32) -> Result<IGraphicsEffectSource> {
    Ok(Effect {
        id: CLSID_D2D1GaussianBlur,
        inputs: vec![source],
        values: vec![
            PropertyValue::CreateSingle(sigma)?.cast()?,
            PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_BALANCED.0 as u32)?
                .cast()?,
            PropertyValue::CreateUInt32(D2D1_BORDER_MODE_HARD.0 as u32)?.cast()?,
        ],
    }
    .into())
}

fn source_in(
    below: IGraphicsEffectSource,
    above: IGraphicsEffectSource,
) -> Result<IGraphicsEffectSource> {
    Ok(Effect {
        id: CLSID_D2D1Composite,
        inputs: vec![below, above],
        values: vec![PropertyValue::CreateUInt32(D2D1_COMPOSITE_MODE_SOURCE_IN.0 as u32)?.cast()?],
    }
    .into())
}

pub(super) fn brushes(
    compositor: &Compositor,
    surface: &CompositionVisualSurface,
    radius: f32,
) -> Result<(CompositionEffectBrush, CompositionEffectBrush)> {
    let color: IGraphicsEffectSource = Effect {
        id: CLSID_D2D1Saturation,
        inputs: vec![CompositionEffectSourceParameter::Create(h!("Desktop"))?.cast()?],
        values: vec![PropertyValue::CreateSingle(1.56)?.cast()?],
    }
    .into();
    // A tighter kernel keeps the bent image legible only in the bevel.
    // The same inset aperture feathers the transition to the reading area.
    let aperture: IGraphicsEffectSource =
        CompositionEffectSourceParameter::Create(h!("Mask"))?.cast()?;
    let cut = source_in(aperture.clone(), color.clone())?;
    let bend = blur(cut, radius * RIM_SIGMA)?;
    // In premultiplied mode Direct2D divides RGB by alpha before applying
    // this matrix. Keep that colour and replace the varying coverage with 1.
    let rim: IGraphicsEffectSource = Effect {
        id: CLSID_D2D1ColorMatrix,
        inputs: vec![bend],
        values: vec![
            PropertyValue::CreateSingleArray(&[
                1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 1., 0., 0., 0., 0., 0., 0., 0., 0., 1.,
            ])?
            .cast()?,
            PropertyValue::CreateUInt32(D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED.0 as u32)?
                .cast()?,
            PropertyValue::CreateBoolean(true)?.cast()?,
        ],
    }
    .into();
    let body = source_in(
        blur(aperture, radius * FEATHER_SIGMA)?,
        blur(color, radius * BODY_SIGMA)?,
    )?;
    // Windows Composition needs a separate effect factory per host backdrop.
    let make = |source: IGraphicsEffectSource| -> Result<CompositionEffectBrush> {
        let effect: IGraphicsEffect = source.cast()?;
        let brush = compositor.CreateEffectFactory(&effect)?.CreateBrush()?;
        brush.SetSourceParameter(h!("Desktop"), &compositor.CreateHostBackdropBrush()?)?;
        brush.SetSourceParameter(
            h!("Mask"),
            &compositor.CreateSurfaceBrushWithSurface(surface)?,
        )?;
        Ok(brush)
    };
    Ok((make(rim)?, make(body)?))
}
