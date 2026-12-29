use super::*;
use operit_tools::tools::ToolResultDataClasses::stringResultData;

struct Owner {
    stream: SharedAiResponseStream,
    writes: Mutex<Vec<Vec<MessagePart>>>,
    fail: bool,
}

impl SendMessageCallbacks for Owner {
    fn on_moss_tool_boundary(&self, parts: &[MessagePart]) -> Result<(), String> {
        // The submission is a producer snapshot. No result in this new batch
        // has been exposed to the consumer while its durability is undecided.
        let visible = self.stream.current_parts();
        assert!(parts.starts_with(&visible));
        assert!(!parts[visible.len()..].is_empty());
        assert!(parts[visible.len()..].iter().all(|part| part.kind == MessagePartKind::ToolResult));
        self.writes.lock().unwrap().push(parts.to_vec());
        if self.fail { return Err("checkpoint write failed".into()); }
        Ok(())
    }

    fn onNonFatalError(&self, _: crate::chat::llmprovider::AIService::ProviderNotice) { panic!("unexpected retry") }
    fn onTokenLimitExceeded(&self) { panic!("unexpected summary") }
}

fn batch(stream: &SharedAiResponseStream, ids: &[&str]) -> (Vec<ToolResult>, Vec<MessagePart>) {
    let mut results = Vec::new();
    let mut parts = Vec::new();
    for id in ids {
        let call = MessagePart::toolCall(format!("call-{id}"), 0, id.to_string(), "read_file".into(), BTreeMap::new());
        assert!(stream.try_emit(AiResponseEvent::Part(call)));
        let result = ToolResult {
            toolName: "read_file".into(), success: true,
            result: stringResultData(format!("actual result {id}")), error: None,
        };
        let mut part = ConversationMarkupManager::toolResultPart(id.to_string(), &result, &result, None);
        part.attributes.insert("model_content".into(), format!("semantic {id}"));
        results.push(result);
        parts.push(part);
    }
    assert!(stream.try_emit(AiResponseEvent::RoundCommitted));
    (results, parts)
}

#[test]
fn each_complete_batch_is_checkpointed_once_in_stream_order_before_publication() {
    let stream = SharedAiResponseStream::timed();
    let owner = Owner { stream: stream.clone(), writes: Mutex::default(), fail: false };
    for (i, ids) in [vec!["one", "two"], vec!["three"]].into_iter().enumerate() {
        let (results, parts) = batch(&stream, &ids);
        publish_batch(&stream, &results, &parts, Some(&owner), true).unwrap();
        let writes = owner.writes.lock().unwrap();
        assert_eq!(writes.len(), i + 1);
        assert_eq!(writes[i], stream.current_parts());
        assert!(writes[i].iter().enumerate().all(|(n, part)| part.sequence == n as i32));
    }
    let writes = owner.writes.lock().unwrap();
    assert!(writes[1].starts_with(&writes[0]));
    assert_eq!(writes[1].last().unwrap().attributes["model_content"], "semantic three");
}

#[test]
fn partial_or_out_of_order_batches_never_reach_the_checkpoint() {
    let stream = SharedAiResponseStream::new();
    let owner = Owner { stream: stream.clone(), writes: Mutex::default(), fail: false };
    let (results, mut parts) = batch(&stream, &["one", "two"]);
    assert!(publish_batch(&stream, &results[..1], &parts[..1], Some(&owner), true).is_err());
    parts.swap(0, 1);
    assert!(publish_batch(&stream, &results, &parts, Some(&owner), true).is_err());
    assert!(owner.writes.lock().unwrap().is_empty());
}

#[test]
fn checkpoint_failure_is_terminal_even_when_the_caller_cancels() {
    let stream = SharedAiResponseStream::new();
    let owner = Owner { stream: stream.clone(), writes: Mutex::default(), fail: true };
    let (results, parts) = batch(&stream, &["one"]);
    let error = publish_batch(&stream, &results, &parts, Some(&owner), true).unwrap_err();
    assert_eq!(error, AiServiceError::RequestFailed("checkpoint write failed".into()));
    assert_eq!(stream.current_parts().last().unwrap().toolCallId.as_deref(), Some("one"));
    assert_eq!(stream.terminal_failure(), Some(error.to_string()));
    record_failure(&stream, &AiServiceError::RequestCancelled);
    assert_eq!(stream.terminal_failure(), Some(error.to_string()));
}

#[test]
fn closing_the_output_does_not_discard_completed_work() {
    let stream = SharedAiResponseStream::new();
    let owner = Owner { stream: stream.clone(), writes: Mutex::default(), fail: false };
    let (results, parts) = batch(&stream, &["one", "two"]);
    stream.close();
    let result = publish_batch(&stream, &results, &parts, Some(&owner), true);
    assert_eq!(result, Err(AiServiceError::RequestCancelled));
    let saved = owner.writes.lock().unwrap();
    assert_eq!(saved.len(), 1);
    assert_eq!(saved[0].iter().filter(|p| p.kind == MessagePartKind::ToolResult).count(), 2);
}

#[tokio::test]
async fn guidance_or_detach_wakes_blocked_preparation_without_a_second_model_request() {
    for detach in [false, true] {
        let inbox = ChatGuidanceInbox::default();
        let gate = RequestGate::new(Some(inbox.clone()), Some(MossScope::Foreground));
        let lock = tokio::sync::Mutex::new(());
        let guard = lock.lock().await;
        let mut prepare = Box::pin(gate.prepare(async { Ok(lock.lock().await) }));
        assert!(futures_util::poll!(&mut prepare).is_pending());
        inbox.enqueue("first", &[]).unwrap();
        inbox.enqueue("second", &[]).unwrap();
        let mut persisted = Vec::new();
        if detach {
            inbox.detach_with(|pending| {
                persisted.extend(pending.iter().cloned());
                Ok(())
            }).unwrap();
        }
        assert!(matches!(futures_util::poll!(&mut prepare), std::task::Poll::Ready(Ok(None))));
        assert!(gate.admit(|| panic!("a superseded request started")).is_none());
        if detach {
            assert_eq!(persisted, ["first", "second"]);
            assert!(inbox.drainOrClose().is_empty());
        } else {
            assert_eq!(inbox.drainOrClose().into_iter().map(|entry| entry.text).collect::<Vec<_>>(), ["first", "second"]);
        }
        drop(guard);
    }
}

#[tokio::test]
async fn empty_handoff_wakes_preparation_only_after_a_successful_commit() {
    let inbox = ChatGuidanceInbox::default();
    let gate = RequestGate::new(Some(inbox.clone()), Some(MossScope::Foreground));
    let mut waiting = Box::pin(gate.prepare(std::future::pending::<Result<(), AiServiceError>>()));
    assert!(futures_util::poll!(&mut waiting).is_pending());
    let failed = inbox.detach_with(|queue| {
        assert!(queue.is_empty());
        Err("save failed".into())
    });
    assert_eq!(failed, Err("save failed".into()));
    assert!(inbox.isAccepting() && !inbox.detached());
    assert!(futures_util::poll!(&mut waiting).is_pending());
    inbox.detach_with(|queue| {
        assert!(queue.is_empty());
        Ok(())
    }).unwrap();
    assert!(matches!(futures_util::poll!(&mut waiting), std::task::Poll::Ready(Ok(None))));
    assert!(gate.admit(|| panic!("request after handoff")).is_none());
}

#[tokio::test]
async fn guidance_between_estimation_and_admission_is_retained() {
    let inbox = ChatGuidanceInbox::default();
    let gate = RequestGate::new(Some(inbox.clone()), Some(MossScope::Foreground));
    assert_eq!(gate.prepare(async { Ok(17) }).await.unwrap(), Some(17));
    inbox.enqueue("correction", &[]).unwrap();
    assert!(gate.admit(|| panic!("model started after guidance")).is_none());
    assert_eq!(inbox.drainOrClose().into_iter().map(|entry| entry.text).collect::<Vec<_>>(), ["correction"]);
    assert_eq!(gate.admit(|| 1), Some(1));
}

#[tokio::test]
async fn a_ready_preparation_error_wins_over_a_simultaneous_detach() {
    let inbox = ChatGuidanceInbox::default();
    let gate = RequestGate::new(Some(inbox.clone()), Some(MossScope::Foreground));
    let result = gate.prepare(async {
        inbox.detach_with(|_| Ok(())).unwrap();
        Err::<(), _>(AiServiceError::TokenCalculationFailed("estimate failed".into()))
    }).await;
    assert_eq!(result, Err(AiServiceError::TokenCalculationFailed("estimate failed".into())));
    assert!(gate.paused());
}

#[test]
fn a_late_detach_cannot_interleave_with_request_registration() {
    let inbox = ChatGuidanceInbox::default();
    let gate = RequestGate::new(Some(inbox.clone()), Some(MossScope::Foreground));
    assert_eq!(gate.admit(|| {
        assert!(matches!(inbox.state.try_lock(), Err(std::sync::TryLockError::WouldBlock)));
        "admitted"
    }), Some("admitted"));
    inbox.detach_with(|_| Ok(())).unwrap();
    assert!(gate.admit(|| 2).is_none());
}

#[tokio::test]
async fn cancellation_retains_a_provider_failure_before_collection_returns() {
    let output = SharedAiResponseStream::new();
    let inner = SharedAiResponseStream::new();
    let mut collecting = Box::pin(async {
        let mut response = Response { source: Box::new(inner.clone()), output: &output };
        response.source.collect(&mut |_| {}).await;
    });
    assert!(futures_util::poll!(&mut collecting).is_pending());
    inner.set_terminal_failure("model connection failed".into());
    drop(collecting);
    record_failure(&output, &AiServiceError::RequestCancelled);
    assert!(output.terminal_failure().unwrap().contains("model connection failed"));
}

#[test]
fn fresh_equal_text_does_not_replace_a_prior_user_or_duplicate_an_input_hook() {
    let user = |text: &str| PromptTurn::new(PromptTurnKind::USER, text);
    let previous = vec![user("again")];
    let protected = prior_users(Some(MossScope::Foreground), "again", &previous);
    for final_text in ["again", "processed"] {
        let expected = [user("again"), user(final_text)];
        for draft in [None, Some("again"), Some(final_text)] {
            let mut prepared = previous.clone();
            if let Some(draft) = draft { prepared.push(user(draft)); }
            assert_eq!(apply_finalized_current_user_turn(prepared, "again", final_text, protected), expected);
        }
    }
    assert_eq!(apply_finalized_current_user_turn(previous.clone(), "again", "", protected), previous);
    let ordinary = prior_users(None, "again", &previous);
    assert_eq!(apply_finalized_current_user_turn(previous.clone(), "again", "again", ordinary), previous);
    assert_eq!(apply_finalized_current_user_turn(previous.clone(), "", "", 0), previous);
}

#[test]
fn only_the_committed_tail_can_steer_an_empty_continuation() {
    let mut history = vec![PromptTurn::new(PromptTurnKind::USER, "[From user]\n不用动")];
    let intent = |input: &str, history: &[PromptTurn]| moss_interaction::Intent::read(
        Some(MossScope::Foreground), input, history);
    assert!(intent("", &history).discuss);
    assert!(!intent("请查文件", &history).discuss);
    history.push(PromptTurn::new(PromptTurnKind::ASSISTANT, "好的"));
    assert!(!intent("", &history).discuss);
}

#[test]
fn reuse_of_the_service_does_not_reuse_a_cancelled_turns_results_or_accounting() {
    let config = model_identity_tests::model_config("provider", "model");
    let options = SendMessageOptions {
        chatId: Some(operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID.into()),
        message: "same question".into(),
        ..SendMessageOptions::new()
    };
    let mut shared = EnhancedAISharedState::default();
    let old = shared.createExecutionContext(0, &options).unwrap();
    shared.beginTurn(&config, config.providerModelLabel(), old.turnUsage.clone());
    shared.last_reply_content = Some("old text".into());
    shared.last_turn_context_window = Some(8000);
    shared.request_window_estimate = Some(9000);
    shared.request_window_breakdown = Some(ContextWindowBreakdown::default());
    shared.responseRound = 5;
    shared.invalidateExecutionContexts();
    let cancelled_generation = shared.execution_generation;
    let fresh = shared.createExecutionContext(cancelled_generation, &options).unwrap();
    shared.beginTurn(&config, config.providerModelLabel(), fresh.turnUsage.clone());
    old.turnUsage.setSnapshot(TurnTokenSnapshot {
        inputTokens: 120, cachedInputTokens: 60, outputTokens: 12,
    });
    assert_eq!(shared.turn_token_usage.snapshot(), TurnTokenSnapshot::default());
    assert!(shared.request_window_estimate.is_none() && shared.request_window_breakdown.is_none());
    assert!(shared.last_reply_content.is_none() && shared.last_turn_context_window.is_none());
    assert_eq!(shared.responseRound, 0);
    assert!(!shared.owns_presentation(cancelled_generation, old.executionId));
    assert!(shared.owns_presentation(cancelled_generation, fresh.executionId));
}

#[test]
fn stream_errors_take_precedence_over_late_cancellation_and_do_not_touch_the_next_stream() {
    let old = SharedAiResponseStream::new();
    let next = SharedAiResponseStream::new();
    let source = SharedAiResponseStream::new();
    source.set_terminal_failure("upstream failed".into());
    let failed = stream_failure(&old, &source, Some(AiServiceError::RequestCancelled));
    assert!(failed.failed() && !failed.cancelled());
    assert_eq!(failed.check(), Err(AiServiceError::RequestFailed("upstream failed".into())));
    record_failure(&old, &AiServiceError::RequestCancelled);
    assert!(old.terminal_failure().unwrap().contains("upstream failed"));
    assert!(next.terminal_failure().is_none());
    let context = EnhancedAISharedState::default().createExecutionContext(0, &SendMessageOptions::new()).unwrap();
    assert_eq!(context.request_outcome(false, false, true), (UsageRequestStatus::FAILED, "stream_error"));
    assert_eq!(context.request_outcome(false, true, false), (UsageRequestStatus::FAILED, "invalid_stream"));
}

#[test]
fn persistent_handoff_cannot_continue_without_a_checkpoint_owner() {
    let stream = SharedAiResponseStream::new();
    let (results, parts) = batch(&stream, &["one"]);
    assert!(matches!(publish_batch(&stream, &results, &parts, None, true), Err(AiServiceError::RequestFailed(_))));
    assert_eq!(stream.current_parts().last().unwrap().kind, MessagePartKind::ToolResult);
}

#[tokio::test]
async fn failed_persistence_preserves_the_live_guidance_queue_and_cannot_start_a_request() {
    let inbox = ChatGuidanceInbox::default();
    let gate = RequestGate::new(Some(inbox.clone()), Some(MossScope::Foreground));
    let mut waiting = Box::pin(gate.prepare(std::future::pending::<Result<(), AiServiceError>>()));
    assert!(futures_util::poll!(&mut waiting).is_pending());
    inbox.enqueue("correction", &[]).unwrap();
    assert!(inbox.detach_with(|_| Err("storage unavailable".into())).is_err());
    assert!(matches!(futures_util::poll!(&mut waiting), std::task::Poll::Ready(Ok(None))));
    assert!(inbox.isAccepting() && !inbox.detached());
    assert_eq!(inbox.drainOrClose().into_iter().map(|entry| entry.text).collect::<Vec<_>>(), ["correction"]);
}
