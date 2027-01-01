// attach: crates/domain/src/budget.rs
//! FV-192, FV-193: the budget against a permit counter, sequentially and with
//! threads that race for the last places.
use super::*;
use std::sync::Barrier;
use std::sync::atomic::{AtomicU32, Ordering};

struct Rng(u64);

impl Rng {
    fn below(&mut self, n: u64) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        (z ^ (z >> 31)) % n
    }
}

#[test]
fn fv_network_budget_sequences_match_a_permit_counter() {
    let mut rng = Rng(0x192);
    for _ in 0..if crate::fv::extended() { 5_000 } else { 200 } {
        let budget = ConnectionBudget::new();
        let mut held = Vec::new();
        for _ in 0..1 + rng.below(40) {
            if rng.below(3) == 0 && !held.is_empty() {
                let at = usize::try_from(rng.below(held.len() as u64)).unwrap();
                drop(held.swap_remove(at));
            } else {
                let limit = u32::try_from(rng.below(6)).unwrap();
                let free = held.len() < limit as usize;
                let permit = budget.try_acquire(limit);
                assert_eq!(permit.is_some(), free, "held {} limit {limit}", held.len());
                held.extend(permit);
                crate::fv::hit("192");
            }
            assert_eq!(budget.current() as usize, held.len());
            crate::fv::hit("193");
        }
        drop(held);
        assert_eq!(budget.current(), 0);
    }
}

#[test]
fn fv_network_racing_takes_fill_exactly_the_free_places() {
    let mut rng = Rng(0x1192);
    for round in 0..if crate::fv::extended() { 3_000 } else { 200 } {
        // Every fourth round is the boundary: two takers, one place.
        let (limit, takers) = if round % 4 == 0 {
            (1, 2)
        } else {
            let limit = 1 + u32::try_from(rng.below(4)).unwrap();
            (
                limit,
                limit as usize + 1 + usize::try_from(rng.below(4)).unwrap(),
            )
        };
        let budget = ConnectionBudget::new();
        let start = Barrier::new(takers);
        let permits: Vec<Option<Permit>> = std::thread::scope(|scope| {
            let workers: Vec<_> = (0..takers)
                .map(|_| {
                    scope.spawn(|| {
                        start.wait();
                        budget.try_acquire(limit)
                    })
                })
                .collect();
            workers.into_iter().map(|w| w.join().unwrap()).collect()
        });
        assert_eq!(permits.iter().flatten().count(), limit as usize);
        assert_eq!(budget.current(), limit);
        drop(permits);
        assert_eq!(budget.current(), 0);
        crate::fv::hit(if limit == 1 && takers == 2 {
            "192 192/B1 193"
        } else {
            "192 193"
        });
    }
}

#[test]
fn fv_network_churning_threads_never_hold_more_than_the_limit() {
    let mut rng = Rng(0x2192);
    for _ in 0..if crate::fv::extended() { 200 } else { 20 } {
        let limit = 1 + u32::try_from(rng.below(5)).unwrap();
        let budget = ConnectionBudget::new();
        // Raised after a take and lowered before the drop, so it never exceeds
        // the number of permits really held.
        let holding = AtomicU32::new(0);
        std::thread::scope(|scope| {
            for _ in 0..8 {
                scope.spawn(|| {
                    for _ in 0..300 {
                        if let Some(permit) = budget.try_acquire(limit) {
                            assert!(holding.fetch_add(1, Ordering::SeqCst) < limit);
                            std::thread::yield_now();
                            holding.fetch_sub(1, Ordering::SeqCst);
                            drop(permit);
                        }
                        assert!(budget.current() <= limit);
                    }
                });
            }
        });
        assert_eq!(budget.current(), 0);
        crate::fv::hit("192 193");
    }
}
