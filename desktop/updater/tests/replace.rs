//! Run the real helper handshake as a Windows GUI executable in an isolated
//! temporary directory. No application files, network, or signing credentials.
#![windows_subsystem = "windows"]

// This standalone GUI runner reuses private code but runs without libtest.
#[expect(unused_imports, reason = "libtest-only imports")]
#[path = "../src/install.rs"]
mod install;
#[expect(
    unused_imports,
    dead_code,
    reason = "libtest-only imports and fixtures"
)]
#[path = "../src/manifest.rs"]
mod manifest;

use base64::{engine::general_purpose::STANDARD, Engine};
use ed25519_dalek::{Signer, SigningKey};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::Write,
    process::Command,
    time::{Duration, Instant},
};

type Result<T> = std::result::Result<T, &'static str>;
const INVALID: &str = "invalid";
const UNWRITABLE: &str = "unwritable";
// Published RFC 8032 §7.1 TEST 1 vector. Never trusted by the application.
const PUBLIC: &str = "11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=";
const SEED: &str = "nWGxne/9WmC6hEr0kuwsxERJxWl7MmkZcDusAxyuf2A=";
const END: &[u8] = b"verified new executable";

fn main() {
    install::finish_if_requested("0.1.1", false, PUBLIC);
    assert!(voxnip_updater::pending_version().is_none());
    let this = std::env::current_exe().unwrap();
    if this.file_name().unwrap() == "隔离程序.exe" {
        let target = install::Target::running().unwrap();
        let mut bytes = fs::read(&this).unwrap();
        if bytes.ends_with(END) {
            return;
        }
        bytes.extend_from_slice(END);
        let sha: String = Sha256::digest(&bytes)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let raw = serde_json::to_vec(&serde_json::json!({
            "format": 1, "product":"VoXnip","target":"windows-x86_64","version":"0.1.1",
            "artifacts":{
                "desktop":{"name":"VoXnip-0.1.1-windows-x64-desktop.exe","size":bytes.len(),"sha256":sha},
                "portable":{"name":"VoXnip-0.1.1-windows-x64-portable.exe","size":256,"sha256":"b843ee11f9039edd3739df53e5f2f590b65262727e0b6498306c48e39ff679b2"}
            }})).unwrap();
        let vector = SigningKey::from_bytes(&STANDARD.decode(SEED).unwrap().try_into().unwrap());
        let sig = STANDARD.encode(
            vector
                .sign(&[b"VoXnip desktop update v1\0".as_slice(), &raw].concat())
                .to_bytes(),
        );
        let asset = manifest::verify(&raw, sig.as_bytes(), PUBLIC, "0.1.1", false).unwrap();
        let mut partial = target.stage().unwrap();
        partial.write_all(&bytes[..100]).unwrap();
        assert_eq!(
            target.launch(partial, &asset, &raw, sig.as_bytes()),
            Err(INVALID)
        );
        let mut stage = target.stage().unwrap();
        stage.write_all(&bytes).unwrap();
        target.launch(stage, &asset, &raw, sig.as_bytes()).unwrap();
        assert!(!fs::read(&this).unwrap().ends_with(END));
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("隔离程序.exe");
    let mut original = fs::read(&this).unwrap();
    original.extend_from_slice(b"VoXnip update v1: desktop\0\0");
    fs::write(&path, &original).unwrap();
    assert!(Command::new(&path).status().unwrap().success());
    let deadline = Instant::now() + Duration::from_secs(10);
    while !fs::read(&path).unwrap().ends_with(END) {
        assert!(Instant::now() < deadline, "update failed after exit");
        std::thread::sleep(Duration::from_millis(25));
    }
    original.extend_from_slice(END);
    assert_eq!(fs::read(&path).unwrap(), original);
    assert!(Command::new(&path).status().unwrap().success());
    assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
}
