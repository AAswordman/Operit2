use operit_providers::chat::llmprovider::AIService::{collect_response_text, AiServiceError};
use operit_model::AiResponseStream::{AiResponseEvent, ColdAiResponseStream, TerminalFailureState};
use operit_util::stream::Stream::VecStream;

/// Summaries use the same final-response collector and must discard interrupted attempts.
#[tokio::test]
async fn summary_collector_keeps_only_the_accepted_attempt() {
    let stream = ColdAiResponseStream::new(VecStream::new(vec![
        AiResponseEvent::Checkpoint("summary".into()),
        AiResponseEvent::text("<think>interrupted"),
        AiResponseEvent::Restore("summary".into()),
        AiResponseEvent::text("摘要😀"),
        AiResponseEvent::text("完成"),
    ]), TerminalFailureState::new());
    assert_eq!(collect_response_text(Box::new(stream)).await.unwrap(), "摘要😀完成");
}

/// A failed summary must not expose its partial body as a successful generated result.
#[tokio::test]
async fn summary_collector_reports_the_original_failure() {
    let failure = TerminalFailureState::new();
    failure.set("upstream disconnected".into());
    let stream = ColdAiResponseStream::new(
        VecStream::new(vec![AiResponseEvent::text("partial")]),
        failure,
    );
    assert_eq!(collect_response_text(Box::new(stream)).await,
        Err(AiServiceError::RequestFailed("upstream disconnected".into())));
}
