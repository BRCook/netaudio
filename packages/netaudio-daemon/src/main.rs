use anyhow::{Context, Result};
use clap::Parser;
use netaudio_daemon::configuration::Configuration;
use netaudio_daemon::runtime::{self, Exit, RuntimeOptions};
use netaudio_daemon::updates::Updates;
use std::net::IpAddr;
use std::path::PathBuf;
use std::sync::Arc;
use tokio_util::sync::CancellationToken;
use tracing_subscriber::prelude::*;

#[derive(Parser)]
#[command(version, about = "NetAudio native daemon")]
struct Arguments {
    #[arg(long, env = "NETAUDIO_CONFIG")]
    config: Option<PathBuf>,
    #[arg(long, env = "NETAUDIO_PROFILE")]
    profile: Option<String>,
    #[arg(long, env = "NETAUDIO_DAEMON_PORT")]
    port: Option<u16>,
    /// Address for the plain HTTP API listener, such as 127.0.0.1 to keep the API
    /// loopback-only. Defaults to every interface without TLS, or loopback with TLS.
    #[arg(long, env = "NETAUDIO_LISTEN")]
    listen: Option<IpAddr>,
    /// Path for the API's Unix socket. Defaults to api.sock in the service's
    /// runtime directory, or in brcook-netaudio under XDG_RUNTIME_DIR.
    #[arg(long, env = "NETAUDIO_SOCKET")]
    socket: Option<PathBuf>,
    #[arg(long)]
    interface: Option<String>,
    #[arg(long)]
    capture: bool,
    #[arg(long)]
    dissect: bool,
}

fn main() -> Result<()> {
    let arguments = Arguments::parse();
    initialize_logging()?;
    let mut runtime = tokio::runtime::Builder::new_multi_thread();
    if std::env::var_os("TOKIO_WORKER_THREADS").is_none() {
        let available = std::thread::available_parallelism()
            .context("determine available async executor parallelism")?;
        runtime.worker_threads(available.get().min(4));
    }
    runtime
        .enable_all()
        .build()
        .context("initialize async executor")?
        .block_on(run(arguments))
}

async fn run(arguments: Arguments) -> Result<()> {
    let cancellation = CancellationToken::new();
    // The update check outlives restarts of the daemon's services.
    let updates = Updates::new(
        Configuration::load(arguments.config.as_deref(), arguments.profile.as_deref())?
            .check_updates_enabled()?,
    );
    tokio::spawn(Arc::clone(&updates).watch(cancellation.clone()));
    let options = RuntimeOptions {
        port: arguments.port,
        listen: arguments.listen,
        socket: arguments.socket,
        interface: arguments.interface,
        capture: arguments.capture,
        dissect: arguments.dissect,
        updates,
    };
    let shutdown = shutdown_signal();
    tokio::pin!(shutdown);

    loop {
        let configuration =
            Configuration::load(arguments.config.as_deref(), arguments.profile.as_deref())?;
        let daemon = runtime::run(configuration, options.clone(), cancellation.clone());
        tokio::pin!(daemon);

        let exit = tokio::select! {
            result = &mut daemon => result?,
            signal = &mut shutdown => {
                cancellation.cancel();
                let result = daemon.await;
                signal?;
                return result.map(|_| ());
            }
        };
        if exit == Exit::Stopped || cancellation.is_cancelled() {
            return Ok(());
        }
        tracing::info!("restarting the daemon's services");
    }
}

fn initialize_logging() -> Result<()> {
    let filter = tracing_subscriber::EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| tracing_subscriber::EnvFilter::new("info"));
    let subscriber = tracing_subscriber::registry().with(filter);

    #[cfg(target_os = "linux")]
    {
        if std::env::var_os("JOURNAL_STREAM").is_some() {
            subscriber
                .with(tracing_journald::layer().context("connect structured journal logging")?)
                .try_init()?;
            return Ok(());
        }
    }

    subscriber
        .with(tracing_subscriber::fmt::layer().with_writer(std::io::stderr))
        .try_init()?;
    Ok(())
}

async fn shutdown_signal() -> Result<()> {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let mut terminate = signal(SignalKind::terminate())?;
        tokio::select! {
            result = tokio::signal::ctrl_c() => result.context("receive interrupt signal"),
            result = terminate.recv() => result.context("termination signal stream closed"),
        }
    }

    #[cfg(not(unix))]
    tokio::signal::ctrl_c()
        .await
        .context("receive interrupt signal")
}
