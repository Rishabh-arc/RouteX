use std::collections::{BTreeMap, HashSet};

use chrono::{Datelike, Days, Local, NaiveDate, Offset, TimeZone as _, Utc};
use chrono_tz::Tz;
use routex_types::lines::{Cap, Line};
use serde::{Deserialize, Serialize};
use std::str::FromStr;

use crate::DomainError;

pub const BUSY_BYTES_PER_SECOND: f64 = 256.0 * 1024.0;
pub const PEAK_HALF_LIFE_MS: i64 = 2 * 60 * 60000;
pub const HISTORY_FILE: &str = "usage-history.json";
pub const HISTORY_RETENTION_DAYS: i64 = 31;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Zone {
    Utc,
    Named(Tz),
    Local,
}

impl Zone {
    pub fn parse(name: &str) -> Result<Self, DomainError> {
        if name.eq_ignore_ascii_case("local") {
            return Ok(Zone::Local);
        }
        if name == "UTC" || name == "Etc/UTC" {
            return Ok(Zone::Utc);
        }
        Tz::from_str(name)
            .map(Zone::Named)
            .map_err(|_| DomainError::new(format!("unknown time zone: {name}")))
    }

    fn offset_at(&self, utc_seconds: i64) -> i32 {
        match self {
            Zone::Utc => 0,
            Zone::Named(tz) => {
                let instant = Utc
                    .timestamp_opt(utc_seconds, 0)
                    .single()
                    .expect("valid timestamp");
                instant.with_timezone(tz).offset().fix().local_minus_utc()
            }
            Zone::Local => Local
                .timestamp_opt(utc_seconds, 0)
                .single()
                .map(|instant| instant.offset().fix().local_minus_utc())
                .unwrap_or(0),
        }
    }

    fn local_naive_at(&self, utc_seconds: i64) -> chrono::NaiveDateTime {
        match self {
            Zone::Utc => Utc
                .timestamp_opt(utc_seconds, 0)
                .single()
                .expect("valid timestamp")
                .naive_utc(),
            Zone::Named(tz) => Utc
                .timestamp_opt(utc_seconds, 0)
                .single()
                .expect("valid timestamp")
                .with_timezone(tz)
                .naive_local(),
            Zone::Local => Local
                .timestamp_opt(utc_seconds, 0)
                .single()
                .map(|instant| instant.naive_local())
                .unwrap_or_else(|| {
                    Utc.timestamp_opt(utc_seconds, 0)
                        .single()
                        .expect("valid timestamp")
                        .naive_utc()
                }),
        }
    }

    fn local_date_at(&self, utc_seconds: i64) -> NaiveDate {
        self.local_naive_at(utc_seconds).date()
    }

    pub fn date_key(&self, now_ms: i64) -> String {
        self.local_date_at(now_ms.div_euclid(1000))
            .format("%Y-%m-%d")
            .to_string()
    }

    fn midnight_seconds(&self, year: i32, month: u32, day: u32) -> i64 {
        let wall_date = NaiveDate::from_ymd_opt(year, month, day).expect("valid date");
        let wall = wall_date
            .and_hms_opt(0, 0, 0)
            .expect("valid midnight")
            .and_utc()
            .timestamp();
        let mut exact: Option<i64> = None;
        let mut after: Option<(i64, i64)> = None;
        for hours in (-48..=48).step_by(6) {
            let offset = self.offset_at(wall + hours * 3600);
            let candidate = wall - offset as i64;
            let local = self.local_naive_at(candidate);
            let w = local.and_utc().timestamp();
            if w == wall && exact.is_none_or(|current| candidate < current) {
                exact = Some(candidate);
            }
            if w > wall && after.is_none_or(|(_, after_wall)| w < after_wall) {
                after = Some((candidate, w));
            }
        }
        exact
            .or(after.map(|(candidate, _)| candidate))
            .unwrap_or(wall)
    }
}

pub fn period_start(cap: Option<&Cap>, now_ms: i64, zone: &Zone) -> i64 {
    let date = zone.local_date_at(now_ms.div_euclid(1000));
    let (year, month, day) = (date.year(), date.month(), date.day());
    if cap.is_some_and(|cap| cap.period == "day") {
        return zone.midnight_seconds(year, month, day) * 1000;
    }
    let reset = match cap {
        Some(cap) if cap.reset_day != 0 => cap.reset_day.clamp(1, 28) as u32,
        _ => 1,
    };
    let mut start = zone.midnight_seconds(year, month, reset);
    if start * 1000 > now_ms {
        let (prev_year, prev_month) = if month == 1 {
            (year - 1, 12)
        } else {
            (year, month - 1)
        };
        start = zone.midnight_seconds(prev_year, prev_month, reset);
    }
    start * 1000
}

fn finite(n: f64) -> bool {
    n.is_finite()
}

fn high(x: f64) -> f64 {
    f64::from_bits(x.to_bits() & 0xffff_ffff_0000_0000)
}

fn shift_u32(value: u32, shift: i32) -> u32 {
    if !(0..32).contains(&shift) {
        0
    } else {
        value >> shift as u32
    }
}

#[allow(clippy::excessive_precision, clippy::approx_constant)]
fn fade(y: f64) -> f64 {
    if y == 0.0 {
        return 1.0;
    }
    if y == -1.0 {
        return 2.0;
    }
    if y == 1.0 {
        return 0.5;
    }
    if y == 2.0 {
        return 0.25;
    }
    if y == 0.5 {
        return 0.5f64.sqrt();
    }
    if y.is_nan() {
        return y;
    }
    if y <= -1024.0 {
        return f64::INFINITY;
    }
    if y >= 1075.0 {
        return 0.0;
    }
    let y1 = high(y);
    let pl = -(y - y1);
    let mut ph = -y1;
    let mut z = pl + ph;
    let j = (z.to_bits() >> 32) as u32;
    let i = j & 0x7fff_ffff;
    let mut k = (i >> 20) as i32 - 0x3ff;
    let mut n: i32 = 0;
    if i > 0x3fe0_0000 {
        let rounded = j.wrapping_add(shift_u32(0x0010_0000, k + 1));
        k = ((rounded & 0x7fff_ffff) >> 20) as i32 - 0x3ff;
        let mask = !shift_u32(0x000f_ffff, k);
        let t = f64::from_bits(((rounded & mask) as u64) << 32);
        n = shift_u32((rounded & 0x000f_ffff) | 0x0010_0000, 20 - k) as i32;
        if (j as i32) < 0 {
            n = -n;
        }
        ph -= t;
    }
    const LG2: f64 = 6.931_471_805_599_452_862_27e-01;
    const LG2H: f64 = 6.931_471_824_645_996_093_75e-01;
    const LG2L: f64 = -1.904_654_299_957_768_045_25e-09;
    const P1: f64 = 1.666_666_666_666_660_190_37e-01;
    const P2: f64 = -2.777_777_777_701_559_338_42e-03;
    const P3: f64 = 6.613_756_321_437_934_361_17e-05;
    const P4: f64 = -1.653_390_220_546_525_153_90e-06;
    const P5: f64 = 4.138_136_797_057_238_460_39e-08;
    let mut t = high(pl + ph);
    let u = t * LG2H;
    let v = ((pl - (t - ph)) * LG2) + (t * LG2L);
    z = u + v;
    let w = v - (z - u);
    t = z * z;
    let mut poly = P4 + (t * P5);
    poly = P3 + (t * poly);
    poly = P2 + (t * poly);
    poly = P1 + (t * poly);
    let t1 = z - (t * poly);
    let r = (z * t1) / ((t1 - 2.0) - (w + (z * w)));
    z = 1.0 - (r - z);
    z * 2f64.powi(n)
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct Entry {
    pub bytes: f64,
    #[serde(rename = "periodStart")]
    pub period_start: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct Counter {
    #[serde(default)]
    pub rx: f64,
    #[serde(default)]
    pub tx: f64,
}

#[derive(Debug, Clone)]
pub struct Usage {
    pub lines: BTreeMap<String, Entry>,
    pub counters: BTreeMap<String, Counter>,
    pub peaks: BTreeMap<String, f64>,
    pub peak_at: BTreeMap<String, i64>,
    pub location: Zone,
    pub peaks_timed: bool,
}

impl Usage {
    pub fn new(location: Zone) -> Self {
        Self {
            lines: BTreeMap::new(),
            counters: BTreeMap::new(),
            peaks: BTreeMap::new(),
            peak_at: BTreeMap::new(),
            location,
            peaks_timed: false,
        }
    }

    pub fn time_peaks(&mut self) -> bool {
        if self.peaks_timed {
            return false;
        }
        self.peaks_timed = true;
        let dropped = !self.peaks.is_empty();
        self.peaks.clear();
        self.peak_at.clear();
        dropped
    }

    pub fn keep_only(&mut self, ids: &[String]) {
        let keep: HashSet<&str> = ids.iter().map(String::as_str).collect();
        self.lines.retain(|id, _| keep.contains(id.as_str()));
        self.peaks.retain(|id, _| keep.contains(id.as_str()));
        self.counters.retain(|id, _| keep.contains(id.as_str()));
        self.peak_at.retain(|id, _| keep.contains(id.as_str()));
    }

    pub fn ingest(
        &mut self,
        items: &[Line],
        counter_of: impl Fn(&Line) -> Option<Counter>,
        rate_of: impl Fn(&Line) -> Option<f64>,
        now: i64,
    ) {
        for line in items {
            let start = period_start(line.cap.as_ref(), now, &self.location) as f64;
            let mut entry = match self.lines.get(&line.id) {
                Some(entry) if entry.period_start == start => *entry,
                _ => Entry {
                    bytes: 0.0,
                    period_start: start,
                },
            };
            if let Some(counter) = counter_of(line) {
                if let Some(before) = self.counters.get(&line.id) {
                    let mut rx = counter.rx - before.rx;
                    let mut tx = counter.tx - before.tx;
                    if rx < 0.0 {
                        rx = counter.rx;
                    }
                    if tx < 0.0 {
                        tx = counter.tx;
                    }
                    entry.bytes += rx + tx;
                }
                self.counters.insert(line.id.clone(), counter);
            }
            self.lines.insert(line.id.clone(), entry);
            self.note_peak(&line.id, rate_of(line), now);
        }
    }

    pub fn note_peak(&mut self, id: &str, rate: Option<f64>, now: i64) {
        let Some(rate) = rate.filter(|rate| finite(*rate) && *rate >= BUSY_BYTES_PER_SECOND) else {
            self.peak_at.remove(id);
            return;
        };
        let mut step = 0i64;
        if let Some(before) = self.peak_at.get(id) {
            step = (now - before).min(5000);
        }
        self.peak_at.insert(id.to_string(), now);
        let previous = self.peaks.get(id).copied().unwrap_or(0.0)
            * fade(step as f64 / PEAK_HALF_LIFE_MS as f64);
        self.peaks.insert(id.to_string(), rate.max(previous));
    }

    pub fn used(&self, id: &str) -> Option<Entry> {
        self.lines.get(id).copied()
    }

    pub fn exhausted(&self, items: &[Line], now: i64) -> HashSet<String> {
        let mut result = HashSet::new();
        for line in items {
            let Some(cap) = line.cap.as_ref() else {
                continue;
            };
            if let Some(entry) = self.lines.get(&line.id)
                && entry.period_start == period_start(Some(cap), now, &self.location) as f64
                && entry.bytes >= cap.bytes
            {
                result.insert(line.id.clone());
            }
        }
        result
    }

    pub fn auto_weights(&self, items: &[Line]) -> BTreeMap<String, f64> {
        let mut sum = 0.0;
        let mut count = 0usize;
        for line in items {
            if self.peaks.get(&line.id).copied().unwrap_or(0.0) > 0.0 {
                sum += self.peaks[&line.id];
                count += 1;
            }
        }
        let fallback = if count > 0 { sum / count as f64 } else { 1.0 };
        let mut result = BTreeMap::new();
        for line in items {
            let peak = self.peaks.get(&line.id).copied().unwrap_or(0.0);
            result.insert(line.id.clone(), if peak > 0.0 { peak } else { fallback });
        }
        result
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct Traffic {
    pub up: u64,
    pub down: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HistoryApp {
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub name: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub path: String,
    pub up: u64,
    pub down: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HistoryDay {
    #[serde(default)]
    pub lines: BTreeMap<String, Traffic>,
    #[serde(default)]
    pub apps: BTreeMap<String, HistoryApp>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct HistoryView {
    pub days: BTreeMap<String, HistoryDay>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct RoutedCounter {
    pub up: u64,
    pub down: u64,
    pub generation: String,
}

#[derive(Debug, Clone)]
pub struct History {
    zone: Zone,
    pub days: BTreeMap<String, HistoryDay>,
    pub line_marks: BTreeMap<String, Counter>,
    pub app_marks: BTreeMap<String, RoutedCounter>,
    pub app_instance: String,
    version: u64,
    saved: u64,
}

impl History {
    pub fn new(zone: Zone) -> Self {
        Self {
            zone,
            days: BTreeMap::new(),
            line_marks: BTreeMap::new(),
            app_marks: BTreeMap::new(),
            app_instance: String::new(),
            version: 0,
            saved: 0,
        }
    }

    fn prune(&mut self, now_ms: i64) {
        let date = self.zone.local_date_at(now_ms.div_euclid(1000));
        let cutoff_date = date
            .checked_sub_days(Days::new((HISTORY_RETENTION_DAYS - 1) as u64))
            .unwrap_or(date);
        let cutoff = cutoff_date.format("%Y-%m-%d").to_string();
        self.days.retain(|key, _| {
            NaiveDate::parse_from_str(key, "%Y-%m-%d").is_ok() && key.as_str() >= cutoff.as_str()
        });
    }

    fn day_mut(&mut self, now_ms: i64) -> &mut HistoryDay {
        self.prune(now_ms);
        let key = self.zone.date_key(now_ms);
        self.days.entry(key).or_default()
    }

    pub fn record_lines(&mut self, now_ms: i64, counters: &BTreeMap<String, Counter>) {
        if counters.is_empty() {
            return;
        }
        let mut changed = false;
        for (id, counter) in counters {
            let (mut up, mut down) = (0u64, 0u64);
            if let Some(before) = self.line_marks.get(id) {
                let mut rx = counter.rx - before.rx;
                let mut tx = counter.tx - before.tx;
                if rx < 0.0 {
                    rx = counter.rx;
                }
                if tx < 0.0 {
                    tx = counter.tx;
                }
                up = whole(tx);
                down = whole(rx);
            }
            let marked = self.line_marks.get(id).copied().unwrap_or_default();
            if marked != *counter {
                changed = true;
            }
            self.line_marks.insert(id.clone(), *counter);
            if up == 0 && down == 0 {
                continue;
            }
            let day = self.day_mut(now_ms);
            let mut traffic = day.lines.get(id).copied().unwrap_or_default();
            add_traffic(&mut traffic, up, down);
            day.lines.insert(id.clone(), traffic);
        }
        if changed {
            self.version += 1;
        }
    }

    pub fn record_apps(
        &mut self,
        now_ms: i64,
        instance: &str,
        counters: &BTreeMap<String, RoutedCounter>,
    ) {
        if self.app_instance != instance {
            self.app_instance = instance.to_string();
            self.app_marks.clear();
            self.version += 1;
        }
        let mut changed = false;
        for (id, counter) in counters {
            let before = self.app_marks.get(id);
            let (up, down) = match before {
                Some(before)
                    if before.generation == counter.generation
                        && !counter.generation.is_empty() =>
                {
                    (
                        counter.up - counter.up.min(before.up),
                        counter.down - counter.down.min(before.down),
                    )
                }
                _ => (counter.up, counter.down),
            };
            let marked = before.cloned().unwrap_or_default();
            if marked != *counter {
                changed = true;
            }
            self.app_marks.insert(id.clone(), counter.clone());
            if up == 0 && down == 0 {
                continue;
            }
            let day = self.day_mut(now_ms);
            let mut app = day.apps.get(id).cloned().unwrap_or_default();
            if app.path.is_empty() {
                app.path = id.clone();
            }
            app.up = app.up.saturating_add(up);
            app.down = app.down.saturating_add(down);
            day.apps.insert(id.clone(), app);
        }
        if changed {
            self.version += 1;
        }
    }

    pub fn set_app_names(&mut self, names: &BTreeMap<String, HistoryApp>) {
        if names.is_empty() {
            return;
        }
        let mut changed = false;
        for day in self.days.values_mut() {
            for (id, app) in day.apps.iter_mut() {
                let Some(name) = names.get(id) else {
                    continue;
                };
                if app.name == name.name && app.path == name.path {
                    continue;
                }
                app.name = name.name.clone();
                app.path = name.path.clone();
                changed = true;
            }
        }
        if changed {
            self.version += 1;
        }
    }

    pub fn version(&self) -> u64 {
        self.version
    }

    pub fn mark_saved(&mut self, version: u64) {
        if version > self.saved {
            self.saved = version;
        }
    }

    pub fn view(&mut self, now_ms: i64) -> HistoryView {
        self.prune(now_ms);
        HistoryView {
            days: self.days.clone(),
        }
    }
}

fn whole(value: f64) -> u64 {
    if value.is_nan() || value.is_infinite() || value <= 0.0 {
        return 0;
    }
    if value >= u64::MAX as f64 {
        return u64::MAX;
    }
    value as u64
}

fn add_traffic(traffic: &mut Traffic, up: u64, down: u64) {
    traffic.up = traffic.up.saturating_add(up);
    traffic.down = traffic.down.saturating_add(down);
}
