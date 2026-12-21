//! Resolve a pin on explicit open, inside the investigation's own catalog.
//! Never resolve a path supplied by a message or follow a canonical alias.
use mathscape_artifact::ArtifactPool;
use mathscape_domain::{EntityKind, LifecycleStatus, RightsStatus, StableId};
use mathscape_store_sqlite::{ReadingPin, SqliteArtifactStore};
use sha2::{Digest, Sha256};
use std::{io::Read, path::Path};

// Binary IPC: 0 + UTF-8, or 1 + first/last page (little endian) + PDF bytes.
// Avoid expanding a textbook into a JSON array of decimal byte values.
const MAX_PDF: u64 = 128 * 1024 * 1024;
const MAX_SELECTION: u64 = 1024 * 1024;

fn source_pin(
    map: &mathscape_store_sqlite::SourceMapSnapshot,
    id: &str,
    rev: &str,
    span_revision: Option<&str>,
) -> Option<ReadingPin> {
    let active = |id: &str| {
        map.objects
            .iter()
            .find(|o| o.stable_id.as_str() == id && o.lifecycle == LifecycleStatus::Active)
    };
    let object = active(id)?;
    if object.revision_id.as_str() != rev {
        return None;
    }
    let span = match object.kind {
        EntityKind::SourceSpan => object,
        EntityKind::SourceSemanticUnit => {
            let body = object.payload.get("payload").unwrap_or(&object.payload);
            let spans = body.get("source_spans")?.as_array()?;
            // A semantic unit is not a license to silently substitute a different
            // span. For a composite, save individual physical pins instead.
            if spans.len() != 1 {
                return None;
            }
            let span = active(spans.first()?.as_str()?)?;
            if span.revision_id.as_str() != span_revision? {
                return None;
            }
            span
        }
        _ => return None,
    };
    if span.kind != EntityKind::SourceSpan {
        return None;
    }
    let loc = span.payload.get("payload").unwrap_or(&span.payload);
    let physical = |id: &str| {
        Some(format!(
            "sha256:{}",
            id.strip_prefix("mathscape:artifact/sha256/")?
        ))
    };
    if let Some(md) = loc.get("markdown").filter(|v| !v.is_null()) {
        let id = md.get("artifact")?.as_str()?;
        Some(ReadingPin::Markdown {
            artifact_id: id.into(),
            content_hash: physical(id)?,
            start: md.pointer("/byte_range/start")?.as_u64()?,
            end: md.pointer("/byte_range/end")?.as_u64()?,
        })
    } else {
        let id = loc.pointer("/page/artifact")?.as_str()?;
        let first = u32::try_from(loc.pointer("/page/pdf_page_index")?.as_u64()?)
            .ok()?
            .checked_add(1)?;
        Some(ReadingPin::Pdf {
            artifact_id: id.into(),
            content_hash: physical(id)?,
            first,
            last: first,
        })
    }
}

pub(crate) fn open(root: &Path, pin: &ReadingPin) -> Option<Vec<u8>> {
    if !pin.is_valid() {
        return None;
    }
    let db = SqliteArtifactStore::open(&root.join("mathscape.sqlite3")).ok()?;
    let resolved;
    let pin = if let ReadingPin::Source {
        object_id,
        revision,
        span_revision,
    } = pin
    {
        resolved = source_pin(
            &db.source_map_snapshot().ok()?,
            object_id,
            revision,
            span_revision.as_deref(),
        )?;
        &resolved
    } else {
        pin
    };
    if !pin.is_valid() {
        return None;
    }
    let (artifact_id, hash) = match pin {
        ReadingPin::Markdown {
            artifact_id,
            content_hash,
            ..
        }
        | ReadingPin::Pdf {
            artifact_id,
            content_hash,
            ..
        } => (artifact_id, content_hash),
        _ => return None,
    };
    let id = StableId::parse(artifact_id.as_str()).ok()?;
    let hidden = db.hidden_materials().ok()?;
    let catalog = db.read_catalog_snapshot().ok()?;
    let readable = |id: &StableId| {
        let a = catalog
            .artifacts()
            .iter()
            .find(|a| a.entity().header().stable_id() == id)?
            .entity();
        if hidden.contains(id.as_str())
            || a.header().lifecycle() != LifecycleStatus::Active
            || matches!(
                a.payload().rights().status(),
                RightsStatus::Restricted | RightsStatus::Prohibited
            )
        {
            return None;
        }
        Some(a.payload())
    };
    let artifact = readable(&id)?;
    if artifact.content_hash().as_str() != hash {
        return None;
    }
    for relation in catalog.conversions() {
        if relation
            .endpoints()
            .iter()
            .any(|e| e.role().as_str() == "output" && e.entity() == &id)
        {
            for input in relation
                .endpoints()
                .iter()
                .filter(|e| e.role().as_str() == "input")
            {
                readable(input.entity())?;
            }
        }
    }
    let len = artifact.byte_size();
    let (start, end, mut result) = match pin {
        ReadingPin::Markdown { start, end, .. }
            if artifact.media_type().as_str() == "text/markdown"
                && *end <= len
                && end - start <= MAX_SELECTION =>
        {
            (*start, *end, vec![0])
        }
        ReadingPin::Pdf { first, last, .. }
            if artifact.media_type().as_str() == "application/pdf"
                && len <= MAX_PDF
                && artifact.page_count().is_none_or(|n| *last <= n) =>
        {
            let mut header = vec![1];
            header.extend(first.to_le_bytes());
            header.extend(last.to_le_bytes());
            (0, len, header)
        }
        _ => return None,
    };
    let pool = ArtifactPool::open(root).ok()?;
    let path = pool.managed_path(&id).ok()?;
    let mut file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() != len {
        return None;
    }
    // Hash and select from the same read. Never reopen the file after checking it.
    let mut buf = vec![0; 128 * 1024];
    let mut digest = Sha256::new();
    let mut offset = 0;
    while offset < len {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        digest.update(&buf[..n]);
        let next = offset + n as u64;
        if next > start && offset < end {
            result.extend_from_slice(
                &buf[start.saturating_sub(offset) as usize..(end.min(next) - offset) as usize],
            );
        }
        offset = next;
    }
    if offset != len
        || file.read(&mut buf[..1]).ok()? != 0
        || format!("sha256:{:x}", digest.finalize()) != *hash
    {
        return None;
    }
    if result[0] == 0 {
        std::str::from_utf8(&result[1..]).ok()?;
    }
    Some(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use mathscape_artifact::ArtifactMetadata;
    use mathscape_domain::{ActorRef, MediaType, RightsRecord};
    #[test]
    fn unchanged_unit_cannot_follow_a_revised_span() {
        use mathscape_domain::RevisionId;
        use mathscape_store_sqlite::{SourceMapSnapshot, StoredMapObject};
        use serde_json::json;
        let hash = format!("sha256:{}", "a".repeat(64));
        let object = |id: &str, kind, payload| StoredMapObject {
            stable_id: StableId::parse(id).unwrap(),
            revision_id: RevisionId::parse(hash.clone()).unwrap(),
            kind,
            relation: false,
            payload,
            lifecycle: LifecycleStatus::Active,
        };
        let unit = "mathscape:unit/one";
        let span = "mathscape:span/one";
        let mut map = SourceMapSnapshot {
            objects: vec![
                object(
                    unit,
                    EntityKind::SourceSemanticUnit,
                    json!({"source_spans":[span]}),
                ),
                object(
                    span,
                    EntityKind::SourceSpan,
                    json!({"page":{"artifact":format!("mathscape:artifact/sha256/{}","c".repeat(64)),"pdf_page_index":0}}),
                ),
            ],
            relation_endpoints: Default::default(),
        };
        assert!(matches!(
            source_pin(&map, unit, &hash, Some(&hash)),
            Some(ReadingPin::Pdf {
                first: 1,
                last: 1,
                ..
            })
        ));
        assert!(source_pin(&map, unit, &hash, None).is_none());
        map.objects[1].revision_id =
            RevisionId::parse(format!("sha256:{}", "b".repeat(64))).unwrap();
        assert!(source_pin(&map, unit, &hash, Some(&hash)).is_none());
        assert!(source_pin(&map, span, &hash, None).is_none());
    }

    #[test]
    fn reopens_only_the_pinned_utf8_range_and_honors_revocation() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let raw = "a正交b";
        let md = root.join("chapter.md");
        std::fs::write(&md, raw).unwrap();
        let service = crate::DesktopService::open(root).unwrap();
        let mut pool = ArtifactPool::open(root).unwrap();
        let item = pool
            .import_file(
                &md,
                ArtifactMetadata::new(
                    None,
                    MediaType::parse("text/markdown").unwrap(),
                    Some("chapter.md".into()),
                    None,
                    RightsRecord::new(RightsStatus::NotAssessed, vec![], None).unwrap(),
                ),
                ActorRef::parse("tester").unwrap(),
            )
            .unwrap();
        let id = item.stable_id().to_string();
        let path = pool.managed_path(item.stable_id()).unwrap();
        drop(pool);
        drop(service);
        let hash = format!("sha256:{:x}", Sha256::digest(raw.as_bytes()));
        let pin = |start, end, hash: String| ReadingPin::Markdown {
            artifact_id: id.clone(),
            content_hash: hash,
            start,
            end,
        };
        let exact = pin(1, 7, hash.clone());
        assert_eq!(open(root, &exact).as_deref(), Some("\0正交".as_bytes()));
        assert!(open(root, &pin(2, 7, hash.clone())).is_none());
        assert!(open(root, &pin(1, 12, hash)).is_none());
        assert!(open(root, &pin(1, 7, "sha256:invalid".into())).is_none());
        let db = SqliteArtifactStore::open(&root.join("mathscape.sqlite3")).unwrap();
        db.hide_material(&id, "test", "test").unwrap();
        assert!(open(root, &exact).is_none());
        db.unhide_material(&id).unwrap();
        assert!(open(root, &exact).is_some());
        std::fs::remove_file(&path).unwrap();
        assert!(open(root, &exact).is_none());
        std::fs::write(&path, "a平行b").unwrap();
        assert!(open(root, &exact).is_none());
    }
}
