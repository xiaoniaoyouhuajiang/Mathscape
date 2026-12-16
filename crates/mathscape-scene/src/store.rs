//! Immutable content-addressed storage for validated `MathSceneArtifact v0` documents.

use std::{
    collections::BTreeSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::{
    DEFAULT_SCENES_REL_DIR, MATH_SCENE_ARTIFACT_SCHEMA, MATH_SCENE_ID_PREFIX, MathSceneSpec,
    SageReceiptProvenance, SceneDiagnostic, SceneError, StoredMathScene,
};

/// Computes deterministic content-addressed `scene_id` from a canonicalized [`MathSceneSpec`].
pub fn compute_scene_id(spec: &MathSceneSpec) -> Result<String, SceneError> {
    let value = serde_json::to_value(spec)
        .map_err(|err| SceneError::InvalidArg(format!("failed to serialize scene spec: {err}")))?;
    let canonical = sorted_json(&value);
    let bytes = serde_json::to_vec(&canonical).map_err(|err| {
        SceneError::InvalidArg(format!("failed to encode canonical scene: {err}"))
    })?;
    let hex: String = Sha256::digest(bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(format!("{MATH_SCENE_ID_PREFIX}{hex}"))
}

fn sorted_json(value: &Value) -> Value {
    match value {
        Value::Object(map) => {
            let mut entries: Vec<_> = map.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            Value::Object(
                entries
                    .into_iter()
                    .map(|(k, v)| (k.clone(), sorted_json(v)))
                    .collect(),
            )
        }
        Value::Array(items) => Value::Array(items.iter().map(sorted_json).collect()),
        other => other.clone(),
    }
}

/// Persists immutable validated Math Scenes under `.mathscape/scene/scenes/<sha256>.json`.
#[derive(Clone, Debug)]
pub struct MathSceneStore {
    root: PathBuf,
}

impl MathSceneStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn for_workspace(workspace_root: &Path) -> Self {
        Self {
            root: workspace_root.join(DEFAULT_SCENES_REL_DIR),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn scene_path(&self, scene_id: &str) -> Result<PathBuf, SceneError> {
        let digest = scene_id
            .strip_prefix(MATH_SCENE_ID_PREFIX)
            .ok_or_else(|| SceneError::InvalidArg(format!("invalid scene_id `{scene_id}`")))?;
        if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(SceneError::InvalidArg(format!(
                "invalid scene_id digest `{scene_id}`"
            )));
        }
        Ok(self.root.join(format!("{digest}.json")))
    }

    /// Builds and atomically persists an immutable [`StoredMathScene`].
    /// If an identical scene already exists, reloads and returns it unchanged.
    pub fn store_validated(
        &self,
        spec: MathSceneSpec,
        diagnostics: Vec<SceneDiagnostic>,
        sage_receipt_provenance: Option<SageReceiptProvenance>,
    ) -> Result<StoredMathScene, SceneError> {
        let scene_id = compute_scene_id(&spec)?;
        let dest = self.scene_path(&scene_id)?;
        if dest.is_file()
            && let Ok(existing) = self.load(&scene_id)
        {
            return Ok(existing);
        }

        let stored = StoredMathScene {
            schema_version: MATH_SCENE_ARTIFACT_SCHEMA.to_owned(),
            scene_id: scene_id.clone(),
            spec,
            diagnostics,
            sage_receipt_provenance,
            created_at: chrono::Utc::now().to_rfc3339(),
        };

        fs::create_dir_all(&self.root).map_err(|source| SceneError::Io {
            path: self.root.clone(),
            source,
        })?;
        let encoded = serde_json::to_vec_pretty(&stored)
            .map_err(|err| SceneError::InvalidArg(format!("failed to encode scene: {err}")))?;
        let tmp = self.root.join(format!(
            ".tmp-{}-{}.json",
            std::process::id(),
            chrono::Utc::now().timestamp_nanos_opt().unwrap_or(0)
        ));
        let mut file = fs::File::create(&tmp).map_err(|source| SceneError::Io {
            path: tmp.clone(),
            source,
        })?;
        file.write_all(&encoded)
            .and_then(|()| file.sync_all())
            .map_err(|source| SceneError::Io {
                path: tmp.clone(),
                source,
            })?;
        drop(file);
        if let Err(source) = fs::rename(&tmp, &dest) {
            let _ = fs::remove_file(&tmp);
            if dest.is_file() {
                return self.load(&scene_id);
            }
            return Err(SceneError::Io { path: dest, source });
        }
        Ok(stored)
    }

    pub fn load(&self, scene_id: &str) -> Result<StoredMathScene, SceneError> {
        let path = self.scene_path(scene_id)?;
        if !path.is_file() {
            return Err(SceneError::NotFound(scene_id.to_owned()));
        }
        let bytes = fs::read(&path).map_err(|source| SceneError::Io {
            path: path.clone(),
            source,
        })?;
        serde_json::from_slice(&bytes).map_err(|err| {
            SceneError::InvalidArg(format!("failed to parse stored scene `{scene_id}`: {err}"))
        })
    }

    /// Lists all stored scenes in `.mathscape/scene/scenes/`, newest first.
    pub fn list_all(&self) -> Result<Vec<StoredMathScene>, SceneError> {
        if !self.root.is_dir() {
            return Ok(Vec::new());
        }
        let entries = fs::read_dir(&self.root).map_err(|source| SceneError::Io {
            path: self.root.clone(),
            source,
        })?;
        let mut scenes = Vec::new();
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
            if let Ok(scene) = serde_json::from_slice::<StoredMathScene>(&bytes) {
                scenes.push(scene);
            }
        }
        scenes.sort_by(|a, b| {
            b.created_at
                .cmp(&a.created_at)
                .then_with(|| a.scene_id.cmp(&b.scene_id))
        });
        Ok(scenes)
    }

    /// Lists scenes anchored to `inquiry_id` (by explicit `inquiry_id` or by
    /// illustrating `inquiry_id` or any object id in `linked_object_ids`), newest first.
    pub fn list_for_inquiry(
        &self,
        inquiry_id: &str,
        linked_object_ids: &BTreeSet<String>,
    ) -> Result<Vec<StoredMathScene>, SceneError> {
        let target = inquiry_id.trim();
        if target.is_empty() {
            return Ok(Vec::new());
        }
        Ok(self
            .list_all()?
            .into_iter()
            .filter(|scene| {
                scene.spec.inquiry_id.as_deref() == Some(target)
                    || scene
                        .spec
                        .illustrates
                        .iter()
                        .any(|r| r == target || linked_object_ids.contains(r))
            })
            .collect())
    }
}
