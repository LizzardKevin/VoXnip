use super::{
    package::{hash_reader, Checks, Contents, LIMIT, RECEIPT},
    Result,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs::{self, File, OpenOptions},
    io::{Read, Write},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, GetFileInformationByHandle, SetFileInformationByHandle,
    BY_HANDLE_FILE_INFORMATION, DELETE, FILE_ATTRIBUTE_REPARSE_POINT, FILE_DISPOSITION_INFO,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_SHARE_READ,
    FILE_SHARE_WRITE,
};

pub fn exists(p: &Path) -> Result<bool> {
    match p.symlink_metadata() {
        Ok(_) => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(_) => Err("occupied".into()),
    }
}

pub fn directory(p: &Path, create: bool) -> Result<File> {
    if create && !exists(p)? {
        fs::create_dir(p).map_err(|_| "occupied")?;
    }
    let f = OpenOptions::new()
        .read(true)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .open(p)
        .map_err(|_| "occupied")?;
    let meta = f.metadata().map_err(|_| "occupied")?;
    if !meta.is_dir() || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0 {
        return Err("invalid".into());
    }
    Ok(f)
}

pub fn guarded(p: &Path, remove: bool) -> Result<File> {
    let file = OpenOptions::new()
        .access_mode(FILE_GENERIC_READ | if remove { DELETE } else { 0 })
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(p)
        .map_err(|_| "occupied")?;
    let meta = file.metadata().map_err(|_| "occupied")?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: file is live, and info has the required Win32 type and size.
    if (remove && meta.permissions().readonly())
        || !meta.is_file()
        || meta.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT != 0
        || unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
        || info.nNumberOfLinks != 1
    {
        return Err("invalid".into());
    }
    Ok(file)
}

pub fn read(p: &Path, remove: bool) -> Result<(File, Vec<u8>)> {
    read_limit(p, remove, LIMIT)
}

fn read_limit(p: &Path, remove: bool, limit: usize) -> Result<(File, Vec<u8>)> {
    let mut file = guarded(p, remove)?;
    let size = file.metadata().map_err(|_| "occupied")?.len();
    if size > limit as u64 {
        return Err("tooLarge".into());
    }
    let mut bytes = Vec::with_capacity(size as usize);
    (&mut file)
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "occupied")?;
    if bytes.len() > limit {
        return Err("tooLarge".into());
    }
    Ok((file, bytes))
}

fn remove(file: File) -> Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    // SAFETY: delete only by the same open handle used for verification.
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&info as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    };
    if ok == 0 {
        return Err("occupied".into());
    }
    Ok(())
}

fn write(p: &Path, data: &[u8]) -> Result<()> {
    let mut f = OpenOptions::new()
        .access_mode(windows_sys::Win32::Storage::FileSystem::FILE_GENERIC_WRITE | DELETE)
        .write(true)
        .create_new(true)
        .share_mode(0)
        .open(p)
        .map_err(|_| "occupied")?;
    if f.write_all(data).and_then(|()| f.sync_all()).is_err() {
        let _ = remove(f);
        return Err("occupied".into());
    }
    Ok(())
}

fn temporary(root: &Path) -> PathBuf {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    root.join(format!(
        ".stage-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

pub fn publish(p: &Path, data: &[u8]) -> Result<()> {
    if data.len() > LIMIT {
        return Err("tooLarge".into());
    }
    let tmp = temporary(p.parent().ok_or("invalid")?);
    write(&tmp, data)?;
    if fs::rename(&tmp, p).is_err() {
        if let Ok((f, bytes)) = read(&tmp, true) {
            if bytes == data {
                let _ = remove(f);
            }
        }
        return Err("occupied".into());
    }
    Ok(())
}

fn directories<T>(files: &BTreeMap<String, T>) -> BTreeSet<PathBuf> {
    files
        .keys()
        .flat_map(|name| {
            Path::new(name)
                .ancestors()
                .skip(1)
                .filter(|p| !p.as_os_str().is_empty())
                .map(Path::to_owned)
        })
        .collect()
}

pub fn stage(path: &Path, files: &Contents) -> Result<()> {
    let tmp = temporary(path.parent().ok_or("invalid")?);
    fs::create_dir(&tmp).map_err(|_| "occupied")?;
    let mut guards = vec![directory(&tmp, false)?];
    let mut dirs = Vec::new();
    let mut created = Vec::new();
    let result = (|| {
        for subdir in directories(files) {
            let p = tmp.join(subdir);
            fs::create_dir(&p).map_err(|_| "occupied")?;
            guards.push(directory(&p, false)?);
            dirs.push(p);
        }
        for (name, bytes) in files {
            let p = tmp.join(name);
            write(&p, bytes)?;
            created.push((p, bytes));
        }
        guards.clear();
        fs::rename(&tmp, path).map_err(|_| "occupied".into())
    })();
    if result.is_err() {
        for (p, bytes) in created {
            if let Ok((f, actual)) = read_limit(&p, true, bytes.len()) {
                if &actual == bytes {
                    let _ = remove(f);
                }
            }
        }
        guards.clear();
        for dir in dirs.into_iter().rev() {
            let _ = fs::remove_dir(dir);
        }
        let _ = fs::remove_dir(tmp);
    }
    result
}

#[derive(Debug)]
pub struct Held {
    dirs: BTreeMap<PathBuf, File>,
    files: Vec<File>,
}

impl Held {
    pub fn open(path: &Path, remove: bool) -> Result<Self> {
        let mut dirs = BTreeMap::new();
        for dir in path
            .ancestors()
            .take(4)
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
        {
            dirs.insert(dir.to_owned(), directory(dir, false)?);
        }
        let receipt = guarded(&path.join(RECEIPT), remove)?;
        Ok(Self {
            dirs,
            files: vec![receipt],
        })
    }

    pub fn receipt(&self) -> &File {
        &self.files[0]
    }

    pub fn check(&mut self, path: &Path, files: &Checks, remove: bool) -> Result<()> {
        let dirs = directories(files);
        for dir in &dirs {
            let p = path.join(dir);
            self.dirs.insert(p.clone(), directory(&p, false)?);
        }
        for (name, (size, digest)) in files {
            let f = guarded(&path.join(name), remove)?;
            if f.metadata().map_err(|_| "occupied")?.len() != *size || hash_reader(&f)? != *digest {
                return Err("invalid".into());
            }
            self.files.push(f);
        }
        // An undeclared DLL next to the entry is dangerous. During removal, leave
        // unrelated files untouched and only delete verified handles.
        if !remove {
            let mut count = 0;
            for dir in self.dirs.keys().filter(|p| p.starts_with(path)) {
                for entry in fs::read_dir(dir).map_err(|_| "occupied")? {
                    entry.map_err(|_| "occupied")?;
                    count += 1;
                }
            }
            if count != files.len() + dirs.len() + 1 {
                return Err("invalid".into());
            }
        }
        Ok(())
    }

    pub fn erase(mut self, path: &Path) -> Result<()> {
        for file in self.files.drain(..).rev() {
            remove(file)?;
        }
        for (p, f) in self.dirs.into_iter().rev() {
            drop(f);
            if p.starts_with(path) {
                let _ = fs::remove_dir(p);
            }
        }
        Ok(())
    }
}
