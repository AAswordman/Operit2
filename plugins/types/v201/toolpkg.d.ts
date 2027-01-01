// Generated from operit-plugin-sdk Rust declarations.

import type { Chat } from "./chat";
import type { ComposeDslScreen } from "./compose-dsl";
import type { ToolParams } from "./core";

export namespace ToolPkg {
  /**
   * Observes and resolves tool approvals independently of their presentation surface.
   */
  export const toolPermissions: ToolPermissionApi;
  /**
   * Groups runtime presentation services for plugin-owned user interfaces.
   */
  export const ui: UiApi;
  /**
   * Exposes inter-context messaging for this ToolPkg registry.
   */
  export const ipc: IpcApi;
  /**
   * Exposes declared WASM exports for this ToolPkg registry.
   */
  export const wasm: WasmApi;
  /**
   * Stores localized strings keyed by language tag.
   */
  export interface LocalizedTextVariant2 {
    [key: string]: string;
  }

  /**
   * Stores a JSON object whose properties may contain any ToolPkg JSON value.
   */
  export interface JsonValueVariant3 {
    [key: string]: JsonValue;
  }

  /**
   * Carries the message-processing hook discriminator.
   */
  export type HookEventNameVariant2 = "message_processing";

  /**
   * Carries the XML-render hook discriminator.
   */
  export type HookEventNameVariant3 = "xml_render";

  /**
   * Carries the input-menu-toggle hook discriminator.
   */
  export type HookEventNameVariant4 = "input_menu_toggle";

  /**
   * Carries the navigation-entry-action hook discriminator.
   */
  export type HookEventNameVariant7 = "navigation_entry_action";

  /**
   * Carries the manifest-extension hook discriminator.
   */
  export type HookEventNameVariant20 = "manifest_extension";

  /**
   * Enumerates values to which an asynchronous generic hook may resolve.
   */
  export type HookReturnVariant3Output = JsonValue | void;

  /**
   * Enumerates values to which an asynchronous application lifecycle hook may resolve.
   */
  export type AppLifecycleHookReturnVariant3Output = JsonValue | void;

  /**
   * Supplies a Compose DSL screen and optional rendering state for an XML render hook.
   */
  export interface XmlRenderHookObjectResultComposeDsl {
    /**
     * Contains the Compose DSL screen rendered by the host.
     */
    screen: ComposeDslScreen;
    /**
     * Carries mutable state used by the Compose DSL screen.
     */
    state?: JsonObject;
    /**
     * Carries memoized Compose DSL data across renders.
     */
    memo?: JsonObject;
    /**
     * Carries module metadata consumed by the Compose DSL renderer.
     */
    moduleSpec?: JsonObject;
  }

  /**
   * Enumerates values to which an asynchronous XML render hook may resolve.
   */
  export type XmlRenderHookReturnVariant5Output = string | XmlRenderHookObjectResult | null | void;

  /**
   * Enumerates values to which an asynchronous input menu toggle hook may resolve.
   */
  export type InputMenuToggleHookReturnVariant5Output = InputMenuToggleDefinitionResult[] | InputMenuToggleObjectResult | null | void;

  /**
   * Controls whether submitted chat input is allowed, blocked, replaced, or consumed.
   */
  export type ChatInputHookObjectResultAction = "Allow" | "Block" | "Replace" | "Consume";

  /**
   * Enumerates values to which an asynchronous chat input hook may resolve.
   */
  export type ChatInputHookReturnVariant5Output = string | ChatInputHookObjectResult | null | void;

  /**
   * Stores tool-call parameters as strings keyed by parameter name.
   */
  export interface ToolLifecycleEventPayloadParameters {
    [key: string]: string;
  }

  /**
   * Enumerates values to which an asynchronous prompt input hook may resolve.
   */
  export type PromptInputHookReturnVariant5Output = string | PromptHookObjectResult | null | void;

  /**
   * Enumerates values to which an asynchronous prompt history hook may resolve.
   */
  export type PromptHistoryHookReturnVariant5Output = PromptTurn[] | PromptHookObjectResult | null | void;

  /**
   * Enumerates values to which an asynchronous system prompt compose hook may resolve.
   */
  export type SystemPromptComposeHookReturnVariant5Output = string | PromptHookObjectResult | null | void;

  /**
   * Enumerates values to which an asynchronous tool prompt compose hook may resolve.
   */
  export type ToolPromptComposeHookReturnVariant5Output = string | PromptHookObjectResult | null | void;

  /**
   * Enumerates values to which an asynchronous prompt finalize hook may resolve.
   */
  export type PromptFinalizeHookReturnVariant6Output = string | PromptTurn[] | PromptHookObjectResult | null | void;

  /**
   * Enumerates values to which an asynchronous summary generate hook may resolve.
   */
  export type SummaryGenerateHookReturnVariant5Output = string | SummaryHookObjectResult | null | void;

  /**
   * Allows message processing to complete immediately or asynchronously.
   */
  export type MessageProcessingHookHandlerOutput = MessageProcessingHookReturnValue | Promise<MessageProcessingHookReturnValue>;

  /**
   * Identifies the request to create input-menu toggle definitions.
   */
  export type InputMenuToggleEventPayloadActionVariant1 = "Create";

  /**
   * Identifies a change to an existing input-menu toggle.
   */
  export type InputMenuToggleEventPayloadActionVariant2 = "Toggle";

  /**
   * Identifies whether toggle definitions are requested or a toggle is changed.
   */
  export type InputMenuToggleEventPayloadAction = InputMenuToggleEventPayloadActionVariant1 | InputMenuToggleEventPayloadActionVariant2 | string;

  /**
   * Identifies the classic chat input style.
   */
  export type ChatInputEventPayloadInputStyleVariant1 = "Classic";

  /**
   * Identifies the agent chat input style.
   */
  export type ChatInputEventPayloadInputStyleVariant2 = "Agent";

  /**
   * Identifies the active chat input style while preserving host-defined styles.
   */
  export type ChatInputEventPayloadInputStyle = ChatInputEventPayloadInputStyleVariant1 | ChatInputEventPayloadInputStyleVariant2 | string;

  /**
   * Identifies input from the classic chat surface.
   */
  export type ChatInputEventPayloadSourceVariant1 = "Classic";

  /**
   * Identifies input from the agent chat surface.
   */
  export type ChatInputEventPayloadSourceVariant2 = "Agent";

  /**
   * Identifies input from the fullscreen chat surface.
   */
  export type ChatInputEventPayloadSourceVariant3 = "Fullscreen";

  /**
   * Identifies input dispatched from the message queue.
   */
  export type ChatInputEventPayloadSourceVariant4 = "Queue";

  /**
   * Identifies where chat input originated while preserving host-defined sources.
   */
  export type ChatInputEventPayloadSource = ChatInputEventPayloadSourceVariant1 | ChatInputEventPayloadSourceVariant2 | ChatInputEventPayloadSourceVariant3 | ChatInputEventPayloadSourceVariant4 | string;

  /**
   * Identifies submission through the send action.
   */
  export type ChatInputEventPayloadSubmitSourceVariant1 = "Send";

  /**
   * Identifies submission through a UI button.
   */
  export type ChatInputEventPayloadSubmitSourceVariant2 = "Button";

  /**
   * Identifies submission through the input method send action.
   */
  export type ChatInputEventPayloadSubmitSourceVariant3 = "ImeSend";

  /**
   * Identifies submission through the Enter key.
   */
  export type ChatInputEventPayloadSubmitSourceVariant4 = "Enter";

  /**
   * Identifies submission by the queued-message flow.
   */
  export type ChatInputEventPayloadSubmitSourceVariant5 = "Queue";

  /**
   * Identifies the action that submitted chat input while preserving host-defined actions.
   */
  export type ChatInputEventPayloadSubmitSource = ChatInputEventPayloadSubmitSourceVariant1 | ChatInputEventPayloadSubmitSourceVariant2 | ChatInputEventPayloadSubmitSourceVariant3 | ChatInputEventPayloadSubmitSourceVariant4 | ChatInputEventPayloadSubmitSourceVariant5 | string;

  /**
   * Carries the fixed discriminator for message processing hook events.
   */
  export type MessageProcessingHookEventBaseType1 = "MessageProcessing";

  /**
   * Carries the fixed discriminator for XML render hook events.
   */
  export type XmlRenderHookEventBaseType1 = "XmlRender";

  /**
   * Carries the fixed discriminator for input menu toggle hook events.
   */
  export type InputMenuToggleHookEventBaseType1 = "InputMenuToggle";

  /**
   * Carries the fixed discriminator for navigation entry action hook events.
   */
  export type NavigationEntryActionHookEventBaseType1 = "NavigationEntryAction";

  /**
   * Carries the fixed discriminator for AI provider list models events.
   */
  export type AiProviderListModelsEventBaseType1 = "ToolpkgAiProviderListModels";

  /**
   * Carries the fixed discriminator for AI provider send message events.
   */
  export type AiProviderSendMessageEventBaseType1 = "ToolpkgAiProviderSendMessage";

  /**
   * Carries the fixed discriminator for AI provider test connection events.
   */
  export type AiProviderTestConnectionEventBaseType1 = "ToolpkgAiProviderTestConnection";

  /**
   * Carries the fixed discriminator for AI provider calculate input tokens events.
   */
  export type AiProviderCalculateInputTokensEventBaseType1 = "ToolpkgAiProviderCalculateInputTokens";

  /**
   * Carries the fixed discriminator for AI provider usage events.
   */
  export type AiProviderUsageEventBaseType1 = "ToolpkgAiProviderUsage";

  /**
   * Carries the fixed discriminator for AI provider check-in events.
   */
  export type AiProviderCheckinEventBaseType1 = "ToolpkgAiProviderCheckin";

  /**
   * Categorizes a registered AI provider for host presentation.
   */
  export type AiProviderCategory = "vendor" | "relay" | "local" | "custom";

  /**
   * Identifies one supported AI provider authentication method.
   */
  export type AiProviderAuthKind = "api_key" | "none" | "oauth" | "device_code";

  /**
   * Selects one of the callbacks supported by an AI provider registration.
   */
  export type AiProviderHandlerRegistrationFunction = AiProviderListModelsHandler | AiProviderSendMessageHandler | AiProviderTestConnectionHandler | AiProviderCalculateInputTokensHandler | AiProviderUsageHandler | AiProviderCheckinHandler;

  /**
   * Maps every standard broadcast topic to its one canonical payload type.
   */
  export interface BroadcastDataTypeMap {
    /**
     * Maps application resume events to lifecycle data.
     */
    "app.lifecycle.resumed": BroadcastLifecycleData;
    /**
     * Maps application inactive events to lifecycle data.
     */
    "app.lifecycle.inactive": BroadcastLifecycleData;
    /**
     * Maps application pause events to lifecycle data.
     */
    "app.lifecycle.paused": BroadcastLifecycleData;
    /**
     * Maps application detach events to lifecycle data.
     */
    "app.lifecycle.detached": BroadcastLifecycleData;
    /**
     * Maps application hidden events to lifecycle data.
     */
    "app.lifecycle.hidden": BroadcastLifecycleData;
    /**
     * Maps host boot completion events to boot data.
     */
    "system.boot.completed": BroadcastBootData;
    /**
     * Maps external power connection events to power data.
     */
    "system.power.connected": BroadcastPowerConnectionData;
    /**
     * Maps external power disconnection events to power data.
     */
    "system.power.disconnected": BroadcastPowerConnectionData;
    /**
     * Maps host sleep events to sleep-state data.
     */
    "system.power.sleep": BroadcastPowerSleepData;
    /**
     * Maps host wake events to sleep-state data.
     */
    "system.power.wake": BroadcastPowerSleepData;
    /**
     * Maps low-battery events to battery data.
     */
    "system.battery.low": BroadcastBatteryData;
    /**
     * Maps recovered-battery events to battery data.
     */
    "system.battery.okay": BroadcastBatteryData;
    /**
     * Maps display-on events to screen data.
     */
    "system.screen.on": BroadcastScreenData;
    /**
     * Maps display-off events to screen data.
     */
    "system.screen.off": BroadcastScreenData;
    /**
     * Maps user-presence events to presence data.
     */
    "system.user.present": BroadcastUserPresenceData;
    /**
     * Maps clock tick events to time data.
     */
    "system.time.tick": BroadcastTimeData;
    /**
     * Maps date changes to time data.
     */
    "system.date.changed": BroadcastTimeData;
    /**
     * Maps timezone changes to time data.
     */
    "system.timezone.changed": BroadcastTimeData;
    /**
     * Maps airplane-mode changes to airplane-mode data.
     */
    "system.airplane_mode.changed": BroadcastAirplaneModeData;
    /**
     * Maps headset route changes to headset data.
     */
    "system.headset.plug": BroadcastHeadsetData;
    /**
     * Maps session lock events to session data.
     */
    "system.session.lock": BroadcastSessionData;
    /**
     * Maps session unlock events to session data.
     */
    "system.session.unlock": BroadcastSessionData;
    /**
     * Maps network changes to network data.
     */
    "system.network.changed": BroadcastNetworkChangedData;
    /**
     * Maps Bluetooth discovery events to device data.
     */
    "bluetooth.device.found": BroadcastBluetoothDeviceData;
    /**
     * Maps Bluetooth name changes to device data.
     */
    "bluetooth.device.name_changed": BroadcastBluetoothDeviceData;
    /**
     * Maps Bluetooth device connections to device data.
     */
    "bluetooth.device.connected": BroadcastBluetoothDeviceData;
    /**
     * Maps Bluetooth device disconnections to device data.
     */
    "bluetooth.device.disconnected": BroadcastBluetoothDeviceData;
    /**
     * Maps Bluetooth bond-state changes to device data.
     */
    "bluetooth.device.bond_state_changed": BroadcastBluetoothDeviceData;
    /**
     * Maps Bluetooth adapter connection changes to adapter data.
     */
    "bluetooth.adapter.connection_state_changed": BroadcastAdapterData;
    /**
     * Maps Bluetooth adapter power changes to adapter data.
     */
    "bluetooth.adapter.powered_changed": BroadcastAdapterData;
  }

  /**
   * Carries metadata and topic-specific data for a host broadcast.
   */
  export interface HostEventBroadcastPayloadWithData<TTopic> {
    /**
     * Identifies the broadcast topic.
     */
    topic: TTopic;
    /**
     * Identifies the source platform.
     */
    platform: BroadcastPlatform;
    /**
     * Contains topic-specific broadcast data.
     */
    data: BroadcastDataForTopic<TTopic>;
    /**
     * Records when the host event occurred, in epoch milliseconds.
     */
    occurredAtMillis: number;
  }

  /**
   * Subscribes a host event hook to one broadcast topic.
   */
  export interface HostEventBroadcastTriggerVariant1<TTopic> {
    /**
     * Identifies the concrete kind of trigger or prompt value.
     */
    kind: HostEventBroadcastSource;
    /**
     * Selects the broadcast topic observed by this trigger.
     */
    topic: TTopic;
    /**
     * Restricts delivery to one host platform when present.
     */
    platform?: BroadcastPlatform;
    /**
     * Restricts delivery to the listed host platforms when present.
     */
    platforms?: BroadcastPlatform[];
    /**
     * Prevents a topic list from being supplied for a single-topic trigger.
     */
    topics?: never;
  }

  /**
   * Subscribes a host event hook to multiple broadcast topics.
   */
  export interface HostEventBroadcastTriggerVariant2<TTopic> {
    /**
     * Identifies the concrete kind of trigger or prompt value.
     */
    kind: HostEventBroadcastSource;
    /**
     * Prevents a single topic from being supplied for a multi-topic trigger.
     */
    topic?: never;
    /**
     * Selects broadcast topics observed by this trigger.
     */
    topics: TTopic[];
    /**
     * Restricts delivery to one host platform when present.
     */
    platform?: BroadcastPlatform;
    /**
     * Restricts delivery to the listed host platforms when present.
     */
    platforms?: BroadcastPlatform[];
  }

  /**
   * Maps each host event source to its matching trigger configuration.
   */
  export interface HostEventTriggerTypeMap {
    /**
     * Maps timer sources to timer trigger configuration.
     */
    "timer": HostEventTimerTrigger;
    /**
     * Maps interval sources to interval trigger configuration.
     */
    "interval": HostEventIntervalTrigger;
    /**
     * Maps broadcast sources to broadcast trigger configuration.
     */
    "broadcast": HostEventBroadcastTrigger;
  }

  /**
   * Maps each host event source to the payload delivered to its handler.
   */
  export interface HostEventPayloadTypeMap {
    /**
     * Maps timer sources to timer event payloads.
     */
    "timer": HostEventTimerPayload<JsonObject>;
    /**
     * Maps interval sources to interval event payloads.
     */
    "interval": HostEventIntervalPayload<JsonObject>;
    /**
     * Maps broadcast sources to broadcast event payloads.
     */
    "broadcast": HostEventBroadcastPayload<BroadcastTopic>;
  }

  /**
   * Associates an AI provider with its model-listing callback.
   */
  export interface AiProviderRegistrationListModels {
    /**
     * Provides the callback invoked for this AI provider registration.
     */
    function: AiProviderListModelsHandler;
  }

  /**
   * Associates an AI provider with its message-generation callback.
   */
  export interface AiProviderRegistrationSendMessage {
    /**
     * Provides the callback invoked for this AI provider registration.
     */
    function: AiProviderSendMessageHandler;
  }

  /**
   * Associates an AI provider with its connection-test callback.
   */
  export interface AiProviderRegistrationTestConnection {
    /**
     * Provides the callback invoked for this AI provider registration.
     */
    function: AiProviderTestConnectionHandler;
  }

  /**
   * Associates an AI provider with its input-token-count callback.
   */
  export interface AiProviderRegistrationCalculateInputTokens {
    /**
     * Provides the callback invoked for this AI provider registration.
     */
    function: AiProviderCalculateInputTokensHandler;
  }

  /**
   * Associates an AI provider with its allowance-reading callback.
   */
  export interface AiProviderRegistrationUsage {
    /**
     * Provides the callback invoked for this AI provider registration.
     */
    function: AiProviderUsageHandler;
  }

  /**
   * Associates an AI provider with its vendor daily check-in callback.
   */
  export interface AiProviderRegistrationCheckin {
    /**
     * Provides the callback invoked for this AI provider registration.
     */
    function: AiProviderCheckinHandler;
  }

  /**
   * Allows a IPC API on callback to complete immediately or asynchronously.
   */
  export type IpcApiOnHandlerOutput<TResult> = TResult | Promise<TResult>;

  /**
   * Allows a IPC API off callback to complete immediately or asynchronously.
   */
  export type IpcApiOffHandlerOutput<TResult> = TResult | Promise<TResult>;

  /**
   * Accepts either plain text or translations keyed by language tag.
   */
  export type LocalizedText = string | LocalizedTextVariant2;

  /**
   * Enumerates scalar values supported by ToolPkg JSON payloads.
   */
  export type JsonPrimitive = string | number | boolean | null | undefined;

  /**
   * Represents recursively nested JSON exchanged by hooks, providers, and IPC calls.
   */
  export type JsonValue = JsonPrimitive | JsonValue[] | JsonValueVariant3;

  /**
   * Stores a ToolPkg JSON object as values keyed by property name.
   */
  export interface JsonObject {
    [key: string]: JsonValue;
  }

  /**
   * Names application and activity lifecycle callbacks exposed to plugins.
   */
  export type AppLifecycleEvent = "application_on_create" | "application_on_foreground" | "application_on_background" | "application_on_low_memory" | "application_on_trim_memory" | "application_on_terminate" | "activity_on_create" | "activity_on_start" | "activity_on_resume" | "activity_on_pause" | "activity_on_stop" | "activity_on_destroy";

  /**
   * Enumerates every hook event that a ToolPkg plugin may register.
   */
  export type HookEventName = AppLifecycleEvent | HookEventNameVariant2 | HookEventNameVariant3 | HookEventNameVariant4 | ChatInputEventName | ChatViewEventName | ChatMessageEventName | MessageTransformEventName | ChatLifecycleEventName | ChatMessageMenuItemEventName | ChatRuntimeEventName | ChatResponseEventName | HookEventNameVariant7 | ToolLifecycleEventName | PromptInputEventName | PromptHistoryEventName | SystemPromptComposeEventName | ToolPromptComposeEventName | PromptFinalizeEventName | SummaryGenerateEventName | CoreCommandEventName | HostEventName | HookEventNameVariant20 | ToolPermissionEventName;

  /**
   * Accepts a JSON result, no result, or asynchronous completion from a generic hook.
   */
  export type HookReturn = JsonValue | void | Promise<HookReturnVariant3Output>;

  /**
   * Callback invoked when a  event is dispatched.
   */
  export type HookHandler<TEvent> = (arg0: TEvent) => HookReturn;

  /**
   * Enumerates immediate and asynchronous results accepted from an application lifecycle hook.
   */
  export type AppLifecycleHookReturn = JsonValue | void | Promise<AppLifecycleHookReturnVariant3Output>;

  /**
   * Controls how message processing reports a match and replacement content.
   */
  export interface MessageProcessingHookObjectResult extends JsonObject {
    /**
     * Reports whether message processing matched this plugin.
     */
    matched?: boolean;
    /**
     * Contains text produced, replaced, or inspected by this operation.
     */
    text?: string;
    /**
     * Supplies content produced or transformed by the hook.
     */
    content?: string;
    /**
     * Supplies replacement message chunks produced by processing.
     */
    chunks?: string[];
  }

  /**
   * Enumerates supported message processing hook return value values.
   */
  export type MessageProcessingHookReturnValue = boolean | string | MessageProcessingHookObjectResult | null | void;

  /**
   * Enumerates immediate and asynchronous results accepted from a message processing hook.
   */
  export type MessageProcessingHookReturn = MessageProcessingHookReturnValue | Promise<MessageProcessingHookReturnValue>;

  /**
   * Describes text, content, or Compose DSL produced while handling an XML element.
   */
  export interface XmlRenderHookObjectResult {
    /**
     * Reports whether the XML hook handled the supplied element.
     */
    handled?: boolean;
    /**
     * Contains text produced, replaced, or inspected by this operation.
     */
    text?: string;
    /**
     * Supplies content produced or transformed by the hook.
     */
    content?: string;
    /**
     * Supplies a Compose DSL screen produced by the XML renderer.
     */
    composeDsl?: XmlRenderHookObjectResultComposeDsl;
  }

  /**
   * Enumerates immediate and asynchronous results accepted from an XML-render hook.
   */
  export type XmlRenderHookReturn = string | XmlRenderHookObjectResult | null | void | Promise<XmlRenderHookReturnVariant5Output>;

  /**
   * Selects the input-menu section in which a toggle is displayed.
   */
  export type InputMenuToggleSlot = "thinking" | "memory" | "model" | "tools" | "general" | "default";

  /**
   * Describes one toggle contributed to the chat input menu.
   */
  export interface InputMenuToggleDefinitionResult extends JsonObject {
    /**
     * Identifies this input menu toggle definition result within its owning package.
     */
    id: string;
    /**
     * Provides primary text displayed by the host UI.
     */
    title: string;
    /**
     * Provides explanatory text for users or model-facing metadata.
     */
    description?: string;
    /**
     * Provides the icon name displayed by the host UI.
     */
    icon?: string;
    /**
     * Refreshes this hook when the open input menu reads its cached state.
     */
    refreshOnRead?: boolean;
    /**
     * Sets the current checked state of an input-menu toggle.
     */
    isChecked?: boolean;
    /**
     * Selects the chat input menu section containing this toggle.
     */
    slot?: string;
  }

  /**
   * Wraps toggle definitions returned by an input-menu hook.
   */
  export interface InputMenuToggleObjectResult extends JsonObject {
    /**
     * Contains toggle definitions contributed to the input menu.
     */
    toggles?: InputMenuToggleDefinitionResult[];
  }

  /**
   * Enumerates immediate and asynchronous results accepted from an input-menu-toggle hook.
   */
  export type InputMenuToggleHookReturn = InputMenuToggleDefinitionResult[] | InputMenuToggleObjectResult | null | void | Promise<InputMenuToggleHookReturnVariant5Output>;

  /**
   * Names the stages at which chat input hooks run.
   */
  export type ChatInputEventName = "input_changed" | "submit_requested" | "submitted";

  /**
   * Names the open, update, and close stages of a chat view.
   */
  export type ChatViewEventName = "view_opened" | "view_updated" | "view_closed";

  /**
   * Names chat message persistence notifications.
   */
  export type ChatMessageEventName = "message_persisted";

  /**
   * Names the lifecycle of a plugin-owned native response presentation.
   */
  export type ChatResponseEventName = "started" | "snapshot" | "finished" | "closed";

  /**
   * Supplies native identity and semantic parts to the selected response presenter.
   */
  export interface ChatResponseEventPayload {
    /**
     * Identifies the real conversation.
     */
    chatId: string;
    /**
     * Identifies the canonical assistant message.
     */
    messageTimestamp: number;
    /**
     * Identifies the selected message revision.
     */
    variantIndex: number;
    /**
     * Contains the complete, ordered semantic snapshot.
     */
    parts: Chat.MessagePart[];
  }

  /**
   * Contains one independently displayed bubble and its delay before delivery.
   */
  export interface ResponseBubble {
    /**
     * Contains semantic display parts without replacing canonical model history.
     */
    parts: Chat.MessagePart[];
    /**
     * Waits up to 3000 milliseconds before publishing this bubble.
     */
    delayMs: number;
  }

  /**
   * Appends only newly stable response bubbles.
   */
  export interface ResponsePresentationDelta {
    /**
     * Contains append-only display work, limited to 256 bubbles per response.
     */
    bubbles: ResponseBubble[];
  }

  /**
   * Combines lifecycle metadata with the native semantic response snapshot.
   */
  export interface ChatResponseHookEvent extends HookEventBase<ChatResponseEventName, ChatResponseEventPayload> {
  }

  /**
   * Return { observe: true } on started to receive snapshots without owning display or delaying completion.
   */
  export interface ResponseObservation {
    /**
     * Requests independent read-only delivery through closed.
     */
    observe: boolean;
  }

  /**
   * Selects a presenter on started and reserves the original response for message details.
   */
  export interface ResponsePresenter {
    /**
     * When true, only the presenter's bubbles appear in the conversation.
     */
    bubblesOnly: boolean;
  }

  /**
   * Describes synchronous results of response presentation hooks.
   */
  export type ChatResponseHookOutput = boolean | ResponsePresentationDelta | ResponseObservation | ResponsePresenter | void;

  /**
   * Supports synchronous or asynchronous response presentation lifecycle callbacks.
   */
  export type ChatResponseHookReturn = boolean | ResponsePresentationDelta | ResponseObservation | ResponsePresenter | void | Promise<ChatResponseHookOutput>;

  /**
   * Registers a generic presenter independent from message persistence notifications.
   */
  export interface ChatResponseHookRegistration {
    /**
     * Identifies the response hook within its actual package owner.
     */
    id: string;
    /**
     * Activates on started, emits deltas on snapshot and finished, and releases on closed.
     */
    function: (arg0: ChatResponseHookEvent) => ChatResponseHookReturn;
  }

  /**
   * Names the click event dispatched for a chat message context-menu item.
   */
  export type ChatMessageMenuItemEventName = "chat_message_menu_item_click";

  /**
   * Identifies a sender supported by chat message context-menu items.
   */
  export type ChatMessageSender = "user" | "ai";

  /**
   * Identifies persisted transcript rows, including non-interactive context markers.
   */
  export type ChatHistorySender = "user" | "ai" | "assistant" | "system" | "summary" | "switch" | "tool" | "think";

  /**
   * Names chat runtime state-change notifications.
   */
  export type ChatRuntimeEventName = "state_changed";

  /**
   * Identifies a host chat runtime slot.
   */
  export type ChatRuntimeSlotName = "main" | "floating";

  /**
   * Identifies one observable chat runtime processing state.
   */
  export type ChatRuntimeStateName = "idle" | "processing" | "connecting" | "receiving" | "executing_tool" | "tool_progress" | "processing_tool_result" | "summarizing" | "executing_plan" | "completed" | "error";

  /**
   * Controls chat input handling and optionally supplies replacement text or metadata.
   */
  export interface ChatInputHookObjectResult extends JsonObject {
    /**
     * Controls whether the host allows, blocks, replaces, or consumes chat input.
     */
    action?: ChatInputHookObjectResultAction;
    /**
     * Contains text produced, replaced, or inspected by this operation.
     */
    text?: string;
    /**
     * Provides a user-facing explanation for the hook decision.
     */
    message?: string;
    /**
     * Requests that the host clear chat input after handling.
     */
    clearInput?: boolean;
    /**
     * Carries structured context for later hook stages.
     */
    metadata?: JsonObject;
  }

  /**
   * Enumerates immediate and asynchronous results accepted from a chat input hook.
   */
  export type ChatInputHookReturn = string | ChatInputHookObjectResult | null | void | Promise<ChatInputHookReturnVariant5Output>;

  /**
   * Names permission, execution, result, and completion stages of a tool call.
   */
  export type ToolLifecycleEventName = "tool_call_intercept" | "tool_call_requested" | "tool_permission_checked" | "tool_execution_started" | "tool_execution_result" | "tool_execution_error" | "tool_execution_finished";

  /**
   * Names the stages before and after user-input processing.
   */
  export type PromptInputEventName = "before_process" | "after_process";

  /**
   * Names the stages before and after prompt-history preparation.
   */
  export type PromptHistoryEventName = "before_prepare_history" | "after_prepare_history";

  /**
   * Names the stages used to assemble a system prompt.
   */
  export type SystemPromptComposeEventName = "before_compose_system_prompt" | "compose_system_prompt_sections" | "after_compose_system_prompt";

  /**
   * Names the stages used to filter and assemble tool prompts.
   */
  export type ToolPromptComposeEventName = "before_compose_tool_prompt" | "filter_tool_prompt_items" | "filter_tool_call_tools" | "after_compose_tool_prompt";

  /**
   * Names the final prompt stages before a model request.
   */
  export type PromptFinalizeEventName = "before_finalize_prompt" | "before_send_to_model";

  /**
   * Names the stages used to prepare and generate a conversation summary.
   */
  export type SummaryGenerateEventName = "before_prepare_summary_prompt" | "before_send_to_model" | "after_generate_summary";

  /**
   * Names the event dispatched for a registered Core command.
   */
  export type CoreCommandEventName = "core_command";

  /**
   * Identifies the role and purpose of one prompt-history turn.
   */
  export type PromptTurnKind = "SYSTEM" | "USER" | "ASSISTANT" | "TOOL_CALL" | "TOOL_RESULT" | "SUMMARY" | "SWITCH";

  /**
   * Contains one typed turn in prepared prompt history.
   */
  export interface PromptTurn {
    /**
     * Identifies the concrete kind of trigger or prompt value.
     */
    kind: PromptTurnKind;
    /**
     * Supplies content produced or transformed by the hook.
     */
    content: string;
    /**
     * Retains canonical message parts without flattening tool or provider fields into text.
     */
    parts?: Chat.MessagePart[];
    /**
     * Identifies the tool associated with this event or prompt entry.
     */
    toolName?: string;
    /**
     * Carries structured context for later hook stages.
     */
    metadata?: JsonObject;
  }

  /**
   * Identifies the actual chat and selected execution participant without exposing plugin context rules.
   */
  export interface ExecutionContext extends JsonObject {
    /**
     * Identifies the real conversation, or explicitly marks a non-chat invocation.
     */
    chatId: string | null;
    /**
     * Identifies the selected execution participant as an opaque plugin key.
     */
    participantId: string | null;
  }

  /**
   * Exposes only the receiving registered package's current execution context for an actual tool-policy turn.
   */
  export interface ToolExecutionContext extends JsonObject {
    /**
     * Identifies the actual conversation, or an explicitly non-chat execution.
     */
    chatId: string | null;
    /**
     * Identifies the actual selected participant without interpreting its plugin-owned identity.
     */
    participantId: string | null;
    /**
     * Identifies the authenticated registered package receiving this projection.
     */
    extensionOwner: string;
    /**
     * Carries only this owner's current in-memory execution data; null explicitly means no contribution.
     */
    executionData: JsonObject | null;
  }

  /**
   * Carries a required isolated execution context while retaining ordinary prompt metadata fields.
   */
  export interface ToolHookMetadata extends JsonObject {
    /**
     * Carries the actual native tool context, or explicitly marks a non-chat host invocation.
     */
    executionContext: ToolExecutionContext | null;
  }

  /**
   * Carries contextual metadata shared across prompt hooks.
   */
  export interface HookMetadata extends JsonObject {
    /**
     * Carries the exact execution participant selected for this prompt request.
     */
    executionContext?: ExecutionContext;
    /**
     * Identifies one send preparation across system composition and finalization; absent for independent estimates.
     */
    promptPreparationId?: string;
  }

  /**
   * Carries tool request, permission, execution, and result data.
   */
  export interface ToolLifecycleEventPayload extends JsonObject {
    /**
     * Carries the actual tool batch context; null explicitly identifies a non-chat host call.
     */
    runtimeContext: ToolExecutionContext | null;
    /**
     * Identifies the tool associated with this event or prompt entry.
     */
    toolName: string;
    /**
     * Contains parameters associated with this tool or route.
     */
    parameters?: ToolLifecycleEventPayloadParameters;
    /**
     * Provides explanatory text for users or model-facing metadata.
     */
    description?: string;
    /**
     * Reports whether tool execution permission was granted.
     */
    granted?: boolean;
    /**
     * Explains a permission or lifecycle decision.
     */
    reason?: string;
    /**
     * Reports whether the operation completed successfully.
     */
    success?: boolean;
    /**
     * Provides the tool execution error reported by the host.
     */
    errorMessage?: string;
    /**
     * Contains the text result returned by the tool.
     */
    resultText?: string;
    /**
     * Contains the structured result returned by the tool.
     */
    resultJson?: JsonValue;
  }

  /**
   * Describes one parameter exposed in a model-facing tool prompt.
   */
  export interface ToolPromptParameter extends JsonObject {
    /**
     * Provides the stable or user-facing name of this tool prompt parameter.
     */
    name: string;
    /**
     * Identifies the semantic kind of this value.
     */
    type?: string;
    /**
     * Provides explanatory text for users or model-facing metadata.
     */
    description: string;
    /**
     * Marks whether the model must supply this parameter.
     */
    required?: boolean;
    /**
     * Provides the parameter value used when none is supplied.
     */
    default?: JsonPrimitive;
  }

  /**
   * Describes one tool entry made available to the model.
   */
  export interface ToolPromptItem extends JsonObject {
    /**
     * Groups this tool under a model-facing category.
     */
    categoryName: string;
    /**
     * Provides optional text shown before this tool category.
     */
    categoryHeader?: string;
    /**
     * Provides optional text shown after this tool category.
     */
    categoryFooter?: string;
    /**
     * Provides the stable or user-facing name of this tool prompt item.
     */
    name: string;
    /**
     * Provides explanatory text for users or model-facing metadata.
     */
    description: string;
    /**
     * Contains parameters associated with this tool or route.
     */
    parameters?: string;
    /**
     * Provides extended model-facing details for the tool.
     */
    details?: string;
    /**
     * Provides additional model-facing usage guidance.
     */
    notes?: string;
    /**
     * Provides machine-readable tool parameter definitions.
     */
    parametersStructured?: ToolPromptParameter[];
  }

  /**
   * Contains prompt fields that a hook may replace for subsequent stages.
   */
  export interface PromptHookObjectResult {
    /**
     * Contains user input before prompt processing.
     */
    rawInput?: string;
    /**
     * Contains user input after the current processing stage.
     */
    processedInput?: string;
    /**
     * Contains conversation turns available at this hook stage.
     */
    chatHistory?: PromptTurn[];
    /**
     * Contains conversation turns after host preparation.
     */
    preparedHistory?: PromptTurn[];
    /**
     * Contains the system prompt assembled at this hook stage.
     */
    systemPrompt?: string;
    /**
     * Contains the model-facing tool prompt at this hook stage.
     */
    toolPrompt?: string;
    /**
     * Lists the tools currently available for model invocation.
     */
    availableTools?: ToolPromptItem[];
    /**
     * Replaces the sampling and request parameters for this send. Copy the
     * entries from the event's modelParameters and edit their values; only
     * before_finalize_prompt and before_send_to_model results apply it.
     */
    modelParams?: JsonObject[];
    /**
     * Carries structured context for later hook stages.
     */
    metadata?: HookMetadata;
  }

  /**
   * Contains summary inputs and output that a hook may replace.
   */
  export interface SummaryHookObjectResult {
    /**
     * Contains conversation turns available at this hook stage.
     */
    chatHistory?: PromptTurn[];
    /**
     * Contains conversation turns after host preparation.
     */
    preparedHistory?: PromptTurn[];
    /**
     * Contains the system prompt assembled at this hook stage.
     */
    systemPrompt?: string;
    /**
     * Contains the prompt sent to the model for summarization.
     */
    summaryPrompt?: string;
    /**
     * Contains the summary generated at this stage.
     */
    summaryResult?: string;
    /**
     * Carries structured context for later hook stages.
     */
    metadata?: HookMetadata;
  }

  /**
   * Carries the current prompt-building state to prompt hooks.
   */
  export interface PromptHookEventPayload {
    /**
     * Names the current prompt or summary processing stage.
     */
    stage?: string;
    /**
     * Identifies the conversation associated with the event.
     */
    chatId?: string;
    /**
     * Provides the workspace path associated with the conversation.
     */
    workspacePath?: string;
    /**
     * Identifies the host function participating in prompt construction.
     */
    functionType?: string;
    /**
     * Identifies the prompt-building function active for this hook.
     */
    promptFunctionType?: string;
    /**
     * Requests English prompt text from the host pipeline.
     */
    useEnglish?: boolean;
    /**
     * Indicates whether this request allows model tools during composition and finalization, including estimates.
     */
    toolsEnabled?: boolean;
    /**
     * Contains user input before prompt processing.
     */
    rawInput?: string;
    /**
     * Contains user input after the current processing stage.
     */
    processedInput?: string;
    /**
     * Contains conversation turns available at this hook stage.
     */
    chatHistory?: PromptTurn[];
    /**
     * Contains conversation turns after host preparation.
     */
    preparedHistory?: PromptTurn[];
    /**
     * Contains the system prompt assembled at this hook stage.
     */
    systemPrompt?: string;
    /**
     * Contains the model-facing tool prompt at this hook stage.
     */
    toolPrompt?: string;
    /**
     * Contains model configuration active for this request.
     */
    modelParameters?: JsonObject[];
    /**
     * Lists the tools currently available for model invocation.
     */
    availableTools?: ToolPromptItem[];
    /**
     * Carries structured context for later hook stages.
     */
    metadata?: HookMetadata;
  }

  /**
   * Carries the actual tool-prompt policy state and its required owner-isolated execution context.
   */
  export interface ToolPromptHookEventPayload {
    /**
     * Names the current prompt or summary processing stage.
     */
    stage?: string;
    /**
     * Identifies the conversation associated with the event.
     */
    chatId?: string;
    /**
     * Provides the workspace path associated with the conversation.
     */
    workspacePath?: string;
    /**
     * Identifies the host function participating in prompt construction.
     */
    functionType?: string;
    /**
     * Identifies the prompt-building function active for this hook.
     */
    promptFunctionType?: string;
    /**
     * Requests English prompt text from the host pipeline.
     */
    useEnglish?: boolean;
    /**
     * Indicates whether the request allows model tools.
     */
    toolsEnabled?: boolean;
    /**
     * Contains user input before prompt processing.
     */
    rawInput?: string;
    /**
     * Contains user input after the current processing stage.
     */
    processedInput?: string;
    /**
     * Contains conversation turns available at this hook stage.
     */
    chatHistory?: PromptTurn[];
    /**
     * Contains conversation turns after host preparation.
     */
    preparedHistory?: PromptTurn[];
    /**
     * Contains the system prompt assembled at this hook stage.
     */
    systemPrompt?: string;
    /**
     * Contains the model-facing tool prompt at this hook stage.
     */
    toolPrompt?: string;
    /**
     * Contains model configuration active for this request.
     */
    modelParameters?: JsonObject[];
    /**
     * Lists the tools currently available for model invocation.
     */
    availableTools?: ToolPromptItem[];
    /**
     * Carries structured context for later hook stages.
     */
    metadata: ToolHookMetadata;
  }

  /**
   * Carries the current summary-generation state to summary hooks.
   */
  export interface SummaryGenerateEventPayload {
    /**
     * Names the current prompt or summary processing stage.
     */
    stage?: string;
    /**
     * Identifies the host function participating in prompt construction.
     */
    functionType?: string;
    /**
     * Requests English prompt text from the host pipeline.
     */
    useEnglish?: boolean;
    /**
     * Contains the summary from the preceding summarization cycle.
     */
    previousSummary?: string;
    /**
     * Contains conversation turns available at this hook stage.
     */
    chatHistory?: PromptTurn[];
    /**
     * Contains conversation turns after host preparation.
     */
    preparedHistory?: PromptTurn[];
    /**
     * Contains the system prompt assembled at this hook stage.
     */
    systemPrompt?: string;
    /**
     * Contains the prompt sent to the model for summarization.
     */
    summaryPrompt?: string;
    /**
     * Contains the summary generated at this stage.
     */
    summaryResult?: string;
    /**
     * Contains model configuration active for this request.
     */
    modelParameters?: JsonObject[];
    /**
     * Carries structured context for later hook stages.
     */
    metadata?: HookMetadata;
  }

  /**
   * Carries arguments supplied to a registered Core command.
   */
  export interface CoreCommandEventPayload {
    /**
     * Identifies the command registration selected by the host.
     */
    commandId: string;
    /**
     * Contains the command name entered by the user.
     */
    commandName: string;
    /**
     * Contains parsed command arguments without the command name.
     */
    args: string[];
    /**
     * Reports whether the caller requested structured JSON output.
     */
    json: boolean;
    /**
     * Identifies the conversation displayed by an interactive command host.
     */
    chatId?: string;
  }

  /**
   * Selects an explicit interception decision with an exact wire discriminator.
   */
  export type ToolLifecycleAction = "allow" | "block";

  /**
   * Enumerates immediate and asynchronous results accepted from a tool lifecycle hook.
   */
  export interface ToolLifecycleHookObjectResult {
    /**
     * Selects whether the intercepted tool call may continue.
     */
    action: ToolLifecycleAction;
    /**
     * Explains why the intercepted tool call was blocked.
     */
    reason?: string;
  }

  /**
   * Enumerates immediate and asynchronous results accepted from a tool lifecycle hook.
   */
  export type ToolLifecycleHookReturn = ToolLifecycleHookObjectResult | void | Promise<ToolLifecycleHookReturnVariant3Output>;

  /**
   * Enumerates asynchronous results accepted from a tool lifecycle hook.
   */
  export type ToolLifecycleHookReturnVariant3Output = ToolLifecycleHookObjectResult | void;

  /**
   * Enumerates immediate and asynchronous results accepted from a prompt input hook.
   */
  export type PromptInputHookReturn = string | PromptHookObjectResult | null | void | Promise<PromptInputHookReturnVariant5Output>;

  /**
   * Enumerates immediate and asynchronous results accepted from a prompt history hook.
   */
  export type PromptHistoryHookReturn = PromptTurn[] | PromptHookObjectResult | null | void | Promise<PromptHistoryHookReturnVariant5Output>;

  /**
   * Enumerates immediate and asynchronous results accepted from a system prompt compose hook.
   */
  export type SystemPromptComposeHookReturn = string | PromptHookObjectResult | null | void | Promise<SystemPromptComposeHookReturnVariant5Output>;

  /**
   * Enumerates immediate and asynchronous results accepted from a tool prompt compose hook.
   */
  export type ToolPromptComposeHookReturn = string | PromptHookObjectResult | null | void | Promise<ToolPromptComposeHookReturnVariant5Output>;

  /**
   * Enumerates immediate and asynchronous results accepted from a prompt finalize hook.
   */
  export type PromptFinalizeHookReturn = string | PromptTurn[] | PromptHookObjectResult | null | void | Promise<PromptFinalizeHookReturnVariant6Output>;

  /**
   * Enumerates immediate and asynchronous results accepted from a summary generate hook.
   */
  export type SummaryGenerateHookReturn = string | SummaryHookObjectResult | null | void | Promise<SummaryGenerateHookReturnVariant5Output>;

  /**
   * Describes one choice that submits arguments to the same registered command.
   */
  export interface CoreCommandChoice {
    /**
     * Displays the choice and provides its searchable text.
     */
    label: string;
    /**
     * Supplies the arguments to the original command after confirmation.
     */
    args: string[];
    /**
     * Marks the current choice when the list opens.
     */
    selected: boolean;
  }

  /**
   * Describes a searchable list returned by a registered command.
   */
  export interface CoreCommandPicker {
    /**
     * Provides the visible title for the selection.
     */
    title: string;
    /**
     * Provides choices in their preferred display order.
     */
    choices: CoreCommandChoice[];
  }

  /**
   * Contains text and structured output returned by a Core command handler.
   */
  export interface CoreCommandResult {
    /**
     * Contains text displayed as standard output.
     */
    stdout?: string;
    /**
     * Contains text displayed as standard error.
     */
    stderr?: string;
    /**
     * Contains the structured result used by JSON command invocations.
     */
    json?: JsonValue;
    /**
     * Presents an interactive list to hosts that support command pickers.
     */
    picker?: CoreCommandPicker;
  }

  /**
   * Accepts a Core command result immediately or asynchronously.
   */
  export type CoreCommandHandlerOutput = CoreCommandResult | Promise<CoreCommandResult>;

  /**
   * Callback invoked when an application or activity lifecycle event is dispatched.
   */
  export type AppLifecycleHookHandler = (arg0: AppLifecycleHookEvent) => AppLifecycleHookReturn;

  /**
   * Callback invoked when a message processing event is dispatched.
   */
  export type MessageProcessingHookHandler = (arg0: MessageProcessingHookEvent) => MessageProcessingHookHandlerOutput;

  /**
   * Callback invoked when the host requests rendering for a registered XML tag.
   */
  export type XmlRenderHookHandler = (arg0: XmlRenderHookEvent) => XmlRenderHookReturn;

  /**
   * Callback invoked when input-menu toggles are requested or changed.
   */
  export type InputMenuToggleHookHandler = (arg0: InputMenuToggleHookEvent) => InputMenuToggleHookReturn;

  /**
   * Callback invoked when a chat input event is dispatched.
   */
  export type ChatInputHookHandler = (arg0: ChatInputHookEvent) => ChatInputHookReturn;

  /**
   * Callback invoked after a chat message is persisted.
   */
  export type ChatMessageHookHandler = (arg0: ChatMessageHookEvent) => HookReturn;

  /**
   * Callback invoked when a chat message context-menu item is selected.
   * @since ToolPkg API 2.0.0
   */
  export type ChatMessageMenuItemHandler = (arg0: ChatMessageMenuItemHookEvent) => ChatMessageMenuItemHookReturn;

  /**
   * Callback invoked when a chat runtime state changes.
   * @since ToolPkg API 2.0.0
   */
  export type ChatRuntimeHookHandler = (arg0: ChatRuntimeHookEvent) => HookReturn;

  /**
   * Callback invoked when a navigation entry action event is dispatched.
   */
  export type NavigationEntryActionHookHandler = (arg0: NavigationEntryActionHookEvent) => HookReturn;

  /**
   * Callback invoked when a tool lifecycle event is dispatched.
   */
  export type ToolLifecycleHookHandler = (arg0: ToolLifecycleHookEvent) => ToolLifecycleHookReturn;

  /**
   * Callback invoked when a prompt input event is dispatched.
   */
  export type PromptInputHookHandler = (arg0: PromptInputHookEvent) => PromptInputHookReturn;

  /**
   * Callback invoked when a prompt history event is dispatched.
   */
  export type PromptHistoryHookHandler = (arg0: PromptHistoryHookEvent) => PromptHistoryHookReturn;

  /**
   * Callback invoked when a prompt estimate history event is dispatched.
   */
  export type PromptEstimateHistoryHookHandler = (arg0: PromptEstimateHistoryHookEvent) => PromptHistoryHookReturn;

  /**
   * Callback invoked when a system prompt compose event is dispatched.
   */
  export type SystemPromptComposeHookHandler = (arg0: SystemPromptComposeHookEvent) => SystemPromptComposeHookReturn;

  /**
   * Callback invoked when a tool prompt compose event is dispatched.
   */
  export type ToolPromptComposeHookHandler = (arg0: ToolPromptComposeHookEvent) => ToolPromptComposeHookReturn;

  /**
   * Callback invoked when a prompt finalize event is dispatched.
   */
  export type PromptFinalizeHookHandler = (arg0: PromptFinalizeHookEvent) => PromptFinalizeHookReturn;

  /**
   * Callback invoked when a prompt estimate finalize event is dispatched.
   */
  export type PromptEstimateFinalizeHookHandler = (arg0: PromptEstimateFinalizeHookEvent) => PromptFinalizeHookReturn;

  /**
   * Callback invoked when a summary generate event is dispatched.
   */
  export type SummaryGenerateHookHandler = (arg0: SummaryGenerateHookEvent) => SummaryGenerateHookReturn;

  /**
   * Callback invoked when the host executes a registered Core command.
   */
  export type CoreCommandHandler = (arg0: CoreCommandHookEvent) => CoreCommandHandlerOutput;

  /**
   * Callback invoked when a dependent ToolPkg manifest extension is delivered.
   */
  export type ManifestExtensionHookHandler = (arg0: ManifestExtensionHookEvent) => HookReturn;

  /**
   * Carries a hook discriminator, typed payload, package identity, and dispatch metadata.
   */
  export interface HookEventBase<TEventName, TPayload> {
    /**
     * Identifies the hook event being dispatched.
     */
    event: TEventName;
    /**
     * Repeats the typed event name for handler-friendly access.
     */
    eventName: TEventName;
    /**
     * Contains data specific to the dispatched event.
     */
    eventPayload: TPayload;
    /**
     * Identifies the ToolPkg package that dispatched the hook.
     */
    toolPkgId?: string;
    /**
     * Identifies the ToolPkg container that dispatched the hook.
     */
    containerPackageName?: string;
    /**
     * Identifies the plugin function selected for dispatch.
     */
    functionName?: string;
    /**
     * Identifies the plugin that owns the hook.
     */
    pluginId?: string;
    /**
     * Identifies the registered hook that received the event.
     */
    hookId?: string;
    /**
     * Records when the hook was dispatched, in epoch milliseconds.
     */
    timestampMs?: number;
  }

  /**
   * Carries app lifecycle data supplied when the event is dispatched.
   */
  export interface AppLifecycleEventPayload extends JsonObject {
    /**
     * Carries host-specific data without a dedicated field.
     */
    extras?: JsonObject;
  }

  /**
   * Carries message processing data supplied when the event is dispatched.
   */
  export interface MessageProcessingEventPayload {
    /**
     * Identifies the conversation associated with the event.
     */
    chatId?: string;
    /**
     * Contains the message text being processed.
     */
    messageContent?: string;
    /**
     * Contains conversation turns available at this hook stage.
     */
    chatHistory?: PromptTurn[];
    /**
     * Provides the workspace path associated with the conversation.
     */
    workspacePath?: string;
    /**
     * Provides the maximum token budget for message processing.
     */
    maxTokens?: number;
    /**
     * Provides the token-usage threshold for message processing.
     */
    tokenUsageThreshold?: number;
    /**
     * Requests match detection without applying message changes.
     */
    probeOnly?: boolean;
    /**
     * Correlates this event with a specific execution attempt.
     */
    executionId?: string;
  }

  /**
   * Carries XML render data supplied when the event is dispatched.
   */
  export interface XmlRenderEventPayload extends JsonObject {
    /**
     * Contains the XML fragment supplied to the renderer.
     */
    xmlContent?: string;
    /**
     * Identifies the XML tag currently being rendered.
     */
    tagName?: string;
    /**
     * Identifies the conversation that owns the rendered XML block.
     */
    chatId?: string;
  }

  /**
   * Carries data from one manifest extension declared by a dependent ToolPkg.
   */
  export interface ManifestExtensionEventPayload {
    /**
     * Identifies the manifest extension key selected for dispatch.
     */
    extensionKey: string;
    /**
     * Identifies the ToolPkg that declared the extension.
     */
    sourceToolPkgId: string;
    /**
     * Contains the source ToolPkg version.
     */
    sourceVersion: string;
    /**
     * Contains the selected manifest extension value.
     */
    extension: JsonValue;
    /**
     * Contains every extension field declared by the source manifest.
     */
    manifestExtensions: JsonObject;
  }

  /**
   * Carries input menu toggle data supplied when the event is dispatched.
   */
  export interface InputMenuToggleEventPayload extends JsonObject {
    /**
     * Selects whether toggle definitions are requested or a toggle is changed.
     */
    action?: InputMenuToggleEventPayloadAction;
    /**
     * Identifies the input-menu toggle being changed.
     */
    toggleId?: string;
    /**
     * Identifies the conversation associated with the event.
     */
    chatId?: string;
    /**
     * Identifies the runtime that owns or emitted this value.
     */
    runtime?: string;
  }

  /**
   * Keeps complete canonical attachment fields compatible with the hook's JSON-object envelope.
   */
  export type ChatInputAttachment = Chat.SendAttachment & JsonObject;

  /**
   * Carries chat input data supplied when the event is dispatched.
   */
  export interface ChatInputEventPayload extends JsonObject {
    /**
     * Identifies the conversation associated with the event.
     */
    chatId?: string;
    /**
     * Identifies the actual runtime slot supported by the current Chat send contract.
     */
    runtime: Chat.Runtime | null;
    /**
     * Preserves the originating request's completion-notification policy.
     */
    notifyReply: boolean;
    /**
     * Carries complete host attachments for authoritative submit events; count-only notifications contain null.
     */
    attachments: ChatInputAttachment[] | null;
    /**
     * Identifies the exact persisted reply target, or null when no reply was requested.
     */
    replyToMessageTimestamp: number | null;
    /**
     * Contains text produced, replaced, or inspected by this operation.
     */
    text?: string;
    /**
     * Provides the start offset of the text selection.
     */
    selectionStart?: number;
    /**
     * Provides the exclusive end offset of the text selection.
     */
    selectionEnd?: number;
    /**
     * Reports whether chat input includes attachments.
     */
    hasAttachments?: boolean;
    /**
     * Reports how many attachments accompany the chat input.
     */
    attachmentCount?: number;
    /**
     * Reports whether the chat is processing a request.
     */
    isProcessing?: boolean;
    /**
     * Indicates whether model tools are enabled when submission is requested.
     */
    toolsEnabled?: boolean;
    /**
     * Identifies the active chat input mode.
     */
    inputStyle?: ChatInputEventPayloadInputStyle;
    /**
     * Identifies where this value originated.
     */
    source?: ChatInputEventPayloadSource;
    /**
     * Identifies the action that submitted chat input.
     */
    submitSource?: ChatInputEventPayloadSubmitSource;
  }

  /**
   * Carries chat view data supplied when the event is dispatched.
   */
  export interface ChatViewEventPayload extends JsonObject {
    /**
     * Identifies the chat view that emitted the event.
     */
    viewId?: string;
    /**
     * Identifies the conversation associated with the event.
     */
    chatId?: string;
    /**
     * Provides the workspace path associated with the conversation.
     */
    workspacePath?: string;
    /**
     * Contains serialized workspace environment data.
     */
    workspaceEnv?: string;
    /**
     * Identifies the runtime that owns or emitted this value.
     */
    runtime?: string;
    /**
     * Provides primary text displayed by the host UI.
     */
    title?: string;
  }

  /**
   * Carries a persisted chat message supplied after storage succeeds.
   */
  export interface ChatMessageEventPayload extends JsonObject {
    /**
     * Identifies the conversation associated with the event.
     */
    chatId?: string;
    /**
     * Identifies the persisted message by its message timestamp.
     */
    timestamp?: number;
    /**
     * Identifies the message source stored by the host.
     */
    sender?: ChatHistorySender;
    /**
     * Provides the display role name associated with the message.
     */
    roleName?: string;
    /**
     * Contains the persisted message content.
     */
    content?: string;
    /**
     * Records when assistant generation completed, in epoch milliseconds.
     */
    completedAt?: number;
    /**
     * Identifies the provider used for the message when available.
     */
    provider?: string;
    /**
     * Identifies the model used for the message when available.
     */
    modelName?: string;
    /**
     * Stores prompt token usage associated with the message.
     */
    inputTokens?: number;
    /**
     * Stores completion token usage associated with the message.
     */
    outputTokens?: number;
    /**
     * Stores cached prompt token usage associated with the message.
     */
    cachedInputTokens?: number;
    /**
     * Records when the model request was sent, in epoch milliseconds.
     */
    sentAt?: number;
    /**
     * Records model output duration in milliseconds.
     */
    outputDurationMs?: number;
    /**
     * Records model wait duration in milliseconds.
     */
    waitDurationMs?: number;
    /**
     * Identifies how the message is displayed by the host.
     */
    displayMode?: string;
    /**
     * Identifies the selected variant index for this timestamp.
     */
    selectedVariantIndex?: number;
    /**
     * Reports whether the user marked the message as favorite.
     */
    isFavorite?: boolean;
  }

  /**
   * Describes a chat message supplied to one context-menu item invocation.
   * @since ToolPkg API 2.0.0
   */
  export interface ChatMessageSnapshot extends JsonObject {
    /**
     * Identifies the persisted message by timestamp.
     */
    timestamp: number;
    /**
     * Identifies the message sender.
     */
    sender: ChatHistorySender;
    /**
     * Provides the display role name associated with the message.
     */
    roleName: string;
    /**
     * Contains the persisted message content.
     */
    content: string;
    /**
     * Records when assistant generation completed.
     */
    completedAt: number;
    /**
     * Identifies the provider used for the message.
     */
    provider: string;
    /**
     * Identifies the model used for the message.
     */
    modelName: string;
    /**
     * Stores prompt token usage associated with the message.
     */
    inputTokens: number;
    /**
     * Stores completion token usage associated with the message.
     */
    outputTokens: number;
    /**
     * Stores cached prompt token usage associated with the message.
     */
    cachedInputTokens: number;
    /**
     * Records when the model request was sent.
     */
    sentAt: number;
    /**
     * Records model output duration in milliseconds.
     */
    outputDurationMs: number;
    /**
     * Records model wait duration in milliseconds.
     */
    waitDurationMs: number;
    /**
     * Identifies how the message is displayed by the host.
     */
    displayMode: string;
    /**
     * Identifies the selected variant index for this timestamp.
     */
    selectedVariantIndex: number;
    /**
     * Reports the number of variants stored for this timestamp.
     */
    variantCount: number;
    /**
     * Reports whether the user marked the message as favorite.
     */
    isFavorite: boolean;
  }

  /**
   * Carries data supplied when a chat message context-menu item is selected.
   * @since ToolPkg API 2.0.0
   */
  export interface ChatMessageMenuItemEventPayload extends JsonObject {
    /**
     * Identifies the context-menu action.
     */
    action: ChatMessageMenuItemEventName;
    /**
     * Identifies the conversation associated with the message.
     */
    chatId: string;
    /**
     * Identifies the message position in the currently rendered conversation.
     */
    messageIndex: number;
    /**
     * Identifies the selected context-menu item.
     */
    menuItemId: string;
    /**
     * Contains the selected message snapshot.
     */
    message: ChatMessageSnapshot;
  }

  /**
   * Describes dynamic dialog data returned by a context-menu item handler.
   * @since ToolPkg API 2.0.0
   */
  export interface ChatMessageMenuItemDialogResult extends JsonObject {
    /**
     * Provides a dialog title that overrides the registered title.
     */
    title?: string;
    /**
     * Carries mutable screen state.
     */
    state?: JsonObject;
    /**
     * Carries module metadata consumed by the host renderer.
     */
    moduleSpec?: JsonObject;
  }

  /**
   * Describes the result returned by a context-menu item handler.
   * @since ToolPkg API 2.0.0
   */
  export interface ChatMessageMenuItemResult extends JsonObject {
    /**
     * Supplies dynamic dialog state for the registered dialog surface.
     */
    dialog?: ChatMessageMenuItemDialogResult;
  }

  /**
   * Accepts an object result or no result from a context-menu item handler.
   * @since ToolPkg API 2.0.0
   */
  export type ChatMessageMenuItemReturnValue = ChatMessageMenuItemResult | null | void;

  /**
   * Accepts an immediate or asynchronous result from a context-menu item handler.
   * @since ToolPkg API 2.0.0
   */
  export type ChatMessageMenuItemHookReturn = ChatMessageMenuItemReturnValue | Promise<ChatMessageMenuItemReturnValue>;

  /**
   * Carries chat runtime data supplied when a runtime state changes.
   * @since ToolPkg API 2.0.0
   */
  export interface ChatRuntimeEventPayload extends JsonObject {
    /**
     * Identifies the conversation whose state changed.
     */
    chatId: string;
    /**
     * Title of the real work item owned by this execution, when available.
     */
    taskTitle?: string;
    /**
     * Actual model response rounds in the current execution; not tool invocation count.
     */
    currentRound: number;
    /**
     * Identifies the runtime slot that owns the chat.
     */
    slot: ChatRuntimeSlotName;
    /**
     * Identifies the current observable processing state.
     */
    state: ChatRuntimeStateName;
    /**
     * Provides optional display text from the processing state.
     */
    message?: string;
    /**
     * Identifies the tool named by the processing state.
     */
    toolName?: string;
    /**
     * Reports tool execution progress when available.
     */
    progress?: number;
    /**
     * Reports whether the runtime is actively processing work.
     */
    isActive: boolean;
    /**
     * Lists chat identifiers with active work.
     */
    activeChatIds: string[];
    /**
     * Reports tool invocations made in the current turn.
     */
    currentTurnToolInvocationCount: number;
    /**
     * Reports known active conversation count.
     */
    activeConversationCount: number;
    /**
     * Reports tool invocations accumulated by the current session.
     */
    currentSessionToolCount: number;
    /**
     * Records the event timestamp in epoch milliseconds.
     */
    timestamp: number;
  }

  /**
   * Carries navigation entry action data supplied when the event is dispatched.
   */
  export interface NavigationEntryActionEventPayload extends JsonObject {
    /**
     * Identifies the navigation entry that emitted the action.
     */
    entryId?: string;
    /**
     * Identifies the route opened by this contribution.
     */
    routeId?: string;
    /**
     * Selects the host navigation surface containing this entry.
     */
    surface?: string;
    /**
     * Provides primary text displayed by the host UI.
     */
    title?: string;
    /**
     * Provides explanatory text for users or model-facing metadata.
     */
    description?: string;
  }

  /**
   * Combines shared dispatch metadata with an application lifecycle payload.
   */
  export interface AppLifecycleHookEvent extends HookEventBase<AppLifecycleEvent, AppLifecycleEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a message processing hook.
   */
  export interface MessageProcessingHookEvent extends HookEventBase<MessageProcessingHookEventBaseType1, MessageProcessingEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with an XML-render payload.
   */
  export interface XmlRenderHookEvent extends HookEventBase<XmlRenderHookEventBaseType1, XmlRenderEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with an input-menu-toggle payload.
   */
  export interface InputMenuToggleHookEvent extends HookEventBase<InputMenuToggleHookEventBaseType1, InputMenuToggleEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a chat input hook.
   */
  export interface ChatInputHookEvent extends HookEventBase<ChatInputEventName, ChatInputEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a chat view hook.
   */
  export interface ChatViewHookEvent extends HookEventBase<ChatViewEventName, ChatViewEventPayload> {
  }

  /**
   * Identifies awaited chat creation and destructive history lifecycle events.
   */
  export type ChatLifecycleEventName = "before_create" | "before_history_truncate";

  /**
   * Identifies whether the draft creates a new conversation or branches from an existing message.
   */
  export type ChatCreationKind = "new" | "branch";

  /**
   * Contains only generic, not yet persisted conversation draft identity.
   */
  export interface ChatCreationChat {
    /**
     * Identifies the actual allocated draft.
     */
    id: string;
    /**
     * Contains the draft's generic title.
     */
    title: string;
    /**
     * Identifies its workspace or explicitly contains null.
     */
    workspaceId: string | null;
    /**
     * Identifies its parent conversation or explicitly contains null.
     */
    parentChatId: string | null;
  }

  /**
   * Supplies the isolated lifecycle input for exactly one real registered package owner.
   */
  export interface ChatLifecycleEventPayload {
    /**
     * Contains the exact before-create lifecycle discriminator.
     */
    eventName: ChatLifecycleEventName;
    /**
     * Distinguishes new conversation and branch drafts.
     */
    creationKind: ChatCreationKind;
    /**
     * Contains only generic allocated draft fields, before resolution or persistence.
     */
    chat: ChatCreationChat;
    /**
     * Identifies the source conversation or explicitly contains null.
     */
    sourceChatId: string | null;
    /**
     * Identifies the source message timestamp or explicitly contains null.
     */
    sourceMessageTimestamp: number | null;
    /**
     * Contains explicitly supplied opaque plugin input or null.
     */
    input: JsonObject | null;
    /**
     * Contains only this registered owner's source namespace, never the complete extension map.
     */
    sourceExtension: JsonObject | null;
  }

  /**
   * Supplies the exact persisted history boundary before native truncation.
   */
  export interface ChatHistoryTruncatePayload {
    /**
     * Identifies the before-history-truncate lifecycle stage.
     */
    eventName: ChatLifecycleEventName;
    /**
     * Identifies the conversation whose history will change.
     */
    chatId: string;
    /**
     * Identifies the first message removed by the requested truncation.
     */
    firstDeletedMessageTimestamp: number;
  }

  /**
   * Distinguishes creation input from an explicit destructive history boundary.
   */
  export type ChatLifecyclePayload = ChatLifecycleEventPayload | ChatHistoryTruncatePayload;

  /**
   * Combines existing ToolPkg execution metadata with the typed lifecycle payload.
   */
  export interface ChatLifecycleHookEvent extends HookEventBase<ChatLifecycleEventName, ChatLifecyclePayload> {
  }

  /**
   * Requires an explicit extension object or null; null and undefined are not valid top-level results.
   */
  export interface ChatLifecycleHookResult {
    /**
     * Contains this plugin's new namespace data; the host supplies its authenticated owner key.
     */
    extension: JsonObject | null;
  }

  /**
   * Allows only the strict lifecycle result, immediately or after awaited asynchronous completion.
   */
  export type ChatLifecycleHookReturn = ChatLifecycleHookResult | Promise<ChatLifecycleHookResult>;

  /**
   * Handles creation synchronously with respect to configuration resolution and database commit.
   */
  export type ChatLifecycleHookHandler = (arg0: ChatLifecycleHookEvent) => ChatLifecycleHookReturn;

  /**
   * Declares at most one creation handler per actual package owner.
   */
  export interface ChatLifecycleHookRegistration {
    /**
     * Identifies this registration within its real package owner.
     */
    id: string;
    /**
     * References an exported or durable module-backed lifecycle handler.
     */
    function: ChatLifecycleHookHandler;
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a chat message hook.
   */
  export interface ChatMessageHookEvent extends HookEventBase<ChatMessageEventName, ChatMessageEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with a chat message context-menu event.
   * @since ToolPkg API 2.0.0
   */
  export interface ChatMessageMenuItemHookEvent extends HookEventBase<ChatMessageMenuItemEventName, ChatMessageMenuItemEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with a chat runtime state-change event.
   * @since ToolPkg API 2.0.0
   */
  export interface ChatRuntimeHookEvent extends HookEventBase<ChatRuntimeEventName, ChatRuntimeEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a navigation entry action hook.
   */
  export interface NavigationEntryActionHookEvent extends HookEventBase<NavigationEntryActionHookEventBaseType1, NavigationEntryActionEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a tool lifecycle hook.
   */
  export interface ToolLifecycleHookEvent extends HookEventBase<ToolLifecycleEventName, ToolLifecycleEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a prompt input hook.
   */
  export interface PromptInputHookEvent extends HookEventBase<PromptInputEventName, PromptHookEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a prompt history hook.
   */
  export interface PromptHistoryHookEvent extends HookEventBase<PromptHistoryEventName, PromptHookEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a prompt estimate history hook.
   */
  export interface PromptEstimateHistoryHookEvent extends HookEventBase<PromptHistoryEventName, PromptHookEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a system prompt compose hook.
   */
  export interface SystemPromptComposeHookEvent extends HookEventBase<SystemPromptComposeEventName, PromptHookEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a tool prompt compose hook.
   */
  export interface ToolPromptComposeHookEvent extends HookEventBase<ToolPromptComposeEventName, ToolPromptHookEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a prompt finalize hook.
   */
  export interface PromptFinalizeHookEvent extends HookEventBase<PromptFinalizeEventName, PromptHookEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a prompt estimate finalize hook.
   */
  export interface PromptEstimateFinalizeHookEvent extends HookEventBase<PromptFinalizeEventName, PromptHookEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a summary generate hook.
   */
  export interface SummaryGenerateHookEvent extends HookEventBase<SummaryGenerateEventName, SummaryGenerateEventPayload> {
  }

  /**
   * Combines shared dispatch metadata with Core command arguments.
   */
  export interface CoreCommandHookEvent extends HookEventBase<CoreCommandEventName, CoreCommandEventPayload> {
  }

  /**
   * Contains host configuration supplied to registered AI provider callbacks.
   */
  export interface AiProviderConfig extends JsonObject {
    /**
     * Identifies this AI provider config within its owning package.
     */
    id: string;
    /**
     * Provides the stable or user-facing name of this AI provider config.
     */
    name: string;
    /**
     * Names the provider implementation family.
     */
    apiProviderType: string;
    /**
     * Identifies the configured provider implementation.
     */
    apiProviderTypeId: string;
    /**
     * Provides the credential used to authenticate provider requests.
     */
    apiKey: string;
    /**
     * Provides the base endpoint for provider API requests.
     */
    apiEndpoint: string;
    /**
     * Identifies the model selected for this provider request.
     */
    modelId: string;
    /**
     * Legacy model name alias retained for released provider packages.
     */
    modelName?: string;
    /**
     * Adds provider-specific HTTP headers to requests.
     */
    customHeaders: JsonObject;
    /**
     * Adds provider-specific request parameters.
     */
    customParameters: JsonValue[];
    /**
     * Enables direct image processing for provider requests.
     */
    enableDirectImageProcessing: boolean;
    /**
     * Enables direct audio processing for provider requests.
     */
    enableDirectAudioProcessing: boolean;
    /**
     * Enables direct video processing for provider requests.
     */
    enableDirectVideoProcessing: boolean;
    /**
     * Enables Google Search augmentation for provider requests.
     */
    enableGoogleSearch: boolean;
    /**
     * Enables Claude's one-hour prompt-cache policy.
     */
    enableClaude1hPromptCache: boolean;
    /**
     * Allows the provider to issue tool calls.
     */
    enableToolCall: boolean;
    /**
     * Limits provider requests issued per minute.
     */
    requestLimitPerMinute: number;
    /**
     * Sets the maximum concurrent requests allowed for this provider.
     */
    maxConcurrentRequests: number;
    /**
     * Provides the locale requested by the host.
     */
    locale?: string;
  }

  /**
   * Carries provider configuration and locale shared by AI provider operations.
   */
  export interface AiProviderBaseEventPayload {
    /**
     * Identifies the provider registration handling the event.
     */
    providerId: string;
    /**
     * Provides the provider name displayed by the host.
     */
    providerDisplayName?: string;
    /**
     * Provides the host-facing provider description.
     */
    providerDescription?: string;
    /**
     * Contains active host configuration for the provider.
     */
    config: AiProviderConfig;
    /**
     * The auth method the profile authenticates through and the account facts it stored at
     * sign-in; absent when the host has no binding for the profile.
     */
    auth?: AiProviderAuthContext;
  }

  /**
   * Carries a request to list the models available from an AI provider.
   */
  export interface AiProviderListModelsEvent extends HookEventBase<AiProviderListModelsEventBaseType1, AiProviderBaseEventPayload> {
  }

  /**
   * Carries AI provider send message data supplied when the event is dispatched.
   */
  export interface AiProviderSendMessageEventPayload extends AiProviderBaseEventPayload {
    /**
     * Contains conversation turns available at this hook stage.
     */
    chatHistory: PromptTurn[];
    /**
     * Contains model configuration active for this request.
     */
    modelParameters?: JsonObject[];
    /**
     * Lists the tools currently available for model invocation.
     */
    availableTools?: JsonObject[];
    /**
     * Enables the provider's extended reasoning mode.
     */
    enableThinking?: boolean;
    /**
     * Controls whether the provider streams generated output.
     */
    stream?: boolean;
    /**
     * Keeps provider reasoning content in conversation history.
     */
    preserveThinkInHistory?: boolean;
    /**
     * Allows a failed provider request to be retried.
     */
    enableRetry?: boolean;
  }

  /**
   * Carries a message-generation request dispatched to an AI provider.
   */
  export interface AiProviderSendMessageEvent extends HookEventBase<AiProviderSendMessageEventBaseType1, AiProviderSendMessageEventPayload> {
  }

  /**
   * Carries a connection-test request dispatched to an AI provider.
   */
  export interface AiProviderTestConnectionEvent extends HookEventBase<AiProviderTestConnectionEventBaseType1, AiProviderBaseEventPayload> {
  }

  /**
   * Carries AI provider calculate input tokens data supplied when the event is dispatched.
   */
  export interface AiProviderCalculateInputTokensEventPayload extends AiProviderBaseEventPayload {
    /**
     * Contains conversation turns available at this hook stage.
     */
    chatHistory: PromptTurn[];
    /**
     * Lists the tools currently available for model invocation.
     */
    availableTools?: JsonObject[];
  }

  /**
   * Carries an input-token-count request dispatched to an AI provider.
   */
  export interface AiProviderCalculateInputTokensEvent extends HookEventBase<AiProviderCalculateInputTokensEventBaseType1, AiProviderCalculateInputTokensEventPayload> {
  }

  /**
   * Describes one model exposed by a registered AI provider.
   */
  export interface AiProviderModelOption extends JsonObject {
    /**
     * Identifies this AI provider model option within its owning package.
     */
    id: string;
    /**
     * Provides the stable or user-facing name of this AI provider model option.
     */
    name: string;
    /**
     * The model's input context window in tokens, when the vendor's list says it.
     */
    contextTokens?: number;
    /**
     * The model's output limit in tokens, when the vendor's list says it.
     */
    outputTokens?: number;
    /**
     * Whether the model reads images, audio or video itself and calls tools.
     */
    capabilities?: AiProviderModelCapabilities;
    /**
     * Effort levels the model takes, weakest first; `none` when it takes no reasoning.
     */
    efforts?: string[];
    /**
     * Whether reasoning can be turned off, when the list says it can be.
     */
    canDisableThinking?: boolean;
    /**
     * The multiple of the plan's credits a request costs; 0 for a model the plan serves free.
     */
    creditRate?: number;
  }

  /**
   * What a model does itself, as the vendor's list says.
   */
  export interface AiProviderModelCapabilities extends JsonObject {
    imageInput?: boolean;
    toolCall?: boolean;
  }

  /**
   * Reports input, output, and cached token usage for a provider response.
   */
  export interface AiProviderUsage extends JsonObject {
    /**
     * Reports the number of input tokens consumed.
     */
    input?: number;
    /**
     * Reports the number of cached input tokens consumed.
     */
    cachedInput?: number;
    /**
     * Reports the number of output tokens generated.
     */
    output?: number;
  }

  /**
   * Returns models available from a registered AI provider.
   */
  export interface AiProviderListModelsResult extends JsonObject {
    /**
     * Lists models discovered from the provider.
     */
    models: AiProviderModelOption[];
  }

  /**
   * Returns generated text and token usage from an AI provider.
   */
  export interface AiProviderSendMessageResult extends JsonObject {
    /**
     * Contains text produced, replaced, or inspected by this operation.
     */
    text: string;
    /**
     * Reports token consumption for the generated response.
     */
    usage?: AiProviderUsage;
  }

  /**
   * Reports whether an AI provider connection test succeeded.
   */
  export interface AiProviderTestConnectionResult extends JsonObject {
    /**
     * Reports whether the operation completed successfully.
     */
    success: boolean;
    /**
     * Provides the provider's connection-test status message.
     */
    message?: string;
    /**
     * Provides an error message when the operation fails.
     */
    error?: string;
  }

  /**
   * Reports the input-token count calculated by an AI provider.
   */
  export interface AiProviderCalculateInputTokensResult extends JsonObject {
    /**
     * Reports the calculated number of input tokens.
     */
    tokens: number;
  }

  /**
   * Allows model listing to complete immediately or asynchronously.
   */
  export type AiProviderListModelsReturn = AiProviderListModelsResult | Promise<AiProviderListModelsResult>;

  /**
   * Allows message generation to complete immediately or asynchronously.
   */
  export type AiProviderSendMessageReturn = AiProviderSendMessageResult | Promise<AiProviderSendMessageResult>;

  /**
   * Allows a provider connection test to complete immediately or asynchronously.
   */
  export type AiProviderTestConnectionReturn = AiProviderTestConnectionResult | Promise<AiProviderTestConnectionResult>;

  /**
   * Allows input-token calculation to complete immediately or asynchronously.
   */
  export type AiProviderCalculateInputTokensReturn = AiProviderCalculateInputTokensResult | Promise<AiProviderCalculateInputTokensResult>;

  /**
   * Callback that lists models exposed by an AI provider.
   */
  export type AiProviderListModelsHandler = (arg0: AiProviderListModelsEvent) => AiProviderListModelsReturn;

  /**
   * Callback that generates a response through an AI provider.
   */
  export type AiProviderSendMessageHandler = (arg0: AiProviderSendMessageEvent) => AiProviderSendMessageReturn;

  /**
   * Callback that verifies connectivity to an AI provider.
   */
  export type AiProviderTestConnectionHandler = (arg0: AiProviderTestConnectionEvent) => AiProviderTestConnectionReturn;

  /**
   * Callback that calculates token usage for an AI provider input.
   */
  export type AiProviderCalculateInputTokensHandler = (arg0: AiProviderCalculateInputTokensEvent) => AiProviderCalculateInputTokensReturn;

  /**
   * The signed-in facts every usage and check-in hook receives beside the access token.
   */
  export interface AiProviderAuthContext extends JsonObject {
    authMethodId: string;
    accountLabel?: string;
    /**
     * The opaque object the plugin stored at sign-in (`pluginData`), if any.
     */
    pluginData?: JsonObject;
  }

  export interface AiProviderUsageEventPayload {
    providerId: string;
    authMethodId: string;
    endpoint: string;
    /**
     * `apiKey` carries the access token (or the profile's API key).
     */
    config?: AiProviderConfig;
    auth?: AiProviderAuthContext;
  }

  export interface AiProviderUsageEvent {
    event: string;
    eventName: string;
    eventPayload: AiProviderUsageEventPayload;
  }

  export interface AiProviderCheckinEvent {
    event: string;
    eventName: string;
    eventPayload: AiProviderUsageEventPayload;
  }

  /**
   * One cyclical quota window or ledger limit, as the Usage & Quota page shows it.
   */
  export interface AiProviderQuotaWindow extends JsonObject {
    name?: string;
    kind?: AiProviderQuotaWindowKind;
    display?: string;
    used?: number;
    remaining?: number;
    limit?: number;
    usedPercent?: number;
    unlimited?: boolean;
    resetsAtMs?: number;
    resetSecs?: number;
    spanLabel?: string;
    model?: string;
    unit?: string;
    /**
     * Using the window up doesn't stop the account: credits held apart from the plan
     * (a vendor's extra credits, on-demand spending past the allowance).
     */
    aside?: boolean;
    /**
     * Epoch milliseconds when the soonest credits left in the window are lost, apart
     * from its reset (packages that end on their own day).
     */
    runsOutAtMs?: number;
    /**
     * How many, in `unit`, are lost then.
     */
    runsOut?: number;
    /**
     * What is left, in `unit`, of a wallet with no total to take a share of (a prepaid
     * balance). Sent without `used`, the window is a text row saying what is left.
     */
    balance?: number;
  }

  /**
   * Identifies the rolling reset cadence of one quota window.
   */
  export type AiProviderQuotaWindowKind = "HOUR_5" | "DAY_1" | "DAY_7" | "MONTH" | "BALANCE" | "TOTAL" | "CUSTOM";

  /**
   * Normalized currency or credit balance fields of a pay-as-you-go account.
   */
  export interface AiProviderQuotaBalance extends JsonObject {
    currency?: string;
    totalBalance?: number;
    cashBalance?: number;
    grantedBalance?: number;
    usedAmount?: number;
    dailyUsed?: number;
    monthlyUsed?: number;
    isAvailable?: boolean;
    isFreeTier?: boolean;
  }

  /**
   * Classifies how the account's allowance is billed.
   */
  export type AiProviderAccountKind = "BALANCE" | "SUBSCRIPTION" | "LOCAL_COMPUTE" | "UNSUPPORTED";

  /**
   * Reports the latest allowance probe status.
   */
  export type AiProviderQuotaStatus = "ok" | "unauthorized" | "unsupported" | "error";

  /**
   * The allowance a `usage` hook reports for one account.
   */
  export interface AiProviderUsageResult extends JsonObject {
    accountKind?: AiProviderAccountKind;
    status?: AiProviderQuotaStatus;
    plan?: string;
    accountLabel?: string;
    balance?: AiProviderQuotaBalance;
    windows?: AiProviderQuotaWindow[];
    consoleUrl?: string;
    error?: string;
  }

  /**
   * What came of a vendor daily check-in (签到).
   */
  export type AiProviderCheckinOutcome = "claimed" | "done" | "ineligible" | "inactive" | "captcha" | "failed" | "own_app";

  export interface AiProviderCheckinResult extends JsonObject {
    outcome: AiProviderCheckinOutcome;
    credit?: number;
    streak?: number;
    message?: string;
    /**
     * Epoch milliseconds after which the host asks again, even on the same vendor day.
     */
    until?: number;
  }

  export type AiProviderUsageReturn = AiProviderUsageResult | Promise<AiProviderUsageResult>;

  export type AiProviderCheckinReturn = AiProviderCheckinResult | Promise<AiProviderCheckinResult>;

  export type AiProviderUsageHandler = (arg0: AiProviderUsageEvent) => AiProviderUsageReturn;

  export type AiProviderCheckinHandler = (arg0: AiProviderCheckinEvent) => AiProviderCheckinReturn;

  /**
   * Describes one selectable API endpoint for an AI provider.
   */
  export interface AiProviderEndpointOption {
    endpoint: string;
    label: string;
  }

  /**
   * Carries shared identity and endpoint data for a provider auth event.
   */
  export interface AiProviderAuthBasePayload extends JsonObject {
    providerId: string;
    authMethodId: string;
    endpoint: string;
  }

  /**
   * Carries the private state and authorization code used to complete an auth flow.
   */
  export interface AiProviderAuthCompletePayload extends JsonObject {
    providerId: string;
    authMethodId: string;
    endpoint: string;
    state?: string;
    code: string | null;
  }

  /**
   * Carries the refresh token supplied to a provider auth refresh hook.
   */
  export interface AiProviderAuthRefreshPayload extends JsonObject {
    providerId: string;
    authMethodId: string;
    endpoint: string;
    refreshToken: string;
    /**
     * The stored account facts, so a refresh keeps the same `pluginData`.
     */
    auth?: AiProviderAuthContext;
  }

  /**
   * Wraps an auth hook payload in the provider auth event shape.
   */
  export interface AiProviderAuthHookEvent<TPayload> {
    event: string;
    eventName: string;
    eventPayload: TPayload;
  }

  /**
   * Returns the URL and optional user guidance for the start phase of an auth flow.
   */
  export interface AiProviderAuthStartResult extends JsonObject {
    url: string;
    instructions?: string;
    userCode?: string;
    state?: string;
    expiresInSeconds?: number;
    intervalSeconds?: number;
  }

  /**
   * Identifies the pending state of a provider auth completion.
   */
  export type AiProviderAuthPendingStatus = "pending";

  /**
   * Identifies the authorized state of a provider auth completion.
   */
  export type AiProviderAuthAuthorizedStatus = "authorized";

  /**
   * Returns authorized credentials and optional account details.
   */
  export interface AiProviderAuthAuthorizedResult extends JsonObject {
    status: AiProviderAuthAuthorizedStatus;
    accessToken: string;
    refreshToken?: string;
    expiresAtMillis?: number;
    accountLabel?: string;
    /**
     * Opaque account facts the host keeps with the credential and hands back to the
     * provider's hooks as `auth.pluginData` (a vendor user id, a tenant domain).
     */
    pluginData?: JsonObject;
  }

  /**
   * Indicates that an auth flow is still waiting for user action.
   */
  export interface AiProviderAuthPendingResult extends JsonObject {
    status: AiProviderAuthPendingStatus;
  }

  /**
   * Returns either a pending flow or completed provider authorization.
   */
  export type AiProviderAuthCompleteResult = AiProviderAuthPendingResult | AiProviderAuthAuthorizedResult;

  /**
   * Allows auth start to complete immediately or asynchronously.
   */
  export type AiProviderAuthStartReturn = AiProviderAuthStartResult | Promise<AiProviderAuthStartResult>;

  /**
   * Allows auth completion to complete immediately or asynchronously.
   */
  export type AiProviderAuthCompleteReturn = AiProviderAuthCompleteResult | Promise<AiProviderAuthCompleteResult>;

  /**
   * Allows auth refresh to complete immediately or asynchronously.
   */
  export type AiProviderAuthRefreshReturn = AiProviderAuthAuthorizedResult | Promise<AiProviderAuthAuthorizedResult>;

  export type AiProviderAuthStartHandler = (arg0: AiProviderAuthHookEvent<AiProviderAuthBasePayload>) => AiProviderAuthStartReturn;

  export type AiProviderAuthCompleteHandler = (arg0: AiProviderAuthHookEvent<AiProviderAuthCompletePayload>) => AiProviderAuthCompleteReturn;

  export type AiProviderAuthRefreshHandler = (arg0: AiProviderAuthHookEvent<AiProviderAuthRefreshPayload>) => AiProviderAuthRefreshReturn;

  export interface AiProviderAuthStartRegistration {
    function: AiProviderAuthStartHandler;
  }

  export interface AiProviderAuthCompleteRegistration {
    function: AiProviderAuthCompleteHandler;
  }

  export interface AiProviderAuthRefreshRegistration {
    function: AiProviderAuthRefreshHandler;
  }

  /**
   * Describes one provider auth method and its optional lifecycle callbacks.
   */
  export interface AiProviderAuthMethodRegistration {
    id: string;
    kind: AiProviderAuthKind;
    label: string;
    labels?: Record<string, string>;
    start?: AiProviderAuthStartRegistration;
    complete?: AiProviderAuthCompleteRegistration;
    refresh?: AiProviderAuthRefreshRegistration;
  }

  /**
   * Collects settings and callbacks used to register AI provider handler.
   */
  export interface AiProviderHandlerRegistration {
    /**
     * Provides the callback invoked for this AI provider handler registration.
     */
    function: AiProviderHandlerRegistrationFunction;
  }

  /**
   * Describes a Compose DSL screen contributed to the toolbox UI.
   */
  export interface ToolboxUiModuleRegistration {
    /**
     * Uniquely identifies this toolbox UI module registration within the package.
     */
    id: string;
    /**
     * Identifies the runtime that owns or emitted this value.
     */
    runtime?: string;
    /**
     * Contains the Compose DSL screen rendered by the host.
     */
    screen: ComposeDslScreen;
    /**
     * Supplies initial parameters to the Compose DSL screen.
     */
    params?: ToolParams;
    /**
     * Provides primary text displayed by the host UI.
     */
    title?: LocalizedText;
    /**
     * Controls whether the host retains the UI instance between visits.
     */
    keepAlive?: boolean;
  }

  /**
   * Describes a routable Compose DSL screen contributed by a plugin.
   */
  export interface UiRouteRegistration {
    /**
     * Uniquely identifies this UI route registration within the package.
     */
    id: string;
    /**
     * Provides the path used to open this UI contribution.
     */
    route?: string;
    /**
     * Identifies the route opened by this contribution.
     */
    routeId?: string;
    /**
     * Identifies the runtime that owns or emitted this value.
     */
    runtime?: string;
    /**
     * Contains the Compose DSL screen rendered by the host.
     */
    screen: ComposeDslScreen;
    /**
     * Supplies initial parameters to the Compose DSL screen.
     */
    params?: ToolParams;
    /**
     * Provides primary text displayed by the host UI.
     */
    title?: LocalizedText;
    /**
     * Controls whether the host retains the UI instance between visits.
     */
    keepAlive?: boolean;
  }

  /**
   * Combines shared dispatch metadata with one manifest extension payload.
   */
  export interface ManifestExtensionHookEvent extends HookEventBase<HookEventNameVariant20, ManifestExtensionEventPayload> {
  }

  /**
   * Identifies a host-owned chat composer extension location.
   */
  export type ChatComposerSlotName = "above_input";

  /**
   * Describes a Compose DSL screen contributed to a chat composer slot.
   */
  export interface ChatComposerSlotRegistration {
    /**
     * Uniquely identifies this slot contribution within the package.
     */
    id: string;
    /**
     * Selects the host-owned location that renders this contribution.
     */
    slot: ChatComposerSlotName;
    /**
     * Contains the Compose DSL screen rendered by the host.
     */
    screen: ComposeDslScreen;
    /**
     * Controls relative placement among contributions to the same slot.
     */
    order?: number;
    /**
     * Controls whether the host retains the screen while its chat remains open.
     */
    keepAlive?: boolean;
  }

  /**
   * Enumerates supported navigation surface values.
   */
  export type NavigationSurface = "toolbox" | "main_sidebar_plugins" | "app_bar" | "system_assistant" | "chat_attachments" | "chat_sidebar_tabs" | "chat_input_menu" | "chat_input_menu_sections" | "chat_message_after" | "workspace" | "workspace_file" | "workspace_home";

  /**
   * Describes a plugin action exposed through a host navigation surface.
   */
  export interface NavigationEntryRegistration {
    /**
     * Uniquely identifies this navigation entry registration within the package.
     */
    id: string;
    /**
     * Provides this package's registered UI route; required for attachment and embedded UI surfaces.
     * Embedded surfaces require one owned Compose DSL route registered before the navigation entry.
     */
    route?: string;
    /**
     * Carries opaque plugin-owned route input without host domain interpretation.
     */
    params?: JsonValue;
    /**
     * Selects the host navigation surface containing this entry.
     */
    surface: NavigationSurface;
    /**
     * Supplies navigation callbacks on other surfaces; attachment and embedded UI surfaces require routes instead.
     */
    action?: NavigationEntryActionHookHandler;
    /**
     * Provides primary text displayed by the host UI.
     */
    title?: LocalizedText;
    /**
     * Provides the icon name displayed by the host UI.
     */
    icon?: string;
    /**
     * Controls relative placement in the host UI.
     */
    order?: number;
  }

  /**
   * Describes a plugin widget shown on the desktop surface.
   */
  export interface DesktopWidgetRegistration {
    /**
     * Uniquely identifies this desktop widget registration within the package.
     */
    id: string;
    /**
     * Provides the path used to open this UI contribution.
     */
    route?: string;
    /**
     * Identifies the route opened by this contribution.
     */
    routeId?: string;
    /**
     * Supplies the callback used to render a desktop widget.
     */
    render?: string;
    /**
     * Identifies the route used to render a desktop widget.
     */
    renderRouteId?: string;
    /**
     * Provides primary text displayed by the host UI.
     */
    title?: LocalizedText;
    /**
     * Provides secondary text displayed with a desktop widget.
     */
    subtitle?: LocalizedText;
    /**
     * Provides explanatory text for users or model-facing metadata.
     */
    description?: LocalizedText;
    /**
     * Provides the icon name displayed by the host UI.
     */
    icon?: string;
    /**
     * Controls relative placement in the host UI.
     */
    order?: number;
  }

  /**
   * Binds an application lifecycle event to a durable plugin callback.
   * Application foreground/background describe the main UI, across all platforms:
   * minimized/hidden desktop windows, background mobile scenes and hidden Web tabs
   * are background. Focus loss, occlusion and plugin windows never change this state.
   * New registrations receive application creation and the latest known foreground
   * or background state. No raw host-event subscription or visibility query is needed.
   */
  export interface AppLifecycleHookRegistration {
    /**
     * Uniquely identifies this app lifecycle hook registration within the package.
     */
    id: string;
    /**
     * Identifies the hook event being dispatched.
     */
    event: AppLifecycleEvent;
    /**
     * Provides the callback invoked for this app lifecycle hook registration.
     */
    function: AppLifecycleHookHandler;
  }

  /**
   * Collects settings and callbacks used to register message processing plugin.
   */
  export interface MessageProcessingPluginRegistration {
    /**
     * Uniquely identifies this message processing plugin registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this message processing plugin registration.
     */
    function: MessageProcessingHookHandler;
  }

  /**
   * Collects settings and callbacks used to register XML render plugin.
   */
  export interface XmlRenderPluginRegistration {
    /**
     * Uniquely identifies this XML render plugin registration within the package.
     */
    id: string;
    /**
     * Selects the XML tag handled by this renderer.
     */
    tag: string;
    /**
     * Provides the callback invoked for this XML render plugin registration.
     */
    function: XmlRenderHookHandler;
  }

  /**
   * Collects settings and callbacks used to register input menu toggle plugin.
   */
  export interface InputMenuTogglePluginRegistration {
    /**
     * Uniquely identifies this input menu toggle plugin registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this input menu toggle plugin registration.
     */
    function: InputMenuToggleHookHandler;
  }

  /**
   * Configures and identifies a chat input hook registration.
   */
  export interface ChatInputHookRegistration {
    /**
     * Uniquely identifies this chat input hook registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this chat input hook registration.
     */
    function: ChatInputHookHandler;
  }

  /**
   * Configures and identifies a chat view hook registration.
   */
  export interface ChatViewHookRegistration {
    /**
     * Uniquely identifies this chat view hook registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this chat view hook registration.
     */
    function: HookHandler<ChatViewHookEvent>;
  }

  /**
   * Configures and identifies a chat message persistence hook registration.
   */
  export interface ChatMessageHookRegistration {
    /**
     * Uniquely identifies this chat message hook registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this chat message hook registration.
     */
    function: ChatMessageHookHandler;
  }

  /**
   * Describes the dialog surface registered by a chat message context-menu item.
   * @since ToolPkg API 2.0.0
   */
  export interface ChatMessageMenuDialogRegistration {
    /**
     * Identifies the Compose DSL screen resource rendered in the dialog.
     */
    screen: string;
    /**
     * Provides the dialog title.
     */
    title: LocalizedText;
  }

  /**
   * Adds an item to the chat message long-press menu.
   * @since ToolPkg API 2.0.0
   */
  export interface ChatMessageMenuItemRegistration {
    /**
     * Uniquely identifies this context-menu item registration within the package.
     */
    id: string;
    /**
     * Provides primary text displayed by the host UI.
     */
    title: LocalizedText;
    /**
     * Provides the icon name displayed by the host UI.
     */
    icon?: string;
    /**
     * Controls relative placement in the host menu.
     */
    order?: number;
    /**
     * Limits this item to selected message senders.
     */
    senders?: ChatMessageSender[];
    /**
     * Provides the callback invoked when this item is selected.
     */
    function: ChatMessageMenuItemHandler;
    /**
     * Configures a Compose DSL dialog surface opened from this item.
     */
    dialog?: ChatMessageMenuDialogRegistration;
  }

  /**
   * Registers chat runtime state notifications.
   * @since ToolPkg API 2.0.0
   */
  export interface ChatRuntimeHookRegistration {
    /**
     * Uniquely identifies this chat runtime hook registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked when the chat runtime state changes.
     */
    function: ChatRuntimeHookHandler;
  }

  /**
   * Identifies a supported host event timer source.
   */
  export type HostEventTimerSource = "timer";

  /**
   * Identifies a supported host event interval source.
   */
  export type HostEventIntervalSource = "interval";

  /**
   * Identifies a supported host event broadcast source.
   */
  export type HostEventBroadcastSource = "broadcast";

  /**
   * Identifies a supported host event source.
   */
  export type HostEventSource = "timer" | "interval" | "broadcast";

  /**
   * Names the hook event used for host-originated runtime events.
   */
  export type HostEventName = "host_event";

  /**
   * Enumerates supported broadcast platform values.
   */
  export type BroadcastPlatform = "android" | "windows" | "linux" | "macos" | "ios" | "ohos" | "web";

  /**
   * Identifies a supported broadcast topic.
   */
  export type BroadcastTopic = "app.lifecycle.resumed" | "app.lifecycle.inactive" | "app.lifecycle.paused" | "app.lifecycle.detached" | "app.lifecycle.hidden" | "system.boot.completed" | "system.power.connected" | "system.power.disconnected" | "system.power.sleep" | "system.power.wake" | "system.battery.low" | "system.battery.okay" | "system.screen.on" | "system.screen.off" | "system.user.present" | "system.time.tick" | "system.date.changed" | "system.timezone.changed" | "system.airplane_mode.changed" | "system.headset.plug" | "system.session.lock" | "system.session.unlock" | "system.network.changed" | "bluetooth.device.found" | "bluetooth.device.name_changed" | "bluetooth.device.connected" | "bluetooth.device.disconnected" | "bluetooth.device.bond_state_changed" | "bluetooth.adapter.connection_state_changed" | "bluetooth.adapter.powered_changed";

  /**
   * Names one normalized application lifecycle state.
   */
  export type BroadcastLifecycleState = "resumed" | "inactive" | "paused" | "detached" | "hidden";

  /**
   * Carries one application lifecycle transition on every supported host platform.
   */
  export interface BroadcastLifecycleData {
    /**
     * Identifies the normalized lifecycle state.
     */
    state: BroadcastLifecycleState;
  }

  /**
   * Reports that host startup completed.
   */
  export interface BroadcastBootData {
    /**
     * Confirms that the host completed its boot sequence.
     */
    bootCompleted: boolean;
  }

  /**
   * Names a normalized source supplying host power.
   */
  export type BroadcastPowerSource = "ac" | "usb" | "wireless" | "battery" | "unknown";

  /**
   * Carries a normalized external-power connection change.
   */
  export interface BroadcastPowerConnectionData {
    /**
     * Reports whether the host is connected to external power.
     */
    connected: boolean;
    /**
     * Identifies the normalized power source when the platform reports it.
     */
    source?: BroadcastPowerSource;
    /**
     * Reports the battery percentage when the platform reports it.
     */
    batteryLevel?: number;
  }

  /**
   * Reports whether a power-state event is entering sleep or waking.
   */
  export interface BroadcastPowerSleepData {
    /**
     * Reports whether the host is entering a suspended state.
     */
    sleeping: boolean;
  }

  /**
   * Carries a normalized battery threshold change.
   */
  export interface BroadcastBatteryData {
    /**
     * Reports whether the battery is currently below the host low threshold.
     */
    low: boolean;
    /**
     * Reports the battery percentage when the platform reports it.
     */
    level?: number;
    /**
     * Reports whether the battery is charging when the platform reports it.
     */
    charging?: boolean;
  }

  /**
   * Carries a normalized display power change.
   */
  export interface BroadcastScreenData {
    /**
     * Reports whether the primary display is on.
     */
    screenOn: boolean;
  }

  /**
   * Carries a normalized user presence change.
   */
  export interface BroadcastUserPresenceData {
    /**
     * Reports whether the host considers its user present and unlocked.
     */
    present: boolean;
  }

  /**
   * Carries a normalized clock, date, or timezone change.
   */
  export interface BroadcastTimeData {
    /**
     * Records the platform timestamp at which the change was observed.
     */
    timestampMillis: number;
    /**
     * Identifies the active timezone when the platform reports it.
     */
    timezone?: string;
  }

  /**
   * Carries a normalized airplane-mode change.
   */
  export interface BroadcastAirplaneModeData {
    /**
     * Reports whether airplane mode is enabled.
     */
    enabled: boolean;
  }

  /**
   * Carries a normalized wired or wireless headset connection change.
   */
  export interface BroadcastHeadsetData {
    /**
     * Reports whether a headset is connected.
     */
    connected: boolean;
    /**
     * Provides the headset name when the platform reports it.
     */
    deviceName?: string;
    /**
     * Reports microphone availability when the platform reports it.
     */
    hasMicrophone?: boolean;
  }

  /**
   * Carries a normalized desktop session lock change.
   */
  export interface BroadcastSessionData {
    /**
     * Reports whether the active user session is locked.
     */
    locked: boolean;
  }

  /**
   * Names the normalized active network transport.
   */
  export type BroadcastNetworkType = "wifi" | "cellular" | "ethernet" | "vpn" | "other" | "none";

  /**
   * Carries a normalized network connectivity change.
   */
  export interface BroadcastNetworkChangedData {
    /**
     * Reports whether the host has an active network.
     */
    connected: boolean;
    /**
     * Identifies the normalized active network transport.
     */
    networkType: BroadcastNetworkType;
    /**
     * Reports whether the active network is metered when known.
     */
    metered?: boolean;
    /**
     * Identifies the changed interface when the platform reports it.
     */
    interfaceName?: string;
  }

  /**
   * Carries a normalized Bluetooth device change.
   */
  export interface BroadcastBluetoothDeviceData {
    /**
     * Identifies the Bluetooth device address when available.
     */
    deviceAddress?: string;
    /**
     * Provides the Bluetooth device name when available.
     */
    deviceName?: string;
    /**
     * Reports the connection state when the topic describes or includes it.
     */
    connected?: boolean;
    /**
     * Reports the bond state when the topic describes or includes it.
     */
    bonded?: boolean;
    /**
     * Reports received signal strength when the platform provides it.
     */
    rssi?: number;
  }

  /**
   * Carries a normalized Bluetooth adapter change.
   */
  export interface BroadcastAdapterData {
    /**
     * Reports whether the Bluetooth adapter is powered when known.
     */
    powered?: boolean;
    /**
     * Reports whether the adapter has an active device connection when known.
     */
    connected?: boolean;
  }

  /**
   * Resolves a broadcast topic to the data shape delivered for that topic.
   */
  export type BroadcastDataForTopic<TTopic> = BroadcastDataTypeMap[TTopic & keyof BroadcastDataTypeMap];

  /**
   * Carries runtime data for a host event broadcast event.
   */
  export type HostEventBroadcastPayload<TTopic> = HostEventBroadcastPayloadWithData<TTopic>;

  /**
   * Configures when a host event timer event is emitted.
   */
  export interface HostEventTimerTrigger<TPayload = JsonObject> {
    /**
     * Identifies the concrete kind of trigger or prompt value.
     */
    kind: HostEventTimerSource;
    /**
     * Sets the delay before a timer fires, in milliseconds.
     */
    delayMs: number;
    /**
     * Contains data delivered when the trigger fires.
     */
    payload?: TPayload;
  }

  /**
   * Configures when a host event interval event is emitted.
   */
  export interface HostEventIntervalTrigger<TPayload = JsonObject> {
    /**
     * Identifies the concrete kind of trigger or prompt value.
     */
    kind: HostEventIntervalSource;
    /**
     * Sets or reports the interval duration in milliseconds.
     */
    intervalMs: number;
    /**
     * Contains data delivered when the trigger fires.
     */
    payload?: TPayload;
  }

  /**
   * Configures when a host event broadcast event is emitted.
   */
  export type HostEventBroadcastTrigger<TTopic = BroadcastTopic> = HostEventBroadcastTriggerVariant1<TTopic> | HostEventBroadcastTriggerVariant2<TTopic>;

  /**
   * Contains a timer, interval, or broadcast trigger configuration.
   */
  export type HostEventTrigger = HostEventTimerTrigger | HostEventIntervalTrigger | HostEventBroadcastTrigger;

  /**
   * Resolves a host event source to its matching trigger configuration.
   */
  export type HostEventTriggerForSource<TSource> = HostEventTriggerTypeMap[TSource & keyof HostEventTriggerTypeMap];

  /**
   * Carries runtime data for a host event timer event.
   */
  export interface HostEventTimerPayload<TPayload> {
    /**
     * Identifies the registered hook that received the event.
     */
    hookId: string;
    /**
     * Identifies where this value originated.
     */
    source: HostEventTimerSource;
    /**
     * Contains the configuration that scheduled or subscribed to the event.
     */
    trigger: HostEventTimerTrigger<TPayload>;
    /**
     * Contains data delivered when the trigger fires.
     */
    payload?: TPayload;
    /**
     * Records when the host scheduled the event, in epoch milliseconds.
     */
    scheduledAtMillis: number;
    /**
     * Records when the platform delivered the timer event, in epoch milliseconds.
     */
    firedAtMillis: number;
    /**
     * Sets the delay before a timer fires, in milliseconds.
     */
    delayMs?: number;
    /**
     * Sets or reports the interval duration in milliseconds.
     */
    intervalMs?: number;
  }

  /**
   * Carries runtime data for a host event interval event.
   */
  export interface HostEventIntervalPayload<TPayload> {
    /**
     * Identifies the registered hook that received the event.
     */
    hookId: string;
    /**
     * Identifies where this value originated.
     */
    source: HostEventIntervalSource;
    /**
     * Contains the configuration that scheduled or subscribed to the event.
     */
    trigger: HostEventIntervalTrigger<TPayload>;
    /**
     * Contains data delivered when the trigger fires.
     */
    payload?: TPayload;
    /**
     * Records when the host scheduled the event, in epoch milliseconds.
     */
    scheduledAtMillis: number;
    /**
     * Records when the platform delivered the interval event, in epoch milliseconds.
     */
    firedAtMillis: number;
    /**
     * Sets or reports the interval duration in milliseconds.
     */
    intervalMs: number;
  }

  /**
   * Resolves a host event source to the payload delivered by that source.
   */
  export type HostEventPayloadForSource<TSource> = HostEventPayloadTypeMap[TSource & keyof HostEventPayloadTypeMap];

  /**
   * Configures and identifies a host event timer hook registration.
   */
  export interface HostEventTimerHookRegistration<TPayload = JsonObject> {
    /**
     * Uniquely identifies this host event timer hook registration within the package.
     */
    id: string;
    /**
     * Identifies where this value originated.
     */
    source: HostEventTimerSource;
    /**
     * Contains the configuration that scheduled or subscribed to the event.
     */
    trigger: HostEventTimerTrigger<TPayload>;
    /**
     * Provides the callback invoked for this host event timer hook registration.
     */
    function: HostEventTimerHookHandler<TPayload>;
    /**
     * Enables d for provider requests.
     */
    enabled?: boolean;
  }

  /**
   * Configures and identifies a host event interval hook registration.
   */
  export interface HostEventIntervalHookRegistration<TPayload = JsonObject> {
    /**
     * Uniquely identifies this host event interval hook registration within the package.
     */
    id: string;
    /**
     * Identifies where this value originated.
     */
    source: HostEventIntervalSource;
    /**
     * Contains the configuration that scheduled or subscribed to the event.
     */
    trigger: HostEventIntervalTrigger<TPayload>;
    /**
     * Provides the callback invoked for this host event interval hook registration.
     */
    function: HostEventIntervalHookHandler<TPayload>;
    /**
     * Enables d for provider requests.
     */
    enabled?: boolean;
  }

  /**
   * Configures and identifies a host event broadcast hook registration.
   */
  export interface HostEventBroadcastHookRegistration<TTopic = BroadcastTopic> {
    /**
     * Uniquely identifies this host event broadcast hook registration within the package.
     */
    id: string;
    /**
     * Identifies where this value originated.
     */
    source: HostEventBroadcastSource;
    /**
     * Contains the configuration that scheduled or subscribed to the event.
     */
    trigger: HostEventBroadcastTrigger<TTopic>;
    /**
     * Provides the callback invoked for this host event broadcast hook registration.
     */
    function: HostEventBroadcastHookHandler<TTopic>;
    /**
     * Enables d for provider requests.
     */
    enabled?: boolean;
  }

  /**
   * Contains a timer, interval, or broadcast hook registration.
   */
  export type HostEventHookRegistration = HostEventTimerHookRegistration | HostEventIntervalHookRegistration | HostEventBroadcastHookRegistration;

  /**
   * Combines shared dispatch metadata with the typed payload for a host event hook.
   */
  export interface HostEventHookEvent<TSource> extends HookEventBase<HostEventName, HostEventHookEventPayload<TSource>> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a host event timer hook.
   */
  export interface HostEventTimerHookEvent<TPayload> extends HookEventBase<HostEventName, HostEventTimerHookEventPayload<TPayload>> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a host event interval hook.
   */
  export interface HostEventIntervalHookEvent<TPayload> extends HookEventBase<HostEventName, HostEventIntervalHookEventPayload<TPayload>> {
  }

  /**
   * Combines shared dispatch metadata with the typed payload for a host event broadcast hook.
   */
  export interface HostEventBroadcastHookEvent<TTopic> extends HookEventBase<HostEventName, HostEventBroadcastHookEventPayload<TTopic>> {
  }

  /**
   * Carries source, trigger, and runtime data delivered to a host event hook.
   */
  export interface HostEventHookEventPayload<TSource> {
    /**
     * Identifies the timer, interval, or broadcast source that fired.
     */
    eventSource: TSource;
    /**
     * Identifies the registered hook that received the event.
     */
    hookId: string;
    /**
     * Contains the configuration that scheduled or subscribed to the event.
     */
    trigger: HostEventTriggerForSource<TSource>;
    /**
     * Contains data delivered when the trigger fires.
     */
    payload: HostEventPayloadForSource<TSource>;
  }

  /**
   * Carries source, trigger, and runtime data delivered to a host event timer hook.
   */
  export interface HostEventTimerHookEventPayload<TPayload> {
    /**
     * Identifies the timer, interval, or broadcast source that fired.
     */
    eventSource: HostEventTimerSource;
    /**
     * Identifies the registered hook that received the event.
     */
    hookId: string;
    /**
     * Contains the configuration that scheduled or subscribed to the event.
     */
    trigger: HostEventTimerTrigger<TPayload>;
    /**
     * Contains data delivered when the trigger fires.
     */
    payload: HostEventTimerPayload<TPayload>;
  }

  /**
   * Carries source, trigger, and runtime data delivered to a host event interval hook.
   */
  export interface HostEventIntervalHookEventPayload<TPayload> {
    /**
     * Identifies the timer, interval, or broadcast source that fired.
     */
    eventSource: HostEventIntervalSource;
    /**
     * Identifies the registered hook that received the event.
     */
    hookId: string;
    /**
     * Contains the configuration that scheduled or subscribed to the event.
     */
    trigger: HostEventIntervalTrigger<TPayload>;
    /**
     * Contains data delivered when the trigger fires.
     */
    payload: HostEventIntervalPayload<TPayload>;
  }

  /**
   * Carries source, trigger, and runtime data delivered to a host event broadcast hook.
   */
  export interface HostEventBroadcastHookEventPayload<TTopic> {
    /**
     * Identifies the timer, interval, or broadcast source that fired.
     */
    eventSource: HostEventBroadcastSource;
    /**
     * Identifies the registered hook that received the event.
     */
    hookId: string;
    /**
     * Contains the configuration that scheduled or subscribed to the event.
     */
    trigger: HostEventBroadcastTrigger<TTopic>;
    /**
     * Contains data delivered when the trigger fires.
     */
    payload: HostEventBroadcastPayload<TTopic>;
  }

  /**
   * Callback invoked when a timer, interval, or broadcast host event is dispatched.
   */
  export type HostEventHookHandler<TSource> = (arg0: HostEventHookEvent<TSource>) => HookReturn;

  /**
   * Callback invoked when a host event timer event is dispatched.
   */
  export type HostEventTimerHookHandler<TPayload> = (arg0: HostEventTimerHookEvent<TPayload>) => HookReturn;

  /**
   * Callback invoked when a host event interval event is dispatched.
   */
  export type HostEventIntervalHookHandler<TPayload> = (arg0: HostEventIntervalHookEvent<TPayload>) => HookReturn;

  /**
   * Callback invoked when a host event broadcast event is dispatched.
   */
  export type HostEventBroadcastHookHandler<TTopic> = (arg0: HostEventBroadcastHookEvent<TTopic>) => HookReturn;

  /**
   * Configures and identifies a tool lifecycle hook registration.
   */
  export interface ToolLifecycleHookRegistration {
    /**
     * Uniquely identifies this tool lifecycle hook registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this tool lifecycle hook registration.
     */
    function: ToolLifecycleHookHandler;
  }

  /**
   * Configures and identifies a prompt input hook registration.
   */
  export interface PromptInputHookRegistration {
    /**
     * Uniquely identifies this prompt input hook registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this prompt input hook registration.
     */
    function: PromptInputHookHandler;
  }

  /**
   * Configures and identifies a prompt history hook registration.
   */
  export interface PromptHistoryHookRegistration {
    /**
     * Uniquely identifies this prompt history hook registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this prompt history hook registration.
     */
    function: PromptHistoryHookHandler;
  }

  /**
   * Configures and identifies a prompt estimate history hook registration.
   */
  export interface PromptEstimateHistoryHookRegistration {
    /**
     * Uniquely identifies this prompt estimate history hook registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this prompt estimate history hook registration.
     */
    function: PromptEstimateHistoryHookHandler;
  }

  /**
   * Configures and identifies a system prompt compose hook registration.
   */
  export interface SystemPromptComposeHookRegistration {
    /**
     * Uniquely identifies this system prompt compose hook registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this system prompt compose hook registration.
     */
    function: SystemPromptComposeHookHandler;
  }

  /**
   * Configures and identifies a tool prompt compose hook registration.
   */
  export interface ToolPromptComposeHookRegistration {
    /**
     * Uniquely identifies this tool prompt compose hook registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this tool prompt compose hook registration.
     */
    function: ToolPromptComposeHookHandler;
  }

  /**
   * Configures and identifies a prompt finalize hook registration.
   */
  export interface PromptFinalizeHookRegistration {
    /**
     * Uniquely identifies this prompt finalize hook registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this prompt finalize hook registration.
     */
    function: PromptFinalizeHookHandler;
  }

  /**
   * Configures and identifies a prompt estimate finalize hook registration.
   */
  export interface PromptEstimateFinalizeHookRegistration {
    /**
     * Uniquely identifies this prompt estimate finalize hook registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this prompt estimate finalize hook registration.
     */
    function: PromptEstimateFinalizeHookHandler;
  }

  /**
   * Configures and identifies a summary generate hook registration.
   */
  export interface SummaryGenerateHookRegistration {
    /**
     * Uniquely identifies this summary generate hook registration within the package.
     */
    id: string;
    /**
     * Provides the callback invoked for this summary generate hook registration.
     */
    function: SummaryGenerateHookHandler;
  }

  /**
   * Describes one declared argument of a ToolPkg slash command.
   */
  export interface CoreCommandArgDeclaration {
    /**
     * Names the argument as shown by command completion surfaces.
     */
    name: string;
    /**
     * Marks whether the command cannot run without this argument; defaults to true when omitted.
     */
    required?: boolean;
    /**
     * Lists the known literal values offered by command completion surfaces.
     */
    options?: string[];
  }

  /**
   * Describes a slash command implemented by a ToolPkg callback.
   */
  export interface CoreCommandRegistration {
    /**
     * Uniquely identifies this command registration within the package.
     */
    id: string;
    /**
     * Selects the slash command name without the leading slash.
     */
    name: string;
    /**
     * Provides the localized title shown by command discovery surfaces.
     */
    title: LocalizedText;
    /**
     * Provides the localized command description.
     */
    description: LocalizedText;
    /**
     * Documents the command usage displayed by command discovery surfaces.
     */
    usage: string;
    /**
     * Declares structured argument metadata for command completion; omitted for legacy commands.
     */
    args?: CoreCommandArgDeclaration[];
    /**
     * Provides the callback invoked when this command is executed.
     */
    function: CoreCommandHandler;
  }

  /**
   * Describes an AI provider and every callback required to operate it.
   */
  export interface AiProviderRegistration {
    /**
     * Uniquely identifies this AI provider registration within the package.
     */
    id: string;
    /**
     * Provides the user-facing name for this registration.
     */
    displayName?: string;
    /**
     * Provides localized provider names keyed by language tag.
     */
    displayNames?: Record<string, string>;
    /**
     * Groups this provider in the Core catalog.
     */
    category?: AiProviderCategory;
    /**
     * Provides explanatory text for users or model-facing metadata.
     */
    description?: string;
    /**
     * Supplies the default endpoint shown during configuration.
     */
    defaultEndpoint?: string;
    /**
     * Supplies selectable endpoint presets.
     */
    endpointOptions?: AiProviderEndpointOption[];
    /**
     * Supplies the provider's supported authorization methods.
     */
    authMethods?: AiProviderAuthMethodRegistration[];
    /**
     * Supplies the callback used to enumerate provider models.
     */
    listModels: AiProviderRegistrationListModels;
    /**
     * Supplies the callback used to generate a provider response.
     */
    sendMessage: AiProviderRegistrationSendMessage;
    /**
     * Supplies the callback used to verify provider connectivity.
     */
    testConnection: AiProviderRegistrationTestConnection;
    /**
     * Supplies the callback the Usage & Quota page reads the account's allowance through.
     */
    usage?: AiProviderRegistrationUsage;
    /**
     * Supplies the callback that presses the vendor's daily check-in (签到).
     */
    checkin?: AiProviderRegistrationCheckin;
    /**
     * Supplies the callback used to count input tokens.
     */
    calculateInputTokens: AiProviderRegistrationCalculateInputTokens;
  }

  /**
   * Runtime area that owns a ToolPkg JavaScript context.
   */
  export type RuntimeKind = "main" | "ui" | "sandbox" | "provider";

  /**
   * Identifies the scalar ABI value type used by ToolPkg WASM exports.
   */
  export type WasmValueType = "i32" | "i64" | "f32" | "f64";

  /**
   * Stores one scalar value passed into or returned from a ToolPkg WASM export.
   */
  export type WasmScalarValue = number | string | null;

  /**
   * Describes one scalar ABI argument for a ToolPkg WASM export.
   */
  export interface WasmArg {
    /**
     * Identifies the scalar ABI type.
     */
    type: WasmValueType;
    /**
     * Stores the scalar argument value.
     */
    value: WasmScalarValue;
  }

  /**
   * Metadata passed to a handler registered with {@link IpcApi.on}.
   */
  export interface IpcMeta {
    /**
     * Channel name used for this call.
     */
    channel: string;
    /**
     * Context key of the runtime that initiated the call.
     */
    callerContextKey?: string;
    /**
     * Context key of the runtime currently executing the handler.
     */
    currentContextKey?: string;
    /**
     * Runtime kind currently executing the handler.
     */
    currentRuntime?: RuntimeKind;
    /**
     * ToolPkg container package name for this call.
     */
    packageTarget?: string;
  }

  /**
   * Options used by {@link IpcApi.call} to select the target runtime.
   */
  export interface IpcCallOptions {
    /**
     * Runtime kind to call. Main is selected when no explicit target is given.
     */
    targetRuntime?: RuntimeKind;
    /**
     * Exact target context key, required for non-main runtime calls.
     */
    targetContextKey?: string;
  }

  /**
   * Registers a handler for a named manifest extension field.
   */
  export interface ManifestExtensionRegistration {
    /**
     * Identifies the manifest extension key accepted by this handler.
     */
    key: string;
    /**
     * Provides the callback invoked for matching dependent manifests.
     */
    function: ManifestExtensionHookHandler;
  }

  /**
   * Represents the IPC API exposed on a ToolPkg registry.
   */
  export interface IpcApi {
    /**
     * Registers a handler for a channel and returns a function that removes it.
     */
    on<TPayload, TResult>(channel: string, handler: (arg0: TPayload, arg1: IpcMeta) => IpcApiOnHandlerOutput<TResult>): () => void;
    /**
     * Removes a channel handler. Passing the handler checks that the same function is still registered.
     */
    off<TPayload, TResult>(channel: string, handler?: (arg0: TPayload, arg1: IpcMeta) => IpcApiOffHandlerOutput<TResult>): boolean;
    /**
     * Calls a handler in the selected runtime context and resolves with its result.
     */
    call<TPayload, TResult>(channel: string, payload?: TPayload, options?: IpcCallOptions): Promise<TResult>;
  }

  /**
   * Owns a persistent WASM instance in the current JavaScript realm.
   */
  export interface WasmInstance {
    /**
     * Calls a declared export without crossing the host bridge; i64 results use decimal strings.
     */
    call(exportName: string, args?: WasmArg[]): WasmScalarValue;
    /**
     * Returns a live byte view; obtain a fresh view after growing WASM memory.
     */
    memory(memoryName?: string): Uint8Array;
    /**
     * Copies a bounded memory range into an independent byte array.
     */
    readMemory(offset: number, length: number, memoryName?: string): Uint8Array;
    /**
     * Copies a byte batch into bounded linear memory.
     */
    writeMemory(offset: number, bytes: Uint8Array, memoryName?: string): void;
    /**
     * Releases this handle; later calls fail explicitly.
     */
    close(): void;
  }

  /**
   * Represents the WASM API exposed on a ToolPkg registry.
   */
  export interface WasmApi {
    /**
     * Reads declared module bytes for a library's own WASM loader.
     */
    read(moduleId: string): Promise<Uint8Array>;
    /**
     * Creates an independent instance using a realm-cached compiled module and optional JS imports.
     */
    open(moduleId: string, imports?: object): Promise<WasmInstance>;
    /**
     * Evicts module bytes and the default scalar instance; explicit instances remain owned by their callers.
     */
    unload(moduleId: string): void;
    /**
     * Calls a declared export on the module's persistent default instance.
     */
    call(moduleId: string, exportName: string, args?: WasmArg[]): Promise<WasmScalarValue>;
  }

  /**
   * Supplies the payload and authenticated calling package to a public API handler.
   */
  export interface PublicApiEvent<TPayload> {
    /**
     * Contains the caller's JSON request.
     */
    payload: TPayload;
    /**
     * Identifies the calling package, attached by the runtime.
     */
    callerPackage: string;
  }

  /**
   * Registers one explicitly published function implemented by this package.
   */
  export interface PublicApiRegistration<TPayload, TResult> {
    /**
     * Identifies the stable public method name.
     */
    name: string;
    /**
     * Handles a request in the provider's main runtime.
     */
    function: (arg0: PublicApiEvent<TPayload>) => Promise<TResult>;
  }

  /**
   * Bounds returned by a native accessibility provider in screen coordinates.
   */
  export interface FloatingScreenBounds {
    left: number;
    top: number;
    right: number;
    bottom: number;
  }

  /**
   * Window geometry in logical pixels, or an explicit native screen rectangle.
   */
  export interface FloatingWindowOptions {
    /**
     * Native accessibility bounds; takes precedence over logical geometry.
     * Pixels on Windows/Android, screen points on macOS, AT-SPI desktop units on X11. System scope only.
     */
    screenBounds?: FloatingScreenBounds;
    /**
     * Sets the left coordinate, when positioning is supported.
     */
    x?: number;
    /**
     * Sets the top coordinate, when positioning is supported.
     */
    y?: number;
    /**
     * Sets content width (16 through 4096 logical pixels).
     */
    width?: number;
    /**
     * Sets content height (16 through 4096 logical pixels).
     */
    height?: number;
    /**
     * Keeps the surface above ordinary application windows; defaults to true.
     */
    alwaysOnTop?: boolean;
    /**
     * Passes pointer input through the entire surface; defaults to false.
     */
    clickThrough?: boolean;
    /**
     * Allows the surface to accept keyboard focus; defaults to false.
     */
    focusable?: boolean;
    /**
     * Moves directly in the host using pointer-down screen/window anchors; defaults to false.
     */
    draggable?: boolean;
  }

  /**
   * Opens a transparent live UI surface owned by the executing plugin.
   */
  export interface FloatingWindowOpenOptions {
    /**
     * Explicitly limits this window to the application view; defaults to false.
     */
    applicationOnly?: boolean;
    /**
     * Identifies the window within this plugin; opening an existing ID fails.
     */
    id: string;
    /**
     * Selects one of this plugin's registered Compose UI routes.
     */
    route: string;
    /**
     * Supplies the UI session's initial state.
     */
    state?: object;
    /**
     * Fills the current scope: primary display for system windows, full view for application windows.
     */
    fill?: boolean;
    /**
     * Configures geometry and interaction flags.
     */
    options?: FloatingWindowOptions;
  }

  /**
   * Declares the content of one managed window; route and fill stay fixed while it exists.
   */
  export interface FloatingWindowContent {
    /**
     * Explicitly limits this window to the application view; defaults to false.
     */
    applicationOnly?: boolean;
    route: string;
    /**
     * Shallow-merges supplied JSON state into the live UI session.
     */
    state?: object;
    fill?: boolean;
    /**
     * Requests a translucent window with compositor blur inside its bounds at creation.
     */
    backgroundBlur?: boolean;
    /**
     * Applies supplied options without resetting other options or the UI session.
     */
    options?: FloatingWindowOptions;
  }

  /**
   * Reports presentation availability without requesting system authorization implicitly.
   */
  export type FloatingWindowSetResult = "shown" | "closed" | "permission_required" | "unsupported";

  /**
   * Reports the actual presentation scope and host capabilities.
   */
  export interface FloatingWindowCapabilities {
    /**
     * Reports camera support independently of system overlay support.
     */
    cameraSupported: boolean;
    /**
     * Requires an application window for camera preview on this host.
     */
    cameraRequiresApplicationWindow: boolean;
    /**
     * "system", "application", or "unsupported". Application scope stays inside Operit.
     */
    scope: string;
    systemOverlay: boolean;
    applicationOverlay: boolean;
    supported: boolean;
    permissionGranted: boolean;
    positioning: boolean;
    alwaysOnTop: boolean;
    clickThrough: boolean;
    focusable: boolean;
    /**
     * Indicates support for echo cancellation in microphone capture.
     */
    recordingEchoCancellation?: boolean;
  }

  /**
   * Describes a live window owned by the executing plugin.
   */
  export interface FloatingWindowInfo {
    id: string;
    route: string;
    visible: boolean;
    options: FloatingWindowOptions;
  }

  /**
   * Configures one bounded microphone capture in an owned window.
   */
  export interface FloatingWindowRecordingOptions {
    /**
     * Sets the capture limit in milliseconds (1000–20000, default 15000).
     */
    maxDurationMs?: number;
    /**
     * Stops after this much trailing silence (300–3000 ms) once speech is detected.
     */
    silenceMs?: number;
    /**
     * Requests echo cancellation and keeps a short lead-in before detected speech.
     */
    echoCancellation?: boolean;
  }

  /**
   * Carries a complete speech recording ready for STT.
   */
  export interface FloatingWindowRecording {
    audio: number[];
    fileName: string;
    contentType: string;
  }

  /**
   * Selects the presentation scope queried without opening a window.
   */
  export interface FloatingWindowCapabilityOptions {
    applicationOnly?: boolean;
  }

  /**
   * Describes a temporary camera selection; plugins persist files needed after app exit.
   */
  export interface FloatingWindowCameraFrame {
    /**
     * Temporary VFS path; copy to persistent storage before retaining in chat history.
     */
    path: string;
    name: string;
    mimeType: string;
    size: number;
  }

  /**
   * Controls general floating windows independently of launcher widgets.
   */
  export interface FloatingWindowApi {
    /**
     * Creates, updates and shows one window, or closes it for null content; repeated calls are safe.
     * The host serializes lifecycle changes. Unavailable hosts return an explicit status; other errors reject.
     */
    set(id: string, content: FloatingWindowContent | null): Promise<FloatingWindowSetResult>;
    /**
     * Queries capabilities without opening a window or displaying a permission prompt.
     */
    capabilities(options?: FloatingWindowCapabilityOptions): Promise<FloatingWindowCapabilities>;
    /**
     * Opens the host's overlay permission settings when required; query capabilities again afterwards.
     */
    requestPermission(): Promise<boolean>;
    /**
     * Creates a transparent live route session. IDs are local to the executing plugin.
     */
    open(options: FloatingWindowOpenOptions): Promise<FloatingWindowInfo>;
    /**
     * Applies partial window options and shallow-merges optional UI state without recreating the session.
     */
    update(id: string, options: FloatingWindowOptions, state?: object): Promise<FloatingWindowInfo>;
    /**
     * Shows an owned window without resetting its UI session.
     */
    show(id: string): Promise<FloatingWindowInfo>;
    /**
     * Hides an owned window while retaining its UI session.
     */
    hide(id: string): Promise<FloatingWindowInfo>;
    /**
     * Closes an owned window and releases its UI session and engine.
     */
    close(id: string): Promise<void>;
    /**
     * Lists only the executing plugin's live windows.
     */
    list(): Promise<FloatingWindowInfo[]>;
    /**
     * Captures WAV audio while the owned window is visible; returns null when discarded.
     */
    record(id: string, options?: FloatingWindowRecordingOptions): Promise<FloatingWindowRecording | null>;
    /**
     * Reads the normalized microphone level (0 to 1) for this owned window; zero while idle.
     */
    recordingLevel(id: string): Promise<number>;
    /**
     * Reports whether the current recording has detected speech.
     */
    recordingHasSpeech(id: string): Promise<boolean>;
    /**
     * Ends active capture and delivers its WAV to the pending record call.
     */
    finishRecording(id: string): Promise<void>;
    /**
     * Discards active capture without returning audio.
     */
    cancelRecording(id: string): Promise<void>;
    /**
     * Changes the window geometry without resetting the live UI or camera.
     */
    setFullscreen(id: string, fullscreen: boolean): Promise<void>;
    /**
     * Docks a full-display system window to the lower half without replacing its session.
     */
    setBottomHalf(id: string): Promise<void>;
    /**
     * Collapses a full-display system window into a movable bubble without ending its session.
     */
    setBubble(id: string): Promise<void>;
    /**
     * Captures a temporary file from a user-enabled camera; null while off, hidden or unsupported.
     */
    captureCameraFrame(id: string): Promise<FloatingWindowCameraFrame | null>;
  }

  /**
   * Groups runtime presentation services for plugin-owned user interfaces.
   */
  export interface UiApi {
    /**
     * Controls live floating windows independently of launcher widgets.
     */
    floatingWindows: FloatingWindowApi;
  }

  /**
   * Carries one exact argument displayed to the user before tool execution.
   */
  export interface ToolPermissionParameter {
    name: string;
    value: string;
  }

  /**
   * Identifies the tool and its public arguments awaiting approval.
   */
  export interface ToolPermissionTool {
    name: string;
    parameters: ToolPermissionParameter[];
  }

  /**
   * Identifies one pending request across every chat and approval surface.
   */
  export interface ToolPermissionRequest {
    requestId: string;
    chatId: string;
    tool: ToolPermissionTool;
    description: string;
    requestedAtMillis: number;
  }

  /**
   * Names the decisions supported by the existing runtime approval broker.
   */
  export type ToolPermissionDecision = "allow" | "deny" | "allow_session";

  /**
   * Exposes current approvals to enabled packages registering a permission hook.
   */
  export interface ToolPermissionApi {
    /**
     * Lists unresolved requests in creation order, across chats.
     */
    list(): Promise<ToolPermissionRequest[]>;
    /**
     * Resolves an existing request once, using its exact chat and request identity.
     */
    respond(chatId: string, requestId: string, result: ToolPermissionDecision): Promise<void>;
  }

  /**
   * Carries the complete pending snapshot after creation, resolution, timeout or cancellation.
   */
  export interface ToolPermissionEventPayload {
    requests: ToolPermissionRequest[];
  }

  /**
   * Names a pending approval snapshot notification.
   */
  export type ToolPermissionEventName = "requests_changed";

  /**
   * Combines dispatch metadata with pending tool approvals.
   */
  export interface ToolPermissionHookEvent extends HookEventBase<ToolPermissionEventName, ToolPermissionEventPayload> {
  }

  /**
   * Registers a trusted approval presenter and replays the current pending snapshot.
   */
  export interface ToolPermissionHookRegistration {
    id: string;
    function: (arg0: ToolPermissionHookEvent) => HookReturn;
  }

  /**
   * Provides runtime and registration services for the current ToolPkg package.
   */
  export interface Registry {
    /**
     * Observes and resolves tool approvals independently of their presentation surface.
     */
    toolPermissions: ToolPermissionApi;
    /**
     * Groups runtime presentation services for plugin-owned user interfaces.
     */
    ui: UiApi;
    /**
     * Exposes inter-context messaging for this ToolPkg registry.
     */
    ipc: IpcApi;
    /**
     * Exposes declared WASM exports for this ToolPkg registry.
     */
    wasm: WasmApi;
    /**
     * Routes an async method by Binding or Space device. Streams require a Binding.
     */
    route(options: RouteOptions): <TThis, TArgs extends unknown[], TResult>(method: (this: TThis, ...args: TArgs) => TResult, context: ClassMethodDecoratorContext<TThis, (this: TThis, ...args: TArgs) => TResult>) => (this: TThis, ...args: TArgs) => TResult;
    /**
     * Publishes an exported handler for dependent packages.
     */
    registerApi<TPayload, TResult>(definition: PublicApiRegistration<TPayload, TResult>): void;
    /**
     * Calls an explicitly published method of a declared prerequisite.
     */
    callDependency<TPayload, TResult>(packageName: string, methodName: string, payload: TPayload): Promise<TResult>;
    /**
     * Registers a Compose DSL screen in the toolbox UI.
     */
    registerToolboxUiModule(definition: ToolboxUiModuleRegistration): void;
    /**
     * Registers a routable Compose DSL screen for the current plugin.
     */
    registerUiRoute(definition: UiRouteRegistration): void;
    /**
     * Registers a Compose DSL contribution for a host-owned chat composer slot.
     */
    registerChatComposerSlot(definition: ChatComposerSlotRegistration): void;
    /**
     * Adds a plugin action to a host navigation surface.
     */
    registerNavigationEntry(definition: NavigationEntryRegistration): void;
    /**
     * Registers a plugin widget on the desktop surface.
     */
    registerDesktopWidget(definition: DesktopWidgetRegistration): void;
    /**
     * Registers a durable callback for an application or activity lifecycle event.
     * Application foreground/background use host-normalized main UI visibility,
     * independent of focus and plugin windows; activation replays the latest state.
     */
    registerAppLifecycleHook(definition: AppLifecycleHookRegistration): void;
    /**
     * Registers a callback that inspects or transforms messages.
     */
    registerMessageProcessingPlugin(definition: MessageProcessingPluginRegistration): void;
    /**
     * Registers a callback that renders a selected XML tag.
     */
    registerXmlRenderPlugin(definition: XmlRenderPluginRegistration): void;
    /**
     * Registers a callback that supplies chat input menu toggles.
     */
    registerInputMenuTogglePlugin(definition: InputMenuTogglePluginRegistration): void;
    /**
     * Registers a callback for chat input changes and submissions.
     */
    registerChatInputHook(definition: ChatInputHookRegistration): void;
    /**
     * Registers a callback for chat view lifecycle changes.
     */
    registerChatViewHook(definition: ChatViewHookRegistration): void;
    /**
     * Registers a callback for persisted chat message notifications.
     */
    registerChatMessageHook(definition: ChatMessageHookRegistration): void;
    /**
     * Registers an awaited text transformation before persistence.
     */
    registerMessageTransformHook(definition: MessageTransformHookRegistration): void;
    /**
     * Prepares an ordered native display program once per message, outside the chunk loop.
     */
    registerMessageStreamTransform(definition: MessageStreamTransformRegistration): void;
    /**
     * Registers the sole awaited before-create hook for this package's own extension namespace.
     */
    registerChatLifecycleHook(definition: ChatLifecycleHookRegistration): void;
    /**
     * Registers a context-menu item for chat messages.
     * @since ToolPkg API 2.0.0
     */
    registerChatMessageMenuItem(definition: ChatMessageMenuItemRegistration): void;
    /**
     * Registers a callback for chat runtime state changes.
     * @since ToolPkg API 2.0.0
     */
    registerChatRuntimeHook(definition: ChatRuntimeHookRegistration): void;
    /**
     * Registers native timed reply presentation without taking ownership of model execution.
     */
    registerChatResponseHook(definition: ChatResponseHookRegistration): void;
    /**
     * Registers a typed timer, interval, or broadcast hook.
     */
    registerHostEventHook<TPayload>(definition: HostEventTimerHookRegistration<TPayload>): void;
    /**
     * Registers a typed timer, interval, or broadcast hook.
     */
    registerHostEventHook<TPayload>(definition: HostEventIntervalHookRegistration<TPayload>): void;
    /**
     * Registers a typed timer, interval, or broadcast hook.
     */
    registerHostEventHook<TTopic extends ToolPkg.BroadcastTopic>(definition: HostEventBroadcastHookRegistration<TTopic>): void;
    /**
     * Registers a callback for tool permission and execution stages.
     */
    registerToolLifecycleHook(definition: ToolLifecycleHookRegistration): void;
    /**
     * Observes pending approval changes; enables the package's permission presentation API.
     */
    registerToolPermissionHook(definition: ToolPermissionHookRegistration): void;
    /**
     * Registers a callback around user-input processing.
     */
    registerPromptInputHook(definition: PromptInputHookRegistration): void;
    /**
     * Registers a callback around prompt-history preparation.
     */
    registerPromptHistoryHook(definition: PromptHistoryHookRegistration): void;
    /**
     * Registers a prompt-history callback used during token estimation.
     */
    registerPromptEstimateHistoryHook(definition: PromptEstimateHistoryHookRegistration): void;
    /**
     * Registers a callback for system-prompt assembly.
     */
    registerSystemPromptComposeHook(definition: SystemPromptComposeHookRegistration): void;
    /**
     * Registers a callback for tool-prompt assembly and filtering.
     */
    registerToolPromptComposeHook(definition: ToolPromptComposeHookRegistration): void;
    /**
     * Registers a callback before a prompt is sent to the model.
     */
    registerPromptFinalizeHook(definition: PromptFinalizeHookRegistration): void;
    /**
     * Registers a prompt-finalization callback used during token estimation.
     */
    registerPromptEstimateFinalizeHook(definition: PromptEstimateFinalizeHookRegistration): void;
    /**
     * Registers a callback for summary preparation and generation.
     */
    registerSummaryGenerateHook(definition: SummaryGenerateHookRegistration): void;
    /**
     * Registers a slash command handled by the current ToolPkg package.
     */
    registerCoreCommand(definition: CoreCommandRegistration): void;
    /**
     * Registers an AI provider and its required operation callbacks.
     */
    registerAiProvider(definition: AiProviderRegistration): void;
    /**
     * Registers a handler for one manifest extension declared by dependent ToolPkg packages.
     */
    registerManifestExtension(definition: ManifestExtensionRegistration): void;
    /**
     * Extracts a packaged plugin resource and resolves to its readable path.
     */
    readResource(key: string, outputFileName?: string, internal?: boolean): Promise<string>;
    /**
     * Extracts a resource owned by another ToolPkg container and resolves to its readable path.
     */
    readResourceFromPackage(packageNameOrSubpackageId: string, key: string, outputFileName?: string, internal?: boolean): Promise<string>;
    /**
     * Returns the selected plugin configuration directory during registration and runtime execution.
     * Registration uses the explicitly selected scope before an installation record exists.
     */
    getConfigDir(pluginId?: string): string;
    /**
     * Returns device-local plugin data independent of installation scope during registration and runtime.
     */
    getLocalDataDir(): string;
    /**
     * Returns shared plugin data independent of installation scope during registration and runtime.
     */
    getSpaceDataDir(): string;
  }

  /**
   * Calls an explicitly published method of a declared prerequisite.
   */
  function callDependency<TPayload, TResult>(packageName: string, methodName: string, payload: TPayload): Promise<TResult>;
  /**
   * Returns the selected plugin configuration directory during registration and runtime execution.
   * Registration uses the explicitly selected scope before an installation record exists.
   */
  function getConfigDir(pluginId?: string): string;
  /**
   * Returns device-local plugin data independent of installation scope during registration and runtime.
   */
  function getLocalDataDir(): string;
  /**
   * Returns shared plugin data independent of installation scope during registration and runtime.
   */
  function getSpaceDataDir(): string;
  /**
   * Extracts a packaged plugin resource and resolves to its readable path.
   */
  function readResource(key: string, outputFileName?: string, internal?: boolean): Promise<string>;
  /**
   * Extracts a resource owned by another ToolPkg container and resolves to its readable path.
   */
  function readResourceFromPackage(packageNameOrSubpackageId: string, key: string, outputFileName?: string, internal?: boolean): Promise<string>;
  /**
   * Registers an AI provider and its required operation callbacks.
   */
  function registerAiProvider(definition: AiProviderRegistration): void;
  /**
   * Publishes an exported handler for dependent packages.
   */
  function registerApi<TPayload, TResult>(definition: PublicApiRegistration<TPayload, TResult>): void;
  /**
   * Registers a durable callback for an application or activity lifecycle event.
   * Application foreground/background use host-normalized main UI visibility,
   * independent of focus and plugin windows; activation replays the latest state.
   */
  function registerAppLifecycleHook(definition: AppLifecycleHookRegistration): void;
  /**
   * Registers a Compose DSL contribution for a host-owned chat composer slot.
   */
  function registerChatComposerSlot(definition: ChatComposerSlotRegistration): void;
  /**
   * Registers a callback for chat input changes and submissions.
   */
  function registerChatInputHook(definition: ChatInputHookRegistration): void;
  /**
   * Registers the sole awaited before-create hook for this package's own extension namespace.
   */
  function registerChatLifecycleHook(definition: ChatLifecycleHookRegistration): void;
  /**
   * Registers a callback for persisted chat message notifications.
   */
  function registerChatMessageHook(definition: ChatMessageHookRegistration): void;
  /**
   * Registers a context-menu item for chat messages.
   * @since ToolPkg API 2.0.0
   */
  function registerChatMessageMenuItem(definition: ChatMessageMenuItemRegistration): void;
  /**
   * Registers native timed reply presentation without taking ownership of model execution.
   */
  function registerChatResponseHook(definition: ChatResponseHookRegistration): void;
  /**
   * Registers a callback for chat runtime state changes.
   * @since ToolPkg API 2.0.0
   */
  function registerChatRuntimeHook(definition: ChatRuntimeHookRegistration): void;
  /**
   * Registers a callback for chat view lifecycle changes.
   */
  function registerChatViewHook(definition: ChatViewHookRegistration): void;
  /**
   * Registers a slash command handled by the current ToolPkg package.
   */
  function registerCoreCommand(definition: CoreCommandRegistration): void;
  /**
   * Registers a plugin widget on the desktop surface.
   */
  function registerDesktopWidget(definition: DesktopWidgetRegistration): void;
  /**
   * Registers a typed timer, interval, or broadcast hook.
   */
  function registerHostEventHook<TPayload>(definition: HostEventTimerHookRegistration<TPayload>): void;
  /**
   * Registers a typed timer, interval, or broadcast hook.
   */
  function registerHostEventHook<TPayload>(definition: HostEventIntervalHookRegistration<TPayload>): void;
  /**
   * Registers a typed timer, interval, or broadcast hook.
   */
  function registerHostEventHook<TTopic extends ToolPkg.BroadcastTopic>(definition: HostEventBroadcastHookRegistration<TTopic>): void;
  /**
   * Registers a callback that supplies chat input menu toggles.
   */
  function registerInputMenuTogglePlugin(definition: InputMenuTogglePluginRegistration): void;
  /**
   * Registers a handler for one manifest extension declared by dependent ToolPkg packages.
   */
  function registerManifestExtension(definition: ManifestExtensionRegistration): void;
  /**
   * Registers a callback that inspects or transforms messages.
   */
  function registerMessageProcessingPlugin(definition: MessageProcessingPluginRegistration): void;
  /**
   * Prepares an ordered native display program once per message, outside the chunk loop.
   */
  function registerMessageStreamTransform(definition: MessageStreamTransformRegistration): void;
  /**
   * Registers an awaited text transformation before persistence.
   */
  function registerMessageTransformHook(definition: MessageTransformHookRegistration): void;
  /**
   * Adds a plugin action to a host navigation surface.
   */
  function registerNavigationEntry(definition: NavigationEntryRegistration): void;
  /**
   * Registers a prompt-finalization callback used during token estimation.
   */
  function registerPromptEstimateFinalizeHook(definition: PromptEstimateFinalizeHookRegistration): void;
  /**
   * Registers a prompt-history callback used during token estimation.
   */
  function registerPromptEstimateHistoryHook(definition: PromptEstimateHistoryHookRegistration): void;
  /**
   * Registers a callback before a prompt is sent to the model.
   */
  function registerPromptFinalizeHook(definition: PromptFinalizeHookRegistration): void;
  /**
   * Registers a callback around prompt-history preparation.
   */
  function registerPromptHistoryHook(definition: PromptHistoryHookRegistration): void;
  /**
   * Registers a callback around user-input processing.
   */
  function registerPromptInputHook(definition: PromptInputHookRegistration): void;
  /**
   * Registers a callback for summary preparation and generation.
   */
  function registerSummaryGenerateHook(definition: SummaryGenerateHookRegistration): void;
  /**
   * Registers a callback for system-prompt assembly.
   */
  function registerSystemPromptComposeHook(definition: SystemPromptComposeHookRegistration): void;
  /**
   * Registers a callback for tool permission and execution stages.
   */
  function registerToolLifecycleHook(definition: ToolLifecycleHookRegistration): void;
  /**
   * Observes pending approval changes; enables the package's permission presentation API.
   */
  function registerToolPermissionHook(definition: ToolPermissionHookRegistration): void;
  /**
   * Registers a callback for tool-prompt assembly and filtering.
   */
  function registerToolPromptComposeHook(definition: ToolPromptComposeHookRegistration): void;
  /**
   * Registers a Compose DSL screen in the toolbox UI.
   */
  function registerToolboxUiModule(definition: ToolboxUiModuleRegistration): void;
  /**
   * Registers a routable Compose DSL screen for the current plugin.
   */
  function registerUiRoute(definition: UiRouteRegistration): void;
  /**
   * Registers a callback that renders a selected XML tag.
   */
  function registerXmlRenderPlugin(definition: XmlRenderPluginRegistration): void;
  /**
   * Routes an async method by Binding or Space device. Streams require a Binding.
   */
  function route(options: RouteOptions): <TThis, TArgs extends unknown[], TResult>(method: (this: TThis, ...args: TArgs) => TResult, context: ClassMethodDecoratorContext<TThis, (this: TThis, ...args: TArgs) => TResult>) => (this: TThis, ...args: TArgs) => TResult;
  /**
   * Selects the method argument that addresses an existing Binding or an explicit device.
   */
  export type RouteOptions = BindingRoute | DeviceRoute;

  /**
   * Routes calls and streams to the owner of a Binding.
   */
  export interface BindingRoute {
    /**
     * Zero-based position of the method's Binding key argument.
     */
    binding: number;
    /**
     * Excludes explicit device addressing.
     */
    target?: never;
  }

  /**
   * Calls an async method in this Space package's main runtime on a specific device.
   */
  export interface DeviceRoute {
    /**
     * Zero-based position of the target node ID argument.
     */
    target: number;
    /**
     * Excludes Binding-based routing.
     */
    binding?: never;
  }

  /**
   * Names the message persistence boundary; display uses native program preparation.
   */
  export type MessageTransformEventName = "before_persist";

  /**
   * Supplies one semantic text part without granting access to tool-call structure.
   */
  export interface MessageTransformPayload {
    /**
     * Identifies the actual conversation.
     */
    chatId: string;
    /**
     * Identifies the message revision being processed.
     */
    timestamp: number;
    /**
     * Identifies the canonical source (user or ai).
     */
    sender: string;
    /**
     * Identifies the authenticated execution participant when available.
     */
    participantId?: string;
    /**
     * Identifies this semantic part within the message.
     */
    partId: string;
    /**
     * Identifies markdown or thinking content.
     */
    kind: string;
    /**
     * Contains the complete current text, including explicit empty content.
     */
    text: string;
    /**
     * Counts conversational messages after this message, with zero for a new message.
     */
    depth: number;
    /**
     * Reports a user edit rather than initial generation or display.
     */
    isEdit: boolean;
  }

  /**
   * Combines the transform stage with its typed text payload.
   */
  export interface MessageTransformHookEvent extends HookEventBase<MessageTransformEventName, MessageTransformPayload> {
  }

  /**
   * Returns replacement text or explicitly declines to transform it.
   */
  export type MessageTransformHookOutput = string | null | void;

  /**
   * Accepts an immediate replacement or an awaited transformation.
   */
  export type MessageTransformHookReturn = string | null | void | Promise<MessageTransformHookOutput>;

  /**
   * Registers one ordered text transformer owned by a package.
   */
  export interface MessageTransformHookRegistration {
    /**
     * Identifies this handler within its owner.
     */
    id: string;
    /**
     * Receives complete text and returns a replacement, null, or undefined.
     */
    function: (arg0: MessageTransformHookEvent) => MessageTransformHookReturn;
  }

  /**
   * Supplies one immutable message context within a display preparation batch.
   */
  export interface MessageStreamTransformContext {
    /**
     * Identifies the canonical message.
     */
    timestamp: number;
    /**
     * Identifies the canonical sender.
     */
    sender: string;
    /**
     * Identifies the selected participant when present.
     */
    participantId?: string;
    /**
     * Counts later conversational messages.
     */
    depth: number;
    /**
     * Reports an explicit edit.
     */
    isEdit: boolean;
  }

  /**
   * Shares one configuration read across an ordered display window or one live message.
   */
  export interface MessageStreamTransformPayload {
    /**
     * Identifies the conversation shared by the batch.
     */
    chatId: string;
    /**
     * Preserves input order; each context requires one returned native program.
     */
    messages: MessageStreamTransformContext[];
  }

  /**
   * Prepares a native program without receiving or retaining generated text.
   */
  export interface MessageStreamTransformEvent extends HookEventBase<string, MessageStreamTransformPayload> {
  }

  /**
   * Declares one native Rust-regex replacement for selected semantic text kinds.
   */
  export interface TextTransformRule {
    /**
     * Uses Rust regex syntax; unsupported assertions and empty matches are rejected.
     */
    pattern: string;
    /**
     * Expands $0, numbered captures and $<name>; literals remain literal.
     */
    replacement: string;
    /**
     * Selects g, i, m, s or u flags.
     */
    flags: string;
    /**
     * Selects markdown, thinking, or both.
     */
    kinds: string[];
    /**
     * Removes literal substrings from each captured value.
     */
    trimStrings: string[];
  }

  /**
   * Executes ordered replacements entirely in Rust after plugin preparation.
   */
  export interface TextTransformProgram {
    /**
     * Applies rules in order with independent streaming state for each text part.
     */
    rules: TextTransformRule[];
  }

  /**
   * Shares each distinct program once and assigns it to ordered message contexts.
   */
  export interface TextTransformBatch {
    /**
     * Contains the unique ordered replacement pipelines.
     */
    programs: TextTransformProgram[];
    /**
     * Selects one program index for each input context in order.
     */
    messagePrograms: number[];
  }

  /**
   * Returns shared native programs or declines the entire batch.
   */
  export type MessageStreamTransformOutput = TextTransformBatch | null | void;

  /**
   * Accepts immediate or asynchronous preparation, never per-chunk callbacks.
   */
  export type MessageStreamTransformReturn = TextTransformBatch | null | void | Promise<MessageStreamTransformOutput>;

  /**
   * Registers one package-owned native display-program preparer.
   */
  export interface MessageStreamTransformRegistration {
    /**
     * Identifies this preparer within its package.
     */
    id: string;
    /**
     * Resolves configuration and context once, before native matching begins.
     */
    function: (arg0: MessageStreamTransformEvent) => MessageStreamTransformReturn;
  }

}

import { ToolPkg as ToolPkgRuntime } from "./toolpkg";
declare global { export import ToolPkg = ToolPkgRuntime; }
