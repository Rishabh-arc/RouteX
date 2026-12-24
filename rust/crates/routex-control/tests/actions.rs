mod common;

use std::sync::Arc;

use common::{Call, FakeEngine, body, core_with, json_body, one_line_store, two_line_store};
use routex_control::ActionError;
use routex_store::Options as StoreOptions;
use routex_store::Store;
use serde_json::json;

fn expect_client(err: ActionError) -> routex_control::ClientError {
    match err {
        ActionError::Client(err) => err,
        ActionError::Internal(err) => panic!("expected client error, got internal: {err}"),
    }
}

#[tokio::test]
async fn ping_returns_ok_without_engine_calls() {
    let engine = FakeEngine::new();
    let core = core_with(engine.clone(), one_line_store());
    let reply = core
        .action("GET", "/api/ping", Default::default())
        .await
        .unwrap();
    assert_eq!(reply, json!({ "ok": true }));
    assert!(engine.calls().is_empty());
}

#[tokio::test]
async fn state_has_legacy_top_level_shape() {
    let engine = FakeEngine::new();
    let core = core_with(engine, one_line_store());
    let state = core
        .action("GET", "/api/state", Default::default())
        .await
        .unwrap();
    let map = state.as_object().unwrap();
    for key in [
        "mode",
        "elevated",
        "version",
        "update",
        "updateChecks",
        "features",
        "combine",
        "routing",
        "lines",
        "candidates",
        "apps",
        "events",
        "settings",
        "setup",
    ] {
        assert!(map.contains_key(key), "missing state key {key}");
    }
    assert_eq!(state["mode"], "standalone");
    assert_eq!(state["version"], "1.3.0");
    assert_eq!(state["routing"]["status"], "off");
    assert_eq!(state["routing"]["wanted"], false);
    assert_eq!(
        state["combine"],
        json!({ "on": false, "active": false, "mode": "auto" })
    );
    assert_eq!(
        state["features"],
        json!({ "reconnect": true, "combine": true, "lines": true, "installedApps": true })
    );
    let lines = state["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 1);
    assert_eq!(lines[0]["id"], "a1");
    assert_eq!(lines[0]["label"], "Main line");
    assert_eq!(lines[0]["main"], true);
    assert_eq!(lines[0]["kind"], "ethernet");
    assert!(lines[0].get("problem").is_some());
    assert!(lines[0].get("ping").is_some());
    assert!(lines[0].get("share").is_some());
}

#[tokio::test]
async fn routing_on_starts_engine_once_and_off_stops_it() {
    let engine = FakeEngine::new();
    let core = core_with(engine.clone(), one_line_store());

    let state = core
        .action("POST", "/api/routing", json_body(&[("on", json!(true))]))
        .await
        .unwrap();
    assert_eq!(state["routing"]["status"], "on");
    assert_eq!(state["routing"]["wanted"], true);
    let starts = engine.starts();
    assert_eq!(starts.len(), 1);
    assert_eq!(starts[0].policy.lines.len(), 1);
    assert_eq!(starts[0].policy.lines[0].id, "a1");
    assert!(engine.applies().is_empty());

    // Asking for routing on while it is already on does not start it again.
    core.action("POST", "/api/routing", json_body(&[("on", json!(true))]))
        .await
        .unwrap();
    assert_eq!(engine.starts().len(), 1);

    let state = core
        .action("POST", "/api/routing", json_body(&[("on", json!(false))]))
        .await
        .unwrap();
    assert_eq!(state["routing"]["status"], "off");
    assert_eq!(state["routing"]["wanted"], false);
    assert_eq!(engine.stops(), 1);

    // Asking for off while it is already off does not stop it again.
    core.action("POST", "/api/routing", json_body(&[("on", json!(false))]))
        .await
        .unwrap();
    assert_eq!(engine.stops(), 1);
}

#[tokio::test]
async fn routing_restart_stops_then_starts_with_current_policy() {
    let engine = FakeEngine::new();
    let core = core_with(engine.clone(), two_line_store());
    core.action("POST", "/api/routing", json_body(&[("on", json!(true))]))
        .await
        .unwrap();
    let state = core
        .action("POST", "/api/routing/restart", Default::default())
        .await
        .unwrap();
    assert_eq!(state["routing"]["status"], "on");
    assert_eq!(engine.stops(), 1);
    assert_eq!(engine.starts().len(), 2);
    assert_eq!(engine.starts()[1].policy.lines.len(), 2);
}

#[tokio::test]
async fn line_add_then_remove_persists_and_updates_policy() {
    let engine = FakeEngine::new();
    let store = one_line_store();
    let path = store.file.clone();
    let core = core_with(engine.clone(), store);

    let state = core
        .action(
            "POST",
            "/api/lines/add",
            body(json!({
                "proxy": { "protocol": "socks5", "server": "127.0.0.1:1080" },
                "label": "Test proxy",
                "metered": true
            })),
        )
        .await
        .unwrap();
    let lines = state["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 2);
    let added = lines[1]["id"].as_str().unwrap().to_string();
    assert_eq!(lines[1]["label"], "Test proxy");
    assert_eq!(lines[1]["kind"], "proxy");
    assert_eq!(lines[1]["metered"], true);
    assert_eq!(lines[1]["proxy"]["server"], "127.0.0.1:1080");

    // The settings file keeps the added line.
    let reloaded = Store::open(&path, StoreOptions::default()).unwrap();
    let saved = reloaded.values()["lines"].as_array().unwrap();
    assert_eq!(saved.len(), 2);
    assert_eq!(saved[1]["label"], "Test proxy");

    let applies = engine.applies();
    assert_eq!(applies.len(), 1);
    assert_eq!(applies[0].policy.lines.len(), 2);
    assert_eq!(applies[0].policy.lines[1].id, added);

    let state = core
        .action(
            "POST",
            "/api/lines/remove",
            json_body(&[("id", json!(added))]),
        )
        .await
        .unwrap();
    assert_eq!(state["lines"].as_array().unwrap().len(), 1);
    let applies = engine.applies();
    assert_eq!(applies.len(), 2);
    assert_eq!(applies[1].policy.lines.len(), 1);
    assert_eq!(applies[1].policy.lines[0].id, "a1");
    let reloaded = Store::open(&path, StoreOptions::default()).unwrap();
    assert_eq!(reloaded.values()["lines"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn line_add_rejects_bad_proxy_and_keeps_state() {
    let engine = FakeEngine::new();
    let store = one_line_store();
    let path = store.file.clone();
    let core = core_with(engine.clone(), store);
    let err = core
        .action(
            "POST",
            "/api/lines/add",
            body(json!({ "proxy": { "protocol": "socks5", "server": "bad" } })),
        )
        .await
        .unwrap_err();
    let err = expect_client(err);
    assert!(err.message.contains("host:port"));
    assert!(engine.calls().is_empty());
    let reloaded = Store::open(&path, StoreOptions::default()).unwrap();
    assert_eq!(reloaded.values()["lines"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn line_update_and_order_work_and_persist() {
    let engine = FakeEngine::new();
    let store = two_line_store();
    let path = store.file.clone();
    let core = core_with(engine.clone(), store);

    let state = core
        .action(
            "POST",
            "/api/lines/update",
            body(json!({ "id": "b2", "label": "Wi-Fi 6", "metered": true })),
        )
        .await
        .unwrap();
    assert_eq!(state["lines"][1]["label"], "Wi-Fi 6");
    assert_eq!(state["lines"][1]["metered"], true);

    let state = core
        .action(
            "POST",
            "/api/lines/order",
            body(json!({ "ids": ["b2", "a1"] })),
        )
        .await
        .unwrap();
    assert_eq!(state["lines"][0]["id"], "b2");
    assert_eq!(state["lines"][0]["main"], true);
    assert_eq!(state["lines"][1]["id"], "a1");
    assert_eq!(engine.applies().last().unwrap().policy.lines[0].id, "b2");

    let err = core
        .action(
            "POST",
            "/api/lines/order",
            body(json!({ "ids": ["a1", "zz"] })),
        )
        .await
        .unwrap_err();
    assert!(expect_client(err).message.contains("changed meanwhile"));

    let reloaded = Store::open(&path, StoreOptions::default()).unwrap();
    assert_eq!(reloaded.values()["lines"][0]["id"], "b2");
    assert_eq!(reloaded.values()["lines"][0]["label"], "Wi-Fi 6");
}

#[tokio::test]
async fn line_add_while_routing_on_restarts_with_new_policy() {
    let engine = FakeEngine::new();
    let core = core_with(engine.clone(), one_line_store());
    core.action("POST", "/api/routing", json_body(&[("on", json!(true))]))
        .await
        .unwrap();
    let state = core
        .action(
            "POST",
            "/api/lines/add",
            json_body(&[("alias", json!("Wi-Fi")), ("label", json!("Wi-Fi"))]),
        )
        .await
        .unwrap();
    assert_eq!(state["lines"].as_array().unwrap().len(), 2);
    let calls = engine.calls();
    assert!(matches!(calls[1], Call::Apply(_)));
    assert!(matches!(calls[2], Call::Stop));
    assert!(matches!(calls[3], Call::Start(_)));
    let starts = engine.starts();
    assert_eq!(starts.last().unwrap().policy.lines.len(), 2);
}

#[tokio::test]
async fn app_line_unknown_line_returns_field_error_and_leaves_state() {
    let engine = FakeEngine::new();
    let store = one_line_store();
    let path = store.file.clone();
    let core = core_with(engine.clone(), store);
    let target = "C:\\Apps\\game.exe";
    let err = core
        .action(
            "POST",
            "/api/app-line",
            body(json!({ "path": target, "line": "nope" })),
        )
        .await
        .unwrap_err();
    let err = expect_client(err);
    assert_eq!(err.field.as_deref(), Some("line"));
    assert_eq!(err.message, "That line isn’t there any more.");
    assert!(engine.calls().is_empty());
    let reloaded = Store::open(&path, StoreOptions::default()).unwrap();
    assert!(
        reloaded.values()["appLines"]
            .as_object()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn app_line_pins_blocks_and_unpins() {
    let engine = FakeEngine::new();
    let store = one_line_store();
    let path = store.file.clone();
    let core = core_with(engine.clone(), store);
    let target = "C:\\Apps\\game.exe";

    let state = core
        .action(
            "POST",
            "/api/app-line",
            body(json!({ "path": target, "line": "a1" })),
        )
        .await
        .unwrap();
    let _ = state;
    let policy = engine.applies().last().unwrap().policy.clone();
    assert_eq!(policy.app_lines.iter().next().unwrap().path, target);
    assert_eq!(policy.app_lines.iter().next().unwrap().line_id, "a1");

    core.action(
        "POST",
        "/api/app-line",
        body(json!({ "path": target, "line": null })),
    )
    .await
    .unwrap();
    assert!(engine.applies().last().unwrap().policy.app_lines.is_empty());

    core.action(
        "POST",
        "/api/app-line",
        body(json!({ "path": target, "block": true })),
    )
    .await
    .unwrap();
    assert_eq!(
        engine.applies().last().unwrap().policy.blocked_apps,
        vec![target.to_string()]
    );
    let reloaded = Store::open(&path, StoreOptions::default()).unwrap();
    assert_eq!(reloaded.values()["blockedApps"], json!([target]));

    core.action(
        "POST",
        "/api/app-line",
        body(json!({ "path": target, "block": false })),
    )
    .await
    .unwrap();
    assert!(
        engine
            .applies()
            .last()
            .unwrap()
            .policy
            .blocked_apps
            .is_empty()
    );
    let reloaded = Store::open(&path, StoreOptions::default()).unwrap();
    assert!(reloaded.values().get("blockedApps").is_none());

    let err = core
        .action(
            "POST",
            "/api/app-line",
            body(json!({ "path": target, "line": 42 })),
        )
        .await
        .unwrap_err();
    assert!(
        expect_client(err)
            .message
            .contains("Choose an app and a line")
    );
}

#[tokio::test]
async fn combine_manual_weights_validate_and_set_shares() {
    let engine = FakeEngine::new();
    let core = core_with(engine.clone(), two_line_store());

    let state = core
        .action(
            "POST",
            "/api/combine",
            body(json!({ "on": true, "mode": "manual", "weights": { "a1": 70, "b2": 30 } })),
        )
        .await
        .unwrap();
    assert_eq!(state["combine"]["on"], true);
    let policy = engine.applies().last().unwrap().policy.clone();
    assert!(policy.combine);
    assert!(!policy.auto_balance);
    let shares = &policy.shares.0;
    assert_eq!(shares.len(), 2);
    let a = shares.iter().find(|share| share.id == "a1").unwrap().value;
    let b = shares.iter().find(|share| share.id == "b2").unwrap().value;
    assert!((a - 0.7).abs() < 1e-9, "a share was {a}");
    assert!((b - 0.3).abs() < 1e-9, "b share was {b}");

    let err = core
        .action(
            "POST",
            "/api/combine",
            body(json!({ "weights": { "a1": 1001 } })),
        )
        .await
        .unwrap_err();
    assert!(
        expect_client(err)
            .message
            .contains("how much each line takes")
    );
    let err = core
        .action(
            "POST",
            "/api/combine",
            body(json!({ "weights": { "a1": "all" } })),
        )
        .await
        .unwrap_err();
    assert!(
        expect_client(err)
            .message
            .contains("how much each line takes")
    );

    core.action("POST", "/api/combine", body(json!({ "mode": "auto" })))
        .await
        .unwrap();
    let policy = engine.applies().last().unwrap().policy.clone();
    assert!(policy.auto_balance);
    let a = policy
        .shares
        .0
        .iter()
        .find(|share| share.id == "a1")
        .unwrap()
        .value;
    assert!((a - 0.5).abs() < 1e-9);

    let err = core
        .action("POST", "/api/combine", body(json!({ "mode": "fastest" })))
        .await
        .unwrap_err();
    assert!(expect_client(err).message.contains("Auto or Manual"));
}

#[tokio::test]
async fn combine_needs_two_open_lines() {
    let engine = FakeEngine::new();
    let core = core_with(engine.clone(), one_line_store());
    let err = core
        .action("POST", "/api/combine", json_body(&[("on", json!(true))]))
        .await
        .unwrap_err();
    assert!(expect_client(err).message.contains("needs two lines"));
}

#[tokio::test]
async fn app_limit_zero_and_off_semantics() {
    let engine = FakeEngine::new();
    let store = one_line_store();
    let path = store.file.clone();
    let core = core_with(engine.clone(), store);
    let target = "C:\\Apps\\game.exe";

    core.action(
        "POST",
        "/api/app-limit",
        body(json!({ "path": target, "down": 50000, "up": null })),
    )
    .await
    .unwrap();
    let policy = engine.applies().last().unwrap().policy.clone();
    assert_eq!(policy.limits.len(), 1);
    assert_eq!(policy.limits[0].down, 50000);
    assert_eq!(policy.limits[0].up, 0);

    core.action(
        "POST",
        "/api/app-limit",
        body(json!({ "path": target, "on": false })),
    )
    .await
    .unwrap();
    let policy = engine.applies().last().unwrap().policy.clone();
    assert!(policy.limits.is_empty());
    let reloaded = Store::open(&path, StoreOptions::default()).unwrap();
    assert_eq!(reloaded.values()["appLimits"][0]["off"], true);
    assert_eq!(reloaded.values()["appLimits"][0]["down"], 50000);

    core.action(
        "POST",
        "/api/app-limit",
        body(json!({ "path": target, "on": true })),
    )
    .await
    .unwrap();
    let policy = engine.applies().last().unwrap().policy.clone();
    assert_eq!(policy.limits.len(), 1);
    assert_eq!(policy.limits[0].down, 50000);

    // null for both ways removes the limit and deletes the settings key.
    core.action(
        "POST",
        "/api/app-limit",
        body(json!({ "path": target, "down": null, "up": null })),
    )
    .await
    .unwrap();
    let policy = engine.applies().last().unwrap().policy.clone();
    assert!(policy.limits.is_empty());
    let reloaded = Store::open(&path, StoreOptions::default()).unwrap();
    assert!(reloaded.values().get("appLimits").is_none());

    let err = core
        .action(
            "POST",
            "/api/app-limit",
            body(json!({ "path": target, "down": 5 })),
        )
        .await
        .unwrap_err();
    let err = expect_client(err);
    assert_eq!(err.field.as_deref(), Some("down"));
    assert!(err.message.contains("10 KB/s"));

    let err = core
        .action(
            "POST",
            "/api/app-limit",
            body(json!({ "path": target, "down": "fast" })),
        )
        .await
        .unwrap_err();
    let err = expect_client(err);
    assert_eq!(err.field.as_deref(), Some("down"));
    assert!(err.message.contains("only a number"));
}

#[tokio::test]
async fn app_places_add_validate_and_remove() {
    let engine = FakeEngine::new();
    let store = one_line_store();
    let path = store.file.clone();
    let core = core_with(engine.clone(), store);
    let target = "C:\\Apps\\game.exe";

    core.action(
        "POST",
        "/api/app-places",
        body(json!({ "path": target, "site": "callofduty.com", "port": "", "line": "a1" })),
    )
    .await
    .unwrap();
    let policy = engine.applies().last().unwrap().policy.clone();
    assert_eq!(policy.places.len(), 1);
    assert_eq!(policy.places[0].places[0].name, "callofduty.com");
    assert_eq!(policy.places[0].places[0].line, "a1");

    core.action(
        "POST",
        "/api/app-places",
        body(json!({ "path": target, "site": "1.1.1.1", "port": "443", "line": "a1" })),
    )
    .await
    .unwrap();
    assert_eq!(
        engine.applies().last().unwrap().policy.places[0]
            .places
            .len(),
        2
    );

    let err = core
        .action(
            "POST",
            "/api/app-places",
            body(json!({ "path": target, "site": "bad", "line": "a1" })),
        )
        .await
        .unwrap_err();
    let err = expect_client(err);
    assert_eq!(err.field.as_deref(), Some("site"));

    let err = core
        .action(
            "POST",
            "/api/app-places",
            body(json!({ "path": target, "site": "1.1.1.1", "port": "0", "line": "a1" })),
        )
        .await
        .unwrap_err();
    let err = expect_client(err);
    assert_eq!(err.field.as_deref(), Some("port"));

    core.action(
        "POST",
        "/api/app-places",
        body(json!({ "path": target, "site": "callofduty.com", "remove": true })),
    )
    .await
    .unwrap();
    assert_eq!(
        engine.applies().last().unwrap().policy.places[0]
            .places
            .len(),
        1
    );

    core.action(
        "POST",
        "/api/app-places",
        body(json!({ "path": target, "site": "1.1.1.1", "port": "443", "remove": true })),
    )
    .await
    .unwrap();
    assert!(engine.applies().last().unwrap().policy.places.is_empty());
    let reloaded = Store::open(&path, StoreOptions::default()).unwrap();
    assert!(reloaded.values().get("appPlaces").is_none());
}

#[tokio::test]
async fn settings_validate_and_persist() {
    let engine = FakeEngine::new();
    let store = one_line_store();
    let path = store.file.clone();
    let core = core_with(engine.clone(), store);

    let state = core
        .action(
            "POST",
            "/api/settings",
            body(json!({ "probeTargets": ["1.1.1.1:443", "1.1.1.1:443", "9.9.9.9:53"], "theme": "dark" })),
        )
        .await
        .unwrap();
    assert_eq!(
        state["settings"]["probeTargets"],
        json!(["1.1.1.1:443", "9.9.9.9:53"])
    );
    assert_eq!(state["settings"]["theme"], "dark");

    let state = core
        .action(
            "POST",
            "/api/settings",
            body(json!({ "theme": "system", "startRouting": false })),
        )
        .await
        .unwrap();
    assert!(state["settings"].get("theme").is_none());
    assert_eq!(state["settings"]["startRouting"], false);

    let reloaded = Store::open(&path, StoreOptions::default()).unwrap();
    assert!(reloaded.values().get("theme").is_none());
    assert_eq!(reloaded.values()["probeTargetsCustom"], true);

    let err = core
        .action(
            "POST",
            "/api/settings",
            body(json!({ "probeTargets": ["999.1.1.1:443"] })),
        )
        .await
        .unwrap_err();
    assert!(
        expect_client(err)
            .message
            .contains("one to 4 test addresses")
    );

    let err = core
        .action("POST", "/api/settings", body(json!({ "probeTargets": [] })))
        .await
        .unwrap_err();
    assert!(
        expect_client(err)
            .message
            .contains("one to 4 test addresses")
    );

    let err = core
        .action("POST", "/api/settings", body(json!({ "theme": "blue" })))
        .await
        .unwrap_err();
    assert!(
        expect_client(err)
            .message
            .contains("Dark, Light or Like Windows")
    );

    let err = core
        .action(
            "POST",
            "/api/settings",
            json_body(&[("autostart", json!(true))]),
        )
        .await
        .unwrap_err();
    assert!(expect_client(err).message.contains("installer"));

    let err = core
        .action(
            "POST",
            "/api/settings",
            json_body(&[("startRouting", json!("yes"))]),
        )
        .await
        .unwrap_err();
    assert!(
        expect_client(err)
            .message
            .contains("routing starts with RouteX")
    );

    assert!(engine.calls().is_empty());
}

#[tokio::test]
async fn reconnect_requires_routing_and_returns_state() {
    let engine = FakeEngine::new();
    let core = core_with(engine.clone(), one_line_store());
    let err = core
        .action(
            "POST",
            "/api/reconnect",
            json_body(&[("key", json!("c:\\apps\\game.exe"))]),
        )
        .await
        .unwrap_err();
    assert_eq!(expect_client(err).message, "Turn routing on first.");

    core.action("POST", "/api/routing", json_body(&[("on", json!(true))]))
        .await
        .unwrap();
    let reply = core
        .action(
            "POST",
            "/api/reconnect",
            json_body(&[("key", json!("c:\\apps\\game.exe"))]),
        )
        .await
        .unwrap();
    assert_eq!(reply["closed"], 0);
    assert_eq!(reply["failed"], 0);
    assert_eq!(reply["state"]["routing"]["status"], "on");
}

#[tokio::test]
async fn update_actions_and_platform_setup_report_unavailable() {
    let engine = FakeEngine::new();
    let store = one_line_store();
    let path = store.file.clone();
    let core = core_with(engine.clone(), store);

    let err = core
        .action("POST", "/api/update/dismiss", Default::default())
        .await
        .unwrap_err();
    assert!(expect_client(err).message.contains("which update to skip"));

    core.action(
        "POST",
        "/api/update/dismiss",
        json_body(&[("version", json!("1.4.0"))]),
    )
    .await
    .unwrap();
    let reloaded = Store::open(&path, StoreOptions::default()).unwrap();
    assert_eq!(reloaded.values()["skippedUpdate"], "1.4.0");

    let reply = core
        .action("POST", "/api/update/check", Default::default())
        .await
        .unwrap();
    assert_eq!(reply["check"]["result"], "not available");

    let err = core
        .action(
            "POST",
            "/api/update/apply",
            json_body(&[("version", json!("1.4.0"))]),
        )
        .await
        .unwrap_err();
    assert!(
        expect_client(err)
            .message
            .contains("Check for updates again")
    );

    let err = core
        .action("POST", "/api/setup/cable-default", Default::default())
        .await
        .unwrap_err();
    assert!(expect_client(err).message.contains("not available"));

    let err = core
        .action("POST", "/api/nope", Default::default())
        .await
        .unwrap_err();
    assert!(matches!(err, ActionError::Internal(_)));
}

#[tokio::test]
async fn quit_returns_ok_and_runs_hook() {
    use routex_control::Options;
    use std::sync::atomic::{AtomicBool, Ordering};

    let engine = FakeEngine::new();
    let store = one_line_store();
    let flag = Arc::new(AtomicBool::new(false));
    let mut options = Options::new(engine, store);
    let hook_flag = flag.clone();
    options.on_quit = Some(Arc::new(move || hook_flag.store(true, Ordering::SeqCst)));
    let core = routex_control::Core::new(options).unwrap();
    let reply = core
        .action("POST", "/api/quit", Default::default())
        .await
        .unwrap();
    assert_eq!(reply, json!({ "ok": true }));
    assert!(flag.load(Ordering::SeqCst));
}
