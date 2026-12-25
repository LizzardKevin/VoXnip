//! A small immutable Direct2D effect graph consumed by Windows Composition.
//! The desktop brush cannot be transformed. Restricting its samples to a
//! smaller rounded aperture before blurring pulls edge colours inward.
//! Normalising by the blurred mask keeps brightness constant on a flat field.
use windows::Win32::Graphics::Direct2D::{
    CLSID_D2D1ColorMatrix, CLSID_D2D1Composite, CLSID_D2D1GaussianBlur,
    Common::{
        D2D1_BORDER_MODE_HARD, D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED,
        D2D1_COMPOSITE_MODE_SOURCE_IN,
    },
    D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED,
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
// One rounded aperture pulls light towards the rim. Leave enough alpha
// outside the aperture to normalize channels without dark fringe bands.
pub(super) const APERTURE_INSET: f32 = 0.27;
const SIGMA: f32 = 0.17;
const SATURATION: f32 = 1.44;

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
            PropertyValue::CreateUInt32(D2D1_GAUSSIANBLUR_OPTIMIZATION_SPEED.0 as u32)?.cast()?,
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

fn color_matrix(s: f32) -> [f32; 20] {
    let [r, g, b] = [0.2126, 0.7152, 0.0722].map(|c| c * (1. - s));
    // Direct2D normalizes the premultiplied channels before this matrix.
    // Restore full coverage and adjust chroma in the same pass, after
    // filtering, so adjacent saturated colors do not clip before mixing.
    [
        s + r,
        r,
        r,
        0.,
        g,
        s + g,
        g,
        0.,
        b,
        b,
        s + b,
        0.,
        0.,
        0.,
        0.,
        0.,
        0.,
        0.,
        0.,
        1.,
    ]
}

pub(super) fn brush(
    compositor: &Compositor,
    surface: &CompositionVisualSurface,
    radius: f32,
) -> Result<CompositionEffectBrush> {
    let desktop = CompositionEffectSourceParameter::Create(h!("Desktop"))?.cast()?;
    let mask = CompositionEffectSourceParameter::Create(h!("Mask"))?.cast()?;
    let filtered = blur(source_in(mask, desktop)?, radius * SIGMA)?;
    let effect: IGraphicsEffect = Effect {
        id: CLSID_D2D1ColorMatrix,
        inputs: vec![filtered],
        values: vec![
            PropertyValue::CreateSingleArray(&color_matrix(SATURATION))?.cast()?,
            PropertyValue::CreateUInt32(D2D1_COLORMATRIX_ALPHA_MODE_PREMULTIPLIED.0 as u32)?
                .cast()?,
            PropertyValue::CreateBoolean(true)?.cast()?,
        ],
    }
    .into();
    let brush = compositor.CreateEffectFactory(&effect)?.CreateBrush()?;
    brush.SetSourceParameter(h!("Desktop"), &compositor.CreateHostBackdropBrush()?)?;
    brush.SetSourceParameter(
        h!("Mask"),
        &compositor.CreateSurfaceBrushWithSurface(surface)?,
    )?;
    Ok(brush)
}

#[test]
fn color_adjustment_keeps_neutrals_balanced_and_coverage_opaque() {
    let m = color_matrix(SATURATION);
    for c in 0..3 {
        assert!((m[c] + m[4 + c] + m[8 + c] - 1.).abs() < 1e-6);
        assert_eq!(m[12 + c], 0.);
        assert_eq!(m[16 + c], 0.);
    }
    assert_eq!([m[3], m[7], m[11], m[15], m[19]], [0., 0., 0., 0., 1.]);
}
