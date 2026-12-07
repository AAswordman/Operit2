# ACP agent frontend (`operit2 acp`)

`operit2 acp` turns the CLI into an [ACP](https://agentclientprotocol.com) (Agent Client Protocol v1) agent that speaks line-delimited JSON-RPC over stdio, so ACP clients such as editors can drive Operit chats. The protocol types and transport come from the official [`agent-client-protocol`](https://crates.io/crates/agent-client-protocol) crate; see `apps/cli/src/acp.rs` for the implementation.

## Process model

ACP is a frontend like the TUI: the process attaches to the identity gateway's Core (starting the gateway quietly when needed) and never owns storage or pairing state itself. stdout belongs to the ACP transport, so nothing else may print there — gateway startup uses the quiet path, and diagnostics go to stderr or the app log.

## Protocol mapping

| ACP surface | Operit behavior |
| --- | --- |
| `initialize` | Advertises `loadSession`, `image` prompt support; no auth methods |
| `session/new` | Creates a chat via `chat new`; the chat id is the ACP session id |
| `session/load` | Replays the chat transcript as `user_message_chunk` / `agent_message_chunk` / tool call updates |
| `session/prompt` | Runs `chat send --json` on the command stream and projects snapshots into session updates |
| `session/cancel` | Calls `cancelMessage` for the chat; the pending prompt settles with `stopReason: cancelled` |
| `session/set_mode` | Switches the node approval policy via the `approval` command |
| `session/set_config_option` (`model`) | Pins or unpins the chat's model binding; the selector lists every configured provider model plus a `default` entry that follows the node default, matching the TUI picker |
| `session/request_permission` | Bridges chat-scoped tool approvals to the client (allow once / allow for chat / reject) |
| Stop reasons | `committed: completed` → `end_turn`, `committed: cancelled` → `cancelled`, turn failures → JSON-RPC error |

Streaming is append-only: the command stream delivers latest-state `ChatSnapshot`s per message, and the projector diffs consecutive snapshots — identical part prefixes become appended text chunks, tool parts become tool calls keyed by their part id, and a rollback surfaces as a full replacement chunk.

Prompt turns run in connection tasks, not inside the dispatch handler, and the turn's response is sent only when it settles. A model switch (`session/set_config_option`), a mode change, or a cancellation therefore takes effect immediately even mid-turn; wedging those behind a long prompt would make clients time out (30 s is a common client deadline) while the turn was still legitimately running.

Approval policy maps to ACP session modes: `read-only`, `workspace-write`, and `full`. The policy is node-global (one `ToolPermissionSystem` per runtime), so every session advertises the same three modes and the current node policy.

## Known boundaries

- The session `cwd` and client-provided MCP servers are accepted but not applied; chat workspaces stay node-managed (see `docs/cli-workspaces.md` for the manual workflow).
- `fs/*` and `terminal/*` client callbacks are not advertised because Operit tools already run with node-side hosts.
- Approval dialogs must be answered within the gateway's chat permission requester window (60 s), after which the tool call fails on the core side.
- A second `session/prompt` on a session with a prompt in flight is rejected until the first turn settles.
- Only the stable model surface is implemented: `session/set_config_option` with the `model` selector. The removed unstable `session/set_model` method is deliberately not answered (`-32601`); clients still using it are out of spec.
- Prompt streaming is exercised end-to-end by `apps/cli/src/acp.rs` unit tests at the projector level; live model output needs a configured provider.
- Pinning the same model as the node default folds back to the `default` entry (inheritance), matching the core binding semantics.
