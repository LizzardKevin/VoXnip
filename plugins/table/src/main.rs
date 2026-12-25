//! One flattened selection in, one TSV result out. Windows OCR stays in-process.
mod grid;
mod layout;
#[path = "../../ocr.rs"]
mod ocr;
#[path = "../../pixels.rs"]
mod pixels;
mod spacing;

use serde_json::json;

fn main() {
    pixels::run(|mut image| {
        let mut grid = grid::Grid::detect(&mut image);
        let image = spacing::prepare(image, &mut grid);
        let check_chinese = std::env::var("VOXNIP_PLUGIN_SETTINGS")
            .ok()
            .and_then(|s| serde_json::from_str::<serde_json::Value>(&s).ok())
            .is_none_or(|s| matches!(s["language"].as_str(), None | Some("auto" | "zh")));
        let check = (!grid.columns.is_empty()).then(|| pixels::Image {
            width: image.width,
            height: image.height,
            gray: image.gray.clone(),
        });
        let recognized = ocr::read_image(image)?;
        let mut cells = layout::extract(&recognized, &grid).ok_or("failed")?;
        if let Some(image) = check
            .as_ref()
            .filter(|img| img.width.max(img.height) <= 8192 && img.gray.len() <= 4 * 1024 * 1024)
        {
            // Very small or sparse Chinese headings may be dropped at the
            // reader's first scale. Only fill cells it left empty.
            let skipped = cells.skipped_ink(image, &grid);
            if !skipped.is_empty() {
                let mut large = grid.clone();
                let alternate = spacing::resize(image, &mut large, 2, 1);
                if let Some(reading) = ocr::read_image(alternate)
                    .ok()
                    .and_then(|r| layout::extract(&r, &large))
                {
                    cells.fill_skipped(&reading, &skipped);
                }
            }
        }
        if let Some(check) = check.filter(|_| check_chinese && cells.needs_check()) {
            if let Some(latin) = ocr::read_language(check, "en")
                .ok()
                .and_then(|r| layout::extract(&r, &grid))
            {
                cells.check_numbers(&latin);
            }
        }
        let text = cells.tsv();
        let reply = json!({"type":"text","text":text});
        // Include JSON escaping of tabs, line breaks and quotes in the reply limit.
        if reply.to_string().len() >= 1024 * 1024 {
            return Err("failed");
        }
        Ok(reply)
    });
}
