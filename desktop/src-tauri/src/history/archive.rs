//! Fixed slots keep the archive bounded without an index that can get out of
//! sync. Only the header (date, dimensions and offsets) is public. Each payload
//! has its own Windows user protection and role, so a preview can never open
//! the editable source, even if the offsets or file contents are swapped.
use super::{decode, viewport};
use crate::{
    markup::Doc,
    output::{Image, Rendered},
    pin::Pin,
};
use serde::{Deserialize, Serialize};
use std::{
    fs::{self, File},
    io::{self, Read, Seek, SeekFrom, Write},
    path::PathBuf,
    ptr::{null, null_mut},
    sync::{
        atomic::{AtomicBool, Ordering},
        Mutex,
    },
    time::{SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CryptProtectData, CryptUnprotectData, CRYPTPROTECT_UI_FORBIDDEN, CRYPT_INTEGER_BLOB,
    },
};

const LIMIT: usize = 50;
const INVALID: io::ErrorKind = io::ErrorKind::InvalidData;
const MAGIC: &[u8; 4] = b"VXH1";

pub(crate) struct Archive {
    root: PathBuf,
    // Only mutations serialize. All image reads use a single opened file and
    // verify its generation, including when the slot was reused since listing.
    writes: Mutex<()>,
    failed: AtomicBool,
}

#[derive(Serialize, Deserialize, Debug)]
pub(crate) struct Entry {
    pub id: u64,
    pub created: u64,
    pub width: i32,
    pub height: i32,
    pub editable: bool,
    thumb: u32,
    image: u32,
}

fn protected(data: &[u8], id: u64, role: &str, encrypt: bool) -> io::Result<Vec<u8>> {
    let blob = |bytes: &[u8]| -> io::Result<CRYPT_INTEGER_BLOB> {
        Ok(CRYPT_INTEGER_BLOB {
            cbData: bytes.len().try_into().map_err(|_| INVALID)?,
            pbData: bytes.as_ptr().cast_mut(),
        })
    };
    let purpose = format!("VoXnip history v1 {role} {id}");
    let entropy = blob(purpose.as_bytes())?;
    let input = blob(data)?;
    let mut out = CRYPT_INTEGER_BLOB::default();
    // DPAPI owns the returned buffer. No machine-wide scope or interactive UI.
    unsafe {
        let ok = if encrypt {
            CryptProtectData(
                &input,
                null(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        } else {
            CryptUnprotectData(
                &input,
                null_mut(),
                &entropy,
                null(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut out,
            )
        };
        if ok == 0 {
            return Err(io::Error::last_os_error());
        }
        let bytes = std::slice::from_raw_parts(out.pbData, out.cbData as usize).to_vec();
        LocalFree(out.pbData.cast());
        Ok(bytes)
    }
}

fn thumbnail(img: &Image) -> Image {
    let step = (img.width.max(img.height) + 191) / 192;
    let width = (img.width + step - 1) / step;
    let height = (img.height + step - 1) / step;
    let pixels = img
        .pixels
        .chunks_exact(img.width as usize)
        .step_by(step as usize)
        .flat_map(|row| row.iter().step_by(step as usize).copied())
        .collect();
    Image {
        width,
        height,
        pixels,
    }
}

fn png(img: &Image) -> io::Result<Vec<u8>> {
    img.png().map_err(io::Error::other)
}

impl Archive {
    pub fn new(root: PathBuf) -> Self {
        Self {
            root,
            writes: Mutex::new(()),
            failed: AtomicBool::new(false),
        }
    }

    pub fn record(&self, image: &Rendered, source: Option<(&Image, &Doc)>, encoded: Option<&[u8]>) {
        self.failed.store(
            self.save(image, source, encoded).is_err(),
            Ordering::Relaxed,
        );
    }

    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    fn path(&self, slot: usize) -> PathBuf {
        self.root.join(format!("{slot:02}.vxh"))
    }

    fn header(&self, slot: usize) -> io::Result<(Entry, File)> {
        let mut file = File::open(self.path(slot))?;
        let mut prefix = [0; 6];
        file.read_exact(&mut prefix)?;
        let len = u16::from_le_bytes([prefix[4], prefix[5]]) as usize;
        if &prefix[..4] != MAGIC || len > 1024 {
            return Err(INVALID.into());
        }
        let mut header = vec![0; len];
        file.read_exact(&mut header)?;
        let entry: Entry = serde_json::from_slice(&header)?;
        let end = 6 + len as u64 + entry.thumb as u64 + entry.image as u64;
        let size = file.metadata()?.len();
        if entry.id % LIMIT as u64 != slot as u64
            || entry.id > (1u64 << 53) - 1
            || entry.width <= 0
            || entry.height <= 0
            || end > size
            || entry.editable != (end < size)
            || entry.thumb > 256 * 1024
            || size > 1024 * 1024 * 1024
        {
            return Err(INVALID.into());
        }
        Ok((entry, file))
    }

    pub fn list(&self) -> io::Result<Vec<Entry>> {
        let mut entries = Vec::new();
        for slot in 0..LIMIT {
            match self.header(slot) {
                Ok((entry, _)) => entries.push(entry),
                Err(e)
                    if matches!(
                        e.kind(),
                        io::ErrorKind::NotFound
                            | io::ErrorKind::InvalidData
                            | io::ErrorKind::UnexpectedEof
                    ) => {}
                Err(e) => return Err(e),
            }
        }
        entries.sort_unstable_by_key(|e| std::cmp::Reverse(e.id));
        Ok(entries)
    }

    fn open(&self, id: u64) -> io::Result<(Entry, File)> {
        let (entry, file) = self.header((id % LIMIT as u64) as usize)?;
        if entry.id != id {
            return Err(INVALID.into());
        }
        Ok((entry, file))
    }

    pub fn image(&self, id: u64, thumb: bool) -> io::Result<Vec<u8>> {
        let (entry, mut file) = self.open(id)?;
        let (role, size) = if thumb {
            ("thumb", entry.thumb)
        } else {
            file.seek(SeekFrom::Current(entry.thumb as i64))?;
            ("image", entry.image)
        };
        let mut bytes = vec![0; size as usize];
        file.read_exact(&mut bytes)?;
        protected(&bytes, id, role, false)
    }

    pub fn for_edit(&self, id: u64) -> io::Result<Pin> {
        let (entry, mut file) = self.open(id)?;
        if !entry.editable {
            let image = decode(&self.image(id, false)?).ok_or(INVALID)?;
            return Ok(super::flat_pin(image));
        }
        file.seek(SeekFrom::Current(entry.thumb as i64 + entry.image as i64))?;
        let mut data = Vec::new();
        file.read_to_end(&mut data)?;
        let data = protected(&data, id, "source", false)?;
        let split = data.iter().position(|b| *b == b'\n').ok_or(INVALID)?;
        let original = if split + 1 == data.len() {
            decode(&self.image(id, false)?)
        } else {
            decode(&data[split + 1..])
        }
        .ok_or(INVALID)?;
        let doc = Doc::restore(&data[..split], viewport(&original)).ok_or(INVALID)?;
        Ok(Pin { original, doc })
    }

    pub fn remove(&self, id: u64) -> io::Result<()> {
        let _guard = self.writes.lock().unwrap();
        self.open(id)?;
        fs::remove_file(self.path((id % LIMIT as u64) as usize))
    }

    pub fn save(
        &self,
        image: &Rendered,
        source: Option<(&Image, &Doc)>,
        encoded: Option<&[u8]>,
    ) -> io::Result<u64> {
        let _guard = self.writes.lock().unwrap();
        fs::create_dir_all(&self.root)?;
        let entries = self.list()?;
        let slot = (0..LIMIT)
            .find(|n| !entries.iter().any(|e| e.id % LIMIT as u64 == *n as u64))
            .unwrap_or_else(|| (entries.last().unwrap().id % LIMIT as u64) as usize);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_millis() as u64;
        let timestamp = now.max(entries.first().map_or(0, |e| e.id / LIMIT as u64 + 1));
        let id = timestamp * LIMIT as u64 + slot as u64;
        let thumb = protected(&png(&thumbnail(image))?, id, "thumb", true)?;
        let bytes;
        let encoded = match encoded {
            Some(data) => data,
            None => {
                bytes = png(image)?;
                &bytes
            }
        };
        let final_png = protected(encoded, id, "image", true)?;
        let entry = Entry {
            id,
            created: now,
            width: image.width,
            height: image.height,
            editable: source.is_some(),
            thumb: thumb.len() as u32,
            image: final_png.len() as u32,
        };
        let header = serde_json::to_vec(&entry)?;
        let target = self.path(slot);
        let staging = self.root.join("pending.vxh.tmp");
        let result = (|| {
            let mut file = File::create(&staging)?;
            file.write_all(MAGIC)?;
            file.write_all(&(header.len() as u16).to_le_bytes())?;
            file.write_all(&header)?;
            file.write_all(&thumb)?;
            file.write_all(&final_png)?;
            if let Some((original, doc)) = source {
                if original.width != image.width || original.height != image.height {
                    return Err(INVALID.into());
                }
                let mut content = doc.snapshot().ok_or(INVALID)?;
                content.push(b'\n');
                // A selection without any ink has only one set of pixels.
                if !doc.marks().is_empty() {
                    content.extend_from_slice(&png(original)?);
                }
                file.write_all(&protected(&content, id, "source", true)?)?;
            }
            file.flush()?;
            drop(file);
            fs::rename(&staging, target)?;
            Ok(id)
        })();
        if result.is_err() {
            let _ = fs::remove_file(staging);
        }
        result
    }
}
