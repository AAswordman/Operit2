//! Bounded per-owner FIFO. Ready owners rotate at completion. No user code under lock.
use std::collections::{HashMap, VecDeque};
struct Lane<T> {
    waiting: VecDeque<(usize, T)>,
    active: bool,
    bytes: usize,
}
pub struct Lanes<T> {
    lanes: HashMap<String, Lane<T>>,
    ready: VecDeque<String>,
    max_jobs: usize,
    max_bytes: usize,
    parallel: usize,
    active: usize,
    pumping: bool,
    bytes: usize,
    total: usize,
}
impl<T> Lanes<T> {
    pub fn new(parallel: usize, max_jobs: usize, max_bytes: usize) -> Self {
        Self {
            lanes: HashMap::new(),
            ready: VecDeque::new(),
            max_jobs,
            max_bytes,
            parallel,
            active: 0,
            pumping: false,
            bytes: 0,
            total: 0,
        }
    }
    pub fn push(&mut self, k: String, size: usize, item: T) -> Result<usize, T> {
        if self.total >= 512
            || size > (32usize << 20).saturating_sub(self.bytes)
            || size > self.max_bytes
        {
            return Err(item);
        }
        let q = self.lanes.entry(k.clone()).or_insert_with(|| Lane {
            waiting: VecDeque::new(),
            active: false,
            bytes: 0,
        });
        if q.waiting.len() >= self.max_jobs || size > self.max_bytes.saturating_sub(q.bytes) {
            return Err(item);
        }
        if !q.active && q.waiting.is_empty() {
            self.ready.push_back(k)
        }
        q.bytes += size;
        self.bytes += size;
        self.total += 1;
        q.waiting.push_back((size, item));
        Ok(q.waiting.len())
    }
    pub fn take(&mut self) -> Option<(String, T)> {
        if self.active >= self.parallel {
            return None;
        }
        let k = self.ready.pop_front()?;
        let q = self.lanes.get_mut(&k).unwrap();
        debug_assert!(!q.active);
        q.active = true;
        self.active += 1;
        let (size, item) = q.waiting.pop_front().unwrap();
        q.bytes -= size;
        self.bytes -= size;
        self.total -= 1;
        Some((k, item))
    }
    pub fn finish(&mut self, k: String) {
        let q = self.lanes.get_mut(&k).unwrap();
        assert!(q.active);
        q.active = false;
        self.active -= 1;
        if q.waiting.is_empty() {
            self.lanes.remove(&k);
        } else {
            self.ready.push_back(k);
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slow_owner_does_not_stop_others() {
        let mut q = Lanes::new(2, 64, 100);
        for k in ["a", "a", "b", "c"] {
            q.push(k.into(), 1, k).unwrap();
        }
        let (a, _) = q.take().unwrap();
        let (b, _) = q.take().unwrap();
        assert_eq!((&*a, &*b), ("a", "b"));
        assert!(q.take().is_none());
        q.finish(b);
        assert_eq!(q.take().unwrap().1, "c");
        assert!(q.take().is_none());
        q.finish(a);
        assert_eq!(q.take().unwrap().1, "a");
    }
    #[test]
    fn fairness_order_and_recovery() {
        let mut q = Lanes::new(1, 2, 10);
        q.push("A".into(), 5, 1).unwrap();
        assert_eq!(q.push("A".into(), 6, 99), Err(99));
        q.push("A".into(), 4, 2).unwrap();
        assert_eq!(q.push("A".into(), 1, 3), Err(3));
        q.push("B".into(), 2, 4).unwrap();
        for expected in [1, 4, 2] {
            let (k, item) = q.take().unwrap();
            assert_eq!(item, expected);
            q.finish(k)
        }
        assert!(q.lanes.is_empty());
        assert_eq!(q.bytes, 0);
        assert_eq!(q.push("A".into(), 10, 3), Ok(1))
    }
    #[test]
    fn bounded_across_owners() {
        let mut q = Lanes::new(4, 64, 2 << 20);
        for i in 0..512 {
            q.push(i.to_string(), 1, i).unwrap();
        }
        assert!(q.push("next".into(), 1, 512).is_err());
        for i in 0..512 {
            let (k, n) = q.take().unwrap();
            assert_eq!(i, n);
            q.finish(k)
        }
        assert_eq!(q.total, 0);
        assert_eq!(q.active, 0)
    }
}

/// A completion lease follows the actual work, even after a soft deadline.
pub type Task = Box<
    dyn FnOnce() -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + 'static>>
        + Send
        + 'static,
>;
pub struct Pool {
    lanes: std::sync::Mutex<Lanes<Task>>,
    start: fn(Task) -> Result<(), String>,
    failed: fn(&str),
}
struct Lease {
    pool: &'static Pool,
    owner: Option<String>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        if let Some(owner) = self.owner.take() {
            self.pool.lock().finish(owner);
            self.pool.pump();
        }
    }
}
impl Pool {
    pub fn new(
        limit: usize,
        count: usize,
        bytes: usize,
        start: fn(Task) -> Result<(), String>,
        failed: fn(&str),
    ) -> Self {
        Self {
            lanes: std::sync::Mutex::new(Lanes::new(limit, count, bytes)),
            start,
            failed,
        }
    }
    fn lock(&self) -> std::sync::MutexGuard<'_, Lanes<Task>> {
        self.lanes.lock().unwrap_or_else(|e| e.into_inner())
    }
    pub fn submit(&'static self, key: String, bytes: usize, task: Task) -> Option<usize> {
        let result = self.lock().push(key, bytes, task);
        let depth = result.ok()?;
        self.pump();
        Some(depth)
    }
    fn pump(&'static self) {
        // A scheduler may drop a factory inline on rejection. The current loop
        // already owns the drain in that case. Clear the flag under the same
        // lock as take() to avoid losing a concurrent submission or completion.
        let mut state = self.lock();
        if state.pumping {
            return;
        }
        state.pumping = true;
        loop {
            let Some((owner, task)) = state.take() else {
                state.pumping = false;
                return;
            };
            drop(state);
            // The lease must also cover an accepted but never invoked factory.
            let lease = Lease {
                pool: self,
                owner: Some(owner),
            };
            let result = (self.start)(Box::new(move || {
                Box::pin(async move {
                    let _lease = lease;
                    task().await
                })
            }));
            if let Err(error) = result {
                (self.failed)(&error);
            }
            state = self.lock();
        }
    }
}
#[cfg(test)]
mod cancellation {
    use super::*;
    use std::sync::Mutex;
    #[test]
    fn before_and_after_factory_start() {
        static HOST: Mutex<Vec<Task>> = Mutex::new(vec![]);
        for started in [true, false] {
            let pool = Box::leak(Box::new(Pool::new(
                1,
                4,
                10,
                |task| {
                    HOST.lock().unwrap().push(task);
                    Ok(())
                },
                |_| panic!(),
            )));
            for k in ["A", "B"] {
                assert_eq!(
                    pool.submit(k.into(), 1, Box::new(|| Box::pin(async {}))),
                    Some(1)
                );
            }
            let first = HOST.lock().unwrap().pop().unwrap();
            if started {
                drop(first())
            } else {
                drop(first)
            }
            let second = HOST.lock().unwrap().pop();
            println!(
                "factoryStarted={started} B_submitted={} active={}",
                second.is_some(),
                pool.lock().active
            );
            assert!(
                second.is_some(),
                "B blocked after A cancelled, factory started={started}"
            );
            drop(second.unwrap()());
            assert_eq!(pool.lock().active, 0);
        }
    }
}
#[test]
fn scheduler_rejection_releases_exactly_once() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static FAILED: AtomicUsize = AtomicUsize::new(0);
    let pool = Box::leak(Box::new(Pool::new(
        1,
        512,
        512,
        |_| Err("offline".into()),
        |_| {
            FAILED.fetch_add(1, Ordering::SeqCst);
        },
    )));
    for n in 1..=512 {
        assert_eq!(
            pool.lock()
                .push("owner".into(), 1, Box::new(|| Box::pin(async {})))
                .ok(),
            Some(n)
        );
    }
    pool.pump();
    assert_eq!(FAILED.load(Ordering::SeqCst), 512);
    assert_eq!(pool.lock().active, 0);
    assert!(pool.lock().lanes.is_empty());
}
