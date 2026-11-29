# Benchmark retries and background commands

Provider retries send the full request again. A provider may bill each attempt,
including attempts whose response stream breaks before usage is returned. The
usage ledger uses captured provider reports; live response counters can be
estimates. The ledger cannot establish the provider's charge for an attempt
without a usage response. Compare benchmark
costs with provider or gateway billing records, and identify runs with retries
when interpreting their token totals. Rolling back response text does not undo a
provider charge.

OpenAI-compatible streaming and buffered retries now retain usage received from
failed attempts. A request record's `reportedUsage` sums the received reports;
when retried, it also includes `attemptCount` (provider retry-loop attempts) and
`unreportedAttemptCount` (attempts without a usage report). Repeated cumulative usage
frames within one attempt replace that attempt's snapshot instead of adding to it.
Live response counters still describe the current attempt, independently of the
billing report, so response rollback does not erase recorded retry consumption.

`usage requests [--chat <id>]` exposes this metadata. `usage summary` and its JSON
`requestCosts` expose `retriedRequests`, `retryAttempts` (additional attempts), and
`unreportedAttempts`, and warn that missing reports may represent additional
charges. Existing request-row counts remain logical calls; retry attempts are
reported separately. Token totals and saved cost estimates cover received reports only, not
the provider's complete invoice. With count pricing, only attempts with a usage
report contribute to the saved estimate. A missing counter in a received report
remains unknown when combining reports. Older records have no attempt metadata;
their retry coverage cannot be reconstructed. These changes apply to the shared
OpenAI transport, including providers that delegate to it; other provider retry
implementations do not acquire attempt tracking from this change.
Credential rotation inside one transport call is outside these retry-loop counts.

Package calls and `package_wait` retain running work after their wait deadline.
Wait receipts report `status`, newly collected output, and `waited_ms` for the
current wait; completion and failure have distinct statuses. For terminal
commands, save the `sessionId` in the start event and call `super_admin:close`
when abandoning work. A wait timeout alone does not stop the process. Running
commands remain protected from idle cleanup, so unattended commands must be
closed explicitly before a benchmark hands its environment to a verifier.

## Explicit model setup

`model provider-model-add <provider-id> <model-id>` and `provider-model-create`
register the supplied model ID locally. Neither command fetches a model list;
the configured model is marked custom so a later inventory sync preserves it.
Use `provider-model-available-list` for discovery and `provider-model-sync` for
an explicit inventory refresh. A provider's listing endpoint is independent of
its inference endpoint, so discovery is not a prerequisite for configuring a
known model ID. Setup scripts should check each command's exit status before
starting `chat send`.

## Completion and auxiliary work

Coding-memory extraction runs from its durable background queue. A failed model
call retains the job and its source turns for an explicit retry from Coding Suite
settings, and reports a warning. It does not reject the persisted reply hook.
Optional context compaction after a completed reply also reports failures as
warnings and preserves the completed turn's result. Compaction required to
continue an unfinished tool loop still propagates failures to that turn.

Unknown package tool parameters report the declaration's allowed parameter names.
An undeclared `timeout_ms` explains that the wait budget belongs at the top level
of `package_proxy`, outside `params`. Unknown `package_wait` execution IDs list
exact IDs owned by the current conversation and configuration, including completed
executions that can still be read explicitly. Omitting `execution_id` selects
pending results in that same scope.
