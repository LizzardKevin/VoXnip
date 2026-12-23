// Compiled only inside the throwaway copy as overlay::scene::workflow.
use super::*;
use crate::{
    config::Config,
    markup::replay::Replay,
    overlay::{delivery::Bundle, graphics::Frame},
    paste::Destination,
};
use std::{fs, path::Path, ptr::null_mut, sync::atomic::AtomicBool};

fn button(s: &Scene, cmd: Cmd) -> Point {
    s.panels[0]
        .items
        .iter()
        .find(|i| i.cmd == cmd)
        .unwrap()
        .rect
        .center()
}

fn glide(a: Point, b: Point, count: usize) -> impl Iterator<Item = Point> {
    (1..=count).map(move |i| {
        let t = i as f64 / count as f64;
        let ease = t * t * (3.0 - 2.0 * t);
        let part = |x, y| (x as f64 + ease * (y - x) as f64).round() as i32;
        Point(part(a.0, b.0), part(a.1, b.1))
    })
}

#[test]
fn workflow_offscreen() {
    let work = std::env::var("VX_DEMO").unwrap();
    let work = Path::new(&work);
    let cfg = Config::load(&work.join("settings.json")).unwrap();
    assert_eq!(cfg.editor.order[0], ToolId::Pen);
    let desktop = Area::new(0, 0, 1000, 600);
    for (name, dest) in [
        ("capture", Destination::Chat),
        ("draft", Destination::Assistant),
        ("tools", Destination::Ordinary),
    ] {
        let custom = name == "tools";
        let assistant = name == "draft";
        let mut options = if custom {
            cfg.options()
        } else {
            Config::default().options()
        };
        options.editor.snap = crate::config::editor::Snap::Off;
        if !custom {
            options.editor.ink = 1;
        }
        options.editor.hints = false;
        options.lang = "en".into();
        let path = work.join(name);
        fs::copy(
            work.join(if assistant {
                "assistant.bgra"
            } else {
                "chat.bgra"
            }),
            work.join("page.bgra"),
        )
        .unwrap();
        let mut frame = unsafe { Frame::freeze(desktop, &options).unwrap() };
        let origin = Point(170, 56);
        let mut scene = Scene::new(null_mut(), desktop, origin, &options, Doc::default(), false);
        scene.set_destination(Some(dest));
        let mut frames = Vec::new();
        let mut take = |s: &Scene, ms: usize, cursor: &str| {
            let id = frames.len();
            frame.write_demo(s, &path.join(format!("native{id}.png")));
            frames.push((
                format!("native{id}.png"),
                ms,
                cursor.to_string(),
                s.pointer.0,
                s.pointer.1,
            ));
        };
        let mut travel = |s: &mut Scene, p, n, cursor: &str| {
            for point in glide(s.pointer, p, n) {
                s.move_to(point);
                take(s, 60, cursor);
            }
        };
        let end = Point(830, 430);
        scene.press(origin, false, 0).unwrap();
        if name == "capture" {
            travel(&mut scene, end, 15, "cross");
        }
        scene.release(end).unwrap();
        let crop = scene.board.crop().unwrap();
        assert_eq!((crop.width, crop.height), (660, 374));
        let tool = if custom { ToolId::Pen } else { ToolId::Arrow };
        let p = button(&scene, Cmd::Choose(tool));
        if !assistant {
            travel(&mut scene, p, 10, "arrow");
        }
        scene.move_to(p);
        scene.press(p, false, 0).unwrap();
        scene.release(p).unwrap();
        assert_eq!(scene.board.tools.id, tool);
        if custom {
            assert_eq!(scene.board.tools.variant(tool), Variant::Voice);
            scene.tip = true;
            take(&scene, 1850, "none");
        } else {
            let (start, stop) = if assistant {
                (Point(265, 228), Point(371, 148))
            } else {
                (Point(352, 96), Point(472, 91))
            };
            if !assistant {
                travel(&mut scene, start, 7, "arrow");
            }
            scene.press(start, false, 0).unwrap();
            if !assistant {
                travel(&mut scene, stop, 12, "cross");
            }
            drop(travel);
            scene.release(stop).unwrap();
            assert_eq!(scene.board.doc.marks().len(), 1);
            assert_eq!(scene.board.doc.marks()[0].tool, Tool::Arrow);
            if assistant {
                scene.board.doc.set_caption(
                    "Let the red scarf trail a little farther back.".into(),
                    None,
                );
                scene.command(Cmd::Review).unwrap();
                scene.move_to(Point(823, 364));
                take(&scene, 1700, "none");
                assert_eq!(scene.escape(), Next::Stay);
            }
            let done = button(&scene, Cmd::Done);
            take(&scene, 880, "none");
            for point in glide(scene.pointer, done, 10) {
                scene.move_to(point);
                take(&scene, 60, "arrow");
            }
            scene.press(done, false, 0).unwrap();
            take(&scene, 320, "click");
            assert_eq!(scene.release(done).unwrap(), Next::Done);
        }
        drop(take);
        fs::write(
            path.join("native.json"),
            serde_json::to_vec(&frames).unwrap(),
        )
        .unwrap();
        if custom {
            continue;
        }
        let cover = frame.final_image(&scene.board, crop).unwrap();
        fs::write(path.join("screen.png"), cover.png().unwrap()).unwrap();
        if assistant {
            let movie =
                Replay::new(&scene.board.doc, frame.crop(crop).unwrap(), cover, false).unwrap();
            assert!(movie.sound.is_empty());
            let mut bundle =
                Bundle::create(movie, &path, true, true, &AtomicBool::new(false)).unwrap();
            bundle.keep();
            let [png, mp4] = bundle.attachments();
            assert_eq!(
                fs::read(png).unwrap(),
                fs::read(path.join("screen.png")).unwrap()
            );
            fs::copy(mp4, path.join("clip.mp4")).unwrap();
            fs::write(path.join("notes.txt"), &bundle.draft).unwrap();
            assert_eq!(bundle.draft, scene.board.doc.caption());
        }
    }
}
