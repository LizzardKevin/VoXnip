use crate::grid::Grid;
use serde_json::Value;

#[derive(Debug)]
struct Word<'a> {
    x: usize,
    y: usize,
    w: usize,
    h: usize,
    text: &'a str,
}

impl<'a> Word<'a> {
    fn parse(word: &'a Value) -> Option<Self> {
        let n = |key: &str| word[key].as_u64().map(|x| x as usize);
        Some(Self {
            x: n("x")?,
            y: n("y")?,
            w: n("w")?,
            h: n("h")?,
            text: word["text"].as_str()?,
        })
    }
    fn center(&self) -> usize {
        self.y + self.h / 2
    }
}

// OCR line numbers often restart at the top of each column. Rebuild the
// reading order from the physical bounding boxes instead.
fn rows<'a>(mut words: Vec<Word<'a>>, height: usize) -> Vec<Vec<Word<'a>>> {
    words.sort_by_key(Word::center);
    let mut result = Vec::new();
    let mut row = vec![];
    let mut anchor = 0;
    for word in words {
        if !row.is_empty() && word.center() > anchor + height * 3 / 5 {
            result.push(std::mem::take(&mut row));
        }
        if row.is_empty() {
            anchor = word.center();
        }
        row.push(word);
    }
    result.push(row);
    for row in &mut result {
        row.sort_by_key(|w| w.x);
    }
    result
}

// Without rules, a column boundary must be a shared empty strip at least
// one glyph high. Merging across rows also handles right-aligned numbers.
fn gutters(rows: &[Vec<Word>], height: usize) -> Vec<usize> {
    let mut words: Vec<_> = rows.iter().flatten().collect();
    words.sort_by_key(|w| w.x);
    let mut cuts = Vec::new();
    let mut right = 0;
    for word in words {
        if right > 0 && word.x >= right + height {
            cuts.push((right + word.x) / 2);
        }
        right = right.max(word.x + word.w);
    }
    cuts
}

fn slot(lines: &[usize], pos: usize) -> usize {
    lines
        .partition_point(|&x| x <= pos)
        .saturating_sub(1)
        .min(lines.len() - 2)
}

#[derive(Default, Debug, PartialEq)]
pub struct Table {
    cells: Vec<String>,
    cols: usize,
}

pub fn extract(ocr: &Value, grid: &Grid) -> Option<Table> {
    let mut words = ocr["words"]
        .as_array()?
        .iter()
        .map(Word::parse)
        .collect::<Option<Vec<_>>>()?;
    if words.is_empty() {
        return Some(Table::default());
    }
    let mid = words.len() / 2;
    let height = words.select_nth_unstable_by_key(mid, |w| w.h).1.h.max(1);
    let rows = rows(words, height);
    let ruled = !grid.columns.is_empty();
    let mut cuts = vec![];
    let (nrows, ncols) = if ruled {
        (grid.rows.len() - 1, grid.columns.len() - 1)
    } else {
        cuts = gutters(&rows, height);
        (rows.len(), cuts.len() + 1)
    };
    // Even empty cells need a separator, encoded as at least two JSON bytes.
    if nrows * ncols > 512 * 1024 {
        return None;
    }
    let mut cells = vec![String::new(); nrows * ncols];
    for (r, row) in rows.iter().enumerate() {
        let mut prev = None;
        for word in row {
            let mid = word.x + word.w / 2;
            let (y, x) = if ruled {
                (slot(&grid.rows, word.center()), slot(&grid.columns, mid))
            } else {
                (r, cuts.partition_point(|&p| p < mid))
            };
            let index = y * ncols + x;
            let cell = &mut cells[index];
            if !cell.is_empty()
                && prev.is_none_or(|(i, right)| i != index || word.x > right + height / 5)
            {
                cell.push(' ');
            }
            cell.push_str(word.text);
            prev = Some((index, word.x + word.w));
        }
    }
    if cells.iter().all(|s| s.trim().is_empty()) {
        return Some(Table::default());
    }
    Some(Table { cells, cols: ncols })
}

// The Chinese reader may turn a date separator into the ideograph 一.
// A second reading must agree on every digit in the very same cell, with
// differences confined to numeric punctuation. Never infer a value.
fn suspect(c: char) -> bool {
    matches!(
        c,
        '一' | '·' | '．' | '，' | '、' | '。' | '／' | '：' | '－' | '−' | '﹣'
    )
}

fn confirms(primary: &str, english: &str) -> bool {
    if !primary.contains(suspect) || primary.chars().count() != english.len() || !english.is_ascii()
    {
        return false;
    }
    // Only treat 一 as a leading minus if the second engine sees '-' in
    // that cell and the entire remainder is numeric or arithmetic.
    let signed = primary.starts_with(['一', '－', '−', '﹣']);
    let expression = if signed {
        let Some(rest) = english.strip_prefix('-') else {
            return false;
        };
        rest
    } else {
        english
    };
    if !expression.starts_with(|c: char| c.is_ascii_digit())
        || !expression.ends_with(|c: char| c.is_ascii_digit())
        || (signed && expression.contains(':'))
    {
        return false;
    }

    primary.chars().zip(english.chars()).all(|(a, b)| {
        if a == b {
            return b.is_ascii_digit() || "-+*.,/:".contains(b);
        }
        match a {
            '一' | '－' | '−' | '﹣' => b == '-',
            '·' => "-.".contains(b),
            '．' | '，' | '、' | '。' => ".,".contains(b),
            '／' => b == '/',
            '：' => b == ':',
            _ => false,
        }
    })
}

impl Table {
    pub fn skipped_ink(&self, image: &crate::pixels::Image, grid: &Grid) -> Vec<usize> {
        self.cells
            .iter()
            .enumerate()
            .filter_map(|(i, text)| {
                if !text.is_empty() {
                    return None;
                }
                let (r, c) = (i / self.cols, i % self.cols);
                (grid.rows[r]..grid.rows[r + 1])
                    .any(|y| {
                        let start = y * image.width;
                        image.gray[start + grid.columns[c]..start + grid.columns[c + 1]]
                            .iter()
                            .any(|&v| v < 160)
                    })
                    .then_some(i)
            })
            .collect()
    }

    pub fn fill_skipped(&mut self, second: &Self, skipped: &[usize]) {
        if self.cols == second.cols && self.cells.len() == second.cells.len() {
            for &i in skipped {
                self.cells[i].clone_from(&second.cells[i]);
            }
        }
    }

    pub fn needs_check(&self) -> bool {
        self.cells
            .iter()
            .any(|s| s.contains(suspect) && s.contains(|c: char| c.is_ascii_digit()))
    }
    pub fn check_numbers(&mut self, latin: &Self) {
        if self.cols != latin.cols || self.cells.len() != latin.cells.len() {
            return;
        }
        for (s, b) in self.cells.iter_mut().zip(&latin.cells) {
            if confirms(s, b) {
                s.clone_from(b);
            }
        }
    }
    pub fn tsv(&self) -> String {
        let mut out = String::new();
        for (i, cell) in self.cells.iter().enumerate() {
            if i > 0 {
                out.push_str(if i % self.cols == 0 { "\r\n" } else { "\t" });
            }
            push_cell(&mut out, cell);
        }
        out
    }
}

fn negative_decimal(cell: &str) -> bool {
    let Some(number) = cell.strip_prefix('-') else {
        return false;
    };
    let digits = |s: &str| !s.is_empty() && s.bytes().all(|c| c.is_ascii_digit());
    digits(number)
        || number
            .split_once('.')
            .is_some_and(|(a, b)| digits(a) && digits(b))
}

fn push_cell(out: &mut String, raw: &str) {
    // TSV is pasted as plain text. Never let untrusted OCR insert a row,
    // start a quoted field or evaluate a formula in a spreadsheet.
    let clean = raw.replace(
        |c: char| {
            c.is_control()
                || matches!(c,
        '\u{ad}' | '\u{61c}' | '\u{180e}' | '\u{200b}'..='\u{200f}' |
        '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{206f}' | '\u{feff}')
        },
        " ",
    );
    let s = clean.trim();
    if s.starts_with(['=', '+', '-', '@', '＝', '＋', '－', '＠', '"']) && !negative_decimal(s)
    {
        out.push('\'');
    }
    out.push_str(s);
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn w(text: &str, x: usize, y: usize) -> Value {
        json!({"text":text,"x":x,"y":y,"w":15,"h":14})
    }

    #[test]
    fn keeps_the_first_last_and_empty_rows_columns_and_wrapped_cells() {
        let grid = Grid {
            rows: vec![0, 60, 120, 180, 240, 300],
            columns: vec![0, 100, 200, 300, 400],
        };
        let ocr = json!({"words":[w("First",306,75),w("Item",306,94),
            w("元",122,204), w("金",112,75), w("额",128,75),w("3",308,204)]});
        assert_eq!(
            extract(&ocr, &grid).unwrap().tsv(),
            "\t\t\t\r\n\t金额\t\tFirst Item\r\n\t\t\t\r\n\t元\t\t3\r\n\t\t\t"
        );
        assert_eq!(extract(&json!({"words":[]}), &grid).unwrap().tsv(), "");
    }
    #[test]
    fn borderless_aligns_missing_cells_even_if_ocr_visits_each_column_separately() {
        let ocr = json!({"words":[w("Item",5,3),w("Red",5,32),w("Pen",25,33),w("Qty",110,4),
            w("12",118,60),w("Total",202,3),w("32",211,31),w("42",210,60)]});
        assert_eq!(
            extract(&ocr, &Grid::default()).unwrap().tsv(),
            "Item\tQty\tTotal\r\nRed Pen\t\t32\r\n\t12\t42"
        );
    }
    #[test]
    fn second_scale_never_changes_occupied_or_truly_blank_cells() {
        let mut cells = Table {
            cols: 3,
            cells: vec!["Name".into(), "".into(), "".into()],
        };
        let grid = Grid {
            rows: vec![0, 1],
            columns: vec![0, 1, 2, 3],
        };
        let image = crate::pixels::Image {
            width: 3,
            height: 1,
            gray: vec![0, 0, 255],
        };
        let skipped = cells.skipped_ink(&image, &grid);
        assert_eq!(skipped, [1]);
        let second = Table {
            cols: 3,
            cells: vec!["Other".into(), "商品".into(), "extra".into()],
        };
        cells.fill_skipped(&second, &skipped);
        assert_eq!(cells.tsv(), "Name\t商品\t");
    }

    #[test]
    fn cells_are_plain_text_but_negative_decimals_stay_numeric() {
        for (raw, expected) in [
            (" \u{feff}\u{200b} \t=SUM(A1:A2)", "'=SUM(A1:A2)"),
            ("＋20-1", "'＋20-1"),
            ("＠example", "'＠example"),
            ("@value", "'@value"),
            ("-42", "-42"),
            ("-2.75", "-2.75"),
            ("-2+3", "'-2+3"),
            ("+12", "'+12"),
            ("－5", "'－5"),
            ("\"item", "'\"item"),
            ("X\r\n=1\t@value", "X  =1 @value"),
            (" \u{202f}＝1", "'＝1"),
            ("\u{202e} =1", "'=1"),
        ] {
            let mut out = String::new();
            push_cell(&mut out, raw);
            assert_eq!(out, expected);
        }
    }
    #[test]
    fn date_and_decimal_need_matching_digits_and_positions_in_both_readings() {
        assert!(confirms("2026一11", "2026-11"));
        assert!(confirms("0，50", "0.50"));
        assert!(!confirms("2026一11", "2025-11"));
        assert!(!confirms("2026一11", "202611"));
        assert!(!confirms("一23", "23"));
        assert!(!confirms("23一", "23-"));
        assert!(!confirms("8、8", "8+8"));
        assert!(!confirms("二一五", "2-5"));
        let mut table = Table {
            cols: 2,
            cells: vec!["2026·12".into(), "0．75".into()],
        };
        let latin = Table {
            cols: 2,
            cells: vec!["2026-12".into(), "0.74".into()],
        };
        table.check_numbers(&latin);
        assert_eq!(table.tsv(), "2026-12\t0．75");
    }
    #[test]
    fn automatic_reader_needs_a_confirming_minus_before_a_wholly_numeric_cell() {
        let mut table = Table {
            cols: 3,
            cells: ["一23", "一7+4", "一7.25", "一季度", "一23件", "一"]
                .map(String::from)
                .to_vec(),
        };
        let english = Table {
            cols: 3,
            cells: ["-23", "-7+4", "-7.25", "-123", "-235", "-"]
                .map(String::from)
                .to_vec(),
        };
        assert!(table.needs_check());
        table.check_numbers(&english);
        assert_eq!(table.tsv(), "-23\t'-7+4\t-7.25\r\n一季度\t一23件\t一");
        for (primary, candidate) in [
            ("一23", "123"),
            ("一23", "-24"),
            ("一23", "=23"),
            ("一23", "23"),
            ("一7+4", "-7-4"),
            ("一09:30", "-09:30"),
            ("第一23行", "--23-"),
            ("一月", "-1"),
            ("一A1", "-A1"),
        ] {
            assert!(!confirms(primary, candidate));
        }
        assert!(confirms("−3.5", "-3.5"));
        assert!(confirms("一2．5", "-2.5"));
    }
    #[test]
    fn rejects_grids_that_cannot_fit_the_reply_before_allocating_cells() {
        let grid = Grid {
            rows: (0..800).collect(),
            columns: (0..800).collect(),
        };
        assert_eq!(extract(&json!({"words":[w("x",20,4)]}), &grid), None);
    }
}
