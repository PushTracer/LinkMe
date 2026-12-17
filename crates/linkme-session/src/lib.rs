//! Default-deny, transport-independent policy for attended collaboration.
//! The application authenticates each actor before calling the reducer. Its
//! state is not an identity proof, and never serialized as a credential.
#![deny(unsafe_op_in_unsafe_fn)]

#[cfg(not(target_os = "android"))]
pub mod continuity;
pub mod diagnostics;
#[cfg(any(test, target_os = "android", feature = "jni-check"))]
mod mobile;
pub mod preferences;

use std::collections::VecDeque;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum State {
    Idle = 0,
    Invited,
    Requested,
    CheckBoth,
    HostReady,
    ViewerReady,
    Connected,
    Sharing,
    Ended,
    Declined,
    Expired,
    Mismatch,
    Disconnected,
}
use State::*;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
#[repr(i32)]
pub enum Event {
    Invite = 0,
    Join,
    Accept,
    VerifyHost,
    VerifyViewer,
    Start,
    Pause,
    End,
    Decline,
    Timeout,
    RejectCode,
    TransportLost,
}
use Event::*;

pub const STATES: [State; 13] = [
    Idle,
    Invited,
    Requested,
    CheckBoth,
    HostReady,
    ViewerReady,
    Connected,
    Sharing,
    Ended,
    Declined,
    Expired,
    Mismatch,
    Disconnected,
];
pub const EVENTS: [Event; 12] = [
    Invite,
    Join,
    Accept,
    VerifyHost,
    VerifyViewer,
    Start,
    Pause,
    End,
    Decline,
    Timeout,
    RejectCode,
    TransportLost,
];

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Actor {
    Host,
    Viewer,
    System,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Capability {
    ViewSample,
    MarkSample,
    Message,
    DesktopInput,
    Shell,
    ReadFiles,
    WriteFiles,
    Clipboard,
    Capture,
}
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Reject {
    WrongActor,
    OutOfOrder,
    StaleSession,
    Deadline,
    ClockRegression,
}

impl State {
    pub fn closed(self) -> bool {
        matches!(self, Ended | Declined | Expired | Mismatch | Disconnected)
    }
    pub fn allows(self, action: Capability) -> bool {
        use Capability::*;
        matches!(
            (self, action),
            (Sharing, ViewSample | MarkSample) | (Connected | Sharing, Message)
        )
    }
    pub fn duration_ms(self) -> u64 {
        match self {
            Invited => 120_000,
            Requested | CheckBoth | HostReady | ViewerReady => 60_000,
            Connected | Sharing => 1_800_000,
            _ => 0,
        }
    }
    pub fn apply(self, actor: Actor, event: Event) -> Result<State, Reject> {
        use Actor::*;
        if self.closed() {
            return Err(Reject::StaleSession);
        }
        let permitted = match event {
            Invite | Accept | VerifyHost | Start | Pause => actor == Host,
            Join | VerifyViewer => actor == Viewer,
            End | Decline | RejectCode => matches!(actor, Host | Viewer),
            Timeout | TransportLost => actor == System,
        };
        if !permitted {
            return Err(Reject::WrongActor);
        }
        let state = match (self, event) {
            (Idle, Invite) => Invited,
            (Invited, Join) => Requested,
            (Requested, Accept) => CheckBoth,
            (CheckBoth, VerifyHost) => HostReady,
            (CheckBoth, VerifyViewer) => ViewerReady,
            (ViewerReady, VerifyHost) | (HostReady, VerifyViewer) => Connected,
            (Connected, Start) => Sharing,
            (Sharing, Pause) => Connected,
            (Invited | Requested, Decline) => Declined,
            (CheckBoth | HostReady | ViewerReady, RejectCode) => Mismatch,
            (current, End) if current != Idle => Ended,
            (current, Timeout) if current != Idle => Expired,
            (current, TransportLost) if current != Idle => Disconnected,
            _ => return Err(Reject::OutOfOrder),
        };
        Ok(state)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Record {
    pub at_ms: u64,
    pub actor: Actor,
    pub event: Event,
    pub state: State,
}

#[derive(Debug)]
pub struct Session {
    generation: u64,
    state: State,
    deadline: u64,
    last: u64,
    audit: VecDeque<Record>,
}
impl Session {
    pub fn new(generation: u64) -> Self {
        Self {
            generation,
            state: Idle,
            deadline: 0,
            last: 0,
            audit: VecDeque::new(),
        }
    }
    pub fn state(&self) -> State {
        self.state
    }
    pub fn history(&self) -> impl Iterator<Item = &Record> {
        self.audit.iter()
    }
    pub fn remaining_ms(&self, now: u64) -> u64 {
        self.deadline.saturating_sub(now)
    }
    pub fn check(&mut self, now: u64) -> Result<(), Reject> {
        if self.state.closed() {
            return Err(Reject::StaleSession);
        }
        if now < self.last {
            if self.state != Idle {
                self.record(Actor::System, TransportLost, Disconnected, self.last);
            }
            return Err(Reject::ClockRegression);
        }
        self.last = now;
        if self.state != Idle && now >= self.deadline {
            self.record(Actor::System, Timeout, Expired, now);
            return Err(Reject::Deadline);
        }
        Ok(())
    }
    pub fn authorize(&mut self, generation: u64, cap: Capability, now: u64) -> bool {
        generation == self.generation && self.check(now).is_ok() && self.state.allows(cap)
    }
    pub fn dispatch(
        &mut self,
        generation: u64,
        actor: Actor,
        event: Event,
        now: u64,
    ) -> Result<State, Reject> {
        if self.generation != generation {
            return Err(Reject::StaleSession);
        }
        self.check(now)?;
        let state = self.state.apply(actor, event)?;
        self.record(actor, event, state, now);
        Ok(state)
    }
    fn record(&mut self, actor: Actor, event: Event, state: State, now: u64) {
        // Confirmation by only one side and repeated pauses cannot extend a deadline.
        if state.closed() {
            self.deadline = 0;
        } else if !matches!(state, HostReady | ViewerReady | Sharing)
            && !(self.state == Sharing && state == Connected)
        {
            self.deadline = now.saturating_add(state.duration_ms());
        }
        self.state = state;
        if self.audit.len() >= 48 {
            self.audit.pop_front();
        }
        self.audit.push_back(Record {
            at_ms: now,
            actor,
            event,
            state,
        });
    }
}

// The stateless helper is for policy parity tests, not session authority.
pub fn transition_code(state: i32, actor: i32, event: i32) -> i32 {
    let Some(s) = STATES.get(state as usize) else {
        return -1;
    };
    let Some(e) = EVENTS.get(event as usize) else {
        return -1;
    };
    let Some(a) = [Actor::Host, Actor::Viewer, Actor::System]
        .get(actor as usize)
        .copied()
    else {
        return -1;
    };
    s.apply(a, *e).map_or(-1, |n| n as i32)
}
#[cfg(any(target_os = "android", feature = "jni-check"))]
#[no_mangle]
pub extern "system" fn Java_com_linkme_attended_Gate_step(
    _env: *mut std::ffi::c_void,
    _obj: *mut std::ffi::c_void,
    state: i32,
    actor: i32,
    event: i32,
) -> i32 {
    transition_code(state, actor, event)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Actor::*;
    fn apply(seq: &[(Actor, Event)]) -> Session {
        let mut s = Session::new(8);
        for (i, (actor, event)) in seq.iter().enumerate() {
            s.dispatch(8, *actor, *event, i as u64).unwrap();
        }
        s
    }
    const START: &[(Actor, Event)] = &[
        (Host, Invite),
        (Viewer, Join),
        (Host, Accept),
        (Host, VerifyHost),
        (Viewer, VerifyViewer),
        (Host, Start),
    ];
    #[test]
    fn no_sensitive_capabilities_even_after_bilateral_confirmation() {
        use Capability::*;
        for state in STATES {
            for cap in [
                DesktopInput,
                Shell,
                WriteFiles,
                ReadFiles,
                Clipboard,
                Capture,
            ] {
                assert!(!state.allows(cap));
            }
            assert_eq!(state.allows(ViewSample), state == Sharing);
            assert_eq!(state.allows(MarkSample), state == Sharing);
            assert_eq!(state.allows(Message), matches!(state, Connected | Sharing));
        }
    }
    #[test]
    fn all_transitions_are_stable_across_android_and_desktop() {
        for (i, s) in STATES.iter().enumerate() {
            assert_eq!(*s as usize, i);
            for (j, e) in EVENTS.iter().enumerate() {
                assert_eq!(*e as usize, j);
                for (k, a) in [Host, Viewer, System].iter().enumerate() {
                    let decision = s.apply(*a, *e);
                    assert_eq!(
                        transition_code(i as i32, k as i32, j as i32),
                        decision.map_or(-1, |n| n as i32)
                    );
                    if *s != Connected {
                        assert_ne!(decision, Ok(Sharing));
                    }
                    if s.closed() {
                        assert_eq!(decision, Err(Reject::StaleSession));
                    }
                }
            }
        }
        for bad in [-1, 100, i32::MAX, i32::MIN] {
            assert_eq!(transition_code(bad, 0, 0), -1);
            assert_eq!(transition_code(0, bad, 0), -1);
            assert_eq!(transition_code(0, 0, bad), -1);
        }
    }
    #[test]
    fn both_parties_must_verify_and_host_must_start() {
        let mut s = apply(&START[..3]);
        assert_eq!(
            s.dispatch(8, Viewer, VerifyHost, 4),
            Err(Reject::WrongActor)
        );
        assert_eq!(s.dispatch(8, Viewer, VerifyViewer, 5), Ok(ViewerReady));
        assert_eq!(
            s.dispatch(8, Viewer, VerifyViewer, 6),
            Err(Reject::OutOfOrder)
        );
        assert_eq!(s.dispatch(8, Host, Start, 7), Err(Reject::OutOfOrder));
        assert_eq!(s.dispatch(8, Host, VerifyHost, 8), Ok(Connected));
        assert_eq!(s.dispatch(8, Viewer, Start, 9), Err(Reject::WrongActor));
        assert_eq!(s.dispatch(8, Host, Start, 10), Ok(Sharing));
    }
    #[test]
    fn expiry_before_payload_and_no_pause_extension() {
        let mut s = apply(START);
        let end = 4 + 1_800_000;
        assert_eq!(s.dispatch(8, Host, Pause, end - 3), Ok(Connected));
        assert_eq!(s.dispatch(8, Host, Start, end - 2), Ok(Sharing));
        assert!(s.authorize(8, Capability::ViewSample, end - 1));
        assert!(!s.authorize(8, Capability::ViewSample, end));
        assert_eq!(s.state(), Expired);
        assert_eq!(s.remaining_ms(end), 0);
    }
    #[test]
    fn either_end_or_transport_drop_revokes_at_each_phase() {
        for phase in 1..=START.len() {
            for (who, event) in [(Viewer, End), (Host, End), (System, TransportLost)] {
                let mut s = apply(&START[..phase]);
                s.dispatch(8, who, event, 7).unwrap();
                assert!(s.state().closed());
                assert!(!s.authorize(8, Capability::ViewSample, 8));
                assert_eq!(s.dispatch(8, Host, Invite, 9), Err(Reject::StaleSession));
            }
        }
    }
    #[test]
    fn verification_timeout_does_not_slide_and_clock_regression_closes() {
        let mut s = apply(&START[..3]);
        s.dispatch(8, Host, VerifyHost, 60_001).unwrap();
        assert_eq!(
            s.dispatch(8, Viewer, VerifyViewer, 60_002),
            Err(Reject::Deadline)
        );
        let mut s = apply(START);
        assert_eq!(s.check(2), Err(Reject::ClockRegression));
        assert_eq!(s.state(), Disconnected);
    }
    #[test]
    fn old_request_cannot_revoke_new_and_audit_bounded() {
        let mut s = apply(START);
        assert_eq!(s.dispatch(7, Viewer, End, 6), Err(Reject::StaleSession));
        for i in 0..80 {
            s.dispatch(8, Host, if i % 2 == 0 { Pause } else { Start }, i + 8)
                .unwrap();
        }
        assert_eq!(s.history().count(), 48);
        s.dispatch(8, Host, End, 100).unwrap();
        assert_eq!(s.history().last().unwrap().state, Ended);
    }
}
