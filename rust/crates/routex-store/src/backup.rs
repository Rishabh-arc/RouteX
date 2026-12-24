use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde::de::{self, MapAccess, Visitor};
use serde_json::value::RawValue;

use crate::atomic::{now_ms_or_default, write_private_file};
use crate::{Options, StoreError};

const NOT_PLAIN_OBJECT: &str = "The JSON value is not a plain object.";

struct RawTop(Vec<(String, String)>);

impl<'de> Deserialize<'de> for RawTop {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        struct RawTopVisitor;

        impl<'de> Visitor<'de> for RawTopVisitor {
            type Value = RawTop;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("a plain JSON object")
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut entries = Vec::new();
                while let Some(key) = map.next_key::<String>()? {
                    let raw = map.next_value::<Box<RawValue>>()?;
                    entries.push((key, raw.get().to_string()));
                }
                Ok(RawTop(entries))
            }

            fn visit_bool<E: de::Error>(self, _: bool) -> Result<Self::Value, E> {
                Err(E::custom(NOT_PLAIN_OBJECT))
            }
            fn visit_i64<E: de::Error>(self, _: i64) -> Result<Self::Value, E> {
                Err(E::custom(NOT_PLAIN_OBJECT))
            }
            fn visit_u64<E: de::Error>(self, _: u64) -> Result<Self::Value, E> {
                Err(E::custom(NOT_PLAIN_OBJECT))
            }
            fn visit_f64<E: de::Error>(self, _: f64) -> Result<Self::Value, E> {
                Err(E::custom(NOT_PLAIN_OBJECT))
            }
            fn visit_str<E: de::Error>(self, _: &str) -> Result<Self::Value, E> {
                Err(E::custom(NOT_PLAIN_OBJECT))
            }
            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Err(E::custom(NOT_PLAIN_OBJECT))
            }
            fn visit_none<E: de::Error>(self) -> Result<Self::Value, E> {
                Err(E::custom(NOT_PLAIN_OBJECT))
            }
            fn visit_seq<A: de::SeqAccess<'de>>(self, _: A) -> Result<Self::Value, A::Error> {
                Err(de::Error::custom(NOT_PLAIN_OBJECT))
            }
        }

        deserializer.deserialize_any(RawTopVisitor)
    }
}

/// Parses a plain JSON object and keeps each top-level value as raw JSON text.
pub fn parse_object(data: &[u8]) -> Result<BTreeMap<String, String>, String> {
    if data.is_empty() {
        return Err("EOF".to_string());
    }
    match serde_json::from_slice::<RawTop>(data) {
        Ok(RawTop(entries)) => {
            let mut out = BTreeMap::new();
            for (key, value) in entries {
                out.insert(key, value);
            }
            Ok(out)
        }
        Err(err) => {
            let message = err.to_string();
            if message.contains("plain object") {
                return Err(NOT_PLAIN_OBJECT.to_string());
            }
            if message.starts_with("EOF while parsing") {
                return Err("unexpected EOF".to_string());
            }
            Err(message)
        }
    }
}

pub fn corrupt_name(path: &Path, options: &Options) -> PathBuf {
    let now = now_ms_or_default(options);
    let stamp = chrono::DateTime::<chrono::Utc>::from_timestamp_millis(now)
        .unwrap_or_else(|| {
            chrono::DateTime::<chrono::Utc>::from_timestamp_millis(0).expect("epoch")
        })
        .format("%Y-%m-%dT%H-%M-%S-%3fZ")
        .to_string();
    let id = options
        .id
        .as_ref()
        .map(|source| source())
        .unwrap_or_else(crate::default_id);
    PathBuf::from(format!(
        "{}.corrupt-{}-{}",
        path.to_string_lossy(),
        stamp,
        id
    ))
}

/// Saves the exact corrupt bytes and returns the chosen copy path.
pub fn save_corrupt(path: &Path, data: &[u8], options: &Options) -> Result<PathBuf, StoreError> {
    let target = corrupt_name(path, options);
    write_private_file(&target, data).map_err(|err| StoreError::new(err.to_string()))?;
    Ok(target)
}
