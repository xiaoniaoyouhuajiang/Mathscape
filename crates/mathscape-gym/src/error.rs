//! Pure contract errors for `mathscape-gym`.

use thiserror::Error;

/// Errors raised while validating `gym/1` wire messages, release pins,
/// unlock dependency graphs, Desktop DTOs, or Gate A/B transitions.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
pub enum GymContractError {
    #[error("invalid sha256 content hash: {0}")]
    InvalidDigest(String),

    #[error("invalid u64 decimal seed: {0}")]
    InvalidSeed(String),

    #[error("invalid exact rational: {0}")]
    InvalidRational(String),

    #[error("invalid {kind} identifier: {value:?}")]
    InvalidIdentifier { kind: &'static str, value: String },

    #[error("duplicate JSON object key: {0}")]
    DuplicateJsonKey(String),

    #[error("floating-point number forbidden at {0}")]
    FloatForbidden(String),

    #[error("executable code key forbidden at {0}")]
    CodeKeyForbidden(String),

    #[error("spoiler key forbidden in Reader view at {0}")]
    SpoilerKeyForbidden(String),

    #[error("pre-stage-4 academic jargon forbidden in stage {stage}: {matched}")]
    PreStage4JargonForbidden { stage: u8, matched: String },

    #[error("invalid JSON payload: {0}")]
    InvalidJson(String),

    #[error("contract schema violation: {0}")]
    SchemaViolation(String),

    #[error("release pin mismatch for {field}: expected {expected}, got {actual}")]
    PinMismatch {
        field: &'static str,
        expected: String,
        actual: String,
    },

    #[error("vendored core tree integrity check failed: {0}")]
    CoreTreeIntegrity(String),

    #[error("invalid unlock dependency graph: {0}")]
    UnlockGraphInvalid(String),

    #[error("gate policy violation: {0}")]
    GateViolation(String),

    #[error("I/O error: {0}")]
    Io(String),
}
