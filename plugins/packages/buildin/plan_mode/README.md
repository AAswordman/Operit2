# Plan Mode

Confirming a completed plan saves the plan, leaves planning mode, and requests
an implementation turn. The synchronized handoff marker prevents duplicate
confirmations while the request is pending or has been admitted.

If the chat's authoritative submit hook **blocks** that request before
generation, Plan Mode retains the saved plan but releases the exact rejected
handoff claim. The plan card can then be confirmed again explicitly. It never
retries automatically and never removes a newer synchronized claim. A consumed
input, non-persisted output, cancellation, or transport failure is not proof
that no work occurred, so it remains ineligible for automatic release.

The UI follows the synchronized handoff marker rather than independently
latching a successful request.

From the repository root:

```sh
tsc -p plugins/packages/buildin/plan_mode/tsconfig.json
node --test tools/tests/plan_mode_implementation.test.mjs tools/tests/tui_compose_plugin_screens.test.mjs
```
