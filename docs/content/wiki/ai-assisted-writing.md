---
title: AI-Assisted Writing
category: Customization
tags:
  - guide
  - ai
  - content
---

If you use an AI coding agent to help write content — whether that is GitHub Copilot, Claude Code, Cursor, Windsurf, or another tool — you can improve the results by giving the agent context about how aphid sites work. This page provides a ready-made instruction block you can drop into your project.

> [!TIP]
> Run `aphid agent claude` (or `copilot`, `codex`) to write these files for you in the right location with the right frontmatter. See [[cli#aphid-agent]] for the full description.

Most agent systems support some form of project-level instructions: a markdown file in the repository that the agent reads automatically. The exact file and location varies:

| Tool | File | Location |
|------|------|----------|
| GitHub Copilot | `copilot-instructions.md` | `.github/` |
| Claude Code | `CLAUDE.md` | project root |
| Cursor | `.cursorrules` | project root |
| Windsurf | `.windsurfrules` | project root |
| Aider | `.aider.conf.yml` | project root |

Check your tool's documentation for the precise format. The guidance below is written as plain markdown that you can paste into whichever file your tool expects.

# Instructions

Copy the block below into your tool's project-level instruction file:

````markdown
This project is a static site built with aphid. Content lives under `content/` in three
subdirectories:

- `content/blog/` — dated blog posts
- `content/wiki/` — reference/wiki pages
- `content/pages/` — standalone pages (About, Contact, etc.)

Every content file is Markdown with YAML frontmatter delimited by `---`.

## Blog posts (`content/blog/`)

Required frontmatter: `title`, `slug`, `author`, `created` (YYYY-MM-DD).
Optional: `updated`, `image`, `description`, `tags` (list of strings), `draft` (bool).
The slug must be unique across all content. Use lowercase words separated by hyphens.
Filename pattern: `YYYY-MM-DD_slug.md`. Posts live at `/blog/<slug>/`.

## Wiki pages (`content/wiki/`)

All frontmatter fields are optional: `title`, `category`, `created`, `updated`, `tags`,
`draft`. If `title` is omitted the filename stem is used. `category` groups pages on the
wiki index. Wiki pages live at `/wiki/<stem>/`.

## Standalone pages (`content/pages/`)

Required frontmatter: `title`. Optional: `order` (sort position in nav, lower = earlier),
`draft`. Pages live at `/<stem>/`.

## Site config (`aphid.toml`)

Top-level fields used in content:

- `title` (required) — site title.
- `base_url` (required) — canonical root URL, e.g. `https://example.com`.
- `description` — used in feeds and SEO.
- `source_dir` — content root (default `content`).
- `static_dir` — static files root (default `static`).
- `include_dir` — Markdown files for `![[file.md]]` (default `includes`).
- `theme_dir` — theme directory (optional, defaults to the bundled theme).
- `wiki_categories` — array-of-tables `[[wiki_categories]]` with `name` (required), `description` (optional), `icon` (optional — root-relative URL path, e.g. `"/static/category/foo.svg"`).
- `wiki_default_category` — fallback category name (default `"Other"`).
- `favicon`, `social_image` — site-wide assets.
- `feed_limit` (default 20), `posts_per_page` (default 10), `reading_wpm` (default 200).
- `[[authors]]` — array of `{ name, link?, email?, image? }`.
- `[[socials]]` — array of `{ platform, url }`.

## Heading rules

The page title comes from frontmatter and is rendered as `<h1>` by the template. The
markdown pipeline shifts all heading levels up by one, so:

- Use `#` for top-level sections (becomes `<h2>`)
- Use `##` for subsections (becomes `<h3>`), and so on
- Never use `#` for the page title — that comes from frontmatter

Custom heading IDs are supported with the `{#custom-id}` suffix after the heading text.

## Wiki-links

Cross-link to any other page with `[[slug]]`, `[[slug|Display text]]`, `[[slug#section]]`,
or `[[#section]]` (same-page anchor). The slug is the filename without the `.md` extension.
Wiki-links resolve across blog, wiki, and pages — any slug that exists anywhere in
`content/` is a valid target. Check what pages exist before linking.

Prefer `[[page#section]]` over hand-written `/wiki/page/#section` markdown links — the wiki
form is checked at build time.

### Wiki-link conventions

- **Use natural prose form for multi-word slugs.** Aphid slugifies the target text inside
  `[[ ... ]]` (lowercase, spaces → hyphens, hyphens preserved), so write
  `[[Getting started]]`, `[[API reference]]`, `[[My topic]]` instead of
  `[[getting-started]]`, `[[api-reference]]`, etc. The rendered href and display text are
  identical either way — display always comes from the target page's `title` frontmatter —
  but the natural form reads better in source. Single-word slugs (`[[overview]]`,
  `[[deploy]]`) are fine as-is.
- **Never use `[[slug|display]]` inside a markdown table cell.** The `|` collides with the
  table-cell separator and the link won't render. In tables, always use the bare form
  `[[slug]]` (or `[[Natural form]]`) and let the target page's title supply the text.
- **Outside tables, drop `|display` when the target page's title already reads naturally
  in the sentence.** Keep `|display` only when the title is too verbose inline, when a
  contextual phrase is genuinely useful (e.g. `[[deploy#ci|CI deployment]]`), or to keep
  parallelism inside a list of short references.
- **Keep wiki slugs (= filenames) short and contextual** — e.g. `deploy.md` rather than
  `production-deployment-with-github-actions.md`. The descriptive form lives in the page's
  `title` frontmatter, and the rest of the content makes the referent obvious.

## Images and static files

Place files in `static/` and reference them with absolute paths:
`![alt](/static/images/photo.png)`. The user `static/` directory wins over theme static
files of the same path.

To put an SVG's markup directly into the page (so theme CSS can style it), add `#inline`
to the URL: `![Wiring diagram](/static/drawings/harness.svg#inline "Optional caption")`.
The alt text becomes the SVG's accessible name and the title becomes a `<figcaption>`.
Only `.svg` files under `/static/` can be inlined; a missing or invalid file fails
`aphid build`. Without `#inline`, an SVG stays a normal `<img>`. Style inlined drawings
through classes, not ids — aphid prefixes every id per instance.

## Includes

`![[generated/codes.md]]` on a line of its own is replaced by the Markdown in that file,
looked up in `include_dir` (default `includes/`). Use it for generated text such as tables
from source code. The included text behaves as if written in the page, wiki-links and
headings included. It has no frontmatter and can't include another file. A missing file
fails `aphid build`. Don't edit an included file that a tool generates; change its source.

## Supported markdown extensions

- Tables, strikethrough (`~~text~~`), task lists (`- [x]`), footnotes (`[^1]`).
- Smart punctuation — straight quotes and `--`/`---` get converted to typographic forms at
  render time. Write naturally; don't hand-type `"`, `—`, etc.
- Fenced code blocks with syntax highlighting (specify the language after the opening
  fence). Highlighting emits CSS classes prefixed `hl-`.
- Mermaid diagrams via fenced ` ```mermaid ` blocks — rendered as `<pre class="mermaid">`
  and picked up by the bundled `mermaid.min.js`.
- GitHub-style alerts: `> [!NOTE]`, `> [!TIP]`, `> [!IMPORTANT]`, `> [!WARNING]`,
  `> [!CAUTION]`.

## Writing style

- Blog posts: open with a concise introduction, use `#` sections, link to wiki pages where
  relevant, keep `description` to one or two sentences.
- Wiki pages: neutral reference tone, start with a summary paragraph, cross-link liberally.
- Keep content files focused — if a topic grows large, split it into its own page and link.
````

See also: [[markdown]], [[frontmatter]], [[wiki-links]].
