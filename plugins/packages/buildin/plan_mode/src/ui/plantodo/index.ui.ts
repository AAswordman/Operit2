import { PlanModeShared } from "../../shared/plan_mode_runtime_ipc.js";
import type { ComposeDslContext, ComposeNode } from "../../../../../../types/v200/compose-dsl";
import { XML_TAG } from "../../shared/plan_mode_constants.js";
import { resolvePlanModeI18n } from "../../shared/plan_mode_i18n.js";
import {
  startPlanImplementation,
} from "../../shared/plan_mode_execution.js";
import { parsePlantodoXml, splitPlanBodyLines } from "../../shared/plan_mode_xml.js";

const PLAN_PREVIEW_LINE_COUNT = 4;
const PLAN_MARKDOWN_FONT_SIZE = 12;

/** Wraps a Compose state pair in named value and setter fields. */
function useStateValue<T>(ctx: ComposeDslContext, key: string, initialValue: T): {
  value: T;
  set: (value: T) => void;
} {
  const pair = ctx.useState<T>(key, initialValue);
  return { value: pair[0], set: pair[1] };
}

/** Renders a streamed plan with plan preview and implementation handoff. */
export default function Screen(ctx: ComposeDslContext): ComposeNode {
  const text = resolvePlanModeI18n();
  const [xmlContent] = ctx.useState("xmlContent", "");
  const [chatId] = ctx.useState<string | null>("chatId", null);
  const submittingState = useStateValue(ctx, "submitting", false);
  const startedState = useStateValue(ctx, "started", false);
  const closedState = useStateValue(ctx, "closed", false);
  const errorState = useStateValue(ctx, "error", "");
  const expandedState = useStateValue(ctx, "expanded", false);
  const parsed = parsePlantodoXml(xmlContent);
  const planContent = parsed.body.trim();
  const ready = parsed.closed || closedState.value;
  const lines = splitPlanBodyLines(planContent);
  const canExpand = lines.length > PLAN_PREVIEW_LINE_COUNT;
  const shouldRenderFullMarkdown = expandedState.value || !canExpand;
  const visibleLines =
    canExpand && !expandedState.value ? lines.slice(0, PLAN_PREVIEW_LINE_COUNT) : lines;
  const previewMarkdown = visibleLines.join("\n");
  const rootKey = ready ? "plantodo-ready" : "plantodo-streaming";

  /** Owns one routed handoff subscription for this exact chat and plan. */
  ctx.useEffect("plan-handoff", () => {
    startedState.set(false);
    if (!ready || !planContent || chatId === null || chatId.trim() === "") return () => {};
    const iterator = PlanModeShared.watchStarted(chatId, planContent);
    let active = true;
    /** Applies synchronized status while this composition owns the collector. */
    const observe = async (): Promise<void> => {
      for await (const next of iterator) {
        if (!active) return;
        startedState.set(next);
      }
    };
    void observe().catch((error) => { if (active) ctx.reportError(error); });
    /** Cancels the previous stream when plan identity or page ownership changes. */
    return () => { active = false; void iterator.return(undefined).catch((error) => { ctx.reportError(error); }); };
  }, [chatId, planContent, ready]);

  /** Starts implementation for the rendered, confirmed plan. */
  const handleStart = async (): Promise<void> => {
    if (submittingState.value) {
      return;
    }
    if (chatId === null || chatId.trim() === "") {
      errorState.set(text.toastChatViewMissing);
      await ctx.showToast(text.toastChatViewMissing);
      return;
    }
    errorState.set("");
    submittingState.set(true);
    const result = await startPlanImplementation(planContent, chatId);
    submittingState.set(false);
    // The durable watch is authoritative, including when a fast rejection releases the claim
    // before this IPC reply arrives. Do not overwrite a newer watch event with a local latch.
    if (!result.success) errorState.set(result.error ?? "");
  };

  const children: ComposeNode[] = [
    ctx.UI.Card(
      {
        fillMaxWidth: true,
        paddingHorizontal: 4,
        paddingVertical: 2,
        containerColor: ctx.MaterialTheme.colorScheme.surface.copy({ alpha: 0.95 }),
        shape: { cornerRadius: 8 },
        elevation: 2,
      },
      [
        ctx.UI.Column(
          {
            fillMaxWidth: true,
            padding: 16,
            spacing: 12,
          },
          [
            ctx.UI.Row({ verticalAlignment: "center", spacing: 10 }, [
              ctx.UI.Icon({ name: "assignment", tint: "primary", size: 22 }),
              ctx.UI.Column({ spacing: 2, weight: 1 }, [
                ctx.UI.Text({
                  text: text.rendererTitle,
                  style: "titleSmall",
                  fontWeight: "semibold",
                  color: ctx.MaterialTheme.colorScheme.onSurface,
                  fontSize: 13,
                }),
              ]),
            ]),
            lines.length
              ? ctx.UI.Card(
                  {
                    fillMaxWidth: true,
                    containerColor: ctx.MaterialTheme.colorScheme.surfaceVariant.copy({
                      alpha: 0.22,
                    }),
                    shape: { cornerRadius: 8 },
                    elevation: 0,
                  },
                  shouldRenderFullMarkdown
                    ? [
                        ctx.UI.Column(
                          {
                            fillMaxWidth: true,
                          },
                          [
                            ctx.UI.Markdown({
                              text: parsed.body,
                              color: "onSurface",
                              fontSize: PLAN_MARKDOWN_FONT_SIZE,
                              fillMaxWidth: true,
                              padding: { horizontal: 14, vertical: 10 },
                              streamTagName: XML_TAG,
                            }),
                            ...(canExpand
                              ? [
                                  ctx.UI.Row(
                                    {
                                      fillMaxWidth: true,
                                      onClick: () => {
                                        expandedState.set(false);
                                      },
                                      horizontalArrangement: "center",
                                      verticalAlignment: "center",
                                      spacing: 10,
                                      padding: { horizontal: 14, vertical: 12 },
                                    },
                                    [
                                      ctx.UI.Icon({
                                        name: "expandLess",
                                        tint: "primary",
                                        size: 18,
                                      }),
                                      ctx.UI.Text({
                                        text: text.rendererCollapse,
                                        style: "labelLarge",
                                        color: "primary",
                                        fontWeight: "bold",
                                      }),
                                    ]
                                  ),
                                ]
                              : []),
                          ]
                        ),
                      ]
                    : [
                        ctx.UI.Column(
                          {
                            fillMaxWidth: true,
                          },
                          [
                            ctx.UI.Markdown({
                              text: previewMarkdown,
                              color: "onSurface",
                              fontSize: PLAN_MARKDOWN_FONT_SIZE,
                              fillMaxWidth: true,
                              padding: { horizontal: 14, vertical: 10 },
                            }),
                            ctx.UI.Row(
                              {
                                fillMaxWidth: true,
                                onClick: () => {
                                  expandedState.set(true);
                                },
                                horizontalArrangement: "center",
                                verticalAlignment: "center",
                                spacing: 10,
                                padding: { horizontal: 14, vertical: 12 },
                              },
                              [
                                ctx.UI.Icon({
                                  name: "expandMore",
                                  tint: "primary",
                                  size: 18,
                                }),
                                ctx.UI.Text({
                                  text: text.rendererExpand,
                                  style: "labelLarge",
                                  color: "primary",
                                  fontWeight: "bold",
                                }),
                              ]
                            ),
                          ]
                        ),
                      ]
                )
              : ctx.UI.Text({
                  text: text.rendererEmpty,
                  style: "bodyMedium",
                  color: "onSurfaceVariant",
                }),
            ...(ready && !startedState.value && lines.length
              ? [
                  ctx.UI.Row(
                    {
                      fillMaxWidth: true,
                      horizontalArrangement: "end",
                    },
                    [
                      submittingState.value
                        ? ctx.UI.Button(
                            {
                              enabled: false,
                              onClick: handleStart,
                              contentPadding: { horizontal: 12, vertical: 8 },
                            },
                            [
                              ctx.UI.Row(
                                {
                                  verticalAlignment: "center",
                                  horizontalArrangement: "center",
                                  spacing: 8,
                                },
                                [
                                  ctx.UI.CircularProgressIndicator({
                                    width: 14,
                                    height: 14,
                                    strokeWidth: 2,
                                    color: "onPrimary",
                                  }),
                                  ctx.UI.Text({ text: text.rendererButtonBusy }),
                                ]
                              ),
                            ]
                          )
                        : ctx.UI.Button({
                            text: text.rendererButtonIdle,
                            onClick: handleStart,
                            contentPadding: { horizontal: 12, vertical: 8 },
                          }),
                    ]
                  ),
                ]
              : []),
          ]
        ),
      ]
    ),
  ];

  if (errorState.value !== "") {
    children.push(
      ctx.UI.Card(
        {
          fillMaxWidth: true,
          containerColor: "errorContainer",
          shape: { cornerRadius: 12 },
          elevation: 0,
        },
        [
          ctx.UI.Row(
            {
              padding: { horizontal: 14, vertical: 12 },
              spacing: 8,
              verticalAlignment: "center",
            },
            [
              ctx.UI.Icon({ name: "error", tint: "onErrorContainer", size: 18 }),
              ctx.UI.Text({
                text: errorState.value,
                style: "bodyMedium",
                color: "onErrorContainer",
              }),
            ]
          ),
        ]
      )
    );
  }

  return ctx.UI.Column(
    {
      key: rootKey,
      fillMaxWidth: true,
      spacing: 12,
      onLoad: async (): Promise<void> => {
        if (parsed.closed && !closedState.value) {
          closedState.set(true);
        }

      },
    },
    children
  );
}

