use std::{
    io::Write,
    process::{Command, Stdio},
};

fn run(input: &[u8], settings: Option<&str>) -> String {
    let mut command = Command::new(env!("CARGO_BIN_EXE_voxnip-qwen"));
    command
        .env_remove("VOXNIP_PLUGIN_SETTINGS")
        .env_remove("VOXNIP_AGENT_MODEL");
    if let Some(settings) = settings {
        command.env("VOXNIP_PLUGIN_SETTINGS", settings);
    }
    let mut child = command
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(input).unwrap();
    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    assert!(output.stderr.is_empty());
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn compact_is_opt_in_and_errors_do_not_echo_private_text() {
    let private = br#"{"op":"shorten","requestId":"r1","target":"a1","input":{"text":"private"}}"#;
    for settings in [None, Some(r#"{"compact":false,"locale":"zh"}"#)] {
        assert_eq!(run(private, settings), "{\"error\":\"disabled\"}\n");
    }
    for settings in ["invalid", r#"{"compact":"true"}"#, "[]"] {
        assert_eq!(run(private, Some(settings)), "{\"error\":\"invalid\"}\n");
    }
}

#[test]
fn only_one_valid_command_is_accepted() {
    for input in [
        &b""[..],
        br#"{"op":"shorten"}"#,
        br#"{"op":"shorten","requestId":"r1","target":"a1","input":{"text":"  "}}"#,
        br#"{"op":"shorten","requestId":"r1","target":"a1","input":{"text":"private"}}{"op":"download"}"#,
        br#"{"op":"invalid"}"#,
        &[0xff],
        &[b' '; 128 * 1024 + 1],
    ] {
        assert_eq!(
            run(input, Some(r#"{"compact":true}"#)),
            "{\"error\":\"invalid\"}\n"
        );
    }
}

fn session() -> std::process::Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_voxnip-qwen"));
    cmd.arg("--session")
        .env_remove("VOXNIP_AGENT_VISION")
        .env("VOXNIP_PLUGIN_SETTINGS", r#"{"compact":true}"#)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    cmd
}

#[test]
#[ignore = "requires staged runtime and matching text and vision weights"]
fn local_vision_reads_only_the_current_image() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    use std::io::BufRead;
    let mut child = session()
        .env(
            "VOXNIP_AGENT_VISION",
            std::env::var_os("VOXNIP_AGENT_VISION").unwrap(),
        )
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
    for (id, left, right, colors) in [
        ("r1", [255u8, 0, 0], [0, 255, 0], ['红', '绿']),
        ("r2", [0, 0, 255], [255, 255, 0], ['蓝', '黄']),
    ] {
        let mut pixels = Vec::new();
        for _ in 0..256 {
            pixels.extend(left.repeat(256));
            pixels.extend(right.repeat(256));
        }
        let mut bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut bytes, 512, 256);
            encoder.set_color(png::ColorType::Rgb);
            encoder
                .write_header()
                .unwrap()
                .write_image_data(&pixels)
                .unwrap();
        }
        let data = serde_json::json!({"op":"describeSelection","requestId":id,"target":"selection",
            "input":{"language":"zh","image":STANDARD.encode(bytes)}});
        writeln!(input, "{data}").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        let reply: serde_json::Value = serde_json::from_str(&line).unwrap();
        assert_eq!(reply["target"], "selection");
        assert_eq!(reply["requestId"], id);
        let text = reply["text"].as_str().unwrap();
        assert!(text.find(colors[0]).unwrap() < text.find(colors[1]).unwrap());
    }
    drop(input);
    assert!(child.wait().unwrap().success());
}

#[test]
fn multiple_frames_flush_individually_without_starting_a_model() {
    use std::io::BufRead;
    let mut child = session().env_remove("VOXNIP_AGENT_MODEL").spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
    for (request, error) in [
        (vec![b'a'; 130 * 1024], "invalid"),
        (br#"{"op":"download"}"#.to_vec(), "invalid"),
        (br#"{"op":"status"}"#.to_vec(), "invalid"),
        (
            job_for_test("correct", serde_json::json!({"text":"private"})),
            "missing",
        ),
        (br#"{"op":"edit"}"#.to_vec(), "invalid"),
    ] {
        input.write_all(&request).unwrap();
        input.write_all(b"\n").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        assert_eq!(line, format!("{{\"error\":\"{error}\"}}\n"));
    }
    drop(input);
    assert!(child.wait().unwrap().success());
}

// Explicit local-model acceptance only. No pull, screenshots or user notes.
// Time process startup through validated output. UI and speech run in the host.
#[test]
#[ignore = "requires staged plugin runtime and VOXNIP_AGENT_MODEL"]
fn local_model_warm_latency_and_annotation_constraints() {
    use serde_json::{json, Value};
    use std::io::BufRead;
    use std::time::Instant;
    let mut child = session().spawn().unwrap();
    let mut input = child.stdin.take().unwrap();
    let mut output = std::io::BufReader::new(child.stdout.take().unwrap());
    let mut ask = |bytes: &[u8]| {
        input.write_all(bytes).unwrap();
        input.write_all(b"\n").unwrap();
        let mut line = String::new();
        output.read_line(&mut line).unwrap();
        line
    };
    let samples = [
        "图标",
        "提示框",
        "标题",
        "按钮",
        "正文",
        "标签",
        "卡片",
        "圆角",
        "横幅",
        "菜单",
        "工具栏",
        "面板",
        "浮窗",
        "输入框",
        "列表",
        "对话框",
        "表格",
        "徽标",
        "页脚",
        "搜索框",
    ];
    let warm = job_for_test(
        "correct",
        json!({"text":"请把按扭改成蓝色。","terms":["按钮"]}),
    );
    assert!(ask(&warm).contains("按钮"));
    caption_constraints(&mut ask);
    for op in ["shorten", "correct", "translate", "fit", "draft"] {
        let mut elapsed = Vec::new();
        for (i, object) in samples.iter().enumerate() {
            let size = format!("{}px", 10 + i);
            let input = match op {
                "shorten" => {
                    json!({"text":format!("嗯，我想说的是，请把左边这个{object}往右移动 {size}，别改颜色。")})
                }
                "correct" => {
                    json!({"text":format!("请把{object}和按扭改成蓝色。"),"terms":["按钮"]})
                }
                "translate" => {
                    json!({"text":format!("请把{object}左移{size}，别改颜色。"),"language":"en","preserve":[size]})
                }
                "fit" => {
                    json!({"text":format!("麻烦把这一个{object}的宽度调整为{size}，颜色不要改"),"maxChars":18,"preserve":[size]})
                }
                "draft" => json!({"items":[
                    {"id":"a1","text":format!("麻烦把{object}左移{size}")},
                    {"id":"a2","text":"标题改为18px，不改颜色"},
                    {"id":"a3","text":"请把第三个按钮改成蓝色"}
                ]}),
                _ => unreachable!(),
            };
            let bytes = job_for_test(op, input);
            let start = Instant::now();
            let output = ask(&bytes);
            elapsed.push(start.elapsed());
            let value: Value = serde_json::from_str(&output).unwrap();
            assert_eq!(value["requestId"], "r1", "{op} sample {i}");
            if op == "draft" {
                let items = value["items"].as_array().unwrap();
                assert_eq!(items.len(), 3);
                for (j, item) in items.iter().enumerate() {
                    assert_eq!(item["id"], format!("a{}", j + 1));
                }
                assert!(items[0]["text"].as_str().unwrap().contains(&size));
                assert!(items[1]["text"].as_str().unwrap().contains("颜色"));
            } else {
                let text = value["text"].as_str().unwrap();
                if op == "correct" {
                    assert!(text.contains("按钮") && !text.contains("按扭"));
                } else {
                    assert!(text.contains(&size));
                }
                if op == "fit" {
                    assert!(text.chars().count() <= 18);
                }
            }
        }
        elapsed.sort_unstable();
        println!(
            "{op} n=20 median={:?} p95={:?}",
            (elapsed[9] + elapsed[10]) / 2,
            elapsed[18]
        );
    }
    drop(input);
    assert!(child.wait().unwrap().success());
}

fn job_for_test(op: &str, input: serde_json::Value) -> Vec<u8> {
    serde_json::to_vec(&serde_json::json!({
        "op":op,"requestId":"r1","target":if op=="draft" {"draft"} else {"a1"},"input":input
    }))
    .unwrap()
}

fn caption_constraints(ask: &mut impl FnMut(&[u8]) -> String) {
    use serde_json::{json, Value};
    let mut run = |op: &str, input: Value| -> Value {
        serde_json::from_str(&ask(&job_for_test(op, input))).unwrap()
    };
    let note="我觉得这里就是这个保存按钮现在有一点点太靠右边了，我想要把这个保存按钮往左边移动 8px，其他地方保持不变，不要调整其他地方。";
    let reply = run("shorten", json!({"text":note}));
    let shortened = reply["text"]
        .as_str()
        .expect("must shorten while retaining both negative clauses");
    assert!(shortened.chars().count() < note.chars().count());
    for term in [
        "保存按钮",
        "右",
        "左",
        "8px",
        "其他地方保持不变，不要调整其他地方。",
    ] {
        assert!(shortened.contains(term), "shorten lost {term}");
    }
    let text = "请将页面右侧的蓝色按钮往左移动 16px，保留原来的文字和图标。";
    for limit in [22, 28] {
        let fitted = run("fit", json!({"text":text,"maxChars":limit}));
        let result = fitted["text"]
            .as_str()
            .expect("caption with retained text and icon should fit");
        assert!(result.chars().count() <= limit);
        for term in ["页面右侧", "蓝色按钮", "左", "16px", "保留", "文字和图标"] {
            assert!(result.contains(term), "fit lost {term}");
        }
    }
    assert_eq!(
        run("fit", json!({"text":text,"maxChars":10}))["error"],
        "unchanged"
    );
    let menu = run(
        "fit",
        json!({"text":"请把菜单栏的背景颜色改成 #102030，保留原有的文字和图标。","maxChars":26,"preserve":["#102030"]}),
    );
    let label = menu["text"].as_str().expect("owner and color should fit");
    for key in ["菜单栏", "背景", "#102030", "保留", "文字和图标"] {
        assert!(label.contains(key), "fit lost {key}");
    }
    let corrected = run(
        "correct",
        json!({"text":"请把右边的按扭向下移动 16px，背景颜色不要改。","terms":["按钮"]}),
    );
    assert_eq!(
        corrected["text"],
        "请把右边的按钮向下移动 16px，背景颜色不要改。"
    );
}
