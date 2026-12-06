use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum SageError {
    #[error("no usable local SageMath or SymPy backend found: {reason}")]
    CapabilityUnavailable { reason: String },

    #[error("requested Sage profile `{requested}` was not found (available: {available})")]
    ProfileNotFound {
        requested: String,
        available: String,
    },

    #[error("invalid argument: {0}")]
    InvalidArg(String),

    #[error("resident Sage worker failed: {0}")]
    Worker(String),

    #[error("failed to persist or read Sage receipt at {}: {source}", path.display())]
    ReceiptIo {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}
