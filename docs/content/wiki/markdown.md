---
title: Markdown
category: Content
tags:
  - reference
  - content
  - markdown
---

aphid uses [pulldown-cmark](https://github.com/raphlinus/pulldown-cmark) to render Markdown, with a small set of extensions enabled on top of standard [CommonMark](https://commonmark.org/).

# Standard elements

These work out of the box:

| Element | Syntax |
|---------|--------|
| Paragraph | Plain text separated by blank lines |
| **Bold** | `**text**` or `__text__` |
| *Italic* | `*text*` or `_text_` |
| `Inline code` | `` `code` `` |
| [Link](https://example.com) | `[text](url)` |
| Image | `![alt](url)` |
| Inline SVG | `![alt](/static/x.svg#inline)` — see [[#inline-svg-images]] |
| Include | `![[file.md]]` on a line of its own — see [[#includes]] |
| Blockquote | `> text` |
| Unordered list | `- item` or `* item` |
| Ordered list | `1. item` |
| Horizontal rule | `---` |
| Hard line break | Two trailing spaces |

# Headings

Headings are written with `#` markers. Because the page title is rendered as `<h1>` by the template, the markdown pipeline shifts all heading levels up by one — so `#` becomes `<h2>`, `##` becomes `<h3>`, and so on. Levels are capped at `<h6>`.

Every heading automatically receives a slug-based `id` attribute for anchor links, and is included in the table of contents passed to the template.

```markdown
# Top-level section    → <h2 id="top-level-section">
## Subsection          → <h3 id="subsection">
```

When two headings on the same page produce the same slug (e.g. two `# Examples` sections), the second gets `-2`, the third `-3`, and so on, so anchor links remain unique.

## Custom heading IDs {#custom-ids}

Override the auto-generated id by appending `{#custom-id}` to the heading. Useful when you want stable anchors that won't change if you rephrase the heading text:

```markdown
## Configuration reference {#config-ref}    → <h3 id="config-ref">
```

Custom ids are used verbatim — they're not lowercased or normalised, so `{#API_v2.1}` produces `id="API_v2.1"`. Custom and auto-generated ids share the same namespace: if a custom id collides with an earlier heading on the page, it gets the same `-2`, `-3`, … suffix.

[[wiki-links]] can target either kind: `[[page#config-ref]]` resolves to a custom id, `[[page#configuration-reference]]` to the auto-generated slug.

# Code blocks

Fenced code blocks are syntax-highlighted using [syntect](https://github.com/trishume/syntect). The highlighter emits CSS classes (prefixed `hl-`) rather than inline styles, so syntax colors are fully controlled by the theme stylesheet. The default theme uses [Catppuccin Mocha](https://catppuccin.com/) colors. Specify a language identifier after the opening fence:

````markdown
```rust
fn main() {
    println!("Hello, world!");
}
```
````

Here is a rendered example:

```rust
use std::collections::HashMap;

/// A page in the site, parameterised by its frontmatter type.
pub struct Page<F> {
    pub slug: String,
    pub body: String,
    pub frontmatter: F,
}

fn process(pages: &[Page<BlogFrontmatter>]) -> HashMap<String, String> {
    let mut output = HashMap::new();
    for page in pages {
        let html = render(&page.body);
        output.insert(page.slug.clone(), html);
    }
    output
}
```

If the language is omitted or unrecognised, the block is rendered without highlighting. The built-in syntax set covers most common languages including Rust, Python, JavaScript, TypeScript, Go, C, C++, Shell, TOML, YAML, JSON, HTML, CSS, Dockerfile, and many more.

## Mermaid diagrams

Fenced blocks tagged `mermaid` are rendered as live diagrams in the browser using [Mermaid](https://mermaid.js.org/). The build pipeline emits the source as a `<pre class="mermaid">` element and the Mermaid runtime converts it to SVG client-side once the page loads:

````markdown
```mermaid
sequenceDiagram
    Alice->>John: Hello John, how are you?
    John-->>Alice: Great!
    Alice-)John: See you later!
```
````

Renders as:

```mermaid
sequenceDiagram
    Alice->>John: Hello John, how are you?
    John-->>Alice: Great!
    Alice-)John: See you later!
```

Mermaid supports flowcharts, sequence diagrams, class diagrams, state diagrams, gantt charts, mindmaps, and more — see the upstream [syntax reference](https://mermaid.js.org/intro/) for what's available.

The Mermaid runtime is vendored with aphid (no CDN) and only loaded on pages that contain at least one mermaid block, so unrelated pages don't pay the bundle cost. If JavaScript is disabled, the original diagram source is shown as preformatted text.

# External links

Links whose URL starts with `http://` or `https://` are rewritten to open in a new tab and carry `rel="noopener noreferrer"`:

```markdown
[example](https://example.com)
```

renders as:

```html
<a href="https://example.com" target="_blank" rel="noopener noreferrer">example</a>
```

Relative links, fragment links (`#section`), and other schemes (`mailto:`, `tel:`, …) are left untouched. [[wiki-links]] are always treated as internal.

# Images and static files

Images use standard markdown syntax: `![alt](url)`. For local assets, place files under your `static_dir` (default `static/`) and reference them with an absolute path:

```markdown
![Diagram](/static/images/diagram.png)
```

Here is a rendered example using an image from the wiki's static directory:

![A cute aphid](/static/wiki/cute_aphid.png)

The build step copies `static_dir` into the output's `static/` directory, so the same path works in both serve and build modes. Theme static files are merged into the same `/static/` namespace — see [[themes]] for precedence rules.

# Includes

Put the Markdown of another file into a page with `![[file.md]]` on a line of its own. It is meant for text that a tool generates, such as a table of error codes from your source code, so that nobody has to keep a copy up to date by hand:

```markdown
# Error codes

The device answers with one of these codes.

![[generated/error-codes.md]]
```

The file is looked up in your `include_dir` (default `includes/`, next to `aphid.toml`), not in `content/`. The files there are not pages of their own, and they are not copied to the output.

aphid replaces the line while it loads the page, before it does anything else. The included text therefore behaves as if you had written it in the page: [[wiki-links]] resolve and count as backlinks, headings get ids and appear in the table of contents, and code is highlighted.

- **Plain Markdown only.** An included file has no frontmatter, and it can't include another file.
- **Whole files only.** `![[file.md#section]]` is an error.
- **On a line of its own.** An include inside a sentence, a list, a quote or a table is an error. In a code block or code span it is just text.
- **Only `.md`.** Any other embed, such as `![[photo.png]]`, is still an image.

A missing file, or a path that leaves the include directory, fails `aphid build` and names the page and the file:

```text
files could not be included:
  - page "errors" includes "generated/error-codes.md": file not found in the include directory
```

`aphid serve` logs the same problem as a warning and shows the path in a `<span class="include broken">`. When an included file changes on disk, the dev server rebuilds and reloads the page.

# Inline SVG images

An SVG loaded through `<img>` is a separate document: the page's CSS can't reach into it. That matters for drawings that are generated without built-in styles and meant to be styled by the host page, such as wiring diagrams that only carry classes and `data-*` hooks. To put an SVG's markup into the page itself, add `#inline` to the image URL:

```markdown
![Wiring diagram for the A harness](/static/drawings/harness-a.svg#inline "The A harness")
```

aphid reads the file at build time and replaces the image with its markup:

```html
<figure class="inline-svg">
  <svg class="wirebug" viewBox="…" role="img" aria-label="Wiring diagram for the A harness">…</svg>
  <figcaption>The A harness</figcaption>
</figure>
```

Without `#inline`, an SVG stays a normal `<img>`, so icons and logos don't change. Plain CommonMark viewers such as GitHub ignore the fragment and show the file as an ordinary image.

## What the output looks like

- **Accessible name.** The alt text becomes `role="img"` plus `aria-label` on the root `<svg>`. An empty alt text (`![](…#inline)`) marks the drawing as decorative with `aria-hidden="true"`. Any `role` / `aria-label` / `aria-labelledby` / `aria-hidden` on the file's root element is replaced.
- **Caption.** The image title (the quoted part) becomes a `<figcaption>`. No title, no caption.
- **Running text.** A `<figure>` can't sit inside a paragraph, so an image that shares its paragraph with text (or a link) is wrapped in `<span class="inline-svg">` instead, without a caption. Put the image on its own line to get the figure.
- **Cleanup.** The XML prolog, doctype, comments and processing instructions are removed. The root `<svg>` attributes, including `class`, `viewBox`, `width` and `height`, are kept as they are, so your CSS can target them.

## Ids are prefixed

Several drawings on one page, or the same drawing twice, would otherwise define the same `id`s, and a `url(#gradient)` in one drawing would pick up another drawing's gradient. aphid gives every inlined SVG its own prefix (for example `svg1a2b3c4d-1-`) and rewrites:

- every `id` attribute,
- `url(#…)` references in attributes (`fill`, `clip-path`, `marker-end`, `style`, …) and inside `<style>` elements,
- `href="#…"` and `xlink:href="#…"`,
- `aria-labelledby` and `aria-describedby`.

Only references to ids defined in the same file are touched. Not rewritten: `#id` CSS selectors inside the file's own `<style>`, and SMIL timing references such as `begin="other.end"`. Style drawings through **classes**, not ids — ids aren't stable.

## Paths and errors

The path is resolved the same way the browser would resolve the URL: `/static/…` maps to your `static_dir` first, then the theme's `static/`. A relative path such as `static/x.svg` is treated as site-root-relative, like every other image URL. Only `.svg` files under `/static/` can be inlined. Remote URLs are never fetched, and paths that leave the static directory (`..` segments or symlinks pointing outside it) are rejected.

A missing file, a file that isn't well-formed SVG (its root element must be `<svg>`), or any of the rejected paths above fails `aphid build`, naming the page and the path:

```text
SVG images could not be inlined:
  - page "wiring" inlines "/static/drawings/harness-a.svg": file not found
```

`aphid serve` logs the same problem as a warning and shows the alt text in a `<span class="inline-svg broken">` so you can keep writing. When an SVG under the static directory changes on disk — for example because a generator rewrote it — the dev server rebuilds and reloads the page.

The file is still copied into `dist/static/` as usual, so links to it keep working.

> [!WARNING]
> Inlined SVG is part of your page, so any `<script>` or event-handler attributes in the file run on your site. That's the same trust level as raw HTML in markdown. Only inline files you trust.

## Styling an inlined SVG

Size the drawing responsively and style its parts through their classes from your theme stylesheet:

```css
.inline-svg svg {
  max-width: 100%;
  height: auto;
}

.wirebug .wire {
  stroke-width: 3;
}

.wirebug .wire[data-color="red"] {
  stroke: #f38ba8;
}
```

Here is a live example. The file has no colours or fonts of its own. The boxes, labels and wire colours all come from this site's stylesheet:

![Two boxes, A and B, joined by a red and a blue wire](/static/wiki/inline-svg-demo.svg#inline "Styled by the docs theme")

# Extensions

## Tables

```markdown
| Column A | Column B |
|----------|----------|
| cell     | cell     |
```

## Strikethrough

```markdown
~~deleted text~~
```

## Task lists

```markdown
- [x] Done
- [ ] Not done
```

## Footnotes

```markdown
Some text with a footnote.[^1]

[^1]: The footnote content.
```

## Wiki-links

Cross-links to any other page by filename stem:

```markdown
[[page-slug]]
[[page-slug|Display text]]
[[page-slug#section]]
[[#same-page-section]]
```

See [[wiki-links]] for full details.

## Alerts

GitHub-style alert blocks highlight important information. Five types are supported:

```markdown
> [!NOTE]
> Highlights information that users should take into account, even when skimming.

> [!TIP]
> Optional information to help a user be more successful.

> [!IMPORTANT]
> Crucial information necessary for users to succeed.

> [!WARNING]
> Critical content demanding immediate user attention due to potential risks.

> [!CAUTION]
> Negative potential consequences of an action.
```

Here are rendered examples:

> [!NOTE]
> Highlights information that users should take into account, even when skimming.

> [!TIP]
> Optional information to help a user be more successful.

> [!IMPORTANT]
> Crucial information necessary for users to succeed.

> [!WARNING]
> Critical content demanding immediate user attention due to potential risks.

> [!CAUTION]
> Negative potential consequences of an action.

Alerts are rendered as `<div class="markdown-alert markdown-alert-{type}">` elements with a title paragraph, so themes can style each type independently. Regular blockquotes (`>` without a `[!TYPE]` marker) are unaffected.

## Smart punctuation

ASCII punctuation is automatically replaced with typographically correct Unicode characters during rendering:

| Input | Output | Description |
|-------|--------|-------------|
| `"quote"` | “quote” | Curly double quotes |
| `'quote'` | ‘quote’ | Curly single quotes |
| `--` | – | En dash |
| `---` | — | Em dash |
| `...` | … | Ellipsis |

This happens at parse time and requires no special syntax — just write natural prose and the output will use proper typographic characters.

# Not supported

The following are not enabled:

- Math (`$...$` / `$$...$$`)
- Custom heading ID syntax (`# Heading {#custom-id}`) — IDs are auto-generated from the heading text
