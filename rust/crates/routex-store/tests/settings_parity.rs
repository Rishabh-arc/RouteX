use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use routex_store::{Options, Recovery, Store, StoreError, delete};
use routex_types::fixture::fixture;
use serde_json::{Map, Value, json};

static NEXT_DIR: AtomicU64 = AtomicU64::new(1);

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> Self {
        let id = NEXT_DIR.fetch_add(1, Ordering::SeqCst);
        let path =
            std::env::temp_dir().join(format!("routex-store-test-{}-{id}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

const FIXED_NOW_MS: i64 = 1_797_940_800_000;

fn options() -> Options {
    Options {
        now_ms: Some(Arc::new(|| FIXED_NOW_MS)),
        id: Some(Arc::new(|| "fixedid".to_string())),
        sleep: Some(Arc::new(|_| {})),
        ..Options::default()
    }
}

#[test]
fn settings_fixtures_match_go() {
    let names = ["valid_file", "unknown_key", "truncated_with_backup"];
    for name in names {
        let doc = fixture("settings", name);
        let dir = TempDir::new();
        let path = dir.path().join("settings.json");
        fs::write(&path, doc["input"]["file"].as_str().unwrap()).unwrap();
        if let Some(backup) = doc["input"]["backup"].as_str() {
            fs::write(dir.path().join("settings.json.bak"), backup).unwrap();
        }
        let loaded = Store::open(&path, options()).unwrap();
        assert_eq!(
            Value::Object(loaded.values().clone()),
            doc["expected"]["values"],
            "values {name}"
        );
        let recovery = match &loaded.recovery {
            None => Value::Null,
            Some(recovery) => {
                let mut value = serde_json::to_value(recovery).unwrap();
                if let Some(saved) = recovery.saved_as.as_ref() {
                    let relative = saved.strip_prefix(dir.path()).unwrap();
                    value["savedAs"] = Value::String(relative.to_string_lossy().to_string());
                }
                value
            }
        };
        assert_eq!(recovery, doc["expected"]["recovery"], "recovery {name}");
    }
}

#[test]
fn corrupt_copy_keeps_exact_bytes_and_backup_sets_flags() {
    let dir = TempDir::new();
    let path = dir.path().join("settings.json");
    fs::write(&path, "{broken").unwrap();
    fs::write(
        dir.path().join("settings.json.bak"),
        r#"{"combine":true,"extra":42}"#,
    )
    .unwrap();
    let loaded = Store::open(&path, options()).unwrap();
    let recovery = loaded.recovery.as_ref().expect("recovery");
    assert!(recovery.used_backup);
    assert!(recovery.reason.starts_with("Invalid settings:"));
    let saved = recovery.saved_as.as_ref().expect("saved corrupt copy");
    assert_eq!(fs::read(saved).unwrap(), b"{broken");
    assert_eq!(fs::read(&path).unwrap(), b"{broken");
    assert_eq!(loaded.values()["combine"], json!(true));
    assert_eq!(loaded.values()["extra"], json!(42));
}

#[test]
fn invalid_types_reset_in_default_order_and_strip_booster_keys() {
    let dir = TempDir::new();
    let path = dir.path().join("settings.json");
    fs::write(
        &path,
        r#"{"checkForUpdates":1,"combine":null,"lines":false,"appLines":[],"extra":{"keep":true},"boost":true,"boostTrustSince":"y"}"#,
    )
    .unwrap();
    let loaded = Store::open(&path, options()).unwrap();
    let recovery = loaded.recovery.as_ref().expect("recovery");
    assert_eq!(
        recovery.reason,
        "Invalid types reset to defaults: lines, appLines, combine, checkForUpdates."
    );
    assert!(!loaded.values().contains_key("boost"));
    assert!(!loaded.values().contains_key("boostTrustSince"));
    assert_eq!(loaded.values()["extra"], json!({"keep": true}));
    assert_eq!(loaded.values()["lines"], json!([]));
    assert_eq!(loaded.values()["combine"], json!(false));
    assert_eq!(loaded.values()["checkForUpdates"], json!(true));
}

#[test]
fn delete_sentinel_removes_key_and_is_never_written() {
    let dir = TempDir::new();
    let path = dir.path().join("settings.json");
    let mut loaded = Store::open(&path, options()).unwrap();
    let mut changes = Map::new();
    changes.insert("secondAlias".to_string(), json!("Wi-Fi"));
    loaded.update(&changes).unwrap();
    let mut remove = Map::new();
    remove.insert("secondAlias".to_string(), delete());
    loaded.update(&remove).unwrap();
    assert!(!loaded.values().contains_key("secondAlias"));
    let disk = fs::read_to_string(&path).unwrap();
    assert!(!disk.contains("secondAlias"));
    assert!(!disk.contains("$delete"));
}

#[test]
fn update_preserves_unknown_raw_json_and_pin_order() {
    let dir = TempDir::new();
    let path = dir.path().join("settings.json");
    fs::write(
        &path,
        r#"{"appLines":{"C:\\Discord\\app-1.0.9\\Discord.exe":"a1","C:\\Discord\\app-1.0.10\\Discord.exe":"b2"},"extra":{"value":1.25},"count":9007199254740993}"#,
    )
    .unwrap();
    let mut loaded = Store::open(&path, options()).unwrap();
    assert_eq!(loaded.raw_values()["extra"], r#"{"value":1.25}"#);
    let mut changes = Map::new();
    changes.insert("combine".to_string(), json!(true));
    loaded.update(&changes).unwrap();
    let disk = fs::read_to_string(&path).unwrap();
    assert!(disk.contains("9007199254740993"));
    let old = disk.find("app-1.0.9").unwrap();
    let newer = disk.find("app-1.0.10").unwrap();
    assert!(old < newer, "pin order changed: {disk}");
    assert_eq!(loaded.values()["count"], json!(9007199254740993u64));
}

#[test]
fn failed_write_leaves_old_file_backup_and_memory_unchanged() {
    let dir = TempDir::new();
    let path = dir.path().join("settings.json");
    let fail_sync = Arc::new(AtomicBool::new(false));
    let fail_flag = fail_sync.clone();
    let options = Options {
        defaults: Some(json!({"count": 0}).as_object().unwrap().clone()),
        now_ms: Some(Arc::new(|| FIXED_NOW_MS)),
        id: Some(Arc::new(|| "fixedid".to_string())),
        sleep: Some(Arc::new(|_| {})),
        sync_file: Some(Arc::new(move |_path| {
            if fail_flag.load(Ordering::SeqCst) {
                Err("flush failed".to_string())
            } else {
                Ok(())
            }
        })),
        ..Options::default()
    };
    let mut loaded = Store::open(&path, options).unwrap();
    let mut changes = Map::new();
    changes.insert("count".to_string(), json!(1));
    loaded.update(&changes).unwrap();
    let old_file = fs::read(&path).unwrap();
    let old_backup = fs::read(dir.path().join("settings.json.bak")).unwrap();
    fail_sync.store(true, Ordering::SeqCst);
    let mut second = Map::new();
    second.insert("count".to_string(), json!(2));
    let err: StoreError = loaded.update(&second).unwrap_err();
    assert!(err.to_string().contains("flush failed"));
    assert_eq!(fs::read(&path).unwrap(), old_file);
    assert_eq!(
        fs::read(dir.path().join("settings.json.bak")).unwrap(),
        old_backup
    );
    assert_eq!(loaded.values()["count"], json!(1));
    assert!(!dir.path().join("settings.json.fixedid.tmp").exists());
    fail_sync.store(false, Ordering::SeqCst);
    loaded.update(&second).unwrap();
    assert_eq!(loaded.values()["count"], json!(2));
}

#[test]
fn concurrent_readers_see_old_or_new_complete_json() {
    let dir = TempDir::new();
    let path = dir.path().join("settings.json");
    let options = Options {
        defaults: Some(
            json!({"count": 0, "payload": ""})
                .as_object()
                .unwrap()
                .clone(),
        ),
        now_ms: Some(Arc::new(|| FIXED_NOW_MS)),
        id: Some(Arc::new(|| "fixedid".to_string())),
        sleep: Some(Arc::new(|_| {})),
        ..Options::default()
    };
    let mut loaded = Store::open(&path, options).unwrap();
    let mut initial = Map::new();
    initial.insert("count".to_string(), json!(0));
    initial.insert("payload".to_string(), json!("x".repeat(2048)));
    loaded.update(&initial).unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let reader_stop = stop.clone();
    let reader_path = path.clone();
    let reader = std::thread::spawn(move || {
        let mut reads = 0usize;
        while !reader_stop.load(Ordering::SeqCst) {
            match fs::read_to_string(&reader_path) {
                Ok(text) => {
                    let value: Value = serde_json::from_str(&text).expect("complete JSON");
                    assert!(value["count"].is_u64());
                    assert_eq!(value["payload"].as_str().unwrap().len(), 2048);
                    reads += 1;
                }
                Err(err) if err.kind() == std::io::ErrorKind::NotFound => {}
                Err(err) => panic!("read failed: {err}"),
            }
        }
        reads
    });
    for count in 1..=30u64 {
        let mut changes = Map::new();
        changes.insert("count".to_string(), json!(count));
        loaded.update(&changes).unwrap();
        std::thread::sleep(Duration::from_millis(1));
    }
    stop.store(true, Ordering::SeqCst);
    let reads = reader.join().unwrap();
    assert!(reads > 0, "reader did not observe any complete file");
    assert_eq!(loaded.values()["count"], json!(30));
    assert_eq!(
        fs::read_to_string(&path).unwrap(),
        fs::read_to_string(dir.path().join("settings.json.bak")).unwrap()
    );
    let content: Value = serde_json::from_str(&fs::read_to_string(&path).unwrap()).unwrap();
    assert_eq!(content["count"], json!(30));
}

#[test]
fn clean_load_clears_recovery_and_missing_file_uses_defaults() {
    let dir = TempDir::new();
    let path = dir.path().join("settings.json");
    let loaded = Store::open(&path, options()).unwrap();
    assert!(loaded.recovery.is_none());
    assert_eq!(loaded.values()["combineMode"], json!("auto"));
    let mut loaded = loaded;
    fs::write(&path, r#"{"count": 1}"#).unwrap();
    loaded.update(&Map::new()).unwrap();
    assert!(Path::new(&path).exists());
    loaded.load().unwrap();
    assert!(loaded.recovery.is_none());
}

#[test]
fn custom_defaults_keep_their_keys_and_recovery_shape() {
    let dir = TempDir::new();
    let path = dir.path().join("undo.json");
    fs::write(&path, r#"{"count":"bad","name":null,"enabled":false}"#).unwrap();
    let options = Options {
        defaults: Some(
            json!({"count": 0, "name": "none", "enabled": true})
                .as_object()
                .unwrap()
                .clone(),
        ),
        now_ms: Some(Arc::new(|| FIXED_NOW_MS)),
        id: Some(Arc::new(|| "fixedid".to_string())),
        ..Options::default()
    };
    let loaded = Store::open(&path, options).unwrap();
    assert_eq!(loaded.values()["count"], json!(0));
    assert_eq!(loaded.values()["name"], Value::Null);
    assert_eq!(loaded.values()["enabled"], json!(false));
    let Recovery {
        reason,
        saved_as,
        used_backup,
    } = loaded.recovery.clone().unwrap();
    assert!(reason.contains("count"));
    assert!(!used_backup);
    assert!(saved_as.is_none());
}
