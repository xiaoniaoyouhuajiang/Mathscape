<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/brand/readme-lockup-dark.svg">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/brand/readme-lockup-light.svg">
    <img src="docs/assets/brand/readme-lockup-light.svg" alt="Mathscape" width="300">
  </picture>
</p>

<h3 align="center">Read. Work it out. Keep the trail.</h3>

<p align="center">
  A local-first mathematical notebook and traceable knowledge map.<br>
  Keep primary texts, handwritten derivations, questions, and reviewed concepts in one durable workspace.
</p>

<p align="center">
  <a href="https://github.com/xiaoniaoyouhuajiang/Mathscape/releases">Download</a> ·
  <a href="#how-it-works">How it works</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#documentation">Docs</a> ·
  <a href="CONTRIBUTING.md">Contributing</a> ·
  <a href="README.zh-CN.md">简体中文</a>
</p>

<p align="center">
  <a href="https://github.com/xiaoniaoyouhuajiang/Mathscape/actions/workflows/ci.yml"><img src="https://github.com/xiaoniaoyouhuajiang/Mathscape/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License: Apache 2.0"></a>
  <img src="https://img.shields.io/badge/status-experimental-d6b875" alt="Status: experimental">
</p>

<a id="中文"></a>

<p align="center">
  <img src="docs/assets/mathscape-hero.png" alt="Mathscape — AI can answer. You make sense of it. Editorial illustration: inside a dark silhouette, a solitary figure lays down the missing stone to bridge a gap." width="100%">
</p>

---

## How it works

Understanding hard theory does not come from flashy animations or fluent chat summaries. It happens when you read primary texts carefully, work through derivations and exercises yourself, ask pointed questions, record what actually holds up, and repeat.

Mathscape is a local recording instrument built around that loop:

1. **Read** — Store PDFs and Markdown locally (optional **Marker 2.x** page-range conversion). Notes and claims anchor to exact byte spans and pages rather than loose summaries.
2. **Write** — Work through derivations and exercises on a virtualized infinite Ink canvas (paper or dark blackboard) on desktop or a LAN-paired tablet (**InkPad**).
3. **Question** — When stuck, ask **Xiao-Pi** (backed by your local **Codex** or **OpenCode** CLI) for a hint, a counterexample, or a computation check via optional **SageMath/SymPy** and **Lean 4** tools—not to skip the thinking.
4. **Review & record** — AI-proposed definitions, cross-book alignments, and caveats stay staged until you inspect them beside the original text, amend if needed, and explicitly accept them into your map.
5. **Return** — Weeks later, click any node in the map to recover the exact passage, handwritten stroke, and question that produced it.

> **Experimental software.** Accepting a proposal records your own judgment, not a formal mathematical proof. End-to-end automated Lean proof orchestration is not implemented.

## The workspace

<p align="center">
  <img src="docs/assets/screenshots/real-study-reader-ink-pi.png" alt="Real Mathscape study session: textbook exercises with PDF anchor on the left, tablet-mirrored dark blackboard Ink derivation in the center, and Xiao-Pi conceptual discussion on the right." width="100%">
  <br><em>Real study session — reading textbook exercises with exact PDF anchors, deriving by hand on a tablet-mirrored blackboard, and discussing geometric vs. algebraic structure with Xiao-Pi.</em>
</p>

<p align="center">
  <img src="docs/assets/screenshots/real-map-inspector-sage.png" alt="Real Mathscape knowledge map: linked textbook problem and handwritten attempt nodes on the left, original PDF excerpt in the inspector, and a SageMath exact-symbolic receipt (23/23 assertions passed) with interactive explainer on the right." width="100%">
  <br><em>Real knowledge map — tracing a node straight to its PDF excerpt and handwritten attempt, alongside a SageMath exact-symbolic receipt (23/23 assertions passed) and interactive explainer.</em>
</p>

<details>
<summary><strong>More views, recorded workflows &amp; architecture diagram</strong></summary>
<br>

#### Recorded workflows

- **Review & source backlink** — inspect staged items beside original KaTeX text, accept into the map, jump back to the reader:
  <p align="center"><img src="docs/assets/demos/demo-02-review-to-map.gif" alt="Map-linked proposal review and reader backlink demo" width="100%"></p>
- **Blackboard Ink & study references** — handwrite derivations on an infinite dark canvas alongside Xiao-Pi hints and saved references:
  <p align="center"><img src="docs/assets/demos/demo-03-ink-and-assets.gif" alt="Blackboard Ink handwriting and study reference demo" width="100%"></p>
- **Symbolic probes & 3D inspection** — optional Sage symbolic receipt and interactive parameter check when testing a conjecture:
  <p align="center"><img src="docs/assets/demos/demo-01-pi-math-tools.gif" alt="Sage probe and interactive 3D scene demo" width="100%"></p>

#### Additional high-resolution views (2880 × 1800)

| Map-linked proposal review | Warm Parchment workbench |
| --- | --- |
| <img src="docs/assets/screenshots/03-review-map-linked.png" alt="Map-linked split proposal review" width="100%"> | <img src="docs/assets/screenshots/01-workbench-parchment.png" alt="Warm Parchment workspace" width="100%"> |
| **Obsidian workbench** | **Dark blackboard Ink & references** |
| <img src="docs/assets/screenshots/02-workbench-obsidian.png" alt="Obsidian dark workspace" width="100%"> | <img src="docs/assets/screenshots/05-ink-blackboard-and-assets.png" alt="Dark blackboard Ink canvas" width="100%"> |
| **Markdown Reader & study route** | **Interactive 3D & Sage probe** |
| <img src="docs/assets/screenshots/06-reader-route-and-claims.png" alt="Markdown Reader and saved study route" width="100%"> | <img src="docs/assets/screenshots/04-interactive-math-tools.png" alt="Interactive 3D scene and Sage probe" width="100%"> |

*Also available: [Slate workbench](docs/assets/screenshots/07-workbench-slate.png) · [Three-theme overview](docs/assets/screenshots/00-theme-showcase.png).*

#### Epistemic & storage boundary

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/diagrams/architecture-loop-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/diagrams/architecture-loop.png">
    <img src="docs/assets/diagrams/architecture-loop.png" alt="Mathscape four-stage epistemic loop: Local Sources & Ink → Xiao-Pi Workspace & Tools → Deterministic Validation & Human Review → Traceable EMIR Knowledge Map." width="100%">
  </picture>
</p>

</details>

## Quick start

### 1. Install and open the built-in tutorials

Download Linux `.deb`, macOS `.dmg`, or Windows installers from [Releases](https://github.com/xiaoniaoyouhuajiang/Mathscape/releases).

Click **Help (`?`)** in the top bar to walk through two **read-only interactive tutorials** without configuring any AI or external tool:

- **Tutorial 1** — *Are two books saying the same thing?* (Fibonacci two-book comparison)
- **Tutorial 2** — *Degenerate boundaries & changing representations* (formal power series vs. real convergence)

Switch between Chinese and English UI using the top-bar `中 / EN` toggle (English coverage continues to expand module by module).

### 2. Optional local tools

<p align="center">
  <img src="docs/assets/mathscape-tools.png" alt="Mathscape — On the shoulders of giants. Lean 4 · mathlib · SageMath · Marker · LLM." width="100%">
</p>

Reading, Ink handwriting, and map navigation work fully offline. Connect external tools only when needed—Mathscape bundles no third-party models and never uploads your workspace by default:

| Tool | Role | Setup |
| --- | --- | --- |
| **Codex / OpenCode** | Local CLI backing Xiao-Pi (`codex app-server` offers stronger isolation; OpenCode ACP checks paths at approval layer with shell/network disabled). | Install locally and choose in the Xiao-Pi menu; direct LLM API keys can also be stored in your OS keyring via **Settings** (never in SQLite). |
| **Marker 2.x** | Optional PDF page-range conversion to Markdown. | Run `scripts/install/marker.sh` or set `MATHSCAPE_MARKER_EXECUTABLE`; set `HF_HUB_OFFLINE=1` once weights are cached. |
| **SageMath / SymPy** | Optional resident symbolic/numeric probe with float-contamination checks and immutable receipts. | Auto-detected, or set `MATHSCAPE_SAGE_BINARY` / `MATHSCAPE_SAGE_PYTHON`. |
| **Lean 4 / mathlib + Loogle** | Optional early `mathlib.search` and scratch `lean.check` tools. | Set `MATHSCAPE_LEAN_PROFILE_ROOT` (or `MATHSCAPE_LEAN_PROJECT` / `MATHSCAPE_LEAN_EXECUTABLE`). |
| **Tablet InkPad** | Built-in LAN HTTPS/WSS server for stylus handwriting with offline queue & sync. | Open any Ink note → **Tablet writing** (`平板书写`, default port `1443`) and scan the QR code. |

### 3. Build from source

Requires **Rust 1.99.1** (MSRV `1.92`, `edition = "2024"`) and **Node.js 24** matching [CI](.github/workflows/ci.yml), plus [Tauri v2 platform prerequisites](https://v2.tauri.app/start/prerequisites/).

```sh
npm --prefix frontend install
npm --prefix frontend run tauri:dev:local_1
```

Development data stays inside the Git-ignored `.mathscape-dev/workspace/`. Standard `tauri:dev` uses your OS app-data directory; set `MATHSCAPE_WORKSPACE_ROOT` to override.

<details>
<summary><strong>Marker 2.x environment &amp; license note</strong></summary>

```sh
MATHSCAPE_MARKER_EXECUTABLE=/absolute/path/to/marker/bin/marker_single \
  npm --prefix frontend run tauri:dev:local_1
```

See [scripts/install/README.md](scripts/install/README.md). Marker is **not distributed with Mathscape**: [Marker 2.x](https://pypi.org/project/marker-pdf/) licenses code under Apache-2.0 and model weights under a modified AI Pubs Open Rail-M license with usage restrictions.

</details>

## Documentation

| Topic | Document |
| --- | --- |
| Goals, crate boundaries & current capabilities | [Architecture](docs/architecture.md) |
| Hypergraph, EMIR layers & trust invariants | [Data model](docs/data-model.md) |
| SQLite store, Ink LAN, Sage, Lean & Marker | [Storage and integrations](docs/storage-and-integrations.md) |
| Multi-worktree setup, tests & CI | [Development](docs/development.md) |
| Preview milestones & open release gates | [Roadmap](docs/roadmap.md) · [Backlog](docs/backlog.md) |
| Design proposals & status | [Proposal index](docs/proposals/README.md) |
| Visual assets & Studio provenance | [Asset catalog](docs/assets/README.md) |

Engineering guides are currently written primarily in Chinese.

<details>
<summary><strong>Repository layout &amp; checks</strong></summary>

```text
apps/        Desktop Tauri app (mathscape-desktop) and CLI (mathscape-cli)
crates/      Rust kernel, SQLite store, graph/query, agent/MCP, Sage, Lean, Scene, PDF, Ink
frontend/    TypeScript UI (Cytoscape map, KaTeX reader, Three.js scenes, Ink canvas, InkPad)
prompts/     Versioned LLM prompts and structured output schemas
skills/      Workspace agent skill packs (mathscape-worknet)
migrations/  Sequential SQLite schema migrations
docs/        Engineering documentation, proposals, and visual assets
fixtures/    Two-book EMIR tutorial fixtures
testdata/    Small, versioned fixtures for default tests
```

```sh
cargo check --workspace
cargo test --workspace
npm --prefix frontend run typecheck
npm --prefix frontend run test:unit
```

See [docs/development.md](docs/development.md) for Playwright suites and `pad:build`.

</details>

## Contribute & License

Read [CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md) before substantial changes; report security issues via [SECURITY.md](SECURITY.md).

Licensed under [Apache-2.0](LICENSE) (see [NOTICE](NOTICE)). Visual assets and their `mathscape-studio` provenance are documented in [docs/assets/README.md](docs/assets/README.md).
