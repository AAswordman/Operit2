import type { ComposeDslContext, ComposeNode } from "../../../../../../types/v201/compose-dsl";
import { renderScreen } from "../../ui-editor";
import { definition } from "../../definition";

/** Independent memory route: no role route alias or in-page navigation. */
export default function Screen(ctx: ComposeDslContext): ComposeNode { return renderScreen(ctx, definition, null, "memory"); }
