use axum::http::{Response, header};
use tower_http::compression::{
    CompressionLayer, Predicate,
    predicate::{And, SizeAbove},
};

/// Which responses are worth compressing on the fly: text formats only.
///
/// Fonts, PDFs, video and archives are compressed already; running them
/// through brotli again costs CPU on every request and saves nothing. This
/// covers the same formats `aphid build --precompress` writes siblings for.
#[derive(Debug, Clone, Copy, Default)]
pub struct Compressible;

impl Compressible {
    /// Media types that are text without being `text/*` or `+json`/`+xml`.
    const TEXT_TYPES: &[&str] = &[
        "application/json",
        "application/javascript",
        "application/xml",
        "application/wasm",
    ];

    /// The compression layer: text responses above tower-http's default
    /// minimum size, in the encoding the client prefers.
    pub fn layer() -> CompressionLayer<And<SizeAbove, Self>> {
        CompressionLayer::new().compress_when(SizeAbove::default().and(Self))
    }

    fn is_text(media_type: &str) -> bool {
        let essence = media_type
            .split(';')
            .next()
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        essence.starts_with("text/")
            || essence.ends_with("+json")
            || essence.ends_with("+xml")
            || Self::TEXT_TYPES.contains(&essence.as_str())
    }
}

impl Predicate for Compressible {
    fn should_compress<B>(&self, response: &Response<B>) -> bool
    where
        B: axum::body::HttpBody,
    {
        response
            .headers()
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .is_some_and(Self::is_text)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_formats_are_compressible() {
        for media_type in [
            "text/html",
            "text/css; charset=utf-8",
            "Text/JavaScript",
            "application/json",
            "application/manifest+json",
            "image/svg+xml",
            "application/atom+xml",
            "application/wasm",
        ] {
            assert!(Compressible::is_text(media_type), "{media_type}");
        }
    }

    #[test]
    fn compressed_formats_are_left_alone() {
        for media_type in [
            "font/woff2",
            "application/pdf",
            "video/mp4",
            "image/png",
            "application/zip",
            "application/octet-stream",
            "",
        ] {
            assert!(!Compressible::is_text(media_type), "{media_type}");
        }
    }
}
