//! One-way, user-initiated selection processing. No destination, argument
//! template, unflattened layer, or shell command is part of this protocol.
use super::*;
use crate::compact;
use base64::{engine::general_purpose::STANDARD, Engine};
use std::sync::atomic::{AtomicBool, Ordering};

type Region = [i32; 4];
pub(crate) enum Outcome {
    Text(String),
    Translation {
        source: String,
        text: String,
        area: Region,
    },
    Redactions(Vec<Region>),
    Png(Image),
    File(String),
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
enum Reply {
    Text {
        text: String,
    },
    Translate {
        text: String,
        language: String,
        area: Region,
    },
    Redact {
        areas: Vec<Region>,
    },
    Image {
        png: String,
    },
    File {
        text: String,
    },
}

fn contains([w, h]: [i32; 2], [x, y, width, height]: Region) -> bool {
    x >= 0
        && y >= 0
        && width > 0
        && height > 0
        && width <= w
        && height <= h
        && x <= w - width
        && y <= h - height
}

fn parse(kind: Kind, bytes: &[u8], size: [i32; 2]) -> Result<Reply, String> {
    if bytes.len() > MAX_REPLY && kind != Kind::Selection {
        return Err("failed".into());
    }
    let line = bytes.strip_suffix(b"\n").unwrap_or(bytes);
    if line.contains(&b'\n') {
        return Err("failed".into());
    }
    let reply: Reply = serde_json::from_slice(line).map_err(|_| {
        if line == br#"{"error":"unavailable"}"# {
            "unavailable"
        } else {
            "failed"
        }
    })?;
    let valid = |text: &str| {
        text.len() <= MAX_REPLY
            && !text.contains(|c: char| c.is_control() && !matches!(c, '\r' | '\n' | '\t'))
    };
    let ok = match &reply {
        Reply::Text { text } => valid(text),
        Reply::Translate {
            text,
            language,
            area,
        } => {
            kind == Kind::Translate
                && valid(text)
                && !text.trim().is_empty()
                && text.len() <= 12000
                && matches!(language.as_str(), "zh" | "en" | "ja" | "ko" | "fr" | "es")
                && contains(size, *area)
        }
        Reply::Redact { areas } => {
            matches!(kind, Kind::Redact | Kind::Selection)
                && areas.len() <= 256
                && areas.iter().all(|&a| contains(size, a))
        }
        Reply::Image { png } => kind == Kind::Selection && png.len() <= 24 * 1024 * 1024,
        Reply::File { text } => kind == Kind::Selection && valid(text) && !text.trim().is_empty(),
    };
    if !ok {
        return Err("failed".into());
    }
    Ok(reply)
}

pub(crate) fn process(
    kind: Kind,
    png: &[u8],
    size: [i32; 2],
    cancel: &AtomicBool,
    dictionary: &[String],
) -> Result<Outcome, String> {
    if !matches!(kind, Kind::Selection | Kind::Redact | Kind::Translate) {
        return Err("failed".into());
    }
    if png.len() > MAX_RECOGNITION_PNG
        || size[0].max(size[1]) > 16384
        || size[0] * size[1] > 16 * 1024 * 1024
    {
        return Err("imageSize".into());
    }
    if kind == Kind::Translate && !compact::installed() {
        return Err("agentRequired".into());
    }
    let cmd = launch(kind).map_err(|_| "unavailable")?;
    let max = if kind == Kind::Selection {
        25 * 1024 * 1024
    } else {
        MAX_REPLY
    };
    let bytes = exchange(
        cmd,
        Some(png),
        max,
        Some(Duration::from_secs(30)),
        Some(cancel),
        None,
    )?;
    if cancel.load(Ordering::Acquire) {
        return Err("cancelled".into());
    }
    match parse(kind, &bytes, size)? {
        Reply::Text { text } => Ok(Outcome::Text(text)),
        Reply::Translate {
            text: source,
            language,
            area,
        } => {
            let text = compact::Request {
                revision: 0,
                target: "selection".into(),
                task: compact::Task::Translate,
                input: serde_json::json!({"text":source,"language":language,"terms":compact::matching_terms(&source,dictionary)}),
            }
            .run_blocking(cancel)
            .map_err(|_| "translationFailed")?;
            Ok(Outcome::Translation { source, text, area })
        }
        Reply::Redact { areas } => Ok(Outcome::Redactions(areas)),
        Reply::Image { png } => flat_image(&STANDARD.decode(png).map_err(|_| "failed")?)
            .map(Outcome::Png)
            .ok_or_else(|| "failed".into()),
        Reply::File { text } => Ok(Outcome::File(text)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn permissions_are_exhaustive_and_boxes_cannot_escape_the_crop() {
        for data in [
            r#"{"type":"redact","areas":[[0,0,0,3]]}"#,
            r#"{"type":"redact","areas":[[-1,0,3,3]]}"#,
            r#"{"type":"redact","areas":[[2147483647,0,5,3]]}"#,
            r#"{"type":"redact","areas":[[0,0,3,6]]}"#,
            r#"{"type":"file","path":"C:/tmp.exe","text":"hello"}"#,
            r#"{"type":"translate","text":"Hi","language":"zh","area":[0,0,3,3]}"#,
            r#"{"type":"text","text":"hello","send":true}"#,
        ] {
            assert!(
                parse(Kind::Selection, data.as_bytes(), [5, 5]).is_err(),
                "{data}"
            );
        }
        let data = br#"{"type":"redact","areas":[[0,0,5,5]]}"#;
        assert!(parse(Kind::Redact, data, [5, 5]).is_ok());
        assert!(parse(Kind::Translate, data, [5, 5]).is_err());
        let data = br#"{"type":"translate","text":"Hi","language":"zh","area":[0,0,3,3]}"#;
        assert!(parse(Kind::Translate, data, [5, 5]).is_ok());
        assert!(parse(Kind::Redact, data, [5, 5]).is_err());
    }
}
