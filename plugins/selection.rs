//! Protocol adapter for color tools that take one flattened selection.
//! A tool returns only a JSON reply, never a path or a clipboard operation.
use crate::rgb::{self, Image};
use serde_json::{json, Value};
use std::io::{self, Read};

pub fn run(process: fn(Image, &Value) -> Option<Value>) {
    let settings = std::env::var("VOXNIP_PLUGIN_SETTINGS")
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default();
    let result = read(io::stdin().lock()).and_then(|image| process(image, &settings));
    println!("{}", result.unwrap_or_else(|| json!({"error":"failed"})));
}

fn read(input: impl Read) -> Option<Image> {
    let mut bytes = Vec::new();
    input
        .take((rgb::MAX_BYTES + 1) as u64)
        .read_to_end(&mut bytes)
        .ok()?;
    rgb::decode(&bytes, 16384, 16 * 1024 * 1024)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_one_flattened_selection_and_no_oversized_edges() {
        fn encode(w: u32) -> Vec<u8> {
            let mut data = vec![];
            let mut encoder = png::Encoder::new(&mut data, w, 1);
            encoder.set_color(png::ColorType::Rgb);
            let mut writer = encoder.write_header().unwrap();
            writer
                .write_image_data(&[14, 75, 103].repeat(w as usize))
                .unwrap();
            writer.finish().unwrap();
            data
        }
        let single = encode(1);
        assert_eq!(read(single.as_slice()).unwrap().pixels, [[14, 75, 103]]);
        assert!(read(single.repeat(2).as_slice()).is_none());
        assert!(read(encode(16385).as_slice()).is_none());
        assert!(read(&b"not a png"[..]).is_none());
    }
}
