use std::net::SocketAddrV4;

use serde_json::{Value, json};

use crate::core::{Core, Inner, build_policy};

fn probe_targets(inner: &Inner) -> Vec<String> {
    let fallback = vec!["1.1.1.1:443".to_string(), "8.8.8.8:443".to_string()];
    let Some(items) = inner.values().get("probeTargets").and_then(Value::as_array) else {
        return fallback;
    };
    if items.is_empty() || items.len() > 4 {
        return fallback;
    }
    let mut out = Vec::new();
    for item in items {
        let Some(text) = item.as_str() else {
            return fallback;
        };
        let trimmed = text.trim();
        if trimmed.parse::<SocketAddrV4>().is_err() {
            return fallback;
        }
        if !out.iter().any(|existing| existing == trimmed) {
            out.push(trimmed.to_string());
        }
    }
    out
}

fn base_name(path: &str) -> String {
    let mut name = path;
    for prefix in ["flatpak:", "snap:", "appimage:"] {
        if let Some(rest) = name.strip_prefix(prefix) {
            name = rest;
        }
    }
    let normalized = name.replace('/', "\\");
    let last = normalized
        .rsplit('\\')
        .next()
        .unwrap_or(normalized.as_str());
    let lower = last.to_lowercase();
    if lower.ends_with(".exe") {
        last[..last.len() - 4].to_string()
    } else {
        last.to_string()
    }
}

pub(crate) fn state_value(core: &Core, inner: &Inner) -> Value {
    let snapshot = inner.engine.snapshot();
    let status = snapshot.state();
    let routing = status == "on";
    let policy = build_policy(inner);
    let items = inner.lines();
    let main_id = items.first().map(|line| line.id.clone());
    let values = inner.values();
    let combine_mode = inner.combine_mode();
    let updates = core.mode != "proxy"
        && values
            .get("checkForUpdates")
            .and_then(Value::as_bool)
            .unwrap_or(false);

    let mut lines = Vec::with_capacity(items.len());
    for (index, line) in items.iter().enumerate() {
        let health = inner.line_health.get(&line.id).cloned().unwrap_or_default();
        let connected = routing && health.connected();
        let problem = if routing && health.up == Some(false) {
            json!(health.reason)
        } else {
            Value::Null
        };
        let ping = if connected {
            json!(health.delay_ms)
        } else {
            Value::Null
        };
        let target = if routing { json!(line.id) } else { Value::Null };
        let carrying = routing && target.as_str() == Some(line.id.as_str());
        let blocked = policy.blocked.iter().any(|id| id == &line.id);
        let share = if policy.combine {
            let value = policy
                .shares
                .0
                .iter()
                .find(|share| share.id == line.id)
                .map(|share| share.value)
                .unwrap_or(0.0);
            json!(value)
        } else {
            Value::Null
        };
        let kind = if line.proxy.is_some() {
            "proxy".to_string()
        } else if line.vpn {
            "vpn".to_string()
        } else {
            line.kind.clone().unwrap_or_else(|| "ethernet".to_string())
        };
        let mut entry = json!({
            "id": line.id,
            "alias": line.alias,
            "label": line.label,
            "kind": kind,
            "main": main_id.as_deref() == Some(line.id.as_str()),
            "connected": connected,
            "problem": problem,
            "ping": ping,
            "connections": 0,
            "carrying": carrying,
            "target": target,
            "rate": null,
            "ssid": null,
            "metered": line.metered,
            "strict": line.strict,
            "cap": line.cap,
            "usage": null,
            "exhausted": false,
            "blocked": blocked,
            "weight": line.weight,
            "share": share,
        });
        let map = entry.as_object_mut().expect("line entry is an object");
        if line.vpn {
            map.insert("vpn".to_string(), json!(true));
            map.insert("onlyChosen".to_string(), json!(line.is_only_chosen()));
            map.insert("fallback".to_string(), json!(line.allows_fallback()));
        } else if let Some(proxy) = &line.proxy {
            map.insert("onlyChosen".to_string(), json!(line.is_only_chosen()));
            map.insert("fallback".to_string(), json!(line.allows_fallback()));
            map.insert(
                "proxy".to_string(),
                serde_json::to_value(proxy).unwrap_or(Value::Null),
            );
        } else if let Some(fallback) = line.fallback {
            map.insert("fallback".to_string(), json!(fallback));
        }
        let _ = index;
        lines.push(entry);
    }

    let shares_active = policy.share_count_with_value() >= 2;
    let combine_active = routing && policy.combine && shares_active;
    let mut settings = serde_json::Map::new();
    settings.insert(
        "autostart".to_string(),
        if core.autostart_allowed {
            json!(inner.autostart)
        } else {
            Value::Null
        },
    );
    settings.insert("checkForUpdates".to_string(), json!(updates));
    settings.insert("probeTargets".to_string(), json!(probe_targets(inner)));
    if values.get("startRouting").and_then(Value::as_bool) == Some(false) {
        settings.insert("startRouting".to_string(), json!(false));
    }
    if let Some(theme) = values.get("theme").and_then(Value::as_str)
        && (theme == "dark" || theme == "light")
    {
        settings.insert("theme".to_string(), json!(theme));
    }

    let mut state = json!({
        "mode": core.mode,
        "elevated": core.elevated,
        "version": core.version,
        "update": Value::Null,
        "updateChecks": updates,
        "features": {
            "reconnect": true,
            "combine": true,
            "lines": true,
            "installedApps": true,
        },
        "combine": {
            "on": policy.combine,
            "active": combine_active,
            "mode": combine_mode,
        },
        "routing": {
            "status": status,
            "wanted": inner.wanted,
            "error": snapshot.error,
            "measuring": false,
            "proxyPort": snapshot.proxy_port,
            "ipv6": if routing { json!(policy.ipv6) } else { Value::Null },
            "retryAt": Value::Null,
        },
        "lines": lines,
        "candidates": [],
        "apps": [],
        "events": inner.events,
        "settings": Value::Object(settings),
        "setup": {
            "cableNotDefault": false,
            "wifiBlocked": false,
            "keepBothConnected": false,
            "changed": { "cableDefault": false, "keepBoth": false },
        },
    });
    if inner.update_offer.is_some()
        && let Some(map) = state.as_object_mut()
    {
        map.insert(
            "update".to_string(),
            inner.update_offer.clone().unwrap_or(Value::Null),
        );
    }
    state
}

trait ShareCount {
    fn share_count_with_value(&self) -> usize;
}

impl ShareCount for routex_domain::policy::Policy {
    fn share_count_with_value(&self) -> usize {
        self.shares
            .0
            .iter()
            .filter(|share| share.value > 0.0)
            .count()
    }
}

#[allow(dead_code)]
fn describe_placeholder(path: &str) -> Value {
    json!({
        "name": base_name(path),
        "hasIcon": false,
        "switchable": true,
        "reconnectable": true,
    })
}
