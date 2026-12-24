use std::sync::{Arc, Mutex};

use routex_control::auth::Auth;
use routex_control::core::{Engine, EngineRevision, Snapshot};
use routex_control::http::{Assets, router};
use routex_control::{ControlError, Core, Options};
use routex_domain::usage::Zone;
use routex_store::{Options as StoreOptions, Store};
use routex_types::lines::Line;
use serde_json::Map;
use tokio::sync::Notify;

/// Local in-process engine used only for UI development.
struct DevState {
    snapshot: Snapshot,
}

struct DevEngine {
    state: Mutex<DevState>,
}

impl DevEngine {
    fn new() -> Arc<Self> {
        Arc::new(Self {
            state: Mutex::new(DevState {
                snapshot: Snapshot {
                    status: "off".to_string(),
                    ..Snapshot::default()
                },
            }),
        })
    }
}

impl Engine for DevEngine {
    fn snapshot(&self) -> Snapshot {
        self.state.lock().unwrap().snapshot.clone()
    }

    fn start(&self, revision: EngineRevision) -> Result<(), ControlError> {
        let mut state = self.state.lock().unwrap();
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
        if state.snapshot.status == "on" {
            state.snapshot.policy = revision.policy;
            state.snapshot.applied_revision = revision.number;
            state.snapshot.applied_hash = revision.hash;
        }
        Ok(())
    }

    fn stop(&self) -> Result<(), ControlError> {
        let mut state = self.state.lock().unwrap();
        state.snapshot.status = "off".to_string();
        state.snapshot.error = None;
        state.snapshot.started_with = None;
        Ok(())
    }

    fn fail(&self, message: &str) {
        let mut state = self.state.lock().unwrap();
        state.snapshot.status = "error".to_string();
        state.snapshot.error = Some(message.to_string());
    }

    fn restart(&self) -> Result<(), ControlError> {
        self.state.lock().unwrap().snapshot.status = "off".to_string();
        Ok(())
    }
}

fn installed_service(args: &[String]) -> bool {
    args.iter().any(|arg| arg == "--service")
        || std::env::var("ROUTEX_SERVICE")
            .map(|value| value == "1")
            .unwrap_or(false)
}

fn parse_port(args: &[String]) -> u16 {
    let mut port = 47822u16;
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--port" {
            if let Some(value) = args.get(index + 1) {
                port = value.parse().unwrap_or(port);
                index += 1;
            }
        } else if let Some(value) = args[index].strip_prefix("--port=") {
            port = value.parse().unwrap_or(port);
        }
        index += 1;
    }
    port
}

fn parse_settings_path(args: &[String]) -> std::path::PathBuf {
    let mut index = 0;
    while index < args.len() {
        if args[index] == "--settings" {
            if let Some(value) = args.get(index + 1) {
                return std::path::PathBuf::from(value);
            }
        } else if let Some(value) = args[index].strip_prefix("--settings=") {
            return std::path::PathBuf::from(value);
        }
        index += 1;
    }
    std::env::temp_dir()
        .join("routex-dev")
        .join("settings.json")
}

fn seed_dev_store(store: &mut Store) {
    if !store.values()["lines"]
        .as_array()
        .is_some_and(|lines| lines.is_empty())
    {
        return;
    }
    let line = Line {
        id: "1".to_string(),
        alias: "Ethernet".to_string(),
        guid: None,
        label: "Main line".to_string(),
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
    };
    let mut changes = Map::new();
    changes.insert(
        "lines".to_string(),
        serde_json::to_value(vec![line]).unwrap(),
    );
    let _ = store.update(&changes);
}

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let dev_no_auth = args.iter().any(|arg| arg == "--dev-no-auth");
    if dev_no_auth && installed_service(&args) {
        eprintln!("--dev-no-auth cannot be used by an installed RouteX service");
        std::process::exit(2);
    }
    let port = parse_port(&args);
    let path = parse_settings_path(&args);
    if let Some(parent) = path.parent() {
        let _ = std::fs::create_dir_all(parent);
    }
    let mut store = match Store::open(&path, StoreOptions::default()) {
        Ok(loaded) => loaded.store,
        Err(err) => {
            eprintln!("cannot open settings at {}: {err}", path.display());
            std::process::exit(1);
        }
    };
    seed_dev_store(&mut store);

    let shutdown = Arc::new(Notify::new());
    let mut options = Options::new(DevEngine::new(), store);
    options.mode = "standalone".to_string();
    options.history_zone = Zone::Local;
    let hook_shutdown = shutdown.clone();
    options.on_quit = Some(Arc::new(move || {
        hook_shutdown.notify_one();
    }));
    let core = match Core::new(options) {
        Ok(core) => Arc::new(core),
        Err(err) => {
            eprintln!("cannot start control core: {err}");
            std::process::exit(1);
        }
    };
    let (auth, display_token) = if dev_no_auth {
        (Auth::open(), "dev".to_string())
    } else {
        let token = Auth::generate_token();
        (Auth::token(token.clone()), token)
    };
    let app = router(core, Assets::embedded(), auth);
    let address = format!("127.0.0.1:{port}");
    let listener = match tokio::net::TcpListener::bind(&address).await {
        Ok(listener) => listener,
        Err(err) => {
            eprintln!("cannot listen on {address}: {err}");
            std::process::exit(1);
        }
    };
    println!("RouteX dev server: http://{address}/#token={display_token}");
    println!("State dir: {}", path.display());
    let shutdown_signal = shutdown.clone();
    let server = axum::serve(listener, app).with_graceful_shutdown(async move {
        tokio::select! {
            _ = shutdown_signal.notified() => {}
            _ = tokio::signal::ctrl_c() => {}
        }
    });
    if let Err(err) = server.await {
        eprintln!("server stopped: {err}");
        std::process::exit(1);
    }
}
