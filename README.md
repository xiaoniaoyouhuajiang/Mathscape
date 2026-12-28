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
  <a href="#what-you-can-do-today">Capabilities</a> ·
  <a href="#interactive-demos">Demos</a> ·
  <a href="#architecture-at-a-glance">Architecture</a> ·
  <a href="#quick-start">Quick start</a> ·
  <a href="#documentation">Documentation</a> ·
  <a href="CONTRIBUTING.md">Contributing</a>
</p>

---

## Mathematics is connected. Your reading should be, too.

A definition in one book. A proof in another. A convergence condition you almost forgot when substituting a value.

Mathscape is a **local-first desktop workspace** for turning mathematical sources into a **traceable hypergraph**: a map of definitions, theorems, derivations, and cross-book relationships that stays tethered to its original evidence. It is built for learners and researchers who want to organize notes, interrogate proofs, and see connections across texts without surrendering authorship to an opaque chat log.

**Sources stay central. AI proposes; you review.** The workspace assistant (**Xiao-Pi**) helps probe computations, sketch visuals, and draft proposals, while deterministic validation and explicit human review control everything registered into your map. **Accepting a proposal does not make it mathematically verified.**

> **Experimental software, actively taking shape.** The source-to-graph workflow, map-linked review, Xiao-Pi workspace tools, interactive 3D/2D scenes, and infinite Ink canvas are working today; end-to-end automated proof verification is not. The header banner is a concept illustration, not an application screenshot.

## What you can do today

| Import & read sources | Work with Xiao-Pi | Review into the map | Think on an infinite canvas |
| --- | --- | --- | --- |
| Import PDFs and Markdown locally, convert pages on demand with Marker, and read with KaTeX & sticky outlines. | Ask for non-spoiler hints, run Sage symbolic probes, inspect 2D/3D math scenes, and track study routes. | Inspect AI-staged proposals side by side with original source text, accept item by item, and jump back from any map node. | Sketch derivations on an infinite Ink board (with dark blackboard mode and tablet InkPad pairing) linked to workspace references. |

### Three desktop themes, one traceable workspace

<p align="center">
  <img src="docs/assets/screenshots/00-theme-showcase.png" alt="Mathscape desktop across all three built-in themes: Obsidian (left), Warm Parchment (center), and Slate (right)." width="100%">
  <br><em>Built-in desktop themes — Obsidian, Warm Parchment, and Slate — rendered on the two-book generating-functions sample.</em>
</p>

### Interactive demos

Recorded directly from the Mathscape desktop frontend on the synthetic two-book sample workspace:

#### 1. Xiao-Pi `/` math tools: symbolic verification & live 3D scene
<p align="center">
  <img src="docs/assets/demos/demo-01-pi-math-tools.gif" alt="Live demo in Obsidian theme: invoking Xiao-Pi math tools, inspecting a Sage symbolic receipt, and interactively dragging parameter alpha and rotating a 3D orthogonal projection scene." width="100%">
</p>

#### 2. Map-linked proposal review: check source text → accept → jump back
<p align="center">
  <img src="docs/assets/demos/demo-02-review-to-map.gif" alt="Live demo in Warm Parchment theme: opening a staged proposal, reviewing items side by side with KaTeX source text, accepting selected changes into the map, and jumping from a map node back to the Markdown reader." width="100%">
</p>

#### 3. Dark blackboard Ink canvas & study-asset references
<p align="center">
  <img src="docs/assets/demos/demo-03-ink-and-assets.gif" alt="Live demo of the infinite dark blackboard Ink canvas: handwriting a derivation, opening Xiao-Pi hints, and inspecting linked study-asset references." width="100%">
</p>

<details>
<summary><strong>More workspace screenshots (6 detailed views)</strong></summary>
<br>

| Warm Parchment workbench | Obsidian starry workbench |
| --- | --- |
| <img src="docs/assets/screenshots/01-workbench-parchment.png" alt="Warm Parchment workspace with map, inspector, and Xiao-Pi dock" width="100%"> | <img src="docs/assets/screenshots/02-workbench-obsidian.png" alt="Obsidian dark workspace with map, inspector, and Xiao-Pi dock" width="100%"> |
| **Map-linked split review (PR #154)** | **Interactive 3D scene & Sage probe** |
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

1. **Import & capture** — Bring PDFs, Markdown, or handwritten Ink snapshots into an immutable local workspace.
2. **Read & probe** — Read passages, ask Xiao-Pi for guided hints, run optional Sage/Lean tools, or explore 2D/3D mathematical scenes.
3. **Review & register** — Every AI-proposed unit, semantic alignment, debt, or representation stays staged until you inspect its source evidence and explicitly accept it.
4. **Navigate & revisit** — Traverse the resulting EMIR hypergraph and jump straight back to the original page, paragraph, or inquiry that motivated a note.

The first **EMIR semantic workflow** supports proposals and human acceptance for shared objects, alignments, debts, representation cores/bindings, and a minimal dialect scope, with map and study views. Acceptance **does not increase trust**.

**Not yet end to end:** full proof workflows, complete R/D/T/X construction, and automated Lean orchestration. See [architecture and current capabilities](docs/architecture.md) for the exact implementation boundary.

## Quick start

### Prerequisites

- **Rust 1.99.1** and **Node.js 24** with npm, matching [CI](.github/workflows/ci.yml). The workspace declares Rust 1.92 as its minimum.
- The [Tauri platform prerequisites](https://v2.tauri.app/start/prerequisites/) for your operating system.
- Optional PDF conversion: **Marker 2.x**, installed in a separate Python environment using the [installation guide](scripts/install/README.md).

### Run the desktop app

Tagged versions publish Linux `.deb`, macOS `.dmg`, and Windows installers on the [Releases page](https://github.com/xiaoniaoyouhuajiang/Mathscape/releases). To run from source, from the repository root, in a POSIX shell:

```sh
npm --prefix frontend install
npm --prefix frontend run tauri:dev:local_1
```

This uses the Git-ignored **`.mathscape-dev/workspace/`** directory, keeping development data inside the checkout. Standard `tauri:dev` uses the operating system's app-data directory; set `MATHSCAPE_WORKSPACE_ROOT` to choose another location.

<details>
<summary><strong>Enable optional Marker PDF conversion</strong></summary>

Point Mathscape at your installation's `marker_single` before launching:

```sh
MATHSCAPE_MARKER_EXECUTABLE=/absolute/path/to/marker/bin/marker_single \
  npm --prefix frontend run tauri:dev:local_1
```

The app uses that environment's Python to detect the `marker-pdf` version; the fixed profiles currently support Marker 2.x. Select a PDF artifact in the material graph to parse a consecutive page range from the right-hand panel.

Marker is **not distributed with Mathscape**. [Marker 2.x](https://pypi.org/project/marker-pdf/) licenses its code under Apache-2.0 and its model weights separately under a modified AI Pubs Open Rail-M license with usage restrictions.

</details>

## Documentation

| If you want to… | Start here |
| --- | --- |
| Understand the goals and current implementation | [Architecture and capabilities](docs/architecture.md) |
| Work with the graph and its invariants | [Data model](docs/data-model.md) |
| Understand persistence and external tools | [Storage and integrations](docs/storage-and-integrations.md) |
| Set up development and run checks | [Development and verification](docs/development.md) |
| Follow design proposals and their status | [Proposal index](docs/proposals/README.md) |
| Inspect visual assets, SVGs, and provenance | [Visual asset catalog](docs/assets/README.md) |

The engineering guides are currently written primarily in Chinese.

<details>
<summary><strong>Repository at a glance</strong></summary>

```text
apps/        Desktop application and CLI entry points
crates/      Rust domain kernel, storage, queries, graph algorithms, orchestration
frontend/    Web interface embedded in the desktop app
prompts/     Versioned LLM prompts and structured output contracts
migrations/  SQLite schema migrations
docs/        Engineering documentation and visual assets
testdata/    Small, versioned fixtures used by default tests
```

Large PDFs and experimental corpora live outside the repository and are located through `MATHSCAPE_CORPUS_ROOT`. Default tests must not depend on that variable. `testdata/` contains only small derived artifacts and source summaries needed to reproduce parsing and scanning behavior.

For Rust workspace checks:

```sh
cargo check --workspace
cargo test --workspace
```

For targeted tests and prerequisites, including building InkPad before the full test suite, follow the [development guide](docs/development.md).

</details>

## Contribute

Help shape a more traceable way to work with mathematics. Read the [contribution guide](CONTRIBUTING.md) and [code of conduct](CODE_OF_CONDUCT.md); discuss substantial changes in an issue before implementing them. Report vulnerabilities through the [security policy](SECURITY.md).

## License

Mathscape is licensed under [Apache-2.0](LICENSE). See [NOTICE](NOTICE) for the copyright notice. Editable promotional artwork, diagrams, mascot vectors, and demo assets are documented in [docs/assets/README.md](docs/assets/README.md).
