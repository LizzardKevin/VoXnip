use super::*;
use std::io::Cursor;

fn colored() -> Image {
    Image {
        width: 2,
        height: 2,
        pixels: vec![0xffdb1234, 0xffeca145, 0xff16ac69, 0xff7243fe],
    }
}

#[test]
fn clipboard_dib_keeps_orientation_color_and_exact_bounds() {
    let image = colored();
    let mut bits = [0; 4];
    image.write_bottom_up(&mut bits);
    assert_eq!(bits, [0xff16ac69, 0xff7243fe, 0xffdb1234, 0xffeca145]);
}

#[test]
fn png_round_trip_is_the_exact_flattened_image() {
    let image = colored();
    let bytes = image.png().unwrap();
    let mut reader = png::Decoder::new(Cursor::new(&bytes)).read_info().unwrap();
    let mut pixels = vec![0; reader.output_buffer_size().unwrap()];
    let frame = reader.next_frame(&mut pixels).unwrap();
    assert_eq!((frame.width, frame.height), (2, 2));
    assert_eq!(frame.color_type, png::ColorType::Rgb);
    assert_eq!(
        &pixels[..frame.buffer_size()],
        &[219, 18, 52, 236, 161, 69, 22, 172, 105, 114, 67, 254]
    );
    assert!(reader.info().utf8_text.is_empty());
    let mut changed = image;
    changed.pixels[0] = 0xff001122;
    assert_ne!(bytes, changed.png().unwrap());
}

#[test]
fn simultaneous_save_keeps_identical_bytes_and_never_replaces_a_file() {
    let tmp = std::env::temp_dir().join(format!("VoXnip-output-{}", std::process::id()));
    let first = colored().png().unwrap();
    let saved = save_new(&tmp, "VoXnip_2026", &first).unwrap();
    let next = save_new(&tmp, "VoXnip_2026", b"new").unwrap();
    assert_ne!(saved, next);
    assert_eq!(fs::read(&saved).unwrap(), first);
    assert_eq!(fs::read(&next).unwrap(), b"new");
    fs::remove_file(next).unwrap();
    fs::remove_file(saved).unwrap();
    fs::remove_dir(tmp).unwrap();
}

#[test]
fn new_clipboard_data_always_wins() {
    assert!(ours_to_replace(12, 12));
    assert!(!ours_to_replace(12, 13));
    assert!(!ours_to_replace(1, 0));
    assert!(!ours_to_replace(0, 0));
}

struct Folder(bool);
impl PngReceiver for Folder {
    type Output = Vec<u8>;
    fn receive(&self, png: &[u8]) -> Result<Vec<u8>, String> {
        if self.0 {
            Ok(png.to_vec())
        } else {
            Err("目录不可用".into())
        }
    }
}

#[test]
fn unavailable_folder_blocks_only_manual_save_and_preserves_the_image() {
    let image = Rendered(colored());
    let offline = Folder(false);
    assert!(matches!(
        image.finish(std::ptr::null_mut(), None, Some(&offline)),
        Err(e) if e == "目录不可用"
    ));
    let png = image.png().unwrap();
    let copied = deliver(png.clone(), Some(&offline), Some(5), |bytes, expected| {
        assert_eq!(expected, 5);
        assert_eq!(bytes, png);
        Ok(Some(6))
    })
    .unwrap();
    assert_eq!(copied.sequence, Some(6));
    assert_eq!(copied.png, png);
    assert!(copied.delivered.is_none() && copied.copy_error.is_none());
}

#[test]
fn file_receipt_survives_a_busy_or_changed_clipboard() {
    let png = colored().png().unwrap();
    for failure in [None, Some("占用中".to_owned())] {
        let saved = deliver(png.clone(), Some(&Folder(true)), Some(5), |_, _| {
            failure.clone().map_or(Ok(None), Err)
        })
        .unwrap();
        assert_eq!(saved.delivered.as_ref(), Some(&png));
        assert_eq!(saved.copy_error, failure);
        assert!(saved.sequence.is_none());
    }
    assert!(matches!(
        deliver(png, None::<&Folder>, Some(5), |_, _| Err("占用中".into())),
        Err(e) if e == "占用中"
    ));
}
