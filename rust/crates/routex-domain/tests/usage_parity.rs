use std::collections::BTreeMap;

use chrono::DateTime;
use routex_domain::usage::{period_start, Counter, History, Usage, Zone};
use routex_types::fixture::fixture;
use routex_types::lines::{Cap, Line};
use serde_json::{json, Value};

fn bare_line(id: &str) -> Line {
    Line {
        id: id.to_string(),
        alias: String::new(),
        guid: None,
        label: String::new(),
        kind: None,
        metered: false,
        strict: false,
        cap: None,
        weight: 1.0,
        vpn: false,
        only_chosen: None,
        fallback: None,
        proxy: None,
        addresses: Vec::new(),
        extra: serde_json::Map::new(),
    }
}

#[test]
fn fractional_day_periods_match_go() {
    let doc = fixture("usage", "fractional_day");
    let zone = Zone::parse(doc["input"]["location"].as_str().unwrap()).unwrap();
    let day_cap: Cap = serde_json::from_value(doc["input"]["dayCap"].clone()).unwrap();
    let month_cap: Cap = serde_json::from_value(doc["input"]["monthCap"].clone()).unwrap();
    let mut results = Vec::new();
    for text in doc["input"]["times"].as_array().unwrap() {
        let instant = DateTime::parse_from_rfc3339(text.as_str().unwrap()).unwrap();
        let now = instant.timestamp_millis();
        results.push(json!({
            "now": now,
            "dayStart": period_start(Some(&day_cap), now, &zone),
            "monthStart": period_start(Some(&month_cap), now, &zone),
        }));
    }
    assert_eq!(Value::Array(results), doc["expected"]);
}

#[test]
fn retention_boundary_matches_go() {
    let doc = fixture("usage", "retention_boundary");
    let zone = Zone::parse(doc["input"]["location"].as_str().unwrap()).unwrap();
    let mut history = History::new(zone);
    for event in doc["input"]["events"].as_array().unwrap() {
        let at = event["at"].as_i64().unwrap();
        let mut counters = BTreeMap::new();
        for (id, counter) in event["counters"].as_object().unwrap() {
            counters.insert(
                id.clone(),
                Counter {
                    rx: counter["rx"].as_f64().unwrap(),
                    tx: counter["tx"].as_f64().unwrap(),
                },
            );
        }
        history.record_lines(at, &counters);
    }
    let view_at = doc["input"]["viewAt"].as_i64().unwrap();
    let view = history.view(view_at);
    assert_eq!(serde_json::to_value(view).unwrap(), doc["expected"]);
    assert_eq!(doc["expected"]["days"].as_object().unwrap().len(), 31);
}

#[test]
fn auto_weights_match_go() {
    let doc = fixture("usage", "auto_weights_two_lines");
    let items: Vec<Line> = doc["input"]["lines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|line| bare_line(line["id"].as_str().unwrap()))
        .collect();
    let mut usage = Usage::new(Zone::Utc);
    for reading in doc["input"]["readings"].as_array().unwrap() {
        let now = reading["now"].as_i64().unwrap();
        let rates = reading["rates"].as_object().unwrap();
        usage.ingest(
            &items,
            |_| None,
            |line| rates.get(&line.id).and_then(Value::as_f64),
            now,
        );
    }
    let weights = usage.auto_weights(&items);
    let expected = doc["expected"].as_object().unwrap();
    assert_eq!(weights.len(), expected.len());
    for (id, value) in expected {
        assert_eq!(weights.get(id).copied(), value.as_f64(), "weight for {id}");
    }
}
