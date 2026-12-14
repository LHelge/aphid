use std::{net::SocketAddr, time::Instant};

use axum::{
    body::{Body, HttpBody},
    extract::{ConnectInfo, Request, State},
    http::{HeaderMap, Method, Version, header},
    middleware::Next,
    response::Response,
};
use opentelemetry::global;
use opentelemetry_http::HeaderExtractor;
use tracing::{Instrument, Span, field::Empty};
use tracing_opentelemetry::OpenTelemetrySpanExt;

use crate::{Config, server::HEALTHZ_PATH};

/// Target of the per-request server span.
pub(crate) const HTTP_SPAN_TARGET: &str = "aphid_server::http";
/// Target of the per-request access-log event.
pub(crate) const ACCESS_LOG_TARGET: &str = "aphid_server::access";

/// Per-request instrumentation: a server span (exported as an OTel span when
/// OTLP is enabled) and one `info` access-log event inside it. Health checks
/// get neither.
#[derive(Debug, Clone, Copy)]
pub struct AccessLog {
    trusted_proxies: usize,
}

impl AccessLog {
    pub fn new(config: &Config) -> Self {
        Self {
            trusted_proxies: config.trusted_proxies,
        }
    }

    /// axum middleware (use with `axum::middleware::from_fn_with_state`).
    pub async fn middleware(State(log): State<Self>, request: Request, next: Next) -> Response {
        if request.uri().path() == HEALTHZ_PATH {
            return next.run(request).await;
        }

        let entry = AccessLogEntry::from_request(&request, log.trusted_proxies);
        let span = entry.span(request.headers());
        let start = Instant::now();
        let response = next.run(request).instrument(span.clone()).await;
        span.in_scope(|| entry.record(&span, &response, start));
        response
    }
}

struct AccessLogEntry {
    method: Method,
    path: String,
    query: Option<String>,
    version: Version,
    referrer: Option<String>,
    user_agent: Option<String>,
    peer: Option<String>,
    client: Option<String>,
}

impl AccessLogEntry {
    fn from_request(request: &Request, trusted_proxies: usize) -> Self {
        let headers = request.headers();
        let peer = request
            .extensions()
            .get::<ConnectInfo<SocketAddr>>()
            .map(|ConnectInfo(addr)| addr.ip().to_string());
        Self {
            method: request.method().clone(),
            path: request.uri().path().to_owned(),
            query: request.uri().query().map(str::to_owned),
            version: request.version(),
            referrer: header_str(headers, header::REFERER),
            user_agent: header_str(headers, header::USER_AGENT),
            client: forwarded_for(headers, trusted_proxies).or_else(|| peer.clone()),
            peer,
        }
    }

    /// The server span, named and attributed per the OpenTelemetry HTTP
    /// semantic conventions, continuing an incoming W3C `traceparent`.
    fn span(&self, headers: &HeaderMap) -> Span {
        let span = tracing::info_span!(
            target: HTTP_SPAN_TARGET,
            "HTTP request",
            otel.name = %self.method,
            otel.kind = "server",
            otel.status_code = Empty,
            http.request.method = %self.method,
            http.response.status_code = Empty,
            http.response.body.size = Empty,
            url.path = %self.path,
            url.query = Empty,
            url.scheme = "http",
            network.protocol.version = Empty,
            network.peer.address = Empty,
            client.address = Empty,
            user_agent.original = Empty,
        );
        if let Some(query) = &self.query {
            span.record("url.query", query.as_str());
        }
        if let Some(version) = protocol_version(self.version) {
            span.record("network.protocol.version", version);
        }
        if let Some(peer) = &self.peer {
            span.record("network.peer.address", peer.as_str());
        }
        if let Some(client) = &self.client {
            span.record("client.address", client.as_str());
        }
        if let Some(user_agent) = &self.user_agent {
            span.record("user_agent.original", user_agent.as_str());
        }

        let parent = global::get_text_map_propagator(|p| p.extract(&HeaderExtractor(headers)));
        // Fails only when no OpenTelemetry layer is installed; nothing to do then.
        let _ = span.set_parent(parent);
        span
    }

    fn record(self, span: &Span, response: &Response, start: Instant) {
        let status = response.status().as_u16();
        let bytes = self.response_bytes(response);
        let duration_ms = start.elapsed().as_secs_f64() * 1000.0;

        // tracing-opentelemetry exports unsigned integers as strings; semconv
        // wants integers, so record these as i64.
        span.record("http.response.status_code", i64::from(status));
        span.record(
            "http.response.body.size",
            i64::try_from(bytes).unwrap_or(i64::MAX),
        );
        if response.status().is_server_error() {
            span.record("otel.status_code", "ERROR");
        }

        tracing::info!(
            target: ACCESS_LOG_TARGET,
            method = %self.method,
            path = %self.path,
            status,
            duration_ms,
            bytes,
            referrer = self.referrer.as_deref().unwrap_or(""),
            user_agent = self.user_agent.as_deref().unwrap_or(""),
            client = self.client.as_deref().unwrap_or(""),
            "request"
        );
    }

    /// Body size before compression: `Content-Length` where present, the
    /// body's exact size otherwise, and zero for `HEAD` (which never carries a
    /// body).
    fn response_bytes(&self, response: &Response<Body>) -> u64 {
        if self.method == Method::HEAD {
            return 0;
        }
        response
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.parse().ok())
            .or_else(|| response.body().size_hint().exact())
            .unwrap_or(0)
    }
}

fn protocol_version(version: Version) -> Option<&'static str> {
    match version {
        Version::HTTP_09 => Some("0.9"),
        Version::HTTP_10 => Some("1.0"),
        Version::HTTP_11 => Some("1.1"),
        Version::HTTP_2 => Some("2"),
        Version::HTTP_3 => Some("3"),
        _ => None,
    }
}

fn header_str(headers: &HeaderMap, name: header::HeaderName) -> Option<String> {
    headers
        .get(name)
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
}

/// The client address according to `X-Forwarded-For`, given how many
/// trusted reverse proxies sit in front of the server.
///
/// Every proxy appends the address it received the request from, so only the
/// last `trusted_proxies` entries were written by proxies we trust; anything
/// further left is whatever the client chose to send. The client is the
/// entry `trusted_proxies` places from the right, or the left-most one when
/// the header is shorter than that. With no trusted proxy the header is
/// ignored.
fn forwarded_for(headers: &HeaderMap, trusted_proxies: usize) -> Option<String> {
    headers
        .get_all("x-forwarded-for")
        .iter()
        .rev()
        .filter_map(|v| v.to_str().ok())
        .flat_map(|v| v.rsplit(','))
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .take(trusted_proxies)
        .last()
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn headers() -> HeaderMap {
        let mut headers = HeaderMap::new();
        headers.insert(
            "x-forwarded-for",
            "198.51.100.9, 203.0.113.7".parse().unwrap(),
        );
        headers.append("x-forwarded-for", "10.0.0.1".parse().unwrap());
        headers
    }

    #[test]
    fn forwarded_for_counts_trusted_proxies_from_the_right() {
        let headers = headers();
        assert_eq!(forwarded_for(&headers, 1).as_deref(), Some("10.0.0.1"));
        assert_eq!(forwarded_for(&headers, 2).as_deref(), Some("203.0.113.7"));
        assert_eq!(forwarded_for(&headers, 3).as_deref(), Some("198.51.100.9"));
    }

    #[test]
    fn forwarded_for_shorter_than_the_proxy_chain_takes_the_left_most() {
        assert_eq!(
            forwarded_for(&headers(), 9).as_deref(),
            Some("198.51.100.9")
        );
    }

    #[test]
    fn forwarded_for_is_ignored_without_trusted_proxies() {
        assert_eq!(forwarded_for(&headers(), 0), None);
    }

    #[test]
    fn forwarded_for_absent() {
        assert_eq!(forwarded_for(&HeaderMap::new(), 1), None);
    }
}
