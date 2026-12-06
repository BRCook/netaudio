use axum::http::{HeaderMap, Uri};
use std::net::{IpAddr, SocketAddr};
use std::sync::Arc;
use url::Url;

#[derive(Clone, Debug)]
pub struct ConnectionContext {
    /// The client's address. A Unix socket client shows as 127.0.0.1, with
    /// the same access as a loopback TCP client.
    pub peer: SocketAddr,
    pub encrypted: bool,
    pub listener_port: u16,
    pub trusted_proxies: Arc<[IpAddr]>,
    /// The client process's credentials, for a request on the Unix socket.
    pub unix: Option<Arc<UnixPeer>>,
}

/// The process at the other end of a Unix socket connection.
#[derive(Clone, Debug)]
pub struct UnixPeer {
    pub uid: u32,
    pub gid: u32,
    pub pid: Option<i32>,
    /// The user name for `uid`, or the number when it has no name.
    pub user: Arc<str>,
}

impl ConnectionContext {
    /// Who the journal records for this connection's requests.
    pub fn requester(&self) -> Arc<str> {
        match &self.unix {
            Some(peer) => Arc::clone(&peer.user),
            None => Arc::from("tcp"),
        }
    }

    pub fn trusts_forwarding(&self) -> bool {
        self.peer.ip().is_loopback() || self.trusted_proxies.contains(&self.peer.ip())
    }

    pub fn client_address(&self, headers: &HeaderMap) -> IpAddr {
        if self.trusts_forwarding() {
            for name in ["cf-connecting-ip", "x-forwarded-for"] {
                if let Some(address) =
                    first_header(headers, name).and_then(|value| value.parse::<IpAddr>().ok())
                {
                    return address;
                }
            }
        }

        self.peer.ip()
    }

    pub fn base_url(&self, headers: &HeaderMap) -> Result<Url, super::ApiError> {
        self.base_url_for(headers, None)
    }

    pub fn request_base_url(
        &self,
        headers: &HeaderMap,
        uri: &Uri,
    ) -> Result<Url, super::ApiError> {
        self.base_url_for(headers, uri.authority().map(|authority| authority.as_str()))
    }

    fn base_url_for(
        &self,
        headers: &HeaderMap,
        authority: Option<&str>,
    ) -> Result<Url, super::ApiError> {
        let mut scheme = if self.encrypted { "https" } else { "http" };
        let mut host = first_header(headers, "host").or(authority);

        if self.trusts_forwarding() {
            if let Some(forwarded) = first_header(headers, "x-forwarded-proto") {
                if !matches!(forwarded, "http" | "https") {
                    return Err(super::ApiError::invalid("invalid forwarded protocol"));
                }

                scheme = forwarded;
            }

            if let Some(forwarded) = first_header(headers, "x-forwarded-host") {
                host = Some(forwarded);
            }
        }

        let authority = host
            .map(str::to_owned)
            .unwrap_or_else(|| format!("localhost:{}", self.listener_port));
        let url = Url::parse(&format!("{scheme}://{authority}"))
            .map_err(|_| super::ApiError::invalid("invalid request authority"))?;

        if url.host_str().is_none()
            || !url.username().is_empty()
            || url.password().is_some()
            || url.path() != "/"
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(super::ApiError::invalid("invalid request authority"));
        }

        Ok(url)
    }
}

fn first_header<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers
        .get(name)?
        .to_str()
        .ok()?
        .split(',')
        .next()
        .map(str::trim)
        .filter(|value| !value.is_empty())
}
