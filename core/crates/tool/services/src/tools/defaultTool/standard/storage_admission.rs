//! Experimental limits apply to queued payloads, excluding active requests.
//! Storage admission only. The caller owns its request, session and return value.
//! Never hold this mutex while waking a caller or running storage code.
use std::collections::{HashMap, VecDeque};
use std::future::Future;
use std::pin::Pin;
use std::sync::Mutex;
use std::task::{Context, Poll, Waker};

const MAX_ACTIVE: usize = 3;
const MAX_WRITES: usize = 2;
const OWNER_COUNT: usize = 32;
const OWNER_BYTES: usize = 8 << 20;
const TOTAL_COUNT: usize = 256;
const TOTAL_BYTES: usize = 32 << 20;

struct Ticket {
    id: u64,
    write: bool,
    bytes: usize,
    waker: Waker,
}
#[derive(Default)]
struct Owner {
    active: Option<(u64, bool)>,
    queue: VecDeque<Ticket>,
    bytes: usize,
}
#[derive(Default)]
struct State {
    owners: HashMap<String, Owner>,
    ready: VecDeque<String>,
    next: u64,
    active: usize,
    writes: usize,
    queued: usize,
    bytes: usize,
}
impl State {
    fn register(
        &mut self,
        key: &str,
        bytes: usize,
        write: bool,
        waker: Waker,
    ) -> Result<u64, &'static str> {
        if bytes > OWNER_BYTES {
            return Err("storage_request_too_large");
        }
        if self.queued >= TOTAL_COUNT || bytes > TOTAL_BYTES - self.bytes {
            return Err("storage_busy_global_retryable");
        }
        let owner = self.owners.entry(key.to_owned()).or_default();
        if owner.queue.len() >= OWNER_COUNT || bytes > OWNER_BYTES - owner.bytes {
            return Err("storage_busy_owner_retryable");
        }
        self.next = self.next.wrapping_add(1);
        let id = self.next;
        if owner.active.is_none() && owner.queue.is_empty() {
            self.ready.push_back(key.to_owned());
        }
        owner.queue.push_back(Ticket {
            id,
            bytes,
            write,
            waker,
        });
        owner.bytes += bytes;
        self.queued += 1;
        self.bytes += bytes;
        Ok(id)
    }
    fn grant(&mut self) -> Vec<Waker> {
        let mut wakes = Vec::new();
        while self.active < MAX_ACTIVE {
            let Some(index) = self
                .ready
                .iter()
                .position(|key| self.writes < MAX_WRITES || !self.owners[key].queue[0].write)
            else {
                break;
            };
            let key = self.ready.remove(index).unwrap();
            let owner = self.owners.get_mut(&key).unwrap();
            let next = owner.queue.pop_front().unwrap();
            debug_assert!(owner.active.is_none());
            owner.active = Some((next.id, next.write));
            owner.bytes -= next.bytes;
            self.queued -= 1;
            self.bytes -= next.bytes;
            self.active += 1;
            self.writes += usize::from(next.write);
            wakes.push(next.waker);
        }
        wakes
    }
    // A queued caller, a granted but unpolled caller and a running caller
    // all own exactly one ticket. Cancellation drops it without doing any I/O.
    fn remove(&mut self, key: &str, id: u64) -> Option<Waker> {
        let owner = self.owners.get_mut(key).unwrap();
        let mut old = None;
        if let Some((_, write)) = owner.active.filter(|t| t.0 == id) {
            owner.active = None;
            self.active -= 1;
            self.writes -= usize::from(write);
            if !owner.queue.is_empty() {
                self.ready.push_back(key.to_owned());
            }
        } else {
            let index = owner.queue.iter().position(|t| t.id == id).unwrap();
            let t = owner.queue.remove(index).unwrap();
            self.queued -= 1;
            self.bytes -= t.bytes;
            owner.bytes -= t.bytes;
            old = Some(t.waker);
        }
        if owner.queue.is_empty() && owner.active.is_none() {
            self.ready.retain(|name| name != key);
            self.owners.remove(key);
        }
        old
    }
}

#[derive(Default)]
pub(super) struct Gate(Mutex<State>);
impl Gate {
    pub(super) fn acquire(&self, key: String, bytes: usize, write: bool) -> Wait<'_> {
        Wait {
            gate: self,
            key,
            bytes,
            write,
            id: None,
        }
    }
}
pub(super) struct Wait<'a> {
    gate: &'a Gate,
    key: String,
    bytes: usize,
    write: bool,
    id: Option<u64>,
}
pub(super) struct Permit<'a> {
    _ticket: Wait<'a>,
    #[cfg(test)]
    pub(super) active: usize,
    #[cfg(test)]
    pub(super) queued: usize,
}
impl Drop for Wait<'_> {
    fn drop(&mut self) {
        if let Some(id) = self.id.take() {
            let mut state = self.gate.0.lock().unwrap_or_else(|e| e.into_inner());
            let old = state.remove(&self.key, id);
            let wakes = state.grant();
            drop(state);
            drop(old);
            for w in wakes {
                w.wake();
            }
        }
    }
}
impl<'a> Future for Wait<'a> {
    type Output = Result<Permit<'a>, &'static str>;
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Self::Output> {
        let this = self.get_mut();
        let gate = this.gate;
        let mut state = gate.0.lock().unwrap_or_else(|e| e.into_inner());
        let mut old = None;
        let id = if let Some(id) = this.id {
            let owner = state.owners.get_mut(&this.key).unwrap();
            if let Some(t) = owner.queue.iter_mut().find(|t| t.id == id) {
                old = Some(std::mem::replace(&mut t.waker, cx.waker().clone()));
            }
            id
        } else {
            let id = state.register(&this.key, this.bytes, this.write, cx.waker().clone())?;
            this.id = Some(id);
            id
        };
        let wakes = state.grant();
        let granted = state.owners[&this.key].active.is_some_and(|t| t.0 == id);
        #[cfg(test)]
        let active = state.active;
        #[cfg(test)]
        let queued = state.queued;
        drop(state);
        drop(old);
        for w in wakes {
            if !granted || !w.will_wake(cx.waker()) {
                w.wake();
            }
        }
        if !granted {
            return Poll::Pending;
        }
        let ticket = std::mem::replace(this, gate.acquire(String::new(), 0, false));
        Poll::Ready(Ok(Permit {
            _ticket: ticket,
            #[cfg(test)]
            active,
            #[cfg(test)]
            queued,
        }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn poll<'a>(ticket: &mut Wait<'a>) -> Poll<Result<Permit<'a>, &'static str>> {
        Pin::new(ticket).poll(&mut Context::from_waker(Waker::noop()))
    }
    fn take<'a>(ticket: &mut Wait<'a>) -> Permit<'a> {
        match poll(ticket) {
            Poll::Ready(Ok(p)) => p,
            _ => panic!("permit not granted"),
        }
    }
    fn empty(g: &Gate) {
        let state = g.0.lock().unwrap();
        assert!(state.ready.is_empty() && state.owners.is_empty());
        assert_eq!(
            (state.active, state.writes, state.bytes, state.queued),
            (0, 0, 0, 0)
        );
    }
    #[test]
    fn ordered_write_commit_then_close() {
        let g = Gate::default();
        let first = take(&mut g.acquire("a".into(), 8, true));
        let mut commit = g.acquire("a".into(), 8, true);
        let mut close = g.acquire("a".into(), 8, false);
        assert!(poll(&mut commit).is_pending());
        assert!(poll(&mut close).is_pending());
        drop(first);
        assert!(poll(&mut close).is_pending());
        let next = take(&mut commit);
        assert_eq!((next.active, next.queued), (1, 1));
        drop(next);
        drop(take(&mut close));
        empty(&g);
    }
    #[test]
    fn other_owner_read_passes_saturated_writes_and_owners_rotate() {
        let g = Gate::default();
        let a = take(&mut g.acquire("a".into(), 1, true));
        let b = take(&mut g.acquire("b".into(), 1, true));
        let mut a2 = g.acquire("a".into(), 1, true);
        let mut c = g.acquire("c".into(), 1, true);
        assert!(poll(&mut a2).is_pending() && poll(&mut c).is_pending());
        let read = take(&mut g.acquire("d".into(), 1, false));
        assert_eq!(read.active, 3);
        drop(a);
        assert!(poll(&mut a2).is_pending());
        drop(take(&mut c));
        drop(take(&mut a2));
        drop((b, read));
        empty(&g);
    }
    #[test]
    fn cancellation_while_waiting_or_granted_releases_quota() {
        let g = Gate::default();
        let a = take(&mut g.acquire("a".into(), 1, true));
        let mut pending: Vec<_> = (0..3).map(|_| g.acquire("a".into(), 5, true)).collect();
        for t in &mut pending {
            assert!(poll(t).is_pending());
        }
        drop(pending.remove(1));
        drop(a);
        drop(pending.remove(0));
        drop(take(&mut pending[0]));
        empty(&g);
    }
    #[test]
    fn overload_never_accepts_a_write_then_reports_busy() {
        let g = Gate::default();
        assert!(matches!(
            poll(&mut g.acquire("a".into(), OWNER_BYTES + 1, true)),
            Poll::Ready(Err("storage_request_too_large"))
        ));
        let a = take(&mut g.acquire("a".into(), 1, true));
        let mut queue: Vec<_> = (0..OWNER_COUNT)
            .map(|_| g.acquire("a".into(), 1, true))
            .collect();
        for t in &mut queue {
            assert!(poll(t).is_pending());
        }
        assert!(matches!(
            poll(&mut g.acquire("a".into(), 1, true)),
            Poll::Ready(Err("storage_busy_owner_retryable"))
        ));
        drop(queue);
        let mut big = g.acquire("a".into(), OWNER_BYTES, true);
        assert!(poll(&mut big).is_pending());
        assert!(matches!(
            poll(&mut g.acquire("a".into(), 1, true)),
            Poll::Ready(Err("storage_busy_owner_retryable"))
        ));
        drop((a, big));
        empty(&g);
    }
    #[test]
    fn global_backlog_limit_recovers() {
        let g = Gate::default();
        let a = take(&mut g.acquire("a".into(), 1, true));
        let b = take(&mut g.acquire("b".into(), 1, true));
        for (limit, bytes) in [(TOTAL_COUNT, 1), (TOTAL_BYTES / OWNER_BYTES, OWNER_BYTES)] {
            let mut queue: Vec<_> = (0..limit)
                .map(|n| g.acquire(n.to_string(), bytes, true))
                .collect();
            for t in &mut queue {
                assert!(poll(t).is_pending());
            }
            assert!(matches!(
                poll(&mut g.acquire("next".into(), 1, true)),
                Poll::Ready(Err("storage_busy_global_retryable"))
            ));
        }
        drop((a, b));
        empty(&g);
    }
}
