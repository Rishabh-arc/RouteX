use routex_domain::usage::{History, HistoryView, Zone};
use serde_json::{Value, json};

/// Daily traffic history exposed by `GET /api/history`.
pub struct HistoryState {
    history: History,
}

impl HistoryState {
    pub fn new(zone: Zone) -> Self {
        Self {
            history: History::new(zone),
        }
    }

    pub fn view_json(&mut self, now_ms: i64) -> Value {
        let view: HistoryView = self.history.view(now_ms);
        serde_json::to_value(view).unwrap_or_else(|_| json!({ "days": {} }))
    }
}

impl Default for HistoryState {
    fn default() -> Self {
        Self::new(Zone::Local)
    }
}
