use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use russh::client;
use russh_keys::{
    key::PrivateKeyWithHashAlg,
    ssh_key::{HashAlg, PublicKey},
};
use tokio::net::TcpListener;
use tokio_util::sync::CancellationToken;

use crate::error::AppError;

#[derive(Debug, Clone)]
pub enum SshAuth {
    Password(String),
    PrivateKey {
        pem: String,
        passphrase: Option<String>,
    },
}

#[derive(Debug, Clone)]
pub struct SshTunnelConfig {
    pub ssh_host: String,
    pub ssh_port: u16,
    pub ssh_username: String,
    pub auth: SshAuth,
    pub remote_host: String,
    pub remote_port: u16,
    pub expected_host_key_sha256: Option<String>,
}

/// Active local TCP port-forwarding tunnel backed by `russh`.
/// Dropping this handle cancels the forwarder loop and closes the SSH session.
pub struct SshTunnelHandle {
    pub local_port: u16,
    pub host_key_sha256: Option<String>,
    cancel: CancellationToken,
}

impl Drop for SshTunnelHandle {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

struct OtdbSshClientHandler {
    expected_fingerprint: Option<String>,
    observed_fingerprint: Arc<Mutex<Option<String>>>,
    mismatch_error: Arc<Mutex<Option<String>>>,
}

#[async_trait]
impl client::Handler for OtdbSshClientHandler {
    type Error = russh::Error;

    async fn check_server_key(
        &mut self,
        server_public_key: &PublicKey,
    ) -> Result<bool, Self::Error> {
        let fp = server_public_key.fingerprint(HashAlg::Sha256).to_string();
        if let Ok(mut obs) = self.observed_fingerprint.lock() {
            *obs = Some(fp.clone());
        }
        if let Some(expected) = &self.expected_fingerprint {
            if expected != &fp {
                if let Ok(mut err) = self.mismatch_error.lock() {
                    *err = Some(format!(
                        "SSH host key mismatch! Expected {expected}, but server presented {fp}. \
                         If the host key was legitimately rotated, reset the pinned host key in the connection settings."
                    ));
                }
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Manages ephemeral SSH port-forwarding tunnels for database connections.
#[derive(Clone, Default)]
pub struct TunnelManager;

impl TunnelManager {
    pub fn new() -> Self {
        Self
    }

    /// Establishes an authenticated SSH session and binds a local ephemeral TCP listener
    /// forwarding traffic to `(remote_host, remote_port)`.
    pub async fn open_tunnel(&self, cfg: SshTunnelConfig) -> Result<SshTunnelHandle, AppError> {
        let russh_cfg = Arc::new(client::Config {
            inactivity_timeout: Some(std::time::Duration::from_secs(600)),
            keepalive_interval: Some(std::time::Duration::from_secs(30)),
            ..Default::default()
        });

        let observed_fingerprint = Arc::new(Mutex::new(None));
        let mismatch_error = Arc::new(Mutex::new(None));
        let handler = OtdbSshClientHandler {
            expected_fingerprint: cfg.expected_host_key_sha256.clone(),
            observed_fingerprint: observed_fingerprint.clone(),
            mismatch_error: mismatch_error.clone(),
        };

        let mut session =
            client::connect(russh_cfg, (cfg.ssh_host.as_str(), cfg.ssh_port), handler)
                .await
                .map_err(|e| {
                    if let Ok(mut guard) = mismatch_error.lock() {
                        if let Some(msg) = guard.take() {
                            return AppError::SshTunnel(msg);
                        }
                    }
                    AppError::SshTunnel(format!("SSH connect failed: {e}"))
                })?;

        let auth_ok = match &cfg.auth {
            SshAuth::Password(pw) => session
                .authenticate_password(cfg.ssh_username.clone(), pw.clone())
                .await
                .map_err(|e| AppError::SshTunnel(format!("SSH password auth error: {e}")))?,
            SshAuth::PrivateKey { pem, passphrase } => {
                let key_pair = russh_keys::decode_secret_key(pem, passphrase.as_deref())
                    .map_err(|e| AppError::SshTunnel(format!("Invalid SSH private key: {e}")))?;
                let key_with_alg = PrivateKeyWithHashAlg::new(Arc::new(key_pair), None)
                    .map_err(|e| AppError::SshTunnel(format!("SSH key algorithm error: {e}")))?;
                session
                    .authenticate_publickey(cfg.ssh_username.clone(), key_with_alg)
                    .await
                    .map_err(|e| AppError::SshTunnel(format!("SSH key auth error: {e}")))?
            }
        };

        if !auth_ok {
            return Err(AppError::SshTunnel("SSH authentication rejected".into()));
        }

        let listener = TcpListener::bind("127.0.0.1:0")
            .await
            .map_err(|e| AppError::SshTunnel(format!("Failed to bind local tunnel port: {e}")))?;
        let local_port = listener
            .local_addr()
            .map_err(|e| AppError::SshTunnel(format!("Failed to read local tunnel addr: {e}")))?
            .port();

        let cancel = CancellationToken::new();
        let cancel_clone = cancel.clone();
        let session = Arc::new(tokio::sync::Mutex::new(session));
        let remote_host = cfg.remote_host.clone();
        let remote_port = cfg.remote_port;

        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = cancel_clone.cancelled() => {
                        break;
                    }
                    accept_res = listener.accept() => {
                        let Ok((mut tcp_stream, peer_addr)) = accept_res else {
                            break;
                        };
                        let sess = session.clone();
                        let r_host = remote_host.clone();
                        tokio::spawn(async move {
                            let channel_res = {
                                let guard = sess.lock().await;
                                guard
                                    .channel_open_direct_tcpip(
                                        r_host,
                                        remote_port as u32,
                                        peer_addr.ip().to_string(),
                                        peer_addr.port() as u32,
                                    )
                                    .await
                            };
                            if let Ok(channel) = channel_res {
                                let mut ch_stream = channel.into_stream();
                                let _ = tokio::io::copy_bidirectional(&mut tcp_stream, &mut ch_stream).await;
                            }
                        });
                    }
                }
            }
        });

        let host_key_sha256 = observed_fingerprint.lock().ok().and_then(|g| g.clone());

        Ok(SshTunnelHandle {
            local_port,
            host_key_sha256,
            cancel,
        })
    }
}
