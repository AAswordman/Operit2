# CLI token usage

For the CLI's browser-independent `visit_web` behavior and browser automation
requirements, see [CLI web visits](cli-web-visit.md).

`operit2 cli --json usage requests [--chat <chat-id>] [--limit <N>]` lists
captured provider request records across all chats or for one chat. The optional
positive limit selects the newest N records; results are returned in ascending
creation-time and ID order. Requests without a chat ID are included in the
unfiltered query. This query loads the matching records before applying the limit.

Use `usage summary --chat <chat-id>` and `usage records --chat <chat-id>` to
attribute captured provider requests to one conversation, including when a
database contains multiple chats or the daemon stays running across trials.

```sh
operit2 cli --json usage summary --chat <chat-id>
operit2 cli --json usage records --chat <chat-id>
```

The filter matches the complete stored `chatId` using the existing database
index. Results include every source carrying that identity, including chat
responses, tool-result responses, summaries, and titles. Requests without a
chat identity and requests for other chats are excluded. Synced request records
are included. Imported OP1 token ledger entries have no chat identity and cannot
be attributed to a conversation.

## Summary

The scoped summary returns token totals, `chatId`, and captured request costs:

```json
{
  "records": 2,
  "requests": 2,
  "uncachedInputTokens": 85,
  "cachedInputTokens": 45,
  "cacheWriteTokens": 14,
  "totalInputTokens": 130,
  "outputTokens": 24,
  "chatId": "chat-1",
  "measurementCoverage": {
    "reportedRequests": 2,
    "unreportedRequests": 0,
    "incompleteRequests": 0
  },
  "requestCosts": {
    "requests": 2,
    "pricedRequests": 1,
    "unpricedRequests": 1,
    "totalsByCurrency": {"USD": 0.0024}
  }
}
```

Each captured request counts once, including failed and cancelled requests whose
usage is unknown. Token totals sum only known fields of `reportedUsage`, including
server usage captured before failure or cancellation. `totalInputTokens` includes
cached input. A missing cache breakdown leaves both cached and uncached fields
unknown. Anthropic cache creation is a separate input component. Output includes
reasoning once according to each provider's billing semantics.

`measurementCoverage` identifies requests with no server report and reports with
missing total input, cache breakdown, or billed output. Sums with incomplete
coverage are partial totals and cannot establish a complete bill or cache-hit
rate. Local live estimates are never included in the scoped token sums.

A chat with no captured requests returns zero totals with the requested
`chatId`; its records result is `[]`. This is a usage query and does not require
the chat to still exist in chat history.

`requestCosts` aggregates the `estimatedCost` and `currency` snapshots stored
when requests were settled. It keeps currencies separate and includes any cost
captured before cancellation or failure. A request without a stored currency
counts as `unpricedRequests`; it is not presented as free. Explicitly configured
zero-cost requests count as priced. Empty results have an empty
`totalsByCurrency` object. These are recorded estimates, not provider invoices.

Both global and scoped summaries include `requestCosts`. In a global summary,
the existing top-level token fields still describe the OP1-compatible token
ledger, while `requestCosts.requests` counts captured request details, including
synced requests. Imported token ledger entries have no cost snapshots.
`usage clear` removes this device's request cost history along with its token
ledger; synced peer requests remain visible in `requestCosts`. Current pricing
changes do not recalculate historical request costs.

## Records

With `--chat`, records returns a JSON array of `UsageRequestRecord` objects in
`createdAtMs`, then `id` order. Each object retains `chatId`, the request's string
`id`, `source`, `status`, `provider`, `modelName`, `inputTokens`, `outputTokens`,
`cachedInputTokens`, `cacheWriteTokens`, `reasoningTokens`, timing, and the other
stored request metadata. Text output also identifies chat, source, and status.
Summary and records read the same request rows, so request counts and token
totals can be reconciled through each record's nullable `reportedUsage` snapshot.
The legacy scalar token columns project known reported values into a non-null
schema; their zeroes alone cannot distinguish zero usage from an unknown field.
Scoped text records display `-` for unknown report fields.

The usage snapshot and schema migration are documented in
[Provider-reported token usage](provider-token-usage.md). Historical Operit2
ledger entries may contain earlier estimates; migration does not reclassify them
as server measurements. Imported OP1 ledger entries are preserved.

## Existing global commands

Without `--chat`, `usage summary` and `usage records` retain the global
OP1-compatible `token_usage_records` token fields, including
imported entries and nullable token values. Global records have numeric ledger
IDs, `requestCount`, `totalInputTokens`, and `model`; scoped records are request
details with string IDs, `inputTokens`, and `modelName`.

`usage clear` uses the shared `LOCAL_ONLY` reset: it clears the local token ledger
(including imported entries) and this device's captured requests, including
legacy requests without a source node ID, in one transaction. Captured requests
synced from other devices and configured pricing are retained. When no local
node identity is available, the shared reset clears all captured requests in
the local database. The command does not publish a Space-wide reset or change
its reset watermark.

The JSON result retains `clearedTokenUsageRecords: true` and adds
`clearedRequestRecords: true` and `scope: "LOCAL_ONLY"`.
`usage models` and `usage clear` accept no arguments. Missing, empty, duplicate, and unknown filter
arguments return an error rather than producing a global result.

## Model pricing

```sh
operit2 cli --json usage models
```

`usage models` reads configured models through
`ModelConfigManager.getAllModelSummaries`, which uses the same model spec resolver
as request settlement. Catalog pricing, provider-listed pricing, and explicit
model overrides therefore appear without an OP1 snapshot import. The command
reads current configuration each time; editing pricing is visible immediately.
It does not maintain a second pricing cache in `token_stats_models`.

The JSON result remains an array. Each row retains the `TokenStatsModel` fields
and adds `source` and `pricingConfigured`. For `source: "CONFIGURED_MODEL"`,
`configId` identifies the provider instance, `provider` is its provider type, and
`model` is its exact model ID. Providers using the same type and model ID keep
separate rows and can have different prices. `billingMode` is `TOKEN` or `COUNT`;
currency and optional cache rates retain their configured values.

Models without resolved pricing are included with `pricingConfigured: false`
and null pricing fields. Text output says `pricing not configured` and provides
the configuration command. An installation with no configured or imported
models returns `[]` in JSON and a `No pricing configured` hint in text. Explicit
zero prices have `pricingConfigured: true`.

OP1-imported pricing rows remain visible with `source: "IMPORTED_LEDGER"`.
They are historical identities, displayed alongside current configurations,
and do not change current request billing. Imported rows need a currency,
an explicit billing mode, and that mode's required rates to be marked configured.

For a custom gateway model whose catalog/listing has no prices, configure the
existing model profile pricing section. For example, save a JSON document in
the workspace with these fields, using your provider's actual rates:

```json
{
  "billingMode": "TOKEN",
  "inputPricePerMillion": 1.0,
  "cachedInputPricePerMillion": 0.25,
  "cacheWritePricePerMillion": null,
  "outputPricePerMillion": 2.0,
  "pricePerRequest": 0.0,
  "currency": "USD"
}
```

```sh
operit2 cli model profile-set <provider-id> <model-id> pricing @/operitapp/workspaces/project/pricing.json
operit2 cli --json usage models
```

For per-request billing use `"billingMode": "COUNT"` and set `pricePerRequest`.
Setting the pricing section to JSON `null` removes the explicit override and
uses the existing model configuration resolver's catalog/listed values.
New requests capture estimates under their resolved pricing; requests with no
pricing remain unpriced in cost summaries.

The regression tests live in `commands/usage.rs` in `operit-command-core` and
`repository/UsageStatisticsStore.rs` in `operit-store`. The command integration
test in `commands/settings_tests.rs` checks that setting and editing model
pricing is reflected by `usage models` without importing a pricing table.
It also exercises `usage clear` through the public router, including transaction
rollback on deletion failure, retained peer telemetry and pricing, repeated
clears, and recording new usage after a reset.
