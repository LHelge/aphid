use std::path::PathBuf;

use thiserror::Error;

use crate::markdown::Diagnostics;

#[derive(Debug, Error)]
pub enum Error {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("config parse error: {0}")]
    Config(#[from] toml::de::Error),
    #[error("missing YAML frontmatter")]
    MissingFrontmatter,
    #[error("frontmatter parse error: {0}")]
    FrontmatterParse(#[from] serde_yml::Error),
    #[error("failed to load {path}")]
    LoadPage {
        path: PathBuf,
        #[source]
        source: Box<Error>,
    },
    #[error("slug collision: '{slug}' claimed by {path1} and {path2}")]
    SlugCollision {
        slug: String,
        path1: PathBuf,
        path2: PathBuf,
    },
    #[error("failed to load theme from {path}")]
    ThemeLoad {
        path: PathBuf,
        #[source]
        source: Box<Error>,
    },
    #[error("theme is missing required templates: {}", missing.join(", "))]
    ThemeMissingTemplates { missing: Vec<String> },
    #[error("template render error: {0}")]
    Tera(#[from] tera::Error),
    /// Pass-1 problems that `build` treats as fatal: broken wiki-links, SVG
    /// images that could not be inlined and includes that failed.
    #[error("{0}")]
    Diagnostics(Diagnostics),
    #[error("file watcher error: {0}")]
    Notify(#[from] notify::Error),
    #[error("refusing unsafe path '{}': {reason}", path.display())]
    UnsafeOutputPath { path: PathBuf, reason: &'static str },
    #[error("{} is not valid UTF-8", path.display())]
    NotUtf8 { path: PathBuf },
    #[error("invalid config: {field}: {message}")]
    InvalidConfig {
        field: &'static str,
        message: String,
    },
    #[error("scaffold error: {message}")]
    Scaffold { message: String },
    #[error("failed to generate favicon from '{}': {reason}", path.display())]
    Favicon { path: PathBuf, reason: String },
}

impl Error {
    /// The whole message for a person to read. `Display` leaves out what is
    /// wrong with the file that [`Error::LoadPage`] and [`Error::ThemeLoad`]
    /// name; this adds it.
    pub fn report(&self) -> String {
        match self {
            Self::LoadPage { source, .. } | Self::ThemeLoad { source, .. } => {
                format!("{self}: {}", source.report())
            }
            _ => self.to_string(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn report_names_the_file_and_the_problem() {
        let error = Error::LoadPage {
            path: PathBuf::from("content/wiki/a.md"),
            source: Box::new(Error::MissingFrontmatter),
        };
        assert_eq!(
            error.report(),
            "failed to load content/wiki/a.md: missing YAML frontmatter"
        );
    }
}
