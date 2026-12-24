use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use sha2::{Digest, Sha256};

pub type PairHandler = Arc<dyn Fn(&str) -> Result<String, String> + Send + Sync>;

/// Session-token gate for the control HTTP API.
#[derive(Clone, Default)]
pub struct Auth {
    token: Option<String>,
    pair: Option<PairHandler>,
}

impl Auth {
    /// No token check; used only by `--dev-no-auth` and tests.
    pub fn open() -> Self {
        Self::default()
    }

    pub fn token(token: impl Into<String>) -> Self {
        Self {
            token: Some(token.into()),
            pair: None,
        }
    }

    pub fn with_pair(mut self, handler: PairHandler) -> Self {
        self.pair = Some(handler);
        self
    }

    pub fn requires_token(&self) -> bool {
        self.token.is_some()
    }

    /// True when the presented token is accepted.
    pub fn allows_token(&self, presented: &str) -> bool {
        match &self.token {
            None => true,
            Some(expected) => !presented.is_empty() && constant_time_eq(presented, expected),
        }
    }

    pub fn pair_handler(&self) -> Option<&PairHandler> {
        self.pair.as_ref()
    }

    pub fn generate_token() -> String {
        let mut hasher = Sha256::new();
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or(0);
        hasher.update(nanos.to_le_bytes());
        hasher.update(std::process::id().to_le_bytes());
        let address = &hasher as *const _ as usize;
        hasher.update(address.to_le_bytes());
        let digest = hasher.finalize();
        let mut out = String::with_capacity(digest.len() * 2);
        for byte in digest {
            use std::fmt::Write as _;
            let _ = write!(&mut out, "{byte:02x}");
        }
        out
    }
}

fn constant_time_eq(left: &str, right: &str) -> bool {
    let left = left.as_bytes();
    let right = right.as_bytes();
    if left.len() != right.len() {
        return false;
    }
    let mut diff = 0u8;
    for index in 0..left.len() {
        diff |= left[index] ^ right[index];
    }
    diff == 0
}
