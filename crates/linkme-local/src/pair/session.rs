//! Fixed protocol: eight consent events, one heartbeat, one 64×64 synthetic
//! raster, a point or a bounded outline. No generic payloads or input events.
use super::{Actor, Event, Input, Region, State, View, BLOCK};
use crate::synthetic;
use anyhow::{bail, ensure, Result};
use linkme_session::{continuity::Continuity, Capability, Session};
use quinn::{RecvStream, SendStream};
use std::{
    sync::Arc,
    time::{Duration, Instant},
};
use tokio::{
    sync::{mpsc, watch},
    time::{timeout, MissedTickBehavior},
};

const HEARTBEAT: u8 = 0x31;
const FRAME: u8 = 0x32;
const MARK: u8 = 0x33;
const OUTLINE: u8 = 0x34;
const IO_LIMIT: Duration = Duration::from_secs(2);
const PEER_LEASE: Duration = Duration::from_secs(3);
const ACTIONS: [Event; 8] = [
    Event::Accept,
    Event::VerifyHost,
    Event::VerifyViewer,
    Event::Start,
    Event::Pause,
    Event::End,
    Event::Decline,
    Event::RejectCode,
];
pub(super) struct Live<'a> {
    actor: Actor,
    gate: Session,
    clock: Continuity,
    view: &'a watch::Sender<View>,
    code: &'a str,
    mark_at: Option<(Instant, Duration)>,
    frames: u64,
    epoch: u64,
}
impl<'a> Live<'a> {
    pub(super) fn new(
        actor: Actor,
        view: &'a watch::Sender<View>,
        code: &'a str,
        clock: Continuity,
    ) -> Result<Self> {
        let Some(elapsed) = clock.pulse() else {
            bail!("consent clock closed");
        };
        let now = u64::try_from(elapsed.as_millis())?;
        let mut gate = Session::new(1);
        gate.dispatch(1, Actor::Host, Event::Invite, now)
            .map_err(|_| anyhow::anyhow!("setup failed"))?;
        gate.dispatch(1, Actor::Viewer, Event::Join, now)
            .map_err(|_| anyhow::anyhow!("join failed"))?;
        let live = Self {
            actor,
            gate,
            clock,
            view,
            code,
            mark_at: None,
            frames: 0,
            epoch: 0,
        };
        live.publish();
        Ok(live)
    }
    fn now(&self) -> u64 {
        // A live connection always has a finite grant. Exhaust it on any
        // discontinuity before evaluating a queued action or a received frame.
        self.clock
            .elapsed()
            .and_then(|d| u64::try_from(d.as_millis()).ok())
            .unwrap_or(u64::MAX)
    }
    fn publish(&self) {
        let state = self.gate.state();
        self.view.send_modify(|v| {
            v.invitation = None;
            v.state = state;
            v.epoch = self.epoch;
            v.remaining = Duration::from_millis(self.gate.remaining_ms(self.now()));
            v.digits = matches!(
                state,
                State::CheckBoth | State::HostReady | State::ViewerReady
            )
            .then(|| self.code.to_owned());
            if state != State::Sharing {
                v.mark = None;
                v.outline = None;
                v.picture = None;
            }
        });
    }
    fn transition(&mut self, actor: Actor, e: Event) -> bool {
        let now = self.now();
        if self.gate.dispatch(1, actor, e, now).is_err() {
            return false;
        }
        if e == Event::Start {
            self.epoch += 1;
        }
        if e == Event::Pause {
            self.mark_at = None;
        }
        self.publish();
        true
    }
    fn can_annotate(&mut self, epoch: u64) -> bool {
        self.epoch == epoch
            && self.view.borrow().picture.is_some()
            && self.gate.authorize(1, Capability::MarkSample, self.now())
    }
    fn mark(&mut self, epoch: u64, x: u8, y: u8) {
        if x >= 64 || y >= 64 || !self.can_annotate(epoch) {
            return;
        }
        self.mark_at = Some((Instant::now(), Duration::from_millis(1600)));
        self.view.send_modify(|v| {
            v.outline = None;
            v.mark = Some((x, y));
        });
    }
    fn outline(&mut self, epoch: u64, area: Region) {
        if !self.can_annotate(epoch) {
            return;
        }
        self.mark_at = Some((Instant::now(), Duration::from_secs(4)));
        self.view.send_modify(|v| {
            v.mark = None;
            v.outline = Some(area);
        });
    }
    fn expire_mark(&mut self, now: Instant) {
        if self
            .mark_at
            .is_some_and(|(at, ttl)| now < at || now.duration_since(at) >= ttl)
        {
            self.mark_at = None;
            self.view.send_modify(|v| {
                v.mark = None;
                v.outline = None;
            });
        }
    }
    fn next_picture(&self) -> [u8; BLOCK] {
        synthetic((self.frames % 32) as usize)
    }
    fn picture(&mut self, bytes: [u8; BLOCK]) -> Result<()> {
        ensure!(
            self.gate.authorize(1, Capability::ViewSample, self.now()),
            "display not authorized"
        );
        self.frames += 1;
        self.view.send_modify(|v| {
            v.frames = self.frames;
            v.picture = Some(Arc::new(bytes));
        });
        Ok(())
    }
    async fn local(&mut self, input: Input, send: &mut SendStream) -> Result<()> {
        match input {
            Input::Action(e) => {
                let Some(tag) = ACTIONS.iter().position(|&event| event == e) else {
                    return Ok(());
                };
                if self.transition(self.actor, e) {
                    timeout(IO_LIMIT, send.write_all(&[tag as u8])).await??;
                }
            }
            Input::Mark(epoch, x, y)
                if self.actor == Actor::Viewer && x < 64 && y < 64 && self.can_annotate(epoch) =>
            {
                let mut msg = [0; 11];
                msg[0] = MARK;
                msg[1..9].copy_from_slice(&epoch.to_be_bytes());
                msg[9] = x;
                msg[10] = y;
                timeout(IO_LIMIT, send.write_all(&msg)).await??;
                self.mark(epoch, x, y);
            }
            Input::Outline(epoch, area)
                if self.actor == Actor::Viewer && self.can_annotate(epoch) =>
            {
                let mut msg = [0; 17];
                msg[0] = OUTLINE;
                msg[1..9].copy_from_slice(&epoch.to_be_bytes());
                msg[9..].copy_from_slice(&area.encode());
                timeout(IO_LIMIT, send.write_all(&msg)).await??;
                self.outline(epoch, area);
            }
            _ => {}
        }
        Ok(())
    }
    async fn remote(&mut self, tag: u8, recv: &mut RecvStream) -> Result<()> {
        let peer = if self.actor == Actor::Host {
            Actor::Viewer
        } else {
            Actor::Host
        };
        match tag {
            HEARTBEAT => {}
            FRAME => {
                ensure!(
                    peer == Actor::Host
                        && self.gate.authorize(1, Capability::ViewSample, self.now()),
                    "frame outside a session"
                );
                let mut wire = [0; BLOCK + 8];
                timeout(IO_LIMIT, recv.read_exact(&mut wire)).await??;
                let bytes: [u8; BLOCK] = wire[8..].try_into()?;
                ensure!(
                    wire[..8] == self.frames.to_be_bytes() && bytes == self.next_picture(),
                    "non-synthetic or replayed frame"
                );
                self.picture(bytes)?;
            }
            MARK => {
                ensure!(peer == Actor::Viewer, "mark direction rejected");
                let mut mark = [0; 10];
                timeout(IO_LIMIT, recv.read_exact(&mut mark)).await??;
                ensure!(mark[8] < 64 && mark[9] < 64, "invalid mark");
                self.mark(u64::from_be_bytes(mark[..8].try_into()?), mark[8], mark[9]);
            }
            OUTLINE => {
                ensure!(peer == Actor::Viewer, "outline direction rejected");
                let mut wire = [0; 16];
                timeout(IO_LIMIT, recv.read_exact(&mut wire)).await??;
                let Some(area) = Region::decode(wire[8..].try_into()?) else {
                    bail!("invalid outline");
                };
                self.outline(u64::from_be_bytes(wire[..8].try_into()?), area);
            }
            action => {
                let Some(e) = ACTIONS.get(action as usize) else {
                    bail!("unsupported event");
                };
                ensure!(self.transition(peer, *e), "invalid peer state");
            }
        }
        Ok(())
    }
    pub(super) async fn drive(
        &mut self,
        send: &mut SendStream,
        recv: &mut RecvStream,
        mut input: mpsc::Receiver<Input>,
    ) -> Result<State> {
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        tick.set_missed_tick_behavior(MissedTickBehavior::Skip);
        let mut last_received = Instant::now();
        let mut heartbeat = last_received;
        let mut rate_start = last_received;
        let mut count = 0u32;
        loop {
            if self.clock.pulse().is_none() {
                return Ok(State::Disconnected);
            }
            if self.gate.state().closed() || self.gate.check(self.now()).is_err() {
                return Ok(self.gate.state());
            }
            if last_received.elapsed() >= PEER_LEASE {
                return Ok(State::Disconnected);
            }
            let mut header = [0u8; 1];
            tokio::select! {
                biased;
                item=input.recv()=>match item{Some(value)=>self.local(value,send).await?,None=>return Ok(State::Ended)},
                _=tick.tick()=>{
                    self.expire_mark(Instant::now());
                    if self.actor==Actor::Host && self.gate.authorize(1,Capability::ViewSample,self.now()){
                        let bytes=self.next_picture();
                        let mut msg=[0;BLOCK+9];msg[0]=FRAME;msg[1..9].copy_from_slice(&self.frames.to_be_bytes());msg[9..].copy_from_slice(&bytes);
                        timeout(IO_LIMIT,send.write_all(&msg)).await??;self.picture(bytes)?;
                    }
                    if heartbeat.elapsed()>=Duration::from_millis(750){
                        timeout(IO_LIMIT,send.write_all(&[HEARTBEAT])).await??;heartbeat=Instant::now();self.publish();
                    }
                }
                read=recv.read(&mut header)=>{
                    ensure!(read?==Some(1),"peer left");
                    if rate_start.elapsed()>=Duration::from_secs(1){count=0;rate_start=Instant::now();}
                    count+=1;ensure!(count<=40,"message limit");
                    self.remote(header[0],recv).await?;last_received=Instant::now();
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn late_marks_do_not_cross_pause_or_restart() {
        let (tx, rx) = watch::channel(View::blank(Actor::Host));
        let mut live = Live::new(Actor::Host, &tx, "fixture", Continuity::default()).unwrap();
        for (a, e) in [
            (Actor::Host, Event::Accept),
            (Actor::Viewer, Event::VerifyViewer),
            (Actor::Host, Event::VerifyHost),
            (Actor::Host, Event::Start),
        ] {
            assert!(live.transition(a, e));
        }
        live.picture(live.next_picture()).unwrap();
        live.mark(1, 2, 3);
        assert_eq!(rx.borrow().mark, Some((2, 3)));
        assert!(live.transition(Actor::Host, Event::Pause));
        live.mark(1, 4, 5);
        assert!(rx.borrow().mark.is_none());
        assert!(live.transition(Actor::Host, Event::Start));
        live.picture(live.next_picture()).unwrap();
        live.mark(1, 6, 7);
        assert!(rx.borrow().mark.is_none());
        live.mark(2, 8, 9);
        assert_eq!(rx.borrow().mark, Some((8, 9)));
    }

    #[test]
    fn outline_needs_current_picture_and_expires_without_refresh() {
        let (tx, rx) = watch::channel(View::blank(Actor::Host));
        let mut live = Live::new(Actor::Host, &tx, "fixture", Continuity::default()).unwrap();
        let area = Region::between([0, 130], [820, 970]).unwrap();
        for (actor, event) in [
            (Actor::Host, Event::Accept),
            (Actor::Host, Event::VerifyHost),
            (Actor::Viewer, Event::VerifyViewer),
            (Actor::Host, Event::Start),
        ] {
            assert!(live.transition(actor, event));
            live.outline(live.epoch, area);
            assert!(rx.borrow().outline.is_none());
        }
        live.picture(live.next_picture()).unwrap();
        live.outline(1, area);
        let start = live.mark_at.unwrap().0;
        live.picture(live.next_picture()).unwrap();
        live.expire_mark(start + Duration::from_millis(3999));
        assert_eq!(rx.borrow().outline, Some(area));
        live.expire_mark(start + Duration::from_secs(4));
        assert!(rx.borrow().outline.is_none());
        live.outline(1, area);
        live.mark(1, 23, 41);
        assert!(rx.borrow().outline.is_none());
        live.outline(1, area);
        assert!(rx.borrow().mark.is_none());
        assert!(live.transition(Actor::Host, Event::Pause));
        assert!(rx.borrow().outline.is_none());
        assert!(live.transition(Actor::Host, Event::Start));
        live.picture(live.next_picture()).unwrap();
        live.outline(1, area);
        assert!(rx.borrow().outline.is_none());
        live.outline(2, area);
        assert_eq!(rx.borrow().outline, Some(area));
        assert!(live.transition(Actor::Host, Event::End));
        assert!(rx.borrow().outline.is_none());
    }
}
