import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";

const root = new URL("../../../../../", import.meta.url);
let checks = 0;

/** Reads one explicit repository source without searching or rewriting production files. */
function source(path) { return readFileSync(fileURLToPath(new URL(path, root)), "utf8"); }

/** Counts only assertions that actually execute against the current working-tree source. */
function verify(condition, message) { assert.ok(condition, message); checks += 1; }

/** Isolates one owned function using its exact documented adjacent source boundary. */
function section(text, start, end) {
  const first = text.indexOf(start);
  assert.notEqual(first, -1, `Missing function marker: ${start}`);
  const last = text.indexOf(end, first + start.length);
  assert.notEqual(last, -1, `Missing adjacent marker: ${end}`);
  return text.slice(first, last);
}

const application = "core/crates/runtime/application/src/";
const provider = "core/crates/provider/services/src/";
const ownedConsumers = [
  "services/core/ChatHistoryDelegate.rs", "services/core/MessageCoordinationDelegate.rs",
  "services/core/MessageProcessingDelegate.rs", "services/ChatServiceCore.rs",
  "services/ProviderRuntimeSupportService.rs", "services/TtsPlaybackService.rs",
  "services/TtsSynthesisService.rs", "data/preferences/TtsConfigManager.rs",
];
const withdrawn = /\b(?:CharacterCardManager|ActivePromptManager|SharedMemoryStoreManager|MemoryRepository|MemoryManagementService|ChatMemoryOwnerResolver|resolveRoleCardId)\b/;
for (const file of ownedConsumers) verify(!withdrawn.test(source(application + file)), `Old domain consumer: ${file}`);
const history = source(application + ownedConsumers[0]);
const core = source(application + "services/ChatServiceCore.rs");
const support = source(application + "services/ProviderRuntimeSupportService.rs");
const enhanced = source(provider + "chat/EnhancedAIService.rs");
const coordinator = source(application + "services/core/MessageCoordinationDelegate.rs");
const processor = source(application + "services/core/MessageProcessingDelegate.rs");
const runtime = source(provider + "runtime_support.rs");

for (const [name, text] of [["history", history], ["coordinator", coordinator], ["Core", core]]) {
  verify(!/\.character(?:CardName|GroupId)\b/.test(text), `${name} still interprets legacy role fields`);
}
const ready = section(support, "pub async fn ready(", "pub fn extensionOwner(");
verify((ready.match(/RuntimePackageManager::readySnapshot\(/g) ?? []).length === 1, "Configuration readiness must resolve one canonical snapshot");
verify(/getEnabledToolPkgContainerRuntimes\(\)/.test(ready) && /runtime\s*\.publicApis/.test(ready), "Owner selection must inspect actual enabled public API registrations");
verify(!/com\.operit\.character_cards|character_cards|HostProvider|PluginStore|callDependency/.test(support), "Native configuration calls must not name a plugin or withdrawn framework");
verify(/match candidates\.len\(\)/.test(support) && /Duplicate chat\.configuration\.resolve/.test(support), "Duplicate registered owners must be explicit errors");
verify(/0 => Ok\(MODEL_CONFIGURATION_OWNER\.to_string\(\)\)/.test(support), "An empty enabled catalog must select ordinary native model conversations");
verify(/fn nativeModelExecution\(/.test(support) && /fn modelDisplay\(/.test(support) && /validateModelExecutionData/.test(support), "Standalone model display, execution and current runtime data must be owned by the native runtime");
verify(support.includes('"chat.configuration.resolve"'), "Missing registered resolve API");
const resolveBoundary = section(support, "async fn pluginConfiguration<", "fn disablePlugin(");
verify(/invokeToolPkgPublicApiWithTimeoutMillis/.test(resolveBoundary) && /decode\(raw, &plugin\.owner\)/.test(resolveBoundary), "Configuration plugins must have an engine deadline and strict result validation");
verify(/Err\(error\)/.test(resolveBoundary) && /disablePlugin\(&error\)/.test(resolveBoundary), "Configuration execution and decoding failures must remove the optional backend");
const disableConfiguration = section(support, "fn disablePlugin(", "/// Resolves presentation");
verify(/self\.plugin\.take\(\)/.test(disableConfiguration) && /reportConfigurationFallback/.test(disableConfiguration), "Fallback must remove the failed plugin and attribute its error before continuing");
const resolveExecution = section(support, "pub async fn resolve(&mut self", "/// A failed participant");
verify(/nativeModelExecution\(self\.modelProfile\(&request\)\?\)/.test(resolveExecution) && !/request\.chatExtension/.test(resolveExecution), "Native fallback must be built only from application defaults without plugin participant or extension data");
verify(!/AtomicBool|withModelFallback|configurationOrDefault|invokeResolve|invokeRegisteredResolve/.test(support), "Configuration isolation must use one optional backend rather than parallel recovery wrappers or shared state flags");

verify(!/chat\.configuration\.binding|readBinding|writeBinding|deleteBinding/.test(support + history + core), "Core must not maintain plugin binding mirrors");
verify(/invokeToolPkgPublicApi/.test(support) && !/SoftwareSettings\.exec|execCore|callDependency/.test(support), "Typed native invocations must use the authenticated existing public API bridge");
const create = section(history, "async fn createChatDraft(", "/// Opens a real history and marks");
verify((create.match(/ChatConfigurationApi::ready\(/g) ?? []).length === 1, "Creation must retain exactly one configuration owner");
verify(/ToolPkgChatLifecycleHookBridge::snapshot\(&service\.tool_handler\)\.await\?/.test(create), "Creation must await the ready lifecycle snapshot");
verify(create.indexOf("dispatchBeforeCreate") < create.indexOf("resolveDraft") && create.indexOf("resolveDraft") < create.indexOf("commitChatDraft"), "Creation must complete hook and draft resolve before committing any record");
verify(create.indexOf("commitChatDraft") < create.lastIndexOf("publishChatConfiguration"), "Creation cannot publish before atomic commit");
verify(/sourceChatId: sourceChatId\.clone\(\)/.test(create) && /sourceMessageTimestamp/.test(create), "Lifecycle must receive genuine explicit source and branch point");
verify(!/inheritGroup|\.selection\b|contextKey\.(?:split|strip_prefix|starts_with)/.test(create), "Core must not interpret plugin inheritance markers");
verify(!/reuseEmptyChat|return Ok\(currentId\)|existingConfiguration\.contextKey/.test(history), "Creation must never return an old empty conversation identity");
verify(/emptyChatDraftIds/.test(create) && /self\.deleteChatHistory\(service, obsoleteId\)\.await\?/.test(create), "Obsolete drafts must pass through the canonical owner and synced deletion lifecycle");
verify(/for \(initial of configuration/.test(create) || /for initial in &configuration\.initialMessages/.test(create), "Creation must persist exactly the ordered initialMessages explicitly declared by the plugin");
verify(/if let Some\(participantId\) = &initial\.participantId/.test(create) && /opening\.pluginExtensions\.insert/.test(create) && !/storeSnapshot|messageExtension|executionData/.test(create), "Opening messages persist author identity without execution configuration");
verify(!/profile\.openingStatement|participants\.first|configuration\.profile/.test(create), "Core must not infer opening statements or select an execution participant during draft display");
verify(/purpose: ChatConfigurationPurpose::Display/.test(create) && /resolveDraft/.test(create), "Drafts must resolve the explicit display purpose");
verify(!/switchConfiguredChat|publishChatConfiguration/.test(processor), "Message execution must not publish an execution descriptor into the presentation cache");
const deletion = section(history, "pub async fn deleteChatHistory(", "/// Clears a committed deletion");
verify(/\.canDeleteChatHistory\(chatId\.clone\(\)\)[\s\S]*?\.map_err\(\|error\| error\.to_string\(\)\)\?;/.test(deletion) && deletion.indexOf("if !canDelete") < deletion.indexOf("ChatConfigurationApi::ready") && /if !canDelete\s*\{\s*return Err/.test(deletion), "Deletion must apply the canonical lock and tombstone policy before invoking its owner and propagate policy errors");
verify(/api\.deleteConfiguration\(&chatId\)\.await\?;/.test(deletion), "Owner cleanup errors must stop deletion and propagate to the caller");
verify(deletion.indexOf("api.deleteConfiguration") < deletion.indexOf(".deleteChatHistory(chatId.clone())"), "Owner cleanup must finish before the Core conversation is deleted");
verify(/\.deleteChatHistory\(chatId\.clone\(\)\)[\s\S]*?\.map_err\(\|error\| error\.to_string\(\)\)\?;/.test(deletion), "Persistence failures must propagate without panicking or reporting success");
verify(/if !deleted\s*\{\s*return Err/.test(deletion) && deletion.indexOf("if !deleted") < deletion.indexOf("self.clearDeletedChatState(chatId)?"), "Deletion may clear projections only after persistence succeeds");
const clearDeleted = section(history, "pub(crate) fn clearDeletedChatState(", "/// Deletes a message from a chat by timestamp.");
verify(clearDeleted.indexOf("self.chatConfigurationsFlow.update") >= 0 && clearDeleted.indexOf("self.chatConfigurationsFlow.update") < clearDeleted.indexOf("self.finishDestructiveHistoryMutation"), "Committed deletion must clear configuration projections before publishing completion");
const coreDeletion = section(core, "pub async fn deleteChatHistory(", "/// Stops deleted conversations");
verify(/self\s*\.chatHistoryDelegate\s*\.deleteChatHistory\(service, chatId\.clone\(\)\)\s*\.await\?/.test(coreDeletion) && !/deleteConfiguration|if let Err|AppLogger/.test(coreDeletion), "Core deletion must use the single history lifecycle and retain its errors");
const startup = section(history, "pub fn initialize(", "/// Loads the newest indexed display window");
verify(/openChatHistory\(chatId, false\)\?/.test(startup) && !/switchConfiguredChat|\.resolve\(|ChatConfigurationApi/.test(startup), "Unbound startup must restore persisted history without resolving execution configuration");
const historyOpen = section(history, "pub fn openChatHistory(", "/// Requires an actual Core chat record");
verify(/requireChatExists/.test(historyOpen) && /configurations\.remove\(&chatId\)/.test(historyOpen) && /openChatRecord/.test(historyOpen), "History navigation must open real records and represent configuration as unresolved");
verify(!/ChatConfigurationApi|\.resolve\(|pluginExtensions|defaultModelBinding/.test(historyOpen), "History navigation must not interpret namespaces or synthesize a default profile");
const recordOpen = section(history, "fn openChatRecord(", "/// Initializes a true source branch");
verify(!/chatConfigurationsFlow|\.resolve\(/.test(recordOpen) && /requireChatExists/.test(recordOpen), "Canonical record opening must not require an execution descriptor");
const coreStartup = section(core, "pub fn initializeChatConfiguration(", "fn syncTokenStatisticsForCurrentChat(");
verify(/self\.chatHistoryDelegate\.initialize\(\)/.test(coreStartup) && !/enhancedAiService|initialize\([^)]*\)\.await/.test(coreStartup), "Core startup must call the synchronous history initializer without an AI runtime");
verify(/std::future::ready\(self\.initializeChatHistory\(\)\)/.test(coreStartup), "The public initialization future must retain the synchronous history result");
verify(/if self\.initialized\s*\{\s*return Ok\(\(\)\);/.test(coreStartup) && /self\.chatHistoryDelegate\.initialize\(\)\?;\s*self\.initialized = true;/.test(coreStartup), "Startup must retain successful initialization and leave storage errors retryable");
for (const [start, end] of [["pub async fn switchChat(", "pub async fn switchChatLocal("], ["pub async fn switchChatLocal(", "/// Resolves and publishes only generic display identity"]]) {
  const navigation = section(core, start, end);
  verify(/openChatHistory/.test(navigation) && !/enhancedAiService|switchConfiguredChat|\.resolve\(/.test(navigation), "Both public history switch routes must work without configuration or an AI runtime");
}
const explicitConfiguration = section(core, "pub fn chatConfiguration(", "/// Resolves the message author through the current chat configuration");
verify(/resolveDisplay/.test(explicitConfiguration) && /purpose: ChatConfigurationPurpose::Display/.test(explicitConfiguration) && /\.await\?/.test(explicitConfiguration), "Public presentation resolve must keep native errors visible without requiring an execution profile");
verify(/ChatConfigurationDisplayResult/.test(explicitConfiguration) && !/resolveChatConfigurationForOptions|\.profile/.test(explicitConfiguration), "Public display results must remain independently typed");
verify(/pub purpose: ChatConfigurationPurpose/.test(runtime) && !/serde\(default\)[^;]*purpose/s.test(runtime), "Every request must carry an explicit required purpose");
verify(/purpose: ChatConfigurationPurpose::Execution/.test(enhanced), "Actual sends must resolve the execution purpose");
const lifecycle = source(application + "plugins/toolpkg/ToolPkgChatLifecycleHookBridge.rs");
const newValidation = section(lifecycle, "ToolPkgChatCreationKind::New =>", "ToolPkgChatCreationKind::Branch =>");
verify(!/sourceChatId\.is_some|parentChatId\.is_some/.test(newValidation) && /sourceMessageTimestamp\.is_some/.test(newValidation), "New creation must allow source and tree parent identity but reject a branch message timestamp");
verify(/loadChatHistory\(id\.clone\(\)\)/.test(create) && create.indexOf("Source chat does not exist") < create.indexOf("dispatchBeforeCreate"), "Actual nonempty source records must be read and validated before the hook");
const inputBridge = source(application + "plugins/toolpkg/ToolPkgChatInputHookBridge.rs");
verify(!/已跳过并继续|timeoutNoticeMessage|decodeToolPkgHookResult|unwrap_or_default/.test(inputBridge), "Submit failure must never degrade to a normal send or malformed-result no-contribution");
verify(/Result<Option<ChatInputHookResult>, String>/.test(inputBridge) && /map_err\(\|error\| format!\("Chat input/.test(inputBridge), "Hook execution must preserve errors through its real caller");
const submit = section(core, "pub fn dispatchChatInputSubmitRequested(", "/// Accepts a host-authored message");
verify(/attachments: Vec<AttachmentInfo>/.test(submit) && /replyToMessageTimestamp: Option<i64>/.test(submit) && /\.await\?/.test(submit), "The public widget submit route must carry actual attachments and reply identity and propagate errors");
verify(/impl std::future::Future<Output = Result<serde_json::Value, String>> \+ 'static/.test(submit) && submit.indexOf("prepareChatInputSubmit(") < submit.indexOf("async move"), "Widget submit hooks must own their captured context so generated dispatch releases Holder before plugin sends");
verify(/\"attachments\": context\.attachments/.test(inputBridge) && /\"replyToMessageTimestamp\": context\.replyToMessageTimestamp/.test(inputBridge), "Production hook payload must preserve original attachment records and reply target");
const branch = section(history, "pub async fn createBranch(", "/// Loads branches");
verify(/ToolPkgChatCreationKind::Branch/.test(branch) && /createChatDraft/.test(branch), "Branches must use the same real lifecycle and draft transaction");
verify(/pub async fn currentChatIdFlow/.test(core) && /self\.initializeChatConfiguration\(\)\.await\?/.test(core), "Startup flow must await initialization");
const messageConfiguration = section(core, "pub async fn chatConfigurationForMessage(", "pub async fn currentChatIdFlow");
verify(/PluginExtensionTarget::Message/.test(messageConfiguration) && /participantId/.test(messageConfiguration) && /api\.resolve/.test(messageConfiguration) && !/readSnapshot|messageExtension|executionData/.test(messageConfiguration), "Message execution must resolve current configuration using only its real author ID");
verify(/applyConfigurationIdentity\(&mut aiMessage, &configuration\)/.test(processor) && !/applyConfigurationSnapshot|storeSnapshot/.test(processor + support), "Sending persists only the author identity without a snapshot API or storage call");
const modelSelection = source(application + "services/ChatModelBindingService.rs");
const modelAdmission = section(modelSelection, "pub(crate) fn beginExecution(", "/// Reads a chat override");
verify(/Self::read\(/.test(modelAdmission) && modelAdmission.indexOf("Self::read(") < modelAdmission.indexOf(".beginChatExecution("), "Obsolete model cleanup must finish before reserving the execution generation");
verify(/ChatModelBindingService::beginExecution\(/.test(coordinator) && /executionLease: Option<ChatExecutionLease>/.test(processor), "Generation protection must be acquired and retained by the real streaming runtime");
verify(/runtime\.executionLease\.take\(\)/.test(processor) && /protectRevision/.test(processor), "Completion/cancel must release guards protecting exact dirty revisions");
verify(/runtime\.chatConfiguration\.profile\.id/.test(enhanced) && /"executionContext"/.test(enhanced), "Prompt hooks must receive the resolved execution participant");
const composeTools = section(enhanced, "async fn composeAvailableTools(", "/// Estimates the request window");
verify(/applyToolPromptComposeHooksToAvailableTools\([\s\S]*\)\.await/.test(composeTools), "Shared tool composition must await the registered model-visible tool filters");
for (const [start, end] of [["pub async fn estimateRequestWindowFromMemory(", "pub fn requestWindowEstimateFlow("], ["async fn executeSendMessageWithRuntime(", "async fn processToolResults("], ["async fn processToolResults(", "pub async fn processStreamCompletion("]]) {
  verify(/let availableTools = self\.composeAvailableTools\([\s\S]*?\)\.await\?;/.test(section(enhanced, start, end)), "Initial sends, subsequent tool rounds and estimates must each use shared tool composition and propagate filter errors");
}
const toolContinuation = section(enhanced, "async fn processToolResults(", "pub async fn processStreamCompletion(");
verify(toolContinuation.indexOf("self.refreshRequestModel(") < toolContinuation.indexOf("self.composeAvailableTools(") && toolContinuation.indexOf("self.refreshRequestModel(") >= 0, "Tool continuations must select the latest model before composing and submitting the next request");
const refreshModel = section(enhanced, "async fn refreshRequestModel(", "/// Resumes model processing");
verify(/resolveChatConfigurationForOptions/.test(refreshModel) && /createSendMessageRuntime/.test(refreshModel), "Switching must use canonical participant resolution and rebuild model capabilities, parameters and provider together");
verify(!/request\.chat(?:Provider|Model)IdOverride\s*=/.test(processor), "Resolved models must not become explicit overrides that pin subsequent requests to an obsolete selection");
verify(/options\.executionParticipantId = Some\(configuration\.profile\.id/.test(enhanced), "Tool execution context must use the same resolved participant identity");
verify(/getServiceBundleForModel\([\s\S]*profile\.modelBinding/.test(enhanced), "The actual provider/model service bundle must come from the resolved profile");
verify(/let introPrompt = profile\.introPrompt/.test(enhanced) && /let userPreferencesText = profile\.userPreferencesText/.test(enhanced), "Profile prompt content must be passed to the real runtime");
verify(/chatConfiguration: ChatConfigurationResult/.test(processor) && /sendMessageWithConfiguration/.test(source(application + "core/chat/AIMessageManager.rs")), "The processor and provider must share the resolved descriptor rather than invoke another command");
verify(/stage: "build_tool_prompt"/.test(source(provider + "chat/config/SystemToolPrompts.rs")), "System tool prompts must invoke registered policy with their actual catalog");
verify(!/build_active_prompt_hook_metadata|"activePrompt"/.test(source(provider + "chat/enhance/InputProcessor.rs")), "Input prompt hooks must not classify generic participants as native characters");
verify(!/memorySearchConfig|memoryOwnerKeyForCharacterCard|memoryAutoSaveMessages|ProviderMemoryAutoSaveMessage/.test(runtime), "The provider trait must not expose withdrawn native memory business methods");
verify(!/enqueueAutoSaveCandidate|MemoryLibrary/.test(enhanced) && !/MemoryAutoSaveScheduler|MemoryManagementService::new/.test(source(application + "core/application/OperitApplication.rs")), "Old background memory runtime consumers must actually be removed");
verify(!/pub mod ChatMemoryOwnerResolver/.test(source(application + "services/core/mod.rs")) && !/pub mod MemoryManagementService/.test(source(application + "services/mod.rs")) && !/pub mod library/.test(source(provider + "chat/mod.rs")), "Withdrawn old algorithms must not remain mounted");
verify(/pub fn speakWithConfig/.test(source(application + "services/TtsPlaybackService.rs")) && /pub fn synthesizeWithConfig/.test(source(application + "services/TtsSynthesisService.rs")), "TTS production services must accept explicit resolved configuration identities");
const inputDispatch = section(inputBridge, "pub async fn dispatchChatInputHooks(", "/// Requires the process-owned runtime");
verify(/readySnapshot/.test(inputDispatch) && /getEnabledToolPkgContainerRuntimes/.test(inputDispatch), "Input dispatch must inspect the actual ready enabled registry");
const preHookTimeout = source(application + "plugins/toolpkg/ToolPkgPreHookTimeout.rs");
const runHook = section(preHookTimeout, "pub async fn runHook(", "/// Returns the timeout milliseconds");
verify(/ToolPkgPreHookTimeout::runHook\(\s*budget\.as_ref\(\)/.test(inputDispatch) && /\)\.await\.map_err\([\s\S]*?\)\?;/.test(inputDispatch), "Input dispatch must use the shared hook deadline and propagate its failure");
verify(/remainingTimeoutMillis\(\)[\s\S]*ok_or_else/.test(preHookTimeout) && /budget\.remainingForHook\([\s\S]*?\)\?/.test(runHook) && /budget\.hasExpired\(\)[\s\S]*return Err/.test(runHook), "Both shared timeout boundaries must reject the actual submit");
verify(!/Err\([^)]*\) =>[\s\S]*None|CHAT_INPUT_SUBMIT_ACTION_ALLOW\.to_string\(\)/.test(inputDispatch), "An invoked error or expired budget must never produce no-contribution or allow");
const startSend = section(core, "async fn start(mut self,", "/// Creates a chat service core");
const captureSend = section(core, "pub(crate) fn startUserMessage(", "/// Commits complete original input exactly once");
verify(/captureUserMessageStarter/.test(captureSend) && /starter\?\.start\(/.test(captureSend), "The public send future must invoke the captured originating starter after releasing Holder");
verify(/let submitDecision = submitDecision\?/.test(startSend) && /CHAT_INPUT_SUBMIT_ACTION_BLOCK \| CHAT_INPUT_SUBMIT_ACTION_CONSUME/.test(startSend), "Actual direct-send hook errors must stop before the coordinator while ownership decisions remain explicit");
verify(/MessageSendOutcome::Consumed/.test(startSend) && /ChatTurnSubmission::Handled/.test(startSend), "Consumed input must not be reported as a completed model generation");
verify(!/roleCardId|role_card_id|groupOrchestration|groupParticipant|isGroupOrchestration/.test(core + coordinator + processor + source(application + "core/chat/AIMessageManager.rs")), "Core execution must not retain role aliases or native group interpretation");
const continuation = section(coordinator, "pub async fn sendMessageInternal(", "/// Starts snapshot compaction");
verify(/loadChatMessageVariant\(&chatId, continuation\.userMessageTimestamp, 0\)/.test(continuation) && /source\.sender != \"user\"/.test(continuation), "Continuation must read and validate the precise committed user record");
verify(/request\.turnOptions\.continuation\.is_none\(\)/.test(processor), "Continuation must not enter the actual user insert path");
const commitUser = section(history, "pub(crate) fn commitUserMessage(", "/// Commits one assistant segment");
verify(/recordCommittedUser/.test(processor) && /commitUserMessage\(&chatId, userMessage\.clone\(\)\)/.test(processor)
  && /loadChatMessageVariant\(chatId, persisted\.timestamp, 0\)/.test(commitUser), "User receipts must come from canonical persisted rows");
verify(/recordCommittedAssistant\(&completionChatId, completionTurnId, &completedMessage, 0\)/.test(processor), "Assistant receipts must follow the actual final commit for the originating turn");
const toolsRuntime = source(application + "services/ToolRuntimeSupportService.rs");
const toolsSend = section(toolsRuntime, "fn sendChatMessage<'a>(", "/// Calls the configured functional model");
verify(toolsSend.indexOf("dispatchRegisteredChatInputHooks(context.clone()).await?") < toolsSend.lastIndexOf("self.chatRuntimeHolder.lock().await"), "Tool submit hooks must execute outside the Core Holder lock");
verify(/submission\.wait\(\)\.await/.test(toolsSend) && toolsSend.indexOf("holder.observeStats") < toolsSend.indexOf("submission.wait"), "Tool results must await the originating receipt after releasing Holder");
const standardChat = source("core/crates/tool/services/src/tools/defaultTool/standard/StandardChatManagerTool.rs");
verify(!/latestAssistantMessage/.test(standardChat) && /ToolResultData::MessageSendResultData\(result\)/.test(standardChat), "Tools must return the native receipt instead of guessing recent assistant history");
const nativeTransport = source(application + "services/core/ChatTurnTransport.rs");
const nativeWorker = section(toolsRuntime, "async fn runAdmittedChatTurn(", "/// Reports cancellation before execution");
const sdkChat = source("core/crates/plugin/sdk/src/js_sdk/chat.rs");
const sdkResults = source("core/crates/plugin/sdk/src/js_sdk/results.rs");
const nativeRecordOnly = section(core, "pub(crate) fn recordOnlySequenceInput(", "/// Cancels only the native execution");
const nativeHost = source("core/crates/tool/services/src/tools/AIToolHandler.rs");
verify(/fn sendMessage\(&self, request: ChatSendRequest\)/.test(sdkChat)
  && /fn sendMessageStreaming\(&self, request: ChatSendRequest\) -> JsAsyncIterable<ChatSendEvent>/.test(sdkChat)
  && /fn cancel\(&self, chatId: String\)/.test(sdkChat), "Authors receive only single send, semantic streaming send and owner/chat cancellation");
verify(!/fn (startTurn|waitTurn|cancelTurn|finishSequence)\(|onIntermediateResult|ChatSendMessageStreamingOptions/.test(sdkChat), "Native execution handles and callback streaming must not leak into the current public contract");
verify(/fn openPluginChatMessage\(/.test(toolsRuntime) && /fn requestPluginChatCancellation\(/.test(toolsRuntime), "The new public methods require actual owner-authenticated runtime implementations");
verify(!/ChatTurnHandle|ChatSequenceFinishResultData/.test(sdkResults) && /uuid::Uuid::new_v4/.test(nativeTransport), "Only native admission generates execution handles; the author result contract does not expose them");
verify(/ChatModelBindingService::beginExecution\(manager, &chatId\)/.test(nativeTransport) && /lease: lease\.clone/.test(nativeTransport), "Native admission retains the canonical store lease through finalization");
verify(/execution\.owner != owner/.test(nativeTransport) && /sequence\.owner != owner/.test(nativeTransport), "Execution and sequence operations must reject foreign authenticated owners");
const chatTools = source("core/crates/tool/services/src/tools/defaultTool/standard/StandardChatManagerTool.rs");
const registration = source("core/crates/tool/services/src/tools/ToolRegistration.rs");
verify(/context\.requirePluginOwner\(\)\?/.test(chatTools) && /runtimeSupport\(\)\s*\.openPluginChatMessage\(&owner/.test(chatTools), "Chat admission requires native invocation ownership and the canonical service");
verify(/runtimeSupport\(\)\s*\.requestPluginChatCancellation\(\s*&context\.requirePluginOwner\(\)\?,\s*&args\.chat_id,?\s*\)/.test(chatTools), "Registered cancellation directly uses the native owner and canonical runtime");
verify(!/RuntimeToolExecutor|RuntimeToolRequest|executeRuntimeOperation/.test(nativeHost), "The handler must not contain a second runtime business dispatcher");
verify(/handler\.executeToolInvocation\(&call, ToolExecutionPolicy::Direct\)/.test(nativeHost), "JavaScript enters the common pipeline without AI permission preflight");
verify(/ownedActiveExecution\(owner, chatId\)/.test(toolsRuntime)
  && /sequence\.owner == owner && sequence\.chatId == chatId/.test(nativeTransport), "Cancellation captures the actual authenticated owner/chat execution before asynchronous model access");
verify(/source\.sender != "user"/.test(nativeTransport) && /Continuation source was superseded/.test(nativeTransport), "A continuation must identify a real nonsuperseded committed user row");
verify(/ChatSendRequest::Continue/.test(nativeTransport) && /AdmittedChatTurnWork::Continue \{ userMessageTimestamp, participantId, summaryPolicy \}/.test(nativeTransport), "Continuation admission never resubmits replacement input or attachments");
verify(/requestCancellation/.test(nativeTransport) && /cancelled\.store\(true, Ordering::Release\)/.test(nativeTransport), "Cancellation covers the admitted-before-start interval");
verify(/nativeExecutionId\.as_deref\(\) == Some\(executionId\)/.test(processor) && /isNativeExecutionActive\(chatId, executionId\)/.test(core), "Native cancellation must match the precise runtime execution before touching the model");
verify(/commitUserMessage/.test(nativeRecordOnly) && /protectRevision/.test(nativeRecordOnly) && /buildRecordedUserMessageContent/.test(nativeRecordOnly), "Record-only must use checked canonical persistence and the real sequence lease");
verify(!/resolveChat|initializeChatConfiguration|newEnhanced|modelConfig|\.sendMessage/.test(nativeRecordOnly), "Record-only must not resolve a model, synthesize a profile, or start generation");
verify(/attachments\.clone\(\), input\.replyToMessageTimestamp/.test(nativeWorker) && /dispatchRegisteredChatInputHooks\(context\.clone\(\)\)\.await\?/.test(nativeWorker), "Native submit must preserve complete attachments and reply identity while propagating hook errors");
verify(/ChatInitialTurn::RecordOnly/.test(nativeWorker) && /core\.startUserMessage/.test(nativeWorker) && /submission\.wait\(\)\.await/.test(nativeWorker), "Native record-only and execution must have distinct real persistence paths with one originating terminal wait");
verify(/nativeCommittedTurnReceipt/.test(toolsRuntime) && /committedReceipt/.test(nativeTransport), "Native failed sends must retain exact committed locators rather than losing persistence receipts");
verify(/finalizeSequenceAndNotify/.test(core) && /prepareFinish/.test(toolsRuntime) && /completeFinish/.test(toolsRuntime), "Host finalization publishes actual send completion and releases its canonical lease without an author finish call");
verify(/!turnOptions\.deferSequenceCompletion/.test(processor) && /!runtime\.currentTurnOptions\.deferSequenceCompletion/.test(processor), "Per-turn completion must not release a sequence lease or duplicate sequence-level notifications");
const semanticObserver = source(application + "services/core/ChatSendStream.rs");
verify(/MAX_CHAT_SNAPSHOT_BYTES: usize = 8 \* 1024 \* 1024/.test(semanticObserver)
  && /watch::channel\(ObservationState::default\(\)\)/.test(semanticObserver), "Semantic observation uses a bounded latest-state mailbox, not an unbounded event queue");
verify(/parser\.pushSnapshot\(&snapshot\)/.test(processor) && /parser\.resetToSnapshot\(&snapshot\)/.test(processor), "Normal chunks and response revisions update the same authoritative native semantic parser");
verify(/observation\.finish\(finalized\)/.test(toolsRuntime) && /finalizeAdmittedChatSend/.test(toolsRuntime), "The real terminal event follows host-owned finalization and lease release");
verify(!/character_cards|HostProvider|PluginStore|roleCardId|groupOrchestration/.test(nativeTransport + nativeWorker), "Native transport must not contain plugin IDs, withdrawn frameworks or old domain aliases");
console.log(`Chat configuration source invariants passed: ${checks} executed assertions.`);
console.log("SCOPE: source checks only; no Rust type-check, production plugin invocation, group planning or native memory job acceptance; persisted message identity has separate SQLite/repository tests.");
