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
