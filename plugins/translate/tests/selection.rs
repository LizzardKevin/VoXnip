use serde_json::{json, Value};
use std::{
    io::Write,
    process::{Command, Stdio},
};

fn run(request: &[u8]) -> Value {
    let mut child = Command::new(env!("CARGO_BIN_EXE_voxnip-translate"))
        .arg("--selection-text")
        .env(
            "VOXNIP_PLUGIN_SETTINGS",
            r#"{"language":"ja","target":"en"}"#,
        )
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(request).unwrap();
    let result = child.wait_with_output().unwrap();
    assert!(result.status.success());
    assert_eq!(result.stdout.iter().filter(|&&b| b == b'\n').count(), 1);
    serde_json::from_slice(&result.stdout).unwrap()
}

#[test]
fn selected_text_does_not_use_an_ocr_engine_or_change_spacing() {
    let text = "設定画面を開く\n请 确认 16px";
    let request = json!({"protocol":"selection-text/1","text":text,"area":[30,12,300,90]});
    assert_eq!(
        run(format!("{request}\n").as_bytes()),
        json!({"type":"translate","language":"en","text":text,"area":[30,12,300,90]})
    );
    for (key, value) in [
        ("area", json!([0, 0, 0, 1])),
        ("area", json!([16384, 1, 1, 1])),
        ("area", json!([4294967295_u32, 0, 2, 1])),
        ("protocol", json!("selection-text/2")),
        ("text", json!("  ")),
        ("text", json!("x".repeat(12001))),
        ("send", json!(true)),
    ] {
        let mut bad = request.clone();
        bad[key] = value;
        assert_eq!(run(bad.to_string().as_bytes()), json!({"error":"failed"}));
    }
    assert_eq!(
        run(format!("{request}\n{request}").as_bytes()),
        json!({"error":"failed"})
    );
}
