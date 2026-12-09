use crate::configuration::{Configuration, DEFAULT_HTTP_PORT, http_address};
use crate::devices::{discovery, registry::DeviceRegistry};
use crate::http::{ApiError, ConnectionContext, inventory};
use crate::monitoring::multicast::MulticastReceiver;
use crate::network::NetworkMonitor;
use crate::preferences::Preferences;
use crate::state::ReadModel;
use crate::transport::{Listener, ListenerOptions, TlsIdentity, generated};
use anyhow::{Context, Result, ensure};
use axum::extract::{Extension, State};
use axum::middleware;
use axum::routing::{get, post};
use axum::{Json, Router};
use netaudio_core::protocol::{
    MULTICAST_GROUP_CONTROL_MONITORING, MULTICAST_GROUP_HEARTBEAT, NetaudioPort,
};
use serde_json::{Value, json};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Notify, mpsc};
use tokio::task::JoinSet;
use tokio_util::sync::CancellationToken;

const DISCOVERY_QUEUE_CAPACITY: usize = 128;
const MONITORING_QUEUE_CAPACITY: usize = 256;
const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(30);

#[derive(Clone, Default)]
pub struct RuntimeOptions {
    pub port: Option<u16>,
    pub listen: Option<IpAddr>,
    pub socket: Option<PathBuf>,
    pub interface: Option<String>,
    pub capture: bool,
    pub dissect: bool,
    pub updates: Arc<crate::updates::Updates>,
}

struct ServerState {
    information: Arc<Value>,
    cancellation: CancellationToken,
}

/// Why `run` returned.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exit {
    Stopped,
    /// The Dante interface or its address changed. Run again with a fresh
    /// configuration.
    Restart,
}

pub async fn run(
    configuration: Configuration,
    options: RuntimeOptions,
    cancellation: CancellationToken,
) -> Result<Exit> {
    let network = NetworkMonitor::new()?;
    let snapshots = network.subscribe();
    let initial_network = snapshots.borrow().clone();
    let preferences = Arc::new(Preferences::open(configuration.preferences_path()?)?);
    let interface = crate::interface::Choice::resolve(
        options.interface.as_deref(),
        &preferences,
        &configuration,
    )?;
    let lookup = interface.lookup(&initial_network)?;
    let port = options.port.map(Ok).unwrap_or_else(|| {
        configuration
            .daemon
            .get("port")
            .map_or(Ok(DEFAULT_HTTP_PORT), |port| {
                port.as_integer()
                    .and_then(|port| u16::try_from(port).ok())
                    .filter(|port| *port != 0)
                    .context("[daemon] port must be an integer from 1 through 65535")
            })
    })?;
    ensure!(port != 0, "daemon port must be nonzero");
    let listen = match options.listen {
        Some(address) => Some(address),
        None => configuration
            .daemon
            .get("listen")
            .map(|address| {
                address
                    .as_str()
                    .and_then(|address| address.parse::<IpAddr>().ok())
                    .context("[daemon] listen must be an IP address such as 127.0.0.1")
            })
            .transpose()?,
    };
    let tcp = configuration.tcp_enabled()?;
    let socket = configuration.socket_path(options.socket.as_deref())?;
    ensure!(
        tcp || socket.is_some(),
        "the daemon needs a socket or the TCP port: set socket, or tcp = true, under [daemon]"
    );
    #[cfg(not(unix))]
    ensure!(
        socket.is_none(),
        "Unix sockets are unavailable on this platform: remove the socket setting"
    );
    let local_address = match lookup {
        crate::interface::Lookup::All => None,
        crate::interface::Lookup::Address(address) => Some(address),
        crate::interface::Lookup::Missing => {
            let plain = if tcp {
                let encrypted = configuration.tls()?.is_some();
                Some(listen.map_or_else(
                    || http_address(port, encrypted),
                    |address| SocketAddr::new(address, port),
                ))
            } else {
                None
            };
            return wait_for_address(
                network,
                crate::interface::Control {
                    choice: interface,
                    lookup,
                    preferences,
                    network: snapshots,
                    restart: Arc::new(Notify::new()),
                },
                plain,
                socket,
                Arc::clone(&options.updates),
                cancellation,
            )
            .await;
        }
    };
    let settings = if tcp { configuration.tls()? } else { None };
    let identity = if let Some(settings) = &settings {
        ensure!(
            settings.port != port,
            "TLS port must differ from the HTTP port"
        );

        if settings.generated {
            generated::ensure(&settings.primary.certificate, &initial_network)?;
        }

        Some(TlsIdentity::open(
            settings.primary.clone(),
            settings.named.clone(),
        )?)
    } else {
        None
    };
    let configured_metering_port = std::env::var("NETAUDIO_METERING_PORT")
        .ok()
        .map(|port| port.parse::<u16>())
        .transpose()
        .context("NETAUDIO_METERING_PORT must be an integer port")?
        .unwrap_or(NetaudioPort::MulticastMetering as u16);
    let metering_port = preferences
        .snapshot()?
        .get("monitoring_port")
        .map(|value| {
            value
                .as_u64()
                .and_then(|value| u16::try_from(value).ok())
                .context("monitoring_port must be an integer port")
        })
        .transpose()?
        .unwrap_or(configured_metering_port);
    ensure!(
        metering_port >= 1024,
        "monitoring_port must be between 1024 and 65535"
    );
    let model = Arc::new(ReadModel::new()?);
    let capture = crate::capture::open(
        &configuration,
        options.capture,
        options.dissect,
        Arc::clone(&model),
    )
    .await?;
    let (wire_observer, capture_worker) = match capture {
        Some((observer, worker)) => (Some(observer), Some(worker)),
        None => (None, None),
    };
    let publication = crate::publication::Publisher::new(&configuration, Arc::clone(&model))?;
    let sap = crate::sap::Discovery::bind(
        crate::sap::Settings::from_environment()?,
        Arc::clone(&model),
        &initial_network,
        local_address,
    )?;
    let journal_limit = configuration
        .daemon
        .get("event_history_limit")
        .map(|value| {
            value
                .as_integer()
                .and_then(|value| usize::try_from(value).ok())
                .filter(|value| *value != 0)
                .context("daemon.event_history_limit must be a positive integer")
        })
        .transpose()?
        .unwrap_or(crate::monitoring::journal::model::DEFAULT_VIEW_LIMIT);
    let journal_retention = configuration
        .daemon
        .get("event_journal_retention")
        .map(|value| {
            value
                .as_integer()
                .and_then(|value| usize::try_from(value).ok())
                .filter(|value| *value != 0)
                .context("daemon.event_journal_retention must be a positive integer")
        })
        .transpose()?
        .unwrap_or(crate::monitoring::journal::model::DEFAULT_RETENTION)
        .max(journal_limit);
    let journal_maximum_bytes = configuration
        .daemon
        .get("event_journal_maximum_megabytes")
        .map(|value| {
            value
                .as_integer()
                .and_then(|value| u64::try_from(value).ok())
                .filter(|value| *value != 0)
                .context("daemon.event_journal_maximum_megabytes must be a positive integer")
        })
        .transpose()?
        .unwrap_or(crate::monitoring::journal::model::DEFAULT_MAXIMUM_MEGABYTES)
        .saturating_mul(1024 * 1024);
    let (journal, journal_worker) = crate::monitoring::journal::service::Journal::open(
        &configuration.event_journal_path()?,
        Arc::clone(&model),
        journal_limit,
        journal_retention,
        journal_maximum_bytes,
        crate::monitoring::journal::model::Thresholds::from_configuration(&configuration.daemon)?,
    )
    .await?;
    let devices = DeviceRegistry::new(Arc::clone(&model), local_address, Arc::clone(&journal));
    if let Some(observer) = &wire_observer {
        devices.configure_capture(observer.clone())?;
    }
    let shure = crate::shure::Registry::new(
        Arc::clone(&model),
        Arc::clone(&devices.metering.history),
        Arc::clone(&journal),
        configuration.shure_memory_path()?,
        configuration.path.clone(),
    );
    let (managed, managed_worker) = crate::managed::registry::Registry::open(
        &configuration,
        Arc::clone(&model),
        Arc::clone(&journal),
    )
    .await?;
    devices.configure_locking(crate::devices::locking::Settings::load(&configuration)?)?;
    devices.configure_managed(Arc::clone(&managed))?;
    let journal_observations = model.subscribe_device_observations()?;
    // Recording meter levels to disk writes every channel of every device each
    // second. The web UI's Settings page turns it on or off; this is the
    // default until it has been set there.
    let level_history_enabled = configuration
        .daemon
        .get("level_history")
        .map(|value| {
            value
                .as_bool()
                .context("daemon.level_history must be true or false")
        })
        .transpose()?
        .unwrap_or(false);
    let history_store = crate::monitoring::level_history::store::HistoryStore::open(
        &configuration.level_history_path()?,
        Arc::clone(&devices.metering.history),
    )
    .await?;
    let information = Arc::new(json!({
        "hostname": hostname::get()?.to_str().context("hostname is not UTF-8")?.trim_end_matches(".local"),
        "product": "netaudio",
        "version": env!("CARGO_PKG_VERSION"),
        "release": crate::updates::RELEASE,
        "implementation": "rust",
        "build_id": env!("NETAUDIO_BUILD_ID"),
        "public_api": crate::http::versioning::descriptor(),
        "started_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
    }));
    let assets = crate::http::web::WebAssets::open(configuration.web_assets_path()?)?;
    let lifetime = cancellation.child_token();
    let _cancel_on_drop = lifetime.clone().drop_guard();
    let meter_streams = crate::monitoring::metering_streams::MeteringStreams::new(
        Arc::clone(&devices),
        Arc::clone(&model),
        metering_port,
        lifetime.clone(),
    );
    let (monitoring_settings, monitoring_worker) = crate::monitoring::settings::Settings::bind(
        (metering_port, configured_metering_port),
        Arc::clone(&preferences),
        Arc::clone(&meter_streams),
        Arc::clone(&model),
        snapshots.clone(),
        local_address,
        wire_observer.clone(),
        level_history_enabled,
    )?;
    let level_history_switch = monitoring_settings.level_history();
    let presets = Arc::new(crate::presets::Service::new(
        configuration.preset_directory()?,
    ));
    let state = Arc::new(ServerState {
        information,
        cancellation: cancellation.clone(),
    });
    let restart = Arc::new(Notify::new());
    let interface_changed =
        crate::interface::address_changed(snapshots.clone(), interface.clone(), lookup);
    tokio::pin!(interface_changed);
    let interface_control = Arc::new(crate::interface::Control {
        choice: interface,
        lookup,
        preferences: Arc::clone(&preferences),
        network: snapshots.clone(),
        restart: Arc::clone(&restart),
    });
    let sessions = Arc::new(crate::managed::sessions::Sessions::default());
    let router = inventory::router(Arc::clone(&model))
        .merge(crate::http::shure::router(Arc::clone(&shure)))
        .merge(crate::http::managed::router(
            Arc::clone(&managed),
            Arc::clone(&model),
            Arc::clone(&sessions),
        ))
        .merge(crate::http::documentation::router()?)
        .merge(crate::http::presets::router(
            presets,
            Arc::clone(&model),
            Arc::clone(&devices),
        ))
        .merge(crate::http::settings::router(monitoring_settings))
        .merge(crate::interface::router(interface_control))
        .merge(crate::updates::router(Arc::clone(&options.updates)))
        .merge(crate::http::external_flows::router(
            Arc::clone(&model),
            sap.diagnostics(),
        ))
        .merge(crate::http::devices::router(
            Arc::clone(&devices),
            Arc::clone(&model),
            Arc::clone(&meter_streams),
        ))
        .merge(crate::http::journal::router(
            Arc::clone(&journal),
            Arc::clone(&devices),
        ));
    let router = router
        .merge(
            Router::new()
                .route("/server-info", get(server_info))
                .route("/shutdown", post(shutdown))
                .with_state(state),
        )
        .fallback(|| async { ApiError::not_found("not found") })
        .layer(middleware::from_fn(crate::http::versioning::select))
        .layer(middleware::from_fn_with_state(
            assets,
            crate::http::web::serve,
        ))
        .layer(middleware::from_fn_with_state(
            sessions,
            crate::http::caller::identify,
        ))
        .layer(middleware::from_fn(crate::http::origin::protect));
    let plain = if tcp {
        Some(
            Listener::bind(
                listen.map_or_else(
                    || http_address(port, identity.is_some()),
                    |address| SocketAddr::new(address, port),
                ),
                None,
                ListenerOptions::default(),
            )
            .await?,
        )
    } else {
        None
    };
    #[cfg(unix)]
    let local = socket
        .as_deref()
        .map(|path| Listener::bind_unix(path, ListenerOptions::default()))
        .transpose()?;
    #[cfg(not(unix))]
    let local: Option<Listener> = None;
    let encrypted = match (&settings, &identity) {
        (Some(settings), Some(identity)) => Some(
            Listener::bind(
                SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), settings.port),
                Some(identity.acceptor()),
                ListenerOptions::default(),
            )
            .await?,
        ),
        _ => None,
    };
    let interfaces = initial_network
        .ipv4_interface_indices(local_address)?
        .into_iter()
        .collect::<Vec<_>>();
    let monitoring = MulticastReceiver::bind(
        MULTICAST_GROUP_CONTROL_MONITORING.parse()?,
        NetaudioPort::Info as u16,
        &interfaces,
    )?
    .observe(wire_observer.clone());
    let (discovered, discovery_events) = mpsc::channel(DISCOVERY_QUEUE_CAPACITY);
    let (packets, observations) = mpsc::channel(MONITORING_QUEUE_CAPACITY);
    let heartbeats = MulticastReceiver::bind(
        MULTICAST_GROUP_HEARTBEAT.parse()?,
        NetaudioPort::Heartbeat as u16,
        &interfaces,
    )?
    .observe(wire_observer);
    let (heartbeat_packets, heartbeat_observations) = mpsc::channel(MONITORING_QUEUE_CAPACITY);
    let (meter_packets, meter_observations) = mpsc::channel(MONITORING_QUEUE_CAPACITY);
    let mut tasks = JoinSet::new();
    let mut journal_worker = tokio::task::spawn_blocking(move || journal_worker.run());
    let mut journal_finished = false;
    tasks.spawn(Arc::clone(&journal).observe(Arc::clone(&model), journal_observations));
    tasks.spawn(managed_worker.run(lifetime.clone()));
    if let Some(worker) = capture_worker {
        tasks.spawn(worker.run(lifetime.clone()));
    }
    if let Some(publication) = publication {
        tasks.spawn(publication.run(lifetime.clone()));
    }
    if std::env::var("NETAUDIO_DBUS")
        .is_ok_and(|value| matches!(value.to_ascii_lowercase().as_str(), "1" | "true" | "yes"))
    {
        #[cfg(unix)]
        tasks.spawn(crate::publication::bus::run(
            Arc::clone(&model),
            lifetime.clone(),
        ));
        #[cfg(not(unix))]
        anyhow::bail!("D-Bus publication is unavailable on this platform");
    }
    tasks.spawn(
        Arc::clone(&managed).monitor_signals(Arc::clone(&devices.metering), lifetime.clone()),
    );
    tasks.spawn(Arc::clone(&devices.metering).run(lifetime.clone()));
    tasks.spawn(Arc::clone(&history_store).run(
        Arc::clone(&devices.metering.history),
        Arc::clone(&level_history_switch),
        lifetime.clone(),
    ));
    tasks.spawn(meter_streams.run());
    tasks.spawn(network.run(lifetime.clone()));
    let (shure_initialized, shure_ready) = tokio::sync::oneshot::channel();
    tasks.spawn(shure.run(lifetime.clone(), shure_initialized));
    tasks.spawn(sap.run(snapshots.clone(), local_address, lifetime.clone()));
    tasks.spawn(discovery::run(
        local_address,
        discovered,
        lifetime.clone(),
        snapshots.clone(),
    ));
    tasks.spawn(Arc::clone(&devices).run(discovery_events));
    tasks.spawn(Arc::clone(&devices).monitor(
        observations,
        heartbeat_observations,
        meter_observations,
    ));
    tasks.spawn(monitoring_worker.run(meter_packets, lifetime.clone()));
    tasks.spawn(monitoring.run(packets, lifetime.clone(), snapshots.clone(), local_address));
    tasks.spawn(heartbeats.run(
        heartbeat_packets,
        lifetime.clone(),
        snapshots.clone(),
        local_address,
    ));
    if let Some(local) = local {
        tracing::info!(path = %local.describe()?, "native HTTP socket ready");
        tasks.spawn(local.serve(router.clone(), lifetime.clone()));
    }

    if let Some(plain) = plain {
        tracing::info!(address = %plain.describe()?, "native HTTP listener ready");
        tasks.spawn(plain.serve(router.clone(), lifetime.clone()));
    }

    if let Some(encrypted) = encrypted {
        tracing::info!(address = %encrypted.describe()?, "native HTTPS listener ready");
        tasks.spawn(encrypted.serve(router, lifetime.clone()));
    }

    if let Some(settings) = settings
        && settings.generated
    {
        tasks.spawn(generated::maintain(
            settings.primary.certificate,
            snapshots,
            lifetime.clone(),
        ));
    }

    let initialization = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        shure_ready
            .await
            .context("Wireless initialization ended without a result")?
            .map_err(|error| anyhow::anyhow!("Wireless initialization failed: {error}"))?;
        notify_ready()
    })
    .await
    .context("Daemon initialization exceeded its deadline")
    .and_then(|result| result);
    let outcome = match initialization {
        Err(error) => Err(error),
        Ok(()) => {
            tokio::select! {
                biased;
                _ = cancellation.cancelled() => Ok(Exit::Stopped),
                _ = restart.notified() => Ok(Exit::Restart),
                _ = &mut interface_changed => {
                    tracing::info!("the Dante interface's address changed; restarting the daemon's services");
                    Ok(Exit::Restart)
                }
                completed = &mut journal_worker => {
                    journal_finished = true;
                    match completed {
                        Ok(Err(error)) => Err(error.context("event journal worker failed")),
                        Err(error) => Err(error.into()),
                        Ok(Ok(())) => Err(anyhow::anyhow!("event journal worker stopped unexpectedly")),
                    }
                }
                completed = tasks.join_next() => {
                    match completed {
                        Some(Ok(Err(error))) => Err(error.context("daemon component failed")),
                        Some(Err(error)) => Err(error.into()),
                        _ => Err(anyhow::anyhow!("daemon component stopped unexpectedly")),
                    }
                }
            }
        }
    };
    lifetime.cancel();
    if !matches!(outcome, Ok(Exit::Restart)) {
        notify_stopping();
    }
    let cleanup = tokio::time::timeout(SHUTDOWN_DEADLINE, async {
        devices.stop().await;
        model.close()?;

        while let Some(result) = tasks.join_next().await {
            match result {
                Ok(Err(error)) => tracing::debug!(%error, "component ended during shutdown"),
                Err(error) => tracing::error!(%error, "component task failed during shutdown"),
                Ok(Ok(())) => {}
            }
        }

        if level_history_switch.load(std::sync::atomic::Ordering::Acquire) {
            history_store
                .flush(Arc::clone(&devices.metering.history))
                .await?;
        }
        if !journal_finished {
            journal.stop().await?;
            (&mut journal_worker).await??;
        }
        Ok::<(), anyhow::Error>(())
    })
    .await;
    drop(identity);
    cleanup.context("daemon shutdown exceeded its deadline")??;
    outcome
}

/// Serves the interface setting, the update check, the server information
/// and shutdown while the Dante interface has no IPv4 address. Other requests
/// get HTTP 503.
/// Returns `Exit::Restart` once the interface has an address, or when the
/// interface setting changes.
async fn wait_for_address(
    network: NetworkMonitor,
    control: crate::interface::Control,
    plain: Option<SocketAddr>,
    socket: Option<PathBuf>,
    updates: Arc<crate::updates::Updates>,
    cancellation: CancellationToken,
) -> Result<Exit> {
    let name = control.choice.name.clone().unwrap_or_default();
    tracing::warn!(interface = %name, "the Dante interface has no IPv4 address; waiting for one");
    let lifetime = cancellation.child_token();
    let _cancel_on_drop = lifetime.clone().drop_guard();
    let information = Arc::new(json!({
        "hostname": hostname::get()?.to_str().context("hostname is not UTF-8")?.trim_end_matches(".local"),
        "product": "netaudio",
        "version": env!("CARGO_PKG_VERSION"),
        "release": crate::updates::RELEASE,
        "implementation": "rust",
        "build_id": env!("NETAUDIO_BUILD_ID"),
        "public_api": crate::http::versioning::descriptor(),
        "started_at": chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true),
        "state": "waiting_for_address",
    }));
    let restart = Arc::clone(&control.restart);
    let appeared = crate::interface::address_changed(
        control.network.clone(),
        control.choice.clone(),
        crate::interface::Lookup::Missing,
    );
    let message = format!("netaudio is waiting for an IPv4 address on {name}");
    let router = crate::interface::router(Arc::new(control))
        .merge(crate::updates::router(updates))
        .merge(
            Router::new()
                .route("/server-info", get(server_info))
                .route("/shutdown", post(shutdown))
                .with_state(Arc::new(ServerState {
                    information,
                    cancellation: cancellation.clone(),
                })),
        )
        .fallback(move || {
            let message = message.clone();
            async move { ApiError::unavailable(message) }
        })
        .layer(middleware::from_fn(crate::http::versioning::select))
        .layer(middleware::from_fn(crate::http::origin::protect));

    let mut tasks = JoinSet::new();
    tasks.spawn(network.run(lifetime.clone()));
    #[cfg(unix)]
    if let Some(path) = socket.as_deref() {
        let listener = Listener::bind_unix(path, ListenerOptions::default())?;
        tracing::info!(path = %listener.describe()?, "native HTTP socket ready");
        tasks.spawn(listener.serve(router.clone(), lifetime.clone()));
    }
    #[cfg(not(unix))]
    let _ = socket;
    if let Some(address) = plain {
        let listener = Listener::bind(address, None, ListenerOptions::default()).await?;
        tracing::info!(address = %listener.describe()?, "native HTTP listener ready");
        tasks.spawn(listener.serve(router, lifetime.clone()));
    }
    notify_waiting(&name);

    let outcome = tokio::select! {
        biased;
        _ = cancellation.cancelled() => Ok(Exit::Stopped),
        _ = restart.notified() => Ok(Exit::Restart),
        _ = appeared => {
            tracing::info!(interface = %name, "the Dante interface has an IPv4 address; starting");
            Ok(Exit::Restart)
        }
        completed = tasks.join_next() => match completed {
            Some(Ok(Err(error))) => Err(error.context("daemon component failed")),
            Some(Err(error)) => Err(error.into()),
            _ => Err(anyhow::anyhow!("daemon component stopped unexpectedly")),
        },
    };
    lifetime.cancel();
    if !matches!(outcome, Ok(Exit::Restart)) {
        notify_stopping();
    }
    while let Some(result) = tasks.join_next().await {
        if let Ok(Err(error)) = result {
            tracing::debug!(%error, "component ended during shutdown");
        }
    }
    outcome
}

async fn server_info(State(state): State<Arc<ServerState>>) -> axum::response::Response {
    inventory::json_value(Arc::clone(&state.information))
}

async fn shutdown(
    State(state): State<Arc<ServerState>>,
    Extension(connection): Extension<ConnectionContext>,
) -> Result<Json<Value>, ApiError> {
    // A socket client may stop the daemon only as the daemon's own user or
    // root. Other members of the socket's group share the daemon.
    #[cfg(unix)]
    let permitted = connection
        .unix
        .as_ref()
        .is_none_or(|peer| peer.uid == 0 || peer.uid == nix::unistd::Uid::effective().as_raw());
    #[cfg(not(unix))]
    let permitted = true;
    if !permitted || !connection.peer.ip().is_loopback() {
        return Err(ApiError {
            status: axum::http::StatusCode::FORBIDDEN,
            message: "forbidden".to_owned(),
        });
    }

    state.cancellation.cancel();
    Ok(Json(json!({"success": true})))
}

fn notify_ready() -> Result<()> {
    #[cfg(target_os = "linux")]
    sd_notify::notify(&[
        sd_notify::NotifyState::Ready,
        sd_notify::NotifyState::Status("Serving native device discovery and HTTP requests"),
    ])?;

    Ok(())
}

fn notify_waiting(interface: &str) {
    #[cfg(target_os = "linux")]
    if let Err(error) = sd_notify::notify(&[
        sd_notify::NotifyState::Ready,
        sd_notify::NotifyState::Status(&format!("Waiting for an IPv4 address on {interface}")),
    ]) {
        tracing::warn!(%error, "could not notify service manager");
    }
    #[cfg(not(target_os = "linux"))]
    let _ = interface;
}

fn notify_stopping() {
    #[cfg(target_os = "linux")]
    if let Err(error) = sd_notify::notify(&[sd_notify::NotifyState::Stopping]) {
        tracing::warn!(%error, "could not notify service manager of shutdown");
    }
}
