use arc_swap::ArcSwapOption;
use crossbeam_utils::atomic::AtomicCell;
use std::sync::Arc;

struct Pending<T> {
    value: Arc<AtomicCell<Option<Box<T>>>>,
    previous: Option<Arc<Self>>,
}

/// Serializes synchronous callback work without waiting for an active callback.
/// The submitting caller drains inline when idle. Concurrent and reentrant submissions
/// enqueue work in publication order and return while the current caller drains it.
pub(crate) struct OrderedCallbacks<T, F> {
    pending: ArcSwapOption<Pending<T>>,
    consumer: AtomicCell<Option<Box<F>>>,
}

impl<T: Send, F: FnMut(T) + Send> OrderedCallbacks<T, F> {
    /// Creates a queue with a single consumer that can move between callers.
    pub(crate) fn new(consumer: F) -> Self {
        const { assert!(AtomicCell::<Option<Box<F>>>::is_lock_free()) };
        const { assert!(AtomicCell::<Option<Box<T>>>::is_lock_free()) };
        Self {
            pending: ArcSwapOption::empty(),
            consumer: AtomicCell::new(Some(Box::new(consumer))),
        }
    }

    /// Publishes an event, then drains pending work if the consumer is available.
    pub(crate) fn submit(&self, event: T) {
        let value = Arc::new(AtomicCell::new(Some(Box::new(event))));
        self.pending.rcu(|previous| {
            Some(Arc::new(Pending {
                value: value.clone(),
                previous: previous.clone(),
            }))
        });
        while let Some(consumer) = self.consumer.take() {
            let mut consumer = ConsumerOwner {
                consumer: Some(consumer),
                cell: &self.consumer,
            };
            while let Some(batch) = self.pending.swap(None) {
                let mut ordered = Vec::new();
                let mut node = Some(batch);
                while let Some(current) = node {
                    if let Some(value) = current.value.take() {
                        ordered.push(value);
                    }
                    node = current.previous.clone();
                }
                for value in ordered.into_iter().rev() {
                    if let Some(consume) = consumer.consumer.as_mut() {
                        consume(*value);
                    }
                }
            }
            drop(consumer);
            // A submitter can publish after our last detach but before the consumer is returned.
            if self.pending.load().is_none() {
                break;
            }
        }
    }
}

struct ConsumerOwner<'a, F> {
    consumer: Option<Box<F>>,
    cell: &'a AtomicCell<Option<Box<F>>>,
}

impl<F> Drop for ConsumerOwner<'_, F> {
    /// Returns ownership so a later submission can drain again.
    fn drop(&mut self) {
        self.cell.store(self.consumer.take());
    }
}

#[cfg(test)]
mod tests {
    use super::OrderedCallbacks;
    use std::cell::Cell;
    use std::sync::{mpsc, Arc};
    use std::time::Duration;

    /// A producer can publish while the consumer is occupied, preserving every value in order.
    #[test]
    fn concurrent_submissions_preserve_order_without_waiting() {
        let timeout = Duration::from_secs(2);
        let (observed, events) = mpsc::channel();
        let (release, resume) = mpsc::channel();
        let callbacks = Arc::new(OrderedCallbacks::new(move |value: Cell<u8>| {
            let value = value.get();
            observed.send(value).unwrap();
            if value == 1 {
                resume.recv_timeout(timeout).unwrap();
            }
        }));
        let first = callbacks.clone();
        let driver = std::thread::spawn(move || first.submit(Cell::new(1)));
        assert_eq!(events.recv_timeout(timeout).unwrap(), 1);
        let second = callbacks.clone();
        let (submitted, finished) = mpsc::channel();
        let publisher = std::thread::spawn(move || {
            second.submit(Cell::new(2));
            second.submit(Cell::new(3));
            submitted.send(()).unwrap();
        });
        finished.recv_timeout(timeout).unwrap();
        release.send(()).unwrap();
        driver.join().unwrap();
        publisher.join().unwrap();
        callbacks.submit(Cell::new(4));
        assert_eq!(events.try_iter().collect::<Vec<_>>(), [2, 3, 4]);
    }
}
