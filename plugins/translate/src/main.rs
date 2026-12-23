#[path = "../../ocr.rs"]
mod ocr;
#[path = "../../pixels.rs"]
mod pixels;
use serde_json::{json, Value};

use std::io::{self, Read};

fn settings() -> Value {
    std::env::var("VOXNIP_PLUGIN_SETTINGS")
        .ok()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        .unwrap_or_default()
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let reply = match args.next() {
        None => return pixels::run(|image| Ok(process(&ocr::read_image(image)?, &settings()))),
        Some(mode) if mode == "--selection-text" && args.next().is_none() => {
            selection(io::stdin().lock(), &settings())
        }
        _ => None,
    }
    .unwrap_or_else(|| json!({"error":"failed"}));
    println!("{reply}");
}

fn selection(input: impl Read, settings: &Value) -> Option<Value> {
    #[derive(serde::Deserialize)]
    #[serde(deny_unknown_fields)]
    struct Selected {
        protocol: String,
        text: String,
        area: [u32; 4],
    }
    const LIMIT: usize = 64 * 1024;
    let mut buf = Vec::new();
    input.take((LIMIT + 1) as u64).read_to_end(&mut buf).ok()?;
    let line = buf.strip_suffix(b"\n").unwrap_or(&buf);
    if line.len() > LIMIT || !line.trim_ascii_start().starts_with(b"{") || line.contains(&b'\n') {
        return None;
    }
    let Selected {
        protocol,
        text,
        area,
    } = serde_json::from_slice(line).ok()?;
    let [x, y, w, h] = area;
    let language = settings["language"].as_str().unwrap_or("auto");
    let target = settings["target"].as_str().unwrap_or("zh");
    let valid = |s: &str| matches!(s, "zh" | "en" | "fr" | "ja" | "es" | "ko");
    if protocol != "selection-text/1"
        || !valid(target)
        || (language != "auto" && !valid(language))
        || text.trim().is_empty()
        || text.len() > 12000
        || text.contains(|c: char| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
        || w == 0
        || h == 0
        || x.checked_add(w)? > 16384
        || y.checked_add(h)? > 16384
    {
        return None;
    }
    Some(json!({"type":"translate","text":text,"language":target,"area":area}))
}

// Language detection belongs to the local model. The plugin needs no model
// path or raw image access beyond the one flattened selection.
fn process(result: &Value, settings: &Value) -> Value {
    let target = settings["target"].as_str().unwrap_or("zh");
    let mut bounds = [u64::MAX, u64::MAX, 0, 0];
    for word in result["words"].as_array().into_iter().flatten() {
        let [x, y, w, h] = ["x", "y", "w", "h"].map(|key| word[key].as_u64().unwrap_or_default());
        bounds = [
            bounds[0].min(x),
            bounds[1].min(y),
            bounds[2].max(x + w),
            bounds[3].max(y + h),
        ];
    }
    let [x, y, right, bottom] = bounds;
    if x >= right || y >= bottom {
        return json!({"type":"text","text":""});
    }
    json!({"type":"translate","text":printed_text(result),"language":target,"area":[x,y,right-x,bottom-y]})
}

#[test]
fn requests_only_the_detected_text_in_the_users_target_language() {
    let result = json!({"text":"Blue sky","words":[{"x":10,"y":13,"w":33,"h":12},{"x":43,"y":12,"w":21,"h":15}]});
    assert_eq!(
        process(&result, &json!({"target":"fr"})),
        json!({"type":"translate","text":"Blue sky","language":"fr","area":[10,12,54,15]})
    );
    assert_eq!(
        process(&json!({"text":"","words":[]}), &Value::Null)["type"],
        "text"
    );
}

fn han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{9fff}'|'\u{f900}'..='\u{faff}')
}

// Windows OCR inserts spaces around the small ink bounds of punctuation,
// and occasionally splits a run of digits at the narrow glyph 1. Use word
// geometry to avoid joining separate numbers or changing a multiplication dot.
fn printed_text(result: &Value) -> String {
    let raw = result["text"].as_str().unwrap_or_default();
    let Some(words) = result["words"].as_array() else {
        return raw.into();
    };
    if !raw.contains(han) || words.is_empty() {
        return raw.into();
    }
    let mut out = String::with_capacity(raw.len());
    let mut rest = raw;
    for (i, word) in words.iter().enumerate() {
        let token = word["text"].as_str().unwrap_or_default();
        let trimmed = rest.trim_start();
        let Some(tail) = trimmed.strip_prefix(token) else {
            return raw.into();
        };
        let gap = &rest[..rest.len() - trimmed.len()];
        rest = tail;
        let Some(prev) = i.checked_sub(1).map(|j| &words[j]) else {
            out.push_str(token);
            continue;
        };
        let prior = out.chars().next_back().unwrap_or('\n');
        let first = token.chars().next().unwrap_or('\n');
        let coord = |w: &Value, k: &str| w[k].as_i64().unwrap_or_default();
        let distance = coord(word, "x") - coord(prev, "x") - coord(prev, "w");
        let height = coord(prev, "h").max(coord(word, "h"));
        let narrow = distance * 3 < height;
        let digit = prior.is_ascii_digit();
        let next = tail.trim_start().chars().next().unwrap_or('\n');
        let decimal = digit
            && token == "·"
            && next.is_ascii_digit()
            && narrow
            && coord(word, "y") - coord(prev, "y") > coord(prev, "h") / 2;
        let degree = digit
            && token == "。"
            && matches!(next, 'C' | 'F')
            && narrow
            && coord(word, "y") - coord(prev, "y") < coord(prev, "h") / 3;
        let compact = han(prior) && han(first)
            || "，。；：！？、（）".contains(first)
            || "，。；：！？、（）".contains(prior)
            || (han(prior) && ",;:!?".contains(first))
            || (digit && first.is_ascii_digit() && narrow)
            || decimal
            || degree;
        if !compact || gap.contains('\n') {
            out.push_str(gap);
        }
        if decimal {
            out.push('.');
        } else if degree {
            out.push('°');
        } else if digit && token == "％" {
            out.push('%');
        } else {
            out.push_str(token);
        }
    }
    out.push_str(rest);
    out
}

#[test]
fn chinese_spacing_preserves_lines_and_does_not_merge_columns() {
    let words: Vec<_> = [
        ("第", 0, 24),
        ("1", 24, 10),
        ("2", 40, 15),
        ("项", 56, 24),
        ("，", 80, 6),
        ("试", 102, 24),
        ("验", 127, 24),
        ("3", 160, 13),
        ("4", 214, 13),
        ("下", 0, 24),
    ]
    .into_iter()
    .map(|(t, x, w)| json!({"text":t,"x":x,"w":w,"h":24,"y":0}))
    .collect();
    let source = json!({"text":"第1 2项 ， 试 验 3 4\n下","words":words});
    assert_eq!(printed_text(&source), "第12项，试验 3 4\n下");
}
#[test]
fn decimal_and_multiplication_dots_have_different_baselines() {
    let mut source = json!({"text":"价格 39 ·50","words":[{"text":"价格"},{"text":"39","x":50,"w":30,"y":10,"h":24},{"text":"·","x":83,"w":4,"y":30,"h":4},{"text":"50","x":89,"w":30,"y":10,"h":24}]});
    assert_eq!(printed_text(&source), "价格 39.50");
    source["words"][2]["y"] = 19.into();
    assert_eq!(printed_text(&source), "价格 39 ·50");
}
