import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import type { CursorTarget } from "./indicator";

/** The host owns interpolation. A state update contains only one gesture. */
export function indicatorScreen({ UI, useState }: ComposeDslContext): ComposeNode {
  const [cursor] = useState<(CursorTarget & { sequence: number }) | null>("cursor", null);
  return UI.AutomationCursor({
    key: "automation-cursor", fillMaxSize: true, sequence: 0, ...cursor,
  });
}
