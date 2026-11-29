# Benchmark retries and background commands

Provider retries send the full request again. A provider may bill each attempt,
including attempts whose response stream breaks before usage is returned. The
local usage report is based on captured usage and estimates; it cannot establish
the provider's charge for an attempt without a usage response. Compare benchmark
costs with provider or gateway billing records, and identify runs with retries
when interpreting their token totals. Rolling back response text does not undo a
provider charge.

Package calls and `package_wait` retain running work after their wait deadline.
Wait receipts report `status`, newly collected output, and `waited_ms` for the
current wait; completion and failure have distinct statuses. For terminal
commands, save the `sessionId` in the start event and call `super_admin:close`
when abandoning work. A wait timeout alone does not stop the process. Running
commands remain protected from idle cleanup, so unattended commands must be
closed explicitly before a benchmark hands its environment to a verifier.
