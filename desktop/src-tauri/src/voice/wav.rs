//! Stream uncompressed RIFF/WAVE from the selected file. At most one
//! second of input and one recognition segment are buffered at a time.
use super::{
    installed_dir,
    recognition::{append_segment, segment_len, MAX_SEGMENT},
    session::Session,
    Decoder, Preferences, Transcript, RATE,
};
use std::{
    fs::File,
    io::{BufReader, Read, Seek, SeekFrom},
    path::Path,
};

pub fn transcribe_file(path: &Path, prefs: &Preferences, include_audio: bool) -> super::Reply {
    if !prefs.validate() {
        return Err("failed".into());
    }
    let folder = installed_dir().ok_or("unavailable")?;
    let mut file = BufReader::new(File::open(path).map_err(|_| "failed")?);
    let wave = Wave::open(&mut file)?;
    let session = Session::prepare(folder, prefs.clone())?;
    let mut sound = include_audio.then(Vec::new);
    let text = wave.transcribe(file, &session, sound.as_mut())?;
    Ok(super::Dictation {
        text,
        audio: sound.map(Into::into),
    })
}

struct Wave {
    channels: usize,
    rate: usize,
    width: usize,
    float: bool,
    frames: usize,
}

fn read<const N: usize>(input: &mut impl Read) -> Result<[u8; N], String> {
    let mut buf = [0; N];
    input.read_exact(&mut buf).map_err(|_| "format")?;
    Ok(buf)
}

impl Wave {
    fn open(file: &mut (impl Read + Seek)) -> Result<Self, String> {
        let header = read::<12>(file)?;
        if &header[..4] != b"RIFF" || &header[8..] != b"WAVE" {
            return Err("format".into());
        }
        let end = 8 + u64::from(u32::from_le_bytes(header[4..8].try_into().unwrap()));
        if end > file.seek(SeekFrom::End(0)).map_err(|_| "failed")? {
            return Err("format".into());
        }
        let mut pos = 12;
        let mut format = None;
        while pos + 8 <= end {
            file.seek(SeekFrom::Start(pos)).map_err(|_| "failed")?;
            let chunk = read::<4>(file)?;
            let size = u32::from_le_bytes(read(file)?) as u64;
            pos += 8 + size;
            if pos > end {
                return Err("format".into());
            }
            pos += size % 2;
            match &chunk {
                b"fmt " if size >= 16 => {
                    let mut tag = u16::from_le_bytes(read(file)?);
                    let channels = u16::from_le_bytes(read(file)?) as usize;
                    let rate = u32::from_le_bytes(read(file)?) as usize;
                    let _avg_bytes = read::<4>(file)?;
                    let alignment = u16::from_le_bytes(read(file)?) as usize;
                    let bits = u16::from_le_bytes(read(file)?);
                    if tag == 0xfffe && size >= 40 {
                        let ext = read::<24>(file)?;
                        if u16::from_le_bytes([ext[0], ext[1]]) < 22
                            || ext[10..] != [0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113]
                        {
                            return Err("format".into());
                        }
                        tag = u16::from_le_bytes([ext[8], ext[9]]);
                    }
                    let width = bits as usize / 8;
                    if !matches!((tag, bits), (1, 8 | 16 | 24 | 32) | (3, 32 | 64))
                        || !(1..=8).contains(&channels)
                        || !(8_000..=192_000).contains(&rate)
                        || alignment != channels * width
                    {
                        return Err("format".into());
                    }
                    format = Some(Self {
                        channels,
                        rate,
                        width,
                        float: tag == 3,
                        frames: 0,
                    });
                }
                b"data" => {
                    let mut wave = format.ok_or("format")?;
                    let frame = wave.width * wave.channels;
                    if !(size as usize).is_multiple_of(frame) {
                        return Err("format".into());
                    }
                    wave.frames = size as usize / frame;
                    if wave.frames > wave.rate * 30 * 60 {
                        return Err("tooLong".into());
                    }
                    if wave.frames == 0 {
                        return Err("silent".into());
                    }
                    return Ok(wave);
                }
                _ => (),
            }
        }
        Err("format".into())
    }

    fn sample(&self, bytes: &[u8]) -> Result<f32, String> {
        let value = match (self.float, bytes) {
            (false, [n]) => (*n as f32 - 128.) / 128.,
            (false, [lo, hi]) => i16::from_le_bytes([*lo, *hi]) as f32 / 32768.,
            (false, [lo, mid, hi]) => i32::from_le_bytes([0, *lo, *mid, *hi]) as f32 / 2147483648.,
            (false, _) => i32::from_le_bytes(bytes.try_into().unwrap()) as f32 / 2147483648.,
            (true, [a, b, c, d]) => f32::from_le_bytes([*a, *b, *c, *d]),
            (true, _) => f64::from_le_bytes(bytes.try_into().unwrap()) as f32,
        };
        if !value.is_finite() {
            return Err("format".into());
        }
        Ok(value.clamp(-1., 1.))
    }

    // Accumulate the exact overlap of each input frame with each output
    // interval. Reset only on whole-second boundaries, including for 44.1 kHz.
    fn convert(&self, bytes: &[u8], mono: &mut Vec<f32>) -> Result<(), String> {
        let (mut sum, mut filled) = (0., 0);
        for frame in bytes.chunks_exact(self.width * self.channels) {
            let mut value = 0.;
            for channel in frame.chunks_exact(self.width) {
                value += self.sample(channel)?;
            }
            value /= self.channels as f32;
            let mut remaining = RATE;
            while remaining > 0 {
                let taken = remaining.min(self.rate - filled);
                sum += value * taken as f32;
                filled += taken;
                remaining -= taken;
                if filled == self.rate {
                    mono.push(sum / self.rate as f32);
                    sum = 0.;
                    filled = 0;
                }
            }
        }
        Ok(())
    }

    fn transcribe(
        &self,
        mut input: impl Read,
        decoder: &impl Decoder,
        mut sound: Option<&mut Vec<i16>>,
    ) -> Transcript {
        let mut text = String::new();
        let mut frames = self.frames;
        let frame = self.channels * self.width;
        let mut block = vec![0; self.rate.min(frames) * frame];
        let mut audio = Vec::with_capacity(MAX_SEGMENT + RATE);
        while frames > 0 {
            let n = self.rate.min(frames);
            let bytes = &mut block[..n * frame];
            input.read_exact(bytes).map_err(|_| "format")?;
            self.convert(bytes, &mut audio)?;
            frames -= n;
            while !audio.is_empty() && (frames == 0 || audio.len() > MAX_SEGMENT) {
                let cut = segment_len(&audio);
                if let Some(pcm) = sound.as_mut() {
                    if pcm.len() + cut > super::MAX_REPLAY_SAMPLES {
                        return Err("replayLong".into());
                    }
                    pcm.extend(super::pcm(&audio[..cut]));
                }
                match decoder.decode(&audio[..cut]) {
                    Ok(part) => append_segment(&mut text, &part),
                    Err(e) if e == "silent" => (),
                    Err(e) => return Err(e),
                }
                audio.drain(..cut);
            }
        }
        if text.is_empty() {
            Err("silent".into())
        } else {
            Ok(text)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, io::Cursor};

    fn riff(rate: u32, channels: u16, tag: u16, bits: u16, audio: &[u8]) -> Vec<u8> {
        let frame = channels * bits / 8;
        let mut v = b"RIFF....WAVEJUNK\x03\0\0\0abc\0fmt \x10\0\0\0".to_vec();
        v.extend(tag.to_le_bytes());
        v.extend(channels.to_le_bytes());
        v.extend(rate.to_le_bytes());
        v.extend((rate * u32::from(frame)).to_le_bytes());
        v.extend(frame.to_le_bytes());
        v.extend(bits.to_le_bytes());
        v.extend(b"data");
        v.extend((audio.len() as u32).to_le_bytes());
        v.extend(audio);
        let n = v.len() as u32 - 8;
        v[4..8].copy_from_slice(&n.to_le_bytes());
        v
    }

    #[test]
    fn stereo_and_non_integral_rate_do_not_drift() {
        let frames = [16384_i16.to_le_bytes(), 0_i16.to_le_bytes()]
            .concat()
            .repeat(44_100);
        let mut file = Cursor::new(riff(44100, 2, 1, 16, &frames));
        let wave = Wave::open(&mut file).unwrap();
        let mut mono = vec![];
        wave.convert(&frames, &mut mono).unwrap();
        assert_eq!(mono, vec![0.25; RATE]);
    }

    #[test]
    fn handles_integer_float_and_extensible_pcm() {
        for (tag, bits, bytes) in [
            (1, 8, vec![64]),
            (1, 24, vec![0, 0, 192]),
            (1, 32, (-1073741824_i32).to_le_bytes().to_vec()),
            (3, 32, (-0.5_f32).to_le_bytes().to_vec()),
            (3, 64, (-0.5_f64).to_le_bytes().to_vec()),
        ] {
            let mut file = Cursor::new(riff(8000, 1, tag, bits, &bytes));
            let wave = Wave::open(&mut file).unwrap();
            let mut mono = vec![];
            wave.convert(&bytes, &mut mono).unwrap();
            assert_eq!(mono, [-0.5, -0.5]);
        }
        let mut bytes = riff(16000, 1, 0xfffe, 16, &[0, 128]);
        bytes[28] = 40;
        bytes.splice(
            48..48,
            [
                22, 0, 16, 0, 0, 0, 0, 0, 1, 0, 0, 0, 0, 0, 16, 0, 128, 0, 0, 170, 0, 56, 155, 113,
            ],
        );
        bytes[4] += 24;
        let mut file = Cursor::new(bytes);
        let wave = Wave::open(&mut file).unwrap();
        assert_eq!(wave.sample(&[0, 128]).unwrap(), -1.);
    }

    #[test]
    fn reject_truncation_invalid_layout_compression_and_non_finite_float() {
        let valid = riff(16000, 1, 1, 16, &[0; 32]);
        for len in 0..valid.len() {
            assert!(Wave::open(&mut Cursor::new(&valid[..len])).is_err());
        }
        for bad in [
            riff(0, 1, 1, 16, &[0; 4]),
            riff(16000, 0, 1, 16, &[0; 4]),
            riff(16000, 2, 1, 16, &[0; 3]),
            riff(16000, 1, 7, 8, &[0; 4]),
        ] {
            assert_eq!(
                Wave::open(&mut Cursor::new(bad)).err().as_deref(),
                Some("format")
            );
        }
        let mut float = Cursor::new(riff(16000, 1, 3, 32, &[0; 4]));
        let wave = Wave::open(&mut float).unwrap();
        assert!(wave.sample(&f32::NAN.to_le_bytes()).is_err());
        let mut too_long = riff(8000, 1, 1, 8, &[]);
        let n = 8000u32 * 1800 + 1;
        too_long[52..56].copy_from_slice(&n.to_le_bytes());
        too_long[4..8].copy_from_slice(&(n + 48).to_le_bytes());
        too_long.resize(n as usize + 56, 0);
        assert_eq!(
            Wave::open(&mut Cursor::new(too_long)).err().as_deref(),
            Some("tooLong")
        );
    }

    #[test]
    fn segmentation_preserves_duration_skips_silence_and_joins_text() {
        let count = Cell::new(0);
        let seen = Cell::new(0);
        let decoder = |samples: &[f32]| {
            assert!(samples.len() <= MAX_SEGMENT);
            count.set(count.get() + samples.len());
            seen.set(seen.get() + 1);
            match seen.get() {
                1 => Ok("Test".to_string()),
                2 => Err("silent".to_string()),
                _ => Ok("complete".to_string()),
            }
        };
        let mut file = Cursor::new(riff(8000, 1, 1, 8, &vec![128; 8000 * 60]));
        let wave = Wave::open(&mut file).unwrap();
        assert_eq!(
            wave.transcribe(file, &decoder, None).unwrap(),
            "Test complete"
        );
        assert_eq!(count.get(), RATE * 60);
    }
}
