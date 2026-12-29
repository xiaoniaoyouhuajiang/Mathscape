//! The versioned Mathscape skill pack (`skills/` at the repository root).
//!
//! Sandbox rounds register the skills root with the Codex skill loader
//! (`skills/extraRoots/set`) and also name the stable path, version and
//! content hash in developer instructions, so the agent can read the files
//! with its own (read-only) file tools even if the loader is unavailable.
//! The "read SKILL.md first" instruction is turn context on a thread's first
//! turn only ([`SkillPack::first_turn_note`]); a resumed thread whose pack
//! changed gets [`SkillPack::update_note`]. Each round records the same
//! identity in the session's `harness.jsonl`.

use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};

use serde::Serialize;
use sha2::{Digest, Sha256};

/// Override for the skills root (the directory that *contains* skill dirs).
pub const SKILLS_ROOT_ENV: &str = "MATHSCAPE_SKILLS_ROOT";
/// The skill the sandbox injects.
pub const WORKNET_SKILL: &str = "mathscape-worknet";

/// Repository `skills/` as seen at build time (development builds only).
#[cfg(debug_assertions)]
const BUILD_TIME_SKILLS_ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../skills");

static BUNDLE_RESOURCE_DIR: OnceLock<PathBuf> = OnceLock::new();

/// Registers Tauri's runtime resource directory once during app startup so
/// packaged builds locate `skills/mathscape-worknet` across macOS, Linux, and Windows.
pub fn set_bundle_resource_dir(dir: Option<PathBuf>) {
    if let Some(dir) = dir.filter(|path| !path.as_os_str().is_empty()) {
        let _ = BUNDLE_RESOURCE_DIR.set(dir);
    }
}

pub fn bundle_resource_dir() -> Option<&'static Path> {
    BUNDLE_RESOURCE_DIR.get().map(PathBuf::as_path)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SkillLocationSource {
    EnvOverride,
    BundleResourceDir,
    ExecutableSibling,
    DevSourceTree,
}

#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
pub struct SkillPack {
    /// Skills root registered with the harness.
    pub root: PathBuf,
    /// Directory of [`WORKNET_SKILL`].
    pub dir: PathBuf,
    pub name: String,
    pub version: Option<String>,
    pub tool_schema_version: Option<String>,
    /// sha256 over every file (sorted relative path, length, bytes).
    pub sha256: String,
    pub files: usize,
}

/// Locates the skills root with bundle-first precedence:
/// 1. `$MATHSCAPE_SKILLS_ROOT` (explicit override)
/// 2. `<tauri resource_dir>/skills` (macOS Resources, Linux `/usr/lib/...`, Windows install dir)
/// 3. `skills/` relative to the running executable
/// 4. Build-time repository `skills/` (debug/dev builds only — never used by release bundles)
pub fn locate_skills_root_with_source() -> Option<(PathBuf, SkillLocationSource)> {
    let exe_dir = env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf));
    locate_skills_root_from(
        env::var_os(SKILLS_ROOT_ENV)
            .filter(|v| !v.is_empty())
            .map(PathBuf::from)
            .as_deref(),
        bundle_resource_dir(),
        exe_dir.as_deref(),
        dev_source_skills_root(),
    )
}

pub fn locate_skills_root() -> Option<PathBuf> {
    locate_skills_root_with_source().map(|(root, _)| root)
}

fn dev_source_skills_root() -> Option<&'static Path> {
    #[cfg(debug_assertions)]
    {
        Some(Path::new(BUILD_TIME_SKILLS_ROOT))
    }
    #[cfg(not(debug_assertions))]
    {
        None
    }
}

fn locate_skills_root_from(
    env_override: Option<&Path>,
    resource_dir: Option<&Path>,
    exe_dir: Option<&Path>,
    dev_source_root: Option<&Path>,
) -> Option<(PathBuf, SkillLocationSource)> {
    let mut candidates: Vec<(PathBuf, SkillLocationSource)> = Vec::new();
    if let Some(root) = env_override {
        candidates.push((root.to_path_buf(), SkillLocationSource::EnvOverride));
    }
    if let Some(res) = resource_dir {
        candidates.push((res.join("skills"), SkillLocationSource::BundleResourceDir));
    }
    if let Some(dir) = exe_dir {
        candidates.push((dir.join("skills"), SkillLocationSource::ExecutableSibling));
        candidates.push((
            dir.join("../Resources/skills"),
            SkillLocationSource::ExecutableSibling,
        ));
        candidates.push((
            dir.join("../lib/Mathscape/skills"),
            SkillLocationSource::ExecutableSibling,
        ));
        candidates.push((
            dir.join("../lib/mathscape/skills"),
            SkillLocationSource::ExecutableSibling,
        ));
        candidates.push((
            dir.join("../share/mathscape/skills"),
            SkillLocationSource::ExecutableSibling,
        ));
    }
    if let Some(dev) = dev_source_root {
        candidates.push((dev.to_path_buf(), SkillLocationSource::DevSourceTree));
    }
    candidates
        .into_iter()
        .find(|(root, _)| root.join(WORKNET_SKILL).join("SKILL.md").is_file())
        .map(|(root, source)| (fs::canonicalize(&root).unwrap_or(root), source))
}

pub fn load_worknet_skill(root: &Path) -> Result<SkillPack, String> {
    let dir = root.join(WORKNET_SKILL);
    let skill_md = dir.join("SKILL.md");
    let text = fs::read_to_string(&skill_md)
        .map_err(|error| format!("无法读取 {}：{error}", skill_md.display()))?;
    let front =
        frontmatter(&text).ok_or_else(|| format!("{} 缺少 frontmatter", skill_md.display()))?;
    let name = field(front, "name").ok_or_else(|| "skill frontmatter 缺少 name".to_owned())?;
    let mut files = Vec::new();
    collect_files(&dir, &dir, &mut files)?;
    files.sort();
    let mut hasher = Sha256::new();
    for relative in &files {
        let bytes = fs::read(dir.join(relative))
            .map_err(|error| format!("无法读取 skill 文件 {relative}：{error}"))?;
        hasher.update(relative.as_bytes());
        hasher.update([0]);
        hasher.update((bytes.len() as u64).to_le_bytes());
        hasher.update(&bytes);
    }
    let sha256 = hasher
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Ok(SkillPack {
        root: root.to_path_buf(),
        dir,
        name,
        version: field(front, "version"),
        tool_schema_version: field(front, "tool_schema_version"),
        sha256,
        files: files.len(),
    })
}

impl SkillPack {
    pub fn short_hash(&self) -> &str {
        &self.sha256[..12.min(self.sha256.len())]
    }

    /// Developer-instruction paragraph: identity and stable path only. It is
    /// part of the thread's cached prefix, so it holds nothing per-turn.
    pub fn instructions(&self) -> String {
        let version = self.version.as_deref().unwrap_or("unversioned");
        format!(
            "Mathscape skill `{name}` {version} (sha256 {hash}) is registered with your skill loader and lives read-only at {dir}. Do not modify the skill directory.",
            name = self.name,
            hash = self.short_hash(),
            dir = self.dir.display(),
        )
    }

    /// Turn context for a thread's first turn: how to start reading.
    pub fn first_turn_note(&self) -> String {
        let dir = self.dir.display();
        format!(
            "本对话先读 {dir}/SKILL.md §1，每轮按当前任务分流，普通问答也适用。先解决用户的问题，勿例行出题或建图。找教材按 §2 导航。\
需要工具时查 references/runtime-capabilities.md，建图前按 §1.3 读 references/reader-primer.md 和写入规则。其他参考按需读。"
        )
    }

    /// Turn context after a resume when the pack (or the tool schema it
    /// targets) changed since the thread's last turn.
    pub fn update_note(
        &self,
        previous_version: Option<&str>,
        previous_tool_schema: Option<&str>,
    ) -> String {
        let version = self.version.as_deref().unwrap_or("unversioned");
        let tools = self.tool_schema_version.as_deref().unwrap_or("unknown");
        let dir = self.dir.display();
        format!(
            "工具/skill 已更新到 {name} {version}（tool_schema_version {tools}，sha256 {hash}；本对话上一轮用的是 {prev} / {prev_tools}）。请先重读 {dir}/SKILL.md §1（普通问答也适用），再按任务读相关章节与 references/runtime-capabilities.md 中变化的部分；新增或变更的 `mathscape` MCP 工具已挂载到当前会话，若工具延迟加载未展开请先通过工具搜索/发现加载后再调用，勿沿用旧轮次关于工具不可用的结论。",
            name = self.name,
            hash = self.short_hash(),
            prev = previous_version.unwrap_or("未知版本"),
            prev_tools = previous_tool_schema.unwrap_or("未知"),
        )
    }
}

fn frontmatter(text: &str) -> Option<&str> {
    let rest = text
        .strip_prefix("---\n")
        .or_else(|| text.strip_prefix("---\r\n"))?;
    let end = rest.find("\n---")?;
    Some(&rest[..end])
}

/// `key: value` anywhere in the frontmatter (top level or under `metadata:`).
fn field(front: &str, key: &str) -> Option<String> {
    front.lines().find_map(|line| {
        let (name, value) = line.trim().split_once(':')?;
        (name.trim() == key)
            .then(|| value.trim().trim_matches('"').trim_matches('\'').to_owned())
            .filter(|value| !value.is_empty())
    })
}

fn collect_files(base: &Path, dir: &Path, out: &mut Vec<String>) -> Result<(), String> {
    let entries =
        fs::read_dir(dir).map_err(|error| format!("无法列出 {}：{error}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| error.to_string())?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        // macOS metadata (`._*`, `.DS_Store`) is not part of the pack.
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let kind = entry.file_type().map_err(|error| error.to_string())?;
        if kind.is_dir() {
            collect_files(base, &path, out)?;
        } else if kind.is_file() {
            let relative = path
                .strip_prefix(base)
                .map_err(|error| error.to_string())?
                .to_string_lossy()
                .replace('\\', "/");
            out.push(relative);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn repo_pack() -> SkillPack {
        load_worknet_skill(Path::new(BUILD_TIME_SKILLS_ROOT)).expect("repository skill pack")
    }

    #[test]
    fn repository_skill_has_versioned_frontmatter() {
        let pack = repo_pack();
        assert_eq!(pack.name, WORKNET_SKILL);
        assert!(pack.version.is_some(), "metadata.version is required");
        assert_eq!(
            pack.tool_schema_version.as_deref(),
            Some(mathscape_mcp::tools::TOOL_SCHEMA_VERSION),
            "the skill must be written against the current MCP tool table"
        );
        assert!(pack.files > 1);
        assert_eq!(pack.sha256.len(), 64);
    }

    #[test]
    fn read_instruction_is_first_turn_context_not_prefix() {
        let pack = repo_pack();
        let prefix = pack.instructions();
        assert!(prefix.contains(pack.short_hash()));
        assert!(prefix.contains(&pack.dir.display().to_string()));
        assert!(!prefix.contains("SKILL.md"));
        let first = pack.first_turn_note();
        assert!(first.contains("SKILL.md §1"));
        assert!(first.contains("runtime-capabilities.md"));
        let update = pack.update_note(Some("0.6.4"), Some("mathscape-mcp/16"));
        assert!(update.starts_with("工具/skill 已更新到"));
        assert!(update.contains("0.6.4"));
        assert!(update.contains(pack.version.as_deref().unwrap()));
    }

    #[test]
    fn first_turn_routes_to_packaged_exploration_guides() {
        let pack = repo_pack();
        let skill = fs::read_to_string(pack.dir.join("SKILL.md")).unwrap();
        let entry = skill
            .split_once("\n## 1. ")
            .unwrap()
            .1
            .split_once("\n## 2. ")
            .unwrap()
            .0;
        for guide in [
            "references/guided-exploration.md",
            "references/problem-design-guide.md",
            "references/technique-grounding-guide.md",
            "references/study-route-guide.md",
            "references/pdf-navigation-guide.md",
            "references/ink-alignment-postures.md",
        ] {
            assert!(entry.contains(guide), "missing entry point for {guide}");
            let contents = fs::read_to_string(pack.dir.join(guide)).unwrap();
            assert!(!contents.trim().is_empty(), "empty guide: {guide}");
        }
    }

    #[test]
    fn skill_does_not_tell_the_agent_to_call_protocol_methods() {
        let text = fs::read_to_string(repo_pack().dir.join("SKILL.md")).unwrap();
        assert!(!text.contains("调用 `tools/list`"));
    }

    /// Every MCP tool is described, and the sandbox section lists exactly
    /// the tools the sandbox mounts.
    #[test]
    fn runtime_capabilities_match_the_tool_table() {
        let text =
            fs::read_to_string(repo_pack().dir.join("references/runtime-capabilities.md")).unwrap();
        for tool in mathscape_mcp::tools::TOOL_NAMES {
            assert!(
                text.contains(&format!("`{tool}`")),
                "{tool} missing from skill"
            );
        }
        let section = text
            .split("## Mathscape 沙箱运行时")
            .nth(1)
            .expect("sandbox runtime section");
        let mounted_line = section
            .lines()
            .find(|line| line.contains("**挂载的 mathscape 工具**"))
            .expect("mounted tools line");
        let mounted: Vec<String> = mounted_line
            .split('`')
            .skip(1)
            .step_by(2)
            .map(str::to_owned)
            .collect();
        assert_eq!(mounted, crate::sandbox_dialogue::sandbox_tool_allowlist());
    }

    #[test]
    fn hash_ignores_mac_metadata_and_changes_with_content() {
        let temp = tempfile::tempdir().unwrap();
        let dir = temp.path().join(WORKNET_SKILL);
        fs::create_dir_all(&dir).unwrap();
        fs::write(
            dir.join("SKILL.md"),
            "---\nname: mathscape-worknet\nmetadata:\n  version: \"1\"\n---\nbody\n",
        )
        .unwrap();
        let first = load_worknet_skill(temp.path()).unwrap();
        fs::write(dir.join("._SKILL.md"), "junk").unwrap();
        assert_eq!(
            load_worknet_skill(temp.path()).unwrap().sha256,
            first.sha256
        );
        fs::write(dir.join("extra.md"), "x").unwrap();
        assert_ne!(
            load_worknet_skill(temp.path()).unwrap().sha256,
            first.sha256
        );
        assert_eq!(first.version.as_deref(), Some("1"));
    }

    #[test]
    fn skill_aligns_with_e1_to_e5_implemented_kinds_and_clears_stale_hypotheticals() {
        let pack = repo_pack();
        let skill = fs::read_to_string(pack.dir.join("SKILL.md")).unwrap();
        let capabilities =
            fs::read_to_string(pack.dir.join("references/runtime-capabilities.md")).unwrap();
        let rules = fs::read_to_string(pack.dir.join("references/creation-rules.md")).unwrap();

        // No stale "hypothetical / unavailable" claims for E1-E4 kinds that are now native in propose_changes.
        assert!(!rules.contains("【假定】"));
        assert!(!capabilities.contains("## 语义层假定工具"));
        assert!(!capabilities.contains("rdtx.upsert_edge        unavailable"));
        assert!(!skill.contains("deferred_capability: emir.upsert_proof_context"));
        assert!(!skill.contains("`mathscape-mcp/21`"));

        // All 19 writable kinds + proof_local preset must be documented in SKILL.md and creation-rules.md.
        for kind in [
            "source_span",
            "source_unit",
            "source_relation",
            "semantic_entity",
            "dialect_scope",
            "alignment",
            "debt",
            "representation_core",
            "representation_binding",
            "proof_context",
            "proof_state",
            "proof_transition",
            "expression_candidate",
            "evidence",
            "operational_profile",
            "theory_adapter",
            "inference",
            "transport",
            "macro",
        ] {
            assert!(
                skill.contains(&format!("`{kind}`")),
                "SKILL.md missing writable kind `{kind}`"
            );
            assert!(
                rules.contains(&format!("`{kind}`")),
                "creation-rules.md missing writable kind `{kind}`"
            );
        }
        assert!(skill.contains("`proof_local`") || skill.contains("\"proof_local\""));
        assert!(capabilities.contains("`proof_local`"));
    }

    fn write_stub_skill(root: &Path) {
        let dir = root.join(WORKNET_SKILL);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("SKILL.md"), "---\nname: mathscape-worknet\n---\n").unwrap();
    }

    #[test]
    fn locate_prefers_env_then_resource_dir_then_exe_sibling_before_dev_tree() {
        let env_dir = tempfile::tempdir().unwrap();
        let res_dir = tempfile::tempdir().unwrap();
        let exe_dir = tempfile::tempdir().unwrap();
        let dev_dir = tempfile::tempdir().unwrap();

        write_stub_skill(env_dir.path());
        write_stub_skill(&res_dir.path().join("skills"));
        write_stub_skill(&exe_dir.path().join("skills"));
        write_stub_skill(dev_dir.path());

        let (_, src) = locate_skills_root_from(
            Some(env_dir.path()),
            Some(res_dir.path()),
            Some(exe_dir.path()),
            Some(dev_dir.path()),
        )
        .unwrap();
        assert_eq!(src, SkillLocationSource::EnvOverride);

        let (_, src) = locate_skills_root_from(
            None,
            Some(res_dir.path()),
            Some(exe_dir.path()),
            Some(dev_dir.path()),
        )
        .unwrap();
        assert_eq!(src, SkillLocationSource::BundleResourceDir);

        let (_, src) =
            locate_skills_root_from(None, None, Some(exe_dir.path()), Some(dev_dir.path()))
                .unwrap();
        assert_eq!(src, SkillLocationSource::ExecutableSibling);

        let (_, src) = locate_skills_root_from(None, None, None, Some(dev_dir.path())).unwrap();
        assert_eq!(src, SkillLocationSource::DevSourceTree);

        // Release builds pass dev_source_root = None and never silently fall back to source tree.
        assert!(locate_skills_root_from(None, None, None, None).is_none());
    }
}
