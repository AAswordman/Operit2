import { OhosLocalDirectoryAccess } from './OhosLocalDirectoryAccess';
import { ComponentContent } from '@ohos.arkui.node';
import common from '@ohos.app.ability.common';

class SandboxDirectoryDialogParams {
  access: OhosLocalDirectoryAccess;
  initialDirectory: string | null;
  complete: (path: string | null) => void;

  /// Binds one isolated browser invocation to its selected ability.
  constructor(access: OhosLocalDirectoryAccess, initialDirectory: string | null, complete: (path: string | null) => void) {
    this.access = access;
    this.initialDirectory = initialDirectory;
    this.complete = complete;
  }
}

@Builder
function buildSandboxDirectoryDialog(params: SandboxDirectoryDialogParams) {
  SandboxDirectoryDialog({ params: params })
}

/// Displays a browser through the owning ability's UI context and resolves it once.
export function pickSandboxDirectory(context: common.UIAbilityContext, initialDirectory: string | null,
  complete: (path: string | null) => void, fail: (error: Error) => void): () => void {
  const ui = context.windowStage.getMainWindowSync().getUIContext();
  const prompt = ui.getPromptAction();
  const access = new OhosLocalDirectoryAccess(context.filesDir);
  let completed = false;
  let opened = false;
  let content: ComponentContent<SandboxDirectoryDialogParams>;
  const close = (): void => {
    prompt.closeCustomDialog(content).then((): void => content.dispose()).catch((error: Error): void => {
      content.dispose();
      console.error(`Failed to close directory picker: ${error}`);
    });
  };
  const finish = (path: string | null): void => {
    if (completed) return;
    completed = true;
    complete(path);
    if (opened) close();
  };
  content = new ComponentContent(ui, wrapBuilder(buildSandboxDirectoryDialog),
    new SandboxDirectoryDialogParams(access, initialDirectory, finish));
  try {
    prompt.openCustomDialog(content, {
      autoCancel: false,
      onWillDismiss: (action: DismissDialogAction): void => finish(null)
    }).then((): void => {
      opened = true;
      if (completed) close();
    }).catch((error: Error): void => {
      content.dispose();
      if (!completed) {
        completed = true;
        fail(error);
      }
    });
  } catch (error) {
    content.dispose();
    throw error as Error;
  }
  return (): void => finish(null);
}

@Component
struct SandboxDirectoryDialog {
  params: SandboxDirectoryDialogParams = new SandboxDirectoryDialogParams(
    new OhosLocalDirectoryAccess(''), null, (): void => {});
  @State private path: string = '';
  @State private directories: Array<string> = [];
  @State private writable: boolean = false;
  @State private error: string = '';
  @State private retryPath: string = '';
  @State private busy: boolean = true;
  @State private newName: string = '';
  @State private creating: boolean = false;

  /// Opens the requested native directory after the dialog has been attached.
  aboutToAppear(): void {
    this.open(this.params.initialDirectory ?? this.params.access.root);
  }

  /// Keeps the last verified directory visible when a navigation fails.
  private open(path: string): void {
    this.busy = true;
    this.error = '';
    this.retryPath = '';
    this.params.access.list(path).then((listing): void => {
      this.path = listing.path;
      this.directories = listing.directories;
      this.writable = listing.writable;
      this.busy = false;
    }).catch((error: Error): void => {
      this.error = `${error}`;
      this.retryPath = path;
      this.busy = false;
    });
  }

  /// Confirms only a directory that still exists and remains writable.
  private select(): void {
    const path = this.path;
    this.busy = true;
    this.retryPath = '';
    this.params.access.list(path).then((listing): void => {
      if (!listing.writable) throw new Error('Directory is not writable');
      this.params.complete(listing.path);
    }).catch((error: Error): void => {
      this.error = `${error}`;
      this.retryPath = path;
      this.busy = false;
    });
  }

  /// Creates one validated folder in the currently displayed directory.
  private create(): void {
    this.busy = true;
    this.retryPath = '';
    this.params.access.create(this.path, this.newName).then((listing): void => {
      this.newName = '';
      this.creating = false;
      this.open(listing.path);
    }).catch((error: Error): void => {
      this.error = `${error}`;
      this.busy = false;
    });
  }

  /// Renders the app-owned path, folder navigation, creation, and confirmation controls.
  build() {
    Column({ space: 12 }) {
      Text('选择文件夹').fontSize(20).fontWeight(FontWeight.Medium)
      Text('应用私有存储').fontSize(13)
      Text(this.path).fontSize(12).maxLines(3).textOverflow({ overflow: TextOverflow.Ellipsis })
      if (this.error.length > 0) {
        Text(this.error).fontColor(Color.Red).fontSize(12)
      }
      if (this.retryPath.length > 0) {
        Button('重试').enabled(!this.busy).onClick((): void => this.open(this.retryPath))
      }
      List({ space: 4 }) {
        ForEach(this.directories, (name: string) => {
          ListItem() {
            Row() {
              Text(`📁  ${name}`).fontSize(16).layoutWeight(1)
              Text('›').fontSize(24)
            }.width('100%').padding(10).enabled(!this.busy).onClick((): void => this.open(`${this.path}/${name}`))
          }
        }, (name: string): string => name)
      }.height(260).width('100%')
      if (this.creating) {
        Row({ space: 8 }) {
          TextInput({ placeholder: '文件夹名称', text: this.newName })
            .layoutWeight(1).onChange((value: string): void => { this.newName = value; })
          Button('创建').enabled(!this.busy && this.newName.length > 0).onClick((): void => this.create())
        }
      }
      Row({ space: 8 }) {
        Button('返回').enabled(!this.busy && this.path !== this.params.access.root)
          .onClick((): void => this.open(this.path.length > 0
            ? this.path.substring(0, this.path.lastIndexOf('/')) : this.params.access.root))
        Button('新建').enabled(!this.busy && this.writable).onClick((): void => { this.creating = !this.creating; })
        Button('取消').onClick((): void => this.params.complete(null))
        Button('使用').enabled(!this.busy && this.writable).onClick((): void => this.select())
      }.width('100%').justifyContent(FlexAlign.SpaceBetween)
    }.padding(20).width('100%')
  }
}
