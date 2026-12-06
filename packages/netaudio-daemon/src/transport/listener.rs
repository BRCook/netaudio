use crate::http::ConnectionContext;
use anyhow::{Context, Result};
use axum::{Extension, Router};
use hyper_util::rt::{TokioExecutor, TokioIo, TokioTimer};
use hyper_util::server::conn::auto::Builder;
use hyper_util::service::TowerToHyperService;
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncWrite};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Semaphore;
use tokio::task::JoinSet;
use tokio_rustls::TlsAcceptor;
use tokio_util::sync::CancellationToken;

const HEADER_DEADLINE: Duration = Duration::from_secs(5);
const HANDSHAKE_DEADLINE: Duration = Duration::from_secs(10);
const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(10);
const DEFAULT_MAXIMUM_CONNECTIONS: usize = 1_024;

#[derive(Clone)]
pub struct ListenerOptions {
    pub trusted_proxies: Arc<[IpAddr]>,
    pub maximum_connections: usize,
}

impl Default for ListenerOptions {
    fn default() -> Self {
        Self {
            trusted_proxies: Arc::from([]),
            maximum_connections: DEFAULT_MAXIMUM_CONNECTIONS,
        }
    }
}

pub struct Listener {
    socket: Socket,
    encrypted: Option<TlsAcceptor>,
    options: ListenerOptions,
}

enum Socket {
    Tcp(TcpListener),
    #[cfg(unix)]
    Unix(super::unix::UnixSocket),
}

enum Connection {
    Tcp(TcpStream),
    #[cfg(unix)]
    Unix(tokio::net::UnixStream),
}

impl Listener {
    pub async fn bind(
        address: SocketAddr,
        encrypted: Option<TlsAcceptor>,
        options: ListenerOptions,
    ) -> Result<Self> {
        anyhow::ensure!(
            options.maximum_connections > 0,
            "maximum connections must be positive"
        );
        let socket = TcpListener::bind(address)
            .await
            .with_context(|| format!("bind HTTP listener at {address}"))?;

        Ok(Self {
            socket: Socket::Tcp(socket),
            encrypted,
            options,
        })
    }

    /// Listens on a Unix socket at `path`, readable and writable by the
    /// daemon's user and group.
    #[cfg(unix)]
    pub fn bind_unix(path: &std::path::Path, options: ListenerOptions) -> Result<Self> {
        anyhow::ensure!(
            options.maximum_connections > 0,
            "maximum connections must be positive"
        );
        Ok(Self {
            socket: Socket::Unix(super::unix::UnixSocket::bind(path)?),
            encrypted: None,
            options,
        })
    }

    /// The listener's address, for the log.
    pub fn describe(&self) -> Result<String> {
        match &self.socket {
            Socket::Tcp(socket) => Ok(socket
                .local_addr()
                .context("read HTTP listener address")?
                .to_string()),
            #[cfg(unix)]
            Socket::Unix(socket) => Ok(socket.path().display().to_string()),
        }
    }

    fn port(&self) -> Result<u16> {
        match &self.socket {
            Socket::Tcp(socket) => Ok(socket
                .local_addr()
                .context("read HTTP listener address")?
                .port()),
            #[cfg(unix)]
            Socket::Unix(_) => Ok(0),
        }
    }

    async fn accept(&self) -> std::io::Result<(Connection, ConnectionContext)> {
        let context =
            |peer: SocketAddr, unix: Option<Arc<crate::http::UnixPeer>>| ConnectionContext {
                peer,
                encrypted: self.encrypted.is_some(),
                listener_port: 0,
                trusted_proxies: Arc::clone(&self.options.trusted_proxies),
                unix,
            };
        match &self.socket {
            Socket::Tcp(socket) => {
                let (connection, peer) = socket.accept().await?;
                connection.set_nodelay(true)?;
                Ok((Connection::Tcp(connection), context(peer, None)))
            }
            #[cfg(unix)]
            Socket::Unix(socket) => {
                let (connection, peer) = socket.accept().await?;
                Ok((
                    Connection::Unix(connection),
                    context(
                        SocketAddr::new(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST), 0),
                        Some(Arc::new(peer)),
                    ),
                ))
            }
        }
    }

    pub async fn serve(self, router: Router, shutdown: CancellationToken) -> Result<()> {
        let port = self.port()?;
        let connections = Arc::new(Semaphore::new(self.options.maximum_connections));
        let mut tasks = JoinSet::new();
        let lifetime = shutdown.child_token();
        let _cancel_on_drop = lifetime.clone().drop_guard();
        let outcome = loop {
            tokio::select! {
                biased;

                _ = lifetime.cancelled() => break Ok(()),
                completed = tasks.join_next(), if !tasks.is_empty() => {
                    if let Some(Err(error)) = completed {
                        break Err(anyhow::anyhow!("HTTP connection task failed: {error}"));
                    }
                }
                accepted = self.accept() => {
                    let (socket, mut context) = match accepted {
                        Ok(accepted) => accepted,
                        Err(error) => break Err(error).context("accept HTTP connection"),
                    };
                    let peer = context.peer;
                    let permit = match Arc::clone(&connections).try_acquire_owned() {
                        Ok(permit) => permit,
                        Err(_) => {
                            tracing::warn!(%peer, "HTTP connection limit reached");
                            continue;
                        }
                    };

                    context.listener_port = port;
                    let router = router.clone();
                    let encrypted = self.encrypted.clone();
                    let shutdown = lifetime.clone();
                    tasks.spawn(async move {
                        let _permit = permit;

                        match (socket, encrypted) {
                            (Connection::Tcp(socket), Some(encrypted)) => {
                                let handshake = tokio::select! {
                                    _ = shutdown.cancelled() => return,
                                    result = tokio::time::timeout(HANDSHAKE_DEADLINE, encrypted.accept(socket)) => result,
                                };

                                match handshake {
                                    Ok(Ok(socket)) => serve_connection(socket, router, context, shutdown).await,
                                    Ok(Err(error)) => tracing::debug!(%peer, %error, "TLS handshake failed"),
                                    Err(_) => tracing::debug!(%peer, "TLS handshake deadline exceeded"),
                                }
                            }
                            (Connection::Tcp(socket), None) => {
                                serve_connection(socket, router, context, shutdown).await;
                            }
                            #[cfg(unix)]
                            (Connection::Unix(socket), _) => {
                                serve_connection(socket, router, context, shutdown).await;
                            }
                        }
                    });
                }
            }
        };

        drop(self.socket);
        lifetime.cancel();

        if tokio::time::timeout(SHUTDOWN_DEADLINE, async {
            while let Some(result) = tasks.join_next().await {
                if let Err(error) = result {
                    tracing::error!(%error, "HTTP connection failed during shutdown");
                }
            }
        })
        .await
        .is_err()
        {
            tracing::warn!("HTTP shutdown deadline exceeded; closing remaining connections");
            tasks.shutdown().await;
        }

        outcome
    }
}

async fn serve_connection<Socket>(
    socket: Socket,
    router: Router,
    context: ConnectionContext,
    shutdown: CancellationToken,
) where
    Socket: AsyncRead + AsyncWrite + Unpin + Send + 'static,
{
    let mut builder = Builder::new(TokioExecutor::new());
    builder
        .http1()
        .timer(TokioTimer::new())
        .header_read_timeout(HEADER_DEADLINE);
    let service = tower::ServiceBuilder::new()
        .layer(Extension(context))
        .service(router);
    let connection =
        builder.serve_connection(TokioIo::new(socket), TowerToHyperService::new(service));
    tokio::pin!(connection);

    let result = tokio::select! {
        result = &mut connection => result,
        _ = shutdown.cancelled() => {
            connection.as_mut().graceful_shutdown();
            connection.await
        }
    };

    if let Err(error) = result {
        tracing::debug!(%error, "HTTP connection ended");
    }
}
