import type { AgentStatus } from "../model.js";

export const CONVERSATION_ROUTE = "toolpkg:com.operit.subagents:ui:conversation";

export const statusIcons: Record<AgentStatus, string> = {
  starting: "hourglassEmpty", running: "playArrow", completed: "checkCircle",
  cancelled: "cancel", failed: "errorOutline", closing: "hourglassEmpty",
  closed: "close", interrupted: "pause",
};
