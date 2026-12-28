# Mathscape visual & documentation assets

This directory holds the release visual assets referenced by [README.md](../../README.md), [README.zh-CN.md](../../README.zh-CN.md), and [docs/architecture.md](../architecture.md). Brand masters, Hero studies, screenshot harnesses, and video projects are maintained in the companion `mathscape-studio` repository (Visual Spec v0.1, synced from Studio commit `977702c`) and published here under Mathscape's [Apache-2.0 license](../../LICENSE).

## Brand lockups (`brand/`)

Light/dark adaptive horizontal masthead lockups pairing the authoritative squircle app icon (`brand/app-icon.svg`) with the pure-vector serif wordmark (`brand/wordmark.svg`), with zero external font dependencies:

| Asset | Use |
| --- | --- |
| [readme-lockup-light.svg](brand/readme-lockup-light.svg) | Light-background README masthead (`#142338` wordmark on transparent background) |
| [readme-lockup-dark.svg](brand/readme-lockup-dark.svg) | Dark-background README masthead (`#eef4ff` wordmark + subtle cool icon rim on transparent background) |

## Editorial banners (`1600 × 900`)

Exported from `mathscape-studio/artwork/readme/hero-studies/` v2 (editable layered SVG masters and original illustrations remain in `mathscape-studio` / external media archive):

| Asset | Theme & Copy | Use |
| --- | --- | --- |
| [mathscape-hero.png](mathscape-hero.png) | C (`c-understanding`, pure title) — *AI can answer. You make sense of it.* | Top Hero in [README.md](../../README.md) |
| [mathscape-hero.zh-CN.png](mathscape-hero.zh-CN.png) | C (`c-understanding`, pure title) — *AI 能给答案。想通的是你。* | Top Hero in [README.zh-CN.md](../../README.zh-CN.md) |
| [mathscape-tools.png](mathscape-tools.png) | D (`d-giants`) — *On the shoulders of giants.* (`Lean 4 · mathlib · SageMath · Marker · LLM`) | Optional local tools section in [README.md](../../README.md) |
| [mathscape-tools.zh-CN.png](mathscape-tools.zh-CN.png) | D (`d-giants`) — *站在巨人的肩膀上。* (`Lean 4 · mathlib · SageMath · Marker · LLM`) | Optional local tools section in [README.zh-CN.md](../../README.zh-CN.md) |

## Real UI screenshots (`screenshots/`)

### Featured real study captures (maintainer sessions)

| Asset | Resolution | Contents |
| --- | --- | --- |
| [real-study-reader-ink-pi.png](screenshots/real-study-reader-ink-pi.png) | 2932 × 1830 | Three-pane study session: textbook exercises + tablet-mirrored blackboard Ink + Xiao-Pi discussion |
| [real-map-inspector-sage.png](screenshots/real-map-inspector-sage.png) | 2940 × 1836 | Knowledge map + PDF excerpt inspector + SageMath exact-symbolic receipt (`23/23` assertions passed) & explainer |

### Fixture-based native 2× Retina captures (`main@f706097`)

Captured directly from the Mathscape desktop frontend (`main@f706097`, including PR #154 map-linked review, PR #155 Batch 4A, and PR #157 i18n) over synthetic two-book generating-functions sample data:

| Asset | Resolution | Contents |
| --- | --- | --- |
| [00-theme-showcase.png](screenshots/00-theme-showcase.png) | 2880 × 1620 | Three-theme overview (Obsidian, Warm Parchment, Slate) |
| [01-workbench-parchment.png](screenshots/01-workbench-parchment.png) | 2880 × 1800 | Warm Parchment workbench (map, inspector, Xiao-Pi dock) |
| [02-workbench-obsidian.png](screenshots/02-workbench-obsidian.png) | 2880 × 1800 | Obsidian dark workbench |
| [03-review-map-linked.png](screenshots/03-review-map-linked.png) | 2880 × 1800 | Map-linked split proposal review with KaTeX source text |
| [04-interactive-math-tools.png](screenshots/04-interactive-math-tools.png) | 2880 × 1800 | Obsidian map + interactive Three.js 3D vector space & Sage probe |
| [05-ink-blackboard-and-assets.png](screenshots/05-ink-blackboard-and-assets.png) | 2880 × 1800 | Dark blackboard infinite Ink canvas + Xiao-Pi dock & reference entry |
| [06-reader-route-and-claims.png](screenshots/06-reader-route-and-claims.png) | 2880 × 1800 | Markdown Reader with KaTeX + node inspector + saved study route |
| [07-workbench-slate.png](screenshots/07-workbench-slate.png) | 2880 × 1800 | Slate blue-gray workbench |

## Architecture & epistemic loop diagrams (`1600 × 920`)

Used with GitHub `<picture>` light/dark adaptation in [README.md](../../README.md), [README.zh-CN.md](../../README.zh-CN.md), and [docs/architecture.md](../architecture.md):

| SVG source | Raster PNG (cross-platform font fidelity) | Variant |
| --- | --- | --- |
| [architecture-loop.svg](diagrams/architecture-loop.svg) | [architecture-loop.png](diagrams/architecture-loop.png) | English · Light (Warm Parchment) |
| [architecture-loop-dark.svg](diagrams/architecture-loop-dark.svg) | [architecture-loop-dark.png](diagrams/architecture-loop-dark.png) | English · Dark (Obsidian) |
| [architecture-loop.zh-CN.svg](diagrams/architecture-loop.zh-CN.svg) | [architecture-loop.zh-CN.png](diagrams/architecture-loop.zh-CN.png) | Chinese · Light (Warm Parchment) |
| [architecture-loop-dark.zh-CN.svg](diagrams/architecture-loop-dark.zh-CN.svg) | [architecture-loop-dark.zh-CN.png](diagrams/architecture-loop-dark.zh-CN.png) | Chinese · Dark (Obsidian) |

## Recorded workflows (`demos/`)

Lightweight `960 × 540` 12 fps GIFs encoded from live Playwright recordings of the desktop frontend:

| Asset | Length | Contents |
| --- | ---: | --- |
| [demo-02-review-to-map.gif](demos/demo-02-review-to-map.gif) | 10.3 s | Staged proposal → side-by-side KaTeX source check → accept → jump back to reader |
| [demo-03-ink-and-assets.gif](demos/demo-03-ink-and-assets.gif) | 17.2 s | Live dark blackboard chalk handwriting → Xiao-Pi hints → study-asset reference |
| [demo-01-pi-math-tools.gif](demos/demo-01-pi-math-tools.gif) | 18.0 s | `/` math tools → Sage symbolic receipt → live 3D parameter drag & orbit |

## Xiao-Pi mascot vectors (`mascot/`)

Vector masters verified 100% geometry- and palette-identical to [`frontend/src/sandbox/pi-mascot.ts`](../../frontend/src/sandbox/pi-mascot.ts):

- [pi-parchment.svg](mascot/pi-parchment.svg) · [pi-obsidian.svg](mascot/pi-obsidian.svg) · [pi-slate.svg](mascot/pi-slate.svg) · [pi-trio.svg](mascot/pi-trio.svg)
