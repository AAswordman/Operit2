import type { ComposeDslContext, ComposeNode } from "../../../../types/v201/compose-dsl";
import type { InitializationInspection, InitializationRecoveryRequest } from "./storage/initialization";
import { text, format } from "./lang.js";

interface RecoveryUiState {
  failure: string;
  inspection: InitializationInspection | null;
  busy: boolean;
  confirmed: boolean;
}

/** Offers explicit recovery inside the management screen without requiring the broken domain service. */
export function initializationRecoveryUi(ctx: ComposeDslContext, onRecovered: () => void): {
  panel: ComposeNode | null;
  reportFailure: (failure: unknown) => void;
} {
  const [state, setState] = ctx.useState<RecoveryUiState>("initialization-recovery", { failure: "", inspection: null, busy: false, confirmed: false });
  const live = ctx.useRef("initialization-recovery-live", state); live.current = state;
  /** Updates the live action guard before scheduling a new Compose render. */
  function update(patch: Partial<RecoveryUiState>): void {
    live.current = { ...live.current, ...patch }; setState(live.current);
  }
  /** Displays the original failure instead of leaving recovery hidden behind a failed WebView bootstrap. */
  function reportFailure(failure: unknown): void {
    update({ failure: String(failure), inspection: null, confirmed: false });
  }
  /** Inspects actual records or executes only an expressly confirmed recovery request. */
  async function run(repair: boolean): Promise<void> {
    if (live.current.busy) return;
    const inspection = live.current.inspection;
    let request: InitializationRecoveryRequest = { action: "inspect" };
    if (repair) {
      if (!live.current.confirmed) throw new Error("请先确认修复说明。");
      if (inspection?.status === "repairable") request = { action: "repair", source: inspection.source };
      else if (inspection?.status === "planned") request = { action: "resume" };
      else throw new Error("请先检查初始化数据。");
    }
    update({ busy: true, confirmed: false });
    try {
      const result = await ToolPkg.ipc.call<InitializationRecoveryRequest, InitializationInspection>("character-memory.initialization", request, { targetRuntime: "main" });
      if (repair) {
        if (result.status !== "ready") throw new Error("初始化修复未完成。");
        update({ failure: "", inspection: null });
        onRecovered();
      } else update({ inspection: result });
    } catch (failure) { update({ failure: String(failure) }); }
    finally { update({ busy: false }); }
  }
  if (state.failure === "") return { panel: null, reportFailure };
  const inspection = state.inspection;
  const repairable = inspection?.status === "repairable" || inspection?.status === "planned";
  const lines: ComposeNode[] = [
    ctx.UI.Text({ text: text("characterCardInitializationIsIncomplete"), style: "titleLarge" }),
    ctx.UI.Text({ text: state.failure, style: "bodyMedium" }),
    ctx.UI.TextButton({ key: "initialization-inspect", text: state.busy ? (text("working")) : (text("inspectInitializationData")), enabled: !state.busy, onClick: () => run(false) }),
  ];
  if (inspection?.status === "ready") lines.push(ctx.UI.Text({ text: text("initializationMetadataAlreadyExistsThisErrorIsNotCausedByMissing") }));
  if (inspection?.status === "repairable") lines.push(
    ctx.UI.Text({ text: text("anInterruptedFirstInstallationFromAnOlderVersionWasDetectedThisC") }),
    ctx.UI.Text({ text: inspection.source.card.name, fontWeight: "700" }),
    ctx.UI.Text({ text: inspection.source.card.id, style: "bodySmall" }),
    ctx.UI.Text({ text: text("onlyTheMissingInitializationDataMemorySpaceAndUserMdWillBeAddedE") }),
  );
  if (inspection?.status === "planned") lines.push(ctx.UI.Text({ text: format("anInitializationPlanForAlreadyExistsThisPlanWillContinueKeepingT", inspection.cardName) }));
  if (repairable) lines.push(
    ctx.UI.Row({ spacing: 8, verticalAlignment: "center" }, [
      ctx.UI.Checkbox({ key: "initialization-confirm", checked: state.confirmed, enabled: !state.busy, onCheckedChange: checked => update({ confirmed: checked }) }),
      ctx.UI.Text({ text: text("iHaveVerifiedTheCharacterAboveAndConfirmRepairingTheInitializati"), weight: 1 }),
    ]),
    ctx.UI.Button({ key: "initialization-repair", text: text("repairInitialization"), enabled: state.confirmed && !state.busy, onClick: () => run(true) }),
  );
  return { panel: ctx.UI.Column({ key: "initialization-recovery-panel", fillMaxSize: true, padding: 20, spacing: 16 }, lines), reportFailure };
}
