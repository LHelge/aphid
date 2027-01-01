//! Markdown includes: `![[generated/table.md]]` on a line of its own.
//!
//! The line is replaced by the Markdown in that file, which is looked up in
//! `include_dir`. This happens while the site is loaded, before anything reads
//! a page's body, so wiki-links, backlinks, heading ids and the table of
//! contents treat the included text as if it had been written in the page.
//!
//! The syntax is Obsidian's embed. Only targets that end in `.md` are
//! includes; any other embed (`![[photo.png]]`) is still an image.

use std::ops::Range;
use std::path::{Component, Path, PathBuf};

use pulldown_cmark::{Event, LinkType, Parser, Tag, TagEnd};

use crate::config::Config;
use crate::html::escape_html;
use crate::markdown::markdown_options;

/// CSS class on the `<span>` that stands in for an include that failed.
pub const INCLUDE_CLASS: &str = "include";

/// Why a file could not be included.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum IncludeProblem {
    #[error("an include must be on a line of its own, outside lists, quotes and tables")]
    NotAlone,
    #[error("a section of a file can't be included, only the whole file")]
    Section,
    #[error("path leaves the include directory")]
    OutsideRoot,
    #[error("file not found in the include directory")]
    NotFound,
    #[error("could not read file: {0}")]
    Read(String),
    #[error("an included file can't include another one")]
    Nested,
}

/// One include that failed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IncludeError {
    /// The target as written in the page.
    pub target: String,
    pub problem: IncludeProblem,
}

/// An include as it stands in a Markdown body.
#[derive(Debug, PartialEq, Eq)]
struct Include {
    target: String,
    /// Where `![[…]]` is in the body.
    range: Range<usize>,
    /// Whether it is a top-level paragraph of its own.
    alone: bool,
}

impl Include {
    /// Every include in `body`. The parser finds them, so one in a code block
    /// or a code span is only text.
    fn find_all(body: &str) -> Vec<Self> {
        let mut includes = Vec::new();
        let mut depth = 0usize;
        let mut paragraph = None;

        for (event, range) in Parser::new_ext(body, markdown_options()).into_offset_iter() {
            match event {
                Event::Start(tag) => {
                    match tag {
                        Tag::Paragraph if depth == 0 => paragraph = Some(range),
                        Tag::Image {
                            link_type: LinkType::WikiLink { .. },
                            dest_url,
                            ..
                        } if Self::is_markdown(&dest_url) => includes.push(Self {
                            target: dest_url.into_string(),
                            alone: paragraph
                                .as_ref()
                                .is_some_and(|p| body[p.clone()].trim() == &body[range.clone()]),
                            range,
                        }),
                        _ => {}
                    }
                    depth += 1;
                }
                Event::End(end) => {
                    depth -= 1;
                    if end == TagEnd::Paragraph && depth == 0 {
                        paragraph = None;
                    }
                }
                _ => {}
            }
        }

        includes
    }

    fn is_markdown(target: &str) -> bool {
        target
            .split('#')
            .next()
            .is_some_and(|path| path.ends_with(".md"))
    }

    /// What `serve` shows in place of an include that failed.
    fn broken_html(&self, problem: &IncludeProblem) -> String {
        format!(
            "<span class=\"{INCLUDE_CLASS} broken\" title=\"{}\">{}</span>",
            escape_html(&problem.to_string()),
            escape_html(&self.target)
        )
    }
}

/// Puts included files into Markdown bodies. Built once per site load.
pub struct Includer {
    /// The canonical `include_dir`, `None` when there is no such directory.
    root: Option<PathBuf>,
}

impl Includer {
    pub fn new(config: &Config) -> Self {
        Self {
            root: config.include_dir.canonicalize().ok(),
        }
    }

    /// Replaces every include in `body` with its file. One that fails is
    /// replaced by a visible marker and returned: `build` fails on it, `serve`
    /// warns.
    pub fn expand(&self, body: &mut String) -> Vec<IncludeError> {
        let includes = Include::find_all(body);
        let mut errors = Vec::new();

        // From the end, so that the ranges before it stay right.
        for include in includes.into_iter().rev() {
            let replacement = match self.load(&include) {
                // Blank lines around it, so the text next to it stays apart.
                Ok(text) => format!("\n{}\n\n", text.trim_matches(['\r', '\n'])),
                Err(problem) => {
                    let html = include.broken_html(&problem);
                    errors.push(IncludeError {
                        target: include.target,
                        problem,
                    });
                    html
                }
            };
            body.replace_range(include.range, &replacement);
        }

        errors.reverse();
        errors
    }

    fn load(&self, include: &Include) -> Result<String, IncludeProblem> {
        if !include.alone {
            return Err(IncludeProblem::NotAlone);
        }
        if include.target.contains('#') {
            return Err(IncludeProblem::Section);
        }

        let path = self.resolve(&include.target)?;
        let text =
            std::fs::read_to_string(path).map_err(|e| IncludeProblem::Read(e.to_string()))?;

        if Include::find_all(&text).is_empty() {
            Ok(text)
        } else {
            Err(IncludeProblem::Nested)
        }
    }

    /// The file behind `target`. Refuses anything outside the include
    /// directory, also through a symlink.
    fn resolve(&self, target: &str) -> Result<PathBuf, IncludeProblem> {
        let relative = Path::new(target);
        if !relative
            .components()
            .all(|part| matches!(part, Component::Normal(_) | Component::CurDir))
        {
            return Err(IncludeProblem::OutsideRoot);
        }

        let root = self.root.as_ref().ok_or(IncludeProblem::NotFound)?;
        let path = root
            .join(relative)
            .canonicalize()
            .map_err(|_| IncludeProblem::NotFound)?;
        if !path.starts_with(root) {
            return Err(IncludeProblem::OutsideRoot);
        }
        if !path.is_file() {
            return Err(IncludeProblem::NotFound);
        }
        Ok(path)
    }
}

#[cfg(test)]
mod tests {
    use tempfile::TempDir;

    use super::*;
    use crate::testutil::write_file;

    const TABLE: &str = "| Code | Name |\n| --- | --- |\n| 1 | [[overflow]] |\n";

    fn includer(dir: &TempDir) -> Includer {
        write_file(&dir.path().join("includes/codes.md"), TABLE);
        write_file(&dir.path().join("secret.md"), "secret");
        let mut config: Config = "title = \"T\"\nbase_url = \"https://example.com\""
            .parse()
            .unwrap();
        config.include_dir = dir.path().join("includes");
        Includer::new(&config)
    }

    /// The body after expanding, and the problems.
    fn expand(body: &str) -> (String, Vec<IncludeProblem>) {
        let dir = TempDir::new().unwrap();
        let mut body = body.to_owned();
        let errors = includer(&dir).expand(&mut body);
        (body, errors.into_iter().map(|e| e.problem).collect())
    }

    #[test]
    fn a_line_of_its_own_becomes_the_file() {
        let (body, problems) = expand("Before.\n\n![[codes.md]]\n\nAfter.\n");
        assert_eq!(problems, []);
        assert!(body.starts_with("Before.\n"));
        assert!(body.contains(&format!("\n\n{TABLE}\n")), "{body:?}");
        assert!(body.ends_with("\n\nAfter.\n"), "{body:?}");
    }

    /// The Markdown next to it must not become part of the table.
    #[test]
    fn the_lines_around_it_stay_apart() {
        let (body, _) = expand("# Codes\n![[codes.md]]\n# Next\n");
        assert!(body.contains("# Codes\n\n| Code"), "{body:?}");
        assert!(body.contains("[[overflow]] |\n\n\n# Next"), "{body:?}");
    }

    #[test]
    fn several_includes_are_all_replaced() {
        let (body, problems) = expand("![[codes.md]]\n\nå\n\n![[./codes.md]]\n");
        assert_eq!(problems, []);
        assert_eq!(body.matches("| Code | Name |").count(), 2);
        assert!(!body.contains("![["));
    }

    #[test]
    fn code_and_images_are_left_alone() {
        for body in [
            "```\n![[codes.md]]\n```\n",
            "Write `![[codes.md]]`.\n",
            "![[photo.png]]\n",
            "[[codes.md]]\n",
        ] {
            assert_eq!(expand(body), (body.to_owned(), vec![]));
        }
    }

    #[test]
    fn an_include_has_to_stand_alone() {
        for body in [
            "See ![[codes.md]] here.\n",
            "- ![[codes.md]]\n",
            "> ![[codes.md]]\n",
            "# ![[codes.md]]\n",
            "![[codes.md]]\nmore text\n",
        ] {
            let (expanded, problems) = expand(body);
            assert_eq!(problems, [IncludeProblem::NotAlone], "{body:?}");
            assert!(expanded.contains("class=\"include broken\""));
        }
    }

    #[test]
    fn a_missing_file_is_reported() {
        let dir = TempDir::new().unwrap();
        let mut body = "![[gone.md]]\n\n![[codes.md]]\n\n![[sub/gone.md]]\n".to_owned();
        let errors = includer(&dir).expand(&mut body);
        let error = |target: &str| IncludeError {
            target: target.into(),
            problem: IncludeProblem::NotFound,
        };
        assert_eq!(errors, [error("gone.md"), error("sub/gone.md")]);
        assert!(body.contains("| Code | Name |"));
    }

    #[test]
    fn no_include_directory_is_a_missing_file() {
        let config: Config =
            "title = \"T\"\nbase_url = \"https://example.com\"\ninclude_dir = \"/no/such/dir\""
                .parse()
                .unwrap();
        let errors = Includer::new(&config).expand(&mut "![[a.md]]".to_owned());
        assert_eq!(errors[0].problem, IncludeProblem::NotFound);
    }

    #[test]
    fn paths_cannot_leave_the_directory() {
        for target in ["../secret.md", "sub/../../secret.md", "/etc/secret.md"] {
            let (_, problems) = expand(&format!("![[{target}]]\n"));
            assert_eq!(problems, [IncludeProblem::OutsideRoot], "{target}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_cannot_leave_the_directory() {
        let dir = TempDir::new().unwrap();
        let includer = includer(&dir);
        std::os::unix::fs::symlink(
            dir.path().join("secret.md"),
            dir.path().join("includes/link.md"),
        )
        .unwrap();
        let errors = includer.expand(&mut "![[link.md]]".to_owned());
        assert_eq!(errors[0].problem, IncludeProblem::OutsideRoot);
    }

    #[test]
    fn an_include_in_an_included_file_is_an_error() {
        let dir = TempDir::new().unwrap();
        let includer = includer(&dir);
        write_file(&dir.path().join("includes/outer.md"), "![[codes.md]]\n");
        let errors = includer.expand(&mut "![[outer.md]]".to_owned());
        assert_eq!(errors[0].problem, IncludeProblem::Nested);
    }

    #[test]
    fn a_section_cannot_be_included() {
        let (_, problems) = expand("![[codes.md#errors]]\n");
        assert_eq!(problems, [IncludeProblem::Section]);
    }
}
