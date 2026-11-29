# Chat cancellation and provider locks

Cancellation must not wait for a provider request before it can interrupt that
request. The existing per-send cancellation token now covers runtime preparation
and the complete response worker, including provider lock acquisition, rate and
concurrency waits, plugin calls, tool rounds, and response collection. Cancelling
either the send or its execution drops the pending worker future. Its provider
guard is released before `cancelAllStreaming` acquires that provider to stop
background transport work and settle token usage.

The main, floating, and detached chat cancellation entry points capture owned
futures. They reserve the current generation synchronously under the existing
runtime mutex, then release the chat Holder before awaiting provider cancellation,
usage settlement, and partial-response persistence. Native plugin cancellation
uses the same capture-and-await sequence and retains its execution identity check.
Partial-response persistence and receipt delivery run synchronously inside the
reserved cancellation before its execution lease and busy state are released.
Repeated cancellation cannot settle the receipt early, and a removed or replaced
runtime cannot receive an old cancellation's partial response.

Token settlement caches the captured counters once per physical request, including
when completion races cancellation. Cumulative token updates and detailed usage
records are telemetry: each write is attempted independently, and a write failure
logs a warning with the provider/model and storage error. It cannot fail a completed
reply, replace a provider error, or fail cancellation. Repeated settlement returns
the captured counters without repeating writes or counting the request twice;
failed telemetry writes are not retried implicitly.

Cancellation and periodic streaming persistence parse partial-response snapshots
without requiring tool names, parameter names, result status, or call IDs. A
closing tag does not make those attributes mandatory in a partial snapshot.
Tool-call parts retain the original received markup, including unnamed or
unfinished parameters, and expose only the attributes that have arrived. Result
parts retain available metadata and content. This snapshot policy is selected
before parsing; completed provider output still uses its existing validation.

Request concurrency uses asynchronous semaphore guards. Waiting does not block a
Host scheduler thread; dropping a waiting or executing request cannot leak a
permit. The guard covers the existing `send_message` admission interval. This
change does not redefine that interval as the lifetime of the returned stream.

Manual compaction uses the same owned-operation contract as cancellation. Its
entry point reserves only the target conversation and captures the existing
coordinator and service. Generated local and Space dispatch release Holder before
configuration resolution or summary completion is awaited. The existing summary
task still owns generation, persistence, progress and cleanup; a long conversation
or a slow model cannot retain Holder and block chat or model reads.

Plugin-provider streaming and final usage share one update function. It acquires
the usage mutex once, merges partial counters, then unlocks before text or error
callbacks. An `if let` condition must never acquire the same mutex again in its
body.

Regression coverage lives in the provider cancellation tests, request semaphore
tests, plugin-provider usage tests, and the native chat lifecycle fixture. It covers cancellation while waiting for a
provider, dropping an in-flight request with a provider guard and permit, returning
permits after dropping waiters, partial streaming usage updates, duplicate
cancellation, and releasing execution ownership after successful or failed
cancellation settlement.

The local-proxy compaction regression pauses configuration resolution and checks
that Holder, model reads and chat watches remain available through both local and
Space dispatch. Failed and dropped requests must release their conversation lease.
