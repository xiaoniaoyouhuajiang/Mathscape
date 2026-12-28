/**
 * Unified 1.75px stroke SVG icon set for the Xiao-Pi dialogue workspace.
 * Replaces ad-hoc Unicode glyphs and CSS pseudo-element shapes with crisp,
 * theme-inheriting (`currentColor`) vector icons inspired by Kettu's visual
 * restraint.
 */

const SVG_NS = "http://www.w3.org/2000/svg";

export type PiIconName =
  | "threads"
  | "plus"
  | "review"
  | "search"
  | "pin-rail"
  | "unpin-rail"
  | "pin"
  | "edit"
  | "archive"
  | "unarchive"
  | "trash"
  | "restore"
  | "more"
  | "chevron-down"
  | "sliders"
  | "dock-sidebar"
  | "dock-float"
  | "minimize"
  | "close"
  | "copy"
  | "check"
  | "quote"
  | "retry"
  | "play"
  | "step-search"
  | "step-read"
  | "step-execute"
  | "step-file"
  | "step-think"
  | "step-approval"
  | "step-error"
  | "step-mcp"
  | "step-tool"
  | "outline"
  | "annotate"
  | "arrow-up"
  | "arrow-down"
  | "return-anchor"
  | "pause"
  | "slash"
  | "bookmark";

const PATHS: Record<PiIconName, readonly string[]> = {
  threads: [
    "M3.5 5.25h11",
    "M3.5 9h7.5",
    "M3.5 12.75h9.5",
  ],
  plus: [
    "M9 3.75v10.5",
    "M3.75 9h10.5",
  ],
  review: [
    "M4.25 4.25h9.5a1 1 0 0 1 1 1v7.5a1 1 0 0 1-1 1h-9.5a1 1 0 0 1-1-1v-7.5a1 1 0 0 1 1-1Z",
    "M6.5 9.25l1.75 1.75 3.5-3.75",
  ],
  search: [
    "M8.25 13a4.75 4.75 0 1 0 0-9.5 4.75 4.75 0 0 0 0 9.5Z",
    "M11.75 11.75L14.5 14.5",
  ],
  "pin-rail": [
    "M3.25 4.25h11.5a1 1 0 0 1 1 1v7.5a1 1 0 0 1-1 1H3.25a1 1 0 0 1-1-1v-7.5a1 1 0 0 1 1-1Z",
    "M7.25 4.25v9.5",
  ],
  "unpin-rail": [
    "M3.25 4.25h11.5a1 1 0 0 1 1 1v7.5a1 1 0 0 1-1 1H3.25a1 1 0 0 1-1-1v-7.5a1 1 0 0 1 1-1Z",
    "M7.25 4.25v9.5",
    "M9.75 9h3",
  ],
  pin: [
    "M6.25 3.5h5.5l-.85 4.1 1.85 1.65v.75H5.25v-.75L7.1 7.6 6.25 3.5Z",
    "M9 10v4.5",
  ],
  edit: [
    "M11.6 3.65a1.4 1.4 0 0 1 1.98 1.98L6.5 12.7l-2.75.65.65-2.75 7.2-6.95Z",
  ],
  archive: [
    "M3.25 4.25h11.5v2.5H3.25v-2.5Z",
    "M4.25 6.75v6.5a1 1 0 0 0 1 1h7.5a1 1 0 0 0 1-1v-6.5",
    "M7.25 9.75h3.5",
  ],
  unarchive: [
    "M3.25 4.25h11.5v2.5H3.25v-2.5Z",
    "M4.25 6.75v6.5a1 1 0 0 0 1 1h7.5a1 1 0 0 0 1-1v-6.5",
    "M9 12V8.75",
    "M7.35 10.25 9 8.6l1.65 1.65",
  ],
  trash: [
    "M4 5.25h10",
    "M6.75 5.25V3.9c0-.36.29-.65.65-.65h3.2c.36 0 .65.29.65.65v1.35",
    "M5.25 5.25l.55 8.1a1 1 0 0 0 1 .93h4.4a1 1 0 0 0 1-.93l.55-8.1",
  ],
  restore: [
    "M4.25 7.75h6.25a3.25 3.25 0 1 1 0 6.5H7.5",
    "M6.5 5.5 4.25 7.75 6.5 10",
  ],
  more: [
    "M4.5 9a.85.85 0 1 0 0 .01",
    "M9 9a.85.85 0 1 0 0 .01",
    "M13.5 9a.85.85 0 1 0 0 .01",
  ],
  "chevron-down": [
    "M5.25 7.25 9 11l3.75-3.75",
  ],
  sliders: [
    "M3.75 5.75h10.5",
    "M3.75 12.25h10.5",
    "M7 4v3.5",
    "M11 10.5V14",
  ],
  "dock-sidebar": [
    "M3.25 4.25h11.5a1 1 0 0 1 1 1v7.5a1 1 0 0 1-1 1H3.25a1 1 0 0 1-1-1v-7.5a1 1 0 0 1 1-1Z",
    "M11.25 4.25v9.5",
  ],
  "dock-float": [
    "M3.25 4.75h8.5a1 1 0 0 1 1 1v5.5a1 1 0 0 1-1 1h-8.5a1 1 0 0 1-1-1v-5.5a1 1 0 0 1 1-1Z",
    "M6.5 12.25v1a1 1 0 0 0 1 1h6.25a1 1 0 0 0 1-1v-5a1 1 0 0 0-1-1h-1",
  ],
  minimize: [
    "M4.5 9.25h9",
  ],
  close: [
    "M5 5l8 8",
    "M13 5l-8 8",
  ],
  copy: [
    "M6.75 6.75h6.5a1 1 0 0 1 1 1v6.5a1 1 0 0 1-1 1h-6.5a1 1 0 0 1-1-1v-6.5a1 1 0 0 1 1-1Z",
    "M4.75 11.25h-.5a1 1 0 0 1-1-1v-6a1 1 0 0 1 1-1h6a1 1 0 0 1 1 1v.5",
  ],
  check: [
    "M4.25 9.5l3 3 6.5-6.75",
  ],
  quote: [
    "M5 10.5h3v3H5v-3Zm0 0c0-2.5 1.1-4.1 3-5",
    "M10.5 10.5h3v3h-3v-3Zm0 0c0-2.5 1.1-4.1 3-5",
  ],
  retry: [
    "M13.5 9a4.5 4.5 0 1 1-1.35-3.2L14 7.5",
    "M14 4.25V7.5h-3.25",
  ],
  play: [
    "M6.5 4.75 13.25 9 6.5 13.25V4.75Z",
  ],
  "step-search": [
    "M8.25 13a4.75 4.75 0 1 0 0-9.5 4.75 4.75 0 0 0 0 9.5Z",
    "M11.75 11.75L14.5 14.5",
  ],
  "step-read": [
    "M4.75 3.75h6l2.5 2.5v8a1 1 0 0 1-1 1h-7.5a1 1 0 0 1-1-1v-9.5a1 1 0 0 1 1-1Z",
    "M6.75 9.25h4.5",
    "M6.75 12h3.25",
  ],
  "step-execute": [
    "M4.5 6.25 7.75 9 4.5 11.75",
    "M9.25 12h4.25",
  ],
  "step-file": [
    "M4.75 3.75h6l2.5 2.5v8a1 1 0 0 1-1 1h-7.5a1 1 0 0 1-1-1v-9.5a1 1 0 0 1 1-1Z",
    "M10.5 3.75v2.75h2.75",
  ],
  "step-think": [
    "M9 3.75a4.25 4.25 0 0 1 2.5 7.68V13a.75.75 0 0 1-.75.75h-3.5A.75.75 0 0 1 6.5 13v-1.57A4.25 4.25 0 0 1 9 3.75Z",
    "M7.5 15.25h3",
  ],
  "step-approval": [
    "M9 3.5l5 2v3.75c0 2.9-2.05 5.15-5 5.75-2.95-.6-5-2.85-5-5.75V5.5l5-2Z",
    "M6.75 9.25l1.5 1.5 3-3",
  ],
  "step-error": [
    "M9 3.75a5.25 5.25 0 1 0 0 10.5 5.25 5.25 0 0 0 0-10.5Z",
    "M9 6.5v3.25",
    "M9 12h.01",
  ],
  "step-mcp": [
    "M6.75 4.25v3",
    "M11.25 4.25v3",
    "M5.25 7.25h7.5v1.75a3.75 3.75 0 0 1-7.5 0V7.25Z",
    "M9 12.75v2",
  ],
  "step-tool": [
    "M11.7 4.4a3 3 0 0 0-3.7 3.7L4.4 11.7a1.2 1.2 0 1 0 1.7 1.7l3.6-3.6a3 3 0 0 0 3.7-3.7l-1.5 1.5-1.7-1.7 1.5-1.5Z",
  ],
  outline: [
    "M4 5.25h10",
    "M6.5 9h7.5",
    "M6.5 12.75h7.5",
    "M4 9h.01",
    "M4 12.75h.01",
  ],
  annotate: [
    "M4.25 4.25h9.5a1 1 0 0 1 1 1v5.75a1 1 0 0 1-1 1H8.25L5.25 14.25V12h-1a1 1 0 0 1-1-1V5.25a1 1 0 0 1 1-1Z",
    "M9 6.5v3.25",
    "M7.375 8.125h3.25",
  ],
  "arrow-up": [
    "M9 13.25V4.75",
    "M5.5 8.25 9 4.75l3.5 3.5",
  ],
  "arrow-down": [
    "M9 4.75v8.5",
    "M5.5 9.75 9 13.25l3.5-3.5",
  ],
  "return-anchor": [
    "M6.75 5.25 3.75 8.25l3 3",
    "M4.25 8.25h6.5a3.25 3.25 0 1 1 0 6.5H8",
  ],
  pause: [
    "M6.5 4.75v8.5",
    "M11.5 4.75v8.5",
  ],
  slash: [
    "M11.5 3.75 6.5 14.25",
  ],
  bookmark: [
    "M5.25 3.75h7.5a.75.75 0 0 1 .75.75v9.75L9 11.4 4.5 14.25V4.5a.75.75 0 0 1 .75-.75Z",
  ],
};

export function createPiIcon(name: PiIconName, className = "pi-svg-icon"): SVGSVGElement {
  const svg = document.createElementNS(SVG_NS, "svg");
  svg.setAttribute("viewBox", "0 0 18 18");
  svg.setAttribute("width", "15");
  svg.setAttribute("height", "15");
  svg.setAttribute("fill", "none");
  svg.setAttribute("aria-hidden", "true");
  if (className) svg.setAttribute("class", className);
  for (const d of PATHS[name]) {
    const path = document.createElementNS(SVG_NS, "path");
    path.setAttribute("d", d);
    path.setAttribute("stroke", "currentColor");
    path.setAttribute("stroke-width", name === "more" ? "2.1" : "1.65");
    path.setAttribute("stroke-linecap", "round");
    path.setAttribute("stroke-linejoin", "round");
    svg.append(path);
  }
  return svg;
}
