use std::collections::HashSet;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::{apps::Pins, jsvalue as js};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Cap {
    #[serde(serialize_with = "js::serialize_f64")]
    pub bytes: f64,
    pub period: String,
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub reset_day: i64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Proxy {
    pub protocol: String,
    pub server: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub server_name: String,
    pub carrier: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub udp: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub ipv6: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub credentials_ref: String,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub credentials_rev: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Line {
    pub id: String,
    pub alias: String,
    #[serde(default)]
    pub guid: Option<String>,
    pub label: String,
    #[serde(default)]
    pub kind: Option<String>,
    #[serde(default)]
    pub metered: bool,
    #[serde(default)]
    pub strict: bool,
    #[serde(default)]
    pub cap: Option<Cap>,
    #[serde(default = "default_weight", serialize_with = "js::serialize_f64")]
    pub weight: f64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub vpn: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub only_chosen: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<Proxy>,
    #[serde(skip)]
    pub addresses: Vec<String>,
    #[serde(flatten)]
    pub extra: Map<String, Value>,
}

impl Line {
    pub fn is_virtual(&self) -> bool {
        self.vpn || self.proxy.is_some()
    }

    pub fn is_only_chosen(&self) -> bool {
        if let Some(value) = self.only_chosen {
            return value;
        }
        self.proxy.is_some()
    }

    pub fn allows_fallback(&self) -> bool {
        if let Some(value) = self.fallback {
            return value;
        }
        !self.is_virtual()
    }
}

fn is_false(v: &bool) -> bool {
    !*v
}

fn is_zero_i64(v: &i64) -> bool {
    *v == 0
}

fn is_zero_u64(v: &u64) -> bool {
    *v == 0
}

fn default_weight() -> f64 {
    1.0
}

fn get_text<'a>(map: &'a Map<String, Value>, key: &str) -> &'a str {
    map.get(key).and_then(Value::as_str).unwrap_or("")
}

fn text_pointer(value: Option<&Value>) -> Option<String> {
    value
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

fn bool_pointer(value: Option<&Value>) -> Option<bool> {
    value.and_then(Value::as_bool)
}

fn is_id(value: &str) -> bool {
    (1..=16).contains(&value.len())
        && value
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn utf16_slice(text: &str, limit: usize) -> String {
    let units: Vec<u16> = text.encode_utf16().collect();
    if units.len() <= limit {
        return text.to_string();
    }
    let mut cut = limit;
    if cut > 0 && (0xd800..=0xdbff).contains(&units[cut - 1]) {
        cut -= 1;
    }
    String::from_utf16_lossy(&units[..cut])
}

pub fn valid_host_port(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return None;
    }
    let (host, port_text) = if let Some(rest) = trimmed.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = &rest[..end];
        let port = rest[end + 1..].strip_prefix(':')?;
        (host, port)
    } else {
        let mut colons = trimmed.match_indices(':');
        let (idx, _) = colons.next()?;
        if colons.next().is_some() {
            return None;
        }
        (&trimmed[..idx], &trimmed[idx + 1..])
    };
    if host.is_empty() || host.chars().any(|r| (r as u32) <= 0x20 || r as u32 == 0x7f) {
        return None;
    }
    if port_text.is_empty() || !port_text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let port: u32 = port_text.parse().ok()?;
    if !(1..=65535).contains(&port) {
        return None;
    }
    if host.contains(':') {
        Some(format!("[{host}]:{port}"))
    } else {
        Some(format!("{host}:{port}"))
    }
}

pub fn valid_server_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Some(String::new());
    }
    if trimmed.len() > 253
        || trimmed
            .chars()
            .any(|r| (r as u32) <= 0x20 || r as u32 == 0x7f)
    {
        return None;
    }
    Some(trimmed.to_string())
}

pub fn valid_proxy_spec(value: &Value) -> Option<Proxy> {
    let map = js::object(value)?;
    let proto = js::trim(get_text(map, "protocol")).to_lowercase();
    if !matches!(proto.as_str(), "socks5" | "http" | "https") {
        return None;
    }
    let server = valid_host_port(get_text(map, "server"))?;
    let mut server_name = String::new();
    if proto == "https" {
        server_name = valid_server_name(get_text(map, "serverName"))?;
    }
    let mut carrier = js::trim(get_text(map, "carrier")).to_string();
    if carrier.is_empty() {
        carrier = "main".to_string();
    }
    if carrier != "local" && carrier != "main" && !is_id(&carrier) {
        return None;
    }
    let mut credentials_rev = 0u64;
    if let Some(rev) = map.get("credentialsRev")
        && js::finite(rev)
    {
        let n = js::number(rev);
        if n > 0.0 {
            credentials_rev = n.trunc() as u64;
        }
    }
    Some(Proxy {
        udp: map.get("udp").and_then(Value::as_bool) == Some(true) && proto == "socks5",
        ipv6: map.get("ipv6").and_then(Value::as_bool) == Some(true),
        credentials_ref: js::trim(get_text(map, "credentialsRef")).to_string(),
        credentials_rev,
        server_name,
        carrier,
        server,
        protocol: proto,
    })
}

pub fn valid_cap(value: &Value) -> Option<Cap> {
    let map = js::object(value)?;
    let bytes = map.get("bytes")?;
    let n = js::number(bytes);
    if n.is_nan() || n.is_infinite() || n <= 0.0 {
        return None;
    }
    let rounded = if n != n.trunc() {
        let floor = n.floor();
        if n - floor >= 0.5 { floor + 1.0 } else { floor }
    } else {
        n
    };
    let mut cap = Cap {
        bytes: rounded,
        period: "day".to_string(),
        reset_day: 0,
    };
    if map.get("period").and_then(Value::as_str) != Some("day") {
        cap.period = "month".to_string();
        cap.reset_day = 1;
        let raw = match map.get("resetDay") {
            None | Some(Value::Null) => 1.0,
            Some(v) => js::number(v),
        };
        let day = raw.trunc();
        if (1.0..=28.0).contains(&day) {
            cap.reset_day = day as i64;
        }
    }
    Some(cap)
}

pub fn normalize_lines(value: Option<&Value>) -> Vec<Line> {
    let mut result = Vec::new();
    let Some(items) = value.and_then(Value::as_array) else {
        return result;
    };
    let mut seen = HashSet::new();
    let mut physical_count = 0usize;
    for item in items {
        let Some(map) = js::object(item) else {
            continue;
        };
        let id = get_text(map, "id");
        let mut alias = get_text(map, "alias").to_string();
        if !is_id(id) || seen.contains(id) {
            continue;
        }
        let mut proxy = None;
        if let Some(raw_proxy) = map.get("proxy")
            && !raw_proxy.is_null()
        {
            proxy = valid_proxy_spec(raw_proxy);
            if proxy.as_ref().is_none_or(|spec| spec.carrier == id) {
                continue;
            }
            if alias.is_empty() {
                alias = format!("proxy:{id}");
            }
        }
        if alias.is_empty() {
            continue;
        }
        let vpn = map.get("vpn").and_then(Value::as_bool) == Some(true) && proxy.is_none();
        let trimmed_label = js::trim(get_text(map, "label"));
        let label = if trimmed_label.is_empty() {
            proxy
                .as_ref()
                .map(|p| p.server.clone())
                .unwrap_or_else(|| alias.clone())
        } else {
            utf16_slice(trimmed_label, 40)
        };
        let kind = if !vpn && proxy.is_none() {
            match map.get("kind").and_then(Value::as_str) {
                Some(k @ ("wired" | "wifi" | "phone")) => Some(k.to_string()),
                _ => None,
            }
        } else {
            None
        };
        let mut weight = 1.0;
        if let Some(raw_weight) = map.get("weight")
            && js::finite(raw_weight)
        {
            let n = js::number(raw_weight);
            if n >= 0.0 {
                weight = n;
            }
        }
        let physical = !vpn && proxy.is_none();
        let strict = physical
            && map.get("strict").and_then(Value::as_bool) == Some(true)
            && physical_count > 0;
        let only_chosen = if vpn {
            bool_pointer(map.get("onlyChosen"))
        } else if proxy.is_some() {
            Some(bool_pointer(map.get("onlyChosen")).unwrap_or(true))
        } else {
            None
        };
        let fallback = bool_pointer(map.get("fallback"));
        result.push(Line {
            id: id.to_string(),
            alias,
            guid: text_pointer(map.get("guid")),
            label,
            kind,
            metered: map.get("metered").and_then(Value::as_bool) == Some(true),
            strict,
            cap: map.get("cap").and_then(valid_cap),
            weight,
            vpn,
            only_chosen,
            fallback,
            proxy,
            addresses: Vec::new(),
            extra: Map::new(),
        });
        if physical {
            physical_count += 1;
        }
        seen.insert(id.to_string());
    }
    result
}

pub const LEGACY_KEYS: [&str; 8] = [
    "mainAlias",
    "mainGuid",
    "secondAlias",
    "secondGuid",
    "secondLabel",
    "secondKind",
    "secondApps",
    "cableApps",
];

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MigratedLine {
    pub id: String,
    pub alias: Value,
    pub guid: Value,
    pub label: Value,
    pub kind: Value,
    pub metered: bool,
    pub strict: bool,
    pub cap: Option<Cap>,
    #[serde(serialize_with = "js::serialize_f64")]
    pub weight: f64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Migration {
    pub lines: Vec<MigratedLine>,
    #[serde(rename = "appLines")]
    pub app_lines: Pins,
    #[serde(rename = "waitingApps", default, skip_serializing_if = "Vec::is_empty")]
    pub waiting_apps: Vec<String>,
}

/// Removes legacy keys from `values`, then copies them into lines when needed.
pub fn migrate_settings(
    values: &mut Map<String, Value>,
    mut new_id: impl FnMut() -> String,
) -> Option<Migration> {
    let result = build_migration(values, &mut new_id);
    for key in LEGACY_KEYS {
        values.remove(key);
    }
    result
}

fn build_migration(
    values: &Map<String, Value>,
    new_id: &mut impl FnMut() -> String,
) -> Option<Migration> {
    if values
        .get("lines")
        .and_then(Value::as_array)
        .is_some_and(|lines| !lines.is_empty())
    {
        return None;
    }
    let truth = |key: &str| values.get(key).is_some_and(js::truth);
    if !truth("mainAlias") && !truth("secondAlias") {
        return None;
    }
    let mut migration = Migration {
        lines: Vec::new(),
        app_lines: Pins::default(),
        waiting_apps: Vec::new(),
    };
    let mut next_id = |lines: &[MigratedLine]| loop {
        let id = new_id();
        if !lines.iter().any(|line| line.id == id) {
            return id;
        }
    };
    if truth("mainAlias") {
        let id = next_id(&migration.lines);
        migration.lines.push(MigratedLine {
            id,
            alias: values.get("mainAlias").cloned().unwrap_or(Value::Null),
            guid: values.get("mainGuid").cloned().unwrap_or(Value::Null),
            label: Value::String("Cable".to_string()),
            kind: Value::String("wired".to_string()),
            metered: false,
            strict: false,
            cap: None,
            weight: 1.0,
        });
    }
    if truth("secondAlias") {
        let mut label = values.get("secondLabel").cloned().unwrap_or(Value::Null);
        if !js::truth(&label) {
            label = Value::String("Second connection".to_string());
        }
        if label.as_str() == Some("Cable") && !migration.lines.is_empty() {
            label = Value::String("Cable 2".to_string());
        }
        let id = next_id(&migration.lines);
        let kind = values.get("secondKind").cloned().unwrap_or(Value::Null);
        let metered = kind.as_str() == Some("phone");
        migration.lines.push(MigratedLine {
            id,
            alias: values.get("secondAlias").cloned().unwrap_or(Value::Null),
            guid: values.get("secondGuid").cloned().unwrap_or(Value::Null),
            label,
            kind,
            metered,
            strict: false,
            cap: None,
            weight: 1.0,
        });
    }
    if let Some(paths) = values.get("cableApps").and_then(Value::as_array)
        && truth("mainAlias")
        && !migration.lines.is_empty()
    {
        for path in paths {
            let id = migration.lines[0].id.clone();
            migration.app_lines.set(js::string(path), id);
        }
    }
    if let Some(paths) = values.get("secondApps").and_then(Value::as_array) {
        for path in paths {
            let Some(path) = path.as_str() else {
                continue;
            };
            if truth("secondAlias") {
                let id = migration
                    .lines
                    .last()
                    .map(|line| line.id.clone())
                    .unwrap_or_default();
                migration.app_lines.set(path, id);
            } else {
                migration.waiting_apps.push(path.to_string());
            }
        }
    }
    Some(migration)
}
