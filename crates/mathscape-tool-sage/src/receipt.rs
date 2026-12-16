//! Immutable `SageProbeReceipt v0` schema and content-addressed receipt store.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{SageDiagnostic, SageError, SageProfileSummary};

pub const SAGE_RECEIPT_SCHEMA_VERSION: &str = "sage_probe_receipt v0";
pub const SAGE_RECEIPT_ID_PREFIX: &str = "mathscape:sage-receipt/";
pub const SAGE_EPISTEMIC_GRADE: &str = "computational_probe";
pub const DEFAULT_RECEIPTS_REL_DIR: &str = ".mathscape/sage/receipts";

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SageProbePurpose {
    VerifyIdentity,
    FindCounterexample,
    CheckCrossDomainBridge,
    ComputeSceneData,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SageExpectMode {
    SymbolicExact,
    NumericalSample,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SageProbeStatus {
    Ok,
    AssertionFailed,
    RuntimeError,
    Timeout,
    LintRejected,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SageExactness {
    ExactSymbolic,
    NumericFloat,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub struct SageAssertion {
    pub name: String,
    pub passed: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub latex: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct SageStructuredOutputs {
    #[serde(default)]
    pub latex_blocks: BTreeMap<String, String>,
    #[serde(default)]
    pub numeric_tables: BTreeMap<String, Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub scene_payload: Option<Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SageProbeReceipt {
    pub schema_version: String,
    pub receipt_id: String,
    pub profile: SageProfileSummary,
    pub purpose: SageProbePurpose,
    #[serde(default)]
    pub target_refs: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub inquiry_id: Option<String>,
    pub status: SageProbeStatus,
    pub epistemic_grade: String,
    pub exactness: SageExactness,
    #[serde(default)]
    pub assertions: Vec<SageAssertion>,
    #[serde(default)]
    pub structured_outputs: SageStructuredOutputs,
    #[serde(default)]
    pub diagnostics: Vec<SageDiagnostic>,
    #[serde(default)]
    pub stdout_excerpt: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error_message: Option<String>,
    pub elapsed_ms: u64,
    pub code_sha256: String,
    pub created_at: String,
}

impl SageProbeReceipt {
    /// Computes the deterministic SHA-256 digest of a submitted probe script.
    pub fn sha256_hex(bytes: &[u8]) -> String {
        Sha256::digest(bytes)
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect()
    }

    /// Computes a deterministic content-addressed `receipt_id` from the
    /// receipt's immutable execution inputs and outcomes (excluding wall-clock
    /// duration and timestamp so identical runs hash identically).
    pub fn compute_receipt_id(
        profile: &SageProfileSummary,
        purpose: SageProbePurpose,
        status: SageProbeStatus,
        exactness: SageExactness,
        code_sha256: &str,
        assertions: &[SageAssertion],
        structured_outputs: &SageStructuredOutputs,
    ) -> String {
        let canonical = serde_json::json!({
            "schema_version": SAGE_RECEIPT_SCHEMA_VERSION,
            "profile_fingerprint": profile.fingerprint,
            "backend_kind": profile.backend_kind,
            "purpose": purpose,
            "status": status,
            "exactness": exactness,
            "code_sha256": code_sha256,
            "assertions": assertions,
            "structured_outputs": structured_outputs,
        });
        let bytes = serde_json::to_vec(&canonical).unwrap_or_default();
        let digest = Self::sha256_hex(&bytes);
        format!("{SAGE_RECEIPT_ID_PREFIX}{digest}")
    }
}

/// Persists immutable `SageProbeReceipt v0` JSON documents under a managed directory.
#[derive(Clone, Debug)]
pub struct SageReceiptStore {
    root: PathBuf,
}

impl SageReceiptStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn for_workspace(workspace_root: &Path) -> Self {
        Self {
            root: workspace_root.join(DEFAULT_RECEIPTS_REL_DIR),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn receipt_path(&self, receipt_id: &str) -> Result<PathBuf, SageError> {
        let digest = receipt_id
            .strip_prefix(SAGE_RECEIPT_ID_PREFIX)
            .ok_or_else(|| SageError::InvalidArg(format!("invalid receipt_id `{receipt_id}`")))?;
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(SageError::InvalidArg(format!(
                "invalid receipt_id digest `{receipt_id}`"
            )));
        }
        Ok(self.root.join(format!("{digest}.json")))
    }

    /// Writes `receipt` atomically; if an identical receipt file already exists,
    /// keeps the immutable file untouched and returns its path.
    pub fn save(&self, receipt: &SageProbeReceipt) -> Result<PathBuf, SageError> {
        fs::create_dir_all(&self.root).map_err(|source| SageError::ReceiptIo {
            path: self.root.clone(),
            source,
        })?;
        let dest = self.receipt_path(&receipt.receipt_id)?;
        if dest.exists() {
            return Ok(dest);
        }
        let encoded = serde_json::to_vec_pretty(receipt).map_err(|err| {
            SageError::Worker(format!("failed to serialize Sage probe receipt: {err}"))
        })?;
        let tmp = self.root.join(format!(
            ".tmp-{}-{}.json",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let mut file = fs::File::create(&tmp).map_err(|source| SageError::ReceiptIo {
            path: tmp.clone(),
            source,
        })?;
        file.write_all(&encoded)
            .and_then(|()| file.sync_all())
            .map_err(|source| SageError::ReceiptIo {
                path: tmp.clone(),
                source,
            })?;
        drop(file);
        if let Err(source) = fs::rename(&tmp, &dest) {
            let _ = fs::remove_file(&tmp);
            if dest.exists() {
                return Ok(dest);
            }
            return Err(SageError::ReceiptIo { path: dest, source });
        }
        Ok(dest)
    }

    pub fn load(&self, receipt_id: &str) -> Result<SageProbeReceipt, SageError> {
        let path = self.receipt_path(receipt_id)?;
        let bytes = fs::read(&path).map_err(|source| SageError::ReceiptIo {
            path: path.clone(),
            source,
        })?;
        serde_json::from_slice(&bytes)
            .map_err(|err| SageError::Worker(format!("failed to parse Sage probe receipt: {err}")))
    }

    /// Lists all stored Sage probe receipts, newest first.
    pub fn list_all(&self) -> Result<Vec<SageProbeReceipt>, SageError> {
        if !self.root.is_dir() {
            return Ok(Vec::new());
        }
        let entries = fs::read_dir(&self.root).map_err(|source| SageError::ReceiptIo {
            path: self.root.clone(),
            source,
        })?;
        let mut receipts = Vec::new();
        for entry in entries.flatten() {
            let path = entry.path();
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') || !name.ends_with(".json") {
                continue;
            }
            let Ok(bytes) = fs::read(&path) else {
                continue;
            };
            if let Ok(receipt) = serde_json::from_slice::<SageProbeReceipt>(&bytes) {
                receipts.push(receipt);
            }
        }
        receipts.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| a.receipt_id.cmp(&b.receipt_id))
        });
        Ok(receipts)
    }

    /// Lists Sage receipts anchored to `inquiry_id` (by `inquiry_id`, by
    /// `target_refs` referencing `inquiry_id` or `linked_object_ids`, or by
    /// being referenced in `linked_receipt_ids`), newest first.
    pub fn list_for_inquiry(
        &self,
        inquiry_id: &str,
        linked_object_ids: &BTreeSet<String>,
        linked_receipt_ids: &BTreeSet<String>,
    ) -> Result<Vec<SageProbeReceipt>, SageError> {
        let target = inquiry_id.trim();
        if target.is_empty() {
            return Ok(Vec::new());
        }
        Ok(self
            .list_all()?
            .into_iter()
            .filter(|receipt| {
                receipt.inquiry_id.as_deref() == Some(target)
                    || linked_receipt_ids.contains(&receipt.receipt_id)
                    || receipt
                        .target_refs
                        .iter()
                        .any(|r| r == target || linked_object_ids.contains(r))
            })
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::SageBackendKind;

    #[test]
    fn saves_and_reloads_immutable_receipt() {
        let dir = tempfile::tempdir().expect("tempdir");
        let store = SageReceiptStore::new(dir.path());
        let profile = SageProfileSummary {
            id: "sage-10.10-local".to_owned(),
            backend_kind: SageBackendKind::SageMath,
            version: "SageMath version 10.10".to_owned(),
            fingerprint: "sha256:abc".to_owned(),
        };
        let assertions = vec![SageAssertion {
            name: "idempotent".to_owned(),
            passed: true,
            latex: Some("P_M^2 = P_M".to_owned()),
            detail: None,
        }];
        let mut outputs = SageStructuredOutputs::default();
        outputs
            .latex_blocks
            .insert("P_M".to_owned(), "I - M^{-1} v v^\\top".to_owned());
        let code_sha = SageProbeReceipt::sha256_hex(b"assert_true('idempotent', True)");
        let receipt_id = SageProbeReceipt::compute_receipt_id(
            &profile,
            SageProbePurpose::CheckCrossDomainBridge,
            SageProbeStatus::Ok,
            SageExactness::ExactSymbolic,
            &code_sha,
            &assertions,
            &outputs,
        );
        let receipt = SageProbeReceipt {
            schema_version: SAGE_RECEIPT_SCHEMA_VERSION.to_owned(),
            receipt_id: receipt_id.clone(),
            profile,
            purpose: SageProbePurpose::CheckCrossDomainBridge,
            target_refs: vec!["mathscape:semantic/test".to_owned()],
            inquiry_id: None,
            status: SageProbeStatus::Ok,
            epistemic_grade: SAGE_EPISTEMIC_GRADE.to_owned(),
            exactness: SageExactness::ExactSymbolic,
            assertions,
            structured_outputs: outputs,
            diagnostics: Vec::new(),
            stdout_excerpt: String::new(),
            error_message: None,
            elapsed_ms: 12,
            code_sha256: code_sha,
            created_at: "2026-12-06T00:00:00Z".to_owned(),
        };
        let path = store.save(&receipt).expect("save");
        assert!(path.is_file());
        let reloaded = store.load(&receipt_id).expect("reload");
        assert_eq!(reloaded, receipt);
    }
}
