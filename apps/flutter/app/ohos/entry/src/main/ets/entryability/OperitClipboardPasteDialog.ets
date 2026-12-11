import { ComponentContent } from '@ohos.arkui.node';
import { UIContext } from '@ohos.arkui.UIContext';

class ClipboardPasteDialogParams {
  finish: (error: Error | null) => void;

  /// Connects the security button to its pending clipboard request.
  constructor(finish: (error: Error | null) => void) { this.finish = finish; }
}

@Builder
function buildClipboardPasteDialog(params: ClipboardPasteDialogParams) {
  ClipboardPasteDialog({ params: params })
}

/// Requests a visible user gesture and settles exactly once, including cancellation during opening.
export function requestClipboardPaste(ui: UIContext, complete: () => void, fail: (error: Error) => void): () => void {
  const prompt = ui.getPromptAction();
  let opened = false;
  let finished = false;
  let notified = false;
  let outcome: Error | null = null;
  let content: ComponentContent<ClipboardPasteDialogParams>;
  const notify = (error: Error | null): void => {
    if (notified) return;
    notified = true;
    if (error === null) complete(); else fail(error);
  };
  const close = (): void => {
    const failClose = (error: Error): void => {
      content.dispose();
      if (notified) console.error(`Failed to close clipboard paste dialog: ${error}`); else notify(error);
    };
    try {
      prompt.closeCustomDialog(content).then((): void => {
        content.dispose();
        notify(outcome);
      }).catch(failClose);
    } catch (error) {
      failClose(error instanceof Error ? error : new Error(`${error}`));
    }
  };
  const finish = (error: Error | null): void => {
    if (finished) return;
    finished = true;
    outcome = error;
    if (opened) close(); else if (error !== null) notify(error);
  };
  content = new ComponentContent(ui, wrapBuilder(buildClipboardPasteDialog), new ClipboardPasteDialogParams(finish));
  try {
    prompt.openCustomDialog(content, {
      autoCancel: false,
      onWillDismiss: (): void => finish(new Error('Clipboard image paste was cancelled'))
    }).then((): void => {
      opened = true;
      if (finished) close();
    }).catch((error: Error): void => {
      content.dispose();
      if (notified) console.error(`Failed to open clipboard paste dialog: ${error}`); else notify(error);
    });
  } catch (error) {
    content.dispose();
    if (error instanceof Error) throw error;
    throw new Error(`${error}`);
  }
  return (): void => {
    const error = new Error('Clipboard image paste was cancelled');
    if (finished) notify(error); else finish(error);
  };
}

@Component
struct ClipboardPasteDialog {
  params: ClipboardPasteDialogParams = new ClipboardPasteDialogParams((_error: Error | null): void => {});

  /// Renders the system security button as an explicit image paste action.
  build() {
    Column({ space: 12 }) {
      Text($r('app.string.clipboard_paste_image_prompt')).fontSize(18).fontColor(Color.Black)
      PasteButton().padding(12).onClick((_event: ClickEvent, result: PasteButtonOnClickResult): void => {
        this.params.finish(result === PasteButtonOnClickResult.SUCCESS ? null :
          new Error(`PasteButton authorization failed: ${result}`));
      })
      Button($r('app.string.clipboard_paste_cancel')).onClick((): void => {
        this.params.finish(new Error('Clipboard image paste was cancelled'));
      })
    }.padding(24).backgroundColor(Color.White)
  }
}
