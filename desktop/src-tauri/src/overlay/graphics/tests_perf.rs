use super::{tests::fixture, *};
use crate::{
    config::{editor::Snap, Config},
    optics::{Finish, Glass},
};
use std::time::Instant;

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

#[test]
#[ignore = "需要支持 Direct3D 11 的显卡及隐藏窗口"]
fn gpu_present_retains_every_pixel_between_dirty_frames() {
    use crate::markup::{Mark, Style, Tool};
    struct Hidden(HWND);
    impl Drop for Hidden {
        fn drop(&mut self) {
            unsafe {
                DestroyWindow(self.0);
            }
        }
    }
    unsafe {
        let bounds = Area::new(0, 0, 1313, 711);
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
        let (mut frame, _) = fixture(bounds);
        pattern(&mut frame);
        frame.preview.lenses.device = Some(gpu::Device::open().unwrap());
        let o = options();
        let p = Point(30, 60);
        let mut scene = Scene::new(null_mut(), bounds, p, &o, Doc::default(), false);
        let mut check = |scene: &Scene<'_>| {
            frame.invalidate(window.0);
            frame.paint(window.0, scene).unwrap();
            let device = frame
                .preview
                .lenses
                .device
                .as_ref()
                .expect("显卡预览意外回退");
            let rendered = device.readback(bounds).unwrap();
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
        assert_eq!(IsWindowVisible(window.0), 0);
    }
}

#[test]
#[ignore = "需要支持 Direct3D 11 的显卡"]
fn physical_gpu_matches_reference_glass() {
    let mut device = unsafe { gpu::Device::open().unwrap() };
    let mut max_error = 0;
    for (w, h) in [(423, 47), (61, 26), (1057, 83)] {
        let rect = Area::new(0, 0, w, h);
        let (mut frame, _) = fixture(rect);
        pattern(&mut frame);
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
