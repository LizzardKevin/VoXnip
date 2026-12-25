//! A result is inert until the user chooses its action. The original selection
//! never changes while an action is being reviewed.
use super::*;
use crate::{
    markup::Style,
    output::{self, Image, PngReceiver},
    overlay::paint::Palette,
    plugins::image::{Outcome, Recognition},
};
use std::{fs, io::Write, path::Path};

pub(super) enum Preview {
    Masks(Vec<(Area, bool)>),
    Translation { text: String, marks: Vec<Mark> },
    Image(output::Rendered),
    File(String),
}

impl Preview {
    pub(super) fn action(&self) -> &'static str {
        match self {
            Self::Masks(_) => "确认遮挡",
            Self::Translation { .. } => "覆盖原文",
            Self::Image(_) => "保存图片",
            Self::File(_) => "保存文本",
        }
    }
}

pub(super) fn cover(area: Area, color: u32, at: u64) -> Mark {
    let mut mark = Mark::new(
        Tool::Cover,
        area.pos().into(),
        &Style {
            color,
            ..Style::default()
        },
        at,
    );
    mark.straight();
    mark.b = Point(area.right(), area.bottom()).into();
    mark
}

fn save_text(dir: &Path, text: &str) -> std::io::Result<()> {
    fs::create_dir_all(dir)?;
    let path = dir.join(format!("{}.txt", output::file_stem()));
    let mut file = fs::File::create_new(&path)?;
    if let Err(e) = file.write_all(text.as_bytes()) {
        drop(file);
        let _ = fs::remove_file(path);
        return Err(e);
    }
    Ok(())
}

impl Scene<'_> {
    pub fn show_processed(&mut self, result: Outcome, image: Option<&Image>) {
        let Some(crop) = self.board.crop() else {
            return;
        };
        let area = |[x, y, w, h]: [i32; 4]| {
            Area::new(crop.x + x, crop.y + y, w, h)
                .inset(-3)
                .intersection(crop)
        };
        self.board.focus = None;
        self.processing = Some(match result {
            Outcome::Text(text) => {
                return self.show_reading(Recognition {
                    text,
                    words: vec![],
                })
            }
            Outcome::Translation {
                source,
                text,
                area: bounds,
            } => {
                let [x, y, w, h] = bounds;
                let Some(area) = Area::new(crop.x + x, crop.y + y, w, h).intersection(crop) else {
                    return;
                };
                self.review = Some(self.note_card(format!("{}\n\n{}", text, source)));
                self.ui.recognized = true;
                Preview::Translation {
                    marks: translation::overlay(
                        image,
                        crop,
                        area,
                        &text,
                        &self.selected_lines(),
                        self.elapsed(),
                    ),
                    text,
                }
            }
            Outcome::Redactions(areas) => {
                let masks: Vec<_> = areas
                    .into_iter()
                    .filter_map(area)
                    .map(|r| (r, true))
                    .collect();
                if masks.is_empty() {
                    self.notify("未发现敏感信息，请自行检查");
                    return;
                }
                Preview::Masks(masks)
            }
            Outcome::Png(image) => Preview::Image(output::Rendered(image)),
            Outcome::File(text) => Preview::File(text),
        });
        self.reflow();
    }

    pub(in crate::overlay) fn processed_image(&self) -> Option<&output::Rendered> {
        match &self.processing {
            Some(Preview::Image(rendered)) => Some(rendered),
            _ => None,
        }
    }
    pub(super) fn draw_processed(&self, canvas: &mut Palette<'_>) {
        if let (Some(image), Some(crop)) = (self.processed_image(), self.board.crop()) {
            canvas.processed_preview(crop, image);
            return;
        }
        if let Some(Preview::Masks(masks)) = &self.processing {
            for &(area, selected) in masks {
                if selected {
                    canvas.rect(area, 0x101010, 256);
                }
                canvas.border(
                    area,
                    self.screen.px(1),
                    if selected {
                        self.options.accent
                    } else {
                        0xff9347
                    },
                );
            }
        }
    }

    pub(super) fn toggle_processed(&mut self, p: Point) {
        if let Some(Preview::Masks(masks)) = &mut self.processing {
            if let Some((_, enabled)) = masks.iter_mut().rev().find(|(a, _)| a.contains(p)) {
                *enabled = !*enabled;
                self.dirty = true;
            }
        }
    }

    pub(super) fn process_key(&mut self, key: u16, ctrl: bool) -> Result<Next, String> {
        match key {
            VK_C if ctrl && self.ui.has_processed_image => {
                self.pending = Some((key, Next::CopyProcessed))
            }
            VK_RETURN if self.ui.has_processed_image => {
                self.pending = Some((key, Next::CopyProcessed))
            }
            VK_C if ctrl && self.ui.copy_text => self.pending = Some((key, Next::CopyText)),
            VK_RETURN if self.ui.copy_text => self.pending = Some((key, Next::CopyText)),
            VK_RETURN if matches!(self.processing, Some(Preview::Masks(_))) => {
                return self.command(Cmd::ApplyResult)
            }
            _ => {}
        }
        Ok(Next::Stay)
    }

    pub(super) fn discard_processed(&mut self) {
        self.ui.pair = None;
        self.ui.menu = None;
        self.processing = None;
        self.review = None;
        self.reflow();
    }

    pub(super) fn apply_processed(&mut self) {
        let at = self.elapsed();
        let folder = Path::new(&self.options.editor.folder);
        let Some(preview) = &self.processing else {
            return;
        };
        let saved = match preview {
            Preview::Masks(masks) => {
                let marks = masks
                    .iter()
                    .filter(|m| m.1)
                    .map(|m| cover(m.0, 0x101010, at))
                    .collect();
                if !self.board.doc.add_batch(marks) {
                    self.notify("请选择要遮挡的区域");
                    return;
                }
                self.board.touch();
                self.discard_processed();
                return;
            }
            Preview::Translation { marks, .. } => {
                if !self.board.doc.add_batch(marks.clone()) {
                    self.notify("译文放不下，可复制译文");
                    return;
                }
                self.board.touch();
                self.reading = None;
                self.discard_processed();
                return;
            }
            Preview::File(text) => save_text(folder, text).is_ok(),
            Preview::Image(image) => image.png().and_then(|bytes| folder.receive(&bytes)).is_ok(),
        };
        if saved {
            self.discard_processed();
            self.notify("已保存到截图目录");
        } else {
            self.notify("保存失败，请检查截图目录");
        }
    }
}
