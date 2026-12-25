use crate::Settings;
use serde_json::{json, Value};

mod dictation;
pub(crate) mod harness;
mod quantities;

#[cfg(test)]
mod tests;

type Infer<'a> = dyn FnMut(usize, &Value) -> Result<Value, &'static str> + 'a;
pub(crate) const MODEL: &str = "qwen3.5-4b";

fn chat(
    infer: &mut Infer<'_>,
    prompt: &str,
    input: &str,
    format: Value,
) -> Result<String, &'static str> {
    // Reserve output space even with byte tokenization. Never trim the input.
    let output = (input.len() * 2 + 128).clamp(512, 2048);
    let context = (input.len() + prompt.len() + 512 + output)
        .next_power_of_two()
        .max(4096);
    if context > 32768 {
        return Err("invalid");
    }
    complete(infer, prompt, json!(input), format, context, output)
}

fn complete(
    infer: &mut Infer<'_>,
    prompt: &str,
    input: Value,
    format: Value,
    context: usize,
    output: usize,
) -> Result<String, &'static str> {
    let answer = infer(
        context,
        &json!({
            "model":MODEL,
            "messages":[{"role":"system","content":prompt},{"role":"user","content":input}],
            "stream":false, "cache_prompt":false, "temperature":0, "max_tokens":output,
            "chat_template_kwargs":{"enable_thinking":false},
            "response_format":{"type":"json_schema","json_schema":{"name":"answer","strict":true,"schema":format}}
        }),
    )?;
    let choice = &answer["choices"][0];
    let message = &choice["message"];
    if answer["model"] != MODEL
        || answer["timings"]["cache_n"] != 0
        || answer["choices"].as_array().is_none_or(|a| a.len() != 1)
        || choice["finish_reason"] != "stop"
        || message["role"] != "assistant"
        || ["reasoning", "reasoning_content"]
            .iter()
            .any(|key| !message[key].is_null() && message[key] != "")
        || message
            .get("tool_calls")
            .is_some_and(|v| !v.is_null() && !v.as_array().is_some_and(Vec::is_empty))
    {
        return Err("failed");
    }
    let content = message["content"].as_str().ok_or("failed")?;
    if !content.trim_start().starts_with('{') || content.len() > 48 * 1024 {
        return Err("failed");
    }
    Ok(content.to_owned())
}

fn validate(original: &str, content: &str) -> Result<String, &'static str> {
    let note = harness::parse_note(content)?;
    validate_edit(original, note.trim())
}

fn validate_edit(original: &str, result: &str) -> Result<String, &'static str> {
    if result.is_empty()
        || result.chars().count() >= original.chars().count()
        || result.encode_utf16().count() >= original.encode_utf16().count()
    {
        return Err("unchanged");
    }
    // An edit can remove words and change punctuation, not invent a translation
    // or append an explanation. Never interpret model output as markup.
    let input = dictation::key(original);
    let output = dictation::key(result);
    let mut source = letters(&input);
    let mut edit = letters(&output).peekable();
    if edit.peek().is_none()
        || result
            .chars()
            .any(|c| c.is_control() && !matches!(c, '\n' | '\t' | '\r'))
        || result.to_ascii_lowercase().contains("think>")
        || result.contains("```")
        || !edit.all(|c| source.any(|s| s == c))
        || !identifiers(&input).eq(identifiers(&output))
        || !dictation::literal_counts(&input).eq(dictation::literal_counts(&output))
        || !preserves_constraints(&input, &output)
    {
        return Err("unchanged");
    }
    Ok(result.to_owned())
}

fn letters(s: &str) -> impl Iterator<Item = char> + '_ {
    s.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
}

fn identifiers(s: &str) -> impl Iterator<Item = &str> {
    s.split(|c: char| !c.is_ascii_alphabetic() && !c.is_numeric() && !"_-.:@/%+".contains(c))
        .map(|word| word.trim_end_matches(['.', ':']))
        .filter(move |word| {
            word.contains(['_', '@', '/'])
                || word.chars().any(char::is_numeric)
                || word.bytes().skip(1).any(|b| b.is_ascii_uppercase())
                || (word.len() > 1
                    && word.starts_with(|c: char| c.is_ascii_uppercase())
                    && !s.starts_with(*word))
        })
}

// Deleting even one word can reverse an instruction. Check common negations
// and directions in addition to the prompt; ambiguous edits keep the original.
fn preserves_constraints(source: &str, edit: &str) -> bool {
    const MARKERS: &str = "不 没 无 未 勿 别 禁 仅 非 必须 只能 除非 至少 至多 最多 最少 大于 小于
        左 右 往上 往下 上方 下方 上移 下移 前移 后移 增 减 降 升 移除 删除 保留 负
        ない ません 안 않 말고 왼 오른 n't < > = ≥ ≤ ％";
    const WORDS: &str = "no not never without only must unless except left right up down
        before after increase decrease remove keep delete move pas sans jamais gauche droite
        nunca sin izquierda derecha";
    fn words(s: &str) -> impl Iterator<Item = &str> {
        s.split(|c: char| !c.is_alphabetic())
            .filter(|word| WORDS.split_whitespace().any(|w| w == *word))
    }
    let source = source.to_lowercase().replace('’', "'");
    let edit = edit.to_lowercase().replace('’', "'");
    words(&source).eq(words(&edit))
        && dictation::negative_clauses(&source).eq(dictation::negative_clauses(&edit))
        && MARKERS
            .split_whitespace()
            .all(|m| source.matches(m).count() == edit.matches(m).count())
}
