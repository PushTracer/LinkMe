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
    let addr = service
        .url()
        .trim_start_matches("http://")
        .trim_end_matches('/')
        .to_owned();
    for (path, status) in [("/", "200"), ("/not-a-file", "404")] {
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
        if status == "200" {
            assert!(response.contains("LinkMe"));
        }
    }
    drop(service);
    assert!(std::net::TcpStream::connect(&addr).is_err());
}
