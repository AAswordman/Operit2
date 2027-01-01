//! ToolPkg data contracts, hooks, host events, UI contributions, IPC, and AI provider registration.
use super::compose_dsl::*;
use super::core::*;
use super::{JsDate, JsFuture, JsNullable, JsOptional, JsObject, JsUint8Array};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::Arc;
/// Stores localized strings keyed by language tag.
pub struct ToolPkgLocalizedTextVariant2 {
    /// Maps language tags to localized text.
    pub additional_properties: BTreeMap<String, String>,
}
/// Stores a JSON object whose properties may contain any ToolPkg JSON value.
pub struct ToolPkgJsonValueVariant3 {
    /// Stores arbitrary JSON properties keyed by name.
    pub additional_properties: BTreeMap<String, ToolPkgJsonValue>,
}
/// Carries the message-processing hook discriminator.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgHookEventNameVariant2 {
    /// Identifies the message-processing hook.
    #[serde(rename = "message_processing")]
    MessageProcessing,
}
/// Carries the XML-render hook discriminator.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgHookEventNameVariant3 {
    /// Identifies the XML-render hook.
    #[serde(rename = "xml_render")]
    XmlRender,
}
/// Carries the input-menu-toggle hook discriminator.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgHookEventNameVariant4 {
    /// Identifies the input-menu-toggle hook.
    #[serde(rename = "input_menu_toggle")]
    InputMenuToggle,
}
/// Carries the navigation-entry-action hook discriminator.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgHookEventNameVariant7 {
    /// Identifies the navigation-entry-action hook.
    #[serde(rename = "navigation_entry_action")]
    NavigationEntryAction,
}
/// Carries the manifest-extension hook discriminator.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgHookEventNameVariant20 {
    /// Identifies a manifest extension delivered by a required ToolPkg package.
    #[serde(rename = "manifest_extension")]
    ManifestExtension,
}
/// Enumerates values to which an asynchronous generic hook may resolve.
pub enum ToolPkgHookReturnVariant3Output {
    Variant1(ToolPkgJsonValue),
    Variant2(()),
}
/// Enumerates values to which an asynchronous application lifecycle hook may resolve.
pub enum ToolPkgAppLifecycleHookReturnVariant3Output {
    Variant1(ToolPkgJsonValue),
    Variant2(()),
}
/// Supplies a Compose DSL screen and optional rendering state for an XML render hook.
pub struct ToolPkgXmlRenderHookObjectResultComposeDsl {
    /// Contains the Compose DSL screen rendered by the host.
    pub screen: ComposeDslScreen,
    /// Carries mutable state used by the Compose DSL screen.
    pub state: Option<ToolPkgJsonObject>,
    /// Carries memoized Compose DSL data across renders.
    pub memo: Option<ToolPkgJsonObject>,
    /// Carries module metadata consumed by the Compose DSL renderer.
    pub moduleSpec: Option<ToolPkgJsonObject>,
}
/// Enumerates values to which an asynchronous XML render hook may resolve.
pub enum ToolPkgXmlRenderHookReturnVariant5Output {
    Variant1(String),
    Variant2(ToolPkgXmlRenderHookObjectResult),
    Null,
    Void,
}
/// Enumerates values to which an asynchronous input menu toggle hook may resolve.
pub enum ToolPkgInputMenuToggleHookReturnVariant5Output {
    Variant1(Vec<ToolPkgInputMenuToggleDefinitionResult>),
    Variant2(ToolPkgInputMenuToggleObjectResult),
    Null,
    Void,
}
/// Controls whether submitted chat input is allowed, blocked, replaced, or consumed.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatInputHookObjectResultAction {
    Allow,
    Block,
    Replace,
    Consume,
}
/// Enumerates values to which an asynchronous chat input hook may resolve.
pub enum ToolPkgChatInputHookReturnVariant5Output {
    Variant1(String),
    Variant2(ToolPkgChatInputHookObjectResult),
    Null,
    Void,
}
/// Stores tool-call parameters as strings keyed by parameter name.
pub struct ToolPkgToolLifecycleEventPayloadParameters {
    /// Maps tool parameter names to serialized values.
    pub additional_properties: BTreeMap<String, String>,
}
/// Enumerates values to which an asynchronous prompt input hook may resolve.
pub enum ToolPkgPromptInputHookReturnVariant5Output {
    Variant1(String),
    Variant2(ToolPkgPromptHookObjectResult),
    Null,
    Void,
}
/// Enumerates values to which an asynchronous prompt history hook may resolve.
pub enum ToolPkgPromptHistoryHookReturnVariant5Output {
    Variant1(Vec<ToolPkgPromptTurn>),
    Variant2(ToolPkgPromptHookObjectResult),
    Null,
    Void,
}
/// Enumerates values to which an asynchronous system prompt compose hook may resolve.
pub enum ToolPkgSystemPromptComposeHookReturnVariant5Output {
    Variant1(String),
    Variant2(ToolPkgPromptHookObjectResult),
    Null,
    Void,
}
/// Enumerates values to which an asynchronous tool prompt compose hook may resolve.
pub enum ToolPkgToolPromptComposeHookReturnVariant5Output {
    Variant1(String),
    Variant2(ToolPkgPromptHookObjectResult),
    Null,
    Void,
}
/// Enumerates values to which an asynchronous prompt finalize hook may resolve.
pub enum ToolPkgPromptFinalizeHookReturnVariant6Output {
    Variant1(String),
    Variant2(Vec<ToolPkgPromptTurn>),
    Variant3(ToolPkgPromptHookObjectResult),
    Null,
    Void,
}
/// Enumerates values to which an asynchronous summary generate hook may resolve.
pub enum ToolPkgSummaryGenerateHookReturnVariant5Output {
    Variant1(String),
    Variant2(ToolPkgSummaryHookObjectResult),
    Null,
    Void,
}
/// Allows message processing to complete immediately or asynchronously.
pub enum ToolPkgMessageProcessingHookHandlerOutput {
    Variant1(ToolPkgMessageProcessingHookReturnValue),
    Variant2(JsFuture<ToolPkgMessageProcessingHookReturnValue>),
}
/// Identifies the request to create input-menu toggle definitions.
pub enum ToolPkgInputMenuToggleEventPayloadActionVariant1 {
    Create,
}
/// Identifies a change to an existing input-menu toggle.
pub enum ToolPkgInputMenuToggleEventPayloadActionVariant2 {
    Toggle,
}
/// Identifies whether toggle definitions are requested or a toggle is changed.
pub enum ToolPkgInputMenuToggleEventPayloadAction {
    Variant1(ToolPkgInputMenuToggleEventPayloadActionVariant1),
    Variant2(ToolPkgInputMenuToggleEventPayloadActionVariant2),
    Variant3(String),
}
/// Identifies the classic chat input style.
pub enum ToolPkgChatInputEventPayloadInputStyleVariant1 {
    Classic,
}
/// Identifies the agent chat input style.
pub enum ToolPkgChatInputEventPayloadInputStyleVariant2 {
    Agent,
}
/// Identifies the active chat input style while preserving host-defined styles.
pub enum ToolPkgChatInputEventPayloadInputStyle {
    Variant1(ToolPkgChatInputEventPayloadInputStyleVariant1),
    Variant2(ToolPkgChatInputEventPayloadInputStyleVariant2),
    Variant3(String),
}
/// Identifies input from the classic chat surface.
pub enum ToolPkgChatInputEventPayloadSourceVariant1 {
    Classic,
}
/// Identifies input from the agent chat surface.
pub enum ToolPkgChatInputEventPayloadSourceVariant2 {
    Agent,
}
/// Identifies input from the fullscreen chat surface.
pub enum ToolPkgChatInputEventPayloadSourceVariant3 {
    Fullscreen,
}
/// Identifies input dispatched from the message queue.
pub enum ToolPkgChatInputEventPayloadSourceVariant4 {
    Queue,
}
/// Identifies where chat input originated while preserving host-defined sources.
pub enum ToolPkgChatInputEventPayloadSource {
    Variant1(ToolPkgChatInputEventPayloadSourceVariant1),
    Variant2(ToolPkgChatInputEventPayloadSourceVariant2),
    Variant3(ToolPkgChatInputEventPayloadSourceVariant3),
    Variant4(ToolPkgChatInputEventPayloadSourceVariant4),
    Variant5(String),
}
/// Identifies submission through the send action.
pub enum ToolPkgChatInputEventPayloadSubmitSourceVariant1 {
    Send,
}
/// Identifies submission through a UI button.
pub enum ToolPkgChatInputEventPayloadSubmitSourceVariant2 {
    Button,
}
/// Identifies submission through the input method send action.
pub enum ToolPkgChatInputEventPayloadSubmitSourceVariant3 {
    ImeSend,
}
/// Identifies submission through the Enter key.
pub enum ToolPkgChatInputEventPayloadSubmitSourceVariant4 {
    Enter,
}
/// Identifies submission by the queued-message flow.
pub enum ToolPkgChatInputEventPayloadSubmitSourceVariant5 {
    Queue,
}
/// Identifies the action that submitted chat input while preserving host-defined actions.
pub enum ToolPkgChatInputEventPayloadSubmitSource {
    Variant1(ToolPkgChatInputEventPayloadSubmitSourceVariant1),
    Variant2(ToolPkgChatInputEventPayloadSubmitSourceVariant2),
    Variant3(ToolPkgChatInputEventPayloadSubmitSourceVariant3),
    Variant4(ToolPkgChatInputEventPayloadSubmitSourceVariant4),
    Variant5(ToolPkgChatInputEventPayloadSubmitSourceVariant5),
    Variant6(String),
}
/// Carries the fixed discriminator for message processing hook events.
pub enum ToolPkgMessageProcessingHookEventBaseType1 {
    MessageProcessing,
}
/// Carries the fixed discriminator for XML render hook events.
pub enum ToolPkgXmlRenderHookEventBaseType1 {
    XmlRender,
}
/// Carries the fixed discriminator for input menu toggle hook events.
pub enum ToolPkgInputMenuToggleHookEventBaseType1 {
    InputMenuToggle,
}
/// Carries the fixed discriminator for navigation entry action hook events.
pub enum ToolPkgNavigationEntryActionHookEventBaseType1 {
    NavigationEntryAction,
}
/// Carries the fixed discriminator for AI provider list models events.
pub enum ToolPkgAiProviderListModelsEventBaseType1 {
    ToolpkgAiProviderListModels,
}
/// Carries the fixed discriminator for AI provider send message events.
pub enum ToolPkgAiProviderSendMessageEventBaseType1 {
    ToolpkgAiProviderSendMessage,
}
/// Carries the fixed discriminator for AI provider test connection events.
pub enum ToolPkgAiProviderTestConnectionEventBaseType1 {
    ToolpkgAiProviderTestConnection,
}
/// Carries the fixed discriminator for AI provider calculate input tokens events.
pub enum ToolPkgAiProviderCalculateInputTokensEventBaseType1 {
    ToolpkgAiProviderCalculateInputTokens,
}
/// Carries the fixed discriminator for AI provider usage events.
pub enum ToolPkgAiProviderUsageEventBaseType1 {
    ToolpkgAiProviderUsage,
}
/// Carries the fixed discriminator for AI provider check-in events.
pub enum ToolPkgAiProviderCheckinEventBaseType1 {
    ToolpkgAiProviderCheckin,
}
/// Categorizes a registered AI provider for host presentation.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgAiProviderCategory {
    #[serde(rename = "vendor")]
    Vendor,
    #[serde(rename = "relay")]
    Relay,
    #[serde(rename = "local")]
    Local,
    #[serde(rename = "custom")]
    Custom,
}
/// Identifies one supported AI provider authentication method.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgAiProviderAuthKind {
    #[serde(rename = "api_key")]
    ApiKey,
    #[serde(rename = "none")]
    None,
    #[serde(rename = "oauth")]
    OAuth,
    #[serde(rename = "device_code")]
    DeviceCode,
}
/// Selects one of the callbacks supported by an AI provider registration.
pub enum ToolPkgAiProviderHandlerRegistrationFunction {
    Variant1(ToolPkgAiProviderListModelsHandler),
    Variant2(ToolPkgAiProviderSendMessageHandler),
    Variant3(ToolPkgAiProviderTestConnectionHandler),
    Variant4(ToolPkgAiProviderCalculateInputTokensHandler),
    Variant5(ToolPkgAiProviderUsageHandler),
    Variant6(ToolPkgAiProviderCheckinHandler),
}
/// Maps every standard broadcast topic to its one canonical payload type.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ToolPkgBroadcastDataTypeMap {
    /// Maps application resume events to lifecycle data.
    #[serde(rename = "app.lifecycle.resumed")]
    AppLifecycleResumed(ToolPkgBroadcastLifecycleData),
    /// Maps application inactive events to lifecycle data.
    #[serde(rename = "app.lifecycle.inactive")]
    AppLifecycleInactive(ToolPkgBroadcastLifecycleData),
    /// Maps application pause events to lifecycle data.
    #[serde(rename = "app.lifecycle.paused")]
    AppLifecyclePaused(ToolPkgBroadcastLifecycleData),
    /// Maps application detach events to lifecycle data.
    #[serde(rename = "app.lifecycle.detached")]
    AppLifecycleDetached(ToolPkgBroadcastLifecycleData),
    /// Maps application hidden events to lifecycle data.
    #[serde(rename = "app.lifecycle.hidden")]
    AppLifecycleHidden(ToolPkgBroadcastLifecycleData),
    /// Maps host boot completion events to boot data.
    #[serde(rename = "system.boot.completed")]
    SystemBootCompleted(ToolPkgBroadcastBootData),
    /// Maps external power connection events to power data.
    #[serde(rename = "system.power.connected")]
    SystemPowerConnected(ToolPkgBroadcastPowerConnectionData),
    /// Maps external power disconnection events to power data.
    #[serde(rename = "system.power.disconnected")]
    SystemPowerDisconnected(ToolPkgBroadcastPowerConnectionData),
    /// Maps host sleep events to sleep-state data.
    #[serde(rename = "system.power.sleep")]
    SystemPowerSleep(ToolPkgBroadcastPowerSleepData),
    /// Maps host wake events to sleep-state data.
    #[serde(rename = "system.power.wake")]
    SystemPowerWake(ToolPkgBroadcastPowerSleepData),
    /// Maps low-battery events to battery data.
    #[serde(rename = "system.battery.low")]
    SystemBatteryLow(ToolPkgBroadcastBatteryData),
    /// Maps recovered-battery events to battery data.
    #[serde(rename = "system.battery.okay")]
    SystemBatteryOkay(ToolPkgBroadcastBatteryData),
    /// Maps display-on events to screen data.
    #[serde(rename = "system.screen.on")]
    SystemScreenOn(ToolPkgBroadcastScreenData),
    /// Maps display-off events to screen data.
    #[serde(rename = "system.screen.off")]
    SystemScreenOff(ToolPkgBroadcastScreenData),
    /// Maps user-presence events to presence data.
    #[serde(rename = "system.user.present")]
    SystemUserPresent(ToolPkgBroadcastUserPresenceData),
    /// Maps clock tick events to time data.
    #[serde(rename = "system.time.tick")]
    SystemTimeTick(ToolPkgBroadcastTimeData),
    /// Maps date changes to time data.
    #[serde(rename = "system.date.changed")]
    SystemDateChanged(ToolPkgBroadcastTimeData),
    /// Maps timezone changes to time data.
    #[serde(rename = "system.timezone.changed")]
    SystemTimezoneChanged(ToolPkgBroadcastTimeData),
    /// Maps airplane-mode changes to airplane-mode data.
    #[serde(rename = "system.airplane_mode.changed")]
    SystemAirplaneModeChanged(ToolPkgBroadcastAirplaneModeData),
    /// Maps headset route changes to headset data.
    #[serde(rename = "system.headset.plug")]
    SystemHeadsetPlug(ToolPkgBroadcastHeadsetData),
    /// Maps session lock events to session data.
    #[serde(rename = "system.session.lock")]
    SystemSessionLock(ToolPkgBroadcastSessionData),
    /// Maps session unlock events to session data.
    #[serde(rename = "system.session.unlock")]
    SystemSessionUnlock(ToolPkgBroadcastSessionData),
    /// Maps network changes to network data.
    #[serde(rename = "system.network.changed")]
    SystemNetworkChanged(ToolPkgBroadcastNetworkChangedData),
    /// Maps Bluetooth discovery events to device data.
    #[serde(rename = "bluetooth.device.found")]
    BluetoothDeviceFound(ToolPkgBroadcastBluetoothDeviceData),
    /// Maps Bluetooth name changes to device data.
    #[serde(rename = "bluetooth.device.name_changed")]
    BluetoothDeviceNameChanged(ToolPkgBroadcastBluetoothDeviceData),
    /// Maps Bluetooth device connections to device data.
    #[serde(rename = "bluetooth.device.connected")]
    BluetoothDeviceConnected(ToolPkgBroadcastBluetoothDeviceData),
    /// Maps Bluetooth device disconnections to device data.
    #[serde(rename = "bluetooth.device.disconnected")]
    BluetoothDeviceDisconnected(ToolPkgBroadcastBluetoothDeviceData),
    /// Maps Bluetooth bond-state changes to device data.
    #[serde(rename = "bluetooth.device.bond_state_changed")]
    BluetoothDeviceBondStateChanged(ToolPkgBroadcastBluetoothDeviceData),
    /// Maps Bluetooth adapter connection changes to adapter data.
    #[serde(rename = "bluetooth.adapter.connection_state_changed")]
    BluetoothAdapterConnectionStateChanged(ToolPkgBroadcastAdapterData),
    /// Maps Bluetooth adapter power changes to adapter data.
    #[serde(rename = "bluetooth.adapter.powered_changed")]
    BluetoothAdapterPoweredChanged(ToolPkgBroadcastAdapterData),
}
/// Carries metadata and topic-specific data for a host broadcast.
pub struct ToolPkgHostEventBroadcastPayloadWithData<TTopic> {
    /// Identifies the broadcast topic.
    pub topic: TTopic,
    /// Identifies the source platform.
    pub platform: ToolPkgBroadcastPlatform,
    /// Contains topic-specific broadcast data.
    pub data: ToolPkgBroadcastDataForTopic<TTopic>,
    /// Records when the host event occurred, in epoch milliseconds.
    pub occurredAtMillis: f64,
}
/// Subscribes a host event hook to one broadcast topic.
pub struct ToolPkgHostEventBroadcastTriggerVariant1<TTopic> {
    /// Identifies the concrete kind of trigger or prompt value.
    pub kind: ToolPkgHostEventBroadcastSource,
    /// Selects the broadcast topic observed by this trigger.
    pub topic: TTopic,
    /// Restricts delivery to one host platform when present.
    pub platform: Option<ToolPkgBroadcastPlatform>,
    /// Restricts delivery to the listed host platforms when present.
    pub platforms: Option<Vec<ToolPkgBroadcastPlatform>>,
    /// Prevents a topic list from being supplied for a single-topic trigger.
    pub topics: Option<super::JsNever>,
}
/// Subscribes a host event hook to multiple broadcast topics.
pub struct ToolPkgHostEventBroadcastTriggerVariant2<TTopic> {
    /// Identifies the concrete kind of trigger or prompt value.
    pub kind: ToolPkgHostEventBroadcastSource,
    /// Prevents a single topic from being supplied for a multi-topic trigger.
    pub topic: Option<super::JsNever>,
    /// Selects broadcast topics observed by this trigger.
    pub topics: Vec<TTopic>,
    /// Restricts delivery to one host platform when present.
    pub platform: Option<ToolPkgBroadcastPlatform>,
    /// Restricts delivery to the listed host platforms when present.
    pub platforms: Option<Vec<ToolPkgBroadcastPlatform>>,
}
/// Maps each host event source to its matching trigger configuration.
#[allow(non_camel_case_types)]
pub enum ToolPkgHostEventTriggerTypeMap {
    /// Maps timer sources to timer trigger configuration.
    timer(ToolPkgHostEventTimerTrigger),
    /// Maps interval sources to interval trigger configuration.
    interval(ToolPkgHostEventIntervalTrigger),
    /// Maps broadcast sources to broadcast trigger configuration.
    broadcast(ToolPkgHostEventBroadcastTrigger),
}
/// Maps each host event source to the payload delivered to its handler.
#[allow(non_camel_case_types)]
pub enum ToolPkgHostEventPayloadTypeMap {
    /// Maps timer sources to timer event payloads.
    timer(ToolPkgHostEventTimerPayload<ToolPkgJsonObject>),
    /// Maps interval sources to interval event payloads.
    interval(ToolPkgHostEventIntervalPayload<ToolPkgJsonObject>),
    /// Maps broadcast sources to broadcast event payloads.
    broadcast(ToolPkgHostEventBroadcastPayload<ToolPkgBroadcastTopic>),
}
/// Associates an AI provider with its model-listing callback.
pub struct ToolPkgAiProviderRegistrationListModels {
    /// Provides the callback invoked for this AI provider registration.
    pub function: ToolPkgAiProviderListModelsHandler,
}
/// Associates an AI provider with its message-generation callback.
pub struct ToolPkgAiProviderRegistrationSendMessage {
    /// Provides the callback invoked for this AI provider registration.
    pub function: ToolPkgAiProviderSendMessageHandler,
}
/// Associates an AI provider with its connection-test callback.
pub struct ToolPkgAiProviderRegistrationTestConnection {
    /// Provides the callback invoked for this AI provider registration.
    pub function: ToolPkgAiProviderTestConnectionHandler,
}
/// Associates an AI provider with its input-token-count callback.
pub struct ToolPkgAiProviderRegistrationCalculateInputTokens {
    /// Provides the callback invoked for this AI provider registration.
    pub function: ToolPkgAiProviderCalculateInputTokensHandler,
}
/// Associates an AI provider with its allowance-reading callback.
pub struct ToolPkgAiProviderRegistrationUsage {
    /// Provides the callback invoked for this AI provider registration.
    pub function: ToolPkgAiProviderUsageHandler,
}
/// Associates an AI provider with its vendor daily check-in callback.
pub struct ToolPkgAiProviderRegistrationCheckin {
    /// Provides the callback invoked for this AI provider registration.
    pub function: ToolPkgAiProviderCheckinHandler,
}
/// Allows a IPC API on callback to complete immediately or asynchronously.
pub enum ToolPkgIpcApiOnHandlerOutput<TResult> {
    Variant1(TResult),
    Variant2(JsFuture<TResult>),
}
/// Allows a IPC API off callback to complete immediately or asynchronously.
pub enum ToolPkgIpcApiOffHandlerOutput<TResult> {
    Variant1(TResult),
    Variant2(JsFuture<TResult>),
}
/// Accepts either plain text or translations keyed by language tag.
pub enum ToolPkgLocalizedText {
    Variant1(String),
    Variant2(ToolPkgLocalizedTextVariant2),
}
/// Enumerates scalar values supported by ToolPkg JSON payloads.
pub enum ToolPkgJsonPrimitive {
    Variant1(String),
    Variant2(f64),
    Variant3(bool),
    Null,
    Undefined,
}
/// Represents recursively nested JSON exchanged by hooks, providers, and IPC calls.
pub enum ToolPkgJsonValue {
    Variant1(ToolPkgJsonPrimitive),
    Variant2(Vec<ToolPkgJsonValue>),
    Variant3(ToolPkgJsonValueVariant3),
}
/// Stores a ToolPkg JSON object as values keyed by property name.
pub struct ToolPkgJsonObject {
    /// Stores arbitrary JSON properties keyed by name.
    pub additional_properties: BTreeMap<String, ToolPkgJsonValue>,
}
/// Names application and activity lifecycle callbacks exposed to plugins.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgAppLifecycleEvent {
    #[serde(rename = "application_on_create")]
    ApplicationOnCreate,
    /// The main UI is shown. Replayed at registration when this is the current state.
    #[serde(rename = "application_on_foreground")]
    ApplicationOnForeground,
    /// The main UI is hidden/minimized or its scene/tab is backgrounded; never mere focus loss.
    #[serde(rename = "application_on_background")]
    ApplicationOnBackground,
    #[serde(rename = "application_on_low_memory")]
    ApplicationOnLowMemory,
    #[serde(rename = "application_on_trim_memory")]
    ApplicationOnTrimMemory,
    /// An orderly runtime termination notification, when available. UI detach is not termination.
    #[serde(rename = "application_on_terminate")]
    ApplicationOnTerminate,
    #[serde(rename = "activity_on_create")]
    ActivityOnCreate,
    #[serde(rename = "activity_on_start")]
    ActivityOnStart,
    #[serde(rename = "activity_on_resume")]
    ActivityOnResume,
    #[serde(rename = "activity_on_pause")]
    ActivityOnPause,
    #[serde(rename = "activity_on_stop")]
    ActivityOnStop,
    #[serde(rename = "activity_on_destroy")]
    ActivityOnDestroy,
}
/// Enumerates every hook event that a ToolPkg plugin may register.
pub enum ToolPkgHookEventName {
    Variant1(ToolPkgAppLifecycleEvent),
    Variant2(ToolPkgHookEventNameVariant2),
    Variant3(ToolPkgHookEventNameVariant3),
    Variant4(ToolPkgHookEventNameVariant4),
    Variant5(ToolPkgChatInputEventName),
    Variant6(ToolPkgChatViewEventName),
    Variant16(ToolPkgChatMessageEventName),
    Variant23(ToolPkgMessageTransformEventName),
    Variant21(ToolPkgChatLifecycleEventName),
    Variant17(ToolPkgChatMessageMenuItemEventName),
    Variant18(ToolPkgChatRuntimeEventName),
    Variant22(ToolPkgChatResponseEventName),
    Variant7(ToolPkgHookEventNameVariant7),
    Variant8(ToolPkgToolLifecycleEventName),
    Variant9(ToolPkgPromptInputEventName),
    Variant10(ToolPkgPromptHistoryEventName),
    Variant11(ToolPkgSystemPromptComposeEventName),
    Variant12(ToolPkgToolPromptComposeEventName),
    Variant13(ToolPkgPromptFinalizeEventName),
    Variant14(ToolPkgSummaryGenerateEventName),
    Variant19(ToolPkgCoreCommandEventName),
    Variant15(ToolPkgHostEventName),
    Variant20(ToolPkgHookEventNameVariant20),
    Variant24(ToolPkgToolPermissionEventName),
}
/// Accepts a JSON result, no result, or asynchronous completion from a generic hook.
pub enum ToolPkgHookReturn {
    Variant1(ToolPkgJsonValue),
    Variant2(()),
    Variant3(JsFuture<ToolPkgHookReturnVariant3Output>),
}
/// Callback invoked when a  event is dispatched.
pub type ToolPkgHookHandler<TEvent> = Arc<dyn Fn(TEvent) -> ToolPkgHookReturn + Send + Sync>;
/// Enumerates immediate and asynchronous results accepted from an application lifecycle hook.
pub enum ToolPkgAppLifecycleHookReturn {
    Variant1(ToolPkgJsonValue),
    Variant2(()),
    Variant3(JsFuture<ToolPkgAppLifecycleHookReturnVariant3Output>),
}
/// Controls how message processing reports a match and replacement content.
pub struct ToolPkgMessageProcessingHookObjectResult {
    /// Preserves additional JSON properties supplied with this message processing hook object result.
    pub base_json_object: ToolPkgJsonObject,
    /// Reports whether message processing matched this plugin.
    pub matched: Option<bool>,
    /// Contains text produced, replaced, or inspected by this operation.
    pub text: Option<String>,
    /// Supplies content produced or transformed by the hook.
    pub content: Option<String>,
    /// Supplies replacement message chunks produced by processing.
    pub chunks: Option<Vec<String>>,
}
/// Enumerates supported message processing hook return value values.
pub enum ToolPkgMessageProcessingHookReturnValue {
    Variant1(bool),
    Variant2(String),
    Variant3(ToolPkgMessageProcessingHookObjectResult),
    Null,
    Void,
}
/// Enumerates immediate and asynchronous results accepted from a message processing hook.
pub enum ToolPkgMessageProcessingHookReturn {
    Variant1(ToolPkgMessageProcessingHookReturnValue),
    Variant2(JsFuture<ToolPkgMessageProcessingHookReturnValue>),
}
/// Describes text, content, or Compose DSL produced while handling an XML element.
pub struct ToolPkgXmlRenderHookObjectResult {
    /// Reports whether the XML hook handled the supplied element.
    pub handled: Option<bool>,
    /// Contains text produced, replaced, or inspected by this operation.
    pub text: Option<String>,
    /// Supplies content produced or transformed by the hook.
    pub content: Option<String>,
    /// Supplies a Compose DSL screen produced by the XML renderer.
    pub composeDsl: Option<ToolPkgXmlRenderHookObjectResultComposeDsl>,
}
/// Enumerates immediate and asynchronous results accepted from an XML-render hook.
pub enum ToolPkgXmlRenderHookReturn {
    Variant1(String),
    Variant2(ToolPkgXmlRenderHookObjectResult),
    Null,
    Void,
    Variant5(JsFuture<ToolPkgXmlRenderHookReturnVariant5Output>),
}
/// Selects the input-menu section in which a toggle is displayed.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgInputMenuToggleSlot {
    #[serde(rename = "thinking")]
    Thinking,
    #[serde(rename = "memory")]
    Memory,
    #[serde(rename = "model")]
    Model,
    #[serde(rename = "tools")]
    Tools,
    #[serde(rename = "general")]
    General,
    #[serde(rename = "default")]
    Default,
}
/// Describes one toggle contributed to the chat input menu.
pub struct ToolPkgInputMenuToggleDefinitionResult {
    /// Preserves additional JSON properties supplied with this input menu toggle definition result.
    pub base_json_object: ToolPkgJsonObject,
    /// Identifies this input menu toggle definition result within its owning package.
    pub id: String,
    /// Provides primary text displayed by the host UI.
    pub title: String,
    /// Provides explanatory text for users or model-facing metadata.
    pub description: Option<String>,
    /// Provides the icon name displayed by the host UI.
    pub icon: Option<String>,
    /// Refreshes this hook when the open input menu reads its cached state.
    pub refreshOnRead: Option<bool>,
    /// Sets the current checked state of an input-menu toggle.
    pub isChecked: Option<bool>,
    /// Selects the chat input menu section containing this toggle.
    pub slot: Option<String>,
}
/// Wraps toggle definitions returned by an input-menu hook.
pub struct ToolPkgInputMenuToggleObjectResult {
    /// Preserves additional JSON properties supplied with this input menu toggle object result.
    pub base_json_object: ToolPkgJsonObject,
    /// Contains toggle definitions contributed to the input menu.
    pub toggles: Option<Vec<ToolPkgInputMenuToggleDefinitionResult>>,
}
/// Enumerates immediate and asynchronous results accepted from an input-menu-toggle hook.
pub enum ToolPkgInputMenuToggleHookReturn {
    Variant1(Vec<ToolPkgInputMenuToggleDefinitionResult>),
    Variant2(ToolPkgInputMenuToggleObjectResult),
    Null,
    Void,
    Variant5(JsFuture<ToolPkgInputMenuToggleHookReturnVariant5Output>),
}
/// Names the stages at which chat input hooks run.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatInputEventName {
    #[serde(rename = "input_changed")]
    InputChanged,
    #[serde(rename = "submit_requested")]
    SubmitRequested,
    #[serde(rename = "submitted")]
    Submitted,
}
/// Names the open, update, and close stages of a chat view.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatViewEventName {
    #[serde(rename = "view_opened")]
    ViewOpened,
    #[serde(rename = "view_updated")]
    ViewUpdated,
    #[serde(rename = "view_closed")]
    ViewClosed,
}
/// Names chat message persistence notifications.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatMessageEventName {
    #[serde(rename = "message_persisted")]
    MessagePersisted,
}
/// Names the lifecycle of a plugin-owned native response presentation.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatResponseEventName {
    #[serde(rename = "started")]
    Started,
    #[serde(rename = "snapshot")]
    Snapshot,
    #[serde(rename = "finished")]
    Finished,
    #[serde(rename = "closed")]
    Closed,
}
/// Supplies native identity and semantic parts to the selected response presenter.
pub struct ToolPkgChatResponseEventPayload {
    /// Identifies the real conversation.
    pub chatId: String,
    /// Identifies the canonical assistant message.
    pub messageTimestamp: i64,
    /// Identifies the selected message revision.
    pub variantIndex: i32,
    /// Contains the complete, ordered semantic snapshot.
    pub parts: Vec<super::chat::ChatMessagePart>,
}
/// Contains one independently displayed bubble and its delay before delivery.
pub struct ToolPkgResponseBubble {
    /// Contains semantic display parts without replacing canonical model history.
    pub parts: Vec<super::chat::ChatMessagePart>,
    /// Waits up to 3000 milliseconds before publishing this bubble.
    pub delayMs: u64,
}
/// Appends only newly stable response bubbles.
pub struct ToolPkgResponsePresentationDelta {
    /// Contains append-only display work, limited to 256 bubbles per response.
    pub bubbles: Vec<ToolPkgResponseBubble>,
}
/// Combines lifecycle metadata with the native semantic response snapshot.
pub struct ToolPkgChatResponseHookEvent {
    /// Carries the lifecycle event and its native response identity.
    pub base_hook_event_base: ToolPkgHookEventBase<ToolPkgChatResponseEventName, ToolPkgChatResponseEventPayload>,
}
/// Return { observe: true } on started to receive snapshots without owning display or delaying completion.
pub struct ToolPkgResponseObservation {
    /// Requests independent read-only delivery through closed.
    pub observe: bool,
}
/// Selects a presenter on started and reserves the original response for message details.
pub struct ToolPkgResponsePresenter {
    /// When true, only the presenter's bubbles appear in the conversation.
    pub bubblesOnly: bool,
}
/// Describes synchronous results of response presentation hooks.
pub enum ToolPkgChatResponseHookOutput {
    Variant1(bool),
    Variant2(ToolPkgResponsePresentationDelta),
    Observation(ToolPkgResponseObservation),
    Presenter(ToolPkgResponsePresenter),
    Variant3(()),
}
/// Supports synchronous or asynchronous response presentation lifecycle callbacks.
pub enum ToolPkgChatResponseHookReturn {
    Variant1(bool),
    Variant2(ToolPkgResponsePresentationDelta),
    Observation(ToolPkgResponseObservation),
    Presenter(ToolPkgResponsePresenter),
    Variant3(()),
    Variant4(JsFuture<ToolPkgChatResponseHookOutput>),
}
/// Registers a generic presenter independent from message persistence notifications.
pub struct ToolPkgChatResponseHookRegistration {
    /// Identifies the response hook within its actual package owner.
    pub id: String,
    /// Activates on started, emits deltas on snapshot and finished, and releases on closed.
    pub function: Arc<dyn Fn(ToolPkgChatResponseHookEvent) -> ToolPkgChatResponseHookReturn + Send + Sync>,
}
/// Names the click event dispatched for a chat message context-menu item.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatMessageMenuItemEventName {
    #[serde(rename = "chat_message_menu_item_click")]
    ChatMessageMenuItemClick,
}
/// Identifies a sender supported by chat message context-menu items.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatMessageSender {
    #[serde(rename = "user")]
    User,
    #[serde(rename = "ai")]
    Ai,
}
/// Identifies persisted transcript rows, including non-interactive context markers.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatHistorySender {
    #[serde(rename = "user")]
    User,
    #[serde(rename = "ai")]
    Ai,
    #[serde(rename = "assistant")]
    Assistant,
    #[serde(rename = "system")]
    System,
    #[serde(rename = "summary")]
    Summary,
    #[serde(rename = "switch")]
    Switch,
    #[serde(rename = "tool")]
    Tool,
    #[serde(rename = "think")]
    Think,
}
/// Names chat runtime state-change notifications.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatRuntimeEventName {
    #[serde(rename = "state_changed")]
    StateChanged,
}
/// Identifies a host chat runtime slot.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatRuntimeSlotName {
    #[serde(rename = "main")]
    Main,
    #[serde(rename = "floating")]
    Floating,
}
/// Identifies one observable chat runtime processing state.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatRuntimeStateName {
    #[serde(rename = "idle")]
    Idle,
    #[serde(rename = "processing")]
    Processing,
    #[serde(rename = "connecting")]
    Connecting,
    #[serde(rename = "receiving")]
    Receiving,
    #[serde(rename = "executing_tool")]
    ExecutingTool,
    #[serde(rename = "tool_progress")]
    ToolProgress,
    #[serde(rename = "processing_tool_result")]
    ProcessingToolResult,
    #[serde(rename = "summarizing")]
    Summarizing,
    #[serde(rename = "executing_plan")]
    ExecutingPlan,
    #[serde(rename = "completed")]
    Completed,
    #[serde(rename = "error")]
    Error,
}
/// Controls chat input handling and optionally supplies replacement text or metadata.
pub struct ToolPkgChatInputHookObjectResult {
    /// Preserves additional JSON properties supplied with this chat input hook object result.
    pub base_json_object: ToolPkgJsonObject,
    /// Controls whether the host allows, blocks, replaces, or consumes chat input.
    pub action: Option<ToolPkgChatInputHookObjectResultAction>,
    /// Contains text produced, replaced, or inspected by this operation.
    pub text: Option<String>,
    /// Provides a user-facing explanation for the hook decision.
    pub message: Option<String>,
    /// Requests that the host clear chat input after handling.
    pub clearInput: Option<bool>,
    /// Carries structured context for later hook stages.
    pub metadata: Option<ToolPkgJsonObject>,
}
/// Enumerates immediate and asynchronous results accepted from a chat input hook.
pub enum ToolPkgChatInputHookReturn {
    Variant1(String),
    Variant2(ToolPkgChatInputHookObjectResult),
    Null,
    Void,
    Variant5(JsFuture<ToolPkgChatInputHookReturnVariant5Output>),
}
/// Names permission, execution, result, and completion stages of a tool call.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgToolLifecycleEventName {
    /// Runs before a tool call is accepted by the execution pipeline.
    #[serde(rename = "tool_call_intercept")]
    ToolCallIntercept,
    #[serde(rename = "tool_call_requested")]
    ToolCallRequested,
    #[serde(rename = "tool_permission_checked")]
    ToolPermissionChecked,
    #[serde(rename = "tool_execution_started")]
    ToolExecutionStarted,
    #[serde(rename = "tool_execution_result")]
    ToolExecutionResult,
    #[serde(rename = "tool_execution_error")]
    ToolExecutionError,
    #[serde(rename = "tool_execution_finished")]
    ToolExecutionFinished,
}
/// Names the stages before and after user-input processing.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgPromptInputEventName {
    #[serde(rename = "before_process")]
    BeforeProcess,
    #[serde(rename = "after_process")]
    AfterProcess,
}
/// Names the stages before and after prompt-history preparation.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgPromptHistoryEventName {
    #[serde(rename = "before_prepare_history")]
    BeforePrepareHistory,
    #[serde(rename = "after_prepare_history")]
    AfterPrepareHistory,
}
/// Names the stages used to assemble a system prompt.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgSystemPromptComposeEventName {
    #[serde(rename = "before_compose_system_prompt")]
    BeforeComposeSystemPrompt,
    #[serde(rename = "compose_system_prompt_sections")]
    ComposeSystemPromptSections,
    #[serde(rename = "after_compose_system_prompt")]
    AfterComposeSystemPrompt,
}
/// Names the stages used to filter and assemble tool prompts.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgToolPromptComposeEventName {
    #[serde(rename = "before_compose_tool_prompt")]
    BeforeComposeToolPrompt,
    #[serde(rename = "filter_tool_prompt_items")]
    FilterToolPromptItems,
    #[serde(rename = "filter_tool_call_tools")]
    FilterToolCallTools,
    #[serde(rename = "after_compose_tool_prompt")]
    AfterComposeToolPrompt,
}
/// Names the final prompt stages before a model request.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgPromptFinalizeEventName {
    #[serde(rename = "before_finalize_prompt")]
    BeforeFinalizePrompt,
    #[serde(rename = "before_send_to_model")]
    BeforeSendToModel,
}
/// Names the stages used to prepare and generate a conversation summary.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgSummaryGenerateEventName {
    #[serde(rename = "before_prepare_summary_prompt")]
    BeforePrepareSummaryPrompt,
    #[serde(rename = "before_send_to_model")]
    BeforeSendToModel,
    #[serde(rename = "after_generate_summary")]
    AfterGenerateSummary,
}
/// Names the event dispatched for a registered Core command.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgCoreCommandEventName {
    #[serde(rename = "core_command")]
    CoreCommand,
}
/// Identifies the role and purpose of one prompt-history turn.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgPromptTurnKind {
    #[serde(rename = "SYSTEM")]
    SYSTEM,
    #[serde(rename = "USER")]
    USER,
    #[serde(rename = "ASSISTANT")]
    ASSISTANT,
    #[serde(rename = "TOOL_CALL")]
    TOOLCALL,
    #[serde(rename = "TOOL_RESULT")]
    TOOLRESULT,
    #[serde(rename = "SUMMARY")]
    SUMMARY,
    #[serde(rename = "SWITCH")]
    SWITCH,
}
/// Contains one typed turn in prepared prompt history.
pub struct ToolPkgPromptTurn {
    /// Identifies the concrete kind of trigger or prompt value.
    pub kind: ToolPkgPromptTurnKind,
    /// Supplies content produced or transformed by the hook.
    pub content: String,
    /// Retains canonical message parts without flattening tool or provider fields into text.
    pub parts: Option<Vec<super::chat::ChatMessagePart>>,
    /// Identifies the tool associated with this event or prompt entry.
    pub toolName: Option<String>,
    /// Carries structured context for later hook stages.
    pub metadata: Option<ToolPkgJsonObject>,
}
/// Identifies the actual chat and selected execution participant without exposing plugin context rules.
#[allow(non_snake_case)]
pub struct ToolPkgExecutionContext {
    /// Preserves additional JSON execution metadata supplied by the host.
    pub base_json_object: ToolPkgJsonObject,
    /// Identifies the real conversation, or explicitly marks a non-chat invocation.
    pub chatId: super::JsNullable<String>,
    /// Identifies the selected execution participant as an opaque plugin key.
    pub participantId: super::JsNullable<String>,
}
/// Exposes only the receiving registered package's current execution context for an actual tool-policy turn.
#[allow(non_snake_case)]
pub struct ToolPkgToolExecutionContext {
    /// Retains the strict JSON-object contract required by enclosing hook metadata.
    pub base_json_object: ToolPkgJsonObject,
    /// Identifies the actual conversation, or an explicitly non-chat execution.
    pub chatId: super::JsNullable<String>,
    /// Identifies the actual selected participant without interpreting its plugin-owned identity.
    pub participantId: super::JsNullable<String>,
    /// Identifies the authenticated registered package receiving this projection.
    pub extensionOwner: String,
    /// Carries only this owner's current in-memory execution data; null explicitly means no contribution.
    pub executionData: super::JsNullable<ToolPkgJsonObject>,
}
/// Carries a required isolated execution context while retaining ordinary prompt metadata fields.
pub struct ToolPkgToolHookMetadata {
    /// Preserves ordinary additional metadata without exposing sibling plugin namespaces.
    pub base_json_object: ToolPkgJsonObject,
    /// Carries the actual native tool context, or explicitly marks a non-chat host invocation.
    pub executionContext: super::JsNullable<ToolPkgToolExecutionContext>,
}
/// Carries contextual metadata shared across prompt hooks.
pub struct ToolPkgHookMetadata {
    /// Preserves additional JSON properties supplied with this hook metadata.
    pub base_json_object: ToolPkgJsonObject,
    /// Carries the exact execution participant selected for this prompt request.
    pub executionContext: Option<ToolPkgExecutionContext>,
    /// Identifies one send preparation across system composition and finalization; absent for independent estimates.
    pub promptPreparationId: Option<String>,
}
/// Carries tool request, permission, execution, and result data.
pub struct ToolPkgToolLifecycleEventPayload {
    /// Carries the actual tool batch context; null explicitly identifies a non-chat host call.
    pub runtimeContext: super::JsNullable<ToolPkgToolExecutionContext>,
    /// Preserves additional JSON properties supplied with this tool lifecycle event payload.
    pub base_json_object: ToolPkgJsonObject,
    /// Identifies the tool associated with this event or prompt entry.
    pub toolName: String,
    /// Contains parameters associated with this tool or route.
    pub parameters: Option<ToolPkgToolLifecycleEventPayloadParameters>,
    /// Provides explanatory text for users or model-facing metadata.
    pub description: Option<String>,
    /// Reports whether tool execution permission was granted.
    pub granted: Option<bool>,
    /// Explains a permission or lifecycle decision.
    pub reason: Option<String>,
    /// Reports whether the operation completed successfully.
    pub success: Option<bool>,
    /// Provides the tool execution error reported by the host.
    pub errorMessage: Option<String>,
    /// Contains the text result returned by the tool.
    pub resultText: Option<String>,
    /// Contains the structured result returned by the tool.
    pub resultJson: Option<ToolPkgJsonValue>,
}
/// Describes one parameter exposed in a model-facing tool prompt.
pub struct ToolPkgToolPromptParameter {
    /// Preserves additional JSON properties supplied with this tool prompt parameter.
    pub base_json_object: ToolPkgJsonObject,
    /// Provides the stable or user-facing name of this tool prompt parameter.
    pub name: String,
    /// Identifies the semantic kind of this value.
    pub r#type: Option<String>,
    /// Provides explanatory text for users or model-facing metadata.
    pub description: String,
    /// Marks whether the model must supply this parameter.
    pub required: Option<bool>,
    /// Provides the parameter value used when none is supplied.
    pub default: Option<ToolPkgJsonPrimitive>,
}
/// Describes one tool entry made available to the model.
pub struct ToolPkgToolPromptItem {
    /// Preserves additional JSON properties supplied with this tool prompt item.
    pub base_json_object: ToolPkgJsonObject,
    /// Groups this tool under a model-facing category.
    pub categoryName: String,
    /// Provides optional text shown before this tool category.
    pub categoryHeader: Option<String>,
    /// Provides optional text shown after this tool category.
    pub categoryFooter: Option<String>,
    /// Provides the stable or user-facing name of this tool prompt item.
    pub name: String,
    /// Provides explanatory text for users or model-facing metadata.
    pub description: String,
    /// Contains parameters associated with this tool or route.
    pub parameters: Option<String>,
    /// Provides extended model-facing details for the tool.
    pub details: Option<String>,
    /// Provides additional model-facing usage guidance.
    pub notes: Option<String>,
    /// Provides machine-readable tool parameter definitions.
    pub parametersStructured: Option<Vec<ToolPkgToolPromptParameter>>,
}
/// Contains prompt fields that a hook may replace for subsequent stages.
pub struct ToolPkgPromptHookObjectResult {
    /// Contains user input before prompt processing.
    pub rawInput: Option<String>,
    /// Contains user input after the current processing stage.
    pub processedInput: Option<String>,
    /// Contains conversation turns available at this hook stage.
    pub chatHistory: Option<Vec<ToolPkgPromptTurn>>,
    /// Contains conversation turns after host preparation.
    pub preparedHistory: Option<Vec<ToolPkgPromptTurn>>,
    /// Contains the system prompt assembled at this hook stage.
    pub systemPrompt: Option<String>,
    /// Contains the model-facing tool prompt at this hook stage.
    pub toolPrompt: Option<String>,
    /// Lists the tools currently available for model invocation.
    pub availableTools: Option<Vec<ToolPkgToolPromptItem>>,
    /// Replaces the sampling and request parameters for this send. Copy the
    /// entries from the event's modelParameters and edit their values; only
    /// before_finalize_prompt and before_send_to_model results apply it.
    pub modelParams: Option<Vec<ToolPkgJsonObject>>,
    /// Carries structured context for later hook stages.
    pub metadata: Option<ToolPkgHookMetadata>,
}
/// Contains summary inputs and output that a hook may replace.
pub struct ToolPkgSummaryHookObjectResult {
    /// Contains conversation turns available at this hook stage.
    pub chatHistory: Option<Vec<ToolPkgPromptTurn>>,
    /// Contains conversation turns after host preparation.
    pub preparedHistory: Option<Vec<ToolPkgPromptTurn>>,
    /// Contains the system prompt assembled at this hook stage.
    pub systemPrompt: Option<String>,
    /// Contains the prompt sent to the model for summarization.
    pub summaryPrompt: Option<String>,
    /// Contains the summary generated at this stage.
    pub summaryResult: Option<String>,
    /// Carries structured context for later hook stages.
    pub metadata: Option<ToolPkgHookMetadata>,
}
/// Carries the current prompt-building state to prompt hooks.
pub struct ToolPkgPromptHookEventPayload {
    /// Names the current prompt or summary processing stage.
    pub stage: Option<String>,
    /// Identifies the conversation associated with the event.
    pub chatId: Option<String>,
    /// Provides the workspace path associated with the conversation.
    pub workspacePath: Option<String>,
    /// Identifies the host function participating in prompt construction.
    pub functionType: Option<String>,
    /// Identifies the prompt-building function active for this hook.
    pub promptFunctionType: Option<String>,
    /// Requests English prompt text from the host pipeline.
    pub useEnglish: Option<bool>,
    /// Indicates whether this request allows model tools during composition and finalization, including estimates.
    pub toolsEnabled: Option<bool>,
    /// Contains user input before prompt processing.
    pub rawInput: Option<String>,
    /// Contains user input after the current processing stage.
    pub processedInput: Option<String>,
    /// Contains conversation turns available at this hook stage.
    pub chatHistory: Option<Vec<ToolPkgPromptTurn>>,
    /// Contains conversation turns after host preparation.
    pub preparedHistory: Option<Vec<ToolPkgPromptTurn>>,
    /// Contains the system prompt assembled at this hook stage.
    pub systemPrompt: Option<String>,
    /// Contains the model-facing tool prompt at this hook stage.
    pub toolPrompt: Option<String>,
    /// Contains model configuration active for this request.
    pub modelParameters: Option<Vec<ToolPkgJsonObject>>,
    /// Lists the tools currently available for model invocation.
    pub availableTools: Option<Vec<ToolPkgToolPromptItem>>,
    /// Carries structured context for later hook stages.
    pub metadata: Option<ToolPkgHookMetadata>,
}

/// Carries the actual tool-prompt policy state and its required owner-isolated execution context.
pub struct ToolPkgToolPromptHookEventPayload {
    /// Names the current prompt or summary processing stage.
    pub stage: Option<String>,
    /// Identifies the conversation associated with the event.
    pub chatId: Option<String>,
    /// Provides the workspace path associated with the conversation.
    pub workspacePath: Option<String>,
    /// Identifies the host function participating in prompt construction.
    pub functionType: Option<String>,
    /// Identifies the prompt-building function active for this hook.
    pub promptFunctionType: Option<String>,
    /// Requests English prompt text from the host pipeline.
    pub useEnglish: Option<bool>,
    /// Indicates whether the request allows model tools.
    pub toolsEnabled: Option<bool>,
    /// Contains user input before prompt processing.
    pub rawInput: Option<String>,
    /// Contains user input after the current processing stage.
    pub processedInput: Option<String>,
    /// Contains conversation turns available at this hook stage.
    pub chatHistory: Option<Vec<ToolPkgPromptTurn>>,
    /// Contains conversation turns after host preparation.
    pub preparedHistory: Option<Vec<ToolPkgPromptTurn>>,
    /// Contains the system prompt assembled at this hook stage.
    pub systemPrompt: Option<String>,
    /// Contains the model-facing tool prompt at this hook stage.
    pub toolPrompt: Option<String>,
    /// Contains model configuration active for this request.
    pub modelParameters: Option<Vec<ToolPkgJsonObject>>,
    /// Lists the tools currently available for model invocation.
    pub availableTools: Option<Vec<ToolPkgToolPromptItem>>,
    /// Carries structured context for later hook stages.
    pub metadata: ToolPkgToolHookMetadata,
}
/// Carries the current summary-generation state to summary hooks.
pub struct ToolPkgSummaryGenerateEventPayload {
    /// Names the current prompt or summary processing stage.
    pub stage: Option<String>,
    /// Identifies the host function participating in prompt construction.
    pub functionType: Option<String>,
    /// Requests English prompt text from the host pipeline.
    pub useEnglish: Option<bool>,
    /// Contains the summary from the preceding summarization cycle.
    pub previousSummary: Option<String>,
    /// Contains conversation turns available at this hook stage.
    pub chatHistory: Option<Vec<ToolPkgPromptTurn>>,
    /// Contains conversation turns after host preparation.
    pub preparedHistory: Option<Vec<ToolPkgPromptTurn>>,
    /// Contains the system prompt assembled at this hook stage.
    pub systemPrompt: Option<String>,
    /// Contains the prompt sent to the model for summarization.
    pub summaryPrompt: Option<String>,
    /// Contains the summary generated at this stage.
    pub summaryResult: Option<String>,
    /// Contains model configuration active for this request.
    pub modelParameters: Option<Vec<ToolPkgJsonObject>>,
    /// Carries structured context for later hook stages.
    pub metadata: Option<ToolPkgHookMetadata>,
}
/// Carries arguments supplied to a registered Core command.
pub struct ToolPkgCoreCommandEventPayload {
    /// Identifies the command registration selected by the host.
    pub commandId: String,
    /// Contains the command name entered by the user.
    pub commandName: String,
    /// Contains parsed command arguments without the command name.
    pub args: Vec<String>,
    /// Reports whether the caller requested structured JSON output.
    pub json: bool,
    /// Identifies the conversation displayed by an interactive command host.
    pub chatId: Option<String>,
}
/// Selects an explicit interception decision with an exact wire discriminator.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgToolLifecycleAction {
    /// Permits this intercepted call to continue through the host permission system.
    #[serde(rename = "allow")]
    Allow,
    /// Blocks this intercepted call with the supplied nonblank reason.
    #[serde(rename = "block")]
    Block,
}
/// Enumerates immediate and asynchronous results accepted from a tool lifecycle hook.
pub struct ToolPkgToolLifecycleHookObjectResult {
    /// Selects whether the intercepted tool call may continue.
    pub action: ToolPkgToolLifecycleAction,
    /// Explains why the intercepted tool call was blocked.
    pub reason: Option<String>,
}
/// Enumerates immediate and asynchronous results accepted from a tool lifecycle hook.
pub enum ToolPkgToolLifecycleHookReturn {
    Variant1(ToolPkgToolLifecycleHookObjectResult),
    Variant2(()),
    Variant3(JsFuture<ToolPkgToolLifecycleHookReturnVariant3Output>),
}
/// Enumerates asynchronous results accepted from a tool lifecycle hook.
pub enum ToolPkgToolLifecycleHookReturnVariant3Output {
    Variant1(ToolPkgToolLifecycleHookObjectResult),
    Variant2(()),
}
/// Enumerates immediate and asynchronous results accepted from a prompt input hook.
pub enum ToolPkgPromptInputHookReturn {
    Variant1(String),
    Variant2(ToolPkgPromptHookObjectResult),
    Null,
    Void,
    Variant5(JsFuture<ToolPkgPromptInputHookReturnVariant5Output>),
}
/// Enumerates immediate and asynchronous results accepted from a prompt history hook.
pub enum ToolPkgPromptHistoryHookReturn {
    Variant1(Vec<ToolPkgPromptTurn>),
    Variant2(ToolPkgPromptHookObjectResult),
    Null,
    Void,
    Variant5(JsFuture<ToolPkgPromptHistoryHookReturnVariant5Output>),
}
/// Enumerates immediate and asynchronous results accepted from a system prompt compose hook.
pub enum ToolPkgSystemPromptComposeHookReturn {
    Variant1(String),
    Variant2(ToolPkgPromptHookObjectResult),
    Null,
    Void,
    Variant5(JsFuture<ToolPkgSystemPromptComposeHookReturnVariant5Output>),
}
/// Enumerates immediate and asynchronous results accepted from a tool prompt compose hook.
pub enum ToolPkgToolPromptComposeHookReturn {
    Variant1(String),
    Variant2(ToolPkgPromptHookObjectResult),
    Null,
    Void,
    Variant5(JsFuture<ToolPkgToolPromptComposeHookReturnVariant5Output>),
}
/// Enumerates immediate and asynchronous results accepted from a prompt finalize hook.
pub enum ToolPkgPromptFinalizeHookReturn {
    Variant1(String),
    Variant2(Vec<ToolPkgPromptTurn>),
    Variant3(ToolPkgPromptHookObjectResult),
    Null,
    Void,
    Variant6(JsFuture<ToolPkgPromptFinalizeHookReturnVariant6Output>),
}
/// Enumerates immediate and asynchronous results accepted from a summary generate hook.
pub enum ToolPkgSummaryGenerateHookReturn {
    Variant1(String),
    Variant2(ToolPkgSummaryHookObjectResult),
    Null,
    Void,
    Variant5(JsFuture<ToolPkgSummaryGenerateHookReturnVariant5Output>),
}
/// Describes one choice that submits arguments to the same registered command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolPkgCoreCommandChoice {
    /// Displays the choice and provides its searchable text.
    pub label: String,
    /// Supplies the arguments to the original command after confirmation.
    pub args: Vec<String>,
    /// Marks the current choice when the list opens.
    pub selected: bool,
}
/// Describes a searchable list returned by a registered command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolPkgCoreCommandPicker {
    /// Provides the visible title for the selection.
    pub title: String,
    /// Provides choices in their preferred display order.
    pub choices: Vec<ToolPkgCoreCommandChoice>,
}
/// Contains text and structured output returned by a Core command handler.
pub struct ToolPkgCoreCommandResult {
    /// Contains text displayed as standard output.
    pub stdout: Option<String>,
    /// Contains text displayed as standard error.
    pub stderr: Option<String>,
    /// Contains the structured result used by JSON command invocations.
    pub json: Option<ToolPkgJsonValue>,
    /// Presents an interactive list to hosts that support command pickers.
    pub picker: Option<ToolPkgCoreCommandPicker>,
}
/// Accepts a Core command result immediately or asynchronously.
pub enum ToolPkgCoreCommandHandlerOutput {
    Variant1(ToolPkgCoreCommandResult),
    Variant2(JsFuture<ToolPkgCoreCommandResult>),
}
/// Callback invoked when an application or activity lifecycle event is dispatched.
pub type ToolPkgAppLifecycleHookHandler =
    Arc<dyn Fn(ToolPkgAppLifecycleHookEvent) -> ToolPkgAppLifecycleHookReturn + Send + Sync>;
/// Callback invoked when a message processing event is dispatched.
pub type ToolPkgMessageProcessingHookHandler = Arc<
    dyn Fn(ToolPkgMessageProcessingHookEvent) -> ToolPkgMessageProcessingHookHandlerOutput
        + Send
        + Sync,
>;
/// Callback invoked when the host requests rendering for a registered XML tag.
pub type ToolPkgXmlRenderHookHandler =
    Arc<dyn Fn(ToolPkgXmlRenderHookEvent) -> ToolPkgXmlRenderHookReturn + Send + Sync>;
/// Callback invoked when input-menu toggles are requested or changed.
pub type ToolPkgInputMenuToggleHookHandler =
    Arc<dyn Fn(ToolPkgInputMenuToggleHookEvent) -> ToolPkgInputMenuToggleHookReturn + Send + Sync>;
/// Callback invoked when a chat input event is dispatched.
pub type ToolPkgChatInputHookHandler =
    Arc<dyn Fn(ToolPkgChatInputHookEvent) -> ToolPkgChatInputHookReturn + Send + Sync>;
/// Callback invoked after a chat message is persisted.
pub type ToolPkgChatMessageHookHandler =
    Arc<dyn Fn(ToolPkgChatMessageHookEvent) -> ToolPkgHookReturn + Send + Sync>;
/// Callback invoked when a chat message context-menu item is selected.
/// @since ToolPkg API 2.0.0
pub type ToolPkgChatMessageMenuItemHandler = Arc<
    dyn Fn(ToolPkgChatMessageMenuItemHookEvent) -> ToolPkgChatMessageMenuItemHookReturn
        + Send
        + Sync,
>;
/// Callback invoked when a chat runtime state changes.
/// @since ToolPkg API 2.0.0
pub type ToolPkgChatRuntimeHookHandler =
    Arc<dyn Fn(ToolPkgChatRuntimeHookEvent) -> ToolPkgHookReturn + Send + Sync>;
/// Callback invoked when a navigation entry action event is dispatched.
pub type ToolPkgNavigationEntryActionHookHandler =
    Arc<dyn Fn(ToolPkgNavigationEntryActionHookEvent) -> ToolPkgHookReturn + Send + Sync>;
/// Callback invoked when a tool lifecycle event is dispatched.
pub type ToolPkgToolLifecycleHookHandler =
    Arc<dyn Fn(ToolPkgToolLifecycleHookEvent) -> ToolPkgToolLifecycleHookReturn + Send + Sync>;
/// Callback invoked when a prompt input event is dispatched.
pub type ToolPkgPromptInputHookHandler =
    Arc<dyn Fn(ToolPkgPromptInputHookEvent) -> ToolPkgPromptInputHookReturn + Send + Sync>;
/// Callback invoked when a prompt history event is dispatched.
pub type ToolPkgPromptHistoryHookHandler =
    Arc<dyn Fn(ToolPkgPromptHistoryHookEvent) -> ToolPkgPromptHistoryHookReturn + Send + Sync>;
/// Callback invoked when a prompt estimate history event is dispatched.
pub type ToolPkgPromptEstimateHistoryHookHandler = Arc<
    dyn Fn(ToolPkgPromptEstimateHistoryHookEvent) -> ToolPkgPromptHistoryHookReturn + Send + Sync,
>;
/// Callback invoked when a system prompt compose event is dispatched.
pub type ToolPkgSystemPromptComposeHookHandler = Arc<
    dyn Fn(ToolPkgSystemPromptComposeHookEvent) -> ToolPkgSystemPromptComposeHookReturn
        + Send
        + Sync,
>;
/// Callback invoked when a tool prompt compose event is dispatched.
pub type ToolPkgToolPromptComposeHookHandler = Arc<
    dyn Fn(ToolPkgToolPromptComposeHookEvent) -> ToolPkgToolPromptComposeHookReturn + Send + Sync,
>;
/// Callback invoked when a prompt finalize event is dispatched.
pub type ToolPkgPromptFinalizeHookHandler =
    Arc<dyn Fn(ToolPkgPromptFinalizeHookEvent) -> ToolPkgPromptFinalizeHookReturn + Send + Sync>;
/// Callback invoked when a prompt estimate finalize event is dispatched.
pub type ToolPkgPromptEstimateFinalizeHookHandler = Arc<
    dyn Fn(ToolPkgPromptEstimateFinalizeHookEvent) -> ToolPkgPromptFinalizeHookReturn + Send + Sync,
>;
/// Callback invoked when a summary generate event is dispatched.
pub type ToolPkgSummaryGenerateHookHandler =
    Arc<dyn Fn(ToolPkgSummaryGenerateHookEvent) -> ToolPkgSummaryGenerateHookReturn + Send + Sync>;
/// Callback invoked when the host executes a registered Core command.
pub type ToolPkgCoreCommandHandler =
    Arc<dyn Fn(ToolPkgCoreCommandHookEvent) -> ToolPkgCoreCommandHandlerOutput + Send + Sync>;
/// Callback invoked when a dependent ToolPkg manifest extension is delivered.
pub type ToolPkgManifestExtensionHookHandler =
    Arc<dyn Fn(ToolPkgManifestExtensionHookEvent) -> ToolPkgHookReturn + Send + Sync>;
/// Carries a hook discriminator, typed payload, package identity, and dispatch metadata.
pub struct ToolPkgHookEventBase<TEventName, TPayload> {
    /// Identifies the hook event being dispatched.
    pub event: TEventName,
    /// Repeats the typed event name for handler-friendly access.
    pub eventName: TEventName,
    /// Contains data specific to the dispatched event.
    pub eventPayload: TPayload,
    /// Identifies the ToolPkg package that dispatched the hook.
    pub toolPkgId: Option<String>,
    /// Identifies the ToolPkg container that dispatched the hook.
    pub containerPackageName: Option<String>,
    /// Identifies the plugin function selected for dispatch.
    pub functionName: Option<String>,
    /// Identifies the plugin that owns the hook.
    pub pluginId: Option<String>,
    /// Identifies the registered hook that received the event.
    pub hookId: Option<String>,
    /// Records when the hook was dispatched, in epoch milliseconds.
    pub timestampMs: Option<f64>,
}
/// Carries app lifecycle data supplied when the event is dispatched.
pub struct ToolPkgAppLifecycleEventPayload {
    /// Preserves additional JSON properties supplied with this app lifecycle event payload.
    pub base_json_object: ToolPkgJsonObject,
    /// Carries host-specific data without a dedicated field.
    pub extras: Option<ToolPkgJsonObject>,
}
/// Carries message processing data supplied when the event is dispatched.
pub struct ToolPkgMessageProcessingEventPayload {
    /// Identifies the conversation associated with the event.
    pub chatId: Option<String>,
    /// Contains the message text being processed.
    pub messageContent: Option<String>,
    /// Contains conversation turns available at this hook stage.
    pub chatHistory: Option<Vec<ToolPkgPromptTurn>>,
    /// Provides the workspace path associated with the conversation.
    pub workspacePath: Option<String>,
    /// Provides the maximum token budget for message processing.
    pub maxTokens: Option<f64>,
    /// Provides the token-usage threshold for message processing.
    pub tokenUsageThreshold: Option<f64>,
    /// Requests match detection without applying message changes.
    pub probeOnly: Option<bool>,
    /// Correlates this event with a specific execution attempt.
    pub executionId: Option<String>,
}
/// Carries XML render data supplied when the event is dispatched.
pub struct ToolPkgXmlRenderEventPayload {
    /// Preserves additional JSON properties supplied with this XML render event payload.
    pub base_json_object: ToolPkgJsonObject,
    /// Contains the XML fragment supplied to the renderer.
    pub xmlContent: Option<String>,
    /// Identifies the XML tag currently being rendered.
    pub tagName: Option<String>,
    /// Identifies the conversation that owns the rendered XML block.
    pub chatId: Option<String>,
}
/// Carries data from one manifest extension declared by a dependent ToolPkg.
pub struct ToolPkgManifestExtensionEventPayload {
    /// Identifies the manifest extension key selected for dispatch.
    pub extensionKey: String,
    /// Identifies the ToolPkg that declared the extension.
    pub sourceToolPkgId: String,
    /// Contains the source ToolPkg version.
    pub sourceVersion: String,
    /// Contains the selected manifest extension value.
    pub extension: ToolPkgJsonValue,
    /// Contains every extension field declared by the source manifest.
    pub manifestExtensions: ToolPkgJsonObject,
}
/// Carries input menu toggle data supplied when the event is dispatched.
pub struct ToolPkgInputMenuToggleEventPayload {
    /// Preserves additional JSON properties supplied with this input menu toggle event payload.
    pub base_json_object: ToolPkgJsonObject,
    /// Selects whether toggle definitions are requested or a toggle is changed.
    pub action: Option<ToolPkgInputMenuToggleEventPayloadAction>,
    /// Identifies the input-menu toggle being changed.
    pub toggleId: Option<String>,
    /// Identifies the conversation associated with the event.
    pub chatId: Option<String>,
    /// Identifies the runtime that owns or emitted this value.
    pub runtime: Option<String>,
}
/// Keeps complete canonical attachment fields compatible with the hook's JSON-object envelope.
pub struct ToolPkgChatInputAttachment {
    /// Reuses the exact existing Chat attachment contract without copying its fields.
    pub member_1: super::chat::ChatSendAttachment,
    /// Requires the structured attachment to remain a JSON object inside the generic hook payload.
    pub member_2: ToolPkgJsonObject,
}
/// Carries chat input data supplied when the event is dispatched.
pub struct ToolPkgChatInputEventPayload {
    /// Preserves additional JSON properties supplied with this chat input event payload.
    pub base_json_object: ToolPkgJsonObject,
    /// Identifies the conversation associated with the event.
    pub chatId: Option<String>,
    /// Identifies the actual runtime slot supported by the current Chat send contract.
    pub runtime: JsNullable<super::chat::ChatRuntime>,
    /// Preserves the originating request's completion-notification policy.
    pub notifyReply: bool,
    /// Carries complete host attachments for authoritative submit events; count-only notifications contain null.
    pub attachments: JsNullable<Vec<ToolPkgChatInputAttachment>>,
    /// Identifies the exact persisted reply target, or null when no reply was requested.
    pub replyToMessageTimestamp: JsNullable<i64>,
    /// Contains text produced, replaced, or inspected by this operation.
    pub text: Option<String>,
    /// Provides the start offset of the text selection.
    pub selectionStart: Option<f64>,
    /// Provides the exclusive end offset of the text selection.
    pub selectionEnd: Option<f64>,
    /// Reports whether chat input includes attachments.
    pub hasAttachments: Option<bool>,
    /// Reports how many attachments accompany the chat input.
    pub attachmentCount: Option<f64>,
    /// Reports whether the chat is processing a request.
    pub isProcessing: Option<bool>,
    /// Indicates whether model tools are enabled when submission is requested.
    pub toolsEnabled: Option<bool>,
    /// Identifies the active chat input mode.
    pub inputStyle: Option<ToolPkgChatInputEventPayloadInputStyle>,
    /// Identifies where this value originated.
    pub source: Option<ToolPkgChatInputEventPayloadSource>,
    /// Identifies the action that submitted chat input.
    pub submitSource: Option<ToolPkgChatInputEventPayloadSubmitSource>,
}
/// Carries chat view data supplied when the event is dispatched.
pub struct ToolPkgChatViewEventPayload {
    /// Preserves additional JSON properties supplied with this chat view event payload.
    pub base_json_object: ToolPkgJsonObject,
    /// Identifies the chat view that emitted the event.
    pub viewId: Option<String>,
    /// Identifies the conversation associated with the event.
    pub chatId: Option<String>,
    /// Provides the workspace path associated with the conversation.
    pub workspacePath: Option<String>,
    /// Contains serialized workspace environment data.
    pub workspaceEnv: Option<String>,
    /// Identifies the runtime that owns or emitted this value.
    pub runtime: Option<String>,
    /// Provides primary text displayed by the host UI.
    pub title: Option<String>,
}
/// Carries a persisted chat message supplied after storage succeeds.
pub struct ToolPkgChatMessageEventPayload {
    /// Preserves additional JSON properties supplied with this chat message event payload.
    pub base_json_object: ToolPkgJsonObject,
    /// Identifies the conversation associated with the event.
    pub chatId: Option<String>,
    /// Identifies the persisted message by its message timestamp.
    pub timestamp: Option<f64>,
    /// Identifies the message source stored by the host.
    pub sender: Option<ToolPkgChatHistorySender>,
    /// Provides the display role name associated with the message.
    pub roleName: Option<String>,
    /// Contains the persisted message content.
    pub content: Option<String>,
    /// Records when assistant generation completed, in epoch milliseconds.
    pub completedAt: Option<f64>,
    /// Identifies the provider used for the message when available.
    pub provider: Option<String>,
    /// Identifies the model used for the message when available.
    pub modelName: Option<String>,
    /// Stores prompt token usage associated with the message.
    pub inputTokens: Option<i64>,
    /// Stores completion token usage associated with the message.
    pub outputTokens: Option<i64>,
    /// Stores cached prompt token usage associated with the message.
    pub cachedInputTokens: Option<i64>,
    /// Records when the model request was sent, in epoch milliseconds.
    pub sentAt: Option<f64>,
    /// Records model output duration in milliseconds.
    pub outputDurationMs: Option<f64>,
    /// Records model wait duration in milliseconds.
    pub waitDurationMs: Option<f64>,
    /// Identifies how the message is displayed by the host.
    pub displayMode: Option<String>,
    /// Identifies the selected variant index for this timestamp.
    pub selectedVariantIndex: Option<f64>,
    /// Reports whether the user marked the message as favorite.
    pub isFavorite: Option<bool>,
}
/// Describes a chat message supplied to one context-menu item invocation.
/// @since ToolPkg API 2.0.0
pub struct ToolPkgChatMessageSnapshot {
    /// Preserves additional JSON properties supplied with this chat message snapshot.
    pub base_json_object: ToolPkgJsonObject,
    /// Identifies the persisted message by timestamp.
    pub timestamp: f64,
    /// Identifies the message sender.
    pub sender: ToolPkgChatHistorySender,
    /// Provides the display role name associated with the message.
    pub roleName: String,
    /// Contains the persisted message content.
    pub content: String,
    /// Records when assistant generation completed.
    pub completedAt: f64,
    /// Identifies the provider used for the message.
    pub provider: String,
    /// Identifies the model used for the message.
    pub modelName: String,
    /// Stores prompt token usage associated with the message.
    pub inputTokens: i64,
    /// Stores completion token usage associated with the message.
    pub outputTokens: i64,
    /// Stores cached prompt token usage associated with the message.
    pub cachedInputTokens: i64,
    /// Records when the model request was sent.
    pub sentAt: f64,
    /// Records model output duration in milliseconds.
    pub outputDurationMs: f64,
    /// Records model wait duration in milliseconds.
    pub waitDurationMs: f64,
    /// Identifies how the message is displayed by the host.
    pub displayMode: String,
    /// Identifies the selected variant index for this timestamp.
    pub selectedVariantIndex: f64,
    /// Reports the number of variants stored for this timestamp.
    pub variantCount: f64,
    /// Reports whether the user marked the message as favorite.
    pub isFavorite: bool,
}
/// Carries data supplied when a chat message context-menu item is selected.
/// @since ToolPkg API 2.0.0
pub struct ToolPkgChatMessageMenuItemEventPayload {
    /// Preserves additional JSON properties supplied with this context-menu event payload.
    pub base_json_object: ToolPkgJsonObject,
    /// Identifies the context-menu action.
    pub action: ToolPkgChatMessageMenuItemEventName,
    /// Identifies the conversation associated with the message.
    pub chatId: String,
    /// Identifies the message position in the currently rendered conversation.
    pub messageIndex: f64,
    /// Identifies the selected context-menu item.
    pub menuItemId: String,
    /// Contains the selected message snapshot.
    pub message: ToolPkgChatMessageSnapshot,
}
/// Describes dynamic dialog data returned by a context-menu item handler.
/// @since ToolPkg API 2.0.0
pub struct ToolPkgChatMessageMenuItemDialogResult {
    /// Preserves additional JSON properties supplied with this dialog result.
    pub base_json_object: ToolPkgJsonObject,
    /// Provides a dialog title that overrides the registered title.
    pub title: Option<String>,
    /// Carries mutable screen state.
    pub state: Option<ToolPkgJsonObject>,
    /// Carries module metadata consumed by the host renderer.
    pub moduleSpec: Option<ToolPkgJsonObject>,
}
/// Describes the result returned by a context-menu item handler.
/// @since ToolPkg API 2.0.0
pub struct ToolPkgChatMessageMenuItemResult {
    /// Preserves additional JSON properties supplied with this context-menu result.
    pub base_json_object: ToolPkgJsonObject,
    /// Supplies dynamic dialog state for the registered dialog surface.
    pub dialog: Option<ToolPkgChatMessageMenuItemDialogResult>,
}
/// Accepts an object result or no result from a context-menu item handler.
/// @since ToolPkg API 2.0.0
pub enum ToolPkgChatMessageMenuItemReturnValue {
    Variant1(ToolPkgChatMessageMenuItemResult),
    Null,
    Void,
}
/// Accepts an immediate or asynchronous result from a context-menu item handler.
/// @since ToolPkg API 2.0.0
pub enum ToolPkgChatMessageMenuItemHookReturn {
    Variant1(ToolPkgChatMessageMenuItemReturnValue),
    Variant2(JsFuture<ToolPkgChatMessageMenuItemReturnValue>),
}
/// Carries chat runtime data supplied when a runtime state changes.
/// @since ToolPkg API 2.0.0
pub struct ToolPkgChatRuntimeEventPayload {
    /// Preserves additional JSON properties supplied with this runtime event payload.
    pub base_json_object: ToolPkgJsonObject,
    /// Identifies the conversation whose state changed.
    pub chatId: String,
    /// Title of the real work item owned by this execution, when available.
    pub taskTitle: Option<String>,
    /// Actual model response rounds in the current execution; not tool invocation count.
    pub currentRound: f64,
    /// Identifies the runtime slot that owns the chat.
    pub slot: ToolPkgChatRuntimeSlotName,
    /// Identifies the current observable processing state.
    pub state: ToolPkgChatRuntimeStateName,
    /// Provides optional display text from the processing state.
    pub message: Option<String>,
    /// Identifies the tool named by the processing state.
    pub toolName: Option<String>,
    /// Reports tool execution progress when available.
    pub progress: Option<f64>,
    /// Reports whether the runtime is actively processing work.
    pub isActive: bool,
    /// Lists chat identifiers with active work.
    pub activeChatIds: Vec<String>,
    /// Reports tool invocations made in the current turn.
    pub currentTurnToolInvocationCount: f64,
    /// Reports known active conversation count.
    pub activeConversationCount: f64,
    /// Reports tool invocations accumulated by the current session.
    pub currentSessionToolCount: f64,
    /// Records the event timestamp in epoch milliseconds.
    pub timestamp: f64,
}
/// Carries navigation entry action data supplied when the event is dispatched.
pub struct ToolPkgNavigationEntryActionEventPayload {
    /// Preserves additional JSON properties supplied with this navigation entry action event payload.
    pub base_json_object: ToolPkgJsonObject,
    /// Identifies the navigation entry that emitted the action.
    pub entryId: Option<String>,
    /// Identifies the route opened by this contribution.
    pub routeId: Option<String>,
    /// Selects the host navigation surface containing this entry.
    pub surface: Option<String>,
    /// Provides primary text displayed by the host UI.
    pub title: Option<String>,
    /// Provides explanatory text for users or model-facing metadata.
    pub description: Option<String>,
}
/// Combines shared dispatch metadata with an application lifecycle payload.
pub struct ToolPkgAppLifecycleHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this app lifecycle hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgAppLifecycleEvent, ToolPkgAppLifecycleEventPayload>,
}
/// Combines shared dispatch metadata with the typed payload for a message processing hook.
pub struct ToolPkgMessageProcessingHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this message processing hook event.
    pub base_hook_event_base: ToolPkgHookEventBase<
        ToolPkgMessageProcessingHookEventBaseType1,
        ToolPkgMessageProcessingEventPayload,
    >,
}
/// Combines shared dispatch metadata with an XML-render payload.
pub struct ToolPkgXmlRenderHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this XML render hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgXmlRenderHookEventBaseType1, ToolPkgXmlRenderEventPayload>,
}
/// Combines shared dispatch metadata with an input-menu-toggle payload.
pub struct ToolPkgInputMenuToggleHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this input menu toggle hook event.
    pub base_hook_event_base: ToolPkgHookEventBase<
        ToolPkgInputMenuToggleHookEventBaseType1,
        ToolPkgInputMenuToggleEventPayload,
    >,
}
/// Combines shared dispatch metadata with the typed payload for a chat input hook.
pub struct ToolPkgChatInputHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this chat input hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgChatInputEventName, ToolPkgChatInputEventPayload>,
}
/// Combines shared dispatch metadata with the typed payload for a chat view hook.
pub struct ToolPkgChatViewHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this chat view hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgChatViewEventName, ToolPkgChatViewEventPayload>,
}
/// Identifies awaited chat creation and destructive history lifecycle events.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatLifecycleEventName {
    /// Runs before chat configuration resolution and transactional persistence.
    #[serde(rename = "before_create")]
    BeforeCreate,
    /// Stops plugin-owned work before native history is truncated.
    #[serde(rename = "before_history_truncate")]
    BeforeHistoryTruncate,
}
/// Identifies whether the draft creates a new conversation or branches from an existing message.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatCreationKind {
    /// Creates a genuinely new conversation draft.
    #[serde(rename = "new")]
    New,
    /// Creates a branch draft from the specified source conversation and timestamp.
    #[serde(rename = "branch")]
    Branch,
}
/// Contains only generic, not yet persisted conversation draft identity.
pub struct ToolPkgChatCreationChat {
    /// Identifies the actual allocated draft.
    pub id: String,
    /// Contains the draft's generic title.
    pub title: String,
    /// Identifies its workspace or explicitly contains null.
    pub workspaceId: super::JsNullable<String>,
    /// Identifies its parent conversation or explicitly contains null.
    pub parentChatId: super::JsNullable<String>,
}
/// Supplies the isolated lifecycle input for exactly one real registered package owner.
pub struct ToolPkgChatLifecycleEventPayload {
    /// Contains the exact before-create lifecycle discriminator.
    pub eventName: ToolPkgChatLifecycleEventName,
    /// Distinguishes new conversation and branch drafts.
    pub creationKind: ToolPkgChatCreationKind,
    /// Contains only generic allocated draft fields, before resolution or persistence.
    pub chat: ToolPkgChatCreationChat,
    /// Identifies the source conversation or explicitly contains null.
    pub sourceChatId: super::JsNullable<String>,
    /// Identifies the source message timestamp or explicitly contains null.
    pub sourceMessageTimestamp: super::JsNullable<f64>,
    /// Contains explicitly supplied opaque plugin input or null.
    pub input: super::JsNullable<ToolPkgJsonObject>,
    /// Contains only this registered owner's source namespace, never the complete extension map.
    pub sourceExtension: super::JsNullable<ToolPkgJsonObject>,
}
/// Supplies the exact persisted history boundary before native truncation.
pub struct ToolPkgChatHistoryTruncatePayload {
    /// Identifies the before-history-truncate lifecycle stage.
    pub eventName: ToolPkgChatLifecycleEventName,
    /// Identifies the conversation whose history will change.
    pub chatId: String,
    /// Identifies the first message removed by the requested truncation.
    pub firstDeletedMessageTimestamp: f64,
}
/// Distinguishes creation input from an explicit destructive history boundary.
pub enum ToolPkgChatLifecyclePayload {
    /// Supplies an isolated creation draft.
    Variant1(ToolPkgChatLifecycleEventPayload),
    /// Supplies a persisted conversation and exact truncation boundary.
    Variant2(ToolPkgChatHistoryTruncatePayload),
}
/// Combines existing ToolPkg execution metadata with the typed lifecycle payload.
pub struct ToolPkgChatLifecycleHookEvent {
    /// Supplies the same typed hook envelope used by the actual main hook executor.
    pub base_hook_event_base: ToolPkgHookEventBase<ToolPkgChatLifecycleEventName, ToolPkgChatLifecyclePayload>,
}
/// Requires an explicit extension object or null; null and undefined are not valid top-level results.
pub struct ToolPkgChatLifecycleHookResult {
    /// Contains this plugin's new namespace data; the host supplies its authenticated owner key.
    pub extension: super::JsNullable<ToolPkgJsonObject>,
}
/// Allows only the strict lifecycle result, immediately or after awaited asynchronous completion.
pub enum ToolPkgChatLifecycleHookReturn {
    /// Returns an explicit strict result without an asynchronous operation.
    Variant1(ToolPkgChatLifecycleHookResult),
    /// Awaits the strict result without allowing void, null or undefined completion.
    Variant2(JsFuture<ToolPkgChatLifecycleHookResult>),
}
/// Handles creation synchronously with respect to configuration resolution and database commit.
pub type ToolPkgChatLifecycleHookHandler = Arc<dyn Fn(ToolPkgChatLifecycleHookEvent) -> ToolPkgChatLifecycleHookReturn + Send + Sync>;
/// Declares at most one creation handler per actual package owner.
pub struct ToolPkgChatLifecycleHookRegistration {
    /// Identifies this registration within its real package owner.
    pub id: String,
    /// References an exported or durable module-backed lifecycle handler.
    pub function: ToolPkgChatLifecycleHookHandler,
}

/// Combines shared dispatch metadata with the typed payload for a chat message hook.
pub struct ToolPkgChatMessageHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this chat message hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgChatMessageEventName, ToolPkgChatMessageEventPayload>,
}
/// Combines shared dispatch metadata with a chat message context-menu event.
/// @since ToolPkg API 2.0.0
pub struct ToolPkgChatMessageMenuItemHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this context-menu event.
    pub base_hook_event_base: ToolPkgHookEventBase<
        ToolPkgChatMessageMenuItemEventName,
        ToolPkgChatMessageMenuItemEventPayload,
    >,
}
/// Combines shared dispatch metadata with a chat runtime state-change event.
/// @since ToolPkg API 2.0.0
pub struct ToolPkgChatRuntimeHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this runtime event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgChatRuntimeEventName, ToolPkgChatRuntimeEventPayload>,
}
/// Combines shared dispatch metadata with the typed payload for a navigation entry action hook.
pub struct ToolPkgNavigationEntryActionHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this navigation entry action hook event.
    pub base_hook_event_base: ToolPkgHookEventBase<
        ToolPkgNavigationEntryActionHookEventBaseType1,
        ToolPkgNavigationEntryActionEventPayload,
    >,
}
/// Combines shared dispatch metadata with the typed payload for a tool lifecycle hook.
pub struct ToolPkgToolLifecycleHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this tool lifecycle hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgToolLifecycleEventName, ToolPkgToolLifecycleEventPayload>,
}
/// Combines shared dispatch metadata with the typed payload for a prompt input hook.
pub struct ToolPkgPromptInputHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this prompt input hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgPromptInputEventName, ToolPkgPromptHookEventPayload>,
}
/// Combines shared dispatch metadata with the typed payload for a prompt history hook.
pub struct ToolPkgPromptHistoryHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this prompt history hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgPromptHistoryEventName, ToolPkgPromptHookEventPayload>,
}
/// Combines shared dispatch metadata with the typed payload for a prompt estimate history hook.
pub struct ToolPkgPromptEstimateHistoryHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this prompt estimate history hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgPromptHistoryEventName, ToolPkgPromptHookEventPayload>,
}
/// Combines shared dispatch metadata with the typed payload for a system prompt compose hook.
pub struct ToolPkgSystemPromptComposeHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this system prompt compose hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgSystemPromptComposeEventName, ToolPkgPromptHookEventPayload>,
}
/// Combines shared dispatch metadata with the typed payload for a tool prompt compose hook.
pub struct ToolPkgToolPromptComposeHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this tool prompt compose hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgToolPromptComposeEventName, ToolPkgToolPromptHookEventPayload>,
}
/// Combines shared dispatch metadata with the typed payload for a prompt finalize hook.
pub struct ToolPkgPromptFinalizeHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this prompt finalize hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgPromptFinalizeEventName, ToolPkgPromptHookEventPayload>,
}
/// Combines shared dispatch metadata with the typed payload for a prompt estimate finalize hook.
pub struct ToolPkgPromptEstimateFinalizeHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this prompt estimate finalize hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgPromptFinalizeEventName, ToolPkgPromptHookEventPayload>,
}
/// Combines shared dispatch metadata with the typed payload for a summary generate hook.
pub struct ToolPkgSummaryGenerateHookEvent {
    /// Carries shared dispatch metadata and the typed payload for this summary generate hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgSummaryGenerateEventName, ToolPkgSummaryGenerateEventPayload>,
}
/// Combines shared dispatch metadata with Core command arguments.
pub struct ToolPkgCoreCommandHookEvent {
    /// Carries shared dispatch metadata and the command payload.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgCoreCommandEventName, ToolPkgCoreCommandEventPayload>,
}
/// Contains host configuration supplied to registered AI provider callbacks.
pub struct ToolPkgAiProviderConfig {
    /// Preserves additional JSON properties supplied with this AI provider config.
    pub base_json_object: ToolPkgJsonObject,
    /// Identifies this AI provider config within its owning package.
    pub id: String,
    /// Provides the stable or user-facing name of this AI provider config.
    pub name: String,
    /// Names the provider implementation family.
    pub apiProviderType: String,
    /// Identifies the configured provider implementation.
    pub apiProviderTypeId: String,
    /// Provides the credential used to authenticate provider requests.
    pub apiKey: String,
    /// Provides the base endpoint for provider API requests.
    pub apiEndpoint: String,
    /// Identifies the model selected for this provider request.
    pub modelId: String,
    /// Legacy model name alias retained for released provider packages.
    pub modelName: Option<String>,
    /// Adds provider-specific HTTP headers to requests.
    pub customHeaders: ToolPkgJsonObject,
    /// Adds provider-specific request parameters.
    pub customParameters: Vec<ToolPkgJsonValue>,
    /// Enables direct image processing for provider requests.
    pub enableDirectImageProcessing: bool,
    /// Enables direct audio processing for provider requests.
    pub enableDirectAudioProcessing: bool,
    /// Enables direct video processing for provider requests.
    pub enableDirectVideoProcessing: bool,
    /// Enables Google Search augmentation for provider requests.
    pub enableGoogleSearch: bool,
    /// Enables Claude's one-hour prompt-cache policy.
    pub enableClaude1hPromptCache: bool,
    /// Allows the provider to issue tool calls.
    pub enableToolCall: bool,
    /// Limits provider requests issued per minute.
    pub requestLimitPerMinute: f64,
    /// Sets the maximum concurrent requests allowed for this provider.
    pub maxConcurrentRequests: f64,
    /// Provides the locale requested by the host.
    pub locale: Option<String>,
}
/// Carries provider configuration and locale shared by AI provider operations.
pub struct ToolPkgAiProviderBaseEventPayload {
    /// Identifies the provider registration handling the event.
    pub providerId: String,
    /// Provides the provider name displayed by the host.
    pub providerDisplayName: Option<String>,
    /// Provides the host-facing provider description.
    pub providerDescription: Option<String>,
    /// Contains active host configuration for the provider.
    pub config: ToolPkgAiProviderConfig,
    /// The auth method the profile authenticates through and the account facts it stored at
    /// sign-in; absent when the host has no binding for the profile.
    pub auth: Option<ToolPkgAiProviderAuthContext>,
}
/// Carries a request to list the models available from an AI provider.
pub struct ToolPkgAiProviderListModelsEvent {
    /// Carries shared dispatch metadata and the typed payload for this AI provider list models event.
    pub base_hook_event_base: ToolPkgHookEventBase<
        ToolPkgAiProviderListModelsEventBaseType1,
        ToolPkgAiProviderBaseEventPayload,
    >,
}
/// Carries AI provider send message data supplied when the event is dispatched.
pub struct ToolPkgAiProviderSendMessageEventPayload {
    /// Carries provider configuration and locale shared by this AI provider request.
    pub base_ai_provider_base_event_payload: ToolPkgAiProviderBaseEventPayload,
    /// Contains conversation turns available at this hook stage.
    pub chatHistory: Vec<ToolPkgPromptTurn>,
    /// Contains model configuration active for this request.
    pub modelParameters: Option<Vec<ToolPkgJsonObject>>,
    /// Lists the tools currently available for model invocation.
    pub availableTools: Option<Vec<ToolPkgJsonObject>>,
    /// Enables the provider's extended reasoning mode.
    pub enableThinking: Option<bool>,
    /// Controls whether the provider streams generated output.
    pub stream: Option<bool>,
    /// Keeps provider reasoning content in conversation history.
    pub preserveThinkInHistory: Option<bool>,
    /// Allows a failed provider request to be retried.
    pub enableRetry: Option<bool>,
}
/// Carries a message-generation request dispatched to an AI provider.
pub struct ToolPkgAiProviderSendMessageEvent {
    /// Carries shared dispatch metadata and the typed payload for this AI provider send message event.
    pub base_hook_event_base: ToolPkgHookEventBase<
        ToolPkgAiProviderSendMessageEventBaseType1,
        ToolPkgAiProviderSendMessageEventPayload,
    >,
}
/// Carries a connection-test request dispatched to an AI provider.
pub struct ToolPkgAiProviderTestConnectionEvent {
    /// Carries shared dispatch metadata and the typed payload for this AI provider test connection event.
    pub base_hook_event_base: ToolPkgHookEventBase<
        ToolPkgAiProviderTestConnectionEventBaseType1,
        ToolPkgAiProviderBaseEventPayload,
    >,
}
/// Carries AI provider calculate input tokens data supplied when the event is dispatched.
pub struct ToolPkgAiProviderCalculateInputTokensEventPayload {
    /// Carries provider configuration and locale shared by this AI provider request.
    pub base_ai_provider_base_event_payload: ToolPkgAiProviderBaseEventPayload,
    /// Contains conversation turns available at this hook stage.
    pub chatHistory: Vec<ToolPkgPromptTurn>,
    /// Lists the tools currently available for model invocation.
    pub availableTools: Option<Vec<ToolPkgJsonObject>>,
}
/// Carries an input-token-count request dispatched to an AI provider.
pub struct ToolPkgAiProviderCalculateInputTokensEvent {
    /// Carries shared dispatch metadata and the typed payload for this AI provider calculate input tokens event.
    pub base_hook_event_base: ToolPkgHookEventBase<
        ToolPkgAiProviderCalculateInputTokensEventBaseType1,
        ToolPkgAiProviderCalculateInputTokensEventPayload,
    >,
}
/// Describes one model exposed by a registered AI provider.
pub struct ToolPkgAiProviderModelOption {
    /// Preserves additional JSON properties supplied with this AI provider model option.
    pub base_json_object: ToolPkgJsonObject,
    /// Identifies this AI provider model option within its owning package.
    pub id: String,
    /// Provides the stable or user-facing name of this AI provider model option.
    pub name: String,
    /// The model's input context window in tokens, when the vendor's list says it.
    pub contextTokens: Option<f64>,
    /// The model's output limit in tokens, when the vendor's list says it.
    pub outputTokens: Option<f64>,
    /// Whether the model reads images, audio or video itself and calls tools.
    pub capabilities: Option<ToolPkgAiProviderModelCapabilities>,
    /// Effort levels the model takes, weakest first; `none` when it takes no reasoning.
    pub efforts: Option<Vec<String>>,
    /// Whether reasoning can be turned off, when the list says it can be.
    pub canDisableThinking: Option<bool>,
    /// The multiple of the plan's credits a request costs; 0 for a model the plan serves free.
    pub creditRate: Option<f64>,
}
/// What a model does itself, as the vendor's list says.
pub struct ToolPkgAiProviderModelCapabilities {
    pub base_json_object: ToolPkgJsonObject,
    pub imageInput: Option<bool>,
    pub toolCall: Option<bool>,
}
/// Reports input, output, and cached token usage for a provider response.
pub struct ToolPkgAiProviderUsage {
    /// Preserves additional JSON properties supplied with this AI provider usage.
    pub base_json_object: ToolPkgJsonObject,
    /// Reports the number of input tokens consumed.
    pub input: Option<f64>,
    /// Reports the number of cached input tokens consumed.
    pub cachedInput: Option<f64>,
    /// Reports the number of output tokens generated.
    pub output: Option<f64>,
}
/// Returns models available from a registered AI provider.
pub struct ToolPkgAiProviderListModelsResult {
    /// Preserves additional JSON properties supplied with this AI provider list models result.
    pub base_json_object: ToolPkgJsonObject,
    /// Lists models discovered from the provider.
    pub models: Vec<ToolPkgAiProviderModelOption>,
}
/// Returns generated text and token usage from an AI provider.
pub struct ToolPkgAiProviderSendMessageResult {
    /// Preserves additional JSON properties supplied with this AI provider send message result.
    pub base_json_object: ToolPkgJsonObject,
    /// Contains text produced, replaced, or inspected by this operation.
    pub text: String,
    /// Reports token consumption for the generated response.
    pub usage: Option<ToolPkgAiProviderUsage>,
}
/// Reports whether an AI provider connection test succeeded.
pub struct ToolPkgAiProviderTestConnectionResult {
    /// Preserves additional JSON properties supplied with this AI provider test connection result.
    pub base_json_object: ToolPkgJsonObject,
    /// Reports whether the operation completed successfully.
    pub success: bool,
    /// Provides the provider's connection-test status message.
    pub message: Option<String>,
    /// Provides an error message when the operation fails.
    pub error: Option<String>,
}
/// Reports the input-token count calculated by an AI provider.
pub struct ToolPkgAiProviderCalculateInputTokensResult {
    /// Preserves additional JSON properties supplied with this AI provider calculate input tokens result.
    pub base_json_object: ToolPkgJsonObject,
    /// Reports the calculated number of input tokens.
    pub tokens: f64,
}
/// Allows model listing to complete immediately or asynchronously.
pub enum ToolPkgAiProviderListModelsReturn {
    Variant1(ToolPkgAiProviderListModelsResult),
    Variant2(JsFuture<ToolPkgAiProviderListModelsResult>),
}
/// Allows message generation to complete immediately or asynchronously.
pub enum ToolPkgAiProviderSendMessageReturn {
    Variant1(ToolPkgAiProviderSendMessageResult),
    Variant2(JsFuture<ToolPkgAiProviderSendMessageResult>),
}
/// Allows a provider connection test to complete immediately or asynchronously.
pub enum ToolPkgAiProviderTestConnectionReturn {
    Variant1(ToolPkgAiProviderTestConnectionResult),
    Variant2(JsFuture<ToolPkgAiProviderTestConnectionResult>),
}
/// Allows input-token calculation to complete immediately or asynchronously.
pub enum ToolPkgAiProviderCalculateInputTokensReturn {
    Variant1(ToolPkgAiProviderCalculateInputTokensResult),
    Variant2(JsFuture<ToolPkgAiProviderCalculateInputTokensResult>),
}
/// Callback that lists models exposed by an AI provider.
pub type ToolPkgAiProviderListModelsHandler = Arc<
    dyn Fn(ToolPkgAiProviderListModelsEvent) -> ToolPkgAiProviderListModelsReturn + Send + Sync,
>;
/// Callback that generates a response through an AI provider.
pub type ToolPkgAiProviderSendMessageHandler = Arc<
    dyn Fn(ToolPkgAiProviderSendMessageEvent) -> ToolPkgAiProviderSendMessageReturn + Send + Sync,
>;
/// Callback that verifies connectivity to an AI provider.
pub type ToolPkgAiProviderTestConnectionHandler = Arc<
    dyn Fn(ToolPkgAiProviderTestConnectionEvent) -> ToolPkgAiProviderTestConnectionReturn
        + Send
        + Sync,
>;
/// Callback that calculates token usage for an AI provider input.
pub type ToolPkgAiProviderCalculateInputTokensHandler = Arc<
    dyn Fn(
            ToolPkgAiProviderCalculateInputTokensEvent,
        ) -> ToolPkgAiProviderCalculateInputTokensReturn
        + Send
        + Sync,
>;
/// The signed-in facts every usage and check-in hook receives beside the access token.
pub struct ToolPkgAiProviderAuthContext {
    pub base_json_object: ToolPkgJsonObject,
    pub authMethodId: String,
    pub accountLabel: Option<String>,
    /// The opaque object the plugin stored at sign-in (`pluginData`), if any.
    pub pluginData: Option<ToolPkgJsonObject>,
}
pub struct ToolPkgAiProviderUsageEventPayload {
    pub providerId: String,
    pub authMethodId: String,
    pub endpoint: String,
    /// `apiKey` carries the access token (or the profile's API key).
    pub config: Option<ToolPkgAiProviderConfig>,
    pub auth: Option<ToolPkgAiProviderAuthContext>,
}
pub struct ToolPkgAiProviderUsageEvent {
    pub event: String,
    pub eventName: String,
    pub eventPayload: ToolPkgAiProviderUsageEventPayload,
}
pub struct ToolPkgAiProviderCheckinEvent {
    pub event: String,
    pub eventName: String,
    pub eventPayload: ToolPkgAiProviderUsageEventPayload,
}
/// One cyclical quota window or ledger limit, as the Usage & Quota page shows it.
pub struct ToolPkgAiProviderQuotaWindow {
    pub base_json_object: ToolPkgJsonObject,
    pub name: Option<String>,
    pub kind: Option<ToolPkgAiProviderQuotaWindowKind>,
    pub display: Option<String>,
    pub used: Option<f64>,
    pub remaining: Option<f64>,
    pub limit: Option<f64>,
    pub usedPercent: Option<f64>,
    pub unlimited: Option<bool>,
    pub resetsAtMs: Option<f64>,
    pub resetSecs: Option<f64>,
    pub spanLabel: Option<String>,
    pub model: Option<String>,
    pub unit: Option<String>,
    /// Using the window up doesn't stop the account: credits held apart from the plan
    /// (a vendor's extra credits, on-demand spending past the allowance).
    pub aside: Option<bool>,
    /// Epoch milliseconds when the soonest credits left in the window are lost, apart
    /// from its reset (packages that end on their own day).
    pub runsOutAtMs: Option<f64>,
    /// How many, in `unit`, are lost then.
    pub runsOut: Option<f64>,
    /// What is left, in `unit`, of a wallet with no total to take a share of (a prepaid
    /// balance). Sent without `used`, the window is a text row saying what is left.
    pub balance: Option<f64>,
}
/// Identifies the rolling reset cadence of one quota window.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgAiProviderQuotaWindowKind {
    #[serde(rename = "HOUR_5")]
    Hour5,
    #[serde(rename = "DAY_1")]
    Day1,
    #[serde(rename = "DAY_7")]
    Day7,
    #[serde(rename = "MONTH")]
    Month,
    #[serde(rename = "BALANCE")]
    Balance,
    #[serde(rename = "TOTAL")]
    Total,
    #[serde(rename = "CUSTOM")]
    Custom,
}
/// Normalized currency or credit balance fields of a pay-as-you-go account.
pub struct ToolPkgAiProviderQuotaBalance {
    pub base_json_object: ToolPkgJsonObject,
    pub currency: Option<String>,
    pub totalBalance: Option<f64>,
    pub cashBalance: Option<f64>,
    pub grantedBalance: Option<f64>,
    pub usedAmount: Option<f64>,
    pub dailyUsed: Option<f64>,
    pub monthlyUsed: Option<f64>,
    pub isAvailable: Option<bool>,
    pub isFreeTier: Option<bool>,
}
/// Classifies how the account's allowance is billed.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgAiProviderAccountKind {
    #[serde(rename = "BALANCE")]
    Balance,
    #[serde(rename = "SUBSCRIPTION")]
    Subscription,
    #[serde(rename = "LOCAL_COMPUTE")]
    LocalCompute,
    #[serde(rename = "UNSUPPORTED")]
    Unsupported,
}
/// Reports the latest allowance probe status.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgAiProviderQuotaStatus {
    #[serde(rename = "ok")]
    Ok,
    #[serde(rename = "unauthorized")]
    Unauthorized,
    #[serde(rename = "unsupported")]
    Unsupported,
    #[serde(rename = "error")]
    Error,
}
/// The allowance a `usage` hook reports for one account.
pub struct ToolPkgAiProviderUsageResult {
    pub base_json_object: ToolPkgJsonObject,
    pub accountKind: Option<ToolPkgAiProviderAccountKind>,
    pub status: Option<ToolPkgAiProviderQuotaStatus>,
    pub plan: Option<String>,
    pub accountLabel: Option<String>,
    pub balance: Option<ToolPkgAiProviderQuotaBalance>,
    pub windows: Option<Vec<ToolPkgAiProviderQuotaWindow>>,
    pub consoleUrl: Option<String>,
    pub error: Option<String>,
}
/// What came of a vendor daily check-in (签到).
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgAiProviderCheckinOutcome {
    #[serde(rename = "claimed")]
    Claimed,
    #[serde(rename = "done")]
    Done,
    #[serde(rename = "ineligible")]
    Ineligible,
    #[serde(rename = "inactive")]
    Inactive,
    #[serde(rename = "captcha")]
    Captcha,
    #[serde(rename = "failed")]
    Failed,
    #[serde(rename = "own_app")]
    OwnApp,
}
pub struct ToolPkgAiProviderCheckinResult {
    pub base_json_object: ToolPkgJsonObject,
    pub outcome: ToolPkgAiProviderCheckinOutcome,
    pub credit: Option<f64>,
    pub streak: Option<f64>,
    pub message: Option<String>,
    /// Epoch milliseconds after which the host asks again, even on the same vendor day.
    pub until: Option<f64>,
}
pub enum ToolPkgAiProviderUsageReturn {
    Variant1(ToolPkgAiProviderUsageResult),
    Variant2(JsFuture<ToolPkgAiProviderUsageResult>),
}
pub enum ToolPkgAiProviderCheckinReturn {
    Variant1(ToolPkgAiProviderCheckinResult),
    Variant2(JsFuture<ToolPkgAiProviderCheckinResult>),
}
pub type ToolPkgAiProviderUsageHandler = Arc<
    dyn Fn(ToolPkgAiProviderUsageEvent) -> ToolPkgAiProviderUsageReturn + Send + Sync,
>;
pub type ToolPkgAiProviderCheckinHandler = Arc<
    dyn Fn(ToolPkgAiProviderCheckinEvent) -> ToolPkgAiProviderCheckinReturn + Send + Sync,
>;
/// Describes one selectable API endpoint for an AI provider.
pub struct ToolPkgAiProviderEndpointOption {
    pub endpoint: String,
    pub label: String,
}
/// Carries shared identity and endpoint data for a provider auth event.
pub struct ToolPkgAiProviderAuthBasePayload {
    pub base_json_object: ToolPkgJsonObject,
    pub providerId: String,
    pub authMethodId: String,
    pub endpoint: String,
}
/// Carries the private state and authorization code used to complete an auth flow.
pub struct ToolPkgAiProviderAuthCompletePayload {
    pub base_json_object: ToolPkgJsonObject,
    pub providerId: String,
    pub authMethodId: String,
    pub endpoint: String,
    pub state: Option<String>,
    pub code: JsNullable<String>,
}
/// Carries the refresh token supplied to a provider auth refresh hook.
pub struct ToolPkgAiProviderAuthRefreshPayload {
    pub base_json_object: ToolPkgJsonObject,
    pub providerId: String,
    pub authMethodId: String,
    pub endpoint: String,
    pub refreshToken: String,
    /// The stored account facts, so a refresh keeps the same `pluginData`.
    pub auth: Option<ToolPkgAiProviderAuthContext>,
}
/// Wraps an auth hook payload in the provider auth event shape.
pub struct ToolPkgAiProviderAuthHookEvent<TPayload> {
    pub event: String,
    pub eventName: String,
    pub eventPayload: TPayload,
}
/// Returns the URL and optional user guidance for the start phase of an auth flow.
pub struct ToolPkgAiProviderAuthStartResult {
    pub base_json_object: ToolPkgJsonObject,
    pub url: String,
    pub instructions: Option<String>,
    pub userCode: Option<String>,
    pub state: Option<String>,
    pub expiresInSeconds: Option<f64>,
    pub intervalSeconds: Option<f64>,
}
/// Identifies the pending state of a provider auth completion.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgAiProviderAuthPendingStatus {
    #[serde(rename = "pending")]
    Pending,
}
/// Identifies the authorized state of a provider auth completion.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgAiProviderAuthAuthorizedStatus {
    #[serde(rename = "authorized")]
    Authorized,
}
/// Returns authorized credentials and optional account details.
pub struct ToolPkgAiProviderAuthAuthorizedResult {
    pub base_json_object: ToolPkgJsonObject,
    pub status: ToolPkgAiProviderAuthAuthorizedStatus,
    pub accessToken: String,
    pub refreshToken: Option<String>,
    pub expiresAtMillis: Option<f64>,
    pub accountLabel: Option<String>,
    /// Opaque account facts the host keeps with the credential and hands back to the
    /// provider's hooks as `auth.pluginData` (a vendor user id, a tenant domain).
    pub pluginData: Option<ToolPkgJsonObject>,
}
/// Indicates that an auth flow is still waiting for user action.
pub struct ToolPkgAiProviderAuthPendingResult {
    pub base_json_object: ToolPkgJsonObject,
    pub status: ToolPkgAiProviderAuthPendingStatus,
}
/// Returns either a pending flow or completed provider authorization.
pub enum ToolPkgAiProviderAuthCompleteResult {
    Variant1(ToolPkgAiProviderAuthPendingResult),
    Variant2(ToolPkgAiProviderAuthAuthorizedResult),
}
/// Allows auth start to complete immediately or asynchronously.
pub enum ToolPkgAiProviderAuthStartReturn {
    Variant1(ToolPkgAiProviderAuthStartResult),
    Variant2(JsFuture<ToolPkgAiProviderAuthStartResult>),
}
/// Allows auth completion to complete immediately or asynchronously.
pub enum ToolPkgAiProviderAuthCompleteReturn {
    Variant1(ToolPkgAiProviderAuthCompleteResult),
    Variant2(JsFuture<ToolPkgAiProviderAuthCompleteResult>),
}
/// Allows auth refresh to complete immediately or asynchronously.
pub enum ToolPkgAiProviderAuthRefreshReturn {
    Variant1(ToolPkgAiProviderAuthAuthorizedResult),
    Variant2(JsFuture<ToolPkgAiProviderAuthAuthorizedResult>),
}
pub type ToolPkgAiProviderAuthStartHandler = Arc<
    dyn Fn(ToolPkgAiProviderAuthHookEvent<ToolPkgAiProviderAuthBasePayload>) -> ToolPkgAiProviderAuthStartReturn + Send + Sync,
>;
pub type ToolPkgAiProviderAuthCompleteHandler = Arc<
    dyn Fn(ToolPkgAiProviderAuthHookEvent<ToolPkgAiProviderAuthCompletePayload>) -> ToolPkgAiProviderAuthCompleteReturn + Send + Sync,
>;
pub type ToolPkgAiProviderAuthRefreshHandler = Arc<
    dyn Fn(ToolPkgAiProviderAuthHookEvent<ToolPkgAiProviderAuthRefreshPayload>) -> ToolPkgAiProviderAuthRefreshReturn + Send + Sync,
>;
pub struct ToolPkgAiProviderAuthStartRegistration {
    pub function: ToolPkgAiProviderAuthStartHandler,
}
pub struct ToolPkgAiProviderAuthCompleteRegistration {
    pub function: ToolPkgAiProviderAuthCompleteHandler,
}
pub struct ToolPkgAiProviderAuthRefreshRegistration {
    pub function: ToolPkgAiProviderAuthRefreshHandler,
}
/// Describes one provider auth method and its optional lifecycle callbacks.
pub struct ToolPkgAiProviderAuthMethodRegistration {
    pub id: String,
    pub kind: ToolPkgAiProviderAuthKind,
    pub label: String,
    pub labels: Option<BTreeMap<String, String>>,
    pub start: Option<ToolPkgAiProviderAuthStartRegistration>,
    pub complete: Option<ToolPkgAiProviderAuthCompleteRegistration>,
    pub refresh: Option<ToolPkgAiProviderAuthRefreshRegistration>,
}
/// Collects settings and callbacks used to register AI provider handler.
pub struct ToolPkgAiProviderHandlerRegistration {
    /// Provides the callback invoked for this AI provider handler registration.
    pub function: ToolPkgAiProviderHandlerRegistrationFunction,
}
/// Describes a Compose DSL screen contributed to the toolbox UI.
pub struct ToolPkgToolboxUiModuleRegistration {
    /// Uniquely identifies this toolbox UI module registration within the package.
    pub id: String,
    /// Identifies the runtime that owns or emitted this value.
    pub runtime: Option<String>,
    /// Contains the Compose DSL screen rendered by the host.
    pub screen: ComposeDslScreen,
    /// Supplies initial parameters to the Compose DSL screen.
    pub params: Option<ToolParams>,
    /// Provides primary text displayed by the host UI.
    pub title: Option<ToolPkgLocalizedText>,
    /// Controls whether the host retains the UI instance between visits.
    pub keepAlive: Option<bool>,
}
/// Describes a routable Compose DSL screen contributed by a plugin.
pub struct ToolPkgUiRouteRegistration {
    /// Uniquely identifies this UI route registration within the package.
    pub id: String,
    /// Provides the path used to open this UI contribution.
    pub route: Option<String>,
    /// Identifies the route opened by this contribution.
    pub routeId: Option<String>,
    /// Identifies the runtime that owns or emitted this value.
    pub runtime: Option<String>,
    /// Contains the Compose DSL screen rendered by the host.
    pub screen: ComposeDslScreen,
    /// Supplies initial parameters to the Compose DSL screen.
    pub params: Option<ToolParams>,
    /// Provides primary text displayed by the host UI.
    pub title: Option<ToolPkgLocalizedText>,
    /// Controls whether the host retains the UI instance between visits.
    pub keepAlive: Option<bool>,
}
/// Combines shared dispatch metadata with one manifest extension payload.
pub struct ToolPkgManifestExtensionHookEvent {
    /// Carries shared dispatch metadata and the manifest extension payload.
    pub base_hook_event_base: ToolPkgHookEventBase<
        ToolPkgHookEventNameVariant20,
        ToolPkgManifestExtensionEventPayload,
    >,
}
/// Identifies a host-owned chat composer extension location.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgChatComposerSlotName {
    /// Renders immediately above the message input surface.
    #[serde(rename = "above_input")]
    AboveInput,
}
/// Describes a Compose DSL screen contributed to a chat composer slot.
pub struct ToolPkgChatComposerSlotRegistration {
    /// Uniquely identifies this slot contribution within the package.
    pub id: String,
    /// Selects the host-owned location that renders this contribution.
    pub slot: ToolPkgChatComposerSlotName,
    /// Contains the Compose DSL screen rendered by the host.
    pub screen: ComposeDslScreen,
    /// Controls relative placement among contributions to the same slot.
    pub order: Option<f64>,
    /// Controls whether the host retains the screen while its chat remains open.
    pub keepAlive: Option<bool>,
}
/// Enumerates supported navigation surface values.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgNavigationSurface {
    /// Places the entry in the toolbox.
    #[serde(rename = "toolbox")]
    Toolbox,
    /// Places the entry in the main sidebar plugin section.
    #[serde(rename = "main_sidebar_plugins")]
    MainSidebarPlugins,
    /// Places an icon button in the application top bar.
    #[serde(rename = "app_bar")]
    AppBar,
    /// Opens the first enabled assistant entry in navigation order on a system assist gesture.
    #[serde(rename = "system_assistant")]
    SystemAssistant,
    /// Places a registered UI route in the chat attachment menu; route is required and action callbacks are unsupported.
    /// The route completes or cancels through the V1 presentation protocol using opaque plugin-owned params.
    #[serde(rename = "chat_attachments")]
    ChatAttachments,
    /// Embeds a package-owned Compose DSL UI route as a real chat sidebar tab, not a host-projected chat section.
    /// The route must be registered by this package; action callbacks are unsupported and params remain opaque JSON.
    #[serde(rename = "chat_sidebar_tabs")]
    ChatSidebarTabs,
    /// Embeds a package-owned Compose DSL row in the chat input menu above native statistics.
    #[serde(rename = "chat_input_menu")]
    ChatInputMenu,
    /// Embeds a package-owned Compose DSL section below chat statistics and above native controls.
    #[serde(rename = "chat_input_menu_sections")]
    ChatInputMenuSections,
    /// Embeds a package-owned Compose DSL screen after one versioned chat message.
    #[serde(rename = "chat_message_after")]
    ChatMessageAfter,
    /// Registers a package-owned page opened inside the workspace independently of sidebar docking.
    #[serde(rename = "workspace")]
    Workspace,
    /// Opens files whose suffix matches a lowercase entry in params.extensions, without a leading dot.
    #[serde(rename = "workspace_file")]
    WorkspaceFile,
    /// Embeds package-owned Compose content on the workspace home surface.
    #[serde(rename = "workspace_home")]
    WorkspaceHome,
}
/// Describes a plugin action exposed through a host navigation surface.
pub struct ToolPkgNavigationEntryRegistration {
    /// Uniquely identifies this navigation entry registration within the package.
    pub id: String,
    /// Provides this package's registered UI route; required for attachment and embedded UI surfaces.
    /// Embedded surfaces require one owned Compose DSL route registered before the navigation entry.
    pub route: Option<String>,
    /// Carries opaque plugin-owned route input without host domain interpretation.
    pub params: Option<ToolPkgJsonValue>,
    /// Selects the host navigation surface containing this entry.
    pub surface: ToolPkgNavigationSurface,
    /// Supplies navigation callbacks on other surfaces; attachment and embedded UI surfaces require routes instead.
    pub action: Option<ToolPkgNavigationEntryActionHookHandler>,
    /// Provides primary text displayed by the host UI.
    pub title: Option<ToolPkgLocalizedText>,
    /// Provides the icon name displayed by the host UI.
    pub icon: Option<String>,
    /// Controls relative placement in the host UI.
    pub order: Option<f64>,
}
/// Describes a plugin widget shown on the desktop surface.
pub struct ToolPkgDesktopWidgetRegistration {
    /// Uniquely identifies this desktop widget registration within the package.
    pub id: String,
    /// Provides the path used to open this UI contribution.
    pub route: Option<String>,
    /// Identifies the route opened by this contribution.
    pub routeId: Option<String>,
    /// Supplies the callback used to render a desktop widget.
    pub render: Option<String>,
    /// Identifies the route used to render a desktop widget.
    pub renderRouteId: Option<String>,
    /// Provides primary text displayed by the host UI.
    pub title: Option<ToolPkgLocalizedText>,
    /// Provides secondary text displayed with a desktop widget.
    pub subtitle: Option<ToolPkgLocalizedText>,
    /// Provides explanatory text for users or model-facing metadata.
    pub description: Option<ToolPkgLocalizedText>,
    /// Provides the icon name displayed by the host UI.
    pub icon: Option<String>,
    /// Controls relative placement in the host UI.
    pub order: Option<f64>,
}
/// Binds an application lifecycle event to a durable plugin callback.
/// Application foreground/background describe the main UI, across all platforms:
/// minimized/hidden desktop windows, background mobile scenes and hidden Web tabs
/// are background. Focus loss, occlusion and plugin windows never change this state.
/// New registrations receive application creation and the latest known foreground
/// or background state. No raw host-event subscription or visibility query is needed.
pub struct ToolPkgAppLifecycleHookRegistration {
    /// Uniquely identifies this app lifecycle hook registration within the package.
    pub id: String,
    /// Identifies the hook event being dispatched.
    pub event: ToolPkgAppLifecycleEvent,
    /// Provides the callback invoked for this app lifecycle hook registration.
    pub function: ToolPkgAppLifecycleHookHandler,
}
/// Collects settings and callbacks used to register message processing plugin.
pub struct ToolPkgMessageProcessingPluginRegistration {
    /// Uniquely identifies this message processing plugin registration within the package.
    pub id: String,
    /// Provides the callback invoked for this message processing plugin registration.
    pub function: ToolPkgMessageProcessingHookHandler,
}
/// Collects settings and callbacks used to register XML render plugin.
pub struct ToolPkgXmlRenderPluginRegistration {
    /// Uniquely identifies this XML render plugin registration within the package.
    pub id: String,
    /// Selects the XML tag handled by this renderer.
    pub tag: String,
    /// Provides the callback invoked for this XML render plugin registration.
    pub function: ToolPkgXmlRenderHookHandler,
}
/// Collects settings and callbacks used to register input menu toggle plugin.
pub struct ToolPkgInputMenuTogglePluginRegistration {
    /// Uniquely identifies this input menu toggle plugin registration within the package.
    pub id: String,
    /// Provides the callback invoked for this input menu toggle plugin registration.
    pub function: ToolPkgInputMenuToggleHookHandler,
}
/// Configures and identifies a chat input hook registration.
pub struct ToolPkgChatInputHookRegistration {
    /// Uniquely identifies this chat input hook registration within the package.
    pub id: String,
    /// Provides the callback invoked for this chat input hook registration.
    pub function: ToolPkgChatInputHookHandler,
}
/// Configures and identifies a chat view hook registration.
pub struct ToolPkgChatViewHookRegistration {
    /// Uniquely identifies this chat view hook registration within the package.
    pub id: String,
    /// Provides the callback invoked for this chat view hook registration.
    pub function: ToolPkgHookHandler<ToolPkgChatViewHookEvent>,
}
/// Configures and identifies a chat message persistence hook registration.
pub struct ToolPkgChatMessageHookRegistration {
    /// Uniquely identifies this chat message hook registration within the package.
    pub id: String,
    /// Provides the callback invoked for this chat message hook registration.
    pub function: ToolPkgChatMessageHookHandler,
}
/// Describes the dialog surface registered by a chat message context-menu item.
/// @since ToolPkg API 2.0.0
pub struct ToolPkgChatMessageMenuDialogRegistration {
    /// Identifies the Compose DSL screen resource rendered in the dialog.
    pub screen: String,
    /// Provides the dialog title.
    pub title: ToolPkgLocalizedText,
}
/// Adds an item to the chat message long-press menu.
/// @since ToolPkg API 2.0.0
pub struct ToolPkgChatMessageMenuItemRegistration {
    /// Uniquely identifies this context-menu item registration within the package.
    pub id: String,
    /// Provides primary text displayed by the host UI.
    pub title: ToolPkgLocalizedText,
    /// Provides the icon name displayed by the host UI.
    pub icon: Option<String>,
    /// Controls relative placement in the host menu.
    pub order: Option<f64>,
    /// Limits this item to selected message senders.
    pub senders: Option<Vec<ToolPkgChatMessageSender>>,
    /// Provides the callback invoked when this item is selected.
    pub function: ToolPkgChatMessageMenuItemHandler,
    /// Configures a Compose DSL dialog surface opened from this item.
    pub dialog: Option<ToolPkgChatMessageMenuDialogRegistration>,
}
/// Registers chat runtime state notifications.
/// @since ToolPkg API 2.0.0
pub struct ToolPkgChatRuntimeHookRegistration {
    /// Uniquely identifies this chat runtime hook registration within the package.
    pub id: String,
    /// Provides the callback invoked when the chat runtime state changes.
    pub function: ToolPkgChatRuntimeHookHandler,
}
/// Identifies a supported host event timer source.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgHostEventTimerSource {
    /// Selects a one-shot runtime timer.
    #[serde(rename = "timer")]
    Timer,
}
/// Identifies a supported host event interval source.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgHostEventIntervalSource {
    /// Selects a repeating runtime interval.
    #[serde(rename = "interval")]
    Interval,
}
/// Identifies a supported host event broadcast source.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgHostEventBroadcastSource {
    /// Selects an event emitted by a host platform.
    #[serde(rename = "broadcast")]
    Broadcast,
}
/// Identifies a supported host event source.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgHostEventSource {
    /// Selects a one-shot runtime timer.
    #[serde(rename = "timer")]
    Timer,
    /// Selects a repeating runtime interval.
    #[serde(rename = "interval")]
    Interval,
    /// Selects an event emitted by a host platform.
    #[serde(rename = "broadcast")]
    Broadcast,
}
/// Names the hook event used for host-originated runtime events.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgHostEventName {
    /// Identifies a host-originated runtime event.
    #[serde(rename = "host_event")]
    HostEvent,
}
/// Enumerates supported broadcast platform values.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgBroadcastPlatform {
    /// Identifies Android host events.
    #[serde(rename = "android")]
    Android,
    /// Identifies Windows host events.
    #[serde(rename = "windows")]
    Windows,
    /// Identifies Linux host events.
    #[serde(rename = "linux")]
    Linux,
    /// Identifies macOS host events.
    #[serde(rename = "macos")]
    Macos,
    /// Identifies iOS host events.
    #[serde(rename = "ios")]
    Ios,
    /// Identifies OpenHarmony host events.
    #[serde(rename = "ohos")]
    Ohos,
    /// Identifies browser host events.
    #[serde(rename = "web")]
    Web,
}
/// Identifies a supported broadcast topic.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ToolPkgBroadcastTopic {
    #[serde(rename = "app.lifecycle.resumed")]
    AppLifecycleResumed,
    #[serde(rename = "app.lifecycle.inactive")]
    AppLifecycleInactive,
    #[serde(rename = "app.lifecycle.paused")]
    AppLifecyclePaused,
    #[serde(rename = "app.lifecycle.detached")]
    AppLifecycleDetached,
    #[serde(rename = "app.lifecycle.hidden")]
    AppLifecycleHidden,
    #[serde(rename = "system.boot.completed")]
    SystemBootCompleted,
    #[serde(rename = "system.power.connected")]
    SystemPowerConnected,
    #[serde(rename = "system.power.disconnected")]
    SystemPowerDisconnected,
    #[serde(rename = "system.power.sleep")]
    SystemPowerSleep,
    #[serde(rename = "system.power.wake")]
    SystemPowerWake,
    #[serde(rename = "system.battery.low")]
    SystemBatteryLow,
    #[serde(rename = "system.battery.okay")]
    SystemBatteryOkay,
    #[serde(rename = "system.screen.on")]
    SystemScreenOn,
    #[serde(rename = "system.screen.off")]
    SystemScreenOff,
    #[serde(rename = "system.user.present")]
    SystemUserPresent,
    #[serde(rename = "system.time.tick")]
    SystemTimeTick,
    #[serde(rename = "system.date.changed")]
    SystemDateChanged,
    #[serde(rename = "system.timezone.changed")]
    SystemTimezoneChanged,
    #[serde(rename = "system.airplane_mode.changed")]
    SystemAirplaneModeChanged,
    #[serde(rename = "system.headset.plug")]
    SystemHeadsetPlug,
    #[serde(rename = "system.session.lock")]
    SystemSessionLock,
    #[serde(rename = "system.session.unlock")]
    SystemSessionUnlock,
    #[serde(rename = "system.network.changed")]
    SystemNetworkChanged,
    #[serde(rename = "bluetooth.device.found")]
    BluetoothDeviceFound,
    #[serde(rename = "bluetooth.device.name_changed")]
    BluetoothDeviceNameChanged,
    #[serde(rename = "bluetooth.device.connected")]
    BluetoothDeviceConnected,
    #[serde(rename = "bluetooth.device.disconnected")]
    BluetoothDeviceDisconnected,
    #[serde(rename = "bluetooth.device.bond_state_changed")]
    BluetoothDeviceBondStateChanged,
    #[serde(rename = "bluetooth.adapter.connection_state_changed")]
    BluetoothAdapterConnectionStateChanged,
    #[serde(rename = "bluetooth.adapter.powered_changed")]
    BluetoothAdapterPoweredChanged,
}
/// Marks Rust types that represent one published ToolPkg broadcast topic key.
pub trait ToolPkgBroadcastTopicKey {}

impl ToolPkgBroadcastTopicKey for ToolPkgBroadcastTopic {}

/// Names one normalized application lifecycle state.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgBroadcastLifecycleState {
    #[serde(rename = "resumed")]
    Resumed,
    #[serde(rename = "inactive")]
    Inactive,
    #[serde(rename = "paused")]
    Paused,
    #[serde(rename = "detached")]
    Detached,
    #[serde(rename = "hidden")]
    Hidden,
}
/// Carries one application lifecycle transition on every supported host platform.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastLifecycleData {
    /// Identifies the normalized lifecycle state.
    pub state: ToolPkgBroadcastLifecycleState,
}
/// Reports that host startup completed.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastBootData {
    /// Confirms that the host completed its boot sequence.
    pub bootCompleted: bool,
}
/// Names a normalized source supplying host power.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgBroadcastPowerSource {
    #[serde(rename = "ac")]
    Ac,
    #[serde(rename = "usb")]
    Usb,
    #[serde(rename = "wireless")]
    Wireless,
    #[serde(rename = "battery")]
    Battery,
    #[serde(rename = "unknown")]
    Unknown,
}
/// Carries a normalized external-power connection change.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastPowerConnectionData {
    /// Reports whether the host is connected to external power.
    pub connected: bool,
    /// Identifies the normalized power source when the platform reports it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source: Option<ToolPkgBroadcastPowerSource>,
    /// Reports the battery percentage when the platform reports it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub batteryLevel: Option<f64>,
}
/// Reports whether a power-state event is entering sleep or waking.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastPowerSleepData {
    /// Reports whether the host is entering a suspended state.
    pub sleeping: bool,
}
/// Carries a normalized battery threshold change.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastBatteryData {
    /// Reports whether the battery is currently below the host low threshold.
    pub low: bool,
    /// Reports the battery percentage when the platform reports it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub level: Option<f64>,
    /// Reports whether the battery is charging when the platform reports it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charging: Option<bool>,
}
/// Carries a normalized display power change.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastScreenData {
    /// Reports whether the primary display is on.
    pub screenOn: bool,
}
/// Carries a normalized user presence change.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastUserPresenceData {
    /// Reports whether the host considers its user present and unlocked.
    pub present: bool,
}
/// Carries a normalized clock, date, or timezone change.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastTimeData {
    /// Records the platform timestamp at which the change was observed.
    pub timestampMillis: f64,
    /// Identifies the active timezone when the platform reports it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub timezone: Option<String>,
}
/// Carries a normalized airplane-mode change.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastAirplaneModeData {
    /// Reports whether airplane mode is enabled.
    pub enabled: bool,
}
/// Carries a normalized wired or wireless headset connection change.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastHeadsetData {
    /// Reports whether a headset is connected.
    pub connected: bool,
    /// Provides the headset name when the platform reports it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deviceName: Option<String>,
    /// Reports microphone availability when the platform reports it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub hasMicrophone: Option<bool>,
}
/// Carries a normalized desktop session lock change.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastSessionData {
    /// Reports whether the active user session is locked.
    pub locked: bool,
}
/// Names the normalized active network transport.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgBroadcastNetworkType {
    #[serde(rename = "wifi")]
    Wifi,
    #[serde(rename = "cellular")]
    Cellular,
    #[serde(rename = "ethernet")]
    Ethernet,
    #[serde(rename = "vpn")]
    Vpn,
    #[serde(rename = "other")]
    Other,
    #[serde(rename = "none")]
    None,
}
/// Carries a normalized network connectivity change.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastNetworkChangedData {
    /// Reports whether the host has an active network.
    pub connected: bool,
    /// Identifies the normalized active network transport.
    pub networkType: ToolPkgBroadcastNetworkType,
    /// Reports whether the active network is metered when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub metered: Option<bool>,
    /// Identifies the changed interface when the platform reports it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub interfaceName: Option<String>,
}
/// Carries a normalized Bluetooth device change.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastBluetoothDeviceData {
    /// Identifies the Bluetooth device address when available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deviceAddress: Option<String>,
    /// Provides the Bluetooth device name when available.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub deviceName: Option<String>,
    /// Reports the connection state when the topic describes or includes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connected: Option<bool>,
    /// Reports the bond state when the topic describes or includes it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub bonded: Option<bool>,
    /// Reports received signal strength when the platform provides it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub rssi: Option<f64>,
}
/// Carries a normalized Bluetooth adapter change.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgBroadcastAdapterData {
    /// Reports whether the Bluetooth adapter is powered when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub powered: Option<bool>,
    /// Reports whether the adapter has an active device connection when known.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub connected: Option<bool>,
}
/// Resolves a broadcast topic to the data shape delivered for that topic.
pub type ToolPkgBroadcastDataForTopic<TTopic> =
    super::JsTypeIndex<ToolPkgBroadcastDataTypeMap, TTopic>;
/// Carries runtime data for a host event broadcast event.
pub type ToolPkgHostEventBroadcastPayload<TTopic> =
    ToolPkgHostEventBroadcastPayloadWithData<TTopic>;
/// Configures when a host event timer event is emitted.
pub struct ToolPkgHostEventTimerTrigger<TPayload = ToolPkgJsonObject> {
    /// Identifies the concrete kind of trigger or prompt value.
    pub kind: ToolPkgHostEventTimerSource,
    /// Sets the delay before a timer fires, in milliseconds.
    pub delayMs: f64,
    /// Contains data delivered when the trigger fires.
    pub payload: Option<TPayload>,
}
/// Configures when a host event interval event is emitted.
pub struct ToolPkgHostEventIntervalTrigger<TPayload = ToolPkgJsonObject> {
    /// Identifies the concrete kind of trigger or prompt value.
    pub kind: ToolPkgHostEventIntervalSource,
    /// Sets or reports the interval duration in milliseconds.
    pub intervalMs: f64,
    /// Contains data delivered when the trigger fires.
    pub payload: Option<TPayload>,
}
/// Configures when a host event broadcast event is emitted.
pub enum ToolPkgHostEventBroadcastTrigger<TTopic = ToolPkgBroadcastTopic> {
    Variant1(ToolPkgHostEventBroadcastTriggerVariant1<TTopic>),
    Variant2(ToolPkgHostEventBroadcastTriggerVariant2<TTopic>),
}
/// Contains a timer, interval, or broadcast trigger configuration.
pub enum ToolPkgHostEventTrigger {
    Variant1(ToolPkgHostEventTimerTrigger),
    Variant2(ToolPkgHostEventIntervalTrigger),
    Variant3(ToolPkgHostEventBroadcastTrigger),
}
/// Resolves a host event source to its matching trigger configuration.
pub type ToolPkgHostEventTriggerForSource<TSource> =
    super::JsTypeIndex<ToolPkgHostEventTriggerTypeMap, TSource>;
/// Carries runtime data for a host event timer event.
pub struct ToolPkgHostEventTimerPayload<TPayload> {
    /// Identifies the registered hook that received the event.
    pub hookId: String,
    /// Identifies where this value originated.
    pub source: ToolPkgHostEventTimerSource,
    /// Contains the configuration that scheduled or subscribed to the event.
    pub trigger: ToolPkgHostEventTimerTrigger<TPayload>,
    /// Contains data delivered when the trigger fires.
    pub payload: Option<TPayload>,
    /// Records when the host scheduled the event, in epoch milliseconds.
    pub scheduledAtMillis: f64,
    /// Records when the platform delivered the timer event, in epoch milliseconds.
    pub firedAtMillis: f64,
    /// Sets the delay before a timer fires, in milliseconds.
    pub delayMs: Option<f64>,
    /// Sets or reports the interval duration in milliseconds.
    pub intervalMs: Option<f64>,
}
/// Carries runtime data for a host event interval event.
pub struct ToolPkgHostEventIntervalPayload<TPayload> {
    /// Identifies the registered hook that received the event.
    pub hookId: String,
    /// Identifies where this value originated.
    pub source: ToolPkgHostEventIntervalSource,
    /// Contains the configuration that scheduled or subscribed to the event.
    pub trigger: ToolPkgHostEventIntervalTrigger<TPayload>,
    /// Contains data delivered when the trigger fires.
    pub payload: Option<TPayload>,
    /// Records when the host scheduled the event, in epoch milliseconds.
    pub scheduledAtMillis: f64,
    /// Records when the platform delivered the interval event, in epoch milliseconds.
    pub firedAtMillis: f64,
    /// Sets or reports the interval duration in milliseconds.
    pub intervalMs: f64,
}
/// Resolves a host event source to the payload delivered by that source.
pub type ToolPkgHostEventPayloadForSource<TSource> =
    super::JsTypeIndex<ToolPkgHostEventPayloadTypeMap, TSource>;
/// Configures and identifies a host event timer hook registration.
pub struct ToolPkgHostEventTimerHookRegistration<TPayload = ToolPkgJsonObject> {
    /// Uniquely identifies this host event timer hook registration within the package.
    pub id: String,
    /// Identifies where this value originated.
    pub source: ToolPkgHostEventTimerSource,
    /// Contains the configuration that scheduled or subscribed to the event.
    pub trigger: ToolPkgHostEventTimerTrigger<TPayload>,
    /// Provides the callback invoked for this host event timer hook registration.
    pub function: ToolPkgHostEventTimerHookHandler<TPayload>,
    /// Enables d for provider requests.
    pub enabled: Option<bool>,
}
/// Configures and identifies a host event interval hook registration.
pub struct ToolPkgHostEventIntervalHookRegistration<TPayload = ToolPkgJsonObject> {
    /// Uniquely identifies this host event interval hook registration within the package.
    pub id: String,
    /// Identifies where this value originated.
    pub source: ToolPkgHostEventIntervalSource,
    /// Contains the configuration that scheduled or subscribed to the event.
    pub trigger: ToolPkgHostEventIntervalTrigger<TPayload>,
    /// Provides the callback invoked for this host event interval hook registration.
    pub function: ToolPkgHostEventIntervalHookHandler<TPayload>,
    /// Enables d for provider requests.
    pub enabled: Option<bool>,
}
/// Configures and identifies a host event broadcast hook registration.
pub struct ToolPkgHostEventBroadcastHookRegistration<TTopic = ToolPkgBroadcastTopic> {
    /// Uniquely identifies this host event broadcast hook registration within the package.
    pub id: String,
    /// Identifies where this value originated.
    pub source: ToolPkgHostEventBroadcastSource,
    /// Contains the configuration that scheduled or subscribed to the event.
    pub trigger: ToolPkgHostEventBroadcastTrigger<TTopic>,
    /// Provides the callback invoked for this host event broadcast hook registration.
    pub function: ToolPkgHostEventBroadcastHookHandler<TTopic>,
    /// Enables d for provider requests.
    pub enabled: Option<bool>,
}
/// Contains a timer, interval, or broadcast hook registration.
pub enum ToolPkgHostEventHookRegistration {
    Variant1(ToolPkgHostEventTimerHookRegistration),
    Variant2(ToolPkgHostEventIntervalHookRegistration),
    Variant3(ToolPkgHostEventBroadcastHookRegistration),
}
/// Combines shared dispatch metadata with the typed payload for a host event hook.
pub struct ToolPkgHostEventHookEvent<TSource> {
    /// Carries shared dispatch metadata and the typed payload for this host event hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgHostEventName, ToolPkgHostEventHookEventPayload<TSource>>,
}
/// Combines shared dispatch metadata with the typed payload for a host event timer hook.
pub struct ToolPkgHostEventTimerHookEvent<TPayload> {
    /// Carries shared dispatch metadata and the typed payload for this host event timer hook event.
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgHostEventName, ToolPkgHostEventTimerHookEventPayload<TPayload>>,
}
/// Combines shared dispatch metadata with the typed payload for a host event interval hook.
pub struct ToolPkgHostEventIntervalHookEvent<TPayload> {
    /// Carries shared dispatch metadata and the typed payload for this host event interval hook event.
    pub base_hook_event_base: ToolPkgHookEventBase<
        ToolPkgHostEventName,
        ToolPkgHostEventIntervalHookEventPayload<TPayload>,
    >,
}
/// Combines shared dispatch metadata with the typed payload for a host event broadcast hook.
pub struct ToolPkgHostEventBroadcastHookEvent<TTopic> {
    /// Carries shared dispatch metadata and the typed payload for this host event broadcast hook event.
    pub base_hook_event_base: ToolPkgHookEventBase<
        ToolPkgHostEventName,
        ToolPkgHostEventBroadcastHookEventPayload<TTopic>,
    >,
}
/// Carries source, trigger, and runtime data delivered to a host event hook.
pub struct ToolPkgHostEventHookEventPayload<TSource> {
    /// Identifies the timer, interval, or broadcast source that fired.
    pub eventSource: TSource,
    /// Identifies the registered hook that received the event.
    pub hookId: String,
    /// Contains the configuration that scheduled or subscribed to the event.
    pub trigger: ToolPkgHostEventTriggerForSource<TSource>,
    /// Contains data delivered when the trigger fires.
    pub payload: ToolPkgHostEventPayloadForSource<TSource>,
}
/// Carries source, trigger, and runtime data delivered to a host event timer hook.
pub struct ToolPkgHostEventTimerHookEventPayload<TPayload> {
    /// Identifies the timer, interval, or broadcast source that fired.
    pub eventSource: ToolPkgHostEventTimerSource,
    /// Identifies the registered hook that received the event.
    pub hookId: String,
    /// Contains the configuration that scheduled or subscribed to the event.
    pub trigger: ToolPkgHostEventTimerTrigger<TPayload>,
    /// Contains data delivered when the trigger fires.
    pub payload: ToolPkgHostEventTimerPayload<TPayload>,
}
/// Carries source, trigger, and runtime data delivered to a host event interval hook.
pub struct ToolPkgHostEventIntervalHookEventPayload<TPayload> {
    /// Identifies the timer, interval, or broadcast source that fired.
    pub eventSource: ToolPkgHostEventIntervalSource,
    /// Identifies the registered hook that received the event.
    pub hookId: String,
    /// Contains the configuration that scheduled or subscribed to the event.
    pub trigger: ToolPkgHostEventIntervalTrigger<TPayload>,
    /// Contains data delivered when the trigger fires.
    pub payload: ToolPkgHostEventIntervalPayload<TPayload>,
}
/// Carries source, trigger, and runtime data delivered to a host event broadcast hook.
pub struct ToolPkgHostEventBroadcastHookEventPayload<TTopic> {
    /// Identifies the timer, interval, or broadcast source that fired.
    pub eventSource: ToolPkgHostEventBroadcastSource,
    /// Identifies the registered hook that received the event.
    pub hookId: String,
    /// Contains the configuration that scheduled or subscribed to the event.
    pub trigger: ToolPkgHostEventBroadcastTrigger<TTopic>,
    /// Contains data delivered when the trigger fires.
    pub payload: ToolPkgHostEventBroadcastPayload<TTopic>,
}
/// Callback invoked when a timer, interval, or broadcast host event is dispatched.
pub type ToolPkgHostEventHookHandler<TSource> =
    Arc<dyn Fn(ToolPkgHostEventHookEvent<TSource>) -> ToolPkgHookReturn + Send + Sync>;
/// Callback invoked when a host event timer event is dispatched.
pub type ToolPkgHostEventTimerHookHandler<TPayload> =
    Arc<dyn Fn(ToolPkgHostEventTimerHookEvent<TPayload>) -> ToolPkgHookReturn + Send + Sync>;
/// Callback invoked when a host event interval event is dispatched.
pub type ToolPkgHostEventIntervalHookHandler<TPayload> =
    Arc<dyn Fn(ToolPkgHostEventIntervalHookEvent<TPayload>) -> ToolPkgHookReturn + Send + Sync>;
/// Callback invoked when a host event broadcast event is dispatched.
pub type ToolPkgHostEventBroadcastHookHandler<TTopic> =
    Arc<dyn Fn(ToolPkgHostEventBroadcastHookEvent<TTopic>) -> ToolPkgHookReturn + Send + Sync>;
/// Configures and identifies a tool lifecycle hook registration.
pub struct ToolPkgToolLifecycleHookRegistration {
    /// Uniquely identifies this tool lifecycle hook registration within the package.
    pub id: String,
    /// Provides the callback invoked for this tool lifecycle hook registration.
    pub function: ToolPkgToolLifecycleHookHandler,
}
/// Configures and identifies a prompt input hook registration.
pub struct ToolPkgPromptInputHookRegistration {
    /// Uniquely identifies this prompt input hook registration within the package.
    pub id: String,
    /// Provides the callback invoked for this prompt input hook registration.
    pub function: ToolPkgPromptInputHookHandler,
}
/// Configures and identifies a prompt history hook registration.
pub struct ToolPkgPromptHistoryHookRegistration {
    /// Uniquely identifies this prompt history hook registration within the package.
    pub id: String,
    /// Provides the callback invoked for this prompt history hook registration.
    pub function: ToolPkgPromptHistoryHookHandler,
}
/// Configures and identifies a prompt estimate history hook registration.
pub struct ToolPkgPromptEstimateHistoryHookRegistration {
    /// Uniquely identifies this prompt estimate history hook registration within the package.
    pub id: String,
    /// Provides the callback invoked for this prompt estimate history hook registration.
    pub function: ToolPkgPromptEstimateHistoryHookHandler,
}
/// Configures and identifies a system prompt compose hook registration.
pub struct ToolPkgSystemPromptComposeHookRegistration {
    /// Uniquely identifies this system prompt compose hook registration within the package.
    pub id: String,
    /// Provides the callback invoked for this system prompt compose hook registration.
    pub function: ToolPkgSystemPromptComposeHookHandler,
}
/// Configures and identifies a tool prompt compose hook registration.
pub struct ToolPkgToolPromptComposeHookRegistration {
    /// Uniquely identifies this tool prompt compose hook registration within the package.
    pub id: String,
    /// Provides the callback invoked for this tool prompt compose hook registration.
    pub function: ToolPkgToolPromptComposeHookHandler,
}
/// Configures and identifies a prompt finalize hook registration.
pub struct ToolPkgPromptFinalizeHookRegistration {
    /// Uniquely identifies this prompt finalize hook registration within the package.
    pub id: String,
    /// Provides the callback invoked for this prompt finalize hook registration.
    pub function: ToolPkgPromptFinalizeHookHandler,
}
/// Configures and identifies a prompt estimate finalize hook registration.
pub struct ToolPkgPromptEstimateFinalizeHookRegistration {
    /// Uniquely identifies this prompt estimate finalize hook registration within the package.
    pub id: String,
    /// Provides the callback invoked for this prompt estimate finalize hook registration.
    pub function: ToolPkgPromptEstimateFinalizeHookHandler,
}
/// Configures and identifies a summary generate hook registration.
pub struct ToolPkgSummaryGenerateHookRegistration {
    /// Uniquely identifies this summary generate hook registration within the package.
    pub id: String,
    /// Provides the callback invoked for this summary generate hook registration.
    pub function: ToolPkgSummaryGenerateHookHandler,
}
/// Describes one declared argument of a ToolPkg slash command.
pub struct ToolPkgCoreCommandArgDeclaration {
    /// Names the argument as shown by command completion surfaces.
    pub name: String,
    /// Marks whether the command cannot run without this argument; defaults to true when omitted.
    pub required: Option<bool>,
    /// Lists the known literal values offered by command completion surfaces.
    pub options: Option<Vec<String>>,
}
/// Describes a slash command implemented by a ToolPkg callback.
pub struct ToolPkgCoreCommandRegistration {
    /// Uniquely identifies this command registration within the package.
    pub id: String,
    /// Selects the slash command name without the leading slash.
    pub name: String,
    /// Provides the localized title shown by command discovery surfaces.
    pub title: ToolPkgLocalizedText,
    /// Provides the localized command description.
    pub description: ToolPkgLocalizedText,
    /// Documents the command usage displayed by command discovery surfaces.
    pub usage: String,
    /// Declares structured argument metadata for command completion; omitted for legacy commands.
    pub args: Option<Vec<ToolPkgCoreCommandArgDeclaration>>,
    /// Provides the callback invoked when this command is executed.
    pub function: ToolPkgCoreCommandHandler,
}
/// Describes an AI provider and every callback required to operate it.
pub struct ToolPkgAiProviderRegistration {
    /// Uniquely identifies this AI provider registration within the package.
    pub id: String,
    /// Provides the user-facing name for this registration.
    pub displayName: Option<String>,
    /// Provides localized provider names keyed by language tag.
    pub displayNames: Option<BTreeMap<String, String>>,
    /// Groups this provider in the Core catalog.
    pub category: Option<ToolPkgAiProviderCategory>,
    /// Provides explanatory text for users or model-facing metadata.
    pub description: Option<String>,
    /// Supplies the default endpoint shown during configuration.
    pub defaultEndpoint: Option<String>,
    /// Supplies selectable endpoint presets.
    pub endpointOptions: Option<Vec<ToolPkgAiProviderEndpointOption>>,
    /// Supplies the provider's supported authorization methods.
    pub authMethods: Option<Vec<ToolPkgAiProviderAuthMethodRegistration>>,
    /// Supplies the callback used to enumerate provider models.
    pub listModels: ToolPkgAiProviderRegistrationListModels,
    /// Supplies the callback used to generate a provider response.
    pub sendMessage: ToolPkgAiProviderRegistrationSendMessage,
    /// Supplies the callback used to verify provider connectivity.
    pub testConnection: ToolPkgAiProviderRegistrationTestConnection,
    /// Supplies the callback the Usage & Quota page reads the account's allowance through.
    pub usage: Option<ToolPkgAiProviderRegistrationUsage>,
    /// Supplies the callback that presses the vendor's daily check-in (签到).
    pub checkin: Option<ToolPkgAiProviderRegistrationCheckin>,
    /// Supplies the callback used to count input tokens.
    pub calculateInputTokens: ToolPkgAiProviderRegistrationCalculateInputTokens,
}
///Runtime area that owns a ToolPkg JavaScript context.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgRuntimeKind {
    /// Identifies the package's main runtime.
    #[serde(rename = "main")]
    Main,
    /// Identifies a package UI runtime.
    #[serde(rename = "ui")]
    Ui,
    /// Identifies a sandboxed package runtime.
    #[serde(rename = "sandbox")]
    Sandbox,
    /// Identifies an AI provider runtime.
    #[serde(rename = "provider")]
    Provider,
}
/// Identifies the scalar ABI value type used by ToolPkg WASM exports.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgWasmValueType {
    /// Identifies a signed 32-bit integer value.
    #[serde(rename = "i32")]
    I32,
    /// Identifies a signed 64-bit integer value.
    #[serde(rename = "i64")]
    I64,
    /// Identifies a 32-bit floating-point value.
    #[serde(rename = "f32")]
    F32,
    /// Identifies a 64-bit floating-point value.
    #[serde(rename = "f64")]
    F64,
}
/// Stores one scalar value passed into or returned from a ToolPkg WASM export.
pub enum ToolPkgWasmScalarValue {
    Variant1(f64),
    Variant2(String),
    Null,
}
/// Describes one scalar ABI argument for a ToolPkg WASM export.
pub struct ToolPkgWasmArg {
    /// Identifies the scalar ABI type.
    pub r#type: ToolPkgWasmValueType,
    /// Stores the scalar argument value.
    pub value: ToolPkgWasmScalarValue,
}
///Metadata passed to a handler registered with {@link IpcApi.on}.
pub struct ToolPkgIpcMeta {
    ///Channel name used for this call.
    pub channel: String,
    ///Context key of the runtime that initiated the call.
    pub callerContextKey: Option<String>,
    ///Context key of the runtime currently executing the handler.
    pub currentContextKey: Option<String>,
    ///Runtime kind currently executing the handler.
    pub currentRuntime: Option<ToolPkgRuntimeKind>,
    ///ToolPkg container package name for this call.
    pub packageTarget: Option<String>,
}
///Options used by {@link IpcApi.call} to select the target runtime.
pub struct ToolPkgIpcCallOptions {
    ///Runtime kind to call. Main is selected when no explicit target is given.
    pub targetRuntime: Option<ToolPkgRuntimeKind>,
    ///Exact target context key, required for non-main runtime calls.
    pub targetContextKey: Option<String>,
}
/// Registers a handler for a named manifest extension field.
pub struct ToolPkgManifestExtensionRegistration {
    /// Identifies the manifest extension key accepted by this handler.
    pub key: String,
    /// Provides the callback invoked for matching dependent manifests.
    pub function: ToolPkgManifestExtensionHookHandler,
}
/// Represents the IPC API exposed on a ToolPkg registry.
pub struct ToolPkgIpcApi;

///Low-level message API between ToolPkg runtime contexts.
pub trait ToolPkgIpcApiMethods: Send + Sync {
    ///Registers a handler for a channel and returns a function that removes it.
    fn on<TPayload, TResult>(
        &self,
        channel: String,
        handler: Arc<
            dyn Fn(TPayload, ToolPkgIpcMeta) -> ToolPkgIpcApiOnHandlerOutput<TResult> + Send + Sync,
        >,
    ) -> Arc<dyn Fn() -> () + Send + Sync>;
    ///Removes a channel handler. Passing the handler checks that the same function is still registered.
    fn off<TPayload, TResult>(
        &self,
        channel: String,
        handler: Option<
            Arc<
                dyn Fn(TPayload, ToolPkgIpcMeta) -> ToolPkgIpcApiOffHandlerOutput<TResult>
                    + Send
                    + Sync,
            >,
        >,
    ) -> bool;
    ///Calls a handler in the selected runtime context and resolves with its result.
    fn call<TPayload, TResult>(
        &self,
        channel: String,
        payload: Option<TPayload>,
        options: Option<ToolPkgIpcCallOptions>,
    ) -> JsFuture<TResult>;
}
/// Owns a persistent WASM instance in the current JavaScript realm.
pub struct ToolPkgWasmInstance;

pub trait ToolPkgWasmInstanceMethods: Send + Sync {
    /// Calls a declared export without crossing the host bridge; i64 results use decimal strings.
    fn call(&self, exportName: String, args: Option<Vec<ToolPkgWasmArg>>) -> ToolPkgWasmScalarValue;
    /// Returns a live byte view; obtain a fresh view after growing WASM memory.
    fn memory(&self, memoryName: Option<String>) -> JsUint8Array;
    /// Copies a bounded memory range into an independent byte array.
    fn readMemory(&self, offset: f64, length: f64, memoryName: Option<String>) -> JsUint8Array;
    /// Copies a byte batch into bounded linear memory.
    fn writeMemory(&self, offset: f64, bytes: JsUint8Array, memoryName: Option<String>);
    /// Releases this handle; later calls fail explicitly.
    fn close(&self);
}

/// Represents the WASM API exposed on a ToolPkg registry.
pub struct ToolPkgWasmApi;

/// Calls scalar ToolPkg WASM exports declared by the current package manifest.
pub trait ToolPkgWasmApiMethods: Send + Sync {
    /// Reads declared module bytes for a library's own WASM loader.
    fn read(&self, moduleId: String) -> JsFuture<JsUint8Array>;
    /// Creates an independent instance using a realm-cached compiled module and optional JS imports.
    fn open(&self, moduleId: String, imports: Option<JsObject>) -> JsFuture<ToolPkgWasmInstance>;
    /// Evicts module bytes and the default scalar instance; explicit instances remain owned by their callers.
    fn unload(&self, moduleId: String);

    /// Calls a declared export on the module's persistent default instance.
    fn call(
        &self,
        moduleId: String,
        exportName: String,
        args: Option<Vec<ToolPkgWasmArg>>,
    ) -> JsFuture<ToolPkgWasmScalarValue>;
}
/// Supplies the payload and authenticated calling package to a public API handler.
#[derive(Serialize, Deserialize)]
pub struct ToolPkgPublicApiEvent<TPayload> {
    /// Contains the caller's JSON request.
    pub payload: TPayload,
    /// Identifies the calling package, attached by the runtime.
    #[serde(rename = "callerPackage")]
    pub callerPackage: String,
}
/// Registers one explicitly published function implemented by this package.
pub struct ToolPkgPublicApiRegistration<TPayload, TResult> {
    /// Identifies the stable public method name.
    pub name: String,
    /// Handles a request in the provider's main runtime.
    pub function: Arc<dyn Fn(ToolPkgPublicApiEvent<TPayload>) -> JsFuture<TResult> + Send + Sync>,
}
/// Bounds returned by a native accessibility provider in screen coordinates.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgFloatingScreenBounds {
    pub left: f64,
    pub top: f64,
    pub right: f64,
    pub bottom: f64,
}
/// Window geometry in logical pixels, or an explicit native screen rectangle.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgFloatingWindowOptions {
    /// Native accessibility bounds; takes precedence over logical geometry.
    /// Pixels on Windows/Android, screen points on macOS, AT-SPI desktop units on X11. System scope only.
    pub screenBounds: Option<ToolPkgFloatingScreenBounds>,
    /// Sets the left coordinate, when positioning is supported.
    pub x: Option<f64>,
    /// Sets the top coordinate, when positioning is supported.
    pub y: Option<f64>,
    /// Sets content width (16 through 4096 logical pixels).
    pub width: Option<f64>,
    /// Sets content height (16 through 4096 logical pixels).
    pub height: Option<f64>,
    /// Keeps the surface above ordinary application windows; defaults to true.
    pub alwaysOnTop: Option<bool>,
    /// Passes pointer input through the entire surface; defaults to false.
    pub clickThrough: Option<bool>,
    /// Allows the surface to accept keyboard focus; defaults to false.
    pub focusable: Option<bool>,
    /// Moves directly in the host using pointer-down screen/window anchors; defaults to false.
    pub draggable: Option<bool>,
}
/// Opens a transparent live UI surface owned by the executing plugin.
pub struct ToolPkgFloatingWindowOpenOptions {
    /// Explicitly limits this window to the application view; defaults to false.
    pub applicationOnly: Option<bool>,
    /// Identifies the window within this plugin; opening an existing ID fails.
    pub id: String,
    /// Selects one of this plugin's registered Compose UI routes.
    pub route: String,
    /// Supplies the UI session's initial state.
    pub state: Option<JsObject>,
    /// Fills the current scope: primary display for system windows, full view for application windows.
    pub fill: Option<bool>,
    /// Configures geometry and interaction flags.
    pub options: Option<ToolPkgFloatingWindowOptions>,
}
/// Declares the content of one managed window; route and fill stay fixed while it exists.
pub struct ToolPkgFloatingWindowContent {
    /// Explicitly limits this window to the application view; defaults to false.
    pub applicationOnly: Option<bool>,
    pub route: String,
    /// Shallow-merges supplied JSON state into the live UI session.
    pub state: Option<JsObject>,
    pub fill: Option<bool>,
    /// Requests a translucent window with compositor blur inside its bounds at creation.
    pub backgroundBlur: Option<bool>,
    /// Applies supplied options without resetting other options or the UI session.
    pub options: Option<ToolPkgFloatingWindowOptions>,
}
/// Reports presentation availability without requesting system authorization implicitly.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgFloatingWindowSetResult {
    #[serde(rename = "shown")]
    Shown,
    #[serde(rename = "closed")]
    Closed,
    #[serde(rename = "permission_required")]
    PermissionRequired,
    #[serde(rename = "unsupported")]
    Unsupported,
}
/// Reports the actual presentation scope and host capabilities.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgFloatingWindowCapabilities {
    /// Reports camera support independently of system overlay support.
    pub cameraSupported: bool,
    /// Requires an application window for camera preview on this host.
    pub cameraRequiresApplicationWindow: bool,
    /// "system", "application", or "unsupported". Application scope stays inside Operit.
    pub scope: String,
    pub systemOverlay: bool,
    pub applicationOverlay: bool,
    pub supported: bool,
    pub permissionGranted: bool,
    pub positioning: bool,
    pub alwaysOnTop: bool,
    pub clickThrough: bool,
    pub focusable: bool,
    /// Indicates support for echo cancellation in microphone capture.
    pub recordingEchoCancellation: Option<bool>,
}
/// Describes a live window owned by the executing plugin.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgFloatingWindowInfo {
    pub id: String,
    pub route: String,
    pub visible: bool,
    pub options: ToolPkgFloatingWindowOptions,
}
/// Configures one bounded microphone capture in an owned window.
pub struct ToolPkgFloatingWindowRecordingOptions {
    /// Sets the capture limit in milliseconds (1000–20000, default 15000).
    pub maxDurationMs: Option<u32>,
    /// Stops after this much trailing silence (300–3000 ms) once speech is detected.
    pub silenceMs: Option<u32>,
    /// Requests echo cancellation and keeps a short lead-in before detected speech.
    pub echoCancellation: Option<bool>,
}
/// Carries a complete speech recording ready for STT.
pub struct ToolPkgFloatingWindowRecording {
    pub audio: Vec<u8>,
    pub fileName: String,
    pub contentType: String,
}
/// Selects the presentation scope queried without opening a window.
pub struct ToolPkgFloatingWindowCapabilityOptions {
    pub applicationOnly: Option<bool>,
}
/// Describes a temporary camera selection; plugins persist files needed after app exit.
pub struct ToolPkgFloatingWindowCameraFrame {
    /// Temporary VFS path; copy to persistent storage before retaining in chat history.
    pub path: String,
    pub name: String,
    pub mimeType: String,
    pub size: i64,
}
/// Controls general floating windows independently of launcher widgets.
pub struct ToolPkgFloatingWindowApi;
pub trait ToolPkgFloatingWindowApiMethods: Send + Sync {
    /// Creates, updates and shows one window, or closes it for null content; repeated calls are safe.
    /// The host serializes lifecycle changes. Unavailable hosts return an explicit status; other errors reject.
    fn set(&self, id: String, content: JsNullable<ToolPkgFloatingWindowContent>) -> JsFuture<ToolPkgFloatingWindowSetResult>;
    /// Queries capabilities without opening a window or displaying a permission prompt.
    fn capabilities(&self, options: Option<ToolPkgFloatingWindowCapabilityOptions>) -> JsFuture<ToolPkgFloatingWindowCapabilities>;
    /// Opens the host's overlay permission settings when required; query capabilities again afterwards.
    fn requestPermission(&self) -> JsFuture<bool>;
    /// Creates a transparent live route session. IDs are local to the executing plugin.
    fn open(&self, options: ToolPkgFloatingWindowOpenOptions) -> JsFuture<ToolPkgFloatingWindowInfo>;
    /// Applies partial window options and shallow-merges optional UI state without recreating the session.
    fn update(&self, id: String, options: ToolPkgFloatingWindowOptions, state: Option<JsObject>) -> JsFuture<ToolPkgFloatingWindowInfo>;
    /// Shows an owned window without resetting its UI session.
    fn show(&self, id: String) -> JsFuture<ToolPkgFloatingWindowInfo>;
    /// Hides an owned window while retaining its UI session.
    fn hide(&self, id: String) -> JsFuture<ToolPkgFloatingWindowInfo>;
    /// Closes an owned window and releases its UI session and engine.
    fn close(&self, id: String) -> JsFuture<()>;
    /// Lists only the executing plugin's live windows.
    fn list(&self) -> JsFuture<Vec<ToolPkgFloatingWindowInfo>>;
    /// Captures WAV audio while the owned window is visible; returns null when discarded.
    fn record(&self, id: String, options: Option<ToolPkgFloatingWindowRecordingOptions>) -> JsFuture<JsNullable<ToolPkgFloatingWindowRecording>>;
    /// Reads the normalized microphone level (0 to 1) for this owned window; zero while idle.
    fn recordingLevel(&self, id: String) -> JsFuture<f64>;
    /// Reports whether the current recording has detected speech.
    fn recordingHasSpeech(&self, id: String) -> JsFuture<bool>;
    /// Ends active capture and delivers its WAV to the pending record call.
    fn finishRecording(&self, id: String) -> JsFuture<()>;
    /// Discards active capture without returning audio.
    fn cancelRecording(&self, id: String) -> JsFuture<()>;
    /// Changes the window geometry without resetting the live UI or camera.
    fn setFullscreen(&self, id: String, fullscreen: bool) -> JsFuture<()>;
    /// Docks a full-display system window to the lower half without replacing its session.
    fn setBottomHalf(&self, id: String) -> JsFuture<()>;
    /// Collapses a full-display system window into a movable bubble without ending its session.
    fn setBubble(&self, id: String) -> JsFuture<()>;
    /// Captures a temporary file from a user-enabled camera; null while off, hidden or unsupported.
    fn captureCameraFrame(&self, id: String) -> JsFuture<JsNullable<ToolPkgFloatingWindowCameraFrame>>;
}
/// Groups runtime presentation services for plugin-owned user interfaces.
pub struct ToolPkgUiApi {
    /// Controls live floating windows independently of launcher widgets.
    pub floatingWindows: ToolPkgFloatingWindowApi,
}
/// Carries one exact argument displayed to the user before tool execution.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgToolPermissionParameter {
    pub name: String,
    pub value: String,
}
/// Identifies the tool and its public arguments awaiting approval.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgToolPermissionTool {
    pub name: String,
    pub parameters: Vec<ToolPkgToolPermissionParameter>,
}
/// Identifies one pending request across every chat and approval surface.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgToolPermissionRequest {
    pub requestId: String,
    pub chatId: String,
    pub tool: ToolPkgToolPermissionTool,
    pub description: String,
    pub requestedAtMillis: i64,
}
/// Names the decisions supported by the existing runtime approval broker.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ToolPkgToolPermissionDecision {
    #[serde(rename = "allow")]
    Allow,
    #[serde(rename = "deny")]
    Deny,
    #[serde(rename = "allow_session")]
    AllowSession,
}
/// Exposes current approvals to enabled packages registering a permission hook.
pub struct ToolPkgToolPermissionApi;
pub trait ToolPkgToolPermissionApiMethods: Send + Sync {
    /// Lists unresolved requests in creation order, across chats.
    fn list(&self) -> JsFuture<Vec<ToolPkgToolPermissionRequest>>;
    /// Resolves an existing request once, using its exact chat and request identity.
    fn respond(&self, chatId: String, requestId: String, result: ToolPkgToolPermissionDecision) -> JsFuture<()>;
}
/// Carries the complete pending snapshot after creation, resolution, timeout or cancellation.
pub struct ToolPkgToolPermissionEventPayload {
    pub requests: Vec<ToolPkgToolPermissionRequest>,
}
/// Names a pending approval snapshot notification.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgToolPermissionEventName {
    #[serde(rename = "requests_changed")]
    RequestsChanged,
}
/// Combines dispatch metadata with pending tool approvals.
pub struct ToolPkgToolPermissionHookEvent {
    pub base_hook_event_base:
        ToolPkgHookEventBase<ToolPkgToolPermissionEventName, ToolPkgToolPermissionEventPayload>,
}
/// Registers a trusted approval presenter and replays the current pending snapshot.
pub struct ToolPkgToolPermissionHookRegistration {
    pub id: String,
    pub function: Arc<dyn Fn(ToolPkgToolPermissionHookEvent) -> ToolPkgHookReturn + Send + Sync>,
}
/// Provides runtime and registration services for the current ToolPkg package.
pub struct ToolPkgRegistry {
    /// Observes and resolves tool approvals independently of their presentation surface.
    pub toolPermissions: ToolPkgToolPermissionApi,
    /// Groups runtime presentation services for plugin-owned user interfaces.
    pub ui: ToolPkgUiApi,
    /// Exposes inter-context messaging for this ToolPkg registry.
    pub ipc: ToolPkgIpcApi,
    /// Exposes declared WASM exports for this ToolPkg registry.
    pub wasm: ToolPkgWasmApi,
}
/// Requires the host to implement every registry methods operation.
pub trait ToolPkgRegistryMethods: Send + Sync {
    /// Routes an async method by Binding or Space device. Streams require a Binding.
    fn route(&self, options: ToolPkgRouteOptions) -> super::JsMethodDecorator;
    /// Publishes an exported handler for dependent packages.
    fn registerApi<TPayload, TResult>(
        &self,
        definition: ToolPkgPublicApiRegistration<TPayload, TResult>,
    ) -> ();
    /// Calls an explicitly published method of a declared prerequisite.
    fn callDependency<TPayload, TResult>(
        &self,
        packageName: String,
        methodName: String,
        payload: TPayload,
    ) -> JsFuture<TResult>;

    /// Registers a Compose DSL screen in the toolbox UI.
    fn registerToolboxUiModule(&self, definition: ToolPkgToolboxUiModuleRegistration) -> ();
    /// Registers a routable Compose DSL screen for the current plugin.
    fn registerUiRoute(&self, definition: ToolPkgUiRouteRegistration) -> ();
    /// Registers a Compose DSL contribution for a host-owned chat composer slot.
    fn registerChatComposerSlot(&self, definition: ToolPkgChatComposerSlotRegistration) -> ();
    /// Adds a plugin action to a host navigation surface.
    fn registerNavigationEntry(&self, definition: ToolPkgNavigationEntryRegistration) -> ();
    /// Registers a plugin widget on the desktop surface.
    fn registerDesktopWidget(&self, definition: ToolPkgDesktopWidgetRegistration) -> ();
    /// Registers a durable callback for an application or activity lifecycle event.
    /// Application foreground/background use host-normalized main UI visibility,
    /// independent of focus and plugin windows; activation replays the latest state.
    fn registerAppLifecycleHook(&self, definition: ToolPkgAppLifecycleHookRegistration) -> ();
    /// Registers a callback that inspects or transforms messages.
    fn registerMessageProcessingPlugin(
        &self,
        definition: ToolPkgMessageProcessingPluginRegistration,
    ) -> ();
    /// Registers a callback that renders a selected XML tag.
    fn registerXmlRenderPlugin(&self, definition: ToolPkgXmlRenderPluginRegistration) -> ();
    /// Registers a callback that supplies chat input menu toggles.
    fn registerInputMenuTogglePlugin(
        &self,
        definition: ToolPkgInputMenuTogglePluginRegistration,
    ) -> ();
    /// Registers a callback for chat input changes and submissions.
    fn registerChatInputHook(&self, definition: ToolPkgChatInputHookRegistration) -> ();
    /// Registers a callback for chat view lifecycle changes.
    fn registerChatViewHook(&self, definition: ToolPkgChatViewHookRegistration) -> ();
    /// Registers a callback for persisted chat message notifications.
    fn registerChatMessageHook(&self, definition: ToolPkgChatMessageHookRegistration) -> ();
    /// Registers an awaited text transformation before persistence.
    fn registerMessageTransformHook(&self, definition: ToolPkgMessageTransformHookRegistration) -> ();
    /// Prepares an ordered native display program once per message, outside the chunk loop.
    fn registerMessageStreamTransform(&self, definition: ToolPkgMessageStreamTransformRegistration) -> ();
    /// Registers the sole awaited before-create hook for this package's own extension namespace.
    fn registerChatLifecycleHook(&self, definition: ToolPkgChatLifecycleHookRegistration) -> ();
    /// Registers a context-menu item for chat messages.
    /// @since ToolPkg API 2.0.0
    fn registerChatMessageMenuItem(&self, definition: ToolPkgChatMessageMenuItemRegistration)
        -> ();
    /// Registers a callback for chat runtime state changes.
    /// @since ToolPkg API 2.0.0
    fn registerChatRuntimeHook(&self, definition: ToolPkgChatRuntimeHookRegistration) -> ();
    /// Registers native timed reply presentation without taking ownership of model execution.
    fn registerChatResponseHook(&self, definition: ToolPkgChatResponseHookRegistration) -> ();
    /// Registers a typed timer, interval, or broadcast hook.
    fn registerHostEventHook_overload_1<TPayload>(
        &self,
        definition: ToolPkgHostEventTimerHookRegistration<TPayload>,
    ) -> ();
    /// Registers a typed timer, interval, or broadcast hook.
    fn registerHostEventHook_overload_2<TPayload>(
        &self,
        definition: ToolPkgHostEventIntervalHookRegistration<TPayload>,
    ) -> ();
    /// Registers a typed timer, interval, or broadcast hook.
    fn registerHostEventHook_overload_3<TTopic: ToolPkgBroadcastTopicKey>(
        &self,
        definition: ToolPkgHostEventBroadcastHookRegistration<TTopic>,
    ) -> ();
    /// Registers a callback for tool permission and execution stages.
    fn registerToolLifecycleHook(&self, definition: ToolPkgToolLifecycleHookRegistration) -> ();
    /// Observes pending approval changes; enables the package's permission presentation API.
    fn registerToolPermissionHook(&self, definition: ToolPkgToolPermissionHookRegistration) -> ();
    /// Registers a callback around user-input processing.
    fn registerPromptInputHook(&self, definition: ToolPkgPromptInputHookRegistration) -> ();
    /// Registers a callback around prompt-history preparation.
    fn registerPromptHistoryHook(&self, definition: ToolPkgPromptHistoryHookRegistration) -> ();
    /// Registers a prompt-history callback used during token estimation.
    fn registerPromptEstimateHistoryHook(
        &self,
        definition: ToolPkgPromptEstimateHistoryHookRegistration,
    ) -> ();
    /// Registers a callback for system-prompt assembly.
    fn registerSystemPromptComposeHook(
        &self,
        definition: ToolPkgSystemPromptComposeHookRegistration,
    ) -> ();
    /// Registers a callback for tool-prompt assembly and filtering.
    fn registerToolPromptComposeHook(
        &self,
        definition: ToolPkgToolPromptComposeHookRegistration,
    ) -> ();
    /// Registers a callback before a prompt is sent to the model.
    fn registerPromptFinalizeHook(&self, definition: ToolPkgPromptFinalizeHookRegistration) -> ();
    /// Registers a prompt-finalization callback used during token estimation.
    fn registerPromptEstimateFinalizeHook(
        &self,
        definition: ToolPkgPromptEstimateFinalizeHookRegistration,
    ) -> ();
    /// Registers a callback for summary preparation and generation.
    fn registerSummaryGenerateHook(&self, definition: ToolPkgSummaryGenerateHookRegistration)
        -> ();
    /// Registers a slash command handled by the current ToolPkg package.
    fn registerCoreCommand(&self, definition: ToolPkgCoreCommandRegistration) -> ();
    /// Registers an AI provider and its required operation callbacks.
    fn registerAiProvider(&self, definition: ToolPkgAiProviderRegistration) -> ();
    /// Registers a handler for one manifest extension declared by dependent ToolPkg packages.
    fn registerManifestExtension(&self, definition: ToolPkgManifestExtensionRegistration) -> ();
    /// Extracts a packaged plugin resource and resolves to its readable path.
    fn readResource(
        &self,
        key: String,
        outputFileName: Option<String>,
        internal: Option<bool>,
    ) -> JsFuture<String>;
    /// Extracts a resource owned by another ToolPkg container and resolves to its readable path.
    fn readResourceFromPackage(
        &self,
        packageNameOrSubpackageId: String,
        key: String,
        outputFileName: Option<String>,
        internal: Option<bool>,
    ) -> JsFuture<String>;
    /// Returns the selected plugin configuration directory during registration and runtime execution.
    /// Registration uses the explicitly selected scope before an installation record exists.
    fn getConfigDir(&self, pluginId: Option<String>) -> String;
    /// Returns device-local plugin data independent of installation scope during registration and runtime.
    fn getLocalDataDir(&self) -> String;
    /// Returns shared plugin data independent of installation scope during registration and runtime.
    fn getSpaceDataDir(&self) -> String;
}
/// Selects the method argument that addresses an existing Binding or an explicit device.
pub enum ToolPkgRouteOptions {
    Variant1(ToolPkgBindingRoute),
    Variant2(ToolPkgDeviceRoute),
}
/// Routes calls and streams to the owner of a Binding.
pub struct ToolPkgBindingRoute {
    /// Zero-based position of the method's Binding key argument.
    pub binding: usize,
    /// Excludes explicit device addressing.
    pub target: Option<super::JsNever>,
}
/// Calls an async method in this Space package's main runtime on a specific device.
pub struct ToolPkgDeviceRoute {
    /// Zero-based position of the target node ID argument.
    pub target: usize,
    /// Excludes Binding-based routing.
    pub binding: Option<super::JsNever>,
}

/// Names the message persistence boundary; display uses native program preparation.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ToolPkgMessageTransformEventName {
    #[serde(rename = "before_persist")]
    BeforePersist,
}
/// Supplies one semantic text part without granting access to tool-call structure.
pub struct ToolPkgMessageTransformPayload {
    /// Identifies the actual conversation.
    pub chatId: String,
    /// Identifies the message revision being processed.
    pub timestamp: f64,
    /// Identifies the canonical source (user or ai).
    pub sender: String,
    /// Identifies the authenticated execution participant when available.
    pub participantId: Option<String>,
    /// Identifies this semantic part within the message.
    pub partId: String,
    /// Identifies markdown or thinking content.
    pub kind: String,
    /// Contains the complete current text, including explicit empty content.
    pub text: String,
    /// Counts conversational messages after this message, with zero for a new message.
    pub depth: i32,
    /// Reports a user edit rather than initial generation or display.
    pub isEdit: bool,
}
/// Combines the transform stage with its typed text payload.
pub struct ToolPkgMessageTransformHookEvent {
    /// Carries the host-selected boundary and current text.
    pub base_hook_event_base: ToolPkgHookEventBase<ToolPkgMessageTransformEventName, ToolPkgMessageTransformPayload>,
}
/// Returns replacement text or explicitly declines to transform it.
pub enum ToolPkgMessageTransformHookOutput { Variant1(String), Null, Void }
/// Accepts an immediate replacement or an awaited transformation.
pub enum ToolPkgMessageTransformHookReturn {
    Variant1(String), Null, Void,
    Variant4(JsFuture<ToolPkgMessageTransformHookOutput>),
}
/// Registers one ordered text transformer owned by a package.
pub struct ToolPkgMessageTransformHookRegistration {
    /// Identifies this handler within its owner.
    pub id: String,
    /// Receives complete text and returns a replacement, null, or undefined.
    pub function: Arc<dyn Fn(ToolPkgMessageTransformHookEvent) -> ToolPkgMessageTransformHookReturn + Send + Sync>,
}

/// Supplies one immutable message context within a display preparation batch.
pub struct ToolPkgMessageStreamTransformContext {
    /// Identifies the canonical message.
    pub timestamp: f64,
    /// Identifies the canonical sender.
    pub sender: String,
    /// Identifies the selected participant when present.
    pub participantId: Option<String>,
    /// Counts later conversational messages.
    pub depth: i32,
    /// Reports an explicit edit.
    pub isEdit: bool,
}
/// Shares one configuration read across an ordered display window or one live message.
pub struct ToolPkgMessageStreamTransformPayload {
    /// Identifies the conversation shared by the batch.
    pub chatId: String,
    /// Preserves input order; each context requires one returned native program.
    pub messages: Vec<ToolPkgMessageStreamTransformContext>,
}
/// Prepares a native program without receiving or retaining generated text.
pub struct ToolPkgMessageStreamTransformEvent {
    /// Carries the prepare_display boundary and immutable message context.
    pub base_hook_event_base: ToolPkgHookEventBase<String, ToolPkgMessageStreamTransformPayload>,
}
/// Declares one native Rust-regex replacement for selected semantic text kinds.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolPkgTextTransformRule {
    /// Uses Rust regex syntax; unsupported assertions and empty matches are rejected.
    pub pattern: String,
    /// Expands $0, numbered captures and $<name>; literals remain literal.
    pub replacement: String,
    /// Selects g, i, m, s or u flags.
    #[serde(default)]
    pub flags: String,
    /// Selects markdown, thinking, or both.
    pub kinds: Vec<String>,
    /// Removes literal substrings from each captured value.
    #[serde(default)]
    pub trimStrings: Vec<String>,
}
/// Executes ordered replacements entirely in Rust after plugin preparation.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolPkgTextTransformProgram {
    /// Applies rules in order with independent streaming state for each text part.
    pub rules: Vec<ToolPkgTextTransformRule>,
}
/// Shares each distinct program once and assigns it to ordered message contexts.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolPkgTextTransformBatch {
    /// Contains the unique ordered replacement pipelines.
    pub programs: Vec<ToolPkgTextTransformProgram>,
    /// Selects one program index for each input context in order.
    pub messagePrograms: Vec<u32>,
}
/// Returns shared native programs or declines the entire batch.
pub enum ToolPkgMessageStreamTransformOutput {
    Variant1(ToolPkgTextTransformBatch), Null, Void,
}
/// Accepts immediate or asynchronous preparation, never per-chunk callbacks.
pub enum ToolPkgMessageStreamTransformReturn {
    Variant1(ToolPkgTextTransformBatch), Null, Void,
    Variant4(JsFuture<ToolPkgMessageStreamTransformOutput>),
}
/// Registers one package-owned native display-program preparer.
pub struct ToolPkgMessageStreamTransformRegistration {
    /// Identifies this preparer within its package.
    pub id: String,
    /// Resolves configuration and context once, before native matching begins.
    pub function: Arc<dyn Fn(ToolPkgMessageStreamTransformEvent) -> ToolPkgMessageStreamTransformReturn + Send + Sync>,
}
