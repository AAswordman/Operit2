import { readSdkScript } from "../../../../../tools/runtime/compose_scripts.mjs";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import path from "node:path";
import test from "node:test";
import vm from "node:vm";
import { fileURLToPath } from "node:url";

const root = fileURLToPath(new URL("../../../../../", import.meta.url));
const sdk = "core/crates/plugin/sdk/src/";
const bridgePath = "core/crates/runtime/application/src/plugins/toolpkg/ToolPkgChatLifecycleHookBridge.rs";

/** Reads one exact current implementation path without inventing a successful host capability or production source. */
function source(relative) { return readFileSync(path.join(root, relative), "utf8"); }

/** Loads the existing Rust-owned registration JavaScript, not an emulated hook registration implementation. */
function embedded(file, name) {
  return readSdkScript(file, name);
}

/** Creates only an authenticated registration realm; no business provider, chat store or native runtime is implemented. */
function registry(owner) {
  const context = vm.createContext({
    __operitCurrentCallId: "lifecycle-register:" + owner,
    /** Supplies the actual registration bootstrap with package identity and API version metadata. */
    __operitGetCallState(callId) {
      assert.equal(callId, "lifecycle-register:" + owner);
      return { params: { toolPkgId: owner, __operit_toolpkg_api_version: "2.0.0" } };
    },
  });
  vm.runInContext("globalThis.__operitExpose = function(name, value) {globalThis[name] = value;};", context);
  vm.runInContext(embedded("ToolPkgApiRuntimeScript.rs", "buildToolPkgApiRuntimeScript"), context);
  vm.runInContext(embedded("ToolPkgRegistrationBridge.rs", "buildToolPkgRegistrationBridgeScript").replace("__OPERIT_TOOLPKG_REGISTRATION_ONLY__", "true"), context);
  return {
    /** Evaluates only explicitly supplied SDK registration input in its actual JavaScript realm. */
    evaluate(script) { return vm.runInContext(script, context); },
    /** Reads the actual serialized lifecycle capture produced by the SDK, never a fabricated registration result. */
    hooks() { return JSON.parse(vm.runInContext("JSON.stringify(__operitToolPkgRegistrationCapture.chatLifecycleHooks.map(JSON.parse))", context)); },
  };
}

/** Restricts static bridge routing assertions to exact existing function blocks rather than the retained reference repository. */
function rustFunction(text, name) {
  const pattern = new RegExp("\\b(?:pub\\s+)?(?:async\\s+)?fn\\s+" + name + "\\s*\\(");
  const start = text.search(pattern); assert.notEqual(start, -1, "Missing real Rust function: " + name);
  const opening = text.indexOf("{", start); let depth = 1, end = opening + 1;
  const stripped = text.replace(/"(?:\\.|[^"\\])*"|\/\/[^\r\n]*|\/\*[\s\S]*?\*\//g,
    /** Preserves offsets without counting braces inside error messages or comments as executable blocks. */
    token => token.replace(/[^\r\n]/g, " "),
  );
  for (; end < stripped.length && depth !== 0; end += 1) {
    if (stripped[end] === "{") depth += 1;
    if (stripped[end] === "}") depth -= 1;
  }
  assert.equal(depth, 0, "Unbalanced Rust source function: " + name);
  return text.slice(start, end);
}

/** Proves formal arbitrary-package registration resolves real main exports and captures at most one initializer per owner. */
test("real lifecycle registration captures exported handlers for two arbitrary package owners", () => {
  for (const owner of ["com.example.alpha", "org.example.beta"]) {
    const actual = registry(owner);
    actual.evaluate("function beforeCreate(event) { return {extension:{opaque:event.eventPayload.chat.id}}; }; globalThis.__operitGetActiveModuleExports=function(){return {beforeCreate:beforeCreate};}; ToolPkg.registerChatLifecycleHook({id:'creation',function:beforeCreate});");
    assert.deepEqual(actual.hooks(), [{ id: "creation", function: "beforeCreate" }]);
  }
});

/** Preserves the existing durable module-handler serialization and exercises its real generated require wrapper. */
test("real lifecycle registration serializes module-backed exports and missing exports explicitly fail", () => {
  const actual = registry("org.example.module");
  actual.evaluate("function moduleHook(event){}; moduleHook.__operit_toolpkg_module_path='hooks/creation.js'; moduleHook.__operit_toolpkg_export_name='initialize'; globalThis.__operitGetActiveModuleExports=function(){return {__operit_toolpkg_module_path:'main.js'};}; ToolPkg.registerChatLifecycleHook({id:'creation',function:moduleHook});");
  const hooks = actual.hooks(); assert.equal(hooks.length, 1); assert.equal(hooks[0].id, "creation");
  assert.match(hooks[0].function, /^__operit_module_ref_hook_creation_[0-9]+$/);
  assert.equal(typeof hooks[0].function_source, "string");
  let received;
  const handler = vm.runInNewContext(readSdkScript("ModuleExports.js") + "\n(" + hooks[0].function_source + ")", {
    /** Supplies only the exact exported module function input for testing the real SDK-generated durable wrapper. */
    require(module) {
      assert.equal(module, "./hooks/creation.js");
      return {
        /** Captures the wrapper's exact forwarded input without initializing a native chat or returning extension business. */
        initialize(event) { received = event; return event; },
      };
    },
  });
  const event = { eventName: "before_create", eventPayload: { chat: { id: "allocated-draft" } } };
  assert.equal(handler(event), event); assert.equal(received, event);
  const missing = vm.runInNewContext(readSdkScript("ModuleExports.js") + "\n(" + hooks[0].function_source + ")", {
    /** Tests a genuinely absent declared export rather than supplying a successful fallback function. */
    require(module) { assert.equal(module, "./hooks/creation.js"); return {}; },
  });
  assert.throws(
    /** Requires execution of the actual module wrapper to reject an absent export. */
    () => missing(event),
    /ToolPkg module export is not a function: initialize/,
  );
});

/** Requires actual durable functions and valid ids without partially capturing invalid registrations. */
test("real lifecycle registration rejects undeclared functions blank ids and missing authenticated owners", () => {
  const actual = registry("org.example.invalid");
  for (const expression of ["undefined", "null", "{}", "{id:''}", "{id:'creation',function:'beforeCreate'}", "{id:'creation',function:function(){}}"] ) {
    assert.throws(
      /** Sends explicit malformed SDK input to the current production registration bridge. */
      () => actual.evaluate(`ToolPkg.registerChatLifecycleHook(${expression});`),
      /registerChatLifecycleHook/,
    );
    assert.deepEqual(actual.hooks(), []);
  }
  assert.throws(
    /** An empty metadata owner must not become an unowned namespace registration. */
    () => registry("").evaluate("ToolPkg.registerChatLifecycleHook({id:'creation',function:function(){}});"),
    /registerChatLifecycleHook owner is unavailable/,
  );
});

/** Rejects owner duplication through the sole namespaced registration entry point. */
test("real lifecycle registration rejects the second same-owner handler", () => {
    const actual = registry("org.example.single");
    actual.evaluate("function beforeCreate() {return {extension:null};}; globalThis.__operitGetActiveModuleExports=function(){return {beforeCreate:beforeCreate};}; ToolPkg.registerChatLifecycleHook({id:'first',function:beforeCreate});");
    assert.throws(
      /** A second valid exported handler with another id is still a duplicate owner and must not be captured. */
      () => actual.evaluate("ToolPkg.registerChatLifecycleHook({id:'second',function:beforeCreate});"),
      /** Requires the precise owner-level registration error. */
      error => error.message === "Duplicate chat lifecycle hook owner: org.example.single",
    );
    assert.deepEqual(actual.hooks(), [{ id: "first", function: "beforeCreate" }]);
});

/** Statically checks all real Rust capture/parser/runtime fields; this is not Rust execution or generated-artifact completion. */
test("lifecycle Rust registration pipeline preserves capture and runtime handlers with duplicate owner validation", () => {
  const capture = source(sdk + "javascript.rs"), parser = source(sdk + "toolpkg/ToolPkgParser.rs"), main = source(sdk + "toolpkg/ToolPkgMainRegistrationScriptParser.rs");
  assert.match(capture, /serde\(rename = "chatLifecycleHooks", default\)[\s\S]*?pub chatLifecycleHooks: Vec<String>/);
  assert.match(parser, /pub chatLifecycleHooks: Vec<ToolPkgRegisteredFunctionHook>/);
  assert.match(parser, /pub chatLifecycleHooks: Vec<ToolPkgFunctionHookRuntime>/);
  assert.match(main, /chatLifecycleHooks: parseRegisteredItems\(\s*&captured\.chatLifecycleHooks,\s*TOOLPKG_REGISTRATION_CHAT_LIFECYCLE_HOOK/);
  assert.match(main, /registration\.chatLifecycleHooks\.len\(\) > 1[\s\S]*?return Err\(format!\("Duplicate chat lifecycle hook owner:/);
  assert.match(parser, /mainRegistration\.chatLifecycleHooks\.len\(\) > 1[\s\S]*?return Err\(format!\("Duplicate chat lifecycle hook owner:/);
  assert.match(parser, /let chatLifecycleHooks = validateFunctionHooks\(\s*&mainRegistration\.chatLifecycleHooks,\s*TOOLPKG_REGISTRATION_CHAT_LIFECYCLE_HOOK/);
});

/** Verifies the ready registry is awaited outside locks, preserving the application's explicit replacement semantics on restart. */
test("lifecycle bridge awaits a real ready catalog snapshot and app installs the current runtime explicitly", () => {
  const bridge = source(bridgePath), snapshot = rustFunction(bridge, "snapshot"), register = rustFunction(bridge, "register");
  assert.match(snapshot, /pub async fn snapshot\(\) -> Result<ToolPkgChatLifecycleDispatchContext, String>/);
  assert.match(snapshot, /RuntimePackageManager::readySnapshot\(\s*runtime\.tool_handler\(\)\.getOrCreatePackageManager\(\),?\s*\)\s*\.await\?/);
  assert.match(snapshot, /let runtime = \{[\s\S]*?current\s*\.as_ref\(\)\s*\.cloned\(\)\s*\.ok_or_else[\s\S]*?\};\s*let manager = RuntimePackageManager::readySnapshot/);
  assert.match(register, /\*current = Some\(runtime\)/);
  assert.doesNotMatch(register, /get_or_init|\.set\(/);
  assert.match(bridge, /pub fn packageManager\(&self\) -> &RuntimePackageManager/);
  const app = source("core/crates/runtime/application/src/core/application/OperitApplication.rs");
  assert.equal(app.split("ToolPkgChatLifecycleHookBridge::register(self.toolPkgBridgeRuntime.clone())?").length, 2);
  assert.match(source("core/crates/runtime/application/src/plugins/toolpkg/mod.rs"), /pub mod ToolPkgChatLifecycleHookBridge;/);
});

/** Statically verifies formal event routing and hard failure propagation, never using a fake successful dispatcher as acceptance. */
test("lifecycle dispatch strictly awaits the own handler and validates draft before the no-participant result", () => {
  const bridge = source(bridgePath), dispatch = rustFunction(bridge, "dispatchBeforeCreate");
  assert.ok(dispatch.indexOf("validateCreationDraft(draft)?") < dispatch.indexOf("context.hooks.is_empty()"));
  assert.match(dispatch, /ToolPkgPreHookTimeout::runHook\(\s*Some\(&budget\),[\s\S]*?&context\.manager,[\s\S]*?TOOLPKG_EVENT_CHAT_LIFECYCLE,\s*CHAT_LIFECYCLE_BEFORE_CREATE,[\s\S]*?\)\s*\.await\?/);
  const timeout = source("core/crates/runtime/application/src/plugins/toolpkg/ToolPkgPreHookTimeout.rs");
  assert.match(rustFunction(timeout, "runHook"), /remainingForHook\([\s\S]*?\?;[\s\S]*?runToolPkgMainHookWithTimeoutMillis\([\s\S]*?\.await\?;[\s\S]*?if budget\.hasExpired\(\)[\s\S]*?return Err/);
  assert.match(rustFunction(timeout, "remainingForHook"), /remainingTimeoutMillis\(\)\s*\.ok_or_else/);
  assert.match(dispatch, /parseCreationResult\(raw\)[\s\S]*?\.map_err[\s\S]*?\?/);
  assert.match(dispatch, /extensions\s*\.insert\(hook\.containerPackageName\.clone\(\), Value::Object\(value\)\)/);
  assert.doesNotMatch(dispatch, /decodeToolPkgHookResult|unwrap_or_default|get_or_init|ChatServiceCore|persist|saveChat|continue;/);
  assert.match(source(sdk + "toolpkg/ToolPkgCommonPluginConstants.rs"), /TOOLPKG_EVENT_CHAT_LIFECYCLE: &str = "toolpkg_chat_lifecycle"/);
});

/** Checks owner isolation and exact result validation in real Rust sources without claiming their unit tests were executed. */
test("lifecycle source namespace and strict result decoder expose no sibling map or owner override", () => {
  const bridge = source(bridgePath), payload = rustFunction(bridge, "creationPayload"), result = rustFunction(bridge, "parseCreationResult");
  assert.match(payload, /sourceExtensions\.get\(owner\)/);
  assert.match(payload, /Some\(Value::Object\(value\)\) => Some\(value\.clone\(\)\)/);
  assert.doesNotMatch(payload, /sourceExtensions\.clone\(\)|"sourceExtensions"\s*:|\.iter\(\)/);
  assert.match(payload, /"sourceExtension": sourceExtension/);
  assert.match(result, /raw\.ok_or_else/);
  assert.match(result, /let Value::Object\(mut result\) = parsed else[\s\S]*?return Err/);
  assert.match(result, /result\.len\(\) != 1[\s\S]*?return Err/);
  assert.match(result, /result\s*\.remove\("extension"\)\s*\.ok_or_else/);
  assert.match(result, /Value::Object\(value\) => Ok\(Some\(value\)\)/);
  assert.match(result, /Value::Null => Ok\(None\)/);
  assert.match(result, /_ => Err/);
});

/** Checks destructive entry-point ordering against current Core sources; native execution remains outside this Node check. */
test("rollback and edit-resend await lifecycle and native cancellation before workspace or history mutation", () => {
  const core = source("core/crates/runtime/application/src/services/ChatServiceCore.rs");
  const prepare = rustFunction(core, "captureHistoryTruncate");
  assert.match(prepare, /Future<Output = Result<ChatMessage, String>> \+ 'static/);
  assert.match(prepare, /dispatchBeforeHistoryTruncate\(&chatId, messageTimestamp\)\.await\?/);
  assert.match(prepare, /cancelMessageForDestructiveMutation\(chatId\.clone\(\)\)\.await\?/);
  assert.ok(prepare.indexOf("dispatchBeforeHistoryTruncate") < prepare.indexOf("cancelMessageForDestructiveMutation"));
  assert.ok(prepare.indexOf("cancelMessageForDestructiveMutation") < prepare.indexOf(".restoreWorkspaceForMessage("));
  assert.ok(prepare.indexOf(".restoreWorkspaceForMessage(") < prepare.indexOf(".truncateChatHistoryForChat("));
  for (const name of ["rollbackToMessage", "rewindAndResendMessage"]) {
    const body = rustFunction(core, name);
    assert.match(body, /Future<Output = Result<(?:Option<String>|bool), String>> \+ 'static/);
    assert.ok(body.indexOf("captureHistoryTruncate") < body.indexOf("async move"));
    assert.match(body, /pending\.await/);
    assert.doesNotMatch(body, /AppLogger::e|Err\(error\) =>/);
    if (name === "rewindAndResendMessage") assert.ok(body.indexOf("starter.start(") > body.indexOf("pending.await?"));
  }
  assert.match(prepare, /loadChatMessageVariant\(&chatId, messageTimestamp, 0\)/);
  assert.doesNotMatch(prepare, /chatMessagesSnapshotForChat/);
  const workspace = rustFunction(core, "resolveWorkspaceRewindTarget");
  assert.match(workspace, /loadChatMessageVariant\(&chatId, messageTimestamp, 0\)/);
  assert.match(workspace, /loadChatHistory\(chatId\.clone\(\)\)/);
  assert.doesNotMatch(workspace, /chatMessagesSnapshotForChat|chatHistoriesFlow/);
  const cli = rustFunction(source("core/crates/command/core/src/commands/chat.rs"), "rollback_chat");
  assert.match(cli, /let \(chatId, pending\) = \{[\s\S]*?lock\(\)\.await[\s\S]*?rollbackToMessage\([\s\S]*?\(chatId, pending\)\s*\};\s*let rolledBack = pending\.await\?/);
  const dispatch = rustFunction(source(bridgePath), "dispatchBeforeHistoryTruncate");
  assert.match(dispatch, /Self::snapshot\(\)\.await\?/);
  assert.match(dispatch, /CHAT_LIFECYCLE_BEFORE_HISTORY_TRUNCATE[\s\S]*?firstDeletedMessageTimestamp[\s\S]*?\.await\?/);
  assert.match(dispatch, /parseCreationResult\(raw\)\?\.is_some\(\)/);
  const processing = source("core/crates/runtime/application/src/services/core/MessageProcessingDelegate.rs");
  const cancel = rustFunction(processing, "cancelMessageForDestructiveMutation");
  assert.match(cancel, /false, None, move \|result\|/);
  assert.match(cancel, /completeCancelledTurnReceipt\(&chatId, None\)/);
  assert.match(cancel, /failTurnReceipt\(&chatId, error\.clone\(\)\)/);
});
