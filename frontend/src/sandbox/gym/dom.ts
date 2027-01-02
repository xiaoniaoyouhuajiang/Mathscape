/** Text-only DOM helpers. Gym content is never assigned through `innerHTML`. */
export function el<K extends keyof HTMLElementTagNameMap>(
  tag: K,
  className = "",
  text = "",
): HTMLElementTagNameMap[K] {
  const node = document.createElement(tag);
  if (className) node.className = className;
  if (text) node.textContent = text;
  return node;
}

export type ButtonTone = "primary" | "secondary" | "quiet";

/** `key` lets the reader put focus back on the same control after a re-render. */
export function button(label: string, key: string, onClick: () => void, tone: ButtonTone = "secondary"): HTMLButtonElement {
  const node = el("button", `sandbox-btn sandbox-btn-${tone}`, label);
  node.type = "button";
  node.dataset.gymKey = key;
  node.onclick = onClick;
  return node;
}

/**
 * Problem statements use a small Markdown subset: blank-line paragraphs, `**bold**` and
 * four-space code blocks. Everything else stays literal text.
 */
export function renderStatement(source: string): HTMLElement {
  const root = el("div", "gym-statement");
  for (const block of source.split(/\n{2,}/)) {
    if (!block.trim()) continue;
    const lines = block.split("\n");
    if (lines.every((line) => line.startsWith("    "))) {
      root.append(el("pre", "", lines.map((line) => line.slice(4)).join("\n")));
      continue;
    }
    const paragraph = el("p");
    block.split(/\*\*(.+?)\*\*/g).forEach((part, index) => {
      if (part) paragraph.append(index % 2 === 1 ? el("strong", "", part) : part);
    });
    root.append(paragraph);
  }
  return root;
}
