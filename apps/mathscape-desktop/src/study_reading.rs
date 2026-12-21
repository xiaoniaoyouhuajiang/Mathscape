//! Resolve a pin on explicit open, inside the investigation's own catalog.
//! Never resolve a path supplied by a message or follow a canonical alias.
use mathscape_artifact::ArtifactPool;
use mathscape_domain::{
    EntityKind, LifecycleStatus, ReaderPiece, RightsStatus, StableId, markdown_offset_of_page,
    plan_canonical_reader,
};
use mathscape_orchestrator::{MAX_MARKDOWN_BYTES, anchor_markdown};
use mathscape_store_sqlite::{ReadingPin, SqliteArtifactStore};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{io::Read, path::Path};

// Binary IPC: 0 + UTF-8, or 1 + first/last page (little endian) + PDF bytes.
// Avoid expanding a textbook into a JSON array of decimal byte values.
const MAX_PDF: u64 = 128 * 1024 * 1024;
const MAX_SELECTION: u64 = 1024 * 1024;
const PAGE_MARKER_KIND: &str = "page_marker";

/// Ready-to-link Markdown block target for one-click "新建手稿" from the reader's
/// collapsible study-route banner.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ResolvedInkMarkdownTarget {
    pub artifact_id: String,
    pub content_hash: String,
    pub first_block: String,
    pub last_block: String,
}

/// Verified, reader-ready resolution of a study route [`ReadingPin`].
///
/// Honors every revocation, lifecycle, rights, and hash invariant of [`open`],
/// while landing inside Mathscape's full `ArtifactReader` (canonical Markdown
/// view with highlighted block and full surrounding context, or full PDF viewer
/// when the pinned page is not yet parsed into canonical Markdown).
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct ResolvedStudyReading {
    pub artifact_id: String,
    pub title: String,
    pub prefer_canonical: bool,
    pub upgraded_to_canonical: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus_start: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus_end: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub focus_artifact_id: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub block_ids: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pdf_page_index: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pdf_last_page_index: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_object_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ink_markdown_target: Option<ResolvedInkMarkdownTarget>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub excerpt: Option<String>,
}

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

fn verify_file_and_read_optional(
    pool: &ArtifactPool,
    id: &StableId,
    expected_len: u64,
    expected_hash: &str,
    collect_bytes: bool,
) -> Option<Vec<u8>> {
    let path = pool.managed_path(id).ok()?;
    let mut file = std::fs::File::open(path).ok()?;
    if file.metadata().ok()?.len() != expected_len {
        return None;
    }
    let mut buf = vec![0; 128 * 1024];
    let mut out = if collect_bytes {
        Vec::with_capacity(expected_len.min(MAX_MARKDOWN_BYTES as u64) as usize)
    } else {
        Vec::new()
    };
    let mut digest = Sha256::new();
    let mut offset = 0;
    while offset < expected_len {
        let n = file.read(&mut buf).ok()?;
        if n == 0 {
            return None;
        }
        digest.update(&buf[..n]);
        if collect_bytes {
            out.extend_from_slice(&buf[..n]);
        }
        offset += n as u64;
    }
    if offset != expected_len
        || file.read(&mut buf[..1]).ok()? != 0
        || format!("sha256:{:x}", digest.finalize()) != expected_hash
    {
        return None;
    }
    Some(out)
}

fn short_excerpt(slice: &str) -> Option<String> {
    let compact: String = slice.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.is_empty() {
        return None;
    }
    let mut chars = compact.chars();
    let head: String = chars.by_ref().take(140).collect();
    if chars.next().is_some() {
        Some(format!("{head}…"))
    } else {
        Some(head)
    }
}

fn anchor_blocks_for_range(
    artifact_id: &StableId,
    content_hash: &str,
    source: String,
    start: u64,
    end: u64,
) -> (
    Vec<String>,
    Option<ResolvedInkMarkdownTarget>,
    Option<String>,
) {
    let excerpt = source
        .get(start as usize..end as usize)
        .and_then(short_excerpt);
    let Ok(anchored) = anchor_markdown(artifact_id.clone(), None, source) else {
        return (Vec::new(), None, excerpt);
    };
    let overlapping: Vec<_> = anchored
        .blocks
        .iter()
        .filter(|b| b.kind != PAGE_MARKER_KIND && b.range.end > start && b.range.start < end)
        .collect();
    let Some(first) = overlapping.first() else {
        return (Vec::new(), None, excerpt);
    };
    let last = overlapping.last().unwrap_or(first);
    let block_ids = overlapping.iter().map(|b| b.id.clone()).collect();
    let target = ResolvedInkMarkdownTarget {
        artifact_id: artifact_id.to_string(),
        content_hash: content_hash.to_owned(),
        first_block: first.id.clone(),
        last_block: last.id.clone(),
    };
    (block_ids, Some(target), excerpt)
}

/// Resolves a verified [`ReadingPin`] into full-reader launch parameters.
pub(crate) fn resolve_for_reader(root: &Path, pin: &ReadingPin) -> Option<ResolvedStudyReading> {
    if !pin.is_valid() {
        return None;
    }
    let db = SqliteArtifactStore::open(&root.join("mathscape.sqlite3")).ok()?;
    let source_object_id = match pin {
        ReadingPin::Source { object_id, .. } => Some(object_id.clone()),
        _ => None,
    };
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
    let readable = |candidate: &StableId| {
        let a = catalog
            .artifacts()
            .iter()
            .find(|a| a.entity().header().stable_id() == candidate)?
            .entity();
        if hidden.contains(candidate.as_str())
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
    let title = artifact
        .original_filename()
        .map(str::to_owned)
        .unwrap_or_else(|| id.to_string());
    let len = artifact.byte_size();
    let pool = ArtifactPool::open(root).ok()?;

    match pin {
        ReadingPin::Markdown { start, end, .. }
            if artifact.media_type().as_str() == "text/markdown"
                && *end <= len
                && end - start <= MAX_SELECTION =>
        {
            let collect = len <= MAX_MARKDOWN_BYTES as u64;
            let bytes = verify_file_and_read_optional(&pool, &id, len, hash, collect)?;
            if collect {
                let text = String::from_utf8(bytes).ok()?;
                // Ensure the pinned byte slice lies on valid UTF-8 boundaries.
                text.get(*start as usize..*end as usize)?;
                let (block_ids, ink_markdown_target, excerpt) =
                    anchor_blocks_for_range(&id, hash, text, *start, *end);
                Some(ResolvedStudyReading {
                    artifact_id: id.to_string(),
                    title,
                    prefer_canonical: true,
                    upgraded_to_canonical: false,
                    focus_start: Some(*start),
                    focus_end: Some(*end),
                    focus_artifact_id: Some(id.to_string()),
                    block_ids,
                    pdf_page_index: None,
                    pdf_last_page_index: None,
                    source_object_id,
                    ink_markdown_target,
                    excerpt,
                })
            } else {
                // Oversize Markdown still verifies exact UTF-8 selection via `open`.
                open(root, pin)?;
                Some(ResolvedStudyReading {
                    artifact_id: id.to_string(),
                    title,
                    prefer_canonical: true,
                    upgraded_to_canonical: false,
                    focus_start: Some(*start),
                    focus_end: Some(*end),
                    focus_artifact_id: Some(id.to_string()),
                    block_ids: Vec::new(),
                    pdf_page_index: None,
                    pdf_last_page_index: None,
                    source_object_id,
                    ink_markdown_target: None,
                    excerpt: None,
                })
            }
        }
        ReadingPin::Pdf { first, last, .. }
            if artifact.media_type().as_str() == "application/pdf"
                && len <= MAX_PDF
                && artifact.page_count().is_none_or(|n| *last <= n) =>
        {
            verify_file_and_read_optional(&pool, &id, len, hash, false)?;
            let page_index = first.checked_sub(1)?;
            let last_page_index = last.checked_sub(1)?;

            // When this PDF page is already covered by a readable canonical Markdown view,
            // open the stitched canonical Markdown directly at that page (with its full
            // surrounding context, LaTeX, and 1-click ink handoff); the reader still offers
            // a side-by-side original PDF comparison pane whenever needed.
            if let Ok(views) = db.list_canonical_markdown()
                && let Some(view) = views.into_iter().find(|v| v.source_pdf_artifact_id == id)
            {
                let plan = plan_canonical_reader(&view);
                for piece in plan.pieces {
                    let ReaderPiece::Segment(seg) = piece else {
                        continue;
                    };
                    let covers = seg
                        .pages
                        .or(seg.snapshot_pages)
                        .is_some_and(|r| r.from <= *first && *first <= r.to);
                    if !covers {
                        continue;
                    }
                    let Some(seg_artifact) = readable(&seg.markdown_artifact_id) else {
                        continue;
                    };
                    if seg_artifact.byte_size() > MAX_MARKDOWN_BYTES as u64 {
                        continue;
                    }
                    let seg_hash = seg_artifact.content_hash().as_str().to_owned();
                    let Some(md_bytes) = verify_file_and_read_optional(
                        &pool,
                        &seg.markdown_artifact_id,
                        seg_artifact.byte_size(),
                        &seg_hash,
                        true,
                    ) else {
                        continue;
                    };
                    let Ok(md_text) = String::from_utf8(md_bytes) else {
                        continue;
                    };
                    let page_byte_offset = seg
                        .snapshot_pages
                        .and_then(|snap| markdown_offset_of_page(&md_text, snap, *first))
                        .unwrap_or(0) as u64;
                    let (focus_start, focus_end, block_ids, ink_target, excerpt) =
                        if let Ok(anchored) = anchor_markdown(
                            seg.markdown_artifact_id.clone(),
                            Some(seg.conversion_id.clone()),
                            md_text.clone(),
                        ) {
                            let lead = anchored
                                .blocks
                                .iter()
                                .find(|b| {
                                    b.kind != PAGE_MARKER_KIND && b.range.start >= page_byte_offset
                                })
                                .or_else(|| {
                                    anchored.blocks.iter().find(|b| b.kind != PAGE_MARKER_KIND)
                                });
                            if let Some(block) = lead {
                                let ex = md_text
                                    .get(block.range.start as usize..block.range.end as usize)
                                    .and_then(short_excerpt);
                                (
                                    Some(block.range.start),
                                    Some(block.range.end),
                                    vec![block.id.clone()],
                                    Some(ResolvedInkMarkdownTarget {
                                        artifact_id: seg.markdown_artifact_id.to_string(),
                                        content_hash: seg_hash,
                                        first_block: block.id.clone(),
                                        last_block: block.id.clone(),
                                    }),
                                    ex,
                                )
                            } else {
                                (None, None, Vec::new(), None, None)
                            }
                        } else {
                            (None, None, Vec::new(), None, None)
                        };
                    return Some(ResolvedStudyReading {
                        artifact_id: view.canonical_id.to_string(),
                        title: format!("{title} · 规范解析正文"),
                        prefer_canonical: false,
                        upgraded_to_canonical: true,
                        focus_start,
                        focus_end,
                        focus_artifact_id: Some(seg.markdown_artifact_id.to_string()),
                        block_ids,
                        pdf_page_index: Some(page_index),
                        pdf_last_page_index: Some(last_page_index),
                        source_object_id,
                        ink_markdown_target: ink_target,
                        excerpt,
                    });
                }
            }

            Some(ResolvedStudyReading {
                artifact_id: id.to_string(),
                title,
                prefer_canonical: false,
                upgraded_to_canonical: false,
                focus_start: None,
                focus_end: None,
                focus_artifact_id: None,
                block_ids: Vec::new(),
                pdf_page_index: Some(page_index),
                pdf_last_page_index: Some(last_page_index),
                source_object_id,
                ink_markdown_target: None,
                excerpt: None,
            })
        }
        _ => None,
    }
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

    #[test]
    fn resolve_for_reader_anchors_markdown_blocks_and_upgrades_covered_pdf_pages() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let raw = "# 10.3.1 正交补\n\n设 $V$ 为欧氏空间，$U$ 是 $V$ 的子空间。\n";
        let md = root.join("orthogonal.md");
        std::fs::write(&md, raw).unwrap();
        let service = crate::DesktopService::open(root).unwrap();
        let mut pool = ArtifactPool::open(root).unwrap();
        let item = pool
            .import_file(
                &md,
                ArtifactMetadata::new(
                    None,
                    MediaType::parse("text/markdown").unwrap(),
                    Some("orthogonal.md".into()),
                    None,
                    RightsRecord::new(RightsStatus::NotAssessed, vec![], None).unwrap(),
                ),
                ActorRef::parse("tester").unwrap(),
            )
            .unwrap();
        let id = item.stable_id().to_string();
        drop(pool);
        drop(service);
        let hash = format!("sha256:{:x}", Sha256::digest(raw.as_bytes()));
        let para_start = raw.find("设 $V$").unwrap() as u64;
        let para_end = raw.len() as u64;
        let pin = ReadingPin::Markdown {
            artifact_id: id.clone(),
            content_hash: hash.clone(),
            start: para_start,
            end: para_end,
        };
        let resolved = resolve_for_reader(root, &pin).expect("markdown pin resolves");
        assert_eq!(resolved.artifact_id, id);
        assert!(resolved.prefer_canonical);
        assert_eq!(resolved.focus_start, Some(para_start));
        assert_eq!(resolved.focus_end, Some(para_end));
        assert!(!resolved.block_ids.is_empty());
        let ink = resolved
            .ink_markdown_target
            .as_ref()
            .expect("markdown pin exposes block-level ink target");
        assert_eq!(ink.artifact_id, id);
        assert_eq!(ink.content_hash, hash);
        assert_eq!(ink.first_block, resolved.block_ids[0]);
        assert!(resolved.excerpt.as_deref().unwrap().contains("欧氏空间"));

        // Hidden material refuses resolution just like `open`.
        let db = SqliteArtifactStore::open(&root.join("mathscape.sqlite3")).unwrap();
        db.hide_material(&id, "test", "test").unwrap();
        assert!(resolve_for_reader(root, &pin).is_none());
    }
}
