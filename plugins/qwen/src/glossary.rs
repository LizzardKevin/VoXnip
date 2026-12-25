//! Small per-request terminology hints. Never rewrite the user's input or
//! populate the speech recognizer's personal dictionary.
use serde::Deserialize;
use std::sync::LazyLock;

#[cfg(test)]
mod tests;

const LANGS: [&str; 6] = ["zh", "en", "fr", "ja", "es", "ko"];
const TABLES: [&str; 4] = [
    include_str!("../glossary/development.tsv"),
    include_str!("../glossary/frontend.tsv"),
    include_str!("../glossary/composition.tsv"),
    include_str!("../glossary/diagram.tsv"),
];

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Presets {
    terms_code: Option<bool>,
    terms_frontend: Option<bool>,
    terms_composition: Option<bool>,
    terms_diagram: Option<bool>,
}

struct Entry {
    labels: [&'static str; 6],
    forms: Vec<(usize, String)>,
}

static INDEX: LazyLock<[Vec<Entry>; 4]> = LazyLock::new(|| {
    TABLES.map(|table| {
        table
            .lines()
            .skip(1)
            .map(|row| {
                let mut cells = row.split('\t');
                let mut forms = Vec::new();
                let labels = std::array::from_fn(|lang| {
                    let cell = cells.next().expect("词库缺少语言列");
                    forms.extend(cell.split('|').map(|s| (lang, s.to_lowercase())));
                    cell.split('|').next().unwrap()
                });
                Entry { labels, forms }
            })
            .collect()
    })
});

// Match Latin words next to Chinese, but never match "tab" in "table" or
// "margin" inside an identifier. CJK words often have no surrounding spaces.
fn word(ch: char) -> bool {
    ch == '_' || (ch.is_alphanumeric() && (ch as u32) < 0x0250)
}

fn find(source: &str, form: &str) -> Option<usize> {
    let left = form.starts_with(word);
    let right = form.ends_with(word);
    source.match_indices(form).map(|(i, _)| i).find(|&i| {
        !(left && source[..i].ends_with(word)
            || right && source[i + form.len()..].starts_with(word))
    })
}

impl Presets {
    fn enabled(self) -> [Option<bool>; 4] {
        [
            self.terms_code,
            self.terms_frontend,
            self.terms_composition,
            self.terms_diagram,
        ]
    }

    // One occurrence suffices for a repeated noun in a shortened caption.
    // User-provided terms have their own, stricter count checks.
    pub fn retains_chinese_terms(self, source: &str, result: &str) -> bool {
        self.enabled()
            .into_iter()
            .zip(INDEX.iter())
            .all(|(enabled, entries)| {
                enabled == Some(false)
                    || entries.iter().all(|entry| {
                        let name = entry.labels[0];
                        !name.contains(|c| ('\u{3400}'..='\u{9fff}').contains(&c))
                            || !source.contains(name)
                            || result.contains(name)
                    })
            })
    }

    pub fn hints(self, source: &str, target: Option<&str>, personal: &[String]) -> String {
        let enabled = self.enabled();
        if enabled.iter().all(|v| *v == Some(false)) {
            return String::new();
        }
        let dest = target.and_then(|v| LANGS.iter().position(|&s| s == v));
        let lower = source.to_lowercase();
        let mut matches = Vec::new();
        for (index, entries) in INDEX.iter().enumerate() {
            if enabled[index] == Some(false) {
                continue;
            }
            for entry in entries {
                for (lang, form) in &entry.forms {
                    if let Some(start) = find(&lower, form) {
                        matches.push((start, form, entry.labels[dest.unwrap_or(*lang)]));
                    }
                }
            }
        }
        // Resolve compound terms before their parts, e.g. "parent node".
        matches.sort_by_key(|(start, form, _)| (*start, std::cmp::Reverse(form.len())));
        let mut hints = Vec::new();
        let mut end = 0;
        for (start, form, label) in matches {
            if start < end {
                continue;
            }
            end = start + form.len();
            if personal.iter().flat_map(|s| s.split(['=', '|'])).any(|s| {
                let user = s.trim().to_lowercase();
                user == *form || user == label.to_lowercase()
            }) {
                continue;
            }
            let pair = if label.to_lowercase() == *form {
                label.to_owned()
            } else {
                format!("{form} → {label}")
            };
            if !hints.contains(&pair) {
                hints.push(pair)
            }
            if hints.len() == 12 {
                break;
            }
        }
        if hints.is_empty() {
            return String::new();
        }
        format!("\nTerminology hints only (personal glossary takes priority). Never add information or alter literal code: {}.",hints.join("; "))
    }
}
