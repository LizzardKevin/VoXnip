//! Offline Windows Motion Photo export. Coordinates always refer to the original cover.
mod movie;
mod playback;

pub use playback::Playback;

use jpeg_encoder::{ColorType, Encoder};
use serde_json::Value;
use std::{
    fs::{self, File},
    io::{self, BufWriter, Write},
    path::Path,
};

/// On a background thread, write clip.mp4 and Motion.jpg into a private directory.
/// Render receives elapsed milliseconds and a top-down 0xffRRGGBB frame at cover size.
/// Audio starts at time zero (16 kHz mono). Pass an empty slice for silent video.
#[allow(clippy::too_many_arguments)]
pub fn encode<F: FnMut(u64, &mut [u32]) -> Result<(), String>>(
    folder: &Path,
    width: u32,
    height: u32,
    cover: &[u32],
    duration_ms: u64,
    audio: &[i16],
    timeline_json: &str,
    render: F,
) -> Result<(), String> {
    if !(1..=65535).contains(&width)
        || !(1..=65535).contains(&height)
        || cover.len() != width as usize * height as usize
    {
        return Err("实况封面的尺寸和像素不匹配。".into());
    }
    if !(1..=300_000).contains(&duration_ms) {
        return Err("实况回放需要有画面，且不能超过 5 分钟。".into());
    }
    let timeline = timeline(timeline_json, duration_ms)?;
    let jpg = folder.join("Motion.jpg");
    let clip = folder.join("clip.mp4");
    let mut files = Outputs::default();
    let mut photo = BufWriter::new(File::create_new(&jpg).map_err(file_error)?);
    files.photo = Some(&jpg);
    let timestamp = movie::write(&clip, &mut files, width, height, duration_ms, audio, render)?;
    let mut mp4 = File::open(&clip).map_err(file_error)?;
    let size = mp4.metadata().map_err(file_error)?.len();
    let mut encoder = Encoder::new(&mut photo, 95);
    encoder
        .add_app_segment(1, metadata(&timeline, size, timestamp))
        .map_err(|_| "实况标注文字过长，请缩短后再导出。")?;
    encoder
        .encode(
            bytemuck::cast_slice(cover),
            width as u16,
            height as u16,
            ColorType::Bgra,
        )
        .map_err(|err| format!("无法生成实况封面。{err}"))?;
    photo.flush().map_err(file_error)?;
    let cover_bytes = photo.get_ref().metadata().map_err(file_error)?.len();
    if cover_bytes + size > 512 * 1024 * 1024 {
        return Err("实况截图超过 512 MB，请缩短回放时间。".into());
    }
    if io::copy(&mut mp4, &mut photo).map_err(file_error)? != size {
        return Err("实况视频未能完整写入。".into());
    }
    photo.flush().map_err(file_error)?;
    files.keep = true;
    Ok(())
}

fn file_error(err: io::Error) -> String {
    format!("无法写入实况截图。{err}")
}

// Arm each path only after exclusive creation. Handles must close before this runs.
#[derive(Default)]
struct Outputs<'a> {
    photo: Option<&'a Path>,
    clip: Option<&'a Path>,
    keep: bool,
}

impl Drop for Outputs<'_> {
    fn drop(&mut self) {
        if !self.keep {
            for path in [self.photo, self.clip].into_iter().flatten() {
                let _ = fs::remove_file(path);
            }
        }
    }
}

fn timeline(raw: &str, duration: u64) -> Result<String, String> {
    let entries: Vec<Value> = serde_json::from_str(raw).map_err(|_| "无法读取实况标注。")?;
    if entries.len() > 100 {
        return Err("单张实况截图最多支持 100 条标注。".into());
    }
    for entry in &entries {
        let valid_time = matches!((entry["start_ms"].as_f64(), entry["end_ms"].as_f64()),
            (Some(start), Some(end)) if start >= 0.0 && start < end && end <= duration as f64);
        let valid_box = entry["box"].as_array().is_some_and(|b| {
            b.len() == 4
                && b.iter()
                    .all(|n| n.as_f64().is_some_and(|v| (0.0..=1_000_000.0).contains(&v)))
        });
        if !valid_time || !valid_box || !entry["text"].is_string() {
            return Err("请检查实况标注的时间、位置和文字。".into());
        }
    }
    let escaped = Value::Array(entries)
        .to_string()
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('"', "&quot;")
        .replace('\u{fffe}', "\\ufffe")
        .replace('\u{ffff}', "\\uffff");
    if metadata(&escaped, u64::MAX, duration * 1000).len() > 65533 {
        return Err("实况标注文字过长，请缩短后再导出。".into());
    }
    Ok(escaped)
}

fn metadata(timeline: &str, bytes: u64, timestamp_us: u64) -> Vec<u8> {
    format!("http://ns.adobe.com/xap/1.0/\0\
        <x:xmpmeta xmlns:x=\"adobe:ns:meta/\">\
        <rdf:RDF xmlns:rdf=\"http://www.w3.org/1999/02/22-rdf-syntax-ns#\">\
        <rdf:Description rdf:about=\"\" xmlns:Camera=\"http://ns.google.com/photos/1.0/camera/\" \
        xmlns:Container=\"http://ns.google.com/photos/1.0/container/\" \
        xmlns:Item=\"http://ns.google.com/photos/1.0/container/item/\" \
        xmlns:vx=\"urn:voxnip:motion:1.0\" vx:Timeline=\"{timeline}\" \
        Camera:MotionPhoto=\"1\" Camera:MotionPhotoVersion=\"1\" Camera:MotionPhotoPresentationTimestampUs=\"{timestamp_us}\">\
        <Container:Directory><rdf:Seq>\
        <rdf:li rdf:parseType=\"Resource\"><Container:Item Item:Mime=\"image/jpeg\" Item:Semantic=\"Primary\" Item:Padding=\"0\"/></rdf:li>\
        <rdf:li rdf:parseType=\"Resource\"><Container:Item Item:Mime=\"video/mp4\" Item:Semantic=\"MotionPhoto\" Item:Length=\"{bytes}\"/></rdf:li>\
        </rdf:Seq></Container:Directory></rdf:Description></rdf:RDF></x:xmpmeta>").into_bytes()
}
