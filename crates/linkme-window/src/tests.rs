use super::*;
use std::io::{Read, Write};

fn create(db: &mut Rooms) -> (String, String) {
    let a = db.act(1, "", "create", json!({"name":"A"})).unwrap();
    let code = a["code"].as_str().unwrap();
    let b = db
        .act(2, "", "join", json!({"code":code,"name":"B"}))
        .unwrap();
    assert_eq!(
        db.act(3, "", "join", json!({"code":code,"name":"third"})),
        Err(Error(404, "invite"))
    );
    (
        a["token"].as_str().unwrap().to_owned(),
        b["token"].as_str().unwrap().to_owned(),
    )
}
fn signal(kind: &str) -> Value {
    json!({"type":kind,"sdp":"v=0\r\nm=video 9 UDP/TLS/RTP/SAVPF 96\r\na=candidate:123 1 udp 90 synthetic123.local 44220 typ host\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\n"})
}
#[test]
fn one_shot_role_checks_both_confirmations_and_revocation() {
    let mut db = Rooms::default();
    let (a, b) = create(&mut db);
    assert_ne!(a, b);
    assert!(db.act(4, &b, "accept", json!({})).is_err());
    assert!(db.act(5, &a, "signal", signal("offer")).is_err());
    db.act(6, &a, "accept", json!({})).unwrap();
    assert!(db.act(7, &b, "signal", signal("answer")).is_err());
    db.act(8, &a, "signal", signal("offer")).unwrap();
    assert!(db.act(9, &a, "confirm", json!({})).is_err());
    db.act(10, &b, "signal", signal("answer")).unwrap();
    let wait = db.act(11, &a, "confirm", json!({})).unwrap();
    assert_eq!(wait["state"], "verify");
    assert_eq!(wait["confirmed"], true);
    assert!(db.act(12, &a, "confirm", json!({})).is_err());
    let live = db.act(13, &b, "confirm", json!({})).unwrap();
    assert_eq!(live["state"], "active");
    assert!(live["signal"].is_null());
    assert!(live.get("token").is_none());
    let peer = db.act(14, &a, "poll", json!({})).unwrap();
    assert!(peer["signal"].is_null());
    db.act(15, &b, "end", json!({})).unwrap();
    for key in [&a, &b] {
        assert_eq!(db.act(16, key, "poll", json!({})), Err(Error(410, "ended")));
    }
}
#[test]
fn device_input_and_unapproved_signaling_are_never_routed() {
    let mut db = Rooms::default();
    let (a, _) = create(&mut db);
    db.act(4, &a, "accept", json!({})).unwrap();
    for action in ["input", "files", "forward", "capture"] {
        assert_eq!(
            db.act(5, &a, action, json!({})),
            Err(Error(404, "unsupported"))
        );
    }
    for from in [
        "m=audio 9 UDP/TLS/RTP/SAVPF 96",
        "a=candidate:1 1 udp 1 invalid.example 20 typ relay",
        "a=candidate:1 1 tcp 1 203.0.113.1 20 typ host",
    ] {
        let mut v = signal("offer");
        v["sdp"] = json!(format!("{}{from}\r\n", v["sdp"].as_str().unwrap()));
        assert_eq!(db.act(6, &a, "signal", v), Err(Error(400, "invalid")));
    }
    assert!(db.act(7, &a, "signal", signal("offer")).is_ok());
}
#[test]
fn lost_peer_clock_reversal_and_expiry_kill_all_keys() {
    for now in [0, 15003, 230000] {
        let mut db = Rooms::default();
        let (a, b) = create(&mut db);
        assert!(db.act(now, &a, "poll", json!({})).is_err());
        assert!(db.act(now, &b, "poll", json!({})).is_err());
    }
}
#[test]
fn invalid_names_and_overflow_are_denied_without_consuming_the_invitation() {
    let mut db = Rooms::default();
    let root = db.act(0, "", "create", json!({"name":"Demo"})).unwrap();
    for name in [" ", "a\u{202e}", "<html>", "a\nb"] {
        assert!(db
            .act(1, "", "join", json!({"name":name,"code":root["code"]}))
            .is_err());
    }
    assert!(db
        .act(2, "", "join", json!({"name":"Viewer","code":root["code"]}))
        .is_ok());
    for _ in 1..8 {
        db.act(3, "", "create", json!({"name":"Room"})).unwrap();
    }
    assert_eq!(
        db.act(4, "", "create", json!({"name":"Room"})),
        Err(Error(503, "capacity"))
    );
}
#[test]
fn reject_missing_or_wrong_origin_and_invalid_payload() {
    let server = Server::new("localhost".into());
    let mut h = HeaderMap::new();
    h.insert(header::HOST, HeaderValue::from_static("localhost"));
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    assert!(!server.origin(&h, true));
    assert!(server.origin(&h, false));
    h.insert(
        header::ORIGIN,
        HeaderValue::from_static("https://peer.invalid"),
    );
    assert!(!server.origin(&h, true));
    h.insert(header::ORIGIN, HeaderValue::from_static("http://localhost"));
    assert!(server.origin(&h, true));
    assert_eq!(
        server.action("create", &h, b"not-json"),
        Err(Error(400, "invalid"))
    );
    h.insert(header::HOST, HeaderValue::from_static("other"));
    assert!(!server.origin(&h, false));
}
#[test]
fn embedded_landing_and_404_are_hardened_and_shutdown_releases_listener() {
    let service = LocalWindow::open().unwrap();
    assert!(service.running());
    assert!((1..=PORTAL_MS).contains(&service.remaining_ms()));
    let addr = service
        .url()
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_owned();
    for (path, status) in [
        ("/", "200"),
        ("/quality.mjs", "200"),
        ("/lease.mjs", "200"),
        ("/region.mjs", "200"),
        ("/capabilities.mjs", "200"),
        ("/not-a-file", "404"),
    ] {
        let mut socket = std::net::TcpStream::connect(&addr).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        write!(
            socket,
            "GET {path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\n\r\n"
        )
        .unwrap();
        let mut response = String::new();
        socket.read_to_string(&mut response).unwrap();
        assert!(response.starts_with(&format!("HTTP/1.1 {status}")));
        assert!(response.contains("frame-ancestors 'none'"));
        if path == "/" {
            assert!(response.contains("LinkMe"));
            let (_, tail) = response.split_once("data-portal-ms=\"").unwrap();
            let left = tail.split('"').next().unwrap().parse::<u64>().unwrap();
            assert!((service.remaining_ms()..=PORTAL_MS).contains(&left));
        }
        if path == "/capabilities.mjs" {
            assert!(response.contains("export function browserSupport"));
            assert!(response.contains("text/javascript"));
        }
        if path == "/region.mjs" {
            assert!(response.contains("export class RegionDraft"));
            assert!(response.contains("text/javascript"));
        }
        if path == "/lease.mjs" {
            assert!(response.contains("export class SessionLease"));
            assert!(response.contains("text/javascript"));
        }
        if path == "/quality.mjs" {
            assert!(response.contains("export class FrameWindow"));
            assert!(response.contains("text/javascript"));
        }
    }
    drop(service);
    assert!(std::net::TcpStream::connect(&addr).is_err());
}

#[test]
fn eight_live_reviews_keep_independent_leases_and_absolute_limits() {
    let mut db = Rooms::default();
    let mut ids = Vec::new();
    for n in 0..8 {
        let a = db
            .act(0, "", "create", json!({"name":format!("host {n}")}))
            .unwrap();
        let b = db
            .act(
                0,
                "",
                "join",
                json!({"code":a["code"],"name":format!("viewer {n}")}),
            )
            .unwrap();
        let host = a["token"].as_str().unwrap().to_owned();
        let viewer = b["token"].as_str().unwrap().to_owned();
        db.act(0, &host, "accept", json!({})).unwrap();
        db.act(0, &host, "signal", signal("offer")).unwrap();
        db.act(0, &viewer, "signal", signal("answer")).unwrap();
        db.act(0, &viewer, "confirm", json!({})).unwrap();
        db.act(0, &host, "confirm", json!({})).unwrap();
        ids.push((host, viewer));
    }
    assert_eq!(
        db.act(1, "", "create", json!({"name":"ninth"})),
        Err(Error(503, "capacity"))
    );
    for now in (5000..1_800_000_u64).step_by(5000) {
        for (n, (host, viewer)) in ids.iter().enumerate() {
            let a = db.act(now, host, "poll", json!({})).unwrap();
            let b = db.act(now, viewer, "poll", json!({})).unwrap();
            assert_eq!(a["peer"], format!("viewer {n}"));
            assert_eq!(b["peer"], format!("host {n}"));
            assert_eq!(a["state"], "active");
            assert_eq!(b["state"], "active");
            assert_eq!(a["remaining"], 1_800_000 - now);
            assert_eq!(b["remaining"], 1_800_000 - now);
            assert!(a["signal"].is_null() && b["signal"].is_null());
        }
    }
    for (host, viewer) in ids {
        assert_eq!(
            db.act(1_800_000, &host, "poll", json!({})),
            Err(Error(410, "ended"))
        );
        assert_eq!(
            db.act(1_800_000, &viewer, "poll", json!({})),
            Err(Error(410, "ended"))
        );
    }
    assert!(db
        .act(1_800_000, "", "create", json!({"name":"new"}))
        .is_ok());
}

#[test]
fn a_late_invite_cannot_outlive_the_local_portal_or_extend_it_by_polling() {
    let mut db = Rooms::default();
    let start = PORTAL_MS - 8_000;
    let a = db
        .act(start, "", "create", json!({"name":"Owner"}))
        .unwrap();
    let host = a["token"].as_str().unwrap();
    assert_eq!(a["remaining"], 8_000);
    assert_eq!(a["portalRemaining"], 8_000);
    assert_eq!(a["portalLimited"], true);
    let b = db
        .act(
            start + 50,
            "",
            "join",
            json!({"code":a["code"],"name":"Guest"}),
        )
        .unwrap();
    let guest = b["token"].as_str().unwrap();
    assert_eq!(b["remaining"], 7_950);
    let neg = db.act(start + 150, host, "accept", json!({})).unwrap();
    assert_eq!(neg["remaining"], 7_850);
    db.act(start + 200, host, "signal", signal("offer"))
        .unwrap();
    db.act(start + 300, guest, "signal", signal("answer"))
        .unwrap();
    db.act(start + 400, guest, "confirm", json!({})).unwrap();
    let v = db.act(start + 500, host, "confirm", json!({})).unwrap();
    assert_eq!(v["state"], "active");
    assert_eq!(v["remaining"], 7_500);
    assert_eq!(v["portalLimited"], true);
    for key in [host, guest] {
        let v = db.act(PORTAL_MS - 1, key, "poll", json!({})).unwrap();
        assert_eq!(v["remaining"], 1);
        assert_eq!(v["portalLimited"], true);
    }
    for key in [host, guest] {
        assert_eq!(
            db.act(PORTAL_MS, key, "poll", json!({})),
            Err(Error(410, "portalExpired"))
        );
    }
    // Refuse new work at or after the hard boundary, even before the worker exits.
    for now in [PORTAL_MS, u64::MAX] {
        assert_eq!(
            db.act(now, "", "create", json!({"name":"New"})),
            Err(Error(410, "portalExpired"))
        );
    }
    assert_eq!(
        db.act(start + 501, host, "poll", json!({})),
        Err(Error(410, "ended"))
    );
}

#[test]
fn ordinary_invites_do_not_advertise_extra_grant_time() {
    let mut db = Rooms::default();
    let v = db.act(8, "", "create", json!({"name":"Example"})).unwrap();
    assert_eq!(v["portalRemaining"], PORTAL_MS - 8);
    assert_eq!(v["portalLimited"], false);
    assert!(v["remaining"].as_u64().unwrap() < PORTAL_MS - 8);
}

#[test]
fn interrupted_clock_refuses_an_unconsumed_invite_and_new_requests() {
    let server = Server::new("localhost".into());
    let mut h = HeaderMap::new();
    h.insert(header::HOST, HeaderValue::from_static("localhost"));
    h.insert(header::ORIGIN, HeaderValue::from_static("http://localhost"));
    h.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    let old = server.action("create", &h, br#"{"name":"Host"}"#).unwrap();
    let join = serde_json::to_vec(&json!({"name":"Viewer", "code":old["code"]})).unwrap();
    server.clock.clone().close();
    assert_eq!(server.now(), PORTAL_MS);
    for (action, body) in [
        ("join", join.as_slice()),
        ("create", br#"{"name":"Another"}"#),
    ] {
        assert!(matches!(
            server.action(action, &h, body),
            Err(Error(410, "portalExpired"))
        ));
    }
    assert!(server.clock.pulse().is_none());
}

#[test]
fn interrupted_portal_stops_its_own_listener_without_waiting_for_drop() {
    use std::net::{SocketAddr, TcpStream};
    let portal = LocalWindow::open().unwrap();
    let addr: SocketAddr = portal
        .url()
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .parse()
        .unwrap();
    assert!(addr.ip().is_loopback());
    drop(TcpStream::connect_timeout(&addr, Duration::from_secs(3)).unwrap());
    portal.clock.clone().close();
    assert!(!portal.running());
    assert_eq!(portal.remaining_ms(), 0);
    let start = Instant::now();
    while !portal.worker.as_ref().unwrap().is_finished() {
        assert!(start.elapsed() < Duration::from_secs(4));
        std::thread::sleep(Duration::from_millis(20));
    }
    let result = TcpStream::connect_timeout(&addr, Duration::from_secs(6));
    assert!(matches!(result, Err(e) if e.kind()==std::io::ErrorKind::ConnectionRefused));
}
