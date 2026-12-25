//! Same test on both revisions. Never use the former full-desktop repaint
//! as the baseline. The HWND stays hidden and receives no input or focus.
use super::*;
use crate::overlay::screen::Screen;
use windows_sys::Win32::System::{
    Performance::*, Threading::GetCurrentThread, WindowsProgramming::QueryThreadCycleTime,
};

pub(super) struct Counters {
    query: PDH_HQUERY,
    gpu: PDH_HCOUNTER,
}

impl Drop for Counters {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

impl Counters {
    pub(super) unsafe fn new() -> Self {
        let mut query = null_mut();
        assert_eq!(PdhOpenQueryA(std::ptr::null(), 0, &mut query), 0);
        let mut gpu = null_mut();
        let path = c"\\GPU Engine(*)\\Running Time";
        assert_eq!(
            PdhAddEnglishCounterA(query, path.as_ptr().cast(), 0, &mut gpu),
            0
        );
        Self { query, gpu }
    }

    // Sum GPU engine active time, not elapsed time between submissions.
    // Do not count other processes or DWM. Windows reports 100 ns units.
    unsafe fn engine_ticks(&self) -> i64 {
        let filter = format!("pid_{}_", std::process::id());
        assert_eq!(PdhCollectQueryData(self.query), 0);
        let (mut bytes, mut count) = (0, 0);
        assert_eq!(
            PdhGetRawCounterArrayA(self.gpu, &mut bytes, &mut count, null_mut()),
            PDH_MORE_DATA
        );
        let n = (bytes as usize).div_ceil(size_of::<PDH_RAW_COUNTER_ITEM_A>());
        let mut records = vec![PDH_RAW_COUNTER_ITEM_A::default(); n];
        assert_eq!(
            PdhGetRawCounterArrayA(self.gpu, &mut bytes, &mut count, records.as_mut_ptr()),
            0
        );
        let mut sum = 0;
        let mut matched = false;
        for item in &records[..count as usize] {
            let name = std::ffi::CStr::from_ptr(item.szName.cast());
            if name.to_bytes().starts_with(filter.as_bytes()) {
                matched = true;
                sum += item.RawValue.FirstValue;
            }
        }
        assert!(matched, "系统计数器未提供本进程的显卡运行时间");
        sum
    }
}

pub(super) unsafe fn cycles() -> u64 {
    let mut result = 0;
    assert_ne!(QueryThreadCycleTime(GetCurrentThread(), &mut result), 0);
    result
}

pub(super) unsafe fn measure(
    name: &str,
    counters: &Counters,
    count: usize,
    mut sample: impl FnMut(usize, bool) -> (u128, u64),
) {
    let warmup = 12;
    for i in 0..warmup {
        sample(i, i + 1 == warmup);
    }
    let mut times = Vec::with_capacity(count);
    let mut cpu = 0;
    let start = counters.engine_ticks();
    for i in warmup..warmup + count {
        let (us, cost) = sample(i, i + 1 == warmup + count);
        times.push(us);
        cpu += cost;
    }
    let busy = counters.engine_ticks() - start;
    times.sort_unstable();
    eprintln!(
        "{name} n={count} p50={}μs p95={}μs cycles={} gpu={:.2}μs/frame",
        times[count / 2],
        times[(95 * count).div_ceil(100) - 1],
        cpu / count as u64,
        busy as f64 / 10. / count as f64,
    );
}

#[test]
#[ignore = "4K 预览本机验收，需 Direct3D 11 与 Windows 显卡计数器，单线程运行"]
fn native_preview_cost() {
    use crate::markup::{Mark, Style, Tool};
    unsafe {
        let bounds = Area::new(0, 0, 3840, 2160);
        let hidden = Hidden::new(bounds);
        let (mut frame, _) = fixture(bounds);
        pattern(&mut frame);
        let mut o = options();
        o.lang = "zh".into();
        o.dark = true;
        let counters = Counters::new();
        frame.preview.lenses.device = Some(gpu::Device::open().unwrap());
        let panel = Area::new(0, 0, 1216, 64);
        let glass = Glass {
            dark: true,
            scale: 1.5,
        };
        let mut data = vec![0; (panel.width * panel.height) as usize];
        for gpu in [false, true] {
            let name = if gpu {
                "单片显卡"
            } else {
                "单片处理器"
            };
            measure(name, &counters, if gpu { 512 } else { 32 }, |i, _| {
                let n = data.len();
                data.copy_from_slice(&frame.source.data()[i..i + n]);
                let cpu = cycles();
                let t = Instant::now();
                if gpu {
                    frame
                        .preview
                        .lenses
                        .device
                        .as_mut()
                        .unwrap()
                        .glass(&mut data, panel, 24, &glass)
                        .unwrap();
                } else {
                    glass.paint(
                        &mut data,
                        panel.width as usize,
                        panel.into(),
                        24.,
                        Finish::Panel,
                    );
                }
                std::hint::black_box(&data);
                (t.elapsed().as_micros(), cycles() - cpu)
            });
        }
        let p = Point(164, 163);
        let mut s = Scene::new(null_mut(), bounds, p, &o, Doc::default(), false);
        let mut bench = |name: &str, s: &mut Scene<'_>, position: &dyn Fn(usize) -> Point| {
            measure(name, &counters, 384, |i, drain| {
                s.dirty = false;
                s.move_to(position(i));
                assert!(s.dirty, "每一帧都要有可见变化");
                let cpu = cycles();
                let t = Instant::now();
                frame.invalidate(hidden.0);
                frame.paint(hidden.0, s).unwrap();
                GdiFlush();
                let elapsed = t.elapsed().as_micros();
                let cost = cycles() - cpu;
                let device = frame.preview.lenses.device.as_ref().expect("显卡意外回退");
                if drain {
                    device.finish().unwrap();
                }
                (elapsed, cost)
            });
        };
        s.press(p, false, 0).unwrap();
        bench("连续框选", &mut s, &|i| {
            Point(1790 + i as i32, 956 + (i / 3) as i32)
        });
        s.release(Point(2140, 1124)).unwrap();
        for dpi in [96, 144] {
            s.preview_tools(Screen {
                full: bounds,
                work: bounds,
                dpi,
            });
            let buttons = s.preview_button_centers();
            assert!(buttons.len() > 12);
            bench(&format!("双层工具栏悬停 {dpi}"), &mut s, &|i| {
                buttons[i % buttons.len()]
            });
        }
        let mut mark = Mark::new(Tool::Cover, Point(400, 340).into(), &Style::default(), 0);
        mark.straight();
        mark.drag(Point(1840, 955).into(), false);
        assert!(s.board.doc.add(mark));
        s.board.touch();
        s.preview_tools(Screen {
            full: bounds,
            work: bounds,
            dpi: 96,
        });
        let buttons = s.preview_button_centers();
        bench("已有遮挡时悬停", &mut s, &|i| {
            buttons[i % buttons.len()]
        });
        let grip = buttons[0];
        s.press(grip, false, 0).unwrap();
        bench("拖动工具栏经过遮挡", &mut s, &|i| {
            grip.offset(-(i as i32), -246)
        });
        assert_eq!(IsWindowVisible(hidden.0), 0);

        // Windows can clip away a BitBlt to a hidden window. Also time real
        // pixel transfers to an independent DIB using the production presenter.
        s.release(grip.offset(-395, -246)).unwrap();
        let visible = Surface::new(bounds.width, bounds.height).unwrap();
        for dpi in [96, 144] {
            s.preview_tools(Screen {
                full: bounds,
                work: bounds,
                dpi,
            });
            let buttons = s.preview_button_centers();
            s.move_to(Point(0, 0));
            frame.render(&s).unwrap();
            frame.present(visible.dc, &[bounds]).unwrap();
            GdiFlush();
            measure(
                &format!("独立位图悬停 {dpi}"),
                &counters,
                384,
                |i, drain| {
                    s.dirty = false;
                    s.move_to(buttons[i % buttons.len()]);
                    assert!(s.dirty);
                    let cpu = cycles();
                    let t = Instant::now();
                    let changed = frame.render(&s).unwrap();
                    frame.present(visible.dc, &changed).unwrap();
                    GdiFlush();
                    let elapsed = t.elapsed().as_micros();
                    let cost = cycles() - cpu;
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
                    (elapsed, cost)
                },
            );
            assert!(
                frame
                    .back
                    .data()
                    .iter()
                    .zip(visible.data())
                    .all(|(a, b)| (a ^ b) & 0xffffff == 0),
                "局部更新与实际位图不一致"
            );
        }
    }
}

#[test]
#[ignore = "取用原型雪山图输出原生工具栏样张，需 Direct3D 11 和 VOXNIP_PREVIEW_PROOFS 目录"]
fn native_preview_proofs() {
    use std::{fs, io::BufReader, path::PathBuf};
    let output = PathBuf::from(std::env::var_os("VOXNIP_PREVIEW_PROOFS").unwrap());
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let file = fs::File::open(dir.join("../../prototype/alps.png")).unwrap();
    let mut reader = png::Decoder::new(BufReader::new(file)).read_info().unwrap();
    let info = reader.info();
    assert_eq!(info.color_type, png::ColorType::Rgb);
    let bounds = Area::new(0, 0, info.width as i32, info.height as i32);
    let (mut frame, _) = fixture(bounds);
    for line in frame
        .source
        .data_mut()
        .chunks_exact_mut(bounds.width as usize)
    {
        let row = reader.next_row().unwrap().unwrap();
        for (dst, rgb) in line.iter_mut().zip(row.data().as_chunks::<3>().0) {
            *dst = u32::from_be_bytes([255, rgb[0], rgb[1], rgb[2]]);
        }
    }
    frame.shade.data_mut().copy_from_slice(frame.source.data());
    frame.preview.lenses.device = Some(unsafe { gpu::Device::open().unwrap() });
    let mut o = options();
    o.lang = "zh".into();
    for dark in [true, false] {
        o.dark = dark;
        o.accent = if dark { 0xbfaaff } else { 0xf9a080 };
        for dpi in [96, 120, 144, 192] {
            let screen = Screen {
                full: bounds,
                work: bounds,
                dpi,
            };
            let mut s = Scene::new(
                null_mut(),
                bounds,
                Point(100, 100),
                &o,
                Doc::default(),
                false,
            );
            let crop = Area::new(40, 78, 1560, 348);
            s.board.doc.set_crop(Some(crop.into()));
            s.preview_tools(screen);
            let buttons = s.preview_button_centers();
            s.move_to(buttons[4]);
            unsafe {
                frame.render(&s).unwrap();
                GdiFlush();
            }
            let image = crop_image(
                frame.back.data(),
                bounds.width as usize,
                Area::new(0, crop.bottom() + 1, bounds.width, screen.px(112)),
            );
            let name = if dark { "dark" } else { "light" };
            fs::write(
                output.join(format!("{name}-{dpi}.png")),
                image.png().unwrap(),
            )
            .unwrap();
        }
    }
}
