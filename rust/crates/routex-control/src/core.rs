use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use routex_domain::places::Place;
use routex_domain::policy::{AppPlaces, Policy, PolicyLimit};
use routex_domain::usage::Zone;
use routex_store::Store;
use routex_types::apps::Pins;
use routex_types::lines::{Line, normalize_lines};
use routex_types::shares::{Share, Shares, shares_from_weights};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use crate::error::{ActionError, ControlError};
use crate::health::LineHealth;
use crate::history::HistoryState;

pub type NowMs = Arc<dyn Fn() -> i64 + Send + Sync>;
pub type LineIdSource = Arc<dyn Fn() -> String + Send + Sync>;
pub type Hook = Arc<dyn Fn() + Send + Sync>;

/// Snapshot of the engine boundary used by `/api/state`.
#[derive(Debug, Clone, Default)]
pub struct Snapshot {
    pub status: String,
    pub error: Option<String>,
    pub proxy_port: Option<u16>,
    pub started_with: Option<Policy>,
    pub policy: Policy,
    pub pid: i32,
    pub instance: String,
    pub applied_revision: u64,
    pub applied_hash: String,
    pub failure_id: String,
    pub reason: String,
}

impl Snapshot {
    pub fn state(&self) -> &str {
        if self.status.is_empty() {
            "off"
        } else {
            &self.status
        }
    }
}

/// Policy revision sent to the engine, matching `internal/control/engine.Revision`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EngineRevision {
    #[serde(rename = "n")]
    pub number: u64,
    #[serde(rename = "sha256")]
    pub hash: String,
    pub policy: Policy,
}

pub fn hash_policy(policy: &Policy) -> String {
    let bytes = serde_json::to_vec(policy).expect("policy serializes");
    let digest = Sha256::digest(&bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

/// Engine boundary. Phase 1 uses a test double; Task 8 adds the IPC client.
pub trait Engine: Send + Sync {
    fn snapshot(&self) -> Snapshot;
    fn attach(&self) -> Result<(), ControlError> {
        Ok(())
    }
    fn start(&self, revision: EngineRevision) -> Result<(), ControlError>;
    fn apply(&self, revision: EngineRevision) -> Result<(), ControlError>;
    fn stop(&self) -> Result<(), ControlError>;
    fn fail(&self, message: &str);
    fn restart(&self) -> Result<(), ControlError>;
}

/// Internal settings for the core slice.
pub struct Options {
    pub engine: Arc<dyn Engine>,
    pub store: Store,
    pub version: String,
    pub mode: String,
    pub elevated: bool,
    pub autostart_allowed: bool,
    pub service_mode: bool,
    pub line_id: Option<LineIdSource>,
    pub now_ms: Option<NowMs>,
    pub on_quit: Option<Hook>,
    pub history_zone: Zone,
}

impl Options {
    pub fn new(engine: Arc<dyn Engine>, store: Store) -> Self {
        Self {
            engine,
            store,
            version: "1.3.0".to_string(),
            mode: "standalone".to_string(),
            elevated: false,
            autostart_allowed: false,
            service_mode: false,
            line_id: None,
            now_ms: None,
            on_quit: None,
            history_zone: Zone::Local,
        }
    }
}

pub struct Core {
    pub(crate) version: String,
    pub(crate) mode: String,
    pub(crate) elevated: bool,
    pub(crate) autostart_allowed: bool,
    pub(crate) service_mode: bool,
    pub(crate) line_id: Option<LineIdSource>,
    pub(crate) now_ms: NowMs,
    pub(crate) on_quit: Option<Hook>,
    pub(crate) inner: Mutex<Inner>,
}

pub(crate) struct Inner {
    pub(crate) store: Store,
    pub(crate) engine: Arc<dyn Engine>,
    pub(crate) wanted: bool,
    pub(crate) revision: u64,
    pub(crate) pending_revision: Option<EngineRevision>,
    pub(crate) line_health: HashMap<String, LineHealth>,
    pub(crate) events: Vec<Value>,
    pub(crate) history: HistoryState,
    pub(crate) autostart: Option<bool>,
    pub(crate) update_offer: Option<Value>,
    event_counter: u64,
}

static LINE_COUNTER: AtomicU64 = AtomicU64::new(1);

fn default_now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0)
}

fn default_line_id() -> String {
    format!("{:x}", LINE_COUNTER.fetch_add(1, Ordering::SeqCst))
}

impl Core {
    pub fn new(options: Options) -> Result<Core, ControlError> {
        let Options {
            engine,
            store,
            version,
            mode,
            elevated,
            autostart_allowed,
            service_mode,
            line_id,
            now_ms,
            on_quit,
            history_zone,
        } = options;
        let inner = Inner {
            store,
            engine,
            wanted: false,
            revision: 0,
            pending_revision: None,
            line_health: HashMap::new(),
            events: Vec::new(),
            history: HistoryState::new(history_zone),
            autostart: None,
            update_offer: None,
            event_counter: 0,
        };
        Ok(Core {
            version,
            mode,
            elevated,
            autostart_allowed,
            service_mode,
            line_id: Some(line_id.unwrap_or_else(|| Arc::new(default_line_id))),
            now_ms: now_ms.unwrap_or_else(|| Arc::new(default_now_ms)),
            on_quit,
            inner: Mutex::new(inner),
        })
    }

    pub async fn action(
        &self,
        method: &str,
        path: &str,
        body: Map<String, Value>,
    ) -> Result<Value, ActionError> {
        crate::actions::action(self, method, path, body)
    }

    pub fn action_sync(
        &self,
        method: &str,
        path: &str,
        body: Map<String, Value>,
    ) -> Result<Value, ActionError> {
        crate::actions::action(self, method, path, body)
    }

    pub fn now(&self) -> i64 {
        (self.now_ms)()
    }

    pub fn state(&self) -> Value {
        let inner = self.inner.lock().expect("control state lock");
        crate::state::state_value(self, &inner)
    }

    pub fn trigger_quit(&self) {
        if let Some(hook) = &self.on_quit {
            hook();
        }
    }

    pub fn snapshot(&self) -> Snapshot {
        self.inner
            .lock()
            .expect("control state lock")
            .engine
            .snapshot()
    }
}

impl Inner {
    pub(crate) fn values(&self) -> &Map<String, Value> {
        self.store.values()
    }

    pub(crate) fn lines(&self) -> Vec<Line> {
        normalize_lines(self.values().get("lines"))
    }

    pub(crate) fn pins(&self) -> Pins {
        let ids: HashSet<String> = self.lines().into_iter().map(|line| line.id).collect();
        let parsed = self
            .store
            .raw_values()
            .get("appLines")
            .and_then(|raw| serde_json::from_str::<Pins>(raw).ok())
            .unwrap_or_default();
        let kept: Vec<_> = parsed
            .iter()
            .filter(|pin| !pin.path.is_empty() && ids.contains(&pin.line_id))
            .cloned()
            .collect();
        Pins(kept)
    }

    pub(crate) fn places(&self) -> Vec<AppPlaces> {
        let ids: HashSet<String> = self.lines().into_iter().map(|line| line.id).collect();
        let list: Vec<AppPlaces> = self
            .values()
            .get("appPlaces")
            .cloned()
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default();
        let mut out = Vec::new();
        for app in list {
            if app.path.is_empty() {
                continue;
            }
            let places: Vec<Place> = app
                .places
                .into_iter()
                .filter(|place| ids.contains(&place.line))
                .collect();
            if !places.is_empty() {
                out.push(AppPlaces {
                    path: app.path,
                    places,
                });
            }
        }
        out
    }

    pub(crate) fn blocked_apps(&self) -> Vec<String> {
        match self.values().get("blockedApps") {
            Some(Value::Array(items)) => items
                .iter()
                .filter_map(Value::as_str)
                .filter(|text| !text.is_empty())
                .map(str::to_string)
                .collect(),
            _ => Vec::new(),
        }
    }

    pub(crate) fn limits(&self) -> Vec<RawLimit> {
        self.values()
            .get("appLimits")
            .cloned()
            .and_then(|value| serde_json::from_value(value).ok())
            .unwrap_or_default()
    }

    pub(crate) fn active_limits(&self) -> Vec<RawLimit> {
        self.limits()
            .into_iter()
            .filter(|limit| !limit.off && !limit.path.is_empty())
            .collect()
    }

    pub(crate) fn combine_mode(&self) -> String {
        match self.values().get("combineMode").and_then(Value::as_str) {
            Some("manual") => "manual".to_string(),
            _ => "auto".to_string(),
        }
    }

    pub(crate) fn push_event(&mut self, now: i64, kind: &str, line_id: &str, text: &str) {
        self.event_counter = self.event_counter.wrapping_add(1);
        let event = json!({
            "id": format!("{:x}-{:x}", now, self.event_counter),
            "at": now,
            "kind": kind,
            "lineId": line_id,
            "text": text,
        });
        self.events.push(event);
        if self.events.len() > 20 {
            let excess = self.events.len() - 20;
            self.events.drain(0..excess);
        }
    }

    pub(crate) fn save_changes(&mut self, changes: Map<String, Value>) -> Result<(), ControlError> {
        self.store.update(&changes)?;
        Ok(())
    }

    pub(crate) fn next_line_id(&self, items: &[Line], source: &Option<LineIdSource>) -> String {
        let taken: HashSet<&str> = items.iter().map(|line| line.id.as_str()).collect();
        for _ in 0..10000 {
            let id = match source {
                Some(source) => source(),
                None => default_line_id(),
            };
            if !taken.contains(id.as_str()) {
                return id;
            }
        }
        format!("{:x}", LINE_COUNTER.fetch_add(1, Ordering::SeqCst))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RawLimit {
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub down: i64,
    #[serde(default)]
    pub up: i64,
    #[serde(default)]
    pub off: bool,
}

/// Lines that can share traffic: physical lines that are not strict.
pub(crate) fn sharing_lines(lines: &[Line]) -> Vec<&Line> {
    let mut result = Vec::new();
    let mut first_physical = true;
    for line in lines {
        if line.vpn || line.proxy.is_some() {
            continue;
        }
        if (first_physical && line.weight >= 0.0) || (!first_physical && !line.strict) {
            result.push(line);
        }
        first_physical = false;
    }
    result
}

pub(crate) fn build_policy(inner: &Inner) -> Policy {
    let lines = inner.lines();
    let pins = inner.pins();
    let places = inner.places();
    let blocked_apps = inner.blocked_apps();
    let limits: Vec<PolicyLimit> = inner
        .active_limits()
        .into_iter()
        .map(|limit| PolicyLimit {
            path: limit.path,
            down: limit.down,
            up: limit.up,
            off: false,
        })
        .collect();
    let combine = inner.values().get("combine").and_then(Value::as_bool) == Some(true);
    let mode = inner.combine_mode();
    let sharing = sharing_lines(&lines);
    let shares = if combine && sharing.len() >= 2 {
        let mut weights = Map::new();
        if mode == "manual" {
            for line in &sharing {
                weights.insert(line.id.clone(), json!(line.weight));
            }
        } else {
            for line in &sharing {
                weights.insert(line.id.clone(), json!(1.0));
            }
        }
        let computed = shares_from_weights(
            &sharing
                .iter()
                .map(|line| (*line).clone())
                .collect::<Vec<_>>(),
            &weights,
        );
        Shares(
            computed
                .into_iter()
                .map(|share| Share {
                    id: share.id,
                    value: share.value,
                })
                .collect(),
        )
    } else {
        Shares::default()
    };
    let auto_balance = combine && mode == "auto" && shares.0.len() >= 2;
    let mut lanes = BTreeMap::new();
    for line in &lines {
        lanes.insert(line.id.clone(), line.id.clone());
    }
    let ipv6 = inner.values().get("ipv6").and_then(Value::as_str) != Some("off");
    Policy {
        lines,
        app_lines: pins,
        places,
        blocked_apps,
        limits,
        combine,
        auto_balance,
        shares,
        blocked: Vec::new(),
        lanes,
        ipv6,
    }
}

pub(crate) fn next_revision(inner: &mut Inner, policy: &Policy) -> EngineRevision {
    let snapshot = inner.engine.snapshot();
    let number = inner.revision.max(snapshot.applied_revision) + 1;
    inner.revision = number;
    let revision = EngineRevision {
        number,
        hash: hash_policy(policy),
        policy: policy.clone(),
    };
    inner.pending_revision = Some(revision.clone());
    revision
}

pub(crate) fn apply_policy_locked(inner: &mut Inner) -> Result<(), ControlError> {
    let policy = build_policy(inner);
    let snapshot = inner.engine.snapshot();
    if snapshot.state() == "on"
        && snapshot.applied_revision != 0
        && snapshot.policy == policy
        && inner
            .pending_revision
            .as_ref()
            .is_none_or(|pending| pending.policy == policy)
    {
        return Ok(());
    }
    let revision = next_revision(inner, &policy);
    inner.engine.apply(revision)?;
    Ok(())
}

pub(crate) fn start_routing_locked(inner: &mut Inner) -> Result<(), ControlError> {
    if !inner.wanted {
        return Ok(());
    }
    if inner.engine.snapshot().state() == "on" {
        return Ok(());
    }
    let policy = build_policy(inner);
    let revision = next_revision(inner, &policy);
    inner.engine.start(revision)?;
    Ok(())
}

pub(crate) fn stop_routing_locked(inner: &mut Inner) -> Result<(), ControlError> {
    if inner.engine.snapshot().state() != "off" {
        inner.engine.stop()?;
    }
    Ok(())
}

pub(crate) fn restart_routing_locked(inner: &mut Inner) -> Result<(), ControlError> {
    stop_routing_locked(inner)?;
    if inner.wanted {
        start_routing_locked(inner)?;
    }
    Ok(())
}

pub(crate) fn app_key(path: &str) -> String {
    routex_types::apppath::app_key(path)
}

pub(crate) fn clean_line_label(
    raw: Option<&Value>,
    fallback: &str,
    existing: &[Line],
) -> Result<String, ActionError> {
    let text = match raw {
        Some(Value::String(text)) => text.trim().to_string(),
        None | Some(Value::Null) => String::new(),
        Some(other) => other.as_str().unwrap_or("").trim().to_string(),
    };
    if text.is_empty() {
        return Ok(unique_label(fallback, existing));
    }
    if text.encode_utf16().count() > 40 {
        return Err(ActionError::client(
            "Give the line a name of up to 40 characters.",
        ));
    }
    Ok(text)
}

pub(crate) fn unique_label(base: &str, existing: &[Line]) -> String {
    let labels: HashSet<String> = existing
        .iter()
        .map(|line| line.label.to_lowercase())
        .collect();
    if !labels.contains(&base.to_lowercase()) {
        return base.to_string();
    }
    for index in 2..10000 {
        let candidate = format!("{base} {index}");
        if !labels.contains(&candidate.to_lowercase()) {
            return candidate;
        }
    }
    base.to_string()
}
