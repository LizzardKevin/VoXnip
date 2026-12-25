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
    if bytes.len() > MAX_REPLY && !matches!(kind, Kind::Selection | Kind::Palette) {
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
        Reply::Text { text } => kind != Kind::Palette && valid(text),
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
        Reply::Image { png } => {
            matches!(kind, Kind::Selection | Kind::Palette) && png.len() <= 24 * 1024 * 1024
        }
        Reply::File { text } => kind == Kind::Selection && valid(text) && !text.trim().is_empty(),
    };
    if !ok {
        return Err("failed".into());
    }
    Ok(reply)
}

#[derive(Debug)]
pub(crate) struct SelectedText {
    pub text: String,
    pub area: Region,
}

pub(crate) enum SelectionInput<'a> {
    Pixels(&'a [u8], &'a str),
    Text(SelectedText),
}

fn inside(inner: Region, outer: Region) -> bool {
    inner[0] >= outer[0]
        && inner[1] >= outer[1]
        && inner[0] + inner[2] <= outer[0] + outer[2]
        && inner[1] + inner[3] <= outer[1] + outer[3]
}

pub(crate) fn process(
    kind: Kind,
    input: SelectionInput<'_>,
    size: [i32; 2],
    cancel: &AtomicBool,
    dictionary: &[String],
    pair: Option<super::super::LanguagePair>,
) -> Result<Outcome, String> {
    if !kind.selection_action() {
        return Err("failed".into());
    }
    if matches!(input, SelectionInput::Pixels(png, _) if png.len()>MAX_RECOGNITION_PNG)
        || size[0].max(size[1]) > 16384
        || size[0] * size[1] > 16 * 1024 * 1024
    {
        return Err("imageSize".into());
    }
    if kind == Kind::Translate && !compact::installed() {
        return Err("agentRequired".into());
    }
    let mut cmd = launch(kind).map_err(|_| "unavailable")?;
    if let SelectionInput::Pixels(_, language) = &input {
        cmd.env("VOXNIP_UI_LANGUAGE", *language);
    }
    if let (Kind::Translate, Some(pair)) = (kind, pair) {
        if pair.source == pair.target {
            return Err("translationSameLanguage".into());
        }
        // Override only this process. Preserve custom provider options and the saved defaults.
        let key = "VOXNIP_PLUGIN_SETTINGS";
        let mut values = cmd
            .get_envs()
            .find(|(k, _)| *k == key)
            .and_then(|(_, v)| v)
            .and_then(|v| v.to_str())
            .and_then(|s| {
                serde_json::from_str::<serde_json::Map<String, serde_json::Value>>(s).ok()
            })
            .unwrap_or_default();
        values.insert("language".into(), pair.source.into());
        values.insert("target".into(), pair.target.into());
        cmd.env(key, serde_json::Value::Object(values).to_string());
    }
    let input = match (kind, input, pair) {
        // OCR for a mixed page must not guess a single system language. Only
        // the explicitly requested, flattened area goes to the local reader.
        (Kind::Translate, SelectionInput::Pixels(png, _), Some(direction))
            if cmd.accepts_text
                && cmd.id == "org.voxnip.translate"
                && (direction.source == "auto" || !matches!(direction.source, "zh" | "en")) =>
        {
            let text =
                compact::read_selection(png, direction.source, cancel).map_err(|e| {
                    match e.as_str() {
                        "cancelled" | "imageSize" => e,
                        _ => "readerFailed".into(),
                    }
                })?;
            SelectionInput::Text(SelectedText {
                text,
                area: [0, 0, size[0], size[1]],
            })
        }
        (_, data, _) => data,
    };
    let payload;
    let (bytes, selected) = match input {
        SelectionInput::Pixels(png, _) => (png, None),
        SelectionInput::Text(selection) => {
            if !cmd.accepts_text
                || !matches!(kind, Kind::Translate | Kind::Selection)
                || selection.text.trim().is_empty()
                || selection.text.len() > 12000
                || !contains(size, selection.area)
            {
                return Err("invalidSelection".into());
            }
            cmd.arg("--selection-text");
            payload=serde_json::to_vec(&serde_json::json!({"protocol":"selection-text/1","text":selection.text,"area":selection.area})).map_err(|_|"failed")?;
            (payload.as_slice(), Some(selection.area))
        }
    };
    let max = if matches!(kind, Kind::Selection | Kind::Palette) {
        25 * 1024 * 1024
    } else {
        MAX_REPLY
    };
    let bytes = exchange(
        cmd,
        Some(bytes),
        max,
        Some(Duration::from_secs(30)),
        Some(cancel),
        None,
    )?;
    if cancel.load(Ordering::Acquire) {
        return Err("cancelled".into());
    }
    let reply = parse(kind, &bytes, size)?;
    if let Some(bounds) = selected {
        match &reply {
            Reply::Translate { area, .. } if !inside(*area, bounds) => return Err("failed".into()),
            Reply::Redact { areas } if areas.iter().any(|a| !inside(*a, bounds)) => {
                return Err("failed".into())
            }
            _ => {}
        }
    }
    match reply {
        Reply::Text { text } => Ok(Outcome::Text(text)),
        Reply::Translate {
            text: source,
            language,
            area,
        } => {
            let text = translate(&source, &language, cancel, dictionary)?;
            Ok(Outcome::Translation { source, text, area })
        }
        Reply::Redact { areas } => Ok(Outcome::Redactions(areas)),
        Reply::Image { png } => flat_image(&STANDARD.decode(png).map_err(|_| "failed")?)
            .map(Outcome::Png)
            .ok_or_else(|| "failed".into()),
        Reply::File { text } => Ok(Outcome::File(text)),
    }
}

fn translation_error(code: &str, source: &str, language: &str) -> String {
    let han = |c: char| matches!(c, '\u{3400}'..='\u{9fff}'|'\u{f900}'..='\u{faff}');
    let kana = |c: char| matches!(c, '\u{3040}'..='\u{30ff}'|'\u{ff66}'..='\u{ff9f}');
    let hangul = |c: char| matches!(c, '\u{ac00}'..='\u{d7a3}');
    let same = match language {
        "zh" => {
            source.contains(han)
                && !source.contains(kana)
                && !source.contains(hangul)
                && !source.contains(|c: char| c.is_ascii_alphabetic())
        }
        "en" => source.contains(|c: char| c.is_ascii_alphabetic()) && source.is_ascii(),
        "ja" => source.contains(kana) && !source.contains(|c: char| c.is_ascii_alphabetic()),
        "ko" => source.contains(hangul) && !source.contains(|c: char| c.is_ascii_alphabetic()),
        _ => false,
    };
    match code {
        "unchanged" if same => "translationSameLanguage",
        "invalid" | "unchanged" => "translationUnchanged",
        "runtimeTerms" | "missing" | "unavailable" | "disabled" => "agentRequired",
        _ => "translationFailed",
    }
    .to_owned()
}

fn translate(
    source: &str,
    language: &str,
    cancel: &AtomicBool,
    dictionary: &[String],
) -> Result<String, String> {
    let text = compact::Request {
        revision: 0,
        target: "selection".into(),
        task: compact::Task::Translate,
        input: serde_json::json!({"text":source,"language":language,"terms":compact::matching_terms(source,dictionary)}),
    }
    .run_blocking(cancel)
    .map_err(|code|translation_error(&code,source,language))?;
    let letters = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    if letters(source) == letters(&text) {
        return Err(translation_error("unchanged", source, language));
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn translation_rejections_distinguish_language_and_model_problems() {
        for (source, target) in [("打开设置窗口", "zh"), ("Open settings", "en")] {
            assert_eq!(
                translation_error("unchanged", source, target),
                "translationSameLanguage"
            );
            assert_eq!(
                translation_error("timeout", source, target),
                "translationFailed"
            );
        }
        for (source, target) in [
            ("打开设置窗口", "en"),
            ("設定画面を開く", "zh"),
            ("Open settings\n保存按钮", "zh"),
        ] {
            assert_eq!(
                translation_error("unchanged", source, target),
                "translationUnchanged"
            );
            assert_eq!(
                translation_error("invalid", source, target),
                "translationUnchanged"
            );
        }
    }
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
