# Mathscape visual & documentation assets

This directory holds the release-ready visual assets referenced by the English and Chinese READMEs and engineering docs. All brand masters, SVG generators, screenshot harnesses, and video/trailer projects are maintained in the companion `mathscape-studio` repository (Visual Spec v0.1, synced from Studio commit `91c24c8`) and published here under Mathscape's [Apache-2.0 license](../../LICENSE).

## Brand alignment notes

- **Seven-star M constellation**: matches the desktop [app icon](../../apps/mathscape-desktop/icons/icon.svg) (`A`–`G` coordinates), with the golden summit beacon on the **left peak `B`**.
- **Wordmark**: serif `Mathscape` wordmark derived from `brand/wordmark.svg` in `mathscape-studio`.
- **Epistemic separation**: conceptual hero banners and architecture diagrams are kept distinct from real product captures and demos. Hero banners are editorial illustrations, not screenshots of automated proof verification.

## Asset catalog

### Hero banners (`1600 × 900`)

| Asset | Use |
| --- | --- |
| [mathscape-hero.svg](mathscape-hero.svg) | Editable, self-contained English vector master (Visual Spec v0.1) |
| [mathscape-hero.png](mathscape-hero.png) | 16:9 raster export embedded at the top of [README.md](../../README.md) |
| [mathscape-hero.zh-CN.svg](mathscape-hero.zh-CN.svg) | Editable, self-contained Chinese vector master (Visual Spec v0.1) |
| [mathscape-hero.zh-CN.png](mathscape-hero.zh-CN.png) | 16:9 raster export embedded at the top of [README.zh-CN.md](../../README.zh-CN.md) |

### Architecture & epistemic loop diagrams (`1600 × 920`)

Used with GitHub `<picture>` light/dark adaptation in [README.md](../../README.md), [README.zh-CN.md](../../README.zh-CN.md), and [docs/architecture.md](../architecture.md).

| SVG source | Raster PNG (cross-platform font fidelity) | Variant |
| --- | --- | --- |
| [architecture-loop.svg](diagrams/architecture-loop.svg) | [architecture-loop.png](diagrams/architecture-loop.png) | English · Light (Warm Parchment) |
| [architecture-loop-dark.svg](diagrams/architecture-loop-dark.svg) | [architecture-loop-dark.png](diagrams/architecture-loop-dark.png) | English · Dark (Obsidian) |
| [architecture-loop.zh-CN.svg](diagrams/architecture-loop.zh-CN.svg) | [architecture-loop.zh-CN.png](diagrams/architecture-loop.zh-CN.png) | Chinese · Light (Warm Parchment) |
| [architecture-loop-dark.zh-CN.svg](diagrams/architecture-loop-dark.zh-CN.svg) | [architecture-loop-dark.zh-CN.png](diagrams/architecture-loop-dark.zh-CN.png) | Chinese · Dark (Obsidian) |

### Real UI screenshots (`screenshots/`)

Captured from the live Mathscape frontend over synthetic two-book generating-functions sample data (no personal workspace data):

| Asset | Resolution | Contents |
| --- | --- | --- |
| [00-theme-showcase.png](screenshots/00-theme-showcase.png) | 1920 × 1080 | Three-theme overview (Obsidian, Warm Parchment, Slate) |
| [01-workbench-parchment.png](screenshots/01-workbench-parchment.png) | 1600 × 1000 | Warm Parchment workbench (map, inspector, Xiao-Pi dock) |
| [02-workbench-obsidian.png](screenshots/02-workbench-obsidian.png) | 1600 × 1000 | Obsidian dark workbench |
| [03-review-map-linked.png](screenshots/03-review-map-linked.png) | 1600 × 1000 | Map-linked wide split proposal review with KaTeX source text |
| [04-interactive-math-tools.png](screenshots/04-interactive-math-tools.png) | 1600 × 1000 | Obsidian map + interactive Three.js 3D vector space & Sage probe |
| [05-ink-blackboard-and-assets.png](screenshots/05-ink-blackboard-and-assets.png) | 1600 × 1000 | Dark blackboard infinite Ink canvas + Xiao-Pi dock & reference entry |
| [06-reader-route-and-claims.png](screenshots/06-reader-route-and-claims.png) | 1600 × 1000 | Markdown Reader with KaTeX + node inspector + saved study route |
| [07-workbench-slate.png](screenshots/07-workbench-slate.png) | 1600 × 1000 | Slate blue-gray workbench |

### Interactive feature demos (`demos/`)

Lightweight `960 × 540` 12 fps GIFs encoded from live Playwright recordings of the desktop frontend:

| Asset | Length | Contents |
| --- | ---: | --- |
| [demo-01-pi-math-tools.gif](demos/demo-01-pi-math-tools.gif) | 18.0 s | `/` math tools → Sage symbolic receipt → live 3D parameter drag & orbit |
| [demo-02-review-to-map.gif](demos/demo-02-review-to-map.gif) | 10.3 s | Staged proposal → side-by-side KaTeX source check → accept → jump back to reader |
| [demo-03-ink-and-assets.gif](demos/demo-03-ink-and-assets.gif) | 17.2 s | Live dark blackboard chalk handwriting → Xiao-Pi hints → study-asset reference |

### Xiao-Pi mascot vectors (`mascot/`)

Vector masters verified 100% geometry- and palette-identical to [`frontend/src/sandbox/pi-mascot.ts`](../../frontend/src/sandbox/pi-mascot.ts):

- [pi-parchment.svg](mascot/pi-parchment.svg) · [pi-obsidian.svg](mascot/pi-obsidian.svg) · [pi-slate.svg](mascot/pi-slate.svg) · [pi-trio.svg](mascot/pi-trio.svg)

## Updating & re-exporting

Keep SVG masters and their corresponding PNG exports in sync. To regenerate directly from the SVGs in this repository with Playwright Chromium:

```sh
frontend/node_modules/.bin/playwright screenshot \
  --browser chromium \
  --viewport-size "1600,900" \
  "file://$PWD/docs/assets/mathscape-hero.svg" \
  docs/assets/mathscape-hero.png
```

For full multi-asset rebuilds, contact sheets, high-bitrate MP4/ProRes trailers, and GitHub Social Preview covers (which stay outside this repository), use the scripts and verification manifests in `mathscape-studio`.
