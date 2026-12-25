//! Reject changes to literal values even in translations. For automatic
//! correction also bound the distance from the original transcription.
use super::super::quantities;
use super::{
    super::{dictation, preserves_constraints},
    valid_text,
};
use regex::Regex;
use std::sync::LazyLock;

fn protected(s: &str) -> impl Iterator<Item = &str> {
    static TOKENS: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?x)
        [\x60][^\x60\r\n]+[\x60] |
        \x23[0-9A-Fa-f]{3,8} |
        \${0,1}\{\{?[^{}\r\n]+\}\}? | %[A-Za-z_0-9]+% | %[sdf] |
        (?:[A-Za-z]:\\|https?://|[A-Za-z0-9_.-]*[/\\])[A-Za-z0-9_./\\:@?&%+=~-]+ |
        [A-Za-z][A-Za-z0-9_.]*_[A-Za-z0-9_]+ |
        [A-Za-z]+[A-Z][A-Za-z0-9]* |
        [A-Za-z][A-Za-z0-9_-]*\.[A-Za-z0-9_-]+ |
        [+-]?[0-9]+(?:[.,:][0-9]+)*(?:px|pt|rem|em|mm|cm|ms|kg|GB|MB|KB|Hz|fps|%|％|°|s|m|g|h)? |
        [０-９①-⑳]+ | [≥≤=<>]
    ",
        )
        .expect("constant protected-token pattern")
    });
    TOKENS
        .find_iter(s)
        .map(|m| m.as_str().trim_end_matches('.'))
}

pub(super) fn safe(source: &str, result: &str, translation: bool) -> bool {
    if !valid_text(result)
        || !result.contains(char::is_alphanumeric)
        || result.to_ascii_lowercase().contains("think>")
        || result.contains("\x60\x60\x60")
    {
        return false;
    }
    let input = dictation::key(source);
    let output = dictation::key(result);
    protected(&input).eq(protected(&output))
        && dictation::literal_counts(&input).eq(dictation::literal_counts(&output))
        && (translation || preserves_constraints(&input, &output))
}

// Small bounded Levenshtein distance, ignoring punctuation and case.
// A transcription correction may fix a typo, never replace a sentence.
pub(super) fn minor(source: &str, result: &str) -> bool {
    let letters = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<Vec<_>>()
    };
    let a = letters(source);
    let b = letters(result);
    let limit = (a.len() / 5).clamp(2, 16);
    if a.len().abs_diff(b.len()) > limit {
        return false;
    }
    let mut prev: Vec<_> = (0..=b.len()).collect();
    let mut row = vec![limit + 1; b.len() + 1];
    for (i, c) in a.iter().enumerate() {
        let start = i.saturating_sub(limit);
        let end = (i + limit + 1).min(b.len());
        row[start] = if start == 0 { i + 1 } else { limit + 1 };
        for j in start..end {
            row[j + 1] = (prev[j] + usize::from(c != &b[j])).min(row[j].min(prev[j + 1]) + 1);
        }
        if end < b.len() {
            row[end + 1] = limit + 1;
        }
        std::mem::swap(&mut prev, &mut row);
    }
    prev[b.len()] <= limit
}

/// Dates are presented in unambiguous source order to prevent a locale from
/// moving a month past a day, which would otherwise fail the literal checks.
pub(super) fn translation_input(source: &str) -> String {
    static DATE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"([0-9]{4})年[ ]*([0-9]{1,2})月[ ]*([0-9]{1,2})日").unwrap());
    let value = DATE.replace_all(source, "$1-$2-$3");
    quantities::quantities(&value)
        .replace("个像素", "px")
        .replace("像素", "px")
        .replace(" px", "px")
}

pub(super) fn translated(source: &str, result: &str, language: &str) -> bool {
    if !valid_text(result)
        || !result.contains(char::is_alphanumeric)
        || result.to_ascii_lowercase().contains("think>")
        || result.contains("\x60\x60\x60")
    {
        return false;
    }
    let letters = |s: &str| {
        s.chars()
            .filter(|c| c.is_alphanumeric())
            .flat_map(char::to_lowercase)
            .collect::<String>()
    };
    if letters(source) == letters(result) {
        return false;
    }
    if matches!(language, "en" | "fr" | "es") && !result.chars().any(|c| c.is_ascii_alphabetic()) {
        return false;
    }
    if language == "zh" && source.contains(super::kana) && result.contains(super::kana) {
        return false;
    }
    let mut input = translation_input(source);
    let mut output = translation_input(result);
    if language == "en" && source.contains("像素") {
        output = output.replace(" pixels", "px").replace(" pixel", "px");
    }
    if language == "en" && source.contains("二维码") {
        input = input.replace("二维码", "QR code");
    }
    if language == "en" {
        for (when, period) in [("上午", "a.m."), ("下午", "p.m.")] {
            if source.contains(when) {
                let clock = period.replace('.', "").to_uppercase();
                if output.contains(period) || output.contains(&clock) {
                    output = output.replace(period, "").replace(&clock, "");
                } else {
                    return false;
                }
            }
        }
    }
    let valid = |out: &str| protected(&input).eq(protected(out));
    valid(&output) || (language == "en" && valid(&quantities::english(source, &output)))
}

// An isolated ordinal such as "第三" can drift from its subject in prose.
// Keep the opening noun phrase if the source gives us a clear boundary.
pub(super) fn opening_topic(source: &str) -> Option<&str> {
    let topic = source
        .split(['的', '于', '，', '。', '；', '！', '？', '\n'])
        .next()?;
    let rank = topic.strip_prefix('第')?;
    ((3..=16).contains(&topic.chars().count())
        && rank.starts_with(|ch: char| {
            ch.is_ascii_digit() || "零一二三四五六七八九十百千万两".contains(ch)
        }))
    .then_some(topic)
}

pub(super) fn qualifiers(source: &str, edited: &str) -> bool {
    [
        "几乎", "险些", "差点", "尚未", "并未", "没有", "不得", "禁止", "如果", "否则", "一旦",
        "只有", "仅在", "除非", "可能", "也许", "大概",
    ]
    .into_iter()
    .all(|term| source.matches(term).count() == edited.matches(term).count())
}
