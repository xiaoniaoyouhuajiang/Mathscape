<p align="center">
  <img src="docs/assets/mathscape-hero.png" alt="Mathscape — Mathematics, in perspective. Concept artwork: an open mathematical atlas becomes paper mountains, crowned by the seven-star M constellation with a golden beacon on the left summit." width="100%">
</p>

<h1 align="center">Mathscape</h1>

<p align="center">
  <strong>A local-first agent notebook &amp; traceable knowledge map for mathematics.</strong><br>
  Read sources. Derive with Xiao-Pi. Review into your map.
</p>

<p align="center">
  <a href="https://github.com/xiaoniaoyouhuajiang/Mathscape/actions/workflows/ci.yml"><img src="https://github.com/xiaoniaoyouhuajiang/Mathscape/actions/workflows/ci.yml/badge.svg" alt="CI status"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-Apache--2.0-blue" alt="License: Apache 2.0"></a>
  <img src="https://img.shields.io/badge/status-experimental-d6b875" alt="Status: experimental">
</p>

<a id="中文"></a>

<p align="center">
  <a href="README.zh-CN.md">简体中文</a> ·
  <a href="#why-mathscape">Why Mathscape</a> ·
  <a href="#interactive-demos">Demos</a> ·
  <a href="#architecture-at-a-glance">Architecture</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

---

## Mathematics is connected. Your reading should be, too.

A definition in one book. A proof in another. A convergence condition you almost overlooked when substituting a value.

Mathscape is a **local-first desktop workspace** for turning mathematical sources into a **traceable hypergraph**: a living map of definitions, theorems, derivations, and cross-book relationships that stays anchored to its original evidence. It is built for learners and researchers who want to interrogate proofs, work through exercises, and connect ideas across texts—without burying their reasoning in a disposable chat log.

**Sources stay central. AI proposes; you review.** The workspace assistant (**Xiao-Pi**) gives non-spoiler hints, runs symbolic probes, sketches interactive 2D/3D scenes, and stages structured proposals, while deterministic validation and explicit human review control every write to your map. **Accepting a proposal does not make it mathematically verified.**

> **Experimental software, actively taking shape.** The local source-to-map pipeline, EMIR semantic proposals, map-linked split review, Xiao-Pi workspace tools, interactive 2D/3D math scenes, Sage probes, infinite Ink canvas, and tablet InkPad pairing are working today; end-to-end automated Lean proof verification is not. The header banner is a concept illustration, not an application screenshot.

## Why Mathscape?

| Typical workflow | What breaks down in mathematics | How Mathscape approaches it |
| --- | --- | --- |
| **Chat-only AI** | Explanations scroll away, notation drifts between books, and fluent answers hide missing hypotheses. | **Source-anchored & review-gated**: Xiao-Pi stages proposals with byte-level citations; you inspect original KaTeX text and amend or accept item by item. |
| **General note apps** | Manual backlinks rarely separate *original text*, *shared concepts*, *representation boundaries*, and *open debts*. | **EMIR knowledge map**: Explicit layers for source units, shared mathematical entities, alignments, representation bindings, and unresolved debts. |
| **Disconnected tools** | PDFs, handwritten scratchpads, symbolic calculators, and 3D plots live in separate windows. | **One local-first workspace**: PDF/Markdown reader, infinite blackboard Ink (+ tablet InkPad), Sage/SymPy probes, and interactive 3D/2D scenes share one SQLite + immutable object pool. |

## What you can do today

| Import & read sources | Derive with Xiao-Pi | Review into the map | Sketch on an infinite canvas |
| --- | --- | --- | --- |
| Import PDFs and Markdown locally, convert page ranges on demand with **Marker 2.x**, read with KaTeX, sticky outlines, and non-destructive errata overlays. | Use `/` math commands, ask for non-spoiler hints, inspect **SageMath/SymPy** symbolic receipts, manipulate **2D/3D math scenes**, and track multi-step **study routes**. | Draft **working claims**, compare AI-staged proposals side by side with original source text, amend before accepting, and jump back from any map node. | Write derivations on a virtualized **infinite Ink board** (dark blackboard or light paper, lasso clipboard) or pair a tablet over LAN HTTPS (**InkPad**) with offline sync. |

### Three desktop themes, one traceable workspace

<p align="center">
  <img src="docs/assets/screenshots/00-theme-showcase.png" alt="Mathscape desktop across all three built-in themes: Obsidian (left), Warm Parchment (center), and Slate (right)." width="100%">
  <br><em>Built-in desktop themes — Obsidian, Warm Parchment, and Slate — rendered on the synthetic two-book generating-functions workspace.</em>
</p>

### Interactive demos

Recorded directly from the Mathscape desktop frontend on the synthetic two-book sample workspace (no mocked animations):

#### 1. Xiao-Pi `/` math tools: symbolic verification & live 3D scene
<p align="center">
  <img src="docs/assets/demos/demo-01-pi-math-tools.gif" alt="Live demo in Obsidian theme: invoking Xiao-Pi math tools, inspecting a Sage symbolic receipt, and interactively dragging parameter alpha and rotating a 3D orthogonal projection scene." width="100%">
</p>

#### 2. Map-linked proposal review: check source text → accept → jump back
<p align="center">
  <img src="docs/assets/demos/demo-02-review-to-map.gif" alt="Live demo in Warm Parchment theme: opening a staged proposal, reviewing items side by side with KaTeX source text, accepting selected changes into the map, and jumping from a map node back to the Markdown reader." width="100%">
</p>

#### 3. Dark blackboard Ink canvas & linked study references
<p align="center">
  <img src="docs/assets/demos/demo-03-ink-and-assets.gif" alt="Live demo of the infinite dark blackboard Ink canvas: handwriting a derivation, opening Xiao-Pi hints, and inspecting linked study references." width="100%">
</p>

<details>
<summary><strong>More workspace screenshots (6 detailed views)</strong></summary>
<br>

| Warm Parchment workbench | Obsidian starry workbench |
| --- | --- |
| <img src="docs/assets/screenshots/01-workbench-parchment.png" alt="Warm Parchment workspace with map, inspector, and Xiao-Pi dock" width="100%"> | <img src="docs/assets/screenshots/02-workbench-obsidian.png" alt="Obsidian dark workspace with map, inspector, and Xiao-Pi dock" width="100%"> |
| **Map-linked split proposal review** | **Interactive 3D scene & Sage probe** |
| <img src="docs/assets/screenshots/03-review-map-linked.png" alt="Wide map-linked split proposal review with KaTeX source text preview" width="100%"> | <img src="docs/assets/screenshots/04-interactive-math-tools.png" alt="Interactive Three.js 3D vector space orthogonal projection scene inside Xiao-Pi dock" width="100%"> |
| **Dark blackboard Ink & references** | **Markdown Reader & saved study route** |
| <img src="docs/assets/screenshots/05-ink-blackboard-and-assets.png" alt="Dark blackboard infinite Ink canvas with chalk strokes and Xiao-Pi dock" width="100%"> | <img src="docs/assets/screenshots/06-reader-route-and-claims.png" alt="Markdown Reader with KaTeX rendering, node inspector, and multi-step study route" width="100%"> |

*Also available in the third built-in theme: [Slate workbench screenshot](docs/assets/screenshots/07-workbench-slate.png).*

</details>

## Architecture at a glance

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/diagrams/architecture-loop-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/assets/diagrams/architecture-loop.png">
    <img src="docs/assets/diagrams/architecture-loop.png" alt="Mathscape four-stage epistemic loop: Local Sources & Ink → Xiao-Pi Workspace & Tools → Deterministic Validation & Human Review → Traceable EMIR Knowledge Map." width="100%">
  </picture>
</p>

1. **Import & capture** — Bring PDFs, Markdown, web snapshots, or handwritten Ink snapshots into a content-addressed local object pool and SQLite store.
2. **Read & probe** — Read passages, ask Xiao-Pi for guided hints or research curation, run optional Sage/SymPy or Lean/mathlib tools, and explore interactive 2D/3D mathematical scenes.
3. **Review & register** — Every AI-proposed source unit, semantic entity, alignment, debt, or representation binding stays staged until deterministic checks pass and you inspect, optionally amend, and explicitly accept it.
4. **Navigate & revisit** — Traverse the resulting EMIR hypergraph and jump straight back to the exact page, byte span, working claim, or inquiry that motivated a note.

The **EMIR semantic pipeline** supports proposals, user amendments, and human acceptance for shared entities, local proof contexts, alignments, inference/transport/macro links, debts, representation cores/bindings, and dialect scopes. Acceptance **does not increase mathematical trust**.

**Not yet end to end:** automated Lean proof orchestration and full automated R/D/T/X proof synthesis. See [architecture and current capabilities](docs/architecture.md) for the exact implementation boundary.

## Quick start

### 1. Try the desktop app (zero setup required for built-in tutorials)

Tagged releases publish Linux `.deb`, macOS `.dmg`, and Windows NSIS installers on the [Releases page](https://github.com/xiaoniaoyouhuajiang/Mathscape/releases).

Once launched, open **Help (`?`)** in the top-right bar to run two **read-only interactive tutorials** without configuring any LLM or external tool:

- **Tutorial 1** — *Are two books saying the same thing?* (two-book Fibonacci comparison & map navigation)
- **Tutorial 2** — *Degenerate boundaries & changing representations* (two-book generating-functions formal vs. real series convergence)

> **UI language note:** Simplified Chinese (`zh-CN`) is currently the primary UI language; English (`en`) localization is rolling out module by module.

### 2. Connect your local agent & optional math tools

Mathscape works offline for reading, Ink handwriting, and map browsing. To enable Xiao-Pi and external math/PDF engines, connect only what you need—**Mathscape never bundles third-party models or uploads your workspace by default**:

| Integration | How it works | Configuration |
| --- | --- | --- |
| **Xiao-Pi Workspace Agent** | Bring your own local CLI login: **Codex** (`codex app-server`, strongest workspace isolation) or **OpenCode** (ACP, approval-layer path checks, shell/network disabled; weaker OS isolation than Codex). | Install `codex` or `opencode` locally and select it in the Xiao-Pi runtime menu. Direct LLM API profiles can also be configured in **Settings** (keys stored in your OS keyring, never in SQLite). |
| **Marker 2.x (PDF → Markdown)** | Optional on-demand page-range conversion for scanned or math-heavy PDFs. | Run `scripts/install/marker.sh` (auto-detected venv) or set `MATHSCAPE_MARKER_EXECUTABLE`. Set `HF_HUB_OFFLINE=1` once weights are cached locally. |
| **SageMath / SymPy** | Optional resident worker for symbolic/numeric probes with float-contamination guardrails and immutable receipts. | Auto-discovered on `PATH` / standard installs, or set `MATHSCAPE_SAGE_BINARY` / `MATHSCAPE_SAGE_PYTHON`. |
| **Lean 4 / mathlib + Loogle** | Optional early `mathlib.search` and scratch `lean.check` MCP tools (not yet full automated proof orchestration). | Configure a managed profile via `MATHSCAPE_LEAN_PROFILE_ROOT` (or `MATHSCAPE_LEAN_PROJECT` / `MATHSCAPE_LEAN_EXECUTABLE`). |
| **Tablet InkPad** | Built-in LAN HTTPS/WSS server for iPad / Android stylus handwriting with offline queue & durable sync. | Open any Ink document → **Tablet writing** (`平板书写`, default port `1443`) and scan the pairing QR code. |

### 3. Build and run from source

#### Prerequisites

- **Rust 1.99.1** and **Node.js 24** with npm, matching [CI](.github/workflows/ci.yml). The workspace declares Rust `1.92` (`edition = "2024"`) as its minimum.
- The [Tauri v2 platform prerequisites](https://v2.tauri.app/start/prerequisites/) for your operating system.

#### Launch in development mode

From the repository root in a POSIX shell:

```sh
npm --prefix frontend install
npm --prefix frontend run tauri:dev:local_1
```

This keeps development data inside the Git-ignored **`.mathscape-dev/workspace/`** directory. Standard `tauri:dev` uses the OS app-data directory; set `MATHSCAPE_WORKSPACE_ROOT` to choose a custom workspace path.

<details>
<summary><strong>Enable optional Marker 2.x PDF conversion</strong></summary>

Install Marker 2.x in an isolated Python environment via the [installation guide](scripts/install/README.md) (`scripts/install/marker.sh`), or point Mathscape at an existing `marker_single` binary:

```sh
MATHSCAPE_MARKER_EXECUTABLE=/absolute/path/to/marker/bin/marker_single \
  npm --prefix frontend run tauri:dev:local_1
```

Select a PDF artifact in the map to convert a consecutive page range from the inspector or reader. Marker is **not distributed with Mathscape**: [Marker 2.x](https://pypi.org/project/marker-pdf/) licenses its code under Apache-2.0 and its model weights separately under a modified AI Pubs Open Rail-M license with usage restrictions.

</details>

## Documentation

| If you want to… | Start here |
| --- | --- |
| Understand the goals, crates, and implementation boundaries | [Architecture and capabilities](docs/architecture.md) |
| Work with the graph, EMIR layers, and trust invariants | [Data model](docs/data-model.md) |
| Understand SQLite storage, Ink LAN, Sage, Lean, and Marker | [Storage and integrations](docs/storage-and-integrations.md) |
| Set up multi-worktree development, tests, and CI | [Development and verification](docs/development.md) |
| Track public preview milestones and open release gates | [Preview roadmap](docs/roadmap.md) & [Backlog](docs/backlog.md) |
| Follow design proposals and their status | [Proposal index](docs/proposals/README.md) |
| Inspect visual assets, SVGs, demos, and Studio provenance | [Visual asset catalog](docs/assets/README.md) |

The engineering guides are currently written primarily in Chinese.

<details>
<summary><strong>Repository at a glance</strong></summary>

```text
apps/        Desktop Tauri application (mathscape-desktop) and CLI (mathscape-cli)
crates/      Rust domain kernel, SQLite store, graph/query, agent/MCP, Sage, Lean, Scene, PDF, Ink
frontend/    TypeScript web UI (Cytoscape map, KaTeX reader, Three.js scenes, Ink canvas, InkPad)
prompts/     Versioned LLM prompts and structured output contracts
skills/      Workspace agent skill packs (mathscape-worknet)
migrations/  Sequential SQLite schema migrations
docs/        Engineering documentation, proposals, and visual assets
fixtures/    Two-book EMIR tutorial fixtures (Fibonacci & generating functions)
testdata/    Small, versioned fixtures used by default tests
```

Large PDFs and experimental corpora live outside the repository and are located through `MATHSCAPE_CORPUS_ROOT`. Default tests never require API keys, Marker models, or external corpora.

For workspace checks:

```sh
cargo check --workspace
cargo test --workspace
npm --prefix frontend run typecheck
npm --prefix frontend run test:unit
```

For targeted tests, Playwright suites, and prerequisites (including building InkPad via `npm --prefix frontend run pad:build`), follow the [development guide](docs/development.md).

</details>

## Contribute

Help shape a more traceable way to work with mathematics. Read the [contribution guide](CONTRIBUTING.md) and [code of conduct](CODE_OF_CONDUCT.md); discuss substantial changes in an issue before implementing them. Report vulnerabilities through the [security policy](SECURITY.md).

## License

Mathscape is licensed under [Apache-2.0](LICENSE). See [NOTICE](NOTICE) for the copyright notice. Editable promotional artwork, architecture diagrams, Xiao-Pi mascot vectors, and demo assets are documented in [docs/assets/README.md](docs/assets/README.md).
