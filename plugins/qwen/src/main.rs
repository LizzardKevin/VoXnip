use serde::Deserialize;
use serde_json::{json, Value};
use std::io::{self, BufRead, Read, Write};

mod compact;
mod engine;
mod glossary;

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default)]
struct Settings {
    compact: bool,
    #[serde(flatten)]
    terms: glossary::Presets,
}

fn reply(out: &mut impl Write, result: Result<Value, &'static str>) -> io::Result<()> {
    let line = result.unwrap_or_else(|error| json!({"error":error}));
    writeln!(out, "{line}")?;
    out.flush()
}

fn run() -> io::Result<()> {
    let mut session = false;
    let mut cpu = false;
    let mut out = io::stdout().lock();
    for arg in std::env::args_os().skip(1) {
        if arg == "--session" {
            session = true;
        } else if arg == "--cpu" {
            cpu = true;
        } else {
            return reply(&mut out, Err("invalid"));
        }
    }
    let settings = std::env::var_os("VOXNIP_PLUGIN_SETTINGS").unwrap_or_else(|| "{}".into());
    let settings = settings.to_str().unwrap_or("");
    let mut engine = engine::Engine::new(cpu);
    let mut input = io::stdin().lock();
    let limit = if std::env::var_os("VOXNIP_AGENT_VISION").is_some_and(|p| !p.is_empty()) {
        16 * 1024 * 1024 + 4096
    } else {
        128 * 1024
    };
    loop {
        let mut line = Vec::new();
        let mut frame = input.by_ref().take(limit + 1);
        if session {
            if frame.read_until(b'\n', &mut line)? == 0 {
                return Ok(());
            }
        } else {
            frame.read_to_end(&mut line)?;
        }
        let result = if line.len() as u64 > limit {
            if session && !line.ends_with(b"\n") {
                input.skip_until(b'\n')?;
            }
            Err("invalid")
        } else {
            compact::harness::execute(&line, settings, &mut |ctx, request| {
                engine.infer(ctx, request)
            })
        };
        reply(&mut out, result)?;
        if !session {
            return Ok(());
        }
    }
}

fn main() {
    // A closed pipe is cancellation. Drop the engine without logging any data.
    let _ = run();
}
