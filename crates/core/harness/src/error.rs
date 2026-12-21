use std::fmt;

#[derive(Debug)]
pub enum Error {
    InvalidIdentifier(&'static str),
    EmptyPreference,
    EmptyPolicy,
    NotFound,
    BindingConflict,
    InvalidRecord,
    WrongSession,
    AccessDenied,
    RevisionConflict,
    RequestConflict,
    InvalidInput(String),
    BudgetExceeded { required: usize, allowed: usize },
    Json(serde_json::Error),
    Store(nanocode_durability_core::StoreError),
    Runtime(nanocode_agent_core::NanocodeError),
    Tools(nanocode_tool_host::ToolsBuildError),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidIdentifier(kind) => write!(
                f,
                "invalid {kind}: use ASCII letters, digits, '.', '_' or '-'"
            ),
            Self::EmptyPreference => f.write_str("preferences cannot be empty"),
            Self::EmptyPolicy => f.write_str("operating policy cannot be empty"),
            Self::NotFound => f.write_str("record not found in the authorized scope"),
            Self::BindingConflict => f.write_str("session already has a different context binding"),
            Self::InvalidRecord => f.write_str("unsupported or malformed persisted record"),
            Self::WrongSession => f.write_str("tool call does not belong to the bound session"),
            Self::AccessDenied => f.write_str("operation is not authorized in this scope"),
            Self::RevisionConflict => {
                f.write_str("revision conflict: read the current record before editing")
            }
            Self::RequestConflict => {
                f.write_str("request ID was already used for a different mutation")
            }
            Self::InvalidInput(detail) => write!(f, "invalid input: {detail}"),
            Self::BudgetExceeded { required, allowed } => write!(
                f,
                "context or result needs {required} bytes; caller allows {allowed}; narrow the selection"
            ),
            Self::Json(error) => write!(f, "context encoding: {error}"),
            Self::Store(error) => write!(f, "durable store: {error}"),
            Self::Runtime(error) => write!(f, "nanocode: {error}"),
            Self::Tools(error) => write!(f, "tool composition: {error}"),
        }
    }
}

impl std::error::Error for Error {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Json(error) => Some(error),
            Self::Store(error) => Some(error),
            Self::Runtime(error) => Some(error),
            Self::Tools(error) => Some(error),
            _ => None,
        }
    }
}

impl From<serde_json::Error> for Error {
    fn from(error: serde_json::Error) -> Self {
        Self::Json(error)
    }
}

impl From<nanocode_durability_core::StoreError> for Error {
    fn from(error: nanocode_durability_core::StoreError) -> Self {
        Self::Store(error)
    }
}

impl From<nanocode_agent_core::NanocodeError> for Error {
    fn from(error: nanocode_agent_core::NanocodeError) -> Self {
        Self::Runtime(error)
    }
}

impl From<nanocode_tool_host::ToolsBuildError> for Error {
    fn from(error: nanocode_tool_host::ToolsBuildError) -> Self {
        Self::Tools(error)
    }
}
