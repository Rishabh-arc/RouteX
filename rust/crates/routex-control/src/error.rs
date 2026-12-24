use std::fmt;

use routex_domain::DomainError;
use routex_store::StoreError;

/// A mistake the person can fix; HTTP maps this to 400.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientError {
    pub message: String,
    pub field: Option<String>,
}

impl ClientError {
    pub fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: None,
        }
    }

    pub fn field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
            field: Some(field.into()),
        }
    }
}

impl fmt::Display for ClientError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ClientError {}

/// An internal failure; HTTP maps this to a generic 500 reply.
#[derive(Debug)]
pub enum ControlError {
    Storage(StoreError),
    Domain(DomainError),
    Engine(String),
    Message(String),
    Io(std::io::Error),
}

impl ControlError {
    pub fn message(message: impl Into<String>) -> Self {
        Self::Message(message.into())
    }
}

impl fmt::Display for ControlError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            ControlError::Storage(err) => write!(f, "{err}"),
            ControlError::Domain(err) => write!(f, "{err}"),
            ControlError::Engine(err) => write!(f, "{err}"),
            ControlError::Message(err) => write!(f, "{err}"),
            ControlError::Io(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for ControlError {}

impl From<StoreError> for ControlError {
    fn from(err: StoreError) -> Self {
        Self::Storage(err)
    }
}

impl From<DomainError> for ControlError {
    fn from(err: DomainError) -> Self {
        Self::Domain(err)
    }
}

impl From<std::io::Error> for ControlError {
    fn from(err: std::io::Error) -> Self {
        Self::Io(err)
    }
}

/// Action failure: a person-facing error (400) or an internal failure (500).
#[derive(Debug)]
pub enum ActionError {
    Client(ClientError),
    Internal(ControlError),
}

impl ActionError {
    pub fn client(message: impl Into<String>) -> Self {
        Self::Client(ClientError::new(message))
    }

    pub fn field(field: impl Into<String>, message: impl Into<String>) -> Self {
        Self::Client(ClientError::field(field, message))
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::Internal(ControlError::message(message))
    }

    pub fn client_error(&self) -> Option<&ClientError> {
        match self {
            Self::Client(err) => Some(err),
            Self::Internal(_) => None,
        }
    }
}

impl fmt::Display for ActionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Client(err) => write!(f, "{err}"),
            Self::Internal(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for ActionError {}

impl From<ClientError> for ActionError {
    fn from(err: ClientError) -> Self {
        Self::Client(err)
    }
}

impl From<ControlError> for ActionError {
    fn from(err: ControlError) -> Self {
        Self::Internal(err)
    }
}

impl From<StoreError> for ActionError {
    fn from(err: StoreError) -> Self {
        Self::Internal(ControlError::Storage(err))
    }
}

impl From<DomainError> for ActionError {
    fn from(err: DomainError) -> Self {
        Self::Internal(ControlError::Domain(err))
    }
}

impl From<std::io::Error> for ActionError {
    fn from(err: std::io::Error) -> Self {
        Self::Internal(ControlError::Io(err))
    }
}

impl From<serde_json::Error> for ActionError {
    fn from(err: serde_json::Error) -> Self {
        Self::Internal(ControlError::Message(err.to_string()))
    }
}
