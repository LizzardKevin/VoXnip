use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Preferences {
    pub device: String,
    pub language: String,
    pub dictionary: Vec<String>,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            device: String::new(),
            language: "auto".into(),
            dictionary: Vec::new(),
        }
    }
}

fn valid_line(value: &str, limit: usize) -> bool {
    value.chars().take(limit + 1).count() <= limit && !value.contains(char::is_control)
}

impl Preferences {
    pub fn validate(&self) -> bool {
        matches!(
            self.language.as_str(),
            "auto" | "zh" | "en" | "yue" | "ja" | "ko"
        ) && valid_line(&self.device, 512)
            && self.dictionary.len() <= 256
            && self.dictionary.iter().all(|line| {
                valid_line(line, 128)
                    && (line.trim().is_empty() || {
                        let (word, aliases) = line.split_once('=').unwrap_or((line, line));
                        !word.trim().is_empty()
                            && !word.contains('|')
                            && !aliases.contains('=')
                            && aliases.split('|').all(|alias| !alias.trim().is_empty())
                    })
            })
    }

    // "GitHub=git hub|吉特哈布". No inferred spellings or second pass over
    // replacements. Longest spelling wins, then the user's dictionary order.
    pub(super) fn normalize(&self, mut input: &str) -> String {
        let mut terms = Vec::new();
        for line in &self.dictionary {
            let (word, aliases) = line.split_once('=').unwrap_or((line, ""));
            let word = word.trim();
            if !word.is_empty() {
                terms.push((word, word));
                for alias in aliases.split('|').map(str::trim).filter(|s| !s.is_empty()) {
                    terms.push((alias, word));
                }
            }
        }
        if terms.is_empty() {
            return input.to_owned();
        }
        terms.sort_by_key(|(alias, _)| std::cmp::Reverse(alias.len()));
        let mut output = String::with_capacity(input.len());
        let mut after_word = false;
        let word_char = |c: char| c.is_ascii_alphanumeric() || c == '_';
        while let Some(first) = input.chars().next() {
            let matched = terms.iter().find(|(alias, _)| {
                !(after_word && word_char(first))
                    && input
                        .get(..alias.len())
                        .is_some_and(|s| s.eq_ignore_ascii_case(alias))
                    && !(alias.ends_with(word_char) && input[alias.len()..].starts_with(word_char))
            });
            let (len, replacement) = match matched {
                Some(&(alias, word)) => (alias.len(), word),
                None => (first.len_utf8(), &input[..first.len_utf8()]),
            };
            output.push_str(replacement);
            after_word = input[..len].ends_with(word_char);
            input = &input[len..];
        }
        output
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_and_limits() {
        let mut p: Preferences = serde_json::from_str("{}").unwrap();
        assert_eq!(p, Preferences::default());
        for lang in ["auto", "zh", "en", "yue", "ja", "ko", "xx"] {
            p.language = lang.into();
            assert_eq!(p.validate(), lang != "xx");
        }
        let mut p = Preferences::default();
        for bad in ["a= ", "=b", "a=b|", "a||b", "a=b=c", "a\0", "a\nb"] {
            p.dictionary = vec![bad.into()];
            assert!(!p.validate(), "{bad}");
        }
        p.dictionary = vec!["字".repeat(128); 256];
        assert!(p.validate());
        p.dictionary[0].push('x');
        assert!(!p.validate());
        p.dictionary[0].pop();
        p.dictionary.push(String::new());
        assert!(!p.validate());
        p.dictionary.clear();
        p.device = "x".repeat(513);
        assert!(!p.validate());
    }

    #[test]
    fn explicit_aliases_do_not_cascade_or_replace_substrings_of_identifiers() {
        let p = Preferences {
            dictionary: [
                "Git",
                "GitHub=git hub|吉特哈布",
                "VoXnip",
                "Nip=短语",
                "新词=Nip",
            ]
            .map(String::from)
            .to_vec(),
            ..Default::default()
        };
        assert!(p.validate());
        assert_eq!(
            p.normalize("吉特哈布和git hub，访问github，VOXNIP！git2 xgit git_ui 短语"),
            "GitHub和GitHub，访问GitHub，VoXnip！git2 xgit git_ui Nip"
        );
    }
}
