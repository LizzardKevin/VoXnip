#[path = "../../ocr.rs"]
mod ocr;
#[path = "../../pixels.rs"]
mod pixels;
use serde_json::{json, Value};

fn main() {
    pixels::run(|image| {
        let settings = std::env::var("VOXNIP_PLUGIN_SETTINGS")
            .ok()
            .and_then(|s| serde_json::from_str::<Value>(&s).ok())
            .unwrap_or_default();
        let mut codes = if settings["qr"] != false {
            qr_boxes(&image)
        } else {
            vec![]
        };
        let mut reply = if ["identity", "contact", "secret"]
            .iter()
            .any(|k| settings[*k] != false)
        {
            process(&ocr::read_image(image)?, &settings)
        } else {
            json!({"type":"redact","areas":[]})
        };
        let areas = reply["areas"].as_array_mut().ok_or("failed")?;
        areas.append(&mut codes);
        if areas.len() > 256 {
            return Err("failed");
        }
        Ok(reply)
    });
}

// Mask the bounding rectangle, including inverted or binary QR codes.
// Never turn the decoded payload into a URI, user message or action.
fn qr_boxes(image: &pixels::Image) -> Vec<Value> {
    let (w, h) = (image.width + 2, image.height + 2);
    let mut padded = vec![255; w * h];
    let mut scanner = quircs::Quirc::new();
    let mut result = Vec::new();
    for polarity in [0, 255] {
        for (row, src) in padded
            .chunks_exact_mut(w)
            .skip(1)
            .zip(image.gray.chunks_exact(image.width))
        {
            for (dst, &v) in row[1..].iter_mut().zip(src) {
                *dst = v ^ polarity;
            }
        }
        for code in scanner.identify(w, h, &padded).flatten() {
            if code.decode().is_err() {
                continue;
            }
            let xs = code.corners.map(|c| (c.x - 1).clamp(0, image.width as i32));
            let ys = code
                .corners
                .map(|c| (c.y - 1).clamp(0, image.height as i32));
            let x = xs.iter().min().unwrap();
            let y = ys.iter().min().unwrap();
            let rect = json!([
                x,
                y,
                xs.iter().max().unwrap() - x,
                ys.iter().max().unwrap() - y
            ]);
            if !result.contains(&rect) {
                result.push(rect);
            }
            if result.len() > 256 {
                return result;
            }
        }
    }
    result
}

#[test]
fn qr_redaction_returns_only_the_code_location() {
    let code = qrcode::QrCode::new("not a link").unwrap();
    let edge = code.width() * 5;
    for mask in [0, 255] {
        let mut gray = vec![255 ^ mask; edge * edge];
        for (i, pixel) in gray.iter_mut().enumerate() {
            if code[(i % edge / 5, i / edge / 5)] == qrcode::Color::Dark {
                *pixel = mask;
            }
        }
        let areas = qr_boxes(&pixels::Image {
            width: edge,
            height: edge,
            gray,
        });
        assert_eq!(areas.len(), 1);
        assert!(areas[0][2].as_u64().unwrap() >= edge as u64 - 2);
    }
}

// Keep a byte range for each OCR token. Returning only the coordinates
// avoids putting sensitive values into the result UI, logs or clipboard.
fn process(result: &Value, settings: &Value) -> Value {
    use regex::Regex;
    let mut patterns = Vec::new();
    if settings["contact"] != false {
        patterns.extend([
            r"(?i:[a-z0-9._%+-]+@[a-z0-9.-]+\.[a-z]{2,})",
            r"(?:\+?[0-9]{1,3}[- ]?)?(?:1[3-9][0-9][- ]?[0-9]{4}[- ]?[0-9]{4}|\(?[0-9]{3,4}\)?[- ][0-9]{3,4}[- ][0-9]{4})",
        ]);
    }
    if settings["identity"] != false {
        patterns.extend([
            r"[0-9]{17}[0-9Xx]",
            r"(?:[0-9][- ]?){12,18}[0-9]",
            r"[EGeg][0-9]{8}",
        ]);
    }
    if settings["secret"] != false {
        patterns.extend([
            r"(?i:sk-|gh[pousr]_|github_pat_|AKIA|AIza|xox[baprs]-)[a-zA-Z0-9_./+-]{8,}",
            r"(?i:api[-_ ]?key|access[-_ ]?key|password|passwd|secret|token|bearer|密码|口令|密钥|验证码)[ :=：]+[^,;，；]+",
        ]);
    }
    let mut boxes = Vec::new();
    if !patterns.is_empty() {
        let regex = Regex::new(&patterns.join("|")).expect("fixed privacy patterns");
        let words = result["words"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default();
        for line in words.chunk_by(|a, b| a["line"] == b["line"]) {
            // Windows splits long numbers and punctuation into separate tokens.
            // Scan both the original word boundaries and the compact spelling.
            for joiner in [" ", ""] {
                let mut text = String::new();
                let mut spans = Vec::new();
                for word in line {
                    if !text.is_empty() {
                        text.push_str(joiner);
                    }
                    let start = text.len();
                    let token = word["text"].as_str().unwrap_or_default();
                    if joiner.is_empty() {
                        text.extend(token.chars().filter(|c| !c.is_whitespace()));
                    } else {
                        text.push_str(token);
                    }
                    spans.push((start, text.len()));
                }
                for hit in regex.find_iter(&text) {
                    let start = spans.partition_point(|&(_, end)| end <= hit.start());
                    let end = spans.partition_point(|&(begin, _)| begin < hit.end());
                    let mut bounds = [u64::MAX, u64::MAX, 0, 0];
                    for word in &line[start..end] {
                        let [x, y, w, h] =
                            ["x", "y", "w", "h"].map(|key| word[key].as_u64().unwrap_or_default());
                        bounds = [
                            bounds[0].min(x),
                            bounds[1].min(y),
                            bounds[2].max(x + w),
                            bounds[3].max(y + h),
                        ];
                    }
                    let [x, y, right, bottom] = bounds;
                    let rect = [x, y, right - x, bottom - y];
                    if !boxes.contains(&rect) {
                        boxes.push(rect);
                        if boxes.len() > 256 {
                            return json!({"error":"failed"});
                        }
                    }
                }
            }
        }
    }
    json!({"type":"redact","areas":boxes})
}

#[cfg(test)]
mod tests {
    use super::*;
    fn result(text: &str) -> Value {
        let words: Vec<_> = text
            .split_whitespace()
            .enumerate()
            .map(|(i, word)| json!({"text":word,"line":0,"x":i*10,"y":2,"w":9,"h":16}))
            .collect();
        json!({"words":words})
    }
    #[test]
    fn handles_split_tokens_and_omits_the_original_values() {
        for text in [
            "alice @ example . com",
            "138 0013 8000",
            "11010119900101123X",
            "sk-abcdef123456",
            "密码 ： example",
            "4111 1111 1111 1111",
        ] {
            let reply = process(&result(text), &Value::Null);
            assert_eq!(reply["areas"][0][0], 0, "{text}");
            assert!(!reply.to_string().contains(text));
        }
    }
    #[test]
    fn respects_disabled_categories_and_ordinary_text() {
        for text in ["hello world", "order 1234", "alice@example.com"] {
            assert_eq!(
                process(&result(text), &json!({"contact":false}))["areas"],
                json!([])
            );
        }
    }
}
