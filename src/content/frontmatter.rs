use jiff::civil::Date;
use pulldown_cmark::{Event, MetadataBlockKind, Options, Parser, Tag, TagEnd};
use serde::de::{DeserializeOwned, Error as _};
use serde::{Deserialize, Deserializer};

use crate::Error;

/// Frontmatter for a blog post. `slug` is required and authoritative —
/// the filename stem is ignored for blog posts so authors can rename files
/// without breaking permalinks.
#[derive(Debug, Deserialize)]
pub struct BlogFrontmatter {
    pub title: String,
    pub slug: String,
    pub author: String,
    #[serde(deserialize_with = "FrontmatterDate::required")]
    pub created: Date,
    #[serde(default, deserialize_with = "FrontmatterDate::optional")]
    pub updated: Option<Date>,
    pub image: Option<String>,
    /// Short summary shown in blog listings (home page, blog index).
    /// When omitted, listing layouts simply skip the description paragraph.
    pub description: Option<String>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// When `true`, the post is excluded from the build entirely:
    /// no rendered page, no listings, no feeds, not addressable by
    /// `[[wiki-link]]`. Defaults to `false`.
    #[serde(default)]
    pub draft: bool,
}

/// Frontmatter for a wiki page. `title` may be omitted in YAML — the
/// loader fills it from the filename stem (`battery-pack` → "Battery
/// Pack"). After loading, `title` is always non-empty. `category` is
/// optional — when present, the wiki index groups pages under category
/// headings; when absent, pages fall into the configured default
/// category (see `Config::wiki_default_category`).
#[derive(Debug, Deserialize)]
pub struct WikiFrontmatter {
    #[serde(default)]
    pub title: String,
    pub category: Option<String>,
    #[serde(default, deserialize_with = "FrontmatterDate::optional")]
    pub created: Option<Date>,
    #[serde(default, deserialize_with = "FrontmatterDate::optional")]
    pub updated: Option<Date>,
    #[serde(default)]
    pub tags: Vec<String>,
    /// When `true`, the page is excluded from the build entirely.
    #[serde(default)]
    pub draft: bool,
}

/// Frontmatter for a standalone page (About, Contact, etc.). `order`
/// controls placement in the site nav: lower values come first; pages
/// without an `order` are sorted alphabetically at the end.
#[derive(Debug, Deserialize)]
pub struct PageFrontmatter {
    pub title: String,
    pub order: Option<i32>,
    /// When `true`, the page is excluded from the build entirely
    /// (also removes it from the site nav).
    #[serde(default)]
    pub draft: bool,
}

/// Reads the dates in frontmatter.
///
/// jiff's own `Deserialize` is not used because it rejects `2026-1-5` and
/// accepts a date with a time, dropping the time without a word.
struct FrontmatterDate;

impl FrontmatterDate {
    fn parse(text: &str) -> Result<Date, String> {
        Date::strptime("%Y-%m-%d", text.trim())
            .map_err(|e| format!("`{text}` is not a date in the form YYYY-MM-DD: {e}"))
    }

    fn required<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Date, D::Error> {
        let text = String::deserialize(deserializer)?;
        Self::parse(&text).map_err(D::Error::custom)
    }

    fn optional<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Option<Date>, D::Error> {
        Option::<String>::deserialize(deserializer)?
            .map(|text| Self::parse(&text).map_err(D::Error::custom))
            .transpose()
    }
}

/// Extract YAML frontmatter and markdown body from a source string.
///
/// Returns `(frontmatter, body)` where `body` is the content after the
/// closing `---` delimiter, with leading whitespace stripped.
pub fn parse<F: DeserializeOwned + 'static>(input: &str) -> Result<(F, String), Error> {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_YAML_STYLE_METADATA_BLOCKS);

    let mut yaml = String::new();
    let mut body_start: Option<usize> = None;
    let mut in_block = false;

    for (event, range) in Parser::new_ext(input, opts).into_offset_iter() {
        match event {
            Event::Start(Tag::MetadataBlock(MetadataBlockKind::YamlStyle)) => {
                in_block = true;
            }
            Event::Text(ref text) if in_block => {
                yaml.push_str(text);
            }
            Event::End(TagEnd::MetadataBlock(_)) => {
                body_start = Some(range.end);
                break;
            }
            _ => {
                if !in_block {
                    break;
                }
            }
        }
    }

    let start = body_start.ok_or(Error::MissingFrontmatter)?;
    let frontmatter = serde_yml::from_str::<F>(&yaml)?;
    let body = input[start..].trim_start().to_string();

    Ok((frontmatter, body))
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    #[test]
    fn parse_valid_blog_frontmatter() {
        let input = "\
---
title: My Post
slug: my-post
author: Alice
created: 2024-01-15
---

# Hello

Body text here.
";
        let (fm, body): (BlogFrontmatter, String) = parse(input).unwrap();
        assert_eq!(fm.title, "My Post");
        assert_eq!(fm.slug, "my-post");
        assert_eq!(fm.author, "Alice");
        assert_eq!(fm.created, date(2024, 1, 15));
        assert!(fm.tags.is_empty());
        assert!(body.starts_with("# Hello"));
    }

    /// The `created` date of a wiki page with this line in its frontmatter.
    fn wiki_created(line: &str) -> Result<Option<Date>, Error> {
        parse::<WikiFrontmatter>(&format!("---\ntitle: T\n{line}\n---\n\nBody\n"))
            .map(|(fm, _)| fm.created)
    }

    #[test]
    fn dates_may_leave_out_zero_padding_and_be_quoted() {
        for line in [
            "created: 2024-01-05",
            "created: 2024-1-5",
            "created: \"2024-01-05\"",
        ] {
            assert_eq!(wiki_created(line).unwrap(), Some(date(2024, 1, 5)));
        }
    }

    #[test]
    fn an_optional_date_may_be_empty_or_missing() {
        assert_eq!(wiki_created("created:").unwrap(), None);
        assert_eq!(wiki_created("tags: []").unwrap(), None);
    }

    #[test]
    fn anything_but_a_date_is_an_error() {
        for line in [
            "created: 2024-01-15T10:30:00",
            "created: 2024-01-15 10:30",
            "created: 2024-02-30",
            "created: 15/01/2024",
        ] {
            let error = wiki_created(line).unwrap_err().to_string();
            assert!(error.contains("YYYY-MM-DD"), "{line}: {error}");
        }
    }

    #[test]
    fn parse_blog_frontmatter_with_tags() {
        let input = "\
---
title: Tagged
slug: tagged
author: Bob
created: 2024-06-01
tags:
  - rust
  - cli
---

Body.
";
        let (fm, _): (BlogFrontmatter, String) = parse(input).unwrap();
        assert_eq!(fm.tags, ["rust", "cli"]);
    }

    #[test]
    fn draft_defaults_to_false() {
        let input = "\
---
title: T
slug: t
author: A
created: 2024-01-01
---

Body.
";
        let (fm, _): (BlogFrontmatter, String) = parse(input).unwrap();
        assert!(!fm.draft);
    }

    #[test]
    fn draft_true_parses() {
        let input = "\
---
title: T
slug: t
author: A
created: 2024-01-01
draft: true
---

Body.
";
        let (fm, _): (BlogFrontmatter, String) = parse(input).unwrap();
        assert!(fm.draft);
    }

    #[test]
    fn parse_empty_frontmatter_block() {
        // WikiFrontmatter has all-optional fields; `{}` is a valid empty YAML map.
        // pulldown-cmark requires at least one character inside the delimiters.
        let input = "---\n{}\n---\n\nSome body.\n";
        let (fm, body): (WikiFrontmatter, String) = parse(input).unwrap();
        assert!(fm.title.is_empty());
        assert!(fm.tags.is_empty());
        assert!(body.contains("Some body"));
    }

    #[test]
    fn parse_missing_frontmatter_is_error() {
        let input = "# No frontmatter\n\nJust a heading.\n";
        let result: Result<(WikiFrontmatter, String), _> = parse(input);
        assert!(matches!(result, Err(Error::MissingFrontmatter)));
    }

    #[test]
    fn parse_malformed_yaml_is_error() {
        let input = "---\n: invalid: : yaml\n---\n\nBody\n";
        let result: Result<(WikiFrontmatter, String), _> = parse(input);
        assert!(matches!(result, Err(Error::FrontmatterParse(_))));
    }
}
