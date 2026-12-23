use super::*;
#[test]
fn clipboard_preserves_color_and_excludes_unselected_pixels() {
    let desktop = [
        0, 0, 0, 0, 0, 0x010203, 0x88abcdef, 0, 0, 0x123456, 0x654321, 0,
    ];
    let crop = crop_image(&desktop, 4, Area::new(1, 1, 2, 2));
    assert_eq!(
        crop.pixels,
        [0xff010203, 0xffabcdef, 0xff123456, 0xff654321]
    );
    assert_eq!(color(0x82d3ff), 0xffd382);
}
pub(in crate::overlay) fn fixture(bounds: Area) -> (Frame, Board) {
    let surface = || unsafe { Surface::new(bounds.width, bounds.height).unwrap() };
    let mut frame = Frame {
        preview: Preview::default(),
        source: surface(),
        shade: surface(),
        back: surface(),
        bounds,
        layer: None,
        underlay: None,
    };
    frame.source.data_mut().fill(0xff654321);
    let mut b = Board::new(Doc::default(), &Default::default(), 0);
    b.doc.set_crop(Some(bounds.into()));
    (frame, b)
}
#[test]
fn sampling_before_paint_and_after_a_failed_copy_still_applies_redaction() {
    use crate::markup::{Mark, Style, Tool};
    let bounds = Area::new(0, 0, 90, 80);
    let (mut frame, mut b) = fixture(bounds);
    let p = Point(33, 33);
    assert_eq!(frame.sample(&b, p).unwrap(), 0x654321);
    let style = Style {
        color: 0xaabbcc,
        ..Style::default()
    };
    let mut mark = Mark::new(Tool::Cover, Point(9, 9).into(), &style, 0);
    mark.straight();
    mark.drag(Point(68, 63).into(), false);
    assert!(b.doc.add(mark));
    b.touch();
    assert_eq!(frame.sample(&b, p).unwrap(), style.color);
    let _ = frame.final_image(&b, bounds).unwrap();
    assert!(frame.layer.is_none());
    assert_eq!(frame.sample(&b, p).unwrap(), style.color);
}
struct Inspector;
impl output::PngReceiver for Inspector {
    type Output = (u32, u32, Vec<u8>);
    fn receive(&self, bytes: &[u8]) -> Result<Self::Output, String> {
        let mut png = png::Decoder::new(std::io::Cursor::new(bytes))
            .read_info()
            .unwrap();
        let mut data = vec![0; png.output_buffer_size().unwrap()];
        let info = png.next_frame(&mut data).unwrap();
        assert_eq!(info.color_type, png::ColorType::Rgb);
        assert!(
            png.info().utf8_text.is_empty()
                && png.info().uncompressed_latin1_text.is_empty()
                && png.info().compressed_latin1_text.is_empty()
        );
        Ok((info.width, info.height, data))
    }
}

#[test]
fn double_click_selects_the_virtual_desktop_without_smart_paste_or_ui_pixels() {
    use crate::config::{editor::Snap, Config};
    let desktop = Area::new(-1280, -160, 2560, 1440);
    let bounds = Area::new(0, 0, desktop.width, desktop.height);
    let (mut frame, _) = fixture(bounds);
    let mut o = Config::default().options();
    o.editor.snap = Snap::Off;
    o.editor.auto_paste = true;
    let p = Point(450, 550);
    // Use generated pixels so that this path works on a locked runner and
    // never needs to exchange the real desktop with the system clipboard.
    for (i, pixel) in frame.source.data_mut().iter_mut().enumerate() {
        let x = i as u32 % 2560;
        let y = i as u32 / 2560;
        *pixel = 0xff000000 | ((x & 255) << 16) | ((y & 255) << 8) | ((x ^ y) & 255);
    }
    for enabled in [false, true] {
        o.full_double = enabled;
        let mut s = Scene::new(null_mut(), desktop, p, &o, Doc::default(), false);
        assert_eq!(s.press(p, false, 0).unwrap(), Next::Stay);
        assert_eq!(s.release(p).unwrap(), Next::Stay);
        assert_eq!(s.press(p, true, 0).unwrap(), Next::Stay);
        let finish = s.release(p).unwrap();
        if !enabled {
            assert_eq!(finish, Next::Stay);
            assert!(s.board.crop().is_none());
            continue;
        }
        assert_eq!(finish, Next::CopyOnly);
        let area = s.board.crop().unwrap();
        assert_eq!(area, bounds);
        let image = frame.final_image(&s.board, area).unwrap();
        let output = image.finish(null_mut(), None, Some(&Inspector)).unwrap();
        let (width, height, pixels) = output.delivered.unwrap();
        assert_eq!((width, height), (2560, 1440));
        let (rgb, rest) = pixels.as_chunks::<3>();
        assert!(rest.is_empty());
        assert_eq!(rgb.len(), frame.source.data().len());
        assert!(rgb
            .iter()
            .zip(frame.source.data())
            .all(|(actual, source)| actual == &source.to_be_bytes()[1..]));
    }
}

#[test]
fn component_receives_one_flat_png_without_history_or_pre_mask_pixels() {
    use crate::markup::{Mark, Style, Tool};
    let bounds = Area::new(0, 0, 96, 80);
    let crop = Area::new(24, 18, 32, 26);
    let (mut frame, mut b) = fixture(bounds);
    b.doc.set_crop(Some(crop.into()));
    let mut cover = Mark::new(
        Tool::Cover,
        Point(20, 14).into(),
        &Style {
            color: 0x356789,
            ..Default::default()
        },
        100,
    );
    cover.straight();
    cover.drag(Point(59, 48).into(), false);
    assert!(b.doc.add(cover));
    assert!(frame.final_image(&b, bounds).is_err());
    b.begin_edit(0);
    assert!(frame.final_image(&b, crop).is_err());
    b.cancel();
    let image = frame.final_image(&b, crop).unwrap();
    let result = image.finish(null_mut(), None, Some(&Inspector)).unwrap();
    let (w, h, pixels) = result.delivered.unwrap();
    assert_eq!((w, h), (32, 26));
    let (rgb, rest) = pixels.as_chunks::<3>();
    assert!(rest.is_empty() && rgb.iter().all(|p| *p == [0x35, 0x67, 0x89]));
    assert!(result.sequence.is_none() && b.doc.can_undo());
}
#[test]
fn new_strokes_match_full_composition_after_typing_masking_and_undo() {
    use crate::{
        config::editor::ToolId,
        markup::{Mark, Style, Tool},
        overlay::board::Variant,
    };
    let bounds = Area::new(0, 0, 1280, 720);
    let (mut frame, mut b) = fixture(bounds);
    let area = Area::new(40, 40, 1200, 640);
    b.doc.set_crop(Some(area.into()));
    for i in 0..6 {
        let a = Point(65 + 410 * (i % 3), 80 + 170 * (i / 3));
        let mut text = Mark::new(
            Tool::Text,
            a.into(),
            &Style {
                stroke: true,
                font: 115,
                ..Default::default()
            },
            0,
        );
        text.fixed = true;
        text.text_box = Some((350, 115));
        text.text = "请把标题向左移动 16 像素，英文和数字保持同一行。".into();
        assert!(b.doc.add(text));
    }
    b.choose(ToolId::Blur, Variant::Plain);
    b.begin(Point(108, 95), 1);
    b.straight();
    b.drag(Point(468, 164), false);
    b.commit();
    frame.compose(&b, Some(area)).unwrap();
    let compare = |frame: &mut Frame, b: &Board, r: Area| {
        let mut reference = frame.crop(r).unwrap();
        assert!(b.render(&mut reference.pixels, r));
        frame.compose(b, Some(r)).unwrap();
        let visible = &frame.layer.as_ref().unwrap().image;
        assert!(
            reference.pixels == visible.pixels,
            "预览与按图层顺序重绘的结果不同"
        );
    };
    b.choose(ToolId::Pen, Variant::Plain);
    b.begin(Point(70, 120), 2);
    let start = std::time::Instant::now();
    for i in 1..=30 {
        b.drag(Point(70 + i * 31, 120 + (i % 5) * 11), false);
        frame.compose(&b, Some(area)).unwrap();
    }
    eprintln!(
        "30 frames with 6 captions and redaction: {:?}",
        start.elapsed()
    );
    compare(&mut frame, &b, area);
    b.commit();
    compare(&mut frame, &b, area);
    b.undo();
    compare(&mut frame, &b, area);
    b.undo();
    compare(&mut frame, &b, area);
    b.redo();
    b.begin_edit(0);
    b.draft.as_mut().unwrap().mark.translate(30, 3);
    compare(&mut frame, &b, area);
    b.commit();
    let shifted = area.shift(4, 7);
    compare(&mut frame, &b, shifted);
}
#[test]
fn eyedropper_cannot_read_a_pixel_from_under_a_cover() {
    let bounds = Area::new(0, 0, 9, 9);
    let area = Area::new(3, 3, 3, 3);
    let redacted = Layer {
        area,
        revision: 1,
        committed: None,
        stroke: None,
        image: Image {
            width: 3,
            height: 3,
            pixels: vec![0xff112233; 9],
        },
    };
    let raw = [0xffabcdab; 81];
    assert_eq!(
        visible_pixel(&raw, bounds, Some(&redacted), Point(4, 4)),
        0x112233
    );
    assert_eq!(
        visible_pixel(&raw, bounds, Some(&redacted), Point(1, 4)),
        0xabcdab
    );
}

#[test]
fn native_palette_preserves_recent_colors_on_glass() {
    use super::super::{picker::Picker, screen::Screen};
    let mut surface = unsafe { Surface::new(540, 300).unwrap() };
    let mut options = crate::config::Config::default().options();
    let screen = Screen {
        dpi: 144,
        ..Screen::test()
    };
    let mut picker = Picker::new(Point(151, 14), screen, 0xf4e853);
    picker.recent = vec![0xf4e852];
    picker.press(picker.panel.pos().offset(screen.px(169), screen.px(108)));
    options.editor.motion = false;
    picker.recent = vec![
        0xfa736d, 0xffb574, 0xffde72, 0xaff590, 0x71e5bd, 0x77bdfa, 0xae99f2, 0xeb92c3, 0xffffff,
        0x20252d,
    ];
    for dark in [false, true] {
        options.glass = true;
        options.dark = dark;
        for (i, p) in surface.data_mut().iter_mut().enumerate() {
            *p = if i % 540 > i / 540 + 100 {
                0xff416384
            } else {
                0xffb09070
            };
        }
        let dc = surface.dc;
        let mut canvas = Palette::new(surface.data_mut(), 540, 300);
        picker.draw(&mut canvas, &options);
        unsafe {
            SetBkMode(dc, TRANSPARENT as i32);
            for label in canvas.labels {
                draw_label(dc, label, "zh");
            }
            GdiFlush();
        }
        let image = crop_image(surface.data(), 540, Area::new(0, 0, 540, 300));
        assert_eq!(image.pixels[138 * 540 + 180] & 0xffffff, 0xf4e852);
        if let Some(dir) = std::env::var_os("VOXNIP_TEST_ACTIONS") {
            std::fs::write(
                std::path::Path::new(&dir).join(if dark {
                    "picker-dark.png"
                } else {
                    "picker-light.png"
                }),
                image.png().unwrap(),
            )
            .unwrap();
        }
    }
}
