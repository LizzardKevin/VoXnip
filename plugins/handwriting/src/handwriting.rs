//! Offline handwriting recognition. Each worker owns its COM apartment and
//! language contexts. Only ordered pen coordinates enter the Windows ink API.
use windows::Win32::{
    System::{
        Com::{
            CoCreateInstance, CoInitializeEx, CoUninitialize, CLSCTX_INPROC_SERVER,
            COINIT_MULTITHREADED,
        },
        SystemServices::{LANG_CHINESE, LANG_ENGLISH},
        Variant::{
            InitVariantFromInt32Array, VariantGetElementCount, VariantToInt16Array, VARIANT,
        },
    },
    UI::TabletPC::{
        IInkDisp, IInkRecognitionResult, IInkRecognizer, IInkRecognizerContext, IInkRecognizers,
        IInkStrokes, IRC_Intermediate, IRC_Strong, IRM_DisablePersonalization, IRM_LineMode,
        IRS_NoError, InkDisp, InkRecognitionModes, InkRecognizers,
    },
};

const LIMIT: usize = 5;

#[derive(Default, serde::Serialize)]
pub struct Reading {
    pub candidates: Vec<String>,
    pub confident: bool,
}

struct Apartment;

impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { CoUninitialize() };
    }
}

pub struct Reader {
    english: Option<IInkRecognizerContext>,
    chinese: Option<IInkRecognizerContext>,
    // Must drop after both COM interfaces.
    _apartment: Apartment,
}

// GetDefaultRecognizer silently substitutes a different language when a pack
// is absent. Inspect the primary LANGIDs instead, ignoring regional duplicates
// and the gesture recognizer, which has an empty language list.
fn languages(engine: &IInkRecognizer) -> Option<Vec<i16>> {
    unsafe {
        let ids = engine.Languages().ok()?;
        let mut values = vec![0; VariantGetElementCount(&ids) as usize];
        let mut written = 0;
        VariantToInt16Array(&ids, &mut values, &mut written).ok()?;
        values.truncate(written as usize);
        Some(values)
    }
}

impl Reader {
    pub fn new() -> Option<Self> {
        unsafe {
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            let mut reader = Self {
                english: None,
                chinese: None,
                _apartment: Apartment,
            };
            let installed: IInkRecognizers =
                CoCreateInstance(&InkRecognizers, None, CLSCTX_INPROC_SERVER).ok()?;
            for index in 0..installed.Count().ok()? {
                let Ok(engine) = installed.Item(index) else {
                    continue;
                };
                for id in languages(&engine).unwrap_or_default() {
                    let slot = match id as u32 & 0x3ff {
                        LANG_ENGLISH if reader.english.is_none() => &mut reader.english,
                        LANG_CHINESE if reader.chinese.is_none() => &mut reader.chinese,
                        _ => continue,
                    };
                    let Ok(context) = engine.CreateRecognizerContext() else {
                        break;
                    };
                    let modes = InkRecognitionModes(IRM_LineMode.0 | IRM_DisablePersonalization.0);
                    if context.SetRecognitionFlags(modes).is_ok() {
                        *slot = Some(context);
                    }
                }
            }
            (reader.english.is_some() || reader.chinese.is_some()).then_some(reader)
        }
    }

    pub fn recognize(&mut self, strokes: &[Vec<(i32, i32)>]) -> Reading {
        let Some(line) = Line::measure(strokes) else {
            return Reading::default();
        };
        let Some(ink) = line.ink(strokes) else {
            return Reading::default();
        };
        let en = self.english.as_ref().and_then(|c| read(c, &ink));
        let zh = self.chinese.as_ref().and_then(|c| read(c, &ink));
        line.choose(en, zh)
    }
}

struct Line {
    left: i32,
    top: i32,
    width: u32,
    height: u32,
    strokes: usize,
    columns: usize,
}

impl Line {
    fn measure(strokes: &[Vec<(i32, i32)>]) -> Option<Self> {
        let (mut top, mut bottom) = (i32::MAX, i32::MIN);
        let mut spans = Vec::new();
        for stroke in strokes.iter().filter(|s| !s.is_empty()) {
            let (mut start, mut end) = (i32::MAX, i32::MIN);
            for &(x, y) in stroke {
                start = start.min(x);
                end = end.max(x);
                top = top.min(y);
                bottom = bottom.max(y);
            }
            spans.push((start, end));
        }
        // Count separated columns instead of pen lifts. The crossbar of an
        // H and the dot on an i each belong to the surrounding letter,
        // even when a stroke ends slightly short.
        spans.sort_unstable();
        let &(left, mut right) = spans.first()?;
        let height = bottom.abs_diff(top);
        let mut columns = 1;
        for &(start, end) in &spans[1..] {
            if start > right && start.abs_diff(right) > height / 12 {
                columns += 1;
            }
            right = right.max(end);
        }
        (right > left && bottom > top).then_some(Self {
            left,
            top,
            width: right.abs_diff(left),
            height,
            strokes: spans.len(),
            columns,
        })
    }

    fn ink(&self, strokes: &[Vec<(i32, i32)>]) -> Option<IInkStrokes> {
        // The recognizer expects 0.01 mm units. Normalize handwriting to 1 cm
        // tall, preserving aspect and dots, independent of screen origin and DPI.
        let scale = 1000.0 / f64::from(self.height);
        let coord = |v| (f64::from(v) * scale).round() as i32;
        unsafe {
            let ink: IInkDisp = CoCreateInstance(&InkDisp, None, CLSCTX_INPROC_SERVER).ok()?;
            for stroke in strokes.iter().filter(|s| !s.is_empty()) {
                let xy: Vec<_> = stroke
                    .iter()
                    .flat_map(|&(x, y)| [coord(x.abs_diff(self.left)), coord(y.abs_diff(self.top))])
                    .collect();
                let data = InitVariantFromInt32Array(&xy).ok()?;
                ink.CreateStroke(&data, &VARIANT::default()).ok()?;
            }
            ink.Strokes().ok()
        }
    }

    fn word(&self, text: &str) -> bool {
        let letters = text.bytes().filter(u8::is_ascii_alphabetic).count();
        letters >= 2
            && text.chars().all(|c| c.is_ascii_alphabetic() || c == ' ')
            && self.strokes <= 3 * letters
            && self.width as f64 / self.height as f64 >= 0.28 * letters as f64
    }

    fn choose(&self, en: Option<Match>, zh: Option<Match>) -> Reading {
        // English often sees digits in multi-stroke Chinese. Conversely,
        // the Chinese recognizer can read an entire English word as one glyph.
        let chinese = zh.filter(|m| {
            !m.text.chars().any(han)
                || (self.strokes >= 2
                    && self.width as f64 / self.height as f64
                        <= 2.0 * m.text.chars().count() as f64)
        });
        let prefer_chinese = chinese.as_ref().is_some_and(|m| {
            m.text.chars().any(han)
                && !en.as_ref().is_some_and(|e| self.word(&e.text))
                && (m.strong || !en.as_ref().is_some_and(|e| e.strong))
        });
        let best = if prefer_chinese {
            chinese
        } else {
            en.or(chinese)
        };
        let Some(best) = best else {
            return Reading::default();
        };
        let text = &best.text;
        let confident = if text.chars().any(han) {
            best.strong && text.chars().all(han)
        } else if text.bytes().all(|c| c.is_ascii_digit()) {
            best.strong && self.columns <= text.len() && self.strokes <= 2 * text.len()
        } else {
            // Latin words often share intermediate confidence with a
            // capitalization variant. Never auto-replace an omitted column.
            self.strokes >= 2
                && self.word(text)
                && self.columns <= text.bytes().filter(u8::is_ascii_alphabetic).count()
        };
        let mut candidates = vec![best.text];
        for other in best.alternates {
            if !candidates.contains(&other) {
                candidates.push(other);
            }
        }
        candidates.truncate(LIMIT);
        Reading {
            candidates,
            confident,
        }
    }
}

fn han(c: char) -> bool {
    matches!(c, '\u{3400}'..='\u{4dbf}' | '\u{4e00}'..='\u{9fff}' | '\u{20000}'..='\u{323af}')
}

fn clean(raw: String) -> Option<String> {
    let text = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    let valid = |c: char| c.is_ascii_alphanumeric() || han(c);
    (text.chars().any(valid) && text.chars().all(|c| valid(c) || " .'-".contains(c)))
        .then_some(text)
}

struct Match {
    text: String,
    strong: bool,
    alternates: Vec<String>,
}

fn read(context: &IInkRecognizerContext, strokes: &IInkStrokes) -> Option<Match> {
    unsafe {
        context.putref_Strokes(strokes).ok()?;
        let mut status = IRS_NoError;
        let mut result: Option<IInkRecognitionResult> = None;
        let recognition = context.Recognize(&mut status, &mut result);
        // Detach even on failure so a reused context never retains an old line.
        context.putref_Strokes(None).ok()?;
        recognition.ok()?;
        if status != IRS_NoError {
            return None;
        }
        let result = result?;
        let confidence = result.TopConfidence().ok()?;
        if confidence != IRC_Strong && confidence != IRC_Intermediate {
            return None;
        }
        let text = clean(result.TopString().ok()?.to_string())?;
        let mut alternates = vec![];
        if let Ok(list) = result.AlternatesFromSelection(0, -1, LIMIT as i32) {
            for i in 0..list.Count().unwrap_or(0) {
                if let Some(s) = list
                    .Item(i)
                    .and_then(|a| a.String())
                    .ok()
                    .and_then(|s| clean(s.to_string()))
                {
                    alternates.push(s);
                }
            }
        }
        Some(Match {
            text,
            strong: confidence == IRC_Strong,
            alternates,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(text: &str, strong: bool) -> Option<Match> {
        Some(Match {
            text: text.into(),
            strong,
            alternates: vec![],
        })
    }

    #[test]
    fn script_selection_uses_both_local_engines() {
        let line = Line {
            left: 0,
            top: 0,
            width: 100,
            height: 60,
            strokes: 8,
            columns: 2,
        };
        let reading = line.choose(result("171", false), result("中国", true));
        assert!(reading.confident);
        assert_eq!(reading.candidates, ["中国"]);
        let reading = line.choose(None, result("中国", true));
        assert!(reading.confident);
        assert_eq!(reading.candidates, ["中国"]);
        assert!(line.choose(None, None).candidates.is_empty());
    }

    #[test]
    fn overlapping_strokes_and_dots_count_as_one_letter() {
        let line = Line::measure(&[
            vec![(-100, 0), (-100, 60)],
            vec![(-60, 0), (-60, 60)],
            vec![(-98, 30), (-61, 30)],
            vec![(-40, 20), (-40, 60)],
            vec![(-43, 2)],
        ])
        .unwrap();
        assert_eq!(line.columns, 2);
        let reading = line.choose(result("Hi", false), result("卝", true));
        assert!(reading.confident);
        assert_eq!(reading.candidates, ["Hi"]);
    }

    #[test]
    fn omitted_letters_and_ambiguous_shapes_are_never_automatic() {
        let line = Line::measure(&[
            vec![(0, 0), (10, 45)],
            vec![(20, 0), (30, 45)],
            vec![(40, 0), (50, 45)],
        ])
        .unwrap();
        assert!(!line.choose(result("ab", false), None).confident);
        assert!(line.choose(result("abc", false), None).confident);
        assert!(
            line.choose(result("123", true), result("723", true))
                .confident
        );
        let shape = Line::measure(&[vec![(0, 0), (50, 0), (50, 50), (0, 50), (0, 0)]]).unwrap();
        assert!(
            !shape
                .choose(result("o", true), result("口", true))
                .confident
        );
        assert!(Line::measure(&[vec![], vec![(10, 20)]]).is_none());
        assert!(clean("-".into()).is_none());
        assert_eq!(clean("one\r\ntwo".into()).as_deref(), Some("one two"));
    }
}
