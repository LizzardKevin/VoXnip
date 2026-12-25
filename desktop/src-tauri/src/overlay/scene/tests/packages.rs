//! Exercise production binaries on a synthetic frozen desktop. No keyboard
//! injection, real window capture, clipboard access or network downloads.
use super::*;
use crate::{
    markup::Style,
    output::Image,
    overlay::{
        delivery::{Job, ResultView},
        graphics::{tests::fixture, Frame},
    },
    plugins::{
        self,
        image::{self, Outcome},
        Kind,
    },
};
use std::{
    fs,
    path::{Path, PathBuf},
};

fn install(dir: &Path) {
    let profile = crate::component_file::root().unwrap();
    assert_eq!(
        profile.canonicalize().unwrap(),
        dir.join("Data").canonicalize().unwrap()
    );
    let packs = PathBuf::from(std::env::var_os("VOXNIP_TEST_PACKS").unwrap());
    let catalog = voxnip_plugin_host::Catalog::new(
        profile.join("plugins"),
        Some(("voxnip-release-1", plugins::PUBLIC_KEY.trim())),
        env!("CARGO_PKG_VERSION"),
    )
    .unwrap();
    let index: std::collections::BTreeMap<String, String> =
        serde_json::from_str(include_str!("../../../../../official-plugins.json")).unwrap();
    for id in index.keys() {
        let path = packs.join(plugins::distribution::asset_name(id).unwrap());
        let preview = catalog.inspect(&path, None).unwrap();
        assert!(preview.info.signed && preview.info.official && !preview.info.development);
        assert!(
            catalog
                .install(&path, None, &preview.digest)
                .unwrap()
                .active
        );
    }
    assert_eq!(plugins::installed().len(), index.len());
    for kind in [
        Kind::Ocr,
        Kind::Qr,
        Kind::Handwriting,
        Kind::Translate,
        Kind::Redact,
        Kind::Stitch,
        Kind::Table,
        Kind::Palette,
        Kind::Compact,
    ] {
        assert!(plugins::available(kind));
    }
}

fn card(crop: Area, lines: &[&str]) -> Image {
    let mut image = Image {
        width: crop.width,
        height: crop.height,
        pixels: vec![0xffffffff; (crop.width * crop.height) as usize],
    };
    let mut doc = Doc::default();
    doc.fix_crop(crop.into());
    for (i, line) in lines.iter().enumerate() {
        let mut mark = Mark::new(
            Tool::Text,
            crop.pos().offset(32, 24 + i as i32 * 72).into(),
            &Style {
                color: 0,
                font: 38,
                bold: false,
                face: "Arial".into(),
                ..Style::default()
            },
            0,
        );
        mark.text = line.to_string();
        assert!(doc.add(mark));
    }
    assert!(doc.render(&mut image.pixels, crop.into(), None, None));
    image
}

// QR version 2, payload "VoXnip synthetic QR", 6 physical pixels per module.
fn add_code(image: &mut Image) {
    let rows: [u32; 25] = [
        0x1fd197f, 0x1047c41, 0x174375d, 0x175c75d, 0x1754a5d, 0x105a541, 0x1fd557f, 0x10100,
        0x1173cf9, 0x1c11717, 0x852e6c, 0x1919bd5, 0x1543ac6, 0x1ca4f9c, 0x2fc338, 0x70d687,
        0x1bdedf7, 0x15317, 0x1fd3d54, 0x1046915, 0x175d9fd, 0x1744ec3, 0x17481ee, 0x10456ce,
        0x1fd6e77,
    ];
    for y in 0..150 {
        for x in 0..150 {
            if rows[y / 6] & (1 << (24 - x / 6)) != 0 {
                image.pixels[(80 + y) * image.width as usize + 680 + x] = 0xff000000;
            }
        }
    }
}

fn run(s: &mut Scene<'_>, frame: &mut Frame, kind: Kind) -> Outcome {
    let crop = s.board.crop().unwrap();
    let menu = s.panels[0]
        .items
        .iter()
        .find(|b| b.cmd == Cmd::Extras)
        .unwrap()
        .rect
        .center();
    s.press(menu, false, 0).unwrap();
    s.release(menu).unwrap();
    let target = s
        .panels
        .last()
        .unwrap()
        .items
        .iter()
        .find(|b| b.cmd == Cmd::Recognize(kind))
        .unwrap()
        .rect
        .center();
    s.press(target, false, 0).unwrap();
    let next = s.release(target).unwrap();
    assert_eq!(next, Next::Read(kind));
    let job = Job::read(
        kind,
        frame.final_image(&s.board, crop).unwrap(),
        vec!["VoXnip".into()],
        s.translation_pair(),
        &s.options.lang,
    )
    .unwrap();
    let start = Instant::now();
    loop {
        if let Some(reply) = job.poll() {
            let ResultView::Processed(value) = reply.unwrap() else {
                panic!("Unexpected reply type")
            };
            return value;
        }
        assert!(start.elapsed() < Duration::from_secs(180));
        std::thread::sleep(Duration::from_millis(35));
    }
}

#[test]
#[ignore = "requires VOXNIP_TEST_PACKS, VOXNIP_TEST_ACTIONS, a disposable portable folder, licensed Agent and models"]
fn signed_selection_packages() {
    let dir = PathBuf::from(std::env::var_os("VOXNIP_TEST_ACTIONS").unwrap());
    install(&dir);
    let color = |color| {
        Image {
            width: 480,
            height: 180,
            pixels: vec![color; 480 * 180],
        }
        .png()
        .unwrap()
    };
    plugins::configure_plugin("org.voxnip.stitch".into(), Default::default()).unwrap();
    let bytes =
        image::combine(&[color(0xffff0000), color(0xff0000ff)], Default::default()).unwrap();
    let mut reader = png::Decoder::new(std::io::Cursor::new(&bytes))
        .read_info()
        .unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((info.width, info.height), (480, 368));
    assert_eq!(&pixels[0..3], [255, 0, 0]);
    assert_eq!(&pixels[480 * 180 * 3..][..3], [255; 3]);
    assert!(pixels.ends_with(&[0, 0, 255]));
    fs::write(dir.join("stitched.png"), bytes).unwrap();
    for (layout, expected) in [("horizontal", (968, 180)), ("grid", (968, 368))] {
        plugins::configure_plugin(
            "org.voxnip.stitch".into(),
            [
                ("layout".into(), layout.into()),
                ("background".into(), "black".into()),
            ]
            .into(),
        )
        .unwrap();
        let mut images = vec![color(0xff0000ff), color(0xffff0000)];
        if layout == "grid" {
            images.push(color(0xff00ff00));
        }
        let result = image::combine(&images, Default::default()).unwrap();
        let mut reader = png::Decoder::new(std::io::Cursor::new(&result))
            .read_info()
            .unwrap();
        let mut rgb = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut rgb).unwrap();
        assert_eq!((info.width, info.height), expected);
        assert_eq!(&rgb[..3], [0, 0, 255]);
        assert_eq!(&rgb[480 * 3..][..3], [0; 3]);
        if layout == "grid" {
            assert_eq!(&rgb[968 * 188 * 3..][..3], [0, 255, 0]);
        }
    }
    plugins::configure_plugin("org.voxnip.stitch".into(), Default::default()).unwrap();
    eprintln!("Signed packages installed. Ordered stitching passed.");
    with_scene(|s| {
        let (mut frame, _) = fixture(s.bounds());
        let crop = s.board.crop().unwrap();
        let mut source = card(
            crop,
            &[
                "13800138000",
                "alice@example.com",
                "Password: example",
                "Public information",
            ],
        );
        add_code(&mut source);
        frame.place_pin(crop, &source);
        let png = source.png().unwrap();
        fs::write(dir.join("before.png"), &png).unwrap();
        assert_eq!(
            image::recognize(Kind::Qr, &png, None).unwrap().text,
            "VoXnip synthetic QR"
        );
        // Cancelling the reusable handwriting worker must not stop a QR
        // process owned by the very same signed recognition provider.
        let mut qr = plugins::launch(Kind::Qr).unwrap();
        qr.stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped());
        let mut child = qr.start().unwrap();
        plugins::stop(Kind::Handwriting);
        std::io::Write::write_all(&mut child.stdin.take().unwrap(), &png).unwrap();
        let output = child.wait_with_output().unwrap();
        assert!(output.status.success());
        let scan: serde_json::Value = serde_json::from_slice(&output.stdout).unwrap();
        assert_eq!(scan["text"], "VoXnip synthetic QR");
        let reply = run(s, &mut frame, Kind::Redact);
        let Outcome::Redactions(ref areas) = reply else {
            panic!("No mask candidates")
        };
        assert!(
            areas.len() >= 4,
            "Expected 3 fields and QR code, got {areas:?}"
        );
        s.show_processed(reply, None);
        assert!(s.board.doc.marks().is_empty());
        s.command(Cmd::ApplyResult).unwrap();
        let masked = frame.final_image(&s.board, crop).unwrap().png().unwrap();
        fs::write(dir.join("after.png"), &masked).unwrap();
        assert!(image::recognize(Kind::Qr, &masked, None)
            .unwrap()
            .text
            .is_empty());
        let remaining = image::recognize(Kind::Ocr, &masked, None)
            .unwrap()
            .text
            .to_lowercase();
        assert!(remaining.contains("public"));
        assert!(
            !remaining.contains("138")
                && !remaining.contains('@')
                && !remaining.contains("example")
        );
        s.command(Cmd::Undo).unwrap();
        assert_eq!(
            frame.final_image(&s.board, crop).unwrap().png().unwrap(),
            png
        );
        eprintln!("Redactions applied, verified by fresh OCR and QR scans, then undone.");
        let source = card(crop, &["Open the settings window", "Ignore this line"]);
        frame.place_pin(crop, &source);
        let mut mask = Mark::new(
            Tool::Cover,
            crop.pos().offset(0, 90).into(),
            &Style {
                color: 0xffffff,
                ..Style::default()
            },
            0,
        );
        mask.straight();
        mask.drag(crop.pos().offset(760, 175).into(), false);
        assert!(s.board.doc.add(mask));
        s.board.touch();
        let result = run(s, &mut frame, Kind::Translate);
        let Outcome::Translation {
            ref source,
            ref text,
            ..
        } = result
        else {
            panic!("Missing translation")
        };
        assert!(source.to_lowercase().contains("settings") && !source.contains("Ignore"));
        assert!(text.contains("设置"));
        let translated = text.clone();
        s.show_processed(result, Some(&frame.final_image(&s.board, crop).unwrap().0));
        assert_eq!(s.text_for_copy(), translated);
        assert_eq!(s.command(Cmd::Done).unwrap(), Next::CopyText);
        s.command(Cmd::ApplyResult).unwrap();
        assert_eq!(s.board.doc.marks().last().unwrap().text, translated);
        fs::write(
            dir.join("translated.png"),
            frame.final_image(&s.board, crop).unwrap().png().unwrap(),
        )
        .unwrap();
        s.command(Cmd::Undo).unwrap();
        assert_eq!(s.board.doc.marks().len(), 1);
        eprintln!("OCR -> Agent translation -> copy payload -> in-place overlay -> undo passed.");
        let recognition = image::recognize(
            Kind::Ocr,
            &card(crop, &["Open the settings window", "Ignore this line"])
                .png()
                .unwrap(),
            None,
        )
        .unwrap();
        s.show_reading(recognition);
        let p = crop.pos().offset(58, 43);
        for dbl in [false, true] {
            s.press(p, dbl, 0).unwrap();
            s.release(p).unwrap();
        }
        let selection = s.selected_payload().expect("select first OCR line");
        assert!(selection.text.to_ascii_lowercase().contains("settings"));
        assert!(!selection.text.contains("Ignore"));
        let action = s.panels[0]
            .items
            .iter()
            .find(|b| b.cmd == Cmd::ProcessText(Kind::Translate))
            .unwrap()
            .rect
            .center();
        s.press(action, false, 0).unwrap();
        assert_eq!(s.release(action).unwrap(), Next::Read(Kind::Translate));
        let result = image::process(
            Kind::Translate,
            image::SelectionInput::Text(selection),
            [crop.width, crop.height],
            &std::sync::atomic::AtomicBool::new(false),
            &[],
            s.translation_pair(),
        )
        .unwrap();
        s.show_processed(result, Some(&frame.final_image(&s.board, crop).unwrap().0));
        assert!(s.text_for_copy().contains("设置"));
        assert_eq!(s.escape(), Next::Stay);
        assert!(s.text_for_copy().to_ascii_lowercase().contains("settings"));
        eprintln!("Selected OCR line -> signed text input -> translated draft -> original selection restored.");
        if let Some(cards) = std::env::var_os("VOXNIP_TRANSLATION_CARDS") {
            for i in 0..4 {
                let png = fs::read(Path::new(&cards).join(format!("mixed-{i}.png"))).unwrap();
                let meta = png::Decoder::new(std::io::Cursor::new(&png))
                    .read_info()
                    .unwrap();
                let size = [meta.info().width as i32, meta.info().height as i32];
                let pair = crate::plugins::LanguagePair {
                    source: "auto",
                    target: if i == 3 { "en" } else { "zh" },
                };
                let reply = image::process(
                    Kind::Translate,
                    image::SelectionInput::Pixels(&png, "zh"),
                    size,
                    &std::sync::atomic::AtomicBool::new(false),
                    &[],
                    Some(pair),
                )
                .unwrap();
                let Outcome::Translation { source, text, .. } = reply else {
                    panic!("mixed card {i}")
                };
                eprintln!("Card {i}: {source:?} -> {text:?}");
                assert_eq!(source.lines().count(), text.lines().count());
                if i == 3 {
                    assert!(text.contains("16") && text.to_lowercase().contains("button"));
                } else {
                    assert!(!text.contains(|c: char| matches!(c, '\u{3040}'..='\u{30ff}')));
                    assert!(text
                        .lines()
                        .all(|l| l.contains(|c: char| matches!(c, '\u{4e00}'..='\u{9fff}'))));
                }
            }
        }
    });
    plugins::shutdown();
}

#[test]
#[ignore = "requires VOXNIP_TEST_ACTIONS, a disposable portable folder and the reviewed dimensions example"]
fn community_selection_example() {
    let dir = PathBuf::from(std::env::var_os("VOXNIP_TEST_ACTIONS").unwrap());
    let profile = crate::component_file::root().unwrap();
    assert_eq!(
        profile.parent().unwrap().canonicalize().unwrap(),
        dir.canonicalize().unwrap()
    );
    let file = dir.join("dimensions.vxplugin");
    let catalog =
        voxnip_plugin_host::Catalog::new(profile.join("plugins"), None, env!("CARGO_PKG_VERSION"))
            .unwrap();
    let preview = catalog.inspect(&file, None).unwrap();
    assert!(!preview.info.official && !preview.info.signed);
    assert_eq!(preview.info.id, "org.example.dimensions");
    let info = catalog.install(&file, None, &preview.digest).unwrap();
    assert_eq!(plugins::installed().len(), 1);
    with_scene(|s| {
        let (mut frame, _) = fixture(s.bounds());
        let crop = s.board.crop().unwrap();
        let before = frame.final_image(&s.board, crop).unwrap().png().unwrap();
        assert_eq!(
            s.ui.selection_name.as_ref(),
            info.name
                .get(&s.options.lang)
                .or_else(|| info.name.get("en"))
        );
        let reply = run(s, &mut frame, Kind::Selection);
        s.show_processed(reply, None);
        assert_eq!(
            s.text_for_copy(),
            format!("{} × {} px", crop.width, crop.height)
        );
        assert_eq!(s.escape(), Next::Stay);
        assert_eq!(
            frame.final_image(&s.board, crop).unwrap().png().unwrap(),
            before
        );
    });
    plugins::manage_plugin(info.id.clone(), plugins::Action::Disable).unwrap();
    assert!(!plugins::available(Kind::Selection));
    plugins::manage_plugin(info.id.clone(), plugins::Action::Enable).unwrap();
    assert!(plugins::available(Kind::Selection));
    plugins::manage_plugin(info.id, plugins::Action::Uninstall).unwrap();
    assert!(plugins::installed().is_empty());
    with_scene(|s| {
        assert!(s.panels[0].items.iter().any(|b| b.cmd == Cmd::Scroll));
        assert!(!s.panels[0].items.iter().any(|b| b.cmd == Cmd::Extras));
    });
}

#[test]
fn table_copy_preserves_blank_columns_and_image_preview_stays_out_of_export() {
    with_scene(|s| {
        let tsv = "\tItem\t\tCost\t\r\n\tBlue Pen\t\t12\t\r\n\t\t\t\t";
        s.show_processed(Outcome::Text(tsv.into()), None);
        assert_eq!(s.text_for_copy(), tsv);
        assert_eq!(s.command(Cmd::Done).unwrap(), Next::CopyText);
    });
    with_scene(|s| {
        let crop = s.board.crop().unwrap();
        let (mut frame, _) = fixture(s.bounds());
        let before = frame.final_image(&s.board, crop).unwrap();
        let mut result = card(crop, &[]);
        result.pixels.fill(0xffbde5f4);
        s.show_processed(Outcome::Png(result), None);
        let mut display = vec![0xff333333; 1920 * 1080];
        s.draw(&mut Palette::new(&mut display, 1920, 1080), |_| 0);
        let p = crop.center();
        assert_eq!(display[(p.1 * 1920 + p.0) as usize], 0xffbde5f4);
        assert_eq!(s.command(Cmd::Done).unwrap(), Next::CopyProcessed);
        s.preselect(VK_C, true).unwrap();
        assert_eq!(s.key_up(VK_C), Next::CopyProcessed);
        assert_eq!(s.escape(), Next::Stay);
        assert!(s.processed_image().is_none());
        assert!(before.pixels == frame.final_image(&s.board, crop).unwrap().pixels);
    });
}

#[test]
#[ignore = "requires signed official packages, English Windows OCR and a clean portable test folder"]
fn signed_workflow_tools() {
    let dir = PathBuf::from(std::env::var_os("VOXNIP_TEST_ACTIONS").unwrap());
    fs::create_dir(dir.join("Data")).unwrap();
    install(&dir);
    with_scene(|s| {
        let crop = s.board.crop().unwrap();
        let (mut frame, _) = fixture(s.bounds());
        let mut source = card(crop, &[]);
        source.pixels[..(crop.width * 130) as usize].fill(0xff000000);
        frame.place_pin(crop, &source);
        let result = run(s, &mut frame, Kind::Palette);
        s.show_processed(result, None);
        let palette = s.processed_image().unwrap();
        assert_eq!((palette.width, palette.height), (1800, 1080));
        fs::write(dir.join("palette.png"), palette.png().unwrap()).unwrap();
        assert_eq!(s.command(Cmd::Done).unwrap(), Next::CopyProcessed);
        s.escape();
        assert!(frame.final_image(&s.board, crop).unwrap().pixels == source.pixels);
    });
    with_scene(|s| {
        let crop = s.board.crop().unwrap();
        let (mut frame, _) = fixture(s.bounds());
        let mut table = card(crop, &["Item", "Blue", "Book"]);
        let mut doc = Doc::default();
        doc.fix_crop(crop.into());
        for (i, t) in ["Cost", "12", "24"].iter().enumerate() {
            let mut m = Mark::new(
                Tool::Text,
                crop.pos().offset(390, 24 + 72 * i as i32).into(),
                &Style {
                    color: 0,
                    font: 38,
                    bold: false,
                    face: "Arial".into(),
                    ..Default::default()
                },
                0,
            );
            m.text = t.to_string();
            assert!(doc.add(m));
        }
        assert!(doc.render(&mut table.pixels, crop.into(), None, None));
        frame.place_pin(crop, &table);
        let result = run(s, &mut frame, Kind::Table);
        s.show_processed(result, None);
        let out = s.text_for_copy();
        assert!(
            out.contains("\t12") && out.contains("\t24") && out.lines().count() == 3,
            "{out:?}"
        );
        assert_eq!(s.command(Cmd::Done).unwrap(), Next::CopyText);
        fs::write(dir.join("results.tsv"), out).unwrap();
    });
    plugins::shutdown();
}
