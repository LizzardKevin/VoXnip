//! Exercise the shipping hint defaults, including the first pointer entry,
//! deferred tooltip, gaps, return to canvas and expiry of the operation hint.
use super::*;
use crate::{
    config::editor::ToolId,
    markup::{Mark, Style, Tool},
    overlay::screen::Screen,
};

fn defaults() -> Options {
    let mut o = Config::default().options();
    assert!(o.editor.hints && o.editor.tips && o.editor.motion);
    o.editor.snap = Snap::Off;
    o.lang = "zh".into();
    o.glass = true;
    o.dark = true;
    o
}

fn selected(bounds: Area, o: &Options) -> Scene<'_> {
    let p = Point(94, 91);
    let mut s = Scene::new(null_mut(), bounds, p, o, Doc::default(), false);
    s.press(p, false, 0).unwrap();
    let end = Point(bounds.width.min(2250) - 110, bounds.height.min(1280) - 156);
    s.move_to(end);
    s.release(end).unwrap();
    s
}

fn start_pen(s: &mut Scene<'_>, screen: Screen) {
    for tool in [Tool::High, Tool::Cover] {
        let mut mark = Mark::new(tool, Point(241, 266).into(), &Style::default(), 0);
        mark.straight();
        mark.drag(Point(612, 433).into(), false);
        assert!(s.board.doc.add(mark));
    }
    s.board.touch();
    s.preview_layout(screen, ToolId::Pen);
    s.press(Point(140, 154), false, 0).unwrap();
}

fn pen_point(i: usize) -> Point {
    let t = i as i32;
    Point(145 + t * 2, 230 + (t * 7 % 480 - 240).abs())
}

#[test]
fn operation_hint_and_delayed_tooltip_never_survive_pointer_exit() {
    let bounds = Area::new(0, 0, 1619, 931);
    let o = defaults();
    let (mut frame, _) = fixture(bounds);
    let (mut reference, _) = fixture(bounds);
    pattern(&mut frame);
    pattern(&mut reference);
    let mut s = selected(bounds, &o);
    let screen = Screen {
        full: bounds,
        work: bounds,
        dpi: 120,
    };
    let mut check = |s: &Scene<'_>| {
        unsafe {
            frame.render(s).unwrap();
            full(&mut reference, s);
            GdiFlush();
        }
        assert!(
            frame.back.data() == reference.back.data(),
            "回到画布或提示到期后不应留下旧提示"
        );
    };
    for id in [ToolId::Move, ToolId::Count] {
        s.preview_layout(screen, id);
        let points = s.preview_button_centers();
        check(&s);
        s.move_to(points[3]);
        check(&s);
        s.preview_tip();
        check(&s);
        s.move_to(points[5]);
        check(&s);
        s.move_to(s.preview_gap());
        check(&s);
        s.dirty = false;
        s.move_to(Point(240, 223));
        assert!(s.dirty);
        check(&s);
        s.expire_hint();
        check(&s);
    }
}

#[test]
fn processing_previews_invalidate_hover_and_restore_the_masked_selection() {
    use crate::plugins::image::Outcome;
    let bounds = Area::new(0, 0, 1383, 751);
    let crop = bounds.inset(9);
    let o = defaults();
    let (mut frame, _) = fixture(bounds);
    let (mut reference, _) = fixture(bounds);
    pattern(&mut frame);
    pattern(&mut reference);
    let mut s = selected(bounds, &o);
    s.board.doc.set_crop(Some(crop.into()));
    let ink = Style {
        color: 0x173352,
        ..Style::default()
    };
    let mut mask = Mark::new(Tool::Cover, Point(205, 135).into(), &ink, 0);
    mask.straight();
    mask.drag(Point(991, 574).into(), false);
    assert!(s.board.doc.add(mask));
    s.board.touch();
    s.preview_layout(
        Screen {
            full: bounds,
            work: bounds,
            dpi: 120,
        },
        ToolId::Move,
    );
    let center = crop.center();
    let at = (center.1 * bounds.width + center.0) as usize;
    let mut check = |frame: &mut Frame, s: &Scene<'_>| {
        reference.preview = Preview::default();
        unsafe {
            frame.render(s).unwrap();
            reference.render(s).unwrap();
            GdiFlush();
        }
        assert!(
            frame.back.data() == reference.back.data(),
            "处理预览切换应清除旧图、旧提示和旧高光"
        );
        assert_eq!(frame.sample(&s.board, center).unwrap(), ink.color);
    };
    s.move_to(Point(121, 180));
    check(&mut frame, &s);
    s.move_to(s.preview_button_centers()[3]);
    check(&mut frame, &s);
    assert!(frame.preview.toolbar.is_some());
    for (width, height, color) in [
        (crop.width, crop.height, 0xff3479cb),
        (420, 630, 0xffe9f0f5),
    ] {
        let image = Image {
            width,
            height,
            pixels: vec![color; (width * height) as usize],
        };
        s.show_processed(Outcome::Png(image), None);
        check(&mut frame, &s);
        assert!(frame.preview.toolbar.is_none());
        for p in s.preview_button_centers() {
            s.move_to(p);
            check(&mut frame, &s);
        }
    }
    s.key(VK_ESCAPE, false).unwrap();
    check(&mut frame, &s);
    assert_eq!(frame.back.data()[at] & 0xffffff, ink.color);
    assert!(frame.preview.toolbar.is_some());
    let result = frame.final_image(&s.board, crop).unwrap();
    let mut expected = frame.crop(crop).unwrap();
    assert!(s.board.render(&mut expected.pixels, crop));
    assert!(expected.pixels == result.pixels);
}

#[test]
fn hiding_a_hint_restores_only_the_current_mask_or_undo_result() {
    let bounds = Area::new(0, 0, 1503, 737);
    let (mut frame, _) = fixture(bounds);
    pattern(&mut frame);
    let o = defaults();
    let mut s = selected(bounds, &o);
    s.board.doc.set_crop(Some(bounds.inset(9).into()));
    s.preview_layout(
        Screen {
            full: bounds,
            work: bounds,
            dpi: 96,
        },
        ToolId::Move,
    );
    let button = s.preview_button_centers()[3];
    let canvas = Point(320, 240);
    s.move_to(canvas);
    unsafe {
        frame.render(&s).unwrap();
    }
    let (r, _) = frame.preview.lenses.hint.as_ref().unwrap();
    let r = *r;
    let p = r.center();
    let at = (p.1 * bounds.width + p.0) as usize;
    let original = frame.source.data()[at] & 0xffffff;
    let ink = Style {
        color: 0x224466,
        ..Style::default()
    };
    let mut mask = Mark::new(Tool::Cover, r.pos().offset(-4, -4).into(), &ink, 0);
    mask.straight();
    mask.drag(Point(r.right() + 4, r.bottom() + 4).into(), false);
    for (step, expected) in [original, ink.color, original].into_iter().enumerate() {
        if step == 1 {
            assert!(s.board.doc.add(mask.clone()));
            s.board.touch();
        } else if step == 2 {
            s.board.undo();
        }
        s.move_to(canvas);
        unsafe {
            frame.render(&s).unwrap();
        }
        for _ in 0..2 {
            s.move_to(button);
            let changed = unsafe {
                let dirty = frame.render(&s).unwrap();
                GdiFlush();
                dirty
            };
            assert!(changed.iter().any(|area| area.contains(p)));
            assert_eq!(frame.back.data()[at] & 0xffffff, expected);
            assert_eq!(frame.sample(&s.board, p).unwrap(), expected);
            s.move_to(canvas);
            unsafe {
                frame.render(&s).unwrap();
            }
        }
    }
}

#[test]
fn long_stroke_over_existing_ink_and_mask_matches_full_render_and_undo() {
    let bounds = Area::new(0, 0, 1481, 819);
    let o = defaults();
    let mut s = selected(bounds, &o);
    let crop = s.board.crop().unwrap();
    let (mut frame, _) = fixture(bounds);
    let (mut reference, _) = fixture(bounds);
    pattern(&mut frame);
    pattern(&mut reference);
    start_pen(
        &mut s,
        Screen {
            full: bounds,
            work: bounds,
            dpi: 96,
        },
    );
    let mut compare = |frame: &mut Frame, s: &Scene<'_>| {
        reference.preview = Preview::default();
        reference.layer = None;
        reference.underlay = None;
        unsafe {
            reference.render(s).unwrap();
            GdiFlush();
        }
        assert!(
            reference.back.data() == frame.back.data(),
            "长笔迹预览出现漏画或旧像素"
        );
        let mut expected = frame.crop(crop).unwrap();
        assert!(s.board.render(&mut expected.pixels, crop));
        assert!(
            expected.pixels == frame.layer.as_ref().unwrap().image.pixels,
            "长笔迹与全量合成不匹配"
        );
        expected
    };
    for i in 0..512 {
        s.move_to(pen_point(i));
        unsafe {
            frame.render(&s).unwrap();
        }
        if [0, 1, 7, 31, 63, 127, 255, 383, 511].contains(&i) {
            compare(&mut frame, &s);
        }
    }
    s.release(pen_point(511)).unwrap();
    assert_eq!(s.board.doc.marks().len(), 3);
    unsafe {
        frame.render(&s).unwrap();
    }
    let expected = compare(&mut frame, &s);
    assert!(frame.final_image(&s.board, crop).unwrap().pixels == expected.pixels);
    s.board.undo();
    unsafe {
        frame.render(&s).unwrap();
    }
    compare(&mut frame, &s);
    assert_eq!(s.board.doc.marks().len(), 2);
}

#[test]
#[ignore = "使用默认操作提示和工具提示的 4K 隐藏窗口测试"]
fn native_default_hints() {
    use super::benchmark::{cycles, measure, Counters};
    unsafe {
        let o = defaults();
        let bounds = Area::new(0, 0, 3840, 2160);
        let screen = Screen {
            full: bounds,
            work: bounds,
            dpi: 96,
        };
        let hidden = Hidden::new(bounds);
        let (mut frame, _) = fixture(bounds);
        pattern(&mut frame);
        let counters = Counters::new();
        frame.preview.lenses.device = Some(gpu::Device::open().unwrap());
        let mut s = selected(bounds, &o);
        let mut paint = |s: &Scene<'_>, drain: bool| {
            let cpu = cycles();
            let t = Instant::now();
            frame.invalidate(hidden.0);
            frame.paint(hidden.0, s).unwrap();
            GdiFlush();
            let time = t.elapsed().as_micros();
            let cpu = cycles() - cpu;
            if drain {
                frame
                    .preview
                    .lenses
                    .device
                    .as_ref()
                    .unwrap()
                    .finish()
                    .unwrap();
            }
            (time, cpu)
        };
        for (name, id) in [
            ("默认提示框选后", ToolId::Move),
            ("默认提示双层栏", ToolId::Count),
        ] {
            s.preview_layout(screen, id);
            paint(&s, true);
            let buttons = s.preview_button_centers();
            if id == ToolId::Move {
                measure("默认提示进出工具栏", &counters, 96, |i, drain| {
                    s.dirty = false;
                    s.move_to(if i % 2 == 0 {
                        buttons[3]
                    } else {
                        Point(240, 223)
                    });
                    assert!(s.dirty);
                    paint(&s, drain)
                });
            }
            measure(name, &counters, 384, |i, drain| {
                s.dirty = false;
                s.move_to(buttons[i % buttons.len()]);
                assert!(s.dirty);
                paint(&s, drain)
            });
        }
        start_pen(&mut s, screen);
        measure("已有标注连续画笔", &counters, 384, |i, drain| {
            s.dirty = false;
            s.move_to(pen_point(i));
            assert!(s.dirty);
            paint(&s, drain)
        });
        assert_eq!(IsWindowVisible(hidden.0), 0);
    }
}
