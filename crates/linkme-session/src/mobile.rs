//! Android's offline rehearsal shares the desktop reducer and deadlines.
//! JNI receives opaque generation numbers, never native pointers, secrets,
//! internet addresses, callbacks, arbitrary payloads or caller-provided state.
use super::{Actor, Session, EVENTS};
use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

const MAX_OPEN: usize = 16;
const INVALID: i64 = -1;
const TICK: i32 = -1;
const SYSTEM: i32 = 2;
#[derive(Default)]
struct Registry {
    next: i64,
    sessions: BTreeMap<i64, Session>,
}
impl Registry {
    fn open(&mut self) -> i64 {
        if self.sessions.len() >= MAX_OPEN || self.next == i64::MAX {
            return 0;
        }
        self.next += 1;
        self.sessions
            .insert(self.next, Session::new(self.next as u64));
        self.next
    }
    fn dispose(&mut self, id: i64) {
        self.sessions.remove(&id);
    }
    // High word: stable phase number. Low word: remaining milliseconds.
    // With an invalid handle or request, fail closed rather than switching roles.
    fn update(&mut self, id: i64, role: i32, event: i32, now: i64) -> i64 {
        let Some(session) = self.sessions.get_mut(&id) else {
            return INVALID;
        };
        let Ok(now) = u64::try_from(now) else {
            return INVALID;
        };
        let snapshot = |session: &Session| -> i64 {
            ((session.state() as i64) << 32)
                | (session.remaining_ms(now).min(u32::MAX as u64) as i64)
        };
        if session.check(now).is_err() {
            return snapshot(session);
        }
        if role == SYSTEM && event == TICK {
            return snapshot(session);
        }
        let Some(&actor) = [Actor::Host, Actor::Viewer, Actor::System].get(role as usize) else {
            return INVALID;
        };
        let Some(&action) = EVENTS.get(event as usize) else {
            return INVALID;
        };
        if session.dispatch(id as u64, actor, action, now).is_err() {
            return INVALID;
        }
        snapshot(session)
    }
}

fn registry() -> &'static Mutex<Registry> {
    static REGISTRY: OnceLock<Mutex<Registry>> = OnceLock::new();
    REGISTRY.get_or_init(|| Mutex::new(Registry::default()))
}

#[no_mangle]
pub extern "system" fn Java_com_linkme_attended_Gate_open(
    _env: *mut std::ffi::c_void,
    _obj: *mut std::ffi::c_void,
) -> i64 {
    registry().lock().map_or(0, |mut guard| guard.open())
}
#[no_mangle]
pub extern "system" fn Java_com_linkme_attended_Gate_update(
    _env: *mut std::ffi::c_void,
    _obj: *mut std::ffi::c_void,
    handle: i64,
    role: i32,
    event: i32,
    now_ms: i64,
) -> i64 {
    registry().lock().map_or(INVALID, |mut guard| {
        guard.update(handle, role, event, now_ms)
    })
}
#[no_mangle]
pub extern "system" fn Java_com_linkme_attended_Gate_dispose(
    _env: *mut std::ffi::c_void,
    _obj: *mut std::ffi::c_void,
    handle: i64,
) {
    if let Ok(mut guard) = registry().lock() {
        guard.dispose(handle);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Event, State};
    #[test]
    fn sessions_are_bounded_separate_and_never_reused() {
        let mut reg = Registry::default();
        let a = reg.open();
        let b = reg.open();
        for _ in 2..MAX_OPEN {
            assert!(reg.open() > 0);
        }
        assert_eq!(reg.open(), 0);
        assert_eq!(
            reg.update(a, 0, Event::Invite as i32, 40) >> 32,
            State::Invited as i64
        );
        assert_eq!(reg.update(b, SYSTEM, TICK, 40), 0);
        reg.dispose(a);
        reg.dispose(a);
        assert_eq!(reg.update(a, 1, Event::Join as i32, 50), INVALID);
        let c = reg.open();
        assert!(c > b);
        assert_eq!(reg.update(c, SYSTEM, TICK, 60), 0);
        reg.dispose(c);
        reg.next = i64::MAX;
        assert_eq!(reg.open(), 0);
    }
    #[test]
    fn clock_is_authoritative_even_without_intermediate_ticks() {
        let mut reg = Registry::default();
        let h = reg.open();
        assert_eq!(reg.update(h, 0, 0, 0) & 0xffffffff, 120000);
        assert_eq!(reg.update(h, 1, 1, 120000) >> 32, State::Expired as i64);
        assert_eq!(reg.update(h, 0, 0, 120200) >> 32, State::Expired as i64);
        let h = reg.open();
        assert_eq!(reg.update(h, 0, 0, 200) >> 32, State::Invited as i64);
        assert_eq!(
            reg.update(h, SYSTEM, TICK, 199) >> 32,
            State::Disconnected as i64
        );
    }
    #[test]
    fn invalid_events_are_not_authorization() {
        let mut reg = Registry::default();
        let h = reg.open();
        for (role, event, at) in [
            (0, 1, 1),
            (1, 0, 2),
            (-1, 0, 3),
            (0, -1, 4),
            (2, 14, 5),
            (0, 0, -1),
        ] {
            assert_eq!(reg.update(h, role, event, at), INVALID);
        }
        assert_eq!(reg.update(h, SYSTEM, TICK, 6), 0);
    }
}
