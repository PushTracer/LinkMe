//! Explicitly launched, process-scoped browser companion. No external bind,
//! user-chosen port, file server, shell, device API, public rendezvous or relay.
#![forbid(unsafe_code)]
mod registry;
#[cfg(test)]
mod tests;
use axum::{
    body::Bytes,
    extract::{DefaultBodyLimit, Path, State},
    http::{header, HeaderMap, HeaderValue, StatusCode, Uri},
    response::{IntoResponse, Response},
    routing::{get, post},
    Json, Router,
};
use linkme_session::continuity::Continuity;
use registry::{Error, Rooms};
use serde_json::{json, Value};
use std::{
    future::IntoFuture,
    io,
    net::{Ipv4Addr, TcpListener},
    sync::{Arc, Mutex},
    thread,
    time::{Duration, Instant},
};
use tokio::sync::oneshot;

// All clients share this one fixed launcher deadline. A new invitation,
// refreshed page or successful confirmation never reopens the local service.
const PORTAL_MS: u64 = 45 * 60 * 1000;

fn portal_elapsed(elapsed: Option<Duration>) -> u64 {
    elapsed.map_or(PORTAL_MS, |d| {
        d.as_millis().min(u128::from(PORTAL_MS)) as u64
    })
}

struct Meter {
    slot: u64,
    counts: [u32; 3],
}
struct Store {
    rooms: Rooms,
    meter: Meter,
}
struct Server {
    authority: String,
    clock: Continuity,
    store: Mutex<Store>,
}
impl Server {
    fn new(authority: String) -> Self {
        Self {
            authority,
            clock: Continuity::default(),
            store: Mutex::new(Store {
                rooms: Rooms::default(),
                meter: Meter {
                    slot: 0,
                    counts: [0; 3],
                },
            }),
        }
    }
    fn now(&self) -> u64 {
        portal_elapsed(self.clock.elapsed())
    }
    fn origin(&self, headers: &HeaderMap, write: bool) -> bool {
        if headers.get(header::HOST).and_then(|v| v.to_str().ok()) != Some(&self.authority) {
            return false;
        }
        if !write {
            return true;
        }
        headers.get(header::ORIGIN).and_then(|v| v.to_str().ok())
            == Some(&format!("http://{}", self.authority))
            && headers
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok())
                == Some("application/json")
    }
    fn action(&self, action: &str, headers: &HeaderMap, bytes: &[u8]) -> Result<Value, Error> {
        if !self.origin(headers, true) {
            return Err(Error(403, "origin"));
        }
        let key = headers
            .get(header::AUTHORIZATION)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.strip_prefix("Bearer "))
            .unwrap_or("");
        let value: Value = serde_json::from_slice(bytes).map_err(|_| Error(400, "invalid"))?;
        let mut stored = self.store.lock().map_err(|_| Error(503, "capacity"))?;
        let now = self.now();
        if stored.meter.slot != now / 60000 {
            stored.meter = Meter {
                slot: now / 60000,
                counts: [0; 3],
            };
        }
        let slot = match action {
            "create" => 0,
            "join" => 1,
            _ => 2,
        };
        let count = &mut stored.meter.counts[slot];
        *count = count.saturating_add(1);
        if *count > [24, 64, 6000][slot] {
            return Err(Error(429, "rate"));
        }
        stored.rooms.act(now, key, action, value)
    }
}

fn harden(mut r: Response) -> Response {
    let headers = r.headers_mut();
    for (k,v) in [
        ("cache-control","no-store"),("x-content-type-options","nosniff"),("referrer-policy","no-referrer"),
        ("permissions-policy","camera=(), microphone=(), geolocation=(), display-capture=(self)"),
        ("cross-origin-resource-policy","same-origin"),("x-frame-options","DENY"),
        ("content-security-policy","default-src 'none'; script-src 'self'; style-src 'self'; connect-src 'self'; img-src 'self'; media-src 'self' blob:; frame-ancestors 'none'; form-action 'none'; base-uri 'none'; object-src 'none'"),
    ]{headers.insert(k,HeaderValue::from_static(v));}
    r
}
async fn api(
    State(s): State<Arc<Server>>,
    Path(action): Path<String>,
    headers: HeaderMap,
    data: Bytes,
) -> Response {
    harden(match s.action(&action, &headers, &data) {
        Ok(body) => Json(body).into_response(),
        Err(Error(status, code)) => (
            StatusCode::from_u16(status).unwrap_or(StatusCode::BAD_REQUEST),
            Json(json!({"error":code})),
        )
            .into_response(),
    })
}
macro_rules! page {
    ($file:literal) => {
        include_str!(concat!("../../../apps/window/client/", $file))
    };
}
async fn asset(State(s): State<Arc<Server>>, uri: Uri, headers: HeaderMap) -> Response {
    if !s.origin(&headers, false) {
        return harden(StatusCode::FORBIDDEN.into_response());
    }
    let left = PORTAL_MS.saturating_sub(s.now());
    if left == 0 {
        return harden(StatusCode::GONE.into_response());
    }
    if uri.path() == "/" {
        // Only a numeric countdown is embedded. Never put capability keys in HTML.
        let html = page!("index.html").replacen(
            "data-portal-ms=\"0\"",
            &format!("data-portal-ms=\"{left}\""),
            1,
        );
        return harden(
            ([(header::CONTENT_TYPE, "text/html; charset=utf-8")], html).into_response(),
        );
    }
    let (mime, content) = match uri.path() {
        "/app.css" => ("text/css; charset=utf-8", page!("app.css")),
        "/icon.svg" => ("image/svg+xml", page!("icon.svg")),
        "/app.mjs" => ("text/javascript; charset=utf-8", page!("app.mjs")),
        "/capture.mjs" => ("text/javascript; charset=utf-8", page!("capture.mjs")),
        "/locale.mjs" => ("text/javascript; charset=utf-8", page!("locale.mjs")),
        "/capabilities.mjs" => ("text/javascript; charset=utf-8", page!("capabilities.mjs")),
        "/region.mjs" => ("text/javascript; charset=utf-8", page!("region.mjs")),
        "/lease.mjs" => ("text/javascript; charset=utf-8", page!("lease.mjs")),
        "/quality.mjs" => ("text/javascript; charset=utf-8", page!("quality.mjs")),
        "/peer.mjs" => ("text/javascript; charset=utf-8", page!("peer.mjs")),
        _ => return harden(StatusCode::NOT_FOUND.into_response()),
    };
    harden(([(header::CONTENT_TYPE, mime)], content).into_response())
}
pub struct LocalWindow {
    url: String,
    clock: Continuity,
    exit: Option<oneshot::Sender<()>>,
    worker: Option<thread::JoinHandle<()>>,
}
impl LocalWindow {
    pub fn open() -> io::Result<Self> {
        let sock = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let addr = sock.local_addr()?;
        sock.set_nonblocking(true)?;
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        let listener = {
            let _entered = rt.enter();
            tokio::net::TcpListener::from_std(sock)?
        };
        let started = Instant::now();
        let s = Arc::new(Server::new(addr.to_string()));
        let clock = s.clock.clone();
        let app = Router::new()
            .route("/api/{action}", post(api))
            .fallback(get(asset))
            .layer(DefaultBodyLimit::max(56_000))
            .with_state(s.clone());
        let (exit, mut shutdown) = oneshot::channel();
        let worker = thread::Builder::new()
            .name("linkme-window-local".into())
            .spawn(move || {
                rt.block_on(async move {
                    let mut tick = tokio::time::interval(Duration::from_secs(1));
                    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    let deadline = tokio::time::sleep_until(
                        (started + Duration::from_millis(PORTAL_MS)).into(),
                    );
                    tokio::pin!(deadline);
                    let service = axum::serve(listener, app).into_future();
                    tokio::pin!(service);
                    loop {
                        tokio::select! {
                            biased;
                            _=&mut shutdown=>break,
                            _=&mut deadline=>break,
                            _=&mut service=>break,
                            _=tick.tick()=>{
                                let Ok(mut data)=s.store.lock()else{break;};
                                let now=portal_elapsed(s.clock.pulse());
                                data.rooms.expire(now);
                                if now>=PORTAL_MS{break;}
                            }
                        }
                    }
                });
            })?;
        Ok(Self {
            url: format!("http://{addr}/"),
            clock,
            exit: Some(exit),
            worker: Some(worker),
        })
    }
    pub fn url(&self) -> &str {
        &self.url
    }
    pub fn remaining_ms(&self) -> u64 {
        PORTAL_MS.saturating_sub(portal_elapsed(self.clock.elapsed()))
    }
    pub fn running(&self) -> bool {
        self.remaining_ms() > 0 && self.worker.as_ref().is_some_and(|w| !w.is_finished())
    }
}
impl Drop for LocalWindow {
    fn drop(&mut self) {
        self.clock.close();
        if let Some(tx) = self.exit.take() {
            let _ = tx.send(());
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
