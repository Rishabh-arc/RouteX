use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use routex_types::apps::Pins;
use routex_types::lines::Line as LineModel;
use routex_types::shares::Shares;

use crate::DomainError;
use crate::limits::{AppLimit, validate_app_limit};
use crate::places::{Destination, Place, Places, compile_places};

pub const FIBONACCI: u64 = 0x9E3779B97F4A7C15;
pub const MIN_APP_LIMIT: i64 = crate::limits::MIN_APP_LIMIT;

pub const ERR_BLOCKED: &str = "app is pinned to a blocked line";
pub const ERR_APP_BLOCKED: &str = "app is cut off from the internet";
pub const ERR_IPV6: &str = "IPv6 is disabled";

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProxyLine {
    pub protocol: String,
    pub server: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub server_name: String,
    pub carrier: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub udp: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub credentials_ref: String,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub credentials_rev: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PolicyLine {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub interface: String,
    #[serde(default)]
    pub addresses: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub vpn: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy: Option<ProxyLine>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    pub lines: Vec<PolicyLine>,
    #[serde(default)]
    pub app_lines: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub places: BTreeMap<String, Vec<Place>>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocked_apps: Vec<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub app_limits: BTreeMap<String, AppLimit>,
    #[serde(default)]
    pub combine: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto_balance: bool,
    #[serde(default)]
    pub shares: BTreeMap<String, u64>,
    #[serde(default)]
    pub lanes: BTreeMap<String, String>,
    #[serde(default)]
    pub blocked: Vec<String>,
    #[serde(default)]
    pub ipv6: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Revision {
    #[serde(rename = "n")]
    pub number: u64,
    pub hash: String,
    pub config: Config,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Applied {
    #[serde(rename = "n")]
    pub number: u64,
    pub hash: String,
    pub point: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Decision {
    pub lane: String,
    pub line: String,
    pub revision: u64,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Prediction {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub line: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub distribution: BTreeMap<String, f64>,
    #[serde(default, skip_serializing_if = "is_false")]
    pub blocked: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PolicyLimit {
    pub path: String,
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub down: i64,
    #[serde(default, skip_serializing_if = "is_zero_i64")]
    pub up: i64,
    #[serde(default, skip_serializing_if = "is_false")]
    pub off: bool,
}

fn is_zero_i64(value: &i64) -> bool {
    *value == 0
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AppPlaces {
    pub path: String,
    pub places: Vec<Place>,
}

/// The policy sent to the engine, matching internal/control/engine.Policy.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct Policy {
    pub lines: Vec<LineModel>,
    pub app_lines: Pins,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<AppPlaces>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub blocked_apps: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub limits: Vec<PolicyLimit>,
    #[serde(default)]
    pub combine: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub auto_balance: bool,
    #[serde(default)]
    pub shares: Shares,
    #[serde(default)]
    pub blocked: Vec<String>,
    #[serde(default)]
    pub lanes: BTreeMap<String, String>,
    #[serde(default)]
    pub ipv6: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ShareTarget {
    pub lane: String,
    pub line: String,
    pub weight: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Slice {
    lane: String,
    line: String,
    end: u64,
    last: bool,
    weight: u64,
}

#[derive(Debug, Clone, Default)]
pub struct Owner {
    pub app_id: String,
    pub ambiguous: bool,
}

type Picker<'a> = Option<&'a mut dyn FnMut(&[ShareTarget], u64) -> Option<ShareTarget>>;

pub struct Compiled {
    config: Config,
    revision: u64,
    blocked: HashSet<String>,
    blocked_apps: HashSet<String>,
    slices: Vec<Slice>,
    total: u64,
    places: std::collections::HashMap<String, Places>,
    named: bool,
}

pub fn hash(c: &Config) -> String {
    let bytes = serde_json::to_vec(c).expect("policy config serializes");
    let digest = Sha256::digest(&bytes);
    let mut out = String::with_capacity(digest.len() * 2);
    for byte in digest {
        use std::fmt::Write as _;
        let _ = write!(&mut out, "{byte:02x}");
    }
    out
}

pub fn compile(revision: &Revision) -> Result<Compiled, DomainError> {
    if revision.number == 0 || revision.hash != hash(&revision.config) {
        return Err(DomainError::new("invalid revision number or hash"));
    }
    let mut config = revision.config.clone();
    if config.lines.is_empty() || config.lines.len() > 255 {
        return Err(DomainError::new("need 1 to 255 lines"));
    }
    let mut ids: HashSet<String> = HashSet::new();
    for line in &config.lines {
        if line.id.is_empty() || line.id.len() > 64 || !ids.insert(line.id.clone()) {
            return Err(DomainError::new("invalid or duplicate line"));
        }
    }
    let mut blocked: HashSet<String> = HashSet::new();
    let can_block_main = config.lines[0].vpn || config.lines[0].proxy.is_some();
    let main_id = config.lines[0].id.clone();
    for id in &config.blocked {
        if !ids.contains(id) || (*id == main_id && !can_block_main) {
            return Err(DomainError::new("invalid blocked line"));
        }
        blocked.insert(id.clone());
    }
    for line in &config.lines {
        if config
            .lanes
            .get(&line.id)
            .is_none_or(|target| target.is_empty())
        {
            config.lanes.insert(line.id.clone(), line.id.clone());
        }
        let target = config.lanes.get(&line.id).cloned().unwrap_or_default();
        if !ids.contains(&target) {
            return Err(DomainError::new("unknown lane target"));
        }
    }
    for (lane, target) in &config.lanes {
        if !ids.contains(lane) || !ids.contains(target) {
            return Err(DomainError::new("unknown lane"));
        }
    }
    for (app, id) in &config.app_lines {
        if app.is_empty() || app.len() > 512 || !ids.contains(id) {
            return Err(DomainError::new("invalid app pin"));
        }
    }
    let mut blocked_apps: HashSet<String> = HashSet::new();
    for app in &config.blocked_apps {
        if app.is_empty() || app.len() > 512 {
            return Err(DomainError::new("invalid blocked app"));
        }
        blocked_apps.insert(app.clone());
    }
    for (app, limit) in &config.app_limits {
        validate_app_limit(app, limit)?;
    }
    let (places, named) = compile_places(&config.places, &ids)?;
    let mut total = 0u64;
    for (id, weight) in &config.shares {
        if !ids.contains(id) || (*weight != 0 && blocked.contains(id)) {
            return Err(DomainError::new("invalid sharing line"));
        }
        total = total
            .checked_add(*weight)
            .ok_or_else(|| DomainError::new("share total overflows"))?;
    }
    let mut slices = Vec::new();
    let mut cumulative = 0u64;
    for line in &config.lines {
        let weight = config.shares.get(&line.id).copied().unwrap_or(0);
        if weight == 0 {
            continue;
        }
        cumulative += weight;
        let last = cumulative == total;
        let end = if !last {
            (((cumulative as u128) << 64) / (total as u128)) as u64
        } else {
            0
        };
        slices.push(Slice {
            lane: line.id.clone(),
            line: config.lanes.get(&line.id).cloned().unwrap_or_default(),
            end,
            last,
            weight,
        });
    }
    Ok(Compiled {
        config,
        revision: revision.number,
        blocked,
        blocked_apps,
        slices,
        total,
        places,
        named,
    })
}

impl Compiled {
    pub fn config(&self) -> &Config {
        &self.config
    }

    pub fn app_limits(&self) -> &BTreeMap<String, AppLimit> {
        &self.config.app_limits
    }

    pub fn auto_balance(&self) -> bool {
        self.config.auto_balance && self.config.combine && self.total != 0
    }

    pub fn share_targets(&self) -> Vec<ShareTarget> {
        if !self.config.combine || self.total == 0 {
            return Vec::new();
        }
        self.slices
            .iter()
            .filter(|slice| {
                !self.blocked.contains(&slice.lane) && !self.blocked.contains(&slice.line)
            })
            .map(|slice| ShareTarget {
                lane: slice.lane.clone(),
                line: slice.line.clone(),
                weight: slice.weight,
            })
            .collect()
    }

    pub fn decide(
        &self,
        owner: &Owner,
        source_port: u16,
        ipv6: bool,
        k: u64,
    ) -> Result<Decision, DomainError> {
        let (decision, _) =
            self.decide_with(owner, source_port, ipv6, &Destination::default(), k, None)?;
        Ok(decision)
    }

    pub fn decide_with(
        &self,
        owner: &Owner,
        source_port: u16,
        ipv6: bool,
        to: &Destination,
        k: u64,
        pick: Picker<'_>,
    ) -> Result<(Decision, bool), DomainError> {
        if !owner.app_id.is_empty() && self.blocked_apps.contains(&owner.app_id) {
            return Err(DomainError::new(ERR_APP_BLOCKED));
        }
        if ipv6 && !self.config.ipv6 {
            return Err(DomainError::new(ERR_IPV6));
        }
        let mut lane = self
            .config
            .app_lines
            .get(&owner.app_id)
            .cloned()
            .unwrap_or_default();
        let mut pinned = !lane.is_empty();
        if let Some(places) = self.places.get(&owner.app_id)
            && !owner.ambiguous
            && let Some(place) = places.match_destination(to)
        {
            lane = place.line.clone();
            pinned = false;
        }
        if !lane.is_empty() && self.blocked.contains(&lane) {
            return Err(DomainError::new(ERR_BLOCKED));
        }
        let mut combined = false;
        if lane.is_empty() {
            lane = self.config.lines[0].id.clone();
            if self.config.combine && !owner.ambiguous && source_port >= 1024 && self.total != 0 {
                if self.config.auto_balance
                    && let Some(pick_fn) = pick
                {
                    let targets = self.share_targets();
                    if !targets.is_empty()
                        && let Some(chosen) = pick_fn(&targets, k)
                    {
                        lane = chosen.lane;
                        combined = true;
                    }
                }
                if !combined {
                    let position = k.wrapping_mul(FIBONACCI);
                    for slice in &self.slices {
                        if slice.last || position < slice.end {
                            lane = slice.lane.clone();
                            combined = true;
                            break;
                        }
                    }
                }
            }
        }
        if self.blocked.contains(&lane) {
            return Err(DomainError::new(ERR_BLOCKED));
        }
        let mut line = lane.clone();
        if !pinned {
            line = self
                .config
                .lanes
                .get(&lane)
                .cloned()
                .ok_or_else(|| DomainError::new(format!("no target for lane {lane}")))?;
        }
        if self.blocked.contains(&line) {
            return Err(DomainError::new(ERR_BLOCKED));
        }
        Ok((
            Decision {
                lane,
                line,
                revision: self.revision,
            },
            combined,
        ))
    }

    pub fn predict(&self, app: &str) -> Prediction {
        if !app.is_empty() && self.blocked_apps.contains(app) {
            return Prediction {
                blocked: true,
                ..Prediction::default()
            };
        }
        if let Some(lane) = self
            .config
            .app_lines
            .get(app)
            .filter(|lane| !lane.is_empty())
        {
            return Prediction {
                line: Some(lane.clone()),
                blocked: self.blocked.contains(lane),
                ..Prediction::default()
            };
        }
        if self.config.combine && self.total != 0 {
            let mut distribution: BTreeMap<String, f64> = BTreeMap::new();
            for slice in &self.slices {
                *distribution.entry(slice.line.clone()).or_insert(0.0) +=
                    slice.weight as f64 / self.total as f64;
            }
            return Prediction {
                distribution,
                ..Prediction::default()
            };
        }
        let main = &self.config.lines[0].id;
        let line = self.config.lanes.get(main).cloned().unwrap_or_default();
        Prediction {
            line: Some(line.clone()),
            blocked: self.blocked.contains(main) || self.blocked.contains(&line),
            ..Prediction::default()
        }
    }

    pub fn ipv6(&self) -> bool {
        self.config.ipv6
    }

    pub fn named(&self) -> bool {
        self.named
    }

    pub fn wants_name(&self, owner: &Owner) -> bool {
        self.places
            .get(&owner.app_id)
            .is_some_and(|places| places.has_names())
            && !owner.ambiguous
    }

    pub fn has_line(&self, id: &str) -> bool {
        self.config.lanes.contains_key(id)
    }

    pub fn addresses(&self, line: &str) -> &[String] {
        self.config
            .lines
            .iter()
            .find(|item| item.id == line)
            .and_then(|item| item.addresses.as_deref())
            .unwrap_or(&[])
    }
}
