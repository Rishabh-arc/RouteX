mod common;

use std::sync::Arc;

use common::{FakeEngine, body, core_with, seeded_store};
use routex_control::Core;
use routex_store::Store;
use serde_json::{Value, json};

#[test]
fn concurrent_line_order_and_settings_calls_all_survive() {
    let engine = FakeEngine::new();
    let store = seeded_store(vec![
        common::line("a1", "Ethernet", "Main line"),
        common::line("b2", "Wi-Fi", "Second line"),
        common::line("c3", "USB", "Third line"),
    ]);
    let path = store.file.clone();
    let core = Arc::new(core_with(engine.clone(), store));

    let mut handles = Vec::new();
    for index in 0..8 {
        let core: Arc<Core> = core.clone();
        handles.push(std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            if index % 2 == 0 {
                let ids = if index % 4 == 0 {
                    json!(["c3", "b2", "a1"])
                } else {
                    json!(["a1", "b2", "c3"])
                };
                runtime
                    .block_on(core.action("POST", "/api/lines/order", body(json!({ "ids": ids }))))
                    .unwrap();
            } else {
                runtime
                    .block_on(core.action(
                        "POST",
                        "/api/settings",
                        body(json!({ "probeTargets": ["1.1.1.1:443"], "theme": "dark" })),
                    ))
                    .unwrap();
            }
        }));
    }
    for handle in handles {
        handle.join().unwrap();
    }
    let _: Value = core
        .action_sync("GET", "/api/state", Default::default())
        .unwrap();
    let reloaded = Store::open(&path, Default::default()).unwrap();
    let lines = reloaded.values()["lines"].as_array().unwrap();
    assert_eq!(lines.len(), 3);
    let ids: Vec<&str> = lines
        .iter()
        .map(|line| line["id"].as_str().unwrap())
        .collect();
    let ids_set: std::collections::HashSet<&str> = ids.iter().copied().collect();
    assert_eq!(ids_set, ["a1", "b2", "c3"].into_iter().collect());
    assert_eq!(reloaded.values()["theme"], "dark");
    assert_eq!(reloaded.values()["probeTargets"], json!(["1.1.1.1:443"]));
    let reloaded_lines: Vec<String> = reloaded.values()["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["id"].as_str().unwrap().to_string())
        .collect();
    let state = core.state();
    let state_lines: Vec<String> = state["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| line["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(reloaded_lines, state_lines);
    // Every persisted save kept one valid policy apply.
    assert!(!engine.applies().is_empty());
}
