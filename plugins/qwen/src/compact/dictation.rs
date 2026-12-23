//! Comparison keys for common dictated edits. Never rewrite the displayed text.
use std::borrow::Cow;

const NUMERALS: &str = "零一二三四五六七八九十两百千万亿";

pub(super) fn literal_counts(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c| !NUMERALS.contains(c))
        .filter(|v| !v.is_empty() && *v != "一")
}

pub(super) fn key(text: &str) -> Cow<'_, str> {
    if !text.contains(|c| ('\u{3400}'..='\u{9fff}').contains(&c)) {
        return Cow::Borrowed(text);
    }

    let mut key = String::with_capacity(text.len());
    // Allow an attribute to precede its own negation ("大小不变" / "不改大小")
    // without allowing negation to move to a different instruction.
    let clauses = text.replace("并保持", "，保持").replace("且保持", "，保持");
    for part in clauses.split(['，', '。', '；', ',', ';', '\n']) {
        let part = part.trim();
        if let Some(object) = ["不变", "不要改", "别改", "不改"]
            .iter()
            .find_map(|suffix| part.strip_suffix(suffix))
        {
            key.push_str("不改");
            key.push_str(object.trim_start_matches("保持").trim_end_matches("保持"));
        } else {
            key.push_str(part);
        }
        key.push('，');
    }
    for (from, to) in [
        ("将", "把"),
        ("左侧", "左边"),
        ("右侧", "右边"),
        ("向左", "往左"),
        ("向右", "往右"),
        ("向上", "往上"),
        ("向下", "往下"),
        ("移动", "移"),
        ("往上移", "上移"),
        ("往下移", "下移"),
        ("往左移", "左移"),
        ("往右移", "右移"),
        ("改变", "改"),
        ("修改", "改"),
        ("不要变", "不改"),
        ("不要改", "不改"),
        ("别改", "不改"),
        ("个像素", "px"),
        ("像素", "px"),
        (" px", "px"),
    ] {
        if key.contains(from) {
            key = key.replace(from, to);
        }
    }
    Cow::Owned(written_counts(&key))
}

// Compare spoken counts below 100 with digits. Leave conversational “一”
// (e.g. “看一下”) alone except for pixels. Larger numbers stay literal.
fn written_counts(mut text: &str) -> String {
    let mut key = String::with_capacity(text.len());
    while let Some(start) = text.find(|c| NUMERALS.contains(c)) {
        key.push_str(&text[..start]);
        text = &text[start..];
        let end = text.find(|c| !NUMERALS.contains(c)).unwrap_or(text.len());
        let (number, after) = text.split_at(end);
        if number == "一" && !after.starts_with("px") {
            key.push('一');
        } else if let Some(value) = small_count(number) {
            key.push_str(&value.to_string());
        } else {
            key.push_str(number);
        }
        text = after;
    }
    key.push_str(text);
    key
}

fn small_count(s: &str) -> Option<usize> {
    fn digit(s: &str) -> Option<usize> {
        ["一", "二", "三", "四", "五", "六", "七", "八", "九"]
            .iter()
            .position(|d| *d == s)
            .map(|i| i + 1)
    }
    let Some((tens, ones)) = s.split_once('十') else {
        return match s {
            "零" => Some(0),
            "两" => Some(2),
            _ => digit(s),
        };
    };
    let tens = if tens.is_empty() { 1 } else { digit(tens)? };
    let ones = if ones.is_empty() { 0 } else { digit(ones)? };
    Some(tens * 10 + ones)
}

/// Preserve the action *and* its object after a negative, rather than merely
/// counting words such as "not". Comparison uses the normalized dictation.
pub(super) fn negative_clauses(text: &str) -> impl Iterator<Item = String> + '_ {
    text.split(['，', '。', '！', '？', '；', ',', ';', '!', '?', '\n'])
        .filter_map(|clause| {
            if let Some(i) = clause.find(['不', '别', '勿', '禁', '没']) {
                return Some(
                    clause[i..]
                        .replace("它的", "")
                        .chars()
                        .filter(|c| c.is_alphanumeric())
                        .collect(),
                );
            }
            let mut words = clause.split(|c: char| !c.is_alphanumeric() && c != '\'');
            let negative = words.find(|w| {
                matches!(
                    *w,
                    "not"
                        | "never"
                        | "without"
                        | "no"
                        | "pas"
                        | "sans"
                        | "jamais"
                        | "nunca"
                        | "sin"
                ) || w.ends_with("n't")
            })?;
            let mut keep = negative.to_owned();
            for w in words {
                if !matches!(w, "" | "it" | "the" | "a" | "an" | "please" | "um" | "uh") {
                    keep.push(' ');
                    keep.push_str(w);
                }
            }
            Some(keep)
        })
}
