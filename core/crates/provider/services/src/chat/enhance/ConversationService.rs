use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use regex::Regex;
use serde_json::{json, Value};

use crate::chat::config::FunctionalPrompts::FunctionalPrompts;
use crate::chat::enhance::MultiServiceManager::MultiServiceManager;
use crate::chat::enhance::ConversationContext::ConversationContext;
use crate::chat::hooks::SummaryHookRegistry::{SummaryHookContext, SummaryHookRegistry};
use crate::chat::llmprovider::ThinkingDialect::RequestThinking;
use crate::chat::llmprovider::AIService::{
    collect_response_text_observed, AiServiceError, SendMessageRequest, TokenCounts,
};
use crate::runtime_support::ProviderRuntimeContext;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_model::FunctionType::FunctionType;
use operit_model::ModelParameter::ModelParameter;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_model::ProviderQuota::{
    UsageRequestStatus,
};
use operit_store::repository::UsageStatisticsStore::{
    UsageRequestCapture, UsageRequestSource, UsageStatisticsStore,
};
use operit_util::ChatMarkupRegex::{attr_value, ChatMarkupRegex};
use operit_vfs::VfsPath;
use operit_tools::ToolExecutionManager::ToolExecutionManager;
use crate::chat::llmprovider::MediaLinkParser::unescape_xml_attribute;

const FILE_MUTATION_TOOL_NAMES: &[&str] = &["apply_file", "write_file", "edit_file", "create_file"];
pub type SummaryProgressCallback = Arc<dyn Fn(&'static str) + Send + Sync>;

/// Identifies the automatic threshold check that requested compaction.
#[derive(Clone, Copy, Debug, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SummaryTriggerPoint {
    BeforeSend,
    AfterReply,
}

/// Captures measurements from a threshold check with a positive token window.
#[derive(Clone, Copy, Debug)]
pub struct SummaryTriggerContext {
    pub current_tokens: i64,
    pub max_tokens: i32,
    pub token_usage_threshold: f64,
    pub trigger_point: SummaryTriggerPoint,
}

impl SummaryTriggerContext {
    /// Projects the captured decision into the existing summary hook contract.
    fn metadata(self) -> Value {
        json!({
            "currentTokens": self.current_tokens,
            "maxTokens": self.max_tokens,
            "tokenUsageThreshold": self.token_usage_threshold,
            "usageRatio": self.current_tokens as f64 / f64::from(self.max_tokens),
            "triggerPoint": self.trigger_point,
        })
    }
}


/// Inputs required to build model-ready prompt history for one chat request.
#[derive(Clone, Debug, PartialEq)]
pub struct PrepareConversationHistoryRequest {
    pub chat_history: Vec<PromptTurn>,
    pub processed_input: String,
    pub chat_id: Option<String>,
    pub workspace_path: Option<String>,
    pub workspace_folders: Vec<String>,
    pub prompt_function_type: String,
    pub participant_id: Option<String>,
    pub proxy_sender_name: Option<String>,
    pub has_image_recognition: bool,
    pub has_audio_recognition: bool,
    pub has_video_recognition: bool,
    pub chat_model_has_direct_audio: bool,
    pub chat_model_has_direct_video: bool,
    pub use_tool_call_api: bool,
    pub chat_model_has_direct_image: bool,
    pub prompt_metadata: BTreeMap<String, String>,
    pub user_preferences_text: String,
    pub intro_prompt: String,
    pub disable_user_preference_description: bool,
    pub ai_name: String,
}

/// Mutable hook context passed before and after prompt history preparation.
#[derive(Clone, Debug, PartialEq)]
pub struct HistoryHookContext {
    pub stage: String,
    pub chat_id: Option<String>,
    pub prompt_function_type: String,
    pub processed_input: String,
    pub chat_history: Vec<PromptTurn>,
    pub prepared_history: Vec<PromptTurn>,
    pub use_english: Option<bool>,
    pub metadata: BTreeMap<String, String>,
}

/// Dispatches prompt-history hooks around conversation preparation.
pub trait PromptHistoryHookDispatcher: Send + Sync {
    /// Applies registered hooks to the supplied history context.
    fn dispatch_prompt_history_hooks(
        &self,
        context: HistoryHookContext,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<HistoryHookContext, String>> + Send + '_>,
    >;
}

/// Composes the system prompt used at the start of prepared chat history.
pub trait SystemPromptComposer: Send + Sync {
    /// Builds a system prompt from the current request and language mode.
    fn get_system_prompt_with_custom_prompts<'a>(
        &'a self,
        request: &'a PrepareConversationHistoryRequest,
        use_english: bool,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + 'a>>;
}

/// Converts stored chat turns into provider-facing conversation history.
#[derive(Clone)]
pub struct ConversationService {
    runtime_context: ProviderRuntimeContext,
}

impl ConversationService {
    /// Creates a conversation service bound to one provider runtime context.
    pub fn new(runtime_context: ProviderRuntimeContext) -> Self {
        Self { runtime_context }
    }

    /// Prepares chat history by injecting system prompts, normalizing tool turns, and running hooks.
    pub async fn prepare_conversation_history(
        &self,
        request: PrepareConversationHistoryRequest,
        history_hooks: &dyn PromptHistoryHookDispatcher,
        system_prompt_composer: &dyn SystemPromptComposer,
        use_english: bool,
    ) -> Result<Vec<PromptTurn>, String> {
        let before_context = history_hooks
            .dispatch_prompt_history_hooks(HistoryHookContext {
                stage: "before_prepare_history".to_string(),
                chat_id: request.chat_id.clone(),
                prompt_function_type: request.prompt_function_type.clone(),
                processed_input: request.processed_input.clone(),
                chat_history: request.chat_history.clone(),
                prepared_history: Vec::new(),
                use_english: None,
                metadata: build_prepare_history_metadata(&request),
            })
            .await?;
        let effective_chat_history = before_context.chat_history.clone();
        let mut prepared_history = Vec::new();

        if !effective_chat_history
            .iter()
            .any(|turn| turn.kind == PromptTurnKind::SYSTEM)
        {
            let system_prompt = system_prompt_composer
                .get_system_prompt_with_custom_prompts(&request, use_english)
                .await?;
            let final_system_prompt = build_final_system_prompt(
                &system_prompt,
                &request.user_preferences_text,
                request.disable_user_preference_description,
            );
            prepared_history.push(PromptTurn {
                kind: PromptTurnKind::SYSTEM,
                content: replace_prompt_placeholders(&final_system_prompt, &request.ai_name),
                tool_name: None,
                metadata: Default::default(),
            });
        }

        for turn in &effective_chat_history {
            match turn.kind {
                PromptTurnKind::ASSISTANT => {
                    prepared_history.push(turn.clone());
                }
                PromptTurnKind::TOOL_RESULT => {
                    prepared_history.push(PromptTurn {
                        kind: PromptTurnKind::TOOL_RESULT,
                        content: self.normalize_tool_result_markup_for_model(&turn.content),
                        tool_name: turn.tool_name.clone(),
                        metadata: turn.metadata.clone(),
                    });
                }
                _ => prepared_history.push(turn.clone()),
            }
        }
        let after_context = history_hooks
            .dispatch_prompt_history_hooks(HistoryHookContext {
                stage: "after_prepare_history".to_string(),
                prepared_history,
                use_english: Some(use_english),
                ..before_context
            })
            .await?;
        Ok(after_context.prepared_history)
    }

    /// Converts stored locators only in the provider-facing copy of conversation history.
    pub(crate) fn use_relative_attachment_paths(history: &mut [PromptTurn], base: &str) {
        static ATTRIBUTES: std::sync::OnceLock<Regex> = std::sync::OnceLock::new();
        let attributes = ATTRIBUTES.get_or_init(|| Regex::new(
            r#"(?i)(\b(?:id|path)\s*=\s*)(?:"([^"]*)"|'([^']*)')"#,
        ).expect("attachment attribute regex must compile"));
        for turn in history {
            if turn.kind != PromptTurnKind::USER { continue; }
            let mut content = turn.content.clone();
            for (start, end) in ChatMarkupRegex::attachment_ranges(&turn.content).into_iter().rev() {
                let Some(openEnd) = content[start..end].find('>') else { continue; };
                let end = start + openEnd;
                let opening = &content[start..end];
                let source = attr_value(opening, "node_id").zip(attr_value(opening, "path"))
                    .map(|(node, path)| (unescape_xml_attribute(&node), unescape_xml_attribute(&path)))
                    .filter(|(node, path)| !node.trim().is_empty()
                        && ["/app/", "/operitapp/", "/mnt/", "/virtual/"].iter().any(|root| path.starts_with(root)))
                    .map(|(node, path)| operit_vfs::VfsPath::nodePath(&node, &path));
                let mut rewritten = attributes.replace_all(opening, |capture: &regex::Captures<'_>| {
                    let path = unescape_xml_attribute(capture.get(2).or_else(|| capture.get(3)).unwrap().as_str());
                    if !["/app/", "/operitapp/", "/mnt/", "/virtual/"].iter().any(|root| path.starts_with(root)) {
                        return capture[0].to_string();
                    }
                    match VfsPath::relativeFileToolPath(base, &path) {
                        Ok(relative) => format!("{}\"{}\"", &capture[1], relative.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;").replace('\'', "&#39;")),
                        Err(_) => capture[0].to_string(),
                    }
                }).into_owned();
                if let Some(source) = source {
                    let source = source.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;").replace('>', "&gt;").replace('\'', "&#39;");
                    let at = rewritten.len() - usize::from(rewritten.ends_with('/'));
                    rewritten.insert_str(at, &format!(" source_path=\"{source}\""));
                }
                content.replace_range(start..end, &rewritten);
            }
            for (start, end) in ChatMarkupRegex::workspace_attachment_ranges(&content).into_iter().rev() {
                let Some(openEnd) = content[start..end].find('>') else { continue; };
                let bodyStart = start + openEnd + 1;
                let Some(closeStart) = content[bodyStart..end].rfind('<') else { continue; };
                let bodyEnd = bodyStart + closeStart;
                if let Ok(relative) = VfsPath::relativeFileToolPath(base, &content[bodyStart..bodyEnd]) {
                    content.replace_range(bodyStart..bodyEnd, &relative);
                }
            }
            turn.content = content;
        }
    }

    /// Splits mixed text and XML-like assistant output into ordered tag segments.
    pub fn split_xml_tag(&self, content: &str) -> Vec<Vec<String>> {
        let mut tags = Vec::new();
        let mut cursor = 0;
        while let Some(open_offset) = content[cursor..].find('<') {
            let open_start = cursor + open_offset;
            let text = &content[cursor..open_start];
            if !text.trim().is_empty() {
                tags.push(vec!["text".to_string(), text.to_string()]);
            }
            let open_end = match content[open_start..].find('>') {
                Some(value) => open_start + value,
                None => break,
            };
            let tag_name = content[open_start + 1..open_end]
                .split_whitespace()
                .next()
                .unwrap_or("")
                .trim_start_matches('/')
                .to_string();
            if tag_name.is_empty() {
                cursor = open_end + 1;
                continue;
            }
            let close_tag = format!("</{}>", tag_name);
            let body_start = open_end + 1;
            if let Some(close_offset) = content[body_start..].find(&close_tag) {
                let body_end = body_start + close_offset;
                let end = body_end + close_tag.len();
                tags.push(vec![tag_name, content[open_start..end].to_string()]);
                cursor = end;
            } else {
                cursor = open_end + 1;
            }
        }
        let tail = &content[cursor..];
        if !tail.trim().is_empty() {
            tags.push(vec!["text".to_string(), tail.to_string()]);
        }
        tags
    }

    /// Normalizes assistant and tool turns before sending them to a model provider.
    pub fn normalize_conversation_history_for_model(
        &self,
        chat_history: &[PromptTurn],
    ) -> Vec<PromptTurn> {
        chat_history
            .iter()
            .map(|turn| match turn.kind {
                PromptTurnKind::ASSISTANT
                | PromptTurnKind::TOOL_CALL
                | PromptTurnKind::TOOL_RESULT => PromptTurn {
                    kind: turn.kind.clone(),
                    content: self.normalize_tool_result_markup_for_model(&turn.content),
                    tool_name: turn.tool_name.clone(),
                    metadata: turn.metadata.clone(),
                },
                _ => turn.clone(),
            })
            .collect()
    }

    /// Rewrites assistant output containing tool markup into assistant, tool-call, and status turns.
    pub fn process_chat_message_with_tools(
        &self,
        content: &str,
        xml_tags: &[Vec<String>],
        prepared_history: &mut Vec<PromptTurn>,
        _index: usize,
        _history_size: usize,
    ) {
        if xml_tags.is_empty() {
            prepared_history.push(PromptTurn {
                kind: PromptTurnKind::ASSISTANT,
                content: content.to_string(),
                tool_name: None,
                metadata: Default::default(),
            });
            return;
        }

        let mut segments = Vec::new();
        for tag in xml_tags {
            let tag_name = tag.get(0).cloned().unwrap_or_default();
            let normalized_tag_name =
                ChatMarkupRegex::normalize_tool_like_tag_name(Some(&tag_name))
                    .unwrap_or_else(|| tag_name.clone());
            let tag_content = tag.get(1).cloned().unwrap_or_default();

            match normalized_tag_name.as_str() {
                "text" => {
                    if !tag_content.trim().is_empty() {
                        segments.push(PromptTurn::new(PromptTurnKind::ASSISTANT, tag_content));
                    }
                }
                "think" | "thinking" => {
                    segments.push(PromptTurn::new(PromptTurnKind::ASSISTANT, tag_content));
                }
                "status" => {
                    let kind = if tag_content.contains("type=\"complete\"")
                        || tag_content.contains("type=\"wait_for_user_need\"")
                    {
                        PromptTurnKind::ASSISTANT
                    } else {
                        PromptTurnKind::USER
                    };
                    segments.push(PromptTurn::new(kind, tag_content));
                }
                "tool_result" => {
                    segments.push(PromptTurn::new(
                        PromptTurnKind::TOOL_RESULT,
                        self.normalize_tool_result_markup_for_model(&tag_content),
                    ));
                }
                "tool" => {
                    segments.push(PromptTurn::new(PromptTurnKind::TOOL_CALL, tag_content));
                }
                _ => {
                    segments.push(PromptTurn::new(PromptTurnKind::ASSISTANT, tag_content));
                }
            }
        }

        let mut merged_segments = Vec::new();
        let mut current_kind: Option<PromptTurnKind> = None;
        let mut current_content = String::new();
        let mut current_tool_name: Option<String> = None;
        let mut current_metadata: HashMap<String, Value> = HashMap::new();

        for segment in segments {
            let should_merge_current = current_kind
                .as_ref()
                .map(|kind| {
                    *kind == segment.kind
                        && segment.kind != PromptTurnKind::TOOL_CALL
                        && segment.kind != PromptTurnKind::TOOL_RESULT
                })
                .unwrap_or(false);
            if should_merge_current {
                current_content.push('\n');
                current_content.push_str(&segment.content);
            } else {
                if !current_content.is_empty() {
                    if let Some(kind) = current_kind.clone() {
                        merged_segments.push(PromptTurn {
                            kind,
                            content: current_content.trim().to_string(),
                            tool_name: current_tool_name.clone(),
                            metadata: current_metadata.clone(),
                        });
                    }
                    current_content.clear();
                }
                current_kind = Some(segment.kind.clone());
                current_tool_name = segment.tool_name.clone();
                current_metadata = segment.metadata.clone();
                current_content.push_str(&segment.content);
            }
        }

        if !current_content.is_empty() {
            if let Some(kind) = current_kind {
                merged_segments.push(PromptTurn {
                    kind,
                    content: current_content.trim().to_string(),
                    tool_name: current_tool_name,
                    metadata: current_metadata,
                });
            }
        }

        prepared_history.extend(merged_segments);
    }

    pub fn build_preferences_text(&self, profile_items: &[(String, String)]) -> String {
        profile_items
            .iter()
            .map(|(key, value)| format!("{}: {}", key, value))
            .collect::<Vec<_>>()
            .join("\n")
    }

    /// Runs summary hooks and generation with progress and required retry-error delivery.
    pub async fn generateSummaryWithProgress(
        &self,
        context: ConversationContext,
        previousSummary: Option<String>,
        multiServiceManager: &mut MultiServiceManager,
        progress: Option<SummaryProgressCallback>,
        trigger: Option<SummaryTriggerContext>,
        onNonFatalError: Arc<dyn Fn(String) + Send + Sync>,
    ) -> Result<(String, TokenCounts), AiServiceError> {
        let useEnglish = false;
        let summaryConfig = multiServiceManager.getModelConfigForFunction(FunctionType::SUMMARY)?;
        let sameModel = summaryConfig.providerId == context.model_binding.providerId
            && summaryConfig.modelId == context.model_binding.modelId;
        let modelParameters = if sameModel { context.model_parameters } else { summaryConfig.parameters };
        let thinking = if sameModel { context.thinking } else { RequestThinking::default() };
        let availableTools = context.available_tools;
        let mut summaryHistory = context.history;
        let mut systemPrompt = summaryHistory.iter().find(|turn| turn.kind == PromptTurnKind::SYSTEM)
            .map(|turn| turn.content.clone()).unwrap_or_default();
        let serializedModelParameters = serializeSummaryHookModelParameters(&modelParameters);
        let summaryService = multiServiceManager.getServiceForFunction(FunctionType::SUMMARY)?;
        let providerModel = {
            let service = summaryService.lock().await;
            service.provider_model()
        };
        let mut summaryPrompt = FunctionalPrompts::summaryContinuationInstruction(useEnglish);
        let executionContext = ToolExecutionManager::currentToolRuntimeContext();
        let summaryChatId = executionContext.as_ref().and_then(|context| context.callerChatId.clone());
        let mut baseSummaryMetadata = std::collections::HashMap::from([
            ("providerModel".to_string(), json!(providerModel)),
            ("sameConversationModel".to_string(), json!(sameModel)),
            ("availableToolCount".to_string(), json!(availableTools.len())),
            (
                "sourceMessageCount".to_string(),
                json!(summaryHistory.len()),
            ),
        ]);

        if let Some(context) = executionContext {
            baseSummaryMetadata.insert("executionContext".to_string(), json!({
                "chatId": context.callerChatId,
                "participantId": context.callerParticipantId,
            }));
        }
        if let Some(trigger) = trigger {
            baseSummaryMetadata.insert("trigger".to_string(), trigger.metadata());
        }

        let beforePrepareBaseContext = SummaryHookContext {
            stage: "before_prepare_summary_prompt".to_string(),
            chat_id: summaryChatId.clone(),
            use_english: Some(useEnglish),
            previous_summary: previousSummary.clone(),
            prepared_history: buildSummaryPreparedHistory(
                systemPrompt.clone(), summaryHistory.clone(), summaryPrompt.clone(),
            ),
            chat_history: summaryHistory,
            system_prompt: Some(systemPrompt),
            summary_prompt: Some(summaryPrompt),
            summary_result: None,
            model_parameters: serializedModelParameters.clone(),
            metadata: baseSummaryMetadata,
        };
        let beforePrepareContext =
            self.runtime_context.summary_hooks().dispatchSummaryGenerateHooks(beforePrepareBaseContext.clone())
            .await
            .map_err(AiServiceError::RequestFailed)?;
        let mut preparedHistory = reconcileSummaryPreparedHistory(
            &beforePrepareBaseContext, &beforePrepareContext,
        );
        summaryHistory = beforePrepareContext.chat_history;
        systemPrompt = beforePrepareContext.system_prompt.expect(
            "SummaryHookContext.system_prompt must be present after before_prepare_summary_prompt",
        );
        summaryPrompt = beforePrepareContext.summary_prompt.expect(
            "SummaryHookContext.summary_prompt must be present after before_prepare_summary_prompt",
        );
        let beforeSendBaseContext = SummaryHookContext {
            stage: "before_send_to_model".to_string(),
            chat_id: summaryChatId.clone(),
            use_english: Some(useEnglish),
            previous_summary: previousSummary.clone(),
            chat_history: summaryHistory,
            prepared_history: preparedHistory.clone(),
            system_prompt: Some(systemPrompt),
            summary_prompt: Some(summaryPrompt),
            summary_result: None,
            model_parameters: serializedModelParameters.clone(),
            metadata: {
                let mut metadata = beforePrepareContext.metadata;
                metadata.insert(
                    "preparedMessageCount".to_string(),
                    json!(preparedHistory.len()),
                );
                metadata
            },
        };
        let beforeSendContext =
            self.runtime_context.summary_hooks().dispatchSummaryGenerateHooks(beforeSendBaseContext.clone())
            .await
            .map_err(AiServiceError::RequestFailed)?;
        preparedHistory = reconcileSummaryPreparedHistory(&beforeSendBaseContext, &beforeSendContext);
        summaryHistory = beforeSendContext.chat_history;
        systemPrompt = beforeSendContext
            .system_prompt
            .expect("SummaryHookContext.system_prompt must be present after before_send_to_model");
        summaryPrompt = beforeSendContext
            .summary_prompt
            .expect("SummaryHookContext.summary_prompt must be present after before_send_to_model");
        if let Some(callback) = &progress { callback("summary_preparing"); }
        let startedAtMs = currentTimeMillis();
        let mut firstOutputAtMs = None::<i64>;
        let mut summaryStream = {
            let mut service = summaryService.lock().await;
            service.reset_token_counts();
            service
                .send_message(SendMessageRequest {
                    chat_history: preparedHistory.clone(),
                    model_parameters: modelParameters,
                    thinking,
                    stream: true,
                    available_tools: availableTools,
                    preserve_think_in_history: false,
                    enable_retry: true,
                    on_non_fatal_error: Some(onNonFatalError),
                    on_tool_invocation: None,
                })
                .await?
        };
        let content = collect_response_text_observed(summaryStream, || {
            if firstOutputAtMs.is_none() {
                firstOutputAtMs = Some(currentTimeMillis());
            }
        })
        .await?;
        let completedAtMs = currentTimeMillis();
        if !ToolExecutionManager::extractToolInvocations(&content).is_empty() {
            return Err(AiServiceError::RequestFailed("Conversation summary attempted to call a tool".into()));
        }
        let mut summaryContent = ChatMarkupRegex::remove_meta_tags(&removeThinkingContent(content.trim()));
        let (usage, cacheWriteTokens, reasoningTokens, reportedUsage) = {
            let service = summaryService.lock().await;
            (
                TokenCounts {
                    input: service.input_token_count(),
                    cached_input: service.cached_input_token_count(),
                    output: service.output_token_count(),
                },
                service.cache_write_input_token_count(),
                service.reasoning_token_count(),
                service.reported_token_usage(),
            )
        };
        operit_util::AppLogger::AppLogger::i("ConversationService", &format!(
            "chat.summary.usage providerModel={} sameConversationModel={} inputTokens={} cachedInputTokens={} outputTokens={}",
            providerModel, sameModel, usage.input, usage.cached_input, usage.output,
        ));

        let afterGenerateContext =
            self.runtime_context.summary_hooks().dispatchSummaryGenerateHooks(SummaryHookContext {
                stage: "after_generate_summary".to_string(),
                chat_id: summaryChatId.clone(),
                use_english: Some(useEnglish),
                previous_summary: previousSummary,
                chat_history: summaryHistory,
                prepared_history: preparedHistory.clone(),
                system_prompt: Some(systemPrompt),
                summary_prompt: Some(summaryPrompt),
                summary_result: Some(summaryContent.clone()),
                model_parameters: serializedModelParameters,
                metadata: {
                    let mut metadata = beforeSendContext.metadata;
                    metadata.insert(
                        "preparedMessageCount".to_string(),
                        json!(preparedHistory.len()),
                    );
                    metadata.insert("inputTokens".to_string(), json!(usage.input));
                    metadata.insert(
                        "cachedInputTokens".to_string(),
                        json!(usage.cached_input),
                    );
                    metadata.insert("outputTokens".to_string(), json!(usage.output));
                    metadata
                },
            })
            .await
            .map_err(AiServiceError::RequestFailed)?;
        summaryContent = afterGenerateContext.summary_result.expect(
            "SummaryHookContext.summary_result must be present after after_generate_summary",
        );
        summaryContent = ChatMarkupRegex::remove_meta_tags(&summaryContent);
        validateSummaryContent(&summaryContent)?;
        if let Some(reported) = &reportedUsage {
            self.runtime_context.support().updateTokensForProviderModel(
                &providerModel,
                reported.totalInputTokens.unwrap_or(0),
                reported.billed_output_tokens().unwrap_or(0),
                reported.cachedInputTokens.unwrap_or(0),
            ).map_err(AiServiceError::RequestFailed)?;
        }
        let (estimatedCost, currency) = match summaryConfig.pricing.as_ref().and_then(|pricing| {
            reportedUsage.as_ref().and_then(|usage| usage.estimated_cost(pricing))
                .map(|cost| (cost, operit_model::ProviderQuota::pricing_currency_code(&pricing.currency).to_string()))
        }) {
            Some(cost) => cost,
            None => (0.0, String::new()),
        };
        self.runtime_context.support().recordProviderModelRequest(UsageRequestCapture {
                reportedUsage,
                providerModel,
                functionType: FunctionType::SUMMARY,
                source: UsageRequestSource::SUMMARY_GENERATION,
                chatId: summaryChatId,
                inputTokens: usage.input,
                outputTokens: usage.output,
                cachedInputTokens: usage.cached_input,
                cacheWriteTokens,
                reasoningTokens,
                waitDurationMs: firstOutputAtMs
                    .map(|first| (first - startedAtMs).max(0))
                    .unwrap_or_else(|| (completedAtMs - startedAtMs).max(0)),
                outputDurationMs: firstOutputAtMs
                    .map(|first| (completedAtMs - first).max(0))
                    .unwrap_or(0),
                totalDurationMs: (completedAtMs - startedAtMs).max(0),
                status: UsageRequestStatus::COMPLETED,
                originNodeId: String::new(),
                providerId: summaryConfig.providerId,
                keyId: String::new(),
                keyFingerprint: operit_model::ProviderQuota::mask_api_key_fingerprint(&summaryConfig.apiKey),
                estimatedCost,
                currency,
                stream: true,
            })
            .map_err(AiServiceError::RequestFailed)?;
        Ok((summaryContent, usage))
    }

    /// Generates a concise title from the first user message and attachment names.
    #[allow(non_snake_case)]
    pub async fn generateConversationTitle(
        &self,
        chatId: String,
        user_text: String,
        attachment_file_names: Vec<String>,
        multi_service_manager: &mut MultiServiceManager,
        onNonFatalError: Arc<dyn Fn(String) + Send + Sync>,
    ) -> Result<String, AiServiceError> {
        let use_english = false;
        let prepared_history = vec![
            PromptTurn::new(
                PromptTurnKind::SYSTEM,
                FunctionalPrompts::conversationTitleSystemPrompt(use_english).to_string(),
            ),
            PromptTurn::new(
                PromptTurnKind::USER,
                FunctionalPrompts::conversationTitleUserPrompt(
                    &user_text,
                    &attachment_file_names,
                    use_english,
                ),
            ),
        ];
        let titleConfig = multi_service_manager
            .getModelConfigForFunction(FunctionType::TITLE_GENERATION)?;
        let model_parameters =
            multi_service_manager.getModelParametersForFunction(FunctionType::TITLE_GENERATION)?;
        let title_service =
            multi_service_manager.getServiceForFunction(FunctionType::TITLE_GENERATION)?;
        let provider_model = {
            let service = title_service.lock().await;
            service.provider_model()
        };
        let startedAtMs = currentTimeMillis();
        let mut firstOutputAtMs = None::<i64>;
        let mut title_stream = {
            let mut service = title_service.lock().await;
            service
                .send_message(SendMessageRequest {
                    chat_history: prepared_history,
                    model_parameters,
                    thinking: RequestThinking::default(),
                    stream: false,
                    available_tools: Vec::new(),
                    preserve_think_in_history: false,
                    enable_retry: false,
                    on_non_fatal_error: Some(onNonFatalError),
                    on_tool_invocation: None,
                })
                .await?
        };
        let title_content = collect_response_text_observed(title_stream, || {
            if firstOutputAtMs.is_none() {
                firstOutputAtMs = Some(currentTimeMillis());
            }
        })
        .await?;
        let completedAtMs = currentTimeMillis();
        let title = sanitizeConversationTitle(&ChatMarkupRegex::remove_meta_tags(
            &removeThinkingContent(&title_content),
        ));
        let (input_tokens, cached_input_tokens, cache_write_tokens, reasoning_tokens, output_tokens, reportedUsage) = {
            let service = title_service.lock().await;
            (
                service.input_token_count(),
                service.cached_input_token_count(),
                service.cache_write_input_token_count(),
                service.reasoning_token_count(),
                service.output_token_count(),
                service.reported_token_usage(),
            )
        };
        if let Some(reported) = &reportedUsage {
            self.runtime_context.support().updateTokensForProviderModel(
                &provider_model,
                reported.totalInputTokens.unwrap_or(0),
                reported.billed_output_tokens().unwrap_or(0),
                reported.cachedInputTokens.unwrap_or(0),
            ).map_err(AiServiceError::RequestFailed)?;
        }
        let totalDurationMs = (completedAtMs - startedAtMs).max(0);
        let waitDurationMs = firstOutputAtMs
            .map(|first| (first - startedAtMs).max(0))
            .unwrap_or(totalDurationMs);
        let outputDurationMs = firstOutputAtMs
            .map(|first| (completedAtMs - first).max(0))
            .unwrap_or(0);
        let (estimatedCost, currency) = match titleConfig.pricing.as_ref().and_then(|pricing| {
            reportedUsage.as_ref().and_then(|usage| usage.estimated_cost(pricing))
                .map(|cost| (cost, operit_model::ProviderQuota::pricing_currency_code(&pricing.currency).to_string()))
        }) {
            Some(cost) => cost,
            None => (0.0, String::new()),
        };
        self.runtime_context.support().recordProviderModelRequest(UsageRequestCapture {
                reportedUsage,
                providerModel: provider_model,
                functionType: FunctionType::TITLE_GENERATION,
                source: UsageRequestSource::TITLE_GENERATION,
                chatId: Some(chatId),
                inputTokens: input_tokens,
                outputTokens: output_tokens,
                cachedInputTokens: cached_input_tokens,
                cacheWriteTokens: cache_write_tokens,
                reasoningTokens: reasoning_tokens,
                waitDurationMs,
                outputDurationMs,
                totalDurationMs,
                status: UsageRequestStatus::COMPLETED,
                originNodeId: String::new(),
                providerId: titleConfig.providerId,
                keyId: String::new(),
                keyFingerprint: operit_model::ProviderQuota::mask_api_key_fingerprint(&titleConfig.apiKey),
                estimatedCost,
                currency,
                stream: false,
            })
            .map_err(AiServiceError::RequestFailed)?;
        Ok(title)
    }

    pub fn translate_text(&self, text: &str) -> String {
        text.to_string()
    }

    pub fn generate_package_description(
        &self,
        plugin_name: &str,
        tool_descriptions: &[String],
    ) -> String {
        format!("{}\n{}", plugin_name, tool_descriptions.join("\n"))
    }

    pub fn analyze_image_with_intent(&self, image_path: &str, user_intent: Option<&str>) -> String {
        build_media_intent_prompt("image", image_path, user_intent)
    }

    pub fn analyze_audio_with_intent(&self, audio_path: &str, user_intent: Option<&str>) -> String {
        build_media_intent_prompt("audio", audio_path, user_intent)
    }

    pub fn analyze_video_with_intent(&self, video_path: &str, user_intent: Option<&str>) -> String {
        build_media_intent_prompt("video", video_path, user_intent)
    }

    /// Selects persisted model projections and imports legacy file-mutation summaries.
    fn normalize_tool_result_markup_for_model(&self, content: &str) -> String {
        let blocks = ChatMarkupRegex::tool_result_blocks(content);
        if blocks.is_empty() {
            return content.to_string();
        }

        let mut normalized = String::new();
        let mut cursor = 0usize;
        for block in blocks {
            normalized.push_str(&content[cursor..block.start]);
            if attr_value(&block.raw, "model_content").is_some()
                || attr_value(&block.raw, "blob_hash").is_some() {
                let parts = operit_model::MessagePartCodec::MessagePartCodec::parseAssistantMarkupForHistory(&block.raw);
                normalized.push_str(&operit_model::MessagePartCodec::MessagePartCodec::assistantMarkupWithToolResultLimit(&parts, Some(4_000)));
                cursor = block.end;
                continue;
            }
            let tool_name = attr_value(&block.raw, "name").unwrap_or_default();
            if !FILE_MUTATION_TOOL_NAMES.iter().any(|name| tool_name.eq_ignore_ascii_case(name)) {
                normalized.push_str(&block.raw);
                cursor = block.end;
                continue;
            }

            let Some(request_content) = self.extract_file_mutation_request_content(&block.body) else {
                normalized.push_str(&block.raw);
                cursor = block.end;
                continue;
            };

            let opening_end = block.raw.find('>').unwrap_or(block.raw.len());
            let opening_tag = &block.raw[..=opening_end];
            normalized.push_str(opening_tag);
            normalized.push_str(&request_content);
            normalized.push_str("</");
            normalized.push_str(&block.tag_name);
            normalized.push('>');
            cursor = block.end;
        }
        normalized.push_str(&content[cursor..]);
        normalized
    }

    /// Reads the explicit request summary from historical file-mutation display markup.
    fn extract_file_mutation_request_content(&self, tool_result_body: &str) -> Option<String> {
        let content_body = extract_xml_tag_body_case_insensitive(tool_result_body, "content")
            .unwrap_or(tool_result_body);
        let file_request_content_regex = Regex::new(
            r#"(?is)<file-request-content\b[^>]*><!\[CDATA\[(.*?)\]\]></file-request-content>"#,
        )
        .expect("file request content regex must compile");
        file_request_content_regex
            .captures(content_body)
            .and_then(|captures| {
                captures
                    .get(1)
                    .map(|value| value.as_str().trim().to_string())
            })
    }
}

fn extract_xml_tag_body_case_insensitive<'a>(content: &'a str, tag_name: &str) -> Option<&'a str> {
    let lower = content.to_ascii_lowercase();
    let open_prefix = format!("<{}", tag_name.to_ascii_lowercase());
    let open_start = lower.find(&open_prefix)?;
    let open_end = lower[open_start..].find('>')? + open_start;
    let close_tag = format!("</{}>", tag_name.to_ascii_lowercase());
    let body_start = open_end + 1;
    let close_start = lower[body_start..].find(&close_tag)? + body_start;
    Some(&content[body_start..close_start])
}

/// Builds hook metadata for one prompt-history preparation request.
fn build_prepare_history_metadata(
    request: &PrepareConversationHistoryRequest,
) -> BTreeMap<String, String> {
    let mut metadata = request.prompt_metadata.clone();
    insert_option(
        &mut metadata,
        "workspacePath",
        request.workspace_path.as_ref(),
    );
    metadata.insert(
        "workspaceFolders".to_string(),
        serde_json::to_string(&request.workspace_folders)
            .expect("workspace folder paths must serialize"),
    );
    insert_option(
        &mut metadata,
        "proxySenderName",
        request.proxy_sender_name.as_ref(),
    );
    metadata.insert(
        "hasImageRecognition".to_string(),
        request.has_image_recognition.to_string(),
    );
    metadata.insert(
        "hasAudioRecognition".to_string(),
        request.has_audio_recognition.to_string(),
    );
    metadata.insert(
        "hasVideoRecognition".to_string(),
        request.has_video_recognition.to_string(),
    );
    metadata.insert(
        "chatModelHasDirectAudio".to_string(),
        request.chat_model_has_direct_audio.to_string(),
    );
    metadata.insert(
        "chatModelHasDirectVideo".to_string(),
        request.chat_model_has_direct_video.to_string(),
    );
    metadata.insert(
        "useToolCallApi".to_string(),
        request.use_tool_call_api.to_string(),
    );
    metadata.insert(
        "chatModelHasDirectImage".to_string(),
        request.chat_model_has_direct_image.to_string(),
    );
    metadata
}

fn insert_option(target: &mut BTreeMap<String, String>, key: &str, value: Option<&String>) {
    if let Some(value) = value {
        target.insert(key.to_string(), value.clone());
    }
}

/// Preserves explicit prepared-history edits and rebuilds only changed source components.
#[allow(non_snake_case)]
fn reconcileSummaryPreparedHistory(
    original: &SummaryHookContext,
    updated: &SummaryHookContext,
) -> Vec<PromptTurn> {
    let sourceChanged = updated.chat_history != original.chat_history
        || updated.system_prompt != original.system_prompt
        || updated.summary_prompt != original.summary_prompt;
    if updated.prepared_history != original.prepared_history || !sourceChanged {
        return updated.prepared_history.clone();
    }
    buildSummaryPreparedHistory(
        updated.system_prompt.clone().expect("Summary hooks must retain the system prompt"),
        updated.chat_history.clone(),
        updated.summary_prompt.clone().expect("Summary hooks must retain the summary prompt"),
    )
}

/// Assembles summary source components into provider-facing turns.
#[allow(non_snake_case)]
fn buildSummaryPreparedHistory(
    systemPrompt: String,
    chatHistory: Vec<PromptTurn>,
    summaryPrompt: String,
) -> Vec<PromptTurn> {
    let mut prepared = chatHistory;
    if let Some(system) = prepared.iter_mut().find(|turn| turn.kind == PromptTurnKind::SYSTEM) {
        system.content = systemPrompt;
    } else if !systemPrompt.is_empty() {
        prepared.insert(0, PromptTurn::new(PromptTurnKind::SYSTEM, systemPrompt));
    }
    prepared.push(PromptTurn::new(PromptTurnKind::USER, summaryPrompt));
    prepared
}

#[allow(non_snake_case)]
fn validateSummaryContent(summary: &str) -> Result<(), AiServiceError> {
    if summary.trim().is_empty() {
        return Err(AiServiceError::RequestFailed(
            "Compaction checkpoint was empty".to_string(),
        ));
    }
    Ok(())
}

#[allow(non_snake_case)]
fn serializeSummaryHookModelParameters(
    modelParameters: &[ModelParameter<Value>],
) -> Vec<std::collections::HashMap<String, Value>> {
    modelParameters
        .iter()
        .map(|parameter| {
            std::collections::HashMap::from([
                ("id".to_string(), json!(parameter.id.clone())),
                ("name".to_string(), json!(parameter.name.clone())),
                ("apiName".to_string(), json!(parameter.apiName.clone())),
                (
                    "description".to_string(),
                    json!(parameter.description.clone()),
                ),
                ("defaultValue".to_string(), parameter.defaultValue.clone()),
                ("currentValue".to_string(), parameter.currentValue.clone()),
                ("isEnabled".to_string(), json!(parameter.isEnabled)),
                (
                    "valueType".to_string(),
                    json!(format!("{:?}", parameter.valueType)),
                ),
                ("minValue".to_string(), json!(parameter.minValue.clone())),
                ("maxValue".to_string(), json!(parameter.maxValue.clone())),
                (
                    "category".to_string(),
                    json!(format!("{:?}", parameter.category)),
                ),
                ("isCustom".to_string(), json!(parameter.isCustom)),
            ])
        })
        .collect()
}

#[allow(non_snake_case)]
fn removeThinkingContent(input: &str) -> String {
    let mut remaining = input.to_string();
    loop {
        let Some(start) = remaining.find("<think>") else {
            break;
        };
        let Some(end_relative) = remaining[start + "<think>".len()..].find("</think>") else {
            break;
        };
        let end = start + "<think>".len() + end_relative + "</think>".len();
        remaining.replace_range(start..end, " ");
    }
    remaining.trim().to_string()
}

/// Removes formatting and control characters from a model-generated conversation title.
#[allow(non_snake_case)]
fn sanitizeConversationTitle(raw_title: &str) -> String {
    let Some(first_line) = raw_title
        .lines()
        .map(str::trim)
        .find(|line| !line.is_empty())
    else {
        return String::new();
    };
    let title = first_line
        .trim_start_matches(|character| {
            matches!(character, '#' | '*' | '`' | '_' | '>' | '-' | ' ' | '\t')
        })
        .trim_end_matches(|character| matches!(character, '#' | '*' | '`' | '_'))
        .chars()
        .filter(|character| !character.is_control())
        .collect::<String>();
    let title = title.split_whitespace().collect::<Vec<_>>().join(" ");
    let title = title
        .trim()
        .trim_matches(|character| {
            matches!(
                character,
                '"' | '\'' | '“' | '”' | '‘' | '’' | '「' | '」' | '『' | '』'
            )
        })
        .trim_end_matches(|character| {
            matches!(
                character,
                '.' | '。' | '!' | '！' | '?' | '？' | ':' | '：' | ';' | '；' | ',' | '，'
            )
        });
    title
        .chars()
        .take(40)
        .collect::<String>()
        .trim()
        .to_string()
}

/// Combines the generic system prompt with the explicitly supplied user profile.
fn build_final_system_prompt(
    system_prompt: &str,
    preferences_text: &str,
    disable_user_preference_description: bool,
) -> String {
    let mut final_prompt = String::new();
    final_prompt.push_str(system_prompt);
    if !disable_user_preference_description && !preferences_text.is_empty() {
        final_prompt.push_str("\n\nUSER.md:\n");
        final_prompt.push_str(preferences_text);
    }
    final_prompt
}

fn replace_prompt_placeholders(prompt: &str, ai_name: &str) -> String {
    prompt
        .replace("{{aiName}}", ai_name)
        .replace("{aiName}", ai_name)
}

fn build_media_intent_prompt(media_type: &str, path: &str, user_intent: Option<&str>) -> String {
    match user_intent {
        Some(intent) => format!("{}:{}\n{}", media_type, path, intent),
        None => format!("{}:{}", media_type, path),
    }
}

#[cfg(test)]
mod summary_tests {
    use super::*;
    use crate::chat::hooks::SummaryHookRegistry::{applySummaryHookMutation, SummaryHookMutation};

    /// Projects both historical mutation markup and persisted explicit model content on replay.
    #[test]
    fn file_mutation_history_preserves_reasoning_and_ordinary_reads() {
        use crate::chat::llmprovider::ProviderMediaTestSupport::test_runtime_context;
        use operit_tools::ConversationMarkupManager::{ConversationMarkupManager, ToolResult};
        use operit_plugin_sdk::js_sdk::results::{FileApplyResultData, FileOperationData, ToolResultData};
        let service = ConversationService::new(test_runtime_context());
        let data = FileApplyResultData {
            operation: FileOperationData {
                operation: "write".into(), path: "/a".into(), successful: true,
                details: "Updated /a".into(),
            },
            diffContent: Some("+private_source".into()), aiDiffInstructions: String::new(),
        };
        for name in FILE_MUTATION_TOOL_NAMES {
            let historical = format!("<tool_result name=\"{name}\" status=\"success\">{}</tool_result>", data.toString());
            let projected = service.normalize_tool_result_markup_for_model(&historical);
            assert!(projected.contains("Changes: +1 -0 lines"));
            assert!(!projected.contains("private_source"));
        }
        let result = ToolResult {
            toolName: "custom:edit".into(), success: true, error: None,
            result: ToolResultData::FileApplyResultData(data.clone()),
        };
        let display = ConversationMarkupManager::formatToolResultForDisplay(&result, None);
        let read = format!("<tool_result name=\"read_file\" status=\"success\">{}</tool_result>", data.toString());
        let reasoning = "<think>retained reasoning</think>";
        let turns = vec![
            PromptTurn::new(PromptTurnKind::ASSISTANT, format!("{reasoning}{display}{read}")),
            PromptTurn::new(PromptTurnKind::USER, display.clone()),
        ];
        let projected = service.normalize_conversation_history_for_model(&turns);
        assert!(projected[0].content.starts_with(reasoning));
        assert!(projected[0].content.ends_with(&read));
        assert_eq!(projected[0].content.matches("private_source").count(), 1);
        assert_eq!(projected[1].content, display);
        assert_eq!(service.normalize_conversation_history_for_model(&projected)[0].content, projected[0].content);
    }

    /// Keeps both trigger names and the derived ratio stable across plugin metadata edits.
    #[test]
    fn automatic_summary_trigger_preserves_the_hook_contract() {
        for (point, name) in [
            (SummaryTriggerPoint::BeforeSend, "before_send"),
            (SummaryTriggerPoint::AfterReply, "after_reply"),
        ] {
            let trigger = SummaryTriggerContext {
                current_tokens: 6094, max_tokens: 2000,
                token_usage_threshold: 0.25, trigger_point: point,
            }.metadata();
            assert_eq!(trigger, json!({
                "currentTokens": 6094, "maxTokens": 2000,
                "tokenUsageThreshold": 0.25, "usageRatio": 3.047, "triggerPoint": name,
            }));
            let mut context = summary_context();
            context.metadata.insert("trigger".into(), trigger.clone());
            let updated = applySummaryHookMutation(context, SummaryHookMutation {
                metadata: HashMap::from([("plugin".into(), json!(true))]), ..Default::default()
            });
            assert_eq!(updated.metadata["trigger"], trigger);
        }
    }

    /// Creates the same proposed prompt supplied to the summary preparation hooks.
    fn summary_context() -> SummaryHookContext {
        let history = vec![PromptTurn::new(PromptTurnKind::USER, "conversation")];
        SummaryHookContext {
            stage: "before_prepare_summary_prompt".into(), chat_id: None,
            use_english: Some(false), previous_summary: None,
            prepared_history: buildSummaryPreparedHistory("system".into(), history.clone(), "summarize".into()),
            chat_history: history, system_prompt: Some("system".into()),
            summary_prompt: Some("summarize".into()), summary_result: None,
            model_parameters: Vec::new(), metadata: HashMap::new(),
        }
    }

    /// Keeps a plugin's prepared history through a subsequent stage that only adds metadata.
    #[test]
    fn summary_custom_history_survives_the_next_stage() {
        let original = summary_context();
        let custom = vec![PromptTurn::new(PromptTurnKind::USER, "plugin prompt")];
        let mut prepared = applySummaryHookMutation(original.clone(), SummaryHookMutation {
            prepared_history: Some(custom.clone()), ..Default::default()
        });
        prepared.prepared_history = reconcileSummaryPreparedHistory(&original, &prepared);
        prepared.stage = "before_send_to_model".into();
        let updated = applySummaryHookMutation(prepared.clone(), SummaryHookMutation {
            metadata: HashMap::from([("plugin".into(), json!(true))]), ..Default::default()
        });
        assert_eq!(reconcileSummaryPreparedHistory(&prepared, &updated), custom);
    }

    /// Honors an explicitly cleared history even when a plugin also replaces source text.
    #[test]
    fn summary_empty_prepared_history_is_an_explicit_replacement() {
        let original = summary_context();
        let updated = applySummaryHookMutation(original.clone(), SummaryHookMutation {
            prepared_history: Some(Vec::new()), summary_prompt: Some("changed".into()),
            ..Default::default()
        });
        assert!(reconcileSummaryPreparedHistory(&original, &updated).is_empty());
    }

    /// Reflects text and conversation edits when the plugin leaves the prepared array unchanged.
    #[test]
    fn summary_source_edits_update_the_actual_request() {
        let original = summary_context();
        let updated = applySummaryHookMutation(original.clone(), SummaryHookMutation {
            chat_history: Some(Vec::new()), system_prompt: Some("custom system".into()),
            summary_prompt: Some(String::new()), ..Default::default()
        });
        let request = reconcileSummaryPreparedHistory(&original, &updated);
        assert_eq!(request.len(), 2);
        assert_eq!(request[0].content, "custom system");
        assert_eq!(request[1].content, "");
    }

    #[test]
    fn missing_template_does_not_reject_nonempty_summary() {
        for summary in [
            "A short conversation summary.",
            "## 进展\n已完成检查，等待用户选择。",
            "Custom summary from a plugin",
        ] {
            assert!(validateSummaryContent(summary).is_ok());
        }
        assert!(validateSummaryContent(" \n\t").is_err());
    }

    /// Keeps previous checkpoints in history while appending either language's summary directive.
    #[test]
    fn summary_prompt_inherits_previous_summary_in_both_languages() {
        for use_english in [false, true] {
            let previous = "Important context from the previous conversation.";
            let history = vec![
                PromptTurn::new(PromptTurnKind::SYSTEM, "conversation rules"),
                PromptTurn::new(PromptTurnKind::SUMMARY, previous),
                PromptTurn::new(PromptTurnKind::USER, "new question"),
            ];
            let prepared = buildSummaryPreparedHistory(
                "conversation rules".into(), history.clone(),
                FunctionalPrompts::summaryContinuationInstruction(use_english),
            );
            assert_eq!(&prepared[..history.len()], history.as_slice());
            assert_eq!(prepared.iter().filter(|turn| turn.content == previous).count(), 1);
            assert_eq!(prepared.last().unwrap().kind, PromptTurnKind::USER);
            assert!(prepared.last().unwrap().content.contains(FunctionalPrompts::summaryPrompt(use_english)));
        }
    }

    /// Keeps provider reasoning signatures and structured identities in the cached prefix.
    #[test]
    fn summary_retains_protocol_meta_and_turn_identity() {
        let mut turn = PromptTurn::new(
            PromptTurnKind::ASSISTANT,
            r#"before<meta provider="openai:reasoning">SECRET</meta>after"#,
        );
        turn.metadata.insert("author".to_string(), json!("participant"));
        let history = vec![
            PromptTurn::new(PromptTurnKind::SYSTEM, "original rules"),
            PromptTurn::new(PromptTurnKind::SUMMARY, "previous checkpoint"),
            PromptTurn::new(PromptTurnKind::USER, "question"),
            turn,
            PromptTurn::new(PromptTurnKind::TOOL_CALL, "call"),
            PromptTurn::new(PromptTurnKind::TOOL_RESULT, "result"),
        ];
        let prepared = buildSummaryPreparedHistory(
            "original rules".into(), history.clone(), FunctionalPrompts::summaryContinuationInstruction(false),
        );
        assert_eq!(&prepared[..history.len()], history.as_slice());
        assert_eq!(prepared.len(), history.len() + 1);
        assert_eq!(prepared.last().unwrap().kind, PromptTurnKind::USER);
    }

    /// Exercises real provider serializers rather than comparing only internal message structs.
    #[test]
    fn summary_wire_requests_preserve_deepseek_and_responses_prefixes() {
        use crate::chat::llmprovider::DeepseekProvider::DeepseekProvider;
        use crate::chat::llmprovider::OpenAIResponsesProvider::OpenAIResponsesProvider;
        use crate::chat::llmprovider::ProviderMediaTestSupport::{send_request, test_runtime_context};
        use operit_model::ToolPrompt::ToolPrompt;

        let history = vec![
            PromptTurn::new(PromptTurnKind::SYSTEM, "original system"),
            PromptTurn::new(PromptTurnKind::SUMMARY, "original checkpoint"),
            PromptTurn::new(PromptTurnKind::USER, "original question"),
            PromptTurn::new(PromptTurnKind::ASSISTANT, "original reply"),
        ];
        let mut chat = send_request(history.clone());
        chat.available_tools = vec![ToolPrompt::new("read_file".into(), "Read a file".into())];
        let mut summary = send_request(buildSummaryPreparedHistory(
            "original system".into(), history, FunctionalPrompts::summaryContinuationInstruction(false),
        ));
        summary.available_tools = chat.available_tools.clone();

        for endpoint in ["https://fixture.invalid/chat/completions", "https://fixture.invalid/responses"] {
            let provider = DeepseekProvider::new(
                endpoint.into(), String::new().into(), "deepseek-flash".into(), "DEEPSEEK".into(),
                Vec::new(), false, false, false, Vec::new(), true, test_runtime_context(),
            );
            let original = provider.create_request_body(&chat).unwrap();
            let compact = provider.create_request_body(&summary).unwrap();
            let field = if endpoint.ends_with("responses") { "input" } else { "messages" };
            let prefix = original[field].as_array().unwrap();
            assert_eq!(&compact[field].as_array().unwrap()[..prefix.len()], prefix.as_slice());
            assert_eq!(original["tools"], compact["tools"]);
        }

        let responses = OpenAIResponsesProvider::new(
            "https://fixture.invalid/responses".into(), String::new().into(), "test".into(),
            "OPENAI_RESPONSES".into(), Vec::new(), false, false, false, Vec::new(), true, test_runtime_context(),
        );
        let original = responses.create_request_body(&chat).unwrap();
        let compact = responses.create_request_body(&summary).unwrap();
        assert_eq!(original["prompt_cache_key"], compact["prompt_cache_key"]);
        assert!(original["prompt_cache_key"].is_string());
        let prefix = original["input"].as_array().unwrap();
        assert_eq!(&compact["input"].as_array().unwrap()[..prefix.len()], prefix.as_slice());
        assert_eq!(original["tools"], compact["tools"]);
    }
}


#[cfg(test)]
mod relative_attachment_tests {
    use super::*;

    fn prepared(content: &str, base: &str) -> String {
        let stored = PromptTurn::new(PromptTurnKind::USER, content);
        let mut history = vec![stored.clone()];
        ConversationService::use_relative_attachment_paths(&mut history, base);
        assert_eq!(stored.content, content);
        history.remove(0).content
    }

    #[test]
    fn workspace_and_output_attachments_expose_the_same_relative_path() {
        for base in ["/operitapp/workspaces/project", "/operitapp/outputs/family"] {
            let source = format!(r#"<attachment id="{base}/.operit/attachments/id/report.pdf" path="{base}/.operit/attachments/id/report.pdf" node_id="source">body</attachment>"#);
            let visible = prepared(&source, base);
            assert!(visible.contains(r#"id=".operit/attachments/id/report.pdf""#));
            assert!(visible.contains(r#"path=".operit/attachments/id/report.pdf""#));
            assert!(visible.contains(r#"node_id="source""#));
            assert!(visible.contains(&format!(r#"source_path="source://{}/.operit/attachments/id/report.pdf""#, base.trim_start_matches('/'))));
            assert!(visible.ends_with(">body</attachment>"));
        }
    }

    #[test]
    fn history_is_rebased_from_stable_locators_after_a_workspace_change() {
        let content = r#"<attachment id="/operitapp/outputs/family/.operit/attachments/id/file.pdf" path="/operitapp/outputs/family/.operit/attachments/id/file.pdf"/>"#;
        assert!(prepared(content, "/operitapp/outputs/family").contains(r#"path=".operit/attachments/id/file.pdf""#));
        let visible = prepared(content, "/operitapp/workspaces/project");
        let path = unescape_xml_attribute(&attr_value(&visible, "path").unwrap());
        assert_eq!(VfsPath::resolveFileToolPath(Some("/operitapp/workspaces/project"), &path).unwrap(),
            "/operitapp/outputs/family/.operit/attachments/id/file.pdf");
    }

    /// A source address stays absolute when the execution directory belongs to another conversation.
    #[test]
    fn remote_attachment_source_survives_rebasing_and_xml_escaping() {
        let path = "/operitapp/outputs/phone/.operit/attachments/id/图 & \"quote\".png";
        let content = r#"<attachment path="/operitapp/outputs/phone/.operit/attachments/id/图 &amp; &quot;quote&quot;.png" node_id="android-source"/>"#;
        let visible = prepared(content, "/operitapp/outputs/desktop");
        assert!(visible.ends_with("/>"));
        let source = unescape_xml_attribute(&attr_value(&visible, "source_path").unwrap());
        assert_eq!(source, format!("android-source:/{path}"));
        assert_eq!(prepared(&visible, "/operitapp/outputs/desktop"), visible);
        let local = unescape_xml_attribute(&attr_value(&visible, "path").unwrap());
        assert_eq!(VfsPath::resolveFileToolPath(Some("/operitapp/outputs/desktop"), &local).unwrap(), path);
        let legacy = prepared(r#"<attachment path="/operitapp/outputs/phone/file.png"/>"#, "/operitapp/outputs/desktop");
        assert!(!legacy.contains("source_path="));
    }

    #[test]
    fn attributes_keep_escaping_and_attachment_bodies_are_not_rewritten() {
        let base = "/app/workspaces/a&b";
        let content = r#"prefix <attachment path = '/operitapp/workspaces/a&amp;b/中文 &quot;file&#39;.pdf' id="/operitapp/workspaces/a&amp;b/中文 &quot;file&#39;.pdf" content="/operitapp/workspaces/unchanged">/operitapp/body</attachment> suffix"#;
        let visible = prepared(content, base);
        assert_eq!(unescape_xml_attribute(&attr_value(&visible, "path").unwrap()), "中文 \"file'.pdf");
        assert!(visible.contains(r#"content="/operitapp/workspaces/unchanged""#));
        assert!(visible.ends_with(">/operitapp/body</attachment> suffix"));
    }

    #[test]
    fn multimodal_and_inline_identifiers_are_preserved_while_reference_paths_are_relative() {
        let content = r#"<image_link id="pool-id"/><attachment id="pasted_text_1" content="inline"/><attachment id="/operitapp/outputs/family/.operit/attachments/id/big.zip.operit-ref.json" path="/operitapp/outputs/family/.operit/attachments/id/big.zip.operit-ref.json"/>"#;
        let visible = prepared(content, "/operitapp/outputs/family");
        assert!(visible.starts_with(r#"<image_link id="pool-id"/><attachment id="pasted_text_1" content="inline"/>"#));
        assert!(visible.contains(r#"path=".operit/attachments/id/big.zip.operit-ref.json""#));
    }

    #[test]
    fn workspace_notices_use_dot_without_modifying_other_message_roles() {
        let content = "<workspace_attachment>/operitapp/workspaces/project</workspace_attachment>";
        assert_eq!(prepared(content, "/app/workspaces/project"), "<workspace_attachment>.</workspace_attachment>");
        let mut history = vec![PromptTurn::new(PromptTurnKind::ASSISTANT, content)];
        ConversationService::use_relative_attachment_paths(&mut history, "/app/workspaces/project");
        assert_eq!(history[0].content, content);
    }
}

#[cfg(test)]
mod nova_blob_history_tests {
    use super::*;
    #[test]
    fn normalization_projects_old_addresses_even_when_new_results_have_none() {
        let service = ConversationService::new(crate::chat::llmprovider::ProviderMediaTestSupport::test_runtime_context());
        let payload="界".repeat(6000);
        let addressed=format!("<tool_result name=\"read_file\" status=\"success\" blob_hash=\"{}\">{payload}</tool_result>","a".repeat(64));
        let plain="<tool_result name=\"read_tool_result\" status=\"success\">requested slice</tool_result>";
        let history=vec![PromptTurn::new(PromptTurnKind::TOOL_RESULT,addressed.clone()),PromptTurn::new(PromptTurnKind::TOOL_RESULT,plain)];
        let normalized=service.normalize_conversation_history_for_model(&history);
        assert!(normalized[0].content.contains("read_tool_result"));
        assert!(!normalized[0].content.contains("blob_hash="));
        assert!(!normalized[0].content.contains(&payload));
        assert_eq!(normalized[1].content,plain);
        assert_eq!(service.normalize_conversation_history_for_model(&normalized),normalized);
        assert_eq!(history[0].content,addressed);
    }
}
