//! Shared comparison keys for Agent translations and the desktop check.
//! Only explicit counts, ordinal numbers and quantities have a numeric value.
//! A numeral inside a word such as 二维码 or 十分方便 is not a measurement.
pub(super) fn small_count(s: &str) -> Option<usize> {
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

const NUMERALS: &str = "零一二三四五六七八九十两百千万亿";

pub(super) fn quantities(mut s: &str) -> String {
    let mut key = String::with_capacity(s.len());
    while let Some(i) = s.find(|c| NUMERALS.contains(c)) {
        key.push_str(&s[..i]);
        let tail = &s[i..];
        let n = tail.find(|c| !NUMERALS.contains(c)).unwrap_or(tail.len());
        let (word, rest) = tail.split_at(n);
        let after = rest.trim_start();
        let ordinal = key.ends_with('第');
        let pixel =
            after.starts_with("像素") || after.starts_with("个像素") || after.starts_with("px");
        let count =
            after.starts_with(|c| "名位只项条个月天岁年倍台件份本张套点行列页秒".contains(c));
        if let Some(number) =
            small_count(word).filter(|_| ordinal || pixel || (count && word != "一"))
        {
            key.push_str(&number.to_string());
        } else {
            key.push_str(word);
        }
        s = rest;
    }
    key.push_str(s);
    key
}

// Compare English ordinal/cardinal spellings only when the source contains
// corresponding counts. Normal text, identifiers and unit suffixes stay intact.
pub(super) fn english(source: &str, translated: &str) -> String {
    const ORDINALS: [&str; 10] = [
        "first", "second", "third", "fourth", "fifth", "sixth", "seventh", "eighth", "ninth",
        "tenth",
    ];
    const COUNTS: [&str; 10] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
    ];
    let input = quantities(source);
    let mut out = String::with_capacity(translated.len());
    for part in translated.split_inclusive(|c: char| !c.is_ascii_alphanumeric() && c != '_') {
        let word = part.trim_end_matches(|c: char| !c.is_ascii_alphanumeric() && c != '_');
        let ordinal = ORDINALS
            .iter()
            .position(|s| s.eq_ignore_ascii_case(word))
            .map(|n| n + 1)
            .filter(|n| input.contains(&format!("第{n}")));
        let count = COUNTS
            .iter()
            .position(|s| s.eq_ignore_ascii_case(word))
            .map(|n| n + 1)
            .filter(|n| input != source && input.contains(&n.to_string()));
        if let Some(number) = ordinal.or(count) {
            out.push_str(&number.to_string());
            out.push_str(&part[word.len()..]);
        } else {
            out.push_str(part);
        }
    }
    out
}
