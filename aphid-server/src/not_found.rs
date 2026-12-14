use std::{path::Path, sync::Arc};

use axum::{
    body::Bytes,
    extract::{Request, State},
    http::{HeaderMap, HeaderValue, StatusCode, header},
    middleware::Next,
    response::{IntoResponse, Response},
};
use percent_encoding::percent_decode_str;

/// The site's `404.html` (if any), served for every missing path.
///
/// Loaded once when the server starts, together with its `.br` and `.gz`
/// siblings: missing paths are what scanners request most, and this way a
/// miss costs neither file I/O nor compression. It also means the original
/// request's `Range` and conditional headers never apply to the error page.
#[derive(Debug, Clone)]
pub struct NotFoundPage {
    variants: Option<Arc<Variants>>,
}

#[derive(Debug)]
struct Variants {
    identity: Bytes,
    brotli: Option<Bytes>,
    gzip: Option<Bytes>,
}

impl NotFoundPage {
    /// The longest request path that is looked up at all. Longer ones cannot
    /// name a file (`PATH_MAX` is 4096, root included).
    const MAX_PATH_BYTES: usize = 2048;
    /// The longest path segment that is looked up: `NAME_MAX` (255) less
    /// the `.br` suffix of a precompressed sibling.
    const MAX_SEGMENT_BYTES: usize = 252;
    /// The one dot-directory that is meant to be public (RFC 8615).
    const WELL_KNOWN: &[u8] = b".well-known";

    pub fn load(root: &Path) -> Self {
        let read = |name: &str| std::fs::read(root.join(name)).ok().map(Bytes::from);
        Self {
            variants: read("404.html").map(|identity| {
                Arc::new(Variants {
                    identity,
                    brotli: read("404.html.br"),
                    gzip: read("404.html.gz"),
                })
            }),
        }
    }

    /// axum handler: the fallback for paths with no file.
    pub async fn handler(State(page): State<Self>, headers: HeaderMap) -> Response {
        page.response(&headers)
    }

    /// axum middleware (use with `axum::middleware::from_fn_with_state`):
    /// answers paths that are never served with the 404 page, before they
    /// reach the file system.
    pub async fn guard(State(page): State<Self>, request: Request, next: Next) -> Response {
        if Self::is_servable(request.uri().path()) {
            next.run(request).await
        } else {
            page.response(request.headers())
        }
    }

    fn response(&self, request_headers: &HeaderMap) -> Response {
        let Some(variants) = &self.variants else {
            return (StatusCode::NOT_FOUND, "404 Not Found\n").into_response();
        };
        let (encoding, body) = variants.negotiate(request_headers);

        let mut response = (StatusCode::NOT_FOUND, body).into_response();
        let headers = response.headers_mut();
        headers.insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("text/html; charset=utf-8"),
        );
        headers.insert(header::VARY, HeaderValue::from_static("accept-encoding"));
        if let Some(encoding) = encoding {
            headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static(encoding));
        }
        response
    }

    /// Whether `path` may name a file in the root. Refused:
    /// - dot-files and dot-directories (`.env`, `.git/`), except
    ///   `.well-known`: nothing aphid builds starts with a dot, so one in
    ///   the root got there by accident;
    /// - paths and segments too long to exist, which the file system would
    ///   otherwise report as an error rather than as a missing file.
    ///
    /// The path is percent-decoded first, as it is before the file lookup,
    /// so `%2Eenv` and `a%2F.env` are caught too.
    fn is_servable(path: &str) -> bool {
        let decoded: Vec<u8> = percent_decode_str(path).collect();
        decoded.len() <= Self::MAX_PATH_BYTES
            && decoded.split(|b| *b == b'/').all(|segment| {
                segment.len() <= Self::MAX_SEGMENT_BYTES
                    && (!segment.starts_with(b".") || segment == Self::WELL_KNOWN)
            })
    }
}

impl Variants {
    /// The best stored variant for the request's `Accept-Encoding`, with its
    /// `Content-Encoding`. Brotli wins a tie. Without a stored variant the
    /// identity body is returned and the compression layer encodes it.
    fn negotiate(&self, request_headers: &HeaderMap) -> (Option<&'static str>, Bytes) {
        let quality = |coding: &str| Self::quality(request_headers, coding);
        let brotli = self
            .brotli
            .as_ref()
            .and_then(|body| Some(("br", quality("br")?, body)));
        let gzip = self
            .gzip
            .as_ref()
            .and_then(|body| Some(("gzip", quality("gzip")?, body)));

        let best = match (brotli, gzip) {
            (Some(brotli), Some(gzip)) if gzip.1 > brotli.1 => Some(gzip),
            (brotli, gzip) => brotli.or(gzip),
        };
        match best {
            Some((encoding, _, body)) => (Some(encoding), body.clone()),
            None => (None, self.identity.clone()),
        }
    }

    /// The `q` value `Accept-Encoding` gives `coding`, or `None` when the
    /// coding is absent, refused (`q=0`) or malformed.
    fn quality(request_headers: &HeaderMap, coding: &str) -> Option<f32> {
        request_headers
            .get_all(header::ACCEPT_ENCODING)
            .iter()
            .filter_map(|v| v.to_str().ok())
            .flat_map(|v| v.split(','))
            .find_map(|entry| {
                let mut params = entry.split(';').map(str::trim);
                if !params.next()?.eq_ignore_ascii_case(coding) {
                    return None;
                }
                let q = match params
                    .find_map(|p| p.strip_prefix("q=").or_else(|| p.strip_prefix("Q=")))
                {
                    Some(q) => q.parse::<f32>().ok()?,
                    None => 1.0,
                };
                Some(q)
            })
            .filter(|q| *q > 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn variants() -> Variants {
        Variants {
            identity: Bytes::from_static(b"plain"),
            brotli: Some(Bytes::from_static(b"br")),
            gzip: Some(Bytes::from_static(b"gz")),
        }
    }

    fn negotiate(
        variants: &Variants,
        accept_encoding: Option<&'static str>,
    ) -> Option<&'static str> {
        let mut headers = HeaderMap::new();
        if let Some(value) = accept_encoding {
            headers.insert(header::ACCEPT_ENCODING, HeaderValue::from_static(value));
        }
        variants.negotiate(&headers).0
    }

    #[test]
    fn negotiates_the_stored_variant() {
        let v = variants();
        assert_eq!(negotiate(&v, None), None);
        assert_eq!(negotiate(&v, Some("identity")), None);
        assert_eq!(negotiate(&v, Some("gzip, deflate, br")), Some("br"));
        assert_eq!(negotiate(&v, Some("gzip")), Some("gzip"));
        assert_eq!(negotiate(&v, Some("br;q=0.5, gzip;q=0.9")), Some("gzip"));
        assert_eq!(negotiate(&v, Some("br;q=0, gzip")), Some("gzip"));
        assert_eq!(negotiate(&v, Some("BR")), Some("br"));
        assert_eq!(negotiate(&v, Some("br;q=0, gzip;q=0")), None);
    }

    #[test]
    fn falls_back_when_a_variant_is_not_stored() {
        let v = Variants {
            brotli: None,
            ..variants()
        };
        assert_eq!(negotiate(&v, Some("br")), None);
        assert_eq!(negotiate(&v, Some("br, gzip")), Some("gzip"));
    }

    #[test]
    fn ordinary_paths_are_servable() {
        for path in [
            "/",
            "/posts/",
            "/static/style.css",
            "/.well-known/security.txt",
            "/a.b/c..d",
            "/caf%C3%A9/",
        ] {
            assert!(NotFoundPage::is_servable(path), "{path}");
        }
    }

    #[test]
    fn hidden_and_overlong_paths_are_not_servable() {
        let long_segment = format!("/{}", "a".repeat(253));
        let long_path = "/ab".repeat(700);
        for path in [
            "/.env",
            "/.git/config",
            "/posts/.htpasswd",
            "/%2Eenv",
            "/%2egit/config",
            "/static%2F.env",
            "/../secret",
            "/.well-known.bak",
            long_segment.as_str(),
            long_path.as_str(),
        ] {
            assert!(!NotFoundPage::is_servable(path), "{path}");
        }
        assert!(NotFoundPage::is_servable(&format!("/{}", "a".repeat(252))));
    }
}
