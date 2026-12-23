//! The settings window and plugins only receive flattened images. Restoring
//! sources is a separate, native-only operation initiated by the Edit button.
mod archive;

use crate::{
    config::editor::History,
    markup::{Doc, Rect},
    output::{self, Image, PngReceiver, Rendered},
    overlay::{self, Options},
    pin::{self, Pin},
    plugins, Config, Desktop,
};
pub(crate) use archive::Archive;
use std::{io::Cursor, path::Path, sync::Arc};
use tauri::{State, WebviewWindow};

fn viewport(image: &Image) -> Rect {
    Rect {
        x: 0,
        y: 0,
        w: image.width,
        h: image.height,
    }
}

fn decode(bytes: &[u8]) -> Option<Image> {
    let mut decoder = png::Decoder::new(Cursor::new(bytes));
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    let info = decoder.read_header_info().ok()?;
    let width = i32::try_from(info.width).ok()?;
    let height = i32::try_from(info.height).ok()?;
    if info.bit_depth != png::BitDepth::Eight
        || info.interlaced
        || !matches!(info.color_type, png::ColorType::Rgb | png::ColorType::Rgba)
        || width.checked_mul(height)? > 128 * 1024 * 1024
    {
        return None;
    }
    let channels = info.color_type.samples();
    let mut reader = decoder.read_info().ok()?;
    if reader.info().animation_control.is_some() || reader.info().trns.is_some() {
        return None;
    }
    let mut pixels = Vec::with_capacity((width * height) as usize);
    while let Some(row) = reader.next_row().ok()? {
        for p in row.data().chunks_exact(channels) {
            if channels == 4 && p[3] != 255 {
                return None;
            }
            pixels.push(u32::from_be_bytes([255, p[0], p[1], p[2]]));
        }
    }
    reader.finish().ok()?;
    (pixels.len() == (width * height) as usize).then_some(Image {
        width,
        height,
        pixels,
    })
}

pub(crate) fn remember(
    options: &Options,
    image: &Rendered,
    source: Option<(&Image, &Doc)>,
    encoded: Option<&[u8]>,
) {
    if let Some(store) = &options.history {
        let mode = options.editor.history;
        if mode == History::Off {
            return;
        }
        let source = source.filter(|_| mode == History::Editable);
        store.record(image, source, encoded);
    }
}

#[derive(serde::Serialize)]
pub(crate) struct Catalog {
    entries: Vec<archive::Entry>,
    stitch: bool,
    failed: bool,
}

#[tauri::command]
pub(crate) async fn history_list(store: State<'_, Arc<Archive>>) -> Result<Catalog, String> {
    Ok(Catalog {
        entries: store.list().map_err(|_| "failed")?,
        stitch: plugins::available(plugins::Kind::Stitch),
        failed: store.failed(),
    })
}

#[tauri::command]
pub(crate) async fn history_image(
    store: State<'_, Arc<Archive>>,
    id: u64,
    thumb: bool,
) -> Result<tauri::ipc::Response, String> {
    store
        .image(id, thumb)
        .map(tauri::ipc::Response::new)
        .map_err(|_| "unreadable".into())
}

fn collect_images(store: &Archive, ids: &[u64]) -> Result<Vec<Vec<u8>>, String> {
    if !(2..=16).contains(&ids.len()) {
        return Err("tooLarge".into());
    }
    let mut available = 64 * 1024 * 1024;
    let mut pixels = 24_000_000_i64;
    let entries = store.list().map_err(|_| "failed")?;
    let mut images = Vec::new();
    for (index, &id) in ids.iter().enumerate() {
        if ids[..index].contains(&id) {
            return Err("failed".into());
        }
        let entry = entries.iter().find(|e| e.id == id).ok_or("unreadable")?;
        pixels -= i64::from(entry.width) * i64::from(entry.height);
        if pixels < 0 {
            return Err("tooLarge".into());
        }
        let bytes = store.image(id, false).map_err(|_| "unreadable")?;
        if bytes.len() > available {
            return Err("tooLarge".into());
        }
        available -= bytes.len();
        images.push(bytes);
    }
    Ok(images)
}

fn flat_pin(original: Image) -> Pin {
    let mut doc = Doc::default();
    doc.fix_crop(viewport(&original));
    Pin { original, doc }
}

fn stitch(store: &Archive, ids: &[u64]) -> Result<(Rendered, Vec<u8>), String> {
    let selected = collect_images(store, ids)?;
    let png = plugins::image::stitch(&selected)?;
    let image = Rendered(decode(&png).ok_or("failed")?);
    Ok((image, png))
}

#[tauri::command]
pub(crate) async fn history_action(
    store: State<'_, Arc<Archive>>,
    d: State<'_, Desktop>,
    window: WebviewWindow,
    op: String,
    ids: Vec<u64>,
) -> Result<(), String> {
    let expected = output::sequence();
    let mut options = Config::capture_options(&d.config);
    options.history = Some(store.inner().clone());
    options.glass = d
        .material
        .for_capture(options.glass, crate::system::allow_glass());
    if options.editor.folder.is_empty() {
        options.editor.folder.clone_from(&d.default_folder);
    }
    let at = window.outer_position().map_err(|_| "failed")?;
    let (x, y) = (at.x + 48, at.y + 48);
    if op == "stitch" {
        let (image, png) = stitch(&store, &ids)?;
        if options.editor.history == History::Off {
            return pin::open(flat_pin(image.0), options, x, y);
        }
        store.save(&image, None, Some(&png)).map_err(|_| "failed")?;
        return Ok(());
    }
    let [id] = ids[..] else {
        return Err("failed".into());
    };
    match op.as_str() {
        "delete" => return store.remove(id).map_err(|_| "failed".into()),
        "edit" => {
            let mut pin = store.for_edit(id).map_err(|_| "unreadable")?;
            window.hide().map_err(|_| "failed")?;
            let result = tauri::async_runtime::spawn_blocking(move || {
                overlay::edit_history(&mut pin, &options, x, y)
            })
            .await;
            window.show().map_err(|_| "failed")?;
            return result
                .map_err(|_| "editFailed")?
                .map_err(|_| "editFailed".into());
        }
        _ => {}
    }
    let bytes = store.image(id, false).map_err(|_| "unreadable")?;
    if op == "save" {
        return Path::new(&options.editor.folder)
            .receive(&bytes)
            .map(|_| ())
            .map_err(|_| "saveFailed".into());
    }
    let image = decode(&bytes).ok_or("unreadable")?;
    match op.as_str() {
        "pin" => pin::open(flat_pin(image), options, x, y),
        "copy" => {
            let hwnd = window.hwnd().map_err(|_| "failed")?.0;
            let receipt = Rendered(image)
                .finish(hwnd, Some(expected), None::<&Path>)
                .map_err(|_| "failed")?;
            receipt.sequence.map(|_| ()).ok_or_else(|| "changed".into())
        }
        _ => Err("failed".into()),
    }
}

#[cfg(test)]
mod tests;
