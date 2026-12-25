//! Fixed-cadence empty Pings and bounded oldest-first Pong deadlines (Q84).

use std::pin::Pin;
use std::task::Context;
use std::time::Duration;

use tokio::time::{self, Instant, Sleep};
use vnc_relay_application::settings::KeepaliveSettings;

// ceil(300 / 5) + 1, from config-v3 §1.7. No per-Ping allocation.
const MAX_DEADLINES: usize = 61;

pub(super) struct Keepalive {
    interval: Duration,
    timeout: Duration,
    next_ping: Instant,
    deadlines: [Option<Instant>; MAX_DEADLINES],
    head: usize,
    len: usize,
    limit: usize,
    timer: Pin<Box<Sleep>>,
    pub(super) pending_ping: Option<u8>,
    pub(super) expired: bool,
}

impl Keepalive {
    pub(super) fn new(settings: KeepaliveSettings) -> Self {
        let next_ping = Instant::now() + settings.ws_ping;
        Self {
            interval: settings.ws_ping,
            timeout: settings.ws_pong_timeout,
            next_ping,
            deadlines: [None; MAX_DEADLINES],
            head: 0,
            len: 0,
            limit: settings
                .ws_pong_timeout
                .as_nanos()
                .div_ceil(settings.ws_ping.as_nanos()) as usize
                + 1,
            timer: Box::pin(time::sleep_until(next_ping)),
            pending_ping: None,
            expired: false,
        }
    }

    pub(super) fn pong(&mut self) {
        if self.len > 0 {
            self.deadlines[self.head] = None;
            self.head = (self.head + 1) % self.limit;
            self.len -= 1;
        }
    }

    pub(super) fn sent(&mut self, now: Instant) {
        self.pending_ping = None;
        if self.expired_at(now) {
            // The next poll reports it. Recording this Ping could wrap onto it.
            return;
        }
        // A Ping held back past the next tick uses that tick up. At most one
        // Ping per interval keeps the outstanding deadlines within `limit`.
        self.skip_ticks(now);
        self.deadlines[(self.head + self.len) % self.limit] = Some(now + self.timeout);
        self.len += 1;
    }

    fn expired_at(&self, now: Instant) -> bool {
        self.deadlines[self.head].is_some_and(|deadline| now >= deadline)
    }

    /// Moves `next_ping` past `now` without shifting the cadence to traffic or
    /// Pong time. Returns whether a tick was due.
    fn skip_ticks(&mut self, now: Instant) -> bool {
        let due = now >= self.next_ping;
        if due {
            let remainder =
                now.duration_since(self.next_ping).as_nanos() % self.interval.as_nanos();
            self.next_ping = now + self.interval - Duration::from_nanos(remainder as u64);
        }
        due
    }

    /// Schedules the next Ping and checks the oldest Pong deadline. Returns
    /// `true` only on the call that first finds that deadline passed, so the
    /// caller counts each dead connection once (metrics-v1
    /// `vnc_relay.websocket.ping_timeouts`).
    pub(super) fn poll(&mut self, cx: &mut Context<'_>) -> bool {
        loop {
            let now = Instant::now();
            if self.expired_at(now) {
                let first = !self.expired;
                self.expired = true;
                return first;
            }
            if self.skip_ticks(now) && self.pending_ping.is_none() {
                self.pending_ping = Some(0);
            }
            let wake = self.deadlines[self.head]
                .map_or(self.next_ping, |oldest| oldest.min(self.next_ping));
            if self.timer.deadline() != wake {
                self.timer.as_mut().reset(wake);
            }
            // A timer that fires here registers no wake, so act on it now. The
            // next pass expires or moves `next_ping` past this wake time.
            if self.timer.as_mut().poll(cx).is_pending() {
                return false;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::Waker;

    fn settings(ping: u64, pong: u64) -> KeepaliveSettings {
        KeepaliveSettings {
            tcp_idle: Duration::from_secs(60),
            tcp_interval: Duration::from_secs(10),
            tcp_probes: 6,
            ws_ping: Duration::from_secs(ping),
            ws_pong_timeout: Duration::from_secs(pong),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn fixed_ticks_bound_fifo_and_pong_removes_only_oldest() {
        let mut kw = Keepalive::new(settings(5, 16));
        let waker = Waker::noop();
        let mut cx = Context::from_waker(waker);
        assert_eq!(kw.limit, 5);
        kw.pong();
        assert_eq!(kw.len, 0, "unsolicited Pong does nothing");
        let epoch = Instant::now();
        for tick in 1..=3 {
            tokio::time::advance(Duration::from_secs(5)).await;
            kw.poll(&mut cx);
            assert_eq!(kw.pending_ping, Some(0));
            kw.sent(Instant::now());
            assert_eq!(kw.len, tick);
            assert!(kw.len <= kw.limit);
        }
        assert_eq!(kw.deadlines[kw.head], Some(epoch + Duration::from_secs(21)));
        kw.pong();
        assert_eq!(kw.len, 2);
        assert_eq!(kw.deadlines[kw.head], Some(epoch + Duration::from_secs(26)));
        tokio::time::advance(Duration::from_secs(5)).await;
        kw.poll(&mut cx);
        kw.sent(Instant::now());
        assert_eq!(kw.next_ping, epoch + Duration::from_secs(25));
        tokio::time::advance(Duration::from_secs(6)).await;
        kw.poll(&mut cx);
        assert!(
            kw.expired,
            "second Ping's original deadline is not extended"
        );
    }

    #[tokio::test(start_paused = true)]
    async fn prompt_pongs_keep_idle_connections_alive_and_wrap_the_bounded_fifo() {
        let mut kw = Keepalive::new(settings(5, 300));
        let mut cx = Context::from_waker(Waker::noop());
        assert_eq!(kw.limit, MAX_DEADLINES);
        for _ in 0..150 {
            tokio::time::advance(Duration::from_secs(5)).await;
            kw.poll(&mut cx);
            assert!(!kw.expired);
            kw.sent(Instant::now());
            kw.pong();
            assert_eq!(kw.len, 0);
        }
        // With no Pong, expiry wins at equality with the next scheduled tick.
        kw.sent(Instant::now());
        tokio::time::advance(Duration::from_secs(300)).await;
        kw.poll(&mut cx);
        assert!(kw.expired);
    }
}

#[cfg(test)]
mod capacity_tests {
    use super::*;
    use std::task::Waker;

    #[tokio::test(start_paused = true)]
    async fn maximum_configured_fifo_expires_before_it_can_grow_past_its_bound() {
        let mut kw = Keepalive::new(KeepaliveSettings {
            tcp_idle: Duration::from_secs(60),
            tcp_interval: Duration::from_secs(10),
            tcp_probes: 6,
            ws_ping: Duration::from_secs(5),
            ws_pong_timeout: Duration::from_secs(300),
        });
        let mut cx = Context::from_waker(Waker::noop());
        for count in 1..=60 {
            tokio::time::advance(Duration::from_secs(5)).await;
            kw.poll(&mut cx);
            assert!(!kw.expired);
            kw.sent(Instant::now());
            assert_eq!(kw.len, count);
            assert!(kw.len < kw.limit);
        }
        tokio::time::advance(Duration::from_secs(5)).await;
        kw.poll(&mut cx);
        assert!(kw.expired);
        assert_eq!(kw.len, 60);
    }

    /// spec: websocket.md:WS-026 partial
    #[tokio::test(start_paused = true)]
    async fn a_ping_flushed_after_the_next_tick_cannot_displace_the_oldest_deadline() {
        let mut kw = Keepalive::new(KeepaliveSettings {
            tcp_idle: Duration::from_secs(60),
            tcp_interval: Duration::from_secs(10),
            tcp_probes: 6,
            ws_ping: Duration::from_secs(5),
            ws_pong_timeout: Duration::from_secs(300),
        });
        let epoch = Instant::now();
        let mut cx = Context::from_waker(Waker::noop());
        tokio::time::advance(Duration::from_millis(9_999)).await;
        kw.poll(&mut cx);
        assert_eq!(kw.pending_ping, Some(0), "the tick at 5 s is still blocked");
        // The flush of that Ping completes just after the tick at 10 s.
        tokio::time::advance(Duration::from_millis(2)).await;
        kw.sent(Instant::now());
        let oldest = Some(epoch + Duration::from_millis(310_001));
        kw.poll(&mut cx);
        assert_eq!(kw.pending_ping, None, "one Ping per tick interval");
        for tick in 3..=62 {
            let at = epoch + Duration::from_secs(tick * 5);
            tokio::time::advance(at - Instant::now()).await;
            kw.poll(&mut cx);
            assert!(!kw.expired, "{tick}");
            assert_eq!(kw.pending_ping, Some(0), "{tick}");
            kw.sent(Instant::now());
            assert!(kw.len <= kw.limit, "{tick}");
            assert_eq!(kw.deadlines[kw.head], oldest, "{tick}");
        }
        tokio::time::advance(Duration::from_millis(1)).await;
        kw.poll(&mut cx);
        assert!(kw.expired, "the oldest Pong is due at 310.001 s");
    }

    #[tokio::test(start_paused = true)]
    async fn a_ping_flushed_past_the_oldest_deadline_does_not_hide_the_expiry() {
        let mut kw = Keepalive::new(KeepaliveSettings {
            tcp_idle: Duration::from_secs(60),
            tcp_interval: Duration::from_secs(10),
            tcp_probes: 6,
            ws_ping: Duration::from_secs(5),
            ws_pong_timeout: Duration::from_secs(5),
        });
        let mut cx = Context::from_waker(Waker::noop());
        for _ in 0..2 {
            kw.sent(Instant::now());
        }
        assert_eq!(kw.len, kw.limit);
        tokio::time::advance(Duration::from_secs(5)).await;
        kw.sent(Instant::now());
        kw.poll(&mut cx);
        assert!(kw.expired);
    }
}
