import type { ComposeDslContext, ComposeNode } from "../../../../../../types/v201/compose-dsl";
import { renderScreen } from "../../ui-editor";
import { definition } from "../../definition";

/** Requires the explicit attachment presentation on its independently registered route. */
export default function Screen(ctx: ComposeDslContext): ComposeNode { return renderScreen(ctx, definition, "memory-attachment"); }
