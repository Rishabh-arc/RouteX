use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use std::fmt;

use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::Value;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pin {
    pub path: String,
    pub line_id: String,
}

/// Ordered path-to-line pins. JSON object order decides duplicate precedence.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Pins(pub Vec<Pin>);

impl Pins {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn iter(&self) -> impl Iterator<Item = &Pin> {
        self.0.iter()
    }

    pub fn set(&mut self, path: impl Into<String>, line_id: impl Into<String>) {
        let path = path.into();
        let line_id = line_id.into();
        if let Some(existing) = self.0.iter_mut().find(|pin| pin.path == path) {
            existing.line_id = line_id;
            return;
        }
        self.0.push(Pin { path, line_id });
    }

    pub fn len(&self) -> usize {
        self.0.len()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

impl Serialize for Pins {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut keys: Vec<String> = Vec::new();
        let mut values: HashMap<&str, &str> = HashMap::new();
        for pin in &self.0 {
            if !values.contains_key(pin.path.as_str()) {
                keys.push(pin.path.clone());
            }
            values.insert(&pin.path, &pin.line_id);
        }
        let mut map = serializer.serialize_map(Some(keys.len()))?;
        for key in object_keys(&keys) {
            map.serialize_entry(&key, values.get(key.as_str()).copied().unwrap_or(""))?;
        }
        map.end()
    }
}

impl From<Vec<Pin>> for Pins {
    fn from(pins: Vec<Pin>) -> Self {
        Self(pins)
    }
}

impl<'de> Deserialize<'de> for Pins {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct PinsVisitor;
        impl<'de> Visitor<'de> for PinsVisitor {
            type Value = Pins;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an ordered object of app path to line ID")
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(Pins::new())
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut pins = Pins::new();
                while let Some((path, line_id)) = map.next_entry::<String, String>()? {
                    pins.set(path, line_id);
                }
                Ok(pins)
            }
        }
        deserializer.deserialize_any(PinsVisitor)
    }
}

fn array_index(key: &str) -> Option<u64> {
    if key.is_empty() || !key.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let value: u64 = key.parse().ok()?;
    (value < 4_294_967_295 && value.to_string() == key).then_some(value)
}

/// JavaScript enumerates array-index keys first, then other keys in insertion order.
pub fn object_keys(order: &[String]) -> Vec<String> {
    let mut indexed: Vec<(u64, String)> = Vec::new();
    let mut other: Vec<String> = Vec::new();
    for key in order {
        match array_index(key) {
            Some(index) => indexed.push((index, key.clone())),
            None => other.push(key.clone()),
        }
    }
    indexed.sort_by_key(|(index, _)| *index);
    indexed
        .into_iter()
        .map(|(_, key)| key)
        .chain(other)
        .collect()
}

/// Parses an ordered appLines object and drops pins for unknown line IDs.
pub fn normalize_pins(value: Option<&Value>, line_ids: &HashSet<String>) -> Vec<Pin> {
    let Some(Value::Object(map)) = value else {
        return Vec::new();
    };
    let mut keys: Vec<String> = Vec::new();
    let mut values: HashMap<String, String> = HashMap::new();
    for (key, value) in map {
        let Some(line_id) = value.as_str() else {
            // Go's ParsePins rejects the whole object and callers then ignore it.
            return Vec::new();
        };
        if !values.contains_key(key) {
            keys.push(key.clone());
        }
        values.insert(key.clone(), line_id.to_string());
    }
    let mut pins = Pins::new();
    for key in object_keys(&keys) {
        pins.set(key.clone(), values.get(&key).cloned().unwrap_or_default());
    }
    pins.0
        .into_iter()
        .filter(|pin| !pin.path.is_empty() && line_ids.contains(&pin.line_id))
        .collect()
}

/// Keeps the last pin for each normalized app key, in first-seen key order.
pub fn normalized_pin_order(pins: &[Pin]) -> Vec<Pin> {
    let mut order: Vec<String> = Vec::new();
    let mut result: HashMap<String, Pin> = HashMap::new();
    for pin in pins {
        let key = crate::apppath::app_key(&pin.path);
        if !result.contains_key(&key) {
            order.push(key.clone());
        }
        result.insert(key, pin.clone());
    }
    order
        .iter()
        .filter_map(|key| result.get(key).cloned())
        .collect()
}

pub fn order_keys_by_index(order: &[String]) -> Vec<String> {
    let mut keys = order.to_vec();
    keys.sort_by(|a, b| match (array_index(a), array_index(b)) {
        (Some(x), Some(y)) => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        (None, None) => Ordering::Equal,
    });
    keys
}
