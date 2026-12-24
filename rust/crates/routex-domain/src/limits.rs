use serde::{Deserialize, Serialize};

use crate::DomainError;

/// Lowest allowed limit; below it an app's connections time out.
pub const MIN_APP_LIMIT: i64 = 10 << 10;
/// Highest accepted user-entered limit.
pub const MAX_APP_LIMIT: i64 = 10 << 30;

fn is_zero(value: &i64) -> bool {
    *value == 0
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct AppLimit {
    #[serde(default, skip_serializing_if = "is_zero")]
    pub down: i64,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub up: i64,
}

impl AppLimit {
    pub fn is_off(&self) -> bool {
        self.down == 0 && self.up == 0
    }

    pub fn valid_for_policy(&self) -> bool {
        !self.is_off()
            && (self.down == 0 || self.down >= MIN_APP_LIMIT)
            && (self.up == 0 || self.up >= MIN_APP_LIMIT)
    }
}

pub fn validate_app_limit(app: &str, limit: &AppLimit) -> Result<(), DomainError> {
    if app.is_empty() || app.len() > 512 || !limit.valid_for_policy() {
        return Err(DomainError::new("invalid app limit"));
    }
    Ok(())
}
