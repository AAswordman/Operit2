import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import { automationMode, type AutomationMode } from "./freefall";

export const QUICK_ROUTE = "toolpkg:com.operit.ui_automation:ui:quick";

/** Reads capabilities without capturing any screen content or starting inference. */
export function quickScreen(ctx: ComposeDslContext): ComposeNode {
    const { UI, Modifier: M } = ctx;
    const c = ctx.MaterialTheme.colorScheme;
    const [status, setStatus] = ctx.useState<AutomationMode | null>("status", null);
    const [error, setError] = ctx.useState("error", "");
    ctx.useEffect("check", () => {
        let live = true;
        Promise.all([automationMode(), Tools.UI.listWindows()]).then(([mode]) => {
            if (live) setStatus(mode);
        }).catch(reason => {
            if (live) setError(reason instanceof Error ? reason.message : String(reason));
        });
        return () => { live = false; };
    }, []);
    const fast = status?.mode === "fast";
    const title = error ? "暂不可用" : !status ? "正在检查" : fast ? "快速流式" : "普通串行";
    return UI.ScrollArea({ modifier: M.fillMaxSize() }, UI.Box({ contentAlignment: "topCenter", modifier: M.fillMaxWidth().padding(16) },
        UI.Column({ modifier: M.widthIn(0, 600).fillMaxWidth(), spacing: 16 }, [
            UI.Card({ fillMaxWidth: true, shape: { cornerRadius: 18 }, containerColor: c.surfaceContainerLow, elevation: 0 },
                UI.Column({ modifier: M.padding(18), fillMaxWidth: true, spacing: 12 }, [
                    UI.Row({ spacing: 8, verticalAlignment: "center" }, [
                        UI.Icon({ name: error ? "Info" : fast ? "Bolt" : "TouchApp", size: 24, tint: error ? c.error : c.primary }),
                        UI.Text({ text: title, weight: 1, style: "titleLarge" }),
                        ...(status ? [UI.Text({ text: "自动选择", style: "labelMedium", color: c.primary })] : []),
                    ]),
                    ...(status ? [
                        UI.Text({ text: status.model, style: "titleMedium" }),
                        UI.Text({ text: fast ? "根据截图和控件边生成边操作，界面变化时会中断旧计划。" :
                            "只读取控件文字，每次执行一步。无需识图、工具调用或流式输出。", color: c.onSurfaceVariant }),
                        ...(status.reason ? [UI.HorizontalDivider({}), UI.Text({ text: status.reason, style: "bodyMedium" })] : []),
                    ] : []),
                    ...(error ? [UI.Text({ text: error, color: c.error })] : []),
                ])),
            UI.Text({ text: "在主对话里说出任务", style: "titleMedium" }),
            UI.Text({ text: "例如，打开计算器，算一下 128 × 36。\n支持小窗时，助手会在独立窗口中操作。", color: c.onSurfaceVariant }),
            UI.Button({ fillMaxWidth: true, onClick: () => ctx.navigate("native.ai_chat") },
                UI.Text({ text: "回到主对话", inheritStyle: true })),
            UI.Text({ text: "自动化运行时，点停止键旁的麦克风，直接说出补充要求。分段识别每确认一句就更新当前任务，整段识别在录音结束后更新。普通听写仍保留在输入框。", style: "bodySmall", color: c.onSurfaceVariant }),
        ])));
}
