//! Types and host contracts for constructing Compose UI trees in plugin runtime modules.
use super::compose_dsl_material3_generated::*;
use super::toolpkg::ToolPkgJsonValue;
use super::{JsDate, JsFuture, JsOptional};
use serde::{Deserialize, Serialize};
use operit_plugin_sdk_macros::js_declaration;
use std::collections::BTreeMap;
use std::sync::Arc;
/// Options for deriving a theme color token with adjusted opacity.
pub struct ComposeColorTokenMethodsCopyOptions {
    /// Opacity multiplier applied to the derived token.
    pub alpha: f64,
}
/// Gradient direction supported by a canvas brush.
pub enum ComposeCanvasBrushType {
    /// Interpolates colors from the top edge toward the bottom edge.
    VerticalGradient,
    /// Interpolates colors from the shape center to its edge.
    RadialGradient,
}
/// Completion mode returned by the primary-click handler.
pub enum ComposeModifierCombinedClickableOptionsOnClickOutput {
    /// The handler completed during the callback.
    Variant1(()),
    /// The handler continues asynchronously.
    Variant2(JsFuture<()>),
    /// Optional generic result delivered through the host's existing action boundary.
    Variant3(ToolPkgJsonValue),
    Variant4(JsFuture<ToolPkgJsonValue>),
}
/// Completion mode returned by the long-click handler.
pub enum ComposeModifierCombinedClickableOptionsOnLongClickOutput {
    /// The handler completed during the callback.
    Variant1(()),
    /// The handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned by the double-click handler.
pub enum ComposeModifierCombinedClickableOptionsOnDoubleClickOutput {
    /// The handler completed during the callback.
    Variant1(()),
    /// The handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned after a pointer press is recognized.
pub enum ComposeModifierTapGesturesOptionsOnPressOutput {
    /// The press handler completed immediately.
    Variant1(()),
    /// The press handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned after a tap is recognized.
pub enum ComposeModifierTapGesturesOptionsOnTapOutput {
    /// The tap handler completed immediately.
    Variant1(()),
    /// The tap handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned after a double tap is recognized.
pub enum ComposeModifierTapGesturesOptionsOnDoubleTapOutput {
    /// The double-tap handler completed immediately.
    Variant1(()),
    /// The double-tap handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned after a long press is recognized.
pub enum ComposeModifierTapGesturesOptionsOnLongPressOutput {
    /// The long-press handler completed immediately.
    Variant1(()),
    /// The long-press handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned when a drag begins.
pub enum ComposeModifierDragGesturesOptionsOnDragStartOutput {
    /// The drag-start handler completed immediately.
    Variant1(()),
    /// The drag-start handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned for each drag update.
pub enum ComposeModifierDragGesturesOptionsOnDragOutput {
    /// The drag-update handler completed immediately.
    Variant1(()),
    /// The drag-update handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned when a drag ends normally.
pub enum ComposeModifierDragGesturesOptionsOnDragEndOutput {
    /// The drag-end handler completed immediately.
    Variant1(()),
    /// The drag-end handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned when a drag is cancelled.
pub enum ComposeModifierDragGesturesOptionsOnDragCancelOutput {
    /// The cancellation handler completed immediately.
    Variant1(()),
    /// The cancellation handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned for a multi-touch transform update.
pub enum ComposeModifierTransformGesturesOptionsOnGestureOutput {
    /// The transform handler completed immediately.
    Variant1(()),
    /// The transform handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Lifecycle transition reported by an embedded WebView.
pub enum ComposeWebViewLifecycleEventType {
    /// The native WebView instance was created.
    Created,
    /// The native WebView instance was released.
    Disposed,
    /// New page content became visible after navigation committed.
    PageCommitVisible,
    /// The WebView renderer process exited or crashed.
    RenderProcessGone,
}
/// Discriminator for allowing a WebView navigation unchanged.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeWebViewNavigationDecisionVariant1Action {
    /// Lets the WebView continue with the requested navigation.
    #[serde(rename = "allow")]
    Allow,
}
/// Navigation decision that permits the original request.
pub struct ComposeWebViewNavigationDecisionVariant1 {
    /// Selects the allow branch of the navigation decision.
    pub action: ComposeWebViewNavigationDecisionVariant1Action,
}
/// Discriminator for cancelling a WebView navigation.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeWebViewNavigationDecisionVariant2Action {
    /// Stops the requested navigation.
    #[serde(rename = "cancel")]
    Cancel,
}
/// Navigation decision that prevents the requested page from loading.
pub struct ComposeWebViewNavigationDecisionVariant2 {
    /// Selects the cancel branch of the navigation decision.
    pub action: ComposeWebViewNavigationDecisionVariant2Action,
}
/// Discriminator for replacing a WebView navigation request.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeWebViewNavigationDecisionVariant3Action {
    /// Loads a replacement URL instead of the original request.
    #[serde(rename = "rewrite")]
    Rewrite,
}
/// Navigation decision that redirects the WebView to a replacement request.
pub struct ComposeWebViewNavigationDecisionVariant3 {
    /// Selects the rewrite branch of the navigation decision.
    pub action: ComposeWebViewNavigationDecisionVariant3Action,
    /// Replacement URL loaded by the WebView.
    pub url: String,
    /// HTTP headers attached to the replacement request.
    pub headers: Option<BTreeMap<String, String>>,
}
/// Discriminator for handing navigation to an external application.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeWebViewNavigationDecisionVariant4Action {
    /// Opens the target outside the embedded WebView.
    #[serde(rename = "external")]
    External,
}
/// Navigation decision that delegates a target to the host platform.
pub struct ComposeWebViewNavigationDecisionVariant4 {
    /// Selects the external-navigation branch.
    pub action: ComposeWebViewNavigationDecisionVariant4Action,
    /// Target to open externally, or the original request when omitted.
    pub url: Option<String>,
}
/// Synthetic WebView resource response backed by decoded text.
pub struct ComposeWebViewResourceResponseVariant1 {
    /// Media type reported for the response body.
    pub mimeType: Option<String>,
    /// Character encoding used to convert the text body to bytes.
    pub encoding: Option<String>,
    /// HTTP status code exposed to the page.
    pub statusCode: Option<f64>,
    /// HTTP reason phrase paired with the status code.
    pub reasonPhrase: Option<String>,
    /// Response headers exposed to the page.
    pub headers: Option<BTreeMap<String, String>>,
    /// Decoded text used as the response body.
    pub text: String,
    /// Uninhabited marker that excludes a base64 body from this branch.
    pub base64: Option<super::JsNever>,
    /// Uninhabited marker that excludes a file body from this branch.
    pub filePath: Option<super::JsNever>,
}
/// Synthetic WebView resource response backed by base64-encoded bytes.
pub struct ComposeWebViewResourceResponseVariant2 {
    /// Media type reported for the decoded response bytes.
    pub mimeType: Option<String>,
    /// Character encoding metadata reported with the response.
    pub encoding: Option<String>,
    /// HTTP status code exposed to the page.
    pub statusCode: Option<f64>,
    /// HTTP reason phrase paired with the status code.
    pub reasonPhrase: Option<String>,
    /// Response headers exposed to the page.
    pub headers: Option<BTreeMap<String, String>>,
    /// Base64-encoded bytes used as the response body.
    pub base64: String,
    /// Uninhabited marker that excludes a text body from this branch.
    pub text: Option<super::JsNever>,
    /// Uninhabited marker that excludes a file body from this branch.
    pub filePath: Option<super::JsNever>,
}
/// Synthetic WebView resource response streamed from a local file.
pub struct ComposeWebViewResourceResponseVariant3 {
    /// Media type reported for the file contents.
    pub mimeType: Option<String>,
    /// Character encoding metadata reported with the response.
    pub encoding: Option<String>,
    /// HTTP status code exposed to the page.
    pub statusCode: Option<f64>,
    /// HTTP reason phrase paired with the status code.
    pub reasonPhrase: Option<String>,
    /// Response headers exposed to the page.
    pub headers: Option<BTreeMap<String, String>>,
    /// Local path whose contents become the response body.
    pub filePath: String,
    /// Uninhabited marker that excludes a text body from this branch.
    pub text: Option<super::JsNever>,
    /// Uninhabited marker that excludes a base64 body from this branch.
    pub base64: Option<super::JsNever>,
}
/// Discriminator for allowing a resource request unchanged.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeWebViewResourceDecisionVariant1Action {
    /// Lets the WebView fetch the original resource.
    #[serde(rename = "allow")]
    Allow,
}
/// Resource interception decision that permits the original request.
pub struct ComposeWebViewResourceDecisionVariant1 {
    /// Selects the allow branch of the resource decision.
    pub action: ComposeWebViewResourceDecisionVariant1Action,
}
/// Discriminator for blocking a resource request.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeWebViewResourceDecisionVariant2Action {
    /// Prevents the WebView from loading the resource.
    #[serde(rename = "block")]
    Block,
}
/// Resource interception decision that suppresses a request.
pub struct ComposeWebViewResourceDecisionVariant2 {
    /// Selects the block branch of the resource decision.
    pub action: ComposeWebViewResourceDecisionVariant2Action,
}
/// Discriminator for replacing a resource request.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeWebViewResourceDecisionVariant3Action {
    /// Fetches a replacement URL in place of the original resource.
    #[serde(rename = "rewrite")]
    Rewrite,
}
/// Resource interception decision that redirects a request.
pub struct ComposeWebViewResourceDecisionVariant3 {
    /// Selects the rewrite branch of the resource decision.
    pub action: ComposeWebViewResourceDecisionVariant3Action,
    /// Replacement URL used for the intercepted resource.
    pub url: String,
    /// HTTP headers attached to the replacement request.
    pub headers: Option<BTreeMap<String, String>>,
}
/// Discriminator for supplying a synthetic resource response.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeWebViewResourceDecisionVariant4Action {
    /// Completes the request with plugin-provided response data.
    #[serde(rename = "respond")]
    Respond,
}
/// Resource interception decision that returns plugin-provided content.
pub struct ComposeWebViewResourceDecisionVariant4 {
    /// Selects the synthetic-response branch.
    pub action: ComposeWebViewResourceDecisionVariant4Action,
    /// Response body and metadata returned to the page.
    pub response: ComposeWebViewResourceResponse,
}
/// Value returned by a JavaScript interface method exposed to WebView content.
pub enum ComposeWebViewJavascriptInterfaceMethodOutput {
    /// A result available before the callback returns.
    Variant1(serde_json::Value),
    /// A result produced asynchronously.
    Variant2(JsFuture<serde_json::Value>),
}
/// Discriminator for a straight-line canvas command.
pub enum ComposeCanvasLineCommandType {
    /// Draws a segment between two points.
    Line,
}
/// Discriminator for an axis-aligned rectangle canvas command.
pub enum ComposeCanvasRectCommandType {
    /// Draws or fills a rectangle.
    Rect,
}
/// Discriminator for a rounded-rectangle canvas command.
pub enum ComposeCanvasRoundRectCommandType {
    /// Draws or fills a rectangle with rounded corners.
    RoundRect,
}
/// Discriminator for a circular canvas command.
pub enum ComposeCanvasCircleCommandType {
    /// Draws or fills a circle.
    Circle,
}
/// Discriminator for a measured text canvas command.
pub enum ComposeCanvasTextCommandType {
    /// Draws text using the command's layout constraints.
    Text,
}
/// Discriminator for starting a path contour at a point.
pub enum ComposeCanvasMoveToOpType {
    /// Moves the current path position without drawing.
    MoveTo,
}
/// Discriminator for appending a straight segment to a path.
pub enum ComposeCanvasLineToOpType {
    /// Connects the current path position to the supplied point.
    LineTo,
}
/// Discriminator for appending a cubic Bezier segment to a path.
pub enum ComposeCanvasCubicToOpType {
    /// Uses two control points and an end point for the curve.
    CubicTo,
}
/// Discriminator for appending a quadratic Bezier segment to a path.
pub enum ComposeCanvasQuadToOpType {
    /// Uses one control point and an end point for the curve.
    QuadTo,
}
/// Discriminator for closing the current path contour.
pub enum ComposeCanvasCloseOpType {
    /// Connects the current point back to the contour's start.
    Close,
}
/// Discriminator for rendering a sequence of path operations.
pub enum ComposeCanvasDrawPathCommandType {
    /// Draws or fills the assembled path.
    DrawPath,
}
/// Discriminator for a draw-scope rounded rectangle command.
pub enum ComposeCanvasDrawRoundRectCommandType {
    /// Draws or fills a rounded rectangle in the current canvas scope.
    DrawRoundRect,
}
/// Discriminator for a draw-scope text command.
pub enum ComposeCanvasDrawTextCommandType {
    /// Draws text at the supplied canvas position.
    DrawText,
}
/// Discriminator for a draw-scope Material icon command.
pub enum ComposeCanvasDrawIconCommandType {
    /// Draws a named icon at the supplied canvas position.
    DrawIcon,
}
/// Completion mode returned by a modifier click handler.
pub enum ComposeModifierProxyClickableOnClickOutput {
    /// The click handler completed immediately.
    Variant1(()),
    /// The click handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned by a modifier size-change handler.
pub enum ComposeModifierProxyOnSizeChangedOnSizeChangedOutput {
    /// The size-change handler completed immediately.
    Variant1(()),
    /// The size-change handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned by a global-position handler.
pub enum ComposeModifierProxyOnGloballyPositionedOnGloballyPositionedOutput {
    /// The position handler completed immediately.
    Variant1(()),
    /// The position handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned when a composed node finishes loading.
pub enum ComposeCommonPropsOnLoadOutput {
    /// The load handler completed immediately.
    Variant1(()),
    /// The load handler continues asynchronously.
    Variant2(JsFuture<()>),
    /// Returns a generic JSON result through the Compose action response.
    Variant3(ToolPkgJsonValue),
    /// Resolves a generic JSON result through the Compose action response.
    Variant4(JsFuture<ToolPkgJsonValue>),
}
/// Padding accepted as either one uniform inset or axis-specific insets.
pub enum ComposeCommonPropsPadding {
    /// Applies one inset to both axes.
    Variant1(f64),
    /// Applies independent horizontal and vertical insets.
    Variant2(ComposePadding),
}
/// Completion mode returned by a row or box click handler.
pub enum RowPropsOnClickOutput {
    /// The click handler completed immediately.
    Variant1(()),
    /// The click handler continues asynchronously.
    Variant2(JsFuture<()>),
    /// Returns a generic JSON result through the Compose action response.
    Variant3(ToolPkgJsonValue),
    /// Resolves a generic JSON result through the Compose action response.
    Variant4(JsFuture<ToolPkgJsonValue>),
}
/// Label content accepted by a text field.
pub enum TextFieldPropsLabel {
    /// Renders a plain text label.
    Variant1(String),
    /// Renders an arbitrary composed label node.
    Variant2(ComposeChildren),
}
/// Placeholder content accepted by a text field.
pub enum TextFieldPropsPlaceholder {
    /// Renders plain placeholder text.
    Variant1(String),
    /// Renders arbitrary composed placeholder content.
    Variant2(ComposeChildren),
}
/// Completion mode returned by a button click handler.
pub enum ButtonPropsOnClickOutput {
    /// The click handler completed immediately.
    Variant1(()),
    /// The click handler continues asynchronously.
    Variant2(JsFuture<()>),
    /// Returns arbitrary JSON through the existing action response.
    Variant3(ToolPkgJsonValue),
    /// Resolves arbitrary JSON through the existing action response.
    Variant4(JsFuture<ToolPkgJsonValue>),
}
/// Completion mode returned by an icon-button click handler.
pub enum IconButtonPropsOnClickOutput {
    /// The click handler completed immediately.
    Variant1(()),
    /// The click handler continues asynchronously.
    Variant2(JsFuture<()>),
    /// Returns a generic JSON result through the Compose action response.
    Variant3(ToolPkgJsonValue),
    /// Resolves a generic JSON result through the Compose action response.
    Variant4(JsFuture<ToolPkgJsonValue>),
}
/// Completion mode returned by a clickable surface.
pub enum SurfacePropsOnClickOutput {
    /// The click handler completed immediately.
    Variant1(()),
    /// The click handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned when a WebView begins loading a page.
pub enum WebViewPropsOnPageStartedOutput {
    /// The page-start handler completed immediately.
    Variant1(()),
    /// The page-start handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned when a WebView finishes loading a page.
pub enum WebViewPropsOnPageFinishedOutput {
    /// The page-finished handler completed immediately.
    Variant1(()),
    /// The page-finished handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned after a WebView loading error is reported.
pub enum WebViewPropsOnReceivedErrorOutput {
    /// The error handler completed immediately.
    Variant1(()),
    /// The error handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned after an HTTP error response is reported.
pub enum WebViewPropsOnReceivedHttpErrorOutput {
    /// The HTTP-error handler completed immediately.
    Variant1(()),
    /// The HTTP-error handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned after a TLS certificate error is reported.
pub enum WebViewPropsOnReceivedSslErrorOutput {
    /// The TLS-error handler completed immediately.
    Variant1(()),
    /// The TLS-error handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned when WebView content starts a download.
pub enum WebViewPropsOnDownloadStartOutput {
    /// The download handler completed immediately.
    Variant1(()),
    /// The download handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned after a page console message is delivered.
pub enum WebViewPropsOnConsoleMessageOutput {
    /// The console handler completed immediately.
    Variant1(()),
    /// The console handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned when the WebView URL changes.
pub enum WebViewPropsOnUrlChangedOutput {
    /// The navigation handler completed immediately.
    Variant1(()),
    /// The navigation handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned when page loading progress changes.
pub enum WebViewPropsOnProgressChangedOutput {
    /// The progress handler completed immediately.
    Variant1(()),
    /// The progress handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned after a WebView state snapshot changes.
pub enum WebViewPropsOnStateChangedOutput {
    /// The state handler completed immediately.
    Variant1(()),
    /// The state handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Completion mode returned after a WebView lifecycle transition.
pub enum WebViewPropsOnLifecycleEventOutput {
    /// The lifecycle handler completed immediately.
    Variant1(()),
    /// The lifecycle handler continues asynchronously.
    Variant2(JsFuture<()>),
}
/// Navigation decision returned directly or after asynchronous evaluation.
pub enum WebViewPropsOnShouldOverrideUrlLoadingOutput {
    /// Applies a navigation decision immediately.
    Variant1(ComposeWebViewNavigationDecision),
    /// Resolves an optional navigation decision asynchronously.
    Variant2(JsFuture<JsOptional<ComposeWebViewNavigationDecision>>),
}
/// Resource interception decision returned directly or asynchronously.
pub enum WebViewPropsOnInterceptRequestOutput {
    /// Applies a resource decision immediately.
    Variant1(ComposeWebViewResourceDecision),
    /// Resolves an optional resource decision asynchronously.
    Variant2(JsFuture<JsOptional<ComposeWebViewResourceDecision>>),
}
/// Scalar value accepted when interpolating a Compose template.
pub enum ComposeTemplateValuesAdditionalValue {
    /// Inserts text into the template.
    Variant1(String),
    /// Inserts a numeric value into the template.
    Variant2(f64),
    /// Inserts a boolean value into the template.
    Variant3(bool),
}
/// Complete node-factory surface exposed through `ComposeDslContext::UI`.
pub struct ComposeDslContextUIIntersection {
    /// Factories for the core Compose DSL components.
    pub member_1: ComposeUiFactoryRegistry,
    /// Factories generated for Material 3 components.
    pub member_2: ComposeMaterial3GeneratedUiFactoryRegistry,
}
/// Stable mutable reference retained across renders for a keyed screen instance.
pub struct ComposeDslContextMethodsUseRefReturn<T> {
    /// Current value stored in the persistent reference.
    pub current: T,
}
/// Completion mode for updating one runtime environment entry.
pub type ComposeDslContextMethodsSetEnvReturn = JsFuture<()>;
/// Completion mode for requesting route navigation.
pub type ComposeDslContextMethodsNavigateReturn = JsFuture<()>;
/// Completion mode for displaying a host toast.
pub type ComposeDslContextMethodsShowToastReturn = JsFuture<()>;
/// Completion mode for forwarding an error to the host.
pub enum ComposeDslContextMethodsReportErrorReturn {
    /// Error reporting completes asynchronously.
    Variant1(JsFuture<()>),
    /// The host accepted the error immediately.
    Variant2(()),
}
/// Completion mode for a batch of runtime environment updates.
pub type ComposeDslContextMethodsSetEnvsReturn = JsFuture<()>;
/// Availability result for an imported package, returned immediately or asynchronously.
pub enum ComposeDslContextMethodsIsPackageImportedReturn {
    /// Resolves package availability asynchronously.
    Variant1(JsFuture<bool>),
    /// Reports package availability immediately.
    Variant2(bool),
}
/// Package identifier produced when an import operation completes.
pub enum ComposeDslContextMethodsImportPackageReturn {
    /// Resolves the imported package identifier asynchronously.
    Variant1(JsFuture<String>),
    /// Returns the imported package identifier immediately.
    Variant2(String),
}
/// Package identifier produced when an imported package is removed.
pub enum ComposeDslContextMethodsRemovePackageReturn {
    /// Resolves the removed package identifier asynchronously.
    Variant1(JsFuture<String>),
    /// Returns the removed package identifier immediately.
    Variant2(String),
}
/// Package identifier produced when selecting an imported package for use.
pub enum ComposeDslContextMethodsUsePackageReturn {
    /// Resolves the selected package identifier asynchronously.
    Variant1(JsFuture<String>),
    /// Returns the selected package identifier immediately.
    Variant2(String),
}
/// Imported package names returned immediately or asynchronously.
pub enum ComposeDslContextMethodsListImportedPackagesReturn {
    /// Resolves the package list asynchronously.
    Variant1(JsFuture<Vec<String>>),
    /// Returns the package list immediately.
    Variant2(Vec<String>),
}
/// Resolved runtime tool name returned immediately or asynchronously.
pub enum ComposeDslContextMethodsResolveToolNameReturn {
    /// Resolves the runtime name asynchronously.
    Variant1(JsFuture<String>),
    /// Returns the runtime name immediately.
    Variant2(String),
}
/// Root node produced by a Compose screen renderer.
pub enum ComposeDslScreenOutput {
    /// Supplies the completed node tree immediately.
    Variant1(ComposeNode),
    /// Builds the node tree asynchronously.
    Variant2(JsFuture<ComposeNode>),
}
/// Material typography role used to select themed text metrics.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeTextStyle {
    /// Small headline typography.
    #[serde(rename = "headlineSmall")]
    HeadlineSmall,
    /// Medium headline typography.
    #[serde(rename = "headlineMedium")]
    HeadlineMedium,
    /// Large title typography.
    #[serde(rename = "titleLarge")]
    TitleLarge,
    /// Medium title typography.
    #[serde(rename = "titleMedium")]
    TitleMedium,
    /// Small title typography.
    #[serde(rename = "titleSmall")]
    TitleSmall,
    /// Large body-copy typography.
    #[serde(rename = "bodyLarge")]
    BodyLarge,
    /// Medium body-copy typography.
    #[serde(rename = "bodyMedium")]
    BodyMedium,
    /// Small body-copy typography.
    #[serde(rename = "bodySmall")]
    BodySmall,
    /// Large label typography for prominent controls.
    #[serde(rename = "labelLarge")]
    LabelLarge,
    /// Medium label typography for controls and annotations.
    #[serde(rename = "labelMedium")]
    LabelMedium,
    /// Small label typography for compact annotations.
    #[serde(rename = "labelSmall")]
    LabelSmall,
}
/// Distribution strategy for children along a layout's main axis.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeArrangement {
    /// Packs children against the main-axis start.
    #[serde(rename = "start")]
    Start,
    /// Packs children around the main-axis center.
    #[serde(rename = "center")]
    Center,
    /// Packs children against the main-axis end.
    #[serde(rename = "end")]
    End,
    /// Places equal gaps only between adjacent children.
    #[serde(rename = "spaceBetween")]
    SpaceBetween,
    /// Places equal space around every child, including outer edges.
    #[serde(rename = "spaceAround")]
    SpaceAround,
    /// Places equal gaps between children and both outer edges.
    #[serde(rename = "spaceEvenly")]
    SpaceEvenly,
}
/// Cross-axis placement for children inside a layout container.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeAlignment {
    /// Aligns to the top-left corner of a two-dimensional box.
    #[serde(rename = "topStart")]
    TopStart,
    /// Centers horizontally along the top edge of a box.
    #[serde(rename = "topCenter")]
    TopCenter,
    /// Aligns to the top-right corner of a box.
    #[serde(rename = "topEnd")]
    TopEnd,
    /// Aligns children with the cross-axis start edge.
    #[serde(rename = "start")]
    Start,
    /// Centers children on the cross axis.
    #[serde(rename = "center")]
    Center,
    /// Aligns children with the cross-axis end edge.
    #[serde(rename = "end")]
    End,
    /// Aligns to the bottom-left corner of a box.
    #[serde(rename = "bottomStart")]
    BottomStart,
    /// Centers horizontally along the bottom edge of a box.
    #[serde(rename = "bottomCenter")]
    BottomCenter,
    /// Aligns to the bottom-right corner of a box.
    #[serde(rename = "bottomEnd")]
    BottomEnd,
}
/// Geometry used to clip or outline a Compose component.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeShapeType {
    /// Uses smoothly rounded corners.
    #[serde(rename = "rounded")]
    Rounded,
    /// Uses diagonally cut corners.
    #[serde(rename = "cut")]
    Cut,
    /// Clips content to a circle.
    #[serde(rename = "circle")]
    Circle,
    /// Uses fully rounded ends based on component height.
    #[serde(rename = "pill")]
    Pill,
}
/// Shape geometry with optional uniform, logical, or physical corner radii.
pub struct ComposeShape {
    /// Geometry family used to interpret the radius fields.
    pub r#type: Option<ComposeShapeType>,
    /// Uniform radius applied to every corner.
    pub cornerRadius: Option<f64>,
    /// Radius used by circular or pill geometry.
    pub radius: Option<f64>,
    /// Radius at the top corner on the layout-direction start side.
    pub topStart: Option<f64>,
    /// Radius at the top corner on the layout-direction end side.
    pub topEnd: Option<f64>,
    /// Radius at the bottom corner on the layout-direction start side.
    pub bottomStart: Option<f64>,
    /// Radius at the bottom corner on the layout-direction end side.
    pub bottomEnd: Option<f64>,
    /// Radius at the physical top-left corner.
    pub topLeft: Option<f64>,
    /// Radius at the physical top-right corner.
    pub topRight: Option<f64>,
    /// Radius at the physical bottom-left corner.
    pub bottomLeft: Option<f64>,
    /// Radius at the physical bottom-right corner.
    pub bottomRight: Option<f64>,
}
/// Stroke rendered around a component boundary.
pub struct ComposeBorder {
    /// Thickness of the border stroke.
    pub width: Option<f64>,
    /// Solid or themed color used for the stroke.
    pub color: Option<ComposeColor>,
    /// Opacity multiplier applied to the border color.
    pub alpha: Option<f64>,
}
/// Insets applied symmetrically on the horizontal and vertical axes.
pub struct ComposePadding {
    /// Overrides the top inset independently of symmetric padding.
    pub top: Option<f64>,
    /// Overrides the bottom inset independently of symmetric padding.
    pub bottom: Option<f64>,
    /// Overrides the leading inset independently of symmetric padding.
    pub start: Option<f64>,
    /// Overrides the trailing inset independently of symmetric padding.
    pub end: Option<f64>,
    /// Inset applied to the start and end edges.
    pub horizontal: Option<f64>,
    /// Inset applied to the top and bottom edges.
    pub vertical: Option<f64>,
}
/// Independently styled edges of a rectangular border.
pub struct ComposeBorderSides {
    /// Leading vertical edge.
    pub start: Option<ComposeBorder>,
    /// Trailing vertical edge.
    pub end: Option<ComposeBorder>,
    /// Upper horizontal edge.
    pub top: Option<ComposeBorder>,
    /// Lower horizontal edge.
    pub bottom: Option<ComposeBorder>,
}
/// Coordinate unit accepted by canvas drawing commands.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeCanvasUnit {
    /// Physical display pixels.
    #[serde(rename = "px")]
    Px,
    /// Density-independent pixels.
    #[serde(rename = "dp")]
    Dp,
    /// Fraction of the relevant canvas dimension.
    #[serde(rename = "fraction")]
    Fraction,
}
/// Numeric canvas quantity paired with an explicit coordinate unit.
pub struct ComposeUnitValue {
    /// Scalar magnitude before unit conversion.
    pub value: f64,
    /// Coordinate space in which the magnitude is expressed.
    pub unit: ComposeCanvasUnit,
}
/// Canvas quantity expressed either in the command's default unit or explicitly.
pub enum ComposeCanvasNumber {
    /// Uses the surrounding command's unit setting.
    Variant1(f64),
    /// Carries its own pixel, density-independent, or fractional unit.
    Variant2(ComposeUnitValue),
}
/// Rendering behavior when laid-out text exceeds its bounds.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeTextOverflow {
    /// Cuts off glyphs outside the layout bounds.
    #[serde(rename = "clip")]
    Clip,
    /// Replaces the truncated tail with an ellipsis.
    #[serde(rename = "ellipsis")]
    Ellipsis,
}
/// Scaling strategy for fitting visual content into destination bounds.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeContentScale {
    /// Preserves aspect ratio while fitting entirely inside the bounds.
    #[serde(rename = "fit")]
    Fit,
    /// Preserves aspect ratio while covering the bounds and cropping overflow.
    #[serde(rename = "crop")]
    Crop,
    /// Stretches independently on both axes to fill the bounds.
    #[serde(rename = "fillBounds")]
    FillBounds,
    /// Scales to fill the width while preserving aspect ratio.
    #[serde(rename = "fillWidth")]
    FillWidth,
    /// Scales to fill the height while preserving aspect ratio.
    #[serde(rename = "fillHeight")]
    FillHeight,
    /// Shrinks oversized content to fit without enlarging smaller content.
    #[serde(rename = "inside")]
    Inside,
    /// Draws content at its intrinsic size.
    #[serde(rename = "none")]
    None,
}
/// Constraints used to measure text before constructing a canvas layout.
pub struct ComposeTextMeasureRequest {
    /// Text whose rendered bounds are requested.
    pub text: String,
    /// Font size used for measurement.
    pub fontSize: Option<f64>,
    /// Maximum line width available to the text layout.
    pub maxWidth: f64,
    /// Maximum total height available to the text layout.
    pub maxHeight: Option<f64>,
    /// Minimum width reserved for the measured layout.
    pub minWidth: Option<f64>,
    /// Minimum height reserved for the measured layout.
    pub minHeight: Option<f64>,
    /// Maximum number of laid-out lines.
    pub maxLines: Option<f64>,
    /// Clipping behavior when the text exceeds its constraints.
    pub overflow: Option<ComposeTextOverflow>,
}
/// Final bounds of a text layout after applying measurement constraints.
pub struct ComposeTextMeasureResult {
    /// Measured layout width.
    pub width: f64,
    /// Measured layout height.
    pub height: f64,
}
/// Reference to a named theme color with an optional opacity adjustment.
pub struct ComposeColorToken {
    /// Host-resolved token name in the active Material color scheme.
    pub __colorToken: String,
    /// Opacity multiplier applied when resolving the token.
    pub alpha: Option<f64>,
    /// Optional background used for native alpha compositing.
    pub over: Option<Box<ComposeColor>>,
}
/// Operations available on a theme color token.
pub trait ComposeColorTokenMethods: Send + Sync {
    /// Derives the same theme color with a different opacity multiplier.
    fn copy(&self, options: ComposeColorTokenMethodsCopyOptions) -> ComposeColorToken;
}
/// Color supplied either as a concrete CSS-style value or a theme token.
pub enum ComposeColor {
    /// Uses a concrete color string understood by the host renderer.
    Variant1(String),
    /// Resolves a semantic color from the active Material theme.
    Variant2(ComposeColorToken),
    /// Retains floating-point opacity for a concrete color without quantizing it to ARGB8.
    Variant3(ComposeColorValue),
}
/// A concrete color with native floating-point opacity.
pub struct ComposeColorValue {
    /// CSS-style hexadecimal color.
    pub value: String,
    /// Optional opacity replacing the color's original alpha channel.
    pub alpha: Option<f64>,
    /// Optional background used for native alpha compositing.
    pub over: Option<Box<ComposeColor>>,
}
/// Named semantic colors available from the active Material theme.
pub struct ComposeColorScheme {
    /// Maps Material color-role names to host-resolved tokens.
    pub additional_properties: BTreeMap<String, ComposeColorToken>,
}
/// Material theme values exposed while rendering a Compose DSL screen.
pub struct ComposeMaterialTheme {
    /// Semantic color roles for the active light or dark theme.
    pub colorScheme: ComposeColorScheme,
}
/// Multi-color paint used to fill canvas geometry.
pub struct ComposeCanvasBrush {
    /// Gradient direction used to interpolate the color stops.
    pub r#type: ComposeCanvasBrushType,
    /// Ordered color stops from the start edge to the end edge.
    pub colors: Vec<ComposeColor>,
}
/// Horizontal placement used by width and box-layout modifiers.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeHorizontalAlignment {
    /// Aligns to the logical start edge.
    #[serde(rename = "start")]
    Start,
    /// Centers on the horizontal axis.
    #[serde(rename = "center")]
    Center,
    /// Aligns to the logical end edge.
    #[serde(rename = "end")]
    End,
    /// Aligns to the physical left edge.
    #[serde(rename = "left")]
    Left,
    /// Aligns to the physical right edge.
    #[serde(rename = "right")]
    Right,
    /// Uses Compose's explicit horizontal-center alignment.
    #[serde(rename = "centerHorizontally")]
    CenterHorizontally,
}
/// Vertical placement used by height and box-layout modifiers.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeVerticalAlignment {
    /// Aligns to the top edge.
    #[serde(rename = "top")]
    Top,
    /// Centers on the vertical axis.
    #[serde(rename = "center")]
    Center,
    /// Aligns to the bottom edge.
    #[serde(rename = "bottom")]
    Bottom,
    /// Aligns to the logical start of the vertical axis.
    #[serde(rename = "start")]
    Start,
    /// Aligns to the logical end of the vertical axis.
    #[serde(rename = "end")]
    End,
    /// Uses Compose's explicit vertical-center alignment.
    #[serde(rename = "centerVertically")]
    CenterVertically,
}
/// Two-dimensional placement of content inside a box.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeBoxAlignment {
    /// Centers content on both axes.
    #[serde(rename = "center")]
    Center,
    /// Aligns content to the top-start corner.
    #[serde(rename = "topStart")]
    TopStart,
    /// Alias for top-start alignment.
    #[serde(rename = "startTop")]
    StartTop,
    /// Centers content along the top edge.
    #[serde(rename = "topCenter")]
    TopCenter,
    /// Alias for top-center alignment.
    #[serde(rename = "centerTop")]
    CenterTop,
    /// Aligns content to the top-end corner.
    #[serde(rename = "topEnd")]
    TopEnd,
    /// Alias for top-end alignment.
    #[serde(rename = "endTop")]
    EndTop,
    /// Centers content along the start edge.
    #[serde(rename = "centerStart")]
    CenterStart,
    /// Alias for center-start alignment.
    #[serde(rename = "startCenter")]
    StartCenter,
    /// Centers content along the end edge.
    #[serde(rename = "centerEnd")]
    CenterEnd,
    /// Alias for center-end alignment.
    #[serde(rename = "endCenter")]
    EndCenter,
    /// Aligns content to the bottom-start corner.
    #[serde(rename = "bottomStart")]
    BottomStart,
    /// Alias for bottom-start alignment.
    #[serde(rename = "startBottom")]
    StartBottom,
    /// Centers content along the bottom edge.
    #[serde(rename = "bottomCenter")]
    BottomCenter,
    /// Alias for bottom-center alignment.
    #[serde(rename = "centerBottom")]
    CenterBottom,
    /// Aligns content to the bottom-end corner.
    #[serde(rename = "bottomEnd")]
    BottomEnd,
    /// Alias for bottom-end alignment.
    #[serde(rename = "endBottom")]
    EndBottom,
}
/// Alignment accepted by a modifier in horizontal, vertical, or box scope.
pub enum ComposeModifierAlign {
    /// Uses a horizontal-axis alignment.
    Variant1(ComposeHorizontalAlignment),
    /// Uses a vertical-axis alignment.
    Variant2(ComposeVerticalAlignment),
    /// Uses a two-dimensional box alignment.
    Variant3(ComposeBoxAlignment),
}
/// Edge insets added by a padding modifier.
pub struct ComposeModifierPadding {
    /// Uniform inset applied to every edge.
    pub all: Option<f64>,
    /// Inset applied to the logical start and end edges.
    pub horizontal: Option<f64>,
    /// Inset applied to the top and bottom edges.
    pub vertical: Option<f64>,
    /// Inset on the layout-direction start edge.
    pub start: Option<f64>,
    /// Inset on the top edge.
    pub top: Option<f64>,
    /// Inset on the layout-direction end edge.
    pub end: Option<f64>,
    /// Inset on the bottom edge.
    pub bottom: Option<f64>,
}
/// Translation applied to a node after layout measurement.
pub struct ComposeModifierOffset {
    /// Horizontal displacement from the laid-out position.
    pub x: Option<f64>,
    /// Vertical displacement from the laid-out position.
    pub y: Option<f64>,
}
/// Minimum and maximum extent for one layout axis.
pub struct ComposeModifierAxisBounds {
    /// Smallest permitted extent on the axis.
    pub min: Option<f64>,
    /// Largest permitted extent on the axis.
    pub max: Option<f64>,
}
/// Horizontal measurement constraints accepted by `widthIn`.
pub struct ComposeModifierWidthBounds {
    /// Generic axis bounds accepted as shorthand width limits.
    pub base_compose_modifier_axis_bounds: ComposeModifierAxisBounds,
    /// Explicit minimum measured width.
    pub minWidth: Option<f64>,
    /// Explicit maximum measured width.
    pub maxWidth: Option<f64>,
}
/// Vertical measurement constraints accepted by `heightIn`.
pub struct ComposeModifierHeightBounds {
    /// Generic axis bounds accepted as shorthand height limits.
    pub base_compose_modifier_axis_bounds: ComposeModifierAxisBounds,
    /// Explicit minimum measured height.
    pub minHeight: Option<f64>,
    /// Explicit maximum measured height.
    pub maxHeight: Option<f64>,
}
/// Independent width and height constraints accepted by `sizeIn`.
pub struct ComposeModifierSizeBounds {
    /// Shorthand minimum applied to both dimensions.
    pub min: Option<f64>,
    /// Shorthand maximum applied to both dimensions.
    pub max: Option<f64>,
    /// Minimum measured width.
    pub minWidth: Option<f64>,
    /// Minimum measured height.
    pub minHeight: Option<f64>,
    /// Maximum measured width.
    pub maxWidth: Option<f64>,
    /// Maximum measured height.
    pub maxHeight: Option<f64>,
}
/// Default minimum dimensions used only when incoming constraints permit them.
pub struct ComposeModifierDefaultMinSize {
    /// Shorthand minimum applied to both width and height.
    pub all: Option<f64>,
    /// Preferred minimum width.
    pub minWidth: Option<f64>,
    /// Preferred minimum height.
    pub minHeight: Option<f64>,
}
/// Horizontal placement when wrapping a node to its measured width.
pub struct ComposeModifierWrapContentWidthOptions {
    /// Position of wrapped content within the available width.
    pub align: Option<ComposeHorizontalAlignment>,
    /// Whether measurement may ignore the incoming maximum width.
    pub unbounded: Option<bool>,
}
/// Vertical placement when wrapping a node to its measured height.
pub struct ComposeModifierWrapContentHeightOptions {
    /// Position of wrapped content within the available height.
    pub align: Option<ComposeVerticalAlignment>,
    /// Whether measurement may ignore the incoming maximum height.
    pub unbounded: Option<bool>,
}
/// Two-dimensional placement when wrapping a node to its measured size.
pub struct ComposeModifierWrapContentSizeOptions {
    /// Position of wrapped content within the available bounds.
    pub align: Option<ComposeBoxAlignment>,
    /// Whether measurement may ignore incoming maximum dimensions.
    pub unbounded: Option<bool>,
}
/// Shadow elevation, outline, and clipping applied by a modifier.
pub struct ComposeModifierShadowOptions {
    /// Elevation used to calculate blur and offset.
    pub elevation: f64,
    /// Outline from which the shadow is cast.
    pub shape: Option<ComposeShape>,
    /// Whether child drawing is clipped to the shadow outline.
    pub clip: Option<bool>,
}
/// Primary, long-press, and double-click callbacks installed as one gesture detector.
pub struct ComposeModifierCombinedClickableOptions {
    /// Handles a recognized primary click.
    pub onClick:
        Arc<dyn Fn() -> ComposeModifierCombinedClickableOptionsOnClickOutput + Send + Sync>,
    /// Handles a recognized long press when supplied.
    pub onLongClick: Option<
        Arc<dyn Fn() -> ComposeModifierCombinedClickableOptionsOnLongClickOutput + Send + Sync>,
    >,
    /// Handles a recognized double click when supplied.
    pub onDoubleClick: Option<
        Arc<dyn Fn() -> ComposeModifierCombinedClickableOptionsOnDoubleClickOutput + Send + Sync>,
    >,
}
/// Pointer location reported in the target node's local coordinate space.
pub struct ComposePointerOffsetEvent {
    /// Horizontal pointer coordinate.
    pub x: f64,
    /// Vertical pointer coordinate.
    pub y: f64,
}
/// Pointer position and movement delta for one drag update.
pub struct ComposeDragGestureEvent {
    /// Current pointer location in local coordinates.
    pub base_compose_pointer_offset_event: ComposePointerOffsetEvent,
    /// Horizontal movement since the preceding drag event.
    pub deltaX: f64,
    /// Vertical movement since the preceding drag event.
    pub deltaY: f64,
}
/// Measured dimensions reported after a node's layout size changes.
pub struct ComposeSizeChangedEvent {
    /// New measured width.
    pub width: f64,
    /// New measured height.
    pub height: f64,
}
/// Node bounds expressed in both root and host-window coordinate spaces.
pub struct ComposeGloballyPositionedEvent {
    /// Horizontal offset from the Compose root.
    pub rootX: f64,
    /// Vertical offset from the Compose root.
    pub rootY: f64,
    /// Measured node width.
    pub width: f64,
    /// Measured node height.
    pub height: f64,
    /// Horizontal offset from the host window.
    pub windowX: f64,
    /// Vertical offset from the host window.
    pub windowY: f64,
}
/// Callbacks for distinct press and tap gestures on a node.
pub struct ComposeModifierTapGesturesOptions {
    /// Runs as soon as a pointer press is recognized.
    pub onPress: Option<
        Arc<
            dyn Fn(ComposePointerOffsetEvent) -> ComposeModifierTapGesturesOptionsOnPressOutput
                + Send
                + Sync,
        >,
    >,
    /// Runs after a single tap is recognized.
    pub onTap: Option<
        Arc<
            dyn Fn(ComposePointerOffsetEvent) -> ComposeModifierTapGesturesOptionsOnTapOutput
                + Send
                + Sync,
        >,
    >,
    /// Runs after two taps are recognized within the gesture interval.
    pub onDoubleTap: Option<
        Arc<
            dyn Fn(ComposePointerOffsetEvent) -> ComposeModifierTapGesturesOptionsOnDoubleTapOutput
                + Send
                + Sync,
        >,
    >,
    /// Runs when a press exceeds the long-press threshold.
    pub onLongPress: Option<
        Arc<
            dyn Fn(ComposePointerOffsetEvent) -> ComposeModifierTapGesturesOptionsOnLongPressOutput
                + Send
                + Sync,
        >,
    >,
}
/// Callbacks describing the start, updates, and termination of a drag gesture.
pub struct ComposeModifierDragGesturesOptions {
    /// Receives the pointer location where dragging begins.
    pub onDragStart: Option<
        Arc<
            dyn Fn(ComposePointerOffsetEvent) -> ComposeModifierDragGesturesOptionsOnDragStartOutput
                + Send
                + Sync,
        >,
    >,
    /// Receives each pointer position and incremental movement during dragging.
    pub onDrag: Option<
        Arc<
            dyn Fn(ComposeDragGestureEvent) -> ComposeModifierDragGesturesOptionsOnDragOutput
                + Send
                + Sync,
        >,
    >,
    /// Runs when the pointer is released after a successful drag.
    pub onDragEnd:
        Option<Arc<dyn Fn() -> ComposeModifierDragGesturesOptionsOnDragEndOutput + Send + Sync>>,
    /// Runs when another gesture or lifecycle event cancels the drag.
    pub onDragCancel:
        Option<Arc<dyn Fn() -> ComposeModifierDragGesturesOptionsOnDragCancelOutput + Send + Sync>>,
}
/// Configuration for combined pan, pinch-zoom, and rotation gestures.
pub struct ComposeModifierTransformGesturesOptions {
    /// Locks gesture recognition to pan and zoom after those motions win the slop race.
    pub panZoomLock: Option<bool>,
    /// Receives the centroid and incremental pan, zoom, and rotation deltas.
    pub onGesture: Arc<
        dyn Fn(
                ComposeCanvasTransformEvent,
            ) -> ComposeModifierTransformGesturesOptionsOnGestureOutput
            + Send
            + Sync,
    >,
}
/// Persistent scale and translation applied while drawing a canvas.
pub struct ComposeCanvasTransform {
    /// Uniform scale factor applied to canvas content.
    pub scale: Option<f64>,
    /// Horizontal translation after scaling.
    pub offsetX: Option<f64>,
    /// Vertical translation after scaling.
    pub offsetY: Option<f64>,
    /// Horizontal coordinate around which scaling is performed.
    pub pivotX: Option<f64>,
    /// Vertical coordinate around which scaling is performed.
    pub pivotY: Option<f64>,
}
/// Incremental multi-touch transform reported by a canvas gesture detector.
pub struct ComposeCanvasTransformEvent {
    /// Horizontal center of the active pointers.
    pub centroidX: f64,
    /// Vertical center of the active pointers.
    pub centroidY: f64,
    /// Horizontal translation since the preceding event.
    pub panX: f64,
    /// Vertical translation since the preceding event.
    pub panY: f64,
    /// Multiplicative scale delta since the preceding event.
    pub zoom: f64,
    /// Rotation delta around the pointer centroid.
    pub rotation: f64,
}
/// Canvas dimensions reported after layout measurement changes.
pub struct ComposeCanvasSizeEvent {
    /// New measured width and height of the drawing surface.
    pub base_compose_size_changed_event: ComposeSizeChangedEvent,
}
/// Page metadata captured at the start or completion of WebView navigation.
pub struct ComposeWebViewPageEvent {
    /// Page URL known at the time of the callback.
    pub url: JsOptional<String>,
    /// Current document title, when available.
    pub title: JsOptional<String>,
    /// Whether backward history navigation is currently possible.
    pub canGoBack: Option<bool>,
    /// Whether forward history navigation is currently possible.
    pub canGoForward: Option<bool>,
}
/// Details emitted when the WebView's active URL changes.
pub struct ComposeWebViewNavigationEvent {
    /// Newly active or requested URL.
    pub url: JsOptional<String>,
    /// Whether the navigation targets the top-level document.
    pub isMainFrame: Option<bool>,
    /// HTTP method used by the navigation request.
    pub method: JsOptional<String>,
}
/// Snapshot emitted as the current page advances through loading.
pub struct ComposeWebViewProgressEvent {
    /// Host-reported loading completion value.
    pub progress: f64,
    /// URL associated with the loading page.
    pub url: JsOptional<String>,
    /// Current document title, when available.
    pub title: JsOptional<String>,
}
/// Network or content-loading failure reported by a WebView.
pub struct ComposeWebViewErrorEvent {
    /// Platform WebView error code.
    pub errorCode: f64,
    /// Human-readable platform error description.
    pub description: JsOptional<String>,
    /// Resource URL that failed to load.
    pub url: JsOptional<String>,
}
/// Non-success HTTP response observed while loading WebView content.
pub struct ComposeWebViewHttpErrorEvent {
    /// HTTP response status code.
    pub statusCode: JsOptional<f64>,
    /// HTTP reason phrase supplied by the server.
    pub reasonPhrase: JsOptional<String>,
    /// URL whose response contained the error status.
    pub url: JsOptional<String>,
    /// Whether the failed response belongs to the top-level document.
    pub isMainFrame: Option<bool>,
}
/// TLS certificate validation failure observed by a WebView.
pub struct ComposeWebViewSslErrorEvent {
    /// Platform code for the primary certificate failure.
    pub primaryError: JsOptional<f64>,
    /// HTTPS URL whose certificate failed validation.
    pub url: JsOptional<String>,
}
/// Download request initiated by content inside a WebView.
pub struct ComposeWebViewDownloadEvent {
    /// URL of the file requested for download.
    pub url: String,
    /// User-Agent associated with the request.
    pub userAgent: JsOptional<String>,
    /// Server content-disposition header used to infer a filename.
    pub contentDisposition: JsOptional<String>,
    /// Reported media type of the download.
    pub mimeType: JsOptional<String>,
    /// Reported download size in bytes.
    pub contentLength: JsOptional<f64>,
    /// Filename derived by the host from URL and response metadata.
    pub suggestedFileName: JsOptional<String>,
}
/// Console entry emitted by JavaScript running in WebView content.
pub struct ComposeWebViewConsoleEvent {
    /// Text written to the page console.
    pub message: JsOptional<String>,
    /// Script URL or source identifier that emitted the entry.
    pub sourceId: JsOptional<String>,
    /// Source line associated with the entry.
    pub lineNumber: JsOptional<f64>,
    /// Console severity such as debug, warning, or error.
    pub level: JsOptional<String>,
}
/// Current navigation and loading state of a controlled WebView.
pub struct ComposeWebViewState {
    /// URL currently displayed or being loaded.
    pub url: JsOptional<String>,
    /// Current document title.
    pub title: JsOptional<String>,
    /// Whether the WebView is actively loading content.
    pub loading: bool,
    /// Host-reported loading completion value.
    pub progress: f64,
    /// Whether backward navigation is available in history.
    pub canGoBack: bool,
    /// Whether forward navigation is available in history.
    pub canGoForward: bool,
}
/// WebView lifecycle transition accompanied by the latest page state.
pub struct ComposeWebViewLifecycleEvent {
    /// Native lifecycle transition that triggered the event.
    pub r#type: ComposeWebViewLifecycleEventType,
    /// Active URL when the transition occurred.
    pub url: JsOptional<String>,
    /// Active document title when available.
    pub title: JsOptional<String>,
    /// Whether loading was active during the transition.
    pub loading: Option<bool>,
    /// Loading completion value captured with the transition.
    pub progress: Option<f64>,
    /// Whether backward history navigation was available.
    pub canGoBack: Option<bool>,
    /// Whether forward history navigation was available.
    pub canGoForward: Option<bool>,
    /// Whether renderer termination was caused by a crash.
    pub didCrash: Option<bool>,
    /// Platform renderer priority recorded when the process exited.
    pub rendererPriorityAtExit: JsOptional<f64>,
}
/// Top-level or subframe navigation request offered to plugin interception.
pub struct ComposeWebViewNavigationRequest {
    /// Destination requested by the page or user.
    pub url: String,
    /// HTTP method used for the navigation.
    pub method: JsOptional<String>,
    /// Request headers visible to the WebView host.
    pub headers: Option<BTreeMap<String, String>>,
    /// Whether the request targets the top-level document.
    pub isMainFrame: Option<bool>,
    /// Whether a user gesture initiated the request.
    pub hasGesture: Option<bool>,
    /// Whether the request follows an HTTP or script redirect.
    pub isRedirect: Option<bool>,
    /// Parsed URL scheme used for protocol-specific decisions.
    pub scheme: JsOptional<String>,
}
/// Action selected by a plugin after inspecting a navigation request.
pub enum ComposeWebViewNavigationDecision {
    /// Continues the original navigation.
    Variant1(ComposeWebViewNavigationDecisionVariant1),
    /// Cancels the original navigation.
    Variant2(ComposeWebViewNavigationDecisionVariant2),
    /// Replaces the original navigation with another request.
    Variant3(ComposeWebViewNavigationDecisionVariant3),
    /// Delegates the target to an external application.
    Variant4(ComposeWebViewNavigationDecisionVariant4),
}
/// Document or subresource request offered to WebView resource interception.
pub struct ComposeWebViewResourceRequest {
    /// URL of the requested resource.
    pub url: String,
    /// HTTP method used for the request.
    pub method: JsOptional<String>,
    /// Request headers visible to the WebView host.
    pub headers: Option<BTreeMap<String, String>>,
    /// Whether the resource is the top-level document.
    pub isMainFrame: Option<bool>,
    /// Whether a user gesture initiated the request.
    pub hasGesture: Option<bool>,
    /// Whether the request follows a redirect.
    pub isRedirect: Option<bool>,
    /// Parsed URL scheme used for protocol-specific handling.
    pub scheme: JsOptional<String>,
}
/// Body source used when a plugin supplies a synthetic WebView response.
pub enum ComposeWebViewResourceResponse {
    /// Serves decoded text.
    Variant1(ComposeWebViewResourceResponseVariant1),
    /// Serves base64-encoded binary content.
    Variant2(ComposeWebViewResourceResponseVariant2),
    /// Serves the contents of a local file.
    Variant3(ComposeWebViewResourceResponseVariant3),
}
/// Action selected by a plugin after inspecting a WebView resource request.
pub enum ComposeWebViewResourceDecision {
    /// Lets the WebView perform the original request.
    Variant1(ComposeWebViewResourceDecisionVariant1),
    /// Blocks the request without loading content.
    Variant2(ComposeWebViewResourceDecisionVariant2),
    /// Replaces the request URL and optional headers.
    Variant3(ComposeWebViewResourceDecisionVariant3),
    /// Responds with plugin-provided content.
    Variant4(ComposeWebViewResourceDecisionVariant4),
}
/// Callable method exposed by the host object to JavaScript inside a WebView.
pub type ComposeWebViewJavascriptInterfaceMethod = Arc<
    dyn Fn(Vec<serde_json::Value>) -> ComposeWebViewJavascriptInterfaceMethodOutput + Send + Sync,
>;
/// Named methods installed together as one WebView JavaScript interface object.
pub type ComposeWebViewJavascriptInterface =
    BTreeMap<String, ComposeWebViewJavascriptInterfaceMethod>;
/// Origin and decoding metadata used when loading an inline HTML document.
pub struct ComposeWebViewLoadHtmlOptions {
    /// Base URL used to resolve relative links and establish document origin.
    pub baseUrl: Option<String>,
    /// Media type assigned to the inline document.
    pub mimeType: Option<String>,
    /// Character encoding used to decode the HTML string.
    pub encoding: Option<String>,
}
/// WebView controller whose commands resolve when the host responds.
/// @since ToolPkg API 2.0.1
pub struct ComposeWebViewController {
    /// Identity linking the controller to its WebView node across renders.
    pub key: String,
}
/// Imperative navigation, script, and bridge operations for a controlled WebView.
pub trait ComposeWebViewControllerMethods: Send + Sync {
    /// Loads a URL with optional request headers in the controlled WebView.
    fn loadUrl(&self, url: String, headers: Option<BTreeMap<String, String>>) -> JsFuture<()>;
    /// Loads an inline HTML document using optional origin and encoding metadata.
    fn loadHtml(&self, html: String, options: Option<ComposeWebViewLoadHtmlOptions>) -> JsFuture<()>;
    /// Reloads the currently active document.
    fn reload(&self) -> JsFuture<()>;
    /// Cancels the current page load.
    fn stopLoading(&self) -> JsFuture<()>;
    /// Navigates to the preceding WebView history entry.
    fn goBack(&self) -> JsFuture<()>;
    /// Navigates to the following WebView history entry.
    fn goForward(&self) -> JsFuture<()>;
    /// Removes stored back and forward history entries.
    fn clearHistory(&self) -> JsFuture<()>;
    /// Evaluates a script in the active page and resolves its decoded result.
    fn evaluateJavascript<TResult>(&self, script: String) -> JsFuture<JsOptional<TResult>>;
    /// Returns the latest navigation and loading state known by the controller.
    fn getState(&self) -> JsFuture<JsOptional<ComposeWebViewState>>;
    /// Installs a named host object callable by JavaScript in the page.
    fn addJavascriptInterface(&self, name: String, object: ComposeWebViewJavascriptInterface)
        -> JsFuture<()>;
    /// Removes a previously installed JavaScript interface object.
    fn removeJavascriptInterface(&self, name: String) -> JsFuture<()>;
}
/// Policy for HTTP subresources requested by an HTTPS page.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeWebViewMixedContentMode {
    /// Allows insecure subresources without restriction.
    #[serde(rename = "alwaysAllow")]
    AlwaysAllow,
    /// Blocks all insecure subresources.
    #[serde(rename = "neverAllow")]
    NeverAllow,
    /// Applies the platform's compatibility policy for legacy pages.
    #[serde(rename = "compatibilityMode")]
    CompatibilityMode,
}
/// Cache policy applied to WebView network requests.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeWebViewCacheMode {
    /// Uses the platform's normal protocol cache behavior.
    #[serde(rename = "default")]
    Default,
    /// Bypasses cached responses and does not store the result.
    #[serde(rename = "noCache")]
    NoCache,
    /// Uses cached content when available and otherwise requests the network.
    #[serde(rename = "cacheElseNetwork")]
    CacheElseNetwork,
    /// Serves only cached content and avoids network access.
    #[serde(rename = "cacheOnly")]
    CacheOnly,
}
/// Command that strokes a straight segment between two canvas points.
pub struct ComposeCanvasLineCommand {
    /// Selects straight-line command decoding.
    pub r#type: ComposeCanvasLineCommandType,
    /// Horizontal coordinate of the segment start.
    pub x1: ComposeCanvasNumber,
    /// Vertical coordinate of the segment start.
    pub y1: ComposeCanvasNumber,
    /// Horizontal coordinate of the segment end.
    pub x2: ComposeCanvasNumber,
    /// Vertical coordinate of the segment end.
    pub y2: ComposeCanvasNumber,
    /// Color used to stroke the segment.
    pub color: Option<ComposeColor>,
    /// Opacity multiplier applied to the stroke color.
    pub alpha: Option<f64>,
    /// Thickness of the stroked segment.
    pub strokeWidth: Option<ComposeCanvasNumber>,
    /// Default unit for scalar coordinates and stroke width.
    pub unit: Option<ComposeCanvasUnit>,
}
/// Command that fills or strokes an axis-aligned canvas rectangle.
pub struct ComposeCanvasRectCommand {
    /// Selects rectangle command decoding.
    pub r#type: ComposeCanvasRectCommandType,
    /// Horizontal coordinate of the rectangle origin.
    pub x: ComposeCanvasNumber,
    /// Vertical coordinate of the rectangle origin.
    pub y: ComposeCanvasNumber,
    /// Rectangle width.
    pub width: ComposeCanvasNumber,
    /// Rectangle height.
    pub height: ComposeCanvasNumber,
    /// Gradient paint used instead of a solid color.
    pub brush: Option<ComposeCanvasBrush>,
    /// Solid paint used when no brush is supplied.
    pub color: Option<ComposeColor>,
    /// Opacity multiplier applied to the selected paint.
    pub alpha: Option<f64>,
    /// Outline thickness when the rectangle is not filled.
    pub strokeWidth: Option<ComposeCanvasNumber>,
    /// Whether to fill the interior instead of drawing only the outline.
    pub filled: Option<bool>,
    /// Default unit for scalar geometry and stroke width.
    pub unit: Option<ComposeCanvasUnit>,
}
/// Command that fills or strokes a rectangle with rounded corners.
pub struct ComposeCanvasRoundRectCommand {
    /// Selects rounded-rectangle command decoding.
    pub r#type: ComposeCanvasRoundRectCommandType,
    /// Horizontal coordinate of the rectangle origin.
    pub x: ComposeCanvasNumber,
    /// Vertical coordinate of the rectangle origin.
    pub y: ComposeCanvasNumber,
    /// Rectangle width.
    pub width: ComposeCanvasNumber,
    /// Rectangle height.
    pub height: ComposeCanvasNumber,
    /// Radius applied to each corner.
    pub radius: Option<ComposeCanvasNumber>,
    /// Gradient paint used instead of a solid color.
    pub brush: Option<ComposeCanvasBrush>,
    /// Solid paint used when no brush is supplied.
    pub color: Option<ComposeColor>,
    /// Opacity multiplier applied to the selected paint.
    pub alpha: Option<f64>,
    /// Outline thickness when the shape is not filled.
    pub strokeWidth: Option<ComposeCanvasNumber>,
    /// Whether to fill the interior instead of drawing only the outline.
    pub filled: Option<bool>,
    /// Default unit for scalar geometry and stroke width.
    pub unit: Option<ComposeCanvasUnit>,
}
/// Command that fills or strokes a circle on the canvas.
pub struct ComposeCanvasCircleCommand {
    /// Selects circle command decoding.
    pub r#type: ComposeCanvasCircleCommandType,
    /// Horizontal coordinate of the circle center.
    pub cx: ComposeCanvasNumber,
    /// Vertical coordinate of the circle center.
    pub cy: ComposeCanvasNumber,
    /// Distance from the center to the circle edge.
    pub radius: ComposeCanvasNumber,
    /// Gradient mapped to the circle's bounding box.
    pub brush: Option<ComposeCanvasBrush>,
    /// Color used to fill or stroke the circle.
    pub color: Option<ComposeColor>,
    /// Opacity multiplier applied to the circle color.
    pub alpha: Option<f64>,
    /// Outline thickness when the circle is not filled.
    pub strokeWidth: Option<ComposeCanvasNumber>,
    /// Whether to fill the interior instead of drawing only the outline.
    pub filled: Option<bool>,
    /// Default unit for scalar geometry and stroke width.
    pub unit: Option<ComposeCanvasUnit>,
}
/// Command that lays out constrained text and draws it at a canvas position.
pub struct ComposeCanvasTextCommand {
    /// Selects measured-text command decoding.
    pub r#type: ComposeCanvasTextCommandType,
    /// Horizontal coordinate of the text layout origin.
    pub x: ComposeCanvasNumber,
    /// Vertical coordinate of the text layout origin.
    pub y: ComposeCanvasNumber,
    /// Text content to lay out and render.
    pub text: String,
    /// Color used to render glyphs.
    pub color: Option<ComposeColor>,
    /// Opacity multiplier applied to the glyph color.
    pub alpha: Option<f64>,
    /// Font size used by the text layout.
    pub fontSize: Option<ComposeCanvasNumber>,
    /// Minimum width reserved for the text layout.
    pub minWidth: Option<ComposeCanvasNumber>,
    /// Maximum width before lines wrap or overflow.
    pub maxWidth: Option<ComposeCanvasNumber>,
    /// Minimum height reserved for the text layout.
    pub minHeight: Option<ComposeCanvasNumber>,
    /// Maximum height available to the text layout.
    pub maxHeight: Option<ComposeCanvasNumber>,
    /// Maximum number of rendered lines.
    pub maxLines: Option<f64>,
    /// Clipping behavior when text exceeds its layout bounds.
    pub overflow: Option<ComposeTextOverflow>,
    /// Default unit for scalar positions, dimensions, and font size.
    pub unit: Option<ComposeCanvasUnit>,
}
/// Path operation that starts a new contour at a canvas point.
pub struct ComposeCanvasMoveToOp {
    /// Selects move-to operation decoding.
    pub r#type: ComposeCanvasMoveToOpType,
    /// Horizontal coordinate of the new current point.
    pub x: ComposeCanvasNumber,
    /// Vertical coordinate of the new current point.
    pub y: ComposeCanvasNumber,
}
/// Path operation that appends a straight segment to a point.
pub struct ComposeCanvasLineToOp {
    /// Selects line-to operation decoding.
    pub r#type: ComposeCanvasLineToOpType,
    /// Horizontal coordinate of the segment endpoint.
    pub x: ComposeCanvasNumber,
    /// Vertical coordinate of the segment endpoint.
    pub y: ComposeCanvasNumber,
}
/// Path operation that appends a cubic Bezier segment.
pub struct ComposeCanvasCubicToOp {
    /// Selects cubic-curve operation decoding.
    pub r#type: ComposeCanvasCubicToOpType,
    /// Horizontal coordinate of the first control point.
    pub x1: ComposeCanvasNumber,
    /// Vertical coordinate of the first control point.
    pub y1: ComposeCanvasNumber,
    /// Horizontal coordinate of the second control point.
    pub x2: ComposeCanvasNumber,
    /// Vertical coordinate of the second control point.
    pub y2: ComposeCanvasNumber,
    /// Horizontal coordinate of the curve endpoint.
    pub x3: ComposeCanvasNumber,
    /// Vertical coordinate of the curve endpoint.
    pub y3: ComposeCanvasNumber,
}
/// Path operation that appends a quadratic Bezier segment.
pub struct ComposeCanvasQuadToOp {
    /// Selects quadratic-curve operation decoding.
    pub r#type: ComposeCanvasQuadToOpType,
    /// Horizontal coordinate of the control point.
    pub x1: ComposeCanvasNumber,
    /// Vertical coordinate of the control point.
    pub y1: ComposeCanvasNumber,
    /// Horizontal coordinate of the curve endpoint.
    pub x2: ComposeCanvasNumber,
    /// Vertical coordinate of the curve endpoint.
    pub y2: ComposeCanvasNumber,
}
/// Path operation that closes the active contour.
pub struct ComposeCanvasCloseOp {
    /// Selects close-contour operation decoding.
    pub r#type: ComposeCanvasCloseOpType,
}
/// Operation used to construct the geometry of a drawable canvas path.
pub enum ComposeCanvasPathOp {
    /// Starts a new contour without drawing a segment.
    Variant1(ComposeCanvasMoveToOp),
    /// Adds a straight segment.
    Variant2(ComposeCanvasLineToOp),
    /// Adds a cubic Bezier segment.
    Variant3(ComposeCanvasCubicToOp),
    /// Adds a quadratic Bezier segment.
    Variant4(ComposeCanvasQuadToOp),
    /// Closes the active contour.
    Variant5(ComposeCanvasCloseOp),
}
/// Whether canvas path geometry is filled or outlined.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeCanvasDrawStyle {
    /// Paints the interior of the geometry.
    #[serde(rename = "fill")]
    Fill,
    /// Paints an outline centered on the geometry boundary.
    #[serde(rename = "stroke")]
    Stroke,
}
/// Command that assembles path operations and renders the resulting geometry.
pub struct ComposeCanvasDrawPathCommand {
    /// Selects draw-path command decoding.
    pub r#type: ComposeCanvasDrawPathCommandType,
    /// Ordered operations that construct one or more path contours.
    pub path: Vec<ComposeCanvasPathOp>,
    /// Color used to fill or stroke the path.
    pub color: Option<ComposeColor>,
    /// Opacity multiplier applied to the path color.
    pub alpha: Option<f64>,
    /// Outline thickness when using stroke style.
    pub strokeWidth: Option<ComposeCanvasNumber>,
    /// Chooses interior fill or boundary stroke rendering.
    pub style: Option<ComposeCanvasDrawStyle>,
    /// Default unit for scalar path coordinates and stroke width.
    pub unit: Option<ComposeCanvasUnit>,
}
/// Draw-scope command for a filled or stroked rounded rectangle.
pub struct ComposeCanvasDrawRoundRectCommand {
    /// Selects draw-rounded-rectangle command decoding.
    pub r#type: ComposeCanvasDrawRoundRectCommandType,
    /// Horizontal coordinate of the rectangle origin.
    pub x: ComposeCanvasNumber,
    /// Vertical coordinate of the rectangle origin.
    pub y: ComposeCanvasNumber,
    /// Rectangle width.
    pub width: ComposeCanvasNumber,
    /// Rectangle height.
    pub height: ComposeCanvasNumber,
    /// Radius applied to each corner.
    pub cornerRadius: Option<ComposeCanvasNumber>,
    /// Gradient paint used instead of a solid color.
    pub brush: Option<ComposeCanvasBrush>,
    /// Solid paint used when no brush is supplied.
    pub color: Option<ComposeColor>,
    /// Opacity multiplier applied to the selected paint.
    pub alpha: Option<f64>,
    /// Outline thickness when using stroke style.
    pub strokeWidth: Option<ComposeCanvasNumber>,
    /// Chooses interior fill or boundary stroke rendering.
    pub style: Option<ComposeCanvasDrawStyle>,
    /// Default unit for scalar geometry and stroke width.
    pub unit: Option<ComposeCanvasUnit>,
}
/// Draw-scope command that lays out and paints text at a canvas position.
pub struct ComposeCanvasDrawTextCommand {
    /// Selects draw-text command decoding.
    pub r#type: ComposeCanvasDrawTextCommandType,
    /// Text content to lay out and render.
    pub text: String,
    /// Horizontal coordinate of the text layout origin.
    pub x: ComposeCanvasNumber,
    /// Vertical coordinate of the text layout origin.
    pub y: ComposeCanvasNumber,
    /// Color used to render glyphs.
    pub color: Option<ComposeColor>,
    /// Opacity multiplier applied to the glyph color.
    pub alpha: Option<f64>,
    /// Font size used by the text layout.
    pub fontSize: Option<ComposeCanvasNumber>,
    /// Font weight name or numeric weight understood by the renderer.
    pub fontWeight: Option<String>,
    /// Minimum width reserved for the text layout.
    pub minWidth: Option<ComposeCanvasNumber>,
    /// Maximum width before lines wrap or overflow.
    pub maxWidth: Option<ComposeCanvasNumber>,
    /// Minimum height reserved for the text layout.
    pub minHeight: Option<ComposeCanvasNumber>,
    /// Maximum height available to the text layout.
    pub maxHeight: Option<ComposeCanvasNumber>,
    /// Maximum number of rendered lines.
    pub maxLines: Option<f64>,
    /// Clipping behavior when text exceeds its layout bounds.
    pub overflow: Option<ComposeTextOverflow>,
    /// Default unit for scalar positions, dimensions, and font size.
    pub unit: Option<ComposeCanvasUnit>,
}
/// Draw-scope command that paints a named Material icon.
pub struct ComposeCanvasDrawIconCommand {
    /// Selects draw-icon command decoding.
    pub r#type: ComposeCanvasDrawIconCommandType,
    /// Material icon name resolved by the host icon registry.
    pub icon: String,
    /// Horizontal coordinate of the icon bounds.
    pub x: ComposeCanvasNumber,
    /// Vertical coordinate of the icon bounds.
    pub y: ComposeCanvasNumber,
    /// Width and height of the square icon bounds.
    pub size: Option<ComposeCanvasNumber>,
    /// Tint applied to the icon glyph.
    pub color: Option<ComposeColor>,
    /// Opacity multiplier applied to the tint.
    pub alpha: Option<f64>,
    /// Default unit for scalar position and size values.
    pub unit: Option<ComposeCanvasUnit>,
}
/// Identifies a projected ribbon drawn from a family of closed contours.
pub enum ComposeCanvasDrawRibbonCommandType {
    /// Draws a folded ribbon with an optional host animation.
    DrawRibbon,
}
/// A closed ribbon projected around a center. Angles are in radians.
pub struct ComposeCanvasDrawRibbonCommand {
    /// Selects the ribbon command.
    pub r#type: ComposeCanvasDrawRibbonCommandType,
    /// Horizontal center relative to canvas width.
    pub cx: ComposeCanvasNumber,
    /// Vertical center relative to canvas height.
    pub cy: ComposeCanvasNumber,
    /// Centerline radius relative to the shorter canvas axis.
    pub radius: ComposeCanvasNumber,
    /// Band width relative to the shorter canvas axis.
    pub width: ComposeCanvasNumber,
    /// Distance of each fold from the centerline.
    pub amplitude: ComposeCanvasNumber,
    /// Rotation in the drawing plane.
    pub angle: f64,
    /// Tilt of the ribbon plane toward the viewer.
    pub tilt: f64,
    /// Initial phase of the folds.
    pub phase: f64,
    /// Signed angular velocity in radians per second. Zero keeps the ribbon still.
    pub speed: f64,
    /// Color field shared by the ribbon's contours.
    pub brush: ComposeCanvasBrush,
}
/// Drawing operation rendered in order by a Compose canvas node.
pub enum ComposeCanvasCommand {
    /// Strokes a straight line segment.
    Variant1(ComposeCanvasLineCommand),
    /// Draws an axis-aligned rectangle.
    Variant2(ComposeCanvasRectCommand),
    /// Draws a rounded rectangle using the basic command form.
    Variant3(ComposeCanvasRoundRectCommand),
    /// Draws a circle.
    Variant4(ComposeCanvasCircleCommand),
    /// Draws constrained text using the basic command form.
    Variant5(ComposeCanvasTextCommand),
    /// Builds and renders arbitrary path geometry.
    Variant6(ComposeCanvasDrawPathCommand),
    /// Draws a rounded rectangle using draw-style semantics.
    Variant7(ComposeCanvasDrawRoundRectCommand),
    /// Draws styled text using draw-scope semantics.
    Variant8(ComposeCanvasDrawTextCommand),
    /// Draws a named Material icon.
    Variant9(ComposeCanvasDrawIconCommand),
    /// Projects a folded band using the host animation clock.
    Variant10(ComposeCanvasDrawRibbonCommand),
}
/// Serialized operation name stored in a Compose modifier chain.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeModifierName {
    #[serde(rename = "fillMaxSize")]
    FillMaxSize,
    #[serde(rename = "fillMaxWidth")]
    FillMaxWidth,
    #[serde(rename = "fillMaxHeight")]
    FillMaxHeight,
    #[serde(rename = "width")]
    Width,
    #[serde(rename = "height")]
    Height,
    #[serde(rename = "requiredWidth")]
    RequiredWidth,
    #[serde(rename = "requiredHeight")]
    RequiredHeight,
    #[serde(rename = "size")]
    Size,
    #[serde(rename = "requiredSize")]
    RequiredSize,
    #[serde(rename = "padding")]
    Padding,
    #[serde(rename = "offset")]
    Offset,
    #[serde(rename = "widthIn")]
    WidthIn,
    #[serde(rename = "heightIn")]
    HeightIn,
    #[serde(rename = "sizeIn")]
    SizeIn,
    #[serde(rename = "requiredWidthIn")]
    RequiredWidthIn,
    #[serde(rename = "requiredHeightIn")]
    RequiredHeightIn,
    #[serde(rename = "requiredSizeIn")]
    RequiredSizeIn,
    #[serde(rename = "defaultMinSize")]
    DefaultMinSize,
    #[serde(rename = "wrapContentWidth")]
    WrapContentWidth,
    #[serde(rename = "wrapContentHeight")]
    WrapContentHeight,
    #[serde(rename = "wrapContentSize")]
    WrapContentSize,
    #[serde(rename = "aspectRatio")]
    AspectRatio,
    #[serde(rename = "alpha")]
    Alpha,
    #[serde(rename = "rotate")]
    Rotate,
    #[serde(rename = "scale")]
    Scale,
    #[serde(rename = "zIndex")]
    ZIndex,
    #[serde(rename = "background")]
    Background,
    #[serde(rename = "border")]
    Border,
    #[serde(rename = "clip")]
    Clip,
    #[serde(rename = "clipToBounds")]
    ClipToBounds,
    #[serde(rename = "shadow")]
    Shadow,
    #[serde(rename = "clickable")]
    Clickable,
    #[serde(rename = "combinedClickable")]
    CombinedClickable,
    #[serde(rename = "tapGestures")]
    TapGestures,
    #[serde(rename = "dragGestures")]
    DragGestures,
    #[serde(rename = "transformGestures")]
    TransformGestures,
    #[serde(rename = "onSizeChanged")]
    OnSizeChanged,
    #[serde(rename = "onGloballyPositioned")]
    OnGloballyPositioned,
    #[serde(rename = "imePadding")]
    ImePadding,
    #[serde(rename = "statusBarsPadding")]
    StatusBarsPadding,
    #[serde(rename = "navigationBarsPadding")]
    NavigationBarsPadding,
    #[serde(rename = "systemBarsPadding")]
    SystemBarsPadding,
    #[serde(rename = "safeDrawingPadding")]
    SafeDrawingPadding,
    #[serde(rename = "weight")]
    Weight,
    #[serde(rename = "align")]
    Align,
    #[serde(rename = "matchParentSize")]
    MatchParentSize,
}
/// One serialized operation in an immutable Compose modifier chain.
pub struct ComposeModifierOp {
    /// Operation applied by the host during node layout or drawing.
    pub name: ComposeModifierName,
    /// Positional arguments encoded for the selected operation.
    pub args: Option<Vec<serde_json::Value>>,
}
/// Stores a dynamically dispatched Compose modifier implementation.
pub type ComposeModifierProxy = Arc<dyn ComposeModifierProxyApi>;
/// Chainable layout, drawing, input, and positioning operations for Compose nodes.
pub trait ComposeModifierProxyApi: Send + Sync {
    /// Occupies the requested fraction of both available dimensions.
    fn fillMaxSize(&self, fraction: Option<f64>) -> ComposeModifierProxy;
    /// Occupies the requested fraction of the available width.
    fn fillMaxWidth(&self, fraction: Option<f64>) -> ComposeModifierProxy;
    /// Occupies the requested fraction of the available height.
    fn fillMaxHeight(&self, fraction: Option<f64>) -> ComposeModifierProxy;
    /// Requests a width that remains subject to parent constraints.
    fn width(&self, value: f64) -> ComposeModifierProxy;
    /// Requests a height that remains subject to parent constraints.
    fn height(&self, value: f64) -> ComposeModifierProxy;
    /// Forces the measured width even when it conflicts with parent constraints.
    fn requiredWidth(&self, value: f64) -> ComposeModifierProxy;
    /// Forces the measured height even when it conflicts with parent constraints.
    fn requiredHeight(&self, value: f64) -> ComposeModifierProxy;
    /// Requests the same constrained extent for width and height.
    fn size_overload_1(&self, value: f64) -> ComposeModifierProxy;
    /// Requests independent constrained width and height values.
    fn size_overload_2(&self, width: f64, height: f64) -> ComposeModifierProxy;
    /// Forces the same extent for width and height.
    fn requiredSize_overload_1(&self, value: f64) -> ComposeModifierProxy;
    /// Forces independent width and height values.
    fn requiredSize_overload_2(&self, width: f64, height: f64) -> ComposeModifierProxy;
    /// Adds one uniform inset between the node boundary and its content.
    fn padding_overload_1(&self, value: f64) -> ComposeModifierProxy;
    /// Adds separate horizontal and vertical content insets.
    fn padding_overload_2(&self, horizontal: f64, vertical: f64) -> ComposeModifierProxy;
    /// Adds explicit logical-start, top, logical-end, and bottom insets.
    fn padding_overload_3(
        &self,
        start: f64,
        top: f64,
        end: f64,
        bottom: f64,
    ) -> ComposeModifierProxy;
    /// Adds insets from a structure that can mix uniform, axis, and edge values.
    fn padding_overload_4(&self, values: ComposeModifierPadding) -> ComposeModifierProxy;
    /// Translates the laid-out node by horizontal and optional vertical offsets.
    fn offset_overload_1(&self, x: f64, y: Option<f64>) -> ComposeModifierProxy;
    /// Translates the laid-out node using structured axis offsets.
    fn offset_overload_2(&self, values: ComposeModifierOffset) -> ComposeModifierProxy;
    /// Constrains measured width to optional minimum and maximum values.
    fn widthIn_overload_1(&self, min: Option<f64>, max: Option<f64>) -> ComposeModifierProxy;
    /// Constrains measured width using shorthand and explicit width bounds.
    fn widthIn_overload_2(&self, bounds: ComposeModifierWidthBounds) -> ComposeModifierProxy;
    /// Constrains measured height to optional minimum and maximum values.
    fn heightIn_overload_1(&self, min: Option<f64>, max: Option<f64>) -> ComposeModifierProxy;
    /// Constrains measured height using shorthand and explicit height bounds.
    fn heightIn_overload_2(&self, bounds: ComposeModifierHeightBounds) -> ComposeModifierProxy;
    /// Constrains width and height with four explicit bounds.
    fn sizeIn_overload_1(
        &self,
        minWidth: f64,
        minHeight: f64,
        maxWidth: f64,
        maxHeight: f64,
    ) -> ComposeModifierProxy;
    /// Constrains both dimensions using a structured bounds object.
    fn sizeIn_overload_2(&self, bounds: ComposeModifierSizeBounds) -> ComposeModifierProxy;
    /// Forces width into the supplied optional range despite parent constraints.
    fn requiredWidthIn_overload_1(
        &self,
        min: Option<f64>,
        max: Option<f64>,
    ) -> ComposeModifierProxy;
    /// Forces width into structured shorthand and explicit bounds.
    fn requiredWidthIn_overload_2(
        &self,
        bounds: ComposeModifierWidthBounds,
    ) -> ComposeModifierProxy;
    /// Forces height into the supplied optional range despite parent constraints.
    fn requiredHeightIn_overload_1(
        &self,
        min: Option<f64>,
        max: Option<f64>,
    ) -> ComposeModifierProxy;
    /// Forces height into structured shorthand and explicit bounds.
    fn requiredHeightIn_overload_2(
        &self,
        bounds: ComposeModifierHeightBounds,
    ) -> ComposeModifierProxy;
    /// Forces both dimensions into four explicit bounds.
    fn requiredSizeIn_overload_1(
        &self,
        minWidth: f64,
        minHeight: f64,
        maxWidth: f64,
        maxHeight: f64,
    ) -> ComposeModifierProxy;
    /// Forces both dimensions into a structured set of bounds.
    fn requiredSizeIn_overload_2(&self, bounds: ComposeModifierSizeBounds) -> ComposeModifierProxy;
    /// Supplies preferred minimum width and optional minimum height.
    fn defaultMinSize_overload_1(
        &self,
        minWidth: f64,
        minHeight: Option<f64>,
    ) -> ComposeModifierProxy;
    /// Supplies preferred minimum dimensions from structured values.
    fn defaultMinSize_overload_2(
        &self,
        values: ComposeModifierDefaultMinSize,
    ) -> ComposeModifierProxy;
    /// Wraps to measured width using the host's default horizontal alignment.
    fn wrapContentWidth_overload_1(&self) -> ComposeModifierProxy;
    /// Wraps to measured width with explicit alignment and constraint handling.
    fn wrapContentWidth_overload_2(
        &self,
        align: ComposeHorizontalAlignment,
        unbounded: Option<bool>,
    ) -> ComposeModifierProxy;
    /// Wraps to measured width using structured alignment options.
    fn wrapContentWidth_overload_3(
        &self,
        options: ComposeModifierWrapContentWidthOptions,
    ) -> ComposeModifierProxy;
    /// Wraps to measured height using the host's default vertical alignment.
    fn wrapContentHeight_overload_1(&self) -> ComposeModifierProxy;
    /// Wraps to measured height with explicit alignment and constraint handling.
    fn wrapContentHeight_overload_2(
        &self,
        align: ComposeVerticalAlignment,
        unbounded: Option<bool>,
    ) -> ComposeModifierProxy;
    /// Wraps to measured height using structured alignment options.
    fn wrapContentHeight_overload_3(
        &self,
        options: ComposeModifierWrapContentHeightOptions,
    ) -> ComposeModifierProxy;
    /// Wraps both dimensions using the host's default box alignment.
    fn wrapContentSize_overload_1(&self) -> ComposeModifierProxy;
    /// Wraps both dimensions with explicit box alignment and constraint handling.
    fn wrapContentSize_overload_2(
        &self,
        align: ComposeBoxAlignment,
        unbounded: Option<bool>,
    ) -> ComposeModifierProxy;
    /// Wraps both dimensions using structured box-alignment options.
    fn wrapContentSize_overload_3(
        &self,
        options: ComposeModifierWrapContentSizeOptions,
    ) -> ComposeModifierProxy;
    /// Derives one measured dimension from the other using a width-to-height ratio.
    fn aspectRatio(&self, ratio: f64) -> ComposeModifierProxy;
    /// Multiplies the opacity of the node and its rendered descendants.
    fn alpha(&self, value: f64) -> ComposeModifierProxy;
    /// Rotates rendered content by the supplied angle.
    fn rotate(&self, value: f64) -> ComposeModifierProxy;
    /// Uniformly scales rendered content around its transform origin.
    fn scale(&self, value: f64) -> ComposeModifierProxy;
    /// Sets sibling draw order, with larger values rendered above smaller ones.
    fn zIndex(&self, value: f64) -> ComposeModifierProxy;
    /// Paints a solid color behind the node using an optional shape outline.
    fn background_overload_1(
        &self,
        value: ComposeColor,
        shape: Option<ComposeShape>,
    ) -> ComposeModifierProxy;
    /// Paints a gradient brush behind the node using an optional shape outline.
    fn background_overload_2(
        &self,
        value: ComposeCanvasBrush,
        shape: Option<ComposeShape>,
    ) -> ComposeModifierProxy;
    /// Strokes a solid-color border around an optional shape outline.
    fn border_overload_1(
        &self,
        width: f64,
        value: ComposeColor,
        shape: Option<ComposeShape>,
    ) -> ComposeModifierProxy;
    /// Strokes a gradient border around an optional shape outline.
    fn border_overload_2(
        &self,
        width: f64,
        value: ComposeCanvasBrush,
        shape: Option<ComposeShape>,
    ) -> ComposeModifierProxy;
    /// Paints independent rectangular edges without changing child constraints.
    fn borderSides(&self, sides: ComposeBorderSides) -> ComposeModifierProxy;
    /// Selects a cross-platform native mouse cursor for this node's bounds.
    fn cursor(&self, name: String) -> ComposeModifierProxy;
    /// Clips the node and descendant drawing to the supplied shape.
    fn clip(&self, shape: ComposeShape) -> ComposeModifierProxy;
    /// Clips descendant drawing to the node's rectangular layout bounds.
    fn clipToBounds(&self) -> ComposeModifierProxy;
    /// Casts a shadow from explicit elevation, shape, and clipping values.
    fn shadow_overload_1(
        &self,
        elevation: f64,
        shape: Option<ComposeShape>,
        clip: Option<bool>,
    ) -> ComposeModifierProxy;
    /// Casts a shadow using structured elevation and outline options.
    fn shadow_overload_2(&self, options: ComposeModifierShadowOptions) -> ComposeModifierProxy;
    /// Makes the node respond to a primary click callback.
    fn clickable(
        &self,
        onClick: Arc<dyn Fn() -> ComposeModifierProxyClickableOnClickOutput + Send + Sync>,
    ) -> ComposeModifierProxy;
    /// Installs primary, long-press, and double-click recognition together.
    fn combinedClickable(
        &self,
        options: ComposeModifierCombinedClickableOptions,
    ) -> ComposeModifierProxy;
    /// Installs callbacks for press, tap, double-tap, and long-press gestures.
    fn tapGestures(&self, options: ComposeModifierTapGesturesOptions) -> ComposeModifierProxy;
    /// Installs callbacks for drag start, updates, completion, and cancellation.
    fn dragGestures(&self, options: ComposeModifierDragGesturesOptions) -> ComposeModifierProxy;
    /// Installs combined pan, pinch-zoom, and rotation recognition.
    fn transformGestures(
        &self,
        options: ComposeModifierTransformGesturesOptions,
    ) -> ComposeModifierProxy;
    /// Observes changes to the node's measured width and height.
    fn onSizeChanged(
        &self,
        onSizeChanged: Arc<
            dyn Fn(ComposeSizeChangedEvent) -> ComposeModifierProxyOnSizeChangedOnSizeChangedOutput
                + Send
                + Sync,
        >,
    ) -> ComposeModifierProxy;
    /// Observes node bounds in root and host-window coordinates after layout.
    fn onGloballyPositioned(
        &self,
        onGloballyPositioned: Arc<
            dyn Fn(
                    ComposeGloballyPositionedEvent,
                )
                    -> ComposeModifierProxyOnGloballyPositionedOnGloballyPositionedOutput
                + Send
                + Sync,
        >,
    ) -> ComposeModifierProxy;
    /// Adds padding matching the visible on-screen keyboard inset.
    fn imePadding(&self) -> ComposeModifierProxy;
    /// Adds padding matching the system status-bar inset.
    fn statusBarsPadding(&self) -> ComposeModifierProxy;
    /// Adds padding matching the system navigation-bar inset.
    fn navigationBarsPadding(&self) -> ComposeModifierProxy;
    /// Adds padding matching combined status and navigation bar insets.
    fn systemBarsPadding(&self) -> ComposeModifierProxy;
    /// Insets content from all system areas that can obscure drawing.
    fn safeDrawingPadding(&self) -> ComposeModifierProxy;
    /// Allocates remaining main-axis space proportionally within a row or column.
    fn weight(&self, weight: f64, fill: Option<bool>) -> ComposeModifierProxy;
    /// Overrides this child's placement within the parent layout scope.
    fn align(&self, alignment: ComposeModifierAlign) -> ComposeModifierProxy;
    /// Matches the final size of the containing box without affecting its measurement.
    fn matchParentSize(&self) -> ComposeModifierProxy;
}
/// Typography and color overrides applied to editable text.
pub struct ComposeTextFieldStyle {
    /// Applies only explicit overrides without importing Material role metrics.
    pub inheritStyle: Option<bool>,
    /// Font size used for the entered value.
    pub fontSize: Option<f64>,
    /// Font weight name or numeric weight used for the entered value.
    pub fontWeight: Option<String>,
    /// Font family used for the entered value.
    pub fontFamily: Option<String>,
    /// Foreground color used for the entered value.
    pub color: Option<ComposeColor>,
}
/// Accessibility metadata that does not change node layout, paint, or interaction.
pub struct ComposeSemanticsProps {
    /// Spoken label added to the node's existing accessible content and actions.
    pub label: Option<String>,
    /// Current selection state; omit for nodes that do not represent a choice.
    pub selected: Option<bool>,
    /// Merges descendant accessibility nodes into this control's semantic node.
    pub mergeDescendants: Option<bool>,
}
/// Layout, drawing, identity, and lifecycle properties shared by Compose nodes.
pub struct ComposeCommonProps {
    /// Accessibility-only metadata, with no visible tooltip or styling changes.
    pub semantics: Option<ComposeSemanticsProps>,
    /// Stable identity used to preserve node state across render passes.
    pub key: Option<String>,
    /// Runs after the host has created and loaded the node.
    pub onLoad: Option<Arc<dyn Fn() -> ComposeCommonPropsOnLoadOutput + Send + Sync>>,
    /// Runs after host inputs update in the same live execution context.
    pub onInputsChanged: Option<Arc<dyn Fn() -> ComposeCommonPropsOnLoadOutput + Send + Sync>>,
    /// Content presented as the host screen's top-bar title.
    pub topBarTitle: Option<ComposeChildren>,
    /// Ordered modifier operations applied to layout, drawing, and input.
    pub modifier: Option<ComposeModifierProxy>,
    /// Sibling draw order, with larger values rendered above smaller ones.
    pub zIndex: Option<f64>,
    /// Share of remaining main-axis space inside a row or column.
    pub weight: Option<f64>,
    /// Whether weighted content expands to occupy its entire allocated share.
    pub weightFill: Option<bool>,
    /// Requested node width before parent constraints are applied.
    pub width: Option<f64>,
    /// Requested node height before parent constraints are applied.
    pub height: Option<f64>,
    /// Whether the node expands to the maximum available height.
    pub fillMaxHeight: Option<bool>,
    /// Uniform or axis-specific space between node bounds and content.
    pub padding: Option<ComposeCommonPropsPadding>,
    /// Content inset on the layout-direction start edge.
    pub paddingStart: Option<f64>,
    /// Content inset on the top edge.
    pub paddingTop: Option<f64>,
    /// Content inset on the layout-direction end edge.
    pub paddingEnd: Option<f64>,
    /// Content inset applied to both start and end edges.
    pub paddingHorizontal: Option<f64>,
    /// Content inset applied to both top and bottom edges.
    pub paddingVertical: Option<f64>,
    /// Content inset on the bottom edge.
    pub paddingBottom: Option<f64>,
    /// Gap inserted between adjacent child nodes.
    pub spacing: Option<f64>,
    /// Whether the node expands to the maximum available width.
    pub fillMaxWidth: Option<bool>,
    /// Whether the node expands to both maximum available dimensions.
    pub fillMaxSize: Option<bool>,
    /// Solid background paint behind node content.
    pub background: Option<ComposeColor>,
    /// Alternate explicit background color accepted by legacy component props.
    pub backgroundColor: Option<ComposeColor>,
    /// Material container color used by surface-like components.
    pub containerColor: Option<ComposeColor>,
    /// Opacity multiplier applied to background paint.
    pub backgroundAlpha: Option<f64>,
    /// Gradient brush used instead of a solid background color.
    pub backgroundBrush: Option<ComposeCanvasBrush>,
    /// Shape that bounds and optionally clips the background paint.
    pub backgroundShape: Option<ComposeShape>,
}
/// One image tile in an adaptive media grid. IDs remain stable when the active tile changes.
pub struct MediaStageParticipant {
    /// Stable participant identifier.
    pub id: String,
    /// Accessible title for the tile.
    pub title: String,
    /// Image shown inside the tile.
    pub imageUri: Option<String>,
}
/// Declares a floating media surface with an optional user-controlled camera.
pub struct MediaStageProps {
    /// Shared layout and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Images displayed together in equal-area tiles instead of the single portrait.
    pub participants: Option<Vec<MediaStageParticipant>>,
    /// Highlights this participant without changing the roster or its ordering.
    pub activeParticipantId: Option<String>,
    /// Plugin-defined controls displayed over the media surface.
    pub content: Option<ComposeChildren>,
    /// Enables camera controls; the camera stays off until the user enables it.
    pub camera: Option<bool>,
    /// Image shown when the camera is off and in the inset when it is on.
    pub imageUri: Option<String>,
    /// Accessible title for the image.
    pub imageTitle: Option<String>,
    /// Plugin-defined explanation shown while the camera is ready.
    pub cameraReadyText: Option<String>,
}
/// Properties for laying out child nodes vertically.
pub struct ColumnProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Child nodes placed from top to bottom.
    pub content: Option<ComposeChildren>,
    /// Cross-axis alignment of children within the column width.
    pub horizontalAlignment: Option<ComposeAlignment>,
    /// Main-axis distribution of children within the column height.
    pub verticalArrangement: Option<ComposeArrangement>,
    /// Optional click action for the column as one interactive target.
    pub onClick: Option<Arc<dyn Fn() -> RowPropsOnClickOutput + Send + Sync>>,
    pub shape: Option<ComposeShape>,
}
/// Horizontal space requested by a row.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeMainAxisSize {
    #[serde(rename = "min")]
    Min,
    #[serde(rename = "max")]
    Max,
}
/// Properties for laying out child nodes horizontally.
pub struct RowProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Child nodes placed from start to end.
    pub content: Option<ComposeChildren>,
    /// Main-axis distribution of children within the row width.
    pub horizontalArrangement: Option<ComposeArrangement>,
    /// Cross-axis alignment of children within the row height.
    pub verticalAlignment: Option<ComposeAlignment>,
    /// Optional click action for the row as one interactive target.
    pub onClick: Option<Arc<dyn Fn() -> RowPropsOnClickOutput + Send + Sync>>,
    pub mainAxisAlignment: Option<ComposeArrangement>,
    pub shape: Option<ComposeShape>,
    pub mainAxisSize: Option<ComposeMainAxisSize>,
}
/// Properties for laying out child nodes horizontally across multiple lines.
pub struct FlowRowProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Child nodes placed from start to end and continued on a new line when needed.
    pub content: Option<ComposeChildren>,
    /// Distribution of children across each horizontal line.
    pub horizontalArrangement: Option<ComposeArrangement>,
    /// Distribution of completed lines within the flow row height.
    pub verticalArrangement: Option<ComposeArrangement>,
    /// Vertical alignment of children within each horizontal line.
    pub itemVerticalAlignment: Option<ComposeAlignment>,
    /// Gap inserted between completed horizontal lines.
    pub runSpacing: Option<f64>,
}
/// Easing curve for implicit visual transitions.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeAnimationCurve {
    /// Interpolates at constant speed.
    #[serde(rename = "linear")]
    Linear,
    /// Decelerates with a cubic curve.
    #[serde(rename = "easeOutCubic")]
    EaseOutCubic,
    /// Accelerates and then decelerates.
    #[serde(rename = "easeInOut")]
    EaseInOut,
    /// Decelerates toward the target.
    #[serde(rename = "easeOut")]
    EaseOut,
}
/// Generic implicit transition options; animation frames are rendered by the host.
pub struct ComposeBoxAnimation {
    /// Animates intrinsic child size changes, including inserting or removing content.
    pub animateContentSize: Option<bool>,
    /// Transition duration in milliseconds; zero applies changes immediately.
    pub durationMillis: Option<u32>,
    /// Easing curve, defaulting to linear.
    pub curve: Option<ComposeAnimationCurve>,
    /// Anchor kept fixed when intrinsic child size changes.
    pub alignment: Option<ComposeAlignment>,
}
/// Visual overrides while the enclosing HoverRegion is hovered or its menu is open.
pub struct ComposeBoxHoverStyle {
    /// Overrides the requested width.
    pub width: Option<f64>,
    /// Overrides the requested height.
    pub height: Option<f64>,
    /// Overrides the solid background paint.
    pub backgroundColor: Option<ComposeColor>,
    /// Overrides background corner geometry.
    pub backgroundShape: Option<ComposeShape>,
}
/// Properties for stacking child nodes in the same layout bounds.
pub struct BoxProps {
    /// Optional host-rendered transitions for size, background paint and corner geometry.
    pub animation: Option<ComposeBoxAnimation>,
    /// Partial visual overrides from the enclosing HoverRegion, independent of touch visibility.
    pub hoverStyle: Option<ComposeBoxHoverStyle>,
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Child nodes drawn in stacking order.
    pub content: Option<ComposeChildren>,
    /// Default placement of children within the box bounds.
    pub contentAlignment: Option<ComposeAlignment>,
    /// Optional click action for the entire box, including padding.
    pub onClick: Option<Arc<dyn Fn() -> RowPropsOnClickOutput + Send + Sync>>,
    pub shape: Option<ComposeShape>,
}
/// Animated pointer with its hotspot at the native action coordinates.
pub struct AutomationCursorProps {
    /// Shared layout, drawing and identity properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// A new gesture id, including repeated taps at one point.
    pub sequence: u32,
    /// Native input x coordinate.
    pub x: Option<f64>,
    /// Native input y coordinate.
    pub y: Option<f64>,
    /// Optional swipe destination x coordinate.
    pub endX: Option<f64>,
    /// Optional swipe destination y coordinate.
    pub endY: Option<f64>,
    /// Press or swipe duration in milliseconds.
    pub holdMillis: Option<u32>,
    /// Original input surface width for scaled previews.
    pub sourceWidth: Option<f64>,
    /// Original input surface height for scaled previews.
    pub sourceHeight: Option<f64>,
}
/// Transparent animated perimeter, painted by the host without JavaScript frames.
pub struct GlowBorderProps {
    /// Shared layout, drawing and identity properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Ordered colors that flow around the perimeter.
    pub colors: Vec<ComposeColor>,
    /// Corner radius in logical pixels, default 0 (square corners).
    pub cornerRadius: Option<f64>,
    /// Crisp edge width in logical pixels, default 3.
    pub strokeWidth: Option<f64>,
    /// Soft inward bloom width in logical pixels, default 56.
    pub glowWidth: Option<f64>,
    /// One full circuit in milliseconds, default 6000.
    pub durationMillis: Option<u32>,
    /// Whether to animate; respects the host's reduced motion preference.
    pub running: Option<bool>,
}
/// Empty layout element that reserves explicit width and height.
pub struct SpacerProps {
    /// Horizontal space reserved by the element.
    pub width: Option<f64>,
    /// Vertical space reserved by the element.
    pub height: Option<f64>,
}
/// Properties for rendering one styled block of plain text.
pub struct TextProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// String rendered by the text layout.
    pub text: String,
    /// Material typography role supplying default metrics.
    pub style: Option<ComposeTextStyle>,
    /// Inherits ambient native text metrics instead of a Material typography role.
    pub inheritStyle: Option<bool>,
    /// Foreground color of rendered glyphs.
    pub color: Option<ComposeColor>,
    /// Font weight override applied after the typography role.
    pub fontWeight: Option<String>,
    /// Font size override applied after the typography role.
    pub fontSize: Option<f64>,
    /// Font family override used to resolve glyphs.
    pub fontFamily: Option<String>,
    /// Ordered font families used when the primary family has no glyph.
    pub fontFamilyFallback: Option<Vec<String>>,
    /// Multiplier for native line metrics.
    pub lineHeight: Option<f64>,
    /// Extra logical pixels between adjacent glyphs.
    pub letterSpacing: Option<f64>,
    /// Maximum number of lines before overflow handling.
    pub maxLines: Option<f64>,
    /// Whether text may wrap at soft line-break opportunities.
    pub softWrap: Option<bool>,
    /// Rendering behavior for text beyond the available lines or bounds.
    pub overflow: Option<ComposeTextOverflow>,
    /// Horizontal alignment within the available text width.
    pub textAlign: Option<String>,
    /// Share of remaining main-axis space when placed in a row or column.
    pub weight: Option<f64>,
    pub textBackgroundColor: Option<ComposeColor>,
}
/// One native inline text run, retaining typography and color within one layout.
pub struct ComposeTextRun {
    /// Literal content of this run.
    pub text: String,
    /// Foreground paint for this run.
    pub color: Option<ComposeColor>,
    /// Background paint for changed inline ranges.
    pub textBackgroundColor: Option<ComposeColor>,
    /// Material typography role supplying default metrics.
    pub style: Option<ComposeTextStyle>,
    /// Font size in logical pixels.
    pub fontSize: Option<f64>,
    /// Font weight understood by the native typography adapter.
    pub fontWeight: Option<String>,
    /// Font family override.
    pub fontFamily: Option<String>,
    /// Multiplier for native line metrics.
    pub lineHeight: Option<f64>,
    /// Extra logical pixels between adjacent glyphs.
    pub letterSpacing: Option<f64>,
}
/// Styled inline runs sharing native wrapping, overflow and baseline layout.
pub struct RichTextProps {
    /// Shared node layout, identity and lifecycle.
    pub base_compose_common_props: ComposeCommonProps,
    /// Ordered text spans rendered in one native paragraph.
    pub spans: Vec<ComposeTextRun>,
    /// Maximum paragraph line count.
    pub maxLines: Option<u32>,
    /// Whether the paragraph wraps at soft break opportunities.
    pub softWrap: Option<bool>,
    /// Overflow behavior at the paragraph bounds.
    pub overflow: Option<ComposeTextOverflow>,
}
/// A styled interval in an otherwise unchanged source-code line.
pub struct ComposeCodeEmphasis {
    /// Inclusive UTF-16 start offset.
    pub start: usize,
    /// Exclusive UTF-16 end offset.
    pub end: usize,
    /// Background paint for the interval.
    pub color: ComposeColor,
    /// Font weight override for the interval.
    pub fontWeight: Option<String>,
}
/// Native syntax typography for any plugin-owned source line, without domain parsing.
pub struct CodeTextProps {
    /// Shared text geometry and typography.
    pub base_text_props: TextProps,
    /// Filename used solely to select a syntax grammar.
    pub filePath: String,
    /// Plugin-supplied styled intervals, independent of the syntax grammar.
    pub emphasis: Option<Vec<ComposeCodeEmphasis>>,
}
/// Native tooltip around arbitrary plugin-owned content.
pub struct TooltipProps {
    /// Shared node layout, identity and lifecycle.
    pub base_compose_common_props: ComposeCommonProps,
    /// Tooltip text shown on hover or long press.
    pub message: String,
    /// Delay before showing the tooltip, in milliseconds.
    pub waitMillis: Option<u32>,
    /// Child content.
    pub content: Option<ComposeChildren>,
}
/// A native scroll viewport with an independently owned scrollbar controller.
pub struct ScrollAreaProps {
    /// Keeps the native scrollbar track visible with an explicitly visible thumb.
    pub trackVisibility: Option<bool>,
    /// Shared node layout, identity and lifecycle.
    pub base_compose_common_props: ComposeCommonProps,
    /// Scroll direction: vertical or horizontal.
    pub axis: Option<String>,
    /// Keeps the scrollbar thumb visible while content can scroll.
    pub thumbVisibility: Option<bool>,
    /// Child content.
    pub content: Option<ComposeChildren>,
}

/// Intrinsic source extent and gutter space in one custom editor column.
pub struct ComposeCodeEditorColumn {
    pub text: String,
    /// Proportion of available body width, between zero and one.
    pub fraction: Option<f64>,
    /// Reserved horizontal space for gutter, padding and column separators.
    pub horizontalPadding: Option<f64>,
}

/// The shared native code editor in read-only or custom-body presentation mode.
pub struct CodeEditorProps {
    /// Shared layout properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Source document. Omit when supplying a custom body.
    pub text: Option<String>,
    /// Material typography role and optional source font overrides.
    pub style: Option<ComposeTextStyle>,
    pub fontSize: Option<f64>,
    pub fontFamily: Option<String>,
    pub fontWeight: Option<String>,
    pub color: Option<ComposeColor>,
    pub lineHeight: Option<f64>,
    /// Filename used to choose the editor's syntax grammar.
    pub filePath: Option<String>,
    /// Optional unscaled document width for custom source rows.
    pub contentWidth: Option<f64>,
    /// Source columns measured by the native editor for unwrapped custom bodies.
    pub contentColumns: Option<Vec<ComposeCodeEditorColumn>>,
    /// Reflows text to the viewport as it zooms. Defaults to true.
    pub wrapToViewport: Option<bool>,
    /// Shows the editor's logical line-number gutter for ordinary source text.
    pub showLineNumbers: Option<bool>,
    /// Enables diagonal panning; defaults to true for read-only code views.
    pub panEnabled: Option<bool>,
    /// Controlled zoom factor and allowed zoom interval.
    pub scale: Option<f64>,
    pub minScale: Option<f64>,
    pub maxScale: Option<f64>,
    /// Optional decorated body containing one vertical scrollable. Omit for text.
    pub content: Option<ComposeChildren>,
}

/// One entry in a native popup menu.
pub struct ComposePopupMenuItem {
    pub label: String,
    pub icon: Option<String>,
    pub danger: Option<bool>,
    pub dividerBefore: Option<bool>,
}
/// Native popup menu anchored to the supplied child.
pub struct PopupMenuProps {
    pub base_compose_common_props: ComposeCommonProps,
    pub items: Vec<ComposePopupMenuItem>,
    pub tooltip: Option<String>,
    pub enabled: Option<bool>,
    pub menuMinWidth: Option<f64>,
    pub menuMaxWidth: Option<f64>,
    pub onSelected: Option<Arc<dyn Fn(usize) + Send + Sync>>,
    pub content: Option<ComposeChildren>,
}
/// Tracks hover state for descendants and paints the hovered background.
pub struct HoverRegionProps {
    pub base_compose_common_props: ComposeCommonProps,
    pub hoverBackground: Option<ComposeColor>,
    pub shape: Option<ComposeShape>,
    pub content: Option<ComposeChildren>,
}
/// Shows its child on hover or while explicitly visible.
pub struct HoverOnlyProps {
    pub base_compose_common_props: ComposeCommonProps,
    pub alwaysVisible: Option<bool>,
    pub content: Option<ComposeChildren>,
}
/// Animated activity indicator with selected and resting states.
pub struct ActivityDotsProps {
    pub base_compose_common_props: ComposeCommonProps,
    pub running: Option<bool>,
    pub selected: Option<bool>,
    pub restingColor: Option<ComposeColor>,
    pub activeColor: Option<ComposeColor>,
}
/// Horizontal rule interpolating between two colors.
pub struct GradientRuleProps {
    pub base_compose_common_props: ComposeCommonProps,
    pub startColor: Option<ComposeColor>,
    pub endColor: Option<ComposeColor>,
}
/// One selectable value with an optional display label.
pub struct ComposeSelectionOption {
    pub value: String,
    pub label: Option<String>,
}
/// A plain value or a labeled option.
pub enum ComposeSelectionEntry {
    Variant1(String),
    Variant2(ComposeSelectionOption),
}
/// Single selection shared by segmented and dropdown controls.
pub struct SegmentedControlProps {
    pub base_compose_common_props: ComposeCommonProps,
    pub options: Vec<ComposeSelectionEntry>,
    pub value: String,
    pub enabled: Option<bool>,
    pub onValueChange: Option<Arc<dyn Fn(String) + Send + Sync>>,
}
/// Dropdown selector with a field label.
pub struct SelectProps {
    pub base_segmented_control_props: SegmentedControlProps,
    pub label: Option<String>,
}
/// Table with cells addressed by column header.
pub struct TableProps {
    pub base_compose_common_props: ComposeCommonProps,
    pub headers: Vec<String>,
    pub rows: Vec<BTreeMap<String, ToolPkgJsonValue>>,
}
/// A native popup whose anchor and menu items are supplied by the plugin.
pub struct MenuAnchorProps {
    /// Shared node layout, identity and lifecycle.
    pub base_compose_common_props: ComposeCommonProps,
    /// Composed anchor content, independent of the menu entries.
    pub anchor: ComposeChildren,
    /// Composed entries selected by their zero-based index.
    pub content: Option<ComposeChildren>,
    /// Tooltip for the menu anchor.
    pub tooltip: Option<String>,
    /// Native menu item height.
    pub itemHeight: Option<f64>,
    /// Per-entry interaction and separator metadata, indexed like content.
    pub items: Option<Vec<ComposeMenuItem>>,
    /// Receives the selected item index.
    pub onSelect: Arc<dyn Fn(usize) + Send + Sync>,
}
/// Native popup entry behavior independent of its plugin-owned presentation.
pub struct ComposeMenuItem {
    /// Whether this entry accepts selection.
    pub enabled: Option<bool>,
    /// Renders a native separator instead of the entry content.
    pub divider: Option<bool>,
    /// Optional native height overriding the menu default.
    pub height: Option<f64>,
}
/// A native Material ink response with plugin-owned content and action.
pub struct InkWellProps {
    /// Shared node layout, identity and lifecycle.
    pub base_compose_common_props: ComposeCommonProps,
    /// Rounded boundary for hover, focus and ink paint.
    pub shape: Option<ComposeShape>,
    /// Completed tap action.
    pub onClick: Option<Arc<dyn Fn() -> ButtonPropsOnClickOutput + Send + Sync>>,
    /// Child content.
    pub content: Option<ComposeChildren>,
}
/// Plugin-owned inline SVG rendered through the shared native vector adapter.
pub struct SvgProps {
    /// Shared node layout, identity and lifecycle.
    pub base_compose_common_props: ComposeCommonProps,
    /// SVG document source.
    pub source: String,
    /// Optional monochrome tint.
    pub tint: Option<ComposeColor>,
}
/// Properties for parsing and rendering Markdown content.
pub struct MarkdownProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Markdown source rendered by the component.
    pub text: String,
    /// Default foreground color for Markdown text.
    pub color: Option<ComposeColor>,
    /// Base font size from which Markdown styles are derived.
    pub fontSize: Option<f64>,
    /// Whether links or embedded actions may open host dialogs.
    pub enableDialogs: Option<bool>,
    /// Tag used to associate incremental Markdown updates with one stream.
    pub streamTagName: Option<String>,
}
/// Optional native input decoration overrides; omitted fields inherit the host theme.
pub struct ComposeTextFieldDecoration {
    /// Suppresses all native input border geometry and painting.
    pub borderless: Option<bool>,
    /// Uses compact vertical layout for the input decoration.
    pub isDense: Option<bool>,
    /// Paints the input container with its fill color.
    pub filled: Option<bool>,
    /// Background paint inside the input border.
    pub fillColor: Option<ComposeColor>,
    /// Rounded outline radius; the resting outline is hidden unless borderColor is supplied.
    pub cornerRadius: Option<f64>,
    /// Resting outline color.
    pub borderColor: Option<ComposeColor>,
    /// Outline color while the field has focus.
    pub focusedBorderColor: Option<ComposeColor>,
    /// Insets around editable input content.
    pub contentPadding: Option<ComposePadding>,
    /// Typography and color overrides for the placeholder.
    pub hintStyle: Option<ComposeTextFieldStyle>,
}
/// State, decoration, validation, and typography for an editable text field.
/// Standard themed input frame for arbitrary plugin-owned content.
/// Controlled horizontally swipeable pages.
pub struct HorizontalPagerProps {
    /// Shared layout and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Selected zero-based page.
    pub currentPage: i32,
    /// Receives a user-selected page.
    pub onPageChanged: Arc<dyn Fn(i32) + Send + Sync>,
    /// Page content.
    pub content: Option<ComposeChildren>,
}
/// Standard themed input frame for arbitrary plugin-owned content.
pub struct InputDecoratorProps {
    /// Shared layout and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Floating field label.
    pub label: String,
    /// Whether the field frame is enabled.
    pub enabled: Option<bool>,
    /// Arbitrary composed field content.
    pub content: Option<ComposeChildren>,
}
/// State, decoration, validation, and typography for an editable text field.
pub struct TextFieldProps {
    /// Explicit cursor geometry in logical pixels.
    pub cursorWidth: Option<f64>,
    pub cursorHeight: Option<f64>,
    /// Optional native input decoration overrides.
    pub decoration: Option<ComposeTextFieldDecoration>,
    /// Optional width constraint for suffix icon content.
    pub suffixIconWidth: Option<f64>,
    /// Optional height constraint for suffix icon content.
    pub suffixIconHeight: Option<f64>,
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Plain or composed label displayed with the field.
    pub label: Option<TextFieldPropsLabel>,
    /// Plain or composed hint shown while the value is empty.
    pub placeholder: Option<TextFieldPropsPlaceholder>,
    /// Decoration placed before the editable text.
    pub leadingIcon: Option<ComposeChildren>,
    /// Decoration placed after the editable text.
    pub trailingIcon: Option<ComposeChildren>,
    /// Content rendered immediately before the entered value.
    pub prefix: Option<ComposeChildren>,
    /// Content rendered immediately after the entered value.
    pub suffix: Option<ComposeChildren>,
    /// Helper or validation content rendered beneath the field.
    pub supportingText: Option<ComposeChildren>,
    /// Current controlled text value.
    pub value: String,
    /// Receives each user-proposed value for controlled-state updates.
    pub onValueChange: Arc<dyn Fn(String) -> () + Send + Sync>,
    /// Receives the current text when Enter or the keyboard action submits the field.
    pub onSubmitted: Option<Arc<dyn Fn(String) -> ComposeInteractionOutput + Send + Sync>>,
    /// Native keyboard action, such as search, done, send or next.
    pub imeAction: Option<String>,
    /// Restricts input and layout to one visual line.
    pub singleLine: Option<bool>,
    /// Minimum visible line count reserved by the field.
    pub minLines: Option<f64>,
    /// Maximum visible line count before internal scrolling.
    pub maxLines: Option<f64>,
    /// Allows selection without accepting user edits.
    pub readOnly: Option<bool>,
    /// Applies error-state semantics and styling.
    pub isError: Option<bool>,
    /// Obscures entered characters as sensitive password input.
    pub isPassword: Option<bool>,
    /// Typography and foreground overrides for the entered value.
    pub style: Option<ComposeTextFieldStyle>,
    pub enabled: Option<bool>,
    pub keyboardType: Option<String>,
    pub keyboardAction: Option<String>,
}
/// Completion of a generic interaction callback, including asynchronous plugin work.
pub enum ComposeInteractionOutput {
    Variant1(()),
    Variant2(JsFuture<()>),
}
/// Final coordinates and acceptance status of an arbitrary drag payload.
pub struct ComposeDragEndEvent {
    pub data: ToolPkgJsonValue,
    pub dragType: String,
    pub wasAccepted: bool,
    pub x: f64,
    pub y: f64,
    pub velocityX: f64,
    pub velocityY: f64,
}
/// Native dragging of arbitrary JSON data; content and feedback remain composable.
pub struct DraggableProps {
    pub base_compose_common_props: ComposeCommonProps,
    pub data: ToolPkgJsonValue,
    pub dragType: Option<String>,
    pub enabled: Option<bool>,
    pub axis: Option<String>,
    pub longPress: Option<bool>,
    pub delayMillis: Option<f64>,
    pub maxSimultaneousDrags: Option<f64>,
    pub feedback: Option<ComposeChildren>,
    pub childWhenDragging: Option<ComposeChildren>,
    pub content: Option<ComposeChildren>,
    pub onDragStarted: Option<Arc<dyn Fn(ToolPkgJsonValue) -> ComposeInteractionOutput + Send + Sync>>,
    pub onDragEnd: Option<Arc<dyn Fn(ComposeDragEndEvent) -> ComposeInteractionOutput + Send + Sync>>,
}
/// Native drop acceptance with optional declarative type/data filters, not business rules.
pub struct DragTargetProps {
    pub base_compose_common_props: ComposeCommonProps,
    pub enabled: Option<bool>,
    pub acceptedTypes: Option<Vec<String>>,
    pub acceptedData: Option<Vec<ToolPkgJsonValue>>,
    /// Rejects matching payloads independently of the accepted type and data filters.
    pub excludedData: Option<Vec<ToolPkgJsonValue>>,
    pub hoverBackground: Option<ComposeColor>,
    pub hoverBorderColor: Option<ComposeColor>,
    pub shape: Option<ComposeShape>,
    pub content: Option<ComposeChildren>,
    pub onDrop: Option<Arc<dyn Fn(ToolPkgJsonValue) -> ComposeInteractionOutput + Send + Sync>>,
    pub onLeave: Option<Arc<dyn Fn(ToolPkgJsonValue) -> ComposeInteractionOutput + Send + Sync>>,
}
/// Bounded horizontal swipe actions with arbitrary background slots and callbacks.
pub struct SwipeActionsProps {
    pub base_compose_common_props: ComposeCommonProps,
    pub enabled: Option<bool>,
    pub actionThreshold: Option<f64>,
    pub startBackground: Option<ComposeChildren>,
    pub endBackground: Option<ComposeChildren>,
    pub content: Option<ComposeChildren>,
    pub onStartAction: Option<Arc<dyn Fn() -> ComposeInteractionOutput + Send + Sync>>,
    pub onEndAction: Option<Arc<dyn Fn() -> ComposeInteractionOutput + Send + Sync>>,
}
/// Application Material 3 morphing polygon indicator, independent of business state.
pub struct LoadingIndicatorProps {
    pub base_compose_common_props: ComposeCommonProps,
    pub size: Option<f64>,
    pub color: Option<ComposeColor>,
}
/// Controlled Material slider with explicit bounds and independent drag completion.
pub struct SliderProps {
    /// Shared layout and identity properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Current value within the declared bounds.
    pub value: f64,
    /// Inclusive lower bound.
    pub min: f64,
    /// Inclusive upper bound.
    pub max: f64,
    /// Optional number of evenly spaced intervals.
    pub divisions: Option<i32>,
    /// Value label shown during interaction.
    pub label: Option<String>,
    /// Whether the slider accepts interaction.
    pub enabled: Option<bool>,
    /// Receives the latest drag value, coalescing intermediate positions while a change is pending.
    pub onValueChange: Arc<dyn Fn(f64) -> () + Send + Sync>,
    /// Receives the final drag value for durable settings writes.
    pub onValueChangeFinished: Option<Arc<dyn Fn(f64) -> () + Send + Sync>>,
}
/// Controlled state and colors for a binary sliding switch.
pub struct SwitchProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Current on or off state.
    pub checked: bool,
    /// Receives the state requested by user interaction.
    pub onCheckedChange: Arc<dyn Fn(bool) -> () + Send + Sync>,
    /// Whether the switch accepts pointer and accessibility actions.
    pub enabled: Option<bool>,
    /// Optional content rendered inside the movable thumb.
    pub thumbContent: Option<ComposeChildren>,
    /// Thumb color while the switch is on.
    pub checkedThumbColor: Option<ComposeColor>,
    /// Track color while the switch is on.
    pub checkedTrackColor: Option<ComposeColor>,
    /// Thumb color while the switch is off.
    pub uncheckedThumbColor: Option<ComposeColor>,
    /// Track color while the switch is off.
    pub uncheckedTrackColor: Option<ComposeColor>,
}
/// Controlled state and interaction for a binary checkbox.
pub struct CheckboxProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Current selected or unselected state.
    pub checked: bool,
    /// Receives the state requested by user interaction.
    pub onCheckedChange: Arc<dyn Fn(bool) -> () + Send + Sync>,
    /// Whether the checkbox accepts pointer and accessibility actions.
    pub enabled: Option<bool>,
}
/// Content, shape, state, and action for a standard Material button.
pub struct ButtonProps {
    /// Removes native minimum size and uses a compact tap target and density.
    pub compact: Option<bool>,
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Arbitrary composed content rendered inside the button.
    pub content: Option<ComposeChildren>,
    /// Plain label used when custom content is unnecessary.
    pub text: Option<String>,
    /// Whether the button accepts pointer and accessibility actions.
    pub enabled: Option<bool>,
    /// Action invoked when the button is activated.
    pub onClick: Arc<dyn Fn() -> ButtonPropsOnClickOutput + Send + Sync>,
    /// Horizontal and vertical inset around the button content.
    pub contentPadding: Option<ComposePadding>,
    /// Outline used for button background, border, and clipping.
    pub shape: Option<ComposeShape>,
    /// Foreground color used by the shared Material button renderer.
    pub contentColor: Option<ComposeColor>,
    /// Background color used by the Material button renderer.
    pub containerColor: Option<ComposeColor>,
    /// Optional outline drawn around the button shape.
    pub border: Option<ComposeBorder>,
    pub disabledContentColor: Option<ComposeColor>,
    pub disabledContainerColor: Option<ComposeColor>,
}
/// Host popup menu with a labeled anchor and indexed selection callback.
pub struct DropdownMenuProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Label displayed above the selected value.
    pub label: String,
    /// Currently selected text displayed inside the anchor.
    pub text: String,
    /// Whether the popup accepts interaction.
    pub enabled: Option<bool>,
    /// Action receiving the selected zero-based item index.
    pub onClick: Arc<dyn Fn(f64) -> () + Send + Sync>,
}
/// Material floating action with a named icon and standard button properties.
pub struct FloatingActionButtonProps {
    /// Shared button properties including action and colors.
    pub base_button_props: ButtonProps,
    /// Material icon displayed inside the floating button.
    pub icon: String,
}
/// Icon or custom content rendered as a compact clickable control.
pub struct IconButtonProps {
    /// Label shown on long press or pointer hover.
    pub tooltip: Option<String>,
    /// Internal inset around the icon.
    pub contentPadding: Option<ComposePadding>,
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Arbitrary content rendered inside the icon-button bounds.
    pub content: Option<ComposeChildren>,
    /// Material icon name used when custom content is absent.
    pub icon: Option<String>,
    /// Whether the control accepts pointer and accessibility actions.
    pub enabled: Option<bool>,
    /// Action invoked when the icon button is activated.
    pub onClick: Arc<dyn Fn() -> IconButtonPropsOnClickOutput + Send + Sync>,
    /// Outline used for interaction feedback and clipping.
    pub shape: Option<ComposeShape>,
    pub name: Option<String>,
}
/// Global surface layer whose material treatment follows the host theme settings.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeThemeSurfaceLayer {
    /// Broad background panels.
    #[serde(rename = "panel")]
    Panel,
    /// Cards above the page background.
    #[serde(rename = "card")]
    Card,
    /// Controls and rows nested inside a card.
    #[serde(rename = "control")]
    Control,
    /// Sidebar controls using the independently configured sidebar button material.
    #[serde(rename = "sidebarButton")]
    SidebarButton,
}
/// Elevated or outlined Material container for grouped content.
pub struct CardProps {
    /// Wraps themed content in Material; true retains the normal card behavior.
    pub material: Option<bool>,
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Child nodes rendered inside the card container.
    pub content: Option<ComposeChildren>,
    /// Uses global transparency and blur for this layer; requires containerColor and has no elevation.
    pub themeSurface: Option<ComposeThemeSurfaceLayer>,
    /// Background color of the card surface.
    pub containerColor: Option<ComposeColor>,
    /// Opacity multiplier applied to the card background.
    pub containerAlpha: Option<f64>,
    /// Default foreground color inherited by card content.
    pub contentColor: Option<ComposeColor>,
    /// Opacity multiplier inherited by card content.
    pub contentAlpha: Option<f64>,
    /// Outline used for card background, border, and clipping.
    pub shape: Option<ComposeShape>,
    /// Optional stroke around the card outline.
    pub border: Option<ComposeBorder>,
    /// Shadow elevation separating the card from its background.
    pub elevation: Option<f64>,
    pub contentPadding: Option<ComposePadding>,
}
/// Material surface that supplies container color, content color, and shape.
pub struct SurfaceProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Child nodes rendered inside the surface.
    pub content: Option<ComposeChildren>,
    /// Background color of the surface.
    pub containerColor: Option<ComposeColor>,
    /// Default foreground color inherited by surface content.
    pub contentColor: Option<ComposeColor>,
    /// Outline used for surface painting, clipping, and interaction feedback.
    pub shape: Option<ComposeShape>,
    /// Opacity multiplier applied to the surface.
    pub alpha: Option<f64>,
    /// Optional action that turns the surface into an interactive target.
    pub onClick: Option<Arc<dyn Fn() -> SurfacePropsOnClickOutput + Send + Sync>>,
    pub contentPadding: Option<ComposePadding>,
    pub border: Option<ComposeBorder>,
    pub enabled: Option<bool>,
    pub color: Option<ComposeColor>,
    pub shadowElevation: Option<f64>,
    pub tonalElevation: Option<f64>,
}
/// Properties for rendering and optionally animating a Material icon.
pub struct IconProps {
    /// Animated absolute rotation in turns.
    pub turns: Option<f64>,
    /// Duration of an absolute rotation transition in milliseconds.
    pub durationMillis: Option<u32>,
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Material icon name resolved by the host icon registry.
    pub name: Option<String>,
    /// Color applied to the icon glyph.
    pub tint: Option<ComposeColor>,
    /// Width and height of the square icon bounds.
    pub size: Option<f64>,
    /// Whether the icon continuously rotates as a loading affordance.
    pub spin: Option<bool>,
    /// Duration in milliseconds of one full rotation.
    pub spinDurationMs: Option<f64>,
}
/// Fixed-extent item generation owned by one keyed list in a bounded viewport.
pub struct ComposeLazyItemOptions {
    /// Uses natural row heights; itemExtent then estimates only unloaded placeholders.
    pub variableExtent: Option<bool>,
    /// Stable list identity within the owning page.
    pub key: String,
    /// Total number of items, including items outside the current window.
    pub itemCount: u32,
    /// Unscaled main-axis item extent, including its separator; Flutter applies the current text scale.
    pub itemExtent: f64,
    /// Number of items materialized before Flutter reports its viewport.
    pub initialItemCount: u32,
}
/// Visible item interval with an exclusive last index.
pub struct ComposeLazyRange {
    /// First materialized item index.
    pub firstIndex: u32,
    /// Exclusive end of the materialized interval.
    pub lastIndex: u32,
}
/// Total extent and range action delivered through the existing node protocol.
pub struct ComposeLazyViewport {
    /// Uses natural item measurement instead of constraining every row to itemExtent.
    pub variableExtent: Option<bool>,
    /// Invalidates measured placeholder sizes when plugin content changes.
    pub contentRevision: Option<u64>,
    /// Absolute index of the first delivered child.
    pub firstIndex: u32,
    /// Total item count independent of the delivered child count.
    pub itemCount: u32,
    /// Unscaled main-axis item extent; Flutter applies the current text scale.
    pub itemExtent: f64,
    /// Number of eager items before the windowed items in a sliver host.
    pub staticItemCount: Option<u32>,
    /// Requests the next materialized range through normal action dispatch.
    pub onRangeChanged: Arc<dyn Fn(ComposeLazyRange) -> () + Send + Sync>,
}
/// Windowed content accepted by the existing lazy column and row factories.
pub struct ComposeLazyItems {
    /// Materialized nodes with stable item identities.
    pub content: Vec<ComposeNode>,
    /// Viewport metadata for the owning Flutter list.
    pub viewport: ComposeLazyViewport,
}
/// Vertically scrolling list whose child content is hosted by a lazy column.
pub struct LazyColumnProps {
    /// Insets that scroll together with list items rather than shrinking the viewport.
    pub contentPadding: Option<ComposePadding>,
    /// Optional viewport protocol supplied by lazyItems for generated content.
    pub viewport: Option<ComposeLazyViewport>,
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// List content rendered in vertical order.
    pub content: Option<ComposeChildren>,
    /// Vertical gap between adjacent list children.
    pub spacing: Option<f64>,
    pub autoScrollToEnd: Option<bool>,
    pub horizontalAlignment: Option<ComposeAlignment>,
    pub reverseLayout: Option<bool>,
    pub verticalArrangement: Option<ComposeArrangement>,
}
/// Properties for a horizontal determinate or indeterminate progress indicator.
pub struct LinearProgressIndicatorProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Determinate completion fraction; omission selects indeterminate animation.
    pub progress: Option<f64>,
    pub trackColor: Option<ComposeColor>,
    pub color: Option<ComposeColor>,
}
/// Appearance of an indeterminate circular progress indicator.
pub struct CircularProgressIndicatorProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Thickness of the animated circular arc.
    pub strokeWidth: Option<f64>,
    /// Color used to paint the animated arc.
    pub color: Option<ComposeColor>,
    pub progress: Option<f64>,
    pub trackColor: Option<ComposeColor>,
}
/// Host slot where queued snackbar messages are presented.
pub struct SnackbarHostProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
}
/// Properties for embedding the host AI chat content without its workspace panel.
pub struct AiChatProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Identifies the conversation shown in a local embedded chat runtime without changing the main selection.
    pub chatId: Option<String>,
    /// Controls the native composer; false leaves sending and cancellation to the surrounding workflow.
    pub showInput: Option<bool>,
}
/// Properties for a responsive trailing panel controlled by the Compose screen.
pub struct AdaptiveSidePanelProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Controls whether the trailing panel is visible.
    pub open: bool,
    /// Content rendered inside the trailing panel.
    pub side: ComposeChildren,
    /// Receives visibility changes initiated by the host surface.
    pub onOpenChanged: Arc<dyn Fn(bool) -> () + Send + Sync>,
    /// Width used by default on wide layouts.
    pub defaultWidth: Option<f64>,
    /// Smallest permitted width on wide layouts.
    pub minWidth: Option<f64>,
    /// Minimum width reserved for the primary content on wide layouts.
    pub minContentWidth: Option<f64>,
    /// Viewport width at which the panel switches to overlay mode.
    pub breakpoint: Option<f64>,
    pub defaultWidthFraction: Option<f64>,
}
/// Drawing commands, viewport transform, and gesture callbacks for a canvas node.
pub struct CanvasProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Drawing operations rendered sequentially into the canvas.
    pub commands: Option<Vec<ComposeCanvasCommand>>,
    /// Scale, translation, and pivot applied to canvas content.
    pub transform: Option<ComposeCanvasTransform>,
    /// Receives incremental pan, zoom, and rotation gestures over the canvas.
    pub onTransform: Option<Arc<dyn Fn(ComposeCanvasTransformEvent) -> () + Send + Sync>>,
    /// Receives measured canvas dimensions after layout changes.
    pub onSizeChanged: Option<Arc<dyn Fn(ComposeCanvasSizeEvent) -> () + Send + Sync>>,
}
/// Content source, platform settings, controller, and event hooks for an embedded WebView.
pub struct WebViewProps {
    /// Shared node layout, drawing, identity, and lifecycle properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Remote or local URL loaded as the primary document.
    pub url: Option<String>,
    /// Inline HTML loaded instead of a URL.
    pub html: Option<String>,
    /// Origin and relative-link base for inline HTML content.
    pub baseUrl: Option<String>,
    /// Media type assigned to inline content.
    pub mimeType: Option<String>,
    /// Character encoding used to decode inline content.
    pub encoding: Option<String>,
    /// Additional HTTP headers attached to the initial URL request.
    pub headers: Option<BTreeMap<String, String>>,
    /// Whether page scripts may execute.
    pub javaScriptEnabled: Option<bool>,
    /// Whether DOM local and session storage APIs are available.
    pub domStorageEnabled: Option<bool>,
    /// Whether page database storage is enabled by the platform WebView.
    pub databaseEnabled: Option<bool>,
    /// Whether scripts may open windows without a user gesture.
    pub javaScriptCanOpenWindowsAutomatically: Option<bool>,
    /// Whether the WebView handles requests for additional browser windows.
    pub supportMultipleWindows: Option<bool>,
    /// Whether pages may read resources through file URLs. Defaults to true.
    pub allowFileAccess: Option<bool>,
    /// Whether pages may access platform content-provider URLs.
    pub allowContentAccess: Option<bool>,
    /// Whether a file-origin page may read other file URLs.
    pub allowFileAccessFromFileURLs: Option<bool>,
    /// Whether a file-origin page may request resources from any origin.
    pub allowUniversalAccessFromFileURLs: Option<bool>,
    /// User-Agent string sent with WebView requests.
    pub userAgent: Option<String>,
    /// Whether WebView scrolling participates in the surrounding Compose scroll chain.
    pub nestedScrollInterop: Option<bool>,
    /// Whether the page supports zoom gestures and controls.
    pub supportZoom: Option<bool>,
    /// Whether platform-provided zoom controls are enabled.
    pub builtInZoomControls: Option<bool>,
    /// Whether platform zoom controls are visibly overlaid on the page.
    pub displayZoomControls: Option<bool>,
    /// Whether layout uses a wide viewport based on page metadata.
    pub useWideViewPort: Option<bool>,
    /// Whether an oversized page initially scales down to fit the viewport.
    pub loadWithOverviewMode: Option<bool>,
    /// Policy for HTTP subresources requested by HTTPS pages.
    pub mixedContentMode: Option<ComposeWebViewMixedContentMode>,
    /// Whether audio and video playback must begin from a user gesture.
    pub mediaPlaybackRequiresUserGesture: Option<bool>,
    /// Percentage scale applied to page text independently of page zoom.
    pub textZoom: Option<f64>,
    /// Network cache policy for page and resource requests.
    pub cacheMode: Option<ComposeWebViewCacheMode>,
    /// Whether platform safe-browsing checks protect navigation.
    pub safeBrowsingEnabled: Option<bool>,
    /// Whether embedded third-party origins may store and send cookies.
    pub acceptThirdPartyCookies: Option<bool>,
    /// Imperative handle associated with this WebView across renders.
    pub controller: Option<ComposeWebViewController>,
    /// Runs when the main page begins navigating.
    pub onPageStarted: Option<
        Arc<dyn Fn(ComposeWebViewPageEvent) -> WebViewPropsOnPageStartedOutput + Send + Sync>,
    >,
    /// Runs when the main page finishes loading.
    pub onPageFinished: Option<
        Arc<dyn Fn(ComposeWebViewPageEvent) -> WebViewPropsOnPageFinishedOutput + Send + Sync>,
    >,
    /// Runs for network or content-loading failures.
    pub onReceivedError: Option<
        Arc<dyn Fn(ComposeWebViewErrorEvent) -> WebViewPropsOnReceivedErrorOutput + Send + Sync>,
    >,
    /// Runs when a requested resource returns an HTTP error status.
    pub onReceivedHttpError: Option<
        Arc<
            dyn Fn(ComposeWebViewHttpErrorEvent) -> WebViewPropsOnReceivedHttpErrorOutput
                + Send
                + Sync,
        >,
    >,
    /// Runs when TLS certificate validation fails.
    pub onReceivedSslError: Option<
        Arc<
            dyn Fn(ComposeWebViewSslErrorEvent) -> WebViewPropsOnReceivedSslErrorOutput
                + Send
                + Sync,
        >,
    >,
    /// Runs when page content initiates a file download.
    pub onDownloadStart: Option<
        Arc<dyn Fn(ComposeWebViewDownloadEvent) -> WebViewPropsOnDownloadStartOutput + Send + Sync>,
    >,
    /// Receives messages emitted by the page's JavaScript console.
    pub onConsoleMessage: Option<
        Arc<dyn Fn(ComposeWebViewConsoleEvent) -> WebViewPropsOnConsoleMessageOutput + Send + Sync>,
    >,
    /// Runs when the active or requested URL changes.
    pub onUrlChanged: Option<
        Arc<dyn Fn(ComposeWebViewNavigationEvent) -> WebViewPropsOnUrlChangedOutput + Send + Sync>,
    >,
    /// Runs as page loading completion advances.
    pub onProgressChanged: Option<
        Arc<
            dyn Fn(ComposeWebViewProgressEvent) -> WebViewPropsOnProgressChangedOutput
                + Send
                + Sync,
        >,
    >,
    /// Receives complete navigation and loading state snapshots.
    pub onStateChanged:
        Option<Arc<dyn Fn(ComposeWebViewState) -> WebViewPropsOnStateChangedOutput + Send + Sync>>,
    /// Receives native WebView creation, disposal, commit, and renderer events.
    pub onLifecycleEvent: Option<
        Arc<
            dyn Fn(ComposeWebViewLifecycleEvent) -> WebViewPropsOnLifecycleEventOutput
                + Send
                + Sync,
        >,
    >,
    /// Selects whether a navigation is allowed, cancelled, rewritten, or opened externally.
    pub onShouldOverrideUrlLoading: Option<
        Arc<
            dyn Fn(
                    ComposeWebViewNavigationRequest,
                ) -> JsOptional<WebViewPropsOnShouldOverrideUrlLoadingOutput>
                + Send
                + Sync,
        >,
    >,
    /// Selects whether a resource request is allowed, blocked, rewritten, or answered locally.
    pub onInterceptRequest: Option<
        Arc<
            dyn Fn(
                    ComposeWebViewResourceRequest,
                ) -> JsOptional<WebViewPropsOnInterceptRequestOutput>
                + Send
                + Sync,
        >,
    >,
}
/// Serializable element in the Compose DSL render tree.
pub struct ComposeNode {
    /// Component factory name resolved by the host renderer.
    pub r#type: String,
    /// Component-specific properties encoded for the selected node type.
    pub props: Option<BTreeMap<String, serde_json::Value>>,
    /// Ordered descendant nodes rendered inside this element.
    pub children: Option<Vec<ComposeNode>>,
}
/// Child content accepted by a Compose node factory.
pub enum ComposeChildren {
    /// Renders one child node.
    Variant1(ComposeNode),
    /// Renders an ordered list of child nodes.
    Variant2(Vec<ComposeNode>),
    /// Explicitly supplies no child content.
    Null,
    /// Leaves child content unspecified.
    Undefined,
}
/// Factory that encodes component properties and children as a Compose node.
pub type ComposeNodeFactory<TProps = BTreeMap<String, serde_json::Value>> =
    Arc<dyn Fn(Option<TProps>, Option<ComposeChildren>) -> ComposeNode + Send + Sync>;
/// Completion returned by dialog actions.
pub enum ComposeDialogActionOutput {
    /// Completes immediately.
    Variant1(()),
    /// Completes asynchronously.
    Variant2(JsFuture<()>),
    /// Returns a generic JSON result through the Compose action response.
    Variant3(ToolPkgJsonValue),
    /// Resolves a generic JSON result through the Compose action response.
    Variant4(JsFuture<ToolPkgJsonValue>),
}
/// Dialog text supplied as a literal or a node slot.
pub enum ComposeDialogText {
    /// Displays a text literal.
    Variant1(String),
    /// Renders child nodes.
    Variant2(ComposeChildren),
}
/// Modal dismissal and window layout policies.
pub struct DialogProperties {
    /// Expands a custom Dialog to the window without platform dialog margins.
    pub fullscreen: Option<bool>,
    /// Allows dismissal requests from the back button.
    pub dismissOnBackPress: Option<bool>,
    /// Allows dismissal requests from the modal barrier.
    pub dismissOnClickOutside: Option<bool>,
    /// Applies the platform's preferred dialog width.
    pub usePlatformDefaultWidth: Option<bool>,
    /// Insets dialog content around system UI.
    pub decorFitsSystemWindows: Option<bool>,
}
/// Properties for a custom modal dialog.
pub struct DialogProps {
    /// Shared node properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Custom modal content.
    pub content: Option<ComposeChildren>,
    /// Receives back-button and outside-click dismissal requests.
    pub onDismissRequest: Option<Arc<dyn Fn() -> ComposeDialogActionOutput + Send + Sync>>,
    /// Closes the modal after a dismissal request; defaults to true.
    pub closeOnDismissRequest: Option<bool>,
    /// Modal background color.
    pub containerColor: Option<ComposeColor>,
    /// Modal foreground color.
    pub contentColor: Option<ComposeColor>,
    /// Modal elevation.
    pub tonalElevation: Option<f64>,
    /// Modal surface shape.
    pub shape: Option<ComposeShape>,
    /// Modal window policies.
    pub properties: Option<DialogProperties>,
}
/// Properties for a modal confirmation dialog.
pub struct AlertDialogProps {
    /// Shared node properties.
    pub base_compose_common_props: ComposeCommonProps,
    /// Dialog heading as text or child nodes.
    pub title: Option<ComposeDialogText>,
    /// Dialog body as text or child nodes.
    pub text: Option<ComposeDialogText>,
    /// Markdown body content.
    pub markdown: Option<String>,
    /// Custom body content.
    pub content: Option<ComposeChildren>,
    /// Leading dialog icon.
    pub icon: Option<ComposeChildren>,
    /// Custom confirmation control.
    pub confirmButton: Option<ComposeChildren>,
    /// Custom dismissal control.
    pub dismissButton: Option<ComposeChildren>,
    /// Confirmation button label.
    pub confirmText: Option<String>,
    /// Dismissal button label.
    pub dismissText: Option<String>,
    /// Receives confirmation button actions.
    pub onConfirm: Option<Arc<dyn Fn() -> ComposeDialogActionOutput + Send + Sync>>,
    /// Receives dismissal button actions.
    pub onDismiss: Option<Arc<dyn Fn() -> ComposeDialogActionOutput + Send + Sync>>,
    /// Receives back-button and outside-click dismissal requests.
    pub onDismissRequest: Option<Arc<dyn Fn() -> ComposeDialogActionOutput + Send + Sync>>,
    /// Closes after confirmation; defaults to true.
    pub closeOnConfirm: Option<bool>,
    /// Closes after dismissal; defaults to true.
    pub closeOnDismiss: Option<bool>,
    /// Closes after a dismissal request; defaults to true.
    pub closeOnDismissRequest: Option<bool>,
    /// Modal background color.
    pub containerColor: Option<ComposeColor>,
    /// Icon foreground color.
    pub iconContentColor: Option<ComposeColor>,
    /// Title foreground color.
    pub titleContentColor: Option<ComposeColor>,
    /// Body foreground color.
    pub textContentColor: Option<ComposeColor>,
    /// Modal elevation.
    pub tonalElevation: Option<f64>,
    /// Modal surface shape.
    pub shape: Option<ComposeShape>,
    /// Modal window policies.
    pub properties: Option<DialogProperties>,
}
/// Core component factories available through `ComposeDslContext::UI`.
pub struct ComposeUiFactoryRegistry {
    pub Table: ComposeNodeFactory<TableProps>,
    pub Select: ComposeNodeFactory<SelectProps>,
    pub SegmentedControl: ComposeNodeFactory<SegmentedControlProps>,
    pub OutlinedTextField: ComposeNodeFactory<TextFieldProps>,
    pub GradientRule: ComposeNodeFactory<GradientRuleProps>,
    pub ActivityDots: ComposeNodeFactory<ActivityDotsProps>,
    pub HoverOnly: ComposeNodeFactory<HoverOnlyProps>,
    pub HoverRegion: ComposeNodeFactory<HoverRegionProps>,
    pub PopupMenu: ComposeNodeFactory<PopupMenuProps>,
    /// Creates a floating media surface using the host camera and window controls.
    pub MediaStage: ComposeNodeFactory<MediaStageProps>,
    /// Paints a click-through automation pointer with host-driven motion.
    pub AutomationCursor: ComposeNodeFactory<AutomationCursorProps>,
    /// Paints a host-animated gradient perimeter with a transparent center.
    pub GlowBorder: ComposeNodeFactory<GlowBorderProps>,
    /// Creates one native paragraph with individually styled spans.
    pub RichText: ComposeNodeFactory<RichTextProps>,
    /// Renders source text using the shared native syntax palette and font metrics.
    pub CodeText: ComposeNodeFactory<CodeTextProps>,
    /// Wraps content in a native tooltip.
    pub Tooltip: ComposeNodeFactory<TooltipProps>,
    /// Creates one independently controlled native scroll viewport.
    pub ScrollArea: ComposeNodeFactory<ScrollAreaProps>,
    /// Presents source text or custom diff rows through the shared native editor.
    pub CodeEditor: ComposeNodeFactory<CodeEditorProps>,
    /// Opens a native popup with plugin-composed anchor and entries.
    pub MenuAnchor: ComposeNodeFactory<MenuAnchorProps>,
    /// Adds a native Material ink response without imposing button geometry.
    pub InkWell: ComposeNodeFactory<InkWellProps>,
    /// Renders an inline SVG resource without a WebView.
    pub Svg: ComposeNodeFactory<SvgProps>,
    /// Creates a text-only Material button.
    pub TextButton: ComposeNodeFactory<ButtonProps>,
    /// Creates a filled tonal Material button.
    pub FilledTonalButton: ComposeNodeFactory<ButtonProps>,
    /// Creates an anchored popup with indexed item selection.
    pub DropdownMenu: ComposeNodeFactory<DropdownMenuProps>,
    /// Creates a floating action button with a named icon.
    pub FloatingActionButton: ComposeNodeFactory<FloatingActionButtonProps>,
    /// Creates a compact floating action button with a named icon.
    pub SmallFloatingActionButton: ComposeNodeFactory<FloatingActionButtonProps>,
    /// Creates a custom modal dialog.
    pub Dialog: ComposeNodeFactory<DialogProps>,
    /// Creates a modal confirmation dialog.
    pub AlertDialog: ComposeNodeFactory<AlertDialogProps>,
    /// Creates a vertical layout container.
    pub Column: ComposeNodeFactory<ColumnProps>,
    /// Creates a horizontal layout container.
    pub Row: ComposeNodeFactory<RowProps>,
    /// Creates a horizontal layout container that wraps child nodes across lines.
    pub FlowRow: ComposeNodeFactory<FlowRowProps>,
    /// Creates a stacking layout container.
    pub Box: ComposeNodeFactory<BoxProps>,
    /// Drags arbitrary serializable data using native gesture arbitration.
    pub Draggable: ComposeNodeFactory<DraggableProps>,
    /// Accepts arbitrary drag payloads without host business-model knowledge.
    pub DragTarget: ComposeNodeFactory<DragTargetProps>,
    /// Composes independent start/end swipe callbacks and background content.
    pub SwipeActions: ComposeNodeFactory<SwipeActionsProps>,
    /// Creates an empty element that reserves layout space.
    pub Spacer: ComposeNodeFactory<SpacerProps>,
    /// Creates a plain text element.
    pub Text: ComposeNodeFactory<TextProps>,
    /// Native selectable literal text with the same typography properties as Text.
    pub SelectableText: ComposeNodeFactory<TextProps>,
    /// Creates a Markdown-rendering element.
    pub Markdown: ComposeNodeFactory<MarkdownProps>,
    /// Creates a controlled editable text field.
    pub TextField: ComposeNodeFactory<TextFieldProps>,
    /// Creates a themed field frame around arbitrary content.
    pub InputDecorator: ComposeNodeFactory<InputDecoratorProps>,
    /// Creates controlled horizontally swipeable pages.
    pub HorizontalPager: ComposeNodeFactory<HorizontalPagerProps>,
    /// Creates a controlled binary switch.
    pub Switch: ComposeNodeFactory<SwitchProps>,
    /// Factory used to construct a bounded native Material slider.
    pub Slider: ComposeNodeFactory<SliderProps>,
    /// Creates a controlled checkbox.
    pub Checkbox: ComposeNodeFactory<CheckboxProps>,
    /// Creates a standard Material button.
    pub Button: ComposeNodeFactory<ButtonProps>,
    /// Creates a compact icon button.
    pub IconButton: ComposeNodeFactory<IconButtonProps>,
    /// Creates an elevated or outlined card container.
    pub Card: ComposeNodeFactory<CardProps>,
    /// Creates a Material surface container.
    pub Surface: ComposeNodeFactory<SurfaceProps>,
    /// Creates a Material icon element.
    pub Icon: ComposeNodeFactory<IconProps>,
    /// Creates a vertically scrolling lazy list.
    pub LazyColumn: ComposeNodeFactory<LazyColumnProps>,
    /// Creates a horizontal progress indicator.
    pub LinearProgressIndicator: ComposeNodeFactory<LinearProgressIndicatorProps>,
    /// Creates a circular progress indicator.
    pub CircularProgressIndicator: ComposeNodeFactory<CircularProgressIndicatorProps>,
    pub LoadingIndicator: ComposeNodeFactory<LoadingIndicatorProps>,
    /// Creates the presentation slot for queued snackbars.
    pub SnackbarHost: ComposeNodeFactory<SnackbarHostProps>,
    /// Embeds the host AI chat content without the workspace panel.
    pub AiChat: ComposeNodeFactory<AiChatProps>,
    /// Creates a responsive trailing panel around the supplied screen content.
    pub AdaptiveSidePanel: ComposeNodeFactory<AdaptiveSidePanelProps>,
    /// Creates a command-driven drawing surface.
    pub Canvas: ComposeNodeFactory<CanvasProps>,
    /// Creates an embedded platform WebView.
    pub WebView: ComposeNodeFactory<WebViewProps>,
}
/// Named scalar substitutions used by runtime message templates.
pub struct ComposeTemplateValues {
    /// Maps placeholder names to text, numeric, boolean, null, or undefined values.
    pub additional_properties: BTreeMap<String, JsOptional<ComposeTemplateValuesAdditionalValue>>,
}
/// Runtime-module metadata available to a Compose DSL screen.
pub struct ComposeUiModuleSpec {
    /// Identifier of the registered UI module.
    pub id: Option<String>,
    /// Runtime implementation selected for the module.
    pub runtime: Option<String>,
    /// Module-defined metadata retained alongside the standard fields.
    pub additional_properties: BTreeMap<String, serde_json::Value>,
}
/// Object-form request for invoking a tool from a Compose screen.
pub struct ComposeToolCallConfig {
    /// Optional tool category or namespace used during resolution.
    pub r#type: Option<String>,
    /// Tool name requested by the screen.
    pub name: String,
    /// Named arguments passed to the tool implementation.
    pub params: Option<BTreeMap<String, serde_json::Value>>,
}
/// Package context used to resolve a callable runtime tool name.
pub struct ComposeResolveToolNameRequest {
    /// Package that owns or imports the requested tool.
    pub packageName: Option<String>,
    /// Optional subpackage containing the requested tool.
    pub subpackageId: Option<String>,
    /// Public tool name to resolve.
    pub toolName: String,
    /// Whether an imported package binding should win over a local definition.
    pub preferImported: Option<bool>,
}
/// Selects one source for the host file picker.
#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub enum ComposeFilePickerMode {
    /// Opens the platform document picker.
    #[serde(rename = "document")]
    Document,
    /// Opens the platform photo selector.
    #[serde(rename = "photo")]
    Photo,
    /// Opens the image selector using the v1 mode name.
    #[serde(rename = "image")]
    Image,
    /// Opens the platform video selector.
    #[serde(rename = "video")]
    Video,
    /// Opens the platform photo and video selector.
    #[serde(rename = "media")]
    Media,
    /// Opens the platform directory selector.
    #[serde(rename = "directory")]
    Directory,
}
/// Selection behavior for the host file picker.
pub struct ComposeFilePickerOptions {
    /// Selection source; document selection is used when this field is absent.
    pub picker: Option<ComposeFilePickerMode>,
    /// Whether the user may select more than one document or visual-media item.
    pub allowMultiple: Option<bool>,
    /// MIME types accepted by the document selector.
    pub mimeTypes: Option<Vec<String>>,
    /// Includes base64 file contents when set; the host rejects files larger than this positive byte limit before reading.
    pub maxContentBytes: Option<u64>,
}
/// File metadata returned by the host picker.
pub struct ComposePickedFile {
    /// URI reference to the selected resource in the VFS; equal to path.
    pub uri: String,
    /// Canonical VFS path accepted by file tools; selected files remain available until runtime cleanup.
    pub path: String,
    /// Display name reported by the content provider.
    pub name: Option<String>,
    /// Media type reported for the selected file.
    pub mimeType: Option<String>,
    /// File size in bytes.
    pub size: f64,
    /// Selected file contents when maxContentBytes was requested; no source path access is required.
    pub contentBase64: Option<String>,
}
/// Outcome of a host file-picker request.
pub struct ComposeFilePickerResult {
    /// Whether the picker closed without an accepted selection.
    pub cancelled: bool,
    /// Files selected by the user; empty when the request was cancelled.
    pub files: Vec<ComposePickedFile>,
}
/// Text or binary content and metadata passed to the host file-save selector.
pub struct ComposeFileSaveOptions {
    /// File name suggested in the save dialog, without directory components.
    pub suggestedName: String,
    /// Exact UTF-8 text. Supply exactly one of content or contentBase64.
    pub content: Option<String>,
    /// Base64-encoded binary bytes, decoded before opening the save selector.
    pub contentBase64: Option<String>,
    /// Media type of the exported file.
    pub mimeType: String,
    /// File extensions accepted by the save dialog, without leading dots.
    pub extensions: Vec<String>,
}
/// Outcome returned after the file is saved or the user cancels.
pub struct ComposeFileSaveResult {
    /// Whether the user dismissed the selector without saving.
    pub cancelled: bool,
    /// Destination reported by the host; null on cancellation.
    pub path: JsOptional<String>,
}
/// Discoverable navigation target exposed to a Compose DSL screen.
pub struct ComposeRouteInfo {
    /// Stable route identifier accepted by `navigate`.
    pub routeId: String,
    /// Runtime responsible for rendering the destination.
    pub runtime: String,
    /// Human-readable destination title when available.
    pub title: JsOptional<String>,
    /// Package that owns the destination.
    pub ownerPackageName: JsOptional<String>,
    /// Tool-package UI module rendered by the destination.
    pub toolPkgUiModuleId: JsOptional<String>,
}
/// Resolved colors and brightness supplied by the current UI host.
pub struct ComposeThemeSnapshot {
    /// Effective host brightness, either light or dark.
    pub brightness: String,
    /// Resolved Material color roles encoded as CSS RRGGBBAA hex strings.
    pub colors: BTreeMap<String, String>,
}
/// Completion returned by a theme change listener.
pub enum ComposeThemeListenerOutput {
    /// Completes a synchronous theme update.
    Variant1(()),
    /// Completes an asynchronous theme update.
    Variant2(JsFuture<()>),
}
/// Host theme service independent of any WebView or rendering framework.
pub struct ComposeTheme;
/// Public theme operations scoped to the current UI execution context.
pub trait ComposeThemeMethods: Send + Sync {
    /// Returns the current resolved theme; throws when no UI host supplied a theme.
    fn getCurrent(&self) -> ComposeThemeSnapshot;
    /// Observes later theme changes and returns an unsubscribe function.
    fn subscribe(
        &self,
        listener: Arc<dyn Fn(ComposeThemeSnapshot) -> ComposeThemeListenerOutput + Send + Sync>,
    ) -> Arc<dyn Fn() -> () + Send + Sync>;
}
/// Theme, modifier builder, and component factories supplied to a screen renderer.
pub struct ComposeDslContext {
    /// Reads and observes the resolved theme of the current plugin UI host.
    pub Theme: ComposeTheme,
    /// Active Material theme values resolved by the host.
    pub MaterialTheme: ComposeMaterialTheme,
    /// Empty modifier chain from which node modifiers are built.
    pub Modifier: ComposeModifierProxy,
    /// Core, Material 3, and host-registered component factories.
    pub UI: ComposeDslContextUIIntersection,
}
/// Stateful rendering and host-service operations available to Compose screens.
pub trait ComposeDslContextMethods: Send + Sync {
    /// Builds the requested range using stable item keys and a fixed main-axis extent.
    fn lazyItems(
        &self,
        options: ComposeLazyItemOptions,
        itemBuilder: Arc<dyn Fn(u32) -> ComposeNode + Send + Sync>,
    ) -> ComposeLazyItems;
    /// Retains a keyed value across renders and returns a setter that schedules updates.
    fn useState<T>(&self, key: String, initialValue: T) -> (T, Arc<dyn Fn(T) -> () + Send + Sync>);
    /// Retains a keyed mutable value and returns a callback for replacing it.
    fn useMutable<T>(
        &self,
        key: String,
        initialValue: T,
    ) -> (T, Arc<dyn Fn(T) -> () + Send + Sync>);
    /// Returns a keyed stable reference whose current value survives rerenders.
    fn useRef<T>(&self, key: String, initialValue: T) -> ComposeDslContextMethodsUseRefReturn<T>;
    /// Reuses a keyed computed value until its dependency list changes.
    fn useMemo<T>(
        &self,
        key: String,
        factory: Arc<dyn Fn() -> T + Send + Sync>,
        deps: Option<Vec<serde_json::Value>>,
    ) -> T;
    /// Runs composition-owned work and cleans it up on dependency change or disposal.
    fn useEffect(&self, key: String, setup: Arc<dyn Fn() -> Arc<dyn Fn() + Send + Sync> + Send + Sync>, dependencies: Vec<super::JsAny>);
    /// Measures text using host font metrics and the supplied layout constraints.
    fn measureText(&self, request: ComposeTextMeasureRequest) -> ComposeTextMeasureResult;
    /// Invokes a resolved tool by name and asynchronously decodes its result.
    fn callTool<T>(
        &self,
        toolName: String,
        params: Option<BTreeMap<String, serde_json::Value>>,
    ) -> JsFuture<T>;
    /// Reads one runtime environment value by key.
    fn getEnv(&self, key: String) -> Option<String>;
    /// Writes one runtime environment value for subsequent screen operations.
    ///@since ToolPkg API 2.0.1 returns a Promise.
    fn setEnv(&self, key: String, value: String) -> ComposeDslContextMethodsSetEnvReturn;
    /// Requests navigation using optional destination arguments; workspace routes open in the side workspace.
    /// Workspace args may include workspaceTabId to open/focus a distinct instance within this plugin route,
    /// and workspaceTabTitle to name its tab. Repeated navigation with the same ID reuses either workspace pane.
    /// These reserved fields are removed from the screen's input; omitting the ID reuses one tab per route.
    /// May be called from callbacks and composition-owned effects without returning a navigation object.
    ///@since ToolPkg API 2.0.1 returns a Promise.
    fn navigate(
        &self,
        route: String,
        args: Option<BTreeMap<String, serde_json::Value>>,
    ) -> ComposeDslContextMethodsNavigateReturn;
    /// Presents a short host toast message.
    ///@since ToolPkg API 2.0.1 returns a Promise.
    fn showToast(&self, message: String) -> ComposeDslContextMethodsShowToastReturn;
    /// Forwards a screen error to host diagnostics and user-facing handling.
    fn reportError(&self, error: serde_json::Value) -> ComposeDslContextMethodsReportErrorReturn;
    /// Creates or retrieves the keyed imperative controller for a WebView node.
    fn createWebViewController(&self, key: String) -> ComposeWebViewController;
    /// Opens the host file picker and resolves selected file metadata.
    fn openFilePicker(
        &self,
        options: Option<ComposeFilePickerOptions>,
    ) -> JsFuture<ComposeFilePickerResult>;
    /// Saves text or binary bytes to a user-selected destination through the host file selector.
    fn saveFile(&self, options: ComposeFileSaveOptions) -> JsFuture<ComposeFileSaveResult>;
    /// Returns the registered runtime-module specification decoded as the requested type.
    fn getModuleSpec<TSpec>(&self) -> TSpec;
    /// Returns the package name that owns the current Compose DSL module.
    fn getCurrentPackageName(&self) -> Option<String>;
    /// Returns the identifier of the active tool package.
    fn getCurrentToolPkgId(&self) -> Option<String>;
    /// Returns the identifier of the UI module currently being rendered.
    fn getCurrentUiModuleId(&self) -> Option<String>;
    /// Interpolates named scalar values into placeholders in a message template.
    fn formatTemplate(&self, template: String, values: ComposeTemplateValues) -> String;
    /// Writes a batch of runtime environment entries.
    ///@since ToolPkg API 2.0.1 returns a Promise.
    fn setEnvs(&self, values: BTreeMap<String, String>) -> ComposeDslContextMethodsSetEnvsReturn;
    /// Lists navigation targets currently available to the screen.
    fn listRoutes(&self) -> Vec<ComposeRouteInfo>;
    /// Lists routes owned directly by the host rather than plugin packages.
    fn getHostRoutes(&self) -> Vec<ComposeRouteInfo>;
    /// Calls a tool by resolved name using package-tool compatible parameters.
    fn toolCall_overload_1<T>(
        &self,
        toolName: String,
        toolParams: Option<BTreeMap<String, serde_json::Value>>,
    ) -> JsFuture<T>;
    /// Calls a tool selected by explicit category and name.
    fn toolCall_overload_2<T>(
        &self,
        toolType: String,
        toolName: String,
        toolParams: Option<BTreeMap<String, serde_json::Value>>,
    ) -> JsFuture<T>;
    /// Calls a tool using an object-form request.
    fn toolCall_overload_3<T>(&self, config: ComposeToolCallConfig) -> JsFuture<T>;
    /// Reports whether the named package is already imported into this runtime.
    fn isPackageImported(
        &self,
        packageName: String,
    ) -> ComposeDslContextMethodsIsPackageImportedReturn;
    /// Imports a package and returns the resulting package identifier.
    fn importPackage(&self, packageName: String) -> ComposeDslContextMethodsImportPackageReturn;
    /// Removes an imported package and returns the removed identifier.
    fn removePackage(&self, packageName: String) -> ComposeDslContextMethodsRemovePackageReturn;
    /// Selects an imported package for subsequent resolution and returns its identifier.
    fn usePackage(&self, packageName: String) -> ComposeDslContextMethodsUsePackageReturn;
    /// Lists package names imported into the current runtime.
    fn listImportedPackages(&self) -> ComposeDslContextMethodsListImportedPackagesReturn;
    /// Resolves a package-scoped public tool name to its callable runtime name.
    fn resolveToolName(
        &self,
        request: ComposeResolveToolNameRequest,
    ) -> ComposeDslContextMethodsResolveToolNameReturn;
    /// Constructs a raw Compose node for a component name, props, and children.
    fn h<TProps>(
        &self,
        r#type: String,
        props: Option<TProps>,
        children: Option<ComposeChildren>,
    ) -> ComposeNode;
}
/// Screen renderer that receives a host context and produces a root node tree.
pub type ComposeDslScreen = Arc<dyn Fn(ComposeDslContext) -> ComposeDslScreenOutput + Send + Sync>;
/// Defines numeric unit accessors installed on the JavaScript `Number` interface.
#[js_declaration(scope = "global", name = "Number")]
pub struct ComposeNumberExtensions {
    /// Converts the number to a pixel unit value.
    pub px: ComposeUnitValue,
    /// Converts the number to a density-independent pixel unit value.
    pub dp: ComposeUnitValue,
    /// Converts the number to a fractional unit value.
    pub fraction: ComposeUnitValue,
}
