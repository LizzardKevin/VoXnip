//! Persisted preferences for the capture surface. Defaults are also consumed
//! by the settings checks so the two sides use the same list of tools.
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Copy, Debug, Eq, PartialEq, Ord, PartialOrd, Deserialize, Serialize, Hash)]
#[serde(rename_all = "camelCase")]
pub enum ToolId {
    Move,
    Rect,
    Ellipse,
    Arrow,
    Pen,
    High,
    Text,
    Count,
    Blur,
    Erase,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Variant {
    #[default]
    Plain,
    Text,
    Voice,
    Polyline,
}

impl ToolId {
    pub fn variants(self) -> &'static [Variant] {
        use Variant::*;
        match self {
            Self::Arrow => &[Plain, Polyline],
            Self::Pen | Self::Count => &[Plain, Text, Voice],
            _ => &[],
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, deny_unknown_fields)]
pub struct ToolVariants {
    pen: Variant,
    count: Variant,
    arrow: Variant,
}

impl ToolVariants {
    pub fn entries(self) -> [(ToolId, Variant); 3] {
        [
            (ToolId::Pen, self.pen),
            (ToolId::Count, self.count),
            (ToolId::Arrow, self.arrow),
        ]
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Snap {
    Off,
    Window,
    Controls,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum RecordMode {
    #[default]
    Toggle,
    Hold,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Handwriting {
    Off,
    #[default]
    Prompt,
    Auto,
}

#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ToolChoice {
    pub tool: ToolId,
    #[serde(default)]
    pub variant: Option<Variant>,
}

impl ToolChoice {
    fn valid(self) -> bool {
        self.variant
            .is_none_or(|v| self.tool.variants().contains(&v))
    }
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase", deny_unknown_fields)]
pub enum RingSlot {
    Tool { choice: ToolChoice },
    Swatch { index: usize },
    Color { color: String },
    Picker,
    Palette,
    Empty,
}

impl RingSlot {
    pub fn color(&self, palette: &[u32; 6]) -> Option<u32> {
        match self {
            Self::Color { color } => color_code(color),
            Self::Swatch { index } => palette.get(*index).copied(),
            _ => None,
        }
    }
}

fn default_ring() -> [RingSlot; 8] {
    #[derive(Deserialize)]
    struct Defaults {
        ring: [RingSlot; 8],
    }
    serde_json::from_str::<Defaults>(include_str!("../../../editor.json"))
        .unwrap()
        .ring
}

fn enabled() -> bool {
    true
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum History {
    Off,
    #[default]
    Final,
    Editable,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Editor {
    #[serde(default)]
    pub voice: crate::voice::Preferences,
    #[serde(default)]
    pub record_mode: RecordMode,
    #[serde(default)]
    pub tour_done: bool,
    #[serde(default = "enabled")]
    pub hints: bool,
    #[serde(default = "enabled", alias = "codexText")]
    pub agent_text: bool,
    #[serde(default = "enabled")]
    pub agent_replay: bool,
    #[serde(default)]
    pub include_audio: bool,
    pub snap: Snap,
    #[serde(default)]
    pub auto_snap: bool,
    #[serde(default)]
    pub project_terms: Vec<String>,
    #[serde(default)]
    pub start_tool: Option<ToolChoice>,
    #[serde(default = "default_ring")]
    pub ring: [RingSlot; 8],
    pub magnifier: bool,
    pub coordinate: bool,
    pub order: [ToolId; 10],
    pub invisible: Vec<ToolId>,
    #[serde(default)]
    pub tool_variants: ToolVariants,
    pub toolkeys: BTreeMap<ToolId, char>,
    pub pens: [Option<String>; 6],
    pub ink: usize,
    #[serde(default = "enabled")]
    pub cycle_note_colors: bool,
    pub thick: i32,
    pub smooth: String,
    #[serde(default)]
    pub handwriting: Handwriting,
    pub arrow: String,
    pub round: bool,
    pub dash: bool,
    pub fill: bool,
    pub opacity: u8,
    pub mask: String,
    pub mask_size: i32,
    pub face: String,
    pub font: i32,
    pub bold: bool,
    pub stroke: bool,
    pub background: bool,
    pub letters: bool,
    pub tips: bool,
    pub motion: bool,
    pub pin_top: bool,
    pub pin_zoom: bool,
    pub pin_close: bool,
    pub pin_alpha: u8,
    pub folder: String,
    #[serde(default)]
    pub history: History,
    pub auto_save: bool,
    pub auto_paste: bool,
}

impl Default for Editor {
    fn default() -> Self {
        serde_json::from_str(include_str!("../../../editor.json"))
            .expect("编辑器的默认值必须与设置字段一致")
    }
}

fn color_code(s: &str) -> Option<u32> {
    let raw = s.strip_prefix('#')?;
    if raw.len() != 6 || !raw.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(raw, 16).ok()
}

impl Editor {
    pub fn palette(&self, accent: u32) -> [u32; 6] {
        self.pens
            .each_ref()
            .map(|s| s.as_deref().and_then(color_code).unwrap_or(accent))
    }

    pub fn validate(&self) -> Result<(), String> {
        if self.start_tool.is_some_and(|c| !c.valid())
            || self.ring.iter().any(|s| match s {
                RingSlot::Tool { choice } => !choice.valid(),
                RingSlot::Swatch { index } => *index >= 6,
                RingSlot::Color { color } => color_code(color).is_none(),
                _ => false,
            })
        {
            return Err("请检查首选工具和中键轮盘配置。".into());
        }
        let project = crate::voice::Preferences {
            dictionary: self.project_terms.clone(),
            ..Default::default()
        };
        if !self.voice.validate() || !project.validate() {
            return Err("请检查麦克风、语音语言和词典格式。".into());
        }
        let mut keys = Vec::new();
        for (i, tool) in self.order.iter().enumerate() {
            if self.order[..i].contains(tool) {
                return Err("工具顺序中有重复项。".into());
            }
            let key = self.toolkeys.get(tool).ok_or("工具按键缺失。")?;
            if !key.is_ascii_uppercase() || keys.contains(key) {
                return Err("每个工具请使用不同的英文字母。".into());
            }
            keys.push(*key);
        }
        if self.order.iter().all(|tool| self.invisible.contains(tool)) {
            return Err("请至少保留一个标注工具。".into());
        }
        for (tool, variant) in self.tool_variants.entries() {
            if !tool.variants().contains(&variant) {
                return Err("请为工具选择有效的默认子工具。".into());
            }
        }
        for (i, value) in self.pens.iter().enumerate() {
            if value.as_deref().and_then(color_code).is_none() && !(i == 0 && value.is_none()) {
                return Err("请使用有效的标注颜色。".into());
            }
        }
        if self.ink >= self.pens.len()
            || !(1..=16).contains(&self.thick)
            || !(10..=100).contains(&self.opacity)
            || !(30..=100).contains(&self.pin_alpha)
            || !(6..=48).contains(&self.mask_size)
            || !(12..=96).contains(&self.font)
            || self.face.trim().is_empty()
            || self.face.chars().any(char::is_control)
            || self.face.encode_utf16().count() > 31
            || !matches!(self.smooth.as_str(), "off" | "light" | "strong")
            || !matches!(self.arrow.as_str(), "solid" | "double" | "open" | "dash")
            || !matches!(self.mask.as_str(), "pixel" | "blur" | "cover")
        {
            return Err("标注样式或贴图设置不正确。".into());
        }
        if !self.folder.is_empty()
            && (!Path::new(&self.folder).is_absolute()
                || self.folder.chars().any(char::is_control)
                || self.folder.contains(['<', '>', '"', '|', '*', '?']))
        {
            return Err("请填写完整的文件夹路径。".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn tool_variants_default_to_plain_without_changing_old_bindings_or_arrow_style() {
        let mut old = serde_json::to_value(Editor::default()).unwrap();
        old.as_object_mut().unwrap().remove("toolVariants");
        old["toolkeys"]["pen"] = json!("K");
        old["arrow"] = json!("double");
        let migrated: Editor = serde_json::from_value(old.clone()).unwrap();
        migrated.validate().unwrap();
        let plain = json!({"pen": "plain", "count": "plain", "arrow": "plain"});
        old["toolVariants"] = plain.clone();
        assert_eq!(serde_json::to_value(migrated).unwrap(), old);
        assert_eq!(
            serde_json::to_value(Editor::default()).unwrap()["toolVariants"],
            plain
        );
    }

    #[test]
    fn tool_variants_accept_only_the_choices_of_each_sortable_group() {
        let mut data = serde_json::to_value(Editor::default()).unwrap();
        for pen in ["plain", "text", "voice"] {
            for count in ["plain", "text", "voice"] {
                for arrow in ["plain", "polyline"] {
                    data["toolVariants"] = json!({"pen": pen, "count": count, "arrow": arrow});
                    let editor: Editor = serde_json::from_value(data.clone()).unwrap();
                    editor.validate().unwrap();
                    assert_eq!(serde_json::to_value(editor).unwrap(), data);
                }
            }
        }
        for (key, value) in [
            ("pen", "polyline"),
            ("count", "polyline"),
            ("arrow", "voice"),
            ("arrow", "text"),
            ("pen", "unknown"),
            ("rect", "plain"),
            ("speak", "voice"),
        ] {
            let mut bad = data.clone();
            bad["toolVariants"][key] = json!(value);
            assert!(!serde_json::from_value::<Editor>(bad).is_ok_and(|e| e.validate().is_ok()));
        }
    }

    #[test]
    fn validation_rejects_duplicate_tools_keys_and_invalid_colors() {
        let mut p = Editor::default();
        p.validate().unwrap();
        p.order.swap(1, 2);
        p.validate().unwrap();
        p.order[1] = p.order[0];
        assert!(p.validate().is_err());
        p = Editor::default();
        p.toolkeys.insert(ToolId::Pen, 'R');
        assert!(p.validate().is_err());
        p = Editor::default();
        p.pens[5] = Some("#gggggg".into());
        assert!(p.validate().is_err());
        p.pens[5] = None;
        assert!(p.validate().is_err());
    }
    #[test]
    fn custom_colors_do_not_change_with_brand() {
        let mut prefs = Editor::default();
        assert_eq!(
            prefs.palette(0xc4f678),
            [0xc4f678, 0xf86c6c, 0x71a6f9, 0xf8d45f, 0x55c99f, 0xf7a257]
        );
        prefs.pens[0] = Some("#0F1F2F".into());
        assert_eq!(prefs.palette(0x731802)[0], 0x0f1f2f);
        prefs.folder = r"E:\我的截图".into();
        prefs.validate().unwrap();
        prefs.folder = "relative".into();
        assert!(prefs.validate().is_err());
    }
}
