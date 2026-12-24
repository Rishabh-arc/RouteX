#![allow(dead_code)]

use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use routex_control::core::{Engine, EngineRevision, Snapshot};
use routex_control::{ControlError, Core, Options};
use routex_store::{Options as StoreOptions, Store};
use routex_types::lines::Line;
use serde_json::{Map, Value, json};

#[derive(Debug, Clone, PartialEq)]
pub enum Call {
    Start(EngineRevision),
    Apply(EngineRevision),
    Stop,
    Fail(String),
    Restart,
}

#[derive(Default)]
pub struct FakeState {
    pub snapshot: Snapshot,
    pub calls: Vec<Call>,
}

pub struct FakeEngine {
    state: Mutex<FakeState>,
}

impl FakeEngine {
    pub fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(FakeState::default()),
        })
    }

    pub fn calls(&self) -> Vec<Call> {
        self.state.lock().unwrap().calls.clone()
    }

    pub fn starts(&self) -> Vec<EngineRevision> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::Start(revision) => Some(revision),
                _ => None,
            })
            .collect()
    }

    pub fn applies(&self) -> Vec<EngineRevision> {
        self.calls()
            .into_iter()
            .filter_map(|call| match call {
                Call::Apply(revision) => Some(revision),
                _ => None,
            })
            .collect()
    }

    pub fn stops(&self) -> usize {
        self.calls()
            .into_iter()
            .filter(|call| matches!(call, Call::Stop))
            .count()
    }

    pub fn snapshot_now(&self) -> Snapshot {
        self.state.lock().unwrap().snapshot.clone()
    }
}

impl Engine for FakeEngine {
    fn snapshot(&self) -> Snapshot {
        self.state.lock().unwrap().snapshot.clone()
    }

    fn start(&self, revision: EngineRevision) -> Result<(), ControlError> {
        let mut state = self.state.lock().unwrap();
        state.calls.push(Call::Start(revision.clone()));
        state.snapshot.status = "on".to_string();
        state.snapshot.error = None;
        state.snapshot.policy = revision.policy.clone();
        state.snapshot.started_with = Some(revision.policy);
        state.snapshot.applied_revision = revision.number;
        state.snapshot.applied_hash = revision.hash;
        Ok(())
    }

    fn apply(&self, revision: EngineRevision) -> Result<(), ControlError> {
        let mut state = self.state.lock().unwrap();
        state.calls.push(Call::Apply(revision.clone()));
        if state.snapshot.status == "on" {
            state.snapshot.policy = revision.policy;
            state.snapshot.applied_revision = revision.number;
            state.snapshot.applied_hash = revision.hash;
        }
        Ok(())
    }

    fn stop(&self) -> Result<(), ControlError> {
        let mut state = self.state.lock().unwrap();
        state.calls.push(Call::Stop);
        state.snapshot.status = "off".to_string();
        state.snapshot.error = None;
        state.snapshot.started_with = None;
        Ok(())
    }

    fn fail(&self, message: &str) {
        let mut state = self.state.lock().unwrap();
        state.calls.push(Call::Fail(message.to_string()));
        state.snapshot.status = "error".to_string();
        state.snapshot.error = Some(message.to_string());
    }

    fn restart(&self) -> Result<(), ControlError> {
        let mut state = self.state.lock().unwrap();
        state.calls.push(Call::Restart);
        state.snapshot.status = "off".to_string();
        Ok(())
    }
}

static TEMP_COUNTER: AtomicU64 = AtomicU64::new(1);

pub fn temp_settings_path() -> PathBuf {
    let n = TEMP_COUNTER.fetch_add(1, Ordering::SeqCst);
    let dir = std::env::temp_dir().join(format!("routex-control-test-{}-{n}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    dir.join("settings.json")
}

pub fn line(id: &str, alias: &str, label: &str) -> Line {
    Line {
        id: id.to_string(),
        alias: alias.to_string(),
        guid: None,
        label: label.to_string(),
        kind: Some("ethernet".to_string()),
        metered: false,
        strict: false,
        cap: None,
        weight: 1.0,
        vpn: false,
        only_chosen: None,
        fallback: None,
        proxy: None,
        addresses: Vec::new(),
        extra: Map::new(),
    }
}

pub fn seeded_store(lines: Vec<Line>) -> Store {
    let path = temp_settings_path();
    let mut store = Store::new(&path, StoreOptions::default());
    let mut changes = Map::new();
    changes.insert("lines".to_string(), serde_json::to_value(&lines).unwrap());
    store.update(&changes).unwrap();
    store
}

pub fn core_with(engine: Arc<FakeEngine>, store: Store) -> Core {
    let mut options = Options::new(engine, store);
    options.version = "1.3.0".to_string();
    options.mode = "standalone".to_string();
    Core::new(options).unwrap()
}

pub fn core_with_remote(engine: Arc<dyn Engine>, store: Store) -> Core {
    let mut options = Options::new(engine, store);
    options.version = "1.3.0".to_string();
    options.mode = "standalone".to_string();
    Core::new(options).unwrap()
}

pub fn body(value: Value) -> Map<String, Value> {
    value.as_object().cloned().unwrap_or_default()
}

pub fn json_body(pairs: &[(&str, Value)]) -> Map<String, Value> {
    let mut map = Map::new();
    for (key, value) in pairs {
        map.insert((*key).to_string(), value.clone());
    }
    map
}

pub fn one_line_store() -> Store {
    seeded_store(vec![line("a1", "Ethernet", "Main line")])
}

pub fn two_line_store() -> Store {
    seeded_store(vec![
        line("a1", "Ethernet", "Main line"),
        line("b2", "Wi-Fi", "Second line"),
    ])
}

pub fn sample_state() -> Value {
    json!({
        "mode": "standalone",
        "routing": { "status": "off", "wanted": false },
        "lines": [],
        "combine": { "on": false, "active": false, "mode": "auto" },
    })
}
