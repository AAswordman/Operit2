# Workflow

The built-in route `toolpkg:com.operit.workflow:ui:workflow` renders `src/ui/screen.ts` through the host Compose DSL. The screen, forms and canvas use the host theme. `workflow.service` owns persistence, validation, scheduling and execution. `workflow.progress` delivers node transitions to the UI.

## Editing

Create a blank workflow, select a template or import JSON. Imported workflows stay disabled until reviewed and enabled. Tap a node to reveal actions, double-tap to edit, drag a card to move it or drag its output dot to another node. The node list can focus a step on a large graph. Use Connections to choose a target by name. Tap a line to edit its branch.

Confirming a form updates the local draft. Save writes one revision. Run saves pending changes before starting a background execution. Returning to the list with edits lets you save, discard or continue editing.

## Packaging and checks

Run these commands from this directory with the package manager pinned in `package.json`.

```sh
corepack pnpm install --frozen-lockfile
corepack pnpm run pack:toolpkg
corepack pnpm test
```

The sync tool consumes `dist/workflow.toolpkg`. The UI tests use the production Compose bridge and an isolated in-memory workflow database.
