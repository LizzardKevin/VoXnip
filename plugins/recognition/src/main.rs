mod handwriting;
#[path = "../../ocr.rs"]
mod ocr;
#[path = "../../pixels.rs"]
mod pixels;
mod qr;

use handwriting::Reader;
use std::io::{self, BufRead, IsTerminal, Write};

fn main() -> io::Result<()> {
    match std::env::args().nth(1).as_deref() {
        Some("ocr") => {
            pixels::run(ocr::read_image);
            return Ok(());
        }
        Some("qr") => {
            qr::run();
            return Ok(());
        }
        Some("handwriting") => {}
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    }
    let input = io::stdin();
    if input.is_terminal() {
        return Ok(());
    }

    serve(input.lock(), io::stdout().lock(), Reader::new())
}

fn serve(
    input: impl BufRead,
    mut output: impl Write,
    mut reader: Option<Reader>,
) -> io::Result<()> {
    for line in input.lines() {
        let line = line?;
        let result = reader.as_mut().map(|reader| {
            let Ok(strokes) = serde_json::from_str::<Vec<Vec<(i32, i32)>>>(&line) else {
                return handwriting::Reading::default();
            };
            reader.recognize(&strokes)
        });
        serde_json::to_writer(&mut output, &result)?;
        output.write_all(b"\n")?;
        output.flush()?;
    }
    Ok(())
}

#[test]
fn missing_engines_are_distinct_from_an_unrecognized_line() {
    let mut replies = vec![];
    serve(&b"[]\n[[[0,0],[1,1]]]\n"[..], &mut replies, None).unwrap();
    assert_eq!(replies, b"null\nnull\n");
    assert_eq!(
        serde_json::to_string(&handwriting::Reading::default()).unwrap(),
        r#"{"candidates":[],"confident":false}"#
    );
}
