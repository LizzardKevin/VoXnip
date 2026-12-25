use super::{
    manifest::{self, Asset},
    Result, INVALID, UNWRITABLE,
};
use std::{
    ffi::OsString,
    fs::{self, File},
    io::{self, Read, Write},
    mem::size_of,
    os::windows::{
        ffi::OsStringExt,
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle, OwnedHandle},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{self, Command, Stdio},
    time::{Duration, Instant},
};
use tempfile::NamedTempFile;
use windows_sys::Win32::{
    Foundation::{INVALID_HANDLE_VALUE, WAIT_OBJECT_0},
    Storage::FileSystem::{
        FileIdInfo, GetFileInformationByHandleEx, FILE_ID_INFO, FILE_SHARE_READ,
    },
    System::{
        Diagnostics::ToolHelp::{
            CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W,
            TH32CS_SNAPPROCESS,
        },
        Threading::{
            OpenProcess, QueryFullProcessImageNameW, WaitForSingleObject, CREATE_NO_WINDOW,
            INFINITE, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
        },
    },
};

const SWITCH: &str = "--voxnip-finish-update-v1";
const PREFIX: &str = ".voxnip-update-";

#[derive(PartialEq, serde::Serialize, serde::Deserialize)]
struct Identity(u64, [u8; 16]);

fn identity(path: &Path) -> io::Result<Identity> {
    if !path.symlink_metadata()?.is_file() {
        return Err(io::Error::other("expected regular executable"));
    }
    let file = File::open(path)?;
    let mut info = FILE_ID_INFO::default();
    // SAFETY: file stays open and info is a writable, correctly sized FILE_ID_INFO.
    let ok = unsafe {
        GetFileInformationByHandleEx(
            file.as_raw_handle(),
            FileIdInfo,
            (&raw mut info).cast(),
            size_of::<FILE_ID_INFO>() as u32,
        )
    };
    if ok == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(Identity(info.VolumeSerialNumber, info.FileId.Identifier))
}

// A Windows scanner can briefly hold the new file after it is flushed,
// or the old image after exit. Never retry a bad signature or identity.
fn retry_lock<T>(limit: Duration, mut operation: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let deadline = Instant::now() + limit;
    let mut delay = Duration::from_millis(40);
    loop {
        match operation() {
            Err(error)
                if matches!(error.raw_os_error(), Some(5 | 32 | 33))
                    && Instant::now() < deadline =>
            {
                std::thread::sleep(delay.min(deadline.saturating_duration_since(Instant::now())));
                delay = (delay * 2).min(Duration::from_millis(320));
            }
            other => return other,
        }
    }
}

pub(super) struct Target {
    path: PathBuf,
    original: Identity,
}

impl Target {
    pub(super) fn running() -> io::Result<Self> {
        let path = std::env::current_exe()?;
        let original = identity(&path)?;
        Ok(Self { path, original })
    }

    pub(super) fn stage(&self) -> io::Result<NamedTempFile> {
        let parent = self.path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        tempfile::Builder::new()
            .prefix(PREFIX)
            .suffix(".exe")
            .make_in(parent, |path| {
                File::options()
                    .create_new(true)
                    .write(true)
                    .share_mode(0)
                    .open(path)
            })
    }

    pub(super) fn launch(
        &self,
        stage: NamedTempFile,
        asset: &Asset,
        raw: &[u8],
        signature: &[u8],
    ) -> Result<()> {
        if identity(&self.path).map_err(|_| UNWRITABLE)? != self.original {
            return Err(UNWRITABLE);
        }
        stage.as_file().sync_all().map_err(|_| UNWRITABLE)?;
        let mut path = stage.into_temp_path();
        // Keep writes and renames excluded from the hash check until the child is loaded.
        let guard = retry_lock(Duration::from_secs(2), || {
            File::options()
                .read(true)
                .share_mode(FILE_SHARE_READ)
                .open(&path)
        })
        .map_err(|_| "stage_busy")?;
        asset.check(&guard)?;
        check_channel(&path, asset.name.ends_with("-portable.exe"))?;
        let mut child = retry_lock(Duration::from_secs(2), || {
            Command::new(&path)
                .arg(SWITCH)
                .creation_flags(CREATE_NO_WINDOW)
                .stdin(Stdio::piped())
                .stdout(Stdio::piped())
                .stderr(Stdio::null())
                .spawn()
        })
        .map_err(|_| "launch_failed")?;
        let mut input = child.stdin.take().ok_or("launch_failed")?;
        let original = serde_json::to_string(&self.original).map_err(|_| INVALID)?;
        writeln!(input, "{original}")
            .and_then(|_| input.write_all(signature.trim_ascii_end()))
            .and_then(|_| input.write_all(b"\n"))
            .and_then(|_| input.write_all(raw))
            .map_err(|_| "launch_failed")?;
        drop(input);
        let mut ack = [0];
        child
            .stdout
            .take()
            .ok_or("launch_failed")?
            .read_exact(&mut ack)
            .map_err(|_| "launch_failed")?;
        if ack != [1] {
            return Err(INVALID);
        }
        path.disable_cleanup(true);
        Ok(())
    }

    // Windows may keep a handle open briefly after process exit. Both file
    // identities must still match on every attempt, including after a wait.
    fn replace_after_exit(&self, staged: &Target) -> io::Result<()> {
        retry_lock(Duration::from_secs(5), || {
            if identity(&staged.path)? != staged.original {
                return Err(io::Error::other("staged executable changed"));
            }
            self.replace(&staged.path)
        })
    }

    fn replace(&self, source: &Path) -> io::Result<()> {
        if source.parent() != self.path.parent() || identity(&self.path)? != self.original {
            return Err(io::Error::other("executable changed"));
        }
        // Same directory, one rename. On failure the old name still exists.
        fs::rename(source, &self.path)
    }
}

pub(super) fn finish_if_requested(current: &str, portable: bool, key: &str) {
    if std::env::args_os().nth(1).as_deref() == Some(SWITCH.as_ref()) {
        process::exit(if finish(current, portable, key).is_ok() {
            0
        } else {
            1
        });
    }
}

fn check_channel(path: &Path, portable: bool) -> Result<()> {
    let channel = std::hint::black_box(if portable { "portable" } else { "desktop\0" });
    let marker = format!("VoXnip update v1: {channel}\0");
    let mut file = File::open(path).map_err(|_| UNWRITABLE)?;
    let mut buf = vec![0; 65536];
    let mut overlap = 0;
    loop {
        let n = file.read(&mut buf[overlap..]).map_err(|_| UNWRITABLE)?;
        if n == 0 {
            return Err(INVALID);
        }
        let end = overlap + n;
        if buf[..end]
            .windows(marker.len())
            .any(|w| w == marker.as_bytes())
        {
            return Ok(());
        }
        overlap = end.min(marker.len() - 1);
        buf.copy_within(end - overlap..end, 0);
    }
}

fn finish(current: &str, portable: bool, key: &str) -> Result<()> {
    let staged = Target::running().map_err(|_| UNWRITABLE)?;
    if !staged
        .path
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(|s| s.starts_with(PREFIX) && s.ends_with(".exe"))
    {
        return Err(INVALID);
    }
    let (parent, path) = parent_process()?;
    if path.parent() != staged.path.parent() || path == staged.path {
        return Err(INVALID);
    }
    let mut message = Vec::new();
    io::stdin()
        .take(34000)
        .read_to_end(&mut message)
        .map_err(|_| INVALID)?;
    let mut parts = message.splitn(3, |b| *b == b'\n');
    let original = serde_json::from_slice(parts.next().ok_or(INVALID)?).map_err(|_| INVALID)?;
    let sig = parts.next().ok_or(INVALID)?;
    let raw = parts.next().ok_or(INVALID)?;
    let asset = manifest::verify(raw, sig, key, current, portable)?;
    asset.check(&File::open(&staged.path).map_err(|_| UNWRITABLE)?)?;
    let target = Target { path, original };
    if identity(&target.path).map_err(|_| UNWRITABLE)? != target.original
        || target.original == staged.original
    {
        return Err(INVALID);
    }
    check_channel(&target.path, portable)?;
    io::stdout()
        .write_all(&[1])
        .and_then(|_| io::stdout().flush())
        .map_err(|_| UNWRITABLE)?;
    // SAFETY: the parent process handle stays open for the entire wait.
    if unsafe { WaitForSingleObject(parent.as_raw_handle(), INFINITE) } != WAIT_OBJECT_0 {
        return Err(UNWRITABLE);
    }
    target.replace_after_exit(&staged).map_err(|_| UNWRITABLE)
}

// Never take a PID or destination path from command-line arguments or the feed.
fn parent_process() -> Result<(OwnedHandle, PathBuf)> {
    // SAFETY: each successful handle is immediately owned. The snapshot entry
    // has the required dwSize, and path is allocated for the full provided length.
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot == INVALID_HANDLE_VALUE {
            return Err(UNWRITABLE);
        }
        let snapshot = OwnedHandle::from_raw_handle(snapshot);
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut ok = Process32FirstW(snapshot.as_raw_handle(), &mut entry);
        while ok != 0 && entry.th32ProcessID != process::id() {
            ok = Process32NextW(snapshot.as_raw_handle(), &mut entry);
        }
        if ok == 0 {
            return Err(UNWRITABLE);
        }
        let parent = OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            entry.th32ParentProcessID,
        );
        if parent.is_null() {
            return Err(UNWRITABLE);
        }
        let parent = OwnedHandle::from_raw_handle(parent);
        let mut path = vec![0; 32768];
        let mut len = path.len() as u32;
        if QueryFullProcessImageNameW(parent.as_raw_handle(), 0, path.as_mut_ptr(), &mut len) == 0 {
            return Err(UNWRITABLE);
        }
        Ok((
            parent,
            PathBuf::from(OsString::from_wide(&path[..len as usize])),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn changed_destination_is_never_overwritten() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.exe");
        fs::write(&path, b"original").unwrap();
        let target = Target {
            original: identity(&path).unwrap(),
            path: path.clone(),
        };
        let stage = target.stage().unwrap();
        fs::rename(&path, dir.path().join("backup")).unwrap();
        fs::write(&path, b"changed").unwrap();
        assert!(target.replace(stage.path()).is_err());
        assert_eq!(fs::read(path).unwrap(), b"changed");
    }

    #[test]
    fn unrelated_os_errors_are_not_retried() {
        let mut calls = 0;
        let result: io::Result<()> = retry_lock(Duration::from_secs(1), || {
            calls += 1;
            Err(io::Error::from_raw_os_error(2))
        });
        assert_eq!(result.unwrap_err().raw_os_error(), Some(2));
        assert_eq!(calls, 1);
    }

    #[test]
    fn a_short_lock_after_exit_does_not_lose_the_update() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.exe");
        let source = dir.path().join("next.exe");
        fs::write(&path, b"old").unwrap();
        fs::write(&source, b"new").unwrap();
        let staged = Target {
            original: identity(&source).unwrap(),
            path: source,
        };
        let target = Target {
            original: identity(&path).unwrap(),
            path: path.clone(),
        };
        let locked = File::options()
            .read(true)
            .share_mode(FILE_SHARE_READ)
            .open(&path)
            .unwrap();
        assert!(target.replace(&staged.path).is_err());
        let release = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(locked);
        });
        target.replace_after_exit(&staged).unwrap();
        release.join().unwrap();
        assert_eq!(fs::read(path).unwrap(), b"new");
    }

    #[test]
    fn channel_marker_across_chunk_boundary() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("app.exe");
        let mut bytes = vec![0; 65533];
        bytes.extend_from_slice(b"VoXnip update v1: portable\0");
        fs::write(&path, bytes).unwrap();
        assert!(check_channel(&path, true).is_ok());
        assert_eq!(check_channel(&path, false), Err(INVALID));
    }
}
