use std::collections::BTreeMap;
use std::fmt;

use routex_domain::policy::Revision;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub const MESSAGE_LIMIT: usize = 1 << 20;
pub const OUTSTANDING: usize = 16;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProtocolError(pub String);

impl ProtocolError {
    pub fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl fmt::Display for ProtocolError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ProtocolError {}

impl From<std::io::Error> for ProtocolError {
    fn from(err: std::io::Error) -> Self {
        Self(err.to_string())
    }
}

impl From<serde_json::Error> for ProtocolError {
    fn from(err: serde_json::Error) -> Self {
        Self(err.to_string())
    }
}

fn is_false(value: &bool) -> bool {
    !*value
}

fn is_zero_u64(value: &u64) -> bool {
    *value == 0
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProxyCredential {
    #[serde(default)]
    pub username: String,
    #[serde(default)]
    pub password: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProxyTestLine {
    #[serde(default)]
    pub protocol: String,
    #[serde(default)]
    pub server: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub server_name: String,
    #[serde(default)]
    pub carrier: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub udp: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub credentials_ref: String,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub credentials_rev: u64,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct ProxyTestSpec {
    #[serde(default)]
    pub line: ProxyTestLine,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub username: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub password: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
}

/// Flow selector matching `internal/engine/flows.Selector`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Selector {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ids: Vec<u64>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub not_line: String,
    /// Go's netip.Addr zero value always marshals as an empty string.
    #[serde(default)]
    pub source: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub ipv6: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub outside_only: bool,
}

/// Engine protocol request matching `internal/engine/protocol.Request`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Request {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub method: String,
    #[serde(default)]
    pub engine_instance_id: String,
    #[serde(default)]
    pub epoch: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub revision: Option<Revision>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cursor: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub receipt: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub all: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub op_id: String,
    #[serde(default)]
    pub selector: Selector,
    #[serde(default, skip_serializing_if = "is_zero_u64")]
    pub started_before: u64,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub line: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub operator: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub target: String,
    #[serde(default, skip_serializing_if = "is_false")]
    pub quick: bool,
    #[serde(default, skip_serializing_if = "is_false")]
    pub custom: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub listen: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub app: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub credentials: BTreeMap<String, ProxyCredential>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_test: Option<ProxyTestSpec>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fault: Option<Value>,
}

/// Engine protocol reply matching `internal/engine/protocol.Reply`.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Reply {
    #[serde(default)]
    pub id: String,
    #[serde(default, skip_serializing_if = "Value::is_null")]
    pub result: Value,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}

fn validate_request(request: &Request) -> Result<(), ProtocolError> {
    if request.id.is_empty()
        || request.id.len() > 128
        || request.op_id.len() > 128
        || request.cursor.len() > 128
        || request.receipt.len() > 128
        || request.app.len() > 512
        || request.line.len() > 64
        || request.operator.len() > 256
        || request.target.len() > 256
        || request.listen.len() > 128
        || request.credentials.len() > 255
    {
        return Err(ProtocolError::new("invalid request fields"));
    }
    for (key, credential) in &request.credentials {
        if key.is_empty()
            || key.len() > 128
            || credential.username.len() > 255
            || credential.password.len() > 255
        {
            return Err(ProtocolError::new("invalid request fields"));
        }
    }
    if let Some(proxy_test) = &request.proxy_test
        && (proxy_test.line.protocol.len() > 16
            || proxy_test.line.server.len() > 256
            || proxy_test.line.server_name.len() > 256
            || proxy_test.line.carrier.len() > 64
            || proxy_test.username.len() > 255
            || proxy_test.password.len() > 255
            || proxy_test.target.len() > 256)
    {
        return Err(ProtocolError::new("invalid request fields"));
    }
    Ok(())
}

/// Decodes one newline-delimited request frame.
pub fn decode_request(bytes: &[u8]) -> Result<Request, ProtocolError> {
    if bytes.len() > MESSAGE_LIMIT {
        return Err(ProtocolError::new("message exceeds 1 MiB"));
    }
    let request: Request = serde_json::from_slice(bytes)?;
    validate_request(&request)?;
    Ok(request)
}

/// Encodes one request frame, including its trailing newline.
pub fn encode_request(request: &Request) -> Result<Vec<u8>, ProtocolError> {
    validate_request(request)?;
    let mut bytes = serde_json::to_vec(request)?;
    bytes.push(b'\n');
    if bytes.len() > MESSAGE_LIMIT {
        return Err(ProtocolError::new("message exceeds 1 MiB"));
    }
    Ok(bytes)
}

/// Decodes one newline-delimited reply frame.
pub fn decode_reply(bytes: &[u8]) -> Result<Reply, ProtocolError> {
    if bytes.len() > MESSAGE_LIMIT {
        return Err(ProtocolError::new("message exceeds 1 MiB"));
    }
    let reply: Reply = serde_json::from_slice(bytes)?;
    Ok(reply)
}

/// Encodes one reply frame, including its trailing newline.
pub fn encode_reply(reply: &Reply) -> Result<Vec<u8>, ProtocolError> {
    let mut bytes = serde_json::to_vec(reply)?;
    bytes.push(b'\n');
    if bytes.len() > MESSAGE_LIMIT {
        return Err(ProtocolError::new(
            "reply exceeds 1 MiB; narrow the request",
        ));
    }
    Ok(bytes)
}
