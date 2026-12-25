use super::*;
use crate::markup::{Mark, Point, Style, Tool};
use std::{
    fs,
    sync::atomic::{AtomicUsize, Ordering},
};

struct Fixture(std::path::PathBuf);
impl Fixture {
    fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let path = std::env::temp_dir().join(format!(
            "voxnip-history-test-{}-{}-{}",
            std::process::id(),
            output::file_stem(),
            COUNT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
    fn archive(&self) -> Arc<Archive> {
        Arc::new(Archive::new(self.0.clone()))
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

fn image(color: u32) -> Image {
    Image {
        width: 80,
        height: 64,
        pixels: vec![color; 80 * 64],
    }
}

#[test]
fn last_fifty_survive_restart_and_stale_deletion_cannot_touch_the_replacement() {
    let dir = Fixture::new();
    let store = dir.archive();
    let ids: Vec<_> = (0..53)
        .map(|n| {
            store
                .save(&Rendered(image(0xff000000 | n)), None, None)
                .unwrap()
        })
        .collect();
    drop(store);
    let store = dir.archive();
    assert_eq!(fs::read_dir(&dir.0).unwrap().count(), 50);
    let entries = store.list().unwrap();
    assert_eq!(
        entries.iter().map(|e| e.id).collect::<Vec<_>>(),
        ids[3..].iter().copied().rev().collect::<Vec<_>>()
    );
    assert!(store.remove(ids[0]).is_err());
    assert!(store.image(ids[0], false).is_err());
    assert_eq!(
        decode(&store.image(ids[50], false).unwrap())
            .unwrap()
            .pixels[0],
        0xff000032
    );
    store.remove(ids[24]).unwrap();
    assert_eq!(store.list().unwrap().len(), 49);
    store
        .save(&Rendered(image(0xff000055)), None, None)
        .unwrap();
    assert_eq!(store.list().unwrap().len(), 50);
    assert!(store.image(ids[3], false).is_ok());
}

#[test]
fn history_defaults_to_final_only_and_only_explicit_editing_restores_hidden_pixels() {
    let dir = Fixture::new();
    let mut options = Config::default().options();
    let store = dir.archive();
    options.history = Some(store.clone());
    let original = image(0xff00aa11);
    let crop = Rect {
        x: 137,
        y: 82,
        w: 80,
        h: 64,
    };
    let mut doc = Doc::default();
    doc.fix_crop(crop);
    doc.set_caption("removed".into(), None);
    doc.set_caption("caption".into(), Some(Arc::from([9, 11, 27])));
    let mut mark = Mark::new(Tool::Cover, Point { x: 137, y: 82 }, &Style::default(), 15);
    mark.straight();
    mark.drag(Point { x: 217, y: 146 }, false);
    mark.audio = Some(Arc::from([23, 44]));
    assert!(doc.add(mark));
    let mut result = Rendered(image(0xff00aa11));
    assert!(doc.render(&mut result.0.pixels, crop, None, None));
    assert_ne!(result.pixels[0], original.pixels[0]);
    assert_eq!(options.editor.history, History::Final);
    remember(
        &options,
        &result,
        Some((&original, &doc)),
        Some(&result.png().unwrap()),
    );
    let flat = store.list().unwrap()[0].id;
    let flat_edit = store.for_edit(flat).unwrap();
    assert!(flat_edit.doc.marks().is_empty());
    assert_eq!(flat_edit.original.pixels, result.pixels);
    options.editor.history = History::Off;
    remember(&options, &result, Some((&original, &doc)), None);
    assert_eq!(store.list().unwrap().len(), 1);
    options.editor.history = History::Editable;
    remember(&options, &result, Some((&original, &doc)), None);
    let editable = store.list().unwrap()[0].id;
    let mut restored = store.for_edit(editable).unwrap();
    assert_eq!(restored.doc.caption(), "caption");
    assert!(restored.doc.caption_audio().is_none());
    assert!(restored.doc.marks()[0].audio.is_none());
    assert!(!restored.doc.can_undo());
    assert_eq!(restored.doc.marks()[0].a, Point::default());
    assert_eq!(restored.original.pixels, original.pixels);
    let mut rerendered = restored.original.pixels.clone();
    assert!(restored
        .doc
        .render(&mut rerendered, viewport(&original), None, None));
    assert_eq!(rerendered, result.pixels);
    assert!(restored.doc.remove(0));
    assert!(restored.doc.undo());
    for id in [flat, editable] {
        for thumb in [false, true] {
            assert_eq!(
                decode(&store.image(id, thumb).unwrap()).unwrap().pixels,
                result.pixels
            );
        }
    }
    let other = store
        .save(&Rendered(image(0xff123456)), None, None)
        .unwrap();
    let selected = collect_images(&store, &[other, editable]).unwrap();
    assert_eq!(decode(&selected[0]).unwrap().pixels[0], 0xff123456);
    assert_eq!(decode(&selected[1]).unwrap().pixels, result.pixels);
    assert!(collect_images(&store, &[editable, editable]).is_err());
    assert!(collect_images(&store, &[editable]).is_err());
    assert!(collect_images(&store, &[editable; 17]).is_err());
    for file in fs::read_dir(&dir.0).unwrap() {
        let bytes = fs::read(file.unwrap().path()).unwrap();
        assert!(!bytes.windows(7).any(|w| w == b"caption"));
        assert!(!bytes.windows(8).any(|w| w == b"\x89PNG\r\n\x1a\n"));
    }
}

#[test]
fn old_settings_gain_final_only_history_and_invalid_modes_are_rejected() {
    let mut data = serde_json::to_value(crate::config::editor::Editor::default()).unwrap();
    data.as_object_mut().unwrap().remove("history");
    let old: crate::config::editor::Editor = serde_json::from_value(data.clone()).unwrap();
    assert_eq!(old.history, History::Final);
    data["history"] = serde_json::json!("unsafe");
    assert!(serde_json::from_value::<crate::config::editor::Editor>(data).is_err());
}

fn annotate_again(store: &Archive, id: u64) {
    let Pin { original, doc } = store.for_edit(id).unwrap();
    assert!(doc.marks().is_empty());
    let doc = overlay::edit_test_arrow(doc);
    let mut final_image = Rendered(Image {
        pixels: original.pixels.clone(),
        ..original
    });
    assert!(doc.render(&mut final_image.0.pixels, viewport(&original), None, None));
    assert_ne!(final_image.pixels, original.pixels);
    let new_id = store
        .save(&final_image, Some((&original, &doc)), None)
        .unwrap();
    let edited = store.for_edit(new_id).unwrap();
    assert_eq!(edited.doc.marks(), doc.marks());
    assert_eq!(edited.original.pixels, original.pixels);
    let changed = overlay::edit_test_arrow(edited.doc);
    assert_eq!(changed.marks()[0].b, Point { x: 45, y: 54 });
    assert_eq!(
        decode(&store.image(id, false).unwrap()).unwrap().pixels,
        original.pixels
    );
}

#[test]
fn flat_capture_can_be_annotated_and_reopened_without_mutating_the_source() {
    let dir = Fixture::new();
    let store = dir.archive();
    let id = store
        .save(&Rendered(image(0xff000055)), None, None)
        .unwrap();
    annotate_again(&store, id);
}

#[cfg(not(feature = "acceptance"))]
#[test]
#[ignore = "Set VOXNIP_TEST_STITCH_PACKAGE to the signed package and run this test alone in a clean portable target"]
fn signed_stitch_history_edit_roundtrip() {
    let package = std::path::PathBuf::from(std::env::var_os("VOXNIP_TEST_STITCH_PACKAGE").unwrap());
    let profile = crate::portable_data().unwrap();
    // Refuse to enter any existing profile. The temporary directory is next
    // to this portable test executable, never the normal user profile.
    fs::create_dir(&profile).unwrap();
    let profile = Fixture(profile);
    let catalog = voxnip_plugin_host::Catalog::new(
        profile.0.join("plugins"),
        Some(("voxnip-release-1", plugins::PUBLIC_KEY.trim())),
        env!("CARGO_PKG_VERSION"),
    )
    .unwrap();
    let preview = catalog.inspect(&package, None).unwrap();
    assert!(preview.info.official && preview.info.signed);
    assert_eq!(preview.info.capability, "stitch");
    let info = catalog.install(&package, None, &preview.digest).unwrap();
    assert!(info.enabled && info.active);
    assert!(plugins::available(plugins::Kind::Stitch));
    let store = Archive::new(profile.0.join("History"));
    let blue = store
        .save(&Rendered(image(0xff0000ff)), None, None)
        .unwrap();
    let red = store
        .save(&Rendered(image(0xffff0000)), None, None)
        .unwrap();
    let images = collect_images(&store, &[blue, red]).unwrap();
    let row = plugins::image::combine(
        &images,
        [
            ("layout".into(), "horizontal".into()),
            ("gap".into(), "0".into()),
        ]
        .into(),
    )
    .unwrap();
    let preview = decode(&row).unwrap();
    assert_eq!((preview.width, preview.height), (160, 64));
    assert_eq!(
        (preview.pixels[0], preview.pixels[80]),
        (0xff0000ff, 0xffff0000)
    );
    assert!(plugins::image::combine(&images, [("gap".into(), "1234".into())].into()).is_err());
    let png = plugins::image::combine(&images, Default::default()).unwrap();
    let combined = Rendered(decode(&png).unwrap());
    assert_eq!((combined.width, combined.height), (80, 136));
    assert_eq!(combined.pixels[0], 0xff0000ff);
    assert_eq!(combined.pixels[80 * 65], 0xffffffff);
    assert_eq!(combined.pixels[80 * 72], 0xffff0000);
    let id = store.save(&combined, None, Some(&png)).unwrap();
    annotate_again(&store, id);
    assert_eq!(store.list().unwrap().len(), 4);
}

#[test]
fn stitch_preview_only_exports_the_current_order_and_ticket() {
    let cache = StitchPreview::default();
    *cache.0.lock().unwrap() = Some(Preview {
        ticket: "new".into(),
        ids: vec![8, 4],
        ready: None,
    });
    assert!(cache.read("new", &[8, 4]).is_err());
    cache.0.lock().unwrap().as_mut().unwrap().ready = Some(Arc::new(vec![42]));
    assert!(cache.read("new", &[4, 8]).is_err());
    assert!(cache.read("old", &[8, 4]).is_err());
    assert_eq!(cache.read("new", &[8, 4]).unwrap().as_slice(), &[42]);
}
