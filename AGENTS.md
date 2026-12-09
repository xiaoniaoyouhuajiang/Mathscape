# Mathscape agent notes

- Commands run from `mathscape/`; full command list in `docs/development.md`.
- Rust: `cargo fmt --all -- --check`, `cargo clippy -p <crate> --all-targets`, `cargo test -p mathscape-orchestrator -p mathscape-mcp`, `cargo test -p mathscape-desktop --lib` (includes the `skill_pack` checks).
- `crates/mathscape-mcp/tests/ensure.rs` has two Marker-lease timing tests that can fail under parallel load; rerun them alone before suspecting a change.
- Frontend: `npx tsc --noEmit`, `npx vitest run`, `npx playwright test tests/app-proposal-review.spec.ts` (inside `frontend/`).
- The i18n ratchet (`frontend/scripts/check-i18n-ratchet.mjs`, run by `tests/unit/i18n.spec.ts`) fails if new Chinese literals appear in `frontend/src` outside `src/i18n`; put UI text in `zh-CN.ts` + `en.ts` and call `t(key)`.
- Sandbox debugging: `python3 scripts/inspect-sandbox.py -s <session> {list|thread <id>|proposal <id> --all-versions}` (read-only).
- New proposal review codes must be added in `semantic_plan::review_items` (or `propose.rs`), `frontend/src/semantic/labels.ts` (`SEMANTIC_REVIEW_CODES`), both i18n files (`review.<code>`), `docs/semantic-write-contract.md` §S5.2 and the code list in `skills/mathscape-worknet/SKILL.md`.
- Bumping the SQLite schema (`SUPPORTED_SCHEMA_VERSION`) also needs the `user_version` / `supported:` asserts in `crates/mathscape-store-sqlite/tests/{schema,ink_link,ink_note}.rs` and `apps/mathscape-desktop/tests/ink_n3d.rs`.
- Adding an MCP tool: `TOOL_NAMES` + `tool_definitions` + `call` in `crates/mathscape-mcp/src/tools/mod.rs`, bump `TOOL_SCHEMA_VERSION` and re-pin the fingerprint, update the skill frontmatter, `references/runtime-capabilities.md` (both lists), `tests/mcp.rs` tool list, the sandbox allowlist count in `sandbox_dialogue.rs`, and (for read-only tools) `MATHSCAPE_READ_ONLY_TOOLS` in `crates/mathscape-agent/src/codex/approval.rs` with its count tests.
- `crates/mathscape-agent/tests/opencode_session.rs::lazy_resident_sessions_round_file_context_and_injected_config` fails on macOS because of `/private/var` path canonicalization; unrelated to most changes.
