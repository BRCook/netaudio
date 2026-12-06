use crate::http::UnixPeer;
use anyhow::{Context, Result, bail};
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use tokio::net::{UnixListener, UnixStream};

const SOCKET_MODE: u32 = 0o660;
const DIRECTORY_MODE: u32 = 0o700;

/// A listening Unix socket. Dropping it removes the socket file.
pub struct UnixSocket {
    listener: UnixListener,
    path: PathBuf,
}

impl UnixSocket {
    /// Binds the socket at `path`, mode 0660. A missing parent directory is
    /// created with mode 0700; an existing one keeps its owner and mode. A
    /// socket file left by a daemon that has stopped is replaced.
    pub fn bind(path: &Path) -> Result<Self> {
        let directory = path
            .parent()
            .filter(|directory| !directory.as_os_str().is_empty())
            .with_context(|| format!("socket path {} has no directory", path.display()))?;
        if !directory.exists() {
            std::fs::create_dir_all(directory)
                .with_context(|| format!("create socket directory {}", directory.display()))?;
            std::fs::set_permissions(directory, std::fs::Permissions::from_mode(DIRECTORY_MODE))
                .with_context(|| format!("set mode of {}", directory.display()))?;
        }

        match std::fs::symlink_metadata(path) {
            Ok(metadata) if metadata.file_type().is_socket() => {
                if std::os::unix::net::UnixStream::connect(path).is_ok() {
                    bail!("another daemon is listening on {}", path.display());
                }
                std::fs::remove_file(path)
                    .with_context(|| format!("remove stale socket {}", path.display()))?;
            }
            Ok(_) => bail!("{} exists and is not a socket", path.display()),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| format!("inspect {}", path.display()));
            }
        }

        let listener = UnixListener::bind(path)
            .with_context(|| format!("bind HTTP listener at {}", path.display()))?;
        let socket = Self {
            listener,
            path: path.to_owned(),
        };
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(SOCKET_MODE))
            .with_context(|| format!("set mode of {}", path.display()))?;
        Ok(socket)
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub async fn accept(&self) -> std::io::Result<(UnixStream, UnixPeer)> {
        let (connection, _) = self.listener.accept().await?;
        let peer = match connection.peer_cred() {
            Ok(credentials) => {
                let uid = credentials.uid();
                let user = nix::unistd::User::from_uid(nix::unistd::Uid::from_raw(uid))
                    .ok()
                    .flatten()
                    .map_or_else(|| uid.to_string(), |user| user.name);
                UnixPeer {
                    uid,
                    gid: credentials.gid(),
                    pid: credentials.pid(),
                    user: Arc::from(user),
                }
            }
            Err(error) => {
                tracing::warn!(%error, "could not read a socket client's credentials");
                UnixPeer {
                    uid: u32::MAX,
                    gid: u32::MAX,
                    pid: None,
                    user: Arc::from("unknown"),
                }
            }
        };
        Ok((connection, peer))
    }
}

impl Drop for UnixSocket {
    fn drop(&mut self) {
        if let Err(error) = std::fs::remove_file(&self.path)
            && error.kind() != std::io::ErrorKind::NotFound
        {
            tracing::warn!(path = %self.path.display(), %error, "could not remove the socket file");
        }
    }
}
