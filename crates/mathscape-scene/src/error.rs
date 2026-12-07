use std::path::PathBuf;

use thiserror::Error;

#[derive(Debug, Error)]
pub enum SceneError {
    #[error("invalid scene argument: {0}")]
    InvalidArg(String),

    #[error("scene `{0}` was not found")]
    NotFound(String),

    #[error("failed to persist or read scene artifact at {}: {source}", path.display())]
    Io {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}
