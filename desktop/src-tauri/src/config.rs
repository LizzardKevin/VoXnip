use crate::{overlay, shortcuts, system};
use serde::{Deserialize, Serialize};
use std::{fs, path::Path};

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Config {
    pub language: String,
    pub brand: String,
    pub theme: String,
    pub material: String,
    pub size: String,
    pub print: bool,
    pub win_s: bool,
    pub shortcut: String,
    pub additional: Vec<String>,
    pub mouse: [bool; 3],
    pub full_double: bool,
    pub dbl: bool,
    pub show_measure: bool,
    pub shade: u8,
    pub edge: i32,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            language: "auto".into(),
            brand: "WeChat".into(),
            theme: "dark".into(),
            material: "auto".into(),
            size: "compact".into(),
            print: true,
            win_s: true,
            shortcut: "Alt + A".into(),
            additional: vec![],
            mouse: [false; 3],
            full_double: true,
            dbl: true,
            show_measure: true,
            shade: 56,
            edge: 2,
        }
    }
}

impl Config {
    pub fn bindings(&self) -> shortcuts::Bindings {
        shortcuts::Bindings {
            print: self.print,
            win_s: self.win_s,
            keys: std::iter::once(self.shortcut.clone())
                .chain(self.additional.clone())
                .collect(),
            mouse: self.mouse,
        }
    }
    pub fn lang(&self) -> &str {
        if self.language == "auto" {
            system::system_language()
        } else {
            &self.language
        }
    }
    fn color(&self) -> Option<u32> {
        let map: serde_json::Value =
            serde_json::from_str(include_str!("../../../prototype/themes.json")).unwrap();
        u32::from_str_radix(map.get(&self.brand)?.as_str()?.strip_prefix('#')?, 16).ok()
    }
    pub fn validate(&self) -> Result<(), String> {
        if !matches!(
            self.language.as_str(),
            "auto" | "zh" | "en" | "fr" | "ja" | "es" | "ko"
        ) || !matches!(self.theme.as_str(), "light" | "dark" | "auto")
            || self.color().is_none()
            || !matches!(self.material.as_str(), "glass" | "solid" | "auto")
            || !matches!(self.size.as_str(), "compact" | "roomy")
            || !(15..=85).contains(&self.shade)
            || !(1..=5).contains(&self.edge)
        {
            return Err("请检查外观和截图设置。".into());
        }
        shortcuts::validate(&self.bindings())
    }
    pub fn options(&self) -> overlay::Options {
        overlay::Options {
            full_double: self.full_double,
            double_copy: self.dbl,
            accent: self.color().unwrap(),
            shade: self.shade,
            edge: self.edge,
            measure: self.show_measure,
            roomy: self.size == "roomy",
            lang: self.lang().into(),
            dark: self.theme == "dark" || (self.theme == "auto" && system::dark()),
        }
    }
    pub fn load(file: &Path) -> Result<Self, String> {
        let bytes = match fs::read(file) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.to_string()),
        };
        let c: Self =
            serde_json::from_slice(&bytes).map_err(|e| format!("{}: {e}", file.display()))?;
        c.validate()?;
        Ok(c)
    }
    pub fn write(&self, file: &Path) -> Result<(), String> {
        let data = serde_json::to_vec_pretty(self).map_err(|e| e.to_string())?;
        let temp = file.with_extension("tmp");
        fs::create_dir_all(file.parent().unwrap())
            .and_then(|_| fs::write(&temp, data))
            .and_then(|_| fs::rename(&temp, file))
            .map_err(|e| e.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn first_use() {
        let c = Config::default();
        c.validate().unwrap();
        assert_eq!(c.bindings().keys, vec!["Alt + A"]);
        assert!(c.mouse.iter().all(|b| !*b));
        assert!(c.dbl && c.full_double && c.print && c.win_s);
        assert_eq!(c.options().accent, 0xc4f678);
    }
    #[test]
    fn invalid_settings_never_applied() {
        let mut c = Config {
            additional: vec!["Alt + A".into()],
            ..Config::default()
        };
        assert!(c.validate().is_err());
        c.additional.clear();
        c.edge = 6;
        assert!(c.validate().is_err());
        c.edge = 1;
        c.brand = "missing".into();
        assert!(c.validate().is_err());
    }
    #[test]
    fn save_reload() {
        let path = std::env::temp_dir()
            .join(format!("voxnip-test-{}", std::process::id()))
            .join("settings.json");
        let mut c = Config::load(&path).unwrap();
        c.write(&path).unwrap();
        c.additional.push("Shift + Ctrl + K".into());
        c.language = "ja".into();
        c.mouse[2] = true;
        c.full_double = false;
        c.write(&path).unwrap();
        assert_eq!(Config::load(&path).unwrap(), c);
        fs::remove_file(&path).unwrap();
        fs::remove_dir(path.parent().unwrap()).unwrap();
    }
}
