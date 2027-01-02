# Device tools (ToolPkg API v2)

`Tools.device(nodeId)` selects the device that executes a tool. The namespaces
listed in [`DeviceTools`](../types/v201/index.d.ts) retain the overloads and
return types of local `Tools`. In v201 these include `Files`, `Net`, `System`,
`UI`, `SoftwareSettings` and `Chat`. The device view also exposes
`Edge.execute(interfaceInfo, args?)` and `Io.execute(interfaceInfo, args?)` for
firmware actions; the global `Tools.Edge` and `Tools.Io` APIs have been removed.
The interface requires `manifest.api_version` in the v2 family. It is absent from
the v1 declarations, and v1 execution contexts reject it before submitting work.

```ts
const desktop = Tools.device(desktopNodeId);
const file = await desktop.Files.read('/operitapp/data/example.txt');
const sameFile = await desktop.Files.read({ path: '/operitapp/data/example.txt' });

// Local calls retain their existing behavior.
const localFile = await Tools.Files.read('/operitapp/data/example.txt');
```

The selected Core executes its own registered tool with its own filesystem,
terminal, installed plugins and host capabilities. File paths and session IDs
belong to that device. The calling device does not need to install a plugin whose
tool is executed remotely; the selected device must have that plugin available
and enabled. Explicit selection of the local node ID uses the same device-tool
entrypoint and permission checks.

The node must belong to the current device Space and be reachable through the
existing paired Link routes, including multi-hop routes through relay nodes.
Both the authenticated caller node and the selected Core require the `runtime.execute` capability. The receiver exposes public tools
only and retains parameter validation, permission preflight and lifecycle hooks.
The caller's interception hooks also run before an execution is submitted.
Internal tools, ToolPkg IPC handlers and prerequisite public APIs are not exported
as device tools. Edge firmware does not provide the generic Core tool service;
its declared hardware actions use `Tools.device(nodeId).Edge` and
`Tools.device(nodeId).Io`.

## Calling the same Space plugin on another device

A Space-installed ToolPkg can call its own async methods on a specific device.
Define the class in the plugin main script on each device. `target` is the
zero-based index of the argument containing the full node ID from `list_core_nodes`.

```ts
class DeviceInfo {
  /** Reports the language of the selected device. */
  @ToolPkg.route({ target: 0 })
  static async language(_nodeId: string) {
    return getLang();
  }
}

const locale = await DeviceInfo.language(nodeId);
```

The call runs in the selected device's enabled main runtime under the authenticated
package identity. The target needs `runtime.execute`. Arguments and results must
be JSON-serializable. A failed device call rejects the promise. The method is
private to the plugin and does not appear in the public tool catalog.

Use `@ToolPkg.route({ binding: 0 })` when the argument identifies an existing
Binding, such as a chat ID. Binding routes also support async generators and
async input streams. Specify exactly one of `binding` and `target`.

## Plugin tools and discovery

```ts
const desktop = Tools.device(desktopNodeId);
const catalog = await desktop.catalog(); // { tools: [...] }, including parameter schemas
const result = await desktop.call('package_name:tool_name', { text: 'hello' });
```

Qualified plugin names remain `package_name:tool_name`. Device selection is
transport metadata and never becomes a tool parameter. Missing or disabled tools,
permission denials, unsupported hosts and disconnected devices reject the Promise
with the reported error. A remote failure does not run the tool locally.
Structured results, literal strings containing JSON, and binary results keep the
existing plugin bridge representation.

## Deadlines and cancellation

```ts
const desktop = Tools.device(desktopNodeId, { timeoutMs: 30_000 });
const pending = desktop.Files.read('/operitapp/data/large.txt');

// Cancels pending calls from this device view. Other views are unaffected,
// and the view can be used for new calls after cancellation.
desktop.cancel();
await pending; // rejects when cancelled
```

An optional `signal` accepts an AbortSignal-compatible object when one is available
in the embedding environment. `cancel()` works without browser globals.
The default deadline is 120,000 ms; `timeoutMs` must be an integer from 1 through
86,400,000. It covers opening the route, receiver permission checks and execution.
For Core tools, cancellation and timeout close the execution's Link watch; the
receiver drops its pending future and returns the executor to its registry.
Hardware calls use the same deadline and cancellation options. Once a firmware
action has been submitted, Core drains its Link acknowledgment even if the caller
stops waiting; cancellation does not stop that action. A completed side effect
cannot be undone by cancelling, and underlying synchronous host work may finish
before cancellation can be observed. Calls are not automatically resubmitted
following an execution error or missing final result.

## UI automation with v201

Use `Tools.UI` locally or `Tools.device(nodeId).UI` on the executing device. The following example assumes a package under `plugins/packages/buildin/<package>/src` and a window ID from `ui.listWindows()`.

```ts
import type { UI } from "../../../../types/v201/ui"

async function save(nodeId: string, windowId: string) {
  const ui = Tools.device(nodeId).UI
  const caps = await ui.capabilities()
  if (!caps.input || !caps.windowTargeting) return
  try {
    await ui.clickElement({ window_id: windowId, text: "Save" })
    return await ui.getPageInfo(windowId)
  } catch (error) {
    const failure = error as Partial<UI.Failure>
    if (failure?.code === "UI_WINDOW_UNAVAILABLE") return await ui.listWindows()
    throw error
  }
}
```

`UI.Capabilities` reports registered support. Check `windows`, `input`, `windowTargeting`, `listApps`, `launchApp` and `supportedKeys`. Permissions and the current window can further limit them. `screenshot` is `display`, `application`, `userSelected` or `none`. `ui.screenshot(windowId)` returns a VFS path. Only pass a window ID when window targeting is available.

Pass the same ID to every operation. `getPageInfo(id)` can update the current selection. Omitting the ID uses the current selection. `focusWindow(id)` selects a window without guaranteeing foreground or text focus. Use `ui.tap(x, y, id)`, `ui.setText(text, undefined, id)`, `ui.scroll("down", undefined, undefined, id)` and `ui.swipe(x1, y1, x2, y2, duration, id)` for explicit input. An acknowledgement with `effectVerified: false` requires checking the resulting page. Retry only a failed read when `retryable` is true. Never repeat an input because its subsequent verification failed.

Direct SDK failures expose `code`, `message` and `retryable` on the exception. Branch on `UI.ErrorCode`. Refresh the window list for `UI_WINDOW_UNAVAILABLE`, request the necessary permission for `UI_PERMISSION_DENIED`, and locate an editable field for `UI_INPUT_TARGET`. Preserve unknown errors. Transport failures can occur before the UI tool runs.

For AI calls to `Automatic_ui_base`, an immediate single result without progress is returned directly. When the host returns an execution receipt, wait on the same `execution_id` while `status` is `running`. Read the business value from `result` on completion. A successful wait can carry `status: "failed"`. Check `code`, `message` and `retryable` on the business failure. Argument conversion, authorization and execution failures before the plugin runs can have only a host error. A partial double tap can report `acknowledged: 1`. Inspect progress before resuming remaining work after `UI_PAUSED` or `UI_STOPPED`.
