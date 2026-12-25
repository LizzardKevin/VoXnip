//! Background jobs return to the owning overlay. Only that thread can
//! update the clipboard after checking its original sequence and focus.
use crate::{
    markup::replay::Replay,
    output::{self, Rendered},
    plugins::{self, Kind},
};
use std::{
    fs::{self, File},
    io::Write,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, TryRecvError},
        Arc,
    },
};

pub(super) enum ResultView {
    Text(plugins::image::Recognition),
    Processed(plugins::image::Outcome),
    Files(Bundle),
}

pub(super) struct Job {
    result: Receiver<Result<ResultView, String>>,
    cancelled: Arc<AtomicBool>,
}
impl Drop for Job {
    fn drop(&mut self) {
        self.cancelled.store(true, Ordering::Release);
    }
}
impl Job {
    fn start(
        work: impl FnOnce(&AtomicBool) -> Result<ResultView, String> + Send + 'static,
    ) -> Result<Self, String> {
        let cancelled = Arc::new(AtomicBool::new(false));
        let signal = cancelled.clone();
        let (tx, result) = mpsc::channel();
        std::thread::Builder::new()
            .name("capture-output".into())
            .spawn(move || {
                let _ = tx.send(work(&signal));
            })
            .map_err(|e| e.to_string())?;
        Ok(Self { result, cancelled })
    }
    pub fn export(
        movie: Replay,
        dir: PathBuf,
        agent: bool,
        with_text: bool,
    ) -> Result<Self, String> {
        Self::start(move |cancel| {
            Bundle::create(movie, &dir, agent, with_text, cancel).map(ResultView::Files)
        })
    }
    pub fn describe(image: Rendered, language: String) -> Result<Self, String> {
        Self::start(move |cancel| {
            let png = image.png()?;
            if cancel.load(Ordering::Acquire) {
                return Err("cancelled".into());
            }
            let text = crate::compact::describe(png, &language, cancel).map_err(|code| {
                match code.as_str() {
                    "imageSize" => "imageSize",
                    _ => "visionFailed",
                }
                .to_owned()
            })?;
            Ok(ResultView::Text(plugins::image::Recognition {
                text,
                words: vec![],
            }))
        })
    }

    pub fn selected(
        kind: Kind,
        input: plugins::image::SelectedText,
        size: [i32; 2],
        dictionary: Vec<String>,
        pair: Option<plugins::LanguagePair>,
    ) -> Result<Self, String> {
        Self::start(move |cancel| {
            plugins::image::process(
                kind,
                plugins::image::SelectionInput::Text(input),
                size,
                cancel,
                &dictionary,
                pair,
            )
            .map(ResultView::Processed)
        })
    }

    pub fn read(
        kind: Kind,
        image: Rendered,
        dictionary: Vec<String>,
        pair: Option<crate::plugins::LanguagePair>,
        language: &str,
    ) -> Result<Self, String> {
        let language = language.to_owned();
        Self::start(move |cancel| {
            let png = image.png()?;
            if cancel.load(Ordering::Acquire) {
                return Err("cancelled".into());
            }
            if kind.selection_action() {
                return plugins::image::process(
                    kind,
                    plugins::image::SelectionInput::Pixels(&png, &language),
                    [image.width, image.height],
                    cancel,
                    &dictionary,
                    pair,
                )
                .map(ResultView::Processed);
            }
            let text = plugins::image::recognize(kind, &png, Some(cancel))?;
            Ok(ResultView::Text(text))
        })
    }
    pub fn poll(&self) -> Option<Result<ResultView, String>> {
        match self.result.try_recv() {
            Ok(reply) => Some(reply),
            Err(TryRecvError::Empty) => None,
            Err(TryRecvError::Disconnected) => Some(Err("failed".into())),
        }
    }
}

pub(super) struct Bundle {
    folder: PathBuf,
    pub agent: bool,
    pub draft: String,
    kept: bool,
}
impl Drop for Bundle {
    fn drop(&mut self) {
        if !self.kept {
            for name in [
                "Motion.jpg",
                "clip.mp4",
                "screen.png",
                "timeline.json",
                "brief.md",
                "voice.wav",
            ] {
                let _ = fs::remove_file(self.folder.join(name));
            }
            let _ = fs::remove_dir(&self.folder);
        }
    }
}

impl Bundle {
    pub fn keep(&mut self) {
        self.kept = true
    }
    pub fn attachments(&self) -> [PathBuf; 2] {
        [self.folder.join("screen.png"), self.folder.join("clip.mp4")]
    }
    fn create(
        mut movie: Replay,
        root: &Path,
        agent: bool,
        with_text: bool,
        cancel: &AtomicBool,
    ) -> Result<Self, String> {
        if !root.is_absolute() {
            return Err("保存路径不可用".into());
        }
        let project = root.join("VoXnip");
        fs::create_dir_all(&project).map_err(|e| e.to_string())?;
        let folder = project.join(output::file_stem());
        fs::create_dir(&folder).map_err(|e| e.to_string())?;
        let mut bundle = Self {
            folder,
            agent,
            draft: String::new(),
            kept: false,
        };
        let path = &bundle.folder;
        if agent && !with_text {
            movie.omit_text()
        }
        let timeline = movie.timeline()?;
        let cover = &movie.cover;
        voxnip_media::encode(
            path,
            cover.width as u32,
            cover.height as u32,
            &cover.pixels,
            movie.duration,
            &movie.sound,
            &timeline,
            |ms, pixels| {
                if cancel.load(Ordering::Acquire) {
                    return Err("cancelled".into());
                }
                movie.render(ms, pixels)
            },
        )?;
        if cancel.load(Ordering::Acquire) {
            return Err("cancelled".into());
        }
        let write = |name: &str, data: &[u8]| {
            File::create_new(path.join(name))
                .and_then(|mut f| f.write_all(data))
                .map_err(|e| e.to_string())
        };
        write("screen.png", &cover.png()?)?;
        write("timeline.json", timeline.as_bytes())?;
        let mut brief=String::from("# VoXnip\n\n[最终截图](screen.png) · [标注回放](clip.mp4) · [实况原件](Motion.jpg) · [时间与位置](timeline.json)");
        if !movie.sound.is_empty() {
            write("voice.wav", &wav(&movie.sound))?;
            brief.push_str(" · [讲解音轨](voice.wav)");
        }
        brief.push_str("\n\n坐标从图片左上角起算，依次是横坐标、纵坐标、宽、高，单位为像素。\n\n");
        for line in movie.notes.lines() {
            brief.push_str("> ");
            brief.push_str(line);
            brief.push('\n');
        }
        write("brief.md", brief.as_bytes())?;
        if agent && with_text {
            bundle.draft = movie.notes;
        }
        Ok(bundle)
    }
}

fn wav(samples: &[i16]) -> Vec<u8> {
    let size = std::mem::size_of_val(samples) as u32;
    let mut data = Vec::with_capacity(44 + size as usize);
    data.extend_from_slice(b"RIFF");
    data.extend_from_slice(&(36 + size).to_le_bytes());
    data.extend_from_slice(b"WAVEfmt ");
    for value in [16u32, 0x00010001, 16_000, 32_000, 0x00100002] {
        data.extend_from_slice(&value.to_le_bytes());
    }
    data.extend_from_slice(b"data");
    data.extend_from_slice(&size.to_le_bytes());
    data.extend_from_slice(bytemuck::cast_slice(samples));
    data
}

pub(super) fn scroll(
    bounds: [i32; 4],
    options: &super::Options,
    sequence: u32,
) -> Result<(), String> {
    use crate::{
        markup::{Doc, Rect},
        pin,
    };
    use std::ptr::null_mut;
    use windows_sys::{core::w, Win32::UI::WindowsAndMessaging::*};
    let Some(image) = plugins::image::scroll(bounds, &options.lang)
        .map_err(|_| super::toolbar::tr(&options.lang, "长截图失败，请重新框选"))?
    else {
        return Ok(());
    };
    let mut doc = Doc::default();
    doc.fix_crop(Rect {
        x: 0,
        y: 0,
        w: image.width,
        h: image.height,
    });
    let result = Rendered(image);
    let mut encoded = None;
    // A message-only clipboard owner cannot be captured or steal focus.
    unsafe {
        let hwnd = CreateWindowExW(
            0,
            w!("STATIC"),
            std::ptr::null(),
            0,
            0,
            0,
            0,
            0,
            HWND_MESSAGE,
            null_mut(),
            null_mut(),
            null_mut(),
        );
        if !hwnd.is_null() {
            let dir = options
                .editor
                .auto_save
                .then(|| Path::new(&options.editor.folder));
            encoded = result
                .finish(hwnd, Some(sequence), dir)
                .ok()
                .map(|receipt| receipt.png)
                .filter(|png| !png.is_empty());
            DestroyWindow(hwnd);
        }
    }
    // The complete image stays available even if another app copied meanwhile.
    crate::history::remember(
        options,
        &result,
        Some((&result.0, &doc)),
        encoded.as_deref(),
    );
    pin::open(
        pin::Pin {
            original: result.0,
            doc,
        },
        options.clone(),
        bounds[0],
        bounds[1],
    )
}
