# 移动端接收文件附件

Android 的“分享给 Operit2”和“使用 Operit2 打开”，以及 iOS 的文件打开入口，都将文件交给主窗口当前对话的附件上传流程。只添加附件，不发送消息。多文件操作按批次串行处理，保留文件名，使用现有附件保留大小限制和远端对话上传路径。

Android 注册 `ACTION_SEND`、`ACTION_SEND_MULTIPLE`、`ACTION_VIEW`，在发送方授予临时读取权限期间将内容复制到应用缓存，再通过 `operit/incoming_files` 的有界读取接口上传。`MainActivity` 同时处理启动 intent 和 `onNewIntent`。输入关闭时释放句柄并删除缓存副本。

Android 主界面使用 `singleTask` 和 `${applicationId}` 任务亲和性。外部应用分享或打开文件时，系统将 Operit2 自己的任务带到前台；已有主界面通过 `onNewIntent` 接收文件，冷启动通过 `onCreate` 接收。这样不会因在来源应用的任务栈内创建另一个 Flutter 主界面，导致来源应用的最近任务卡片显示 Operit2。正式版、Debug 版和 Module 版使用各自的 application ID 隔离任务。

iOS 注册 `public.data`、`public.content` 文档类型，并处理 Scene 的首次 URL 和运行中 URL。主应用和 `ShareExtension` 将文件复制到 App Group 收件箱，完成整批复制后原子发布。文件提供者的临时 URL 和 security scope 在复制完成之前保持有效；文件内容不通过 MethodChannel 整体传输。主应用在启动、恢复前台或收到扩展发布通知时读取新批次，成功或失败结束上传后清理对应输入。

分享扩展使用公开扩展 API，不主动拉起主应用。分享完成后提示用户打开 Operit2；应用回到前台后自动添加附件。App Group 内已发布的文件可以跨进程启动保留。主应用与其他应用并排显示时，扩展的发布通知也可直接唤醒主应用内部的接收队列。

## iOS 签名配置

- 主应用 Bundle ID：`app.operit`。
- 分享扩展 Bundle ID：`app.operit.ShareExtension`。
- 两者的 App Group：`group.app.operit.incoming`，由 Xcode 的 `OPERIT_INCOMING_APP_GROUP` 构建设置统一传入 Info.plist 和 entitlements。
- Apple Developer 中需要注册扩展 App ID，并为两个 App ID 启用同一个 App Group。现有主应用的手动分发 provisioning profile 需要包含这个权限；分享扩展也需要自己的 provisioning profile。Xcode 工程内的扩展使用 Automatic signing。
- `ShareExtension` 已作为 Runner 的依赖并嵌入 `PlugIns`，版本号取自 Flutter 生成配置。修改应用标识时，同时修改扩展标识和 App Group，并更新签名配置。

## 验证

在 `apps/flutter/app` 中执行：

```text
fvm flutter test --no-pub test/incoming_attachment_test.dart test/streamed_file_attachment_test.dart test/shared_video_input_test.dart
fvm dart analyze lib/main.dart lib/core/host/IncomingAttachmentService.dart lib/ui/features/chat/screens/AIChatScreen.dart lib/ui/main/screens/OperitMainScreen.dart test/incoming_attachment_test.dart ../thirdparty/operit_folder_access/lib
```

自动化测试覆盖启动时排队、等待可用对话、批次串行执行、对话切换期间暂停投递、旧界面销毁不影响新接收者、Android/iOS 适配器的启动与运行中事件、实际附件上传接口、有界读取和输入释放。现有流式上传测试继续验证上传取消、大小限制和失败释放。

设备验收需要安装包含本次原生修改的新包：

1. Android 文件管理器选择一个 PDF，使用 Operit2 打开；检查当前对话出现待发送附件。分别在应用关闭和已运行时操作。
2. Android 多选图片和文档，分享给 Operit2；检查文件数量、文件名、内容以及附件预览。
3. iOS“文件”中打开文档并选择 Operit2，验证应用关闭和已运行两种情况。
4. iOS 分享面板选择 Operit2，等待扩展显示保存完成，再打开主应用；检查同一批文件只添加一次。另测主应用未启动时分享、重启主应用后接收，以及 iPad 并排显示。
5. 接收过程中切换对话，确认不会把旧对话的未完成上传附加到新对话；确认分享操作本身不发送消息。
6. 测试无权读取的提供者、超出附件保留限制的文件和多个同名文件，确认显示实际错误且不覆盖原文件。
7. Android 分别在 Operit2 未启动、位于后台、连续接收分享时，从文件管理器执行“分享”和“打开”。记录分享前后 `adb shell dumpsys activity activities` 中的任务 ID：Operit2 应位于自己的任务，已运行时复用原主界面；来源应用任务中不应出现 Operit2 的 `MainActivity`。在最近任务中切回来源应用，确认仍显示其原界面；附件应每次只添加一份，原对话状态应保留。另测系统返回导航及 Debug/Module 与正式版同时安装时的任务隔离。

## Android 视频分享

Android 8.1 起，分享视频到聊天时可以保留原文件、取消，或者在本地抽取最多 12 帧，生成带采样时间的 JPEG 图片。每个视频单独确认。图片不包含声音，时间是近似值，帧之间的事件可能缺失。不会自动发送消息。适用于接受图片但不支持直接传入视频的模型，包括通过 ChatGPT 连接的 Codex。解码失败时不会改为上传原始文件。

首次设置和工具设置使用当前界面语言显示内置权限说明，未知权限继续使用主机提供的文本。

切换语言后，已安装和内置扩展的名称与说明优先使用清单中的地区或语言翻译。缺失时依次使用默认文本、英语和中文。工作区、用量统计和主题选择器也使用当前界面语言。
