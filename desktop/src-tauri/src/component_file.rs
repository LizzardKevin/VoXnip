use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Seek},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
};
use windows_sys::Win32::Storage::FileSystem::{
    FileDispositionInfo, SetFileInformationByHandle, DELETE, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_DISPOSITION_INFO, FILE_FLAG_OPEN_REPARSE_POINT, FILE_GENERIC_READ, FILE_SHARE_READ,
};

pub fn root() -> Option<PathBuf> {
    let root = if crate::PORTABLE {
        crate::portable_data().ok()?
    } else {
        PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("VoXnip")
    };
    (cfg!(target_arch = "x86_64") && root.is_absolute()).then_some(root)
}

pub fn plain(metadata: &fs::Metadata) -> bool {
    metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT == 0
}

pub fn check(file: &mut File, size: u64, expected: &str) -> io::Result<()> {
    check_any(file, size, &[expected])
}

fn check_any(file: &mut File, size: u64, hashes: &[&str]) -> io::Result<()> {
    let meta = file.metadata()?;
    if !plain(&meta) || !meta.is_file() || meta.len() != size {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut digest = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let count = file.read(&mut buffer)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    let actual = digest.finalize();
    if !hashes.iter().any(|expected| {
        expected.len() == 64
            && expected.is_ascii()
            && actual
                .iter()
                .enumerate()
                .all(|(i, &byte)| u8::from_str_radix(&expected[i * 2..i * 2 + 2], 16) == Ok(byte))
    }) {
        return Err(io::ErrorKind::InvalidData.into());
    }
    file.rewind()
}

/// Keep this open until the verified component is loaded. A delete targets
/// exactly the checked handle and never follows a substituted file name.
pub fn open(path: &Path, size: u64, hashes: &[&str], remove: bool) -> io::Result<File> {
    let mut file = OpenOptions::new()
        .access_mode(FILE_GENERIC_READ | if remove { DELETE } else { 0 })
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT)
        .open(path)?;
    check_any(&mut file, size, hashes)?;
    Ok(file)
}

pub fn remove(file: File) -> io::Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    let ok = unsafe {
        SetFileInformationByHandle(
            file.as_raw_handle(),
            FileDispositionInfo,
            (&info as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}
