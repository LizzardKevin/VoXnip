use super::*;

const WAIT: Duration = Duration::from_secs(5);

// Tests never open the default device, including on developer machines.
struct SampleInput {
    frames: Vec<f32>,
    events: Sender<&'static str>,
}

impl Input for SampleInput {
    fn start(&mut self) -> Result<(), String> {
        self.events.send("start").unwrap();
        Ok(())
    }

    fn drain(&mut self, audio: &mut Vec<f32>) -> Result<(), String> {
        if !self.frames.is_empty() {
            audio.append(&mut self.frames);
            self.events.send("frames").unwrap();
        }
        Ok(())
    }

    fn stop(&mut self) -> Result<(), String> {
        self.events.send("stop").unwrap();
        Ok(())
    }
}

impl Drop for SampleInput {
    fn drop(&mut self) {
        let _ = self.events.send("released");
    }
}

impl<F: Fn(&[f32]) -> Transcript> Decoder for F {
    fn decode(&self, audio: &[f32]) -> Transcript {
        self(audio)
    }
}

fn sample(frames: Vec<f32>) -> (SampleInput, Receiver<&'static str>) {
    let (events, rx) = mpsc::channel();
    (SampleInput { frames, events }, rx)
}

fn expect(rx: &Receiver<&str>, event: &str) {
    assert_eq!(rx.recv_timeout(WAIT).unwrap(), event);
}

fn never(_: &[f32]) -> Transcript {
    panic!("cancelled or empty input must not be decoded");
}

#[test]
fn warms_while_held_but_decodes_only_after_release() {
    let (mic, events) = sample(vec![0.25; RATE]);
    let (ready, prepared) = mpsc::channel();
    let (sent, decoded) = mpsc::channel();
    let note = Recording::spawn(
        true,
        move || Ok(mic),
        move || {
            ready.send(()).unwrap();
            Ok(move |audio: &[f32]| {
                sent.send(audio.len()).unwrap();
                Ok("语音标注".into())
            })
        },
    )
    .unwrap();
    expect(&events, "start");
    expect(&events, "frames");
    prepared.recv_timeout(WAIT).unwrap();
    assert_eq!(note.level(), 0.5);
    assert!(decoded.try_recv().is_err());
    let result = note.finish();
    expect(&events, "stop");
    expect(&events, "released");
    assert_eq!(decoded.recv_timeout(WAIT).unwrap(), RATE);
    let reply = result.recv_timeout(WAIT).unwrap().unwrap();
    assert_eq!(reply.text, "语音标注");
    assert_eq!(reply.audio.unwrap().len(), RATE);
    assert!(result.recv_timeout(WAIT).is_err());
}

#[test]
fn release_during_open_does_not_start_late() {
    let (mic, events) = sample(vec![0.5; RATE]);
    let (started, opening) = mpsc::channel();
    let (proceed, resume) = mpsc::channel();
    let note = Recording::spawn(
        false,
        move || {
            started.send(()).unwrap();
            resume.recv_timeout(WAIT).unwrap();
            Ok(mic)
        },
        || Ok(never),
    )
    .unwrap();
    opening.recv_timeout(WAIT).unwrap();
    let result = note.finish();
    proceed.send(()).unwrap();
    expect(&events, "released");
    assert_eq!(result.recv_timeout(WAIT).unwrap(), Err("silent".into()));
}

#[test]
fn dropping_while_loading_releases_the_device_immediately() {
    let (mic, events) = sample(vec![0.25; RATE]);
    let (started, loading) = mpsc::channel();
    let (proceed, resume) = mpsc::channel();
    let (done, closed) = mpsc::channel();
    let note = Recording::spawn(
        false,
        move || Ok(mic),
        move || {
            started.send(()).unwrap();
            resume.recv_timeout(WAIT).unwrap();
            Ok(move |_: &[f32]| {
                done.send(()).unwrap();
                Ok(String::new())
            })
        },
    )
    .unwrap();
    expect(&events, "start");
    expect(&events, "frames");
    loading.recv_timeout(WAIT).unwrap();
    drop(note);
    expect(&events, "stop");
    expect(&events, "released");
    proceed.send(()).unwrap();
    assert_eq!(
        closed.recv_timeout(WAIT),
        Err(RecvTimeoutError::Disconnected)
    );
}

#[test]
fn silence_and_short_accidental_clicks_skip_loading() {
    for frames in [vec![0.0; RATE], vec![0.1; MIN_SAMPLES - 1]] {
        let (mic, events) = sample(frames);
        let note = Recording::spawn(
            false,
            move || Ok(mic),
            || Err::<fn(&[f32]) -> Transcript, _>("failed".into()),
        )
        .unwrap();
        expect(&events, "start");
        expect(&events, "frames");
        assert_eq!(
            note.finish().recv_timeout(WAIT).unwrap(),
            Err("silent".into())
        );
    }
}

#[test]
fn device_and_component_failures_return_distinct_errors() {
    let (tx, rx) = mpsc::channel();
    let note = Recording::spawn(
        false,
        move || {
            tx.send(()).unwrap();
            Err::<SampleInput, _>("microphone".into())
        },
        || Ok(never),
    )
    .unwrap();
    rx.recv_timeout(WAIT).unwrap();
    assert_eq!(
        note.finish().recv_timeout(WAIT).unwrap(),
        Err("microphone".into())
    );
    let (mic, events) = sample(vec![0.25; RATE]);
    let note = Recording::spawn(
        false,
        move || Ok(mic),
        || Err::<fn(&[f32]) -> Transcript, _>("unavailable".into()),
    )
    .unwrap();
    expect(&events, "start");
    expect(&events, "frames");
    assert_eq!(
        note.finish().recv_timeout(WAIT).unwrap(),
        Err("unavailable".into())
    );
    expect(&events, "stop");
    expect(&events, "released");
}

#[test]
fn expired_result_cannot_be_delivered_to_the_next_note() {
    let (mic, events) = sample(vec![0.1; RATE]);
    let (proceed, resume) = mpsc::channel();
    let (done, closed) = mpsc::channel();
    let first = Recording::spawn(
        false,
        move || Ok(mic),
        move || {
            Ok(move |_: &[f32]| {
                resume.recv_timeout(WAIT).unwrap();
                done.send(()).unwrap();
                Ok("过期".into())
            })
        },
    )
    .unwrap();
    expect(&events, "start");
    expect(&events, "frames");
    drop(first.finish());
    expect(&events, "stop");
    expect(&events, "released");
    let (mic, events) = sample(vec![0.2; RATE]);
    let next =
        Recording::spawn(false, move || Ok(mic), || Ok(|_: &[f32]| Ok("本次".into()))).unwrap();
    expect(&events, "start");
    expect(&events, "frames");
    let result = next.finish();
    proceed.send(()).unwrap();
    closed.recv_timeout(WAIT).unwrap();
    let reply = result.recv_timeout(WAIT).unwrap().unwrap();
    assert_eq!(reply.text, "本次");
    assert!(reply.audio.is_none());
    assert!(result.recv_timeout(WAIT).is_err());
}
