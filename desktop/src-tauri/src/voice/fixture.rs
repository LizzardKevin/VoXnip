//! Test-only replacement for the audio device. The real, verified speech
//! backend consumes mono 16 kHz f32le frames supplied by the desktop lab.
use super::Input;
use std::{path::Path, time::Instant};

pub(super) struct Source {
    values: Vec<f32>,
    start: Instant,
}

impl Source {
    pub fn open(path: &Path) -> Result<Self, String> {
        let data = std::fs::read(path).map_err(|_| "microphone")?;
        let (values, padding) = data.as_chunks::<4>();
        if !padding.is_empty() {
            return Err("microphone".into());
        }
        Ok(Self {
            values: values.iter().copied().map(f32::from_le_bytes).collect(),
            start: Instant::now(),
        })
    }
}

impl Input for Source {
    fn start(&mut self) -> Result<(), String> {
        self.start = Instant::now();
        Ok(())
    }
    fn drain(&mut self, audio: &mut Vec<f32>) -> Result<(), String> {
        // Match the microphone clock, including periods of silence. The
        // production level meter reads the same samples as the decoder.
        let end = ((self.start.elapsed().as_secs_f64() * 16_000.) as usize).min(self.values.len());
        audio.extend_from_slice(&self.values[audio.len()..end]);
        Ok(())
    }
    fn stop(&mut self) -> Result<(), String> {
        Ok(())
    }
}
