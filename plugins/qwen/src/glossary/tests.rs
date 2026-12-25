use super::*;
use std::collections::HashSet;

#[test]
fn six_languages_per_concept_and_no_empty_forms() {
    let mut seen = HashSet::new();
    for table in TABLES {
        let mut lines = table.lines();
        assert_eq!(lines.next().unwrap(), LANGS.join("\t"));
        for row in lines {
            let cells: Vec<_> = row.split('\t').collect();
            assert_eq!(cells.len(), LANGS.len(), "{row}");
            assert!(seen.insert(cells[0]), "重复概念 {row}");
            for cell in cells {
                assert!(
                    cell.split('|')
                        .all(|s| !s.is_empty() && s.trim() == s && s.len() <= 128),
                    "{cell}"
                );
            }
        }
    }
}

#[test]
fn one_term_per_language_translates_and_each_group_can_be_disabled() {
    let data = include_str!("../../plugin.json");
    let manifest: serde_json::Value = serde_json::from_str(data).unwrap();
    let fields = manifest["settings"].as_array().unwrap();
    for (key, source, target, expected) in [
        ("termsCode", "断点", "ko", "중단점"),
        ("termsFrontend", "padding", "fr", "marge intérieure"),
        (
            "termsComposition",
            "被写界深度",
            "es",
            "profundidad de campo",
        ),
        ("termsDiagram", "nœud parent", "en", "parent node"),
        ("termsCode", "pila de llamadas", "ja", "呼び出し履歴"),
        ("termsFrontend", "도구 모음", "zh", "工具栏"),
    ] {
        let group = fields.iter().find(|f| f["key"] == key).unwrap();
        assert_eq!(group["default"], true);
        for lang in LANGS {
            assert!(group["label"][lang].as_str().is_some_and(|s| !s.is_empty()));
        }
        let hints = Presets::default().hints(source, Some(target), &[]);
        assert!(hints.contains(expected), "{hints}");
        let settings: crate::Settings =
            serde_json::from_value(serde_json::json!({(key):false})).unwrap();
        assert!(
            settings.terms.hints(source, Some(target), &[]).is_empty(),
            "{key}"
        );
    }
}

#[test]
fn literal_boundaries_personal_overrides_and_hints_are_local_to_one_request() {
    let p = Presets::default();
    assert!(p
        .hints("tabIndex margin_top table myPadding", Some("zh"), &[])
        .is_empty());
    assert!(p
        .hints("调整padding", None, &["内衬=padding".into()])
        .is_empty());
    // A personal canonical spelling also takes precedence over a preset
    // giving a second instruction about the same word via a typo alias.
    assert!(p.hints("按钮和按扭", None, &["按钮".into()]).is_empty());
    assert!(p.hints("按扭", None, &[]).contains("按扭 → 按钮"));
    let advice = p.hints("主按钮左对齐，外边距 8px。", Some("en"), &[]);
    assert!(advice.contains("primary button") && advice.contains("margin"));
    assert!(!advice.contains("; 按钮") && !advice.contains("padding"));
    assert!(p.hints("xyz123", None, &[]).is_empty());
    let all = p.hints(TABLES[0], Some("en"), &[]);
    assert!(all.matches(" → ").count() <= 12);
}

#[test]
fn actual_model_request_is_narrow_and_carries_only_relevant_hints() {
    let input = serde_json::json!({"op":"translate","requestId":"r1","target":"a1",
        "input":{"text":"减小内边距","language":"en"}});
    let result =
        crate::compact::harness::execute(input.to_string().as_bytes(), "{}", &mut |_, request| {
            let prompt = request["messages"][0]["content"].as_str().unwrap();
            assert!(prompt.contains("screenshot tool") && prompt.contains("frontend debugging"));
            assert!(prompt.contains("内边距 → padding"));
            assert!(!prompt.contains("Gantt chart"));
            Err("offline")
        });
    assert_eq!(result.unwrap_err(), "offline");
}

#[test]
fn enabled_dictionary_requires_the_named_object_but_allows_repetition_to_be_cut() {
    let words = Presets::default();
    assert!(words.retains_chinese_terms("看到输入框了，把输入框向右移。", "输入框右移。"));
    assert!(!words.retains_chinese_terms("看到输入框了，把输入框向右移。", "右移。"));
    let disabled: Presets =
        serde_json::from_value(serde_json::json!({"termsFrontend":false})).unwrap();
    assert!(disabled.retains_chinese_terms("输入框右移。", "右移。"));
}
