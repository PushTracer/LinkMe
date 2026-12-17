//! Loopback-only TLS 1.3 / QUIC transport exercise. The only permitted
//! message is a fixed-size synthetic raster block and its digest. Peers
//! live inside this process. No command, file or device data can be supplied.
#![forbid(unsafe_code)]
pub mod pair;
use anyhow::{ensure, Context, Result};
use linkme_session::{
    diagnostics::{RollingStats, Route, Snapshot},
    Actor, Capability, Event, Session,
};
use quinn::{ClientConfig, Endpoint, ServerConfig};
use rand::{rngs::OsRng, RngCore};
use rustls::{pki_types::PrivatePkcs8KeyDer, RootCertStore};
use std::{
    net::{Ipv4Addr, SocketAddr},
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::time::timeout;

pub const ROUNDS: usize = 32;
pub const BLOCK: usize = 4 * 1024;
pub struct Report {
    pub stats: Snapshot,
    pub verified_hashes: usize,
    pub elapsed_ms: u128,
    pub received: [u8; BLOCK],
}

fn address() -> SocketAddr {
    SocketAddr::from((Ipv4Addr::LOCALHOST, 0))
}

fn new_pair() -> Result<(Endpoint, Endpoint)> {
    let identity = rcgen::generate_simple_self_signed(vec!["localhost".into()])?;
    let public = identity.cert.der().clone();
    let private = PrivatePkcs8KeyDer::from(identity.key_pair.serialize_der());
    let server = Endpoint::server(
        ServerConfig::with_single_cert(vec![public.clone()], private.into())?,
        address(),
    )?;
    // The ephemeral certificate is the only trusted root, never skip TLS checks.
    let mut roots = RootCertStore::empty();
    roots.add(public)?;
    let mut client = Endpoint::client(address())?;
    client.set_default_client_config(ClientConfig::with_root_certificates(Arc::new(roots))?);
    Ok((server, client))
}
fn synthetic(i: usize) -> [u8; BLOCK] {
    std::array::from_fn(|j| ((i * 17 + j % 64 * 3 + j / 64 * 5) % 256) as u8)
}
fn proof(nonce: &[u8; 32], n: usize, msg: &[u8]) -> [u8; 32] {
    let mut h = blake3::Hasher::new_keyed(nonce);
    h.update(b"LinkMe/local-diagnostic/1");
    h.update(&(n as u32).to_be_bytes());
    h.update(msg);
    *h.finalize().as_bytes()
}
async fn exercise() -> Result<Report> {
    let start = Instant::now();
    let (server, client) = new_pair()?;
    let mut nonce = [0u8; 32];
    OsRng.fill_bytes(&mut nonce);
    let guest = client.connect(server.local_addr()?, "localhost")?;
    let accepted = async {
        let incoming = server.accept().await.context("server closed")?;
        ensure!(
            incoming.remote_address() == client.local_addr()?,
            "unexpected self-test participant"
        );
        let conn = incoming.await?;
        anyhow::Ok(conn)
    };
    let (rx, tx) = tokio::try_join!(accepted, async { anyhow::Ok(guest.await?) })?;
    ensure!(
        rx.remote_address().ip().is_loopback() && tx.remote_address().ip().is_loopback(),
        "local transport required"
    );
    let consume = async {
        let (mut ack, mut reader) = rx.accept_bi().await?;
        let mut bytes = [0u8; BLOCK];
        for i in 0..ROUNDS {
            reader.read_exact(&mut bytes).await?;
            ensure!(bytes == synthetic(i), "unexpected diagnostic payload");
            ack.write_all(&proof(&nonce, i, &bytes)).await?;
        }
        ack.finish()?;
        ensure!(reader.read_to_end(0).await?.is_empty(), "extra bytes");
        anyhow::Ok(bytes)
    };
    let transmit = async {
        let mut stats = RollingStats::default();
        stats.switch(Route::Local);
        let (mut writer, mut ack) = tx.open_bi().await?;
        let mut check = [0u8; 32];
        // Test fixtures enact the two participants; this NEVER authorizes real content.
        let mut gate = Session::new(1);
        use Actor::*;
        use Event::*;
        for (actor, event) in [
            (Host, Invite),
            (Viewer, Join),
            (Host, Accept),
            (Viewer, VerifyViewer),
            (Host, VerifyHost),
            (Host, Start),
        ] {
            gate.dispatch(1, actor, event, start.elapsed().as_millis() as u64)
                .map_err(|_| anyhow::anyhow!("invalid safety transition"))?;
        }
        for i in 0..ROUNDS {
            ensure!(
                gate.authorize(
                    1,
                    Capability::ViewSample,
                    start.elapsed().as_millis() as u64
                ),
                "session not authorized"
            );
            let data = synthetic(i);
            let then = Instant::now();
            writer.write_all(&data).await?;
            ack.read_exact(&mut check).await?;
            ensure!(proof(&nonce, i, &data) == check, "invalid diagnostic reply");
            stats.observe(then.elapsed(), data.len());
        }
        gate.dispatch(1, Viewer, End, start.elapsed().as_millis() as u64)
            .map_err(|_| anyhow::anyhow!("end rejected"))?;
        ensure!(
            !gate.authorize(
                1,
                Capability::ViewSample,
                start.elapsed().as_millis() as u64
            ),
            "revocation failed"
        );
        writer.finish()?;
        ensure!(ack.read_to_end(0).await?.is_empty(), "unexpected reply");
        anyhow::Ok(stats.snapshot())
    };
    let (received, stats) = tokio::try_join!(consume, transmit)?;
    tx.close(0u32.into(), b"complete");
    rx.close(0u32.into(), b"complete");
    server.close(0u32.into(), b"complete");
    client.close(0u32.into(), b"complete");
    Ok(Report {
        stats,
        received,
        verified_hashes: ROUNDS,
        elapsed_ms: start.elapsed().as_millis(),
    })
}
pub fn self_check() -> Result<Report> {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?
        .block_on(async {
            timeout(Duration::from_secs(8), exercise())
                .await
                .context("self-test deadline")?
        })
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn genuine_quic_pair_checks_all_blocks() {
        let r = self_check().unwrap();
        assert_eq!(r.stats.route, Route::Local);
        assert_eq!(r.stats.payload_bytes, (ROUNDS * BLOCK) as u64);
        assert_eq!(r.verified_hashes, ROUNDS);
        assert_eq!(r.received, synthetic(ROUNDS - 1));
        assert_eq!(r.stats.samples, ROUNDS);
        assert!(r.stats.p95_us.unwrap() >= r.stats.p50_us.unwrap());
    }
    #[test]
    fn content_order_and_key_are_bound() {
        let mut b = synthetic(0);
        let mut key = [9; 32];
        let valid = proof(&key, 0, &b);
        assert_ne!(valid, proof(&key, 1, &b));
        b[0] ^= 1;
        assert_ne!(valid, proof(&key, 0, &b));
        b[0] ^= 1;
        key[0] ^= 1;
        assert_ne!(valid, proof(&key, 0, &b));
    }
}
