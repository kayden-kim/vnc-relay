// attach: crates/app/src/management.rs::test_support
//! Generated login, limiter and admin-session sequences against the real `AdminAuth`
//! (FV-083–088, 090, 102, 136). Expected values come from small reference models of
//! management.md §3.0 and management-api-v1 §1.4–§1.5 that keep their own history.

use std::collections::{HashMap, HashSet};

use vnc_relay_domain::login_limit::LimitScope;

use super::*;
use crate::events::{Event, LoginFailReason};
use crate::management::AuthError;
use crate::ports::AdminSessionSource;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }
}

fn ms(value: u64) -> Duration {
    Duration::from_millis(value)
}

const NAMES: [&str; 3] = ["alice", "bob", "ghost"];
const WRONG: &str = "wrong-password-1";

fn right_password(who: usize) -> Option<&'static str> {
    [Some(PASSWORD), Some(OTHER_PASSWORD), None][who]
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Key {
    Account(usize),
    Source(u8),
}

/// Failures counted since the last lock of a key, and every lock start of the key.
#[derive(Default)]
struct Limits {
    counted: HashMap<Key, Vec<Duration>>,
    locks: HashMap<Key, Vec<Duration>>,
}

impl Limits {
    fn lock_start(&self, key: Key, at: Duration, lockout: Duration) -> Option<Duration> {
        self.locks
            .get(&key)?
            .iter()
            .copied()
            .find(|start| *start <= at && at < *start + lockout)
    }

    /// Counts one failure. Returns (a lock starts, a failure exactly one window old was
    /// left out and would otherwise have started the lock).
    fn count(&mut self, key: Key, at: Duration, window: Duration, limit: usize) -> (bool, bool) {
        let history = self.counted.entry(key).or_default();
        history.push(at);
        let recent = history.iter().filter(|f| at - **f < window).count();
        let inclusive = history.iter().filter(|f| at - **f <= window).count();
        let starts = recent > limit;
        if starts {
            history.clear();
            self.locks.entry(key).or_default().push(at);
        }
        (starts, !starts && inclusive > limit)
    }
}

#[test]
fn fv_auth_login_limit_generated_sequences() {
    let cases = if crate::fv::extended() { 3000 } else { 300 };
    for seed in 1..=cases {
        let mut rng = Rng::new(seed);
        let account_limit = 1 + rng.below(3) as u32;
        let source_limit = 1 + rng.below(3) as u32;
        let window = secs(2 + rng.below(4));
        let lockout = secs(2 + rng.below(6));
        let h = harness_with(
            admin_session::Policy::new(secs(100_000), secs(100_000)),
            login_limit::Policy::new(account_limit, source_limit, window, lockout),
        );
        let mut model = Limits::default();
        let mut now = Duration::ZERO;
        for step in 0..40 {
            now += secs(rng.below(3));
            h.clock.set(now);
            let who = rng.below(3) as usize;
            let source = 1 + rng.below(2) as u8;
            let correct = rng.below(3) == 0 && right_password(who).is_some();
            let password = if correct {
                right_password(who).unwrap_or(WRONG)
            } else {
                WRONG
            };
            let context = format!("seed {seed} step {step}");
            let account_lock = model.lock_start(Key::Account(who), now, lockout);
            let source_lock = model.lock_start(Key::Source(source), now, lockout);
            let sessions = h.auth.live_sessions();
            let seen = h.events.all().len();

            let result = h.auth.login(NAMES[who], password, peer(source), None);
            let events = h.events.all().split_off(seen);

            if account_lock.is_some() || source_lock.is_some() {
                let scope = if account_lock.is_some() {
                    LimitScope::Account
                } else {
                    LimitScope::Source
                };
                assert!(matches!(result, Err(AuthError::LoginFailed)), "{context}");
                assert_eq!(h.auth.live_sessions(), sessions, "{context}");
                assert!(
                    matches!(
                        events.as_slice(),
                        [Event::AdminLoginFailed { reason: LoginFailReason::Limited, scope: got, .. }]
                            if *got == Some(scope)
                    ),
                    "{context}: {events:?}"
                );
                if correct {
                    crate::fv::hit("084");
                    if account_lock == Some(now) || source_lock == Some(now) {
                        crate::fv::hit("084/B1");
                    }
                }
                if account_lock.is_some() != source_lock.is_some() {
                    crate::fv::hit("085");
                }
            } else if correct {
                let login = result.unwrap_or_else(|error| panic!("{context}: {error:?}"));
                assert!(
                    h.auth.authorize(Some(login.token.as_str())).is_ok(),
                    "{context}"
                );
                assert_eq!(h.auth.live_sessions(), sessions + 1, "{context}");
                assert!(
                    matches!(events.as_slice(), [Event::AdminLoginSucceeded { .. }]),
                    "{context}: {events:?}"
                );
            } else {
                assert!(matches!(result, Err(AuthError::LoginFailed)), "{context}");
                assert_eq!(h.auth.live_sessions(), sessions, "{context}");
                let (account_starts, account_edge) =
                    model.count(Key::Account(who), now, window, account_limit as usize);
                let (source_starts, source_edge) =
                    model.count(Key::Source(source), now, window, source_limit as usize);
                let started: Vec<LimitScope> = events
                    .iter()
                    .filter_map(|event| match event {
                        Event::AdminLoginLimited {
                            scope,
                            lockout_secs,
                            ..
                        } => {
                            assert_eq!(*lockout_secs, lockout.as_secs(), "{context}");
                            Some(*scope)
                        }
                        _ => None,
                    })
                    .collect();
                let mut expected = Vec::new();
                if account_starts {
                    expected.push(LimitScope::Account);
                }
                if source_starts {
                    expected.push(LimitScope::Source);
                }
                assert_eq!(started, expected, "{context}");
                crate::fv::hit("083");
                if account_edge || source_edge {
                    crate::fv::hit("083/B1");
                }
            }
        }
    }
}

fn attempt(h: &Harness, account: &str, password: &str, source: u8) -> bool {
    match h.auth.login(account, password, peer(source), None) {
        Ok(_) => true,
        Err(AuthError::LoginFailed) => false,
        Err(other) => panic!("{other:?}"),
    }
}

/// The failure that is exactly one window old does not count; one millisecond younger does.
#[test]
fn fv_auth_login_limit_window_edge() {
    let largest = if crate::fv::extended() { 40 } else { 8 };
    for limit in 1..=largest {
        for window in [2_u64, 60, 900, 86_400] {
            for gap in [window * 1000 - 1, window * 1000, window * 1000 + 1] {
                for by_account in [true, false] {
                    let (account_limit, source_limit) = if by_account {
                        (limit, 100_000)
                    } else {
                        (100_000, limit)
                    };
                    let h = harness_with(
                        session_policy(),
                        login_limit::Policy::new(
                            account_limit,
                            source_limit,
                            secs(window),
                            secs(900),
                        ),
                    );
                    for _ in 0..limit {
                        assert!(!attempt(&h, "alice", WRONG, 1));
                    }
                    h.clock.set(ms(gap));
                    assert!(!attempt(&h, "alice", WRONG, 1));
                    let locked = gap < window * 1000;
                    assert_eq!(
                        !attempt(&h, "alice", PASSWORD, 1),
                        locked,
                        "F={limit} W={window} gap={gap}ms by_account={by_account}"
                    );
                    crate::fv::hit("083");
                    if gap == window * 1000 {
                        crate::fv::hit("083/B1");
                    }
                }
            }
        }
    }
}

/// Right after the lock, at its last millisecond and at its end.
#[test]
fn fv_auth_lock_refuses_right_password_until_its_end() {
    for limit in 1..=6_u32 {
        for lockout in [60_u64, 61, 900, 86_400] {
            for offset in [0, 1, lockout * 1000 - 1, lockout * 1000] {
                let h = harness_with(
                    admin_session::Policy::new(secs(200_000), secs(200_000)),
                    login_limit::Policy::new(limit, 100_000, secs(60), secs(lockout)),
                );
                for _ in 0..=limit {
                    assert!(!attempt(&h, "alice", WRONG, 1));
                }
                h.clock.set(ms(offset));
                let locked = offset < lockout * 1000;
                assert_eq!(
                    attempt(&h, "alice", PASSWORD, 1),
                    !locked,
                    "F={limit} L={lockout} at={offset}ms"
                );
                assert_eq!(h.auth.live_sessions(), usize::from(!locked));
                if locked {
                    crate::fv::hit("084");
                    if offset == 0 {
                        crate::fv::hit("084/B1");
                    }
                }
            }
        }
    }
}

/// Only one of the two keys is locked: the other account on that source, or the same
/// account from another source, is refused; unrelated pairs are not.
#[test]
fn fv_auth_either_locked_key_refuses() {
    for limit in 1..=6_u32 {
        for source in 1..=4_u8 {
            let other = source + 10;
            for by_account in [true, false] {
                let (account_limit, source_limit) = if by_account {
                    (limit, 100_000)
                } else {
                    (100_000, limit)
                };
                let h = harness_with(
                    session_policy(),
                    login_limit::Policy::new(account_limit, source_limit, secs(900), secs(900)),
                );
                for _ in 0..=limit {
                    assert!(!attempt(&h, "alice", WRONG, source));
                }
                if by_account {
                    assert!(!attempt(&h, "alice", PASSWORD, other));
                    assert!(attempt(&h, "bob", OTHER_PASSWORD, source));
                } else {
                    assert!(!attempt(&h, "bob", OTHER_PASSWORD, source));
                    assert!(!attempt(&h, "ghost", WRONG, source));
                    assert!(attempt(&h, "alice", PASSWORD, other));
                }
                crate::fv::hit("085 085/B1");
            }
        }
    }
}

#[test]
fn fv_auth_session_table_generated_sequences() {
    let cases = if crate::fv::extended() { 1500 } else { 150 };
    for seed in 1..=cases {
        let mut rng = Rng::new(seed);
        let h = harness_with(
            admin_session::Policy::new(secs(100_000), secs(100_000)),
            login_limit::Policy::new(100_000, 100_000, secs(900), secs(900)),
        );
        let mut issued: Vec<String> = Vec::new();
        let mut live: HashSet<String> = HashSet::new();
        for step in 0..30 {
            let context = format!("seed {seed} step {step}");
            let prior: Option<String> = match rng.below(5) {
                0 => None,
                1 => Some("not-a-token".to_owned()),
                2 => Some("0".repeat(64)),
                _ if issued.is_empty() => None,
                _ => Some(issued[rng.below(issued.len() as u64) as usize].clone()),
            };
            let prior_live = prior.as_ref().is_some_and(|token| live.contains(token));
            match rng.below(4) {
                0 | 1 => {
                    let who = rng.below(2) as usize;
                    let password = right_password(who).unwrap_or(WRONG);
                    let login = h
                        .auth
                        .login(NAMES[who], password, peer(1), prior.as_deref())
                        .unwrap_or_else(|error| panic!("{context}: {error:?}"));
                    if let Some(prior) = prior.as_ref().filter(|_| prior_live) {
                        live.remove(prior);
                        assert!(h.auth.authorize(Some(prior)).is_err(), "{context}");
                        crate::fv::hit("087");
                    }
                    let token = login.token.as_str().to_owned();
                    assert!(!issued.contains(&token), "{context}");
                    live.insert(token.clone());
                    issued.push(token);
                }
                2 => {
                    let unknown = h
                        .auth
                        .login("ghost", PASSWORD, peer(1), prior.as_deref())
                        .err();
                    let wrong = h
                        .auth
                        .login("alice", WRONG, peer(1), prior.as_deref())
                        .err();
                    assert_eq!(unknown, Some(AuthError::LoginFailed), "{context}");
                    assert_eq!(wrong, unknown, "{context}");
                    crate::fv::hit("086");
                    if let Some(prior) = prior.as_ref().filter(|_| prior_live) {
                        assert!(h.auth.authorize(Some(prior)).is_ok(), "{context}");
                        crate::fv::hit("086/B1");
                    }
                }
                _ => {
                    if let Some(prior) = prior.as_ref().filter(|_| prior_live) {
                        let admin = h
                            .auth
                            .authorize(Some(prior))
                            .unwrap_or_else(|error| panic!("{context}: {error:?}"));
                        h.auth.logout(&admin);
                        live.remove(prior);
                        assert!(h.auth.authorize(Some(prior)).is_err(), "{context}");
                        if !live.is_empty() {
                            crate::fv::hit("090");
                        }
                    }
                }
            }
            for token in &issued {
                assert_eq!(
                    h.auth.authorize(Some(token)).is_ok(),
                    live.contains(token),
                    "{context}"
                );
            }
            assert_eq!(h.auth.live_sessions(), live.len(), "{context}");
        }
    }
}

/// An authorized request whose session ends before it asks for acceptance.
#[test]
fn fv_auth_ended_session_cannot_accept_a_command() {
    let cases = if crate::fv::extended() { 400 } else { 60 };
    for seed in 1..=cases {
        let mut rng = Rng::new(seed);
        let h = harness();
        let first = h
            .auth
            .login("alice", PASSWORD, peer(1), None)
            .unwrap_or_else(|error| panic!("{error:?}"));
        let other = h
            .auth
            .login("bob", OTHER_PASSWORD, peer(2), None)
            .unwrap_or_else(|error| panic!("{error:?}"));
        let mut admin = h
            .auth
            .authorize(Some(first.token.as_str()))
            .unwrap_or_else(|error| panic!("{error:?}"));
        let action = rng.below(4);
        match action {
            0 => {
                let who = rng.below(2) as usize;
                h.auth
                    .login(
                        NAMES[who],
                        right_password(who).unwrap_or(WRONG),
                        peer(1),
                        Some(first.token.as_str()),
                    )
                    .unwrap_or_else(|error| panic!("{error:?}"));
            }
            1 => {
                let again = h
                    .auth
                    .authorize(Some(first.token.as_str()))
                    .unwrap_or_else(|error| panic!("{error:?}"));
                h.auth.logout(&again);
            }
            2 => {
                let again = h
                    .auth
                    .authorize(Some(other.token.as_str()))
                    .unwrap_or_else(|error| panic!("{error:?}"));
                h.auth.logout(&again);
            }
            _ => {}
        }
        let mut ran = 0;
        let accepted = h.auth.accept(&mut admin, || {
            ran += 1;
            Some(())
        });
        if action < 2 {
            assert!(
                matches!(accepted, Err(AuthError::Unauthenticated)),
                "seed {seed}"
            );
            assert_eq!(ran, 0, "seed {seed}");
        } else {
            assert_eq!(accepted, Ok(Some(())), "seed {seed}");
            assert_eq!(ran, 1, "seed {seed}");
        }
        match action {
            0 => crate::fv::hit("087 087/B1"),
            1 => crate::fv::hit("090 090/B1"),
            2 => crate::fv::hit("090"),
            _ => crate::fv::hit("102"),
        }
    }
}

/// The session is live while `now < min(last extension + Si, issue + Sa)`.
#[test]
fn fv_auth_idle_extension_is_capped_by_absolute_deadline() {
    let cases = if crate::fv::extended() { 3000 } else { 300 };
    for seed in 1..=cases {
        let mut rng = Rng::new(seed);
        let idle = 100 * (1 + rng.below(8));
        let max = idle + 100 * rng.below(20);
        let h = harness_with(
            admin_session::Policy::new(ms(idle), ms(max)),
            limit_policy(),
        );
        let issued = rng.below(5000);
        h.clock.set(ms(issued));
        let token = h
            .auth
            .login("alice", PASSWORD, peer(1), None)
            .unwrap_or_else(|error| panic!("{error:?}"))
            .token;
        let absolute = issued + max;
        let mut deadline = (issued + idle).min(absolute);
        let mut now = issued;
        for step in 0..60 {
            let context = format!("seed {seed} step {step} Si={idle} Sa={max}");
            now += match rng.below(8) {
                0 => deadline.saturating_sub(now),
                1..=4 => deadline.saturating_sub(now).saturating_sub(1),
                _ => rng.below(idle),
            };
            h.clock.set(ms(now));
            let admin = h.auth.authorize(Some(token.as_str()));
            if now >= deadline {
                assert!(admin.is_err(), "{context}");
                crate::fv::hit("088");
                break;
            }
            let mut admin = admin.unwrap_or_else(|error| panic!("{context}: {error:?}"));
            // Sometimes the session runs out between authorization and the extension.
            if rng.below(8) == 0 {
                now = deadline + rng.below(3);
                h.clock.set(ms(now));
            }
            h.auth.touch(&mut admin);
            if now >= deadline {
                assert!(h.auth.authorize(Some(token.as_str())).is_err(), "{context}");
                crate::fv::hit("088");
                break;
            }
            deadline = (now + idle).min(absolute);
            let view = h
                .auth
                .authorize(Some(token.as_str()))
                .unwrap_or_else(|error| panic!("{context}: {error:?}"));
            assert_eq!(
                view.session().idle_expires_at,
                base_wall() + ms(deadline),
                "{context}"
            );
            assert_eq!(
                view.session().absolute_expires_at,
                base_wall() + ms(absolute),
                "{context}"
            );
            crate::fv::hit("088");
            if now + 1 == absolute {
                crate::fv::hit("088/B1");
            }
        }
    }
}

/// Keeps a session busy up to one millisecond before Sa, extends it there, and finds it
/// gone at Sa.
#[test]
fn fv_auth_extension_just_before_absolute_deadline() {
    for idle in [2_u64, 7, 100, 1000] {
        for max in [
            idle,
            idle + 1,
            idle * 2 - 1,
            idle * 2,
            idle * 5 + 3,
            idle * 9,
        ] {
            let h = harness_with(
                admin_session::Policy::new(ms(idle), ms(max)),
                limit_policy(),
            );
            let token = h
                .auth
                .login("alice", PASSWORD, peer(1), None)
                .unwrap_or_else(|error| panic!("{error:?}"))
                .token;
            let mut now = 0;
            while now < max - 1 {
                now = (now + idle - 1).min(max - 1);
                h.clock.set(ms(now));
                let mut admin = h
                    .auth
                    .authorize(Some(token.as_str()))
                    .unwrap_or_else(|error| panic!("Si={idle} Sa={max} at {now}: {error:?}"));
                h.auth.touch(&mut admin);
                assert!(admin.session().idle_expires_at <= base_wall() + ms(max));
            }
            h.clock.set(ms(max));
            assert!(
                h.auth.authorize(Some(token.as_str())).is_err(),
                "Si={idle} Sa={max}"
            );
            crate::fv::hit("088 088/B1");
        }
    }
}

struct Modelled {
    token: String,
    absolute: u64,
    deadline: u64,
    logged_out: bool,
}

/// The count at query time leaves out expired entries that nothing has pruned yet and
/// logged-out entries.
#[test]
fn fv_auth_live_count_generated_sequences() {
    const IDLE: u64 = 500;
    const MAX: u64 = 1300;
    let cases = if crate::fv::extended() { 1500 } else { 150 };
    for seed in 1..=cases {
        let mut rng = Rng::new(seed);
        let h = harness_with(
            admin_session::Policy::new(ms(IDLE), ms(MAX)),
            limit_policy(),
        );
        let mut sessions: Vec<Modelled> = Vec::new();
        let mut now = 0;
        // Every login and authorization prunes the table.
        let mut pruned_at = 0;
        for step in 0..50 {
            let context = format!("seed {seed} step {step}");
            match rng.below(5) {
                0 => {
                    let token = h
                        .auth
                        .login("alice", PASSWORD, peer(1), None)
                        .unwrap_or_else(|error| panic!("{context}: {error:?}"))
                        .token;
                    sessions.push(Modelled {
                        token: token.as_str().to_owned(),
                        absolute: now + MAX,
                        deadline: now + IDLE,
                        logged_out: false,
                    });
                    pruned_at = now;
                }
                1 | 2 if !sessions.is_empty() => {
                    let index = rng.below(sessions.len() as u64) as usize;
                    let logout = rng.below(2) == 0;
                    let session = &mut sessions[index];
                    pruned_at = now;
                    if let Ok(mut admin) = h.auth.authorize(Some(&session.token)) {
                        assert!(!session.logged_out && now < session.deadline, "{context}");
                        if logout {
                            h.auth.logout(&admin);
                            session.logged_out = true;
                        } else {
                            h.auth.touch(&mut admin);
                            session.deadline = (now + IDLE).min(session.absolute);
                        }
                    }
                }
                _ => {
                    now += rng.below(400);
                    h.clock.set(ms(now));
                }
            }
            let expected = sessions
                .iter()
                .filter(|s| !s.logged_out && now < s.deadline)
                .count();
            assert_eq!(h.auth.live_sessions(), expected, "{context}");
            crate::fv::hit("136");
            let unpruned = sessions
                .iter()
                .any(|s| !s.logged_out && s.deadline > pruned_at && s.deadline <= now);
            if unpruned || sessions.iter().any(|s| s.logged_out) {
                crate::fv::hit("136/B1");
            }
        }
    }
}
