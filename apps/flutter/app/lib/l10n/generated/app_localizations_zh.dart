// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Chinese (`zh`).
class AppLocalizationsZh extends AppLocalizations {
  AppLocalizationsZh([String locale = 'zh']) : super(locale);

  @override
  String get terminalProfileSelect => '选择终端配置';

  @override
  String get terminalProfilesUnavailable => '当前设备没有可用的终端。';

  @override
  String get terminalImplementationNative => '本机终端';

  @override
  String get terminalImplementationProot => 'PRoot Linux 终端';

  @override
  String get terminalImplementationAndroidSystem => 'Android 系统终端';

  @override
  String get terminalImplementationChroot => 'Chroot（需要 Root）';

  @override
  String get terminalImplementationTermux => 'Termux';

  @override
  String get terminalProfileDirectoryMode => '起始目录';

  @override
  String get terminalProfileDirectoryHome => 'Termux 主目录';

  @override
  String get terminalProfileDirectoryWorkspace => '工作区（共享存储）';

  @override
  String get terminalProfileTermuxSetup =>
      '打开 Termux，运行 pkg install --no-install-recommends python。在 ~/.termux/termux.properties 中设置 allow-external-apps = true，运行 termux-reload-settings，再到 Android 设置里允许 Operit 在 Termux 中运行命令。';

  @override
  String get terminalImplementationQemu => 'QEMU Linux 模拟终端';

  @override
  String get terminalImplementationArm64 => 'Linux ARM64 模拟终端';

  @override
  String get terminalImplementationSystem => '系统终端';

  @override
  String get terminalImplementationBrowser => '浏览器 Linux 虚拟机';

  @override
  String get terminalInterpreterShell => 'Shell 命令行';

  @override
  String terminalBuiltinMacNative(String interpreter) {
    return 'macOS 本机 $interpreter 终端';
  }

  @override
  String get settingsModelProviderAccounts => '账号';

  @override
  String get settingsModelProviderAccountsHint => '每个账号一把 Key，请求在启用的账号间轮换使用。';

  @override
  String get settingsModelPoolStopUsing => '停用这个 Key';

  @override
  String get settingsModelPoolUseToo => '也使用这个 Key';

  @override
  String terminalBuiltinMacSandbox(String interpreter) {
    return 'macOS 沙箱 $interpreter 终端';
  }

  @override
  String get terminalBuiltinAndroidLinux => 'Android PRoot Linux Bash 终端';

  @override
  String get terminalBuiltinAndroidSystem => 'Android 系统 Shell 终端';

  @override
  String get terminalBuiltinLinux => 'Linux 本机 Bash 终端';

  @override
  String get terminalBuiltinPosix => 'POSIX 本机 Bash 终端';

  @override
  String get terminalBuiltinPrivileged => '系统特权 sh 终端';

  @override
  String get terminalBuiltinPowerShellDownload => 'PowerShell 7 终端';

  @override
  String get terminalBuiltinPowerShell => 'Windows 内置 PowerShell 7 终端';

  @override
  String get terminalBuiltinWindowsBash => 'Windows 内置 Bash 终端';

  @override
  String get terminalBuiltinArm64 => 'Linux ARM64 模拟终端';

  @override
  String get terminalBuiltinIosSystem => 'iOS 系统 sh 终端';

  @override
  String get terminalBuiltinOhosLinux => 'OpenHarmony QEMU Linux 模拟终端';

  @override
  String get terminalBuiltinOhosSystem => 'OpenHarmony 系统 sh 终端';

  @override
  String get terminalBuiltinBrowser => '浏览器 Linux 虚拟机终端';

  @override
  String get terminalProfilesTitle => '终端配置';

  @override
  String get terminalProfilesDescription =>
      '为当前设备添加终端配置并选择默认项。工作区和 AI 新建的终端会话共用此设置；已有会话继续使用原来的环境。';

  @override
  String get terminalProfileAdd => '添加终端配置';

  @override
  String get terminalProfileEdit => '编辑终端配置';

  @override
  String get terminalProfileDelete => '删除终端配置';

  @override
  String get terminalProfileDeleteDescription =>
      '仅删除启动配置，保留 Linux 系统及其中的文件，不会释放系统占用的空间。已经运行的会话会继续保留。默认配置需要先切换到其他配置才能删除。';

  @override
  String get terminalDistributionStorageTitle => '已安装的 Linux 发行版';

  @override
  String get terminalDistributionStorageDescription =>
      '管理当前设备下载的 Linux 系统。删除终端配置后保留的系统也会显示在这里。';

  @override
  String get terminalDistributionStorageEmpty => '没有已下载的 Linux 系统。';

  @override
  String get terminalDistributionOrphan => '未关联终端配置的 Linux 系统';

  @override
  String get terminalDistributionOpenDirectory => '打开系统目录';

  @override
  String get terminalDistributionUninstall => '卸载并释放空间';

  @override
  String get terminalDistributionUninstallDescription =>
      '将永久删除这个 Linux 系统及其中的用户文件，并移除所有关联的终端配置。卸载前请关闭所有终端会话。';

  @override
  String terminalDistributionLinkedProfiles(String names) {
    return '关联的终端配置：$names';
  }

  @override
  String get terminalDistributionChangeDefault =>
      '这个系统正在用作默认终端。请先选择其他默认配置，再卸载。';

  @override
  String get terminalDistributionDownloadCache => '下载缓存';

  @override
  String get terminalDistributionClearCache => '清理缓存';

  @override
  String get terminalDistributionClearCacheDescription =>
      '删除失败或取消后保留的下载文件，已安装的系统不受影响。再次安装时需要重新下载。正在安装时无法清理缓存。';

  @override
  String get terminalProfileName => '配置名称';

  @override
  String get terminalProfileNameRequired => '请输入配置名称';

  @override
  String get terminalProfileImplementation => '终端实现与解释器';

  @override
  String get terminalProfileRootfs => '根文件系统目录';

  @override
  String get terminalProfileChrootRootfsHelp =>
      '需要授予 Operit Root 权限，并填写可信 Linux 根文件系统的绝对路径，其中须包含 /bin/bash。';

  @override
  String get terminalProfileRootfsRequired => '请输入根文件系统路径。';

  @override
  String get terminalProfileMounts => '目录挂载';

  @override
  String get terminalProfileAddMount => '添加挂载';

  @override
  String get terminalProfileMountSource => '宿主目录';

  @override
  String get terminalProfileMountTarget => '终端内目录';

  @override
  String get terminalProfileMountPathRequired => '请输入目录路径。';

  @override
  String get terminalProfileRootfsHelp =>
      '填写当前设备可访问的、已解压的同架构 Linux 根文件系统绝对路径，例如 Ubuntu。Android 需要包含 /bin/bash，OpenHarmony 需要包含 /bin/sh。留空使用内置环境。';

  @override
  String get terminalProfileExecutable => '解释器可执行文件路径';

  @override
  String get terminalProfileArguments => '启动器参数（JSON 数组）';

  @override
  String get terminalProfileArgumentsHelp =>
      '例如 [\"--login\"]。启动参数放在应用管理的交互参数之前；设置启动参数时需要填写程序路径。PowerShell 5 和 7 可以分别添加为独立配置。';

  @override
  String get terminalProfileArgumentsError =>
      '请输入字符串组成的 JSON 数组，例如 [\"--login\"]';

  @override
  String get terminalProfileNoOptions => '此终端由当前平台管理，可选择为默认终端；宿主未开放额外启动参数。';

  @override
  String get chatPromoteToRoot => '提升为主对话';

  @override
  String get workspaceUnsavedChangesTitle => '有未保存的修改';

  @override
  String get workspaceUnsavedChangesMessage => '关闭此文件前，要保存你的修改吗？';

  @override
  String get workspaceDiscardChanges => '放弃修改';

  @override
  String get askOperitHint => '向 Operit 提问';

  @override
  String get aiChat => 'AI聊天';

  @override
  String get fullscreenInput => '全屏输入';

  @override
  String get noticeExpand => '展开全文';

  @override
  String get noticeCollapse => '收起';

  @override
  String get expandInput => '展开输入框';

  @override
  String get collapseInput => '收起输入框';

  @override
  String get settings => '设置';

  @override
  String get packageManager => '包管理';

  @override
  String get market => '市场';

  @override
  String get addAttachment => '添加附件';

  @override
  String get attachmentPhoto => '照片';

  @override
  String get attachmentCamera => '拍照';

  @override
  String get attachmentFile => '文件';

  @override
  String get attachmentScreenContent => '屏幕内容';

  @override
  String get attachmentNotifications => '当前通知';

  @override
  String get attachmentLocation => '当前位置';

  @override
  String get attachmentPackage => '包';

  @override
  String get attachmentPackageSelectTitle => '选择包';

  @override
  String get attachmentPackageEmpty => '暂无可用包';

  @override
  String get attachmentPackageSearchPlaceholder => '搜索包名、描述';

  @override
  String get attachmentPackageSearchEmpty => '没有匹配的包';

  @override
  String get attachmentPackageKindPackage => '包';

  @override
  String get attachmentPackageKindSkill => '技能';

  @override
  String get attachmentPackageKindMcp => 'MCP';

  @override
  String get attachmentCameraUnavailable => '当前 Flutter 端没有相机采集能力';

  @override
  String get clearSearch => '清空搜索';

  @override
  String chatPendingQueueTitle(int count) {
    return '待发送消息（$count）';
  }

  @override
  String get chatQueueAddMessage => '加入队列';

  @override
  String get chatQueueAdded => '已加入发送队列';

  @override
  String get chatSendOptions => '选择发送方式';

  @override
  String get chatQueueAddMessageDescription => '当前回复结束后自动发送（默认）';

  @override
  String get chatGuideCurrentTurn => '引导当前对话';

  @override
  String get chatGuideCurrentTurnDescription => '不打断当前任务，在后续模型请求中生效';

  @override
  String get chatInterruptAndSend => '打断并发送';

  @override
  String get chatInterruptAndSendDescription => '停止当前回复，立即发送这条消息';

  @override
  String get chatGuidanceAccepted => '已添加引导，将在后续模型请求中生效';

  @override
  String get chatGuidanceTextOnly => '引导仅支持文本，请先移除附件和回复目标。';

  @override
  String get chatQueueWithdrawToEditor => '撤回到编辑框';

  @override
  String get chatPleaseCreateNewChat => '请新建对话';

  @override
  String get cancel => '取消';

  @override
  String get send => '发送';

  @override
  String get model => '模型';

  @override
  String get processingInput => '正在处理输入...';

  @override
  String get processingMessage => '正在处理消息...';

  @override
  String get connectingAiService => '正在连接 AI 服务...';

  @override
  String get receivingAiResponse => '正在接收 AI 响应...';

  @override
  String get receivingToolResultAiResponse => '正在接收工具执行后的 AI 响应...';

  @override
  String get summarizingMemories => '正在总结记忆...';

  @override
  String get summaryGenerating => '正在生成总结...';

  @override
  String get summaryStageCore => '正在整理核心任务...';

  @override
  String get summaryStageConstraints => '正在整理用户需求与约束...';

  @override
  String get summaryStageFiles => '正在整理关键文件与代码...';

  @override
  String get summaryStageErrors => '正在整理错误与修复...';

  @override
  String get summaryStageInteraction => '正在整理互动与设定...';

  @override
  String get summaryStageNext => '正在整理下一步...';

  @override
  String get summaryStageFormatting => '正在调整总结格式...';

  @override
  String get chatCompressingHistory => '正在压缩历史记录...';

  @override
  String get executingPlan => '正在执行计划...';

  @override
  String executingTool(String toolName) {
    return '正在执行工具: $toolName';
  }

  @override
  String processingToolResult(String toolName) {
    return '正在处理工具结果: $toolName';
  }

  @override
  String get statusWarningAiErrorSummary => 'AI犯了一个错误';

  @override
  String get statusWarningAiErrorDetailTitle => 'AI错误原因';

  @override
  String get toolRunning => '工具执行中...';

  @override
  String toolRunningWithName(String toolName) {
    return '$toolName: 工具执行中...';
  }

  @override
  String toolStatusWithName(String toolName, String message) {
    return '$toolName: $message';
  }

  @override
  String get close => '关闭';

  @override
  String get windowMinimize => '最小化';

  @override
  String get windowMaximizeRestore => '最大化或还原';

  @override
  String get workspaceCloseOtherTabs => '关闭其他';

  @override
  String get workspaceDockDropTarget => '拖到工作区';

  @override
  String get workspaceOpenWith => '打开方式';

  @override
  String get workspaceBuiltInPreview => '内置预览';

  @override
  String get workspacePluginUnsavedChanges => '请先在编辑器中保存，或放弃未保存的修改。';

  @override
  String get workspaceCloseTabsToRight => '关闭右侧';

  @override
  String get workspaceCloseAllTabs => '关闭全部';

  @override
  String get commonExpand => '展开';

  @override
  String get commonCollapse => '收起';

  @override
  String get create => '创建';

  @override
  String get save => '保存';

  @override
  String get delete => '删除';

  @override
  String get search => '搜索';

  @override
  String get loading => '加载中';

  @override
  String get toolApprovalTitle => '工具权限申请';

  @override
  String get toolApprovalToolLabel => '工具';

  @override
  String get toolApprovalActionLabel => '操作';

  @override
  String get toolApprovalDeny => '拒绝';

  @override
  String get toolApprovalAllowOnce => '允许本次';

  @override
  String get toolApprovalAlwaysAllow => '本次会话中始终允许';

  @override
  String get renameConversationTitle => '编辑标题';

  @override
  String get newTitleLabel => '新标题';

  @override
  String get deleteConversationTitle => '确认删除对话';

  @override
  String deleteConversationMessage(String title) {
    return '删除 “$title”？';
  }

  @override
  String get chatHistory => '聊天记录';

  @override
  String get editTitle => '编辑标题';

  @override
  String get moveUp => '上移';

  @override
  String get moveDown => '下移';

  @override
  String get pin => '置顶';

  @override
  String get unpin => '取消置顶';

  @override
  String get lock => '锁定';

  @override
  String get unlock => '解锁';

  @override
  String get chatLockedCannotDelete => '该聊天已锁定，无法删除';

  @override
  String get messageLocatorTitle => '消息定位';

  @override
  String messageLocatorCurrent(int current, int total) {
    return '当前 $current / $total';
  }

  @override
  String get messageLocatorSearchHint => '搜索消息内容';

  @override
  String get messageLocatorInstruction => '滚动列表或搜索后跳转到指定消息';

  @override
  String messageLocatorResultCount(int count) {
    return '$count 条结果';
  }

  @override
  String get messageLocatorSearchMessages => '搜索消息';

  @override
  String get messageLocatorViewFavorites => '查看收藏';

  @override
  String get messageLocatorAll => '全部';

  @override
  String get messageLocatorFavorites => '收藏';

  @override
  String get messageLocatorNoFavorites => '还没有收藏的消息';

  @override
  String get messageLocatorLoadFailed => '暂时无法加载消息，请重试';

  @override
  String messageTransformFailed(String error) {
    return '消息显示处理失败：$error';
  }

  @override
  String get messageLocatorFavoriteFailed => '收藏更新失败，请重试';

  @override
  String get messageLocatorAddFavorite => '收藏消息';

  @override
  String get messageLocatorRemoveFavorite => '取消收藏';

  @override
  String get messageLocatorNoMatches => '没有匹配的消息';

  @override
  String get messageSenderUser => '用户';

  @override
  String get messageSenderSummary => '总结';

  @override
  String get historyDialogSummary => '历史对话摘要';

  @override
  String get confirmDeleteSummary => '删除摘要';

  @override
  String get confirmDeleteSummaryMessage => '确定要删除这条摘要吗？';

  @override
  String get messageSenderSystem => '系统';

  @override
  String get messageSenderThinking => '思考';

  @override
  String get thinkingProcess => '思考过程';

  @override
  String thinkingToolsGroupTitleWithCount(int count) {
    return '思考与工具调用（$count）';
  }

  @override
  String toolsGroupTitleWithCount(int count) {
    return '工具调用（$count）';
  }

  @override
  String get searchGroupTitle => '搜索';

  @override
  String get searchSources => '搜索来源';

  @override
  String get thinkingSearchGroupTitle => '思考并搜索';

  @override
  String thinkingSearchToolsGroupTitleWithCount(int count) {
    return '思考、搜索并调用工具（$count）';
  }

  @override
  String get messageSenderOther => '其他';

  @override
  String get hiddenUserMessage => '隐藏的用户消息';

  @override
  String get autoTriggeredUserMessage => '自动触发';

  @override
  String get workspaceSetupTitle => '设置工作区';

  @override
  String get workspaceSetupSubtitle => '为您的AI项目提供一个专属的文件环境';

  @override
  String get workspaceCreateTitle => '创建工作区';

  @override
  String get workspaceCreateDescription => '创建一个指定名字的工作区';

  @override
  String get workspaceNameLabel => '工作区名称';

  @override
  String get workspaceNameHint => '请输入工作区名称';

  @override
  String get workspaceBindExistingTitle => '选择工作区';

  @override
  String get workspacePickLocalFolder => '选择本机文件夹';

  @override
  String get workspaceBindExistingDescription => '绑定已有工作区';

  @override
  String get workspaceAddFolderTitle => '添加文件夹';

  @override
  String get workspaceAddFolderDescription => '把另一个文件夹挂进当前工作区';

  @override
  String get workspaceProjectTypeDialogTitle => '选择语言类型';

  @override
  String get workspaceProjectTypeDialogDescription => '请选择要创建的默认工作区类型';

  @override
  String get workspaceUnbindTitle => '从当前对话移除项目';

  @override
  String get workspaceUnbindDescription => '解除当前会话的关联，保留工作区文件';

  @override
  String get workspaceUnbindConfirmation =>
      '确定解除当前会话与工作区的绑定吗？工作区和文件都会保留，不影响其他会话，之后可以重新绑定工作区。';

  @override
  String get workspaceUnbindFailed => '解除绑定失败，请重试。';

  @override
  String get workspaceUnbindChanged => '当前会话或工作区已切换，请取消后重试。';

  @override
  String get workspaceBindDialogTitle => '选择已有工作区';

  @override
  String get workspacePathLabel => '已选工作区';

  @override
  String get workspaceEnvLabel => '工作区环境';

  @override
  String get optionalHint => '可留空';

  @override
  String get workspacePathRequired => '请选择工作区文件夹';

  @override
  String get bind => '绑定';

  @override
  String get workspaceProjectBlankTitle => '空白工作区';

  @override
  String get workspaceProjectBlankDescription => '仅创建一个空的工作区目录，不包含任何模板文件';

  @override
  String get workspaceProjectOfficeTitle => '办公文档';

  @override
  String get workspaceProjectOfficeDescription => '用于文档编辑、文件处理和通用办公任务';

  @override
  String get workspaceProjectWebTitle => 'Web 项目';

  @override
  String get workspaceProjectWebDescription =>
      '适用于网页开发，支持 HTML/CSS/JavaScript，自动启动本地服务器';

  @override
  String get workspaceProjectAndroidTitle => 'Android 项目';

  @override
  String get workspaceProjectAndroidDescription =>
      '适用于 Android 工程开发，包含 Gradle 常用任务快捷按钮';

  @override
  String get workspaceProjectFlutterTitle => 'Flutter 项目';

  @override
  String get workspaceProjectFlutterDescription =>
      '适用于 Flutter 跨平台开发，内置当前稳定版应用模板和常用命令';

  @override
  String get workspaceProjectNodeTitle => 'Node.js 项目';

  @override
  String get workspaceProjectNodeDescription =>
      '适用于 Node.js 后端开发，提供 npm 命令快捷按钮';

  @override
  String get workspaceProjectTypeScriptTitle => 'TypeScript 项目';

  @override
  String get workspaceProjectTypeScriptDescription =>
      'TypeScript + pnpm，支持类型安全开发和 tsc watch 实时编译';

  @override
  String get workspaceProjectPythonTitle => 'Python 项目';

  @override
  String get workspaceProjectPythonDescription =>
      '适用于 Python 开发，支持 pip 和 HTTP 服务器';

  @override
  String get workspaceProjectJavaTitle => 'Java 项目';

  @override
  String get workspaceProjectJavaDescription =>
      '适用于 Java 开发，支持 Gradle 和 Maven 构建';

  @override
  String get workspaceProjectGoTitle => 'Go 项目';

  @override
  String get workspaceProjectGoDescription => '适用于 Go 开发，提供 go mod 和 build 命令';

  @override
  String get version => '版本';

  @override
  String get author => '作者';

  @override
  String get entry => '入口';

  @override
  String get source => '来源';

  @override
  String get category => '分类';

  @override
  String get defaultStatus => '默认状态';

  @override
  String get builtIn => '内置';

  @override
  String get external => '外部';

  @override
  String get enabledByDefault => '默认启用';

  @override
  String get disabledByDefault => '默认停用';

  @override
  String get toolPkgResources => 'ToolPkg 资源';

  @override
  String resourcesCount(int count) {
    return '资源 $count';
  }

  @override
  String uiModulesCount(int count) {
    return 'UI 模块 $count';
  }

  @override
  String navigationEntriesCount(int count) {
    return '导航入口 $count';
  }

  @override
  String desktopWidgetsCount(int count) {
    return '桌面小部件 $count';
  }

  @override
  String workflowTemplatesCount(int count) {
    return 'Workflow 模板 $count';
  }

  @override
  String workspaceTemplatesCount(int count) {
    return 'Workspace 模板 $count';
  }

  @override
  String get pluginConfiguration => '插件配置';

  @override
  String get subpackages => '子包';

  @override
  String get toolPkgNoSubpackages => '此 ToolPkg 未声明子包';

  @override
  String subpackageToolCount(String packageName, int count) {
    return '$packageName · $count 工具';
  }

  @override
  String get workflowTemplates => 'Workflow 模板';

  @override
  String get workspaceTemplates => 'Workspace 模板';

  @override
  String get disable => '停用';

  @override
  String get enable => '启用';

  @override
  String get environmentVariables => '环境变量';

  @override
  String get packageConfigureEnvironmentVariables => '配置环境变量';

  @override
  String get packageNoEnvironmentVariables => '当前已启用的工具包没有声明需要的环境变量。';

  @override
  String get packageEnvironmentOptional => '可选';

  @override
  String get packageEnvironmentInputRequired => '输入值（必需）';

  @override
  String get packageEnvironmentInputOptional => '输入值（可选）';

  @override
  String packageEnvironmentDefault(String value) {
    return '默认: $value';
  }

  @override
  String get required => '必填';

  @override
  String get states => '状态';

  @override
  String stateToolSummary(String condition, int toolCount, int excludeCount) {
    return '$condition · $toolCount 工具 · 排除 $excludeCount';
  }

  @override
  String get inherit => '继承';

  @override
  String get tools => '工具';

  @override
  String get packageNoTools => '此包未声明工具';

  @override
  String get permissionsTitle => '权限';

  @override
  String get clear => '清空';

  @override
  String get noPermissionRecords => '还没有权限记录';

  @override
  String get allow => '允许';

  @override
  String get deny => '拒绝';

  @override
  String get camera => '摄像头';

  @override
  String get microphone => '麦克风';

  @override
  String get protectedMedia => '受保护媒体';

  @override
  String get midiDevice => 'MIDI 设备';

  @override
  String get browserPermissionRequestTitle => '网页权限请求';

  @override
  String chatSpeechInputFailed(Object error) {
    return '语音输入失败：$error';
  }

  @override
  String get chatSpeechInputConfigurationRequired =>
      '请先在设置 > 模型与 AI 中添加并选中一个语音识别配置。';

  @override
  String get chatSpeechNoTextRecognized => '未识别到文本';

  @override
  String get chatVoiceListening => '正在聆听…';

  @override
  String get chatVoiceStopListening => '停止录音';

  @override
  String get chatVoiceThinking => '识别中';

  @override
  String get history => '历史记录';

  @override
  String get bookmarks => '收藏夹';

  @override
  String get downloads => '下载';

  @override
  String get browserDownloadsAll => '全部';

  @override
  String get browserDownloadStorageHint =>
      '文件保存在浏览器所在设备的下载目录中。打开文件时会先复制到当前工作区，也可以直接保存到工作区。';

  @override
  String get browserDownloadWorkspaceTarget => '保存到当前工作区：';

  @override
  String get browserDownloadSaveToWorkspace => '保存到工作区';

  @override
  String get browserDownloadInterrupted => '下载已中断，请重新下载';

  @override
  String get scripts => '脚本';

  @override
  String get zoom => '缩放';

  @override
  String get zoomIn => '放大';

  @override
  String get zoomOut => '缩小';

  @override
  String get desktopMode => '桌面模式';

  @override
  String get clearLocalStorage => '清理本地存储';

  @override
  String get searchHistory => '搜索历史';

  @override
  String get noDownloadTasks => '还没有下载任务';

  @override
  String get openFile => '打开文件';

  @override
  String get openInOtherApp => '用其他应用打开';

  @override
  String get workspaceFileOpening => '正在打开文件…';

  @override
  String get workspaceFileOpenTimedOut => '打开文件超时，请重试。';

  @override
  String get openLocation => '打开位置';

  @override
  String get retry => '重试';

  @override
  String get removeRecord => '移除记录';

  @override
  String get pending => '等待';

  @override
  String get completed => '完成';

  @override
  String get failed => '失败';

  @override
  String get back => '后退';

  @override
  String get forward => '前进';

  @override
  String get stop => '停止';

  @override
  String get refresh => '刷新';

  @override
  String get home => '主页';

  @override
  String get newTab => '新建标签页';

  @override
  String get openExternalApplication => '打开外部应用';

  @override
  String get browserExternalNavigationFailed =>
      '无法打开此链接。可能未安装对应应用、链接无效，或系统拒绝了打开请求。';

  @override
  String get open => '打开';

  @override
  String get ok => '确定';

  @override
  String get webPage => '网页';

  @override
  String get tabs => '标签页';

  @override
  String get noBookmarks => '还没有收藏';

  @override
  String get removeBookmark => '取消收藏';

  @override
  String get addBookmark => '收藏';

  @override
  String get menu => '菜单';

  @override
  String get siteData => '站点数据';

  @override
  String get clearAllWebViewCookies => '清除所有 WebView Cookie';

  @override
  String get clearCookies => '清除 Cookie';

  @override
  String get noData => '没有数据';

  @override
  String get local => '本地';

  @override
  String get pageLoadFailed => '页面加载失败';

  @override
  String get pause => '暂停';

  @override
  String get resume => '恢复';

  @override
  String get paused => '暂停';

  @override
  String get cancelled => '取消';

  @override
  String get downloading => '正在下载';

  @override
  String savedTo(String path) {
    return '已保存到 $path';
  }

  @override
  String get sslCertificateError => 'SSL 证书错误';

  @override
  String get edit => '编辑';

  @override
  String get files => '文件';

  @override
  String get terminal => '终端';

  @override
  String get browser => '浏览器';

  @override
  String get filePreview => '文件预览';

  @override
  String get workspaceBoundTitle => '已绑定工作区';

  @override
  String get selectFile => '选择文件';

  @override
  String get selectFileDescription => '从工作区里选择要查看、编辑或交给 AI 的文件';

  @override
  String get openTerminal => '打开终端';

  @override
  String get openTerminalDescription => '进入当前工作区的命令行';

  @override
  String get openBrowser => '打开浏览器';

  @override
  String get openBrowserDescription => '打开完整浏览器会话、项目预览和网页自动化';

  @override
  String get noWorkspaceBound => '当前对话还没有绑定工作区。';

  @override
  String get terminalSessionPlaceholder => '这里会显示当前工作区的终端会话。';

  @override
  String get emptyFolder => '这个文件夹是空的';

  @override
  String get imagePreview => '图片预览';

  @override
  String get audioPreview => '音频预览';

  @override
  String get videoPreview => '视频预览';

  @override
  String get pdfPreview => 'PDF 预览';

  @override
  String get wordPreview => 'Word 预览';

  @override
  String get spreadsheetPreview => '表格预览';

  @override
  String get presentationPreview => '演示文稿预览';

  @override
  String get webPagePreview => '网页预览';

  @override
  String get markdownPreview => 'Markdown 预览';

  @override
  String get textPreview => '文本预览';

  @override
  String get file => '文件';

  @override
  String get unsupportedReadOnlyPreview => '此文件不属于内置只读预览类型。';

  @override
  String get cannotPreview => '无法预览';

  @override
  String get openProjectInFullBrowser => '用完整浏览器打开项目';

  @override
  String get openInBrowser => '在浏览器打开';

  @override
  String get emptySpreadsheet => '表格为空';

  @override
  String get settingsCategoryModelTitle => '模型与 AI';

  @override
  String get settingsCategoryModelSubtitle => '模型、Key、上下文';

  @override
  String get settingsCategoryModelDescription =>
      '配置模型连接，选择聊天模型，并管理思考、上下文和多模态能力。';

  @override
  String get settingsCategoryLocalModelsTitle => '本地模型';

  @override
  String get settingsCategoryLocalModelsSubtitle => 'LLM、下载、STT / TTS';

  @override
  String get settingsCategoryLocalModelsDescription => '管理按需安装的本地模型和推理引擎。';

  @override
  String get settingsCategoryToolsTitle => '工具与权限';

  @override
  String get settingsCategoryToolsSubtitle => 'AI 能力、系统授权、扩展';

  @override
  String get settingsCategoryToolsDescription =>
      '设置 AI 的只读、读写或完整权限，并查看当前设备的系统授权状态。';

  @override
  String get settingsCategoryWorkspaceTitle => '工作区与浏览器';

  @override
  String get settingsCategoryWorkspaceSubtitle => '文件、终端、浏览器';

  @override
  String get settingsCategoryWorkspaceDescription =>
      '管理默认工作区、终端会话、浏览器模式、脚本和网页自动化。';

  @override
  String get settingsCategoryGlobalBehaviorTitle => '全局行为设置';

  @override
  String get settingsCategoryGlobalBehaviorSubtitle => '应用语言、聊天布局与输入交互';

  @override
  String get settingsCategoryGlobalBehaviorDescription =>
      '选择应用语言，设置应用全局的聊天布局、输入与交互行为。';

  @override
  String get settingsCategoryAppearanceTitle => '外观与交互';

  @override
  String get settingsCategoryAppearanceSubtitle => '主题、气泡与交互';

  @override
  String get settingsCategoryAppearanceDescription =>
      '调整全局主题、背景壁纸、聊天气泡样式与信息流交互。';

  @override
  String get settingsCategoryDataTitle => '数据与备份';

  @override
  String get settingsCategoryDataSubtitle => '备份、恢复、存储';

  @override
  String get settingsCategoryDataDescription => '备份和恢复聊天、插件数据及模型配置，并管理存储位置。';

  @override
  String get settingsUsageReportTitle => 'Token 用量报告';

  @override
  String get settingsUsageReportSubtitle => '模型用量、缓存与费用';

  @override
  String get settingsCategoryAccessLinksTitle => '设备空间';

  @override
  String get settingsCategoryAccessLinksSubtitle => '连接、同步、协同';

  @override
  String get settingsCategoryAccessLinksDescription => '管理当前设备空间，连接设备并同步数据和路由。';

  @override
  String get settingsCategoryGroupAssistant => 'AI 与创作';

  @override
  String get settingsCategoryGroupWorkspace => '工作与自动化';

  @override
  String get settingsCategoryGroupExperience => '显示与交互';

  @override
  String get settingsCategoryGroupSystem => '数据与系统';

  @override
  String get settingsGlobalBehaviorChatInputSection => '聊天输入';

  @override
  String get settingsGlobalBehaviorChatLayoutSection => '聊天布局';

  @override
  String get settingsGlobalBehaviorChatScrollNavigatorOnLeft => '消息定位条显示在左侧';

  @override
  String get settingsGlobalBehaviorChatScrollNavigatorOnLeftDescription =>
      '开启后，定位条镜像显示在聊天左侧。默认显示在右侧。';

  @override
  String get settingsGlobalBehaviorEnterSendsMessage => '回车键发送消息';

  @override
  String get settingsGlobalBehaviorEnterSendsMessageDescription =>
      '关闭后，回车键换行。Ctrl+Enter 和展开输入框中的回车键始终换行。';

  @override
  String get settingsGlobalBehaviorLongPastedTextAsAttachment => '将超长粘贴文本转为文件';

  @override
  String get settingsGlobalBehaviorLongPastedTextThreshold => '转换阈值';

  @override
  String settingsGlobalBehaviorLongPastedTextThresholdValue(int count) {
    return '$count 个字符';
  }

  @override
  String get settingsComingSoon => '这个区域会继续接入现有 runtime 能力。当前优先完成模型和工具设置。';

  @override
  String get settingsAdvanced => '高级设置';

  @override
  String get settingsActive => '当前';

  @override
  String get settingsActivate => '设为当前';

  @override
  String get settingsModelCurrentSection => '当前聊天模型';

  @override
  String get settingsModelCurrentChatModel => '聊天使用';

  @override
  String get settingsModelCurrentActive => '当前激活';

  @override
  String get settingsModelMultimodalBadge => '多模态';

  @override
  String get settingsModelNoModels => '暂无模型';

  @override
  String settingsModelProviderModelCount(int count) {
    return '$count 个模型';
  }

  @override
  String get settingsModelSetCurrentActive => '设为当前';

  @override
  String get settingsChatStreamOutput => '流式输出';

  @override
  String get settingsChatStreamOutputDescription => '回复生成时逐步显示内容。';

  @override
  String get settingsModelProfilesSection => '模型档案';

  @override
  String get settingsModelFunctionFollowChat => '跟随聊天';

  @override
  String get settingsModelFunctionFollowChatAll => '全部跟随';

  @override
  String get settingsModelFunctionFollowChatHint => '自动使用当前聊天模型';

  @override
  String get settingsModelFunctionGroupBackground => '后台辅助';

  @override
  String get settingsModelFunctionGroupMain => '主聊天模型';

  @override
  String get settingsModelFunctionGroupMultimodal => '多模态识别';

  @override
  String get settingsModelFunctionMappingsSection => '功能模型分配';

  @override
  String get settingsModelFunctionMappingsDescription =>
      '为聊天、总结、记忆、识图等功能指定使用的模型配置和具体模型。';

  @override
  String get settingsModelFunctionMappingsReset => '全部重置';

  @override
  String get settingsModelFunctionMappingsChange => '更改';

  @override
  String settingsModelFunctionMappingsSelect(String name) {
    return '选择$name模型';
  }

  @override
  String settingsModelFunctionMappingsCurrent(
    String configName,
    String modelName,
  ) {
    return '$configName · $modelName';
  }

  @override
  String settingsModelFunctionMappingsMissing(
    String providerId,
    String modelId,
  ) {
    return '绑定的模型不存在：$providerId · $modelId';
  }

  @override
  String settingsModelDeleteBlocked(String functions) {
    return '该模型正在被这些功能使用，请先更改功能模型分配：$functions';
  }

  @override
  String settingsModelDeleteProviderBlocked(String functions) {
    return '该供应商下的模型正在被这些功能使用，请先更改功能模型分配：$functions';
  }

  @override
  String settingsModelDeleteProviderConfirm(String name, int count) {
    return '确定删除供应商“$name”吗？这会同时删除其中的 $count 个模型。';
  }

  @override
  String get settingsModelDeleteProviderConfirmAction => '删除供应商';

  @override
  String get settingsTtsDeleteProvider => '删除 TTS 供应商';

  @override
  String settingsTtsDeleteProviderConfirm(String name, int count) {
    return '删除 TTS 供应商“$name”及其 $count 个音色配置？';
  }

  @override
  String settingsTtsDeleteProviderFailed(String error) {
    return '删除 TTS 供应商失败：$error';
  }

  @override
  String get settingsTtsCurrentConfigCannotDelete => '当前正在使用的 TTS 配置不能删除';

  @override
  String get settingsModelChatAutoGlmWarning =>
      '禁止使用 AutoGLM 作为对话主模型。对话模型和 UI 控制模型是分离的，请选择其他大模型。';

  @override
  String get settingsModelFunctionChat => '聊天';

  @override
  String get settingsModelFunctionChatDescription => '主对话回复使用的模型。';

  @override
  String get settingsModelFunctionSummary => '总结';

  @override
  String get settingsModelFunctionSummaryDescription => '长上下文自动总结使用的模型。';

  @override
  String get settingsModelFunctionTitleGeneration => '对话标题';

  @override
  String get settingsModelFunctionTitleGenerationDescription =>
      '根据首条消息和附件生成对话标题使用的模型。';

  @override
  String get settingsModelFunctionMemory => '记忆';

  @override
  String get settingsModelFunctionMemoryDescription => '记忆提取、整理和更新使用的模型。';

  @override
  String get settingsModelFunctionUiController => 'UI 控制';

  @override
  String get settingsModelFunctionUiControllerDescription =>
      '界面控制和轻量操作规划使用的模型。';

  @override
  String get settingsModelFunctionTranslation => '翻译';

  @override
  String get settingsModelFunctionTranslationDescription => '翻译文本和本地化内容使用的模型。';

  @override
  String get settingsModelFunctionGrep => '文本检索';

  @override
  String get settingsModelFunctionGrepDescription => '搜索结果筛选和文本匹配判断使用的模型。';

  @override
  String get settingsModelFunctionRoleResponsePlanner => '群聊发言规划';

  @override
  String get settingsModelFunctionRoleResponsePlannerDescription =>
      '群组对话中规划发言角色和顺序使用的模型。';

  @override
  String get settingsModelFunctionImageRecognition => '图片识别';

  @override
  String get settingsModelFunctionImageRecognitionDescription =>
      '图片理解和图片内容提取使用的模型。';

  @override
  String get settingsModelFunctionAudioRecognition => '音频识别';

  @override
  String get settingsModelFunctionAudioRecognitionDescription =>
      '音频理解和音频内容提取使用的模型。';

  @override
  String get settingsModelFunctionVideoRecognition => '视频识别';

  @override
  String get settingsModelFunctionVideoRecognitionDescription =>
      '视频理解和视频内容提取使用的模型。';

  @override
  String get settingsModelFunctionImageUnsupported => '当前模型配置未开启图片直传。';

  @override
  String get settingsModelFunctionAudioUnsupported => '当前模型配置未开启音频直传。';

  @override
  String get settingsModelFunctionVideoUnsupported => '当前模型配置未开启视频直传。';

  @override
  String get settingsModelCreateProfile => '新建模型档案';

  @override
  String get settingsModelEditProfile => '编辑模型档案';

  @override
  String get settingsModelProfileName => '档案名称';

  @override
  String get settingsModelApiEndpoint => 'API 地址';

  @override
  String get settingsModelModelNames => '模型名称';

  @override
  String get settingsModelApiKey => 'API Key';

  @override
  String get settingsModelShowApiKey => '显示 API Key';

  @override
  String get settingsModelHideApiKey => '隐藏 API Key';

  @override
  String get settingsModelCodexLogin => 'ChatGPT 登录';

  @override
  String get settingsModelCodexLoginTitle => '登录 ChatGPT Codex';

  @override
  String get settingsModelCodexLoginDescription =>
      'OpenAI Codex 使用 ChatGPT 订阅登录，不使用 API Key。';

  @override
  String settingsModelCodexSignedIn(String account) {
    return '已登录 $account';
  }

  @override
  String get settingsModelCodexSignedOut => '尚未登录 ChatGPT';

  @override
  String get settingsModelCodexBrowser => '浏览器登录';

  @override
  String get settingsModelCodexDevice => '设备码登录';

  @override
  String get settingsModelCodexWaiting => '正在等待 ChatGPT 授权…';

  @override
  String get settingsModelCodexDeviceInstructions =>
      '在打开的页面输入这个验证码，然后回到 Operit。';

  @override
  String get settingsModelCodexOpenPage => '打开验证页面';

  @override
  String get settingsModelCodexLogout => '退出登录';

  @override
  String settingsModelCodexLoginFailed(String error) {
    return 'ChatGPT 登录失败：$error';
  }

  @override
  String settingsModelApiKeyPoolCount(int count) {
    return '$count 个 Key';
  }

  @override
  String get settingsModelAddApiKey => '添加 Key';

  @override
  String get settingsModelEditApiKey => '编辑 Key';

  @override
  String get settingsModelApiKeyName => 'Key 名称';

  @override
  String get settingsModelApiKeyEnabled => '启用这个 Key';

  @override
  String get settingsModelPoolPaste => '每行粘贴一个 Key，可批量添加。';

  @override
  String get settingsModelPoolNoEligible => '请至少启用一个非空且未标记为不可用的 Key。';

  @override
  String get settingsModelPoolUntested => '未测试';

  @override
  String get settingsModelPoolAvailable => '可用';

  @override
  String get settingsModelPoolUnavailable => '不可用';

  @override
  String get settingsModelPoolClearMarks => '重置 Key 状态';

  @override
  String get settingsModelPoolTest => '测试未检测的 Key';

  @override
  String get settingsModelPoolNeedsModel => '保存供应商并添加模型后，即可测试 Key。';

  @override
  String get settingsModelProviderId => '供应商 ID';

  @override
  String get settingsModelProvidersSection => 'LLM 供应商';

  @override
  String get settingsModelProviderType => '供应商类型';

  @override
  String get settingsModelProviderCategorySubscription => '订阅';

  @override
  String get settingsModelProviderCategoryPlugin => '来自插件';

  @override
  String get settingsModelProviderCategoryPluginEmpty =>
      '安装并启用提供 AI 供应商的插件后，供应商会显示在这里。';

  @override
  String get settingsModelProviderCategoryVendor => '供应商';

  @override
  String get settingsModelProviderCategoryRelay => '中转';

  @override
  String get settingsModelProviderCategoryLocal => '本地';

  @override
  String get settingsModelProviderCategoryCustom => '自定义';

  @override
  String get settingsModelProviderSearch => '搜索供应商';

  @override
  String get settingsModelProviderSearchEmpty => '没有匹配的供应商';

  @override
  String get settingsModelProviderAlreadyAdded => '已添加';

  @override
  String settingsModelProviderAlreadyAddedTitle(Object provider) {
    return '$provider 已添加';
  }

  @override
  String get settingsModelProviderAddAnotherAccount => '添加另一个账号';

  @override
  String settingsModelProviderAddAnotherAccountHint(Object provider) {
    return '新 Key 会加入「$provider」的密钥池，和已有账号一起轮换使用。';
  }

  @override
  String get settingsModelProviderOpenExisting => '打开已有配置';

  @override
  String get settingsModelProviderAddAccountKey => '另一个账号的 API Key';

  @override
  String settingsModelProviderUnavailable(Object provider) {
    return '供应商类型 $provider 不可用，因为对应的 ToolPkg 未启用。';
  }

  @override
  String get settingsModelProviderAuthMethodUnavailable =>
      '已保存的登录方式不再可用。请选择可用的登录方式并保存供应商。';

  @override
  String get settingsModelProviderInvalidNumber => '请输入整数。';

  @override
  String settingsModelProviderAuthTitle(Object provider) {
    return '登录 $provider';
  }

  @override
  String get settingsModelProviderAuthStarting => '正在准备登录…';

  @override
  String get settingsModelProviderAuthBrowserStep => '打开授权页面，然后粘贴供应商返回的代码。';

  @override
  String get settingsModelProviderAuthDeviceStep =>
      '打开验证页面并输入设备码。Operit 会等待授权完成。';

  @override
  String get settingsModelProviderAuthPending => '等待授权…';

  @override
  String get settingsModelProviderAuthPasteCode => '授权代码';

  @override
  String get settingsModelProviderAuthConfirm => '完成登录';

  @override
  String get settingsModelProviderAuthCopyCode => '复制设备码';

  @override
  String get settingsModelProviderAuthCodeCopied => '设备码已复制';

  @override
  String get settingsModelProviderAuthExpired => '此授权会话已过期。';

  @override
  String get settingsModelProviderAuthOpenFailed => '无法打开授权页面。';

  @override
  String get settingsModelProviderAuthMethod => '登录方式';

  @override
  String get settingsModelProviderAuthSignedIn => '已登录';

  @override
  String settingsModelProviderAuthSignedInAs(Object account) {
    return '已登录为 $account';
  }

  @override
  String get settingsModelProviderAuthSignedOut => '未登录';

  @override
  String get settingsModelProviderAuthSignIn => '登录';

  @override
  String get settingsModelProviderAuthSignInAgain => '重新登录';

  @override
  String get settingsModelProviderAuthSignOut => '退出登录';

  @override
  String get settingsModelProviderSaveAndSignIn => '保存并登录';

  @override
  String settingsModelProviderTypeOption(String name, String original) {
    return '$name（$original）';
  }

  @override
  String get settingsModelProviderTypeOpenai => 'OpenAI';

  @override
  String get settingsModelProviderTypeXai => 'xAI';

  @override
  String get settingsModelProviderTypeOpenaiResponses => 'OpenAI Responses';

  @override
  String get settingsModelProviderTypeOpenaiCodex => 'OpenAI Codex';

  @override
  String get settingsModelProviderTypeOpenaiResponsesGeneric =>
      'OpenAI Responses 兼容';

  @override
  String get settingsModelProviderTypeOpenaiGeneric => 'OpenAI 兼容';

  @override
  String get settingsModelProviderTypeAnthropic => 'Anthropic';

  @override
  String get settingsModelProviderTypeAnthropicGeneric => 'Anthropic 兼容';

  @override
  String get settingsModelProviderTypeGoogle => 'Google Gemini';

  @override
  String get settingsModelProviderTypeGeminiGeneric => 'Gemini 兼容';

  @override
  String get settingsModelProviderTypeBaidu => '百度';

  @override
  String get settingsModelProviderTypeAliyun => '阿里云';

  @override
  String get settingsModelProviderTypeXunfei => '讯飞';

  @override
  String get settingsModelProviderTypeZhipu => '智谱';

  @override
  String get settingsModelProviderTypeBaichuan => '百川';

  @override
  String get settingsModelProviderTypeMoonshot => '月之暗面';

  @override
  String get settingsModelProviderTypeMimo => '小米 MiMo';

  @override
  String get settingsModelProviderTypeDeepseek => 'DeepSeek';

  @override
  String get settingsModelProviderTypeMistral => 'Mistral';

  @override
  String get settingsModelProviderTypeSiliconflow => '硅基流动';

  @override
  String get settingsModelProviderTypeOpenrouter => 'OpenRouter';

  @override
  String get settingsModelProviderTypeOpencode => 'OpenCode';

  @override
  String get settingsModelProviderTypeFourRouter => '4Router';

  @override
  String get settingsModelProviderTypeNousPortal => 'Nous Portal';

  @override
  String get settingsModelProviderTypeInfiniai => '无问芯穹';

  @override
  String get settingsModelProviderTypeAlipayBailing => '支付宝百灵';

  @override
  String get settingsModelProviderTypeDoubao => '豆包';

  @override
  String get settingsModelProviderTypeNvidia => 'NVIDIA';

  @override
  String get settingsModelProviderTypeLmstudio => 'LM Studio';

  @override
  String get settingsModelProviderTypeOllama => 'Ollama';

  @override
  String get settingsModelProviderTypeOpenaiLocal => 'OpenAI 本地';

  @override
  String get settingsModelProviderTypeLocalModel => '本地模型';

  @override
  String get settingsModelProviderTypeLocalGateway => '本地网关';

  @override
  String get settingsModelLocalGatewayHint =>
      '请在运行 Magpie、CC Switch 等网关的设备上创建此供应商。本地地址指该设备的地址；其他设备会通过 route 请求它。支持 /v1/chat/completions、/v1/responses 和 /v1/messages。网关设备需保持在线并允许远程执行。';

  @override
  String localModelsLoadFailed(Object error) {
    return '本地模型状态加载失败：$error';
  }

  @override
  String localModelsOperationFailed(Object error) {
    return '本地模型操作失败：$error';
  }

  @override
  String get localModelsAddModel => '在线找模型';

  @override
  String get localModelsImportFromDevice => '从设备导入';

  @override
  String get localModelsImportGgufHint => '选择一个适用于 llama.cpp 的完整 GGUF 聊天模型。';

  @override
  String get localModelsImportMnnHint =>
      '一次选中解压后的 MNN 模型文件，包括 config.json 和权重。';

  @override
  String get localModelsImportInvalidGguf => '请只选择一个 .gguf 文件。';

  @override
  String get localModelsImportMissingConfig => '所选文件中缺少 config.json。';

  @override
  String get localModelsImportFileSizeRequired => '所选文件必须非空，并且能读取文件大小。';

  @override
  String get localModelsImportChangeFiles => '重新选择';

  @override
  String localModelsImportFileCount(int count) {
    return '已选择 $count 个文件';
  }

  @override
  String get localModelsImportName => '模型名称';

  @override
  String get localModelsImportCopyNotice => '文件将复制到应用存储，并保留在当前设备。';

  @override
  String get localModelsImportCopying => '正在复制模型文件…';

  @override
  String get localModelsImportFinishing => '正在校验并登记模型…';

  @override
  String get localModelsImportComplete => '模型已导入，打开「推理与设置」即可试跑。';

  @override
  String get localModelsImportedFile => '设备导入';

  @override
  String get localModelsFilterDownloads => '下载任务';

  @override
  String get localModelsAllTypes => '全部类型';

  @override
  String get localModelsNoMatches => '没有符合条件的模型';

  @override
  String get localModelsResetFilters => '重置筛选';

  @override
  String get localModelsDetails => '模型详情';

  @override
  String get localModelsMoreActions => '更多操作';

  @override
  String localModelsResultCount(int count, int total) {
    return '显示 $count / $total 个模型';
  }

  @override
  String get localModelsHubRepositoryTab => '仓库地址';

  @override
  String get localModelsDownloadFailed => '下载失败';

  @override
  String get localModelsDownloadPausedLabel => '已暂停';

  @override
  String get localModelsCatalog => '模型目录';

  @override
  String get localModelsCategorySpeechToText => '语音识别（STT）模型';

  @override
  String get localModelsCategoryTextToSpeech => '语音合成（TTS）模型';

  @override
  String get localModelsCategoryChat => '大语言（LLM）模型';

  @override
  String get localModelsCategoryEmbedding => '嵌入模型';

  @override
  String get localModelsInstalledEngines => '已安装引擎';

  @override
  String get localModelsNoInstalledEngines => '当前平台尚未安装本地推理引擎。';

  @override
  String get localModelsDeleteModelTitle => '删除本地模型';

  @override
  String localModelsDeleteModelMessage(Object modelName) {
    return '删除 $modelName 的模型文件？';
  }

  @override
  String get localModelsDeleteEngineTitle => '删除本地引擎';

  @override
  String localModelsDeleteEngineMessage(Object engineName, Object version) {
    return '删除 $engineName $version？';
  }

  @override
  String get localModelsCancelling => '正在暂停';

  @override
  String localModelsDownloadPaused(Object downloaded, Object total) {
    return '已暂停 · $downloaded / $total';
  }

  @override
  String get localModelsDownloadInstalling => '下载完成，正在安装';

  @override
  String localModelsDownloading(Object downloaded, Object total) {
    return '下载 $downloaded / $total';
  }

  @override
  String localModelsLicense(Object license) {
    return '许可证：$license';
  }

  @override
  String get localModelsPlatformCompatible => '平台兼容';

  @override
  String get localModelsPlatformIncompatible => '平台不兼容';

  @override
  String get localModelsModelInstalled => '模型已安装';

  @override
  String get localModelsModelNotInstalled => '模型未安装';

  @override
  String get localModelsEngineInstalled => '引擎已安装';

  @override
  String get localModelsEngineNotInstalled => '引擎未安装';

  @override
  String get localModelsVerifyModelAndEngine => '校验模型和引擎';

  @override
  String get localModelsDeleteModel => '删除模型';

  @override
  String get localModelsPauseDownload => '暂停下载';

  @override
  String get localModelsDeleteDownload => '删除下载';

  @override
  String get localModelsResumeDownload => '继续';

  @override
  String get localModelsInstalling => '下载中';

  @override
  String get localModelsInstall => '安装';

  @override
  String get localModelsDeleteEngine => '删除引擎';

  @override
  String get localModelsDownloadSource => '下载源';

  @override
  String get localModelsSourceHuggingFace => 'Hugging Face';

  @override
  String get localModelsSourceModelScope => 'ModelScope (魔搭)';

  @override
  String get localModelsSourceHfMirror => 'HF-Mirror (镜像)';

  @override
  String get localModelsSourceDirectHttp => '直链下载';

  @override
  String get localModelsExploreHub => '探索 / 导入模型';

  @override
  String get localModelsHubSearchHint => '搜索模型或输入 owner/repo...';

  @override
  String get localModelsHubImport => '导入';

  @override
  String get localModelsHubImporting => '正在解析并导入模型...';

  @override
  String get localModelsHubImportSuccess => '模型已成功导入模型目录';

  @override
  String get localModelsRemoveFromCatalog => '从目录移除';

  @override
  String get localModelsCustomBadge => '自定义导入';

  @override
  String get localModelsHubSearching => '正在搜索...';

  @override
  String get localModelsHubNoResults => '未找到匹配的模型仓库';

  @override
  String get localModelsHubDirectImportTitle => '按仓库地址导入';

  @override
  String get localModelsHubDirectImportPrompt =>
      '输入 Hugging Face 或 ModelScope 的仓库路径（如 owner/repo）或完整 URL：';

  @override
  String get localModelDescriptionSherpaOnnxStreamingStt => '流式中英双语语音识别。';

  @override
  String get localModelDescriptionSherpaOnnxVitsAishell3 => '本地中文多说话人语音合成。';

  @override
  String get localModelDescriptionSherpaOnnxVitsZhLl => '本地中文五说话人语音合成。';

  @override
  String get localModelDescriptionSherpaOnnxMatchaBaker =>
      '本地中文单说话人 Matcha 语音合成。';

  @override
  String get localModelDescriptionSherpaOnnxKittenNano =>
      '本地英文八说话人 KittenTTS 语音合成。';

  @override
  String get localModelDescriptionSherpaOnnxWebParaformer =>
      '浏览器内置的中英 Paraformer 语音识别。';

  @override
  String get localModelDescriptionSherpaOnnxWebVitsPiper =>
      '浏览器内置的英文多说话人 VITS 语音合成。';

  @override
  String get settingsModelProviderTypeMnn => 'MNN';

  @override
  String get settingsModelProviderTypeLlamaCpp => 'llama.cpp';

  @override
  String get settingsModelProviderTypePpinfra => 'PPInfra';

  @override
  String get settingsModelProviderTypeNovita => 'Novita AI';

  @override
  String get settingsModelProviderTypeMinimax => 'MiniMax';

  @override
  String get settingsModelProviderTypeOther => '其他';

  @override
  String get settingsModelEditModelSettings => '模型设置';

  @override
  String get settingsModelCreateProvider => '创建供应商';

  @override
  String get settingsModelEditProvider => '编辑供应商';

  @override
  String get settingsModelAddModel => '添加模型';

  @override
  String get settingsModelAddModelShort => '添加';

  @override
  String get settingsModelAddFromList => '从列表添加';

  @override
  String get settingsModelAddManual => '手动添加';

  @override
  String get settingsModelSyncModels => '同步全部';

  @override
  String get settingsModelSyncingModels => '同步中...';

  @override
  String get settingsModelSyncModelsTooltip => '拉取最新模型列表并自动清理已下线的非自定义模型';

  @override
  String get settingsModelCustomBadge => '自定义';

  @override
  String get settingsModelFreeBadge => '免费';

  @override
  String get settingsModelFreePlan => '免费：不消耗套餐积分';

  @override
  String settingsModelCreditRate(String rate) {
    return '每次请求消耗 $rate× 积分';
  }

  @override
  String settingsModelSyncUpToDate(int total) {
    return '模型列表已是最新（共 $total 个）';
  }

  @override
  String settingsModelSyncSummary(int added, int removed, int keptCustom) {
    return '同步完成：新增 $added 个，移除 $removed 个，保留 $keptCustom 个自定义模型';
  }

  @override
  String settingsModelSyncSwitchedBinding(
    int added,
    int removed,
    String target,
  ) {
    return '同步完成（+$added，-$removed），已下线的绑定模型已自动切换为 $target';
  }

  @override
  String settingsModelSyncMissingBinding(int removed) {
    return '同步完成（移除 $removed 个），原绑定模型已下线且当前无可用模型，请重新选择或添加';
  }

  @override
  String get settingsModelAvailableFetchedOnly => '仅拉取到的';

  @override
  String get settingsModelAvailableIncludeHistory => '包含历史';

  @override
  String get settingsModelAvailableSourceFetched => '已拉取';

  @override
  String get settingsModelAvailableSourceHistory => '历史';

  @override
  String get settingsModelAvailableEmptyFetched =>
      '没有拉取到的模型。可选择「包含历史」查看目录中的模型 ID。';

  @override
  String get settingsModelUnrecognized => '未识别';

  @override
  String settingsModelCatalogUpdatedAt(String time) {
    return '能力和上下文信息来自 models.dev，$time 更新';
  }

  @override
  String settingsModelCatalogUpdateFailed(String error) {
    return '模型信息下载失败：$error';
  }

  @override
  String settingsModelCatalogUpdateFailedUsing(String time, String error) {
    return '模型信息更新失败，暂用 $time 的信息：$error';
  }

  @override
  String get settingsModelCatalogBundled => '使用内置模型信息，联网更新成功后自动替换';

  @override
  String get settingsModelCatalogRetry => '更新';

  @override
  String get settingsModelCustomModel => '自定义模型';

  @override
  String get settingsModelModelId => '模型 ID';

  @override
  String get settingsModelDuplicateModelId => '该模型已添加到当前供应商。';

  @override
  String get settingsModelDuplicateProviderName => '已存在同名供应商。';

  @override
  String get settingsModelMaxTokens => 'Max tokens';

  @override
  String get settingsModelMaxTokensDescription => '限制一次回复最多生成多少 Token。';

  @override
  String get settingsModelTemperature => 'Temperature';

  @override
  String get settingsModelTemperatureDescription => '控制随机性，越低越稳定，越高越发散。';

  @override
  String get settingsModelTopP => 'Top-p';

  @override
  String get settingsModelTopPDescription => '只从累计概率 Top-p 范围内采样。';

  @override
  String get settingsModelTopK => 'Top-k';

  @override
  String get settingsModelTopKDescription => '只从概率最高的 K 个候选 Token 中采样，0 表示关闭。';

  @override
  String get settingsModelPresencePenalty => 'Presence penalty';

  @override
  String get settingsModelPresencePenaltyDescription => '鼓励引入新话题，减少重复已有内容。';

  @override
  String get settingsModelFrequencyPenalty => 'Frequency penalty';

  @override
  String get settingsModelFrequencyPenaltyDescription => '按出现频率惩罚重复 Token。';

  @override
  String get settingsModelRepetitionPenalty => 'Repetition penalty';

  @override
  String get settingsModelRepetitionPenaltyDescription => '进一步降低重复，1.0 表示不惩罚。';

  @override
  String get settingsModelRequestLimit => '每分钟请求数';

  @override
  String get settingsModelMaxConcurrent => '最大并发请求';

  @override
  String get settingsModelContextLength => '上下文长度';

  @override
  String get settingsModelMaxContextLength => '最大上下文长度';

  @override
  String get settingsModelMaxContextLengthInvalid => '请输入大于 0 的最大上下文长度';

  @override
  String get settingsModelSummaryThreshold => '总结阈值';

  @override
  String get settingsModelCustomHeaders => '自定义 Headers';

  @override
  String get settingsModelCustomParameters => '自定义参数 JSON';

  @override
  String get settingsModelToolCall => '工具调用';

  @override
  String get settingsModelToolCallDescription => '允许模型使用结构化工具调用能力。';

  @override
  String get settingsModelDirectImage => '图片直传';

  @override
  String get settingsModelDirectImageDescription => '支持图片能力的模型可直接接收图片。';

  @override
  String get settingsModelDirectAudio => '音频直传';

  @override
  String get settingsModelDirectAudioDescription => '支持音频能力的模型可直接接收音频。';

  @override
  String get settingsModelDirectVideo => '视频直传';

  @override
  String get settingsModelDirectVideoDescription => '支持视频能力的模型可直接接收视频。';

  @override
  String get settingsModelGoogleSearch => 'Google 搜索';

  @override
  String get settingsModelGoogleSearchDescription => '启用供应商侧搜索能力。';

  @override
  String get settingsModelContext => '上下文';

  @override
  String get settingsModelSummary => '自动总结';

  @override
  String get settingsModelThinking => '思考';

  @override
  String get thinkingLevelLabel => '思考程度';

  @override
  String get thinkingAlwaysOn => '始终思考';

  @override
  String get thinkingChip => '思考';

  @override
  String get settingsModelThinkingSourceDeclared => '档位按你的描述';

  @override
  String get settingsModelThinkingSourceLocalRuntime =>
      '本地运行：可以开关思考，模型本身不会思考时开关不起作用';

  @override
  String get settingsModelThinkingUnknown => '目录里没有这个模型的思考信息';

  @override
  String get settingsModelThinkingNotAdjustable => '当前接口不能调节这个模型的思考';

  @override
  String get settingsModelThinkingNotSupported => '这个模型不会思考';

  @override
  String get settingsModelThinkingCarried => '沿用你最近一次设置的档位';

  @override
  String get settingsModelThinkingDescribe => '手动描述';

  @override
  String get settingsModelThinkingUseCatalog => '改回目录描述';

  @override
  String get settingsModelThinkingDescribeTitle => '这个模型怎么思考';

  @override
  String get settingsModelThinkingKindNone => '不会思考';

  @override
  String get settingsModelThinkingKindAlways => '总是思考，不能调节';

  @override
  String get settingsModelThinkingKindSwitch => '只能开关';

  @override
  String get settingsModelThinkingKindLevels => '分档位';

  @override
  String get settingsModelThinkingKindBudget => '按 token 预算';

  @override
  String get settingsModelThinkingCanTurnOff => '可以关闭思考';

  @override
  String get settingsModelThinkingBudgetMin => '最少 token';

  @override
  String get settingsModelThinkingBudgetMax => '最多 token';

  @override
  String get settingsModelThinkingLevelsRequired => '至少选一个档位';

  @override
  String get settingsModelMediaHistory => '媒体历史';

  @override
  String get settingsModelCapabilities => '能力';

  @override
  String get settingsModelBuiltinTools => '内置工具';

  @override
  String get settingsModelBuiltinToolExclusive => '开启后会关闭外部工具调用';

  @override
  String get settingsModelRunConnectionTest => '测试当前模型';

  @override
  String get settingsModelTestModel => '测试';

  @override
  String get settingsModelCapabilityToolCall => '工具调用';

  @override
  String get settingsModelCapabilityImage => '图片';

  @override
  String get settingsModelCapabilityAudio => '音频';

  @override
  String get settingsModelCapabilityVideo => '视频';

  @override
  String get settingsModelClaudeCache => 'Claude 1 小时缓存';

  @override
  String get settingsModelClaudeCacheDescription =>
      '为显式缓存断点设置 1 小时 TTL；关闭时使用默认 TTL。';

  @override
  String get settingsModelSummaryThresholdDescription =>
      '上下文占用达到这个比例时自动总结，填 0 关闭。';

  @override
  String get settingsModelMoreActions => '更多操作';

  @override
  String get settingsModelRestoreDefaults => '恢复默认值';

  @override
  String get settingsModelDescribeThinking => '手动描述思考档位';

  @override
  String get settingsModelDeleteModel => '删除模型';

  @override
  String settingsModelSaveFailed(String error) {
    return '保存失败：$error';
  }

  @override
  String get settingsModelTestAll => '测试全部';

  @override
  String settingsModelTestProgress(int done, int total) {
    return '测试中 $done/$total';
  }

  @override
  String settingsModelTestSummary(int passed, int failed) {
    return '$passed 个通过，$failed 个失败';
  }

  @override
  String settingsModelTestSummaryWithRestricted(
    int passed,
    int failed,
    int restricted,
  ) {
    return '$passed 个通过，$failed 个失败，$restricted 个受限';
  }

  @override
  String settingsModelTestAllPassed(int count) {
    return '$count 个全部通过';
  }

  @override
  String get settingsModelTestCouldNotRun => '测试没能运行';

  @override
  String get settingsModelCopyError => '复制错误信息';

  @override
  String get settingsModelSelect => '多选';

  @override
  String get settingsModelCheckAll => '全选';

  @override
  String settingsModelCheckedCount(int count) {
    return '已选 $count 个';
  }

  @override
  String settingsModelDeleteModelsTitle(int count) {
    return '删除 $count 个模型？';
  }

  @override
  String get settingsModelDeleteModelsMessage => '这些模型的设置会一起删除。';

  @override
  String settingsModelDeleteModelsKept(int count, String names) {
    return '$count 个正在被功能使用，会保留：$names';
  }

  @override
  String settingsModelDeleteModelsBlocked(String functions) {
    return '所选模型正在被这些功能使用，请先更改功能模型分配：$functions';
  }

  @override
  String settingsModelDeletedCount(int count) {
    return '已删除 $count 个模型';
  }

  @override
  String get settingsModelTestingConnection => '正在测试当前模型连接…';

  @override
  String get settingsModelTestedModel => '测试模型';

  @override
  String get settingsModelConnectionTestPassed => '全部通过';

  @override
  String get settingsModelConnectionTestFailed => '存在失败项';

  @override
  String get settingsModelConnectionTestRestricted => '检测受限';

  @override
  String get settingsModelTestCreditRestricted => '账户额度或输出预算受限';

  @override
  String get settingsModelTestRateRestricted => '上游限流或冷却中';

  @override
  String get settingsModelCapabilitiesApplied => '已按测试结果更新模型能力开关。';

  @override
  String get settingsModelCapabilitiesNeedChat => '聊天测试未通过，模型能力开关未更新。';

  @override
  String settingsModelConnectionTestError(String error) {
    return '连接测试失败：$error';
  }

  @override
  String get settingsModelTestItemChat => '聊天';

  @override
  String get settingsModelTestItemToolCall => '工具调用';

  @override
  String get settingsModelTestItemImage => '图片';

  @override
  String get settingsModelTestItemAudio => '音频';

  @override
  String get settingsModelTestItemVideo => '视频';

  @override
  String get settingsModelTestItemUnknown => '未知项';

  @override
  String get settingsToolsPermissionMode => 'AI 能力模式';

  @override
  String get settingsToolsAsk => '询问';

  @override
  String get settingsToolsExtensions => '扩展管理';

  @override
  String get settingsToolsPlugins => '插件';

  @override
  String get settingsToolsPluginsDescription => '管理 ToolPkg 插件容器和 UI 扩展。';

  @override
  String get settingsToolsPackages => '工具包';

  @override
  String get settingsToolsPackagesDescription => '启用、停用和查看内置/外部工具包。';

  @override
  String get settingsToolsSkills => '技能';

  @override
  String get settingsToolsSkillsDescription => '管理技能包可见性和导入。';

  @override
  String get settingsToolsMcp => 'MCP 服务';

  @override
  String settingsToolsMcpDescription(int seconds) {
    return '管理 MCP 配置，当前启动等待 $seconds 秒。';
  }

  @override
  String get settingsToolsOverrides => '工具记录';

  @override
  String get settingsToolsToolGroups => '已注册工具';

  @override
  String get settingsToolsToolGroupsDescription => '当前运行环境注册给 AI 使用的工具。';

  @override
  String get settingsToolsAlwaysAllow => '本次会话已允许';

  @override
  String get settingsToolsAlwaysAllowDescription => '这些工具已在当前会话中批准。';

  @override
  String get settingsToolsAlwaysForbid => '始终禁止';

  @override
  String get settingsToolsAlwaysForbidDescription => '这些工具不会被 AI 调用。';

  @override
  String get settingsToolsAddTool => '添加工具';

  @override
  String get settingsToolsAddAllowTool => '添加允许工具';

  @override
  String get settingsToolsAddForbidTool => '添加禁止工具';

  @override
  String get settingsToolsSearchTools => '搜索工具';

  @override
  String get settingsToolsNoToolsInGroup => '当前没有工具。';

  @override
  String get settingsToolsMcpStartupTimeout => 'MCP 启动超时';

  @override
  String get settingsToolsMcpStartupTimeoutSeconds => '等待秒数';

  @override
  String get settingsToolsToolPkgPreHookTimeout => 'ToolPkg 前置 Hook 超时';

  @override
  String settingsToolsToolPkgPreHookDescription(int seconds) {
    return '每条 ToolPkg 前置 Hook 链总计最多执行 $seconds 秒。';
  }

  @override
  String get settingsToolsToolPkgPreHookTimeoutSeconds => '总秒数';

  @override
  String get settingsWorkspaceCurrentDesign => '当前工作区结构';

  @override
  String get settingsWorkspaceCurrentDesignDescription =>
      '工作区跟随聊天绑定；终端会话和浏览器会话作为全局会话在工作区里扁平展示。';

  @override
  String get settingsWorkspaceOpenChat => '回到聊天工作区';

  @override
  String get settingsWorkspaceOpenChatDescription => '在聊天右侧打开文件、终端、浏览器和网页自动化。';

  @override
  String get settingsWorkspaceContains => '工作区包含';

  @override
  String get settingsWorkspacePerChat => '按聊天绑定';

  @override
  String get settingsWorkspaceGlobalSessions => '全局终端会话';

  @override
  String get settingsWorkspaceBrowserSessions => '浏览器与 WebVisit 会话';

  @override
  String get settingsWorkspaceBoundOverview => '工作区绑定概览';

  @override
  String get settingsWorkspaceBoundOverviewDescription => '聊天记录里的工作区路径就是绑定来源。';

  @override
  String get settingsWorkspaceBoundChats => '已绑定聊天';

  @override
  String get settingsWorkspaceInternalRoot => '内部工作区根目录';

  @override
  String get settingsWorkspaceExternalRoot => '旧外部工作区根目录';

  @override
  String get settingsWorkspaceUnboundTitle => '无绑定工作区';

  @override
  String get settingsWorkspaceUnboundSubtitle => '这些工作区文件夹没有被任何聊天使用。';

  @override
  String get settingsWorkspaceNoUnbound => '没有无绑定工作区。';

  @override
  String settingsWorkspaceSelectedCount(int selected, int total) {
    return '已选择 $selected / $total';
  }

  @override
  String get settingsWorkspaceSelectAllCurrentList => '全选';

  @override
  String get settingsWorkspaceClearAll => '清空';

  @override
  String get settingsWorkspaceInternalStorage => '内部存储';

  @override
  String get settingsWorkspaceExternalStorage => '外部存储';

  @override
  String get settingsWorkspaceNotUsedByAnyChat => '未被任何聊天使用';

  @override
  String settingsWorkspaceDeleteSelected(int count) {
    return '删除选中的工作区（$count）';
  }

  @override
  String get settingsWorkspaceConfirmDeleteTitle => '确认删除';

  @override
  String settingsWorkspaceDeleteConfirmation(int count) {
    return '确定删除选中的 $count 个工作区文件夹吗？';
  }

  @override
  String settingsWorkspaceDeleted(int count) {
    return '已删除 $count 个无绑定工作区。';
  }

  @override
  String settingsWorkspaceDeleteFailed(String error) {
    return '删除失败：$error';
  }

  @override
  String settingsWorkspaceLoadFailed(String error) {
    return '加载工作区失败：$error';
  }

  @override
  String get settingsWorkspaceRefresh => '刷新';

  @override
  String get runtimeIdentity => '当前身份';

  @override
  String get runtimeIdentityManage => '切换或管理身份';

  @override
  String get runtimeIdentitySheetTitle => '身份';

  @override
  String get runtimeIdentityCreate => '新建身份';

  @override
  String get runtimeIdentityCreateTitle => '新建身份';

  @override
  String get runtimeIdentityRename => '重命名身份';

  @override
  String get runtimeIdentityRenameTitle => '重命名身份';

  @override
  String get runtimeIdentityName => '名称（可选）';

  @override
  String runtimeIdentitySwitchTitle(String identityName) {
    return '切换到 $identityName？';
  }

  @override
  String get runtimeIdentitySwitchDescription =>
      '每个身份拥有独立的聊天、配置、设备空间、配对设备和工作区。切换会结束当前运行实例；应用再次启动时将进入所选身份。';

  @override
  String get runtimeIdentitySwitchConfirm => '切换身份';

  @override
  String get runtimeIdentityActivate => '切换';

  @override
  String get runtimeIdentityActions => '身份操作';

  @override
  String get runtimeIdentityDelete => '删除身份';

  @override
  String runtimeIdentityDeleteTitle(String identityName) {
    return '删除「$identityName」？';
  }

  @override
  String get runtimeIdentityDeleteDescription => '该身份将从这台设备的身份列表中移除，本地文件会保留。';

  @override
  String get runtimeIdentityCurrent => '当前';

  @override
  String get settingsUserProfileTitle => '身份管理';

  @override
  String get settingsUserProfileSubtitle => '头像、名字、身份与 GitHub';

  @override
  String get settingsUserProfileDescription => '管理当前档案并切换隔离的身份。';

  @override
  String get settingsUserProfileUnnamed => '未命名';

  @override
  String get settingsUserProfileNotLoggedIn => '未登录';

  @override
  String get settingsUserProfileGitHubLoading => '正在读取 GitHub 账号...';

  @override
  String settingsUserProfileGitHubAccount(String account) {
    return 'GitHub：@$account';
  }

  @override
  String settingsUserProfileGitHubStatusError(String error) {
    return 'GitHub 状态错误：$error';
  }

  @override
  String get settingsUserProfileOverview => '档案';

  @override
  String get settingsUserProfileAvatar => '头像';

  @override
  String get settingsUserProfileName => '名字';

  @override
  String get settingsUserProfileChooseAvatar => '选择头像';

  @override
  String get settingsUserProfileClearAvatar => '清除头像';

  @override
  String get settingsUserProfileEditName => '修改名字';

  @override
  String get settingsUserProfileIdentities => '本机身份';

  @override
  String get settingsUserProfileGitHub => 'GitHub 账号';

  @override
  String get settingsUserProfileGitHubDescription => '未登录';

  @override
  String get settingsUserProfileLogin => '登录';

  @override
  String get settingsUserProfileLogout => '退出登录';

  @override
  String get settingsAppearanceAvatarCustom => '自定义头像';

  @override
  String get settingsRuntimeConnection => '当前设备空间';

  @override
  String get settingsRuntimeConnectionDescription => '当前设备及其所在设备空间的连接状态。';

  @override
  String get settingsRuntimeCurrentSpace => '当前设备空间';

  @override
  String get settingsRuntimeOverviewDescription => '在同一设备空间内，设备可以建立连接，共享数据和路由。';

  @override
  String get settingsRuntimeRenameSpace => '重命名设备空间';

  @override
  String get settingsRuntimeResetTransactions => '重置事务';

  @override
  String get settingsRuntimeResetTransactionsDone => '已按本机当前内容重建同步事务';

  @override
  String get settingsRuntimeLeaveSpace => '退出设备空间';

  @override
  String get settingsRuntimeLeaveSpaceTitle => '退出当前设备空间？';

  @override
  String get settingsRuntimeLeaveSpaceDescription =>
      '这台设备会创建一个新的单设备空间。业务数据保留，已配对设备也不会被删除。';

  @override
  String get settingsRuntimeLeaveSpaceConfirm => '退出';

  @override
  String get settingsRuntimeSpaceName => '设备空间名称';

  @override
  String settingsRuntimeSpaceId(String spaceId) {
    return '设备空间 ID：$spaceId';
  }

  @override
  String settingsRuntimeSpaceDeviceCount(int count) {
    return '共 $count 台设备';
  }

  @override
  String get settingsRuntimeViewSpaceTopology => '查看设备拓扑';

  @override
  String settingsRuntimeSpaceTopologyTitle(String spaceName) {
    return '$spaceName 的设备拓扑';
  }

  @override
  String settingsRuntimeSpaceTopologySummary(
    int deviceCount,
    int connectionCount,
  ) {
    return '$deviceCount 台设备 · $connectionCount 条设备连接';
  }

  @override
  String get settingsRuntimeDisconnectConnection => '断开连接';

  @override
  String get settingsRuntimeDisconnectConnectionTitle => '断开本机连接';

  @override
  String settingsRuntimeDisconnectConnectionMessage(String deviceName) {
    return '确定要断开本机与 $deviceName 的连接吗？配对记录会保留，设备仍可能经其他成员可达。';
  }

  @override
  String get settingsRuntimeDisconnectConnectionFailed => '断开失败';

  @override
  String get settingsRuntimeCurrentDevice => '当前设备';

  @override
  String get settingsRuntimeRemoteTitle => '已连接的设备';

  @override
  String get settingsRuntimeRemoteDescription =>
      '已直接配对的设备。配对负责建立连接，加入设备空间后才会共享数据和路由。';

  @override
  String get settingsRuntimePairRemote => '连接另一台设备';

  @override
  String get settingsRuntimeDiscoveredEdges => 'ESP32 设备';

  @override
  String get settingsRuntimeEdgeEndpointRequired => 'Edge 地址不能为空';

  @override
  String get settingsRuntimePairingCodeRequired => '请输入配对码';

  @override
  String get settingsRuntimeNoPairedRemote => '还没有已连接的设备。';

  @override
  String get settingsRuntimeConnectionInitiatedByOtherDevice => '连接由对方设备发起';

  @override
  String get settingsRuntimePairCode => '配对码';

  @override
  String get settingsRuntimeStartPairing => '开始连接';

  @override
  String get settingsRuntimeFinishPairing => '完成连接';

  @override
  String get settingsRuntimeBaseUrl => '设备地址';

  @override
  String get settingsRuntimeTcpAddressHint => 'host:端口，例如 192.168.1.10:37195';

  @override
  String get settingsRuntimeTransportAuto => '自动（推荐）';

  @override
  String get settingsRuntimeTransportAutoHint =>
      '输入 IP:端口，自动识别 HTTP/WebSocket/TCP 协议';

  @override
  String settingsRuntimeConnectionFailed(String error) {
    return '设备连接失败：$error';
  }

  @override
  String get settingsRuntimePairingRejected => '有设备的连接请求被拒绝';

  @override
  String get settingsRuntimePairedChecking => '检测中';

  @override
  String get settingsRuntimePairedOnline => '在线';

  @override
  String get settingsRuntimePairedOffline => '离线';

  @override
  String get settingsRuntimePairedInvalid => '配对已失效';

  @override
  String get settingsRuntimePairedError => '状态获取失败';

  @override
  String get settingsRuntimePairingRevokedTitle => '对方已解除配对';

  @override
  String get settingsRuntimePairingRevokedMessage =>
      '对方已取消与本设备的配对。当前本地配对记录已失效。';

  @override
  String get settingsRuntimePairingRevokedConfirm => '知道了';

  @override
  String get settingsRuntimePairedRemovedFromSpace => '已被移出设备空间';

  @override
  String get settingsRuntimeRemovedFromSpaceTitle => '已被移出设备空间';

  @override
  String get settingsRuntimeRemovedFromSpaceMessage =>
      '对方已将本设备移出设备空间。请立即退出当前设备空间并创建一个独立的设备空间。';

  @override
  String get settingsRuntimeRemovedFromSpaceConfirm => '退出并创建独立空间';

  @override
  String get settingsRuntimeJoinSpace => '加入设备空间';

  @override
  String settingsRuntimeJoinSpaceTitle(String deviceName) {
    return '加入 $deviceName 的设备空间？';
  }

  @override
  String get settingsRuntimeJoinSpaceDescription =>
      '当前设备空间会与对方合并，并采用对方的设备空间名称。';

  @override
  String get settingsRuntimePairingComplete => '设备已配对';

  @override
  String get settingsRuntimeDeviceInCurrentSpace => '已在当前设备空间';

  @override
  String get settingsRuntimeDiscoverSpaces => '发现设备空间';

  @override
  String get settingsRuntimeDiscoverSpacesDescription =>
      '附近设备会按设备空间归并；展开设备空间后，可以选择其中一台设备直接连接。';

  @override
  String get settingsRuntimeWebPairDescription =>
      '输入其他设备的地址并确认配对码，让此浏览器作为主动配对方连接。';

  @override
  String settingsRuntimeDiscoveredSpaceSummary(
    int memberCount,
    int nearbyCount,
  ) {
    return '共 $memberCount 台设备 · 附近可连接 $nearbyCount 台';
  }

  @override
  String get settingsRuntimeScan => '扫描';

  @override
  String get settingsRuntimeScanning => '扫描中…';

  @override
  String get settingsRuntimeEnterManually => '手动输入';

  @override
  String get settingsRuntimeConnect => '连接';

  @override
  String get settingsRuntimeEnableDiscovery => '允许附近设备发现当前设备空间';

  @override
  String get settingsRuntimeEnableDiscoveryDescription =>
      '开启后，同一网络下的设备可以找到当前设备空间，并选择这台设备建立连接。';

  @override
  String settingsRuntimeEnableDiscoveryFailed(String error) {
    return '无法开启设备空间发现：$error';
  }

  @override
  String settingsRuntimeDisableDiscoveryFailed(String error) {
    return '无法关闭设备空间发现：$error';
  }

  @override
  String get settingsRuntimeUsingLocal => '正在使用：这台设备';

  @override
  String settingsRuntimeUsingRemote(String device) {
    return '正在使用：$device';
  }

  @override
  String get settingsRuntimeRemoteInUseDescription => '聊天和工具会在这台已连接设备上运行。';

  @override
  String get settingsWebAccessService => '允许访问';

  @override
  String get settingsWebAccessServiceDescription => '开启后，浏览器可以通过地址和口令访问这台设备。';

  @override
  String get settingsWebAccessEnable => '允许外部访问';

  @override
  String get settingsWebAccessPortMode => '端口模式';

  @override
  String get settingsWebAccessPortAutomatic => '自动';

  @override
  String get settingsWebAccessPortFixed => '固定';

  @override
  String get settingsWebAccessPortAutomaticDescription => '端口由系统自动选择，不需要手动配置。';

  @override
  String get settingsWebAccessPortFixedDescription => '只使用监听地址中填写的端口。';

  @override
  String get settingsWebAccessBindAddress => '监听地址';

  @override
  String get settingsWebAccessToken => '访问口令';

  @override
  String get settingsWebAccessRotateToken => '更换口令';

  @override
  String get settingsWebAccessCopyToken => '复制口令';

  @override
  String get settingsWebAccessAccessUrl => '访问地址';

  @override
  String get settingsWebAccessLocalUrl => '本机';

  @override
  String get settingsWebAccessPairingUrl => '配对地址';

  @override
  String get settingsWebAccessPairingUrlLocalOnly => '仅本机可用';

  @override
  String get settingsWebAccessPairingUrlUnavailable => '未找到局域网地址';

  @override
  String get settingsWebAccessCopyUrl => '复制地址';

  @override
  String get settingsWebAccessOpenUrl => '打开地址';

  @override
  String get settingsWebAccessRunning => '已开启';

  @override
  String get settingsWebAccessStopped => '已关闭';

  @override
  String get settingsWebAccessSaved => '访问设置已保存。';

  @override
  String get settingsWebAccessTokenCopied => '访问口令已复制。';

  @override
  String get settingsWebAccessUrlCopied => '访问地址已复制。';

  @override
  String get settingsWebAccessPairedClients => '已授权设备';

  @override
  String get settingsWebAccessNoPairedClients => '还没有设备被授权。';

  @override
  String get settingsWebAccessPairedDeleted => '已删除授权设备。';

  @override
  String get settingsWebAccessPairingRequest => '配对请求';

  @override
  String settingsWebAccessPairingRequestMessage(String code, String client) {
    return '配对码：$code\n设备：$client';
  }

  @override
  String get settingsWebAccessInvalidBindAddress => '绑定地址格式应为 host:port。';

  @override
  String settingsWebAccessStartFailed(String error) {
    return '开启访问失败：$error';
  }

  @override
  String settingsWebAccessStopFailed(String error) {
    return '关闭访问失败：$error';
  }

  @override
  String get settingsAppearanceThemeSection => '主题';

  @override
  String get settingsAppearanceThemeMode => '当前模式';

  @override
  String get settingsAppearanceThemeSystem => '跟随系统';

  @override
  String get settingsAppearanceThemeLight => '浅色';

  @override
  String get settingsAppearanceThemeDark => '深色';

  @override
  String get settingsAppearanceInputSection => '输入框';

  @override
  String get settingsAppearanceInputStyle => '输入框样式';

  @override
  String get settingsAppearanceInputStyleClassic => '经典';

  @override
  String get settingsAppearanceInputStyleAgent => 'Agent';

  @override
  String get settingsAppearanceInputFloating => '悬浮输入框';

  @override
  String get settingsAppearanceColorSection => '主题色';

  @override
  String get settingsAppearanceColorDescription =>
      '选择一个简单的颜色预设。系统栏和当前应用外壳会自动跟随主题，不再单独配置。';

  @override
  String get settingsAppearanceColorDefault => '默认';

  @override
  String get settingsAppearanceColorSky => '天蓝';

  @override
  String get settingsAppearanceColorMatcha => '抹茶';

  @override
  String get settingsAppearanceColorEmber => '暖橙';

  @override
  String get settingsAppearanceColorRose => '玫瑰';

  @override
  String get settingsAppearanceColorCustom => '自定义颜色';

  @override
  String get settingsAppearanceCustomColorsTitle => '自定义主题色';

  @override
  String get settingsAppearancePrimaryColor => '主色';

  @override
  String get settingsAppearanceSecondaryColor => '辅色';

  @override
  String get settingsAppearanceHexColorHint => '#RRGGBB';

  @override
  String get settingsAppearanceHexColorInvalid => '请输入 #RRGGBB 格式的颜色';

  @override
  String get settingsAppearanceBackgroundSection => '背景';

  @override
  String get settingsAppearanceBackgroundDescription =>
      '选择本地图片或视频作为应用背景，界面底色和系统栏会自动跟随主题。';

  @override
  String get settingsAppearanceBackgroundImage => '背景媒体';

  @override
  String get settingsAppearanceBackgroundNone => '未选择';

  @override
  String get settingsAppearanceBackgroundChooseImage => '选择图片';

  @override
  String get settingsAppearanceBackgroundChooseVideo => '选择视频';

  @override
  String get settingsAppearanceBackgroundDisable => '关闭背景';

  @override
  String get settingsAppearanceBackgroundEnabled => '启用背景';

  @override
  String get settingsAppearanceBackgroundOpacity => '背景透明度';

  @override
  String get settingsAppearanceBackgroundBlur => '背景模糊';

  @override
  String get settingsAppearanceBackgroundBlurRadius => '模糊强度';

  @override
  String get settingsAppearanceBackgroundVideoMuted => '视频背景静音';

  @override
  String get settingsAppearanceBackgroundVideoLoop => '视频背景循环';

  @override
  String get settingsAppearanceTextSection => '文字';

  @override
  String get settingsAppearanceFontFamily => '字体';

  @override
  String get settingsAppearanceFontDefault => '默认';

  @override
  String get settingsAppearanceCustomFont => '自定义字体';

  @override
  String get settingsAppearanceFontCustom => '自定义';

  @override
  String get settingsAppearanceChooseCustomFont => '选择自定义字体';

  @override
  String get settingsAppearanceClearCustomFont => '清除自定义字体';

  @override
  String get settingsAppearanceFontSerif => '衬线';

  @override
  String get settingsAppearanceFontMonospace => '等宽';

  @override
  String get settingsAppearanceNormalFontSection => '普通字体';

  @override
  String get settingsAppearanceFontsSection => '字体';

  @override
  String get settingsAppearanceCodeFontSection => '代码字体';

  @override
  String get settingsAppearanceCodeFontDescription => '用于代码块、行内代码、diff、文件预览与终端';

  @override
  String get settingsAppearanceCodeFontBuiltin => '内置等宽';

  @override
  String get settingsAppearanceChatBodyFontSection => '聊天正文字体';

  @override
  String get settingsAppearanceChatBodyFontFollow => '跟随普通字体';

  @override
  String get settingsAppearanceChatBodySplitSides => '用户/AI 分开设置';

  @override
  String get settingsAppearanceChatBodyAdjust => '调整';

  @override
  String get settingsAppearanceInterfaceScale => '界面缩放';

  @override
  String get settingsAppearanceFontScale => '字体大小';

  @override
  String get settingsAppearanceAvatarSection => '头像';

  @override
  String get settingsAppearanceUserAvatar => '用户头像';

  @override
  String get settingsAppearanceAiAvatar => 'AI 头像';

  @override
  String get settingsAppearanceAvatarDefault => '默认头像';

  @override
  String get settingsAppearanceAvatarShape => '头像形状';

  @override
  String get settingsAppearanceAvatarShapeCircle => '圆形';

  @override
  String get settingsAppearanceAvatarShapeSquare => '方形';

  @override
  String get settingsAppearanceChooseUserAvatar => '选择用户头像';

  @override
  String get settingsAppearanceChooseAiAvatar => '选择 AI 头像';

  @override
  String get settingsAppearanceClearUserAvatar => '清除用户头像';

  @override
  String get settingsAppearanceClearAiAvatar => '清除 AI 头像';

  @override
  String get settingsAppearanceChatDisplaySection => '聊天显示';

  @override
  String get settingsAppearanceUserMessageStyle => '用户消息样式';

  @override
  String get settingsAppearanceAiMessageStyle => 'AI 消息样式';

  @override
  String get settingsAppearanceMessageStyleClean => '命令式';

  @override
  String get settingsAppearanceMessageStyleCard => '气泡式';

  @override
  String get settingsAppearanceMessageColors => '消息配色';

  @override
  String get settingsAppearanceMessageColorsTheme => '跟随主题';

  @override
  String get settingsAppearanceMessageColorsSky => '清爽蓝';

  @override
  String get settingsAppearanceMessageColorsMatcha => '抹茶';

  @override
  String get settingsAppearanceMessageColorsInk => '深色';

  @override
  String get settingsAppearanceMessageColorsCustom => '自定义消息颜色';

  @override
  String get settingsAppearanceCustomMessageColorsTitle => '自定义消息颜色';

  @override
  String get settingsAppearanceCursorUserBubbleColor => '命令式用户气泡';

  @override
  String get settingsAppearanceUserBubbleColor => '用户气泡';

  @override
  String get settingsAppearanceAiBubbleColor => 'AI 气泡';

  @override
  String get settingsAppearanceUserTextColor => '用户文字';

  @override
  String get settingsAppearanceAiTextColor => 'AI 文字';

  @override
  String get settingsAppearanceMessageSurface => '全局质感';

  @override
  String get settingsAppearanceMessageSurfaceNormal => '常规';

  @override
  String get settingsAppearanceSidebarBackground => '侧栏背景';

  @override
  String get settingsAppearanceSidebarBackgroundDescription =>
      '为导航侧栏单独设置底色和图片。此处的背景不影响聊天区域。';

  @override
  String get settingsAppearanceSidebarBackgroundColor => '侧栏底色';

  @override
  String get settingsAppearanceSidebarBackgroundResetColor => '使用主题底色';

  @override
  String get settingsAppearanceSidebarBackgroundImage => '侧栏背景图片';

  @override
  String get settingsAppearanceSidebarBackgroundImageEnabled => '显示侧栏背景图片';

  @override
  String get settingsAppearanceMessageSurfaceCustom => '自定义';

  @override
  String get settingsAppearanceSurfaceCustomTitle => '自定义质感';

  @override
  String get settingsAppearanceSurfaceCustomDescription =>
      '分别设置各个区域的质感。保存后生效；切回常规会保留这些选择。';

  @override
  String get settingsAppearanceSurfaceLiquidGlass => '液态玻璃';

  @override
  String get settingsAppearanceSurfaceFrosted => '磨砂';

  @override
  String get settingsAppearanceSurfaceSidebar => '导航侧栏';

  @override
  String get settingsAppearanceSurfaceSidebarButton => '侧栏按钮与会话条目';

  @override
  String get settingsAppearanceSurfaceTopBar => '顶部栏';

  @override
  String get settingsAppearanceSurfaceInput => '聊天输入框';

  @override
  String get settingsAppearanceSurfaceCursorUser => 'Cursor 风格 · 用户消息';

  @override
  String get settingsAppearanceSurfaceBubbleUser => '气泡风格 · 用户消息';

  @override
  String get settingsAppearanceSurfaceBubbleAi => '气泡风格 · AI 消息';

  @override
  String get settingsAppearanceSurfacePanel => '设置与工作区面板';

  @override
  String get settingsAppearanceSurfaceCard => '卡片';

  @override
  String get settingsAppearanceSurfaceControl => '小控件与工具栏';

  @override
  String get settingsAppearanceUserBubbleFont => '用户气泡字体';

  @override
  String get settingsAppearanceAiBubbleFont => 'AI 气泡字体';

  @override
  String get settingsAppearanceAdjustUserBubbleFont => '调整用户气泡字体';

  @override
  String get settingsAppearanceAdjustAiBubbleFont => '调整 AI 气泡字体';

  @override
  String get settingsAppearanceEnableBubbleFont => '启用气泡专属字体';

  @override
  String get settingsAppearanceUserBubbleImage => '用户气泡图片';

  @override
  String get settingsAppearanceAiBubbleImage => 'AI 气泡图片';

  @override
  String get settingsAppearanceChooseUserBubbleImage => '选择用户气泡';

  @override
  String get settingsAppearanceChooseAiBubbleImage => '选择 AI 气泡';

  @override
  String get settingsAppearanceClearUserBubbleImage => '清除用户气泡';

  @override
  String get settingsAppearanceClearAiBubbleImage => '清除 AI 气泡';

  @override
  String get settingsAppearanceBubbleImageRenderMode => '气泡图片模式';

  @override
  String get settingsAppearanceBubbleImageTiledNineSlice => '平铺九宫格';

  @override
  String get settingsAppearanceBubbleImageNinePatch => '拉伸九宫格';

  @override
  String get settingsAppearanceBubbleImageAdjustUser => '调整用户气泡图片';

  @override
  String get settingsAppearanceBubbleImageAdjustAi => '调整 AI 气泡图片';

  @override
  String get settingsAppearanceBubbleImagePreview => '实时预览';

  @override
  String get settingsAppearanceBubbleImagePreviewText =>
      '这是一条气泡预览消息。\n可以查看边角和中间区域的实际效果。';

  @override
  String get settingsAppearanceBubbleImageSource => '原图';

  @override
  String get settingsAppearanceBubbleImageSourceHint =>
      '原图 · 白框为裁切边界，蓝线分出九宫格；可双指缩放、拖动查看';

  @override
  String get settingsAppearanceBubbleImageFitSource => '完整显示原图';

  @override
  String get settingsAppearanceBubbleImageGrid => '九宫格';

  @override
  String get settingsAppearanceBubbleImageGridHint =>
      '两横两竖分出九块：四角保留，上下边横向重复、左右边纵向重复，中间双向重复；拉伸模式则拉伸对应区域。起点和终点相对于裁切后的图片。';

  @override
  String settingsAppearanceBubbleImageImportFailed(String error) {
    return '气泡图片没有生效：$error';
  }

  @override
  String get settingsAppearanceBubbleImageCrop => '裁切';

  @override
  String get settingsAppearanceBubbleImageRepeat => '重复区域';

  @override
  String get settingsAppearanceBubbleImageScale => '图片缩放';

  @override
  String get settingsAppearanceBubbleImageCropLeft => '左侧裁切';

  @override
  String get settingsAppearanceBubbleImageCropTop => '顶部裁切';

  @override
  String get settingsAppearanceBubbleImageCropRight => '右侧裁切';

  @override
  String get settingsAppearanceBubbleImageCropBottom => '底部裁切';

  @override
  String get settingsAppearanceBubbleImageRepeatStart => '横向重复起点';

  @override
  String get settingsAppearanceBubbleImageRepeatEnd => '横向重复终点';

  @override
  String get settingsAppearanceBubbleImageRepeatYStart => '纵向重复起点';

  @override
  String get settingsAppearanceBubbleImageRepeatYEnd => '纵向重复终点';

  @override
  String get settingsAppearanceMessageDensity => '消息间距';

  @override
  String get settingsAppearanceMessageDensityComfortable => '舒适';

  @override
  String get settingsAppearanceMessageDensityCompact => '紧凑';

  @override
  String get settingsAppearanceChatHorizontalPadding => '聊天正文左右留白';

  @override
  String get settingsAppearanceChatHorizontalPaddingEdge => '贴边';

  @override
  String get settingsAppearanceChatHorizontalPaddingDetail =>
      '调小后正文更宽；气泡与输入框自身的留白不受影响。';

  @override
  String get settingsAppearanceWideLayout => '使用更宽的聊天布局';

  @override
  String get settingsAppearanceRoundedMessages => '消息卡片圆角';

  @override
  String get settingsAppearanceShowAvatars => '显示消息头像';

  @override
  String get settingsAppearanceMessageDisplaySection => '消息显示';

  @override
  String get settingsAppearanceShowThinkingProcess => '显示思考过程';

  @override
  String get settingsAppearanceShowRoleName => '显示自定义回复者名称';

  @override
  String get settingsAppearanceShowUserName => '显示用户名';

  @override
  String get settingsAppearanceShowModelName => '显示模型名';

  @override
  String get settingsAppearanceShowModelProvider => '显示模型供应商';

  @override
  String get settingsAppearanceShowMessageTokenStats => '显示 Token 统计';

  @override
  String get settingsAppearanceShowMessageTimingStats => '显示耗时统计';

  @override
  String get settingsAppearanceShowMessageTimestamp => '显示消息时间';

  @override
  String get settingsAppearanceShowInputProcessingStatus => '显示输入处理状态';

  @override
  String get settingsAppearanceResetTheme => '重置主题设置';

  @override
  String get settingsAppLanguageTitle => '应用语言';

  @override
  String get settingsAppLanguageSystem => '跟随系统';

  @override
  String get settingsAppLanguageDescription => '选择后立即生效，无需重启应用。';

  @override
  String settingsAppLanguageSaveError(String error) {
    return '无法保存应用语言：$error';
  }

  @override
  String get settingsAppearanceBubblesTab => '消息与气泡';

  @override
  String get settingsAppearanceInteractionTab => '交互与信息';

  @override
  String get settingsAppearanceBubbleStyleSection => '版式与风格';

  @override
  String get settingsAppearanceBubbleFontSection => '气泡字体';

  @override
  String get settingsAppearanceBubbleImageSection => '气泡贴图';

  @override
  String get settingsAppearanceInteractionStatusSection => '过程与状态';

  @override
  String get settingsAppearanceBackgroundEffectsSection => '视觉效果';

  @override
  String get settingsAppearanceBackgroundVideoSection => '视频播放';

  @override
  String get settingsAppearanceLivePreviewTitle => '实时预览';

  @override
  String get settingsAppearanceLivePreviewUserSample => '帮我梳理一下今天的工作计划。';

  @override
  String get settingsAppearanceLivePreviewAiSample =>
      '好的！我已经为你整理好核心任务清单，随时可以开始执行。';

  @override
  String get settingsAppearanceLivePreviewThinkingSample => '正在分析上下文与日程优先级...';

  @override
  String get settingsDataLogsSection => '诊断日志';

  @override
  String get settingsDataLogsDescription =>
      '将当前连接的 Core 与本客户端的日志按时间合并为一个 .log 文件，并标记 [CORE] / [CLIENT]。日志可能包含敏感信息，分享前请检查。';

  @override
  String get settingsDataExportLogs => '导出诊断日志';

  @override
  String get settingsDataLogsExporting => '正在导出日志…';

  @override
  String settingsDataLogsExportError(String error) {
    return '日志导出失败：$error';
  }

  @override
  String settingsDataLogsExportPartial(String path) {
    return '已保存至 $path。部分日志读取失败，请查看文件中的警告。';
  }

  @override
  String settingsDataOverviewLoadError(String error) {
    return '数据概览加载失败：$error。仍可导出诊断日志。';
  }

  @override
  String get settingsDataRuntimeSection => '数据概览';

  @override
  String get settingsDataCoreVersion => '当前版本';

  @override
  String get settingsDataStorageSection => '储存路径';

  @override
  String get settingsDataStorageDescription =>
      '把 runtime 和 workspace 数据分别迁移到指定的本地文件夹。';

  @override
  String get settingsDataRuntimeRoot => '运行时目录';

  @override
  String get settingsDataWorkspaceRoot => '工作区目录';

  @override
  String get settingsDataChooseStorageRoots => '编辑位置';

  @override
  String get settingsDataEditStorageRootsTitle => '编辑储存位置';

  @override
  String get settingsDataStorageRootsRequired => '运行时目录和工作区目录都不能为空。';

  @override
  String get storageDirectoryTermuxUnsupported =>
      '不支持将 Termux 文档提供器中的目录用作本地存储路径。请选择共享存储中的目录（如 Download 或 Documents），而不是 Termux 私有目录。';

  @override
  String get storageDirectoryProviderUnsupported =>
      '无法将所选目录解析为支持的本地存储路径。请选择共享存储中的目录（如 Download 或 Documents），或手动输入本应用有权限访问的本地路径。';

  @override
  String storageDirectorySelectionFailed(String error) {
    return '选择目录失败：$error';
  }

  @override
  String get settingsDataStorageConfirmTitle => '更改储存路径';

  @override
  String get settingsDataStorageConfirmMessage =>
      'runtime 和 workspace 数据会分别复制到所选目录，重启应用后使用新位置。';

  @override
  String get settingsDataStorageConfirmAction => '更改位置';

  @override
  String get settingsDataStorageChanged => '储存路径已更改，重启应用后生效。';

  @override
  String settingsDataStorageChangeError(String error) {
    return '储存路径更改失败：$error';
  }

  @override
  String get settingsDataInputTokens => '输入';

  @override
  String get settingsDataOutputTokens => '输出';

  @override
  String get settingsDataResetTokenStats => '重置统计';

  @override
  String get settingsUsageReportResetConfirmation =>
      '这将永久删除所有已保存的模型用量记录，聊天记录会保留。';

  @override
  String get settingsDataDetailedStatsDescription => '统计基于独立保存的模型请求明细计算。';

  @override
  String get settingsDataDetailedStatsEmpty => '暂无可展示的详细使用记录';

  @override
  String settingsDataDetailedStatsDateRange(String start, String end) {
    return '$start 至 $end';
  }

  @override
  String get settingsDataDetailedStatsSourceLabel => '模型请求明细';

  @override
  String get settingsDataDetailedStatsHistoricalTotal => '历史累计';

  @override
  String get settingsDataDetailedStatsRangeAll => '全部';

  @override
  String get settingsDataDetailedStatsRangeLast7Days => '近 7 天';

  @override
  String get settingsDataDetailedStatsRangeLast30Days => '近 30 天';

  @override
  String get settingsDataDetailedStatsRangeCustom => '自定义';

  @override
  String get settingsDataDetailedStatsCustomRangePickerTitle => '选择统计时间范围';

  @override
  String get settingsDataDetailedStatsNoDataInRange => '当前范围暂无数据';

  @override
  String get settingsDataDetailedStatsNoRankRows => '当前范围暂无排行数据';

  @override
  String get settingsDataDetailedStatsFunctionModels => '功能模型数';

  @override
  String get settingsDataDetailedStatsFunctionModelPieTitle => '功能模型分布';

  @override
  String get settingsDataDetailedStatsTopFunctionModelsTitle => '功能模型排行';

  @override
  String get settingsDataDetailedStatsTopFunctionModelsSubtitle =>
      '按功能模型累计 Token 消耗排序';

  @override
  String get settingsDataDetailedStatsSourceChat => '对话回复';

  @override
  String get settingsDataDetailedStatsSourceToolResult => '工具结果续写';

  @override
  String get settingsDataDetailedStatsSourceSummary => '摘要生成';

  @override
  String get settingsDataDetailedStatsSourceTitleGeneration => '标题生成';

  @override
  String get settingsDataDetailedStatsTotalRequests => '总请求数';

  @override
  String get settingsDataDetailedStatsCachedInput => '缓存输入';

  @override
  String get settingsDataDetailedStatsActiveDays => '活跃天数';

  @override
  String get settingsDataDetailedStatsChats => '会话数';

  @override
  String get settingsDataDetailedStatsProviders => '供应商数';

  @override
  String get settingsDataDetailedStatsModels => '模型数';

  @override
  String get settingsDataDetailedStatsUnknownTokenRecords => '含未知 Token 的记录';

  @override
  String get settingsDataDetailedStatsHeatmapTitle => '使用热力图';

  @override
  String get settingsDataDetailedStatsHeatmapSubtitle => '所选时间范围内每日 Token 消耗强度';

  @override
  String get settingsDataDetailedStatsHeatmapTapHint => '点击方格查看详细数据';

  @override
  String settingsDataDetailedStatsHeatmapDayDetail(
    String date,
    String tokens,
    String requests,
  ) {
    return '$date 使用了 $tokens Token · $requests 次请求';
  }

  @override
  String get settingsDataDetailedStatsHeatmapLow => '少';

  @override
  String get settingsDataDetailedStatsHeatmapHigh => '多';

  @override
  String get settingsDataDetailedStatsDailyUsageTitle => '每日使用趋势';

  @override
  String get settingsDataDetailedStatsDailyUsageSubtitle => '按天统计请求次数';

  @override
  String get settingsDataDetailedStatsRequestsSeries => '请求数';

  @override
  String get settingsDataDetailedStatsInputOutputTitle => '输入 / 输出消耗趋势';

  @override
  String get settingsDataDetailedStatsInputOutputSubtitle =>
      '按天统计输入与输出 Token 变化';

  @override
  String get settingsDataDetailedStatsProviderPieTitle => '供应商分布';

  @override
  String get settingsDataDetailedStatsModelPieTitle => '模型分布';

  @override
  String get settingsDataDetailedStatsChatPieTitle => '会话分布';

  @override
  String get settingsDataDetailedStatsTotalTokens => '总 Token';

  @override
  String get settingsDataDetailedStatsTopRequestsTitle => '单次请求峰值';

  @override
  String get settingsDataDetailedStatsTopRequestsSubtitle =>
      '单次调用中 Token 消耗最高的记录';

  @override
  String get settingsDataDetailedStatsTopChatsTitle => '会话排行';

  @override
  String get settingsDataDetailedStatsTopChatsSubtitle => '按会话累计 Token 消耗排序';

  @override
  String get settingsDataDetailedStatsOther => '其他';

  @override
  String settingsDataDetailedStatsInputOutputSummary(
    String input,
    String output,
    String chatTitle,
    String time,
  ) {
    return '输入 $input · 输出 $output · $chatTitle · $time';
  }

  @override
  String settingsDataDetailedStatsRequestModelSummary(
    int requests,
    int models,
  ) {
    return '$requests 次请求 · $models 个模型';
  }

  @override
  String settingsDataDetailedStatsRequestCountSummary(int requests) {
    return '$requests 次请求';
  }

  @override
  String get settingsDataDetailedStatsUnlabeledProvider => '未标记供应商';

  @override
  String get settingsDataDetailedStatsUnlabeledModel => '未标记模型';

  @override
  String get settingsDataDetailedStatsUntitledChat => '未命名会话';

  @override
  String get settingsDataBackupSection => '备份与恢复';

  @override
  String get settingsDataChatHistoriesBackup => '聊天数据';

  @override
  String get settingsDataChatHistoriesBackupDescription =>
      '备份全部聊天和消息；恢复时按聊天 ID 更新或新增。';

  @override
  String get settingsDataModelConfigsBackup => '模型配置';

  @override
  String get settingsDataModelConfigsBackupDescription =>
      '备份全部模型配置，包含模型参数和 API Key 池。';

  @override
  String settingsDataBackupCount(int count) {
    return '当前 $count 项';
  }

  @override
  String get settingsDataExportBackupJson => '导出备份';

  @override
  String get settingsDataImportBackupJson => '恢复数据';

  @override
  String settingsDataBackupImportResult(
    int newCount,
    int updatedCount,
    int skippedCount,
  ) {
    return '恢复完成：新增 $newCount，更新 $updatedCount，跳过 $skippedCount。';
  }

  @override
  String settingsDataBackupImportError(String error) {
    return '恢复失败：$error';
  }

  @override
  String settingsDataBackupExportError(String error) {
    return '导出失败：$error';
  }

  @override
  String get settingsDataSnapshotBackupTitle => '完整快照';

  @override
  String get settingsDataExportRawSnapshot => '导出完整快照';

  @override
  String get settingsDataImportRawSnapshot => '恢复完整快照';

  @override
  String get settingsDataExportRawSnapshotDescription =>
      '将聊天、插件数据、模型设置和本地文件打包为 .opsnapshot 文件。';

  @override
  String get settingsDataDatabaseBackup => '数据库备份';

  @override
  String get settingsDataDatabaseBackupDescription =>
      '每天自动保存一份数据库文件，也可随时手动备份，保留最近 10 份备份。附件和工作区文件单独存放。';

  @override
  String get settingsDataBackupScheduled => '每日备份已开启';

  @override
  String get settingsDataBackupUnavailable => '请选择可用的文件夹以开启每日备份';

  @override
  String get settingsDataBackupNow => '立即备份';

  @override
  String get settingsDataBackupSaved => '数据库备份已保存。';

  @override
  String get settingsDataRecoverySection => '恢复数据';

  @override
  String get settingsDataRestoreDatabaseDescription =>
      '从备份目录按日期选择一份数据库，恢复后以这份数据为准同步到其他设备。';

  @override
  String get settingsDataRestoreArchiveDescription =>
      '用 Operit2 的完整快照替换当前运行数据，恢复后会重启应用。';

  @override
  String get settingsDataImportSection => '导入数据';

  @override
  String get settingsDataImportOperit1Description =>
      '选择 Operit1 快照，预览后迁移聊天、模型配置和资源。';

  @override
  String get settingsDataImportChatJson => '导入聊天 JSON';

  @override
  String get settingsDataImportChatJsonDescription => '新增聊天，已有相同 ID 的聊天会更新。';

  @override
  String get settingsDataImportModelJson => '导入模型配置 JSON';

  @override
  String get settingsDataImportModelJsonDescription =>
      '新增模型服务商配置，已有相同 ID 的配置会更新。';

  @override
  String get settingsDataImportAction => '确认导入';

  @override
  String get settingsDataReadingSnapshot => '正在读取快照';

  @override
  String get settingsDataPreparingPreview => '正在生成预览';

  @override
  String settingsDataOperit1ImportResult(int chatCount, int messageCount) {
    return '已导入 $chatCount 个聊天、$messageCount 条消息。';
  }

  @override
  String get settingsDataExportSection => '导出文件';

  @override
  String get settingsDataExportChatJson => '导出聊天 JSON';

  @override
  String get settingsDataExportModelJson => '导出模型配置 JSON';

  @override
  String settingsDataSnapshotBytes(int bytes) {
    return '快照大小：$bytes 字节';
  }

  @override
  String get settingsDataSnapshotImported => '快照恢复完成。';

  @override
  String settingsDataSnapshotExportError(String error) {
    return '快照导出失败：$error';
  }

  @override
  String settingsDataSnapshotImportError(String error) {
    return '快照恢复失败：$error';
  }

  @override
  String get settingsDataSnapshotRestoreConfirmTitle => '恢复完整快照';

  @override
  String settingsDataSnapshotRestoreConfirmMessage(
    int formatVersion,
    int fileCount,
    String createdAt,
    int bytes,
  ) {
    return '恢复会替换当前 runtime 数据。\n格式版本：$formatVersion\n文件数量：$fileCount\n创建时间：$createdAt\n快照大小：$bytes 字节';
  }

  @override
  String get settingsDataSnapshotRestoreConfirmAction => '确认恢复';

  @override
  String get settingsDataImportOperit1Snapshot => '从 Operit1 导入';

  @override
  String get settingsDataOperit1SnapshotImported => 'Operit1 快照导入完成。';

  @override
  String settingsDataOperit1SnapshotImportError(String error) {
    return 'Operit1 快照导入失败：$error';
  }

  @override
  String settingsDataOperit1SnapshotImportConfirmMessage(
    String fileName,
    int formatVersion,
    String chatModelId,
    int chatCount,
    int messageCount,
    int fileCount,
    int byteCount,
  ) {
    return '将导入 Operit1 快照到当前 Runtime。\n文件：$fileName\n格式版本：$formatVersion\n聊天模型：$chatModelId\n聊天：$chatCount 个，消息：$messageCount 条\n资源文件：$fileCount 个\n快照大小：$byteCount 字节';
  }

  @override
  String get settingsDataOperit1SnapshotImportAction => '开始导入';

  @override
  String get settingsDataAdvancedBackupOptions => '高级选项';

  @override
  String get settingsDataAdvancedBackupOptionsDescription => '单项 JSON 导出与恢复';

  @override
  String get settingsRuntimeNetworkControl => '网络控制';

  @override
  String get settingsRuntimeNetworkControlDescription => '管理设备身份与权限，查看操作记录';

  @override
  String get settingsRuntimeIdentitiesAndPermissions => '身份与权限';

  @override
  String get settingsRuntimeControlInitialize => '初始化控制';

  @override
  String get settingsRuntimeControlRoles => '角色';

  @override
  String get settingsRuntimeControlIdentities => '身份';

  @override
  String get settingsRuntimeControlAuditAccepted => '已执行';

  @override
  String get settingsRuntimeControlAuditRejected => '已拒绝';

  @override
  String get settingsRuntimeControlAuditIssuer => '操作设备';

  @override
  String get settingsRuntimeControlAuditDetails => '技术详情';

  @override
  String get settingsRuntimeControlAuditBootstrap => '初始化空间权限';

  @override
  String get settingsRuntimeControlAuditAdmit => '接纳设备';

  @override
  String get settingsRuntimeControlAuditMerge => '合并设备空间';

  @override
  String get settingsRuntimeControlAuditPolicy => '更新权限策略';

  @override
  String get settingsRuntimeControlAudit => '操作记录';

  @override
  String get settingsRuntimeControlAddRole => '新建身份';

  @override
  String get settingsRuntimeControlGrantRole => '授予角色';

  @override
  String get settingsRuntimeControlAddIdentity => '添加身份';

  @override
  String get settingsRuntimeControlBindDevice => '绑定设备';

  @override
  String get settingsRuntimeControlRoleName => '身份名称';

  @override
  String get settingsRuntimeControlCapabilities => '允许这个身份执行的操作';

  @override
  String get settingsRuntimeControlManagedDevices => '这个角色可以管理哪些设备（不选表示全部）';

  @override
  String get settingsRuntimeControlIdentityName => '身份名称';

  @override
  String get settingsRuntimeControlDeviceId => '设备 ID';

  @override
  String get settingsRuntimeControlNoAudit => '暂无操作记录，身份和设备的变更会显示在这里';

  @override
  String settingsRuntimeControlAuditCount(int count) {
    return '$count 条记录';
  }

  @override
  String get settingsRuntimeControlNoBindings => '暂无设备绑定';

  @override
  String get settingsRuntimeControlGranted => '已授予';

  @override
  String get settingsRuntimeControlRevoked => '已撤销';

  @override
  String get settingsRuntimeControlRemoveDevice => '移除设备';

  @override
  String get settingsRuntimeControlDisconnectDevice => '隔离设备';

  @override
  String get settingsRuntimeControlRemoved => '已移除';

  @override
  String get settingsRuntimeControlDisconnected => '已隔离';

  @override
  String get settingsRuntimeControlAdmitDevice => '解除隔离设备';

  @override
  String get settingsRuntimeControlAllDevices => '全部设备';

  @override
  String get settingsRuntimeControlManages => '可管理';

  @override
  String get settingsRuntimeControlLocalIdentity => '本机身份';

  @override
  String get settingsRuntimeControlCurrentIdentity => '当前身份';

  @override
  String get settingsRuntimeControlCurrentCapabilities => '可用权限';

  @override
  String get settingsRuntimeControlManageIdentities => '管理身份';

  @override
  String get settingsRuntimeControlAssignIdentity => '设置设备身份';

  @override
  String get settingsRuntimeControlClearIdentity => '重置为默认身份';

  @override
  String get settingsRuntimeControlDeviceAdmitted => '已解除隔离，等待设备重连';

  @override
  String get settingsRuntimeControlIdentityResetDone => '身份已重置为默认用户';

  @override
  String get settingsRuntimeControlIdentityDefinitions => '身份权限';

  @override
  String settingsRuntimeControlIdentityCount(int count) {
    return '$count 个身份';
  }

  @override
  String get settingsRuntimeControlIdentityAssignment => '身份分配';

  @override
  String get settingsRuntimeControlNoIdentity => '未设置身份';

  @override
  String get settingsRuntimeControlOnline => '在线';

  @override
  String get settingsRuntimeControlOffline => '离线';

  @override
  String get settingsRuntimeControlCapabilityAll => '全部权限';

  @override
  String get settingsRuntimeControlCapabilityAuditRead => '查看审计记录';

  @override
  String get settingsRuntimeControlCapabilityNetworkRelay => '中继网络流量';

  @override
  String get settingsRuntimeControlCapabilityStorageProvide => '保存共享数据副本';

  @override
  String get settingsRuntimeControlCapabilityRuntimeExecute => '承载 Core 执行';

  @override
  String get settingsRuntimeControlCapabilityViewDevices => '查看设备与当前身份';

  @override
  String get settingsRuntimeControlCapabilityApproval => '审批授权';

  @override
  String chatRoutePermissionDenied(Object targetNodeId, Object capability) {
    return '权限不足：目标设备 $targetNodeId 没有 $capability 权限。';
  }

  @override
  String get settingsRuntimeControlRoleAdministrator => '管理员';

  @override
  String get settingsRuntimeControlRoleRelay => '中继节点';

  @override
  String get settingsRuntimeControlRoleEdge => '边缘节点';

  @override
  String get settingsRuntimeControlRoleUser => '普通用户';

  @override
  String get pluginLoadingTitle => '正在加载';

  @override
  String get pluginLoadingSkip => '跳过';

  @override
  String get pluginLoadingCollapse => '收起';

  @override
  String pluginLoadingStatus(int started, int total) {
    return '已启动: $started / $total';
  }

  @override
  String pluginLoadingCurrentTask(String task) {
    return '正在加载 $task';
  }

  @override
  String get pluginLoadingSuccess => '加载成功';

  @override
  String get pluginLoadingFailed => '加载失败';

  @override
  String get pluginLoadingWaiting => '等待中';

  @override
  String get pluginLoadingKindPackage => '包';

  @override
  String get pluginLoadingKindPlugin => '插件';

  @override
  String get pluginLoadingKindMcp => 'MCP';

  @override
  String get pluginLoadingCompleteSuccess => '包和插件已全部加载';

  @override
  String get pluginLoadingCompleteWithFailures => '部分包或插件加载失败';

  @override
  String get pluginLoadingNoLogs => '没有日志';

  @override
  String get chatRouteLocal => '本地';

  @override
  String chatRouteRemote(String platform) {
    return '远程$platform';
  }

  @override
  String chatRouteRemoteOffline(String platform) {
    return '远程$platform 离线';
  }

  @override
  String get chatRouteLoading => '正在读取运行设备';

  @override
  String get chatRouteUnknown => '运行设备状态未知';

  @override
  String get chatRouteClaimHostPrompt => '当前设备宿主未找到，是否切换为当前设备？';

  @override
  String get chatRouteClaimHostYes => '是';

  @override
  String get chatRouteClaimHostNo => '否';

  @override
  String edgePairingCodeTitle(String deviceName) {
    return '输入 $deviceName 的配对码';
  }

  @override
  String get edgePairingCodeHint => '查看设备提供的 6 位配对码。';

  @override
  String get chatMessageResponse => '回复';

  @override
  String get chatMessagePrompt => '提示词';

  @override
  String chatMessagePromptBy(String sender) {
    return '$sender 的提示词';
  }

  @override
  String chatMessageTokensTooltip(String input, String output) {
    return 'Token: ↑$input · ↓$output';
  }

  @override
  String chatMessageTokensCachedTooltip(
    String input,
    String cached,
    String output,
  ) {
    return 'Token: ↑$input（缓存: $cached）· ↓$output';
  }

  @override
  String chatMessageTimingTooltip(String wait, String output) {
    return '耗时: $wait 等待 · $output 输出';
  }

  @override
  String chatMessageTimeTooltip(String time) {
    return '时间: $time';
  }

  @override
  String get chatMessageInfoDialogTitle => '消息信息';

  @override
  String get chatMessageDeleteConfirmTitle => '确认删除';

  @override
  String get chatMessageDeleteConfirmMessage => '确定删除这条消息？';

  @override
  String chatMessageSender(String sender) {
    return '发送者: $sender';
  }

  @override
  String chatMessageTimestamp(String timestamp) {
    return '时间戳: $timestamp';
  }

  @override
  String chatMessageRole(String roleName) {
    return '回复者: $roleName';
  }

  @override
  String chatMessageModel(String modelName) {
    return '模型: $modelName';
  }

  @override
  String chatMessageProvider(String provider) {
    return '提供商: $provider';
  }

  @override
  String chatMessageTokensInput(String count) {
    return '输入 token: $count';
  }

  @override
  String chatMessageTokensCached(String count) {
    return '缓存输入 token: $count';
  }

  @override
  String chatMessageTokensOutput(String count) {
    return '输出 token: $count';
  }

  @override
  String chatMessageWaitDuration(String duration) {
    return '等待耗时: $duration';
  }

  @override
  String chatMessageOutputDuration(String duration) {
    return '输出耗时: $duration';
  }

  @override
  String chatMessageTokenSpeed(String speed) {
    return 'Token 速率: $speed';
  }

  @override
  String chatMessageCacheShort(String count) {
    return '缓存 $count';
  }

  @override
  String chatMessageCacheHitRate(String rate) {
    return '缓存命中率: $rate';
  }

  @override
  String get settingsPeerPortModeHelp =>
      '默认由系统分配可用端口，并通过局域网发现公布。固定模式使用填写的监听地址和端口，端口被占用时会报错。';

  @override
  String get settingsPeerPortMode => '端口分配方式';

  @override
  String get settingsPeerPortModeFixed => '固定监听地址和端口';

  @override
  String get settingsPeerPortModeAutomatic => '自动分配端口';

  @override
  String get settingsPeerNetworkDiscoveryHelp =>
      '跨网络发现需要共同的目录地址和组密钥。要由本机提供目录，请留空目录地址并设置组密钥。';

  @override
  String get settingsPeerDiscoveryDirectory => '发现目录地址（可选）';

  @override
  String get settingsPeerDiscoveryGroup => '发现组密钥';

  @override
  String get settingsPeerDiscoveryGenerateKey => '生成新的发现组密钥';

  @override
  String get settingsPeerDiscoveryCopyKey => '复制发现组密钥';

  @override
  String get settingsPeerDiscoveryPort => '目录监听端口';

  @override
  String get settingsPeerDiscoveryPortHelp => '仅目录设备使用此端口；其他设备使用目录地址中的端口。';

  @override
  String get settingsPeerNetworkDiscoveryInvalid =>
      '请检查发现设置：目录为不含路径的 HTTP(S) 地址，密钥为 16–128 字节；本机提供目录时，监听端口应为 1–65535。';

  @override
  String get settingsPeerAdvanced => '高级选项';

  @override
  String get settingsPeerDiscoveryUnavailable =>
      '当前 Host 不支持在局域网广播监听服务。支持的协议仍可通过地址直接连接。';

  @override
  String settingsPeerTransportUnavailable(String transport) {
    return '当前 Host 不支持 $transport 监听。';
  }

  @override
  String get settingsPeerTransportHelp =>
      '暴露方式（可多选）。HTTP、WebSocket 和 TCP 共用同一个监听端口，可自由组合。蓝牙需要平台支持。关闭发现并取消全部选择可停止监听。修改设置会中断现有连接；仅关闭发现不会关闭直接连接。';

  @override
  String get settingsPeerBindAddress => '监听 IP 地址';

  @override
  String get settingsPeerBindAddressHelp => '例如 0.0.0.0，允许局域网访问；也支持 IPv6 地址。';

  @override
  String get settingsPeerBindPort => '监听端口';

  @override
  String get settingsPeerBindPortHelp => '固定模式使用此端口监听。';

  @override
  String get settingsPeerBindPortAutomaticHelp => '由系统分配可用端口；启动后显示实际端口。';

  @override
  String get settingsPeerDiscoveryNeedsTransport => '开启允许被搜索前，请至少选择一种暴露方式。';

  @override
  String get settingsPeerAddressRequired => '请输入监听 IP 地址。';

  @override
  String get settingsPeerPortRequired => '请输入 1 到 65535 之间的端口。';

  @override
  String get settingsPeerApplied => '监听设置已生效。';

  @override
  String settingsPeerRestoreFailed(String error) {
    return '恢复原监听配置失败：$error';
  }

  @override
  String get settingsPeerCodeInstructions =>
      '在另一台设备上输入此验证码以完成配对。验证码五分钟内有效，请勿提供给陌生人。';

  @override
  String get settingsPeerSixDigitCode => '请输入接收设备上显示的六位配对码。';

  @override
  String get spaceJoinRequests => '空间加入申请';

  @override
  String spaceJoinReviewer(String name) {
    return '审批人：$name';
  }

  @override
  String get spaceJoinWaitingReviewer => '等待有审批权限的设备上线';

  @override
  String get spaceJoinPending => '等待批准';

  @override
  String get spaceJoinApproving => '正在处理审批结果';

  @override
  String get spaceJoinApproved => '已批准，正在完成加入';

  @override
  String get spaceJoinJoined => '已加入';

  @override
  String get spaceJoinRejected => '已拒绝';

  @override
  String get spaceJoinCancelled => '已取消';

  @override
  String get spaceJoinExpired => '已过期';

  @override
  String get spaceJoinSubmit => '提交申请';

  @override
  String get spaceJoinApprovalTitle => '空间加入申请';

  @override
  String spaceJoinApprovalDescription(String name, String space) {
    return '$name 申请加入「$space」。批准前不会共享空间数据。';
  }

  @override
  String get spaceJoinApprove => '批准';

  @override
  String get spaceJoinReject => '拒绝';

  @override
  String get spaceJoinRetry => '重新申请';

  @override
  String get spaceJoinKeepWaiting => '后台等待';

  @override
  String get spaceJoinCancel => '取消申请';

  @override
  String get spaceJoinCancelFailed => '未能确认申请已取消，请检查连接或稍后重试。';

  @override
  String get spaceJoinRefreshingFailed => '暂时无法联系设备。申请已保留，会继续重试。';

  @override
  String get spaceJoinAssignmentChanged => '该申请已转交或已处理。';

  @override
  String get spaceJoinProgressTitle => '申请加入空间';

  @override
  String get spaceJoinSending => '正在提交申请…';

  @override
  String get spaceJoinSubmitFailed => '申请暂时未能提交，请检查连接后重试。';

  @override
  String get spaceJoinNoDataYet => '批准前，你当前的空间不会改变。关闭窗口后，申请仍会在后台等待。';

  @override
  String get deviceSpaceAddDevice => '添加设备';

  @override
  String get deviceSpaceDevices => '设备';

  @override
  String get deviceSpaceMemberNotPaired => '空间成员 · 未配对';

  @override
  String get deviceSpaceMemberPaired => '空间成员 · 已配对';

  @override
  String get deviceSpaceNotPaired => '未配对';

  @override
  String get deviceSpaceMember => '空间成员';

  @override
  String get deviceSpaceNonMember => '非本空间成员';

  @override
  String get deviceSpaceReachable => '可达';

  @override
  String get deviceSpaceUnreachable => '暂不可达';

  @override
  String get deviceSpacePairedOnly => '已配对';

  @override
  String get deviceSpaceDirectLink => '直链';

  @override
  String deviceSpaceRelayHops(int hops) {
    return '$hops 跳';
  }

  @override
  String get deviceSpaceRelayPath => '路径';

  @override
  String get deviceSpaceLocalDevice => '本机';

  @override
  String get deviceSpaceManageDevice => '管理设备';

  @override
  String get deviceSpaceConnectDirect => '与本机配对';

  @override
  String get deviceSpaceConnectDirectHint =>
      '该设备已是本空间成员。配对用于建立它与本机的信任关系，无需重新加入空间；未配对时也可能通过自动连接或其他成员通信。请输入对方显示的六位确认码完成配对。';

  @override
  String get deviceSpaceUpdateEndpoint => '更新配对地址';

  @override
  String get deviceSpaceUpdateEndpointLabel => '配对地址';

  @override
  String get deviceSpaceUpdateEndpointHint =>
      '例如 ws://主机:端口/link 或 主机:端口 —— 填对方当前的监听端口';

  @override
  String get deviceSpaceUpdateEndpointSaved => '配对地址已更新';

  @override
  String deviceSpaceDirectLinkEstablished(String device) {
    return '已与本机配对：$device';
  }

  @override
  String get deviceSpaceUnpair => '解除配对';

  @override
  String get deviceSpaceMore => '更多设备操作';

  @override
  String get deviceSpaceConnectionSettings => '连接设置';

  @override
  String get deviceSpaceViewRequest => '查看申请';

  @override
  String get devicePickerNearby => '附近设备';

  @override
  String devicePickerDiscoveryFailed(String error) {
    return '附近设备发现失败：$error';
  }

  @override
  String get devicePickerEmpty => '暂未发现可连接的设备';

  @override
  String get devicePickerHint => '选择局域网或同一中继器中的设备，输入对方显示的配对码即可连接。';

  @override
  String get devicePickerManual => '通过地址连接';

  @override
  String get deviceSpaceMyRequests => '我发出的';

  @override
  String get deviceSpaceMyReviews => '待我审批';

  @override
  String get deviceSpaceNoRequests => '暂无申请';

  @override
  String get workspaceUndo => '撤销';

  @override
  String get workspaceRedo => '重做';

  @override
  String workspaceInsertSymbol(String symbol) {
    return '插入 $symbol';
  }

  @override
  String get settingsAppearanceThemeConfig => '主题配置';

  @override
  String get settingsAppearanceThemeConfigCustom => '未绑定的外观';

  @override
  String get settingsAppearanceThemeConfigCreate => '新建主题配置';

  @override
  String get settingsAppearanceThemeConfigRename => '重命名主题配置';

  @override
  String get settingsAppearanceThemeConfigDelete => '删除当前未启用的主题配置';

  @override
  String get settingsAppearanceThemeConfigName => '主题名称';

  @override
  String get settingsAppearanceThemeConfigNameRequired => '请输入主题名称';

  @override
  String get settingsAppearanceThemeConfigCustomHint =>
      '创建主题保存你的外观。点击卡片切换，点击编辑调整细节。';

  @override
  String get settingsAppearanceThemeConfigEditingHint =>
      '点击卡片切换主题；上方明暗切换仅修改当前主题。编辑后自动保存。';

  @override
  String settingsAppearanceThemeConfigFailed(String detail) {
    return '主题操作失败：$detail';
  }

  @override
  String get settingsRuntimeControlEditRole => '编辑角色';

  @override
  String get settingsRuntimeControlDeleteRole => '删除角色';

  @override
  String settingsRuntimeControlDeleteRoleTitle(String roleName) {
    return '删除角色 $roleName？';
  }

  @override
  String get settingsRuntimeControlDeleteRoleMessage =>
      '持有该角色的设备将回退为默认的普通用户身份。';

  @override
  String get settingsAppearanceThemeConfigSource => '创建来源';

  @override
  String get settingsAppearanceThemeConfigFromDefaults => '默认外观';

  @override
  String get settingsAppearanceThemeConfigFromCurrent => '当前外观';

  @override
  String settingsAppearanceThemeConfigInherit(String name) {
    return '继承：$name';
  }

  @override
  String settingsAppearanceThemeConfigFromTemplate(String name) {
    return '模板：$name';
  }

  @override
  String get settingsAppearanceThemeConfigDefaultsHint => '从软件默认样式开始';

  @override
  String get settingsAppearanceThemeConfigCurrentHint => '复制现在的外观设置';

  @override
  String get settingsAppearanceThemeConfigSavedSources => '继承已有配置';

  @override
  String get settingsAppearanceThemeConfigPluginSources => '从插件模板新建';

  @override
  String get settingsAppearanceThemeConfigSourceHint =>
      '模板来自已安装的插件。新建后可独立编辑，并沿用外观配置同步。';

  @override
  String get settingsAppearanceLoadFailed => '无法加载外观设置';

  @override
  String get settingsAppearanceRepairHint =>
      '已保存的外观没有被替换。修复资源后可以重试，也可以主动重置外观。重置会保留头像和已保存的配置，并切换到自定义外观。';

  @override
  String settingsAppearanceAssetBackgroundFailed(String reference) {
    return '背景图片无法加载，已使用默认背景（$reference）。';
  }

  @override
  String settingsAppearanceAssetVideoFailed(String reference) {
    return '背景视频无法播放，已使用默认背景（$reference）。';
  }

  @override
  String settingsAppearanceAssetBubbleFailed(String reference) {
    return '气泡图片无法加载，已使用默认气泡颜色（$reference）。';
  }

  @override
  String settingsAppearanceAssetPreviousRetained(String reference) {
    return '此主题资源无法加载，暂用上一张图片或媒体（$reference），其他主题设置仍有效。';
  }

  @override
  String get settingsAppearanceAssetRetry => '重试';

  @override
  String get settingsAppearanceAssetReimportHint =>
      '重试后仍无法加载时，请重新选择并导入可读取的图片或可播放的视频。';

  @override
  String settingsAppearanceAssetImportFailed(String reason) {
    return '背景资源没有生效：$reason。请选择可读取的图片或可播放的视频。';
  }

  @override
  String get settingsAppearanceRetry => '重试';

  @override
  String get settingsAppearanceResetAfterError => '重置外观';

  @override
  String get backgroundWorkIdle => '当前没有正在运行的工作';

  @override
  String get backgroundWorkRunningCount => '项工作正在运行';

  @override
  String get backgroundWorkWaiting => '等待你确认';

  @override
  String get backgroundWorkWaitingCount => '项待确认';

  @override
  String get backgroundWorkCompleted => '已完成';

  @override
  String get backgroundWorkFailed => '执行失败，打开查看详情';

  @override
  String get backgroundWorkCancelled => '已停止';

  @override
  String get backgroundWorkProcessing => '正在准备';

  @override
  String get backgroundWorkConnecting => '正在连接';

  @override
  String get backgroundWorkReceiving => '正在生成回复';

  @override
  String get backgroundWorkTool => '正在执行工具';

  @override
  String get backgroundWorkToolResult => '正在处理工具结果';

  @override
  String get backgroundWorkSummarizing => '正在整理上下文';

  @override
  String get backgroundWorkPlan => '正在执行计划';

  @override
  String get backgroundWorkOpen => '查看会话';

  @override
  String get backgroundWorkReview => '查看并确认';

  @override
  String get backgroundWorkStop => '停止';

  @override
  String get localModelsDeviceOnly => '保存在此设备';

  @override
  String get localModelsDeviceOnlyDescription =>
      '模型权重、下载进度和安装记录仅保存在当前设备，不参与设备空间同步。聊天可通过路由使用安装了模型的设备。';

  @override
  String get localModelsRunChat => '推理与设置';

  @override
  String get localModelsUseForChat => '用于聊天';

  @override
  String get localModelsChatActivated => '已设为聊天模型';

  @override
  String get localModelsPrompt => '输入提示词';

  @override
  String get localModelsGenerate => '开始推理';

  @override
  String get localModelsGenerating => '正在推理…';

  @override
  String get localModelsThreads => 'CPU 线程数';

  @override
  String get localModelsContextSize => '上下文长度（token）';

  @override
  String get localModelsBatchSize => '批次大小';

  @override
  String get localModelsUnload => '释放模型内存';

  @override
  String get localModelsCpuBackend => '本机 CPU 推理';

  @override
  String get localModelsLlmDescription =>
      '下载 GGUF 模型使用 llama.cpp，或下载 MNN 模型包。安装后可在这里试运行，或设为聊天模型。';

  @override
  String get localModelsInvalidSettings => '请检查线程数、上下文长度和批次大小。';

  @override
  String get localModelsFilterAll => '全部模型';

  @override
  String get localModelsFilterInstalled => '已安装';

  @override
  String get localModelsSearchCatalog => '搜索模型名称、标签或推理引擎';

  @override
  String get deviceSpaceSyncPeer => '空间设备';

  @override
  String deviceSpaceSyncActive(String device) {
    return '正在与 $device 同步';
  }

  @override
  String deviceSpaceSyncCompleted(String device) {
    return '与 $device 同步完成';
  }

  @override
  String get deviceSpaceSyncOtherLinks => '其他设备的同步';

  @override
  String get deviceSpaceSyncFailed => '同步失败';

  @override
  String get deviceSpaceSyncRawError => '查看原始错误';

  @override
  String get deviceSpaceSyncChecking => '正在检查数据差异';

  @override
  String get deviceSpaceSyncRecords => '正在交换数据记录';

  @override
  String deviceSpaceSyncRecordProgress(int completed, int total, int percent) {
    return '$completed / $total 条 · $percent%';
  }

  @override
  String deviceSpaceSyncPendingCount(int count) {
    return '待应用 $count 条';
  }

  @override
  String deviceSpaceSyncCounting(int count) {
    return '正在统计总量 · 已处理 $count 条';
  }

  @override
  String get deviceSpaceSyncFiles => '正在传输并校验文件';

  @override
  String get deviceSpaceSyncRetrying => '同步暂时中断，稍后自动重试';

  @override
  String get deviceSpaceSyncPending => '部分数据尚未处理完成';

  @override
  String deviceSpaceSyncCurrentFile(String done, String total) {
    return '当前文件：$done / $total';
  }

  @override
  String deviceSpaceSyncTransferred(int count, String bytes) {
    return '已交换 $count 条记录 · 已传输 $bytes';
  }

  @override
  String get deviceSpaceSyncBackground => '可以继续使用，同步会在后台完成';

  @override
  String get chatFileDownloadTitle => '将聊天文件下载到本机';

  @override
  String get chatFileDownloadSubtitle => '首次打开，由你决定是否下载';

  @override
  String get chatFileDownloadConfirm => '下载并开启同步';

  @override
  String get chatFileDownloadLater => '暂不下载';

  @override
  String get chatFileDownloadEstimate => '预计下载';

  @override
  String chatFileDownloadCount(int count) {
    return '$count 个文件 · 附件、对话产出和同步目录';
  }

  @override
  String get chatFileDownloadAutoTitle => '下载后，后续变更自动同步';

  @override
  String get chatFileDownloadAutoBody => '同一工作区的文件只需下载一份。';

  @override
  String get chatFileDownloadMountTitle => '挂载的项目文件保留在来源设备';

  @override
  String get chatFileDownloadMountBody => '外部项目目录、依赖及编译产物不会随聊天复制。';

  @override
  String get chatFileDownloadEstimateHint =>
      '估算基于当前文件清单，实际下载量可能变化。暂不下载也可查看聊天，重新进入时可再次选择。';

  @override
  String get workspaceUnboundProjectHint =>
      '可直接生成文档、图片和小脚本。开发项目请先创建或选择工作区，再挂载本地项目文件夹。';

  @override
  String get workspaceMountStorageHint =>
      '同步目录用于文档、图片和小脚本。项目、依赖和编译产物请放在外部挂载文件夹，文件保留在来源设备。';

  @override
  String peerProtocolVersion(int version) {
    return '协议 v$version';
  }

  @override
  String get deviceSpaceVersionIncompatible => '版本不兼容 · 连接不可用';

  @override
  String get peerUnreachable => '无法连接到对方设备。请确认设备在线、地址正确，并检查网络和中继设置。';

  @override
  String get peerDisconnected => '与对方设备的连接已中断，请重新连接后重试。';

  @override
  String get peerAuthorizationRequired => '尚未获得对方设备的连接授权，请先完成配对并确认双方已加入同一空间。';

  @override
  String get peerAccessRevoked => '此设备的连接授权已被撤销或被空间策略停用，请联系空间管理员恢复授权。';

  @override
  String get peerPermissionDenied => '当前身份没有执行此操作的权限，请联系空间管理员检查设备身份及所需权限。';

  @override
  String get peerPairingChanged => '配对状态在连接过程中发生变化，请刷新设备列表并重新配对。';

  @override
  String get peerAlreadyPaired => '此设备已完成配对，请从设备列表建立连接。';

  @override
  String get peerPairingExpired => '此次配对已过期或已取消，请重新发起配对并使用新的确认码。';

  @override
  String get peerPairingCodeInvalid => '请输入对方设备当前显示的六位数字确认码。';

  @override
  String get peerPairingRateLimited => '配对尝试过于频繁，请稍后重新发起配对并使用新的确认码。';

  @override
  String get peerPairingVerificationFailed =>
      '配对验证未通过，请核对对方设备当前显示的确认码，必要时重新发起配对。';

  @override
  String get peerInvalidConnectionCode => '连接码无效或不完整，请从对方设备重新获取完整连接码。';

  @override
  String get peerConnectionCodeVersion => '此连接码使用了不兼容的格式，请更新设备后重新生成连接码。';

  @override
  String get peerConnectionCodeSelf => '这是本机的连接码，请使用另一台设备的连接码。';

  @override
  String get peerReceiverUnavailable => '当前没有可用的接收地址，请在对方设备开启接收连接，或检查已配置的中继。';

  @override
  String get peerRelayUnavailable => '中继当前不可用，请检查中继服务地址、服务状态和访问凭据。';

  @override
  String get peerSecurityFailed => '无法完成安全连接验证，请核对设备地址和配对状态，必要时重新配对。';

  @override
  String get peerServiceUnavailable => '设备连接服务尚未就绪或已关闭，请重新打开应用后重试。';

  @override
  String get peerStreamLimit => '当前连接上的任务过多，请等待部分任务结束后重试。';

  @override
  String get peerMessageLimit => '同步数据超出对方支持的消息大小，请确认双方使用兼容版本后重试。';

  @override
  String get peerInvalidSyncData => '收到的同步数据不符合当前协议，请更新双方设备；若持续失败，请提供日志排查。';

  @override
  String get peerSyncRepairFailed => '同步数据校验或修复失败，请保留原始文件并检查设备存储及同步日志。';

  @override
  String get peerSnapshotChanged => '同步期间数据清单发生变化，请重试以获取最新清单。';

  @override
  String get peerSyncMigrationRequired => '对方的同步数据格式需要升级，请更新并重新打开对方应用后重试。';

  @override
  String get peerSpaceChanged => '设备所属空间或接入入口已变化，请刷新设备列表并重新连接正确的空间。';

  @override
  String get peerRouteUnavailable => '当前没有可用的设备路由，请确认目标设备及中继在线后重试。';

  @override
  String get peerInvalidTarget => '目标设备标识缺失或无效，请刷新设备列表并重新选择设备。';

  @override
  String get peerTargetIsLocal => '所选目标是本机，请选择另一台设备建立连接。';

  @override
  String get peerOperationFailed => '设备连接或同步操作异常中止，请重试；若持续失败，请提供日志排查。';

  @override
  String get peerProtocolUnavailable => '未提供';

  @override
  String peerErrorUnknown(String code) {
    return '设备连接操作失败（$code），请重试；若持续失败，请提供日志排查。';
  }

  @override
  String peerProtocolEndpointVersions(
    String firstDevice,
    String firstVersion,
    String secondDevice,
    String secondVersion,
  ) {
    return '$firstDevice：$firstVersion · $secondDevice：$secondVersion';
  }

  @override
  String get peerPairingProtocolIncompatible => '配对协议不兼容，请更新双方应用后重新配对。';

  @override
  String get peerProtocolMismatch => '设备的同步协议版本不一致，请将设备更新到兼容版本后再同步或切换 Core。';

  @override
  String get peerProtocolIdentityMissing => '对方设备未提供同步协议标识，请检查其版本并重新连接。';

  @override
  String peerProtocolVersions(String localVersion, String remoteVersion) {
    return '本机协议：$localVersion · 对方协议：$remoteVersion';
  }

  @override
  String get deviceSpaceLinkHealthy => '连接正常。';

  @override
  String get deviceSpaceLinkOffline => '这条连接当前不可用，设备仍可能经其他连接到达。';

  @override
  String get deviceSpaceLinkAnnounced => '此连接由所属设备上报，本机无法直接观测。';

  @override
  String get runtimeActivityTitle => '后台任务';

  @override
  String get runtimeActivitySyncing => '正在同步';

  @override
  String get runtimeActivitySyncCompleted => '同步完成';

  @override
  String get runtimeActivityWaiting => '等待重试';

  @override
  String get runtimeActivityExpand => '查看后台任务';

  @override
  String get runtimeActivityLoadingPackages => '加载扩展';

  @override
  String get peerQrTitle => '二维码连接';

  @override
  String get peerQrScan => '扫码连接';

  @override
  String get peerQrShow => '出示连接码';

  @override
  String get peerQrShowHint => '让另一台设备扫描此码，连接到这台设备。';

  @override
  String get peerQrScanHint => '扫描另一台设备的 Operit 连接码。';

  @override
  String get peerQrTrustHint =>
      '二维码有效期为 5 分钟，请仅分享给可信设备。对方确认加入后即可连接；本机有管理员审批权限时会自动批准加入。';

  @override
  String get peerQrConfirmJoin => '确认加入';

  @override
  String get peerQrConfirmJoinHint => '是否确认加入此设备的空间？确认后将直接连接并提交加入，无需输入配对码。';

  @override
  String get peerQrListenerRequired => '请先在连接设置中开启接收连接，并连接到可用的网络。';

  @override
  String get peerQrCopy => '复制连接信息';

  @override
  String get peerQrCopied => '已复制';

  @override
  String get peerQrImport => '从图片识别';

  @override
  String get peerQrPaste => '或粘贴连接信息';

  @override
  String get peerQrRead => '识别连接信息';

  @override
  String get peerQrWrongDevice => '此连接码属于其他设备，请扫描当前所选设备的连接码。';

  @override
  String get peerPairTimeoutHint =>
      '连接超时：未能与对方设备建立连接。常见原因是对方设备的防火墙拦截了入站连接。可改由对方设备发起连接，或在对方设备的防火墙中放行 Operit（公用网络尤其需要）。';

  @override
  String get peerQrImageInvalid => '未能从图片中识别二维码。请选择清晰的二维码图片（不超过 16 MB）。';

  @override
  String get peerQrCameraUnavailable => '此设备暂时无法使用相机扫码，你可以导入二维码图片或粘贴连接信息。';

  @override
  String get peerQrCameraPermission => '需要相机权限才能扫码。请在系统设置中允许相机访问，也可导入图片。';

  @override
  String get peerQrDevice => '连接设备';

  @override
  String get peerQrScanAgain => '重新扫码';

  @override
  String get peerQrMethodsHint => '也可以扫码连接并加入对方空间。';

  @override
  String get toolParametersLabel => '参数';

  @override
  String get toolResultLabel => '执行结果';

  @override
  String toolGroupThinkingCount(int count) {
    return '$count 次思考';
  }

  @override
  String toolGroupCallCount(int count) {
    return '$count 次调用';
  }

  @override
  String toolGroupSearchCount(int count) {
    return '$count 次搜索';
  }

  @override
  String toolEditedFileCount(int count) {
    return '已编辑 $count 个文件';
  }

  @override
  String get toolViewChanges => '查看变更';

  @override
  String toolViewFileDiff(String fileName) {
    return '查看 $fileName 的变更';
  }

  @override
  String get toolGroupCompleted => '已完成';

  @override
  String get toolGroupExecuting => '正在执行';

  @override
  String get settingsDataTimelineTitle => '模型使用时间线';

  @override
  String get settingsDataTimelineHint => '每个模型一条线。双指或滚轮缩放，拖动查看其他时段，点击查看具体用量。';

  @override
  String settingsDataTimelineHours(int hours) {
    return '$hours 小时';
  }

  @override
  String settingsDataTimelineBucket(int minutes) {
    return '每 $minutes 分钟汇总';
  }

  @override
  String settingsDataTimelineSecondsBucket(int seconds) {
    return '每 $seconds 秒汇总';
  }

  @override
  String get settingsDataTimelineEarlier => '更早时段';

  @override
  String get settingsDataTimelineLater => '更晚时段';

  @override
  String get settingsDataTimelineRecent => '最近 3 小时';

  @override
  String get settingsDataTimelineRange => '可见时间范围';

  @override
  String get settingsDataTimelineSelectModel => '点选下方模型以查看用量';

  @override
  String get settingsDataTimelineSpend => '消费金额（估算）';

  @override
  String get settingsDataTimelineCacheRate => '缓存命中率';

  @override
  String get settingsDataTimelineSpendHint => '按当前模型价格估算，与上方共用时间范围。';

  @override
  String get settingsDataTimelineCacheRateHint => '每个时间段的缓存输入 ÷ 总输入；空闲时段不计命中率。';

  @override
  String get settingsDataTimelineNoPrices => '未找到对应的模型价格';

  @override
  String get settingsDataTimelinePricesFailed => '读取模型价格失败，请刷新重试。';

  @override
  String settingsDataTimelineUnpriced(int count) {
    return '$count 次请求的费用未知';
  }

  @override
  String get settingsDataTimelineKnownSpend => '已知消费（估算）';

  @override
  String get settingsDataDetailedStatsRangeLastDay => '最近 24 小时';

  @override
  String get settingsDataTimelineAverageInput => '单次请求平均输入';

  @override
  String get settingsDataTimelineAverageInputHint =>
      '每段总输入 ÷ 请求数，用来观察上下文是否越来越长；空闲时段留空。';

  @override
  String get settingsDataTimelineCacheSavings => '缓存节省金额（估算）';

  @override
  String get settingsDataTimelineCacheSavingsHint =>
      '按当前价格，比较缓存输入与普通输入的费用差；按次计费节省为 0，负数表示缓存更贵。';

  @override
  String settingsDataTimelineTokensPerRequest(String tokens) {
    return '$tokens tokens / 次';
  }

  @override
  String settingsDataTimelineUnknownSavings(int count) {
    return '$count 次请求无法估算节省金额';
  }

  @override
  String get contextStatsSummaryLoadFailed => '无法加载上下文信息';

  @override
  String get contextStatsDevicesLoadFailed => '无法加载设备信息';

  @override
  String get settingsAppearanceThemeLibrary => '我的主题';

  @override
  String get settingsAppearanceThemeLibraryHint => '选一个喜欢的外观，再把它调成你的样子。';

  @override
  String get settingsAppearanceThemeActive => '使用中';

  @override
  String get settingsAppearanceThemeApply => '使用此主题';

  @override
  String get settingsAppearanceThemeMore => '更多主题操作';

  @override
  String get settingsAppearanceThemeDuplicate => '创建副本';

  @override
  String get settingsAppearanceThemeUnboundHint => '保留当前外观，自由调整，不绑定已保存的主题。';

  @override
  String get settingsAppearanceThemeDeleteTitle => '删除主题';

  @override
  String settingsAppearanceThemeDeleteConfirm(String name) {
    return '确定删除「$name」？删除后无法恢复。';
  }

  @override
  String get settingsAppearancePreviewCollapse => '收起';

  @override
  String get settingsAppearancePreviewExpand => '展开';

  @override
  String get settingsAppearanceThemeNew => '新建主题';

  @override
  String get settingsAppearanceDeviceFonts => '设备字体';

  @override
  String get settingsAppearanceChooseDeviceFont => '选择设备字体';

  @override
  String get settingsAppearanceNoDeviceFonts => '没有匹配的设备字体';

  @override
  String get settingsAppearanceDeviceFontPreview =>
      '字体预览：你好，世界\nThe quick brown fox · 0123456789';

  @override
  String get workspaceFileRename => '重命名';

  @override
  String get workspaceFileCopy => '复制';

  @override
  String get workspaceFileCut => '剪切';

  @override
  String get workspaceFilePaste => '粘贴';

  @override
  String get workspaceFileName => '名称';

  @override
  String get workspaceFileInvalidName => '请输入有效名称，不能包含路径分隔符。';

  @override
  String get workspaceDeleteFolderTitle => '删除文件夹？';

  @override
  String workspaceDeleteFolderMessage(String name) {
    return '确定删除“$name”及其全部内容？此操作无法撤销。';
  }

  @override
  String workspaceFileOperationFailed(String error) {
    return '文件操作失败：$error';
  }

  @override
  String workspaceFileCopyName(String name, int index) {
    return '$name（副本 $index）';
  }

  @override
  String get workspaceFileSaving => '文件正在保存，请保存完成后重试。';

  @override
  String get chatBackupChooseTitle => '选择你的备份目录';

  @override
  String get chatBackupTitle => '每日聊天备份';

  @override
  String get chatBackupDescription =>
      '应用运行时每天直接复制整个 SQLite 数据库文件，保留最近 10 份自动备份。包含数据库中的全部数据；附件文件、工作区和单独存储的配置文件不随之复制。';

  @override
  String get chatRestoreTitle => '从数据库备份恢复';

  @override
  String get chatRestoreDescription => '打开存有备份的文件夹，选择要恢复的日期。';

  @override
  String get chatRestoreChooseFolder => '选择恢复来源';

  @override
  String get chatRestoreRefresh => '刷新列表';

  @override
  String get chatRestoreSelected => '恢复所选备份';

  @override
  String get chatRestoreAction => '恢复';

  @override
  String get chatRestoreCancel => '取消';

  @override
  String get chatRestoreEmpty => '此文件夹中没有数据库备份。';

  @override
  String get chatRestoreConfirmTitle => '恢复这份数据库备份？';

  @override
  String chatRestoreConfirmDescription(String name) {
    return '将用 $name 直接覆盖当前数据库文件，数据库中的全部数据都会被替换。请先停止正在运行的对话。恢复后将以这份数据库建立新的同步基线，覆盖其他设备的旧数据。';
  }

  @override
  String get chatRestoreSuccess => '数据库已恢复。下次同步将以这份数据为准。';

  @override
  String get chatRestoreOnboardingTitle => '从以前的备份恢复';

  @override
  String get chatRestoreOnboardingDescription => '找回重装前或卸载前保存在外部目录的聊天记录';

  @override
  String get chatBackupExternalDescription =>
      '请选择应用外的文件夹，确保卸载后备份仍保留。iPhone 和 iPad 请在 iCloud Drive 或其他外部文件提供者中选择目录。';

  @override
  String get chatBackupChoose => '选择备份目录';

  @override
  String get chatBackupLater => '稍后设置';

  @override
  String get chatBackupChange => '更改备份目录';

  @override
  String get chatBackupMissing => '尚未设置备份目录，或原目录已不存在、无法访问。请选择目录以开启每日聊天备份。';

  @override
  String get chatBackupDirectoryUnavailable =>
      '无法使用所选文件夹。请在可用的文件夹（如“文档”或“下载”）下新建目录，并选择该目录。';

  @override
  String get chatBackupReady => '备份目录已就绪。应用启动、回到前台及运行期间会检查每日备份。';

  @override
  String get chatBackupNow => '立即备份聊天';

  @override
  String get chatBackupNever => '尚无成功备份';

  @override
  String chatBackupLastSuccess(String time) {
    return '最近成功备份：$time';
  }

  @override
  String get terminalDistributionsTitle => '下载 Linux 发行版';

  @override
  String get terminalDistributionDownload => '下载安装';

  @override
  String get terminalDistributionInstallAnother => '再装一套';

  @override
  String get terminalInstallQueued => '等待安装';

  @override
  String get terminalInstallConnecting => '正在对下载镜像测速…';

  @override
  String get terminalInstallCancelling => '正在取消…';

  @override
  String get terminalInstallErrorDetails => '查看错误详情';

  @override
  String get terminalInstallDownloading => '正在下载根文件系统';

  @override
  String get terminalInstallVerifying => '正在校验 SHA-256';

  @override
  String get terminalInstallExtracting => '正在安装根文件系统';

  @override
  String get terminalInstallCompleted => '安装完成，可在终端配置中选择';

  @override
  String get terminalInstallCancelled => '已取消安装';

  @override
  String get terminalInstallFailed => '安装失败';

  @override
  String get terminalProfileWslDistribution => 'WSL 发行版';

  @override
  String get terminalProfileWslDistributionRequired => '请选择 WSL 发行版。';

  @override
  String get terminalProfileWslHelp =>
      '请在运行 Core 的 Windows 设备上安装 WSL 发行版，然后重新打开此对话框。';

  @override
  String get appUpdateUnavailableTitle => '暂时无法完成更新';

  @override
  String get appUpdatePlanning => '正在检查更新并自动选择下载源…';

  @override
  String get appUpdateSelectingSource => '正在自动选择下载源…';

  @override
  String get appUpdateAwaitingBase => '需要上一次安装的原始安装包';

  @override
  String get appUpdateValidatingBase => '正在校验所选安装包…';

  @override
  String get appUpdateDownloadingPatch => '正在下载增量补丁…';

  @override
  String get appUpdateDownloadingFull => '正在下载完整安装包…';

  @override
  String get appUpdateVerifyingBase => '正在校验原安装包…';

  @override
  String get appUpdateVerifyingPatch => '正在校验增量补丁…';

  @override
  String get appUpdateExpandingBase => '正在准备原安装包…';

  @override
  String get appUpdateVerifyingExpandedBase => '正在校验更新文件…';

  @override
  String get appUpdateApplyingPatch => '正在合并补丁…';

  @override
  String get appUpdateRestoringPackage => '正在生成新安装包…';

  @override
  String get appUpdateVerifyingPackage => '正在校验新安装包…';

  @override
  String get appUpdateSavingPackage => '正在保存安装包…';

  @override
  String get appUpdatePreparingFiles => '正在准备更新文件…';

  @override
  String get appUpdateReady => '更新已下载并校验完成，等待你确认安装';

  @override
  String get appUpdatePreparingInstall => '正在准备安装，请稍候…';

  @override
  String get appUpdateInstalling => '正在启动更新安装，应用即将重启…';

  @override
  String get appUpdateRestartRequired => '下载完成，重启即可安装新版本';

  @override
  String get appUpdateInstallSubmitted => '安装请求已提交，请完成系统确认';

  @override
  String get appUpdatePermissionRequired => '需要允许安装应用';

  @override
  String get appUpdateUpdateIncomplete => '更新未完成';

  @override
  String get appUpdateInstallIncomplete => '安装未完成';

  @override
  String get appUpdatePreparingDownload => '准备下载更新…';

  @override
  String get appUpdateTitle => '更新 Operit';

  @override
  String get appUpdateNoOriginalInstaller => '我没安装包了';

  @override
  String get appUpdateChooseInstaller => '选择';

  @override
  String get appUpdateBackground => '后台更新';

  @override
  String get appUpdateCancel => '取消更新';

  @override
  String get appUpdateOpenRelease => '前往发布页';

  @override
  String get appUpdateContinueInstall => '继续安装';

  @override
  String get appUpdateRetry => '重试更新';

  @override
  String get appUpdateReinstall => '重新安装';

  @override
  String get appUpdateRestartInstall => '重启并安装';

  @override
  String get appUpdateReopenInstaller => '重新打开安装器';

  @override
  String get appUpdateRestartUpdate => '重启并更新';

  @override
  String get appUpdateSelectOriginalInstaller =>
      '请选择当时安装此应用的原始安装包。校验通过后，将下载增量补丁并合并为新版本安装包。';

  @override
  String get appUpdateProcessingHelp =>
      '正在本机处理更新文件，生成安装包可能需要一些时间。你可以后台更新，稍后点击 Operit 标志查看进度。';

  @override
  String get appUpdateDownloadHelp =>
      '下载完成后会校验并保留安装包，等待你确认更新。你可以关闭此窗口，稍后点击 Operit 标志查看进度。';

  @override
  String get appUpdatePermissionHelp => '请完成系统授权，再点击继续安装。安装包已保留。';

  @override
  String get appUpdateReadyHelp => '点击“重启并更新”后才会开始安装。系统可能要求安装授权。';

  @override
  String get appUpdateRestartHelp => '点击“重启并安装”后，应用会退出、替换为新版本并重新打开。';

  @override
  String get appUpdateSystemInstallHelp =>
      '请在系统安装窗口中完成确认。安装完成后重新打开 Operit；若已关闭安装窗口，可以再次打开。';

  @override
  String get appUpdateInstallerKept => '安装包已保留，重试无需重新下载。';

  @override
  String get appUpdateReleaseNotes => '本次更新内容';

  @override
  String get appUpdateAvailableTitle => '发现新版本';

  @override
  String get appUpdateNow => '立即更新';

  @override
  String get appUpdateAvailable => 'Operit 有新版本可用了';

  @override
  String get appUpdatePromptReady => '更新已准备就绪，确认后将重启应用并安装。';

  @override
  String get appUpdatePromptAvailable => '更新到最新版本，体验最新功能与改进。';

  @override
  String get appUpdateCurrentVersion => '当前版本';

  @override
  String get appUpdateLatestVersion => '最新版本';

  @override
  String get appUpdatePromptLater => '也可以稍后点击侧栏的 Operit 标志继续更新。';

  @override
  String get appUpdateOpenReleaseFailed => '无法打开发布页';

  @override
  String get appUpdateViewProgress => '查看更新进度';

  @override
  String get appUpdateFailedRetry => '更新失败，点击重试';

  @override
  String appUpdateUnavailableHelp(String version, String baseVersion) {
    return '当前无法取得更新所需的安装包，且没有可用的完整包。请自行下载 $version 的安装包进行安装，或找到上一次安装（版本 $baseVersion）的原始安装包后再试。';
  }

  @override
  String appUpdateAvailableVersion(String version) {
    return '发现新版本 $version';
  }

  @override
  String appUpdateInstalledVersion(String version) {
    return '当前版本 $version';
  }

  @override
  String appUpdateOriginalVersionPrompt(String version) {
    return '你还有上一次安装（版本 $version）的安装包吗？';
  }

  @override
  String appUpdatePatchSize(String size) {
    return '增量下载约 $size';
  }

  @override
  String appUpdateStepProgress(int percent) {
    return '当前步骤 $percent%';
  }

  @override
  String appUpdateElapsed(String duration) {
    return '已用时 $duration';
  }

  @override
  String appUpdateDownloadSizePending(String size) {
    return '$size · 正在获取文件大小';
  }

  @override
  String appUpdateBadgeAvailable(String version) {
    return '发现新版本 $version，点击更新';
  }

  @override
  String get apiErrorInvalidParametersTitle => '请求参数有误';

  @override
  String get apiErrorReasoningContentTitle => '请使用支持思考回传的供应商';

  @override
  String get apiErrorReasoningContentMessage =>
      '请求涉及 reasoning_content。请在模型设置中选择 DeepSeek、OpenAI 兼容等支持思考内容回传的供应商类型，并确认与当前 API 接口匹配。';

  @override
  String get apiErrorInvalidParametersMessage =>
      'API 服务器无法处理请求参数，请检查模型名称、模型能力与参数配置，并查看原始错误中的具体原因。';

  @override
  String get apiErrorInvalidKeyTitle => 'API Key 有误';

  @override
  String get apiErrorInvalidKeyMessage =>
      '你的 API Key 未通过服务器验证，请检查密钥是否正确、完整且有效。';

  @override
  String get apiErrorBillingTitle => 'API 欠费';

  @override
  String get apiErrorBillingMessage => 'API 账户余额不足或额度已用完，请到 API 服务商处检查余额并充值。';

  @override
  String get apiErrorBlockedTitle => '请求被服务器风控拒绝';

  @override
  String get apiErrorBlockedMessage =>
      'API 服务器拒绝了请求，可能触发风控或访问限制，请联系 API 服务商确认。';

  @override
  String get apiErrorNotFoundTitle => '接口或模型不存在';

  @override
  String get apiErrorNotFoundMessage =>
      'API 服务器未找到请求的接口或模型，或该资源已下线，请检查服务地址、接口路径和模型名称。';

  @override
  String get apiErrorUnsupportedMethodTitle => '接口不支持此请求方式';

  @override
  String get apiErrorUnsupportedMethodMessage =>
      'API 服务器不支持当前请求方法或功能，请检查供应商类型与接口协议是否匹配。';

  @override
  String get apiErrorUnsupportedContentTitle => '请求内容格式不受支持';

  @override
  String get apiErrorUnsupportedContentMessage =>
      'API 服务器不接受当前内容类型，请检查供应商协议、媒体格式和自定义请求头。';

  @override
  String get apiErrorProxyAuthTitle => '代理验证失败';

  @override
  String get apiErrorProxyAuthMessage => '网络代理要求身份验证，请检查代理账号和认证配置。';

  @override
  String get apiErrorTimeoutTitle => 'API 请求超时';

  @override
  String get apiErrorTimeoutMessage =>
      'API 请求或服务器之间的连接等待超时，请检查网络和 API 服务商状态后重试。';

  @override
  String get apiErrorConflictTitle => '请求状态冲突';

  @override
  String get apiErrorConflictMessage => 'API 服务器报告请求与当前资源状态冲突，请查看原始错误中的冲突原因。';

  @override
  String get apiErrorLengthRequiredTitle => '请求缺少内容长度';

  @override
  String get apiErrorLengthRequiredMessage =>
      'API 服务器要求声明请求内容长度，请联系 API 服务商确认接口要求。';

  @override
  String get apiErrorTooLargeTitle => '请求内容过大';

  @override
  String get apiErrorTooLargeMessage =>
      '消息、附件、请求地址或请求头超过了服务器限制，请按原始错误提示减少对应内容。';

  @override
  String get apiErrorLockedTitle => '资源已锁定';

  @override
  String get apiErrorLockedMessage => 'API 服务器暂时锁定了请求的资源，请稍后重试或联系 API 服务商。';

  @override
  String get apiErrorTooEarlyTitle => '服务器暂不接受此请求';

  @override
  String get apiErrorTooEarlyMessage => 'API 服务器认为请求发送过早，请稍后重试。';

  @override
  String get apiErrorUpgradeRequiredTitle => '接口协议需要升级';

  @override
  String get apiErrorUpgradeRequiredMessage =>
      'API 服务器要求使用其他协议版本，请检查服务地址与供应商协议配置。';

  @override
  String get apiErrorRateLimitedTitle => '服务器限流 / 风控';

  @override
  String get apiErrorRateLimitedMessage =>
      'API 服务器限制了请求频率或触发了风控，请稍后再试或联系 API 服务商。';

  @override
  String get apiErrorLegalRestrictionTitle => '服务因地区或法规限制不可用';

  @override
  String get apiErrorLegalRestrictionMessage =>
      'API 服务器因地区或法律政策拒绝提供资源，请联系 API 服务商确认可用范围。';

  @override
  String get apiErrorInterruptedTitle => '服务器风控 / 请求中断';

  @override
  String get apiErrorInterruptedMessage =>
      'API 请求被中断，可能与服务器风控、网关或连接关闭有关，请结合原始错误联系 API 服务商确认。';

  @override
  String get apiErrorInternalTitle => 'API 服务器内部错误';

  @override
  String get apiErrorInternalMessage =>
      'API 服务器处理请求时发生内部错误，请稍后重试或向 API 服务商提供原始错误。';

  @override
  String get apiErrorGatewayTitle => 'API 网关响应异常';

  @override
  String get apiErrorGatewayMessage => 'API 网关未能从上游服务取得有效响应，请稍后重试或联系 API 服务商。';

  @override
  String get apiErrorUnavailableTitle => 'API 服务暂时不可用';

  @override
  String get apiErrorUnavailableMessage =>
      'API 服务可能正在维护、过载或暂无可用资源，请稍后重试或联系 API 服务商。';

  @override
  String get apiErrorOriginTitle => 'API 源站无法连接';

  @override
  String get apiErrorOriginMessage => 'API 网关无法连接源站，可能是源站离线或路由异常，请联系 API 服务商。';

  @override
  String get apiErrorTlsTitle => 'API 服务器 TLS 或证书异常';

  @override
  String get apiErrorTlsMessage => 'API 网关与源站之间的 TLS 握手或证书验证失败，请联系 API 服务商修复。';

  @override
  String get apiErrorStorageTitle => 'API 服务器资源不足';

  @override
  String get apiErrorStorageMessage => 'API 服务器没有足够的存储资源完成请求，请联系 API 服务商。';

  @override
  String get apiErrorClientTitle => 'API 服务器拒绝请求';

  @override
  String get apiErrorClientMessage => 'API 服务器返回请求错误，请查看原始错误中的具体原因并检查接口配置。';

  @override
  String get apiErrorServerTitle => 'API 服务器异常';

  @override
  String get apiErrorServerMessage => 'API 服务器未能完成请求，请向 API 服务商提供状态码和原始错误。';

  @override
  String apiErrorHttpTitle(int status, String title) {
    return 'HTTP $status：$title';
  }

  @override
  String apiErrorOriginal(String error) {
    return '原始错误：\n$error';
  }

  @override
  String get apiErrorModelExistsTitle => '模型已存在';

  @override
  String get apiErrorModelListTitle => '模型列表拉取失败';

  @override
  String get apiErrorModelListMessage => '没有拿到供应商返回的模型列表，请检查服务地址、访问密钥和网络连接。';

  @override
  String get apiErrorNetworkTitle => '网络连接失败';

  @override
  String get apiErrorNetworkMessage => '无法连接到模型供应商，请检查网络连接和服务地址。';

  @override
  String get apiErrorModelConfigTitle => '模型配置失败';

  @override
  String get apiErrorModelConfigMessage => '模型配置操作出现异常，请查看原始错误中的具体原因。';

  @override
  String apiErrorModelExistsMessage(String modelId, String providerName) {
    return '模型“$modelId”已添加到供应商“$providerName”。';
  }

  @override
  String get chatCopyMessage => '复制消息';

  @override
  String get chatEditResend => '编辑并重发';

  @override
  String get chatRollbackHere => '回滚到此处';

  @override
  String get chatRegenerate => '重新生成';

  @override
  String get chatEditMemory => '修改记忆';

  @override
  String get chatPlaySpeech => '生成/播放语音';

  @override
  String get chatDeleteVariant => '删除当前变体';

  @override
  String get chatReply => '回复';

  @override
  String get chatInsertSummary => '插入总结';

  @override
  String get chatCreateBranch => '创建分支';

  @override
  String get chatMultiSelect => '多选';

  @override
  String get chatMultiSelectExit => '退出多选';

  @override
  String get chatSelectionClear => '清空选择';

  @override
  String get chatSelectionAll => '全选';

  @override
  String get chatSelectionCopy => '复制所选';

  @override
  String get chatGenerateShareImage => '生成长图';

  @override
  String get chatSelectionDelete => '删除所选';

  @override
  String get chatEditMessage => '编辑消息';

  @override
  String get chatEditorVisual => '可视';

  @override
  String get chatPlainText => '纯文本';

  @override
  String get chatMarkdownSource => 'Markdown 源码';

  @override
  String get chatCopyPlainText => '复制纯文本';

  @override
  String get chatCopyMarkdown => '复制 Markdown 源码';

  @override
  String get chatMessageCopied => '消息已复制到剪贴板';

  @override
  String get chatSaveResend => '保存并重发';

  @override
  String get chatUpdateMemory => '更新记忆';

  @override
  String get chatEditorPlainTextContent => '纯文本内容';

  @override
  String get chatEditorParts => '内容片段';

  @override
  String get chatEditorAddText => '添加文本';

  @override
  String get chatEditorAddTag => '添加标签';

  @override
  String get chatEditorText => '文本';

  @override
  String get chatEditorTextHint => '输入文本内容';

  @override
  String get chatEditorEditTag => '编辑标签';

  @override
  String get chatEditorTagName => '标签名';

  @override
  String get chatEditorTagHint => '例如 custom_tag';

  @override
  String get chatEditorAttributes => '属性（可选）';

  @override
  String get chatEditorAttributesHint => '例如 type=\"note\"';

  @override
  String get chatEditorContent => '内容';

  @override
  String get chatRollbackConfirmTitle => '确认回滚工作区';

  @override
  String get chatResendConfirmTitle => '确认编辑并重发';

  @override
  String get chatRollbackConfirmMessage => '这会把工作区恢复到该消息之前的状态，并删除该消息及之后的对话。';

  @override
  String get chatResendConfirmMessage => '这会把工作区恢复到该消息之前的状态，并用编辑后的内容重新发送。';

  @override
  String get chatRollbackConfirm => '确认回滚';

  @override
  String get chatNoWorkspaceChanges => '没有检测到工作区文件变化。';

  @override
  String get chatShareImageGenerating => '正在生成长图...';

  @override
  String chatSelectionCount(int count) {
    return '已选 $count 条';
  }

  @override
  String chatSelectionDeleteConfirm(int count) {
    return '确定删除已选的 $count 条消息？';
  }

  @override
  String chatCopyFailed(String error) {
    return '复制失败：$error';
  }

  @override
  String chatPlainTextConversionFailed(String error) {
    return '纯文本转换失败：$error';
  }

  @override
  String chatPlaySpeechFailed(String error) {
    return '生成/播放语音失败：$error';
  }

  @override
  String chatShareImageFailed(String error) {
    return '生成长图失败：$error';
  }

  @override
  String chatWorkspaceChangeLines(String change, int count) {
    return '$change · $count 行';
  }

  @override
  String get speechTitle => '语音朗读';

  @override
  String get speechIdle => '空闲';

  @override
  String get speechPreparing => '生成中';

  @override
  String get speechPlaying => '播放中';

  @override
  String get speechStopped => '已停止';

  @override
  String get speechError => '出错';

  @override
  String speechQueue(int count) {
    return '队列 $count';
  }

  @override
  String get speechTestText => '你好，我是 Operit 的语音试听。';

  @override
  String get speechTtsMissingId => 'TTS 配置 ID 为空，不能试听';

  @override
  String get speechTtsPreviewPlaying => '已开始播放 TTS 试听';

  @override
  String get speechTtsProviders => 'TTS 供应商';

  @override
  String get speechAddTtsProvider => '添加 TTS 供应商';

  @override
  String get speechSttCurrentCannotDelete => '当前正在使用的 STT 配置不能删除';

  @override
  String get speechDeleteSttProvider => '删除 STT 供应商';

  @override
  String get speechSttProviders => 'STT 供应商';

  @override
  String get speechAddSttProvider => '添加 STT 供应商';

  @override
  String get speechEditProvider => '编辑供应商';

  @override
  String get speechPreview => '试听';

  @override
  String get speechGlobalActive => '全局当前';

  @override
  String get speechSetGlobal => '设为全局';

  @override
  String get speechNoSttProviders => '尚未配置语音识别供应商';

  @override
  String get speechCurrentCannotDelete => '当前配置不能删除';

  @override
  String get speechEditTtsProvider => '编辑 TTS 供应商';

  @override
  String get speechProviderType => '供应商类型';

  @override
  String get speechProviderName => '供应商名称';

  @override
  String get speechHttpMethod => 'HTTP 方法';

  @override
  String get speechBodyTemplate => '请求体模板';

  @override
  String get speechPipelineJson => '响应管道 JSON';

  @override
  String get speechAddTtsVoice => '添加 TTS 音色';

  @override
  String get speechCustomVoice => '自定义音色';

  @override
  String get speechEnterVoice => '手动填写模型和音色';

  @override
  String get speechModelVoiceRequired => '模型和音色至少填写一项';

  @override
  String get speechCustomTtsVoice => '自定义 TTS 音色';

  @override
  String get speechModelRequired => '模型不能为空';

  @override
  String get speechVoice => '音色';

  @override
  String get speechVoiceRequired => '音色不能为空';

  @override
  String get speechLanguageTag => '语言标签（可选，例如 zh-CN）';

  @override
  String get speechModelLocale => '模型 / Locale';

  @override
  String get speechSystemVoiceName => '系统声音名称（可选）';

  @override
  String get speechEditTtsVoice => '编辑 TTS 音色';

  @override
  String get speechTestVoice => '测试音色';

  @override
  String get speechAudioFormat => '音频格式';

  @override
  String get speechSpeed => '速度';

  @override
  String get speechNewTtsProvider => '新建 TTS 供应商';

  @override
  String get speechModelVersion => '模型 ID@版本';

  @override
  String get speechNewSttProvider => '新建 STT 供应商';

  @override
  String get speechEditSttProvider => '编辑 STT 供应商';

  @override
  String get speechMultipart => 'Multipart 请求配置';

  @override
  String get speechAudioField => '音频字段名';

  @override
  String get speechModelField => '模型字段名';

  @override
  String get speechModelFieldHelp => '留空表示接口不接收模型参数';

  @override
  String get speechLanguageField => '语言字段名';

  @override
  String get speechTranscriptJsonPath => '识别文本 JSONPath';

  @override
  String get speechModelNotNeeded => '此接口无需指定模型';

  @override
  String get speechReloadModels => '重新加载模型';

  @override
  String get speechModelIdHelp => '填写供应商支持的模型 ID，也可从预设中选择';

  @override
  String get speechPresetModel => '选择预设模型';

  @override
  String get speechNoLocalSttModels => '没有已安装的 STT 本地模型';

  @override
  String get speechChooseModel => '请选择模型';

  @override
  String get speechChooseSttModel => '请选择 STT 模型';

  @override
  String speechPreviewTitle(String voice) {
    return '试听 · $voice';
  }

  @override
  String speechPreviewFailed(String error) {
    return 'TTS 试听失败：$error';
  }

  @override
  String speechDeleteTtsConfigFailed(String error) {
    return '删除 TTS 配置失败：$error';
  }

  @override
  String speechLoadConfigFailed(String error) {
    return '语音配置加载失败：$error';
  }

  @override
  String speechDeleteSttConfirm(String name) {
    return '删除“$name”及其识别配置？';
  }

  @override
  String speechSttFailed(String error) {
    return 'STT 操作失败：$error';
  }

  @override
  String speechModelsFailed(String error) {
    return '模型列表加载失败：$error';
  }

  @override
  String speechFieldRequired(String label) {
    return '$label不能为空';
  }

  @override
  String speechFieldPositive(String label) {
    return '$label必须为正数';
  }

  @override
  String get onboardingStorageRequired => '运行时目录和工作区目录都不能为空';

  @override
  String get onboardingFetchModelsFirst => '请先拉取可用模型';

  @override
  String get onboardingChooseDefaultModel => '请选择默认模型';

  @override
  String get onboardingPickSnapshot => '选择快照';

  @override
  String get onboardingPickSnapshotHelp => '请在文件选择器中选择 Operit1 快照。';

  @override
  String get onboardingUploadSnapshot => '上传快照';

  @override
  String get onboardingInspectSnapshot => '检查快照';

  @override
  String get onboardingInspectSnapshotHelp => '正在检查 Operit1 快照内容，请稍候。';

  @override
  String get onboardingSnapshotRequired => '请选择 Operit1 快照文件';

  @override
  String get onboardingPrepareImport => '准备导入';

  @override
  String get onboardingPrepareMigration => '正在准备迁移 Operit1 快照内容，请稍候。';

  @override
  String get onboardingWait => '请稍候';

  @override
  String get onboardingAgree => '同意';

  @override
  String get onboardingSaving => '保存中';

  @override
  String get onboardingConfirm => '确认';

  @override
  String get onboardingPreparing => '准备中';

  @override
  String get onboardingContinue => '继续';

  @override
  String get onboardingFetching => '拉取中';

  @override
  String get onboardingReading => '读取中';

  @override
  String get onboardingImporting => '导入中';

  @override
  String get onboardingWorking => '处理中';

  @override
  String get onboardingDone => '完成';

  @override
  String get onboardingAgreement => '用户协议';

  @override
  String get onboardingStorage => '存储位置';

  @override
  String get onboardingMode => '启动方式';

  @override
  String get onboardingModelSetup => '模型配置';

  @override
  String get onboardingImportSetup => '导入配置';

  @override
  String get onboardingDeviceSpace => '设备空间';

  @override
  String get onboardingPermissions => '系统授权';

  @override
  String get onboardingWelcome => '欢迎';

  @override
  String get onboardingPreparingRuntime => '正在准备本地运行时';

  @override
  String get onboardingSkip => '跳过';

  @override
  String get onboardingPreviousPage => '上一页';

  @override
  String get onboardingStart => '开始';

  @override
  String get onboardingTagline => '让日常任务，从这里变得简单';

  @override
  String get onboardingChooseMode => '选择上手方式';

  @override
  String get onboardingChooseModeHelp =>
      '可以配置新环境、导入 Operit1 数据、加入已有设备空间，或从以前的备份恢复聊天记录。';

  @override
  String get onboardingQuickStart => '快速开始';

  @override
  String get onboardingQuickStartHelp => '配置模型供应商，直接完成基础设置';

  @override
  String get onboardingImportLegacyHelp => '导入旧版配置和数据';

  @override
  String get onboardingJoinExisting => '加入已有设备空间';

  @override
  String get onboardingJoinExistingHelp => '扫描附近设备空间，加入后直接同步模型和数据';

  @override
  String get onboardingJoinSpace => '加入设备空间';

  @override
  String get onboardingJoinSpaceHelp =>
      '点击添加设备，选择附近的设备并完成配对。管理员批准加入后，才会同步配置和数据。';

  @override
  String get onboardingConfirmStorage => '确认本地存储位置';

  @override
  String get onboardingConfirmStorageHelp => '运行时数据和工作区数据相互独立，可以直接输入路径或分别选择目录。';

  @override
  String get onboardingRuntimeDirectory => '运行时目录';

  @override
  String get onboardingWorkspaceDirectory => '工作区目录';

  @override
  String get onboardingReadingPaths => '正在读取存储路径';

  @override
  String get onboardingStorageMountHelp =>
      '这两个目录会分别保存运行时状态和用户工作区，确认后由本机 Host 直接挂载。';

  @override
  String get onboardingPrepareSnapshotHelp => '正在准备 Operit1 快照，请稍候。';

  @override
  String get onboardingImportSnapshotHelp =>
      '请使用最新版 Operit1 导出的快照，将配置、聊天、角色卡、资源等数据迁移到 Operit2。';

  @override
  String get onboardingReadingSnapshot => '正在读取快照';

  @override
  String get onboardingPickSnapshotFile => '选择快照文件';

  @override
  String get onboardingMigrationContents => '检测到可迁移内容';

  @override
  String get onboardingChats => '聊天';

  @override
  String get onboardingMessages => '消息';

  @override
  String get onboardingPreferenceFiles => '偏好文件';

  @override
  String get onboardingResourceFiles => '资源文件';

  @override
  String get onboardingExternalResources => '外部资源';

  @override
  String get onboardingImportInProgress => '正在导入快照内容，请稍候。';

  @override
  String get onboardingImportContinueHelp => '点击继续后会开始迁移整份快照。';

  @override
  String get onboardingEndpoint => '服务地址';

  @override
  String get onboardingCompleteModel => '完成模型配置';

  @override
  String get onboardingCompleteModelHelp => '选择模型供应商，填写 API Key，拉取并设置默认模型。';

  @override
  String get onboardingModelProvider => '模型供应商';

  @override
  String get onboardingModelProviderRequired => '请选择模型供应商';

  @override
  String get onboardingContinueModel => '继续配置';

  @override
  String get onboardingFetchingModels => '正在拉取模型';

  @override
  String get onboardingFetchModels => '拉取可用模型';

  @override
  String get onboardingDefaultModel => '默认模型';

  @override
  String get onboardingGrantPermissions => '按需授予系统权限';

  @override
  String get onboardingGrantPermissionsHelp =>
      '权限可按您要使用的功能选择授予。您可以不授予任何一项并继续；未授予权限对应的功能将无法使用。';

  @override
  String get onboardingNoPermissions => '当前设备没有需要处理的授权项';

  @override
  String get onboardingNoPermissionsHelp => '当前运行环境没有需要在欢迎页处理的系统授权。';

  @override
  String get onboardingRefreshPermissions => '刷新授权状态';

  @override
  String get onboardingOptional => '可选';

  @override
  String get onboardingRequired => '必填';

  @override
  String get onboardingPermissionGranted => '已授权';

  @override
  String get onboardingGrantPermission => '去授权';

  @override
  String get onboardingNoAction => '无需操作';

  @override
  String onboardingUploadProgress(int percent) {
    return '正在读取并上传快照文件（$percent%）。';
  }

  @override
  String onboardingChooseDirectory(String label) {
    return '选择$label';
  }

  @override
  String onboardingDefaultChatModel(String model) {
    return '默认聊天模型：$model';
  }

  @override
  String onboardingImportFailed(String error) {
    return '快照导入失败\n$error';
  }

  @override
  String get onboardingAgreementTitle => '用户协议与隐私政策';

  @override
  String get onboardingAgreementHelp => '请阅读本协议。确认同意后，才能继续完成设备设置。';

  @override
  String onboardingAgreementVersion(String version) {
    return '版本：$version';
  }

  @override
  String onboardingAgreementWait(int count) {
    return '阅读确认将在 $count 秒后开放。';
  }

  @override
  String get extensionsView => '查看';

  @override
  String get extensionsCloseSearch => '关闭搜索';

  @override
  String get extensionsSearchShortcut => '搜索（Ctrl+F）';

  @override
  String get extensionsAdd => '添加扩展';

  @override
  String get extensionsMore => '更多';

  @override
  String get extensionsCheckUpdates => '检查更新';

  @override
  String get extensionsEnvironment => '环境变量';

  @override
  String get extensionsReload => '重新加载目录';

  @override
  String get extensionsSearchInstalled => '搜索已安装的扩展';

  @override
  String get extensionsSearchMarket => '搜索市场和官方扩展';

  @override
  String get extensionsTab => '扩展';

  @override
  String get extensionsDrop => '松手导入扩展';

  @override
  String get extensionsDropTypes => '支持 .toolpkg、.js、.ts、.hjson';

  @override
  String get extensionsImportPlugin => '导入插件';

  @override
  String get extensionsSelectToolPkg => '选择 .toolpkg 文件';

  @override
  String get extensionsImportScript => '导入脚本包';

  @override
  String get extensionsScriptTypes => '.js、.ts、.hjson 或 .toolpkg';

  @override
  String get extensionsAddSkill => '添加技能';

  @override
  String get extensionsSkillSources => 'GitHub 仓库、ZIP 或手写';

  @override
  String get extensionsAddMcp => '添加 MCP 服务';

  @override
  String get extensionsMcpSources => 'GitHub、ZIP、配置或表单';

  @override
  String get extensionsAddA2a => '添加 A2A';

  @override
  String get extensionsA2aSources => '服务地址、Agent Card 或配置文件';

  @override
  String get extensionsAiCreate => '用 AI 创作插件';

  @override
  String get extensionsAiCreateHelp => '描述你想要的功能，在对话里生成并安装';

  @override
  String get extensionsAddHelp =>
      '新扩展默认装在本机，ToolPkg 的固定安装范围遵从插件声明。同 ID 的本地 ToolPkg 更新保留现有安装位置和配置。桌面端也可以直接把文件拖进来。';

  @override
  String extensionsSyncChanged(int count) {
    return '设备空间同步完成，$count 个扩展有变化';
  }

  @override
  String extensionsDropRejected(String files) {
    return '不能直接导入：$files。技能和 MCP 请通过「添加扩展」导入。';
  }

  @override
  String get marketRangeWeek => '最近一周';

  @override
  String get marketRangeMonth => '最近一个月';

  @override
  String get marketRangeAll => '全部时间';

  @override
  String get marketSortUpdated => '最近更新';

  @override
  String get marketSortDownloads => '下载最多';

  @override
  String get marketSortLikes => '最受欢迎';

  @override
  String marketFilterSummary(String sort, String range) {
    return '筛选：$sort，$range';
  }

  @override
  String get marketFilterTitle => '筛选市场';

  @override
  String get marketFilterSort => '排序方式';

  @override
  String get marketFilterPeriod => '时间范围';

  @override
  String get marketFilterUpdatedHelp => '按最近更新时间筛选内容。';

  @override
  String get marketFilterCategory => '内容分类';

  @override
  String get marketFilterAllCategories => '全部分类';

  @override
  String get marketFilterCategoryRetry => '分类加载失败，重试';

  @override
  String get marketFilterReset => '重置';

  @override
  String get marketFilterApply => '应用筛选';

  @override
  String marketFilterRankingHelp(String metric) {
    return '热门榜默认最近 30 天首次发布的内容，按累计$metric排序。更新不会重置发布时间。';
  }

  @override
  String get marketFilterLikes => '点赞';

  @override
  String get marketFilterDownloads => '下载';

  @override
  String get attachmentContext => '补充信息';

  @override
  String get attachmentExtraInfo => '附加信息';

  @override
  String get attachmentPastedText => '粘贴文本';

  @override
  String get attachmentResetZoom => '重置缩放';

  @override
  String get attachmentCloseShortcut => '关闭 (Esc)';

  @override
  String get attachmentCopyContent => '复制内容';

  @override
  String get attachmentCopied => '已复制到剪贴板';

  @override
  String get attachmentCopyLocation => '复制文件位置';

  @override
  String get attachmentClipboardImage => '剪贴板图片';

  @override
  String get chatSharePreview => '长图预览';

  @override
  String get chatShareSaveFile => '保存到文件';

  @override
  String get chatShareImage => '分享图片';

  @override
  String get chatShareSaveFailed => '保存失败';

  @override
  String get chatSharePng => 'PNG 图片';

  @override
  String get chatShareSaved => '图片已保存';

  @override
  String get chatShareFailed => '分享失败';

  @override
  String attachmentExpandCount(int count) {
    return '点击展开共 $count 个附件';
  }

  @override
  String attachmentCollapseCount(int count) {
    return '收起 ($count)';
  }

  @override
  String attachmentContextCount(int count) {
    return '补充信息 · $count';
  }

  @override
  String attachmentCopyLocationPath(String path) {
    return '复制文件位置\n$path';
  }

  @override
  String attachmentLocationPath(String path) {
    return '保存位置：$path';
  }

  @override
  String get marketCategorySearch => '搜索与研究';

  @override
  String get marketCategorySearchDescription => '搜索引擎、研究工具与知识检索';

  @override
  String get marketCategoryDevelopment => '开发工具';

  @override
  String get marketCategoryDevelopmentDescription => '代码编辑、调试与开发工具';

  @override
  String get marketCategoryAutomation => '自动化';

  @override
  String get marketCategoryAutomationDescription => '任务自动化与工作流处理';

  @override
  String get marketCategoryDocuments => '文档与知识';

  @override
  String get marketCategoryDocumentsDescription => '文档处理与知识管理';

  @override
  String get marketCategoryMedia => '媒体与内容';

  @override
  String get marketCategoryMediaDescription => '图像、视频、音频处理与内容创作';

  @override
  String get marketCategoryCommunication => '聊天与通信';

  @override
  String get marketCategoryCommunicationDescription => '聊天工具、消息收发与通信集成';

  @override
  String get marketCategoryIntegration => '服务与接口';

  @override
  String get marketCategoryIntegrationDescription => '第三方服务集成与 API 工具';

  @override
  String get marketCategorySystem => '系统与数据';

  @override
  String get marketCategorySystemDescription => '文件系统、数据管理与系统工具';

  @override
  String get marketCategoryProductivity => '商务与效率';

  @override
  String get marketCategoryProductivityDescription => '业务工作流与效率工具';

  @override
  String get marketCategoryEntertainment => '生活与娱乐';

  @override
  String get marketCategoryEntertainmentDescription => '日常生活工具、娱乐与趣味应用';

  @override
  String get marketCategoryOther => '其他';

  @override
  String get marketCategoryOtherDescription => '未分类或其他类型的扩展';

  @override
  String get settingsCategorySpeechTitle => '语音与识别';

  @override
  String get settingsCategorySpeechSubtitle => 'TTS 与 STT 供应商';

  @override
  String get settingsCategorySpeechDescription => '管理语音合成与语音识别供应商，并分别选择当前配置。';

  @override
  String get settingsCategoryAboutTitle => '关于 Operit2';

  @override
  String get settingsCategoryAboutSubtitle => '版本、项目与许可';

  @override
  String get settingsCategoryAboutDescription => '查看 Operit2 的版本信息、项目链接和开源许可证。';

  @override
  String get aboutUpdateSection => '版本更新';

  @override
  String get aboutAppDescription =>
      '面向终端与桌面的 AI 工作台，提供聊天会话、工作区、工具、插件、MCP、远程连接和 Web 访问。';

  @override
  String get aboutReadingVersion => '正在读取版本信息…';

  @override
  String get aboutUpToDate => '当前已是最新版本';

  @override
  String get aboutCheckingUpdates => '正在检查更新…';

  @override
  String get aboutRetryCheck => '检查更新失败，点击重试';

  @override
  String get aboutCheckHint => '点击检查最新版本';

  @override
  String get aboutProject => '项目';

  @override
  String get aboutSource => '项目源码';

  @override
  String get aboutDocs => '使用文档';

  @override
  String get aboutDocsSubtitle => 'README 与命令行说明';

  @override
  String get aboutLicenses => '开源许可证';

  @override
  String get aboutLicenseSubtitle => 'Operit2 使用 AGPL-3.0';

  @override
  String get aboutContact => '联系';

  @override
  String get aboutDeveloper => '开发者 AAswordman';

  @override
  String get aboutCopyright => '© 2025 - 2026 Operit. 保留所有权利。';

  @override
  String aboutReadVersionFailed(String error) {
    return '版本信息读取失败：$error';
  }

  @override
  String aboutVersion(String version) {
    return '版本 $version';
  }

  @override
  String aboutUpdatingTo(String version) {
    return '正在更新至 $version，点击查看进度';
  }

  @override
  String aboutLinkCopied(String url) {
    return '没有应用能打开此链接，已复制到剪贴板：$url';
  }

  @override
  String get settingsToolsAdvanced => '高级设置';

  @override
  String get settingsToolsReadOnly => '只读';

  @override
  String get settingsToolsReadWrite => '读写';

  @override
  String get settingsToolsFullAccess => '完整权限';

  @override
  String get settingsToolsSandboxed => 'sandbox（已启用 macOS App Sandbox）';

  @override
  String get settingsToolsUnsandboxed => 'unsandbox（未启用 macOS App Sandbox）';

  @override
  String get settingsToolsIsolation => '应用运行隔离';

  @override
  String get settingsToolsRestrictions => 'AI 能力限制';

  @override
  String get settingsToolsConfirmCalls => '工具调用确认';

  @override
  String get settingsToolsConfirmDirectCalls => '按 AI 直接调用的工具执行审批。';

  @override
  String get settingsToolsRuntimeEnvironment => '当前运行环境';

  @override
  String get settingsToolsPlatform => '平台';

  @override
  String get settingsToolsOuterIsolation => '外层隔离';

  @override
  String get settingsToolsFileCapability => '文件能力';

  @override
  String get settingsToolsTerminalCapability => '终端能力';

  @override
  String get settingsToolsRegistered => '已注册';

  @override
  String get settingsToolsUnregistered => '未注册';

  @override
  String get settingsToolsAuthorizations => '授权项';

  @override
  String get settingsToolsStructuredCapabilities => '结构化能力';

  @override
  String get settingsToolsNotGranted => '未授予';

  @override
  String get settingsToolsSystemRequired => '需要由系统处理';

  @override
  String get settingsToolsOpenSettings => '打开设置';

  @override
  String get settingsToolsUnavailable => '不可操作';

  @override
  String get settingsToolsHandle => '处理';

  @override
  String get settingsToolsReadOnlyDescription => 'AI 可以读取当前工作区，不能启动写入工具。';

  @override
  String get settingsToolsReadWriteDescription => 'AI 可以读写当前工作区，应用内沙盒保持开启。';

  @override
  String get settingsToolsFullAccessDescription => 'AI 可以读写当前工作区，并关闭应用内沙盒。';

  @override
  String settingsToolsAuthorizationFailed(String error) {
    return '授权失败：$error';
  }

  @override
  String settingsToolsItemCount(int count) {
    return '$count 项';
  }

  @override
  String get settingsUsageTabAnalytics => 'Token 用量与性能';

  @override
  String get settingsUsageTabQuotas => '供应商余额与配额';

  @override
  String get settingsUsageDeviceScopeAll => '全部 Space 设备';

  @override
  String get settingsUsageDeviceScopeLocal => '仅本机';

  @override
  String get settingsUsageExportJson => '复制 JSON 报告';

  @override
  String get settingsUsageExportCsv => '复制 CSV 表格';

  @override
  String get settingsUsageExportCopied => '统计报告已复制到剪贴板';

  @override
  String get settingsUsageResetScopeTitle => '重置使用统计';

  @override
  String get settingsUsageResetLocalOnly => '仅清空本机产生记录';

  @override
  String get settingsUsageResetAllSpace => '清空整个 Space 跨设备记录';

  @override
  String get settingsUsageResetScopeWarning =>
      '「仅清空本机」仅移除本机产生的数据并保留其他设备记录；「清空整个 Space」将同步清理所有设备上的历史。';

  @override
  String get settingsUsageKpiThroughput => '平均生成速度';

  @override
  String settingsUsageKpiTtftMedian(String ttft) {
    return '首字延迟 P50：$ttft';
  }

  @override
  String settingsUsageKpiSpeedSamples(int count) {
    return '$count 次流式样本';
  }

  @override
  String get settingsUsageKpiReasoning => '思考';

  @override
  String get settingsUsageKpiCacheWrite => '缓存写入';

  @override
  String settingsUsageKpiSuccessRate(int ok, int err) {
    return '$ok 成功 · $err 失败/取消';
  }

  @override
  String get settingsUsageTimelineSpeedTitle => '输出吞吐速度 (tok/s)';

  @override
  String settingsUsageTimelineSpeedDetail(String speed, String ttft) {
    return '流式输出 $speed tok/s · 首字延迟 $ttft';
  }

  @override
  String get settingsUsageTimelineNoSpeedData => '暂无满足 ≥100ms 的流式测速样本';

  @override
  String get settingsUsageAttrModels => '模型明细';

  @override
  String get settingsUsageAttrSources => '角色与来源';

  @override
  String get settingsUsageAttrDevices => '跨设备归因';

  @override
  String get settingsUsageAttrLogs => '请求流水';

  @override
  String get settingsUsageColSpeed => '速度';

  @override
  String get settingsUsageColTtft => '首字';

  @override
  String get settingsUsageColSpend => '估算费用';

  @override
  String get settingsUsageColShare => '占比';

  @override
  String get settingsUsageDeviceUnknown => '本机 / 历史记录';

  @override
  String get settingsUsageLogFilterRecent => '最新';

  @override
  String get settingsUsageLogFilterTopTokens => '最高用量';

  @override
  String get settingsUsageLogFilterIssues => '失败与取消';

  @override
  String get settingsUsageLogFilterReasoning => '含推理过程';

  @override
  String get settingsUsageStatusCompleted => '已完成';

  @override
  String get settingsUsageStatusCancelled => '已取消';

  @override
  String get settingsUsageStatusFailed => '失败';

  @override
  String get settingsUsageRequestDetailTitle => '请求遥测详情';

  @override
  String settingsUsageLatencyBreakdown(String wait, String stream) {
    return '等待 $wait · 输出 $stream';
  }

  @override
  String get settingsQuotaProbeAll => '全部刷新';

  @override
  String get settingsQuotaCheckinAll => '全部签到';

  @override
  String settingsQuotaCheckinAllDone(Object count) {
    return '已为 $count 个供应商签到';
  }

  @override
  String settingsQuotaRunsOut(String amount, String when) {
    return '$amount 将于 $when 过期';
  }

  @override
  String settingsQuotaLeftAmount(String amount) {
    return '剩余 $amount';
  }

  @override
  String get settingsQuotaAside => '套餐外积分：用完不会停用账号';

  @override
  String get settingsQuotaCheckin => '签到';

  @override
  String get settingsQuotaCheckinAuto => '自动签到';

  @override
  String get settingsQuotaCheckinNever => '还没有签到';

  @override
  String get settingsQuotaCheckinClaimed => '已签到';

  @override
  String get settingsQuotaCheckinDone => '今天已签到';

  @override
  String get settingsQuotaCheckinIneligible => '该账号无法参与签到';

  @override
  String get settingsQuotaCheckinInactive => '当前没有签到活动';

  @override
  String get settingsQuotaCheckinCaptcha => '需要验证码，请在官方应用里签到';

  @override
  String get settingsQuotaCheckinOwnApp => '只能在官方应用里签到';

  @override
  String get settingsQuotaCheckinFailed => '没有拿到结果，稍后会再试';

  @override
  String settingsQuotaCheckinCredit(Object credit) {
    return '+$credit 积分';
  }

  @override
  String settingsQuotaCheckinStreak(Object count) {
    return '连续 $count 天';
  }

  @override
  String get settingsQuotaProbeSingle => '刷新余额';

  @override
  String get settingsQuotaProbeViaNode => '通过 Space 在线节点代查';

  @override
  String get settingsQuotaFilterAll => '全部';

  @override
  String get settingsQuotaFilterBalance => '按量余额';

  @override
  String get settingsQuotaFilterSubscription => '订阅配额';

  @override
  String get settingsQuotaFilterLocal => '本地算力';

  @override
  String get settingsQuotaFilterBudget => '预算与控制台';

  @override
  String get settingsQuotaRemainingLabel => '可用余额';

  @override
  String get settingsQuotaCashLabel => '充值';

  @override
  String get settingsQuotaGrantedLabel => '赠金';

  @override
  String get settingsQuotaUsedLabel => '已用';

  @override
  String get settingsQuotaDailyUsedLabel => '今日';

  @override
  String get settingsQuotaMonthlyUsedLabel => '本月';

  @override
  String settingsQuotaKeyPoolCount(int count) {
    return 'Key 池 ($count)';
  }

  @override
  String get settingsQuotaStatusOk => '正常';

  @override
  String get settingsQuotaStatusUnauthorized => '认证失败';

  @override
  String get settingsQuotaStatusError => '查询失败';

  @override
  String get settingsQuotaStatusStale => '未查询';

  @override
  String get settingsQuotaStatusUnsupported => '无公开余额接口';

  @override
  String settingsQuotaProbedBy(String device, String time) {
    return '由 $device 查询于 $time';
  }

  @override
  String get settingsQuotaOpenConsole => '官网账单';

  @override
  String get settingsQuotaProtocolConfig => '探测协议';

  @override
  String get settingsQuotaSetBudget => '月度预算';

  @override
  String get settingsQuotaEditBudget => '调整预算';

  @override
  String settingsQuotaBudgetProgress(String spent, String limit) {
    return '本周期已消耗 $spent / $limit';
  }

  @override
  String get settingsQuotaBudgetExceeded => '已达到预算预警阈值';

  @override
  String get settingsQuotaDialogBudgetLimit => '每月费用上限';

  @override
  String get settingsQuotaDialogResetDay => '账单重置日 (1-28)';

  @override
  String get settingsQuotaDialogAlertPct => '预警百分比 (%)';

  @override
  String get settingsQuotaDialogProtocolLabel => '余额探测协议';

  @override
  String get settingsQuotaDialogCustomPath => '自定义接口路径 (如 /api/balance)';

  @override
  String get settingsQuotaDialogAmountJsonPath =>
      '余额字段 JSON 路径 (如 data.balance)';

  @override
  String get settingsQuotaDialogCurrencyJsonPath => '币种字段 JSON 路径（可选）';

  @override
  String get settingsQuotaDialogClear => '清除';

  @override
  String get settingsQuotaEmptyProviders => '尚未配置任何模型供应商';

  @override
  String get settingsQuotaLocalZeroCost => '端侧本地算力 · 零 API 费用';

  @override
  String get settingsUsageColStatus => '状态';

  @override
  String get settingsUsageColTime => '时间';

  @override
  String get settingsUsageModeStream => '流式';

  @override
  String get settingsUsageModeNonStream => '非流式';

  @override
  String get settingsUsageTopModelsTitle => '模型分布与 Token 构成';

  @override
  String get settingsUsageTokenMixLabel => 'Token 构成比例';

  @override
  String get settingsUsageDirectInputLabel => '直传输入';

  @override
  String get settingsUsageNoModelsInRange => '当前时间窗口暂无模型调用';

  @override
  String get settingsUsageKpiNoPriceHint => '未匹配模型单价，请检查定价';

  @override
  String get settingsUsageKpiStreamHint => '需包含 ≥100ms 流式输出';

  @override
  String settingsUsageHeatmapWeeks(int weeks) {
    return '近 $weeks 周活跃度';
  }

  @override
  String get settingsQuotaSummaryTotalRemaining => '已探测总余额';

  @override
  String settingsQuotaSummaryProviders(int ready, int total) {
    return '$ready 项正常 · 共 $total 个供应商';
  }

  @override
  String settingsQuotaSummaryAlertCount(int count) {
    return '$count 项预警';
  }

  @override
  String settingsUsageHeatmapSubtitle(int weeks) {
    return '最近 $weeks 周的每日用量';
  }

  @override
  String get settingsUsageHeatmapMetricTokens => 'Token';

  @override
  String get settingsUsageHeatmapMetricRequests => '请求';

  @override
  String get settingsUsageHeatmapMetricCost => '费用';

  @override
  String get settingsUsageWeekdayMon => '周一';

  @override
  String get settingsUsageWeekdayWed => '周三';

  @override
  String get settingsUsageWeekdayFri => '周五';

  @override
  String get settingsUsageWeekdaySun => '周日';

  @override
  String get peerRelayReceiving => '中继器';

  @override
  String get peerRelayReceivingHint =>
      '服务鉴权通过后，发现组 token 相同的在线设备会显示在添加设备中。清空地址可关闭。';

  @override
  String get peerRelayServer => '中继器地址';

  @override
  String get peerRelayRegistrationToken => '服务器鉴权 token';

  @override
  String get peerRelayRegistrationTokenHint =>
      '由中继服务部署者提供，用于验证服务使用权限。同一中继器留空可保留已保存的鉴权 token。';

  @override
  String get peerRelayDevice => '通过中继器发现';

  @override
  String get peerRelayDiscoveryToken => '发现组 token';

  @override
  String get peerRelayDiscoveryTokenHint => '自己填写一个值，其他设备填相同值即可互相发现，无需在服务器登记。';

  @override
  String get peerRelayDiscoveryTokenInvalid => '请填写发现组 token（1～256 字节）。';

  @override
  String get appUpdateDownloadOptions => '下载选项';

  @override
  String get appUpdateDownloadSource => '下载来源';

  @override
  String get appUpdateSourceAutomatic => '自动选择（推荐）';

  @override
  String get appUpdateSourceDirect => 'GitHub 直连';

  @override
  String get appUpdateSourceHelp => '手动选择后只使用该来源。下载中切换会重新下载。';

  @override
  String get appUpdateBrowserDownload => '在浏览器中下载完整安装包';

  @override
  String get appUpdateBrowserDirectHelp => '使用 GitHub 直连，在浏览器中下载并手动安装。';

  @override
  String get appUpdateBrowserSourceHelp => '使用所选来源，在浏览器中下载并手动安装。';

  @override
  String get appUpdateBrowserOpened => '已打开浏览器下载';

  @override
  String get appUpdateBrowserOpenedHelp =>
      '请在浏览器中完成下载，然后打开安装包进行安装。应用内下载已停止，浏览器中的进度不会显示在这里。';

  @override
  String get appUpdateDownloadInApp => '改用应用内下载';

  @override
  String get extensionQuickOpen => '打开详情';

  @override
  String get extensionQuickHideFromAi => '对 AI 隐藏';

  @override
  String get extensionQuickShowToAi => '让 AI 可见';

  @override
  String get extensionQuickUpdate => '更新';

  @override
  String get extensionQuickCopyId => '复制 ID';

  @override
  String get extensionQuickIdCopied => '已复制 ID';

  @override
  String get creatorSignOutDescription =>
      '退出后将无法发布或管理市场内容。已安装的扩展不受影响，随时可以重新登录。';

  @override
  String get creatorGithubConnected => 'GitHub 已连接';

  @override
  String get creatorSignInHeading => '登录 GitHub，开始创作';

  @override
  String get creatorSignInDescription => '发布插件、技能和 MCP，跟踪审核进度，接收评论与审核通知。';

  @override
  String get creatorSignInGithub => '登录 GitHub';

  @override
  String get settingsSectionAdd => '添加';

  @override
  String get settingsAppearanceHue => '色相';

  @override
  String get settingsAppearanceSaturation => '饱和度';

  @override
  String get settingsAppearanceBrightness => '明度';

  @override
  String get settingsAppearancePresets => '预设';

  @override
  String get settingsModelAddProvider => '添加模型供应商';

  @override
  String get settingsModelCurrentMain => '当前主模型';

  @override
  String settingsModelContextLengthValue(String value) {
    return '上下文长度: $value';
  }

  @override
  String settingsModelFollowingMainCount(int following, int total) {
    return '$following/$total 跟随主模型';
  }

  @override
  String settingsModelAdvancedConfigurations(int count) {
    return '更多高级与多模态配置 ($count)';
  }

  @override
  String settingsModelIndependentConfigurations(int count) {
    return '$count 个独立配置';
  }

  @override
  String get a2aTaskTitle => 'A2A 任务';

  @override
  String get a2aTaskMessage => '任务或补充消息';

  @override
  String get a2aTaskIdOptional => '任务 ID（新任务可留空）';

  @override
  String get a2aContextIdOptional => '上下文 ID（可选）';

  @override
  String get a2aQueryTask => '查询任务';

  @override
  String get a2aRequestCancel => '请求取消';

  @override
  String get a2aHeadersInvalid => '请求头必须是 JSON 字符串映射';

  @override
  String get a2aAdd => '添加 A2A';

  @override
  String get a2aEdit => '编辑 A2A';

  @override
  String get a2aImportDescription => '连接其他 Agent，协作完成任务。连接会作为扩展包统一管理。';

  @override
  String get a2aServiceAddress => '服务地址';

  @override
  String get a2aJsonConfig => 'JSON 配置';

  @override
  String get a2aConfig => 'A2A 配置';

  @override
  String get a2aIdHelp => '字母、数字、点、下划线或短横线；包名为 a2a.ID';

  @override
  String get a2aAddressLabel => '服务地址或 Agent Card 地址';

  @override
  String get a2aHeadersLabel => '请求头（JSON）';

  @override
  String get a2aHeadersHelp => '可填写 Authorization 等认证请求头';

  @override
  String get a2aReadCard => '读取 Agent Card';

  @override
  String get a2aImportFile => '从配置文件导入';

  @override
  String get a2aProcessing => '处理中…';

  @override
  String get skillImportTitle => '添加技能';

  @override
  String get skillImportDirect => '手写';

  @override
  String get skillImportRepository => '仓库链接';

  @override
  String get skillImportId => '技能 ID';

  @override
  String get skillImportDescription => '描述';

  @override
  String get skillImportContent => '内容';

  @override
  String get skillImportContentHint => '写下这个技能的使用说明';

  @override
  String get skillImportChooseZip => '请选择 ZIP 文件';

  @override
  String get skillImportImportedNotLoaded => '技能文件已导入，但未能加载。请刷新扩展列表并查看技能扫描错误。';

  @override
  String skillImportAttachmentCount(int count) {
    return '附件 $count';
  }

  @override
  String skillImportLoadFailed(String errors) {
    return '技能加载失败：\n$errors';
  }

  @override
  String skillImportNoneAdded(String result) {
    return '未导入新技能：$result';
  }

  @override
  String get chatIntroGreeting => '有什么可以帮你？';

  @override
  String get chatIntroSubtitle => '新对话已就绪，随时开始';

  @override
  String get chatPreviousVariant => '上一条变体';

  @override
  String get chatNextVariant => '下一条变体';

  @override
  String get chatScrollToBottom => '回到底部';

  @override
  String get chatContextCheckpoint => '上下文检查点';

  @override
  String chatSummaryTimingAndTokens(
    String summary,
    int duration,
    String input,
    String output,
  ) {
    return '$summary · 用时 $duration秒 输入$input 输出$output';
  }

  @override
  String chatSummaryTiming(String summary, int duration) {
    return '$summary · 用时 $duration秒';
  }

  @override
  String chatSummaryTokens(String summary, String input, String output) {
    return '$summary · 输入$input 输出$output';
  }

  @override
  String get spaceGraphRelationships => '设备关系';

  @override
  String get spaceGraphTopology => '连接拓扑';

  @override
  String get spaceGraphShowTopology => '点击展开拓扑';

  @override
  String get spaceGraphShowRelationships => '点击回到关系';

  @override
  String get spaceGraphDeviceDetails => '查看设备与连接详情';

  @override
  String get spaceGraphRelationshipsHint => '悬停或点击查看设备 · 点击中心展开拓扑';

  @override
  String get spaceGraphTopologyHint => '蓝色配对连接 · 青色自动连接 · 虚线状态见连接详情';

  @override
  String get spaceGraphPairedConnection => '配对连接';

  @override
  String get spaceGraphAutomaticConnection => '空间自动连接';

  @override
  String spaceGraphActiveConnections(int count) {
    return '$count 条本机连接';
  }

  @override
  String get spaceGraphEmpty => '空间已就绪，连接另一台设备，让协作从这里开始';

  @override
  String spaceGraphDeviceCount(int count) {
    return '$count 台设备';
  }

  @override
  String get spaceGraphCompactRelationshipsHint => '点击查看设备 · 点击中心展开拓扑';

  @override
  String get spaceGraphCompactTopologyHint => '蓝色配对 · 青色自动 · 虚线状态见详情';

  @override
  String get spaceGraphNoConnections => '尚无连接记录';

  @override
  String spaceGraphProtocolVersion(int version) {
    return '协议 v$version';
  }

  @override
  String get spaceGraphOnline => '已连接';

  @override
  String get spaceGraphConnecting => '正在建立本机连接';

  @override
  String get spaceGraphOffline => '未连接';

  @override
  String get spaceGraphVersionMismatch => '版本不兼容 · 连接不可用';

  @override
  String get spaceGraphAnnounced => '对端上报';

  @override
  String get spaceGraphUnknown => '状态未知';

  @override
  String get extensionScopeChoose => '选择存放位置';

  @override
  String get extensionScopeDevice => '仅本设备';

  @override
  String get extensionScopeDeviceDescription => '内容和配置仅保存在本设备，不同步到其他设备。';

  @override
  String get extensionScopeSpace => '设备空间';

  @override
  String get extensionScopeSpaceDescription =>
      '内容、配置和启用状态同步到空间中的其他设备。配置中的密钥也会共享。';

  @override
  String chatAttachmentHostError(String error) {
    return '无法读取附件 Host 能力：$error';
  }

  @override
  String chatAttachmentAddError(String error) {
    return '添加附件失败：$error';
  }

  @override
  String chatAttachmentFileError(String name, String error) {
    return '无法添加附件 $name：$error';
  }

  @override
  String get chatCannotRollback => '无法回滚';

  @override
  String get chatCannotEditAndResend => '无法编辑并重发';

  @override
  String get chatWorkspaceSnapshotOverwritten =>
      '仅支持恢复最近一轮工作区改动；该消息的快照已被后续改动覆盖，请使用 Git 处理文件。';

  @override
  String get chatRegenerateBusy => '当前对话正在处理，请结束后再重新生成';

  @override
  String chatInsertSummaryError(String error) {
    return '插入总结失败：$error';
  }

  @override
  String get creatorPending => '待审核';

  @override
  String get creatorApproved => '已通过';

  @override
  String get creatorChangesRequested => '已打回';

  @override
  String get creatorRejected => '已拒绝';

  @override
  String get creatorWithdrawn => '已移除';

  @override
  String get creatorReasonMetadataIncomplete => '元数据不完整';

  @override
  String get creatorReasonInstallInvalid => '安装配置无效';

  @override
  String get creatorReasonRepositoryUnreachable => '仓库不可访问';

  @override
  String get creatorReasonRepositoryInvalid => '仓库内容不合规';

  @override
  String get creatorReasonEntryUnusable => '条目不可用';

  @override
  String get creatorReasonLowQuality => '质量过低';

  @override
  String get creatorReasonAiHallucination => '存在 AI 幻觉问题';

  @override
  String get creatorReasonSecurityRisk => '存在安全风险';

  @override
  String get creatorReasonDuplicate => '重复投稿';

  @override
  String get creatorReasonPolicyViolation => '违反平台规范';

  @override
  String get creatorNotListed => '未上架';

  @override
  String get creatorPendingListing => '待上架';

  @override
  String get creatorPublished => '已发布';

  @override
  String get creatorSubmitted => '已提交';

  @override
  String get creatorReviewDetails => '审核详情';

  @override
  String get creatorRemove => '移除';

  @override
  String get creatorPublishVersion => '发布新版本';

  @override
  String get creatorSubmitRevision => '修改后提交新版本';

  @override
  String get creatorConfirmRemove => '确认移除';

  @override
  String creatorCooldownHoursMinutes(int hours, int minutes) {
    return '$hours小时$minutes分钟';
  }

  @override
  String creatorCooldownHours(int hours) {
    return '$hours小时';
  }

  @override
  String creatorCooldownMinutes(int minutes) {
    return '$minutes分钟';
  }

  @override
  String creatorUpdatedAt(String kind, String date) {
    return '$kind · 更新于 $date';
  }

  @override
  String creatorRevisionCooldown(String duration) {
    return '修改版提交仍在冷却中，还需等待 $duration。';
  }

  @override
  String creatorWithdrawMessage(String title) {
    return '「$title」会从市场下架，其他人无法再找到和安装它。你的发布仓库不会被删除，之后仍可以发布新版本重新上架。';
  }

  @override
  String get skillImportZipButton => '选择 ZIP 文件';

  @override
  String get extensionDependencyIssues => '前置插件问题';

  @override
  String extensionDependencyIssueTitle(String pluginName, String status) {
    return '$pluginName · $status';
  }

  @override
  String get extensionDependencyMissing => '未安装';

  @override
  String get extensionDependencyDisabled => '未启用';

  @override
  String get extensionDependencyIncompatible => '版本不兼容';

  @override
  String get extensionDependencyUnresolved => '依赖无法解析';

  @override
  String get extensionDependencySuspended => '前置插件已暂停';

  @override
  String get extensionDependencySuspendedBy => '被其他插件暂停';

  @override
  String get extensionDependencyMissingDescription => '未安装这个前置插件。';

  @override
  String get extensionDependencyDisabledDescription => '前置插件已安装，但当前未启用。';

  @override
  String get extensionDependencyIncompatibleDescription =>
      '前置插件的版本不满足 manifest 声明的范围。';

  @override
  String get extensionDependencyUnresolvedDescription =>
      '前置插件存在循环依赖或其依赖无法满足，当前插件已停止加载。';

  @override
  String get extensionDependencySuspendedDescription =>
      '前置插件被当前启用的工作环境暂停，停用该工作环境后按原启用设置恢复。';

  @override
  String extensionDependencySuspendedByDescription(String pluginName) {
    return '被「$pluginName」的工作环境暂停，插件数据和原有启用设置保留。';
  }

  @override
  String extensionDependencyMinVersion(String version) {
    return '需要 ≥ $version';
  }

  @override
  String extensionDependencyMaxVersion(String version) {
    return '需要 ≤ $version';
  }

  @override
  String extensionDependencyInstalledVersion(String version) {
    return '当前 v$version';
  }

  @override
  String extensionDependencyDescriptionWithVersions(
    String description,
    String versions,
  ) {
    return '$description $versions';
  }

  @override
  String get settingsCategoryDeveloperTitle {
    return '开发者模式';
  }
  @override
  String get settingsCategoryDeveloperSubtitle {
    return '高级维护工具';
  }
  @override
  String get settingsCategoryDeveloperDescription {
    return '修复对话删除残留，编辑本地用量账本。仅限高级用户使用。';
  }
  @override
  String get developerResidueSection {
    return '残留清除';
  }
  @override
  String get developerResidueDescription {
    return '对话在工作区状态传输过程中被删除时，可能残留孤儿记录，导致对话被重复删除或传输失败。请先扫描，再执行清除。';
  }
  @override
  String get developerResidueScan {
    return '扫描残留';
  }
  @override
  String get developerResidueClean {
    return '清除残留';
  }
  @override
  String get developerResidueScanning {
    return '扫描中…';
  }
  @override
  String get developerResidueCleaning {
    return '清除中…';
  }
  @override
  String developerResidueResult(String matched, String removed) {
    return '匹配 $matched 行；已清除 $removed 行。';
  }
  @override
  String developerResidueScanResult(String matched) {
    return '发现 $matched 行孤儿数据（只读扫描）。';
  }
  @override
  String get developerResidueNoResidue {
    return '未发现残留，无需清除。';
  }
  @override
  String get developerUsageSection {
    return '用量账本编辑';
  }
  @override
  String get developerUsageDescription {
    return '编辑本地 token 用量记录。所有修改都会校验并在单个事务内提交，请谨慎操作。';
  }
  @override
  String get developerUsageRefresh {
    return '刷新';
  }
  @override
  String developerUsageLoadError(String error) {
    return '加载用量账本失败：$error';
  }
  @override
  String developerResidueError(String error) {
    return '维护命令执行失败：$error';
  }
  @override
  String developerUsageRow(String id) {
    return '第 #$id 行';
  }
  @override
  String get developerUsageRequests {
    return '请求数';
  }
  @override
  String get developerUsageInput {
    return '输入（未缓存）';
  }
  @override
  String get developerUsageCached {
    return '缓存输入';
  }
  @override
  String get developerUsageCacheWrite {
    return '缓存写入';
  }
  @override
  String get developerUsageTotalInput {
    return '总输入';
  }
  @override
  String get developerUsageOutput {
    return '输出';
  }
  @override
  String get developerUsageEdit {
    return '编辑';
  }
  @override
  String get developerUsageSave {
    return '保存';
  }
  @override
  String get developerUsageCancel {
    return '取消';
  }
  @override
  String developerUsageSaved(String id) {
    return '第 #$id 行已更新。';
  }
  @override
  String get developerUsageInvalid {
    return '请输入非负整数。';
  }
}
