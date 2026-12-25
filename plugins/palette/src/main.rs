//! Turn the flattened selection into a self-contained sRGB swatch sheet.
mod colors;
mod lettering;
#[path = "../../rgb.rs"]
mod rgb;
#[path = "../../selection.rs"]
mod selection;
mod sheet;

use base64::{engine::general_purpose::STANDARD, Engine};

fn main() {
    selection::run(|image, settings| {
        let count = match settings["count"].as_str().unwrap_or("6") {
            "5" => 5,
            "6" => 6,
            "7" => 7,
            _ => return None,
        };
        let vertical = match settings["style"].as_str().unwrap_or("strip") {
            "strip" => false,
            "pill" => true,
            _ => return None,
        };
        let swatches = colors::select(&image, count);
        drop(image);
        let image = sheet::render(&swatches, vertical)?;
        let png = STANDARD.encode(encode(&image)?);
        Some(serde_json::json!({"type":"image","png":png}))
    });
}

fn encode(image: &rgb::Image) -> Option<Vec<u8>> {
    let mut bytes = vec![];
    let mut encoder = png::Encoder::new(&mut bytes, image.width as u32, image.height as u32);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_source_srgb(png::SrgbRenderingIntent::RelativeColorimetric);
    encoder.set_compression(png::Compression::Balanced);
    let mut writer = encoder.write_header().ok()?;
    writer.write_image_data(image.pixels.as_flattened()).ok()?;
    writer.finish().ok()?;
    Some(bytes)
}
