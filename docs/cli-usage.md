# CLI token usage by chat

Use `usage summary --chat <chat-id>` and `usage records --chat <chat-id>` to query captured provider requests for one conversation. The filter matches the complete stored chat identity, including synced requests. Unscoped commands retain their global token ledger contracts.

Scoped summaries sum known provider reports and expose `measurementCoverage` for missing and incomplete measurements. Local progress estimates are excluded. Records include request identity, source, status, nullable reported usage and chat identity. An empty chat remains scoped with zero totals and an empty record list.

Regression coverage checks exact chat isolation, stable ordering, invalid filters, unknown measurements, partial failed/cancelled requests and global output compatibility.
