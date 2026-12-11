# Mathscape agent notes

- Commands run from `mathscape/`; full command list in `docs/development.md`.
- Rust: `cargo fmt --all -- --check`, `cargo clippy -p <crate> --all-targets`, `cargo test -p mathscape-orchestrator -p mathscape-mcp`, `cargo test -p mathscape-desktop --lib` (includes the `skill_pack` checks).
- `crates/mathscape-mcp/tests/ensure.rs` queueing tests depend on a foreign lease outliving the read's start-up (`RELEASE_AFTER_MS`); keep it generous.
- Frontend: `npx tsc --noEmit`, `npx vitest run`, `npx playwright test tests/app-proposal-review.spec.ts` (inside `frontend/`).
- The i18n ratchet (`frontend/scripts/check-i18n-ratchet.mjs`, run by `tests/unit/i18n.spec.ts`) fails if new Chinese literals appear in `frontend/src` outside `src/i18n`; put UI text in `zh-CN.ts` + `en.ts` and call `t(key)`.
- Sandbox debugging: `python3 scripts/inspect-sandbox.py -s <session> {list|thread <id>|proposal <id> --all-versions}` (read-only).
- New proposal review codes must be added in `semantic_plan::review_items` (or `propose.rs`), `frontend/src/semantic/labels.ts` (`SEMANTIC_REVIEW_CODES`), both i18n files (`review.<code>`), `docs/semantic-write-contract.md` §S5.2 and the code list in `skills/mathscape-worknet/SKILL.md`.
- Bumping the SQLite schema (`SUPPORTED_SCHEMA_VERSION`) also needs the `user_version` / `supported:` asserts in `crates/mathscape-store-sqlite/tests/{schema,ink_link,ink_note}.rs` and `apps/mathscape-desktop/tests/ink_n3d.rs`.
- Adding an MCP tool: `TOOL_NAMES` + `tool_definitions` + `call` in `crates/mathscape-mcp/src/tools/mod.rs`, bump `TOOL_SCHEMA_VERSION` and re-pin the fingerprint, update the skill frontmatter, `references/runtime-capabilities.md` (both lists), `tests/mcp.rs` tool list, the sandbox allowlist count in `sandbox_dialogue.rs`, and (for read-only tools) `MATHSCAPE_READ_ONLY_TOOLS` in `crates/mathscape-agent/src/codex/approval.rs` with its count tests.
- Agent executors canonicalize the workspace path (`/var` → `/private/var` on macOS); compare against `std::fs::canonicalize` in tests.
- The inquiry/receipt migration tests in `crates/mathscape-store-sqlite/tests/schema.rs` simulate older catalogs by dropping later tables/columns; a new migration that touches `inquiries` must extend them.
- Curation rounds (`docs/proposals/inquiry-curation-v0.1.md`) run as a separate ephemeral harness session (`sandbox_dialogue/curation.rs`); `ingest.propose` is only in `curation_tool_allowlist()`, never in `sandbox_tool_allowlist()`. To verify OpenCode by hand, the Desktop-bundled CLI is at `~/Library/Application Support/ai.opencode.desktop/cli/<version>/opencode-cli` (use `--standalone` for `debug` commands so `OPENCODE_CONFIG_CONTENT` applies).
