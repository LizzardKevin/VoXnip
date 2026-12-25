use super::{tests::fixture, *};
use crate::{
    config::{editor::Snap, Config},
    optics::{Finish, Glass},
};
use std::time::Instant;

mod benchmark;
mod interaction;

fn options() -> Options {
    let mut o = Config::default().options();
    o.editor.snap = Snap::Off;
    o.editor.hints = false;
    o.editor.tips = false;
    o.editor.magnifier = true;
    o.glass = true;
    o
}

fn pattern(frame: &mut Frame) {
    let width = frame.bounds.width as u32;
    for (index, p) in frame.source.data_mut().iter_mut().enumerate() {
        let x = index as u32 % width;
        let y = index as u32 / width;
        *p = 0xff000000 | (x & 255) << 16 | (y & 255) << 8 | ((x ^ y) & 255);
    }
    for (p, &c) in frame.shade.data_mut().iter_mut().zip(frame.source.data()) {
        *p = 0xff000000 | ((c >> 1) & 0x7f7f7f);
    }
}

#[test]
fn first_stroke_restores_only_its_old_pixels_including_nonopaque_source() {
    use crate::config::editor::{ToolId, Variant};
    let bounds = Area::new(0, 0, 1280, 720);
    let (mut frame, _) = fixture(bounds);
    pattern(&mut frame);
    for p in frame.source.data_mut() {
        *p &= 0xffffff;
    }
    let o = options();
    let p = Point(170, 160);
    let mut scene = Scene::new(null_mut(), bounds, p, &o, Doc::default(), false);
    let r = Area::new(80, 70, 1145, 610);
    scene.board.doc.set_crop(Some(r.into()));
    for id in [
        ToolId::Pen,
        ToolId::High,
        ToolId::Arrow,
        ToolId::Rect,
        ToolId::Ellipse,
    ] {
        let b = &mut scene.board;
        b.choose(id, Variant::Plain);
        b.begin(p, 0);
        for (i, q) in [
            Point(295, 245),
            Point(315, 185),
            Point(131, 116),
            Point(272, 209),
        ]
        .into_iter()
        .enumerate()
        {
            scene.board.drag(q, false);
            let changed = unsafe { frame.render(&scene).unwrap() };
            let mut reference = frame.crop(r).unwrap();
            assert!(scene.board.render(&mut reference.pixels, r));
            assert!(
                reference.pixels == frame.layer.as_ref().unwrap().image.pixels,
                "首笔局部绘制与完整成图不符 {id:?}"
            );
            if i > 0 {
                assert!(
                    changed.iter().map(|r| r.width * r.height).sum::<i32>()
                        < bounds.width * bounds.height / 2
                );
            }
        }
        scene.board.cancel();
        unsafe {
            frame.render(&scene).unwrap();
        }
    }
}

#[test]
fn retained_controls_match_full_preview_and_never_reach_export_in_all_languages() {
    use crate::overlay::screen::Screen;
    let bounds = Area::new(0, 0, 1503, 737);
    let desktop = bounds.shift(-1280, -190);
    let (mut frame, _) = fixture(bounds);
    let (mut reference, _) = fixture(bounds);
    pattern(&mut frame);
    pattern(&mut reference);
    let crop = bounds.inset(9);
    let raw = reference.crop(crop).unwrap();
    let mut o = options();
    o.editor.coordinate = true;
    for (i, language) in ["zh", "en", "ja", "ko", "fr", "es"].into_iter().enumerate() {
        o.lang = language.into();
        for (index, (dark, glass)) in [(true, true), (true, false), (false, true), (false, false)]
            .into_iter()
            .enumerate()
        {
            o.dark = dark;
            o.glass = glass;
            o.roomy = (i + index) % 2 == 0;
            let mut s = Scene::new(
                null_mut(),
                desktop,
                Point(100, 124),
                &o,
                Doc::default(),
                false,
            );
            s.board.doc.set_crop(Some(crop.into()));
            let dpi = [96, 120, 144, 192][(i + index) % 4];
            s.preview_tools(Screen {
                full: bounds,
                work: bounds.inset(15),
                dpi,
            });
            let buttons = s.preview_button_centers();
            for p in [buttons[3], buttons[7], *buttons.last().unwrap()] {
                s.move_to(p);
                unsafe {
                    frame.render(&s).unwrap();
                    full(&mut reference, &s);
                    GdiFlush();
                }
                assert!(
                    frame.back.data() == reference.back.data(),
                    "控件复用后画面不一致 {language} {dpi} glass={glass} dark={dark} {p:?}"
                );
                assert_eq!(
                    frame.sample(&s.board, p).unwrap(),
                    frame.source.data()[(p.1 * bounds.width + p.0) as usize] & 0xffffff
                );
            }
            assert!(
                frame.final_image(&s.board, crop).unwrap().pixels == raw.pixels,
                "控件不能进入成图"
            );
        }
    }
}

#[test]
fn numeric_overlay_text_matches_native_layout_and_clipping() {
    unsafe {
        let mut rendered = Surface::new(480, 128).unwrap();
        let mut reference = Surface::new(480, 128).unwrap();
        let dc = rendered.dc;
        for language in ["zh", "en", "ja", "ko", "es", "fr"] {
            let mut fonts = Fonts::default();
            for dpi in [96, 120, 144, 192] {
                let px = |v: i32| (v * dpi + 48) / 96;
                for (value, font, w, h) in [
                    ("1920 × 1048", 13, 114, 26),
                    ("RGB  128  95  135", 12, 156, 18),
                    ("HSL  273°  52%  88%", 12, 156, 18),
                    ("#417875  ·  C", 14, 132, 26),
                    ("24", 13, 34, 24),
                    ("3840 × 2160   (-1920, -104)", 13, 80, 26),
                ] {
                    let area = Area::new(5, 3, px(w), px(h));
                    let mut palette = Palette::new(rendered.data_mut(), 480, 128);
                    palette.label(area, value, px(font), 0xf3f7fb);
                    fonts.finish(dc, palette.into_labels(), language);
                    let face = fonts
                        .faces
                        .iter()
                        .rev()
                        .find(|f| f.size == px(font))
                        .unwrap();
                    let old = SelectObject(reference.dc, face.font);
                    SetBkMode(reference.dc, TRANSPARENT as i32);
                    SetTextColor(reference.dc, color(0xf3f7fb));
                    let text = value.encode_utf16().collect::<Vec<_>>();
                    DrawTextW(
                        reference.dc,
                        text.as_ptr(),
                        text.len() as i32,
                        &mut area.rect(),
                        DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_NOPREFIX | DT_END_ELLIPSIS,
                    );
                    SelectObject(reference.dc, old);
                    GdiFlush();
                    assert!(
                        rendered.data() == reference.data(),
                        "数值绘制与原生排版不符 {language} {dpi} {value}"
                    );
                    rendered.data_mut().fill(0);
                    reference.data_mut().fill(0);
                }
            }
        }
    }
}

#[test]
fn moving_over_constant_colour_then_a_mask_refreshes_every_control() {
    use crate::markup::{Mark, Style, Tool};
    use crate::overlay::screen::Screen;
    let bounds = Area::new(0, 0, 1860, 920);
    let (mut frame, _) = fixture(bounds);
    let (mut reference, _) = fixture(bounds);
    let o = options();
    let mut s = Scene::new(null_mut(), bounds, Point(76, 81), &o, Doc::default(), false);
    s.board.doc.set_crop(Some(bounds.into()));
    let mut mask = Mark::new(Tool::Cover, Point(301, 184).into(), &Style::default(), 0);
    mask.straight();
    mask.drag(Point(1064, 791).into(), false);
    assert!(s.board.doc.add(mask));
    s.board.touch();
    s.preview_tools(Screen {
        full: bounds,
        work: bounds,
        dpi: 96,
    });
    let grip = s.preview_button_centers()[0];
    s.press(grip, false, 0).unwrap();
    for p in [
        grip,
        grip.offset(-42, 0),
        grip.offset(-76, 0),
        Point(731, 609),
        Point(457, 530),
        Point(304, 480),
        Point(325, 480),
    ] {
        s.move_to(p);
        reference.preview = Preview::default();
        unsafe {
            frame.render(&s).unwrap();
            reference.render(&s).unwrap();
            GdiFlush();
        }
        assert!(
            frame.back.data() == reference.back.data(),
            "移动玻璃后不能保留旧背景或遮挡前的像素"
        );
    }
    s.release(Point(325, 480)).unwrap();
    assert_eq!(
        frame.sample(&s.board, Point(660, 503)).unwrap(),
        Style::default().color & 0xffffff
    );
}

#[test]
fn pointer_reflection_is_local_and_has_no_idle_timer_or_solid_work() {
    use crate::overlay::screen::Screen;
    let bounds = Area::new(0, 0, 1480, 840);
    let (mut frame, _) = fixture(bounds);
    pattern(&mut frame);
    for (glass, motion) in [(true, true), (true, false), (false, true)] {
        let mut o = options();
        o.glass = glass;
        o.editor.motion = motion;
        let mut s = Scene::new(null_mut(), bounds, Point(40, 40), &o, Doc::default(), false);
        s.board.doc.set_crop(Some(bounds.into()));
        s.preview_tools(Screen {
            full: bounds,
            work: bounds,
            dpi: 96,
        });
        let button = s.preview_button_centers()[4];
        let start = button.offset(-10, 0);
        s.move_to(start);
        unsafe {
            frame.render(&s).unwrap();
            GdiFlush();
        }
        let before = frame.back.data().to_vec();
        s.dirty = false;
        s.move_to(start);
        assert!(!s.dirty);
        s.move_to(button.offset(10, 0));
        assert_eq!(s.dirty, glass && motion);
        unsafe {
            frame.render(&s).unwrap();
            GdiFlush();
        }
        let mut changed = 0;
        for (i, (a, b)) in before.iter().zip(frame.back.data()).enumerate() {
            if a != b {
                let x = i as i32 % bounds.width;
                let y = i as i32 / bounds.width;
                assert!(button.close(Point(x, y), 24));
                changed += 1;
            }
        }
        assert_eq!(changed > 0, glass && motion);
        s.dirty = false;
        s.move_to(button.offset(10, 0));
        assert!(!s.dirty);
        assert!(s.next_wake(Instant::now()).is_none());
    }
}

#[test]
fn hovering_only_updates_affected_buttons_but_redactions_force_a_fresh_backdrop() {
    use crate::markup::{Mark, Style, Tool};
    use crate::overlay::screen::Screen;
    let bounds = Area::new(0, 0, 1679, 832);
    let (mut frame, _) = fixture(bounds);
    let (mut reference, _) = fixture(bounds);
    pattern(&mut frame);
    pattern(&mut reference);
    let mut o = options();
    for dpi in [96, 120, 144, 192] {
        o.dark = dpi == 96 || dpi == 144;
        let mut s = Scene::new(
            null_mut(),
            bounds,
            Point(120, 240),
            &o,
            Doc::default(),
            false,
        );
        s.board.doc.set_crop(Some(bounds.into()));
        s.preview_tools(Screen {
            full: bounds,
            work: bounds,
            dpi,
        });
        let buttons = s.preview_button_centers();
        let mut compare = |s: &Scene<'_>| {
            reference.preview = Preview::default();
            let dirty = unsafe { frame.render(s).unwrap() };
            unsafe {
                reference.render(s).unwrap();
                GdiFlush();
            }
            assert!(
                frame.back.data() == reference.back.data(),
                "悬停更新时应保留完整预览，DPI={dpi}，指针={:?}",
                s.sample_point()
            );
            dirty.iter().map(|r| r.width * r.height).sum::<i32>()
        };
        compare(&s);
        for &p in buttons.iter().chain(buttons.iter().rev()).step_by(3) {
            s.move_to(p);
            assert!(compare(&s) < bounds.width * bounds.height / 12);
        }
        let mut cover = Mark::new(Tool::Cover, Point(90, 515).into(), &Style::default(), 0);
        cover.straight();
        cover.drag(Point(1620, 830).into(), false);
        assert!(s.board.doc.add(cover));
        s.board.touch();
        assert!(compare(&s) >= bounds.width * bounds.height);
        s.move_to(buttons[2]);
        compare(&s);
        s.board.undo();
        compare(&s);
        s.move_to(Point(100, 130));
        compare(&s);
    }
}

#[test]
fn partial_refresh_matches_full_after_move_resize_redact_and_undo() {
    use crate::markup::{Mark, Style, Tool};
    let bounds = Area::new(0, 0, 1399, 749);
    let (mut frame, _) = fixture(bounds);
    let (mut reference, _) = fixture(bounds);
    pattern(&mut frame);
    pattern(&mut reference);
    let mut o = options();
    for glass in [false, true] {
        o.glass = glass;
        let p = Point(87, 81);
        let mut scene = Scene::new(null_mut(), bounds, p, &o, Doc::default(), false);
        let mut compare = |s: &Scene<'_>| {
            reference.preview = Preview::default();
            let dirty = unsafe { frame.render(s).unwrap() };
            unsafe {
                reference.render(s).unwrap();
                GdiFlush();
            }
            assert!(
                frame.back.data() == reference.back.data(),
                "局部刷新和全量绘制不一致"
            );
            dirty.iter().map(|r| r.width * r.height).sum::<i32>()
        };
        compare(&scene);
        scene.move_to(Point(113, 105));
        assert!(compare(&scene) < bounds.width * bounds.height / 2);
        scene.press(p, false, 0).unwrap();
        for pos in [Point(1311, 703), Point(1315, 705), Point(740, 421)] {
            scene.move_to(pos);
            compare(&scene);
        }
        scene.release(Point(740, 421)).unwrap();
        compare(&scene);
        let mut mark = Mark::new(Tool::Cover, Point(93, 131).into(), &Style::default(), 0);
        mark.straight();
        mark.drag(Point(509, 350).into(), false);
        assert!(scene.board.doc.add(mark));
        scene.board.touch();
        compare(&scene);
        scene.board.undo();
        compare(&scene);
    }
}

struct Hidden(HWND);
impl Drop for Hidden {
    fn drop(&mut self) {
        unsafe {
            DestroyWindow(self.0);
        }
    }
}
impl Hidden {
    unsafe fn new(bounds: Area) -> Self {
        let window = Hidden(CreateWindowExW(
            WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW,
            w!("STATIC"),
            w!(""),
            WS_POPUP,
            0,
            0,
            bounds.width,
            bounds.height,
            null_mut(),
            null_mut(),
            GetModuleHandleW(null_mut()),
            null_mut(),
        ));
        assert!(!window.0.is_null());
        window
    }
}

#[test]
#[ignore = "需要支持 Direct3D 11 的显卡，绘制到独立位图"]
fn gpu_lenses_and_native_present_retain_every_pixel_between_dirty_frames() {
    use crate::markup::{Mark, Style, Tool};
    unsafe {
        let bounds = Area::new(0, 0, 1313, 711);
        let (mut frame, _) = fixture(bounds);
        pattern(&mut frame);
        frame.preview.lenses.device = Some(gpu::Device::open().unwrap());
        let o = options();
        let p = Point(30, 60);
        let mut scene = Scene::new(null_mut(), bounds, p, &o, Doc::default(), false);
        let visible = Surface::new(bounds.width, bounds.height).unwrap();
        let mut check = |scene: &Scene<'_>| {
            let changed = frame.render(scene).unwrap();
            frame.present(visible.dc, &changed).unwrap();
            GdiFlush();
            assert!(frame.preview.lenses.device.is_some(), "显卡预览意外回退");
            let rendered = visible.data();
            let mismatch = rendered
                .iter()
                .zip(frame.back.data())
                .position(|(a, b)| (a ^ b) & 0xffffff != 0);
            assert_eq!(mismatch, None, "显卡预览中的旧像素没有全部更新");
        };
        check(&scene);
        scene.press(p, false, 0).unwrap();
        for pos in [
            Point(622, 417),
            Point(622, 415),
            Point(550, 302),
            Point(1055, 548),
        ] {
            scene.move_to(pos);
            check(&scene);
        }
        scene.release(Point(1055, 548)).unwrap();
        check(&scene);
        let mut mark = Mark::new(Tool::Cover, Point(94, 120).into(), &Style::default(), 0);
        mark.straight();
        mark.drag(Point(675, 350).into(), false);
        assert!(scene.board.doc.add(mark));
        scene.board.touch();
        check(&scene);
        assert!(scene.open_ring(Point(200, 243)));
        check(&scene);
        scene.close_ring(None).unwrap();
        check(&scene);
        scene.board.undo();
        check(&scene);
    }
}

#[test]
#[ignore = "需要支持 Direct3D 11 的显卡"]
fn physical_gpu_matches_reference_glass() {
    let mut device = unsafe { gpu::Device::open().unwrap() };
    let mut max_error = 0;
    for (w, h) in [(423, 47), (61, 26), (1057, 83), (317, 37)] {
        let rect = Area::new(0, 0, w, h);
        let (mut frame, _) = fixture(rect);
        pattern(&mut frame);
        if w == 317 {
            // Distinct high-frequency colours after a larger patch expose
            // both stale scratch padding and interpolation errors.
            for (i, p) in frame.source.data_mut().iter_mut().enumerate() {
                *p = 0xff00_0000 | (i as u32).wrapping_mul(0x7348_97c5);
            }
        }
        for dark in [true, false] {
            for scale in [1., 1.25, 1.5, 2.] {
                let glass = Glass { dark, scale };
                let mut cpu = frame.source.data().to_vec();
                let mut accelerated = cpu.clone();
                glass.paint(&mut cpu, w as usize, rect.into(), 16., Finish::Panel);
                device.glass(&mut accelerated, rect, 16, &glass).unwrap();
                for (a, b) in cpu.iter().zip(accelerated) {
                    for (x, y) in a.to_be_bytes().into_iter().zip(b.to_be_bytes()) {
                        max_error = max_error.max(x.abs_diff(y));
                    }
                }
            }
        }
    }
    eprintln!("显卡玻璃与原绘制的最大单通道差值 {max_error}/255");
    assert!(max_error <= 2);
}

// The old preview path: repaint the entire desktop and recalculate every lens.
unsafe fn full(frame: &mut Frame, scene: &Scene<'_>) {
    GdiFlush();
    let w = frame.bounds.width;
    let stage = frame.back.data_mut();
    stage.copy_from_slice(frame.shade.data());
    if let Some(r) = scene.current_crop() {
        restore(stage, w, frame.source.data(), frame.bounds, r);
    }
    let mut palette = Palette::new(stage, w, frame.bounds.height);
    scene.draw(&mut palette, |p| {
        visible_pixel(frame.source.data(), frame.bounds, None, p)
    });
    let labels = palette.labels;
    SetBkMode(frame.back.dc, TRANSPARENT as i32);
    for label in labels {
        draw_label(frame.back.dc, label, &scene.options.lang);
    }
}

#[test]
#[ignore = "本机显卡与计时验收，使用生成的 4K 图案"]
fn benchmark_4k_preview() {
    unsafe {
        let bounds = Area::new(0, 0, 3840, 2160);
        let (mut frame, _) = fixture(bounds);
        pattern(&mut frame);
        let (mut reference, _) = fixture(bounds);
        pattern(&mut reference);
        let o = options();
        let p = Point(164, 163);
        let mut scene = Scene::new(null_mut(), bounds, p, &o, Doc::default(), false);
        let mut device = gpu::Device::open().unwrap();
        let panel = Area::new(0, 0, 1216, 64);
        let glass = Glass {
            scale: 1.5,
            dark: true,
        };
        for accelerated in [false, true] {
            let mut samples = vec![];
            for _ in 0..32 {
                let mut data =
                    frame.source.data()[..(panel.width * panel.height) as usize].to_vec();
                let t = Instant::now();
                if accelerated {
                    device.glass(&mut data, panel, 24, &glass).unwrap();
                } else {
                    glass.paint(
                        &mut data,
                        panel.width as usize,
                        panel.into(),
                        24.,
                        Finish::Panel,
                    );
                }
                samples.push(t.elapsed().as_micros());
                std::hint::black_box(data);
            }
            samples.sort_unstable();
            eprintln!(
                "1216×64 玻璃 显卡={accelerated} 中位={}μs p95={}μs",
                samples[16], samples[30]
            );
        }
        frame.preview.lenses.device = Some(device);
        scene.press(p, false, 0).unwrap();
        for mode in ["框选", "工具栏悬停"] {
            let buttons = if mode == "工具栏悬停" {
                scene.release(Point(1950, 1100)).unwrap();
                let buttons = scene.preview_button_centers();
                assert!(buttons.len() >= 2);
                Some(buttons)
            } else {
                None
            };
            let mut before = vec![];
            let mut after = vec![];
            let mut touched = 0;
            for i in 0..42 {
                let pos = buttons.as_ref().map_or_else(
                    || Point(1840 + i * 3, 1070 + i),
                    |items| items[i as usize % items.len()],
                );
                scene.dirty = false;
                scene.move_to(pos);
                assert!(scene.dirty, "计时必须对应有实际变化的帧");
                let t = Instant::now();
                full(&mut reference, &scene);
                GdiFlush();
                let old = t.elapsed().as_micros();
                let t = Instant::now();
                let changed = frame.render(&scene).unwrap();
                GdiFlush();
                if i >= 2 {
                    after.push(t.elapsed().as_micros());
                    before.push(old);
                    touched += changed.iter().map(|r| r.width * r.height).sum::<i32>();
                }
            }
            before.sort_unstable();
            after.sort_unstable();
            eprintln!(
                "{mode} 40 帧，原始中位/p95={}/{}μs，优化后={}/{}μs，刷新面积平均 {:.2}%",
                before[20],
                before[37],
                after[20],
                after[37],
                touched as f64 * 100. / (40 * 3840 * 2160) as f64
            );
        }
    }
}
