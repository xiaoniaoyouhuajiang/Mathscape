//! Release pin constants and vendored Python core tree integrity verification.
//!
//! Single source of truth for pinning Task A's `mathscape-gym-core` distribution
//! (`gym/1`) inside Mathscape. Consumers (`mathscape-tool-gym`, Desktop startup,
//! and CI) verify the vendored or bundled resource tree against these pins before
//! spawning any resident worker.

use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Component, Path},
};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{
    digest::{ContentHash, canonical_json_sha256, parse_strict_json, sha256_raw_bytes},
    error::GymContractError,
};

pub const GYM_PROTOCOL_VERSION: &str = "gym/1";
pub const GYM_PROTOCOL_MAJOR: u32 = 1;
pub const GYM_CORE_NAME: &str = "mathscape-gym-core";
pub const GYM_CORE_VERSION: &str = "0.1.0";
pub const GYM_POLICY_VERSION: &str = "gate-a/1";
pub const GYM_WORKER_ENTRY: &str = "synthesis.gym.worker";
pub const GYM_SCHEMA_REL_PATH: &str = "gym/schemas/gym_v1.schema.json";

pub const PINNED_CORE_SHA256: &str =
    "sha256:d5ffe175d7e690eaf196f07a3881455f5b91a6394a13799c5f5beeeb5684d8de";
pub const PINNED_VERIFIER_SHA256: &str =
    "sha256:50f7d235c2c0b02c0a44ebb57eef992f84b4e67caf60aa45c3e15ff9292128ca";
pub const PINNED_SCHEMA_SHA256: &str =
    "sha256:9561667ce1bd454924b20944e4aa162242c02969b4a434f247b5a6fa31ad5c1c";
pub const PINNED_CORE_FILE_COUNT: usize = 62;
pub const PINNED_CORE_TOTAL_BYTES: u64 = 511_336;

/// Exact raw bytes of the pinned `gym_v1.schema.json` specification.
pub const GYM_V1_SCHEMA_BYTES: &[u8] = include_bytes!("../schemas/gym_v1.schema.json");

/// Exact raw bytes of the pinned `distribution.json` manifest.
pub const DISTRIBUTION_JSON_BYTES: &[u8] = include_bytes!("../vendor/gym-core/distribution.json");

/// Immutable release pin summary for cross-layer checks (Rust, TS, Desktop diagnostics).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct GymReleasePin {
    pub protocol: String,
    pub protocol_major: u32,
    pub core_name: String,
    pub core_version: String,
    pub policy_version: String,
    pub entry: String,
    pub core_sha256: ContentHash,
    pub verifier_sha256: ContentHash,
    pub schema_sha256: ContentHash,
    pub file_count: usize,
    pub total_bytes: u64,
}

/// One file entry inside `distribution.json`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DistributionFileEntry {
    pub path: String,
    pub bytes: u64,
    pub sha256: ContentHash,
}

/// Task A's `gym-distribution/1` manifest.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct DistributionManifest {
    pub schema: String,
    pub name: String,
    pub version: String,
    pub protocol: String,
    pub policy_version: String,
    pub entry: String,
    pub required_python: String,
    pub optional_capabilities: Vec<String>,
    pub schema_path: String,
    pub schema_sha256: ContentHash,
    pub verifier_sha256: ContentHash,
    pub core_sha256: ContentHash,
    pub verifier_files: Vec<String>,
    pub file_count: usize,
    pub total_bytes: u64,
    pub files: Vec<DistributionFileEntry>,
}

/// Return the compile-time pinned `gym/1` release descriptor.
pub fn pinned_release() -> GymReleasePin {
    GymReleasePin {
        protocol: GYM_PROTOCOL_VERSION.to_owned(),
        protocol_major: GYM_PROTOCOL_MAJOR,
        core_name: GYM_CORE_NAME.to_owned(),
        core_version: GYM_CORE_VERSION.to_owned(),
        policy_version: GYM_POLICY_VERSION.to_owned(),
        entry: GYM_WORKER_ENTRY.to_owned(),
        core_sha256: ContentHash::parse(PINNED_CORE_SHA256).expect("pinned core sha256 is valid"),
        verifier_sha256: ContentHash::parse(PINNED_VERIFIER_SHA256)
            .expect("pinned verifier sha256 is valid"),
        schema_sha256: ContentHash::parse(PINNED_SCHEMA_SHA256)
            .expect("pinned schema sha256 is valid"),
        file_count: PINNED_CORE_FILE_COUNT,
        total_bytes: PINNED_CORE_TOTAL_BYTES,
    }
}

/// Verify that the embedded `gym_v1.schema.json` and `distribution.json` match the compile-time pins.
pub fn verify_embedded_pins() -> Result<DistributionManifest, GymContractError> {
    let pin = pinned_release();
    let schema_digest = sha256_raw_bytes(GYM_V1_SCHEMA_BYTES);
    if schema_digest != pin.schema_sha256 {
        return Err(GymContractError::PinMismatch {
            field: "embedded_schema_sha256",
            expected: pin.schema_sha256.to_string(),
            actual: schema_digest.to_string(),
        });
    }

    let raw_val = parse_strict_json(DISTRIBUTION_JSON_BYTES)?;
    let manifest: DistributionManifest = serde_json::from_value(raw_val)
        .map_err(|e| GymContractError::SchemaViolation(e.to_string()))?;

    validate_manifest_against_pin(&manifest, &pin)?;
    Ok(manifest)
}

/// Check a parsed `DistributionManifest` against the expected release pin.
pub fn validate_manifest_against_pin(
    manifest: &DistributionManifest,
    pin: &GymReleasePin,
) -> Result<(), GymContractError> {
    if manifest.schema != "gym-distribution/1" {
        return Err(GymContractError::SchemaViolation(format!(
            "unexpected distribution schema: {}",
            manifest.schema
        )));
    }
    check_eq_str("name", &pin.core_name, &manifest.name)?;
    check_eq_str("version", &pin.core_version, &manifest.version)?;
    check_eq_str("protocol", &pin.protocol, &manifest.protocol)?;
    check_eq_str(
        "policy_version",
        &pin.policy_version,
        &manifest.policy_version,
    )?;
    check_eq_str("entry", &pin.entry, &manifest.entry)?;
    check_eq_str("schema_path", GYM_SCHEMA_REL_PATH, &manifest.schema_path)?;
    check_eq_str(
        "schema_sha256",
        pin.schema_sha256.as_str(),
        manifest.schema_sha256.as_str(),
    )?;
    check_eq_str(
        "verifier_sha256",
        pin.verifier_sha256.as_str(),
        manifest.verifier_sha256.as_str(),
    )?;
    check_eq_str(
        "core_sha256",
        pin.core_sha256.as_str(),
        manifest.core_sha256.as_str(),
    )?;
    if manifest.file_count != pin.file_count || manifest.files.len() != pin.file_count {
        return Err(GymContractError::PinMismatch {
            field: "file_count",
            expected: pin.file_count.to_string(),
            actual: format!(
                "header={} list={}",
                manifest.file_count,
                manifest.files.len()
            ),
        });
    }
    if manifest.total_bytes != pin.total_bytes {
        return Err(GymContractError::PinMismatch {
            field: "total_bytes",
            expected: pin.total_bytes.to_string(),
            actual: manifest.total_bytes.to_string(),
        });
    }
    Ok(())
}

/// Options controlling on-disk core tree verification.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CoreTreeCheckOptions {
    /// Reject `__pycache__` / `.pyc` files when `false` (strict immutable bundle default).
    pub allow_pycache: bool,
}

/// Verify an on-disk `synthesis/` directory against `manifest` (strict immutable mode).
///
/// Rejects symlinks, absolute paths, `..` traversal, duplicate manifest paths,
/// missing files, unlisted extra files, byte-count mismatches, and SHA-256 drift.
pub fn verify_core_tree(
    synthesis_dir: &Path,
    manifest: &DistributionManifest,
) -> Result<(), GymContractError> {
    verify_core_tree_with_options(synthesis_dir, manifest, CoreTreeCheckOptions::default())
}

/// Verify an on-disk `synthesis/` directory against `manifest` with explicit options.
pub fn verify_core_tree_with_options(
    synthesis_dir: &Path,
    manifest: &DistributionManifest,
    options: CoreTreeCheckOptions,
) -> Result<(), GymContractError> {
    let root_meta = fs::symlink_metadata(synthesis_dir)
        .map_err(|e| GymContractError::Io(format!("{}: {e}", synthesis_dir.display())))?;
    if root_meta.file_type().is_symlink() || !root_meta.is_dir() {
        return Err(GymContractError::CoreTreeIntegrity(format!(
            "synthesis root must be a real directory (no symlink): {}",
            synthesis_dir.display()
        )));
    }

    let mut expected_by_path: BTreeMap<String, &DistributionFileEntry> = BTreeMap::new();
    for entry in &manifest.files {
        validate_safe_rel_path(&entry.path)?;
        if expected_by_path.insert(entry.path.clone(), entry).is_some() {
            return Err(GymContractError::CoreTreeIntegrity(format!(
                "duplicate manifest path: {}",
                entry.path
            )));
        }
    }

    if expected_by_path.len() != manifest.file_count {
        return Err(GymContractError::CoreTreeIntegrity(format!(
            "manifest file_count={} does not match entries={}",
            manifest.file_count,
            expected_by_path.len()
        )));
    }

    // Walk disk strictly: forbid any symlink and collect all files.
    let mut actual_paths: BTreeSet<String> = BTreeSet::new();
    walk_dir_strict(synthesis_dir, synthesis_dir, options, &mut actual_paths)?;

    let expected_keys: BTreeSet<String> = expected_by_path.keys().cloned().collect();
    let missing: Vec<&String> = expected_keys.difference(&actual_paths).collect();
    if !missing.is_empty() {
        return Err(GymContractError::CoreTreeIntegrity(format!(
            "missing vendored files: {missing:?}"
        )));
    }
    let extra: Vec<&String> = actual_paths.difference(&expected_keys).collect();
    if !extra.is_empty() {
        return Err(GymContractError::CoreTreeIntegrity(format!(
            "unlisted extra files in core tree: {extra:?}"
        )));
    }

    // Verify raw bytes + recompute core_sha256, verifier_sha256, schema_sha256.
    let mut total_bytes: u64 = 0;
    let mut recomputed_core_rows: Vec<serde_json::Value> =
        Vec::with_capacity(expected_by_path.len());
    let mut actual_records: BTreeMap<String, (u64, ContentHash)> = BTreeMap::new();

    for (rel, expected) in &expected_by_path {
        let full = synthesis_dir.join(rel);
        let raw = fs::read(&full)
            .map_err(|e| GymContractError::Io(format!("{}: {e}", full.display())))?;
        let byte_len = raw.len() as u64;
        let digest = sha256_raw_bytes(&raw);
        if byte_len != expected.bytes || digest != expected.sha256 {
            return Err(GymContractError::CoreTreeIntegrity(format!(
                "file mismatch at {rel}: expected ({}, {}), got ({byte_len}, {digest})",
                expected.bytes, expected.sha256
            )));
        }
        total_bytes = total_bytes.saturating_add(byte_len);
        recomputed_core_rows.push(json!([rel, byte_len, digest.as_str()]));
        actual_records.insert(rel.clone(), (byte_len, digest));
    }

    if total_bytes != manifest.total_bytes {
        return Err(GymContractError::PinMismatch {
            field: "total_bytes",
            expected: manifest.total_bytes.to_string(),
            actual: total_bytes.to_string(),
        });
    }

    let computed_core = canonical_json_sha256(&serde_json::Value::Array(recomputed_core_rows))?;
    if computed_core != manifest.core_sha256 {
        return Err(GymContractError::PinMismatch {
            field: "core_sha256",
            expected: manifest.core_sha256.to_string(),
            actual: computed_core.to_string(),
        });
    }

    let mut sorted_verifiers = manifest.verifier_files.clone();
    sorted_verifiers.sort();
    let mut verifier_rows: Vec<serde_json::Value> = Vec::with_capacity(sorted_verifiers.len());
    for rel in &sorted_verifiers {
        let Some((len, digest)) = actual_records.get(rel) else {
            return Err(GymContractError::CoreTreeIntegrity(format!(
                "verifier file missing from tree: {rel}"
            )));
        };
        verifier_rows.push(json!([rel, *len, digest.as_str()]));
    }
    let computed_verifier = canonical_json_sha256(&serde_json::Value::Array(verifier_rows))?;
    if computed_verifier != manifest.verifier_sha256 {
        return Err(GymContractError::PinMismatch {
            field: "verifier_sha256",
            expected: manifest.verifier_sha256.to_string(),
            actual: computed_verifier.to_string(),
        });
    }

    let Some((_, schema_digest)) = actual_records.get(&manifest.schema_path) else {
        return Err(GymContractError::CoreTreeIntegrity(format!(
            "schema file missing from tree: {}",
            manifest.schema_path
        )));
    };
    if schema_digest != &manifest.schema_sha256 {
        return Err(GymContractError::PinMismatch {
            field: "schema_sha256",
            expected: manifest.schema_sha256.to_string(),
            actual: schema_digest.to_string(),
        });
    }

    Ok(())
}

fn validate_safe_rel_path(rel: &str) -> Result<(), GymContractError> {
    if rel.is_empty() || rel.starts_with('/') || rel.contains('\\') {
        return Err(GymContractError::CoreTreeIntegrity(format!(
            "unsafe manifest path: {rel:?}"
        )));
    }
    for comp in Path::new(rel).components() {
        match comp {
            Component::Normal(_) => {}
            _ => {
                return Err(GymContractError::CoreTreeIntegrity(format!(
                    "unsafe manifest path component in {rel:?}"
                )));
            }
        }
    }
    Ok(())
}

fn walk_dir_strict(
    root: &Path,
    dir: &Path,
    options: CoreTreeCheckOptions,
    out: &mut BTreeSet<String>,
) -> Result<(), GymContractError> {
    let entries =
        fs::read_dir(dir).map_err(|e| GymContractError::Io(format!("{}: {e}", dir.display())))?;
    for entry_res in entries {
        let entry =
            entry_res.map_err(|e| GymContractError::Io(format!("{}: {e}", dir.display())))?;
        let path = entry.path();
        let meta = fs::symlink_metadata(&path)
            .map_err(|e| GymContractError::Io(format!("{}: {e}", path.display())))?;
        if meta.file_type().is_symlink() {
            return Err(GymContractError::CoreTreeIntegrity(format!(
                "symlink forbidden in core tree: {}",
                path.display()
            )));
        }
        let name = entry.file_name();
        if options.allow_pycache
            && (name == "__pycache__"
                || name
                    .to_str()
                    .is_some_and(|s| s.ends_with(".pyc") || s.ends_with(".pyo")))
        {
            continue;
        }
        if meta.is_dir() {
            walk_dir_strict(root, &path, options, out)?;
        } else if meta.is_file() {
            let rel = path
                .strip_prefix(root)
                .map_err(|e| GymContractError::CoreTreeIntegrity(e.to_string()))?;
            let rel_posix = rel
                .components()
                .map(|c| c.as_os_str().to_string_lossy())
                .collect::<Vec<_>>()
                .join("/");
            out.insert(rel_posix);
        } else {
            return Err(GymContractError::CoreTreeIntegrity(format!(
                "unsupported non-file entry in core tree: {}",
                path.display()
            )));
        }
    }
    Ok(())
}

fn check_eq_str(field: &'static str, expected: &str, actual: &str) -> Result<(), GymContractError> {
    if expected != actual {
        return Err(GymContractError::PinMismatch {
            field,
            expected: expected.to_owned(),
            actual: actual.to_owned(),
        });
    }
    Ok(())
}
