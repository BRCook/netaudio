//! Telling people a newer netaudio exists.
//!
//! A minute after starting, and then once a day, the daemon asks GitHub for
//! netaudio's latest release. `GET /updates` reports what it found, for
//! programs such as Virgil to pass on. Nothing is downloaded or installed:
//! `netaudio upgrade` does that, when a person runs it.
//!
//! Many machines running netaudio have no internet access. A check that can't
//! reach GitHub records the error and tries again the next day. GitHub's
//! "latest release" leaves out drafts and pre-releases.

use anyhow::{Context, Result, ensure};
use axum::Router;
use axum::extract::State;
use axum::response::Response;
use axum::routing::get;
use rustls::{ClientConfig, RootCertStore, crypto::ring};
use serde_json::{Value, json};
use std::sync::{Arc, RwLock};
use std::time::Duration;
use tokio_util::sync::CancellationToken;

/// The netaudio release this daemon belongs to, from `pyproject.toml`.
pub const RELEASE: &str = env!("NETAUDIO_RELEASE_VERSION");
const LATEST_URL: &str = "https://api.github.com/repos/BRCook/netaudio/releases/latest";
const RELEASES: &str = "https://github.com/BRCook/netaudio/releases/";
const FIRST_CHECK: Duration = Duration::from_secs(60);
const CHECK_EVERY: Duration = Duration::from_secs(24 * 60 * 60);
const TIMEOUT: Duration = Duration::from_secs(15);
const MAX_REPLY: usize = 1024 * 1024;

#[derive(Clone, Default)]
struct Check {
    latest: Option<String>,
    url: Option<String>,
    available: bool,
    checked: Option<String>,
    error: Option<String>,
}

/// The update check: whether it's on, and what the last one found.
#[derive(Default)]
pub struct Updates {
    enabled: bool,
    check: RwLock<Check>,
}

impl Updates {
    pub fn new(enabled: bool) -> Arc<Self> {
        Arc::new(Self {
            enabled,
            check: RwLock::default(),
        })
    }

    pub fn snapshot(&self) -> Value {
        let check = self
            .check
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone();
        json!({
            "enabled": self.enabled,
            "running": RELEASE,
            "latest": check.latest,
            "url": check.url,
            "available": check.available,
            "checked": check.checked,
            "error": check.error,
        })
    }

    /// Checks a minute after starting, then once a day, until cancelled.
    pub async fn watch(self: Arc<Self>, cancellation: CancellationToken) {
        if !self.enabled {
            return;
        }
        let client = match client() {
            Ok(client) => client,
            Err(error) => {
                tracing::warn!(%error, "can't check for a newer netaudio");
                return;
            }
        };
        let mut wait = FIRST_CHECK;
        loop {
            tokio::select! {
                _ = cancellation.cancelled() => return,
                _ = tokio::time::sleep(wait) => {}
            }
            wait = CHECK_EVERY;
            let result = fetch_latest(&client).await;
            let checked = chrono::Utc::now().to_rfc3339_opts(chrono::SecondsFormat::Secs, true);
            let previous = self
                .check
                .read()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .clone();
            let check = match result {
                Ok(found) => {
                    if found.available {
                        tracing::info!(
                            latest = %found.latest,
                            running = RELEASE,
                            url = %found.url,
                            "a newer netaudio is available"
                        );
                    }
                    Check {
                        latest: Some(found.latest),
                        url: Some(found.url),
                        available: found.available,
                        checked: Some(checked),
                        error: None,
                    }
                }
                Err(error) => {
                    let message = format!("{error:#}");
                    tracing::info!(error = %message, "couldn't check for a newer netaudio");
                    Check {
                        checked: Some(checked),
                        error: Some(message),
                        ..previous
                    }
                }
            };
            *self
                .check
                .write()
                .unwrap_or_else(|poisoned| poisoned.into_inner()) = check;
        }
    }
}

pub fn router(updates: Arc<Updates>) -> Router {
    Router::new()
        .route("/updates", get(read))
        .with_state(updates)
}

async fn read(State(updates): State<Arc<Updates>>) -> Response {
    crate::http::inventory::json_value(Arc::new(updates.snapshot()))
}

fn client() -> Result<reqwest::Client> {
    let mut roots = RootCertStore::empty();
    for certificate in rustls_native_certs::load_native_certs().certs {
        // A certificate rustls can't use is skipped; the others still work.
        let _ = roots.add(certificate);
    }
    ensure!(
        !roots.is_empty(),
        "no system trust certificates; install ca-certificates"
    );
    let configuration = ClientConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_safe_default_protocol_versions()
        .context("TLS configuration failed")?
        .with_root_certificates(roots)
        .with_no_client_auth();
    reqwest::Client::builder()
        .use_preconfigured_tls(configuration)
        .redirect(reqwest::redirect::Policy::limited(3))
        .timeout(TIMEOUT)
        .build()
        .context("HTTP client configuration failed")
}

async fn fetch_latest(client: &reqwest::Client) -> Result<Found> {
    let reply = client
        .get(LATEST_URL)
        .header(reqwest::header::ACCEPT, "application/vnd.github+json")
        .header(
            reqwest::header::USER_AGENT,
            concat!("netaudio/", env!("NETAUDIO_RELEASE_VERSION")),
        )
        .send()
        .await
        .context("couldn't reach GitHub")?;
    ensure!(
        reply.status() == reqwest::StatusCode::OK,
        "GitHub answered {}",
        reply.status()
    );
    let body = reply.bytes().await.context("GitHub's answer was cut off")?;
    ensure!(body.len() <= MAX_REPLY, "GitHub's answer is too large");
    let data: Value = serde_json::from_slice(&body).context("GitHub's answer isn't JSON")?;
    from_release(&data, RELEASE)
}

#[derive(Debug, PartialEq, Eq)]
struct Found {
    latest: String,
    url: String,
    available: bool,
}

/// A version's numbers: "v2.4.1" is [2, 4, 1]. None for anything else, such
/// as "unknown" or "3.0.0rc1".
fn parse_version(text: &str) -> Option<Vec<u64>> {
    let text = text.trim();
    let text = text.strip_prefix('v').unwrap_or(text);
    let parts = text.split('.').collect::<Vec<_>>();
    if parts.len() > 4 {
        return None;
    }
    parts
        .into_iter()
        .map(|part| {
            if !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit()) {
                part.parse().ok()
            } else {
                None
            }
        })
        .collect()
}

/// Whether `latest` is newer than `running`. A version that isn't a plain
/// release, such as a development build's, is never out of date.
fn newer(latest: &str, running: &str) -> bool {
    let (Some(mut theirs), Some(mut ours)) = (parse_version(latest), parse_version(running)) else {
        return false;
    };
    let width = theirs.len().max(ours.len());
    theirs.resize(width, 0);
    ours.resize(width, 0);
    theirs > ours
}

/// What GitHub's latest release means here. The link only ever points at
/// this project's releases.
fn from_release(data: &Value, running: &str) -> Result<Found> {
    let tag = data
        .get("tag_name")
        .and_then(Value::as_str)
        .unwrap_or_default();
    let version = parse_version(tag).with_context(|| {
        format!(
            "the latest release has an unexpected tag: {:?}",
            tag.chars().take(40).collect::<String>()
        )
    })?;
    let latest = version
        .iter()
        .map(u64::to_string)
        .collect::<Vec<_>>()
        .join(".");
    let url = data
        .get("html_url")
        .and_then(Value::as_str)
        .filter(|url| url.starts_with(RELEASES))
        .map_or_else(|| format!("{RELEASES}latest"), str::to_owned);
    Ok(Found {
        available: newer(&latest, running),
        latest,
        url,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_parse() {
        assert_eq!(parse_version("v3.0.0"), Some(vec![3, 0, 0]));
        assert_eq!(parse_version("2.4"), Some(vec![2, 4]));
        assert_eq!(parse_version("unknown"), None);
        assert_eq!(parse_version("3.0.0rc1"), None);
        assert_eq!(parse_version("1.2.3.4.5"), None);
        assert_eq!(parse_version(""), None);
    }

    #[test]
    fn newer_compares_numbers() {
        assert!(newer("3.0.0", "2.4.1"));
        assert!(newer("2.10", "2.9.9"));
        assert!(!newer("3.0", "3.0.0"));
        assert!(!newer("2.4.1", "3.0.0"));
        assert!(!newer("3.0.0", "unknown"));
    }

    #[test]
    fn releases_are_read() {
        let found = from_release(
            &json!({"tag_name": "v3.0.0", "html_url": "https://github.com/BRCook/netaudio/releases/tag/v3.0.0"}),
            "2.4.1",
        )
        .unwrap();
        assert_eq!(
            found,
            Found {
                latest: "3.0.0".to_owned(),
                url: "https://github.com/BRCook/netaudio/releases/tag/v3.0.0".to_owned(),
                available: true,
            }
        );
        let elsewhere = from_release(
            &json!({"tag_name": "v3.0.0", "html_url": "https://example.com/"}),
            "3.0.0",
        )
        .unwrap();
        assert_eq!(
            elsewhere.url,
            "https://github.com/BRCook/netaudio/releases/latest"
        );
        assert!(!elsewhere.available);
        assert!(from_release(&json!({"tag_name": "nightly"}), "3.0.0").is_err());
    }
}
