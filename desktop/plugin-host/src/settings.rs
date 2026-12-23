use super::{package::names, Result};
use serde::{de, Deserialize, Deserializer, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

type Label = BTreeMap<String, String>;
pub type Values = BTreeMap<String, Value>;

// serde's derived structs also accept positional arrays. The package format
// only permits named JSON objects, including each individual choice.
fn objects<'de, D, T>(d: D) -> std::result::Result<Vec<T>, D::Error>
where
    D: Deserializer<'de>,
    T: Deserialize<'de>,
{
    #[derive(Deserialize)]
    #[serde(bound(deserialize = "T: Deserialize<'de>"))]
    struct Item<T>(#[serde(deserialize_with = "object")] T);
    fn object<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
        d: D,
    ) -> std::result::Result<T, D::Error> {
        struct Map<T>(std::marker::PhantomData<T>);
        impl<'de, T: Deserialize<'de>> de::Visitor<'de> for Map<T> {
            type Value = T;
            fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
                f.write_str("a JSON object")
            }
            fn visit_map<A: de::MapAccess<'de>>(self, m: A) -> std::result::Result<T, A::Error> {
                T::deserialize(de::value::MapAccessDeserializer::new(m))
            }
        }
        d.deserialize_map(Map(std::marker::PhantomData))
    }
    Ok(Vec::<Item<T>>::deserialize(d)?
        .into_iter()
        .map(|i| i.0)
        .collect())
}

pub fn schema<'de, D: Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<Vec<Setting>>, D::Error> {
    objects(d).map(Some)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    pub value: String,
    #[serde(deserialize_with = "names")]
    pub label: Label,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase", deny_unknown_fields)]
pub enum Setting {
    Choice {
        key: String,
        #[serde(deserialize_with = "names")]
        label: Label,
        default: String,
        #[serde(deserialize_with = "objects")]
        options: Vec<Choice>,
    },
    Toggle {
        key: String,
        #[serde(deserialize_with = "names")]
        label: Label,
        default: bool,
    },
}

fn token(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

fn localized(label: &Label) -> bool {
    label.contains_key("zh")
        && label.contains_key("en")
        && label
            .keys()
            .all(|k| matches!(k.as_str(), "zh" | "en" | "fr" | "ja" | "es" | "ko"))
}

impl Setting {
    fn key(&self) -> &str {
        match self {
            Self::Choice { key, .. } | Self::Toggle { key, .. } => key,
        }
    }

    fn accepts(&self, value: &Value) -> bool {
        match self {
            Self::Choice { options, .. } => {
                options.iter().any(|o| value.as_str() == Some(&o.value))
            }
            Self::Toggle { .. } => value.is_boolean(),
        }
    }
}

pub fn defaults(schema: &[Setting]) -> Result<Values> {
    if schema.len() > 16 {
        return Err("invalid".into());
    }
    let mut result = Values::new();
    for item in schema {
        let (label, default) = match item {
            Setting::Choice {
                label,
                default,
                options,
                ..
            } => {
                let mut seen = BTreeSet::new();
                if !(2..=32).contains(&options.len())
                    || !options
                        .iter()
                        .all(|o| token(&o.value) && localized(&o.label) && seen.insert(&o.value))
                    || !seen.contains(default)
                {
                    return Err("invalid".into());
                }
                (label, Value::String(default.clone()))
            }
            Setting::Toggle { label, default, .. } => (label, Value::Bool(*default)),
        };
        if !token(item.key())
            || !localized(label)
            || result.insert(item.key().to_owned(), default).is_some()
        {
            return Err("invalid".into());
        }
    }
    Ok(result)
}

pub fn compatible(schema: &[Setting], values: &Values) -> Values {
    schema
        .iter()
        .filter_map(|item| {
            let v = values.get(item.key())?;
            item.accepts(v).then(|| (item.key().to_owned(), v.clone()))
        })
        .collect()
}

pub fn validate(schema: &[Setting], values: &Values) -> Result<()> {
    if values.len() > schema.len() || compatible(schema, values).len() != values.len() {
        return Err("invalid".into());
    }
    Ok(())
}
