use crate::component_file::{self, check, plain};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Write},
    os::windows::fs::OpenOptionsExt,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::Storage::FileSystem::{FILE_FLAG_OPEN_REPARSE_POINT, FILE_SHARE_READ};

mod download;

const LICENSES: &[(&str, &str)] = &[
    ("SenseVoice.txt", include_str!("licenses/SenseVoice.txt")),
    ("sherpa-onnx.txt", include_str!("licenses/sherpa-onnx.txt")),
    ("onnxruntime.txt", include_str!("licenses/onnxruntime.txt")),
];

// This manifest is compiled into the application, never read from the package.
fn files() -> impl Iterator<Item = (&'static str, u64, &'static str)> {
    include_str!("files.txt").lines().map(|line| {
        let mut fields = line.split_whitespace();
        (
            fields.next().unwrap(),
            fields.next().unwrap().parse().unwrap(),
            fields.next().unwrap(),
        )
    })
}

fn destination() -> Option<PathBuf> {
    Some(component_file::root()?.join("voice/sensevoice-v1"))
}

fn present(dir: &Path) -> bool {
    dir.symlink_metadata()
        .is_ok_and(|m| m.is_dir() && plain(&m))
        && files().all(|(name, size, _)| {
            dir.join(name)
                .symlink_metadata()
                .is_ok_and(|m| m.is_file() && plain(&m) && m.len() == size)
        })
}

/// Fast layout check for the editor. All bytes are checked on the worker
/// before any code or model files can be loaded.
pub fn installed_dir() -> Option<PathBuf> {
    destination().filter(|dir| present(dir))
}

// Keep these handles open until DLL/model loading is complete. Deny concurrent
// writes and replacement; only ask for DELETE access when actually uninstalling.
pub(super) fn verify(dir: &Path, remove: bool) -> io::Result<Vec<File>> {
    if !present(dir) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    files()
        .map(|(name, size, hash)| component_file::open(&dir.join(name), size, &[hash], remove))
        .collect()
}

fn cancelled(cancel: &AtomicBool) -> Result<(), String> {
    if cancel.load(Ordering::Relaxed) {
        Err("cancelled".into())
    } else {
        Ok(())
    }
}

pub fn install(cancel: &AtomicBool) -> Result<(), String> {
    install_to(&destination().ok_or("unavailable")?, None, cancel)
}

pub fn install_from(folder: &Path) -> Result<(), String> {
    install_to(
        &destination().ok_or("unavailable")?,
        Some(folder),
        &AtomicBool::new(false),
    )
}

fn import(dir: &Path, source: &Path) -> io::Result<()> {
    for (name, size, _) in
        files().filter(|(name, _, _)| !LICENSES.iter().any(|(license, _)| license == name))
    {
        let mut file = OpenOptions::new()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
            .open(source.join(name))?;
        let metadata = file.metadata()?;
        if !plain(&metadata) || !metadata.is_file() || metadata.len() != size {
            return Err(io::ErrorKind::InvalidData.into());
        }
        io::copy(&mut file, &mut File::create_new(dir.join(name))?)?;
    }
    Ok(())
}

fn install_to(target: &Path, source: Option<&Path>, cancel: &AtomicBool) -> Result<(), String> {
    cancelled(cancel)?;
    if target.try_exists().map_err(|_| "failed")? {
        return verify(target, false)
            .map(drop)
            .map_err(|_| "occupied".into());
    }
    let parent = target.parent().ok_or("failed")?;
    fs::create_dir_all(parent).map_err(|_| "failed")?;
    let stage = parent.join(format!(
        ".install-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    fs::create_dir(&stage).map_err(|_| "failed")?;
    let result = (|| {
        if let Some(folder) = source {
            import(&stage, folder).map_err(|_| "failed")?;
        } else {
            download::fetch(&stage, cancel)?;
        }
        for (name, text) in LICENSES {
            File::create_new(stage.join(name))
                .and_then(|mut file| file.write_all(text.replace("\r\n", "\n").as_bytes()))
                .map_err(|_| "failed")?;
        }
        verify(&stage, false).map_err(|_| "failed")?;
        cancelled(cancel)?;
        // A directory rename on Windows cannot replace an existing directory.
        fs::rename(&stage, target).map_err(|_| "failed".into())
    })();
    if result.is_err() {
        for (name, _, _) in files() {
            let _ = fs::remove_file(stage.join(name));
        }
        let _ = fs::remove_dir(&stage);
    }
    result
}

pub fn uninstall() -> Result<(), String> {
    remove(&destination().ok_or("unavailable")?)
}

fn remove(dir: &Path) -> Result<(), String> {
    if !dir.try_exists().map_err(|_| "failed")? {
        return Ok(());
    }
    let handles = verify(dir, true).map_err(|_| "occupied")?;
    // Delete exactly the handles verified above, never recursively remove a
    // folder, and leave any unknown files untouched.
    for file in handles {
        component_file::remove(file).map_err(|_| "failed")?;
    }
    let _ = fs::remove_dir(dir);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Seek;

    #[test]
    fn cancelled_install_never_contacts_the_network_or_creates_a_folder() {
        let target = std::env::temp_dir().join(format!("voice-cancel-{}", std::process::id()));
        assert_eq!(
            install_to(&target, None, &AtomicBool::new(true)),
            Err("cancelled".into())
        );
        assert!(!target.exists());
    }

    #[test]
    fn invalid_import_and_unknown_files_are_never_overwritten_or_removed() {
        let parent = std::env::temp_dir().join(format!("voxnip-import-{}", std::process::id()));
        fs::create_dir(&parent).unwrap();
        let target = parent.join("voice");
        let source = parent.join("model.int8.onnx");
        fs::write(&source, b"invalid").unwrap();
        let cancel = AtomicBool::new(false);
        assert_eq!(
            install_to(&target, Some(&parent), &cancel),
            Err("failed".into())
        );
        assert_eq!(parent.read_dir().unwrap().count(), 1);
        assert_eq!(fs::read(&source).unwrap(), b"invalid");
        fs::create_dir(&target).unwrap();
        let personal = target.join("tokens.txt");
        fs::write(&personal, b"personal").unwrap();
        assert_eq!(
            install_to(&target, Some(&parent), &cancel),
            Err("occupied".into())
        );
        assert_eq!(remove(&target), Err("occupied".into()));
        assert_eq!(fs::read(&personal).unwrap(), b"personal");
        fs::remove_file(personal).unwrap();
        fs::remove_file(source).unwrap();
        fs::remove_dir(target).unwrap();
        fs::remove_dir(parent).unwrap();
    }

    #[test]
    #[cfg(all(
        feature = "portable",
        not(feature = "acceptance"),
        target_arch = "x86_64"
    ))]
    fn portable_voice_follows_the_executable() {
        let exe = std::env::current_exe().unwrap();
        assert_eq!(
            destination().unwrap(),
            exe.with_file_name("Data").join("voice/sensevoice-v1")
        );
    }

    #[test]
    fn same_size_substitution_fails_the_pinned_hash() {
        let path = std::env::temp_dir().join(format!("voxnip-license-{}", std::process::id()));
        for &(name, text) in LICENSES {
            let (_, size, hash) = files().find(|file| file.0 == name).unwrap();
            let mut bytes = text.replace("\r\n", "\n").into_bytes();
            let mut file = File::create_new(&path).unwrap();
            file.write_all(&bytes).unwrap();
            file.rewind().unwrap();
            check(&mut file, size, hash).unwrap();
            bytes[0] ^= 1;
            file.write_all(&bytes).unwrap();
            file.rewind().unwrap();
            assert_eq!(
                check(&mut file, size, hash).unwrap_err().kind(),
                io::ErrorKind::InvalidData
            );
            drop(file);
            fs::remove_file(&path).unwrap();
        }
    }
}
