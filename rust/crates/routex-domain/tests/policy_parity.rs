use std::collections::BTreeMap;
use std::net::SocketAddr;
use std::str::FromStr;

use routex_domain::limits::AppLimit;
use routex_domain::places::Destination;
use routex_domain::policy::{
    Compiled, Decision, Owner, Prediction, Revision, ShareTarget, compile,
};
use routex_types::fixture::fixture;
use serde::Serialize;
use serde_json::{Value, json};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct FlowView {
    app_id: String,
    source_port: u16,
    ipv6: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    destination: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    k: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    decision: Option<Decision>,
    combined: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct ShareTargetView {
    lane: String,
    line: String,
    weight: u64,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Summary {
    ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    n: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    hash: Option<String>,
    auto_balance: bool,
    ipv6: bool,
    named: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    app_limits: Option<BTreeMap<String, AppLimit>>,
    share_targets: Vec<ShareTargetView>,
    predictions: BTreeMap<String, Prediction>,
    decisions: Vec<FlowView>,
}

fn empty_summary(ok: bool, error: Option<String>) -> Summary {
    Summary {
        ok,
        error,
        n: None,
        hash: None,
        auto_balance: false,
        ipv6: false,
        named: false,
        app_limits: None,
        share_targets: Vec::new(),
        predictions: BTreeMap::new(),
        decisions: Vec::new(),
    }
}

fn run_fixture(name: &str) -> (Summary, Value) {
    let doc = fixture("policy", name);
    let revision: Revision =
        serde_json::from_value(doc["input"]["revision"].clone()).expect("revision");
    let expected = doc["expected"].clone();
    let summary = match compile(&revision) {
        Err(err) => empty_summary(false, Some(err.to_string())),
        Ok(policy) => {
            let mut summary = empty_summary(true, None);
            summary.n = Some(revision.number);
            summary.hash = Some(revision.hash.clone());
            summary.auto_balance = policy.auto_balance();
            summary.ipv6 = policy.ipv6();
            summary.named = policy.named();
            if !policy.app_limits().is_empty() {
                summary.app_limits = Some(policy.app_limits().clone());
            }
            summary.share_targets = policy
                .share_targets()
                .into_iter()
                .map(|target: ShareTarget| ShareTargetView {
                    lane: target.lane,
                    line: target.line,
                    weight: target.weight,
                })
                .collect();
            for app in doc["input"]["predictApps"].as_array().into_iter().flatten() {
                let app = app.as_str().unwrap().to_string();
                summary
                    .predictions
                    .insert(app.clone(), policy.predict(&app));
            }
            for flow in doc["input"]["flows"].as_array().into_iter().flatten() {
                summary.decisions.push(run_flow(&policy, flow));
            }
            summary
        }
    };
    (summary, expected)
}

fn run_flow(policy: &Compiled, flow: &Value) -> FlowView {
    let app = flow["appId"].as_str().unwrap_or("").to_string();
    let source_port = flow["sourcePort"].as_u64().unwrap() as u16;
    let ipv6 = flow["ipv6"].as_bool().unwrap_or(false);
    let destination = flow["destination"].as_str().map(str::to_string);
    let name = flow["name"]
        .as_str()
        .filter(|name| !name.is_empty())
        .map(str::to_string);
    let k = flow["k"].as_u64().unwrap_or(0);
    let parsed_destination = destination.as_deref().map(|text| {
        let addr = SocketAddr::from_str(text).expect("destination socket address");
        Destination {
            addr_port: Some((addr.ip(), addr.port())),
            name: name.clone().unwrap_or_default(),
        }
    });
    let to = parsed_destination.unwrap_or_else(|| Destination {
        addr_port: None,
        name: name.clone().unwrap_or_default(),
    });
    let owner = Owner {
        app_id: app.clone(),
        ambiguous: false,
    };
    let result = policy.decide_with(&owner, source_port, ipv6, &to, k, None);
    let (decision, combined, error) = match result {
        Ok((decision, combined)) => (Some(decision), combined, None),
        Err(err) => (None, false, Some(err.to_string())),
    };
    FlowView {
        app_id: app,
        source_port,
        ipv6,
        destination,
        name,
        k,
        decision,
        combined,
        error,
    }
}

#[test]
fn policy_fixtures_match_go() {
    for name in [
        "single_line",
        "two_lines_auto_shares",
        "pins_places_blocked_limits",
        "invalid_duplicate_line",
        "invalid_app_limit",
    ] {
        let (summary, expected) = run_fixture(name);
        assert_eq!(
            serde_json::to_value(&summary).unwrap(),
            expected,
            "fixture {name}"
        );
    }
}

#[test]
fn hash_matches_fixture_for_known_config() {
    let doc = fixture("policy", "single_line");
    let revision: Revision = serde_json::from_value(doc["input"]["revision"].clone()).unwrap();
    assert_eq!(routex_domain::policy::hash(&revision.config), revision.hash);
}

#[test]
fn invalid_revision_number_and_hash_are_rejected() {
    let doc = fixture("policy", "single_line");
    let mut revision: Revision = serde_json::from_value(doc["input"]["revision"].clone()).unwrap();
    revision.number = 0;
    assert_eq!(
        compile(&revision).err().unwrap().to_string(),
        "invalid revision number or hash"
    );
    revision.number = 1;
    revision.hash = "bad".to_string();
    assert_eq!(
        compile(&revision).err().unwrap().to_string(),
        "invalid revision number or hash"
    );
}

#[test]
fn blocked_and_ipv6_errors_match_go_messages() {
    assert_eq!(
        routex_domain::policy::ERR_BLOCKED,
        "app is pinned to a blocked line"
    );
    assert_eq!(
        routex_domain::policy::ERR_APP_BLOCKED,
        "app is cut off from the internet"
    );
    assert_eq!(routex_domain::policy::ERR_IPV6, "IPv6 is disabled");
    let _ = json!({});
}
