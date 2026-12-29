# Plugin page navigation

## Memory views

Register a Compose DSL route owned by your package, then call `ToolPkg.registerNavigationEntry` with `surface: "moss_memory_view"`, a stable entry ID and that route. Users select the view from the title of the MOSS memory page. Each device remembers its choice. Only the selected entry mounts. Changing or disabling a view leaves the underlying memory sources untouched.

The initial state includes `locale`, `total`, and `landscape`. Each present category has a positive `count` and a `last` update timestamp in Unix milliseconds. Empty categories are omitted. The host sends no message bodies, note titles, evidence or user identifiers to this surface. The package's independently granted SDK access still applies.

The [Memory Rings walkthrough](../packages/examples/moss_memory_rings/) covers packaging and installation. Its [registration code](../packages/examples/moss_memory_rings/src/main.ts) and [renderer](../packages/examples/moss_memory_rings/src/rings.ui.ts) show how to handle empty data and keep category colors stable when users change the sort order.

## Opening another page

Use the existing Compose context method to open another page:

```ts
await ctx.navigate('toolpkg:com.example.plugin:ui:details', { file: 'src/main.ts' });
```

The destination's registered navigation surface determines where the host presents it. A route registered with `surface: 'workspace'` opens in the side workspace. Other routes continue through the application router.

```ts
ToolPkg.registerUiRoute({
  id: 'details',
  route: 'toolpkg:com.example.plugin:ui:details',
  runtime: 'compose_dsl',
  screen: detailsScreen,
});
ToolPkg.registerNavigationEntry({
  id: 'details',
  route: 'toolpkg:com.example.plugin:ui:details',
  surface: 'workspace',
  title: { en: 'Details', zh: '详情' },
});
```

The host validates the enabled workspace contribution against the source plugin. Repeated navigation to the same workspace route focuses the existing tab and updates its `input`; arguments remain separate from host context such as `workspacePath` and `chatId`. The plugin reads the arguments with `ctx.useState('input', {})`.

No placement or instance identifier is needed at the call site. Omit the second argument when the destination needs no data:

```ts
await ctx.navigate('toolpkg:com.example.plugin:ui:details');
```

Navigation uses the existing Compose session response stream. It does not depend on an event handler's return value and can also run in asynchronous callbacks registered by a composition-owned `useEffect`. The page must still be mounted; disposing the composition releases its listeners.
