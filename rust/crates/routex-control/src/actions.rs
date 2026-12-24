use std::collections::HashSet;
use std::net::{IpAddr, SocketAddrV4};

use routex_domain::limits::{MAX_APP_LIMIT, MIN_APP_LIMIT};
use routex_domain::places::{IpPrefix, MAX_PLACES, MAX_PLACES_PER_APP, Place, clean_name};
use routex_domain::policy::AppPlaces;
use routex_store::Settings;
use routex_types::apps::Pin;
use routex_types::lines::{Line, Proxy, valid_cap, valid_host_port, valid_server_name};
use serde_json::{Map, Value, json};

use crate::core::{
    Core, Inner, RawLimit, app_key, apply_policy_locked, clean_line_label, restart_routing_locked,
    sharing_lines, start_routing_locked, stop_routing_locked,
};
use crate::error::ActionError;
use crate::state::state_value;

const PLACE_WHERE_ERROR: &str =
    "Enter a site like callofduty.com, an address like 1.1.1.1, or a port.";
const PLACE_PORT_ERROR: &str = "Enter a port like 443, or a range like 27015-27030.";

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        _ => String::new(),
    }
}

pub(crate) fn action(
    core: &Core,
    method: &str,
    path: &str,
    body: Map<String, Value>,
) -> Result<Value, ActionError> {
    if method == "GET" {
        match path {
            "/api/ping" => return Ok(json!({ "ok": true })),
            "/api/state" => return Ok(core.state()),
            "/api/history" => {
                let mut inner = core
                    .inner
                    .lock()
                    .map_err(|_| ActionError::internal("control state lock"))?;
                let now = core.now();
                return Ok(inner.history.view_json(now));
            }
            "/api/installed-apps" => return Ok(json!({ "apps": [] })),
            "/api/verify" => {
                return Ok(json!({
                    "ok": true,
                    "checks": [],
                }));
            }
            _ => {
                return Err(ActionError::internal(format!(
                    "unregistered action {method} {path}"
                )));
            }
        }
    }
    if method != "POST" {
        return Err(ActionError::internal(format!(
            "unregistered action {method} {path}"
        )));
    }

    let mut guard = core
        .inner
        .lock()
        .map_err(|_| ActionError::internal("control state lock"))?;
    let inner = &mut *guard;
    let now = core.now();

    match path {
        "/api/routing" => {
            let on = body.get("on").and_then(Value::as_bool).unwrap_or(false);
            inner.wanted = on;
            if on {
                start_routing_locked(inner)?;
            } else {
                stop_routing_locked(inner)?;
            }
            let text = if on { "routing on" } else { "routing off" };
            inner.push_event(now, "routing", "", text);
            Ok(state_value(core, inner))
        }
        "/api/routing/restart" => {
            stop_routing_locked(inner)?;
            inner.wanted = true;
            start_routing_locked(inner)?;
            inner.push_event(now, "routing", "", "routing restarted");
            Ok(state_value(core, inner))
        }
        "/api/app-line" => {
            set_app_line(inner, &body)?;
            Ok(state_value(core, inner))
        }
        "/api/app-places" => {
            change_places(inner, &body)?;
            Ok(state_value(core, inner))
        }
        "/api/app-limit" => {
            set_app_limit(inner, &body)?;
            Ok(state_value(core, inner))
        }
        "/api/combine" => {
            set_combine(inner, &body)?;
            Ok(state_value(core, inner))
        }
        "/api/lines/add" | "/api/lines/remove" | "/api/lines/order" | "/api/lines/update" => {
            if path == "/api/lines/add" && body.get("test").and_then(Value::as_bool) == Some(true) {
                return Err(ActionError::internal("proxy test is not available"));
            }
            change_lines(core, inner, path, &body, now)?;
            Ok(state_value(core, inner))
        }
        "/api/reconnect" => {
            let key = text(body.get("key"));
            if key.is_empty() {
                return Err(ActionError::client("Choose an app, then try again."));
            }
            if inner.engine.snapshot().state() != "on" {
                return Err(ActionError::client("Turn routing on first."));
            }
            apply_policy_locked(inner)?;
            Ok(json!({
                "closed": 0,
                "failed": 0,
                "state": state_value(core, inner),
            }))
        }
        "/api/settings" => {
            change_settings(core, inner, &body)?;
            Ok(state_value(core, inner))
        }
        "/api/setup/cable-default" | "/api/setup/keep-both" | "/api/setup/undo" => Err(
            ActionError::client("This feature is not available on this platform."),
        ),
        "/api/update/check" => {
            if core.mode == "proxy" {
                return Err(ActionError::client("Test mode doesn’t check for updates."));
            }
            let mut state = state_value(core, inner);
            if let Some(map) = state.as_object_mut() {
                map.insert(
                    "check".to_string(),
                    json!({ "result": "not available", "version": null }),
                );
            }
            Ok(state)
        }
        "/api/update/dismiss" => {
            let version = body.get("version").cloned().unwrap_or(Value::Null);
            if text(Some(&version)).is_empty() {
                return Err(ActionError::client(
                    "Choose which update to skip, then try again.",
                ));
            }
            let mut changes = Map::new();
            changes.insert("skippedUpdate".to_string(), version);
            inner.save_changes(changes)?;
            Ok(state_value(core, inner))
        }
        "/api/update/apply" => {
            let version = text(body.get("version"));
            if inner.update_offer.is_none() {
                return Err(ActionError::client(
                    "Check for updates again, then try again.",
                ));
            }
            if version.is_empty() {
                return Err(ActionError::client(
                    "Check for updates again, then try again.",
                ));
            }
            Err(ActionError::client(
                "Install RouteX before updating it here.",
            ))
        }
        "/api/update/status-dismiss" => Err(ActionError::client("There is no update to dismiss.")),
        "/api/quit" => {
            drop(guard);
            core.trigger_quit();
            Ok(json!({ "ok": true }))
        }
        _ => Err(ActionError::internal(format!(
            "unregistered action {method} {path}"
        ))),
    }
}

fn set_combine(inner: &mut Inner, body: &Map<String, Value>) -> Result<(), ActionError> {
    if let Some(value) = body.get("on")
        && !value.is_boolean()
    {
        return Err(ActionError::client(
            "Choose whether to combine the lines, then try again.",
        ));
    }
    if let Some(value) = body.get("mode")
        && value.as_str() != Some("auto")
        && value.as_str() != Some("manual")
    {
        return Err(ActionError::client(
            "Choose Auto or Manual, then try again.",
        ));
    }
    if let Some(value) = body.get("weights")
        && !value.is_object()
    {
        return Err(ActionError::client(
            "Set how much each line takes, then try again.",
        ));
    }
    let mut items = inner.lines();
    let mut on = inner
        .values()
        .get("combine")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut mode = inner.combine_mode();
    if let Some(value) = body.get("on").and_then(Value::as_bool) {
        on = value;
    }
    if let Some(value) = body.get("mode").and_then(Value::as_str) {
        mode = value.to_string();
    }
    if let Some(weights) = body.get("weights").and_then(Value::as_object) {
        for line in &mut items {
            if let Some(value) = weights.get(&line.id) {
                let number = value
                    .as_f64()
                    .filter(|n| n.is_finite() && (0.0..=1000.0).contains(n));
                let Some(number) = number else {
                    return Err(ActionError::client(
                        "Set how much each line takes, then try again.",
                    ));
                };
                line.weight = number;
            }
        }
    }
    if on && sharing_lines(&items).len() < 2 {
        return Err(ActionError::client(
            "Combining needs two lines that any app may use. Add a line, or let one take any app.",
        ));
    }
    let mut changes = Map::new();
    changes.insert("lines".to_string(), serde_json::to_value(&items)?);
    changes.insert("combine".to_string(), json!(on));
    changes.insert("combineMode".to_string(), json!(mode));
    inner.save_changes(changes)?;
    apply_policy_locked(inner)?;
    Ok(())
}

fn parse_proxy_input(raw: &Value, items: &[Line]) -> Result<Proxy, ActionError> {
    let map = raw
        .as_object()
        .ok_or_else(|| ActionError::client("Enter the proxy details, then try again."))?;
    let protocol = text(map.get("protocol")).trim().to_lowercase();
    if !matches!(protocol.as_str(), "socks5" | "http" | "https") {
        return Err(ActionError::client(
            "Choose SOCKS5, HTTP CONNECT, or HTTPS CONNECT.",
        ));
    }
    let server = valid_host_port(&text(map.get("server"))).ok_or_else(|| {
        ActionError::client("Enter the proxy server as host:port, like 127.0.0.1:1080.")
    })?;
    let mut server_name = String::new();
    if protocol == "https" {
        server_name = valid_server_name(&text(map.get("serverName")))
            .ok_or_else(|| ActionError::client("Enter a valid TLS server name."))?;
    }
    let raw_carrier = text(map.get("carrier")).trim().to_string();
    let carrier = if raw_carrier.is_empty() {
        "main".to_string()
    } else {
        raw_carrier
    };
    if carrier != "local" && carrier != "main" && !items.iter().any(|line| line.id == carrier) {
        return Err(ActionError::client(
            "Choose where the proxy connects from, then try again.",
        ));
    }
    let username = text(map.get("username")).trim().to_string();
    let password = text(map.get("password"));
    if username.encode_utf16().count() > 255 || password.encode_utf16().count() > 255 {
        return Err(ActionError::client(
            "Keep the proxy username and password under 255 characters.",
        ));
    }
    if !username.is_empty() || !password.is_empty() {
        return Err(ActionError::client(
            "Proxy sign-in needs the installed RouteX service to save it.",
        ));
    }
    let clear_auth = map.get("clearAuth").and_then(Value::as_bool) == Some(true);
    if clear_auth {
        // No saved credentials to clear in this slice.
    }
    Ok(Proxy {
        protocol: protocol.clone(),
        server,
        server_name,
        carrier,
        udp: map.get("udp").and_then(Value::as_bool) == Some(true) && protocol == "socks5",
        ipv6: map.get("ipv6").and_then(Value::as_bool) == Some(true),
        credentials_ref: String::new(),
        credentials_rev: 0,
    })
}

fn change_lines(
    core: &Core,
    inner: &mut Inner,
    action_path: &str,
    body: &Map<String, Value>,
    now: i64,
) -> Result<(), ActionError> {
    let mut items = inner.lines();
    let mut pins = inner.pins();
    let mut places = inner.places();
    let id = text(body.get("id"));
    let index = items.iter().position(|line| line.id == id);
    if action_path != "/api/lines/add" && action_path != "/api/lines/order" && index.is_none() {
        return Err(ActionError::client("That line isn’t there any more."));
    }
    let combining = inner
        .values()
        .get("combine")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut combine_next = combining;
    let mut added_id = String::new();
    let mut extra_changes = Map::new();
    let mut note = String::new();
    let mut restart_after = false;

    match action_path {
        "/api/lines/add" => {
            if items.len() >= 8 {
                return Err(ActionError::client("RouteX can use up to 8 lines."));
            }
            if let Some(proxy_value) = body.get("proxy").filter(|value| !value.is_null()) {
                let new_id = inner.next_line_id(&items, &core.line_id);
                let spec = parse_proxy_input(proxy_value, &items)?;
                let label = clean_line_label(body.get("label"), &spec.server, &items)?;
                let fallback = body
                    .get("fallback")
                    .and_then(Value::as_bool)
                    .unwrap_or(false);
                let cap = if let Some(value) = body.get("cap") {
                    if value.is_null() {
                        None
                    } else {
                        let cap = valid_cap(value).ok_or_else(|| {
                            ActionError::client(
                                "Set the data cap as an amount per day or per month, then try again.",
                            )
                        })?;
                        Some(cap)
                    }
                } else {
                    None
                };
                let line = Line {
                    id: new_id.clone(),
                    alias: format!("proxy:{new_id}"),
                    guid: None,
                    label: label.clone(),
                    kind: Some("proxy".to_string()),
                    metered: body.get("metered").and_then(Value::as_bool) == Some(true),
                    strict: false,
                    cap,
                    weight: 1.0,
                    vpn: false,
                    only_chosen: Some(true),
                    fallback: Some(fallback),
                    proxy: Some(spec),
                    addresses: Vec::new(),
                    extra: Map::new(),
                };
                note = format!("added {label} ({new_id})");
                added_id = new_id.clone();
                items.push(line);
                inner
                    .line_health
                    .insert(new_id, crate::health::LineHealth::default());
            } else {
                let alias = text(body.get("alias")).trim().to_string();
                if alias.is_empty() {
                    return Err(ActionError::client(
                        "That connection isn’t available. Check that it’s connected, then try again.",
                    ));
                }
                let new_id = inner.next_line_id(&items, &core.line_id);
                let vpn = body.get("vpn").and_then(Value::as_bool) == Some(true);
                let label = clean_line_label(body.get("label"), &alias, &items)?;
                let cap = if let Some(value) = body.get("cap") {
                    if value.is_null() {
                        None
                    } else {
                        let cap = valid_cap(value).ok_or_else(|| {
                            ActionError::client(
                                "Set the data cap as an amount per day or per month, then try again.",
                            )
                        })?;
                        Some(cap)
                    }
                } else {
                    None
                };
                let only_chosen = if vpn {
                    Some(
                        body.get("onlyChosen")
                            .and_then(Value::as_bool)
                            .unwrap_or(true),
                    )
                } else {
                    None
                };
                let fallback = if vpn {
                    Some(
                        body.get("fallback")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                    )
                } else {
                    body.get("fallback").and_then(Value::as_bool)
                };
                let kind = if vpn {
                    "vpn".to_string()
                } else {
                    body.get("kind")
                        .and_then(Value::as_str)
                        .unwrap_or("ethernet")
                        .to_string()
                };
                let line = Line {
                    id: new_id.clone(),
                    alias: alias.clone(),
                    guid: body.get("guid").and_then(Value::as_str).map(str::to_string),
                    label: label.clone(),
                    kind: Some(kind),
                    metered: body.get("metered").and_then(Value::as_bool) == Some(true),
                    strict: false,
                    cap,
                    weight: 1.0,
                    vpn,
                    only_chosen,
                    fallback,
                    proxy: None,
                    addresses: Vec::new(),
                    extra: Map::new(),
                };
                note = format!("added {label} ({alias})");
                added_id = new_id.clone();
                items.push(line);
                let mut health = crate::health::LineHealth::default();
                health.mark_up(Some(5.0));
                inner.line_health.insert(new_id, health);
            }
        }
        "/api/lines/remove" => {
            let index = index.expect("index checked");
            let removed = items.remove(index);
            if items.is_empty() {
                return Err(ActionError::client("RouteX needs at least one line."));
            }
            let mut has_non_proxy = false;
            let mut needs_non_local_carrier = false;
            for line in &items {
                match &line.proxy {
                    None => has_non_proxy = true,
                    Some(proxy) if proxy.carrier != "local" => needs_non_local_carrier = true,
                    Some(_) => {}
                }
            }
            if !has_non_proxy && needs_non_local_carrier {
                return Err(ActionError::client(
                    "Keep at least one connection before removing the line your proxy uses.",
                ));
            }
            for line in &mut items {
                if line
                    .proxy
                    .as_ref()
                    .is_some_and(|proxy| proxy.carrier == removed.id)
                    && let Some(proxy) = line.proxy.as_mut()
                {
                    proxy.carrier = "main".to_string();
                }
            }
            pins.0.retain(|pin| pin.line_id != removed.id);
            let ids: HashSet<String> = items.iter().map(|line| line.id.clone()).collect();
            let before_places = places.clone();
            places.retain_mut(|app| {
                app.places.retain(|place| ids.contains(&place.line));
                !app.places.is_empty()
            });
            if places != before_places {
                if places.is_empty() {
                    extra_changes.insert("appPlaces".to_string(), Settings::delete());
                } else {
                    extra_changes.insert("appPlaces".to_string(), serde_json::to_value(&places)?);
                }
            }
            inner.line_health.remove(&removed.id);
            note = format!("removed {} ({})", removed.label, removed.alias);
            combine_next = combining && sharing_lines(&items).len() >= 2;
        }
        "/api/lines/order" => {
            let ids = body
                .get("ids")
                .and_then(Value::as_array)
                .ok_or_else(|| ActionError::client("The lines changed meanwhile. Try again."))?;
            if ids.len() != items.len() {
                return Err(ActionError::client(
                    "The lines changed meanwhile. Try again.",
                ));
            }
            let mut seen = HashSet::new();
            let mut next = Vec::with_capacity(items.len());
            for value in ids {
                let key = value.as_str().ok_or_else(|| {
                    ActionError::client("The lines changed meanwhile. Try again.")
                })?;
                if !seen.insert(key.to_string()) {
                    return Err(ActionError::client(
                        "The lines changed meanwhile. Try again.",
                    ));
                }
                let found = items
                    .iter()
                    .find(|line| line.id == key)
                    .cloned()
                    .ok_or_else(|| {
                        ActionError::client("The lines changed meanwhile. Try again.")
                    })?;
                next.push(found);
            }
            let names: Vec<String> = next.iter().map(|line| line.label.clone()).collect();
            note = format!("line order: {}", names.join(", "));
            items = next;
        }
        "/api/lines/update" => {
            let index = index.expect("index checked");
            let mut next = items[index].clone();
            if let Some(value) = body.get("label") {
                let label = text(Some(value)).trim().to_string();
                if label.is_empty() || label.encode_utf16().count() > 40 {
                    return Err(ActionError::client(
                        "Give the line a name of up to 40 characters.",
                    ));
                }
                next.label = label;
            }
            if let Some(value) = body.get("metered") {
                let metered = value.as_bool().ok_or_else(|| {
                    ActionError::client("Choose whether this line costs data, then try again.")
                })?;
                next.metered = metered;
            }
            if let Some(value) = body.get("strict") {
                let strict = value.as_bool().ok_or_else(|| {
                    ActionError::client("Choose which apps may use this line, then try again.")
                })?;
                if next.is_virtual() {
                    return Err(ActionError::client(
                        "Use Only chosen apps on VPN or proxy lines.",
                    ));
                }
                let primary = items.iter().position(|line| !line.is_virtual());
                if strict && primary == Some(index) {
                    return Err(ActionError::client(
                        "The main line carries every app without a line of its own, so it can’t be kept to chosen apps.",
                    ));
                }
                next.strict = strict;
            }
            if let Some(value) = body.get("onlyChosen") {
                let only = value.as_bool().ok_or_else(|| {
                    ActionError::client("Choose which apps may use this line, then try again.")
                })?;
                if !next.is_virtual() {
                    return Err(ActionError::client(
                        "Only VPN and proxy lines use Only apps I choose.",
                    ));
                }
                next.only_chosen = Some(only);
                if !only {
                    for (j, line) in items.iter_mut().enumerate() {
                        if j != index && line.is_virtual() {
                            line.only_chosen = Some(true);
                        }
                    }
                }
            }
            if let Some(value) = body.get("fallback") {
                let fallback = value.as_bool().ok_or_else(|| {
                    ActionError::client(
                        "Choose whether apps may fall back to other lines, then try again.",
                    )
                })?;
                next.fallback = Some(fallback);
            }
            if let Some(value) = body.get("proxy") {
                if next.proxy.is_none() {
                    return Err(ActionError::client(
                        "Only proxy lines have proxy server settings.",
                    ));
                }
                next.proxy = Some(parse_proxy_input(value, &items)?);
            }
            if let Some(value) = body.get("cap") {
                if value.is_null() {
                    next.cap = None;
                } else {
                    next.cap = Some(valid_cap(value).ok_or_else(|| {
                        ActionError::client(
                            "Set the data cap as an amount per day or per month, then try again.",
                        )
                    })?);
                }
            }
            items[index] = next;
            // The main physical line carries all unassigned apps and is never strict.
            if let Some(line) = items.iter_mut().find(|line| !line.is_virtual()) {
                line.strict = false;
            }
            combine_next = combining && sharing_lines(&items).len() >= 2;
        }
        _ => return Err(ActionError::internal("unknown line action")),
    }

    let mut changes = Map::new();
    changes.insert("lines".to_string(), serde_json::to_value(&items)?);
    changes.insert("appLines".to_string(), serde_json::to_value(&pins)?);
    changes.insert("combine".to_string(), json!(combine_next));
    for (key, value) in extra_changes {
        changes.insert(key, value);
    }
    inner.save_changes(changes)?;
    let _ = added_id;
    apply_policy_locked(inner)?;
    if !note.is_empty() {
        inner.push_event(now, "line", "", &note);
    }
    if !core.service_mode
        && action_path != "/api/lines/update"
        && inner.engine.snapshot().state() != "off"
    {
        restart_after = true;
    }
    if restart_after {
        restart_routing_locked(inner)?;
    }
    Ok(())
}

fn set_app_line(inner: &mut Inner, body: &Map<String, Value>) -> Result<(), ActionError> {
    let path = text(body.get("path"));
    if let Some(block) = body.get("block") {
        let on = block
            .as_bool()
            .ok_or_else(|| ActionError::client("Choose an app, then try again."))?;
        if path.is_empty() {
            return Err(ActionError::client("Choose an app, then try again."));
        }
        return set_app_blocked(inner, &path, on);
    }
    let line_value = body.get("line").cloned().unwrap_or(Value::Null);
    if path.is_empty() || !(line_value.is_null() || line_value.is_string()) {
        return Err(ActionError::client(
            "Choose an app and a line, then try again.",
        ));
    }
    let line_id = if line_value.is_null() {
        None
    } else {
        Some(line_value.as_str().unwrap_or("").to_string())
    };
    if let Some(id) = &line_id
        && (id.is_empty() || !inner.lines().iter().any(|line| &line.id == id))
    {
        return Err(ActionError::field(
            "line",
            "That line isn’t there any more.",
        ));
    }
    let key = app_key(&path);
    let mut pins = inner.pins();
    pins.0.retain(|pin| app_key(&pin.path) != key);
    if let Some(id) = &line_id {
        pins.0.push(Pin {
            path: path.clone(),
            line_id: id.clone(),
        });
    }
    let mut changes = Map::new();
    changes.insert("appLines".to_string(), serde_json::to_value(&pins)?);
    let was_blocked = inner
        .blocked_apps()
        .iter()
        .any(|saved| app_key(saved) == key);
    if was_blocked {
        let blocked: Vec<String> = inner
            .blocked_apps()
            .into_iter()
            .filter(|saved| app_key(saved) != key)
            .collect();
        let value = if blocked.is_empty() {
            Settings::delete()
        } else {
            json!(blocked)
        };
        changes.insert("blockedApps".to_string(), value);
    }
    inner.save_changes(changes)?;
    apply_policy_locked(inner)?;
    Ok(())
}

fn set_app_blocked(inner: &mut Inner, path: &str, on: bool) -> Result<(), ActionError> {
    let key = app_key(path);
    let mut blocked = inner.blocked_apps();
    let was = blocked.iter().any(|saved| app_key(saved) == key);
    if on == was {
        return Ok(());
    }
    if on {
        blocked.push(path.to_string());
    } else {
        blocked.retain(|saved| app_key(saved) != key);
    }
    let value = if blocked.is_empty() {
        Settings::delete()
    } else {
        json!(blocked)
    };
    let mut changes = Map::new();
    changes.insert("blockedApps".to_string(), value);
    inner.save_changes(changes)?;
    apply_policy_locked(inner)?;
    Ok(())
}

fn split_port(site: &str) -> (String, String, bool) {
    if let Some(rest) = site.strip_prefix('[') {
        if let Some(end) = rest.find(']') {
            let host = rest[..end].to_string();
            let tail = &rest[end + 1..];
            if let Some(port) = tail.strip_prefix(':') {
                return (host, port.to_string(), true);
            }
            if tail.is_empty() {
                return (host, String::new(), false);
            }
        }
        return (site.to_string(), String::new(), false);
    }
    if site.matches(':').count() == 1 {
        let (host, port) = site.split_once(':').unwrap_or((site, ""));
        return (host.to_string(), port.to_string(), true);
    }
    (site.to_string(), String::new(), false)
}

fn parse_ports(text: &str) -> Option<(u16, u16)> {
    let (first, last, is_range) = match text.split_once('-') {
        Some((first, last)) => (first.trim(), Some(last.trim()), true),
        None => (text.trim(), None, false),
    };
    let from: u16 = first.parse().ok()?;
    if from == 0 {
        return None;
    }
    let to = match last {
        Some(last) if is_range => {
            let to: u16 = last.parse().ok()?;
            if to < from {
                return None;
            }
            to
        }
        _ => from,
    };
    Some((from, to))
}

fn parse_place(site_raw: &str, port_raw: &str) -> Result<Place, ActionError> {
    let mut site = site_raw.trim().to_string();
    let mut port = port_raw.trim().to_string();
    if site.contains("://") {
        let rest = site.split_once("://").map(|(_, rest)| rest).unwrap_or("");
        let authority = rest.split('/').next().unwrap_or("");
        let host = authority.rsplit('@').next().unwrap_or(authority);
        if host.is_empty() {
            return Err(ActionError::field("site", PLACE_WHERE_ERROR));
        }
        site = host.to_string();
    }
    let (host, after, has_port) = split_port(&site);
    if has_port {
        if after.is_empty() || (!port.is_empty() && port != after) {
            return Err(ActionError::field("port", PLACE_PORT_ERROR));
        }
        port = after;
    }
    site = host;
    let (port_from, port_to) = if port.is_empty() {
        (0, 0)
    } else {
        let (from, to) =
            parse_ports(&port).ok_or_else(|| ActionError::field("port", PLACE_PORT_ERROR))?;
        (from, to)
    };
    let mut place = Place {
        name: String::new(),
        prefix: None,
        port_from,
        port_to,
        line: String::new(),
    };
    if site.is_empty() {
        if port.is_empty() {
            return Err(ActionError::field("site", PLACE_WHERE_ERROR));
        }
    } else if site.contains('/') {
        let prefix =
            IpPrefix::parse(&site).map_err(|_| ActionError::field("site", PLACE_WHERE_ERROR))?;
        place.prefix = Some(prefix.masked());
    } else if let Ok(addr) = site.parse::<IpAddr>() {
        let addr = match addr {
            IpAddr::V6(v6) => v6
                .to_ipv4_mapped()
                .map(IpAddr::V4)
                .unwrap_or(IpAddr::V6(v6)),
            other => other,
        };
        let bits = if addr.is_ipv4() { 32 } else { 128 };
        place.prefix = Some(IpPrefix { addr, bits });
    } else {
        let candidate = site.strip_prefix("*.").unwrap_or(&site);
        let name =
            clean_name(candidate).ok_or_else(|| ActionError::field("site", PLACE_WHERE_ERROR))?;
        if !name.contains('.') {
            return Err(ActionError::field("site", PLACE_WHERE_ERROR));
        }
        place.name = name;
    }
    Ok(place)
}

fn change_places(inner: &mut Inner, body: &Map<String, Value>) -> Result<(), ActionError> {
    let path = text(body.get("path"));
    let remove = body.get("remove").and_then(Value::as_bool) == Some(true);
    let line_id = text(body.get("line"));
    if path.is_empty() || (!remove && line_id.is_empty()) {
        return Err(ActionError::client(
            "Choose an app and a line, then try again.",
        ));
    }
    let mut place = parse_place(&text(body.get("site")), &text(body.get("port")))?;
    place.line = line_id.clone();
    let known = inner.lines().iter().any(|line| line.id == line_id);
    if !remove && !known {
        return Err(ActionError::client("That line isn’t there any more."));
    }
    let key = app_key(&path);
    let list: Vec<AppPlaces> = inner
        .values()
        .get("appPlaces")
        .cloned()
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_default();
    let mut others = Vec::new();
    let mut mine = Vec::new();
    let mut at: Option<usize> = None;
    let mut total = 0usize;
    for app in list {
        if app_key(&app.path) == key {
            if at.is_none() {
                at = Some(others.len());
            }
            mine.extend(app.places);
        } else {
            total += app.places.len();
            others.push(app);
        }
    }
    let found = mine.iter().position(|existing| {
        let mut a = existing.clone();
        let mut b = place.clone();
        a.line.clear();
        b.line.clear();
        a == b
    });
    match (remove, found) {
        (true, None) => return Ok(()),
        (true, Some(index)) => {
            mine.remove(index);
        }
        (false, Some(index)) => {
            mine[index] = place;
        }
        (false, None) => {
            if mine.len() >= MAX_PLACES_PER_APP {
                return Err(ActionError::client(format!(
                    "An app can have up to {MAX_PLACES_PER_APP} places."
                )));
            }
            if total + mine.len() >= MAX_PLACES {
                return Err(ActionError::client(format!(
                    "RouteX can keep up to {MAX_PLACES} places for all apps together."
                )));
            }
            mine.push(place);
        }
    }
    let mut next = others;
    if !mine.is_empty() {
        let index = at.unwrap_or(next.len()).min(next.len());
        next.insert(
            index,
            AppPlaces {
                path: path.clone(),
                places: mine,
            },
        );
    }
    let value = if next.is_empty() {
        Settings::delete()
    } else {
        serde_json::to_value(&next)?
    };
    let mut changes = Map::new();
    changes.insert("appPlaces".to_string(), value);
    inner.save_changes(changes)?;
    apply_policy_locked(inner)?;
    Ok(())
}

fn set_app_limit(inner: &mut Inner, body: &Map<String, Value>) -> Result<(), ActionError> {
    let path = text(body.get("path"));
    if path.is_empty() {
        return Err(ActionError::client("Choose an app, then try again."));
    }
    let switching = match body.get("on") {
        None | Some(Value::Null) => None,
        Some(Value::Bool(on)) => Some(*on),
        Some(_) => return Err(ActionError::client("Choose an app, then try again.")),
    };
    let key = app_key(&path);
    let saved = inner.limits();
    let mut others = Vec::new();
    let mut at: Option<usize> = None;
    let mut was: Option<RawLimit> = None;
    for limit in saved {
        if app_key(&limit.path) == key {
            if at.is_none() {
                at = Some(others.len());
                was = Some(limit);
            }
        } else {
            others.push(limit);
        }
    }
    let next = if let Some(on) = switching {
        let Some(was) = was else {
            return Err(ActionError::client("Enter a speed first, then try again."));
        };
        RawLimit {
            path: path.clone(),
            down: was.down,
            up: was.up,
            off: !on,
        }
    } else {
        let mut next = RawLimit {
            path: path.clone(),
            down: 0,
            up: 0,
            off: false,
        };
        for (name, target) in [("down", &mut next.down), ("up", &mut next.up)] {
            match body.get(name) {
                None | Some(Value::Null) => {}
                Some(value) => {
                    let Some(rate) = value.as_f64() else {
                        return Err(ActionError::field(name, "Enter only a number, like 500."));
                    };
                    if rate.is_nan() || rate < MIN_APP_LIMIT as f64 {
                        return Err(ActionError::field(
                            name,
                            "Use 10 KB/s or more. To stop the app completely, cut its internet access above.",
                        ));
                    }
                    if rate > MAX_APP_LIMIT as f64 {
                        return Err(ActionError::field(
                            name,
                            "No line is that fast. Leave it empty for no limit.",
                        ));
                    }
                    *target = rate.round() as i64;
                }
            }
        }
        next
    };
    let remove = next.down == 0 && next.up == 0;
    if remove && at.is_none() {
        return Ok(());
    }
    let mut limits = others;
    if !remove {
        let index = at.unwrap_or(limits.len()).min(limits.len());
        limits.insert(index, next);
    }
    let value = if limits.is_empty() {
        Settings::delete()
    } else {
        serde_json::to_value(&limits)?
    };
    let mut changes = Map::new();
    changes.insert("appLimits".to_string(), value);
    inner.save_changes(changes)?;
    apply_policy_locked(inner)?;
    Ok(())
}

fn change_settings(
    core: &Core,
    inner: &mut Inner,
    body: &Map<String, Value>,
) -> Result<(), ActionError> {
    for key in ["checkForUpdates", "autostart", "startRouting"] {
        if let Some(value) = body.get(key)
            && !value.is_boolean()
        {
            return Err(ActionError::client(match key {
                "autostart" => "Choose whether RouteX opens when Windows starts, then try again.",
                "startRouting" => "Choose whether routing starts with RouteX, then try again.",
                _ => "Choose whether to check for updates, then try again.",
            }));
        }
    }
    let mut changes = Map::new();
    if let Some(value) = body.get("probeTargets") {
        let list = value.as_array().ok_or_else(|| {
            ActionError::client("Enter one to 4 test addresses as address:port, like 1.1.1.1:443.")
        })?;
        let mut valid = !list.is_empty() && list.len() <= 4;
        let mut seen = HashSet::new();
        let mut targets = Vec::new();
        for item in list {
            let entry = text(Some(item));
            let trimmed = entry.trim();
            let parsed = trimmed.parse::<SocketAddrV4>().ok();
            if parsed.is_none() || parsed.is_some_and(|addr| addr.port() == 0) {
                valid = false;
            }
            if seen.insert(trimmed.to_string()) {
                targets.push(trimmed.to_string());
            }
        }
        if !valid {
            return Err(ActionError::client(
                "Enter one to 4 test addresses as address:port, like 1.1.1.1:443.",
            ));
        }
        changes.insert("probeTargets".to_string(), json!(targets));
        changes.insert("probeTargetsCustom".to_string(), json!(true));
    }
    if let Some(value) = body.get("theme") {
        match value.as_str() {
            Some("dark") | Some("light") => {
                changes.insert("theme".to_string(), value.clone());
            }
            Some("system") => {
                changes.insert("theme".to_string(), Settings::delete());
            }
            _ => {
                return Err(ActionError::client(
                    "Choose Dark, Light or Like Windows, then try again.",
                ));
            }
        }
    }
    if let Some(on) = body.get("autostart").and_then(Value::as_bool) {
        if !core.autostart_allowed {
            return Err(ActionError::client(
                "Starting with Windows needs RouteX installed from its installer.",
            ));
        }
        inner.autostart = Some(on);
    }
    if let Some(value) = body.get("startRouting") {
        changes.insert("startRouting".to_string(), value.clone());
    }
    if let Some(value) = body.get("checkForUpdates") {
        changes.insert("checkForUpdates".to_string(), value.clone());
        if value.as_bool() == Some(false) {
            inner.update_offer = None;
        }
    }
    if !changes.is_empty() {
        inner.save_changes(changes)?;
    }
    Ok(())
}
