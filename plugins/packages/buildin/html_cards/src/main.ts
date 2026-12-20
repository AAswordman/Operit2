import HtmlCard from "./card.ui.js";

/** Leave code fences and all other message nodes to their usual renderers. */
export function onXmlRender({ eventPayload }: ToolPkg.XmlRenderHookEvent): ToolPkg.XmlRenderHookObjectResult {
  const { tagName, xmlContent } = eventPayload;
  if (tagName !== "html" || !xmlContent) return { handled: false };
  return { handled: true, composeDsl: { screen: HtmlCard, state: { xmlContent }, memo: {} } };
}

export function registerToolPkg(): boolean {
  ToolPkg.registerXmlRenderPlugin({ id: "html_cards.render", tag: "html", function: onXmlRender });
  return true;
}
