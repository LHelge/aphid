use axum::{
    extract::State,
    http::{HeaderValue, StatusCode, header},
    response::Response,
};

use crate::Config;

/// Headers added to everything served from the site root.
#[derive(Debug, Clone)]
pub struct ResponseHeaders {
    cache_control: Option<HeaderValue>,
}

impl ResponseHeaders {
    pub fn new(config: &Config) -> Self {
        Self {
            cache_control: config.cache_control().cloned(),
        }
    }

    /// axum response middleware (use with
    /// `axum::middleware::map_response_with_state`):
    /// - `X-Content-Type-Options: nosniff`, so a browser never second-guesses
    ///   the content type;
    /// - `Cache-Control` on files (not on redirects or errors);
    /// - `charset=utf-8` on text types that do not name a charset. aphid
    ///   writes UTF-8, and without it a browser guesses.
    pub async fn apply(State(headers): State<Self>, mut response: Response) -> Response {
        response.headers_mut().insert(
            header::X_CONTENT_TYPE_OPTIONS,
            HeaderValue::from_static("nosniff"),
        );

        let is_file = matches!(
            response.status(),
            StatusCode::OK | StatusCode::PARTIAL_CONTENT | StatusCode::NOT_MODIFIED
        );
        if let Some(cache_control) = headers.cache_control.filter(|_| is_file) {
            response
                .headers_mut()
                .insert(header::CACHE_CONTROL, cache_control);
        }

        if let Some(with_charset) = response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(Self::with_charset)
        {
            response
                .headers_mut()
                .insert(header::CONTENT_TYPE, with_charset);
        }
        response
    }

    /// `text/html` → `text/html; charset=utf-8`; `None` when nothing changes.
    fn with_charset(content_type: &HeaderValue) -> Option<HeaderValue> {
        let value = content_type.to_str().ok()?;
        let lower = value.to_ascii_lowercase();
        if !lower.starts_with("text/") || lower.contains("charset") {
            return None;
        }
        HeaderValue::from_str(&format!("{value}; charset=utf-8")).ok()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_charset(value: &'static str) -> Option<String> {
        ResponseHeaders::with_charset(&HeaderValue::from_static(value))
            .map(|v| v.to_str().unwrap().to_owned())
    }

    #[test]
    fn text_types_get_a_charset() {
        assert_eq!(
            with_charset("text/html").as_deref(),
            Some("text/html; charset=utf-8")
        );
        assert_eq!(
            with_charset("text/css").as_deref(),
            Some("text/css; charset=utf-8")
        );
    }

    #[test]
    fn other_types_and_explicit_charsets_are_kept() {
        assert_eq!(with_charset("text/html; charset=utf-8"), None);
        assert_eq!(with_charset("text/plain; Charset=latin1"), None);
        assert_eq!(with_charset("image/png"), None);
        assert_eq!(with_charset("application/json"), None);
    }
}
