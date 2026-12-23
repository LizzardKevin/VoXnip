//! The host owns document and request identity. The Agent only sees the
//! supplied text, never a process handle, desktop image or destination.
mod engine;
mod model;
#[path = "../../../plugins/qwen/src/compact/quantities.rs"]
mod quantities;
mod runtime_terms;
use crate::plugins;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, AtomicU64, Ordering},
    Arc,
};
use tauri::ipc::Channel;

pub const AGENT: &str = "org.voxnip.qwen";
static NEXT: AtomicU64 = AtomicU64::new(1);

#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    pub compact: bool,
    pub correct: bool,
    pub language: String,
    pub min_font: i32,
    pub keep_warm: bool,
    pub cpu_only: bool,
}

pub fn settings(p: &voxnip_plugin_host::Info) -> Option<Settings> {
    if !p.official_agent() {
        return None;
    }
    let value = &p.settings_values;
    Some(Settings {
        cpu_only: value.get("cpuOnly")?.as_bool()?,
        keep_warm: value.get("keepWarm")?.as_bool()?,
        compact: value.get("compact")?.as_bool()?,
        correct: value.get("correct")?.as_bool()?,
        language: value.get("language")?.as_str()?.to_owned(),
        min_font: value
            .get("minFont")?
            .as_str()?
            .parse::<i32>()
            .ok()?
            .clamp(8, 96),
    })
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum ModelAction {
    AcceptRuntime,
    Status,
    Test,
    Download,
    Cancel,
}

struct Cancel(Arc<AtomicBool>);
impl Drop for Cancel {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Release);
    }
}

pub fn permitted() -> bool {
    runtime_terms::accepted()
}

pub fn matching_terms<'a>(source: &str, terms: &'a [String]) -> Vec<&'a str> {
    let source = source.to_lowercase();
    let mut seen = std::collections::HashSet::new();
    terms
        .iter()
        .filter(|line| {
            let forms: Vec<_> = line
                .split(['=', '|'])
                .map(|s| s.trim().to_lowercase())
                .collect();
            if forms.iter().any(|form| seen.contains(form)) {
                return false;
            }
            let relevant = forms.iter().any(|s| !s.is_empty() && source.contains(s));
            seen.extend(forms);
            relevant
        })
        .take(64)
        .map(String::as_str)
        .collect()
}

pub fn installed() -> bool {
    plugins::agent().is_some()
        && permitted()
        && model::paths().is_ok_and(|(text, vision)| text.is_file() && vision.is_file())
}

pub fn reset_engine() {
    engine::reset();
}
pub fn stop() {
    engine::reset();
    model::release();
}

#[tauri::command]
pub async fn model_action(
    window: tauri::WebviewWindow,
    id: String,
    op: ModelAction,
    events: Channel<model::Progress>,
) -> Result<(), String> {
    if window.label() != "settings" || id != AGENT || plugins::agent().is_none() {
        return Err("unavailable".into());
    }
    match op {
        ModelAction::AcceptRuntime => {
            runtime_terms::accept().map_err(|_| "termsStorage")?;
            model::status(&events).await
        }
        ModelAction::Cancel => {
            model::cancel();
            Ok(())
        }
        _ if !permitted() => {
            if matches!(op, ModelAction::Status) && model::local_files() {
                return Err("runtimeLocal".into());
            }
            return Err("runtimeTerms".into());
        }
        ModelAction::Status => model::status(&events).await,
        ModelAction::Test => return test_compact().await,
        ModelAction::Download => model::download(&events).await,
    }
    .map_err(str::to_owned)
}
async fn test_compact() -> Result<(), String> {
    let settings = plugins::agent().ok_or("unavailable")?;
    if !settings.compact {
        return Err("disabled".into());
    }
    let text = "嗯，我想说的是，请把左边这个按钮往右移动 10px，别改颜色。";
    let output = Request {
        target: "diagnostic".into(),
        revision: 0,
        task: Task::Shorten,
        input: json!({"text":text}),
    }
    .run()
    .await?;
    if output.contains("10px") && output.contains("右") && output.contains("颜色") {
        Ok(())
    } else {
        Err("unchanged".into())
    }
}

pub async fn ready() -> bool {
    if !permitted() {
        return false;
    }
    tauri::async_runtime::spawn_blocking(|| model::check().is_ok())
        .await
        .unwrap_or(false)
}

pub fn describe(png: Vec<u8>, language: &str, cancel: &AtomicBool) -> Result<String, String> {
    selection("describeSelection", &png, language, cancel)
}

pub fn read_selection(png: &[u8], language: &str, cancel: &AtomicBool) -> Result<String, String> {
    selection("readSelection", png, language, cancel)
}

fn selection(op: &str, png: &[u8], language: &str, cancel: &AtomicBool) -> Result<String, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    if png.len() > 12 * 1024 * 1024 {
        return Err("imageSize".into());
    }
    let id = format!("v{}", NEXT.fetch_add(1, Ordering::Relaxed));
    let reply = engine::run(
        json!({"op":op,"requestId":id,"target":"selection",
        "input":{"image":STANDARD.encode(png),"language":language}}),
        true,
        cancel,
    )?;
    if reply["requestId"] != id || reply["target"] != "selection" {
        return Err("changed".into());
    }
    let text = reply["text"].as_str().ok_or("failed")?.trim();
    if text.is_empty() || text.len() > 12000 || text.contains('\0') {
        return Err("failed".into());
    }
    Ok(text.to_owned())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Task {
    Shorten,
    Correct,
    Translate,
    Fit,
    Draft,
}

pub struct Request {
    pub revision: u64,
    pub target: String,
    pub task: Task,
    pub input: Value,
}

pub fn long_form(text: &str) -> bool {
    let text = text.trim();
    text.chars().count() >= 100
        && (text
            .chars()
            .filter(|c| matches!(c, '。' | '！' | '？' | '.' | '!' | '?' | '\n'))
            .count()
            >= 2
            || text.chars().count() >= 180)
}

fn digits(text: &str) -> Vec<&str> {
    text.split(|c: char| !c.is_ascii_digit())
        .filter(|s| !s.is_empty())
        .collect()
}

fn checked<'a>(source: &str, edited: &'a Value) -> Result<&'a str, String> {
    let text = edited.as_str().ok_or("invalid")?.trim();
    if text.is_empty()
        || text.len() > 12_000
        || text.contains('\0')
        || digits(source) != digits(text)
    {
        return Err("invalid".into());
    }
    Ok(text)
}

impl Request {
    /// Called on the capture job thread. The overlay owns cancellation.
    pub fn run_blocking(&self, cancel: &AtomicBool) -> Result<String, String> {
        let id = format!(
            "r{}-{}",
            NEXT.fetch_add(1, Ordering::Relaxed),
            self.revision
        );
        let data = json!({"op":self.task,"requestId":id,"target":self.target,"input":self.input});
        let reply = engine::run(data, false, cancel)?;
        self.validate(&id, &reply)
    }

    pub async fn run(&self) -> Result<String, String> {
        let id = format!(
            "r{}-{}",
            NEXT.fetch_add(1, Ordering::Relaxed),
            self.revision
        );
        let guard = Cancel(Arc::default());
        let cancelled = guard.0.clone();
        let data = json!({"op":self.task,"requestId":id,"target":self.target,"input":self.input});
        let reply =
            tauri::async_runtime::spawn_blocking(move || engine::run(data, false, &cancelled))
                .await
                .map_err(|_| "failed")??;
        self.validate(&id, &reply)
    }
    fn validate(&self, id: &str, reply: &Value) -> Result<String, String> {
        if reply["requestId"] != id || reply["target"] != self.target {
            return Err("changed".into());
        }
        if self.task == Task::Draft {
            let input = self.input["items"].as_array().ok_or("invalid")?;
            let output = reply["items"].as_array().ok_or("invalid")?;
            if input.len() != output.len() || input.is_empty() {
                return Err("invalid".into());
            }
            let mut lines = Vec::new();
            let mut number = 0;
            for (a, b) in input.iter().zip(output) {
                if a["id"] != b["id"] {
                    return Err("invalid".into());
                }
                let text = checked(a["text"].as_str().ok_or("invalid")?, &b["text"])?;
                if a["id"] == "caption" {
                    lines.push(text.to_owned())
                } else {
                    number += 1;
                    lines.push(format!("{number}. {text}"))
                }
            }
            return Ok(lines.join("\n"));
        }
        let input = self.input["text"].as_str().ok_or("invalid")?;
        let text = if self.task == Task::Translate {
            let source = quantities::quantities(input);
            let raw = reply["text"].as_str().ok_or("invalid")?.trim();
            if raw.is_empty() || raw.len() > 12000 || raw.contains('\0') {
                return Err("invalid".into());
            }
            let translated = quantities::quantities(raw);
            if digits(&source) != digits(&translated)
                && (self.input["language"] != "en"
                    || digits(&source) != digits(&quantities::english(input, &translated)))
            {
                return Err("invalid".into());
            }
            raw
        } else {
            checked(input, &reply["text"])?
        };
        if self.task == Task::Shorten {
            // EDIT uses CRLF; the model may use LF for the very same line break.
            let length = |s: &str| s.trim().replace("\r\n", "\n").chars().count();
            if length(text) >= length(input) {
                return Err("unchanged".into());
            }
        }
        Ok(text.into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn glossary_priority_is_per_capture() {
        let terms = ["VoXnip=截语", "项目名=截语", "按钮", "unrelated"].map(str::to_owned);
        assert_eq!(
            matching_terms("截语的按钮", &terms),
            ["VoXnip=截语", "按钮"]
        );
        assert!(matching_terms("无关", &terms).is_empty());
    }
    #[test]
    fn compact_distinguishes_short_annotations_and_long_passages() {
        assert!(!long_form("嗯，按钮右移 10px。"));
        assert!(long_form(&"上周一共有十二位游客到达。".repeat(10)));
        assert!(long_form(&"文".repeat(190)));
    }

    #[test]
    fn compact_only_replaces_the_current_box_with_a_shorter_valid_result() {
        for repeat in [1, 12] {
            let original = "请把按钮向右移动 10px。\r\n别改颜色。".repeat(repeat);
            let shorter = "按钮右移 10px，别改颜色。".repeat(repeat);
            let request = Request {
                revision: 7,
                target: "a2".into(),
                task: Task::Shorten,
                input: json!({"text":original,"longForm":long_form(&original)}),
            };
            let mut reply = json!({"target":"a2","requestId":"r7","text":shorter});
            assert_eq!(request.validate("r7", &reply).unwrap(), shorter);
            assert!(request.validate("r8", &reply).is_err());
            reply["target"] = "a1".into();
            assert!(request.validate("r7", &reply).is_err());
            reply["target"] = "a2".into();
            for invalid in [
                "".into(),
                shorter.replace("10px", "12px"),
                original.replace("\r\n", "\n"),
            ] {
                reply["text"] = invalid.into();
                assert!(request.validate("r7", &reply).is_err());
            }
        }
    }
    #[test]
    fn translation_accepts_equivalent_spelled_out_counts_but_not_omitted_or_changed_values() {
        let request = Request {
            revision: 1,
            target: "selection".into(),
            task: Task::Translate,
            input: json!({"text":"第二个按钮的圆角调成十六个像素。","language":"en"}),
        };
        let check = |text: &str| {
            request
                .validate(
                    "r1",
                    &json!({"target":"selection","requestId":"r1","text":text}),
                )
                .is_ok()
        };
        assert!(check("Set the second button radius to 16 pixels."));
        assert!(check("Set button 2 radius to 16px."));
        assert!(!check("Set the third button radius to 16 pixels."));
        assert!(!check("Set the second button radius to 6 pixels."));
        assert!(!check("Set button radius to 16 pixels."));
    }

    #[test]
    fn draft_ids_numbers_and_request_must_match() {
        let mut reply = json!({"target":"draft","requestId":"r1","items":[{"id":"a1","text":"16px"},{"id":"a3","text":"保留"}]});
        let request = Request {
            revision: 1,
            target: "draft".into(),
            task: Task::Draft,
            input: reply.clone(),
        };
        assert_eq!(request.validate("r1", &reply).unwrap(), "1. 16px\n2. 保留");
        assert!(request.validate("r2", &reply).is_err());
        reply["items"][1]["id"] = "a1".into();
        assert!(request.validate("r1", &reply).is_err());
        reply["items"][1]["id"] = "a3".into();
        reply["items"][0]["text"] = "18px".into();
        assert!(request.validate("r1", &reply).is_err());
        reply["items"][0]["text"] = "16px".into();
        reply["items"].as_array_mut().unwrap().pop();
        assert!(request.validate("r1", &reply).is_err());
    }
}
