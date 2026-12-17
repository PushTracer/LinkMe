//! Local signaling only. Media flows between the two consenting clients.
//! A room is never restored. Stop, expiry, lease loss and failed verification
//! all invalidate both keys, the one-time invitation and transient SDP.
use super::PORTAL_MS;
use data_encoding::BASE64URL_NOPAD;
use linkme_session::{Actor, Event, Session, State};
use rand::{rngs::OsRng, Rng, RngCore};
use serde_json::{json, Value};

const ALPHABET: &[u8] = b"ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const ROOM_LIMIT: usize = 8;
const LEASE: u64 = 15_000;
const NEGOTIATION: u64 = 45_000;
const MAX_SDP: usize = 49_152;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) struct Error(pub u16, pub &'static str);
type Result<T> = std::result::Result<T, Error>;
const INVALID: Error = Error(400, "invalid");
const WRONG: Error = Error(409, "state");
const ENDED: Error = Error(410, "ended");
fn opaque() -> String {
    let mut bytes = [0u8; 32];
    OsRng.fill_bytes(&mut bytes);
    BASE64URL_NOPAD.encode(&bytes)
}
fn code() -> String {
    (0..12)
        .map(|_| ALPHABET[OsRng.gen_range(0..ALPHABET.len())] as char)
        .collect()
}
fn name(v: &Value) -> Result<String> {
    let label = v["name"].as_str().ok_or(INVALID)?.trim();
    if label.is_empty()||label.chars().count()>40||label.chars().any(|c|c.is_control()||matches!(c,
        '<'|'>'|'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')){
        return Err(INVALID);
    }
    Ok(label.to_owned())
}
fn exact(v: &Value, expected: &[&str]) -> Result<()> {
    let map = v.as_object().ok_or(INVALID)?;
    if map.len() == expected.len() && expected.iter().all(|k| map.contains_key(*k)) {
        Ok(())
    } else {
        Err(INVALID)
    }
}
fn host_candidate(line: &str) -> bool {
    let fields: Vec<_> = line.split_whitespace().collect();
    if fields.len() < 8 || fields[6] != "typ" || fields[7] != "host" {
        return false;
    }
    let addr = fields[4];
    if let Ok(ip) = addr.parse::<std::net::IpAddr>() {
        return match ip {
            std::net::IpAddr::V4(v) => v.is_loopback() || v.is_private() || v.is_link_local(),
            std::net::IpAddr::V6(v) => {
                v.is_loopback() || v.is_unique_local() || v.is_unicast_link_local()
            }
        };
    }
    // Browser-generated mDNS host candidates do not carry a public address.
    addr.strip_suffix(".local").is_some_and(|stem| {
        (8..=63).contains(&stem.len())
            && stem.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
    })
}
fn check_sdp(body: &Value, is_host: bool) -> Result<()> {
    exact(body, &["type", "sdp"])?;
    if body["type"] != if is_host { "offer" } else { "answer" } {
        return Err(WRONG);
    }
    let sdp = body["sdp"].as_str().ok_or(INVALID)?;
    if sdp.len() > MAX_SDP || !sdp.starts_with("v=0\r\n") || sdp.contains('\0') {
        return Err(INVALID);
    }
    let mut media = Vec::new();
    let mut candidates = 0;
    for line in sdp.lines() {
        if line.starts_with("m=") {
            media.push(line.split_whitespace().next().ok_or(INVALID)?);
        }
        if line.starts_with("a=candidate:") {
            candidates += 1;
            if !host_candidate(line) || candidates > 32 {
                return Err(INVALID);
            }
        }
    }
    if media != ["m=video", "m=application"] || candidates == 0 {
        return Err(INVALID);
    }
    Ok(())
}
struct Side {
    name: String,
    key: String,
    seen: u64,
    signal: Option<Value>,
}
impl Side {
    fn new(name: String, now: u64) -> Self {
        Self {
            name,
            key: opaque(),
            seen: now,
            signal: None,
        }
    }
}
struct Room {
    id: String,
    invite: Option<String>,
    host: Side,
    viewer: Option<Side>,
    policy: Session,
    negotiation: Option<u64>,
}
impl Room {
    fn expired(&mut self, now: u64) -> bool {
        self.policy.check(now).is_err()
            || self.negotiation.is_some_and(|t| t <= now)
            || std::iter::once(&self.host)
                .chain(self.viewer.iter())
                .any(|s| now < s.seen || now - s.seen >= LEASE)
    }
    fn role(&self, key: &str) -> Option<Actor> {
        if key == self.host.key {
            Some(Actor::Host)
        } else if self.viewer.as_ref().is_some_and(|p| p.key == key) {
            Some(Actor::Viewer)
        } else {
            None
        }
    }
    fn advance(&mut self, who: Actor, event: Event, now: u64) -> Result<()> {
        self.policy
            .dispatch(1, who, event, now)
            .map_err(|_| WRONG)?;
        Ok(())
    }
    fn phase(&self) -> &'static str {
        match self.policy.state() {
            State::Invited => "waiting",
            State::Requested => "pending",
            State::CheckBoth if self.negotiation.is_some() => "negotiating",
            State::CheckBoth | State::HostReady | State::ViewerReady => "verify",
            State::Connected => "active",
            _ => "ended",
        }
    }
    fn view(&self, who: Actor, now: u64, first: bool) -> Result<Value> {
        let host = who == Actor::Host;
        let (me, other, role) = if host {
            (&self.host, self.viewer.as_ref(), "host")
        } else {
            (
                self.viewer.as_ref().ok_or(WRONG)?,
                Some(&self.host),
                "helper",
            )
        };
        let phase = self.phase();
        let yes = self.policy.state()
            == if host {
                State::HostReady
            } else {
                State::ViewerReady
            }
            || phase == "active";
        let left = self.policy.remaining_ms(now);
        let remaining = self
            .negotiation
            .map_or(left, |t| t.saturating_sub(now).min(left));
        let portal = PORTAL_MS.saturating_sub(now);
        let mut data = json!({"id":self.id,"role":role,"state":phase,"remaining":remaining.min(portal),
            "portalRemaining":portal,"portalLimited":portal<=remaining,
            "peer":other.map(|p|&p.name),"confirmed":yes,
            "signal":other.and_then(|p|p.signal.as_ref())});
        if first {
            data["token"] = json!(me.key);
        }
        if host && phase == "waiting" {
            data["code"] = json!(self.invite);
        }
        Ok(data)
    }
}
#[derive(Default)]
pub(crate) struct Rooms {
    rooms: Vec<Room>,
}
impl Rooms {
    pub(crate) fn expire(&mut self, now: u64) {
        if now >= PORTAL_MS {
            self.rooms.clear();
        } else {
            self.rooms.retain_mut(|r| !r.expired(now));
        }
    }
    pub(crate) fn act(&mut self, now: u64, key: &str, action: &str, body: Value) -> Result<Value> {
        self.expire(now);
        if now >= PORTAL_MS {
            return Err(Error(410, "portalExpired"));
        }
        if action == "create" {
            exact(&body, &["name"])?;
            if self.rooms.len() >= ROOM_LIMIT {
                return Err(Error(503, "capacity"));
            }
            let mut invite = code();
            while self
                .rooms
                .iter()
                .any(|r| r.invite.as_ref() == Some(&invite))
            {
                invite = code();
            }
            let mut r = Room {
                id: opaque(),
                invite: Some(invite),
                host: Side::new(name(&body)?, now),
                viewer: None,
                policy: Session::new(1),
                negotiation: None,
            };
            r.advance(Actor::Host, Event::Invite, now)?;
            let view = r.view(Actor::Host, now, true)?;
            self.rooms.push(r);
            return Ok(view);
        }
        if action == "join" {
            exact(&body, &["name", "code"])?;
            let invite = body["code"].as_str().ok_or(INVALID)?;
            let label = name(&body)?;
            let r = self
                .rooms
                .iter_mut()
                .find(|r| r.invite.as_deref() == Some(invite))
                .ok_or(Error(404, "invite"))?;
            r.advance(Actor::Viewer, Event::Join, now)?;
            r.invite = None;
            r.viewer = Some(Side::new(label, now));
            return r.view(Actor::Viewer, now, true);
        }
        if key.len() != 43 {
            return Err(ENDED);
        }
        let (i, who) = self
            .rooms
            .iter()
            .enumerate()
            .find_map(|(i, r)| r.role(key).map(|a| (i, a)))
            .ok_or(ENDED)?;
        if action != "signal" {
            exact(&body, &[])?;
        }
        let r = &mut self.rooms[i];
        match action {
            "end" => {
                r.advance(who, Event::End, now)?;
                self.rooms.swap_remove(i);
                return Ok(json!({"state":"ended"}));
            }
            "accept" => {
                if who != Actor::Host {
                    return Err(Error(403, "denied"));
                }
                r.advance(who, Event::Accept, now)?;
                r.negotiation = Some(now.saturating_add(NEGOTIATION));
            }
            "signal" => {
                if r.phase() != "negotiating" {
                    return Err(WRONG);
                }
                check_sdp(&body, who == Actor::Host)?;
                if who == Actor::Host {
                    if r.host.signal.is_some() {
                        return Err(WRONG);
                    }
                    r.host.signal = Some(body);
                } else {
                    if r.host.signal.is_none() {
                        return Err(WRONG);
                    }
                    let viewer = r.viewer.as_mut().ok_or(WRONG)?;
                    if viewer.signal.is_some() {
                        return Err(WRONG);
                    }
                    viewer.signal = Some(body);
                    r.negotiation = None;
                }
            }
            "confirm" => {
                if r.phase() != "verify" {
                    return Err(WRONG);
                }
                r.advance(
                    who,
                    if who == Actor::Host {
                        Event::VerifyHost
                    } else {
                        Event::VerifyViewer
                    },
                    now,
                )?;
                if r.phase() == "active" {
                    r.host.signal = None;
                    r.viewer.as_mut().ok_or(WRONG)?.signal = None;
                }
            }
            "poll" => {}
            _ => return Err(Error(404, "unsupported")),
        }
        if who == Actor::Host {
            r.host.seen = now;
        } else {
            r.viewer.as_mut().ok_or(WRONG)?.seen = now;
        }
        r.view(who, now, false)
    }
}
