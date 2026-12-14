---
title: Serving with aphid-server
category: Getting Started
tags:
  - guide
  - deployment
---

`aphid-server` is a small production web server for a site built with `aphid build`. It ships as a multi-arch container image, `ghcr.io/lhelge/aphid-server`, that already holds the server, so a site's image is two lines. It needs no configuration file, speaks plain HTTP/1.1, and is meant to run behind a reverse proxy that terminates TLS.

It is not the dev server: there is no file watching and no live reload. For writing, use `aphid serve` (see [[dev-server]]).

# The Dockerfile

Build the site into `dist/` with `aphid build --precompress` (or the GitHub Action from [[deployment]] with `precompress: true`), then:

```dockerfile
FROM ghcr.io/lhelge/aphid-server:0.7.0
COPY dist /site
```

The image is `scratch` plus the binary (no shell, no CA bundle). It runs as the non-root user `65532`, listens on port 8080 and serves `/site`. Image tags follow aphid's releases (`0.7.0`, `0.7`, `latest`); pin an exact version.

Each image carries a signed build provenance attestation, which shows it was built by aphid's release workflow from the tagged commit. To check one with the GitHub CLI:

```sh
gh attestation verify oci://ghcr.io/lhelge/aphid-server:<version> --owner LHelge
```

# What it serves

- Files from the root, with `index.html` for directories, content types by extension, `ETag`/`Last-Modified` revalidation (`304 Not Modified`) and byte-range requests.
- Text responses (HTML, CSS, JavaScript, SVG, feeds, …) compressed with brotli or gzip when the request's `Accept-Encoding` allows it, from precompressed files where the build wrote them. See [Compression](#compression).
- A directory requested without a trailing slash redirects to the slashed path with a *relative* `Location` (`/posts` → `/posts/`), so the redirect stays on the public host and scheme behind a proxy.
- Missing paths return status 404 with the site's `404.html` if there is one, a plain-text 404 otherwise. The page and its `.br`/`.gz` siblings are read once, when the server starts, so a new `404.html` needs a restart.
- `GET /healthz` returns 200 without touching the file system. It is never logged, and it takes precedence over a file with that name.
- `..` segments, encoded or not, cannot escape the root.
- Dot-files and dot-directories (`/.env`, `/.git/config`) are answered with 404 even when they exist in the root. `/.well-known/` is the exception.
- Symbolic links are followed, also out of the root. Keep links you would not publish out of `dist/`.

Every file is sent with `X-Content-Type-Options: nosniff` and a `Cache-Control` header (see [[#caching|Caching]]). Text types (`text/html`, `text/css`, …) are declared as `charset=utf-8`, which is what aphid writes.

On `SIGTERM` or `SIGINT` it stops accepting connections, gives in-flight requests `--shutdown-timeout` seconds to finish and exits 0. See [[#connections|Connections]].

# Caching

Files are sent with `ETag` and `Last-Modified`, and with `Cache-Control: no-cache` by default. `no-cache` does not forbid caching: a browser keeps its copy and asks the server whether it is still current before using it, which costs one small `304 Not Modified` per file. Visitors see a new deploy at once.

aphid does not put content hashes in file names, so a long lifetime would leave visitors with a new page and an old stylesheet until it runs out. If that trade is fine for your site, set a lifetime with `--cache-control`, for example `public, max-age=600`. An empty value sends no `Cache-Control` at all and leaves the lifetime to each browser's guess.

The header goes on files only (status 200, 206 and 304), not on redirects, the 404 page or `/healthz`.

# Compression

Text responses are sent compressed, with brotli (`br`) or gzip, whichever the client's `Accept-Encoding` prefers. There is nothing to configure on the server.

- **Precompressed files:** if a file has a `.br` or `.gz` sibling (`index.html.br`, `index.html.gz`), the server sends that file as it is, with its `Content-Length`. `aphid build --precompress` writes these siblings at the highest compression levels; see [[cli]].
- **On the fly:** text without a matching sibling (HTML, CSS, JavaScript, JSON, XML, SVG, plain text, WebAssembly) is compressed per request and sent chunked, without `Content-Length`. Nothing is cached, so this costs CPU on every request. Everything else (images, fonts, PDFs, video, archives) is compressed already and is sent as it is, like bodies under 32 bytes.
- **Uncompressed:** a client that sends no `Accept-Encoding` gets the original file, so the originals must stay in the image.

A compressed response has `Content-Encoding` and `Vary: Accept-Encoding`. A byte-range request applies to whichever file is selected: with an `Accept-Encoding` that matches a precompressed file, the range is taken from the compressed bytes, and each variant has its own `ETag`. If the reverse proxy or CDN in front already compresses, nothing is compressed twice: whichever layer encodes first wins.

A site built without `--precompress` works the same, with everything compressed on the fly. The `.br` and `.gz` files are also reachable under their own URLs (`/index.html.br`), like any other file in the root.

# Options

Every option is a flag or an environment variable; a flag wins over the environment.

| Flag | Environment | Default | Description |
|------|-------------|---------|-------------|
| `--root` | `APHID_ROOT` | `/site` | Directory to serve |
| `--port` | `PORT` | `8080` | Listen port, on all interfaces |
| `--cache-control` | `APHID_CACHE_CONTROL` | `no-cache` | `Cache-Control` sent with every file; empty for none; see Caching above |
| `--trusted-proxies` | `APHID_TRUSTED_PROXIES` | `1` | Reverse proxies in front of the server, for the logged client address; see Logs below |
| `--idle-timeout` | `APHID_IDLE_TIMEOUT` | `60` | Seconds before a connection that makes no progress is closed; see Connections below |
| `--shutdown-timeout` | `APHID_SHUTDOWN_TIMEOUT` | `5` | Seconds in-flight requests get to finish on shutdown |
| `--log-format` | `APHID_LOG_FORMAT` | `text` | `text` for humans, `json` for one JSON object per line, `none` for no stdout logging |
| `--log-level` | `APHID_LOG_LEVEL` | `info` | Log filter, e.g. `warn` or `info,aphid_server=debug` |
| `--otlp-endpoint` | `OTEL_EXPORTER_OTLP_ENDPOINT` | unset | OTLP/HTTP base URL; enables OpenTelemetry export |

# Logs

Logs go to stdout, unless `--log-format none` turns them off. Every request except `/healthz` produces one `info` event with target `aphid_server::access` and the fields `method`, `path`, `status`, `duration_ms` (time to response headers), `bytes` (the size of the file sent: the compressed size for a precompressed file, the size before compression otherwise), `referrer`, `user_agent` and `client`. With `--log-format json`:

```json
{"timestamp":"2026-11-12T10:24:14.440176Z","level":"INFO","message":"request","method":"GET","path":"/broken-link/","status":404,"duration_ms":0.44,"bytes":14,"referrer":"https://example.com/posts/","user_agent":"Mozilla/5.0 …","client":"203.0.113.7","target":"aphid_server::access"}
```

To find broken links, filter on the status and look at the referrer:

```sh
jq -c 'select(.status == 404) | {path, referrer}' server.log
```

`client` is taken from `X-Forwarded-For`. Each proxy appends the address it got the request from, so only the last entries, one per proxy you run, can be trusted; anything to their left is whatever the client sent. `--trusted-proxies` says how many proxies there are, and `client` is the entry that many places from the right:

| Setup | `--trusted-proxies` | `client` |
|-------|---------------------|----------|
| One reverse proxy (the default) | `1` | The right-most entry |
| A CDN in front of the reverse proxy | `2` | The second entry from the right |
| No proxy, clients connect directly | `0` | The peer address; the header is ignored |

If the header is missing, `client` is the peer address.

# Connections

The server speaks HTTP/1.1 with keep-alive and sets `TCP_NODELAY`. Two limits keep clients that stall from holding connections open:

- **`--idle-timeout`** (60 seconds): a connection is closed when it has not delivered a complete request within this time, counted from when it was opened or from the end of the previous response, so it also closes idle keep-alive connections. It is closed too when the client stops reading a response for this long. A slow download that keeps moving is never cut off. If your reverse proxy keeps idle connections to the server open for longer than a minute, raise the value above the proxy's own idle timeout.
- **`--shutdown-timeout`** (5 seconds): after `SIGTERM` or `SIGINT`, requests in flight get this long to finish. Connections still open after that are closed, a warning is logged, and the process exits 0. Keep it a few seconds below the time your orchestrator waits before it kills the container (10 seconds for Docker by default), so that the server can still flush its telemetry.

A request path longer than 2048 bytes, or with a segment longer than 252 bytes, cannot name a file and is answered with 404.

# OpenTelemetry

Setting `--otlp-endpoint` (or `OTEL_EXPORTER_OTLP_ENDPOINT`) exports traces and logs over OTLP/HTTP with protobuf. Without it, no exporter is started. Stdout logging is unchanged either way. To send logs to the collector only, add `--log-format none`.

- **Traces:** one server span per request (none for `/healthz`), named after the method and carrying the HTTP semantic-convention attributes (`http.request.method`, `url.path`, `http.response.status_code`, `client.address`, `user_agent.original`, …). `http.response.body.size` is the same number as `bytes` in the access log. An incoming W3C `traceparent` header is continued. Spans are exported whatever `--log-level` is.
- **Logs:** log events that pass `--log-level` are exported as OTel log records, linked to the request's span.
- **Configuration:** the endpoint is a base URL (`/v1/traces` and `/v1/logs` are appended). The standard variables `OTEL_SERVICE_NAME` (default `aphid-server`), `OTEL_RESOURCE_ATTRIBUTES`, `OTEL_EXPORTER_OTLP_HEADERS`, `OTEL_EXPORTER_OTLP_TIMEOUT` and the per-signal `OTEL_EXPORTER_OTLP_{TRACES,LOGS}_ENDPOINT` are honoured.
- **HTTPS endpoints:** certificates are checked against Mozilla's root store, which is compiled into the binary, so the image needs no CA bundle. A collector with a private or self-signed CA is not supported. The server itself only speaks plain HTTP; inbound TLS is the reverse proxy's job.
- **Failure handling:** export runs in the background and drops data when the collector can't keep up. It never delays or fails a request. When export starts failing, one warning is logged, and one more line when it recovers. On shutdown, buffered telemetry is flushed for at most 3 seconds. With `--log-format none`, these warnings go only to the collector, so a collector that is down is not reported anywhere. A fatal startup error, such as a missing root directory, is still printed to stderr.

# hoster

With [hoster](https://github.com/LHelge/hoster), the site is an ordinary service. hoster injects `PORT=8080` and probes `GET /healthz` by default, and both work with no further setup:

```toml
version = 1
name = "blog"

[services.web]
image = "ghcr.io/acme/blog"        # FROM ghcr.io/lhelge/aphid-server + COPY dist /site

[services.web.env]
APHID_LOG_FORMAT = "json"
# Optional: export traces and logs to a collector on the stack network.
# OTEL_EXPORTER_OTLP_ENDPOINT = "http://collector:4318"

[[services.web.routes]]
host = "blog.example.com"
port = 8080
```

Put auth headers for a hosted collector in `[services.web.secrets]` as `OTEL_EXPORTER_OTLP_HEADERS`.

This documentation site is deployed exactly this way. For a complete working setup, see [`docs/Dockerfile`](https://github.com/LHelge/aphid/blob/main/docs/Dockerfile), the stack file [`docs/hoster/aphid-docs.stack.toml`](https://github.com/LHelge/aphid/blob/main/docs/hoster/aphid-docs.stack.toml) and the workflow [`.github/workflows/docs.yml`](https://github.com/LHelge/aphid/blob/main/.github/workflows/docs.yml), which builds the image and deploys its digest through hoster's deploy webhook.
