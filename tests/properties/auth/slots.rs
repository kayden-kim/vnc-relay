// attach: crates/adapters/src/management_http/session_api.rs
//! Generated submit, drop and finish sequences on the real `check_in_slot` (FV-082).
//! The model is a FIFO queue in front of N slots; a started check keeps its slot until
//! it ends, whether or not its request still exists.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::time::Duration;

use tokio::sync::Semaphore;
use tokio::task::JoinHandle;

use super::*;

struct Rng(u64);

impl Rng {
    fn below(&mut self, bound: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % bound
    }
}

struct Request {
    task: Option<JoinHandle<Option<usize>>>,
    release: mpsc::Sender<()>,
}

#[derive(Default)]
struct Running {
    started: std::sync::Mutex<Vec<usize>>,
    now: AtomicUsize,
    most: AtomicUsize,
}

fn submit(slots: &Arc<Semaphore>, running: &Arc<Running>, id: usize) -> Request {
    let (release, released) = mpsc::channel::<()>();
    let running = Arc::clone(running);
    let task = tokio::spawn(check_in_slot(Arc::clone(slots), move || {
        let now = running.now.fetch_add(1, Ordering::SeqCst) + 1;
        running.most.fetch_max(now, Ordering::SeqCst);
        running.started.lock().expect("started").push(id);
        let _ = released.recv();
        running.now.fetch_sub(1, Ordering::SeqCst);
        id
    }));
    Request {
        task: Some(task),
        release,
    }
}

/// Waits until exactly the modelled checks have started and no other one follows.
async fn settle(running: &Running, expected: &[usize], context: &str) {
    for _ in 0..2000 {
        if running.started.lock().expect("started").len() >= expected.len() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(1)).await;
    }
    for _ in 0..8 {
        tokio::task::yield_now().await;
    }
    let mut started = running.started.lock().expect("started").clone();
    started.sort_unstable();
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    assert_eq!(started, expected, "{context}");
}

#[tokio::test]
async fn fv_auth_slot_is_held_until_the_check_ends() {
    let cases: u64 = if crate::fv::extended() { 600 } else { 80 };
    for seed in 1..=cases {
        let mut rng = Rng(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        let size = 1 + rng.below(3) as usize;
        let slots = Arc::new(Semaphore::new(size));
        let running = Arc::new(Running::default());
        let mut requests: Vec<Request> = Vec::new();
        // Model: every check ever started, the unfinished ones, and the waiting queue.
        let mut started: Vec<usize> = Vec::new();
        let mut busy: Vec<usize> = Vec::new();
        let mut waiting: VecDeque<usize> = VecDeque::new();
        for step in 0..24 {
            let context = format!("seed {seed} step {step} slots {size}");
            let mut dropped_running = false;
            match rng.below(4) {
                0 | 1 => {
                    let id = requests.len();
                    requests.push(submit(&slots, &running, id));
                    // Let the request reach the semaphore before the next one.
                    tokio::task::yield_now().await;
                    if busy.len() < size {
                        busy.push(id);
                        started.push(id);
                    } else {
                        waiting.push_back(id);
                    }
                }
                2 => {
                    let open: Vec<usize> = (0..requests.len())
                        .filter(|id| requests[*id].task.is_some())
                        .filter(|id| busy.contains(id) || waiting.contains(id))
                        .collect();
                    if !open.is_empty() {
                        let id = open[rng.below(open.len() as u64) as usize];
                        let task = requests[id].task.take().expect("open");
                        task.abort();
                        assert!(task.await.expect_err("aborted").is_cancelled());
                        waiting.retain(|other| *other != id);
                        dropped_running = busy.contains(&id);
                    }
                }
                _ => {
                    if !busy.is_empty() {
                        let id = busy.remove(rng.below(busy.len() as u64) as usize);
                        requests[id].release.send(()).expect("running check");
                        if let Some(task) = requests[id].task.take() {
                            assert_eq!(task.await.expect("join"), Some(id), "{context}");
                        }
                        // The permit returns when the blocking closure ends.
                        for _ in 0..2000 {
                            let free = size - busy.len();
                            if waiting.is_empty() && slots.available_permits() == free {
                                break;
                            }
                            if !waiting.is_empty()
                                && running.started.lock().expect("started").len() > started.len()
                            {
                                break;
                            }
                            tokio::time::sleep(Duration::from_millis(1)).await;
                        }
                        if let Some(next) = waiting.pop_front() {
                            busy.push(next);
                            started.push(next);
                        }
                    }
                }
            }
            settle(&running, &started, &context).await;
            assert_eq!(slots.available_permits(), size - busy.len(), "{context}");
            assert!(running.most.load(Ordering::SeqCst) <= size, "{context}");
            crate::fv::hit("082");
            if dropped_running {
                crate::fv::hit("082/B1");
            }
        }
        // Abandon the queue first so that no new check starts while the rest end.
        for id in waiting {
            if let Some(task) = requests[id].task.take() {
                task.abort();
                let _ = task.await;
            }
        }
        for id in busy {
            requests[id].release.send(()).expect("running check");
        }
        for _ in 0..2000 {
            if slots.available_permits() == size {
                break;
            }
            tokio::time::sleep(Duration::from_millis(1)).await;
        }
        assert_eq!(slots.available_permits(), size, "seed {seed}");
    }
}
