import "../../plugins/types/v201/index";

/** Exercises typed factories, including controls registered by both DSL modules. */
function checkComposeFactories({ UI }: ComposeDslContext, enabled: boolean): void {
  const click = { onClick: () => {} };
  const props: Parameters<typeof UI.Text>[0] = { text: "name" };
  const text = UI.Text(props);
  UI.Column({ ...click }, [UI.Row(click), UI.Box(click, text)]);
  UI.Column({ ...(enabled ? click : {}) }, text);
  UI.HorizontalDivider();
  UI.HoverRegion({ hoverBackground: "#123456", shape: { cornerRadius: 4 } },
    UI.HoverOnly({ alwaysVisible: enabled }, UI.PopupMenu({
      items: [{ label: "Remove", icon: "Delete", danger: true, dividerBefore: true }],
      menuMinWidth: 100, menuMaxWidth: 200, enabled,
      onSelected: index => index.toFixed(),
    }, text)));
  UI.ActivityDots({ running: true, selected: enabled, restingColor: "#aaa", activeColor: "#fff" });
  UI.GradientRule({ startColor: "#000", endColor: "#fff" });
  UI.OutlinedTextField({ value: "", enabled, label: "Query", onValueChange: value => value.trim(),
    onSubmitted: value => { value.trim(); } });
  UI.TextField({ value: "", onValueChange: value => value.toUpperCase() });
  UI.Slider({ min: 0, max: 1, value: 0, onValueChange: value => value.toFixed() });
  UI.Switch({ checked: false, onCheckedChange: value => {
    // @ts-expect-error Checked state is boolean.
    value.toFixed();
  } });
  UI.IconToggleButton({ checked: true, onCheckedChange: value => value.valueOf() });
  UI.Canvas({ onSizeChanged: size => size.width.toFixed() });
  UI.WebView({ url: "https://example.com", onPageStarted: event => { event.url?.trim(); } });
  UI.SegmentedControl({ value: "a", options: ["a", { value: "b", label: "B" }], onValueChange: value => value.trim() });
  UI.Select({ label: "Mode", value: "a", options: ["a"] });
  UI.Table({ headers: ["count"], rows: [{ count: 1 }] });
  UI.AsyncImage({ model: { uri: "image.png" }, contentScale: "fit" });
  UI.NavigationBarItem({ icon: text, label: text, selected: true, ...click });

  // @ts-expect-error Unknown components cannot be dispatched by the renderer.
  UI.Texxt({ text: "name" });
  // @ts-expect-error Text does not dispatch clicks, including spread handlers.
  UI.Text({ text: "name", ...click });
  // @ts-expect-error Conditional spreads may still supply an unsupported event.
  UI.Text({ text: "name", ...(enabled ? click : {}) });
  // @ts-expect-error Generated-only components also reject unknown events.
  UI.BasicText({ text: "name", ...click });
  // @ts-expect-error Image descriptions are ignored by layout boxes.
  UI.Box({ ...{ key: "tile", contentDescription: "photo" }, contentAlignment: "center" });
  // @ts-expect-error Empty calls cannot omit required props.
  UI.Text();
  // @ts-expect-error A menu dispatches selection by index, not per-item callbacks.
  UI.PopupMenu({ items: [{ label: "Remove", onClick: click.onClick }] });
  // @ts-expect-error PopupMenu reports a numeric index.
  UI.PopupMenu({ items: [], onSelected: (index: string) => index });
  // @ts-expect-error HoverOnly does not dispatch arbitrary hover callbacks.
  UI.HoverOnly({ alwaysVisible: true, ...{ onHover: () => {} } });
  // @ts-expect-error Unsupported properties are rejected on typed controls.
  UI.ActivityDots({ running: true, color: "#000" });
}
