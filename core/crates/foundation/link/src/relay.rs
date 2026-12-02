//! Retains standard Link frames until the final consumer chooses to decode them.
use crate::{CoreEvent, CoreEventKind, CoreEventStream, CoreLinkError, CoreLinkResponseFrame};

/// Carries either an in-process value or an untouched standard carrier frame.
pub enum CoreLinkOutput<T> {
    Value(T),
    Frame(CoreLinkResponseFrame),
}

impl CoreLinkOutput<CoreEvent> {
    /// Reads completion metadata without expanding the business payload.
    pub fn completed(&self) -> bool {
        match self {
            Self::Value(event) => event.kind == CoreEventKind::Completed,
            Self::Frame(frame) => frame.kind == crate::CoreLinkFrameKind::WatchEvent(CoreEventKind::Completed),
        }
    }

    /// Materializes an event only for consumers that require Rust values.
    pub fn into_event(self) -> Result<CoreEvent, CoreLinkError> {
        match self {
            Self::Value(event) => Ok(event),
            Self::Frame(frame) => match frame.decode().map_err(|error| CoreLinkError::internal(error.to_string()))? {
                crate::CoreLinkResponse::Watch { result: Ok(crate::CoreLinkWatchResponse::Event(event)), .. } => Ok(event),
                _ => Err(CoreLinkError::internal("Expected a Link watch event")),
            },
        }
    }
}

/// Reuses Link's bounded stream ownership for either values or encoded frames.
pub type CoreLinkWatchStream = CoreEventStream<Result<CoreLinkOutput<CoreEvent>, CoreLinkError>>;

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, atomic::{AtomicBool, Ordering}};

    /// Mapping retains bounded backpressure and releases the source on terminal output.
    #[tokio::test]
    async fn mapped_streams_preserve_backpressure_and_cancellation() {
        let closed = Arc::new(AtomicBool::new(false));
        let dropped = closed.clone();
        let (sender, stream) = CoreEventStream::boundedChannel(1);
        let mut stream = stream.withOnClose(move || { dropped.store(true, Ordering::SeqCst); }).mapWhile(|value: u8| (value != 2).then_some(value + 10));
        sender.try_send(1).unwrap();
        assert!(sender.try_send(2).is_err());
        assert_eq!(stream.recv().await, Some(11));
        sender.send(2).await.unwrap();
        assert_eq!(stream.recv().await, None);
        assert!(closed.load(Ordering::SeqCst));
        assert!(sender.is_closed());
        assert_eq!(stream.recv().await, None);
    }
}
