pub mod atomic;
pub mod backup;

use std::collections::BTreeMap;
use std::fmt;
use std::ops::{Deref, DerefMut};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use crate::atomic::atomic_write;

#[derive(Debug, Clone)]
pub struct StoreError(pub String);

impl StoreError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for StoreError {}

impl From<std::io::Error> for StoreError {
    fn from(err: std::io::Error) -> Self {
        Self(err.to_string())
    }
}

/// Delete marker accepted by `update`; it is removed before writing.
#[allow(non_snake_case)]
pub mod Settings {
    use serde_json::{Value, json};

    pub const DELETE_KEY: &str = "$delete";

    pub fn delete() -> Value {
        json!({ "$delete": true })
    }

    pub fn is_delete(value: &Value) -> bool {
        value.as_object().is_some_and(|map| {
            map.len() == 1 && map.get(DELETE_KEY).and_then(Value::as_bool) == Some(true)
        })
    }
}

pub use Settings::delete;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Recovery {
    pub reason: String,
    pub saved_as: Option<PathBuf>,
    pub used_backup: bool,
}

pub type NowMs = Arc<dyn Fn() -> i64 + Send + Sync>;
pub type IdSource = Arc<dyn Fn() -> String + Send + Sync>;
pub type Sleeper = Arc<dyn Fn(Duration) + Send + Sync>;
pub type PathHook = Arc<dyn Fn(&Path) -> Result<(), String> + Send + Sync>;
pub type BackupErrorHook = Arc<dyn Fn(&StoreError) + Send + Sync>;

#[derive(Clone, Default)]
pub struct Options {
    pub defaults: Option<Map<String, Value>>,
    pub default_keys: Vec<String>,
    pub now_ms: Option<NowMs>,
    pub id: Option<IdSource>,
    pub sleep: Option<Sleeper>,
    pub sync_file: Option<PathHook>,
    pub sync_parent: Option<PathHook>,
    pub on_backup_error: Option<BackupErrorHook>,
}

pub(crate) fn default_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

pub(crate) fn default_id() -> String {
    let mut bytes = [0u8; 16];
    if let Ok(mut file) = std::fs::File::open("/dev/urandom") {
        use std::io::Read as _;
        let _ = file.read_exact(&mut bytes);
    }
    if bytes.iter().all(|byte| *byte == 0) {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        bytes.copy_from_slice(&nanos.to_le_bytes());
    }
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

pub(crate) fn default_sleep(duration: Duration) {
    std::thread::sleep(duration);
}

fn default_values() -> Map<String, Value> {
    json!({
        "lines": [],
        "appLines": {},
        "combine": false,
        "combineMode": "auto",
        "probeTargets": ["1.1.1.1:443", "8.8.8.8:443"],
        "ipv6": "auto",
        "checkForUpdates": true,
        "skippedUpdate": null
    })
    .as_object()
    .cloned()
    .unwrap_or_default()
}

fn default_keys() -> Vec<String> {
    [
        "lines",
        "appLines",
        "combine",
        "combineMode",
        "probeTargets",
        "ipv6",
        "checkForUpdates",
        "skippedUpdate",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

/// Result of opening a store; dereferences to the loaded `Store`.
pub struct Loaded {
    pub store: Store,
    pub recovery: Option<Recovery>,
}

impl Deref for Loaded {
    type Target = Store;

    fn deref(&self) -> &Self::Target {
        &self.store
    }
}

impl DerefMut for Loaded {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.store
    }
}

pub struct Store {
    pub file: PathBuf,
    options: Options,
    defaults: Map<String, Value>,
    default_keys: Vec<String>,
    default_raw: BTreeMap<String, String>,
    raw: BTreeMap<String, String>,
    values: Map<String, Value>,
    recovery: Option<Recovery>,
}

impl Store {
    pub fn new(path: impl AsRef<Path>, options: Options) -> Self {
        let mut options = options;
        let (defaults, mut keys) = match options.defaults.take() {
            Some(defaults) => (defaults, options.default_keys.clone()),
            None => (default_values(), default_keys()),
        };
        let mut seen: std::collections::HashSet<String> = keys.iter().cloned().collect();
        let mut remaining: Vec<String> = defaults
            .keys()
            .filter(|key| !seen.contains(*key))
            .cloned()
            .collect();
        remaining.sort();
        keys.extend(remaining);
        let _ = &mut seen;
        let defaults = normalize_value(&Value::Object(defaults))
            .as_object()
            .cloned()
            .unwrap_or_default();
        let mut default_raw = BTreeMap::new();
        for (key, value) in &defaults {
            default_raw.insert(
                key.clone(),
                serde_json::to_string(value).unwrap_or_else(|_| "null".to_string()),
            );
        }
        let mut store = Self {
            file: path.as_ref().to_path_buf(),
            options,
            defaults,
            default_keys: keys,
            default_raw,
            raw: BTreeMap::new(),
            values: Map::new(),
            recovery: None,
        };
        store.raw = store.default_raw.clone();
        store.values = decode_raw(&store.raw).unwrap_or_default();
        store
    }

    pub fn open(path: impl AsRef<Path>, options: Options) -> Result<Loaded, StoreError> {
        let mut store = Self::new(path, options);
        store.load()?;
        let recovery = store.recovery.clone();
        Ok(Loaded { store, recovery })
    }

    pub fn values(&self) -> &Map<String, Value> {
        &self.values
    }

    pub fn raw_values(&self) -> BTreeMap<String, String> {
        self.raw.clone()
    }

    pub fn recovery(&self) -> Option<&Recovery> {
        self.recovery.as_ref()
    }

    pub fn load(&mut self) -> Result<Map<String, Value>, StoreError> {
        self.recovery = None;
        let mut saved: BTreeMap<String, String> = BTreeMap::new();
        match std::fs::read(&self.file) {
            Ok(data) => match backup::parse_object(&data) {
                Ok(parsed) => saved = parsed,
                Err(message) => {
                    let corrupt = backup::save_corrupt(&self.file, &data, &self.options)?;
                    let mut recovery = Recovery {
                        reason: format!("Invalid settings: {message}"),
                        saved_as: Some(corrupt),
                        used_backup: false,
                    };
                    let backup_path = append_suffix(&self.file, ".bak");
                    match std::fs::read(&backup_path) {
                        Ok(backup_data) => match backup::parse_object(&backup_data) {
                            Ok(backup) => {
                                saved = backup;
                                recovery.used_backup = true;
                            }
                            Err(backup_message) => {
                                recovery.reason.push_str(" Backup unavailable: ");
                                recovery.reason.push_str(&backup_message);
                            }
                        },
                        Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                            recovery.reason.push_str(" Backup unavailable: ");
                            recovery.reason.push_str(&err.to_string());
                        }
                        Err(err) => return Err(StoreError::from(err)),
                    }
                    self.recovery = Some(recovery);
                }
            },
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
            Err(err) => return Err(StoreError::from(err)),
        }

        let mut raw = self.default_raw.clone();
        for (key, value) in &saved {
            raw.insert(key.clone(), value.clone());
        }
        let mut invalid_keys = Vec::new();
        for key in &self.default_keys {
            let Some(encoded) = saved.get(key) else {
                continue;
            };
            let fallback = self.defaults.get(key).cloned().unwrap_or(Value::Null);
            let decoded = serde_json::from_str::<Value>(encoded).unwrap_or(Value::Null);
            if !valid_value(&decoded, &fallback) {
                raw.insert(
                    key.clone(),
                    serde_json::to_string(&fallback).unwrap_or_else(|_| "null".to_string()),
                );
                invalid_keys.push(key.clone());
            }
        }
        if !invalid_keys.is_empty() {
            let recovery = self.recovery.get_or_insert_with(|| Recovery {
                reason: String::new(),
                saved_as: None,
                used_backup: false,
            });
            if !recovery.reason.is_empty() {
                recovery.reason.push(' ');
            }
            recovery
                .reason
                .push_str("Invalid types reset to defaults: ");
            recovery.reason.push_str(&invalid_keys.join(", "));
            recovery.reason.push('.');
        }
        raw.remove("boost");
        raw.remove("boostTrustSince");
        self.raw = raw;
        self.values = decode_raw(&self.raw)?;
        Ok(self.values.clone())
    }

    pub fn update(
        &mut self,
        changes: &Map<String, Value>,
    ) -> Result<Map<String, Value>, StoreError> {
        self.change(|_| changes.clone())
    }

    pub fn change<F>(&mut self, change: F) -> Result<Map<String, Value>, StoreError>
    where
        F: FnOnce(&Map<String, Value>) -> Map<String, Value>,
    {
        let current = self.values.clone();
        let changes = change(&current);
        let mut next = self.raw.clone();
        for (key, value) in changes {
            if Settings::is_delete(&value) {
                next.remove(&key);
                continue;
            }
            if key == "appLines" && !value.is_object() {
                return Err(StoreError::new(
                    "appLines updates require an ordered object",
                ));
            }
            let normalized = normalize_value(&value);
            let encoded = serde_json::to_string(&normalized)
                .map_err(|err| StoreError::new(err.to_string()))?;
            next.insert(key, encoded);
        }
        let text = encode_file(&next);
        atomic_write(&self.file, text.as_bytes(), &self.options)?;
        self.raw = next;
        self.values = decode_raw(&self.raw)?;
        let backup_path = append_suffix(&self.file, ".bak");
        if let Err(err) = atomic_write(&backup_path, text.as_bytes(), &self.options)
            && let Some(hook) = self.options.on_backup_error.clone()
        {
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| hook(&err)));
        }
        Ok(self.values.clone())
    }
}

fn append_suffix(path: &Path, suffix: &str) -> PathBuf {
    PathBuf::from(format!("{}{}", path.to_string_lossy(), suffix))
}

fn decode_raw(raw: &BTreeMap<String, String>) -> Result<Map<String, Value>, StoreError> {
    let mut values = Map::new();
    for (key, text) in raw {
        let value: Value = serde_json::from_str(text)
            .map_err(|err| StoreError::new(format!("decode {key}: {err}")))?;
        values.insert(key.clone(), value);
    }
    Ok(values)
}

fn encode_file(raw: &BTreeMap<String, String>) -> String {
    if raw.is_empty() {
        return "{}".to_string();
    }
    let mut out = String::from("{");
    for (index, (key, value)) in raw.iter().enumerate() {
        if index > 0 {
            out.push(',');
        }
        out.push('\n');
        out.push_str("  ");
        out.push_str(&serde_json::to_string(key).unwrap_or_else(|_| "\"\"".to_string()));
        out.push_str(": ");
        out.push_str(value.trim());
    }
    out.push_str("\n}");
    out
}

fn normalize_value(value: &Value) -> Value {
    match value {
        Value::Number(number) => {
            let Some(float) = number.as_f64() else {
                return value.clone();
            };
            if float == 0.0 {
                return Value::Number(0.into());
            }
            if float.is_finite()
                && float.fract() == 0.0
                && float >= i64::MIN as f64
                && float <= i64::MAX as f64
            {
                return Value::Number((float as i64).into());
            }
            value.clone()
        }
        Value::Array(items) => Value::Array(items.iter().map(normalize_value).collect()),
        Value::Object(map) => {
            let mut out = Map::new();
            for (key, item) in map {
                out.insert(key.clone(), normalize_value(item));
            }
            Value::Object(out)
        }
        other => other.clone(),
    }
}

fn valid_value(value: &Value, fallback: &Value) -> bool {
    match fallback {
        Value::Null | Value::String(_) => value.is_null() || value.is_string(),
        Value::Array(default_items) => {
            let Some(items) = value.as_array() else {
                return false;
            };
            if default_items.is_empty() {
                items.iter().all(Value::is_object)
            } else {
                items.iter().all(Value::is_string)
            }
        }
        Value::Object(_) => value.is_object(),
        Value::Bool(_) => value.is_boolean(),
        Value::Number(_) => value.is_number(),
    }
}
