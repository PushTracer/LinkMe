//! Two *independent* desktop instances, limited to the same computer. The
//! only stream carries consent events, validated synthetic frames and marks.
//! Nothing here can control, capture, enumerate or write to another device.
mod region;
mod session;
pub use region::Region;
mod ticket;
use super::BLOCK;
use anyhow::{Context, Result};
use linkme_session::{continuity::Continuity, Actor, Event, State};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use ticket::{Channel, Ticket};
use tokio::sync::{mpsc, watch};

/// Opaque local binding for a visible sample. Not serialized or transferable.
#[derive(Clone)]
pub struct SampleId {
    scope: Arc<()>,
    epoch: u64,
}

#[derive(Clone)]
pub struct View {
    pub actor: Actor,
    pub state: State,
    pub invitation: Option<String>,
    pub digits: Option<String>,
    pub remaining: Duration,
    pub frames: u64,
    pub picture: Option<Arc<[u8; BLOCK]>>,
    pub mark: Option<(u8, u8)>,
    pub outline: Option<Region>,
    scope: Arc<()>,
    epoch: u64,
}
impl View {
    fn blank(actor: Actor) -> Self {
        Self {
            actor,
            state: State::Idle,
            invitation: None,
            digits: None,
            remaining: Duration::ZERO,
            frames: 0,
            picture: None,
            mark: None,
            outline: None,
            scope: Arc::new(()),
            epoch: 0,
        }
    }
    pub fn sample_id(&self) -> Option<SampleId> {
        (self.state == State::Sharing && self.picture.is_some() && self.epoch > 0).then(|| {
            SampleId {
                scope: self.scope.clone(),
                epoch: self.epoch,
            }
        })
    }
    pub fn showing(&self, sample: &SampleId) -> bool {
        self.state == State::Sharing
            && self.picture.is_some()
            && self.epoch == sample.epoch
            && Arc::ptr_eq(&self.scope, &sample.scope)
    }
    fn close(&mut self, state: State) {
        self.invitation = None;
        self.digits = None;
        self.remaining = Duration::ZERO;
        self.picture = None;
        self.mark = None;
        self.outline = None;
        self.state = state;
    }
}
enum Input {
    Action(Event),
    Mark(u64, u8, u8),
    Outline(u64, Region),
}
enum Start {
    Host,
    Viewer(Ticket),
}
pub struct Pair {
    clock: Continuity,
    snapshot: watch::Receiver<View>,
    input: mpsc::Sender<Input>,
    stop: watch::Sender<bool>,
}
impl Pair {
    pub fn host() -> Result<Self> {
        Self::start(Start::Host)
    }
    pub fn viewer(invite: &str) -> Result<Self> {
        Self::start(Start::Viewer(Ticket::parse(invite)?))
    }
    fn start(start: Start) -> Result<Self> {
        let actor = match start {
            Start::Host => Actor::Host,
            Start::Viewer(_) => Actor::Viewer,
        };
        let (view, snapshot) = watch::channel(View::blank(actor));
        let (input, rx) = mpsc::channel(16);
        let (stop, mut quit) = watch::channel(false);
        let clock = Continuity::default();
        let worker_clock = clock.clone();
        std::thread::Builder::new()
            .name("linkme-local-pair".into())
            .spawn(move || {
                let outcome = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .map_err(anyhow::Error::from)
                    .and_then(|rt| {
                        rt.block_on(connect_and_run(
                            start,
                            &view,
                            actor,
                            rx,
                            &mut quit,
                            worker_clock,
                        ))
                    })
                    .unwrap_or(State::Disconnected);
                view.send_modify(|v| v.close(outcome));
            })?;
        Ok(Self {
            clock,
            snapshot,
            input,
            stop,
        })
    }
    pub fn view(&self) -> View {
        let mut v = self.snapshot.borrow().clone();
        if *self.stop.borrow() {
            v.close(State::Ended);
        } else if !v.state.closed()
            && (self.clock.elapsed().is_none() || self.snapshot.has_changed().is_err())
        {
            v.close(State::Disconnected);
        }
        v
    }
    pub fn send(&self, e: Event) -> bool {
        if e == Event::End {
            self.revoke();
            return true;
        }
        let v = self.view();
        if matches!(v.state, State::Idle | State::Invited) {
            return false;
        }
        v.state.apply(v.actor, e).is_ok() && self.input.try_send(Input::Action(e)).is_ok()
    }
    pub fn mark(&self, x: u8, y: u8) -> bool {
        self.view()
            .sample_id()
            .is_some_and(|sample| self.mark_on(&sample, x, y))
    }
    pub fn mark_on(&self, sample: &SampleId, x: u8, y: u8) -> bool {
        let v = self.view();
        v.actor == Actor::Viewer
            && v.showing(sample)
            && x < 64
            && y < 64
            && self.input.try_send(Input::Mark(v.epoch, x, y)).is_ok()
    }
    pub fn highlight(&self, sample: &SampleId, area: Region) -> bool {
        let v = self.view();
        v.actor == Actor::Viewer
            && v.showing(sample)
            && self.input.try_send(Input::Outline(v.epoch, area)).is_ok()
    }
    pub fn revoke(&self) {
        self.stop.send_replace(true);
        self.clock.close();
    }
}
impl Drop for Pair {
    fn drop(&mut self) {
        self.revoke();
    }
}

async fn connect_and_run(
    start: Start,
    view: &watch::Sender<View>,
    actor: Actor,
    rx: mpsc::Receiver<Input>,
    quit: &mut watch::Receiver<bool>,
    clock: Continuity,
) -> Result<State> {
    let establish = async {
        let channel = match start {
            Start::Host => {
                let (endpoint, ticket) = Ticket::issue()?;
                let ttl = Duration::from_millis(State::Invited.duration_ms());
                let issued = clock.pulse().context("local consent interrupted")?;
                view.send_modify(|v| {
                    v.state = State::Invited;
                    v.invitation = Some(ticket.export());
                    v.remaining = ttl;
                });
                let accept = ticket.accept(endpoint);
                tokio::pin!(accept);
                let mut tick = tokio::time::interval(Duration::from_millis(125));
                loop {
                    tokio::select! {
                        biased;
                        _=tick.tick()=>{
                            let Some(now)=clock.pulse() else{return Ok(None);};
                            let left=ttl.saturating_sub(now.saturating_sub(issued));
                            if left.is_zero(){return Ok::<Option<Channel>,anyhow::Error>(None);}
                            view.send_modify(|v|v.remaining=left);
                        }
                        channel=&mut accept=>{
                            let Some(now)=clock.elapsed() else{return Ok(None);};
                            if now.saturating_sub(issued)>=ttl{return Ok(None);}
                            break channel?;
                        }
                    }
                }
            }
            Start::Viewer(ticket) => ticket.join().await?,
        };
        Ok(Some(channel))
    };
    let link = tokio::select! {
        biased;
        _=quit.changed()=>return Ok(State::Ended),
        outcome=establish=>match outcome?{Some(channel)=>channel,None=>return Ok(State::Expired)},
    };
    let Channel {
        mut send,
        mut recv,
        endpoint,
        connection,
        digits,
    } = link;
    let mut live = session::Live::new(actor, view, &digits, clock)?;
    let outcome = tokio::select! {
        biased;
        _=quit.changed()=>{
            view.send_modify(|v|v.close(State::Ended));
            connection.close(0u32.into(),b"revoked");
            endpoint.close(0u32.into(),b"revoked");
            let _=tokio::time::timeout(Duration::from_millis(300),endpoint.wait_idle()).await;
            return Ok(State::Ended);
        }
        result=live.drive(&mut send,&mut recv,rx)=>result?,
    };
    // A brief grace period delivers terminal notifications, without retaining a frame.
    view.send_modify(|v| v.close(outcome));
    let _ = send.finish();
    let _ = tokio::time::timeout(Duration::from_millis(250), send.stopped()).await;
    connection.close(0u32.into(), b"end");
    endpoint.close(0u32.into(), b"end");
    Ok(outcome)
}

fn until(pair: &Pair, check: impl Fn(&View) -> bool) -> Result<View> {
    let start = Instant::now();
    loop {
        let v = pair.view();
        if check(&v) {
            return Ok(v);
        }
        anyhow::ensure!(
            !v.state.closed() && start.elapsed() < Duration::from_secs(7),
            "unexpected end or timeout"
        );
        std::thread::sleep(Duration::from_millis(10));
    }
}
/// Headless acceptance test: two independently scheduled endpoints, synthetic actions only.
pub fn check_pair() -> Result<u64> {
    let a = Pair::host()?;
    let code = until(&a, |v| v.invitation.is_some())?
        .invitation
        .context("no invite")?;
    let b = Pair::viewer(&code)?;
    until(&a, |v| v.state == State::Requested)?;
    until(&b, |v| v.state == State::Requested)?;
    anyhow::ensure!(
        !b.send(Event::Accept) && !a.send(Event::Start),
        "role check failed"
    );
    anyhow::ensure!(a.send(Event::Accept), "accept failed");
    let left = until(&a, |v| v.state == State::CheckBoth)?;
    let right = until(&b, |v| v.state == State::CheckBoth)?;
    anyhow::ensure!(
        left.invitation.is_none() && left.digits.is_some() && left.digits == right.digits,
        "digits disagree"
    );
    anyhow::ensure!(b.send(Event::VerifyViewer), "viewer check failed");
    let wait = until(&a, |v| v.state == State::ViewerReady)?;
    anyhow::ensure!(
        wait.picture.is_none() && !a.send(Event::Start),
        "one party was enough"
    );
    anyhow::ensure!(a.send(Event::VerifyHost), "host check failed");
    until(&a, |v| v.state == State::Connected)?;
    until(&b, |v| v.state == State::Connected)?;
    anyhow::ensure!(
        !b.send(Event::Start) && a.send(Event::Start),
        "share failed"
    );
    let first = until(&b, |v| v.frames >= 4 && v.picture.is_some())?;
    anyhow::ensure!(
        first.picture.as_deref() == Some(&super::synthetic(((first.frames - 1) % 32) as usize)),
        "invalid frame"
    );
    anyhow::ensure!(
        !a.mark(1, 2) && !b.mark(64, 0) && b.mark(5, 17),
        "mark check failed"
    );
    until(&a, |v| v.mark == Some((5, 17)))?;
    let sample = first.sample_id().context("missing sample")?;
    let area = Region::between([820, 760], [180, 240]).context("missing region")?;
    let host_sample = a.view().sample_id().context("host has no image")?;
    anyhow::ensure!(
        !a.highlight(&host_sample, area)
            && !b.highlight(&host_sample, area)
            && b.highlight(&sample, area),
        "outline scope failed"
    );
    for pair in [&a, &b] {
        until(pair, |v| v.outline == Some(area) && v.mark.is_none())?;
    }
    anyhow::ensure!(a.send(Event::Pause), "pause failed");
    let pause = until(&b, |v| v.state == State::Connected)?;
    anyhow::ensure!(
        pause.picture.is_none()
            && pause.mark.is_none()
            && pause.outline.is_none()
            && !b.mark(0, 0)
            && !b.highlight(&sample, area),
        "stale media after pause"
    );
    anyhow::ensure!(a.send(Event::Start), "resume failed");
    let resumed = until(&b, |v| v.frames > pause.frames && v.picture.is_some())?;
    anyhow::ensure!(
        resumed.epoch > pause.epoch
            && resumed.mark.is_none()
            && resumed.outline.is_none()
            && !b.highlight(&sample, area)
            && !b.mark_on(&sample, 12, 15),
        "stale stream or mark retained"
    );
    b.revoke();
    for pair in [&a, &b] {
        let terminal = until(pair, |v| v.state.closed())?;
        anyhow::ensure!(
            terminal.picture.is_none()
                && terminal.outline.is_none()
                && terminal.invitation.is_none()
                && terminal.digits.is_none(),
            "stale media after revoke"
        );
    }
    Ok(resumed.frames)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn interrupted_active_worker_cannot_keep_or_reopen_a_picture() {
        let host = Pair::host().unwrap();
        let invitation = until(&host, |v| v.invitation.is_some())
            .unwrap()
            .invitation
            .unwrap();
        let viewer = Pair::viewer(&invitation).unwrap();
        until(&host, |v| v.state == State::Requested).unwrap();
        assert!(host.send(Event::Accept));
        until(&viewer, |v| v.state == State::CheckBoth).unwrap();
        assert!(viewer.send(Event::VerifyViewer));
        until(&host, |v| v.state == State::ViewerReady).unwrap();
        assert!(host.send(Event::VerifyHost));
        until(&host, |v| v.state == State::Connected).unwrap();
        assert!(host.send(Event::Start));
        until(&viewer, |v| v.picture.is_some()).unwrap();
        assert!(viewer.mark(11, 13));
        until(&host, |v| v.mark.is_some()).unwrap();
        // The watch is shared, but a UI read cannot rearm a stopped worker.
        host.clock.clone().close();
        let stopped = host.view();
        assert!(stopped.state.closed() && stopped.picture.is_none() && stopped.mark.is_none());
        assert!(!host.send(Event::Start));
        let remote = until(&viewer, |v| v.state.closed()).unwrap();
        assert!(remote.mark.is_none() && remote.picture.is_none() && !viewer.mark(12, 13));
        assert!(host.clock.pulse().is_none());
    }
    #[test]
    fn interrupted_invitation_is_no_longer_visible() {
        let host = Pair::host().unwrap();
        until(&host, |v| v.invitation.is_some()).unwrap();
        host.clock.close();
        let view = host.view();
        assert!(view.state.closed() && view.invitation.is_none() && view.digits.is_none());
        assert!(!host.send(Event::Accept));
    }
    #[test]
    fn two_endpoints_authenticate_pause_mark_resume_and_revoke() {
        assert!(check_pair().unwrap() >= 5);
    }
    #[test]
    fn independent_processes_relay_only_synthetic_data() {
        use std::{
            io::{Read, Write},
            process::{Command, Stdio},
        };
        const MODE: &str = "LINKME_SYNTHETIC_PAIR_TEST_CHILD";
        if std::env::var_os(MODE).is_some() {
            let mut text = String::new();
            std::io::stdin()
                .take(1900)
                .read_to_string(&mut text)
                .unwrap();
            let viewer = Pair::viewer(&text).unwrap();
            drop(text);
            until(&viewer, |v| v.state == State::CheckBoth).unwrap();
            assert!(viewer.send(Event::VerifyViewer));
            until(&viewer, |v| v.frames >= 3 && v.picture.is_some()).unwrap();
            let id = viewer.view().sample_id().unwrap();
            let area = Region::between([770, 330], [170, 720]).unwrap();
            assert!(viewer.highlight(&id, area));
            let terminal = until(&viewer, |v| v.state.closed()).unwrap();
            assert!(
                terminal.picture.is_none() && terminal.mark.is_none() && terminal.outline.is_none()
            );
            return;
        }
        let host = Pair::host().unwrap();
        let ticket = until(&host, |v| v.invitation.is_some())
            .unwrap()
            .invitation
            .unwrap();
        let mut child = Command::new(std::env::current_exe().unwrap())
            .arg("--exact")
            .arg("pair::tests::independent_processes_relay_only_synthetic_data")
            .env(MODE, "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(ticket.as_bytes())
            .unwrap();
        drop(ticket);
        until(&host, |v| v.state == State::Requested).unwrap();
        assert!(host.send(Event::Accept));
        until(&host, |v| v.state == State::ViewerReady).unwrap();
        assert!(host.send(Event::VerifyHost));
        until(&host, |v| v.state == State::Connected).unwrap();
        assert!(host.send(Event::Start));
        until(&host, |v| {
            v.outline == Region::between([170, 330], [770, 720])
        })
        .unwrap();
        let revoke_time = Instant::now();
        host.revoke();
        assert!(child.wait().unwrap().success());
        assert!(revoke_time.elapsed() < Duration::from_secs(2));
    }
    #[test]
    fn host_may_cancel_before_any_peer_arrives() {
        let a = Pair::host().unwrap();
        until(&a, |v| v.invitation.is_some()).unwrap();
        assert!(!a.send(Event::Decline));
        a.revoke();
        assert!(a.view().invitation.is_none() && a.view().state == State::Ended);
        let view = until(&a, |v| v.state.closed()).unwrap();
        assert!(view.invitation.is_none() && view.digits.is_none());
    }
    #[test]
    fn decline_and_mismatch_clear_both_windows() {
        for reject in [false, true] {
            let a = Pair::host().unwrap();
            let code = until(&a, |v| v.invitation.is_some())
                .unwrap()
                .invitation
                .unwrap();
            let b = Pair::viewer(&code).unwrap();
            until(&a, |v| v.state == State::Requested).unwrap();
            until(&b, |v| v.state == State::Requested).unwrap();
            if reject {
                assert!(a.send(Event::Accept));
                until(&b, |v| v.state == State::CheckBoth).unwrap();
                assert!(b.send(Event::RejectCode));
            } else {
                assert!(a.send(Event::Decline));
            }
            for p in [&a, &b] {
                let v = until(p, |v| v.state.closed()).unwrap();
                assert_eq!(
                    v.state,
                    if reject {
                        State::Mismatch
                    } else {
                        State::Declined
                    }
                );
                assert_eq!(v.frames, 0);
                assert!(v.digits.is_none() && v.invitation.is_none());
            }
        }
    }
}
