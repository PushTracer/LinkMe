//! Privacy-minimal aggregate diagnostics. No chat, file paths, endpoint or identity.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Route {
    #[default]
    Unknown,
    Local,
    Lan,
    DirectV6,
    DirectV4,
    Peer,
    Relay,
}
impl Route {
    pub fn zh(self) -> &'static str {
        match self {
            Self::Unknown => "尚未连接",
            Self::Local => "本机回环",
            Self::Lan => "局域网直连",
            Self::DirectV6 => "IPv6 直连",
            Self::DirectV4 => "IPv4 打洞",
            Self::Peer => "P2P 直连",
            Self::Relay => "中继",
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Snapshot {
    pub route: Route,
    pub samples: usize,
    pub p50_us: Option<u64>,
    pub p95_us: Option<u64>,
    pub payload_bytes: u64,
    pub aborted: u64,
}
#[derive(Default)]
pub struct RollingStats {
    sample: std::collections::VecDeque<u64>,
    bytes: u64,
    aborted: u64,
    route: Route,
}
impl RollingStats {
    pub fn switch(&mut self, route: Route) {
        if self.route != route {
            *self = Self {
                route,
                ..Self::default()
            };
        }
    }
    pub fn observe(&mut self, duration: std::time::Duration, payload: usize) {
        if self.sample.len() == 120 {
            self.sample.pop_front();
        }
        self.sample
            .push_back(u64::try_from(duration.as_micros()).unwrap_or(u64::MAX));
        self.bytes = self.bytes.saturating_add(payload as u64);
    }
    pub fn failed(&mut self) {
        self.aborted = self.aborted.saturating_add(1);
    }
    pub fn snapshot(&self) -> Snapshot {
        let mut v: Vec<u64> = self.sample.iter().copied().collect();
        v.sort_unstable();
        let q = |p: usize| {
            v.get((p * v.len()).div_ceil(100).saturating_sub(1))
                .copied()
        };
        Snapshot {
            route: self.route,
            samples: v.len(),
            p50_us: q(50),
            p95_us: q(95),
            payload_bytes: self.bytes,
            aborted: self.aborted,
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn no_sample_differs_from_zero_and_switches_do_not_mix_routes() {
        let mut s = RollingStats::default();
        s.switch(Route::Local);
        assert_eq!(s.snapshot().p95_us, None);
        s.observe(std::time::Duration::ZERO, 10);
        assert_eq!(s.snapshot().p95_us, Some(0));
        s.switch(Route::Relay);
        assert_eq!(s.snapshot().p95_us, None);
    }
    #[test]
    fn nearest_rank_bounded_window_and_end_to_end_payload() {
        let mut s = RollingStats::default();
        s.switch(Route::Local);
        for i in 1..=130 {
            s.observe(std::time::Duration::from_micros(i), 64);
        }
        s.failed();
        assert_eq!(
            s.snapshot(),
            Snapshot {
                route: Route::Local,
                samples: 120,
                p50_us: Some(70),
                p95_us: Some(124),
                payload_bytes: 130 * 64,
                aborted: 1
            }
        );
    }
}
