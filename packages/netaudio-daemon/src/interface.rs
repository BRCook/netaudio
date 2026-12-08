//! The Dante interface: the network interface netaudio uses to find and
//! control Dante devices.
//!
//! In order, the choice comes from the `--interface` option, the `interface`
//! preference that `PUT /dante-interface` sets, or `interface` under `[daemon]`.
//! Without any of them, netaudio uses every interface. A change through the
//! API restarts the daemon's services in the same process.

use crate::configuration::Configuration;
use crate::http::{ApiError, RequestBody};
use crate::network::NetworkSnapshot;
use crate::preferences::Preferences;
use anyhow::{Result, bail};
use axum::Router;
use axum::extract::State;
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::get;
use serde_json::{Value, json};
use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr};
use std::sync::Arc;
use std::time::Duration;
use tokio::sync::{Notify, watch};

const PREFERENCE: &str = "interface";
/// Time for the API's answer to reach the client before the services restart.
const RESTART_DELAY: Duration = Duration::from_millis(250);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    Argument,
    Preference,
    Configuration,
    Default,
}

impl Source {
    fn label(self) -> &'static str {
        match self {
            Self::Argument => "argument",
            Self::Preference => "preference",
            Self::Configuration => "configuration",
            Self::Default => "default",
        }
    }
}

#[derive(Clone, Debug)]
pub struct Choice {
    /// An interface name, or an IPv4 address on one. `None` means every
    /// interface.
    pub name: Option<String>,
    pub source: Source,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lookup {
    All,
    Address(Ipv4Addr),
    Missing,
}

impl Choice {
    pub fn resolve(
        argument: Option<&str>,
        preferences: &Preferences,
        configuration: &Configuration,
    ) -> Result<Self> {
        if let Some(name) = argument.filter(|name| !name.is_empty()) {
            return Ok(Self::named(name, Source::Argument));
        }
        match preferences.snapshot()?.get(PREFERENCE) {
            Some(Value::String(name)) if !name.is_empty() => {
                return Ok(Self::named(name, Source::Preference));
            }
            Some(Value::Null) | None => {}
            Some(_) => bail!("the interface preference must be an interface name"),
        }
        match configuration.daemon.get(PREFERENCE) {
            Some(toml::Value::String(name)) if !name.is_empty() => {
                Ok(Self::named(name, Source::Configuration))
            }
            None => Ok(Self {
                name: None,
                source: Source::Default,
            }),
            Some(_) => bail!("[daemon] interface must be an interface name"),
        }
    }

    fn named(name: &str, source: Source) -> Self {
        Self {
            name: Some(name.to_owned()),
            source,
        }
    }

    /// The chosen interface's IPv4 address in `network`.
    pub fn lookup(&self, network: &NetworkSnapshot) -> Result<Lookup> {
        let Some(selected) = self.name.as_deref() else {
            return Ok(Lookup::All);
        };
        let matches = network
            .interfaces
            .iter()
            .filter(|interface| {
                interface.name == selected || interface.network.addr().to_string() == selected
            })
            .filter_map(|interface| match interface.network.addr() {
                IpAddr::V4(address) => Some(address),
                IpAddr::V6(_) => None,
            })
            .collect::<BTreeSet<_>>();

        match matches.len() {
            0 => Ok(Lookup::Missing),
            1 => Ok(matches
                .first()
                .copied()
                .map_or(Lookup::Missing, Lookup::Address)),
            _ => {
                bail!("interface {selected} has several IPv4 addresses; select one by its address")
            }
        }
    }
}

/// Resolves when the chosen interface's address differs from `current`:
/// it changed, appeared or went away.
pub async fn address_changed(
    mut network: watch::Receiver<NetworkSnapshot>,
    choice: Choice,
    current: Lookup,
) {
    if choice.name.is_none() {
        return std::future::pending().await;
    }
    loop {
        if network.changed().await.is_err() {
            return std::future::pending().await;
        }
        let lookup = choice.lookup(&network.borrow_and_update());
        match lookup {
            Ok(lookup) if lookup != current => return,
            Ok(_) => {}
            Err(error) => tracing::warn!(%error, "keeping the current Dante interface address"),
        }
    }
}

/// The names of the network interfaces, without loopback.
fn interface_names(network: &NetworkSnapshot) -> BTreeSet<String> {
    let mut names = network
        .interfaces
        .iter()
        .map(|interface| interface.name.clone())
        .collect::<BTreeSet<_>>();
    if let Ok(entries) = std::fs::read_dir("/sys/class/net") {
        names.extend(
            entries
                .filter_map(|entry| entry.ok())
                .filter_map(|entry| entry.file_name().into_string().ok()),
        );
    }
    names.remove("lo");
    names
}

pub struct Control {
    pub choice: Choice,
    pub lookup: Lookup,
    pub preferences: Arc<Preferences>,
    pub network: watch::Receiver<NetworkSnapshot>,
    pub restart: Arc<Notify>,
}

pub fn router(control: Arc<Control>) -> Router {
    Router::new()
        .route("/dante-interface", get(read).put(change))
        .with_state(control)
}

fn describe(control: &Control) -> Value {
    let network = control.network.borrow().clone();
    let interfaces = interface_names(&network)
        .into_iter()
        .map(|name| {
            let addresses = network
                .interfaces
                .iter()
                .filter(|interface| interface.name == name)
                .filter_map(|interface| match interface.network.addr() {
                    IpAddr::V4(address) => Some(address.to_string()),
                    IpAddr::V6(_) => None,
                })
                .collect::<Vec<_>>();
            json!({"name": name, "addresses": addresses})
        })
        .collect::<Vec<_>>();
    let (address, state) = match control.lookup {
        Lookup::All => (Value::Null, "all_interfaces"),
        Lookup::Address(address) => (json!(address.to_string()), "watching"),
        Lookup::Missing => (Value::Null, "waiting_for_address"),
    };
    json!({
        "name": control.choice.name,
        "source": control.choice.source.label(),
        "address": address,
        "state": state,
        "changeable": control.choice.source != Source::Argument,
        "interfaces": interfaces,
    })
}

async fn read(State(control): State<Arc<Control>>) -> Response {
    crate::http::inventory::json_value(Arc::new(describe(&control)))
}

async fn change(
    State(control): State<Arc<Control>>,
    RequestBody(body): RequestBody,
) -> Result<Response, ApiError> {
    if control.choice.source == Source::Argument {
        return Err(ApiError {
            status: StatusCode::CONFLICT,
            message: "the interface is set by the --interface option; change it there".to_owned(),
        });
    }
    let request: Value = serde_json::from_slice(&body)
        .map_err(|error| ApiError::invalid(format!("invalid json: {error}")))?;
    let name = match request.get("name") {
        Some(Value::String(name)) if !name.is_empty() => Some(name.clone()),
        Some(Value::Null) => None,
        _ => {
            return Err(ApiError::invalid(
                "name must be an interface name, or null to use the configured interface",
            ));
        }
    };
    if let Some(name) = &name {
        let network = control.network.borrow().clone();
        if !interface_names(&network).contains(name) {
            return Err(ApiError::not_found(format!(
                "no network interface named {name}"
            )));
        }
        Choice::named(name, Source::Preference)
            .lookup(&network)
            .map_err(|error| ApiError {
                status: StatusCode::CONFLICT,
                message: error.to_string(),
            })?;
    }

    control.preferences.update(|preferences| {
        match &name {
            Some(name) => preferences.insert(PREFERENCE.to_owned(), json!(name)),
            None => preferences.remove(PREFERENCE),
        };
        Ok(())
    })?;
    tracing::info!(interface = ?name, "Dante interface changed; restarting the daemon's services");
    let restart = Arc::clone(&control.restart);
    tokio::spawn(async move {
        tokio::time::sleep(RESTART_DELAY).await;
        restart.notify_one();
    });

    Ok((
        StatusCode::ACCEPTED,
        axum::Json(json!({"name": name, "restarting": true})),
    )
        .into_response())
}
