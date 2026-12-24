mod common;

use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::Duration;

use common::{core_with_remote, line, seeded_store};
use routex_control::ControlError;
use routex_control::core::Engine;
use routex_control::remote::{Dialer, RemoteEngine};
use routex_protocol::{
    ProxyCredential, ProxyTestLine, ProxyTestSpec, Reply, Request, Selector, decode_request,
    encode_reply,
};
use routex_types::apppath::{Rules, normalize};
use serde_json::{Value, json};

struct FakeServer {
    address: String,
    requests: Arc<Mutex<Vec<Request>>>,
    handle: Option<JoinHandle<()>>,
}

impl FakeServer {
    fn start(attach_error: bool) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("127.0.0.1:{}", listener.local_addr().unwrap().port());
        let requests = Arc::new(Mutex::new(Vec::new()));
        let recorded = requests.clone();
        let handle = std::thread::spawn(move || {
            let (stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_millis(500)))
                .unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut writer = stream;
            let mut status = "off";
            let mut applied: Option<Value> = None;
            loop {
                let mut line = Vec::new();
                match reader.read_until(b'\n', &mut line) {
                    Ok(0) => break,
                    Ok(_) => {}
                    Err(_) => break,
                }
                if line.iter().all(|byte| byte.is_ascii_whitespace()) {
                    continue;
                }
                let request = match decode_request(&line) {
                    Ok(request) => request,
                    Err(_) => break,
                };
                recorded.lock().unwrap().push(request.clone());
                let mut result = Value::Null;
                let mut error = String::new();
                match request.method.as_str() {
                    "hello" => {
                        result = json!({
                            "version": "1.3.0",
                            "engineInstanceId": "inst-1",
                            "epoch": 0,
                            "capabilities": ["tcp", "udp-nat", "revisions", "snapshots", "lease", "status", "paged-totals", "totals-ack"],
                            "status": {
                                "engineInstanceId": "inst-1",
                                "pid": 99,
                                "status": "off",
                                "startedAt": "2026-12-24T00:00:00Z",
                                "appliedRevision": null,
                            },
                        });
                    }
                    "attach" => {
                        if attach_error {
                            error = "attach refused".to_string();
                        } else if request.engine_instance_id == "inst-1" && request.epoch == 0 {
                            result = json!({ "epoch": 5, "leaseSeconds": 30 });
                        } else {
                            error = "attach refused".to_string();
                        }
                    }
                    "start" | "apply" => {
                        if let Some(revision) = &request.revision {
                            applied = Some(json!({
                                "n": revision.number,
                                "hash": revision.hash,
                                "point": revision.number + 100,
                            }));
                            status = "on";
                            result = applied.clone().unwrap();
                        } else {
                            error = "revision required".to_string();
                        }
                    }
                    "stop" => {
                        status = "off";
                        applied = None;
                        result = json!(true);
                    }
                    "closeFlows" => result = json!({ "closed": 2, "failed": 1, "gone": 3 }),
                    "ackTotals" => result = json!({ "apps": 1, "lines": 2 }),
                    "setProxyCredentials" => result = json!(true),
                    "testProxy" => result = json!({ "ok": true }),
                    "testFault" => result = json!({ "fault": "accepted" }),
                    "testProxyLine" => result = json!({ "ok": true, "latencyMs": 12.5 }),
                    "renew" => result = json!(true),
                    "version" => result = json!("1.3.0"),
                    "status" => {
                        result = json!({
                            "engineInstanceId": "inst-1",
                            "pid": 99,
                            "status": status,
                            "startedAt": "2026-12-24T00:00:00Z",
                            "appliedRevision": applied,
                        });
                    }
                    "flows" => {
                        let count = if request.cursor == "large" { 250 } else { 1 };
                        let flows: Vec<Value> = (0..count)
                            .map(|index| json!({ "id": index + 1, "line": "A", "app": { "path": "c:\\apps\\game.exe" } }))
                            .collect();
                        result = json!({
                            "flows": flows,
                            "cursor": "next",
                            "counted": { "flows": count, "udp": 0, "handshakes": 0 },
                        });
                    }
                    "totals" => {
                        result = json!({
                            "apps": { "game.exe": { "up": 1, "down": 2 } },
                            "lines": { "A": { "up": 3, "down": 4 } },
                            "cursor": "",
                            "receipt": "receipt-1",
                            "count": 1,
                            "engineInstanceId": "inst-1",
                        });
                    }
                    "stats" => result = json!({ "engine": { "flows": 1 }, "eventsDropped": 0 }),
                    "predict" => {
                        result = json!({ "line": "A", "distribution": { "A": 0.5, "B": 0.5 } })
                    }
                    _ => error = format!("unknown method {:?}", request.method),
                }
                let reply = Reply {
                    id: request.id.clone(),
                    result,
                    error,
                };
                let frame = encode_reply(&reply).unwrap();
                if writer.write_all(&frame).is_err() {
                    break;
                }
                let _ = writer.flush();
                if request.method == "stop" {
                    break;
                }
            }
        });
        Self {
            address,
            requests,
            handle: Some(handle),
        }
    }

    fn dialer(&self) -> Dialer {
        let address = self.address.clone();
        Arc::new(move || {
            let stream = TcpStream::connect(&address)
                .map_err(|err| ControlError::Engine(format!("connect failed: {err}")))?;
            let reader = stream
                .try_clone()
                .map_err(|err| ControlError::Engine(format!("connect failed: {err}")))?;
            Ok((Box::new(reader), Box::new(stream)))
        })
    }

    fn methods(&self) -> Vec<String> {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .map(|request| request.method.clone())
            .collect()
    }

    fn request(&self, method: &str) -> Request {
        self.requests
            .lock()
            .unwrap()
            .iter()
            .find(|request| request.method == method)
            .cloned()
            .unwrap_or_else(|| panic!("missing recorded method {method}"))
    }

    fn join(&mut self) {
        if let Some(handle) = self.handle.take() {
            handle.join().unwrap();
        }
    }
}

fn expected_key(path: &str) -> String {
    let rules = if cfg!(windows) {
        Rules::Windows
    } else {
        Rules::Linux
    };
    normalize(path, rules)
}

#[tokio::test]
async fn control_vertical_slice_uses_remote_engine_calls() {
    let mut server = FakeServer::start(false);
    let remote = RemoteEngine::new_with_version(server.dialer(), Some("1.3.0".to_string()));
    let engine: Arc<dyn Engine> = remote.clone();
    let store = seeded_store(vec![line("a1", "Ethernet", "Main line")]);
    let core = core_with_remote(engine, store);

    let state = core
        .action("GET", "/api/state", Default::default())
        .await
        .unwrap();
    assert_eq!(state["routing"]["status"], "off");
    assert!(server.requests.lock().unwrap().is_empty());

    let state = core
        .action("POST", "/api/routing", common::body(json!({ "on": true })))
        .await
        .unwrap();
    assert_eq!(state["routing"]["status"], "on");
    assert_eq!(state["routing"]["wanted"], true);
    assert_eq!(server.methods(), vec!["hello", "attach", "start"]);
    let start = server.request("start");
    assert_eq!(start.engine_instance_id, "inst-1");
    assert_eq!(start.epoch, 5);
    let revision = start.revision.as_ref().unwrap();
    assert_eq!(revision.number, 1);
    assert_eq!(revision.config.lines.len(), 1);
    assert_eq!(revision.config.lines[0].id, "a1");
    assert_eq!(revision.config.lines[0].interface, "Ethernet");
    assert_eq!(
        revision.config.lanes.get("a1").map(String::as_str),
        Some("a1")
    );
    assert!(!revision.config.combine);
    let snapshot = remote.snapshot();
    assert_eq!(snapshot.state(), "on");
    assert_eq!(snapshot.applied_revision, 1);
    assert_eq!(snapshot.applied_hash, revision.hash);

    let target = "C:\\Apps\\Game.exe";
    let state = core
        .action(
            "POST",
            "/api/app-line",
            common::body(json!({ "path": target, "line": "a1" })),
        )
        .await
        .unwrap();
    assert_eq!(state["routing"]["status"], "on");
    assert_eq!(server.methods(), vec!["hello", "attach", "start", "apply"]);
    let apply = server.request("apply");
    assert_eq!(apply.engine_instance_id, "inst-1");
    assert_eq!(apply.epoch, 5);
    let revision = apply.revision.as_ref().unwrap();
    assert_eq!(revision.number, 2);
    assert_eq!(
        revision
            .config
            .app_lines
            .get(&expected_key(target))
            .map(String::as_str),
        Some("a1")
    );

    let state = core
        .action("POST", "/api/routing", common::body(json!({ "on": false })))
        .await
        .unwrap();
    assert_eq!(state["routing"]["status"], "off");
    assert_eq!(
        server.methods(),
        vec!["hello", "attach", "start", "apply", "stop"]
    );
    let stop = server.request("stop");
    assert_eq!(stop.engine_instance_id, "inst-1");
    assert_eq!(stop.epoch, 5);
    assert_eq!(remote.snapshot().state(), "off");
    server.join();
}

#[tokio::test]
async fn policy_edit_while_off_sends_nothing_until_routing_starts() {
    let mut server = FakeServer::start(false);
    let remote = RemoteEngine::new_with_version(server.dialer(), Some("1.3.0".to_string()));
    let engine: Arc<dyn Engine> = remote.clone();
    let core = core_with_remote(
        engine,
        seeded_store(vec![line("a1", "Ethernet", "Main line")]),
    );

    let state = core
        .action(
            "POST",
            "/api/lines/add",
            common::body(json!({ "alias": "Wi-Fi", "label": "Wi-Fi" })),
        )
        .await
        .unwrap();
    assert_eq!(state["lines"].as_array().unwrap().len(), 2);
    assert!(server.requests.lock().unwrap().is_empty());

    let state = core
        .action("POST", "/api/routing", common::body(json!({ "on": true })))
        .await
        .unwrap();
    assert_eq!(state["routing"]["status"], "on");
    assert_eq!(server.methods(), vec!["hello", "attach", "start"]);
    let start = server.request("start");
    let revision = start.revision.unwrap();
    assert_eq!(revision.config.lines.len(), 2);
    assert_eq!(revision.config.lines[1].alias_interface(), Some("Wi-Fi"));
    assert_eq!(revision.config.lanes.len(), 2);

    core.action("POST", "/api/routing", common::body(json!({ "on": false })))
        .await
        .unwrap();
    server.join();
}

trait LineInterface {
    fn alias_interface(&self) -> Option<&str>;
}

impl LineInterface for routex_domain::policy::PolicyLine {
    fn alias_interface(&self) -> Option<&str> {
        if self.interface.is_empty() {
            None
        } else {
            Some(self.interface.as_str())
        }
    }
}

#[tokio::test]
async fn attach_rejects_incompatible_engine_version() {
    let server = FakeServer::start(false);
    let remote = RemoteEngine::new_with_version(server.dialer(), Some("9.9.9".to_string()));
    let err = Engine::attach(&*remote).unwrap_err();
    assert!(err.to_string().contains("engine version"));
    assert!(err.to_string().contains("incompatible"));
    assert_eq!(server.methods(), vec!["hello"]);
}

#[tokio::test]
async fn attach_error_reply_is_reported_as_ipc_error() {
    let server = FakeServer::start(true);
    let remote = RemoteEngine::new_with_version(server.dialer(), Some("1.3.0".to_string()));
    let err = Engine::attach(&*remote).unwrap_err();
    assert!(err.to_string().contains("IPC: attach refused"), "{err}");
    assert_eq!(server.methods(), vec!["hello", "attach"]);
}

#[test]
fn remote_methods_send_expected_parameters_and_return_results() {
    let mut server = FakeServer::start(false);
    let remote = RemoteEngine::new_with_version(server.dialer(), Some("1.3.0".to_string()));
    Engine::attach(&*remote).unwrap();
    let snapshot = remote.snapshot();
    assert_eq!(snapshot.state(), "off");
    assert_eq!(snapshot.instance, "inst-1");
    assert_eq!(snapshot.pid, 99);

    assert_eq!(remote.version().unwrap(), json!("1.3.0"));
    assert_eq!(remote.renew().unwrap(), json!(true));
    let status = remote.status().unwrap();
    assert_eq!(status["status"], "off");
    assert_eq!(status["engineInstanceId"], "inst-1");

    let flows = remote.flows("", false).unwrap();
    assert_eq!(flows["flows"].as_array().unwrap().len(), 1);
    let large = remote.flows("large", true).unwrap();
    assert_eq!(large["flows"].as_array().unwrap().len(), 250);

    let totals = remote.totals("cursor-1").unwrap();
    assert_eq!(totals["receipt"], "receipt-1");
    assert_eq!(remote.stats().unwrap()["eventsDropped"], 0);
    assert_eq!(remote.predict("c:\\apps\\game.exe").unwrap()["line"], "A");

    let selector = Selector {
        line: "A".to_string(),
        source: String::new(),
        ..Selector::default()
    };
    let closed = remote.close_flows("op-1", selector.clone(), 9).unwrap();
    assert_eq!(closed, json!({ "closed": 2, "failed": 1, "gone": 3 }));

    assert_eq!(
        remote.ack_totals("ack-1", "receipt-1").unwrap(),
        json!({ "apps": 1, "lines": 2 })
    );

    let mut credentials = BTreeMap::new();
    credentials.insert(
        "proxy-A".to_string(),
        ProxyCredential {
            username: "user".to_string(),
            password: "pass".to_string(),
        },
    );
    assert_eq!(
        remote.set_proxy_credentials(credentials).unwrap(),
        json!(true)
    );
    assert_eq!(
        remote.test_proxy("tp-1", "127.0.0.1:0").unwrap(),
        json!({ "ok": true })
    );
    assert_eq!(
        remote
            .test_fault("tf-1", json!({ "kind": "crash" }))
            .unwrap(),
        json!({ "fault": "accepted" })
    );

    let proxy_test = ProxyTestSpec {
        line: ProxyTestLine {
            protocol: "socks5".to_string(),
            server: "127.0.0.1:1080".to_string(),
            carrier: "local".to_string(),
            ..ProxyTestLine::default()
        },
        username: "user".to_string(),
        password: "pass".to_string(),
        target: "example.com:443".to_string(),
    };
    assert_eq!(
        remote.test_proxy_line(proxy_test.clone()).unwrap()["ok"],
        true
    );

    assert_eq!(remote.stop().unwrap(), ());
    let stop_methods = server.methods();
    assert_eq!(stop_methods[0], "hello");
    assert_eq!(stop_methods[1], "attach");
    for request in server.requests.lock().unwrap().iter().skip(2) {
        assert_eq!(request.engine_instance_id, "inst-1");
        assert_eq!(request.epoch, 5);
        assert!(!request.id.is_empty());
    }
    assert_eq!(server.request("flows").cursor, "");
    assert!(!server.request("flows").all);
    let flows_requests: Vec<Request> = server
        .requests
        .lock()
        .unwrap()
        .iter()
        .filter(|request| request.method == "flows")
        .cloned()
        .collect();
    assert_eq!(flows_requests[0].cursor, "");
    assert!(!flows_requests[0].all);
    assert_eq!(flows_requests[1].cursor, "large");
    assert!(flows_requests[1].all);
    assert_eq!(server.request("totals").cursor, "cursor-1");
    assert_eq!(server.request("predict").app, "c:\\apps\\game.exe");
    let close = server.request("closeFlows");
    assert_eq!(close.op_id, "op-1");
    assert_eq!(close.started_before, 9);
    assert_eq!(close.selector, selector);
    let ack = server.request("ackTotals");
    assert_eq!(ack.op_id, "ack-1");
    assert_eq!(ack.receipt, "receipt-1");
    let creds = server.request("setProxyCredentials");
    assert_eq!(creds.credentials["proxy-A"].username, "user");
    assert_eq!(creds.credentials["proxy-A"].password, "pass");
    let test_proxy = server.request("testProxy");
    assert_eq!(test_proxy.op_id, "tp-1");
    assert_eq!(test_proxy.listen, "127.0.0.1:0");
    let test_fault = server.request("testFault");
    assert_eq!(test_fault.op_id, "tf-1");
    assert_eq!(test_fault.fault, Some(json!({ "kind": "crash" })));
    let test_line = server.request("testProxyLine").proxy_test.unwrap();
    assert_eq!(test_line, proxy_test);
    server.join();
}
