use super::*;
use package::hash;
use serde_json::{json, Value};
use std::{
    io::{Cursor, Write},
    sync::atomic::{AtomicUsize, Ordering},
};
use zip::{write::SimpleFileOptions, ZipWriter};

struct Fixture(PathBuf);

impl Fixture {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let dir = std::env::temp_dir().join(format!(
            "截语-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn catalog(&self) -> Catalog {
        Catalog::new(self.0.join("Data/plugins"), None, "0.1.0").unwrap()
    }
    fn write(&self, bytes: &[u8]) -> PathBuf {
        let p = self.0.join("out.vxplugin");
        fs::write(&p, bytes).unwrap();
        p
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[test]
#[ignore = "requires VOXNIP_TEST_PACKS and VOXNIP_TEST_PUBLIC_KEY"]
fn packaged_providers() {
    let dir = PathBuf::from(std::env::var_os("VOXNIP_TEST_PACKS").unwrap());
    let fixture = Fixture::new();
    let public_key = std::env::var("VOXNIP_TEST_PUBLIC_KEY").unwrap();
    let cat = Catalog::new(
        fixture.catalog().root,
        Some(("voxnip-release-1", &public_key)),
        env!("CARGO_PKG_VERSION"),
    )
    .unwrap();
    for (cap, name, spec) in [
        (
            "recognition",
            "Recognition",
            include_str!("../../../plugins/recognition/plugin.json"),
        ),
        (
            "translate",
            "Translate",
            include_str!("../../../plugins/translate/plugin.json"),
        ),
        (
            "redact",
            "Redact",
            include_str!("../../../plugins/redact/plugin.json"),
        ),
        (
            "stitch",
            "Stitch",
            include_str!("../../../plugins/stitch/plugin.json"),
        ),
        (
            "compact",
            "Agent-llama3",
            include_str!("../../../plugins/qwen/plugin.json"),
        ),
    ] {
        let spec: Value = serde_json::from_str(spec).unwrap();
        let version = spec["version"].as_str().unwrap();
        let file = dir.join(format!("VoXnip-{name}-{version}-windows-x64.vxplugin"));
        let digest = hash(&fs::read(&file).unwrap());

        let preview = cat.inspect(&file, None).unwrap();
        assert_eq!(preview.info.capability, cap);
        assert_eq!(preview.info.version, version);
        assert_eq!(
            json!(preview.info.inputs),
            spec.get("inputs").cloned().unwrap_or(json!([]))
        );
        assert!(preview.info.official && preview.info.signed && !preview.info.development);
        let info = cat.install(&file, None, &digest).unwrap();
        assert!(info.active);
        cat.launch(cap).unwrap();
        cat.uninstall(&info.id).unwrap();
        assert!(cat.list().unwrap().is_empty());
    }
}

const ENTRY: &str = "bin/windows-x86_64/read.exe";
const ID: &str = "org.example.reader";
const AGENT_ID: &str = "org.voxnip.qwen";

// Recreate each former installation layout using its verified receipt.
fn seed_retired(c: &Catalog, old: Vec<u8>, values: Values) {
    let p = c.verify(old, |_| None).unwrap();
    let mut info = json!(p.info);
    let folder = match p.info.protocol.as_str() {
        package::LEGACY_AGENT => {
            info.as_object_mut().unwrap().remove("protocol");
            "f2-0.1.0"
        }
        package::AGENT_V2 => "agent2-0.1.0",
        other => panic!("Unexpected previous release {other}"),
    };
    fs::create_dir_all(c.root.join(AGENT_ID)).unwrap();
    disk::stage(&c.root.join(AGENT_ID).join(folder), &p.files).unwrap();
    let state = json!({(AGENT_ID): {
        "current": {"info":info, "digest":p.digest, "public_key":p.public_key, "values":values},
        "previous":null, "active":true, "enabled":true
    }});
    fs::write(c.state(), serde_json::to_vec(&state).unwrap()).unwrap();
    let row = c.list().unwrap().pop().unwrap();
    assert_eq!(row.protocol, p.info.protocol);
    for (key, value) in values {
        assert_eq!(row.settings_values[&key], value);
    }
    assert!(!row.active && !row.enabled && !row.can_rollback && !row.official_agent());
    assert_eq!(c.enable(AGENT_ID, true).unwrap_err(), "incompatible");
    assert_eq!(c.select(AGENT_ID).unwrap_err(), "incompatible");
    assert_eq!(c.launch("compact").unwrap_err(), "incompatible");
}

#[test]
fn retired_agent_cannot_be_imported_or_run_and_remains_removable() {
    let f = Fixture::new();
    let c = Catalog::new(
        f.catalog().root,
        Some(("voxnip-test-1", package::TEST_KEY)),
        "0.1.0",
    )
    .unwrap();
    let mut m = configurable("0.1.0");
    m["id"] = json!(AGENT_ID);
    m["publisher"]["name"] = json!("VoXnip");
    m["capability"] = json!("compact");
    m["protocol"] = json!(package::LEGACY_AGENT);
    m["access"] = json!(["annotation.text"]);
    let bytes = zip(&signed(m.clone(), "voxnip-test-1"));
    let path = f.write(&bytes);
    assert_eq!(c.inspect(&path, None).unwrap_err(), "incompatible");
    assert_eq!(
        c.install(&path, None, &hash(&bytes)).unwrap_err(),
        "incompatible"
    );
    seed_retired(&c, bytes, Values::new());
    m["protocol"] = json!(package::AGENT);
    for access in [
        json!(["annotation.text"]),
        json!(["selection.image", "annotation.text"]),
    ] {
        m["access"] = access;
        assert_eq!(
            c.inspect(&f.write(&zip(&signed(m.clone(), "voxnip-test-1"))), None)
                .unwrap_err(),
            "incompatible"
        );
    }
    m["access"] = json!(package::AGENT_ACCESS);
    for missing in package::RUNTIMES {
        let mut files = entries(m.clone());
        files.retain(|(name, _)| name != missing);
        let manifest = &mut files.last_mut().unwrap().1;
        let mut raw: Value = serde_json::from_slice(manifest).unwrap();
        raw["files"]
            .as_array_mut()
            .unwrap()
            .retain(|item| item["path"] != missing);
        *manifest = serde_json::to_vec(&raw).unwrap();
        assert_eq!(
            c.inspect(&f.write(&zip(&files)), None).unwrap_err(),
            "invalid"
        );
    }
    assert_eq!(
        c.inspect(&f.write(&zip(&signed(m, "voxnip-test-1"))), None)
            .unwrap_err(),
        "publisherMismatch"
    );
    c.uninstall(AGENT_ID).unwrap();
    assert!(!c.root.join(AGENT_ID).exists());
}

#[test]
#[ignore = "requires the previously released VOXNIP_OLD_AGENT and optional VOXNIP_NEW_AGENT packages"]
fn signed_agent_migration() {
    let f = Fixture::new();
    let public = include_str!("../../../plugins/voxnip-release-1.pub");
    let c = Catalog::new(
        f.catalog().root,
        Some(("voxnip-release-1", public.trim())),
        "0.1.0",
    )
    .unwrap();
    let old = PathBuf::from(std::env::var_os("VOXNIP_OLD_AGENT").unwrap());
    assert_eq!(c.inspect(&old, None).unwrap_err(), "incompatible");
    let overrides = Values::from([
        ("correct".into(), json!(true)),
        ("keepWarm".into(), json!(false)),
    ]);
    seed_retired(&c, fs::read(old).unwrap(), overrides.clone());
    if let Some(new) = std::env::var_os("VOXNIP_NEW_AGENT") {
        use std::time::Instant;
        let path = PathBuf::from(new);
        let start = Instant::now();
        let p = c.inspect(&path, None).unwrap();
        for (key, value) in &overrides {
            assert_eq!(p.info.settings_values[key], *value);
        }
        eprintln!("package inspection {:?}", start.elapsed());
        assert!(p.info.official_agent());
        let start = Instant::now();
        let info = c.install(&path, None, &p.digest).unwrap();
        eprintln!("upgrade {:?}", start.elapsed());
        assert!(info.active && info.enabled && !info.can_rollback && info.official_agent());
        assert!(!c.root.join(AGENT_ID).join("f2-0.1.0").exists());
        assert!(!c.root.join(AGENT_ID).join("agent2-0.1.0").exists());
        let installed = c.list().unwrap().pop().unwrap();
        assert_eq!(installed.settings_values["cpuOnly"], false);
        for (key, value) in overrides {
            assert_eq!(installed.settings_values[&key], value);
        }
        assert!(c.rollback(AGENT_ID).is_err());
        let start = Instant::now();
        let command = c.launch("compact").unwrap();
        eprintln!("first launch verification {:?}", start.elapsed());
        assert!(command
            .get_program()
            .to_string_lossy()
            .contains("agent3-0.1.0"));
        let dir = c.root.join(AGENT_ID).join("agent3-0.1.0");
        let server = dir.join("resources/llama/llama-server.exe");
        assert!(server.is_file() && fs::write(&server, "blocked").is_err());
        for dll in package::RUNTIMES {
            let path = dir.join(dll);
            assert!(path.is_file() && fs::write(&path, "blocked").is_err());
        }
        drop(command);
        if !cfg!(debug_assertions) {
            let mut times = [std::time::Duration::ZERO; 20];
            for elapsed in &mut times {
                let start = Instant::now();
                let _launch = c.launch("compact").unwrap();
                *elapsed = start.elapsed();
            }
            times.sort();
            eprintln!(
                "20 warm verifications, median {:?}, p95 {:?}",
                (times[9] + times[10]) / 2,
                times[18]
            );
        }
        for file in std::iter::once(server).chain(package::RUNTIMES.map(|name| dir.join(name))) {
            let saved = fs::read(&file).unwrap();
            let mut modified = saved.clone();
            modified[0] ^= 1;
            fs::write(&file, modified).unwrap();
            assert!(c.launch("compact").is_err());
            fs::write(&file, saved).unwrap();
        }
    }
    c.uninstall(AGENT_ID).unwrap();
    assert!(c.list().unwrap().is_empty());
    assert!(!c.root.join(AGENT_ID).exists());
}

fn zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut archive = ZipWriter::new(Cursor::new(vec![]));
    for (name, contents) in entries {
        archive
            .start_file(
                name.as_str(),
                SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated),
            )
            .unwrap();
        archive.write_all(contents).unwrap();
    }
    archive.finish().unwrap().into_inner()
}

fn sample(version: &str) -> Value {
    json!({
        "format": 1, "id": ID, "version": version, "name": {"zh":"试读","en":"Reader"},
        "publisher":{"name":"Example"}, "host":{"api":1, "min":"0.1.0"},
        "target":"windows-x86_64", "entry":ENTRY, "protocol":"selection-png/1",
        "capability":"ocr", "access":["selection.image"]
    })
}

fn configurable(version: &str) -> Value {
    let mut m = sample(version);
    m["format"] = json!(2);
    m["protocol"] = json!("selection-png/2");
    m["settings"] = json!([
        {"key":"language", "type":"choice", "label":{"zh":"语言","en":"Language"}, "default":"auto",
         "options":[{"value":"auto","label":{"zh":"自动","en":"Auto"}},
                    {"value":"en-US","label":{"zh":"英语","en":"English"}}]},
        {"key":"hints", "type":"toggle", "label":{"zh":"提示","en":"Hints","fr":"Conseils"}, "default":true}
    ]);
    m
}

fn launch_settings(c: &Catalog) -> Option<Value> {
    let cmd = c.launch("ocr").unwrap();
    let (key, value) = cmd
        .get_envs()
        .next()
        .expect("set or remove plugin settings");
    assert_eq!(key, SETTINGS_ENV);
    value.map(|s| serde_json::from_str(s.to_str().unwrap()).unwrap())
}

#[test]
fn provider_settings_persist_validate_and_never_leak_between_providers() {
    let f = Fixture::new();
    let c = f.catalog();
    let install = |m| {
        let bytes = zip(&entries(m));
        c.install(&f.write(&bytes), None, &hash(&bytes)).unwrap()
    };
    let m = configurable("0.1.0");
    let info = install(m.clone());
    let defaults = json!({"language":"auto","hints":true});
    let row = serde_json::to_value(&info).unwrap();
    assert_eq!(row["format"], 2);
    assert_eq!(row["settings"], m["settings"]);
    assert_eq!(row["settingsValues"], defaults);
    assert_eq!(launch_settings(&c), Some(defaults.clone()));
    let custom = json!({"language":"en-US","hints":false});
    c.configure(ID, serde_json::from_value(custom.clone()).unwrap())
        .unwrap();
    for invalid in [
        json!({"hints":1}),
        json!({"hints":"true"}),
        json!({"hints":null}),
        json!({"language":"fr"}),
        json!({"language":true}),
        json!({"extra":false}),
        json!({"hints":false,"language":"auto","unknown":"test"}),
    ] {
        assert_eq!(
            c.configure(ID, serde_json::from_value(invalid).unwrap())
                .unwrap_err(),
            "invalid"
        );
    }
    c.enable(ID, false).unwrap();
    let restarted = f.catalog();
    let disabled = &restarted.list().unwrap()[0];
    assert!(!disabled.enabled && !disabled.active);
    assert_eq!(json!(disabled.settings_values), custom);
    restarted.enable(ID, true).unwrap();
    assert_eq!(launch_settings(&restarted), Some(custom.clone()));
    let mut other = m.clone();
    other["id"] = json!("org.example.other");
    let other_id = install(other).id;
    c.select(&other_id).unwrap();
    assert_eq!(launch_settings(&c), Some(defaults.clone()));
    c.select(ID).unwrap();
    assert_eq!(launch_settings(&c), Some(custom));
    c.configure(ID, Values::from([("hints".into(), json!(false))]))
        .unwrap();
    assert_eq!(
        launch_settings(&c),
        Some(json!({"hints":false,"language":"auto"}))
    );
    c.uninstall(ID).unwrap();
    assert_eq!(c.configure(ID, Values::new()).unwrap_err(), "unavailable");
    assert_eq!(json!(install(m).settings_values), defaults);
}

#[test]
fn edited_settings_cannot_override_package_schema_or_skip_file_checks() {
    let f = Fixture::new();
    let c = f.catalog();
    let bytes = zip(&entries(configurable("0.1.0")));
    c.install(&f.write(&bytes), None, &hash(&bytes)).unwrap();
    let original = fs::read(c.state()).unwrap();
    let locked = disk::read(&c.state(), false).unwrap().0;
    let changes = Values::from([("hints".into(), json!(false))]);
    assert_eq!(c.configure(ID, changes.clone()).unwrap_err(), "occupied");
    drop(locked);
    assert_eq!(original, fs::read(c.state()).unwrap());
    for (path, value) in [
        ("/values", json!({"hints":"invalid"})),
        ("/info/settingsValues/language", json!("en-US")),
        ("/info/settings/0/options/1/value", json!("fr")),
    ] {
        let mut data: Value = serde_json::from_slice(&original).unwrap();
        *data[ID]["current"].pointer_mut(path).unwrap() = value;
        fs::write(c.state(), serde_json::to_vec(&data).unwrap()).unwrap();
        assert_eq!(c.launch("ocr").unwrap_err(), "invalid");
        assert_eq!(c.configure(ID, changes.clone()).unwrap_err(), "invalid");
    }
    fs::write(c.state(), original).unwrap();
    let entry = c.launch("ocr").unwrap().get_program().to_owned();
    fs::write(entry, "changed").unwrap();
    assert_eq!(c.configure(ID, changes).unwrap_err(), "invalid");
}

#[test]
fn upgrade_and_rollback_filter_values_and_preserve_old_options() {
    let f = Fixture::new();
    let c = f.catalog();
    let install = |m| {
        let bytes = zip(&entries(m));
        let file = f.write(&bytes);
        let preview = c.inspect(&file, None).unwrap();
        let info = c.install(&file, None, &preview.digest).unwrap();
        assert_eq!(preview.info.settings_values, info.settings_values);
    };
    install(configurable("0.1.0"));
    let custom = json!({"language":"en-US","hints":false});
    c.configure(ID, serde_json::from_value(custom.clone()).unwrap())
        .unwrap();
    let mut next = configurable("0.1.1");
    next["settings"][0]["options"][1] = json!({"value":"fr","label":{"zh":"法语","en":"French"}});
    install(next);
    assert_eq!(
        launch_settings(&c),
        Some(json!({"language":"auto","hints":false}))
    );
    c.configure(ID, Values::from([("hints".into(), json!(true))]))
        .unwrap();
    c.rollback(ID).unwrap();
    assert_eq!(
        launch_settings(&c),
        Some(json!({"language":"en-US","hints":true}))
    );
    install(configurable("0.1.1"));
    assert_eq!(
        launch_settings(&c),
        Some(json!({"language":"en-US","hints":true}))
    );
    c.configure(ID, Values::new()).unwrap();
    c.rollback(ID).unwrap();
    assert_eq!(
        launch_settings(&c),
        Some(json!({"language":"auto","hints":true}))
    );
}

#[test]
fn legacy_catalog_and_same_version_format_migration_verify_signed_source() {
    let f = Fixture::new();
    let c = f.catalog();
    let old = zip(&signed(sample("0.1.0"), "example-key"));
    c.install(&f.write(&old), Some(package::TEST_KEY), &hash(&old))
        .unwrap();
    let mut data: Value = serde_json::from_slice(&fs::read(c.state()).unwrap()).unwrap();
    let release = &mut data[ID]["current"];
    release.as_object_mut().unwrap().remove("values");
    for field in ["protocol", "format", "settings", "settingsValues"] {
        release["info"].as_object_mut().unwrap().remove(field);
    }
    fs::write(c.state(), serde_json::to_vec(&data).unwrap()).unwrap();
    assert_eq!(launch_settings(&f.catalog()), None);
    assert_eq!(c.list().unwrap()[0].format, 1);
    let m = configurable("0.1.0");
    for (files, error) in [
        (entries(m.clone()), "publisherMismatch"),
        (signed(m.clone(), "other-key"), "publisherMismatch"),
        (
            signed(configurable("0.1.0+other"), "example-key"),
            "versionConflict",
        ),
    ] {
        assert_eq!(c.inspect(&f.write(&zip(&files)), None).unwrap_err(), error);
    }
    let mut files = signed(m.clone(), "example-key");
    let bytes = zip(&files);
    let info = c.install(&f.write(&bytes), None, &hash(&bytes)).unwrap();
    assert!(info.can_rollback && info.active && info.signed);
    assert!(c.root.join(ID).join("0.1.0").join(ENTRY).exists());
    assert!(launch_settings(&c).is_some());
    assert_eq!(
        c.inspect(&f.write(&old), None).unwrap_err(),
        "versionConflict"
    );
    let mut altered = m;
    altered["settings"][1]["default"] = json!(false);
    files[3] = entries(altered.clone())[3].clone();
    assert_eq!(
        c.inspect(&f.write(&zip(&files)), None).unwrap_err(),
        "invalidSignature"
    );
    let changed = zip(&signed(altered, "example-key"));
    assert_eq!(
        c.inspect(&f.write(&changed), None).unwrap_err(),
        "versionConflict"
    );
    c.rollback(ID).unwrap();
    assert_eq!(launch_settings(&c), None);
    c.uninstall(ID).unwrap();
    assert!(!c.root.join(ID).exists());
}

fn entries(mut m: Value) -> Vec<(String, Vec<u8>)> {
    // PE header fixture only, never executed.
    let mut exe = vec![0; 90];
    exe[..2].copy_from_slice(b"MZ");
    exe[60] = 64;
    exe[64..70].copy_from_slice(b"PE\0\0\x64\x86");
    exe[86] = 2;
    exe[88..].copy_from_slice(&[11, 2]);
    let mut files: Vec<(String, Vec<u8>)> = vec![
        (ENTRY.into(), exe),
        ("LICENSE.txt".into(), b"MIT".to_vec()),
        ("resources/lang/dict".into(), b"dictionary".to_vec()),
    ];
    if m["protocol"] == package::AGENT {
        files[2] = (
            "resources/llama/llama-server.exe".into(),
            files[0].1.clone(),
        );
        let mut dll = files[0].1.clone();
        dll[87] |= 0x20;
        files.extend(package::RUNTIMES.map(|name| (name.into(), dll.clone())));
    }
    m["files"] = Value::Array(
        files
            .iter()
            .map(|(path, data)| {
                json!({
                    "path": path, "size":data.len(), "sha256":hash(data)
                })
            })
            .collect(),
    );
    files.push(("manifest.json".into(), serde_json::to_vec(&m).unwrap()));
    files
}

#[test]
fn install_select_suspend_rollback_uninstall() {
    let f = Fixture::new();
    let c = f.catalog();
    let install = |m| {
        let bytes = zip(&entries(m));
        let path = f.write(&bytes);
        let p = c.inspect(&path, None).unwrap();
        assert_eq!(p.info.fingerprint, hash(&bytes));
        assert!(!p.info.official && !p.info.signed);
        c.install(&path, None, &p.digest).unwrap()
    };
    assert!(install(sample("1.0.0")).active);
    let mut second = sample("1.0.0");
    second["id"] = json!("org.example.another");
    let other = install(second);
    assert!(!other.active);
    c.select(&other.id).unwrap();
    assert!(c
        .launch("ocr")
        .unwrap()
        .get_program()
        .to_string_lossy()
        .contains(&other.id));
    c.enable(&other.id, false).unwrap();
    assert!(f.catalog().launch("ocr").is_err());
    c.select(ID).unwrap();
    assert!(install(sample("1.1.0")).can_rollback);
    assert!(install(sample("1.2.0")).can_rollback);
    let base = c.root.join(ID);
    assert!(!base.join("1.0.0").exists());
    c.rollback(ID).unwrap();
    assert!(c
        .launch("ocr")
        .unwrap()
        .get_program()
        .to_string_lossy()
        .contains("1.1.0"));
    c.uninstall(ID).unwrap();
    assert!(!base.exists());
    c.uninstall(&other.id).unwrap();
    assert!(c.list().unwrap().is_empty());
}
fn signed(m: Value, id: &str) -> Vec<(String, Vec<u8>)> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use ed25519_dalek::{Signer, SigningKey};
    // RFC 8032 §7.1 TEST 1 only. This identity must never be a release key.
    let key = SigningKey::from_bytes(&[
        0x9d, 0x61, 0xb1, 0x9d, 0xef, 0xfd, 0x5a, 0x60, 0xba, 0x84, 0x4a, 0xf4, 0x92, 0xec, 0x2c,
        0xc4, 0x44, 0x49, 0xc5, 0x69, 0x7b, 0x32, 0x69, 0x19, 0x70, 0x3b, 0xac, 0x03, 0x1c, 0xae,
        0x7f, 0x60,
    ]);
    assert_eq!(
        STANDARD.encode(key.verifying_key().to_bytes()),
        package::TEST_KEY
    );
    let mut m = m;
    m["publisher"]["keyId"] = json!(id);
    let mut e = entries(m);
    let sig = key.sign(&e.last().unwrap().1);
    e.push((
        "manifest.sig".into(),
        STANDARD.encode(sig.to_bytes()).into_bytes(),
    ));
    e
}

#[test]
fn community_signatures_pin_identity_and_never_fall_back_to_unsigned() {
    let f = Fixture::new();
    let c = f.catalog();
    let key = Some(package::TEST_KEY);
    let v1 = signed(sample("1.0.0"), "example-key");
    let file = f.write(&zip(&v1));
    assert_eq!(c.inspect(&file, None).unwrap_err(), "unknownPublisher");
    assert_eq!(c.inspect(&file, Some("bad")).unwrap_err(), "invalidKey");
    let p = c.inspect(&file, key).unwrap();
    assert!(p.info.signed && p.info.development && !p.info.official);
    c.install(&file, key, &p.digest).unwrap();
    c.launch("ocr").unwrap();
    let v2 = signed(sample("1.1.0"), "example-key");
    let next = c.inspect(&f.write(&zip(&v2)), None).unwrap();
    assert_eq!(next.info.fingerprint, p.info.fingerprint);
    let mut e = v2.clone();
    e[3].1.push(b' '); // Same JSON, different signed bytes.
    assert_eq!(
        c.inspect(&f.write(&zip(&e)), None).unwrap_err(),
        "invalidSignature"
    );
    e.pop();
    assert_eq!(
        c.inspect(&f.write(&zip(&e)), None).unwrap_err(),
        "invalidSignature"
    );
    let mut bad = v2.clone();
    bad[4].1[0] ^= 1;
    assert_eq!(
        c.inspect(&f.write(&zip(&bad)), None).unwrap_err(),
        "invalidSignature"
    );
    let mut orphan = entries(sample("1.1.0"));
    orphan.push(v2[4].clone());
    assert_eq!(
        c.inspect(&f.write(&zip(&orphan)), None).unwrap_err(),
        "invalidSignature"
    );
    for e in [
        signed(sample("1.1.0"), "other-key"),
        entries(sample("1.1.0")),
    ] {
        assert_eq!(
            c.inspect(&f.write(&zip(&e)), None).unwrap_err(),
            "publisherMismatch"
        );
    }
    c.install(&f.write(&zip(&v2)), None, &next.digest).unwrap();
    c.uninstall(ID).unwrap();
}

#[test]
fn official_metadata_cannot_create_trust_or_override_signature_policy() {
    let f = Fixture::new();
    let c = f.catalog();
    for publisher in ["VoXnip", "vOxNiP", "VoXnip · 截语", "V O X N I P"] {
        let mut m = sample("1.0.0");
        m["publisher"]["name"] = json!(publisher);
        assert_eq!(
            c.inspect(&f.write(&zip(&entries(m))), None).unwrap_err(),
            "publisherMismatch"
        );
    }
    let mut m = sample("1.0.0");
    m["id"] = json!("org.voxnip.ocr");
    assert!(c
        .inspect(&f.write(&zip(&entries(m.clone()))), None)
        .is_err());
    m["publisher"]["name"] = json!("VoXnip");
    let unsigned = zip(&entries(m.clone()));
    let file = f.write(&unsigned);
    assert_eq!(c.inspect(&file, None).unwrap_err(), "publisherMismatch");
    assert!(Catalog::new(
        c.root.clone(),
        Some(("voxnip-release-1", package::TEST_KEY)),
        "0.1.0"
    )
    .is_err());
    let dev = Catalog::new(
        c.root.clone(),
        Some(("voxnip-test-1", package::TEST_KEY)),
        "0.1.0",
    )
    .unwrap();
    assert!(dev.inspect(&file, None).is_err());
    let file = f.write(&zip(&signed(m, "voxnip-test-1")));
    assert!(c.inspect(&file, Some(package::TEST_KEY)).is_err());
    let preview = dev.inspect(&file, None).unwrap();
    assert!(preview.info.signed && preview.info.development && preview.info.official);
    dev.install(&file, None, &preview.digest).unwrap();
    assert!(c.launch("ocr").is_err());
    dev.launch("ocr").unwrap();
}

#[test]
fn changed_import_and_interrupted_update_leave_the_original_usable() {
    let f = Fixture::new();
    let c = f.catalog();
    let v1 = zip(&entries(sample("1.0.0")));
    let v2 = zip(&entries(sample("2.0.0")));
    let p = c.inspect(&f.write(&v1), None).unwrap();
    assert_eq!(
        c.install(&f.write(&v2), None, &p.digest).unwrap_err(),
        "changed"
    );
    assert!(c.list().unwrap().is_empty());
    c.install(&f.write(&v1), None, &p.digest).unwrap();
    for (version, publisher, error) in [
        ("2.0.0", "Other", "publisherMismatch"),
        ("1.0.0", "Example", "versionConflict"),
        ("1.0.0+other", "Example", "versionConflict"),
        ("0.9.9", "Example", "versionConflict"),
    ] {
        let mut m = sample(version);
        m["publisher"]["name"] = json!(publisher);
        m["name"]["en"] = json!("Changed");
        let file = f.write(&zip(&entries(m)));
        assert_eq!(c.inspect(&file, None).unwrap_err(), error);
    }
    let file = f.write(&v2);
    let locked = disk::read(&c.state(), false).unwrap().0;
    assert_eq!(c.install(&file, None, &hash(&v2)).unwrap_err(), "occupied");
    assert!(c.enable(ID, false).is_err());
    drop(locked);
    assert!(!c.root.join(ID).join("2.0.0").exists());
    assert!(c
        .launch("ocr")
        .unwrap()
        .get_program()
        .to_string_lossy()
        .contains("1.0.0"));
    c.enable(ID, false).unwrap();
    assert!(!c.install(&file, None, &hash(&v2)).unwrap().enabled);
    c.enable(ID, true).unwrap();
    fs::write(c.root.join(ID).join("2.0.0").join(ENTRY), "tampered").unwrap();
    assert!(c.launch("ocr").is_err());
    c.rollback(ID).unwrap();
    assert!(c.launch("ocr").is_ok());
}

#[test]
fn launch_protects_all_files_and_uninstall_preserves_unrelated_data() {
    let f = Fixture::new();
    let c = f.catalog();
    let data = zip(&entries(sample("1.0.0")));
    c.install(&f.write(&data), None, &hash(&data)).unwrap();
    let path = c.root.join(ID).join("1.0.0");
    let launch = c.launch("ocr").unwrap();
    let guarded = [
        ENTRY,
        "resources/lang/dict",
        "manifest.json",
        package::RECEIPT,
    ];
    for name in guarded {
        assert!(fs::write(path.join(name), "replace").is_err());
    }
    assert!(fs::rename(&path, path.with_extension("gone")).is_err());
    assert!(c.uninstall(ID).is_err());
    drop(launch);
    for name in guarded {
        let file = path.join(name);
        let original = fs::read(&file).unwrap();
        fs::write(&file, "replace").unwrap();
        assert!(c.launch("ocr").is_err());
        assert!(c.uninstall(ID).is_err());
        assert_eq!(fs::read(&file).unwrap(), b"replace");
        fs::write(file, original).unwrap();
    }
    let link = f.0.join("alias");
    fs::hard_link(path.join(ENTRY), &link).unwrap();
    assert!(c.launch("ocr").is_err());
    fs::remove_file(link).unwrap();
    let extra = path.join("bin/windows-x86_64/extra.dll");
    fs::write(&extra, "user file").unwrap();
    assert!(c.launch("ocr").is_err());
    c.uninstall(ID).unwrap();
    assert!(!path.join(ENTRY).exists());
    assert_eq!(fs::read(extra).unwrap(), b"user file");
}

#[test]
fn settings_require_exact_schema_labels_and_protocol() {
    let f = Fixture::new();
    let c = f.catalog();
    let check = |m| c.verify(zip(&entries(m)), |_| None).is_ok();
    let mut m = configurable("0.1.0");
    let schema = m["settings"].clone();
    let first = &schema[0];
    let second = &schema[1];
    for invalid in [
        Value::Null,
        json!({}),
        json!([first, first]),
        Value::Array(
            (0..17)
                .map(|i| {
                    let mut v = second.clone();
                    v["key"] = json!(i.to_string());
                    v
                })
                .collect(),
        ),
    ] {
        m["settings"] = invalid;
        assert!(!check(m.clone()));
    }
    for (path, invalid) in [
        ("/0/type", json!("script")),
        ("/0/key", json!("")),
        ("/0/key", json!("x".repeat(65))),
        ("/0/key", json!("../file")),
        ("/1/key", json!("中文")),
        ("/0/default", json!("es")),
        ("/1/default", json!(0)),
        ("/0/options", json!([first["options"][0]])),
        (
            "/0/options",
            json!([first["options"][0], first["options"][0]]),
        ),
        (
            "/0/options",
            Value::Array(
                (0..33)
                    .map(|i| json!({"value":i.to_string(),"label":first["label"]}))
                    .collect(),
            ),
        ),
        ("/0/options/1/value", json!("file://test")),
        ("/0/options/1/label", json!({"zh":"中文"})),
        ("/0/options/1", json!(["en-US", first["label"]])),
        ("/1/label/en", json!("x".repeat(129))),
        ("/1/label/fr", json!(" ")),
        (
            "/1/label",
            json!({"zh":"中文","en":"English","de":"Deutsch"}),
        ),
    ] {
        m["settings"] = schema.clone();
        *m["settings"].pointer_mut(path).unwrap() = invalid;
        assert!(!check(m.clone()), "{path}");
    }
    for (path, key) in [
        ("/0", "script"),
        ("/1", "options"),
        ("/0/options/0", "path"),
    ] {
        m["settings"] = schema.clone();
        m["settings"].pointer_mut(path).unwrap()[key] = json!("run");
        assert!(!check(m.clone()));
    }
    m["settings"] = schema;
    let mut files = entries(m.clone());
    files[3].1 = String::from_utf8(files[3].1.clone())
        .unwrap()
        .replace(r#""en":"Hints""#, r#""en":"Changed","en":"Hints""#)
        .into_bytes();
    assert!(c.verify(zip(&files), |_| None).is_err());
    m.as_object_mut().unwrap().remove("settings");
    assert!(!check(m.clone()));
    m["settings"] = json!([]);
    assert!(check(m.clone()));
    m["capability"] = json!("qr");
    assert!(!check(m.clone()));
    m["protocol"] = json!("selection-png/1");
    assert!(check(m.clone()));
    m["capability"] = json!("ocr");
    assert!(!check(m.clone()));
    m["format"] = json!(1);
    assert!(!check(m));
}

#[test]
fn manifest_requires_exact_protocol_bounds_files_and_unique_keys() {
    let f = Fixture::new();
    let c = f.catalog();
    let reject = |files: &[(String, Vec<u8>)]| assert!(c.verify(zip(files), |_| None).is_err());
    for (field, value) in [
        ("format", json!(2)),
        ("publisher", json!({"name":"Example","keyId":null})),
        ("target", json!("windows-aarch64")),
        ("protocol", json!("selection-png/2")),
        ("access", json!(["selection.image", "screen.region"])),
        ("access", json!([])),
        ("capability", json!("unknown")),
        ("host", json!({"api": 2, "min":"0.1.0"})),
        ("host", json!({"api": 1, "min":"0.2.0"})),
        (
            "host",
            json!({"api": 1, "min":"0.0.1", "maxExclusive":"0.1.0"}),
        ),
        ("id", json!("org..bad")),
        ("id", json!("../escape")),
        ("id", json!("aux.reader")),
        ("version", json!("01.0.0")),
        ("version", json!("1.0.0/escape")),
        ("script", json!("run")),
    ] {
        let mut m = sample("1.0.0");
        m[field] = value;
        reject(&entries(m));
    }
    let valid = entries(sample("1.0.0"));
    let raw = std::str::from_utf8(&valid[3].1).unwrap();
    for malformed in [
        format!("\u{feff}{raw}"),
        raw.replace("\"format\":1", "\"format\":1,\"format\":1"),
        raw.replace("\"zh\":", "\"zh\":\"changed\",\"zh\":"),
        raw.replace("\"api\":1", "\"api\":1,\"api\":1"),
        raw.replace("\"size\":90", "\"size\":91"),
        raw.replace("\"size\":90", "\"size\":90,\"size\":90"),
    ] {
        let mut invalid = valid.clone();
        invalid[3].1 = malformed.into_bytes();
        reject(&invalid);
    }
    for index in 0..3 {
        let mut altered = valid.clone();
        altered[index].1[0] ^= 1;
        reject(&altered);
        altered.remove(index);
        reject(&altered);
    }
    let mut extra = valid;
    extra.push(("resources/undeclared".into(), vec![]));
    reject(&extra);
}

#[test]
fn container_rejects_unsafe_paths_special_files_and_hidden_entries() {
    use package::unpack;
    for name in [
        "/absolute",
        "C:/absolute",
        r"\\server\share",
        r"a\b",
        "a:b",
        "path/./x",
        "../file",
        "file.",
        "file ",
        "con.txt",
        "con .txt",
        "lpt¹.txt",
        "aux",
        "COM1",
        "CONOUT$",
        "resources//file",
        "resources/../file",
        "res/name?",
        "dir/",
    ] {
        let bytes = zip(&[(name.into(), vec![])]);
        assert!(unpack(&bytes).is_err(), "{name}");
    }
    for name in ["FILE", "file/sub", "File/sub"] {
        assert!(unpack(&zip(&[("file".into(), vec![]), (name.into(), vec![])])).is_err());
    }
    let normal = zip(&[("a".into(), vec![42]), ("b".into(), vec![0])]);
    assert!(unpack(&normal).is_ok());
    let header = normal.windows(4).position(|s| s == b"PK\x01\x02").unwrap();
    for attr in [0x400u32, 0x10, 0o120777 << 16, 0o010644 << 16] {
        let mut bytes = normal.clone();
        bytes[header + 38..header + 42].copy_from_slice(&attr.to_le_bytes());
        assert!(unpack(&bytes).is_err());
    }
    for (local, central, mask) in [(6, 8, 1), (6, 8, 0x40), (8, 10, 0x20)] {
        let mut bytes = normal.clone();
        bytes[header + central] |= mask;
        bytes[local] |= mask;
        assert!(unpack(&bytes).is_err());
    }
    let mut mismatch = normal.clone();
    mismatch[30] = b'c';
    assert!(unpack(&mismatch).is_err());
    let mut duplicate = normal;
    duplicate[30] = b'b';
    duplicate[header + 46] = b'b';
    assert!(unpack(&duplicate).is_err());
}

#[test]
fn compressed_and_decoded_sizes_are_bounded_separately() {
    let f = Fixture::new();
    let file = f.write(&vec![0; package::LIMIT + 1]);
    assert_eq!(f.catalog().inspect(&file, None).unwrap_err(), "tooLarge");
    for files in [
        vec![
            ("one".into(), vec![0; package::LIMIT]),
            ("two".into(), vec![1]),
        ],
        vec![("manifest.json".into(), vec![0; 65537])],
        (0..129).map(|i| (format!("file{i}"), vec![])).collect(),
    ] {
        let bytes = zip(&files);
        assert!(bytes.len() < package::LIMIT);
        assert_eq!(package::unpack(&bytes).unwrap_err(), "tooLarge");
    }

    // A host with release credentials must still apply the ordinary 8 MiB
    // limit before decoding an untrusted payload, even with a tiny ZIP.
    let catalog = Catalog::new(
        f.catalog().root,
        Some((
            "voxnip-release-1",
            include_str!("../../../plugins/voxnip-release-1.pub").trim(),
        )),
        "0.1.0",
    )
    .unwrap();
    let mut content = entries(configurable("0.1.0"));
    content[2].1.resize(package::LIMIT, 0);
    let mut manifest: Value = serde_json::from_slice(&content[3].1).unwrap();
    manifest["files"][2]["size"] = json!(package::LIMIT);
    content[3].1 = serde_json::to_vec(&manifest).unwrap();
    let archive = zip(&content);
    assert!(archive.len() < package::LIMIT);
    assert_eq!(
        catalog.inspect(&f.write(&archive), None).unwrap_err(),
        "tooLarge"
    );
    let file = f.write(&[]);
    fs::File::create(&file)
        .unwrap()
        .set_len(package::AGENT_ZIP as u64 + 1)
        .unwrap();
    assert_eq!(catalog.inspect(&file, None).unwrap_err(), "tooLarge");
}

#[test]
#[ignore = "requires reviewed official and example reader packages and a synthetic PNG"]
fn two_offline_readers_switch_update_and_rollback_in_one_host() {
    use std::process::Stdio;
    let dir = PathBuf::from(std::env::var_os("VOXNIP_TEST_PACKS").unwrap());
    let public_key = std::env::var("VOXNIP_TEST_PUBLIC_KEY").unwrap();
    let fixture = Fixture::new();
    let catalog = || {
        Catalog::new(
            fixture.catalog().root,
            Some(("voxnip-release-1", &public_key)),
            "0.1.0",
        )
        .unwrap()
    };
    let host = catalog();
    let install = |path: PathBuf| {
        let p = host.inspect(&path, None).unwrap();
        host.install(&path, None, &p.digest).unwrap()
    };
    let image = fs::read(dir.join("sample.png")).unwrap();
    let verify = |name: &str| {
        let mut cmd = catalog().launch("ocr").unwrap();
        assert!(cmd.get_program().to_string_lossy().contains(name));
        let mut child = cmd
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        child.stdin.take().unwrap().write_all(&image).unwrap();
        let result = child.wait_with_output().unwrap();
        assert!(result.status.success());
        let reply: Value = serde_json::from_slice(&result.stdout).unwrap();
        let text = reply["text"].as_str().unwrap();
        assert!(
            text.to_uppercase().contains("WINDOWS") && text.contains("2026"),
            "unexpected OCR reply"
        );
    };
    let first = install(dir.join("ocr.vxplugin"));
    assert!(first.active && first.official && first.signed);
    let second = install(dir.join("reader-0.1.0.vxplugin"));
    assert!(!second.active && !second.official && !second.signed);
    verify("org.voxnip.ocr");
    host.select(&second.id).unwrap();
    verify("org.example.reader");
    let next = install(dir.join("reader-0.1.1.vxplugin"));
    assert!(next.active && next.can_rollback && next.version == "0.1.1");
    verify("0.1.1");
    let newer = dir.join("reader-0.1.1.vxplugin");
    assert!(host.install(&newer, None, "stale-digest").is_err());
    verify("0.1.1");
    host.rollback(&next.id).unwrap();
    verify("0.1.0");
    host.enable(&next.id, false).unwrap();
    assert!(host.launch("ocr").is_err());
    host.select(&first.id).unwrap();
    verify("org.voxnip.ocr");
    host.uninstall(&next.id).unwrap();
    host.uninstall(&first.id).unwrap();
    assert!(catalog().list().unwrap().is_empty());
}

#[test]
fn action_packages_require_exact_inputs_and_cannot_impersonate_an_agent() {
    let f = Fixture::new();
    let host = f.catalog();
    for (cap, protocol, access) in [
        (
            "recognition",
            "recognition/1",
            json!(["selection.image", "ink.strokes"]),
        ),
        (
            "translate",
            "selection-action/1",
            json!(["selection.image", "agent.translate"]),
        ),
        ("redact", "selection-action/1", json!(["selection.image"])),
        (
            "selection",
            "selection-action/1",
            json!(["selection.image"]),
        ),
        ("stitch", "images-png/1", json!(["history.images"])),
    ] {
        let mut m = configurable("1.0.0");
        m["capability"] = json!(cap);
        m["protocol"] = json!(protocol);
        m["access"] = access;
        let inspect = |m| host.inspect(&f.write(&zip(&entries(m))), None);
        let accepted = inspect(m.clone()).unwrap();
        assert!(!accepted.info.official_agent());
        for (key, value) in [
            ("protocol", json!("agent-text/3")),
            ("access", json!(["annotation.text"])),
            ("format", json!(1)),
        ] {
            let mut invalid = m.clone();
            invalid[key] = value;
            assert!(inspect(invalid).is_err(), "{cap} {key}");
        }
    }
}

#[test]
fn selection_text_is_opt_in_and_cannot_be_granted_by_catalog_edits() {
    for cap in ["translate", "selection"] {
        let fixture = Fixture::new();
        let host = fixture.catalog();
        let mut manifest = configurable("1.0.0");
        manifest["capability"] = json!(cap);
        manifest["protocol"] = json!("selection-action/1");
        let mut access = vec!["selection.image"];
        if cap == "translate" {
            access.push("agent.translate");
        }
        manifest["access"] = json!(access);
        let install = |m| {
            let bytes = zip(&entries(m));
            host.install(&fixture.write(&bytes), None, &hash(&bytes))
                .unwrap()
        };
        assert!(install(manifest.clone()).inputs.is_empty());
        // A catalog written before the inputs field existed has the same
        // permission set as the originally installed PNG-only receipt.
        let mut state: Value = serde_json::from_slice(&fs::read(host.state()).unwrap()).unwrap();
        state[ID]["current"]["info"]
            .as_object_mut()
            .unwrap()
            .remove("inputs");
        fs::write(host.state(), serde_json::to_vec(&state).unwrap()).unwrap();
        assert!(host.list().unwrap()[0].inputs.is_empty());
        host.launch(cap).unwrap();
        let mut forged = state.clone();
        forged[ID]["current"]["info"]["inputs"] = json!(["selection-text/1"]);
        fs::write(host.state(), serde_json::to_vec(&forged).unwrap()).unwrap();
        assert!(host.list().is_err());
        access.push("selection.text");
        forged[ID]["current"]["info"]["access"] = json!(access);
        fs::write(host.state(), serde_json::to_vec(&forged).unwrap()).unwrap();
        assert!(host.launch(cap).is_err());
        fs::write(host.state(), serde_json::to_vec(&state).unwrap()).unwrap();

        manifest["version"] = json!("1.1.0");
        let inspect = |m| host.inspect(&fixture.write(&zip(&entries(m))), None);
        let mut no_input = manifest.clone();
        no_input["access"] = json!(access);
        assert!(inspect(no_input).is_err());
        manifest["inputs"] = json!(["selection-text/1"]);
        assert!(inspect(manifest.clone()).is_err());
        manifest["access"] = json!(access);
        for (key, bad) in [
            ("inputs", json!(null)),
            ("inputs", json!([])),
            ("inputs", json!("selection-text/1")),
            ("inputs", json!(["selection-text/1", "selection-text/1"])),
            ("inputs", json!(["selection-text/2"])),
            ("capability", json!("redact")),
            ("protocol", json!("selection-text/1")),
            ("format", json!(1)),
            ("access", json!(["selection.text", "selection.image"])),
        ] {
            let mut rejected = manifest.clone();
            rejected[key] = bad;
            assert!(inspect(rejected).is_err(), "{cap} {key}");
        }
        let preview = inspect(manifest.clone()).unwrap();
        assert_eq!(preview.info.inputs, ["selection-text/1"]);
        assert_eq!(preview.info.access, access);
        assert_eq!(install(manifest).inputs, ["selection-text/1"]);
        host.launch(cap).unwrap();
        assert_eq!(host.list().unwrap()[0].inputs, ["selection-text/1"]);
        host.rollback(ID).unwrap();
        assert!(host.list().unwrap()[0].inputs.is_empty());
        host.launch(cap).unwrap();
    }
}
