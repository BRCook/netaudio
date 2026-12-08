use crate::network::NetworkSnapshot;
use anyhow::{Context, Result, bail};
use futures_util::stream::{BoxStream, SelectAll};
use futures_util::{StreamExt, stream};
use mdns_sd::{DaemonEvent, DaemonStatus, IfKind, ResolvedService, ServiceDaemon, ServiceEvent};
use netaudio_core::protocol::{SERVICE_ARC, SERVICE_CMC, SERVICE_DBC};
use serde::Serialize;
use std::collections::BTreeMap;
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;
use tokio::sync::{mpsc, watch};
use tokio_util::sync::CancellationToken;

/// The mDNS service types the daemon browses. Channel and video services are
/// left out: a standing browser re-queries every channel of every device each
/// time its record's TTL runs low, and the daemon reads channels over ARC.
const SERVICE_TYPES: [&str; 3] = [SERVICE_ARC, SERVICE_CMC, SERVICE_DBC];
const SHUTDOWN_DEADLINE: Duration = Duration::from_secs(5);

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct DiscoveredService {
    pub ipv4: Ipv4Addr,
    pub name: String,
    pub port: u16,
    pub properties: BTreeMap<String, Option<String>>,
    pub server_name: String,
    #[serde(rename = "type")]
    pub service_type: String,
}

impl DiscoveredService {
    pub fn device_key(&self) -> Result<String> {
        let suffix = format!(".{}", self.service_type);

        if !self.name.to_lowercase().ends_with(&suffix.to_lowercase()) {
            bail!("service name does not end in its service type");
        }

        Ok(format!(
            "{}.local.",
            &self.name[..self.name.len() - suffix.len()]
        ))
    }

    pub fn property(&self, key: &str) -> Option<&str> {
        self.properties.get(key).and_then(Option::as_deref)
    }

    fn resolved(
        service_type: &str,
        service: &ResolvedService,
        networks: &[if_watch::IpNet],
    ) -> Result<Self> {
        let ipv4 = service
            .get_addresses_v4()
            .into_iter()
            .filter(|address| {
                !address.is_unspecified() && !address.is_multicast() && !address.is_broadcast()
            })
            .min_by_key(|address| {
                let prefix = networks
                    .iter()
                    .filter(|network| network.contains(&IpAddr::V4(*address)))
                    .map(if_watch::IpNet::prefix_len)
                    .max();
                let secondary = address.octets()[..2] == [172, 31];
                (
                    prefix.is_none(),
                    secondary,
                    std::cmp::Reverse(prefix),
                    address.is_link_local(),
                    *address,
                )
            })
            .context("resolved service has no usable IPv4 address")?;
        let properties = service
            .get_properties()
            .iter()
            .map(|property| {
                let value = property
                    .val()
                    .map(|value| std::str::from_utf8(value).map(str::to_owned))
                    .transpose()
                    .with_context(|| format!("service property {} is not UTF-8", property.key()))?;
                Ok((property.key().to_owned(), value))
            })
            .collect::<Result<_>>()?;

        Ok(Self {
            ipv4,
            name: service.get_fullname().to_owned(),
            port: service.get_port(),
            properties,
            server_name: service.get_hostname().to_owned(),
            service_type: service_type.to_owned(),
        })
    }
}

#[derive(Debug)]
pub enum DiscoveryEvent {
    Resolved(DiscoveredService),
    Removed { service_type: String, name: String },
    NetworkChanged,
}

struct Browser {
    daemon: ServiceDaemon,
    streams: SelectAll<BoxStream<'static, Result<(&'static str, ServiceEvent)>>>,
}

impl Browser {
    fn start(address: Option<Ipv4Addr>) -> Result<Self> {
        let daemon = ServiceDaemon::new().context("start multicast discovery")?;
        let configured = (|| -> Result<_> {
            daemon.set_ip_check_interval(0)?;

            if let Some(address) = address {
                daemon.disable_interface(IfKind::All)?;
                daemon.enable_interface(IfKind::Addr(IpAddr::V4(address)))?;
            } else {
                daemon.disable_interface(IfKind::IPv6)?;
            }

            let mut streams = SelectAll::new();

            for service_type in SERVICE_TYPES {
                let receiver = daemon.browse(service_type)?;
                let events = stream::unfold(receiver, move |receiver| async move {
                    let event = receiver
                        .recv_async()
                        .await
                        .map(|event| (service_type, event))
                        .context("multicast discovery stream closed");
                    Some((event, receiver))
                });
                streams.push(events.boxed());
            }

            Ok(streams)
        })();

        match configured {
            Ok(streams) => Ok(Self { daemon, streams }),
            Err(error) => {
                let _ = daemon.shutdown();
                Err(error)
            }
        }
    }

    async fn stop(&mut self) -> Result<()> {
        let stopped = self.daemon.shutdown()?;
        let status = tokio::time::timeout(SHUTDOWN_DEADLINE, stopped.recv_async())
            .await
            .context("multicast discovery shutdown timed out")??;

        if status != DaemonStatus::Shutdown {
            bail!("multicast discovery did not shut down");
        }

        Ok(())
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        if let Err(error) = self.daemon.shutdown() {
            tracing::debug!(%error, "multicast discovery already stopped");
        }
    }
}

pub async fn run(
    address: Option<Ipv4Addr>,
    sender: mpsc::Sender<DiscoveryEvent>,
    cancellation: CancellationToken,
    mut network: watch::Receiver<NetworkSnapshot>,
) -> Result<()> {
    let mut networks = network.borrow_and_update().networks(address);
    let mut browser = Browser::start(address)?;
    let mut monitor = browser.daemon.monitor()?;
    let result = loop {
        tokio::select! {
            biased;
            _ = cancellation.cancelled() => break Ok(()),
            changed = network.changed() => {
                changed.context("network monitor stopped")?;
                let updated = network.borrow_and_update().networks(address);

                if updated != networks {
                    networks = updated;
                    browser.stop().await?;
                    sender.send(DiscoveryEvent::NetworkChanged).await
                        .context("device registry stopped")?;
                    browser = Browser::start(address)?;
                    monitor = browser.daemon.monitor()?;
                }
            }
            event = monitor.recv_async() => {
                match event.context("multicast discovery monitor stopped")? {
                    DaemonEvent::Error(error) => break Err(error.into()),
                    DaemonEvent::NameChange(change) => {
                        tracing::info!(
                            original = change.original,
                            observed = change.new_name,
                            interface = change.intf_name,
                            "DNS-SD name conflict resolved"
                        );
                    }
                    _ => {}
                }
            }
            event = browser.streams.next() => {
                let (service_type, event) = event.context("multicast browsers stopped")??;
                let event = match event {
                    ServiceEvent::ServiceResolved(service) => {
                        match DiscoveredService::resolved(service_type, &service, &networks) {
                            Ok(service) => Some(DiscoveryEvent::Resolved(service)),
                            Err(error) => {
                                tracing::warn!(name = service.get_fullname(), %error, "invalid discovered service");
                                None
                            }
                        }
                    }
                    ServiceEvent::ServiceRemoved(service_type, name) => {
                        Some(DiscoveryEvent::Removed { service_type, name })
                    }
                    ServiceEvent::SearchStopped(service_type) => {
                        break Err(anyhow::anyhow!("multicast browser stopped for {service_type}"));
                    }
                    _ => None,
                };

                if let Some(event) = event {
                    sender.send(event).await.context("device registry stopped")?;
                }
            }
        }
    };
    browser.stop().await?;
    result
}
