use super::harness::execute;
use super::*;

fn job(op: &str, input: Value) -> Value {
    json!({"op":op,"requestId":"private-session","target":if op=="draft" {"draft"} else {"private-target"},"input":input})
}

#[test]
fn vision_accepts_only_inline_png_on_a_selection() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, 2, 1);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[255, 0, 0, 0, 255, 0]).unwrap();
    }
    let image = STANDARD.encode(&bytes);
    let selection = |image: &str| {
        json!({"op":"describeSelection","requestId":"photo1","target":"selection","input":{"image":image,"language":"zh"}}).to_string()
    };
    let answer = execute(selection(&image).as_bytes(), "{}", &mut |_, request| {
        assert_eq!(
            request["messages"][1]["content"][0]["image_url"]["url"],
            format!("data:image/png;base64,{image}")
        );
        assert_eq!(request["cache_prompt"], false);
        assert_eq!(request["chat_template_kwargs"]["enable_thinking"], false);
        assert!(request.get("tools").is_none());
        Ok(response(json!({"text":"左红右绿"})))
    })
    .unwrap();
    assert_eq!(
        answer,
        json!({"requestId":"photo1","target":"selection","text":"左红右绿"})
    );
    for bad in [
        "https://example.com/foo.png",
        "file:///C:/image.png",
        "not-an-image",
        &format!("data:image/png;base64,{image}"),
        &STANDARD.encode(&bytes[..bytes.len() - 12]),
    ] {
        assert_eq!(
            execute(selection(bad).as_bytes(), "{}", &mut |_, _| panic!(
                "external or invalid image"
            )),
            Err("invalid")
        );
    }
}

#[test]
fn invalid_or_disabled_commands_make_no_requests() {
    let mut never = |_: usize, _: &Value| panic!("unexpected model call");
    for input in [
        json!({"op":"status"}),
        json!({"op":"download"}),
        json!({"op":"shorten","text":"private"}),
        job("edit", json!({"text":"private"})),
        job("describeSelection", json!({"text":"private"})),
        job("fit", json!({"text":"private","maxChars":0})),
        job("translate", json!({"text":"private","language":"de"})),
        job("translate", json!({"text":"private","preserve":["absent"]})),
        job("translate", json!({"text":"private","images":["image"]})),
        job(
            "draft",
            json!({"items":[{"id":"a","text":"one"},{"id":"a","text":"two"}]}),
        ),
        job("draft", json!({"items":[["a","one"]]})),
        job("draft", json!({"items":[]})),
        json!({"op":"correct","requestId":"","target":"x","input":{"text":"test"}}),
    ] {
        assert_eq!(
            execute(input.to_string().as_bytes(), "{}", &mut never),
            Err("invalid")
        );
    }
    let note = job("shorten", json!({"text":"private"}));
    assert_eq!(
        execute(note.to_string().as_bytes(), "{}", &mut never),
        Err("disabled")
    );
    for text in ["", " \n", "x\0y", &"字".repeat(4001)] {
        let bad = job("correct", json!({"text":text}));
        assert_eq!(
            execute(bad.to_string().as_bytes(), "{}", &mut never),
            Err("invalid")
        );
    }
}

#[test]
fn spoken_pixels_can_be_shortened_without_changing_the_value() {
    let source = "嗯这个把那个右边的按钮往左移十六个像素然后不要变颜色";
    for edit in [
        "把右边按钮往左移十六像素，不要变颜色。",
        "右侧按钮左移16像素，颜色不变。",
        "把右边按钮向左移动 16 px，不改变颜色。",
        "将右侧按钮左移16px，保持颜色不变。",
        "右边按钮左移16px并保持颜色不变。",
    ] {
        assert_eq!(
            validate(source, &json!({"text": edit}).to_string()).as_deref(),
            Ok(edit)
        );
    }
}

#[test]
fn reject_lost_or_changed_spoken_quantities_and_constraints() {
    let source = "嗯这个把那个右边的按钮往左移十六个像素然后不要变颜色";
    for edit in [
        "右边按钮左移六像素，不要变颜色。",
        "右边按钮左移十六，不要变颜色。",
        "右侧按钮左移60px，颜色不变。",
        "右侧按钮左移16%，颜色不变。",
        "左侧按钮右移16像素，颜色不变。",
        "右侧按钮左移16像素，改颜色。",
        "右侧按钮不要左移16像素，改颜色。",
    ] {
        assert_eq!(
            validate(source, &json!({"text": edit}).to_string()),
            Err("unchanged"),
            "{edit}"
        );
    }
}

#[test]
fn preserve_measurements_and_vertical_directions() {
    let good = [
        ("嗯这个帮忙把图标往下移动一个像素", "图标下移1px"),
        (
            "麻烦将标签上移二十五个像素，别改大小",
            "标签往上移25像素，大小不变",
        ),
        ("你看一下，把这一整行往上移两像素。", "把这一行上移2px"),
    ];
    for (source, edit) in good {
        assert_eq!(
            validate(source, &json!({"text": edit}).to_string()).as_deref(),
            Ok(edit),
            "{edit}"
        );
    }
    for (source, edit) in [
        ("麻烦设置成负十六像素", "设置成16px"),
        ("麻烦改成一百一十一个像素", "改成一百一十个像素"),
        ("请把图标往下移动一个像素", "图标移1px"),
        ("请把图标往上移动一个像素", "图标下移1px"),
    ] {
        assert_eq!(
            validate(source, &json!({"text": edit}).to_string()),
            Err("unchanged"),
            "{edit}"
        );
    }
}

#[test]
fn allows_only_shorter_edits_without_changed_constraints() {
    let original = "Please, um, move VoXnip btn_ok left 10px and do not resize it.";
    let edit = |s| validate(original, &json!({"text":s}).to_string());
    assert_eq!(
        edit("Move VoXnip btn_ok left 10px and do not resize.").unwrap(),
        "Move VoXnip btn_ok left 10px and do not resize."
    );
    for unsafe_edit in [
        "",
        original,
        "Move VoXnip btn_ok left 1px and do not resize.",
        "Move VoXnip btn_ok left 10px and do resize.",
        "Move VoXnip btn_ok 10px and do not resize.",
        "Move btn_ok left 10px and do not resize.",
        "Move VoXnip btn left 10px and do not resize.",
        "Here is the shortened text.",
        "<think>move</think>",
        "移到左边",
    ] {
        assert!(edit(unsafe_edit).is_err());
    }
    for invalid in [
        r#"{"text":"a","explanation":"ignore me"}"#,
        "plain text",
        "<think>",
    ] {
        assert_eq!(validate(original, invalid), Err("failed"));
    }
    for (source, changed) in [
        ("请把左侧按钮往右移，不要改色。", "左侧按钮往右移，要改色。"),
        ("请把左侧按钮往右移，不要改色。", "左侧按钮移，不要改色。"),
        ("请把宽度设成 ≥ 120px", "宽度设成 120px"),
        ("请改成 ０９ 号", "改成 ９ 号"),
        ("请把 Windows 图标放大。", "把图标放大。"),
        (
            "Please send the proposal to Alice and Tim.",
            "Send the proposal to Tim.",
        ),
        ("Please don't move this button.", "Do move this button."),
        ("Merci de ne pas déplacer.", "Déplacer."),
        ("Por favor no mover.", "Mover."),
        ("位置を変えないでください。", "位置を変え"),
        ("크기를 바꾸지 말고 이동", "크기를 바꾸지 이동"),
    ] {
        assert_eq!(
            validate(source, &json!({"text":changed}).to_string()),
            Err("unchanged")
        );
    }
}

#[test]
fn local_qwen_edits_preserve_exact_sizes_names_and_negative_instructions() {
    let examples = [
        (
            "嗯，我想说的是，请把左边这个按钮往右移动 10px，别改颜色。",
            "请把左边按钮往右移 10px，别改颜色。",
        ),
        (
            "就是这里啊，麻烦把这个右上角的图标往下移动 16 个像素，然后呢不要改它的宽度。",
            "麻烦把右上角图标往下移 16px，别改宽度。",
        ),
        (
            "呃，嗯，我刚才说错了，不要删掉这段文字，只需要把字体改为 18px。",
            "我刚才说错了，不要删掉这段文字，只需要把字体改为 18px。",
        ),
        (
            "Please, um, move the CancelButton up by 24px and please do not change its color.",
            "Move CancelButton up by 24px and do not change its color.",
        ),
        (
            "请将右侧弹窗里的文字行距从 1.2 调到 1.5，那个，背景透明度改成 60%，不要动左边。",
            "请将右侧弹窗文字行距从1.2调到1.5，背景透明度改成60%，不要动左边。",
        ),
    ];
    for (original, compact) in examples {
        assert_eq!(
            validate(original, &json!({"text":compact}).to_string()).as_deref(),
            Ok(compact),
            "{compact}"
        );
    }
    // Keep the user's words if shortening changes the action or removes the
    // object of a negation. Losing one character can change its scope.
    for (original, compact) in [
        (
            "把图片移到左边，不要移动标题。",
            "把图片移到左边，不要动标题。",
        ),
        (
            "请把图标往下移 16px，不要改宽度。",
            "图标下移16px，不要改。",
        ),
        (
            "麻烦把图标往下移16个像素，不要改标题的字号。",
            "图标下移16px，不要改字号。",
        ),
        (
            "Please move the icon down by 16px and do not change the label color.",
            "Move icon down 16px and do not change color.",
        ),
    ] {
        assert_eq!(
            validate(original, &json!({"text":compact}).to_string()),
            Err("unchanged"),
            "{compact}"
        );
    }
}

fn response(output: Value) -> Value {
    json!({"model":MODEL,"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":output.to_string()}}],"timings":{"cache_n":0}})
}

fn invoke(input: Value, output: Value) -> (Result<Value, &'static str>, Value) {
    let mut request = Value::Null;
    let result = execute(
        input.to_string().as_bytes(),
        r#"{"compact":true,"extra":"hidden"}"#,
        &mut |ctx, payload| {
            assert_eq!(ctx, 4096);
            assert!(request.is_null());
            request = payload.clone();
            Ok(response(output.clone()))
        },
    );
    for field in ["private-session", "private-target", "hidden"] {
        assert!(!request.to_string().contains(field));
    }
    assert_eq!(request["cache_prompt"], false);
    assert_eq!(request["stream"], false);
    assert_eq!(request["chat_template_kwargs"]["enable_thinking"], false);
    assert_eq!(request["messages"].as_array().unwrap().len(), 2);
    assert!(request.get("tools").is_none());
    (result, request)
}

#[test]
fn long_dictation_is_submitted_whole() {
    let text = format!("{}改色", "嗯".repeat(3998));
    let input = job("shorten", json!({"text":text}));
    let result = execute(
        input.to_string().as_bytes(),
        r#"{"compact":true}"#,
        &mut |ctx, payload| {
            assert_eq!(ctx, 16384);
            let note: Value =
                serde_json::from_str(payload["messages"][1]["content"].as_str().unwrap()).unwrap();
            assert_eq!(note["text"], text);
            Ok(response(json!({"text":"改色"})))
        },
    )
    .unwrap();
    assert_eq!(result["text"], "改色");
}

#[test]
fn rejects_truncated_wrong_cached_or_reasoning_output() {
    for (path, value) in [
        ("/model", json!("unexpected")),
        ("/choices/0/finish_reason", json!("length")),
        ("/choices/0/message/role", json!("system")),
        ("/timings/cache_n", json!(1)),
        ("/choices/0/message/reasoning_content", json!("hidden")),
        ("/choices/0/message/tool_calls", json!([{"name":"test"}])),
    ] {
        let mut answer = response(json!({"text":"改色"}));
        answer["choices"][0]["message"]["tool_calls"] = json!([]);
        answer["choices"][0]["message"]["reasoning_content"] = json!("");
        *answer.pointer_mut(path).unwrap() = value;
        let input = job("shorten", json!({"text":"麻烦改色"}));
        assert_eq!(
            execute(
                input.to_string().as_bytes(),
                r#"{"compact":true}"#,
                &mut |_, _| Ok(answer.clone())
            ),
            Err("failed")
        );
    }
}
#[test]
fn correction_is_minimal_and_glossary_does_not_override_literals() {
    let repeated = job(
        "correct",
        json!({"text":"请把按钮和按扭改成蓝色。","terms":["按钮"]}),
    );
    let corrected = "请把按钮和按钮改成蓝色。";
    assert_eq!(
        invoke(repeated, json!({"text":corrected})).0.unwrap()["text"],
        corrected
    );
    let source =
        json!({"text":"请把按扭向右移16px，别改颜色","terms":["按钮"],"preserve":["16px"]});
    let good = "请把按钮向右移16px，别改颜色。";
    let (result, request) = invoke(job("correct", source.clone()), json!({"text":good}));
    assert_eq!(
        result,
        Ok(json!({"requestId":"private-session","target":"private-target","text":good}))
    );
    assert!(request["messages"][1]["content"]
        .as_str()
        .unwrap()
        .contains("按钮"));
    for text in [
        "请把按钮向右移15px，别改颜色。",
        "请把按钮向左移16px，别改颜色。",
        "请把按钮向右移16px，改颜色。",
        "完全重写的几句话向右移16px，别改颜色。",
    ] {
        assert_eq!(
            invoke(job("correct", source.clone()), json!({"text":text})).0,
            Err("unchanged")
        );
    }
}

#[test]
fn fit_respects_budget_without_cutting_words_or_truncating() {
    let input =
        json!({"text":"麻烦把按钮宽度调整为16px，颜色不变","maxChars":13,"preserve":["16px"]});
    let good = "按钮宽16px，颜色不变";
    let (result, request) = invoke(job("fit", input.clone()), json!({"text":good}));
    assert_eq!(result.unwrap()["text"], good);
    assert!(request["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("13"));
    for wrong in [
        "按钮宽16px",
        "按钮宽16，颜色不变",
        "请把按钮宽度设为16px，颜色不变",
    ] {
        assert_eq!(
            invoke(job("fit", input.clone()), json!({"text":wrong})).0,
            Err("unchanged")
        );
    }
}

#[test]
fn fit_preserves_the_object_of_postfix_negation() {
    let input = job(
        "fit",
        json!({
            "text":"第二个按钮的圆角调成16px，背景颜色不要改",
            "maxChars":18, "preserve":["16px"]
        }),
    );
    let good = "第二个按钮圆角16px，背景颜色不变";
    assert_eq!(
        invoke(input.clone(), json!({"text":good})).0.unwrap()["text"],
        good
    );
    for wrong in [
        "第二个按钮圆角16px，颜色不变",
        "第二个按钮圆角16px，背景不改",
    ] {
        assert_eq!(
            invoke(input.clone(), json!({"text":wrong})).0,
            Err("unchanged")
        );
    }
}

#[test]
fn bidirectional_translation_preserves_values_and_can_expand() {
    let zh = "图标宽度为16px";
    for (lang, text) in [
        ("en", "The icon is 16px wide."),
        ("fr", "La largeur de l’icône est de 16px."),
        ("es", "El icono tiene 16px de ancho."),
        ("ko", "아이콘 너비는 16px입니다."),
        ("ja", "アイコンの幅は16pxです。"),
    ] {
        for (target, source, output) in [(lang, zh, text), ("zh", text, zh)] {
            let input = json!({"text":source,"language":target,"preserve":["16px"]});
            let (result, _) = invoke(job("translate", input), json!({"text":output}));
            assert_eq!(result.unwrap()["text"], output);
        }
    }
}

#[test]
fn all_text_tasks_reject_invented_numbers_lost_markers_and_thinking() {
    let note =
        "请把 VoXnip 按钮 btn_ok 的颜色设为 #AB4433，保留 {name} 和 C:\\ui\\file.rs，大小 16px。";
    let translated =
        "Set VoXnip button btn_ok to #AB4433, keep {name} and C:\\ui\\file.rs, size 16px.";
    let input = job("translate", json!({"text":note,"language":"en"}));
    assert_eq!(
        invoke(input.clone(), json!({"text":translated})).0.unwrap()["text"],
        translated
    );
    for value in [
        "VoXnip",
        "btn_ok",
        "#AB4433",
        "{name}",
        "C:\\ui\\file.rs",
        "16px",
    ] {
        let changed = translated.replace(value, "X");
        assert_eq!(
            invoke(input.clone(), json!({"text":changed})).0,
            Err("unchanged"),
            "{value}"
        );
    }
    for op in ["shorten", "correct", "fit", "translate"] {
        for text in ["小 14px", "<think>reasoning</think>", ""] {
            assert!(
                invoke(job(op, json!({"text":"稍微小一点"})), json!({"text":text}))
                    .0
                    .is_err()
            );
        }
    }
}

#[test]
fn draft_ids_and_values_stay_paired_in_order() {
    let a = json!({"id":"a1","text":"麻烦把图标左移16px"});
    let b = json!({"id":"a2","text":"标题改为18px，不改颜色"});
    let input = job("draft", json!({"items":[a,b]}));
    let clean = json!({"id":"a1","text":"图标左移16px"});
    let good = json!({"items":[clean,b]});
    let (result, request) = invoke(input.clone(), good.clone());
    assert_eq!(
        result,
        Ok(json!({"requestId":"private-session","target":"draft","items":good["items"]}))
    );
    assert_eq!(
        request["response_format"]["json_schema"]["schema"]["required"],
        json!(["items"])
    );
    for bad in [
        json!({"items":[clean]}),
        json!({"items":[clean,b,b]}),
        json!({"items":[clean,clean]}),
        json!({"items":[b,clean]}),
        json!({"items":[clean,{"id":"new","text":"note"}]}),
        json!({"items":[clean,{"id":"a2","text":"标题改为16px，不改颜色"}]}),
        json!({"items":[clean,{"id":"a2","text":"标题改为18px，改颜色"}]}),
        json!({"items":[["a1","图标左移16px"],b]}),
        json!({"items":[clean,b],"actions":[]}),
    ] {
        assert_eq!(invoke(input.clone(), bad).0, Err("failed"));
    }
}

#[test]
fn long_form_rephrases_only_after_retaining_all_measurements() {
    let source="第三季的考察于2021年开始，十三名成员参加了考察。队伍在原定的目的地扎营，在山里等待合适的天气。最后，所有成员都平安返回了家中。";
    let request = job("shorten", json!({"text":source,"longForm":true}));
    let revised = "第三季考察始于2021年，十三名队员在山中扎营等待天气好转，最终全员平安返家。";
    let (result, request_data) = invoke(request.clone(), json!({"text":revised}));
    assert_eq!(result.unwrap()["text"], revised);
    let model_input: Value =
        serde_json::from_str(request_data["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(model_input["text"], source);
    for changed in [
        revised.replace("十三名", "十二名"),
        revised.replace("2021", "2023"),
    ] {
        assert_eq!(
            invoke(request.clone(), json!({"text":changed})).0,
            Err("unchanged")
        );
    }
    assert_eq!(
        invoke(
            job("shorten", json!({"text":source})),
            json!({"text":revised})
        )
        .0,
        Err("unchanged")
    );
}

#[test]
fn translating_chinese_distinguishes_words_from_units_ordinals_and_dates() {
    for (source, translated) in [
        ("这个功能十分方便。", "This feature is very convenient."),
        ("二维码识别", "QR code recognition"),
        (
            "第二个按钮的圆角调成十六个像素，不要改背景。",
            "Set the second button radius to 16 pixels. Do not change the background.",
        ),
        (
            "第2个按钮左移16px。",
            "Move the second button 16px to the left.",
        ),
        ("申请日期：2026年12月 24日。", "Date: 2026-12-24."),
        ("明天上午九点开会。", "Meeting tomorrow at 9 a.m."),
        ("请选择三个文件。", "Please select three files."),
        (
            "VoXnip 0.1.1 支持 80% 缩放。",
            "VoXnip 0.1.1 supports 80% scaling.",
        ),
    ] {
        let (reply, _) = invoke(
            job("translate", json!({"text":source,"language":"en"})),
            json!({"text":translated}),
        );
        assert_eq!(reply.unwrap()["text"], translated);
    }
    for (source, changed) in [
        (
            "第二个按钮左移十六个像素",
            "Move the third button 16 pixels left.",
        ),
        (
            "第二个按钮左移十六个像素",
            "Move the second button 6 pixels left.",
        ),
        (
            "第二个按钮左移十六个像素",
            "Move the second button 16 points left.",
        ),
        ("明天上午九点开会。", "Meeting tomorrow at 9 p.m."),
        ("你好，世界！", "你好 ， 世界 ！"),
        ("VoXnip 0.1.1 的设置", "Settings for VoXnip 0.1.2"),
        ("VoXnip 0.1.1 的设置", "Settings for Voxnip 0.1.1"),
    ] {
        assert!(
            invoke(
                job("translate", json!({"text":source,"language":"en"})),
                json!({"text":changed})
            )
            .0
            .is_err(),
            "{source}"
        );
    }
}

#[test]
fn mixed_japanese_and_english_lines_keep_their_coordinates_and_existing_chinese() {
    let input = json!({"op":"translate","target":"selection","requestId":"t","input":{
        "text":"Save changes\n新しいファイルを作成する\n保留中文。\nClick to save 保存する\nCancel","language":"zh"
    }});
    let run = |japanese: &str| {
        execute(input.to_string().as_bytes(), "{}", &mut |_, req| {
            let data: Value =
                serde_json::from_str(req["messages"][1]["content"].as_str().unwrap()).unwrap();
            let text = match data["text"].as_str().unwrap() {
                "Save changes\nClick to save\nCancel" => "保存更改\n点击保存\n取消",
                "新しいファイルを作成する\n保存する" => japanese,
                other => panic!("Unexpected group: {other}"),
            };
            Ok(response(json!({"text":text})))
        })
    };
    assert_eq!(
        run("新建文件\n保存").unwrap()["text"],
        "保存更改\n新建文件\n保留中文。\n点击保存 保存\n取消"
    );
    assert!(run("新建文件").is_err());
    assert!(run("新建文件\n保存する").is_err());
}

#[test]
fn read_selection_returns_only_multilingual_original_text() {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let mut bytes = vec![];
    let encoder = png::Encoder::new(&mut bytes, 1, 1);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[123]).unwrap();
    writer.finish().unwrap();
    let mut input = json!({"op":"readSelection","target":"selection","requestId":"t","input":{
        "image":STANDARD.encode(bytes),"language":"auto"
    }});
    let text = "Save changes\nファイルを保存する\n保留中文。";
    let result = execute(input.to_string().as_bytes(), "{}", &mut |_, req| {
        assert!(req["messages"][1]["content"].is_array());
        Ok(response(json!({"text":text})))
    })
    .unwrap();
    assert_eq!(result["text"], text);
    input["input"]["image"] = json!("file:///not-permitted");
    assert_eq!(
        execute(input.to_string().as_bytes(), "{}", &mut |_, _| panic!(
            "unexpected model call"
        )),
        Err("invalid")
    );
}

#[test]
fn shorten_keeps_the_status_and_every_locked_restriction() {
    let description =
        "我觉得这里就是这个保存按钮现在有一点点太靠右边了，我想要把这个保存按钮往左边移动 8px";
    let suffix = "，其他地方保持不变，不要调整其他地方。";
    let input = job(
        "shorten",
        json!({"text":format!("{description}{suffix}"),"preserve":["8px","不要调整其他地方"]}),
    );
    let body = "这里保存按钮太靠右，往左移 8px";
    let (result, request) = invoke(input.clone(), json!({"text":body}));
    let sent: Value =
        serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(sent["text"], description);
    assert_eq!(result.unwrap()["text"], format!("我觉得{body}{suffix}"));
    for wrong in [
        "保存按钮左移8px", // lost the actual rightward displacement
        "这里保存按钮太靠右，往左移 8pt",
        "这里保存按钮太靠右，往左移 18px",
        "这里保存按钮太靠右，往右移 8px",
        "这里保存太靠右，往左移 8px",
        "这里保存按钮太靠右，往左移 8px，改图标",
    ] {
        assert_eq!(
            invoke(input.clone(), json!({"text":wrong})).0,
            Err("unchanged"),
            "{wrong}"
        );
    }
}

#[test]
fn repeated_terms_in_a_locked_suffix_stay_exact_and_only_one_model_call_is_made() {
    let input = job(
        "shorten",
        json!({
            "text":"麻烦把这个图标往下移动 12px，别动边框；品牌名 FooBar 不变。不要改变 #00AACC。",
            "terms":["图标","FooBar"],"preserve":["#00AACC","12px"]
        }),
    );
    let (result, request) = invoke(input, json!({"text":"图标下移12px。"}));
    let sent: Value =
        serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(sent["glossary"], json!(["图标"]));
    assert_eq!(sent["protected"], json!(["12px"]));
    assert_eq!(
        result.unwrap()["text"],
        "图标下移12px，别动边框；品牌名 FooBar 不变。不要改变 #00AACC。"
    );
    for note in [
        "请把「第一行，不要改」作为标题，不要动颜色。",
        "请调整标题，字号不要改。\n第二行也要保留。",
        "位置を調整，変更しない。",
    ] {
        let (_, request) = invoke(job("shorten", json!({"text":note})), json!({"text":note}));
        let data: Value =
            serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
        assert_eq!(data["text"], note);
    }
}

#[test]
fn fit_preserves_every_retained_object_and_rejects_an_impossible_budget() {
    let original = "请将页面右侧的蓝色按钮往左移动 16px，保留原来的文字和图标。";
    let input = |n| job("fit", json!({"text":original,"maxChars":n}));
    let full = "页面右侧蓝色按钮左移 16px，保留文字和图标。";
    let (result, request) = invoke(input(22), json!({"text":full}));
    assert_eq!(
        result.unwrap()["text"],
        "页面右侧蓝色按钮左移16px，保留文字和图标"
    );
    let data: Value =
        serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(data["required"], json!(["保留原来的文字和图标"]));
    assert_eq!(data["maxChars"], 22);
    let relative = "右侧蓝色按钮左移16px，保留文字和图标。";
    assert_eq!(
        invoke(input(22), json!({"text":relative})).0.unwrap()["text"],
        "页面右侧蓝色按钮左移16px，保留文字和图标"
    );
    let ambiguous = job(
        "fit",
        json!({"text":"请把页面右侧的按钮和对话框右侧的文字左移16px","maxChars":22}),
    );
    assert_eq!(
        invoke(ambiguous, json!({"text":"右侧按钮和右侧文字左移16px"})).0,
        Err("unchanged")
    );
    assert_eq!(
        invoke(input(28), json!({"text":full})).0.unwrap()["text"],
        full
    );
    assert_eq!(invoke(input(10), json!({"text":full})).0, Err("unchanged"));
    for bad in [
        "右侧蓝色按钮左移16px",
        "右侧蓝色按钮左移16px，保留文字",
        "右侧蓝色按钮左移16px，保留图标",
        "右侧蓝按钮左移16px，保留文字和图标",
        "右侧红色按钮左移16px，保留文字和图标",
        "右侧蓝色左移16px，保留文字和图标",
        "右侧蓝色按钮左移16，保留文字和图标",
        "右侧蓝色按钮右移16px，保留文字和图标",
    ] {
        assert_eq!(
            invoke(input(28), json!({"text":bad})).0,
            Err("unchanged"),
            "{bad}"
        );
    }
}

#[test]
fn compact_does_not_misapply_fit_or_shortening_to_correction_or_long_notes() {
    let original = "请把右边的按扭向下移动 16px，背景颜色不要改。";
    let fixed = "请把右边的按钮向下移动 16px，背景颜色不要改。";
    let input = job(
        "correct",
        json!({"text":original,"terms":["按钮"],"preserve":["16px"]}),
    );
    let (corrected, request) = invoke(input, json!({"text":fixed}));
    assert_eq!(corrected.unwrap()["text"], fixed);
    let data: Value =
        serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(data["text"], original);

    let long = "图标的位置离上边缘太近，想让它往下移动 16px。请始终保留文字和颜色，不要删除按钮。";
    let input = job("shorten", json!({"text":long,"longForm":true}));
    let (_, request) = invoke(input, json!({"text":long}));
    let data: Value =
        serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(data["text"], long);
    assert!(data["anchors"].is_array());
}

#[test]
fn chinese_pixel_spelling_remains_compatible_with_host_digit_checks() {
    let source = "麻烦把标题往下移动六个像素，再把图标右移 12px，别动背景。";
    let input = job("shorten", json!({"text":source}));
    let good = "标题下移6px，再把图标右移12px";
    assert_eq!(
        invoke(input.clone(), json!({"text":good})).0.unwrap()["text"],
        "标题下移六个像素，再把图标右移12px，别动背景。"
    );
    for changed in [
        "标题下移7px，再把图标右移12px",
        "标题下移6pt，再把图标右移12px",
        "标题下移12px，再把图标右移6px",
    ] {
        assert_eq!(
            invoke(input.clone(), json!({"text":changed})).0,
            Err("unchanged")
        );
    }
}

#[test]
fn fitting_an_attribute_must_retain_the_named_owner_even_without_an_explicit_term() {
    let original = "请把菜单栏的背景颜色改成 #102030，保留原有的文字和图标。";
    let input = job(
        "fit",
        json!({"text":original,"maxChars":26,"preserve":["#102030"]}),
    );
    let full = "菜单栏背景颜色改成#102030，保留文字和图标";
    let (out, request) = invoke(input.clone(), json!({"text":full}));
    assert_eq!(out.unwrap()["text"], full);
    let data: Value =
        serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(data["targets"], json!(["菜单栏"]));
    for bad in [
        "背景#102030，保留文字和图标。",
        "菜单背景颜色#102030，保留文字和图标。",
        "菜单栏背景颜色#102030，保留图标。",
        "菜单栏背景颜色#102031，保留文字和图标。",
    ] {
        assert_eq!(
            invoke(input.clone(), json!({"text":bad})).0,
            Err("unchanged")
        );
    }
}

#[test]
fn prose_keeps_the_named_ordinal_and_does_not_turn_a_near_miss_into_a_fact() {
    let original="第三次考察的开始时间是在2021年的冬天，十二名考察队员来到山里。连日的自然降雨几乎淹没了整条山路。大家最后都平安返回营地。";
    let input = job("shorten", json!({"text":original,"longForm":true}));
    let full = "第三次考察始于2021年冬，十二名队员进山。雨水几乎淹没山路，最后全员平安返回营地。";
    let (result, request) = invoke(input.clone(), json!({"text":full}));
    assert_eq!(result.unwrap()["text"], full);
    let data: Value =
        serde_json::from_str(request["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(data["topic"], "第三次考察");
    for bad in [
        full.replace("第三次考察", "第三次登山"),
        full.replace("第三次", ""),
        full.replace("十二名", "十三名"),
        full.replace("几乎", ""),
    ] {
        assert_eq!(
            invoke(input.clone(), json!({"text":bad})).0,
            Err("unchanged")
        );
    }
}

#[test]
fn personal_terms_keep_their_multiplicity_even_when_the_speaker_repeats_a_noun() {
    let original = "我觉得这个图标太靠右了，请把图标往左边移动 8px，背景不要改。";
    let input = job("shorten", json!({"text":original,"terms":["图标"]}));
    let once = "图标太靠右，左移8px";
    assert_eq!(
        invoke(input.clone(), json!({"text":once})).0,
        Err("unchanged")
    );
    let twice = "图标太靠右，图标左移8px";
    assert_eq!(
        invoke(input, json!({"text":twice})).0.unwrap()["text"],
        "我觉得图标太靠右，图标左移8px，背景不要改。"
    );
}

#[test]
fn dropping_a_condition_or_a_degree_of_uncertainty_is_not_a_shortening() {
    for (original, changed) in [
        (
            "如果文字溢出，请把按钮往下移动 12px",
            "文字溢出，按钮下移12px",
        ),
        (
            "提示可能遮挡标题，麻烦把它往左移动 4px",
            "提示遮挡标题，往左移4px",
        ),
        ("只有报错时才需要显示图标", "报错时显示图标"),
    ] {
        for op in ["shorten", "fit"] {
            let input = job(op, json!({"text":original}));
            assert_eq!(invoke(input, json!({"text":changed})).0, Err("unchanged"));
        }
    }
}
