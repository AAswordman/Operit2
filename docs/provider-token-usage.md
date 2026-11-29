# Provider-reported token usage

Operit2 uses the same accounting boundary as Operit 1: live token counters help
display chat progress and estimate context size, while an independent
`ProviderUsageSnapshot` records only counters reported by the provider.

## Request and response handling

- Streaming OpenAI-compatible Chat Completions requests, including DeepSeek,
  request `stream_options: {"include_usage": true}`. Buffered requests and
  Responses requests do not carry this Chat Completions option.
- A usage-only SSE frame (`choices: []`) is processed before `[DONE]`. Explicit
  zeroes replace earlier counters, including estimated cache hits and output.
- Responses transports retain their usage snapshot after their parent transport
  finishes. Provider wrappers and request limiters forward the same snapshot.
- Claude streaming events accumulate their partial usage fields. Gemini metadata
  also accumulates reported fields within one attempt. A new attempt clears the
  preceding attempt's snapshot.
- ToolPkg providers and local inference runtimes contribute their explicitly
  reported counters through the same interface.

## Known values and unknown values

Missing usage is represented by `reportedUsage: null`. Missing fields inside a
report remain `null`; zero means that the provider explicitly reported zero.
For example, `prompt_tokens: 1000` without cache details establishes the total
input but does not establish the cached/uncached split. History prefix matching
does not establish a server cache hit.

`usage_request_records.reportedUsage` preserves this nullable snapshot in SQLite
and Space synchronization. Its existing scalar token columns project known
reported fields into the older schema; a zero in these columns alone does not
establish that the corresponding field was reported. Consumers needing that
distinction must read `reportedUsage`.

New token-ledger entries are created only from reports and retain nullable token
fields. Local estimates never become measured ledger entries. Claude cache
creation remains a separate input component. OpenAI output already includes
reasoning; Gemini's separate reasoning is included once in billed output when
both components are known. Estimated monetary costs use reported components and
the configured prices; they are not gateway invoices. An unknown cache split
cannot establish a cost when cached and uncached prices differ.

`operit2 usage summary --chat <id>` sums known reported fields and returns
`measurementCoverage` with `reportedRequests`, `unreportedRequests`, and
`incompleteRequests`. Token totals from incomplete coverage are partial totals;
they must not be presented as a complete bill or cache-hit rate. Scoped text
records show `-` for unknown fields, and JSON records expose the nullable report.

Schema migration 32 → 33 adds the nullable report without rewriting historical
telemetry or the imported OP1 ledger. Historical Operit2 ledger totals may still
contain estimates produced by older versions; they cannot be retrospectively
verified. Fresh benchmark identities and chat-scoped summaries avoid mixing them
with new provider reports.

## Validation

Regression coverage exercises usage-only frames, explicit zero cache/output,
unknown cache splits, missing usage, Anthropic/Gemini component semantics,
reported-only ledger insertion, scoped summary coverage, and schema migration.
Follow the repository's build policy when running the Rust test suites.
