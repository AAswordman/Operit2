# Workspace device sessions

Workspace terminals and browser pages belong to the device that executes them.
The plus button creates the local device's default terminal or a local browser
page. The adjacent dropdown reads device-space topology, groups sessions by
online device, and supports attaching, creating and closing sessions on that
device. Each device's query has its own loading and error state.

Artifacts retain `nodeId`, device name and platform. Session identity includes
both the node and the host session ID. The tab title shows the device name and
its tooltip shows the platform. Moving a tab between workspace panes retains
the same execution owner. Browser new-page actions inside an owned artifact
retain that owner; the overview's new-page action creates locally.

## Routing

The existing service methods declare their target with the shared annotation:

```rust
#[operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
```

Flutter uses the generated service clients with `targetNodeId`. The annotation
catalog resolves that argument and dispatches through the existing Space route
and PeerLink machinery. Calls, event watches and reverse-stream input use the
same target resolution and permission checks. `None` means local execution.

Event sources additionally declare `stream` to generate the existing Link event
adapter. They have no current-value snapshot. Generated dispatch creates the
declaring service with its `getInstance` factory and the runtime HostManager
context. Owned browser futures release the shared chat runtime lock before
awaiting host work or consuming an interaction stream.

PTY output retains the existing binary payload. Remote browser views request
the existing encoded compositor transport, and input reaches the browser owner
through its existing reverse stream. Session commands and transport envelopes
retain their existing representation. The route signature additions are recorded
in the repository's peer compatibility ledger.

## Execution directories and failures

Local terminals start in the current conversation's file directory. Terminals
created on another device start at that device's `/operitapp/workspaces` VFS
root. Existing terminals keep their owner's working directory.

Routing failures appear for the selected device. Device ownership stays fixed
for the artifact's lifetime; an unavailable device does not cause its session
operations to execute on another host.
