use std::{
    future::Future,
    io,
    net::{Ipv4Addr, SocketAddr},
    path::PathBuf,
    pin::pin,
    time::Duration,
};

use axum::{
    Router,
    body::Body,
    extract::{ConnectInfo, Request},
    handler::Handler,
    http::{StatusCode, Uri},
    middleware,
    routing::get,
};
use hyper::{body::Incoming, server::conn::http1, service::service_fn};
use hyper_util::{
    rt::{TokioIo, TokioTimer},
    server::graceful::GracefulShutdown,
};
use tokio::net::{TcpListener, TcpStream};
use tokio_io_timeout::TimeoutStream;
use tower::{ServiceBuilder, ServiceExt};
use tower_http::services::ServeDir;

use crate::{
    Config, Error, Result, access_log::AccessLog, compression::Compressible,
    headers::ResponseHeaders, not_found::NotFoundPage,
};

pub const HEALTHZ_PATH: &str = "/healthz";

/// A bound, ready-to-run static-file server.
pub struct Server {
    root: PathBuf,
    listener: TcpListener,
    router: Router,
    idle_timeout: Duration,
    shutdown_timeout: Duration,
}

impl Server {
    /// How long to wait after an accept error that is not about one
    /// connection (out of file descriptors, say) before trying again.
    const ACCEPT_BACKOFF: Duration = Duration::from_secs(1);

    /// Validate the site root and bind `0.0.0.0:<port>`.
    pub async fn bind(config: &Config) -> Result<Self> {
        if !tokio::fs::metadata(&config.root).await?.is_dir() {
            return Err(Error::RootNotDirectory(config.root.clone()));
        }
        let listener = TcpListener::bind((Ipv4Addr::UNSPECIFIED, config.port)).await?;
        Ok(Self {
            root: config.root.clone(),
            listener,
            router: Self::router(config),
            idle_timeout: config.idle_timeout(),
            shutdown_timeout: config.shutdown_timeout(),
        })
    }

    pub fn local_addr(&self) -> Result<SocketAddr> {
        Ok(self.listener.local_addr()?)
    }

    /// The axum application: `/healthz`, then files from the root.
    ///
    /// A `.br` or `.gz` sibling of a file (as written by
    /// `aphid build --precompress`) is sent as it is; other text is
    /// compressed on the fly. Compression is the outermost layer, so the
    /// access log sees the response before it is encoded and still has its
    /// `Content-Length`.
    ///
    /// Reads the site's `404.html` from the root, once.
    pub fn router(config: &Config) -> Router {
        let not_found = NotFoundPage::load(&config.root);
        let files = ServeDir::new(&config.root)
            .precompressed_br()
            .precompressed_gzip()
            .ignore_multi_range_requests(true)
            .fallback(NotFoundPage::handler.with_state(not_found.clone()));
        let files = ServiceBuilder::new()
            .layer(middleware::map_response_with_state(
                ResponseHeaders::new(config),
                ResponseHeaders::apply,
            ))
            .layer(middleware::from_fn_with_state(
                not_found,
                NotFoundPage::guard,
            ))
            .service(files);

        Router::new()
            .route(HEALTHZ_PATH, get(|| async { StatusCode::OK }))
            .fallback_service(files)
            .layer(middleware::map_request(Self::collapse_leading_slashes))
            .layer(middleware::from_fn_with_state(
                AccessLog::new(config),
                AccessLog::middleware,
            ))
            .layer(Compressible::layer())
    }

    /// Serve until `shutdown` resolves, then stop accepting and give
    /// in-flight requests the shutdown timeout to finish.
    ///
    /// This is the accept loop `axum::serve` would run, written out because
    /// `axum::serve` exposes none of the connection settings a server facing
    /// arbitrary clients needs:
    /// - `TCP_NODELAY`, so a response's body is not held back until the
    ///   client acknowledges its headers (40 ms on a reused connection);
    /// - a deadline for receiving a request, which also closes idle
    ///   keep-alive connections, and one for a stalled response write;
    /// - a bound on how long shutdown waits for connections to finish.
    pub async fn run(self, shutdown: impl Future<Output = ()> + Send + 'static) -> Result<()> {
        tracing::info!(addr = %self.local_addr()?, root = %self.root.display(), "listening");

        let mut http = http1::Builder::new();
        http.timer(TokioTimer::new())
            .header_read_timeout(self.idle_timeout);
        let connections = GracefulShutdown::new();
        let mut shutdown = pin!(shutdown);

        loop {
            let (stream, peer) = tokio::select! {
                () = &mut shutdown => break,
                accepted = self.listener.accept() => match accepted {
                    Ok(connection) => connection,
                    Err(err) => {
                        Self::accept_failed(&err).await;
                        continue;
                    }
                },
            };
            let connection = http.serve_connection(
                self.io(stream),
                service_fn({
                    let router = self.router.clone();
                    move |mut request: Request<Incoming>| {
                        request.extensions_mut().insert(ConnectInfo(peer));
                        router.clone().oneshot(request.map(Body::new))
                    }
                }),
            );
            let connection = connections.watch(connection);
            tokio::spawn(async move {
                if let Err(err) = connection.await {
                    tracing::debug!(%peer, error = %err, "connection closed with an error");
                }
            });
        }

        // Closing the listener refuses new connections while the open ones drain.
        drop(self.listener);
        let open = connections.count();
        tokio::select! {
            () = connections.shutdown() => {}
            () = tokio::time::sleep(self.shutdown_timeout) => tracing::warn!(
                connections = open,
                timeout_secs = self.shutdown_timeout.as_secs(),
                "shutdown timeout reached, closing the remaining connections"
            ),
        }
        tracing::info!("shut down");
        Ok(())
    }

    /// The connection's I/O: `TCP_NODELAY` set, and a write that makes no
    /// progress for the idle timeout fails, which closes the connection. A
    /// slow client is fine; one that stopped reading is not.
    fn io(&self, stream: TcpStream) -> TokioIo<std::pin::Pin<Box<TimeoutStream<TcpStream>>>> {
        if let Err(err) = stream.set_nodelay(true) {
            tracing::debug!(error = %err, "failed to set TCP_NODELAY");
        }
        let mut stream = TimeoutStream::new(stream);
        stream.set_write_timeout(Some(self.idle_timeout));
        TokioIo::new(Box::pin(stream))
    }

    /// An error on `accept` either concerns the one connection that was
    /// being accepted, and is ignored, or the process (no file descriptors
    /// left), and is retried after a pause instead of in a hot loop.
    async fn accept_failed(err: &io::Error) {
        if matches!(
            err.kind(),
            io::ErrorKind::ConnectionRefused
                | io::ErrorKind::ConnectionAborted
                | io::ErrorKind::ConnectionReset
        ) {
            return;
        }
        tracing::error!(error = %err, "accept failed");
        tokio::time::sleep(Self::ACCEPT_BACKOFF).await;
    }

    /// A future that resolves on SIGTERM or SIGINT.
    ///
    /// The signal handlers are installed by this call, not when the future is
    /// first polled, so a signal that arrives before the server starts
    /// accepting still shuts it down cleanly instead of killing the process.
    /// Must be called inside a tokio runtime.
    pub fn shutdown_signal() -> Result<impl Future<Output = ()> + Send + 'static> {
        #[cfg(unix)]
        let (mut interrupt, mut terminate) = {
            use tokio::signal::unix::{SignalKind, signal};
            (
                signal(SignalKind::interrupt())?,
                signal(SignalKind::terminate())?,
            )
        };

        Ok(async move {
            #[cfg(unix)]
            tokio::select! {
                _ = interrupt.recv() => {},
                _ = terminate.recv() => {},
            }
            #[cfg(not(unix))]
            let _ = tokio::signal::ctrl_c().await;

            tracing::info!("shutdown signal received, draining connections");
        })
    }

    /// `//host/x` → `/host/x`, so a trailing-slash redirect can never produce a
    /// protocol-relative `Location` pointing at another host.
    async fn collapse_leading_slashes(mut request: Request) -> Request {
        let uri = request.uri();
        if uri.path().starts_with("//") {
            let path = format!("/{}", uri.path().trim_start_matches('/'));
            let path_and_query = match uri.query() {
                Some(q) => format!("{path}?{q}"),
                None => path,
            };
            if let Ok(new) = Uri::builder().path_and_query(path_and_query).build() {
                *request.uri_mut() = new;
            }
        }
        request
    }
}
