use std::collections::{BTreeMap, HashSet};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use routex_domain::limits::{AppLimit, MIN_APP_LIMIT};
use routex_domain::places::Place;
use routex_domain::policy::{Config, Policy, PolicyLine, ProxyLine, Revision};
use routex_protocol::{ProxyCredential, ProxyTestSpec, Reply, Request, RpcClient, Selector};
use routex_types::apppath::{Rules, normalize};
use serde_json::Value;

use crate::core::{Engine, EngineRevision, Snapshot};
use crate::error::ControlError;

pub type Dialer = Arc<
    dyn Fn() -> Result<(Box<dyn Read + Send>, Box<dyn Write + Send>), ControlError> + Send + Sync,
>;

struct RemoteState {
    snapshot: Snapshot,
    instance: String,
    epoch: u64,
    last_revision: Option<EngineRevision>,
}

/// Engine boundary over the private newline-framed engine protocol.
pub struct RemoteEngine {
    dialer: Dialer,
    rpc: Mutex<Option<Arc<RpcClient>>>,
    state: Mutex<RemoteState>,
    expected_version: Option<String>,
}

impl RemoteEngine {
    pub fn new(dialer: Dialer) -> Arc<Self> {
        Self::new_with_version(dialer, None)
    }

    pub fn new_with_version(dialer: Dialer, expected_version: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            dialer,
            rpc: Mutex::new(None),
            state: Mutex::new(RemoteState {
                snapshot: Snapshot::default(),
                instance: String::new(),
                epoch: 0,
                last_revision: None,
            }),
            expected_version,
        })
    }

    pub fn from_parts(reader: Box<dyn Read + Send>, writer: Box<dyn Write + Send>) -> Arc<Self> {
        let parts = Mutex::new(Some((reader, writer)));
        let dialer: Dialer = Arc::new(move || {
            parts
                .lock()
                .map_err(|_| ControlError::message("remote stream lock"))?
                .take()
                .ok_or_else(|| ControlError::message("remote stream already used"))
        });
        Self::new(dialer)
    }

    pub fn connect_tcp(address: impl Into<String>) -> Arc<Self> {
        let address = address.into();
        let dialer: Dialer = Arc::new(move || {
            let stream = TcpStream::connect(&address)
                .map_err(|err| ControlError::Engine(format!("engine connect failed: {err}")))?;
            let reader = stream
                .try_clone()
                .map_err(|err| ControlError::Engine(format!("engine connect failed: {err}")))?;
            Ok((Box::new(reader), Box::new(stream)))
        });
        Self::new(dialer)
    }

    fn lock_rpc(&self) -> Result<std::sync::MutexGuard<'_, Option<Arc<RpcClient>>>, ControlError> {
        self.rpc
            .lock()
            .map_err(|_| ControlError::message("remote engine lock"))
    }

    fn lock_state(&self) -> Result<std::sync::MutexGuard<'_, RemoteState>, ControlError> {
        self.state
            .lock()
            .map_err(|_| ControlError::message("remote engine state lock"))
    }

    /// Connects, performs the hello/version and attach handshake, and stores
    /// the returned instance and epoch. Calling it again while attached is a
    /// no-op.
    pub fn attach_remote(&self) -> Result<(), ControlError> {
        if self.lock_rpc()?.is_some() {
            return Ok(());
        }
        let (reader, writer) = (self.dialer)()?;
        let rpc = RpcClient::new(reader, writer, None);
        let mut hello = Request {
            method: "hello".to_string(),
            ..Default::default()
        };
        let reply = rpc
            .call_with_timeout(&mut hello, Duration::from_secs(25))
            .map_err(|err| ControlError::Engine(err.to_string()))?;
        let result = &reply.result;
        let version = result.get("version").and_then(Value::as_str).unwrap_or("");
        if let Some(expected) = &self.expected_version
            && version != expected
        {
            return Err(ControlError::Engine(format!(
                "engine version {version:?} is incompatible with Control {expected:?}"
            )));
        }
        let instance = result
            .get("engineInstanceId")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if instance.is_empty() {
            return Err(ControlError::Engine(
                "engine returned no instance id".to_string(),
            ));
        }
        let status_value = result.get("status").cloned().unwrap_or(Value::Null);
        let mut snapshot = snapshot_from_status(&status_value, &instance);
        snapshot.instance = instance.clone();

        let mut attach = Request {
            method: "attach".to_string(),
            engine_instance_id: instance.clone(),
            epoch: 0,
            ..Default::default()
        };
        let reply = rpc
            .call_with_timeout(&mut attach, Duration::from_secs(25))
            .map_err(|err| ControlError::Engine(err.to_string()))?;
        let epoch = reply
            .result
            .get("epoch")
            .and_then(Value::as_u64)
            .unwrap_or(0);
        if epoch == 0 {
            return Err(ControlError::Engine(
                "engine returned a zero epoch".to_string(),
            ));
        }
        {
            let mut slot = self.lock_rpc()?;
            *slot = Some(rpc);
        }
        let mut state = self.lock_state()?;
        state.instance = instance;
        state.epoch = epoch;
        state.snapshot = snapshot;
        Ok(())
    }

    fn attached(&self) -> Result<(Arc<RpcClient>, String, u64), ControlError> {
        let rpc = self.lock_rpc()?.clone();
        let Some(rpc) = rpc else {
            return Err(ControlError::Engine(
                "engine service is not attached".to_string(),
            ));
        };
        let state = self.lock_state()?;
        Ok((rpc, state.instance.clone(), state.epoch))
    }

    fn call(&self, method: &str, fill: impl FnOnce(&mut Request)) -> Result<Value, ControlError> {
        let (rpc, instance, epoch) = self.attached()?;
        let mut request = Request {
            method: method.to_string(),
            engine_instance_id: instance,
            epoch,
            ..Default::default()
        };
        fill(&mut request);
        let reply: Reply = rpc
            .call_with_timeout(&mut request, Duration::from_secs(25))
            .map_err(|err| ControlError::Engine(err.to_string()))?;
        Ok(reply.result)
    }

    fn ensure_started_revision(&self, revision: &EngineRevision) -> Result<(), ControlError> {
        let native = protocol_revision(revision)?;
        let (rpc, instance, epoch) = self.attached()?;
        let running = self.snapshot().state() == "on";
        let method = if running { "apply" } else { "start" };
        let mut request = Request {
            method: method.to_string(),
            engine_instance_id: instance.clone(),
            epoch,
            revision: Some(native.clone()),
            ..Default::default()
        };
        let reply = rpc
            .call_with_timeout(&mut request, Duration::from_secs(25))
            .map_err(|err| ControlError::Engine(err.to_string()))?;
        let acked_number = reply.result.get("n").and_then(Value::as_u64).unwrap_or(0);
        let acked_hash = reply
            .result
            .get("hash")
            .and_then(Value::as_str)
            .unwrap_or("");
        if acked_number != native.number || acked_hash != native.hash {
            return Err(ControlError::Engine(
                "engine acknowledged a different revision".to_string(),
            ));
        }
        let mut state = self.lock_state()?;
        state.snapshot.status = "on".to_string();
        state.snapshot.error = None;
        state.snapshot.instance = instance;
        state.snapshot.policy = revision.policy.clone();
        state.snapshot.started_with = Some(revision.policy.clone());
        state.snapshot.applied_revision = acked_number;
        state.snapshot.applied_hash = acked_hash.to_string();
        state.last_revision = Some(revision.clone());
        Ok(())
    }

    pub fn close_flows(
        &self,
        op_id: &str,
        selector: Selector,
        started_before: u64,
    ) -> Result<Value, ControlError> {
        self.call("closeFlows", |request| {
            request.op_id = op_id.to_string();
            request.selector = selector;
            request.started_before = started_before;
        })
    }

    pub fn ack_totals(&self, op_id: &str, receipt: &str) -> Result<Value, ControlError> {
        self.call("ackTotals", |request| {
            request.op_id = op_id.to_string();
            request.receipt = receipt.to_string();
        })
    }

    pub fn set_proxy_credentials(
        &self,
        credentials: BTreeMap<String, ProxyCredential>,
    ) -> Result<Value, ControlError> {
        self.call("setProxyCredentials", |request| {
            request.credentials = credentials;
        })
    }

    pub fn test_proxy(&self, op_id: &str, listen: &str) -> Result<Value, ControlError> {
        self.call("testProxy", |request| {
            request.op_id = op_id.to_string();
            request.listen = listen.to_string();
        })
    }

    pub fn test_fault(&self, op_id: &str, fault: Value) -> Result<Value, ControlError> {
        self.call("testFault", |request| {
            request.op_id = op_id.to_string();
            request.fault = Some(fault);
        })
    }

    pub fn test_proxy_line(&self, proxy_test: ProxyTestSpec) -> Result<Value, ControlError> {
        self.call("testProxyLine", |request| {
            request.proxy_test = Some(proxy_test);
        })
    }

    pub fn renew(&self) -> Result<Value, ControlError> {
        self.call("renew", |_| {})
    }

    pub fn version(&self) -> Result<Value, ControlError> {
        self.call("version", |_| {})
    }

    pub fn status(&self) -> Result<Value, ControlError> {
        let result = self.call("status", |_| {})?;
        let mut state = self.lock_state()?;
        let parsed = snapshot_from_status(&result, &state.instance);
        state.snapshot.status = parsed.status;
        state.snapshot.error = parsed.error;
        state.snapshot.pid = parsed.pid;
        state.snapshot.applied_revision = parsed.applied_revision;
        state.snapshot.applied_hash = parsed.applied_hash;
        if !parsed.instance.is_empty() {
            state.snapshot.instance = parsed.instance;
        }
        Ok(result)
    }

    pub fn flows(&self, cursor: &str, all: bool) -> Result<Value, ControlError> {
        self.call("flows", |request| {
            request.cursor = cursor.to_string();
            request.all = all;
        })
    }

    pub fn totals(&self, cursor: &str) -> Result<Value, ControlError> {
        self.call("totals", |request| {
            request.cursor = cursor.to_string();
        })
    }

    pub fn stats(&self) -> Result<Value, ControlError> {
        self.call("stats", |_| {})
    }

    pub fn predict(&self, app: &str) -> Result<Value, ControlError> {
        self.call("predict", |request| {
            request.app = app.to_string();
        })
    }
}

impl Engine for RemoteEngine {
    fn snapshot(&self) -> Snapshot {
        self.lock_state()
            .map(|state| state.snapshot.clone())
            .unwrap_or_default()
    }

    fn attach(&self) -> Result<(), ControlError> {
        self.attach_remote()
    }

    fn start(&self, revision: EngineRevision) -> Result<(), ControlError> {
        self.attach_remote()?;
        self.ensure_started_revision(&revision)
    }

    fn apply(&self, revision: EngineRevision) -> Result<(), ControlError> {
        let status = self.snapshot().state().to_string();
        if status != "on" {
            // A policy may be edited while routing is off; start sends the
            // complete record later, matching Remote.Apply in Go.
            return Ok(());
        }
        self.ensure_started_revision(&revision)
    }

    fn stop(&self) -> Result<(), ControlError> {
        let rpc = self.lock_rpc()?.clone();
        let Some(rpc) = rpc else {
            return Ok(());
        };
        let (instance, epoch) = {
            let state = self.lock_state()?;
            (state.instance.clone(), state.epoch)
        };
        let mut request = Request {
            method: "stop".to_string(),
            engine_instance_id: instance,
            epoch,
            ..Default::default()
        };
        let reply = rpc
            .call_with_timeout(&mut request, Duration::from_secs(25))
            .map_err(|err| ControlError::Engine(err.to_string()))?;
        if reply.result.as_bool() != Some(true) {
            return Err(ControlError::Engine(
                "engine did not acknowledge stop".to_string(),
            ));
        }
        let mut state = self.lock_state()?;
        state.snapshot.status = "off".to_string();
        state.snapshot.error = None;
        state.snapshot.started_with = None;
        Ok(())
    }

    fn fail(&self, message: &str) {
        if let Ok(mut state) = self.lock_state() {
            state.snapshot.status = "error".to_string();
            state.snapshot.error = Some(message.to_string());
        }
    }

    fn restart(&self) -> Result<(), ControlError> {
        self.stop()?;
        let revision = self.lock_state()?.last_revision.clone();
        if let Some(revision) = revision {
            self.ensure_started_revision(&revision)?;
        }
        Ok(())
    }
}

fn snapshot_from_status(status: &Value, fallback_instance: &str) -> Snapshot {
    let mut snapshot = Snapshot::default();
    let state = status
        .get("status")
        .and_then(Value::as_str)
        .unwrap_or("off");
    snapshot.status = if state.is_empty() {
        "off".to_string()
    } else {
        state.to_string()
    };
    snapshot.error = status
        .get("lastError")
        .and_then(Value::as_str)
        .filter(|message| !message.is_empty())
        .map(str::to_string);
    snapshot.pid = status.get("pid").and_then(Value::as_i64).unwrap_or(0) as i32;
    snapshot.instance = status
        .get("engineInstanceId")
        .and_then(Value::as_str)
        .filter(|instance| !instance.is_empty())
        .unwrap_or(fallback_instance)
        .to_string();
    if let Some(applied) = status
        .get("appliedRevision")
        .filter(|value| !value.is_null())
    {
        snapshot.applied_revision = applied.get("n").and_then(Value::as_u64).unwrap_or(0);
        snapshot.applied_hash = applied
            .get("hash")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
    }
    snapshot
}

fn app_rules() -> Rules {
    if cfg!(windows) {
        Rules::Windows
    } else {
        Rules::Linux
    }
}

fn identity(path: &str) -> Option<String> {
    if path.is_empty() {
        return None;
    }
    let id = normalize(path, app_rules());
    if id.is_empty() || id.len() > 512 {
        None
    } else {
        Some(id)
    }
}

fn protocol_revision(revision: &EngineRevision) -> Result<Revision, ControlError> {
    let config = config_from_policy(&revision.policy)?;
    let hash = routex_domain::policy::hash(&config);
    Ok(Revision {
        number: revision.number,
        hash,
        config,
    })
}

fn config_from_policy(policy: &Policy) -> Result<Config, ControlError> {
    let mut config = Config {
        lines: Vec::new(),
        app_lines: BTreeMap::new(),
        places: BTreeMap::new(),
        blocked_apps: Vec::new(),
        app_limits: BTreeMap::new(),
        combine: policy.combine,
        auto_balance: policy.auto_balance,
        shares: BTreeMap::new(),
        lanes: BTreeMap::new(),
        blocked: Vec::new(),
        ipv6: policy.ipv6,
    };
    let mut known: HashSet<String> = HashSet::new();
    let mut non_proxy: HashSet<String> = HashSet::new();
    let mut main_carrier = String::new();
    let mut fallback_carrier = String::new();
    for line in &policy.lines {
        if line.proxy.is_none() && !line.id.is_empty() {
            non_proxy.insert(line.id.clone());
            if fallback_carrier.is_empty() {
                fallback_carrier = line.id.clone();
            }
            if !line.vpn && main_carrier.is_empty() {
                main_carrier = line.id.clone();
            }
        }
    }
    if main_carrier.is_empty() {
        main_carrier = fallback_carrier;
    }
    if main_carrier.is_empty() {
        main_carrier = "local".to_string();
    }
    for line in &policy.lines {
        if line.id.is_empty() {
            return Err(ControlError::message(format!(
                "line {:?} has no id",
                line.id
            )));
        }
        if let Some(proxy) = &line.proxy {
            let mut carrier = proxy.carrier.clone();
            if carrier.is_empty()
                || carrier == "main"
                || (carrier != "local" && !non_proxy.contains(&carrier))
            {
                carrier = main_carrier.clone();
            }
            known.insert(line.id.clone());
            config.lines.push(PolicyLine {
                id: line.id.clone(),
                interface: String::new(),
                addresses: None,
                vpn: false,
                proxy: Some(ProxyLine {
                    protocol: proxy.protocol.clone(),
                    server: proxy.server.clone(),
                    server_name: proxy.server_name.clone(),
                    carrier,
                    udp: proxy.udp,
                    credentials_ref: proxy.credentials_ref.clone(),
                    credentials_rev: proxy.credentials_rev,
                }),
            });
            continue;
        }
        if line.alias.is_empty() {
            return Err(ControlError::message(format!(
                "line {:?} has no interface alias",
                line.id
            )));
        }
        known.insert(line.id.clone());
        config.lines.push(PolicyLine {
            id: line.id.clone(),
            interface: line.alias.clone(),
            addresses: None,
            vpn: line.vpn,
            proxy: None,
        });
    }
    for pin in policy.app_lines.iter() {
        if pin.path.is_empty() || !known.contains(&pin.line_id) {
            continue;
        }
        if let Some(id) = identity(&pin.path) {
            config.app_lines.insert(id, pin.line_id.clone());
        }
    }
    let mut total_places = 0usize;
    for app in &policy.places {
        let Some(id) = identity(&app.path) else {
            continue;
        };
        let mut kept: Vec<Place> = Vec::new();
        for place in &app.places {
            if !known.contains(&place.line) {
                continue;
            }
            let mut where_only = place.clone();
            where_only.line.clear();
            let duplicate = kept.iter().any(|existing| {
                let mut existing_only = existing.clone();
                existing_only.line.clear();
                existing_only == where_only
            });
            if duplicate || kept.len() >= 50 {
                continue;
            }
            kept.push(place.clone());
        }
        if kept.is_empty() || total_places + kept.len() > 200 {
            continue;
        }
        total_places += kept.len();
        config.places.insert(id.clone(), kept);
    }
    let mut cut_seen = HashSet::new();
    for path in &policy.blocked_apps {
        if let Some(id) = identity(path)
            && cut_seen.insert(id.clone())
        {
            config.blocked_apps.push(id);
        }
    }
    for limit in &policy.limits {
        let Some(id) = identity(&limit.path) else {
            continue;
        };
        let valid = |rate: i64| if rate < MIN_APP_LIMIT { 0 } else { rate };
        let ack = AppLimit {
            down: valid(limit.down),
            up: valid(limit.up),
        };
        if ack.down == 0 && ack.up == 0 {
            continue;
        }
        config.app_limits.insert(id, ack);
    }
    let blocked_lines: HashSet<String> = policy
        .blocked
        .iter()
        .filter(|id| known.contains(*id))
        .cloned()
        .collect();
    for id in &policy.blocked {
        if known.contains(id) && !config.blocked.contains(id) {
            config.blocked.push(id.clone());
        }
    }
    for share in &policy.shares.0 {
        if known.contains(&share.id)
            && !blocked_lines.contains(&share.id)
            && share.value > 0.0
            && share.value.is_finite()
        {
            config
                .shares
                .insert(share.id.clone(), (share.value * 1_000_000.0).round() as u64);
        }
    }
    for (lane, target) in &policy.lanes {
        if known.contains(lane) && known.contains(target) {
            config.lanes.insert(lane.clone(), target.clone());
        }
    }
    Ok(config)
}

impl From<routex_protocol::ProtocolError> for ControlError {
    fn from(err: routex_protocol::ProtocolError) -> Self {
        Self::Engine(err.to_string())
    }
}
