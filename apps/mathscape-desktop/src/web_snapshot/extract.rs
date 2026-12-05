//! Static HTML to cleaned Markdown.
//!
//! The page is never executed or rendered: it is parsed, the main content is
//! picked, and what the Reader can show (text, headings, lists, tables, code,
//! formulas, images) is rewritten as Markdown. Images become numbered slots
//! that the caller fills with stored resources once they are downloaded.

use scraper::{ElementRef, Html, Node, Selector};
use url::Url;

pub(crate) const EXTRACTOR_VERSION: &str = "mathscape-web-extract/1";

const SLOT_OPEN: char = '\u{E000}';
const SLOT_CLOSE: char = '\u{E001}';
const MIN_MAIN_TEXT_CHARS: usize = 200;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ImageSlot {
    /// Absolute address, or `None` when the page gave none that can be fetched.
    pub url: Option<Url>,
    pub alt: String,
    /// The reference as written in the page, for the "not stored" note.
    pub reference: String,
}

#[derive(Clone, Debug)]
pub(crate) struct ExtractedPage {
    pub title: Option<String>,
    pub author: Option<String>,
    pub images: Vec<ImageSlot>,
    /// Markdown with image slots still open; see [`ExtractedPage::render`].
    body: String,
}

impl ExtractedPage {
    pub fn has_text(&self) -> bool {
        self.body
            .chars()
            .any(|c| !c.is_whitespace() && c != SLOT_OPEN && c != SLOT_CLOSE && !c.is_ascii_digit())
    }

    /// Fills each image slot with whatever `image` returns for its index.
    pub fn render(&self, image: impl Fn(usize) -> String) -> String {
        let mut out = String::with_capacity(self.body.len());
        let mut rest = self.body.as_str();
        while let Some(start) = rest.find(SLOT_OPEN) {
            out.push_str(&rest[..start]);
            let after = &rest[start + SLOT_OPEN.len_utf8()..];
            let Some(end) = after.find(SLOT_CLOSE) else {
                rest = after;
                continue;
            };
            if let Ok(index) = after[..end].parse::<usize>() {
                out.push_str(&image(index));
            }
            rest = &after[end + SLOT_CLOSE.len_utf8()..];
        }
        out.push_str(rest);
        let mut text = out.trim().to_owned();
        text.push('\n');
        text
    }
}

/// Brackets are written as entities: `\[` would open a formula in the Reader.
pub(crate) fn escape_inline(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '[' => out.push_str("&#91;"),
            ']' => out.push_str("&#93;"),
            '*' | '_' | '`' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
    }
    out
}

/// Parses `html` (already decoded) and extracts the main content.
pub(crate) fn extract(html: &str, page_url: &Url) -> ExtractedPage {
    let document = Html::parse_document(html);
    let base = select_first(&document, "base[href]")
        .and_then(|element| element.value().attr("href"))
        .and_then(|href| page_url.join(href).ok())
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .unwrap_or_else(|| page_url.clone());
    let title = meta_content(&document, "meta[property=\"og:title\"]")
        .or_else(|| {
            select_first(&document, "title").map(|e| collapse(&e.text().collect::<String>()))
        })
        .or_else(|| select_first(&document, "h1").map(|e| collapse(&e.text().collect::<String>())))
        .filter(|value| !value.is_empty());
    let author = meta_content(&document, "meta[name=\"author\"]")
        .or_else(|| meta_content(&document, "meta[property=\"article:author\"]"))
        .or_else(|| distill_authors(&document))
        .filter(|value| !value.is_empty() && !value.starts_with("http"));

    let root = main_content(&document);
    let mut walker = Walker {
        base,
        images: Vec::new(),
    };
    let mut body = walker.blocks(root);
    let has_heading = root
        .descendants()
        .filter_map(ElementRef::wrap)
        .any(|element| element.value().name() == "h1" && !is_dropped(&element));
    if let (false, Some(title)) = (has_heading, &title) {
        body = format!("# {}\n\n{body}", escape_inline(title));
    }
    ExtractedPage {
        title,
        author,
        images: walker.images,
        body,
    }
}

fn select_first<'a>(document: &'a Html, selector: &str) -> Option<ElementRef<'a>> {
    let selector = Selector::parse(selector).ok()?;
    document.select(&selector).next()
}

fn meta_content(document: &Html, selector: &str) -> Option<String> {
    select_first(document, selector)
        .and_then(|element| element.value().attr("content"))
        .map(collapse)
}

fn distill_authors(document: &Html) -> Option<String> {
    let script = select_first(document, "d-front-matter script[type=\"text/json\"]")?;
    let json =
        serde_json::from_str::<serde_json::Value>(&script.text().collect::<String>()).ok()?;
    let names: Vec<String> = json
        .get("authors")?
        .as_array()?
        .iter()
        .filter_map(|entry| entry.get("author").and_then(serde_json::Value::as_str))
        .map(collapse)
        .filter(|name| !name.is_empty())
        .collect();
    (!names.is_empty()).then(|| names.join(", "))
}

fn text_len(element: &ElementRef<'_>) -> usize {
    element.text().map(|text| text.trim().chars().count()).sum()
}

/// Where sites keep the text itself, most specific first; `<body>` when none
/// of them holds real text.
const MAIN_CONTENT_SELECTORS: [&str; 10] = [
    ".mw-parser-output",
    ".entry-content",
    ".post-content",
    ".article-content",
    ".markdown-body",
    "d-article",
    "article",
    "main",
    "[role=\"main\"]",
    "#content",
];

fn main_content(document: &Html) -> ElementRef<'_> {
    for selector in MAIN_CONTENT_SELECTORS {
        let selector = Selector::parse(selector).expect("static selector");
        let mut best: Option<(usize, ElementRef<'_>)> = None;
        for element in document.select(&selector) {
            let len = text_len(&element);
            // Document order: an outer element wins over one nested in it.
            if len >= MIN_MAIN_TEXT_CHARS && best.is_none_or(|(known, _)| len > known) {
                best = Some((len, element));
            }
        }
        if let Some((_, element)) = best {
            return element;
        }
    }
    select_first(document, "body").unwrap_or_else(|| document.root_element())
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has_class(element: &ElementRef<'_>, name: &str) -> bool {
    element.value().classes().any(|class| class == name)
}

fn is_math(element: &ElementRef<'_>) -> bool {
    let name = element.value().name();
    name == "math"
        || has_class(element, "katex")
        || has_class(element, "katex-display")
        || (name == "script"
            && element
                .value()
                .attr("type")
                .is_some_and(|kind| kind.starts_with("math/tex")))
}

fn is_dropped(element: &ElementRef<'_>) -> bool {
    let value = element.value();
    if is_math(element) {
        return false;
    }
    // An aside is usually a sidebar, but some pages put their worked examples in one.
    if value.name() == "aside" {
        let examples = Selector::parse("table, pre, math, .katex").expect("static selector");
        return element.select(&examples).next().is_none();
    }
    matches!(
        value.name(),
        "script"
            | "style"
            | "nav"
            | "footer"
            | "form"
            | "button"
            | "input"
            | "select"
            | "textarea"
            | "iframe"
            | "noscript"
            | "template"
            | "object"
            | "embed"
            | "video"
            | "audio"
            | "canvas"
            | "svg"
            | "head"
            | "dialog"
            | "d-front-matter"
            | "d-bibliography"
    ) || value.attr("hidden").is_some()
        || value.attr("aria-hidden") == Some("true")
        || value.attr("role") == Some("navigation")
        || [
            "MathJax_Preview",
            // Wikipedia: the picture of a formula whose TeX is kept, edit links, link boxes.
            "mwe-math-fallback-image-inline",
            "mwe-math-fallback-image-display",
            "mw-editsection",
            "navbox",
            "noprint",
        ]
        .iter()
        .any(|class| has_class(element, class))
        || is_animation_stub(element)
}

/// Pre-animation DOM placeholders (e.g. CSS bars animated from `data-from` to
/// `data-to` by JS) hold stale initial numbers when read statically.
fn is_animation_stub(element: &ElementRef<'_>) -> bool {
    let value = element.value();
    if value.attr("data-from").is_none() || value.attr("data-to").is_none() {
        return false;
    }
    let structured =
        Selector::parse("p, table, img, pre, ul, ol, details").expect("static selector");
    element.select(&structured).next().is_none()
}

/// Accessible description on a non-`<img>` visual widget (such as a JS-drawn
/// chart `<div role="img" aria-label="..."></div>`) that has no static text.
fn accessible_img_label(element: &ElementRef<'_>) -> Option<String> {
    let value = element.value();
    if value.name() == "img" || value.attr("role") != Some("img") {
        return None;
    }
    if !element.text().collect::<String>().trim().is_empty() {
        return None;
    }
    value
        .attr("aria-label")
        .map(collapse)
        .filter(|label| !label.is_empty())
}

fn push_inline_piece(buf: &mut String, piece: &str) {
    if piece.is_empty() {
        return;
    }
    let needs_space = (buf.ends_with(SLOT_CLOSE)
        && piece.chars().next().is_some_and(|c| !c.is_whitespace()))
        || (piece.starts_with(SLOT_OPEN) && buf.chars().last().is_some_and(|c| !c.is_whitespace()));
    if needs_space {
        buf.push(' ');
    }
    buf.push_str(piece);
}

fn is_block(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "section"
            | "aside"
            | "article"
            | "main"
            | "header"
            | "body"
            | "html"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "li"
            | "blockquote"
            | "pre"
            | "hr"
            | "table"
            | "figure"
            | "figcaption"
            | "dl"
            | "dt"
            | "dd"
            | "details"
            | "summary"
            | "center"
            | "address"
            | "d-article"
            | "d-title"
            | "d-byline"
            | "d-appendix"
            | "d-code"
    )
}

fn is_block_element(element: &ElementRef<'_>) -> bool {
    let name = element.value().name();
    if is_block(name) {
        return true;
    }
    // Custom elements (e.g. web components wrapping sections or cards) may
    // host block-level children; flattening them inline would collapse all
    // headings, paragraphs and tables inside into one line.
    name.contains('-')
        && !matches!(name, "d-footnote" | "d-cite")
        && element
            .children()
            .filter_map(ElementRef::wrap)
            .any(|child| !is_dropped(&child) && is_block_element(&child))
}

struct Walker {
    base: Url,
    images: Vec<ImageSlot>,
}

fn push_block(out: &mut String, block: &str) {
    let block = block.trim_matches('\n');
    if block.trim().is_empty() {
        return;
    }
    if !out.is_empty() {
        out.push_str("\n\n");
    }
    out.push_str(block);
}

fn prefix_lines(text: &str, first: &str, rest: &str) -> String {
    text.lines()
        .enumerate()
        .map(|(index, line)| {
            let prefix = if index == 0 { first } else { rest };
            if line.is_empty() {
                prefix.trim_end().to_owned()
            } else {
                format!("{prefix}{line}")
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
}

impl Walker {
    /// Block-level Markdown of an element's children.
    fn blocks(&mut self, element: ElementRef<'_>) -> String {
        let mut out = String::new();
        let mut paragraph = String::new();
        for child in element.children() {
            match child.value() {
                Node::Text(text) => paragraph.push_str(&inline_text(text)),
                Node::Element(_) => {
                    let Some(child) = ElementRef::wrap(child) else {
                        continue;
                    };
                    if is_dropped(&child) {
                        continue;
                    }
                    if is_block_element(&child) && !is_math(&child) {
                        push_block(&mut out, &flush_inline(&mut paragraph));
                        let block = self.block(child);
                        push_block(&mut out, &block);
                    } else {
                        let piece = self.inline(child);
                        if child.value().name() == "d-cite" && piece.is_empty() {
                            trim_space_before_empty_cite(&mut paragraph, child);
                        } else {
                            push_inline_piece(&mut paragraph, &piece);
                        }
                    }
                }
                _ => {}
            }
        }
        push_block(&mut out, &flush_inline(&mut paragraph));
        out
    }

    fn block(&mut self, element: ElementRef<'_>) -> String {
        let name = element.value().name();
        match name {
            "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
                let level = name[1..].parse::<usize>().unwrap_or(1);
                let text = collapse(&self.inline_children(element));
                if text.is_empty() {
                    String::new()
                } else {
                    format!("{} {text}", "#".repeat(level))
                }
            }
            "ul" | "ol" => {
                let mut out = String::new();
                let mut number = element
                    .value()
                    .attr("start")
                    .and_then(|start| start.parse::<u64>().ok())
                    .unwrap_or(1);
                for item in element.children().filter_map(ElementRef::wrap) {
                    if item.value().name() != "li" || is_dropped(&item) {
                        continue;
                    }
                    let marker = if name == "ol" {
                        number += 1;
                        format!("{}. ", number - 1)
                    } else {
                        "- ".to_owned()
                    };
                    let body = self.blocks(item);
                    if body.trim().is_empty() {
                        continue;
                    }
                    if !out.is_empty() {
                        out.push('\n');
                    }
                    out.push_str(&prefix_lines(&body, &marker, &" ".repeat(marker.len())));
                }
                out
            }
            "blockquote" => prefix_lines(&self.blocks(element), "> ", "> "),
            "pre" => {
                let mut code = String::new();
                for node in element.descendants() {
                    match node.value() {
                        Node::Text(text) => code.push_str(text),
                        Node::Element(inner) if inner.name() == "br" => code.push('\n'),
                        _ => {}
                    }
                }
                let language = element
                    .descendants()
                    .filter_map(ElementRef::wrap)
                    .flat_map(|e| e.value().classes().map(str::to_owned).collect::<Vec<_>>())
                    .find_map(|class| {
                        class
                            .strip_prefix("language-")
                            .or_else(|| class.strip_prefix("lang-"))
                            .map(str::to_owned)
                    })
                    .filter(|lang| {
                        lang.chars()
                            .all(|c| c.is_ascii_alphanumeric() || "+-#".contains(c))
                    })
                    .unwrap_or_default();
                let longest = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
                let fence = "`".repeat(longest.max(2) + 1);
                format!("{fence}{language}\n{}\n{fence}", code.trim_matches('\n'))
            }
            "hr" => "---".to_owned(),
            "table" => self.table(element),
            "figure" => self.figure(element),
            "figcaption" | "summary" | "dt" => {
                let text = collapse(&self.inline_children(element));
                if text.is_empty() {
                    String::new()
                } else if name == "figcaption" {
                    format!("*{text}*")
                } else {
                    format!("**{text}**")
                }
            }
            _ => {
                if let Some(label) = accessible_img_label(&element) {
                    escape_inline(&label)
                } else {
                    self.blocks(element)
                }
            }
        }
    }

    fn figure(&mut self, element: ElementRef<'_>) -> String {
        if !should_compact_figure(&element) {
            return self.blocks(element);
        }
        let mut captions = Vec::new();
        let mut content_roots = Vec::new();
        for child in element.children().filter_map(ElementRef::wrap) {
            if is_dropped(&child) {
                continue;
            }
            if child.value().name() == "figcaption" {
                let cap = collapse(&self.inline_children(child));
                if !cap.is_empty() {
                    captions.push(format!("*{cap}*"));
                }
            } else {
                content_roots.push(child);
            }
        }

        let mut sections = Vec::new();
        for root in content_roots {
            self.collect_widget_sections(root, &mut sections);
        }

        let mut out = String::new();
        if !sections.is_empty() {
            let quoted = prefix_lines(&sections.join("\n\n"), "> ", "> ");
            push_block(&mut out, &quoted);
        }
        for cap in captions {
            push_block(&mut out, &cap);
        }
        out
    }

    /// Walks a non-prose visual widget (`<figure>` made of nested `<div>` cards
    /// or CSS charts) and emits compact lines/bullets so it renders as one
    /// readable blockquote instead of dozens of 1-word paragraphs.
    fn collect_widget_sections(&mut self, element: ElementRef<'_>, sections: &mut Vec<String>) {
        // Peel single-child wrapper `<div>`s (e.g. `<div class="teaser">`).
        let mut current = element;
        loop {
            let children: Vec<ElementRef<'_>> = current
                .children()
                .filter_map(ElementRef::wrap)
                .filter(|child| !is_dropped(child))
                .collect();
            let has_direct_text = current.children().any(|node| match node.value() {
                Node::Text(text) => !text.trim().is_empty(),
                _ => false,
            });
            if !has_direct_text
                && children.len() == 1
                && children[0].value().name() == "div"
                && accessible_img_label(&children[0]).is_none()
            {
                current = children[0];
            } else {
                break;
            }
        }

        let children: Vec<ElementRef<'_>> = current
            .children()
            .filter_map(ElementRef::wrap)
            .filter(|child| !is_dropped(child))
            .collect();
        let has_direct_text = current.children().any(|node| match node.value() {
            Node::Text(text) => !text.trim().is_empty(),
            _ => false,
        });

        // Container of sibling cards (each child is a compound `<div>` with sub-divs).
        if !has_direct_text
            && children.len() >= 2
            && children.iter().all(|c| c.value().name() == "div")
            && children.iter().all(|c| has_nested_div(*c))
        {
            let mut items = Vec::new();
            for card in children {
                if let Some(line) = self.compact_widget_card(card) {
                    items.push(format!("- {line}"));
                }
            }
            if !items.is_empty() {
                sections.push(items.join("\n"));
            }
            return;
        }

        // Mixed visual container: title / demo / legend / card groups.
        let mut bullet_run: Vec<String> = Vec::new();
        let flush_bullets = |run: &mut Vec<String>, out: &mut Vec<String>| {
            if !run.is_empty() {
                out.push(std::mem::take(run).join("\n"));
            }
        };
        if !has_direct_text
            && !children.is_empty()
            && children.iter().any(|c| c.value().name() == "div")
        {
            for child in children {
                if child.value().name() == "div" && has_nested_div(child) {
                    let sub_divs: Vec<ElementRef<'_>> = child
                        .children()
                        .filter_map(ElementRef::wrap)
                        .filter(|c| !is_dropped(c) && c.value().name() == "div")
                        .collect();
                    let sub_has_text = child.children().any(|node| match node.value() {
                        Node::Text(text) => !text.trim().is_empty(),
                        _ => false,
                    });
                    // Sub-container holding multiple sibling cards (e.g. `.cp-models`).
                    if !sub_has_text
                        && sub_divs.len() >= 2
                        && sub_divs.iter().all(|c| has_nested_div(*c))
                    {
                        for card in sub_divs {
                            if let Some(line) = self.compact_widget_card(card) {
                                bullet_run.push(format!("- {line}"));
                            }
                        }
                    } else if let Some(line) = self.compact_widget_card(child) {
                        bullet_run.push(format!("- {line}"));
                    }
                } else {
                    flush_bullets(&mut bullet_run, sections);
                    let line = self.compact_widget_leaf(child);
                    if !line.is_empty() {
                        // First short line of a figure acts as its title.
                        if sections.is_empty()
                            && line.chars().count() <= 80
                            && !line.contains(SLOT_OPEN)
                            && !line.contains("**")
                        {
                            sections.push(format!("**{line}**"));
                        } else {
                            sections.push(line);
                        }
                    }
                }
            }
            flush_bullets(&mut bullet_run, sections);
            return;
        }

        let leaf = self.compact_widget_leaf(current);
        if !leaf.is_empty() {
            sections.push(leaf);
        }
    }

    fn compact_widget_card(&mut self, card: ElementRef<'_>) -> Option<String> {
        let mut pieces = Vec::new();
        self.collect_widget_leaves(card, &mut pieces);
        if pieces.is_empty() {
            return None;
        }
        if pieces.len() == 1 {
            return Some(pieces.remove(0));
        }
        let first = pieces.remove(0);
        let rest = pieces.join(" · ");
        if first.chars().count() <= 36 && !first.contains(SLOT_OPEN) && !first.contains("**") {
            Some(format!("**{first}** — {rest}"))
        } else {
            Some(format!("{first} · {rest}"))
        }
    }

    fn collect_widget_leaves(&mut self, element: ElementRef<'_>, pieces: &mut Vec<String>) {
        if is_dropped(&element) {
            return;
        }
        if let Some(label) = accessible_img_label(&element) {
            pieces.push(escape_inline(&label));
            return;
        }
        if has_nested_div(element) {
            for child in element.children() {
                match child.value() {
                    Node::Text(text) => {
                        let t = collapse(&inline_text(text));
                        if !t.is_empty() {
                            pieces.push(t);
                        }
                    }
                    Node::Element(_) => {
                        if let Some(el) = ElementRef::wrap(child) {
                            self.collect_widget_leaves(el, pieces);
                        }
                    }
                    _ => {}
                }
            }
        } else {
            let text = self.compact_widget_leaf(element);
            if !text.is_empty() {
                pieces.push(text);
            }
        }
    }

    /// Renders a leaf widget block (such as a legend row of adjacent `<span>`s
    /// with no text node between them) without gluing adjacent spans together.
    fn compact_widget_leaf(&mut self, element: ElementRef<'_>) -> String {
        if let Some(label) = accessible_img_label(&element) {
            return escape_inline(&label);
        }
        let children: Vec<_> = element.children().collect();
        let has_any_text_node = children
            .iter()
            .any(|node| matches!(node.value(), Node::Text(text) if !text.is_empty()));
        let span_elements: Vec<ElementRef<'_>> = children
            .iter()
            .copied()
            .filter_map(ElementRef::wrap)
            .filter(|el| !is_dropped(el))
            .collect();
        if !has_any_text_node
            && span_elements.len() >= 2
            && span_elements.iter().all(|el| el.value().name() == "span")
        {
            let parts: Vec<String> = span_elements
                .into_iter()
                .map(|el| collapse(&self.inline(el)))
                .filter(|s| !s.is_empty())
                .collect();
            if parts.len() >= 2 {
                return parts.join(" · ");
            }
        }
        collapse(&self.inline_children(element))
    }

    fn table(&mut self, table: ElementRef<'_>) -> String {
        let mut rows: Vec<Vec<String>> = Vec::new();
        let mut caption = String::new();
        for element in table.descendants().filter_map(ElementRef::wrap) {
            // Cells of a nested table belong to that table's own text.
            let owner = element
                .ancestors()
                .filter_map(ElementRef::wrap)
                .find(|ancestor| ancestor.value().name() == "table");
            if owner.map(|owner| owner.id()) != Some(table.id()) {
                continue;
            }
            match element.value().name() {
                "caption" => caption = collapse(&self.inline_children(element)),
                "tr" => {
                    let cells: Vec<String> = element
                        .children()
                        .filter_map(ElementRef::wrap)
                        .filter(|cell| matches!(cell.value().name(), "td" | "th"))
                        .map(|cell| {
                            collapse(&self.blocks(cell).replace('\n', " ")).replace('|', "\\|")
                        })
                        .collect();
                    if !cells.is_empty() {
                        rows.push(cells);
                    }
                }
                _ => {}
            }
        }
        if rows.is_empty() {
            return String::new();
        }
        let width = rows.iter().map(Vec::len).max().unwrap_or(1);
        let line = |cells: &[String]| {
            let mut cells = cells.to_vec();
            cells.resize(width, String::new());
            format!("| {} |", cells.join(" | "))
        };
        let mut out = String::new();
        if !caption.is_empty() {
            out.push_str(&format!("*{caption}*\n\n"));
        }
        out.push_str(&line(&rows[0]));
        out.push('\n');
        out.push_str(&line(&vec!["---".to_owned(); width]));
        for row in &rows[1..] {
            out.push('\n');
            out.push_str(&line(row));
        }
        out
    }

    fn inline_children(&mut self, element: ElementRef<'_>) -> String {
        let mut out = String::new();
        for child in element.children() {
            match child.value() {
                Node::Text(text) => out.push_str(&inline_text(text)),
                Node::Element(_) => {
                    if let Some(child) = ElementRef::wrap(child)
                        && !is_dropped(&child)
                    {
                        let piece = self.inline(child);
                        if child.value().name() == "d-cite" && piece.is_empty() {
                            trim_space_before_empty_cite(&mut out, child);
                        } else {
                            push_inline_piece(&mut out, &piece);
                        }
                    }
                }
                _ => {}
            }
        }
        out
    }

    fn inline(&mut self, element: ElementRef<'_>) -> String {
        if is_math(&element) {
            return math(element);
        }
        let name = element.value().name();
        match name {
            "br" => "\\\n".to_owned(),
            "img" => self.image(element),
            "sub" | "sup" => {
                let inner = self.inline_children(element);
                let text = inner.trim();
                let mark = if name == "sub" { '_' } else { '^' };
                // A citation marker is not an exponent.
                if text.is_empty()
                    || has_class(&element, "reference")
                    || text.contains('[')
                    || text.contains("&#91;")
                {
                    inner
                } else if text
                    .chars()
                    .all(|c| c.is_alphanumeric() || " +-−,=′".contains(c))
                {
                    format!("${mark}{{{}}}$", text.replace('−', "-").replace('′', "'"))
                } else {
                    format!("{}{mark}({text})", if name == "sub" { "\\" } else { "" })
                }
            }
            "strong" | "b" => wrap(&self.inline_children(element), "**"),
            "em" | "i" => wrap(&self.inline_children(element), "*"),
            "code" | "kbd" | "samp" | "tt" => {
                let code = collapse(&element.text().collect::<String>());
                if code.is_empty() {
                    String::new()
                } else if code.contains('`') {
                    format!("`` {code} ``")
                } else {
                    format!("`{code}`")
                }
            }
            "a" => {
                let text = self.inline_children(element);
                let href = element
                    .value()
                    .attr("href")
                    .and_then(|href| self.base.join(href).ok())
                    .filter(|url| matches!(url.scheme(), "http" | "https"))
                    // A jump within the page (a footnote marker) has nowhere to go here.
                    .filter(|url| {
                        url.fragment().is_none()
                            || url[..url::Position::AfterQuery]
                                != self.base[..url::Position::AfterQuery]
                    });
                match href {
                    Some(url) if !text.trim().is_empty() && !text.contains(SLOT_OPEN) => {
                        format!(
                            "[{}]({})",
                            text.trim(),
                            url.as_str().replace('(', "%28").replace(')', "%29")
                        )
                    }
                    _ => text,
                }
            }
            "d-footnote" => {
                let note = collapse(&self.blocks(element));
                if note.is_empty() {
                    String::new()
                } else {
                    format!(" ({note})")
                }
            }
            "d-cite" => {
                let inner = collapse(&self.inline_children(element));
                if inner.is_empty() {
                    String::new()
                } else {
                    format!(" {inner}")
                }
            }
            // A block inside inline content (e.g. a list in a link) keeps its text.
            _ if is_block_element(&element) => {
                if let Some(label) = accessible_img_label(&element) {
                    format!(" {} ", escape_inline(&label))
                } else {
                    format!(" {} ", collapse(&self.blocks(element)))
                }
            }
            _ => {
                if let Some(label) = accessible_img_label(&element) {
                    escape_inline(&label)
                } else {
                    self.inline_children(element)
                }
            }
        }
    }

    fn image(&mut self, element: ElementRef<'_>) -> String {
        let value = element.value();
        // WordPress shows a formula as a picture whose alt text is its TeX.
        if has_class(&element, "latex")
            && let Some(tex) = value
                .attr("alt")
                .map(collapse)
                .filter(|tex| !tex.is_empty())
        {
            let tex = tex.trim_start_matches("\\displaystyle").trim().to_owned();
            return if tex.contains('$') {
                format!("\\({tex}\\)")
            } else {
                format!("${tex}$")
            };
        }
        let reference = ["src", "data-src", "data-original"]
            .iter()
            .filter_map(|name| value.attr(name))
            .map(str::trim)
            .find(|reference| !reference.is_empty() && !reference.starts_with("data:"))
            .unwrap_or_default()
            .to_owned();
        let url = (!reference.is_empty())
            .then(|| self.base.join(&reference).ok())
            .flatten()
            .filter(|url| matches!(url.scheme(), "http" | "https"));
        let alt = collapse(value.attr("alt").unwrap_or_default());
        self.images.push(ImageSlot {
            url,
            alt,
            reference,
        });
        format!("{SLOT_OPEN}{}{SLOT_CLOSE}", self.images.len() - 1)
    }
}

fn wrap(text: &str, marker: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return text.to_owned();
    }
    let lead = &text[..text.len() - text.trim_start().len()];
    let tail = &text[text.trim_end().len()..];
    format!("{lead}{marker}{trimmed}{marker}{tail}")
}

fn flush_inline(paragraph: &mut String) -> String {
    let text = std::mem::take(paragraph);
    // Keep the line breaks that `<br>` and display formulas asked for.
    text.split('\n')
        .map(collapse)
        .collect::<Vec<_>>()
        .join("\n")
        .trim()
        .to_owned()
}

fn trim_space_before_empty_cite(buf: &mut String, cite: ElementRef<'_>) {
    if !buf.ends_with(' ') {
        return;
    }
    let next_is_punct = cite.next_sibling().is_some_and(|next| match next.value() {
        Node::Text(text) => text
            .chars()
            .next()
            .is_some_and(|c| matches!(c, '.' | ',' | ':' | ';' | ')' | '!' | '?')),
        _ => false,
    });
    if next_is_punct {
        buf.pop();
    }
}

fn has_nested_div(element: ElementRef<'_>) -> bool {
    element
        .children()
        .filter_map(ElementRef::wrap)
        .any(|child| !is_dropped(&child) && child.value().name() == "div")
}

fn has_dropped_ancestor(element: ElementRef<'_>, stop_at: ElementRef<'_>) -> bool {
    for ancestor in element.ancestors().filter_map(ElementRef::wrap) {
        if ancestor.id() == stop_at.id() {
            break;
        }
        if is_dropped(&ancestor) {
            return true;
        }
    }
    false
}

/// True when a `<figure>` has no structured prose, table, list, code or
/// `<details>` children, and instead consists of many short `<div>` fragments
/// (CSS bar charts, multi-panel teaser widgets, JS-populated grids).
fn should_compact_figure(figure: &ElementRef<'_>) -> bool {
    let structured =
        Selector::parse("p, table, pre, details, ul, ol, blockquote, h1, h2, h3, h4, h5, h6")
            .expect("static selector");
    if figure.select(&structured).next().is_some() {
        return false;
    }
    let div_selector = Selector::parse("div").expect("static selector");
    let mut leaf_divs = 0usize;
    let mut total_chars = 0usize;
    for div in figure.select(&div_selector) {
        if is_dropped(&div) || has_dropped_ancestor(div, *figure) || has_nested_div(div) {
            continue;
        }
        let len = accessible_img_label(&div)
            .map(|label| label.chars().count())
            .unwrap_or_else(|| text_len(&div));
        if len > 0 {
            leaf_divs += 1;
            total_chars += len;
        }
    }
    leaf_divs >= 4 && (total_chars / leaf_divs) <= 100
}

/// Text outside formulas is escaped; TeX the page left for MathJax
/// (`$…$`, `$$…$$`, `\(…\)`, `\[…\]`) is kept verbatim for KaTeX.
fn inline_text(text: &str) -> String {
    let text = text.replace(['\n', '\r', '\t'], " ");
    let mut out = String::with_capacity(text.len());
    let mut rest = text.as_str();
    'scan: while !rest.is_empty() {
        for (open, close) in [("$$", "$$"), ("\\[", "\\]"), ("\\(", "\\)"), ("$", "$")] {
            if let Some(after) = rest.strip_prefix(open)
                && let Some(end) = after.find(close)
                && end > 0
            {
                let tex = &after[..end];
                let plausible = open != "$"
                    || (!tex.starts_with(' ')
                        && !tex.ends_with(' ')
                        && !after[end + 1..].starts_with(|c: char| c.is_ascii_digit()));
                if plausible {
                    out.push_str(open);
                    out.push_str(tex);
                    out.push_str(close);
                    rest = &after[end + close.len()..];
                    continue 'scan;
                }
            }
        }
        let c = rest.chars().next().expect("non-empty");
        match c {
            '[' => out.push_str("&#91;"),
            ']' => out.push_str("&#93;"),
            '*' | '_' | '`' => {
                out.push('\\');
                out.push(c);
            }
            _ => out.push(c),
        }
        rest = &rest[c.len_utf8()..];
    }
    out
}

/// The TeX source a page carries next to its rendered formula.
fn math(element: ElementRef<'_>) -> String {
    let name = element.value().name();
    let annotation =
        Selector::parse("annotation[encoding=\"application/x-tex\"]").expect("static selector");
    let (tex, display) = if name == "script" {
        (
            element.text().collect::<String>(),
            element
                .value()
                .attr("type")
                .is_some_and(|kind| kind.contains("mode=display")),
        )
    } else {
        let tex = element
            .select(&annotation)
            .next()
            .map(|annotation| annotation.text().collect::<String>())
            .or_else(|| wikipedia_tex(&element))
            .or_else(|| {
                element
                    .value()
                    .attr("alttext")
                    .filter(|tex| !tex.trim().is_empty())
                    .map(str::to_owned)
            })
            // No TeX kept: rebuild it from the formula's structure.
            .unwrap_or_else(|| mathml_tex(element));
        let display = has_class(&element, "katex-display")
            || element.value().attr("display") == Some("block")
            || element
                .select(&Selector::parse("math[display=\"block\"]").expect("static selector"))
                .next()
                .is_some();
        (tex, display)
    };
    let tex = tex.trim();
    if tex.is_empty() {
        return String::new();
    }
    if display {
        format!("\n$$\n{tex}\n$$\n")
    } else {
        format!("${}$", collapse(tex))
    }
}

/// MediaWiki keeps the TeX it rendered in `data-mw` on the formula element.
fn wikipedia_tex(element: &ElementRef<'_>) -> Option<String> {
    let data = serde_json::from_str::<serde_json::Value>(element.value().attr("data-mw")?).ok()?;
    let tex = data.get("body")?.get("extsrc")?.as_str()?;
    (!tex.trim().is_empty()).then(|| tex.to_owned())
}

/// Presentation MathML as TeX, so scripts, fractions and roots keep their place.
fn mathml_tex(element: ElementRef<'_>) -> String {
    let parts = || {
        element
            .children()
            .filter_map(ElementRef::wrap)
            .map(|child| format!("{{{}}}", mathml_tex(child)))
            .collect::<Vec<_>>()
    };
    let arity = |count: usize| Some(parts()).filter(|parts| parts.len() == count);
    let shaped = match element.value().name() {
        "msub" => arity(2).map(|p| format!("{}_{}", p[0], p[1])),
        "msup" => arity(2).map(|p| format!("{}^{}", p[0], p[1])),
        "msubsup" => arity(3).map(|p| format!("{}_{}^{}", p[0], p[1], p[2])),
        "munder" => arity(2).map(|p| format!("{}_{}", p[0], p[1])),
        "mover" => arity(2).map(|p| format!("\\overset{}{}", p[1], p[0])),
        "munderover" => arity(3).map(|p| format!("{}_{}^{}", p[0], p[1], p[2])),
        "mfrac" => arity(2).map(|p| format!("\\frac{}{}", p[0], p[1])),
        "mroot" => arity(2).map(|p| format!("\\sqrt[{}]{}", &p[1][1..p[1].len() - 1], p[0])),
        "msqrt" => Some(format!("\\sqrt{{{}}}", parts().join(" "))),
        "mtext" => Some(format!(
            "\\text{{{}}}",
            tex_text(&element.text().collect::<String>())
        )),
        "annotation" | "annotation-xml" => Some(String::new()),
        _ => None,
    };
    shaped.unwrap_or_else(|| {
        let mut tex = String::new();
        for child in element.children() {
            let piece = match child.value() {
                Node::Text(text) => tex_text(text),
                _ => ElementRef::wrap(child).map(mathml_tex).unwrap_or_default(),
            };
            if !piece.is_empty() {
                if !tex.is_empty() {
                    tex.push(' ');
                }
                tex.push_str(&piece);
            }
        }
        tex
    })
}

fn tex_text(text: &str) -> String {
    let mut out = String::new();
    for c in collapse(text).chars() {
        match c {
            '\\' => out.push_str("\\backslash "),
            '{' | '}' | '%' | '#' | '&' | '$' | '_' => {
                out.push('\\');
                out.push(c);
            }
            '^' => out.push_str("\\hat{}"),
            '~' => out.push_str("\\sim "),
            _ => out.push(c),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn markdown(html: &str) -> String {
        let page = extract(html, &Url::parse("https://example.org/post/1").unwrap());
        page.render(|index| format!("<img {index}>"))
    }

    #[test]
    fn keeps_article_text_and_drops_page_chrome() {
        let text = markdown(
            "<html><head><title>T</title><script>alert(1)</script></head><body>
             <nav>Home | About</nav>
             <article><h1>Rank and nullity</h1><p>A <strong>linear</strong> map <em>T</em>.</p>
             <ul><li>one</li><li>two<ol><li>inner</li></ol></li></ul>
             <blockquote><p>quoted</p></blockquote>
             <pre><code class=\"language-python\">x = 1\n  y = 2</code></pre>
             <p>long enough text to count as the main content of this page, repeated,
             long enough text to count as the main content of this page, repeated,
             long enough text to count as the main content of this page.</p></article>
             <footer>copyright</footer></body></html>",
        );
        assert!(
            text.starts_with("# Rank and nullity\n\nA **linear** map *T*."),
            "{text}"
        );
        assert!(text.contains("- one\n- two\n\n  1. inner"), "{text}");
        assert!(text.contains("> quoted"));
        assert!(text.contains("```python\nx = 1\n  y = 2\n```"));
        assert!(!text.contains("Home") && !text.contains("copyright") && !text.contains("alert"));
    }

    #[test]
    fn formulas_keep_their_tex_source() {
        let text = markdown(
            "<body><p>Euler: <span class=\"katex\"><span class=\"katex-mathml\"><math><semantics><mrow><mi>e</mi></mrow>
             <annotation encoding=\"application/x-tex\">e^{i\\pi}+1=0</annotation></semantics></math></span>
             <span class=\"katex-html\" aria-hidden=\"true\">eiπ+1=0</span></span> and MathJax \\(a_i^2\\) or $b_j$.</p>
             <p>costs $5 and $6</p>
             <span class=\"katex-display\"><span class=\"katex\"><math display=\"block\"><semantics>
             <annotation encoding=\"application/x-tex\">\\int_0^1 x\\,dx</annotation></semantics></math></span></span>
             <script type=\"math/tex; mode=display\">\\sum_{k} a_k</script></body>",
        );
        assert!(
            text.contains("Euler: $e^{i\\pi}+1=0$ and MathJax \\(a_i^2\\) or $b_j$."),
            "{text}"
        );
        assert!(!text.contains("eiπ"));
        assert!(text.contains("$$\n\\int_0^1 x\\,dx\n$$"), "{text}");
        assert!(text.contains("$$\n\\sum_{k} a_k\n$$"), "{text}");
        assert!(text.contains("costs $5 and $6"));
    }

    #[test]
    fn tables_and_images_survive() {
        let page = extract(
            "<body><table><caption>Small</caption><tr><th>n</th><th>n|2</th></tr><tr><td>1</td><td><b>1</b></td></tr></table>
             <figure><img src=\"../img/a.png\" alt=\"A  graph\"><figcaption>Fig 1</figcaption></figure>
             <img src=\"data:image/png;base64,AAAA\"><svg><circle/></svg></body>",
            &Url::parse("https://example.org/post/1").unwrap(),
        );
        assert_eq!(page.images.len(), 2);
        assert_eq!(
            page.images[0].url.as_ref().unwrap().as_str(),
            "https://example.org/img/a.png"
        );
        assert_eq!(page.images[0].alt, "A graph");
        assert!(page.images[1].url.is_none());
        let text = page.render(|index| format!("<img {index}>"));
        assert!(
            text.contains("*Small*\n\n| n | n\\|2 |\n| --- | --- |\n| 1 | **1** |"),
            "{text}"
        );
        assert!(text.contains("<img 0>\n\n*Fig 1*"), "{text}");
    }

    #[test]
    fn formulas_without_an_annotation_keep_their_structure_and_citations_stay_inline() {
        let text = markdown(
            r##"<p>Then <math data-mw='{"name":"math","body":{"extsrc":"\\sum_{j=1}^{n-k} \\alpha_j T(w_j) = 0_W"}}'><mrow><mi>x</mi></mrow></math> holds<sup class="reference"><a href="#cite_note-2">[2]</a></sup>,
               and <math><munderover><mo>∑</mo><mrow><mi>j</mi><mo>=</mo><mn>1</mn></mrow><mi>n</mi></munderover><msub><mi>v</mi><mn>1</mn></msub><mfrac><mn>1</mn><mn>2</mn></mfrac></math> too,
               with v<sub>1</sub> and x<sup>n−k</sup>.</p>
               <aside><p>See this example.</p><table><tr><th>a</th></tr><tr><td>1</td></tr></table></aside>
               <aside><p>Related posts you may like.</p></aside>"##,
        );
        assert!(
            text.contains(r"$\sum_{j=1}^{n-k} \alpha_j T(w_j) = 0_W$ holds&#91;2&#93;,"),
            "{text}"
        );
        assert!(
            text.contains(r"${∑}_{j = 1}^{n} {v}_{1} \frac{1}{2}$ too"),
            "{text}"
        );
        assert!(text.contains("v$_{1}$ and x$^{n-k}$."), "{text}");
        assert!(
            text.contains("| a |") && !text.contains("Related posts"),
            "{text}"
        );
        assert!(!text.contains(r"\["), "{text}");
    }

    #[test]
    fn site_specific_formula_pictures_become_tex_and_the_text_container_wins() {
        let filler = "measure theory ".repeat(20);
        let page = extract(
            &format!(
                "<body><div id=\"content\"><ul><li>Deutsch</li></ul>
                 <div class=\"entry-content\"><p>{filler}Let <img class=\"latex\" alt=\"(X,{{\\mathcal X}})\" src=\"https://s0.wp.com/latex.php?latex=x\"> be given.</p>
                 <p><span class=\"mwe-math-element\"><span style=\"display:none\"><math><semantics><annotation encoding=\"application/x-tex\">{{\\displaystyle T}}</annotation></semantics></math></span>
                 <img class=\"mwe-math-fallback-image-inline\" src=\"/svg/1\" alt=\"T\"></span><span class=\"mw-editsection\">[edit]</span></p>
                 <pre>a = 1<br>b = 2</pre></div></div></body>"
            ),
            &Url::parse("https://example.org/post/1").unwrap(),
        );
        assert!(page.images.is_empty(), "{:?}", page.images);
        let text = page.render(|_| String::new());
        assert!(text.contains("Let $(X,{\\mathcal X})$ be given."), "{text}");
        assert!(text.contains("${\\displaystyle T}$"), "{text}");
        assert!(text.contains("```\na = 1\nb = 2\n```"), "{text}");
        assert!(
            !text.contains("Deutsch") && !text.contains("edit"),
            "{text}"
        );
    }

    #[test]
    fn distill_articles_and_custom_block_elements_keep_structure() {
        let filler = "neural network weights ".repeat(14);
        let page = extract(
            &format!(
                r#"<html><head><title>Weight-Space Programming</title></head><body>
                 <div class="masthead"><nav>Home</nav><details><summary>Lang</summary><ul><li>EN</li></ul></details></div>
                 <d-front-matter><script type="text/json">{{"authors":[{{"author":"Alice"}},{{"author":"Bob"}}]}}</script></d-front-matter>
                 <d-title><h1>Weight-Space Programming</h1></d-title>
                 <d-article>
                   <h2>Overview</h2>
                   <p>{filler}Built on Python code<d-footnote>Dataset on <a href="https://example.org/data">GitHub</a>.</d-footnote>, tested thoroughly <d-cite key="ref1"></d-cite>.</p>
                   <custom-callout><p>Callout note.</p></custom-callout>
                   <table><tr><th>Model</th><th>Score</th></tr><tr><td>Base</td><td>7.9</td></tr></table>
                 </d-article>
                 <d-bibliography><script type="text/bibtex">@article{{ref1}}</script></d-bibliography>
                 </body></html>"#
            ),
            &Url::parse("https://example.org/blog/post/").unwrap(),
        );
        assert_eq!(page.title.as_deref(), Some("Weight-Space Programming"));
        assert_eq!(page.author.as_deref(), Some("Alice, Bob"));
        let text = page.render(|_| String::new());
        assert!(
            text.starts_with("# Weight-Space Programming\n\n## Overview\n\n"),
            "{text}"
        );
        assert!(
            text.contains(
                "Python code (Dataset on [GitHub](https://example.org/data).), tested thoroughly."
            ),
            "{text}"
        );
        assert!(text.contains("\n\nCallout note.\n\n"), "{text}");
        assert!(
            text.contains("| Model | Score |\n| --- | --- |\n| Base | 7.9 |"),
            "{text}"
        );
        assert!(
            !text.contains("Home") && !text.contains("Lang") && !text.contains("@article"),
            "{text}"
        );
    }

    #[test]
    fn interactive_widget_figures_compact_into_single_blockquotes() {
        let filler = "weight space programming ".repeat(14);
        let page = extract(
            &format!(
                r#"<body><article>
                 <p>{filler}</p>
                 <figure>
                   <div class="teaser">
                     <div class="panel">
                       <div class="step">Read</div>
                       <div class="task">Which game?</div>
                       <div class="out"><img src="breakout.gif" alt="Breakout"><span>Breakout</span> <span>99%</span></div>
                     </div>
                     <div class="panel">
                       <div class="step">Improve</div>
                       <div class="task">Better math.</div>
                       <div class="bars" data-from="7.9" data-to="48.1">
                         <div><div><span>7.9%</span></div><div>base</div></div>
                         <div><div><span>7.9%</span></div><div>edit</div></div>
                       </div>
                       <div class="out"><span>48.1%</span> <span>on MATH-500</span></div>
                     </div>
                   </div>
                 </figure>
                 <figure>
                   <div class="chart">
                     <div class="title">Where heads look</div>
                     <div class="key"><span>copying head</span><span>other head</span></div>
                     <div class="models">
                       <div class="model"><div class="name">Python</div><div><div role="img" aria-label="Python: heads 2.1 and 3.1"></div><div>Astra</div></div></div>
                       <div class="model"><div class="name">English</div><div><div role="img" aria-label="English: head 3.1"></div><div>Astra</div></div></div>
                     </div>
                   </div>
                   <figcaption><b>Figure 1:</b> Matching heads.</figcaption>
                 </figure>
                 </article></body>"#
            ),
            &Url::parse("https://example.org/blog/post/").unwrap(),
        );
        let text = page.render(|i| format!("<img {i}>"));
        assert!(
            text.contains("> - **Read** — Which game? · <img 0> Breakout 99%"),
            "{text}"
        );
        assert!(
            text.contains("> - **Improve** — Better math. · 48.1% on MATH-500"),
            "{text}"
        );
        assert!(
            !text.contains("7.9%"),
            "stale pre-animation placeholder should drop: {text}"
        );
        assert!(text.contains("> **Where heads look**"), "{text}");
        assert!(text.contains("> copying head · other head"), "{text}");
        assert!(text.contains("Python: heads 2.1 and 3.1"), "{text}");
        assert!(text.contains("***Figure 1:** Matching heads.*"), "{text}");
    }
}
