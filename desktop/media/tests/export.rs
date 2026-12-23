use std::{fs, path::PathBuf, process};
use voxnip_media::encode;

fn folder(name: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("VoXnip 实况-{}-{name}", process::id()));
    fs::create_dir(&folder).unwrap();
    folder
}

const TIMELINE: &str = r#"[{"start_ms":0,"end_ms":211,"box":[1,2,3,4],"text":"检查 <A> & \"B\""}]"#;

#[test]
fn odd_dimensions_with_and_without_narration() {
    let tone: Vec<i16> = (0..3200)
        .map(|n| (12000.0 * (n as f32 * std::f32::consts::TAU / 40.0).sin()) as i16)
        .collect();
    for audio in [tone.as_slice(), &[]] {
        let dir = folder("good");
        let mut times = vec![];
        encode(
            &dir,
            161,
            91,
            &[0xff123456; 161 * 91],
            211,
            audio,
            TIMELINE,
            |ms, frame| {
                assert_eq!(frame.len(), 161 * 91);
                frame.fill(0xff0000ff);
                frame[..(ms as usize + 1)].fill(0xffff0000);
                times.push(ms);
                Ok(())
            },
        )
        .unwrap();
        assert_eq!(times, [0, 50, 100, 150, 200]);
        let mp4 = fs::read(dir.join("clip.mp4")).unwrap();
        let photo = fs::read(dir.join("Motion.jpg")).unwrap();
        assert_eq!(&mp4[4..8], b"ftyp");
        assert!(mp4.windows(4).any(|v| v == b"avc1"));
        assert_eq!(mp4.windows(4).any(|v| v == b"mp4a"), !audio.is_empty());
        let jpg = photo.strip_suffix(&mp4[..]).unwrap();
        assert!(jpg.starts_with(&[0xff, 0xd8]) && jpg.ends_with(&[0xff, 0xd9]));
        let text = String::from_utf8_lossy(jpg);
        assert!(text.contains(&format!("Item:Length=\"{}\"", mp4.len())));
        assert!(text.contains("MotionPhotoPresentationTimestampUs=\"200000\""));
        assert!(text.contains("vx:Timeline=\"[") && text.contains("检查 &lt;A> &amp;"));
        fs::remove_dir_all(dir).unwrap();
    }
}

#[test]
fn interrupted_export_removes_partial_media() {
    let dir = folder("cancel");
    let result = encode(
        &dir,
        1,
        1,
        &[0xff010203],
        211,
        &[0; 3200],
        TIMELINE,
        |ms, _| {
            if ms >= 100 {
                Err("已取消".into())
            } else {
                Ok(())
            }
        },
    );
    assert_eq!(result, Err("已取消".into()));
    fs::remove_dir(dir).unwrap();
}

#[test]
fn unwinding_before_the_first_frame_leaves_no_files() {
    let dir = folder("unwind");
    let result = std::panic::catch_unwind(|| {
        encode(&dir, 1, 1, &[0], 211, &[], TIMELINE, |_, _| {
            panic!("interrupted")
        })
    });
    assert!(result.is_err());
    fs::remove_dir(dir).unwrap();
}

#[test]
fn existing_files_are_not_replaced_or_removed() {
    for name in ["Motion.jpg", "clip.mp4"] {
        let dir = folder("existing");
        let path = dir.join(name);
        fs::write(&path, b"original").unwrap();
        assert!(encode(&dir, 1, 1, &[0], 211, &[], TIMELINE, |_, _| unreachable!()).is_err());
        assert_eq!(fs::read(&path).unwrap(), b"original");
        fs::remove_file(path).unwrap();
        fs::remove_dir(dir).unwrap();
    }
}

#[test]
fn unreadable_timelines_never_start_encoding() {
    let dir = folder("invalid");
    for input in [
        String::from("{}"),
        TIMELINE.replace("211", "212"),
        TIMELINE.replace("[1,2,3,4]", "[0,1]"),
        TIMELINE.replace("检查", &"字".repeat(22_000)),
        format!(
            "[{}]",
            vec![&TIMELINE[1..TIMELINE.len() - 1]; 101].join(",")
        ),
    ] {
        assert!(encode(&dir, 1, 1, &[0], 211, &[], &input, |_, _| unreachable!()).is_err());
    }
    fs::remove_dir(dir).unwrap();
}
