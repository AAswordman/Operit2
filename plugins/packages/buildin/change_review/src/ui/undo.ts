import type { ComposeDslContext } from '../../../../../types/v200/compose-dsl';
import type { ReviewFile } from '../model';
import { resolveResource } from '../git';
import { revertFiles, toolsFileIo } from '../revert';
import { format, text } from '../lang';

/** Pins confirmation to the reviewed operations and workspace and prevents duplicate mutations. */
export function useUndo(ctx: ComposeDslContext, files: ReviewFile[], workspace: string | null, afterUndo?: () => void) {
  const [pending, setPending] = ctx.useState<{ files: ReviewFile[]; workspace: string | null } | null>('pending-undo', null);
  const [busy, setBusy] = ctx.useState('undoing', false);
  const running = ctx.useRef('undo-running', false);
  /** Runs the confirmed snapshot, retaining conflicts and reporting actual host results. */
  async function confirm(): Promise<void> {
    if (pending === null || running.current) return;
    running.current = true; setBusy(true); setPending(null);
    try {
      const outcomes = await revertFiles(pending.files, toolsFileIo(async path => (await resolveResource(pending.workspace ?? '', path)).vfsPath));
      const failed = outcomes.filter(outcome => outcome.action === 'failed');
      const done = outcomes.length - failed.length;
      ctx.showToast(failed.length === 0 ? format('undoDone', done) : format('undoPartial', done, failed.length, failed[0].detail ?? ''));
      if (done > 0) afterUndo?.();
    } catch (error) { ctx.reportError(error); }
    finally { running.current = false; setBusy(false); }
  }
  return { busy, open: () => { if (!running.current) setPending({ files, workspace }); },
    dialog: pending === null ? ctx.UI.Spacer({ width: 0 }) : ctx.UI.AlertDialog({
      title: text('undoConfirmTitle'), text: format('undoConfirmText', pending.files.length),
      confirmText: text('undo'), dismissText: text('cancel'), onConfirm: confirm,
      onDismiss: () => setPending(null), onDismissRequest: () => setPending(null),
    }),
  };
}
