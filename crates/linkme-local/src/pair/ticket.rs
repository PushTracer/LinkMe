//! One-shot, in-memory capabilities for a single local demonstration.
//! A ticket is neither a URL nor a user-configurable host. It can only ever
//! address an ephemeral port on the current computer's IPv4 loopback.
use crate::address;
use anyhow::{bail, ensure, Context, Result};
use data_encoding::BASE64URL_NOPAD;
use quinn::{ClientConfig, Connection, Endpoint, RecvStream, SendStream, ServerConfig};
use rand::{rngs::OsRng, RngCore};
use rustls::{
    pki_types::{CertificateDer, PrivatePkcs8KeyDer},
    RootCertStore,
};
use std::{
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    time::Duration,
};
use tokio::time::timeout;

const PREFIX: &str = "LINKME-LOCAL-3.";
pub(super) const TIMEOUT: Duration = Duration::from_secs(6);
const LIMIT: usize = 1800;

// Deliberately neither Debug nor Display: never put tickets in diagnostics.
pub(super) struct Ticket {
    port: u16,
    secret: [u8; 32],
    certificate: CertificateDer<'static>,
}
pub(super) struct Channel {
    pub(super) endpoint: Endpoint,
    pub(super) connection: Connection,
    pub(super) send: SendStream,
    pub(super) recv: RecvStream,
    pub(super) digits: String,
}
impl Ticket {
    pub(super) fn issue() -> Result<(Endpoint, Self)> {
        let identity = rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
        let certificate = identity.cert.der().clone();
        let key = PrivatePkcs8KeyDer::from(identity.key_pair.serialize_der());
        let mut cfg = ServerConfig::with_single_cert(vec![certificate.clone()], key.into())?;
        let mut transport = quinn::TransportConfig::default();
        transport
            .max_concurrent_bidi_streams(1u32.into())
            .max_concurrent_uni_streams(0u32.into());
        cfg.transport_config(Arc::new(transport));
        let endpoint = Endpoint::server(cfg, address())?;
        let port = endpoint.local_addr()?.port();
        ensure!(port >= 1024, "local endpoint unavailable");
        let mut secret = [0; 32];
        OsRng.fill_bytes(&mut secret);
        Ok((
            endpoint,
            Self {
                port,
                secret,
                certificate,
            },
        ))
    }
    pub(super) fn export(&self) -> String {
        let mut bytes = Vec::with_capacity(34 + self.certificate.len());
        bytes.extend_from_slice(&self.port.to_be_bytes());
        bytes.extend_from_slice(&self.secret);
        bytes.extend_from_slice(&self.certificate);
        format!("{PREFIX}{}", BASE64URL_NOPAD.encode(&bytes))
    }
    pub(super) fn parse(text: &str) -> Result<Self> {
        ensure!(text.len() <= LIMIT, "invitation too long");
        let encoded = text
            .trim()
            .strip_prefix(PREFIX)
            .context("unsupported invitation")?;
        let bytes = BASE64URL_NOPAD
            .decode(encoded.as_bytes())
            .context("invalid invitation encoding")?;
        ensure!(
            (130..=1300).contains(&bytes.len()),
            "invalid invitation length"
        );
        let port = u16::from_be_bytes([bytes[0], bytes[1]]);
        ensure!(port >= 1024, "invalid invitation port");
        let secret = bytes[2..34].try_into()?;
        let certificate = CertificateDer::from(bytes[34..].to_vec());
        let mut trusted = RootCertStore::empty();
        trusted.add(certificate.clone())?;
        Ok(Self {
            port,
            secret,
            certificate,
        })
    }
    // Neither the ticket nor its secret travels over the test stream.
    fn attest(&self, connection: &Connection) -> Result<(blake3::Hash, String)> {
        ensure!(
            connection.remote_address().ip().is_loopback(),
            "not a local endpoint"
        );
        let mut value = [0; 32];
        connection
            .export_keying_material(&mut value, b"EXPORTER-LinkMe-local-v3", b"attended")
            .map_err(|_| anyhow::anyhow!("TLS channel binding unavailable"))?;
        let proof = blake3::keyed_hash(&self.secret, &value);
        let digits = u32::from_be_bytes(value[..4].try_into()?) % 100_000_000;
        Ok((
            proof,
            format!("{:04} {:04}", digits / 10_000, digits % 10_000),
        ))
    }
    pub(super) async fn accept(self, endpoint: Endpoint) -> Result<Channel> {
        let incoming = endpoint.accept().await.context("invitation closed")?;
        ensure!(
            incoming.remote_address().ip().is_loopback(),
            "local invitation required"
        );
        timeout(TIMEOUT, async move {
            let connection = incoming.await?;
            let (expected, digits) = self.attest(&connection)?;
            let (mut send, mut recv) = connection.accept_bi().await?;
            let mut received = [0; 32];
            recv.read_exact(&mut received).await?;
            if expected != blake3::Hash::from(received) {
                bail!("invitation proof rejected");
            }
            send.write_all(b"OK").await?;
            Ok(Channel {
                endpoint,
                connection,
                send,
                recv,
                digits,
            })
        })
        .await?
    }
    pub(super) async fn join(self) -> Result<Channel> {
        timeout(TIMEOUT, async move {
            let mut roots = RootCertStore::empty();
            roots.add(self.certificate.clone())?;
            let mut config = ClientConfig::with_root_certificates(Arc::new(roots))?;
            let mut transport = quinn::TransportConfig::default();
            transport
                .max_concurrent_bidi_streams(0u32.into())
                .max_concurrent_uni_streams(0u32.into());
            config.transport_config(Arc::new(transport));
            let mut endpoint = Endpoint::client(address())?;
            endpoint.set_default_client_config(config);
            let addr = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
            let connection = endpoint.connect(addr, "localhost")?.await?;
            let (proof, digits) = self.attest(&connection)?;
            let (mut send, mut recv) = connection.open_bi().await?;
            send.write_all(proof.as_bytes()).await?;
            let mut ack = [0; 2];
            recv.read_exact(&mut ack).await?;
            ensure!(&ack == b"OK", "invitation rejected");
            Ok(Channel {
                endpoint,
                connection,
                send,
                recv,
                digits,
            })
        })
        .await?
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reject_invalid_input_without_opening_a_connection() {
        for bad in [
            "",
            "LINKME-LOCAL-3.",
            "invalid",
            "http://example.invalid",
            &"x".repeat(2200),
        ] {
            assert!(Ticket::parse(bad).is_err());
        }
        let invalid = format!("{PREFIX}{}", BASE64URL_NOPAD.encode(&[0; 134]));
        assert!(Ticket::parse(&invalid).is_err());
    }
    #[tokio::test(flavor = "current_thread")]
    async fn old_invite_is_rejected_before_connection() {
        let (_socket, host) = Ticket::issue().unwrap();
        let current = host.export();
        assert!(Ticket::parse(&current).is_ok());
        let old = current.replacen(PREFIX, "LINKME-LOCAL-2.", 1);
        assert!(Ticket::parse(&old).is_err());
    }
    #[tokio::test(flavor = "current_thread")]
    async fn altered_capability_cannot_authenticate() {
        let (server, host) = Ticket::issue().unwrap();
        let mut viewer = Ticket::parse(&host.export()).unwrap();
        viewer.secret[10] ^= 1;
        let (h, v) = tokio::join!(host.accept(server), viewer.join());
        assert!(h.is_err() && v.is_err());
    }
}
