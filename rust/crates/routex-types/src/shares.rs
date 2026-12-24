use std::cmp::Ordering;
use std::fmt;

use serde::de::{self, MapAccess, Visitor};
use serde::ser::SerializeMap;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use serde_json::{Map, Value};

use crate::apps::object_keys;
use crate::jsvalue as js;
use crate::lines::Line;

#[derive(Debug, Clone, PartialEq)]
pub struct Share {
    pub id: String,
    pub value: f64,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Shares(pub Vec<Share>);

impl Serialize for Shares {
    fn serialize<S>(&self, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        let mut map = serializer.serialize_map(Some(self.0.len()))?;
        for share in &self.0 {
            map.serialize_entry(&share.id, &share.value)?;
        }
        map.end()
    }
}

impl From<Vec<Share>> for Shares {
    fn from(shares: Vec<Share>) -> Self {
        Self(shares)
    }
}

impl<'de> Deserialize<'de> for Shares {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        struct SharesVisitor;
        impl<'de> Visitor<'de> for SharesVisitor {
            type Value = Shares;

            fn expecting(&self, formatter: &mut fmt::Formatter) -> fmt::Result {
                formatter.write_str("an ordered object of line ID to share value")
            }

            fn visit_unit<E: de::Error>(self) -> Result<Self::Value, E> {
                Ok(Shares::default())
            }

            fn visit_map<A>(self, mut map: A) -> Result<Self::Value, A::Error>
            where
                A: MapAccess<'de>,
            {
                let mut shares = Shares::default();
                while let Some((id, value)) = map.next_entry::<String, f64>()? {
                    if shares.0.iter().any(|share| share.id == id) {
                        return Err(de::Error::custom("invalid or duplicate share"));
                    }
                    shares.0.push(Share { id, value });
                }
                Ok(shares)
            }
        }
        deserializer.deserialize_any(SharesVisitor)
    }
}

pub fn shares_from_weights(lines: &[Line], weights: &Map<String, Value>) -> Vec<Share> {
    if lines.is_empty() {
        return Vec::new();
    }
    let count = lines.len();
    let mut raw = vec![0.0f64; count];
    let mut exact = vec![0.0f64; count];
    let mut counts = vec![0.0f64; count];
    let mut total = 0.0f64;
    for (i, line) in lines.iter().enumerate() {
        let n = match weights.get(&line.id) {
            None | Some(Value::Null) => line.weight,
            Some(value) => {
                let n = js::number(value);
                if n.is_nan() { 0.0 } else { n }
            }
        };
        raw[i] = n.max(0.0);
        total += raw[i];
    }
    let mut left = 20.0f64;
    let mut order: Vec<usize> = (0..count).collect();
    for i in 0..count {
        exact[i] = if total > 0.0 {
            raw[i] / total * 20.0
        } else {
            20.0 / count as f64
        };
        counts[i] = exact[i].floor().max(1.0);
        left -= counts[i];
    }
    order.sort_by(|&a, &b| {
        let fa = exact[a] - exact[a].floor();
        let fb = exact[b] - exact[b].floor();
        fb.partial_cmp(&fa).unwrap_or(Ordering::Equal)
    });
    let mut cursor = 0usize;
    while left > 0.0 {
        counts[order[cursor]] += 1.0;
        left -= 1.0;
        cursor = (cursor + 1) % count;
    }
    order = (0..count).collect();
    order.sort_by(|&a, &b| counts[b].partial_cmp(&counts[a]).unwrap_or(Ordering::Equal));
    let mut i = 0usize;
    while left < 0.0 && i < count * 20 {
        let k = order[i % count];
        if counts[k] > 1.0 {
            counts[k] -= 1.0;
            left += 1.0;
        }
        i += 1;
    }
    let mut result: Vec<Share> = lines
        .iter()
        .enumerate()
        .map(|(i, line)| Share {
            id: line.id.clone(),
            value: counts[i] / 20.0,
        })
        .collect();
    let ids: Vec<String> = result.iter().map(|share| share.id.clone()).collect();
    let ordered = object_keys(&ids);
    result.sort_by_key(|share| {
        ordered
            .iter()
            .position(|id| id == &share.id)
            .unwrap_or(usize::MAX)
    });
    result
}
