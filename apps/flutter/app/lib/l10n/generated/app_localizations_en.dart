// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for English (`en`).
class AppLocalizationsEn extends AppLocalizations {
  AppLocalizationsEn([String locale = 'en']) : super(locale);

  @override
  String get terminalProfileSelect => 'Choose terminal profile';

  @override
  String get terminalProfilesUnavailable =>
      'No terminals are available on this device.';

  @override
  String get terminalImplementationNative => 'Native terminal';

  @override
  String get terminalImplementationProot => 'PRoot Linux terminal';

  @override
  String get terminalImplementationAndroidSystem => 'Android system terminal';

  @override
  String get terminalImplementationChroot => 'Chroot (Root)';

  @override
  String get terminalImplementationTermux => 'Termux';

  @override
  String get terminalProfileDirectoryMode => 'Starting directory';

  @override
  String get terminalProfileDirectoryHome => 'Termux home';

  @override
  String get terminalProfileDirectoryWorkspace => 'Workspace (shared storage)';

  @override
  String get terminalProfileTermuxSetup =>
      'Open Termux and run pkg install --no-install-recommends python. Set allow-external-apps = true in ~/.termux/termux.properties, then run termux-reload-settings. In Android settings, allow Operit to run commands in Termux.';

  @override
  String get terminalImplementationQemu => 'QEMU Linux emulated terminal';

  @override
  String get terminalImplementationArm64 => 'Linux ARM64 emulated terminal';

  @override
  String get terminalImplementationSystem => 'System terminal';

  @override
  String get terminalImplementationBrowser => 'Browser Linux VM';

  @override
  String get terminalInterpreterShell => 'Shell';

  @override
  String terminalBuiltinMacNative(String interpreter) {
    return 'macOS native $interpreter terminal';
  }

  @override
  String get settingsModelProviderAccounts => 'Accounts';

  @override
  String get settingsModelProviderAccountsHint =>
      'One key per account. Requests rotate over the enabled accounts.';

  @override
  String get settingsModelPoolStopUsing => 'Stop using this key';

  @override
  String get settingsModelPoolUseToo => 'Use this key too';

  @override
  String terminalBuiltinMacSandbox(String interpreter) {
    return 'macOS sandbox $interpreter terminal';
  }

  @override
  String get terminalBuiltinAndroidLinux => 'Android PRoot Linux Bash terminal';

  @override
  String get terminalBuiltinAndroidSystem => 'Android system Shell terminal';

  @override
  String get terminalBuiltinLinux => 'Linux native Bash terminal';

  @override
  String get terminalBuiltinPosix => 'POSIX native Bash terminal';

  @override
  String get terminalBuiltinPrivileged => 'System privileged sh terminal';

  @override
  String get terminalBuiltinPowerShellDownload => 'PowerShell 7 terminal';

  @override
  String get terminalBuiltinPowerShell =>
      'Windows bundled PowerShell 7 terminal';

  @override
  String get terminalBuiltinWindowsBash => 'Windows bundled Bash terminal';

  @override
  String get terminalBuiltinArm64 => 'Linux ARM64 emulated terminal';

  @override
  String get terminalBuiltinIosSystem => 'iOS system sh terminal';

  @override
  String get terminalBuiltinOhosLinux =>
      'OpenHarmony QEMU Linux emulated terminal';

  @override
  String get terminalBuiltinOhosSystem => 'OpenHarmony system sh terminal';

  @override
  String get terminalBuiltinBrowser => 'Browser Linux VM terminal';

  @override
  String get terminalProfilesTitle => 'Terminal profiles';

  @override
  String get terminalProfilesDescription =>
      'Add terminal profiles for this device and choose a default. New workspace and AI terminal sessions share this setting; existing sessions keep their original environment.';

  @override
  String get terminalProfileAdd => 'Add terminal profile';

  @override
  String get terminalProfileEdit => 'Edit terminal profile';

  @override
  String get terminalProfileDelete => 'Delete terminal profile';

  @override
  String get terminalProfileDeleteDescription =>
      'Only the launch profile will be removed. The Linux system and its files are kept, so this does not free their disk space. Running sessions stay open. Select another default before deleting the default profile.';

  @override
  String get terminalDistributionStorageTitle =>
      'Installed Linux distributions';

  @override
  String get terminalDistributionStorageDescription =>
      'Manage Linux systems downloaded on this device, including systems kept after their terminal profiles were deleted.';

  @override
  String get terminalDistributionStorageEmpty => 'No downloaded Linux systems.';

  @override
  String get terminalDistributionOrphan =>
      'Linux system without a terminal profile';

  @override
  String get terminalDistributionOpenDirectory => 'Open system directory';

  @override
  String get terminalDistributionUninstall => 'Uninstall and free space';

  @override
  String get terminalDistributionUninstallDescription =>
      'Permanently delete this Linux system and its user files, and remove all linked terminal profiles. Close all terminal sessions before uninstalling.';

  @override
  String terminalDistributionLinkedProfiles(String names) {
    return 'Linked terminal profiles: $names';
  }

  @override
  String get terminalDistributionChangeDefault =>
      'This system is the default terminal. Select another default profile before uninstalling.';

  @override
  String get terminalDistributionDownloadCache => 'Download cache';

  @override
  String get terminalDistributionClearCache => 'Clear cache';

  @override
  String get terminalDistributionClearCacheDescription =>
      'Delete download files retained after a failed or cancelled installation. Installed systems are kept. A new installation will download them again. The cache cannot be cleared during installation.';

  @override
  String get terminalProfileName => 'Profile name';

  @override
  String get terminalProfileNameRequired => 'Enter a profile name';

  @override
  String get terminalProfileImplementation =>
      'Terminal implementation and interpreter';

  @override
  String get terminalProfileRootfs => 'Root filesystem directory';

  @override
  String get terminalProfileChrootRootfsHelp =>
      'Requires Root authorization and the absolute path to a trusted Linux root filesystem containing /bin/bash.';

  @override
  String get terminalProfileRootfsRequired => 'Enter the root filesystem path.';

  @override
  String get terminalProfileMounts => 'Directory mounts';

  @override
  String get terminalProfileAddMount => 'Add mount';

  @override
  String get terminalProfileMountSource => 'Host directory';

  @override
  String get terminalProfileMountTarget => 'Guest directory';

  @override
  String get terminalProfileMountPathRequired => 'Enter a directory path.';

  @override
  String get terminalProfileRootfsHelp =>
      'Enter an accessible absolute path to an extracted Linux root filesystem matching this device\'s architecture, such as Ubuntu. Android requires /bin/bash; OpenHarmony requires /bin/sh. Leave blank to use the built-in environment.';

  @override
  String get terminalProfileExecutable => 'Interpreter executable path';

  @override
  String get terminalProfileArguments => 'Launcher arguments (JSON array)';

  @override
  String get terminalProfileArgumentsHelp =>
      'For example [\"--login\"]. Arguments precede the managed interactive-shell arguments. Enter an executable path when specifying launch options. PowerShell 5 and 7 can be added as separate profiles.';

  @override
  String get terminalProfileArgumentsError =>
      'Enter a JSON array of strings, for example [\"--login\"]';

  @override
  String get terminalProfileNoOptions =>
      'This terminal is managed by the platform and can be selected as the default. The host does not expose additional launch options.';

  @override
  String get chatPromoteToRoot => 'Promote to main conversation';

  @override
  String get workspaceUnsavedChangesTitle => 'Unsaved changes';

  @override
  String get workspaceUnsavedChangesMessage =>
      'Save your changes before closing this file?';

  @override
  String get workspaceDiscardChanges => 'Discard changes';

  @override
  String get askOperitHint => 'Ask Operit';

  @override
  String get aiChat => 'AI Chat';

  @override
  String get fullscreenInput => 'Fullscreen input';

  @override
  String get noticeExpand => 'Expand';

  @override
  String get noticeCollapse => 'Collapse';

  @override
  String get expandInput => 'Expand input';

  @override
  String get collapseInput => 'Collapse input';

  @override
  String get settings => 'Settings';

  @override
  String get packageManager => 'Package manager';

  @override
  String get market => 'Market';

  @override
  String get addAttachment => 'Add attachment';

  @override
  String get attachmentPhoto => 'Photo';

  @override
  String get attachmentCamera => 'Camera';

  @override
  String get attachmentFile => 'File';

  @override
  String get attachmentScreenContent => 'Screen content';

  @override
  String get attachmentNotifications => 'Current notifications';

  @override
  String get attachmentLocation => 'Current location';

  @override
  String get attachmentPackage => 'Package';

  @override
  String get attachmentPackageSelectTitle => 'Select package';

  @override
  String get attachmentPackageEmpty => 'No available packages';

  @override
  String get attachmentPackageSearchPlaceholder =>
      'Search package name or description';

  @override
  String get attachmentPackageSearchEmpty => 'No matching packages';

  @override
  String get attachmentPackageKindPackage => 'Package';

  @override
  String get attachmentPackageKindSkill => 'Skill';

  @override
  String get attachmentPackageKindMcp => 'MCP';

  @override
  String get attachmentCameraUnavailable =>
      'Camera capture is not available in the Flutter client';

  @override
  String get clearSearch => 'Clear search';

  @override
  String chatPendingQueueTitle(int count) {
    return 'Queued messages ($count)';
  }

  @override
  String get chatQueueAddMessage => 'Queue message';

  @override
  String get chatQueueAdded => 'Added to queue';

  @override
  String get chatSendOptions => 'Choose how to send';

  @override
  String get chatQueueAddMessageDescription =>
      'Send after the current reply finishes (default)';

  @override
  String get chatGuideCurrentTurn => 'Guide current conversation';

  @override
  String get chatGuideCurrentTurnDescription =>
      'Apply in a later model request without interrupting this turn';

  @override
  String get chatInterruptAndSend => 'Interrupt and send';

  @override
  String get chatInterruptAndSendDescription =>
      'Stop the current reply and send this message now';

  @override
  String get chatGuidanceAccepted => 'Guidance added for a later model request';

  @override
  String get chatGuidanceTextOnly =>
      'Guidance supports text only. Remove attachments and the reply target first.';

  @override
  String get chatQueueWithdrawToEditor => 'Withdraw to editor';

  @override
  String get chatPleaseCreateNewChat => 'Please create a chat';

  @override
  String get cancel => 'Cancel';

  @override
  String get send => 'Send';

  @override
  String get model => 'Model';

  @override
  String get processingInput => 'Processing input...';

  @override
  String get processingMessage => 'Processing message...';

  @override
  String get connectingAiService => 'Connecting to AI service...';

  @override
  String get receivingAiResponse => 'Receiving AI response...';

  @override
  String get receivingToolResultAiResponse =>
      'Receiving AI response after tool execution...';

  @override
  String get summarizingMemories => 'Summarizing memories...';

  @override
  String get summaryGenerating => 'Generating summary...';

  @override
  String get summaryStageCore => 'Summarizing the core task...';

  @override
  String get summaryStageConstraints =>
      'Summarizing user requests and constraints...';

  @override
  String get summaryStageFiles => 'Summarizing key files and code...';

  @override
  String get summaryStageErrors => 'Summarizing errors and fixes...';

  @override
  String get summaryStageInteraction =>
      'Summarizing interaction and context...';

  @override
  String get summaryStageNext => 'Summarizing next steps...';

  @override
  String get summaryStageFormatting => 'Formatting the summary...';

  @override
  String get chatCompressingHistory => 'Compressing history records...';

  @override
  String get executingPlan => 'Executing plan...';

  @override
  String executingTool(String toolName) {
    return 'Executing tool: $toolName';
  }

  @override
  String processingToolResult(String toolName) {
    return 'Processing tool result: $toolName';
  }

  @override
  String get statusWarningAiErrorSummary => 'The AI made an error';

  @override
  String get statusWarningAiErrorDetailTitle => 'AI Error Reason';

  @override
  String get toolRunning => 'Tool running...';

  @override
  String toolRunningWithName(String toolName) {
    return '$toolName: Tool running...';
  }

  @override
  String toolStatusWithName(String toolName, String message) {
    return '$toolName: $message';
  }

  @override
  String get close => 'Close';

  @override
  String get windowMinimize => 'Minimize';

  @override
  String get windowMaximizeRestore => 'Maximize or restore';

  @override
  String get workspaceCloseOtherTabs => 'Close Others';

  @override
  String get workspaceDockDropTarget => 'Drop into workspace';

  @override
  String get workspaceOpenWith => 'Open with';

  @override
  String get workspaceBuiltInPreview => 'Built-in preview';

  @override
  String get workspacePluginUnsavedChanges =>
      'Save in the editor first, or discard the unsaved changes.';

  @override
  String get workspaceCloseTabsToRight => 'Close to the Right';

  @override
  String get workspaceCloseAllTabs => 'Close All';

  @override
  String get commonExpand => 'Expand';

  @override
  String get commonCollapse => 'Collapse';

  @override
  String get create => 'Create';

  @override
  String get save => 'Save';

  @override
  String get delete => 'Delete';

  @override
  String get search => 'Search';

  @override
  String get loading => 'Loading';

  @override
  String get toolApprovalTitle => 'Tool permission request';

  @override
  String get toolApprovalToolLabel => 'Tool';

  @override
  String get toolApprovalActionLabel => 'Action';

  @override
  String get toolApprovalDeny => 'Deny';

  @override
  String get toolApprovalAllowOnce => 'Allow once';

  @override
  String get toolApprovalAlwaysAllow => 'Always allow in this session';

  @override
  String get renameConversationTitle => 'Edit title';

  @override
  String get newTitleLabel => 'New title';

  @override
  String get deleteConversationTitle => 'Delete conversation?';

  @override
  String deleteConversationMessage(String title) {
    return 'Delete \"$title\"?';
  }

  @override
  String get chatHistory => 'Chat history';

  @override
  String get editTitle => 'Edit title';

  @override
  String get moveUp => 'Move up';

  @override
  String get moveDown => 'Move down';

  @override
  String get pin => 'Pin';

  @override
  String get unpin => 'Unpin';

  @override
  String get lock => 'Lock';

  @override
  String get unlock => 'Unlock';

  @override
  String get chatLockedCannotDelete =>
      'This chat is locked and cannot be deleted';

  @override
  String get messageLocatorTitle => 'Message locator';

  @override
  String messageLocatorCurrent(int current, int total) {
    return 'Current $current / $total';
  }

  @override
  String get messageLocatorSearchHint => 'Search message content';

  @override
  String get messageLocatorInstruction =>
      'Scroll the list or search to jump to a message';

  @override
  String messageLocatorResultCount(int count) {
    return '$count results';
  }

  @override
  String get messageLocatorSearchMessages => 'Search messages';

  @override
  String get messageLocatorViewFavorites => 'View favorites';

  @override
  String get messageLocatorAll => 'All';

  @override
  String get messageLocatorFavorites => 'Favorites';

  @override
  String get messageLocatorNoFavorites => 'No favorite messages yet';

  @override
  String get messageLocatorLoadFailed =>
      'Could not load messages. Please try again.';

  @override
  String messageTransformFailed(String error) {
    return 'Failed to process message display: $error';
  }

  @override
  String get messageLocatorFavoriteFailed =>
      'Could not update favorite. Please try again.';

  @override
  String get messageLocatorAddFavorite => 'Favorite message';

  @override
  String get messageLocatorRemoveFavorite => 'Remove favorite';

  @override
  String get messageLocatorNoMatches => 'No matching messages';

  @override
  String get messageSenderUser => 'User';

  @override
  String get messageSenderSummary => 'Summary';

  @override
  String get historyDialogSummary => 'History Dialog Summary';

  @override
  String get confirmDeleteSummary => 'Delete Summary';

  @override
  String get confirmDeleteSummaryMessage =>
      'Are you sure you want to delete this summary?';

  @override
  String get messageSenderSystem => 'System';

  @override
  String get messageSenderThinking => 'Thinking';

  @override
  String get thinkingProcess => 'Thinking Process';

  @override
  String thinkingToolsGroupTitleWithCount(int count) {
    return 'Thinking & Tool Calls ($count)';
  }

  @override
  String toolsGroupTitleWithCount(int count) {
    return 'Tool Calls ($count)';
  }

  @override
  String get searchGroupTitle => 'Search';

  @override
  String get searchSources => 'Search Sources';

  @override
  String get thinkingSearchGroupTitle => 'Thinking and searching';

  @override
  String thinkingSearchToolsGroupTitleWithCount(int count) {
    return 'Thinking, searching, and calling tools ($count)';
  }

  @override
  String get messageSenderOther => 'Other';

  @override
  String get hiddenUserMessage => 'Hidden user message';

  @override
  String get autoTriggeredUserMessage => 'AUTO';

  @override
  String get workspaceSetupTitle => 'Set up workspace';

  @override
  String get workspaceSetupSubtitle =>
      'Provide a dedicated file environment for your AI projects';

  @override
  String get workspaceCreateTitle => 'Create workspace';

  @override
  String get workspaceCreateDescription => 'Create a named workspace';

  @override
  String get workspaceNameLabel => 'Workspace name';

  @override
  String get workspaceNameHint => 'Enter a workspace name';

  @override
  String get workspaceBindExistingTitle => 'Choose workspace';

  @override
  String get workspacePickLocalFolder => 'Choose a folder on this device';

  @override
  String get workspaceBindExistingDescription => 'Bind an existing workspace';

  @override
  String get workspaceAddFolderTitle => 'Add folder';

  @override
  String get workspaceAddFolderDescription =>
      'Mount another folder into the current workspace';

  @override
  String get workspaceProjectTypeDialogTitle => 'Choose project type';

  @override
  String get workspaceProjectTypeDialogDescription =>
      'Choose the default workspace type to create';

  @override
  String get workspaceUnbindTitle => 'Remove project from this chat';

  @override
  String get workspaceUnbindDescription =>
      'Detach this chat without deleting workspace files';

  @override
  String get workspaceUnbindConfirmation =>
      'Unbind the workspace from this chat? The workspace and its files will be kept, and other chats will not be affected. You can bind a workspace again later.';

  @override
  String get workspaceUnbindFailed =>
      'Failed to unbind workspace. Please try again.';

  @override
  String get workspaceUnbindChanged =>
      'The current chat or workspace has changed. Cancel and try again.';

  @override
  String get workspaceBindDialogTitle => 'Choose existing workspace';

  @override
  String get workspacePathLabel => 'Selected workspace';

  @override
  String get workspaceEnvLabel => 'Workspace environment';

  @override
  String get optionalHint => 'Optional';

  @override
  String get workspacePathRequired => 'Select a workspace folder';

  @override
  String get bind => 'Bind';

  @override
  String get workspaceProjectBlankTitle => 'Blank workspace';

  @override
  String get workspaceProjectBlankDescription =>
      'Create an empty workspace directory without template files';

  @override
  String get workspaceProjectOfficeTitle => 'Office documents';

  @override
  String get workspaceProjectOfficeDescription =>
      'For document editing, file processing, and general office tasks';

  @override
  String get workspaceProjectWebTitle => 'Web project';

  @override
  String get workspaceProjectWebDescription =>
      'For web development with HTML/CSS/JavaScript and an automatic local server';

  @override
  String get workspaceProjectAndroidTitle => 'Android project';

  @override
  String get workspaceProjectAndroidDescription =>
      'For Android engineering with common Gradle task shortcuts';

  @override
  String get workspaceProjectFlutterTitle => 'Flutter project';

  @override
  String get workspaceProjectFlutterDescription =>
      'For Flutter cross-platform development with a stable app template and common commands';

  @override
  String get workspaceProjectNodeTitle => 'Node.js project';

  @override
  String get workspaceProjectNodeDescription =>
      'For Node.js backend development with npm command shortcuts';

  @override
  String get workspaceProjectTypeScriptTitle => 'TypeScript project';

  @override
  String get workspaceProjectTypeScriptDescription =>
      'TypeScript + pnpm with type-safe development and tsc watch';

  @override
  String get workspaceProjectPythonTitle => 'Python project';

  @override
  String get workspaceProjectPythonDescription =>
      'For Python development with pip and an HTTP server';

  @override
  String get workspaceProjectJavaTitle => 'Java project';

  @override
  String get workspaceProjectJavaDescription =>
      'For Java development with Gradle and Maven builds';

  @override
  String get workspaceProjectGoTitle => 'Go project';

  @override
  String get workspaceProjectGoDescription =>
      'For Go development with go mod and build commands';

  @override
  String get version => 'Version';

  @override
  String get author => 'Author';

  @override
  String get entry => 'Entry';

  @override
  String get source => 'Source';

  @override
  String get category => 'Category';

  @override
  String get defaultStatus => 'Default status';

  @override
  String get builtIn => 'Built-in';

  @override
  String get external => 'External';

  @override
  String get enabledByDefault => 'Enabled by default';

  @override
  String get disabledByDefault => 'Disabled by default';

  @override
  String get toolPkgResources => 'ToolPkg resources';

  @override
  String resourcesCount(int count) {
    return 'Resources $count';
  }

  @override
  String uiModulesCount(int count) {
    return 'UI modules $count';
  }

  @override
  String navigationEntriesCount(int count) {
    return 'Navigation entries $count';
  }

  @override
  String desktopWidgetsCount(int count) {
    return 'Desktop widgets $count';
  }

  @override
  String workflowTemplatesCount(int count) {
    return 'Workflow templates $count';
  }

  @override
  String workspaceTemplatesCount(int count) {
    return 'Workspace templates $count';
  }

  @override
  String get pluginConfiguration => 'Plugin configuration';

  @override
  String get subpackages => 'Subpackages';

  @override
  String get toolPkgNoSubpackages => 'This ToolPkg declares no subpackages';

  @override
  String subpackageToolCount(String packageName, int count) {
    return '$packageName · $count tools';
  }

  @override
  String get workflowTemplates => 'Workflow templates';

  @override
  String get workspaceTemplates => 'Workspace templates';

  @override
  String get disable => 'Disable';

  @override
  String get enable => 'Enable';

  @override
  String get environmentVariables => 'Environment variables';

  @override
  String get packageConfigureEnvironmentVariables =>
      'Configure Environment Variables';

  @override
  String get packageNoEnvironmentVariables =>
      'The currently enabled tool packages have not declared any environment variables.';

  @override
  String get packageEnvironmentOptional => 'Optional';

  @override
  String get packageEnvironmentInputRequired => 'Input value (required)';

  @override
  String get packageEnvironmentInputOptional => 'Input value (optional)';

  @override
  String packageEnvironmentDefault(String value) {
    return 'Default: $value';
  }

  @override
  String get required => 'Required';

  @override
  String get states => 'States';

  @override
  String stateToolSummary(String condition, int toolCount, int excludeCount) {
    return '$condition · $toolCount tools · excludes $excludeCount';
  }

  @override
  String get inherit => 'Inherit';

  @override
  String get tools => 'Tools';

  @override
  String get packageNoTools => 'This package declares no tools';

  @override
  String get permissionsTitle => 'Permissions';

  @override
  String get clear => 'Clear';

  @override
  String get noPermissionRecords => 'No permission records yet';

  @override
  String get allow => 'Allow';

  @override
  String get deny => 'Deny';

  @override
  String get camera => 'Camera';

  @override
  String get microphone => 'Microphone';

  @override
  String get protectedMedia => 'Protected media';

  @override
  String get midiDevice => 'MIDI device';

  @override
  String get browserPermissionRequestTitle => 'Website permission request';

  @override
  String chatSpeechInputFailed(Object error) {
    return 'Speech input failed: $error';
  }

  @override
  String get chatSpeechInputConfigurationRequired =>
      'Select a speech recognition configuration in Settings > Models & AI before using speech input.';

  @override
  String get chatSpeechNoTextRecognized => 'No speech recognized.';

  @override
  String get chatVoiceListening => 'Listening…';

  @override
  String get chatVoiceStopListening => 'Stop listening';

  @override
  String get chatVoiceThinking => 'thinking';

  @override
  String get history => 'History';

  @override
  String get bookmarks => 'Bookmarks';

  @override
  String get downloads => 'Downloads';

  @override
  String get browserDownloadsAll => 'All';

  @override
  String get browserDownloadStorageHint =>
      'Files are kept in the browser\'s download folder on the browser device. Open copies the file into this workspace first. You can also save it to the workspace directly.';

  @override
  String get browserDownloadWorkspaceTarget => 'Save to this workspace:';

  @override
  String get browserDownloadSaveToWorkspace => 'Save to workspace';

  @override
  String get browserDownloadInterrupted => 'Interrupted · download again';

  @override
  String get scripts => 'Scripts';

  @override
  String get zoom => 'Zoom';

  @override
  String get zoomIn => 'Zoom in';

  @override
  String get zoomOut => 'Zoom out';

  @override
  String get desktopMode => 'Desktop mode';

  @override
  String get clearLocalStorage => 'Clear local storage';

  @override
  String get searchHistory => 'Search history';

  @override
  String get noDownloadTasks => 'No download tasks yet';

  @override
  String get openFile => 'Open file';

  @override
  String get openInOtherApp => 'Open in other app';

  @override
  String get workspaceFileOpening => 'Opening file…';

  @override
  String get workspaceFileOpenTimedOut =>
      'Opening the file timed out. Please try again.';

  @override
  String get openLocation => 'Open location';

  @override
  String get retry => 'Retry';

  @override
  String get removeRecord => 'Remove record';

  @override
  String get pending => 'Pending';

  @override
  String get completed => 'Completed';

  @override
  String get failed => 'Failed';

  @override
  String get back => 'Back';

  @override
  String get forward => 'Forward';

  @override
  String get stop => 'Stop';

  @override
  String get refresh => 'Refresh';

  @override
  String get home => 'Home';

  @override
  String get newTab => 'New tab';

  @override
  String get openExternalApplication => 'Open external application';

  @override
  String get browserExternalNavigationFailed =>
      'Unable to open the link. No compatible application is installed, the link is invalid, or the system rejected the request.';

  @override
  String get open => 'Open';

  @override
  String get ok => 'OK';

  @override
  String get webPage => 'Web page';

  @override
  String get tabs => 'Tabs';

  @override
  String get noBookmarks => 'No bookmarks yet';

  @override
  String get removeBookmark => 'Remove bookmark';

  @override
  String get addBookmark => 'Add bookmark';

  @override
  String get menu => 'Menu';

  @override
  String get siteData => 'Site data';

  @override
  String get clearAllWebViewCookies => 'Clear all WebView cookies';

  @override
  String get clearCookies => 'Clear cookies';

  @override
  String get noData => 'No data';

  @override
  String get local => 'Local';

  @override
  String get pageLoadFailed => 'Page load failed';

  @override
  String get pause => 'Pause';

  @override
  String get resume => 'Resume';

  @override
  String get paused => 'Paused';

  @override
  String get cancelled => 'Cancelled';

  @override
  String get downloading => 'Downloading';

  @override
  String savedTo(String path) {
    return 'Saved to $path';
  }

  @override
  String get sslCertificateError => 'SSL certificate error';

  @override
  String get edit => 'Edit';

  @override
  String get files => 'Files';

  @override
  String get terminal => 'Terminal';

  @override
  String get browser => 'Browser';

  @override
  String get filePreview => 'File preview';

  @override
  String get workspaceBoundTitle => 'Bound workspace';

  @override
  String get selectFile => 'Select file';

  @override
  String get selectFileDescription =>
      'Select a file from the workspace to view, edit, or send to AI';

  @override
  String get openTerminal => 'Open terminal';

  @override
  String get openTerminalDescription =>
      'Enter the command line for the current workspace';

  @override
  String get openBrowser => 'Open browser';

  @override
  String get openBrowserDescription =>
      'Open a full browser session, project preview, and web automation';

  @override
  String get noWorkspaceBound => 'This conversation has no bound workspace.';

  @override
  String get terminalSessionPlaceholder =>
      'The current workspace terminal session will appear here.';

  @override
  String get emptyFolder => 'This folder is empty';

  @override
  String get imagePreview => 'Image preview';

  @override
  String get audioPreview => 'Audio preview';

  @override
  String get videoPreview => 'Video preview';

  @override
  String get pdfPreview => 'PDF preview';

  @override
  String get wordPreview => 'Word preview';

  @override
  String get spreadsheetPreview => 'Spreadsheet preview';

  @override
  String get presentationPreview => 'Presentation preview';

  @override
  String get webPagePreview => 'Web page preview';

  @override
  String get markdownPreview => 'Markdown preview';

  @override
  String get textPreview => 'Text preview';

  @override
  String get file => 'File';

  @override
  String get unsupportedReadOnlyPreview =>
      'This file is not a built-in read-only preview type.';

  @override
  String get cannotPreview => 'Cannot preview';

  @override
  String get openProjectInFullBrowser => 'Open project in full browser';

  @override
  String get openInBrowser => 'Open in browser';

  @override
  String get emptySpreadsheet => 'Spreadsheet is empty';

  @override
  String get settingsCategoryModelTitle => 'Models & AI';

  @override
  String get settingsCategoryModelSubtitle => 'Models, keys, context';

  @override
  String get settingsCategoryModelDescription =>
      'Configure model connections, choose the chat model, and manage thinking, context, and multimodal abilities.';

  @override
  String get settingsCategoryLocalModelsTitle => 'Local Models';

  @override
  String get settingsCategoryLocalModelsSubtitle =>
      'LLMs, downloads, STT / TTS';

  @override
  String get settingsCategoryLocalModelsDescription =>
      'Manage local models and inference engines installed on demand.';

  @override
  String get settingsCategoryToolsTitle => 'Tools & Permissions';

  @override
  String get settingsCategoryToolsSubtitle =>
      'AI capability, system authorization, extensions';

  @override
  String get settingsCategoryToolsDescription =>
      'Set AI read-only, read-write, or full access, and review the current device system authorization status.';

  @override
  String get settingsCategoryWorkspaceTitle => 'Workspace & Browser';

  @override
  String get settingsCategoryWorkspaceSubtitle => 'Files, terminal, browser';

  @override
  String get settingsCategoryWorkspaceDescription =>
      'Manage default workspaces, terminal sessions, browser mode, scripts, and web automation.';

  @override
  String get settingsCategoryGlobalBehaviorTitle => 'Global Behavior Settings';

  @override
  String get settingsCategoryGlobalBehaviorSubtitle =>
      'App language, chat layout and input';

  @override
  String get settingsCategoryGlobalBehaviorDescription =>
      'Choose the app language and configure application-wide chat layout, input and interaction behavior.';

  @override
  String get settingsCategoryAppearanceTitle => 'Appearance & Interaction';

  @override
  String get settingsCategoryAppearanceSubtitle =>
      'Theme, bubbles, and interaction';

  @override
  String get settingsCategoryAppearanceDescription =>
      'Customize global theme, background media, message bubbles, and chat interaction.';

  @override
  String get settingsCategoryDataTitle => 'Data & Backup';

  @override
  String get settingsCategoryDataSubtitle => 'Backup, restore, storage';

  @override
  String get settingsCategoryDataDescription =>
      'Back up and restore chats, plugin data, and model settings, and manage storage.';

  @override
  String get settingsUsageReportTitle => 'Token Usage Report';

  @override
  String get settingsUsageReportSubtitle => 'Model usage, cache, and cost';

  @override
  String get settingsCategoryAccessLinksTitle => 'Device Space';

  @override
  String get settingsCategoryAccessLinksSubtitle =>
      'Connect, sync, collaborate';

  @override
  String get settingsCategoryAccessLinksDescription =>
      'Manage this device space, connect devices, and share data and routes.';

  @override
  String get settingsCategoryGroupAssistant => 'AI & Creation';

  @override
  String get settingsCategoryGroupWorkspace => 'Workspace & Automation';

  @override
  String get settingsCategoryGroupExperience => 'Display & Interaction';

  @override
  String get settingsCategoryGroupSystem => 'Data & System';

  @override
  String get settingsGlobalBehaviorChatInputSection => 'Chat input';

  @override
  String get settingsGlobalBehaviorChatLayoutSection => 'Chat layout';

  @override
  String get settingsGlobalBehaviorChatScrollNavigatorOnLeft =>
      'Show message navigator on the left';

  @override
  String get settingsGlobalBehaviorChatScrollNavigatorOnLeftDescription =>
      'Mirror the navigator on the left side of the chat. It appears on the right by default.';

  @override
  String get settingsGlobalBehaviorEnterSendsMessage => 'Press Enter to send';

  @override
  String get settingsGlobalBehaviorEnterSendsMessageDescription =>
      'When off, Enter inserts a newline. Ctrl+Enter and Enter in the expanded editor always insert a newline.';

  @override
  String get settingsGlobalBehaviorLongPastedTextAsAttachment =>
      'Convert long pasted text to a file';

  @override
  String get settingsGlobalBehaviorLongPastedTextThreshold =>
      'Conversion threshold';

  @override
  String settingsGlobalBehaviorLongPastedTextThresholdValue(int count) {
    return '$count characters';
  }

  @override
  String get settingsComingSoon =>
      'This area will continue connecting existing runtime capabilities. Model and tool settings are being completed first.';

  @override
  String get settingsAdvanced => 'Advanced settings';

  @override
  String get settingsActive => 'Active';

  @override
  String get settingsActivate => 'Activate';

  @override
  String get settingsModelCurrentSection => 'Current chat model';

  @override
  String get settingsModelCurrentChatModel => 'Chat uses';

  @override
  String get settingsModelCurrentActive => 'Active';

  @override
  String get settingsModelMultimodalBadge => 'Multimodal';

  @override
  String get settingsModelNoModels => 'No models yet';

  @override
  String settingsModelProviderModelCount(int count) {
    return '$count models';
  }

  @override
  String get settingsModelSetCurrentActive => 'Set active';

  @override
  String get settingsChatStreamOutput => 'Stream output';

  @override
  String get settingsChatStreamOutputDescription =>
      'Show generated replies progressively.';

  @override
  String get settingsModelProfilesSection => 'Model profiles';

  @override
  String get settingsModelFunctionFollowChat => 'Follow chat';

  @override
  String get settingsModelFunctionFollowChatAll => 'Follow all';

  @override
  String get settingsModelFunctionFollowChatHint =>
      'Automatically uses the current chat model';

  @override
  String get settingsModelFunctionGroupBackground => 'Background helpers';

  @override
  String get settingsModelFunctionGroupMain => 'Main chat model';

  @override
  String get settingsModelFunctionGroupMultimodal => 'Multimodal recognition';

  @override
  String get settingsModelFunctionMappingsSection =>
      'Function model assignment';

  @override
  String get settingsModelFunctionMappingsDescription =>
      'Choose the model profile and concrete model used by chat, summary, memory, image recognition, and other functions.';

  @override
  String get settingsModelFunctionMappingsReset => 'Reset all';

  @override
  String get settingsModelFunctionMappingsChange => 'Change';

  @override
  String settingsModelFunctionMappingsSelect(String name) {
    return 'Select $name model';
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
    return 'Bound model does not exist: $providerId · $modelId';
  }

  @override
  String settingsModelDeleteBlocked(String functions) {
    return 'This model is used by these functions. Change their model assignments first: $functions';
  }

  @override
  String settingsModelDeleteProviderBlocked(String functions) {
    return 'Models under this provider are used by these functions. Change their model assignments first: $functions';
  }

  @override
  String settingsModelDeleteProviderConfirm(String name, int count) {
    return 'Delete provider “$name”? This will also delete its $count models.';
  }

  @override
  String get settingsModelDeleteProviderConfirmAction => 'Delete provider';

  @override
  String get settingsTtsDeleteProvider => 'Delete TTS provider';

  @override
  String settingsTtsDeleteProviderConfirm(String name, int count) {
    return 'Delete TTS provider “$name” and its $count voice configurations?';
  }

  @override
  String settingsTtsDeleteProviderFailed(String error) {
    return 'Failed to delete TTS provider: $error';
  }

  @override
  String get settingsTtsCurrentConfigCannotDelete =>
      'The TTS configuration currently in use cannot be deleted.';

  @override
  String get settingsModelChatAutoGlmWarning =>
      'AutoGLM cannot be used as the main chat model. Chat and UI control use separate model assignments; choose another large model.';

  @override
  String get settingsModelFunctionChat => 'Chat';

  @override
  String get settingsModelFunctionChatDescription =>
      'Model used for main conversation replies.';

  @override
  String get settingsModelFunctionSummary => 'Summary';

  @override
  String get settingsModelFunctionSummaryDescription =>
      'Model used for long-context automatic summaries.';

  @override
  String get settingsModelFunctionTitleGeneration => 'Conversation title';

  @override
  String get settingsModelFunctionTitleGenerationDescription =>
      'Model used to summarize the first message and attachments into a conversation title.';

  @override
  String get settingsModelFunctionMemory => 'Memory';

  @override
  String get settingsModelFunctionMemoryDescription =>
      'Model used to extract, organize, and update memories.';

  @override
  String get settingsModelFunctionUiController => 'UI control';

  @override
  String get settingsModelFunctionUiControllerDescription =>
      'Model used for interface control and lightweight action planning.';

  @override
  String get settingsModelFunctionTranslation => 'Translation';

  @override
  String get settingsModelFunctionTranslationDescription =>
      'Model used to translate text and localized content.';

  @override
  String get settingsModelFunctionGrep => 'Text search';

  @override
  String get settingsModelFunctionGrepDescription =>
      'Model used to filter search results and judge text matches.';

  @override
  String get settingsModelFunctionRoleResponsePlanner => 'Group reply planner';

  @override
  String get settingsModelFunctionRoleResponsePlannerDescription =>
      'Model used to plan speaking roles and order in group conversations.';

  @override
  String get settingsModelFunctionImageRecognition => 'Image recognition';

  @override
  String get settingsModelFunctionImageRecognitionDescription =>
      'Model used to understand images and extract image content.';

  @override
  String get settingsModelFunctionAudioRecognition => 'Audio recognition';

  @override
  String get settingsModelFunctionAudioRecognitionDescription =>
      'Model used to understand audio and extract audio content.';

  @override
  String get settingsModelFunctionVideoRecognition => 'Video recognition';

  @override
  String get settingsModelFunctionVideoRecognitionDescription =>
      'Model used to understand video and extract video content.';

  @override
  String get settingsModelFunctionImageUnsupported =>
      'The selected model profile has direct image input disabled.';

  @override
  String get settingsModelFunctionAudioUnsupported =>
      'The selected model profile has direct audio input disabled.';

  @override
  String get settingsModelFunctionVideoUnsupported =>
      'The selected model profile has direct video input disabled.';

  @override
  String get settingsModelCreateProfile => 'New model profile';

  @override
  String get settingsModelEditProfile => 'Edit model profile';

  @override
  String get settingsModelProfileName => 'Profile name';

  @override
  String get settingsModelApiEndpoint => 'API endpoint';

  @override
  String get settingsModelModelNames => 'Model names';

  @override
  String get settingsModelApiKey => 'API key';

  @override
  String get settingsModelShowApiKey => 'Show API key';

  @override
  String get settingsModelHideApiKey => 'Hide API key';

  @override
  String get settingsModelCodexLogin => 'ChatGPT login';

  @override
  String get settingsModelCodexLoginTitle => 'Sign in to ChatGPT Codex';

  @override
  String get settingsModelCodexLoginDescription =>
      'OpenAI Codex uses a ChatGPT subscription sign-in instead of an API key.';

  @override
  String settingsModelCodexSignedIn(String account) {
    return 'Signed in as $account';
  }

  @override
  String get settingsModelCodexSignedOut => 'Not signed in to ChatGPT';

  @override
  String get settingsModelCodexBrowser => 'Browser sign-in';

  @override
  String get settingsModelCodexDevice => 'Device code';

  @override
  String get settingsModelCodexWaiting => 'Waiting for ChatGPT authorization…';

  @override
  String get settingsModelCodexDeviceInstructions =>
      'Enter this code on the opened page, then return to Operit.';

  @override
  String get settingsModelCodexOpenPage => 'Open verification page';

  @override
  String get settingsModelCodexLogout => 'Sign out';

  @override
  String settingsModelCodexLoginFailed(String error) {
    return 'ChatGPT sign-in failed: $error';
  }

  @override
  String settingsModelApiKeyPoolCount(int count) {
    return '$count keys';
  }

  @override
  String get settingsModelAddApiKey => 'Add key';

  @override
  String get settingsModelEditApiKey => 'Edit key';

  @override
  String get settingsModelApiKeyName => 'Key name';

  @override
  String get settingsModelApiKeyEnabled => 'Enable this key';

  @override
  String get settingsModelPoolPaste =>
      'Paste one key per line to add several at once.';

  @override
  String get settingsModelPoolNoEligible =>
      'Enable at least one nonempty key that is not marked unavailable.';

  @override
  String get settingsModelPoolUntested => 'Untested';

  @override
  String get settingsModelPoolAvailable => 'Available';

  @override
  String get settingsModelPoolUnavailable => 'Unavailable';

  @override
  String get settingsModelPoolClearMarks => 'Reset key health';

  @override
  String get settingsModelPoolTest => 'Test untested keys';

  @override
  String get settingsModelPoolNeedsModel =>
      'Save the provider and add a model before testing keys.';

  @override
  String get settingsModelProviderId => 'Provider ID';

  @override
  String get settingsModelProvidersSection => 'LLM providers';

  @override
  String get settingsModelProviderType => 'Provider type';

  @override
  String get settingsModelProviderCategorySubscription => 'Subscriptions';

  @override
  String get settingsModelProviderCategoryPlugin => 'From plugins';

  @override
  String get settingsModelProviderCategoryPluginEmpty =>
      'Install and enable a plugin that provides an AI provider.';

  @override
  String get settingsModelProviderCategoryVendor => 'Providers';

  @override
  String get settingsModelProviderCategoryRelay => 'Relays and aggregators';

  @override
  String get settingsModelProviderCategoryLocal => 'Local services';

  @override
  String get settingsModelProviderCategoryCustom => 'Custom endpoints';

  @override
  String get settingsModelProviderSearch => 'Search providers';

  @override
  String get settingsModelProviderSearchEmpty => 'No matching providers';

  @override
  String get settingsModelProviderAlreadyAdded => 'Already added';

  @override
  String settingsModelProviderAlreadyAddedTitle(Object provider) {
    return '$provider is already added';
  }

  @override
  String get settingsModelProviderAddAnotherAccount => 'Add another account';

  @override
  String settingsModelProviderAddAnotherAccountHint(Object provider) {
    return 'The new key joins $provider\'s key pool and rotates with the existing accounts.';
  }

  @override
  String get settingsModelProviderOpenExisting => 'Open existing provider';

  @override
  String get settingsModelProviderAddAccountKey => 'API key of another account';

  @override
  String settingsModelProviderUnavailable(Object provider) {
    return 'Provider type $provider is unavailable because its ToolPkg is not active.';
  }

  @override
  String get settingsModelProviderAuthMethodUnavailable =>
      'The saved sign-in method is no longer available. Choose an available method and save the provider.';

  @override
  String get settingsModelProviderInvalidNumber => 'Enter a whole number.';

  @override
  String settingsModelProviderAuthTitle(Object provider) {
    return 'Sign in to $provider';
  }

  @override
  String get settingsModelProviderAuthStarting => 'Preparing sign-in…';

  @override
  String get settingsModelProviderAuthBrowserStep =>
      'Open the authorization page, then paste the code returned by the provider.';

  @override
  String get settingsModelProviderAuthDeviceStep =>
      'Open the verification page and enter the device code. Operit will wait for approval.';

  @override
  String get settingsModelProviderAuthPending => 'Waiting for authorization…';

  @override
  String get settingsModelProviderAuthPasteCode => 'Authorization code';

  @override
  String get settingsModelProviderAuthConfirm => 'Complete sign-in';

  @override
  String get settingsModelProviderAuthCopyCode => 'Copy device code';

  @override
  String get settingsModelProviderAuthCodeCopied => 'Device code copied';

  @override
  String get settingsModelProviderAuthExpired =>
      'This authorization session expired.';

  @override
  String get settingsModelProviderAuthOpenFailed =>
      'Could not open the authorization page.';

  @override
  String get settingsModelProviderAuthMethod => 'Sign-in method';

  @override
  String get settingsModelProviderAuthSignedIn => 'Signed in';

  @override
  String settingsModelProviderAuthSignedInAs(Object account) {
    return 'Signed in as $account';
  }

  @override
  String get settingsModelProviderAuthSignedOut => 'Not signed in';

  @override
  String get settingsModelProviderAuthSignIn => 'Sign in';

  @override
  String get settingsModelProviderAuthSignInAgain => 'Sign in again';

  @override
  String get settingsModelProviderAuthSignOut => 'Sign out';

  @override
  String get settingsModelProviderSaveAndSignIn => 'Save and sign in';

  @override
  String settingsModelProviderTypeOption(String name, String original) {
    return '$name ($original)';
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
      'OpenAI Responses compatible';

  @override
  String get settingsModelProviderTypeOpenaiGeneric => 'OpenAI compatible';

  @override
  String get settingsModelProviderTypeAnthropic => 'Anthropic';

  @override
  String get settingsModelProviderTypeAnthropicGeneric =>
      'Anthropic compatible';

  @override
  String get settingsModelProviderTypeGoogle => 'Google Gemini';

  @override
  String get settingsModelProviderTypeGeminiGeneric => 'Gemini compatible';

  @override
  String get settingsModelProviderTypeBaidu => 'Baidu';

  @override
  String get settingsModelProviderTypeAliyun => 'Aliyun';

  @override
  String get settingsModelProviderTypeXunfei => 'Xunfei';

  @override
  String get settingsModelProviderTypeZhipu => 'Zhipu AI';

  @override
  String get settingsModelProviderTypeBaichuan => 'Baichuan';

  @override
  String get settingsModelProviderTypeMoonshot => 'Moonshot';

  @override
  String get settingsModelProviderTypeMimo => 'MiMo';

  @override
  String get settingsModelProviderTypeDeepseek => 'DeepSeek';

  @override
  String get settingsModelProviderTypeMistral => 'Mistral';

  @override
  String get settingsModelProviderTypeSiliconflow => 'SiliconFlow';

  @override
  String get settingsModelProviderTypeOpenrouter => 'OpenRouter';

  @override
  String get settingsModelProviderTypeOpencode => 'OpenCode';

  @override
  String get settingsModelProviderTypeFourRouter => '4Router';

  @override
  String get settingsModelProviderTypeNousPortal => 'Nous Portal';

  @override
  String get settingsModelProviderTypeInfiniai => 'InfiniAI';

  @override
  String get settingsModelProviderTypeAlipayBailing => 'Alipay Bailing';

  @override
  String get settingsModelProviderTypeDoubao => 'Doubao';

  @override
  String get settingsModelProviderTypeNvidia => 'NVIDIA';

  @override
  String get settingsModelProviderTypeLmstudio => 'LM Studio';

  @override
  String get settingsModelProviderTypeOllama => 'Ollama';

  @override
  String get settingsModelProviderTypeOpenaiLocal => 'OpenAI Local';

  @override
  String get settingsModelProviderTypeLocalModel => 'Local model';

  @override
  String get settingsModelProviderTypeLocalGateway => 'Local gateway';

  @override
  String get settingsModelLocalGatewayHint =>
      'Create this provider on the device running Magpie, CC Switch, or another gateway. Local addresses refer to that device; other devices reach it through route. Supports /v1/chat/completions, /v1/responses, and /v1/messages. Keep the gateway device online and allow remote execution.';

  @override
  String localModelsLoadFailed(Object error) {
    return 'Failed to load local model status: $error';
  }

  @override
  String localModelsOperationFailed(Object error) {
    return 'Local model operation failed: $error';
  }

  @override
  String get localModelsAddModel => 'Browse online';

  @override
  String get localModelsImportFromDevice => 'Import from device';

  @override
  String get localModelsImportGgufHint =>
      'Choose one complete GGUF chat model for llama.cpp.';

  @override
  String get localModelsImportMnnHint =>
      'Select the extracted MNN model files together, including config.json and the weights.';

  @override
  String get localModelsImportInvalidGguf => 'Select a single .gguf file.';

  @override
  String get localModelsImportMissingConfig =>
      'The selected files are missing config.json.';

  @override
  String get localModelsImportFileSizeRequired =>
      'Each selected file must be non-empty and report its size.';

  @override
  String get localModelsImportChangeFiles => 'Choose again';

  @override
  String localModelsImportFileCount(int count) {
    return '$count files selected';
  }

  @override
  String get localModelsImportName => 'Model name';

  @override
  String get localModelsImportCopyNotice =>
      'The files are copied into app storage and stay on this device.';

  @override
  String get localModelsImportCopying => 'Copying model files…';

  @override
  String get localModelsImportFinishing => 'Checking and registering model…';

  @override
  String get localModelsImportComplete =>
      'Model imported. Open Run and configure to try it.';

  @override
  String get localModelsImportedFile => 'Device import';

  @override
  String get localModelsFilterDownloads => 'Downloads';

  @override
  String get localModelsAllTypes => 'All types';

  @override
  String get localModelsNoMatches => 'No matching models';

  @override
  String get localModelsResetFilters => 'Reset filters';

  @override
  String get localModelsDetails => 'Model details';

  @override
  String get localModelsMoreActions => 'More actions';

  @override
  String localModelsResultCount(int count, int total) {
    return 'Showing $count of $total models';
  }

  @override
  String get localModelsHubRepositoryTab => 'Repository';

  @override
  String get localModelsDownloadFailed => 'Download failed';

  @override
  String get localModelsDownloadPausedLabel => 'Paused';

  @override
  String get localModelsCatalog => 'Model catalog';

  @override
  String get localModelsCategorySpeechToText => 'Speech-to-text models';

  @override
  String get localModelsCategoryTextToSpeech => 'Text-to-speech models';

  @override
  String get localModelsCategoryChat => 'LLM models';

  @override
  String get localModelsCategoryEmbedding => 'Embedding models';

  @override
  String get localModelsInstalledEngines => 'Installed engines';

  @override
  String get localModelsNoInstalledEngines =>
      'No local inference engine is installed on this platform.';

  @override
  String get localModelsDeleteModelTitle => 'Delete local model';

  @override
  String localModelsDeleteModelMessage(Object modelName) {
    return 'Delete model files for $modelName?';
  }

  @override
  String get localModelsDeleteEngineTitle => 'Delete local engine';

  @override
  String localModelsDeleteEngineMessage(Object engineName, Object version) {
    return 'Delete $engineName $version?';
  }

  @override
  String get localModelsCancelling => 'Pausing';

  @override
  String localModelsDownloadPaused(Object downloaded, Object total) {
    return 'Paused: $downloaded / $total';
  }

  @override
  String get localModelsDownloadInstalling => 'Download complete, installing';

  @override
  String localModelsDownloading(Object downloaded, Object total) {
    return 'Downloading: $downloaded / $total';
  }

  @override
  String localModelsLicense(Object license) {
    return 'License: $license';
  }

  @override
  String get localModelsPlatformCompatible => 'Platform compatible';

  @override
  String get localModelsPlatformIncompatible => 'Platform incompatible';

  @override
  String get localModelsModelInstalled => 'Model installed';

  @override
  String get localModelsModelNotInstalled => 'Model not installed';

  @override
  String get localModelsEngineInstalled => 'Engine installed';

  @override
  String get localModelsEngineNotInstalled => 'Engine not installed';

  @override
  String get localModelsVerifyModelAndEngine => 'Verify model and engine';

  @override
  String get localModelsDeleteModel => 'Delete model';

  @override
  String get localModelsPauseDownload => 'Pause download';

  @override
  String get localModelsDeleteDownload => 'Delete download';

  @override
  String get localModelsResumeDownload => 'Resume';

  @override
  String get localModelsInstalling => 'Installing';

  @override
  String get localModelsInstall => 'Install';

  @override
  String get localModelsDeleteEngine => 'Delete engine';

  @override
  String get localModelsDownloadSource => 'Download source';

  @override
  String get localModelsSourceHuggingFace => 'Hugging Face';

  @override
  String get localModelsSourceModelScope => 'ModelScope';

  @override
  String get localModelsSourceHfMirror => 'HF-Mirror';

  @override
  String get localModelsSourceDirectHttp => 'Direct HTTP';

  @override
  String get localModelsExploreHub => 'Explore / Import Models';

  @override
  String get localModelsHubSearchHint => 'Search models or enter owner/repo...';

  @override
  String get localModelsHubImport => 'Import';

  @override
  String get localModelsHubImporting => 'Analyzing and importing model...';

  @override
  String get localModelsHubImportSuccess =>
      'Model successfully imported into catalog';

  @override
  String get localModelsRemoveFromCatalog => 'Remove from catalog';

  @override
  String get localModelsCustomBadge => 'Custom';

  @override
  String get localModelsHubSearching => 'Searching...';

  @override
  String get localModelsHubNoResults => 'No matching model repositories found';

  @override
  String get localModelsHubDirectImportTitle => 'Import by Repository';

  @override
  String get localModelsHubDirectImportPrompt =>
      'Enter a Hugging Face or ModelScope repository (owner/repo) or URL:';

  @override
  String get localModelDescriptionSherpaOnnxStreamingStt =>
      'Streaming bilingual Chinese and English speech recognition.';

  @override
  String get localModelDescriptionSherpaOnnxVitsAishell3 =>
      'Local Chinese multi-speaker speech synthesis.';

  @override
  String get localModelDescriptionSherpaOnnxVitsZhLl =>
      'Local Chinese five-speaker speech synthesis.';

  @override
  String get localModelDescriptionSherpaOnnxMatchaBaker =>
      'Local Chinese single-speaker Matcha speech synthesis.';

  @override
  String get localModelDescriptionSherpaOnnxKittenNano =>
      'Local English eight-speaker KittenTTS speech synthesis.';

  @override
  String get localModelDescriptionSherpaOnnxWebParaformer =>
      'Browser packaged Chinese and English Paraformer speech recognition.';

  @override
  String get localModelDescriptionSherpaOnnxWebVitsPiper =>
      'Browser packaged English multi-speaker VITS speech synthesis.';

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
  String get settingsModelProviderTypeOther => 'Other';

  @override
  String get settingsModelEditModelSettings => 'Model settings';

  @override
  String get settingsModelCreateProvider => 'Create provider';

  @override
  String get settingsModelEditProvider => 'Edit provider';

  @override
  String get settingsModelAddModel => 'Add model';

  @override
  String get settingsModelAddModelShort => 'Add';

  @override
  String get settingsModelAddFromList => 'Add from list';

  @override
  String get settingsModelAddManual => 'Add manually';

  @override
  String get settingsModelSyncModels => 'Sync all models';

  @override
  String get settingsModelSyncingModels => 'Syncing...';

  @override
  String get settingsModelSyncModelsTooltip =>
      'Fetch the latest provider models and remove obsolete non-custom ones';

  @override
  String get settingsModelCustomBadge => 'Custom';

  @override
  String get settingsModelFreeBadge => 'Free';

  @override
  String get settingsModelFreePlan =>
      'Free: it doesn\'t use the plan\'s credits';

  @override
  String settingsModelCreditRate(String rate) {
    return 'Costs $rate× credits a request';
  }

  @override
  String settingsModelSyncUpToDate(int total) {
    return 'Model list is up to date ($total total)';
  }

  @override
  String settingsModelSyncSummary(int added, int removed, int keptCustom) {
    return 'Synced: +$added, -$removed, $keptCustom custom kept';
  }

  @override
  String settingsModelSyncSwitchedBinding(
    int added,
    int removed,
    String target,
  ) {
    return 'Synced (+$added, -$removed); removed binding switched to $target';
  }

  @override
  String settingsModelSyncMissingBinding(int removed) {
    return 'Synced (-$removed); bound model was removed and no models remain';
  }

  @override
  String get settingsModelAvailableFetchedOnly => 'Fetched only';

  @override
  String get settingsModelAvailableIncludeHistory => 'Include history';

  @override
  String get settingsModelAvailableSourceFetched => 'Fetched';

  @override
  String get settingsModelAvailableSourceHistory => 'History';

  @override
  String get settingsModelAvailableEmptyFetched =>
      'No fetched models. Choose Include history to see catalog IDs.';

  @override
  String get settingsModelUnrecognized => 'Unrecognized';

  @override
  String settingsModelCatalogUpdatedAt(String time) {
    return 'Capabilities and context from models.dev, updated $time';
  }

  @override
  String settingsModelCatalogUpdateFailed(String error) {
    return 'Could not download model details: $error';
  }

  @override
  String settingsModelCatalogUpdateFailedUsing(String time, String error) {
    return 'Could not update model details, using those from $time: $error';
  }

  @override
  String get settingsModelCatalogBundled =>
      'Using bundled model details; online updates replace them automatically';

  @override
  String get settingsModelCatalogRetry => 'Update';

  @override
  String get settingsModelCustomModel => 'Custom model';

  @override
  String get settingsModelModelId => 'Model ID';

  @override
  String get settingsModelDuplicateModelId =>
      'This model has already been added to this provider.';

  @override
  String get settingsModelDuplicateProviderName =>
      'A provider with this name already exists.';

  @override
  String get settingsModelMaxTokens => 'Max tokens';

  @override
  String get settingsModelMaxTokensDescription =>
      'Limit how many tokens one response may generate.';

  @override
  String get settingsModelTemperature => 'Temperature';

  @override
  String get settingsModelTemperatureDescription =>
      'Controls randomness. Lower is steadier, higher is more varied.';

  @override
  String get settingsModelTopP => 'Top-p';

  @override
  String get settingsModelTopPDescription =>
      'Sample only from the cumulative Top-p probability range.';

  @override
  String get settingsModelTopK => 'Top-k';

  @override
  String get settingsModelTopKDescription =>
      'Sample from the K most likely candidate tokens. 0 disables it.';

  @override
  String get settingsModelPresencePenalty => 'Presence penalty';

  @override
  String get settingsModelPresencePenaltyDescription =>
      'Encourages new topics and reduces reuse of existing content.';

  @override
  String get settingsModelFrequencyPenalty => 'Frequency penalty';

  @override
  String get settingsModelFrequencyPenaltyDescription =>
      'Penalizes repeated tokens by frequency.';

  @override
  String get settingsModelRepetitionPenalty => 'Repetition penalty';

  @override
  String get settingsModelRepetitionPenaltyDescription =>
      'Further reduces repeated output. 1.0 means no penalty.';

  @override
  String get settingsModelRequestLimit => 'Requests per minute';

  @override
  String get settingsModelMaxConcurrent => 'Max concurrent requests';

  @override
  String get settingsModelContextLength => 'Context length';

  @override
  String get settingsModelMaxContextLength => 'Max context length';

  @override
  String get settingsModelMaxContextLengthInvalid =>
      'Enter a max context length greater than 0';

  @override
  String get settingsModelSummaryThreshold => 'Summarize at';

  @override
  String get settingsModelCustomHeaders => 'Custom headers';

  @override
  String get settingsModelCustomParameters => 'Custom parameters JSON';

  @override
  String get settingsModelToolCall => 'Tool calling';

  @override
  String get settingsModelToolCallDescription =>
      'Allow the model to use structured tool calls.';

  @override
  String get settingsModelDirectImage => 'Direct image input';

  @override
  String get settingsModelDirectImageDescription =>
      'Send images directly to models that support image input.';

  @override
  String get settingsModelDirectAudio => 'Direct audio input';

  @override
  String get settingsModelDirectAudioDescription =>
      'Send audio directly to models that support audio input.';

  @override
  String get settingsModelDirectVideo => 'Direct video input';

  @override
  String get settingsModelDirectVideoDescription =>
      'Send video directly to models that support video input.';

  @override
  String get settingsModelGoogleSearch => 'Google Search';

  @override
  String get settingsModelGoogleSearchDescription =>
      'Enable provider-side search capability.';

  @override
  String get settingsModelContext => 'Context';

  @override
  String get settingsModelSummary => 'Auto summary';

  @override
  String get settingsModelThinking => 'Thinking';

  @override
  String get thinkingLevelLabel => 'Thinking';

  @override
  String get thinkingAlwaysOn => 'Always thinking';

  @override
  String get thinkingChip => 'Thinking';

  @override
  String get settingsModelThinkingSourceDeclared =>
      'Levels from your description';

  @override
  String get settingsModelThinkingSourceLocalRuntime =>
      'Runs locally: thinking switches on or off, and the switch does nothing for a model that cannot think';

  @override
  String get settingsModelThinkingUnknown =>
      'The catalog has no thinking details for this model';

  @override
  String get settingsModelThinkingNotAdjustable =>
      'This API cannot change how this model thinks';

  @override
  String get settingsModelThinkingNotSupported => 'This model does not think';

  @override
  String get settingsModelThinkingCarried =>
      'Carried over from the level you set last';

  @override
  String get settingsModelThinkingDescribe => 'Describe';

  @override
  String get settingsModelThinkingUseCatalog => 'Use catalog';

  @override
  String get settingsModelThinkingDescribeTitle => 'How this model thinks';

  @override
  String get settingsModelThinkingKindNone => 'Does not think';

  @override
  String get settingsModelThinkingKindAlways => 'Always thinks, no control';

  @override
  String get settingsModelThinkingKindSwitch => 'On or off';

  @override
  String get settingsModelThinkingKindLevels => 'Levels';

  @override
  String get settingsModelThinkingKindBudget => 'Token budget';

  @override
  String get settingsModelThinkingCanTurnOff => 'Can be turned off';

  @override
  String get settingsModelThinkingBudgetMin => 'Minimum tokens';

  @override
  String get settingsModelThinkingBudgetMax => 'Maximum tokens';

  @override
  String get settingsModelThinkingLevelsRequired => 'Pick at least one level';

  @override
  String get settingsModelMediaHistory => 'Media history';

  @override
  String get settingsModelCapabilities => 'Capabilities';

  @override
  String get settingsModelBuiltinTools => 'Built-in tools';

  @override
  String get settingsModelBuiltinToolExclusive =>
      'Turns off external tool calling when enabled';

  @override
  String get settingsModelRunConnectionTest => 'Test current model';

  @override
  String get settingsModelTestModel => 'Test';

  @override
  String get settingsModelCapabilityToolCall => 'Tools';

  @override
  String get settingsModelCapabilityImage => 'Image';

  @override
  String get settingsModelCapabilityAudio => 'Audio';

  @override
  String get settingsModelCapabilityVideo => 'Video';

  @override
  String get settingsModelClaudeCache => 'Claude 1h cache';

  @override
  String get settingsModelClaudeCacheDescription =>
      'Sets a 1-hour TTL on explicit cache breakpoints; when off, the default TTL applies.';

  @override
  String get settingsModelSummaryThresholdDescription =>
      'Summarize when the context fills to this share. 0 turns summaries off.';

  @override
  String get settingsModelMoreActions => 'More actions';

  @override
  String get settingsModelRestoreDefaults => 'Restore defaults';

  @override
  String get settingsModelDescribeThinking => 'Describe thinking levels';

  @override
  String get settingsModelDeleteModel => 'Delete model';

  @override
  String settingsModelSaveFailed(String error) {
    return 'Could not save: $error';
  }

  @override
  String get settingsModelTestAll => 'Test all';

  @override
  String settingsModelTestProgress(int done, int total) {
    return 'Testing $done/$total';
  }

  @override
  String settingsModelTestSummary(int passed, int failed) {
    return '$passed passed, $failed failed';
  }

  @override
  String settingsModelTestSummaryWithRestricted(
    int passed,
    int failed,
    int restricted,
  ) {
    return '$passed passed, $failed failed, $restricted restricted';
  }

  @override
  String settingsModelTestAllPassed(int count) {
    return 'All $count passed';
  }

  @override
  String get settingsModelTestCouldNotRun => 'The test could not run';

  @override
  String get settingsModelCopyError => 'Copy error';

  @override
  String get settingsModelSelect => 'Select';

  @override
  String get settingsModelCheckAll => 'Select all';

  @override
  String settingsModelCheckedCount(int count) {
    return '$count selected';
  }

  @override
  String settingsModelDeleteModelsTitle(int count) {
    return 'Delete $count models?';
  }

  @override
  String get settingsModelDeleteModelsMessage =>
      'Their settings are deleted with them.';

  @override
  String settingsModelDeleteModelsKept(int count, String names) {
    return '$count in use by functions will be kept: $names';
  }

  @override
  String settingsModelDeleteModelsBlocked(String functions) {
    return 'The selected models are used by these functions. Change the function model assignments first: $functions';
  }

  @override
  String settingsModelDeletedCount(int count) {
    return 'Deleted $count models';
  }

  @override
  String get settingsModelTestingConnection =>
      'Testing current model connection…';

  @override
  String get settingsModelTestedModel => 'Tested model';

  @override
  String get settingsModelConnectionTestPassed => 'All checks passed';

  @override
  String get settingsModelConnectionTestFailed => 'Some checks failed';

  @override
  String get settingsModelConnectionTestRestricted => 'Test restricted';

  @override
  String get settingsModelTestCreditRestricted =>
      'Credit or output budget limit';

  @override
  String get settingsModelTestRateRestricted =>
      'Upstream rate limit or cooldown';

  @override
  String get settingsModelCapabilitiesApplied =>
      'Model capability switches were updated from the test result.';

  @override
  String get settingsModelCapabilitiesNeedChat =>
      'Chat test did not pass, so model capability switches were not updated.';

  @override
  String settingsModelConnectionTestError(String error) {
    return 'Connection test failed: $error';
  }

  @override
  String get settingsModelTestItemChat => 'Chat';

  @override
  String get settingsModelTestItemToolCall => 'Tool call';

  @override
  String get settingsModelTestItemImage => 'Image';

  @override
  String get settingsModelTestItemAudio => 'Audio';

  @override
  String get settingsModelTestItemVideo => 'Video';

  @override
  String get settingsModelTestItemUnknown => 'Unknown item';

  @override
  String get settingsToolsPermissionMode => 'AI capability mode';

  @override
  String get settingsToolsAsk => 'Ask';

  @override
  String get settingsToolsExtensions => 'Extension management';

  @override
  String get settingsToolsPlugins => 'Plugins';

  @override
  String get settingsToolsPluginsDescription =>
      'Manage ToolPkg plugin containers and UI extensions.';

  @override
  String get settingsToolsPackages => 'Tool packages';

  @override
  String get settingsToolsPackagesDescription =>
      'Enable, disable, and inspect built-in or external tool packages.';

  @override
  String get settingsToolsSkills => 'Skills';

  @override
  String get settingsToolsSkillsDescription =>
      'Manage skill package visibility and imports.';

  @override
  String get settingsToolsMcp => 'MCP servers';

  @override
  String settingsToolsMcpDescription(int seconds) {
    return 'Manage MCP configuration. Startup wait is $seconds seconds.';
  }

  @override
  String get settingsToolsOverrides => 'Tool records';

  @override
  String get settingsToolsToolGroups => 'Registered tools';

  @override
  String get settingsToolsToolGroupsDescription =>
      'Tools registered by the current runtime for AI use.';

  @override
  String get settingsToolsAlwaysAllow => 'Allowed in this session';

  @override
  String get settingsToolsAlwaysAllowDescription =>
      'These tools were approved for the current session.';

  @override
  String get settingsToolsAlwaysForbid => 'Always forbid';

  @override
  String get settingsToolsAlwaysForbidDescription =>
      'AI will not call these tools.';

  @override
  String get settingsToolsAddTool => 'Add tool';

  @override
  String get settingsToolsAddAllowTool => 'Add allowed tool';

  @override
  String get settingsToolsAddForbidTool => 'Add forbidden tool';

  @override
  String get settingsToolsSearchTools => 'Search tools';

  @override
  String get settingsToolsNoToolsInGroup => 'No tools in this group.';

  @override
  String get settingsToolsMcpStartupTimeout => 'MCP startup timeout';

  @override
  String get settingsToolsMcpStartupTimeoutSeconds => 'Wait seconds';

  @override
  String get settingsToolsToolPkgPreHookTimeout => 'ToolPkg pre-hook timeout';

  @override
  String settingsToolsToolPkgPreHookDescription(int seconds) {
    return 'One ToolPkg pre-hook chain has $seconds seconds in total.';
  }

  @override
  String get settingsToolsToolPkgPreHookTimeoutSeconds => 'Total seconds';

  @override
  String get settingsWorkspaceCurrentDesign => 'Current workspace structure';

  @override
  String get settingsWorkspaceCurrentDesignDescription =>
      'Workspaces are bound to chats. Terminal sessions and browser sessions are global sessions shown flat inside the workspace.';

  @override
  String get settingsWorkspaceOpenChat => 'Return to chat workspace';

  @override
  String get settingsWorkspaceOpenChatDescription =>
      'Open files, terminals, browser, and web automation on the right side of chat.';

  @override
  String get settingsWorkspaceContains => 'Workspace contains';

  @override
  String get settingsWorkspacePerChat => 'Bound per chat';

  @override
  String get settingsWorkspaceGlobalSessions => 'Global terminal sessions';

  @override
  String get settingsWorkspaceBrowserSessions =>
      'Browser and WebVisit sessions';

  @override
  String get settingsWorkspaceBoundOverview => 'Workspace binding overview';

  @override
  String get settingsWorkspaceBoundOverviewDescription =>
      'Workspace paths recorded by chat histories are used as the binding source.';

  @override
  String get settingsWorkspaceBoundChats => 'Bound chats';

  @override
  String get settingsWorkspaceInternalRoot => 'Internal workspace root';

  @override
  String get settingsWorkspaceExternalRoot => 'Legacy external workspace root';

  @override
  String get settingsWorkspaceUnboundTitle => 'Unbound workspaces';

  @override
  String get settingsWorkspaceUnboundSubtitle =>
      'These workspace folders are not used by any chat.';

  @override
  String get settingsWorkspaceNoUnbound => 'No unbound workspaces.';

  @override
  String settingsWorkspaceSelectedCount(int selected, int total) {
    return 'Selected $selected / $total';
  }

  @override
  String get settingsWorkspaceSelectAllCurrentList => 'Select all';

  @override
  String get settingsWorkspaceClearAll => 'Clear';

  @override
  String get settingsWorkspaceInternalStorage => 'Internal storage';

  @override
  String get settingsWorkspaceExternalStorage => 'External storage';

  @override
  String get settingsWorkspaceNotUsedByAnyChat => 'Not used by any chat';

  @override
  String settingsWorkspaceDeleteSelected(int count) {
    return 'Delete selected workspaces ($count)';
  }

  @override
  String get settingsWorkspaceConfirmDeleteTitle => 'Confirm delete';

  @override
  String settingsWorkspaceDeleteConfirmation(int count) {
    return 'Delete $count selected workspace folders?';
  }

  @override
  String settingsWorkspaceDeleted(int count) {
    return 'Deleted $count unbound workspaces.';
  }

  @override
  String settingsWorkspaceDeleteFailed(String error) {
    return 'Delete failed: $error';
  }

  @override
  String settingsWorkspaceLoadFailed(String error) {
    return 'Failed to load workspaces: $error';
  }

  @override
  String get settingsWorkspaceRefresh => 'Refresh';

  @override
  String get runtimeIdentity => 'Current identity';

  @override
  String get runtimeIdentityManage => 'Switch or manage identities';

  @override
  String get runtimeIdentitySheetTitle => 'Identities';

  @override
  String get runtimeIdentityCreate => 'New identity';

  @override
  String get runtimeIdentityCreateTitle => 'New identity';

  @override
  String get runtimeIdentityRename => 'Rename identity';

  @override
  String get runtimeIdentityRenameTitle => 'Rename identity';

  @override
  String get runtimeIdentityName => 'Name (optional)';

  @override
  String runtimeIdentitySwitchTitle(String identityName) {
    return 'Switch to $identityName?';
  }

  @override
  String get runtimeIdentitySwitchDescription =>
      'Each identity has separate chats, settings, device space, paired devices, and workspaces. Switching ends the current runtime; the selected identity is used the next time the app starts.';

  @override
  String get runtimeIdentitySwitchConfirm => 'Switch identity';

  @override
  String get runtimeIdentityActivate => 'Switch';

  @override
  String get runtimeIdentityActions => 'Identity actions';

  @override
  String get runtimeIdentityDelete => 'Delete identity';

  @override
  String runtimeIdentityDeleteTitle(String identityName) {
    return 'Delete $identityName?';
  }

  @override
  String get runtimeIdentityDeleteDescription =>
      'This identity will be removed from the switcher on this device. Its local files will be kept.';

  @override
  String get runtimeIdentityCurrent => 'Current';

  @override
  String get settingsUserProfileTitle => 'Identity management';

  @override
  String get settingsUserProfileSubtitle =>
      'Avatar, name, identities, and GitHub';

  @override
  String get settingsUserProfileDescription =>
      'Manage this profile and switch isolated identities.';

  @override
  String get settingsUserProfileUnnamed => 'Unnamed';

  @override
  String get settingsUserProfileNotLoggedIn => 'Not logged in';

  @override
  String get settingsUserProfileGitHubLoading => 'Loading GitHub account...';

  @override
  String settingsUserProfileGitHubAccount(String account) {
    return 'GitHub: @$account';
  }

  @override
  String settingsUserProfileGitHubStatusError(String error) {
    return 'GitHub status error: $error';
  }

  @override
  String get settingsUserProfileOverview => 'Profile';

  @override
  String get settingsUserProfileAvatar => 'Avatar';

  @override
  String get settingsUserProfileName => 'Name';

  @override
  String get settingsUserProfileChooseAvatar => 'Choose avatar';

  @override
  String get settingsUserProfileClearAvatar => 'Clear avatar';

  @override
  String get settingsUserProfileEditName => 'Edit name';

  @override
  String get settingsUserProfileIdentities => 'Local identities';

  @override
  String get settingsUserProfileGitHub => 'GitHub account';

  @override
  String get settingsUserProfileGitHubDescription => 'Not logged in';

  @override
  String get settingsUserProfileLogin => 'Log in';

  @override
  String get settingsUserProfileLogout => 'Log out';

  @override
  String get settingsAppearanceAvatarCustom => 'Custom avatar';

  @override
  String get settingsRuntimeConnection => 'Current device space';

  @override
  String get settingsRuntimeConnectionDescription =>
      'Connection status for this device and its device space.';

  @override
  String get settingsRuntimeCurrentSpace => 'Current device space';

  @override
  String get settingsRuntimeOverviewDescription =>
      'Devices in the same space can connect and share data and routes.';

  @override
  String get settingsRuntimeRenameSpace => 'Rename device space';

  @override
  String get settingsRuntimeResetTransactions => 'Reset transactions';

  @override
  String get settingsRuntimeResetTransactionsDone =>
      'Sync transactions rebuilt from this device’s current content';

  @override
  String get settingsRuntimeLeaveSpace => 'Leave device space';

  @override
  String get settingsRuntimeLeaveSpaceTitle =>
      'Leave the current device space?';

  @override
  String get settingsRuntimeLeaveSpaceDescription =>
      'This device will create a new single-device space. Business data and paired devices are preserved.';

  @override
  String get settingsRuntimeLeaveSpaceConfirm => 'Leave';

  @override
  String get settingsRuntimeSpaceName => 'Device space name';

  @override
  String settingsRuntimeSpaceId(String spaceId) {
    return 'Device space ID: $spaceId';
  }

  @override
  String settingsRuntimeSpaceDeviceCount(int count) {
    return '$count devices';
  }

  @override
  String get settingsRuntimeViewSpaceTopology => 'View device topology';

  @override
  String settingsRuntimeSpaceTopologyTitle(String spaceName) {
    return '$spaceName device topology';
  }

  @override
  String settingsRuntimeSpaceTopologySummary(
    int deviceCount,
    int connectionCount,
  ) {
    return '$deviceCount devices · $connectionCount device links';
  }

  @override
  String get settingsRuntimeDisconnectConnection => 'Disconnect';

  @override
  String get settingsRuntimeDisconnectConnectionTitle =>
      'Disconnect local link';

  @override
  String settingsRuntimeDisconnectConnectionMessage(String deviceName) {
    return 'Disconnect the local link to $deviceName? Pairing records will be kept. The device may remain reachable through other members.';
  }

  @override
  String get settingsRuntimeDisconnectConnectionFailed => 'Disconnect failed';

  @override
  String get settingsRuntimeCurrentDevice => 'Current device';

  @override
  String get settingsRuntimeRemoteTitle => 'Connected devices';

  @override
  String get settingsRuntimeRemoteDescription =>
      'Directly paired devices. Pairing establishes a connection; joining a device space enables shared data and routing.';

  @override
  String get settingsRuntimePairRemote => 'Connect another device';

  @override
  String get settingsRuntimeDiscoveredEdges => 'ESP32 devices';

  @override
  String get settingsRuntimeEdgeEndpointRequired => 'Edge endpoint is required';

  @override
  String get settingsRuntimePairingCodeRequired => 'Pairing code is required';

  @override
  String get settingsRuntimeNoPairedRemote => 'No connected devices yet.';

  @override
  String get settingsRuntimeConnectionInitiatedByOtherDevice =>
      'Connection initiated by the other device';

  @override
  String get settingsRuntimePairCode => 'Pairing code';

  @override
  String get settingsRuntimeStartPairing => 'Start connection';

  @override
  String get settingsRuntimeFinishPairing => 'Finish connection';

  @override
  String get settingsRuntimeBaseUrl => 'Device address';

  @override
  String get settingsRuntimeTcpAddressHint =>
      'host:port, for example 192.168.1.10:37195';

  @override
  String get settingsRuntimeTransportAuto => 'Auto (recommended)';

  @override
  String get settingsRuntimeTransportAutoHint =>
      'Enter host:port; the carrier (HTTP/WebSocket/TCP) is detected automatically';

  @override
  String settingsRuntimeConnectionFailed(String error) {
    return 'Device connection failed: $error';
  }

  @override
  String get settingsRuntimePairingRejected =>
      'A device connection was rejected';

  @override
  String get settingsRuntimePairedChecking => 'Checking';

  @override
  String get settingsRuntimePairedOnline => 'Online';

  @override
  String get settingsRuntimePairedOffline => 'Offline';

  @override
  String get settingsRuntimePairedInvalid => 'Pairing invalid';

  @override
  String get settingsRuntimePairedError => 'Status unavailable';

  @override
  String get settingsRuntimePairingRevokedTitle =>
      'Pairing revoked by the other device';

  @override
  String get settingsRuntimePairingRevokedMessage =>
      'The other device cancelled its pairing with this device. The local pairing record is no longer valid.';

  @override
  String get settingsRuntimePairingRevokedConfirm => 'Got it';

  @override
  String get settingsRuntimePairedRemovedFromSpace =>
      'Removed from device space';

  @override
  String get settingsRuntimeRemovedFromSpaceTitle =>
      'Removed from device space';

  @override
  String get settingsRuntimeRemovedFromSpaceMessage =>
      'The remote device removed this device from the space. Leave the current space and create a standalone device space now.';

  @override
  String get settingsRuntimeRemovedFromSpaceConfirm =>
      'Leave and create standalone space';

  @override
  String get settingsRuntimeJoinSpace => 'Join device space';

  @override
  String settingsRuntimeJoinSpaceTitle(String deviceName) {
    return 'Join $deviceName\'s device space?';
  }

  @override
  String get settingsRuntimeJoinSpaceDescription =>
      'The current device space will merge with the other one and use its name.';

  @override
  String get settingsRuntimePairingComplete => 'Device paired';

  @override
  String get settingsRuntimeDeviceInCurrentSpace =>
      'In the current device space';

  @override
  String get settingsRuntimeDiscoverSpaces => 'Discover device spaces';

  @override
  String get settingsRuntimeDiscoverSpacesDescription =>
      'Nearby devices are grouped by device space. Expand a device space to connect directly to one of its devices.';

  @override
  String get settingsRuntimeWebPairDescription =>
      'Enter another device\'s address and confirm the pairing code to connect this browser as an active pairing client.';

  @override
  String settingsRuntimeDiscoveredSpaceSummary(
    int memberCount,
    int nearbyCount,
  ) {
    return '$memberCount devices total · $nearbyCount nearby';
  }

  @override
  String get settingsRuntimeScan => 'Scan';

  @override
  String get settingsRuntimeScanning => 'Scanning…';

  @override
  String get settingsRuntimeEnterManually => 'Enter manually';

  @override
  String get settingsRuntimeConnect => 'Connect';

  @override
  String get settingsRuntimeEnableDiscovery =>
      'Allow nearby devices to discover this device space';

  @override
  String get settingsRuntimeEnableDiscoveryDescription =>
      'Devices on the same network can find this device space and choose this device for a direct connection.';

  @override
  String settingsRuntimeEnableDiscoveryFailed(String error) {
    return 'Could not enable device space discovery: $error';
  }

  @override
  String settingsRuntimeDisableDiscoveryFailed(String error) {
    return 'Could not disable device space discovery: $error';
  }

  @override
  String get settingsRuntimeUsingLocal => 'Using: this device';

  @override
  String settingsRuntimeUsingRemote(String device) {
    return 'Using: $device';
  }

  @override
  String get settingsRuntimeRemoteInUseDescription =>
      'Chats and tools run on this connected device.';

  @override
  String get settingsWebAccessService => 'Allow access';

  @override
  String get settingsWebAccessServiceDescription =>
      'When enabled, browsers can access this device with an address and token.';

  @override
  String get settingsWebAccessEnable => 'Allow external access';

  @override
  String get settingsWebAccessPortMode => 'Port mode';

  @override
  String get settingsWebAccessPortAutomatic => 'Automatic';

  @override
  String get settingsWebAccessPortFixed => 'Fixed';

  @override
  String get settingsWebAccessPortAutomaticDescription =>
      'The app chooses a port automatically. No manual setup is needed.';

  @override
  String get settingsWebAccessPortFixedDescription =>
      'Only the port in the listen address is used.';

  @override
  String get settingsWebAccessBindAddress => 'Listen address';

  @override
  String get settingsWebAccessToken => 'Access token';

  @override
  String get settingsWebAccessRotateToken => 'Change token';

  @override
  String get settingsWebAccessCopyToken => 'Copy token';

  @override
  String get settingsWebAccessAccessUrl => 'Access address';

  @override
  String get settingsWebAccessLocalUrl => 'This device';

  @override
  String get settingsWebAccessPairingUrl => 'Pairing address';

  @override
  String get settingsWebAccessPairingUrlLocalOnly => 'This device only';

  @override
  String get settingsWebAccessPairingUrlUnavailable => 'No LAN address found';

  @override
  String get settingsWebAccessCopyUrl => 'Copy URL';

  @override
  String get settingsWebAccessOpenUrl => 'Open address';

  @override
  String get settingsWebAccessRunning => 'On';

  @override
  String get settingsWebAccessStopped => 'Off';

  @override
  String get settingsWebAccessSaved => 'Access settings saved.';

  @override
  String get settingsWebAccessTokenCopied => 'Access token copied.';

  @override
  String get settingsWebAccessUrlCopied => 'Access URL copied.';

  @override
  String get settingsWebAccessPairedClients => 'Authorized devices';

  @override
  String get settingsWebAccessNoPairedClients => 'No device is authorized yet.';

  @override
  String get settingsWebAccessPairedDeleted => 'Authorized device deleted.';

  @override
  String get settingsWebAccessPairingRequest => 'Pairing request';

  @override
  String settingsWebAccessPairingRequestMessage(String code, String client) {
    return 'Pairing code: $code\nDevice: $client';
  }

  @override
  String get settingsWebAccessInvalidBindAddress =>
      'Bind address must be host:port.';

  @override
  String settingsWebAccessStartFailed(String error) {
    return 'Failed to enable access: $error';
  }

  @override
  String settingsWebAccessStopFailed(String error) {
    return 'Failed to turn off access: $error';
  }

  @override
  String get settingsAppearanceThemeSection => 'Theme';

  @override
  String get settingsAppearanceThemeMode => 'Current mode';

  @override
  String get settingsAppearanceThemeSystem => 'System';

  @override
  String get settingsAppearanceThemeLight => 'Light';

  @override
  String get settingsAppearanceThemeDark => 'Dark';

  @override
  String get settingsAppearanceInputSection => 'Input';

  @override
  String get settingsAppearanceInputStyle => 'Input style';

  @override
  String get settingsAppearanceInputStyleClassic => 'Classic';

  @override
  String get settingsAppearanceInputStyleAgent => 'Agent';

  @override
  String get settingsAppearanceInputFloating => 'Floating input';

  @override
  String get settingsAppearanceColorSection => 'Theme color';

  @override
  String get settingsAppearanceColorDescription =>
      'Choose a simple color preset. System bars and current app chrome follow the theme automatically.';

  @override
  String get settingsAppearanceColorDefault => 'Default';

  @override
  String get settingsAppearanceColorSky => 'Sky';

  @override
  String get settingsAppearanceColorMatcha => 'Matcha';

  @override
  String get settingsAppearanceColorEmber => 'Ember';

  @override
  String get settingsAppearanceColorRose => 'Rose';

  @override
  String get settingsAppearanceColorCustom => 'Custom colors';

  @override
  String get settingsAppearanceCustomColorsTitle => 'Custom theme colors';

  @override
  String get settingsAppearancePrimaryColor => 'Primary color';

  @override
  String get settingsAppearanceSecondaryColor => 'Secondary color';

  @override
  String get settingsAppearanceHexColorHint => '#RRGGBB';

  @override
  String get settingsAppearanceHexColorInvalid =>
      'Enter a color in #RRGGBB format';

  @override
  String get settingsAppearanceBackgroundSection => 'Background';

  @override
  String get settingsAppearanceBackgroundDescription =>
      'Choose a local image or video as the app background. App surfaces and system bars follow the theme automatically.';

  @override
  String get settingsAppearanceBackgroundImage => 'Background media';

  @override
  String get settingsAppearanceBackgroundNone => 'None selected';

  @override
  String get settingsAppearanceBackgroundChooseImage => 'Choose image';

  @override
  String get settingsAppearanceBackgroundChooseVideo => 'Choose video';

  @override
  String get settingsAppearanceBackgroundDisable => 'Disable background';

  @override
  String get settingsAppearanceBackgroundEnabled => 'Enable background';

  @override
  String get settingsAppearanceBackgroundOpacity => 'Background opacity';

  @override
  String get settingsAppearanceBackgroundBlur => 'Blur background';

  @override
  String get settingsAppearanceBackgroundBlurRadius => 'Blur strength';

  @override
  String get settingsAppearanceBackgroundVideoMuted => 'Mute video background';

  @override
  String get settingsAppearanceBackgroundVideoLoop => 'Loop video background';

  @override
  String get settingsAppearanceTextSection => 'Text';

  @override
  String get settingsAppearanceFontFamily => 'Font';

  @override
  String get settingsAppearanceFontDefault => 'Default';

  @override
  String get settingsAppearanceCustomFont => 'Custom font';

  @override
  String get settingsAppearanceFontCustom => 'Custom';

  @override
  String get settingsAppearanceChooseCustomFont => 'Choose custom font';

  @override
  String get settingsAppearanceClearCustomFont => 'Clear custom font';

  @override
  String get settingsAppearanceFontSerif => 'Serif';

  @override
  String get settingsAppearanceFontMonospace => 'Mono';

  @override
  String get settingsAppearanceNormalFontSection => 'Body font';

  @override
  String get settingsAppearanceFontsSection => 'Fonts';

  @override
  String get settingsAppearanceCodeFontSection => 'Code font';

  @override
  String get settingsAppearanceCodeFontDescription =>
      'Used by code blocks, inline code, diffs, file previews and the terminal';

  @override
  String get settingsAppearanceCodeFontBuiltin => 'Built-in mono';

  @override
  String get settingsAppearanceChatBodyFontSection => 'Chat text font';

  @override
  String get settingsAppearanceChatBodyFontFollow => 'Follows the body font';

  @override
  String get settingsAppearanceChatBodySplitSides =>
      'Set user and AI separately';

  @override
  String get settingsAppearanceChatBodyAdjust => 'Adjust';

  @override
  String get settingsAppearanceInterfaceScale => 'Interface scale';

  @override
  String get settingsAppearanceFontScale => 'Font size';

  @override
  String get settingsAppearanceAvatarSection => 'Avatars';

  @override
  String get settingsAppearanceUserAvatar => 'User avatar';

  @override
  String get settingsAppearanceAiAvatar => 'AI avatar';

  @override
  String get settingsAppearanceAvatarDefault => 'Default avatar';

  @override
  String get settingsAppearanceAvatarShape => 'Avatar shape';

  @override
  String get settingsAppearanceAvatarShapeCircle => 'Circle';

  @override
  String get settingsAppearanceAvatarShapeSquare => 'Square';

  @override
  String get settingsAppearanceChooseUserAvatar => 'Choose user avatar';

  @override
  String get settingsAppearanceChooseAiAvatar => 'Choose AI avatar';

  @override
  String get settingsAppearanceClearUserAvatar => 'Clear user avatar';

  @override
  String get settingsAppearanceClearAiAvatar => 'Clear AI avatar';

  @override
  String get settingsAppearanceChatDisplaySection => 'Chat display';

  @override
  String get settingsAppearanceUserMessageStyle => 'User message style';

  @override
  String get settingsAppearanceAiMessageStyle => 'AI message style';

  @override
  String get settingsAppearanceMessageStyleClean => 'Command';

  @override
  String get settingsAppearanceMessageStyleCard => 'Bubble';

  @override
  String get settingsAppearanceMessageColors => 'Message colors';

  @override
  String get settingsAppearanceMessageColorsTheme => 'Follow theme';

  @override
  String get settingsAppearanceMessageColorsSky => 'Clean blue';

  @override
  String get settingsAppearanceMessageColorsMatcha => 'Matcha';

  @override
  String get settingsAppearanceMessageColorsInk => 'Dark';

  @override
  String get settingsAppearanceMessageColorsCustom => 'Custom message colors';

  @override
  String get settingsAppearanceCustomMessageColorsTitle =>
      'Custom message colors';

  @override
  String get settingsAppearanceCursorUserBubbleColor => 'Command user bubble';

  @override
  String get settingsAppearanceUserBubbleColor => 'User bubble';

  @override
  String get settingsAppearanceAiBubbleColor => 'AI bubble';

  @override
  String get settingsAppearanceUserTextColor => 'User text';

  @override
  String get settingsAppearanceAiTextColor => 'AI text';

  @override
  String get settingsAppearanceMessageSurface => 'Global texture';

  @override
  String get settingsAppearanceMessageSurfaceNormal => 'Normal';

  @override
  String get settingsAppearanceSidebarBackground => 'Sidebar background';

  @override
  String get settingsAppearanceSidebarBackgroundDescription =>
      'Choose a separate color and image for the navigation sidebar. The chat background is set independently.';

  @override
  String get settingsAppearanceSidebarBackgroundColor => 'Sidebar color';

  @override
  String get settingsAppearanceSidebarBackgroundResetColor => 'Use theme color';

  @override
  String get settingsAppearanceSidebarBackgroundImage =>
      'Sidebar background image';

  @override
  String get settingsAppearanceSidebarBackgroundImageEnabled =>
      'Show sidebar image';

  @override
  String get settingsAppearanceMessageSurfaceCustom => 'Custom';

  @override
  String get settingsAppearanceSurfaceCustomTitle => 'Custom materials';

  @override
  String get settingsAppearanceSurfaceCustomDescription =>
      'Choose a material for each region. Save to apply; normal mode keeps these choices.';

  @override
  String get settingsAppearanceSurfaceLiquidGlass => 'Liquid glass';

  @override
  String get settingsAppearanceSurfaceFrosted => 'Frosted';

  @override
  String get settingsAppearanceSurfaceSidebar => 'Navigation sidebar';

  @override
  String get settingsAppearanceSurfaceSidebarButton =>
      'Sidebar buttons and conversations';

  @override
  String get settingsAppearanceSurfaceTopBar => 'Top bar';

  @override
  String get settingsAppearanceSurfaceInput => 'Chat input';

  @override
  String get settingsAppearanceSurfaceCursorUser =>
      'Cursor style · user messages';

  @override
  String get settingsAppearanceSurfaceBubbleUser =>
      'Bubble style · user messages';

  @override
  String get settingsAppearanceSurfaceBubbleAi => 'Bubble style · AI messages';

  @override
  String get settingsAppearanceSurfacePanel => 'Settings and workspace panels';

  @override
  String get settingsAppearanceSurfaceCard => 'Cards';

  @override
  String get settingsAppearanceSurfaceControl => 'Controls and toolbars';

  @override
  String get settingsAppearanceUserBubbleFont => 'User bubble font';

  @override
  String get settingsAppearanceAiBubbleFont => 'AI bubble font';

  @override
  String get settingsAppearanceAdjustUserBubbleFont =>
      'Adjust user bubble font';

  @override
  String get settingsAppearanceAdjustAiBubbleFont => 'Adjust AI bubble font';

  @override
  String get settingsAppearanceEnableBubbleFont =>
      'Enable bubble-specific font';

  @override
  String get settingsAppearanceUserBubbleImage => 'User bubble image';

  @override
  String get settingsAppearanceAiBubbleImage => 'AI bubble image';

  @override
  String get settingsAppearanceChooseUserBubbleImage => 'Choose user bubble';

  @override
  String get settingsAppearanceChooseAiBubbleImage => 'Choose AI bubble';

  @override
  String get settingsAppearanceClearUserBubbleImage => 'Clear user bubble';

  @override
  String get settingsAppearanceClearAiBubbleImage => 'Clear AI bubble';

  @override
  String get settingsAppearanceBubbleImageRenderMode => 'Bubble image mode';

  @override
  String get settingsAppearanceBubbleImageTiledNineSlice => 'Tiled 9-slice';

  @override
  String get settingsAppearanceBubbleImageNinePatch => 'Stretch 9-patch';

  @override
  String get settingsAppearanceBubbleImageAdjustUser =>
      'Adjust user bubble image';

  @override
  String get settingsAppearanceBubbleImageAdjustAi => 'Adjust AI bubble image';

  @override
  String get settingsAppearanceBubbleImagePreview => 'Live preview';

  @override
  String get settingsAppearanceBubbleImagePreviewText =>
      'This is a bubble preview message.\nCheck the corners, edges, and center at their rendered size.';

  @override
  String get settingsAppearanceBubbleImageSource => 'Original';

  @override
  String get settingsAppearanceBubbleImageSourceHint =>
      'Original · White: crop boundary. Blue: nine-slice grid. Pinch to zoom and drag to inspect.';

  @override
  String get settingsAppearanceBubbleImageFitSource => 'Fit original image';

  @override
  String get settingsAppearanceBubbleImageGrid => '9-slice';

  @override
  String get settingsAppearanceBubbleImageGridHint =>
      'Two horizontal and two vertical cuts form nine regions. Corners stay fixed; edges tile along one axis and the center tiles along both. Stretch mode stretches those regions instead. Boundaries are relative to the cropped image.';

  @override
  String settingsAppearanceBubbleImageImportFailed(String error) {
    return 'Bubble image was not applied: $error';
  }

  @override
  String get settingsAppearanceBubbleImageCrop => 'Crop';

  @override
  String get settingsAppearanceBubbleImageRepeat => 'Repeat region';

  @override
  String get settingsAppearanceBubbleImageScale => 'Image scale';

  @override
  String get settingsAppearanceBubbleImageCropLeft => 'Crop left';

  @override
  String get settingsAppearanceBubbleImageCropTop => 'Crop top';

  @override
  String get settingsAppearanceBubbleImageCropRight => 'Crop right';

  @override
  String get settingsAppearanceBubbleImageCropBottom => 'Crop bottom';

  @override
  String get settingsAppearanceBubbleImageRepeatStart => 'Repeat X start';

  @override
  String get settingsAppearanceBubbleImageRepeatEnd => 'Repeat X end';

  @override
  String get settingsAppearanceBubbleImageRepeatYStart => 'Repeat Y start';

  @override
  String get settingsAppearanceBubbleImageRepeatYEnd => 'Repeat Y end';

  @override
  String get settingsAppearanceMessageDensity => 'Message spacing';

  @override
  String get settingsAppearanceMessageDensityComfortable => 'Comfortable';

  @override
  String get settingsAppearanceMessageDensityCompact => 'Compact';

  @override
  String get settingsAppearanceChatHorizontalPadding =>
      'Chat content side padding';

  @override
  String get settingsAppearanceChatHorizontalPaddingEdge => 'Edge to edge';

  @override
  String get settingsAppearanceChatHorizontalPaddingDetail =>
      'Smaller values widen the transcript; bubble and composer insets are unaffected.';

  @override
  String get settingsAppearanceWideLayout => 'Use wider chat layout';

  @override
  String get settingsAppearanceRoundedMessages => 'Rounded message cards';

  @override
  String get settingsAppearanceShowAvatars => 'Show message avatars';

  @override
  String get settingsAppearanceMessageDisplaySection => 'Message display';

  @override
  String get settingsAppearanceShowThinkingProcess => 'Show thinking process';

  @override
  String get settingsAppearanceShowRoleName => 'Show custom responder names';

  @override
  String get settingsAppearanceShowUserName => 'Show user name';

  @override
  String get settingsAppearanceShowModelName => 'Show model name';

  @override
  String get settingsAppearanceShowModelProvider => 'Show model provider';

  @override
  String get settingsAppearanceShowMessageTokenStats => 'Show token stats';

  @override
  String get settingsAppearanceShowMessageTimingStats => 'Show timing stats';

  @override
  String get settingsAppearanceShowMessageTimestamp => 'Show message time';

  @override
  String get settingsAppearanceShowInputProcessingStatus =>
      'Show input processing status';

  @override
  String get settingsAppearanceResetTheme => 'Reset theme settings';

  @override
  String get settingsAppLanguageTitle => 'App language';

  @override
  String get settingsAppLanguageSystem => 'Follow system';

  @override
  String get settingsAppLanguageDescription =>
      'Changes apply immediately. No restart required.';

  @override
  String settingsAppLanguageSaveError(String error) {
    return 'Could not save app language: $error';
  }

  @override
  String get settingsAppearanceBubblesTab => 'Messages & Bubbles';

  @override
  String get settingsAppearanceInteractionTab => 'Interaction & Feed';

  @override
  String get settingsAppearanceBubbleStyleSection => 'Layout & Style';

  @override
  String get settingsAppearanceBubbleFontSection => 'Bubble Fonts';

  @override
  String get settingsAppearanceBubbleImageSection => 'Bubble Images';

  @override
  String get settingsAppearanceInteractionStatusSection => 'Process & Status';

  @override
  String get settingsAppearanceBackgroundEffectsSection => 'Visual Effects';

  @override
  String get settingsAppearanceBackgroundVideoSection => 'Video Playback';

  @override
  String get settingsAppearanceLivePreviewTitle => 'Live Preview';

  @override
  String get settingsAppearanceLivePreviewUserSample =>
      'Help me organize today\'s work plan.';

  @override
  String get settingsAppearanceLivePreviewAiSample =>
      'Sure! I\'ve organized your core task list and we\'re ready to start.';

  @override
  String get settingsAppearanceLivePreviewThinkingSample =>
      'Analyzing context and schedule priorities...';

  @override
  String get settingsDataLogsSection => 'Diagnostic logs';

  @override
  String get settingsDataLogsDescription =>
      'Export the selected Core and this client’s logs as one time-ordered .log file, marked [CORE] / [CLIENT]. Logs may contain sensitive data; review before sharing.';

  @override
  String get settingsDataExportLogs => 'Export diagnostic logs';

  @override
  String get settingsDataLogsExporting => 'Exporting logs…';

  @override
  String settingsDataLogsExportError(String error) {
    return 'Log export failed: $error';
  }

  @override
  String settingsDataLogsExportPartial(String path) {
    return 'Saved to $path. One log source could not be read; see the warnings in the file.';
  }

  @override
  String settingsDataOverviewLoadError(String error) {
    return 'The data overview could not be loaded: $error. You can still export diagnostic logs.';
  }

  @override
  String get settingsDataRuntimeSection => 'Data overview';

  @override
  String get settingsDataCoreVersion => 'Current version';

  @override
  String get settingsDataStorageSection => 'Storage location';

  @override
  String get settingsDataStorageDescription =>
      'Move runtime and workspace data into independently selected local folders.';

  @override
  String get settingsDataRuntimeRoot => 'Runtime root';

  @override
  String get settingsDataWorkspaceRoot => 'Workspace root';

  @override
  String get settingsDataChooseStorageRoots => 'Edit locations';

  @override
  String get settingsDataEditStorageRootsTitle => 'Edit storage locations';

  @override
  String get settingsDataStorageRootsRequired =>
      'Runtime root and workspace root are required.';

  @override
  String get storageDirectoryTermuxUnsupported =>
      'Termux\'s document provider is not supported for local storage paths. Choose a directory in shared storage (such as Download or Documents) instead of Termux\'s private directory.';

  @override
  String get storageDirectoryProviderUnsupported =>
      'The selected directory cannot be resolved to a supported local storage path. Choose a directory in shared storage (such as Download or Documents), or enter a local path that this app can access.';

  @override
  String storageDirectorySelectionFailed(String error) {
    return 'Could not select a directory: $error';
  }

  @override
  String get settingsDataStorageConfirmTitle => 'Change storage location';

  @override
  String get settingsDataStorageConfirmMessage =>
      'Runtime and workspace data will be copied into the selected directories, and the app will use them after restart.';

  @override
  String get settingsDataStorageConfirmAction => 'Change location';

  @override
  String get settingsDataStorageChanged =>
      'Storage location changed. Restart the app to use it.';

  @override
  String settingsDataStorageChangeError(String error) {
    return 'Storage location change failed: $error';
  }

  @override
  String get settingsDataInputTokens => 'Input';

  @override
  String get settingsDataOutputTokens => 'Output';

  @override
  String get settingsDataResetTokenStats => 'Reset statistics';

  @override
  String get settingsUsageReportResetConfirmation =>
      'This permanently deletes all saved model usage records. Your conversations are kept.';

  @override
  String get settingsDataDetailedStatsDescription =>
      'Statistics are calculated from dedicated model request records.';

  @override
  String get settingsDataDetailedStatsEmpty => 'No detailed usage records yet';

  @override
  String settingsDataDetailedStatsDateRange(String start, String end) {
    return '$start to $end';
  }

  @override
  String get settingsDataDetailedStatsSourceLabel => 'Model request records';

  @override
  String get settingsDataDetailedStatsHistoricalTotal => 'Historical total';

  @override
  String get settingsDataDetailedStatsRangeAll => 'All';

  @override
  String get settingsDataDetailedStatsRangeLast7Days => '7 days';

  @override
  String get settingsDataDetailedStatsRangeLast30Days => '30 days';

  @override
  String get settingsDataDetailedStatsRangeCustom => 'Custom';

  @override
  String get settingsDataDetailedStatsCustomRangePickerTitle =>
      'Select statistics date range';

  @override
  String get settingsDataDetailedStatsNoDataInRange => 'No data in this range';

  @override
  String get settingsDataDetailedStatsNoRankRows =>
      'No ranking data in this range';

  @override
  String get settingsDataDetailedStatsFunctionModels => 'Function models';

  @override
  String get settingsDataDetailedStatsFunctionModelPieTitle =>
      'Function model distribution';

  @override
  String get settingsDataDetailedStatsTopFunctionModelsTitle =>
      'Function model ranking';

  @override
  String get settingsDataDetailedStatsTopFunctionModelsSubtitle =>
      'Highest total token consumption by function model';

  @override
  String get settingsDataDetailedStatsSourceChat => 'Chat response';

  @override
  String get settingsDataDetailedStatsSourceToolResult =>
      'Tool-result response';

  @override
  String get settingsDataDetailedStatsSourceSummary => 'Summary generation';

  @override
  String get settingsDataDetailedStatsSourceTitleGeneration =>
      'Title generation';

  @override
  String get settingsDataDetailedStatsTotalRequests => 'Total requests';

  @override
  String get settingsDataDetailedStatsCachedInput => 'Cached input';

  @override
  String get settingsDataDetailedStatsActiveDays => 'Active days';

  @override
  String get settingsDataDetailedStatsChats => 'Conversations';

  @override
  String get settingsDataDetailedStatsProviders => 'Providers';

  @override
  String get settingsDataDetailedStatsModels => 'Models';

  @override
  String get settingsDataDetailedStatsUnknownTokenRecords =>
      'Records with unknown tokens';

  @override
  String get settingsDataDetailedStatsHeatmapTitle => 'Usage heatmap';

  @override
  String get settingsDataDetailedStatsHeatmapSubtitle =>
      'Daily token intensity across the selected range';

  @override
  String get settingsDataDetailedStatsHeatmapTapHint =>
      'Tap a cell to view details';

  @override
  String settingsDataDetailedStatsHeatmapDayDetail(
    String date,
    String tokens,
    String requests,
  ) {
    return '$date used $tokens tokens · $requests requests';
  }

  @override
  String get settingsDataDetailedStatsHeatmapLow => 'Less';

  @override
  String get settingsDataDetailedStatsHeatmapHigh => 'More';

  @override
  String get settingsDataDetailedStatsDailyUsageTitle => 'Daily usage trend';

  @override
  String get settingsDataDetailedStatsDailyUsageSubtitle =>
      'Request count by day';

  @override
  String get settingsDataDetailedStatsRequestsSeries => 'Requests';

  @override
  String get settingsDataDetailedStatsInputOutputTitle =>
      'Input / output consumption trend';

  @override
  String get settingsDataDetailedStatsInputOutputSubtitle =>
      'Daily token changes for input and output';

  @override
  String get settingsDataDetailedStatsProviderPieTitle =>
      'Provider distribution';

  @override
  String get settingsDataDetailedStatsModelPieTitle => 'Model distribution';

  @override
  String get settingsDataDetailedStatsChatPieTitle =>
      'Conversation distribution';

  @override
  String get settingsDataDetailedStatsTotalTokens => 'Total tokens';

  @override
  String get settingsDataDetailedStatsTopRequestsTitle =>
      'Single-request peaks';

  @override
  String get settingsDataDetailedStatsTopRequestsSubtitle =>
      'Highest token consumption from individual calls';

  @override
  String get settingsDataDetailedStatsTopChatsTitle => 'Top conversations';

  @override
  String get settingsDataDetailedStatsTopChatsSubtitle =>
      'Highest total token consumption by conversation';

  @override
  String get settingsDataDetailedStatsOther => 'Other';

  @override
  String settingsDataDetailedStatsInputOutputSummary(
    String input,
    String output,
    String chatTitle,
    String time,
  ) {
    return 'Input $input · Output $output · $chatTitle · $time';
  }

  @override
  String settingsDataDetailedStatsRequestModelSummary(
    int requests,
    int models,
  ) {
    return '$requests requests · $models models';
  }

  @override
  String settingsDataDetailedStatsRequestCountSummary(int requests) {
    return '$requests requests';
  }

  @override
  String get settingsDataDetailedStatsUnlabeledProvider => 'Unlabeled provider';

  @override
  String get settingsDataDetailedStatsUnlabeledModel => 'Unlabeled model';

  @override
  String get settingsDataDetailedStatsUntitledChat => 'Untitled conversation';

  @override
  String get settingsDataBackupSection => 'Backup & restore';

  @override
  String get settingsDataChatHistoriesBackup => 'Chat data';

  @override
  String get settingsDataChatHistoriesBackupDescription =>
      'Back up all chats and messages. Restore updates or creates chats by chat ID.';

  @override
  String get settingsDataModelConfigsBackup => 'Model settings';

  @override
  String get settingsDataModelConfigsBackupDescription =>
      'Back up all model settings, including model parameters and API key pools.';

  @override
  String settingsDataBackupCount(int count) {
    return '$count items';
  }

  @override
  String get settingsDataExportBackupJson => 'Export backup';

  @override
  String get settingsDataImportBackupJson => 'Restore data';

  @override
  String settingsDataBackupImportResult(
    int newCount,
    int updatedCount,
    int skippedCount,
  ) {
    return 'Restore complete: $newCount new, $updatedCount updated, $skippedCount skipped.';
  }

  @override
  String settingsDataBackupImportError(String error) {
    return 'Restore failed: $error';
  }

  @override
  String settingsDataBackupExportError(String error) {
    return 'Export failed: $error';
  }

  @override
  String get settingsDataSnapshotBackupTitle => 'Full snapshot';

  @override
  String get settingsDataExportRawSnapshot => 'Export full snapshot';

  @override
  String get settingsDataImportRawSnapshot => 'Restore a full snapshot';

  @override
  String get settingsDataExportRawSnapshotDescription =>
      'Package chats, plugin data, model settings, and local files as an .opsnapshot file.';

  @override
  String get settingsDataDatabaseBackup => 'Database backup';

  @override
  String get settingsDataDatabaseBackupDescription =>
      'Save a copy of the database automatically each day or manually at any time, keeping the 10 most recent backups. Attachments and workspace files are stored separately.';

  @override
  String get settingsDataBackupScheduled => 'Daily backup is on';

  @override
  String get settingsDataBackupUnavailable =>
      'Choose an accessible folder to turn on daily backups';

  @override
  String get settingsDataBackupNow => 'Back up now';

  @override
  String get settingsDataBackupSaved => 'Database backup saved.';

  @override
  String get settingsDataRecoverySection => 'Restore data';

  @override
  String get settingsDataRestoreDatabaseDescription =>
      'Choose a dated database backup. The restored data becomes the source of truth for sync with other devices.';

  @override
  String get settingsDataRestoreArchiveDescription =>
      'Replace current runtime data with an Operit2 full snapshot and restart the app.';

  @override
  String get settingsDataImportSection => 'Import data';

  @override
  String get settingsDataImportOperit1Description =>
      'Preview an Operit1 snapshot before migrating chats, model settings, and files.';

  @override
  String get settingsDataImportChatJson => 'Import chat JSON';

  @override
  String get settingsDataImportChatJsonDescription =>
      'Add chats and update existing chats with matching IDs.';

  @override
  String get settingsDataImportModelJson => 'Import model settings JSON';

  @override
  String get settingsDataImportModelJsonDescription =>
      'Add model provider settings and update existing providers with matching IDs.';

  @override
  String get settingsDataImportAction => 'Import';

  @override
  String get settingsDataReadingSnapshot => 'Reading snapshot';

  @override
  String get settingsDataPreparingPreview => 'Preparing preview';

  @override
  String settingsDataOperit1ImportResult(int chatCount, int messageCount) {
    return 'Imported $chatCount chats and $messageCount messages.';
  }

  @override
  String get settingsDataExportSection => 'Export files';

  @override
  String get settingsDataExportChatJson => 'Export chat JSON';

  @override
  String get settingsDataExportModelJson => 'Export model settings JSON';

  @override
  String settingsDataSnapshotBytes(int bytes) {
    return 'Snapshot size: $bytes bytes';
  }

  @override
  String get settingsDataSnapshotImported => 'Snapshot restored.';

  @override
  String settingsDataSnapshotExportError(String error) {
    return 'Snapshot export failed: $error';
  }

  @override
  String settingsDataSnapshotImportError(String error) {
    return 'Snapshot restore failed: $error';
  }

  @override
  String get settingsDataSnapshotRestoreConfirmTitle => 'Restore full snapshot';

  @override
  String settingsDataSnapshotRestoreConfirmMessage(
    int formatVersion,
    int fileCount,
    String createdAt,
    int bytes,
  ) {
    return 'Restoring will replace the current runtime data.\nFormat version: $formatVersion\nFiles: $fileCount\nCreated: $createdAt\nSnapshot size: $bytes bytes';
  }

  @override
  String get settingsDataSnapshotRestoreConfirmAction => 'Restore';

  @override
  String get settingsDataImportOperit1Snapshot => 'Import from Operit1';

  @override
  String get settingsDataOperit1SnapshotImported =>
      'Operit1 snapshot imported.';

  @override
  String settingsDataOperit1SnapshotImportError(String error) {
    return 'Operit1 snapshot import failed: $error';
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
    return 'Import this Operit1 snapshot into the current Runtime.\nFile: $fileName\nFormat version: $formatVersion\nChat model: $chatModelId\nChats: $chatCount; messages: $messageCount\nResource files: $fileCount\nSnapshot size: $byteCount bytes';
  }

  @override
  String get settingsDataOperit1SnapshotImportAction => 'Import';

  @override
  String get settingsDataAdvancedBackupOptions => 'Advanced options';

  @override
  String get settingsDataAdvancedBackupOptionsDescription =>
      'Single-item JSON export and restore';

  @override
  String get settingsRuntimeNetworkControl => 'Network control';

  @override
  String get settingsRuntimeNetworkControlDescription =>
      'Manage device identities and permissions, and review activity';

  @override
  String get settingsRuntimeIdentitiesAndPermissions =>
      'Identities & permissions';

  @override
  String get settingsRuntimeControlInitialize => 'Initialize control';

  @override
  String get settingsRuntimeControlRoles => 'Roles';

  @override
  String get settingsRuntimeControlIdentities => 'Identities';

  @override
  String get settingsRuntimeControlAuditAccepted => 'Applied';

  @override
  String get settingsRuntimeControlAuditRejected => 'Rejected';

  @override
  String get settingsRuntimeControlAuditIssuer => 'Requested by';

  @override
  String get settingsRuntimeControlAuditDetails => 'Technical details';

  @override
  String get settingsRuntimeControlAuditBootstrap =>
      'Initialize space permissions';

  @override
  String get settingsRuntimeControlAuditAdmit => 'Admit device';

  @override
  String get settingsRuntimeControlAuditMerge => 'Merge device spaces';

  @override
  String get settingsRuntimeControlAuditPolicy => 'Update permission policy';

  @override
  String get settingsRuntimeControlAudit => 'Activity';

  @override
  String get settingsRuntimeControlAddRole => 'New identity';

  @override
  String get settingsRuntimeControlGrantRole => 'Grant role';

  @override
  String get settingsRuntimeControlAddIdentity => 'Add identity';

  @override
  String get settingsRuntimeControlBindDevice => 'Bind device';

  @override
  String get settingsRuntimeControlRoleName => 'Identity name';

  @override
  String get settingsRuntimeControlCapabilities =>
      'Actions this identity can perform';

  @override
  String get settingsRuntimeControlManagedDevices =>
      'Devices this role can manage (empty = all)';

  @override
  String get settingsRuntimeControlIdentityName => 'Identity name';

  @override
  String get settingsRuntimeControlDeviceId => 'Device ID';

  @override
  String get settingsRuntimeControlNoAudit =>
      'No activity yet. Identity and device changes will appear here.';

  @override
  String settingsRuntimeControlAuditCount(int count) {
    return '$count records';
  }

  @override
  String get settingsRuntimeControlNoBindings => 'No device bindings';

  @override
  String get settingsRuntimeControlGranted => 'Granted';

  @override
  String get settingsRuntimeControlRevoked => 'Revoked';

  @override
  String get settingsRuntimeControlRemoveDevice => 'Remove device';

  @override
  String get settingsRuntimeControlDisconnectDevice => 'Isolate device';

  @override
  String get settingsRuntimeControlRemoved => 'Removed';

  @override
  String get settingsRuntimeControlDisconnected => 'Isolated';

  @override
  String get settingsRuntimeControlAdmitDevice => 'Lift isolation';

  @override
  String get settingsRuntimeControlAllDevices => 'All devices';

  @override
  String get settingsRuntimeControlManages => 'Manages';

  @override
  String get settingsRuntimeControlLocalIdentity => 'This device';

  @override
  String get settingsRuntimeControlCurrentIdentity => 'Current identity';

  @override
  String get settingsRuntimeControlCurrentCapabilities => 'Permissions';

  @override
  String get settingsRuntimeControlManageIdentities => 'Manage identities';

  @override
  String get settingsRuntimeControlAssignIdentity => 'Set device identity';

  @override
  String get settingsRuntimeControlClearIdentity => 'Reset to default identity';

  @override
  String get settingsRuntimeControlDeviceAdmitted =>
      'Isolation lifted; waiting for the device to reconnect';

  @override
  String get settingsRuntimeControlIdentityResetDone =>
      'Identity reset to the default user';

  @override
  String get settingsRuntimeControlIdentityDefinitions =>
      'Identity permissions';

  @override
  String settingsRuntimeControlIdentityCount(int count) {
    return '$count identities';
  }

  @override
  String get settingsRuntimeControlIdentityAssignment => 'Identity assignment';

  @override
  String get settingsRuntimeControlNoIdentity => 'No identity assigned';

  @override
  String get settingsRuntimeControlOnline => 'Online';

  @override
  String get settingsRuntimeControlOffline => 'Offline';

  @override
  String get settingsRuntimeControlCapabilityAll => 'Everything';

  @override
  String get settingsRuntimeControlCapabilityAuditRead => 'View audit history';

  @override
  String get settingsRuntimeControlCapabilityNetworkRelay =>
      'Relay network traffic';

  @override
  String get settingsRuntimeControlCapabilityStorageProvide =>
      'Store shared data replicas';

  @override
  String get settingsRuntimeControlCapabilityRuntimeExecute =>
      'Host Core execution';

  @override
  String get settingsRuntimeControlCapabilityViewDevices =>
      'View devices and current identities';

  @override
  String get settingsRuntimeControlCapabilityApproval =>
      'Approve authorizations';

  @override
  String chatRoutePermissionDenied(Object targetNodeId, Object capability) {
    return 'Permission denied: target device $targetNodeId lacks the $capability capability.';
  }

  @override
  String get settingsRuntimeControlRoleAdministrator => 'Administrator';

  @override
  String get settingsRuntimeControlRoleRelay => 'Relay node';

  @override
  String get settingsRuntimeControlRoleEdge => 'Edge node';

  @override
  String get settingsRuntimeControlRoleUser => 'User';

  @override
  String get pluginLoadingTitle => 'Loading';

  @override
  String get pluginLoadingSkip => 'Skip';

  @override
  String get pluginLoadingCollapse => 'Collapse';

  @override
  String pluginLoadingStatus(int started, int total) {
    return 'Started: $started / $total';
  }

  @override
  String pluginLoadingCurrentTask(String task) {
    return 'Loading $task';
  }

  @override
  String get pluginLoadingSuccess => 'Loaded';

  @override
  String get pluginLoadingFailed => 'Failed';

  @override
  String get pluginLoadingWaiting => 'Waiting';

  @override
  String get pluginLoadingKindPackage => 'Package';

  @override
  String get pluginLoadingKindPlugin => 'Plugin';

  @override
  String get pluginLoadingKindMcp => 'MCP';

  @override
  String get pluginLoadingCompleteSuccess => 'All packages and plugins loaded';

  @override
  String get pluginLoadingCompleteWithFailures =>
      'Some packages or plugins failed to load';

  @override
  String get pluginLoadingNoLogs => 'No logs';

  @override
  String get chatRouteLocal => 'Local';

  @override
  String chatRouteRemote(String platform) {
    return 'Remote $platform';
  }

  @override
  String chatRouteRemoteOffline(String platform) {
    return 'Remote $platform offline';
  }

  @override
  String get chatRouteLoading => 'Loading execution device';

  @override
  String get chatRouteUnknown => 'Execution device status unknown';

  @override
  String get chatRouteClaimHostPrompt =>
      'The device host for this chat was not found. Switch it to this device?';

  @override
  String get chatRouteClaimHostYes => 'Yes';

  @override
  String get chatRouteClaimHostNo => 'No';

  @override
  String edgePairingCodeTitle(String deviceName) {
    return 'Enter the pairing code for $deviceName';
  }

  @override
  String get edgePairingCodeHint =>
      'Read the six-digit code shown by the device.';

  @override
  String get chatMessageResponse => 'Response';

  @override
  String get chatMessagePrompt => 'Prompt';

  @override
  String chatMessagePromptBy(String sender) {
    return 'Prompt by $sender';
  }

  @override
  String chatMessageTokensTooltip(String input, String output) {
    return 'Tokens: ↑$input · ↓$output';
  }

  @override
  String chatMessageTokensCachedTooltip(
    String input,
    String cached,
    String output,
  ) {
    return 'Tokens: ↑$input (cached: $cached) · ↓$output';
  }

  @override
  String chatMessageTimingTooltip(String wait, String output) {
    return 'Timing: $wait wait · $output output';
  }

  @override
  String chatMessageTimeTooltip(String time) {
    return 'Time: $time';
  }

  @override
  String get chatMessageInfoDialogTitle => 'Message Details';

  @override
  String get chatMessageDeleteConfirmTitle => 'Confirm delete';

  @override
  String get chatMessageDeleteConfirmMessage => 'Delete this message?';

  @override
  String chatMessageSender(String sender) {
    return 'Sender: $sender';
  }

  @override
  String chatMessageTimestamp(String timestamp) {
    return 'Timestamp: $timestamp';
  }

  @override
  String chatMessageRole(String roleName) {
    return 'Responder: $roleName';
  }

  @override
  String chatMessageModel(String modelName) {
    return 'Model: $modelName';
  }

  @override
  String chatMessageProvider(String provider) {
    return 'Provider: $provider';
  }

  @override
  String chatMessageTokensInput(String count) {
    return 'Input tokens: $count';
  }

  @override
  String chatMessageTokensCached(String count) {
    return 'Cached input tokens: $count';
  }

  @override
  String chatMessageTokensOutput(String count) {
    return 'Output tokens: $count';
  }

  @override
  String chatMessageWaitDuration(String duration) {
    return 'Wait duration: $duration';
  }

  @override
  String chatMessageOutputDuration(String duration) {
    return 'Output duration: $duration';
  }

  @override
  String chatMessageTokenSpeed(String speed) {
    return 'Token speed: $speed';
  }

  @override
  String chatMessageCacheShort(String count) {
    return 'cache $count';
  }

  @override
  String chatMessageCacheHitRate(String rate) {
    return 'Cache hit rate: $rate';
  }

  @override
  String get settingsPeerPortModeHelp =>
      'By default, the system assigns an available port and LAN discovery advertises it. Fixed mode uses the entered listen address and port and reports an error if the port is busy.';

  @override
  String get settingsPeerPortMode => 'Port allocation';

  @override
  String get settingsPeerPortModeFixed => 'Fixed listen address and port';

  @override
  String get settingsPeerPortModeAutomatic => 'Automatic port';

  @override
  String get settingsPeerNetworkDiscoveryHelp =>
      'For discovery across routed networks, configure a shared directory and group key. To host the directory, leave the address empty and set a group key.';

  @override
  String get settingsPeerDiscoveryDirectory => 'Discovery directory (optional)';

  @override
  String get settingsPeerDiscoveryGroup => 'Discovery group key';

  @override
  String get settingsPeerDiscoveryGenerateKey => 'Generate new group key';

  @override
  String get settingsPeerDiscoveryCopyKey => 'Copy group key';

  @override
  String get settingsPeerDiscoveryPort => 'Directory listener port';

  @override
  String get settingsPeerDiscoveryPortHelp =>
      'Only used on the directory host. Other devices use the port in the directory URL.';

  @override
  String get settingsPeerNetworkDiscoveryInvalid =>
      'Check the discovery settings: use an HTTP(S) origin without a path, a shared key of 16–128 bytes, and a nonzero port when hosting the directory.';

  @override
  String get settingsPeerAdvanced => 'Advanced options';

  @override
  String get settingsPeerDiscoveryUnavailable =>
      'This Host cannot advertise listeners on the local network. Direct connections remain available for supported transports.';

  @override
  String settingsPeerTransportUnavailable(String transport) {
    return '$transport listening is not supported by this Host.';
  }

  @override
  String get settingsPeerTransportHelp =>
      'Listener transports (multiple selections). HTTP, WebSocket and TCP share one listening port and can be combined freely. Bluetooth requires platform support. Clear all selections and disable discovery to stop listening. Changing settings interrupts existing connections. Disabling discovery alone does not stop direct connections.';

  @override
  String get settingsPeerBindAddress => 'Listen IP address';

  @override
  String get settingsPeerBindAddressHelp =>
      'Example: 0.0.0.0 for LAN access; IPv6 addresses are also supported.';

  @override
  String get settingsPeerBindPort => 'Listen port';

  @override
  String get settingsPeerBindPortHelp =>
      'The port used by fixed listener mode.';

  @override
  String get settingsPeerBindPortAutomaticHelp =>
      'The system assigns an available port. The actual port appears after startup.';

  @override
  String get settingsPeerDiscoveryNeedsTransport =>
      'Select at least one transport before enabling discovery.';

  @override
  String get settingsPeerAddressRequired => 'Enter a listen IP address.';

  @override
  String get settingsPeerPortRequired => 'Enter a port from 1 to 65535.';

  @override
  String get settingsPeerApplied => 'Listener settings applied.';

  @override
  String settingsPeerRestoreFailed(String error) {
    return 'Failed to restore previous listeners: $error';
  }

  @override
  String get settingsPeerCodeInstructions =>
      'Enter this code on the other device to finish pairing. It expires in five minutes. Do not share it with strangers.';

  @override
  String get settingsPeerSixDigitCode =>
      'Enter the six-digit pairing code shown on the receiving device.';

  @override
  String get spaceJoinRequests => 'Space join requests';

  @override
  String spaceJoinReviewer(String name) {
    return 'Reviewer: $name';
  }

  @override
  String get spaceJoinWaitingReviewer =>
      'Waiting for an authorized reviewer to come online';

  @override
  String get spaceJoinPending => 'Waiting for approval';

  @override
  String get spaceJoinApproving => 'Decision is being processed';

  @override
  String get spaceJoinApproved => 'Approved · completing join';

  @override
  String get spaceJoinJoined => 'Joined';

  @override
  String get spaceJoinRejected => 'Rejected';

  @override
  String get spaceJoinCancelled => 'Cancelled';

  @override
  String get spaceJoinExpired => 'Expired';

  @override
  String get spaceJoinSubmit => 'Submit request';

  @override
  String get spaceJoinApprovalTitle => 'Space join request';

  @override
  String spaceJoinApprovalDescription(String name, String space) {
    return '$name wants to join “$space”. No Space data is shared before approval.';
  }

  @override
  String get spaceJoinApprove => 'Approve';

  @override
  String get spaceJoinReject => 'Reject';

  @override
  String get spaceJoinRetry => 'Submit again';

  @override
  String get spaceJoinKeepWaiting => 'Keep waiting in background';

  @override
  String get spaceJoinCancel => 'Cancel request';

  @override
  String get spaceJoinCancelFailed =>
      'Could not confirm cancellation. Check the connection or try again later.';

  @override
  String get spaceJoinRefreshingFailed =>
      'Cannot reach the device right now. The request is saved and will retry.';

  @override
  String get spaceJoinAssignmentChanged =>
      'This request has been transferred or already processed.';

  @override
  String get spaceJoinProgressTitle => 'Space join request';

  @override
  String get spaceJoinSending => 'Submitting request…';

  @override
  String get spaceJoinSubmitFailed =>
      'Could not submit the request. Check the connection and try again.';

  @override
  String get spaceJoinNoDataYet =>
      'Your current Space remains unchanged until approval. You can close this window and keep waiting in the background.';

  @override
  String get deviceSpaceAddDevice => 'Add device';

  @override
  String get deviceSpaceDevices => 'Devices';

  @override
  String get deviceSpaceMemberNotPaired => 'Space member · not paired';

  @override
  String get deviceSpaceMemberPaired => 'Space member · paired';

  @override
  String get deviceSpaceNotPaired => 'Not paired';

  @override
  String get deviceSpaceMember => 'Space member';

  @override
  String get deviceSpaceNonMember => 'Outside this Space';

  @override
  String get deviceSpaceReachable => 'Reachable';

  @override
  String get deviceSpaceUnreachable => 'Currently unreachable';

  @override
  String get deviceSpacePairedOnly => 'Paired';

  @override
  String get deviceSpaceDirectLink => 'One-hop link';

  @override
  String deviceSpaceRelayHops(int hops) {
    return '$hops hops';
  }

  @override
  String get deviceSpaceRelayPath => 'Path';

  @override
  String get deviceSpaceLocalDevice => 'This device';

  @override
  String get deviceSpaceManageDevice => 'Manage device';

  @override
  String get deviceSpaceConnectDirect => 'Pair with this device';

  @override
  String get deviceSpaceConnectDirectHint =>
      'This device is already a Space member. Pairing establishes trust with this device without joining the Space again. Unpaired members can still communicate through automatic connections or other members. Enter the six-digit code shown on the other device to pair.';

  @override
  String get deviceSpaceUpdateEndpoint => 'Update pairing address';

  @override
  String get deviceSpaceUpdateEndpointLabel => 'Pairing address';

  @override
  String get deviceSpaceUpdateEndpointHint =>
      'e.g. ws://host:port/link or host:port — use the peer\'s current listen port';

  @override
  String get deviceSpaceUpdateEndpointSaved => 'Pairing address updated';

  @override
  String deviceSpaceDirectLinkEstablished(String device) {
    return 'Paired with this device: $device';
  }

  @override
  String get deviceSpaceUnpair => 'Unpair device';

  @override
  String get deviceSpaceMore => 'More device actions';

  @override
  String get deviceSpaceConnectionSettings => 'Connection settings';

  @override
  String get deviceSpaceViewRequest => 'View request';

  @override
  String get devicePickerNearby => 'Nearby devices';

  @override
  String devicePickerDiscoveryFailed(String error) {
    return 'Nearby device discovery failed: $error';
  }

  @override
  String get devicePickerEmpty => 'No connectable devices found';

  @override
  String get devicePickerHint =>
      'Select a device on your LAN or relay, then enter the pairing code shown on that device.';

  @override
  String get devicePickerManual => 'Connect using an address';

  @override
  String get deviceSpaceMyRequests => 'My requests';

  @override
  String get deviceSpaceMyReviews => 'Awaiting my review';

  @override
  String get deviceSpaceNoRequests => 'No requests';

  @override
  String get workspaceUndo => 'Undo';

  @override
  String get workspaceRedo => 'Redo';

  @override
  String workspaceInsertSymbol(String symbol) {
    return 'Insert $symbol';
  }

  @override
  String get settingsAppearanceThemeConfig => 'Theme configuration';

  @override
  String get settingsAppearanceThemeConfigCustom => 'Unbound appearance';

  @override
  String get settingsAppearanceThemeConfigCreate => 'New theme configuration';

  @override
  String get settingsAppearanceThemeConfigRename =>
      'Rename theme configuration';

  @override
  String get settingsAppearanceThemeConfigDelete =>
      'Delete an inactive theme configuration';

  @override
  String get settingsAppearanceThemeConfigName => 'Theme name';

  @override
  String get settingsAppearanceThemeConfigNameRequired => 'Enter a theme name';

  @override
  String get settingsAppearanceThemeConfigCustomHint =>
      'Create a theme to save your appearance. Tap a card to switch; choose Edit to customize.';

  @override
  String get settingsAppearanceThemeConfigEditingHint =>
      'Tap a card to switch themes. Mode shortcuts change only the current theme. Edits save automatically.';

  @override
  String settingsAppearanceThemeConfigFailed(String detail) {
    return 'Theme operation failed: $detail';
  }

  @override
  String get settingsRuntimeControlEditRole => 'Edit role';

  @override
  String get settingsRuntimeControlDeleteRole => 'Delete role';

  @override
  String settingsRuntimeControlDeleteRoleTitle(String roleName) {
    return 'Delete role $roleName?';
  }

  @override
  String get settingsRuntimeControlDeleteRoleMessage =>
      'Devices holding this role fall back to the default user identity.';

  @override
  String get settingsAppearanceThemeConfigSource => 'Create from';

  @override
  String get settingsAppearanceThemeConfigFromDefaults => 'Default appearance';

  @override
  String get settingsAppearanceThemeConfigFromCurrent => 'Current appearance';

  @override
  String settingsAppearanceThemeConfigInherit(String name) {
    return 'Inherit: $name';
  }

  @override
  String settingsAppearanceThemeConfigFromTemplate(String name) {
    return 'Template: $name';
  }

  @override
  String get settingsAppearanceThemeConfigDefaultsHint =>
      'Start with the app defaults';

  @override
  String get settingsAppearanceThemeConfigCurrentHint =>
      'Copy your current appearance';

  @override
  String get settingsAppearanceThemeConfigSavedSources =>
      'Inherit a saved configuration';

  @override
  String get settingsAppearanceThemeConfigPluginSources =>
      'Use a plugin template';

  @override
  String get settingsAppearanceThemeConfigSourceHint =>
      'Templates come from installed plugins. New configurations can be edited independently and use existing appearance sync.';

  @override
  String get settingsAppearanceLoadFailed => 'Unable to load appearance';

  @override
  String get settingsAppearanceRepairHint =>
      'Your saved appearance has not been replaced. Retry after repairing its resources, or reset appearance explicitly. Reset keeps your avatar and saved configurations and selects custom appearance.';

  @override
  String settingsAppearanceAssetBackgroundFailed(String reference) {
    return 'The background image could not be loaded. Using the default background ($reference).';
  }

  @override
  String settingsAppearanceAssetVideoFailed(String reference) {
    return 'The background video could not be played. Using the default background ($reference).';
  }

  @override
  String settingsAppearanceAssetBubbleFailed(String reference) {
    return 'The bubble image could not be loaded. Using the default bubble color ($reference).';
  }

  @override
  String settingsAppearanceAssetPreviousRetained(String reference) {
    return 'This theme resource could not be loaded. Keeping the previous image or media ($reference); your other theme settings still apply.';
  }

  @override
  String get settingsAppearanceAssetRetry => 'Retry';

  @override
  String get settingsAppearanceAssetReimportHint =>
      'If retrying does not help, choose and import a readable image or playable video again.';

  @override
  String settingsAppearanceAssetImportFailed(String reason) {
    return 'The background resource was not applied: $reason. Please choose a readable image or playable video.';
  }

  @override
  String get settingsAppearanceRetry => 'Retry';

  @override
  String get settingsAppearanceResetAfterError => 'Reset appearance';

  @override
  String get backgroundWorkIdle => 'No work is running';

  @override
  String get backgroundWorkRunningCount => 'work items running';

  @override
  String get backgroundWorkWaiting => 'Waiting for your confirmation';

  @override
  String get backgroundWorkWaitingCount => 'awaiting confirmation';

  @override
  String get backgroundWorkCompleted => 'Completed';

  @override
  String get backgroundWorkFailed => 'Failed — open to view details';

  @override
  String get backgroundWorkCancelled => 'Stopped';

  @override
  String get backgroundWorkProcessing => 'Preparing';

  @override
  String get backgroundWorkConnecting => 'Connecting';

  @override
  String get backgroundWorkReceiving => 'Writing a response';

  @override
  String get backgroundWorkTool => 'Running a tool';

  @override
  String get backgroundWorkToolResult => 'Processing tool results';

  @override
  String get backgroundWorkSummarizing => 'Organizing context';

  @override
  String get backgroundWorkPlan => 'Executing a plan';

  @override
  String get backgroundWorkOpen => 'View conversation';

  @override
  String get backgroundWorkReview => 'Review';

  @override
  String get backgroundWorkStop => 'Stop';

  @override
  String get localModelsDeviceOnly => 'Stored on this device';

  @override
  String get localModelsDeviceOnlyDescription =>
      'Weights, download progress and installation records stay on this device and are excluded from Space sync. Chats can route inference to the device with the model.';

  @override
  String get localModelsRunChat => 'Run and configure';

  @override
  String get localModelsUseForChat => 'Use for chat';

  @override
  String get localModelsChatActivated => 'Selected as the chat model';

  @override
  String get localModelsPrompt => 'Enter a prompt';

  @override
  String get localModelsGenerate => 'Generate';

  @override
  String get localModelsGenerating => 'Generating…';

  @override
  String get localModelsThreads => 'CPU threads';

  @override
  String get localModelsContextSize => 'Context size (tokens)';

  @override
  String get localModelsBatchSize => 'Batch size';

  @override
  String get localModelsUnload => 'Unload model';

  @override
  String get localModelsCpuBackend => 'On-device CPU inference';

  @override
  String get localModelsLlmDescription =>
      'Download a GGUF model for llama.cpp or an MNN model bundle. After installation, try it here or select it for chat.';

  @override
  String get localModelsInvalidSettings =>
      'Check the thread count, context size and batch size.';

  @override
  String get localModelsFilterAll => 'All models';

  @override
  String get localModelsFilterInstalled => 'Installed only';

  @override
  String get localModelsSearchCatalog => 'Search models, tags or engines';

  @override
  String get deviceSpaceSyncPeer => 'a space device';

  @override
  String deviceSpaceSyncActive(String device) {
    return 'Syncing with $device';
  }

  @override
  String deviceSpaceSyncCompleted(String device) {
    return 'Synced with $device';
  }

  @override
  String get deviceSpaceSyncOtherLinks => 'Other devices’ sync';

  @override
  String get deviceSpaceSyncFailed => 'Sync failed';

  @override
  String get deviceSpaceSyncRawError => 'Show original error';

  @override
  String get deviceSpaceSyncChecking => 'Checking for changes';

  @override
  String get deviceSpaceSyncRecords => 'Exchanging records';

  @override
  String deviceSpaceSyncRecordProgress(int completed, int total, int percent) {
    return '$completed / $total records · $percent%';
  }

  @override
  String deviceSpaceSyncPendingCount(int count) {
    return '$count records pending application';
  }

  @override
  String deviceSpaceSyncCounting(int count) {
    return 'Counting total · $count records processed';
  }

  @override
  String get deviceSpaceSyncFiles => 'Transferring and verifying files';

  @override
  String get deviceSpaceSyncRetrying =>
      'Sync interrupted. Retrying automatically.';

  @override
  String get deviceSpaceSyncPending => 'Some data is still pending.';

  @override
  String deviceSpaceSyncCurrentFile(String done, String total) {
    return 'Current file: $done / $total';
  }

  @override
  String deviceSpaceSyncTransferred(int count, String bytes) {
    return '$count records exchanged · $bytes transferred';
  }

  @override
  String get deviceSpaceSyncBackground =>
      'You can keep using the app while syncing continues.';

  @override
  String get chatFileDownloadTitle => 'Download chat files';

  @override
  String get chatFileDownloadSubtitle => 'Choose what to keep on this device';

  @override
  String get chatFileDownloadConfirm => 'Download and sync';

  @override
  String get chatFileDownloadLater => 'Not now';

  @override
  String get chatFileDownloadEstimate => 'Estimated download';

  @override
  String chatFileDownloadCount(int count) {
    return '$count files · Attachments and synced outputs';
  }

  @override
  String get chatFileDownloadAutoTitle => 'Future changes sync automatically';

  @override
  String get chatFileDownloadAutoBody =>
      'Chats sharing a workspace use one local copy.';

  @override
  String get chatFileDownloadMountTitle =>
      'Mounted projects stay on their source device';

  @override
  String get chatFileDownloadMountBody =>
      'External project folders, dependencies and build outputs are not copied with the chat.';

  @override
  String get chatFileDownloadEstimateHint =>
      'Based on the file metadata received so far; actual size may change. You can read the chat now and reopen it to download later.';

  @override
  String get workspaceUnboundProjectHint =>
      'Create documents, images and small scripts right away. For project development, create or select a workspace, then mount a local project folder.';

  @override
  String get workspaceMountStorageHint =>
      'Synced storage is for documents, images and small scripts. Keep projects, dependencies and build outputs in external mounts on their source device.';

  @override
  String peerProtocolVersion(int version) {
    return 'Protocol v$version';
  }

  @override
  String get deviceSpaceVersionIncompatible =>
      'Version incompatible · Connection unavailable';

  @override
  String get peerUnreachable =>
      'Cannot reach the other device. Check that it is online, its address is correct, and the network and relay are available.';

  @override
  String get peerDisconnected =>
      'The connection to the other device was interrupted. Reconnect and try again.';

  @override
  String get peerAuthorizationRequired =>
      'Connection authorization is missing. Complete pairing and confirm both devices belong to the same space.';

  @override
  String get peerAccessRevoked =>
      'Connection access was revoked or disabled by space policy. Ask a space administrator to restore access.';

  @override
  String get peerPermissionDenied =>
      'Your identity does not have permission for this operation. Ask a space administrator to check the device identity and required permissions.';

  @override
  String get peerPairingChanged =>
      'Pairing changed while connecting. Refresh the device list and pair again.';

  @override
  String get peerAlreadyPaired =>
      'This device is already paired. Connect from the device list.';

  @override
  String get peerPairingExpired =>
      'This pairing expired or was cancelled. Start pairing again and use the new confirmation code.';

  @override
  String get peerPairingCodeInvalid =>
      'Enter the current six-digit confirmation code shown on the other device.';

  @override
  String get peerPairingRateLimited =>
      'Too many pairing attempts. Wait, then start pairing again with a new confirmation code.';

  @override
  String get peerPairingVerificationFailed =>
      'Pairing verification failed. Check the current confirmation code on the other device, or start pairing again.';

  @override
  String get peerInvalidConnectionCode =>
      'The connection code is invalid or incomplete. Obtain a new complete code from the other device.';

  @override
  String get peerConnectionCodeVersion =>
      'This connection code uses an incompatible format. Update the devices and generate a new code.';

  @override
  String get peerConnectionCodeSelf =>
      'This connection code belongs to this device. Use a code from another device.';

  @override
  String get peerReceiverUnavailable =>
      'No receiving address is available. Enable incoming connections on the other device or check the configured relay.';

  @override
  String get peerRelayUnavailable =>
      'The relay is unavailable. Check its address, service status and access credentials.';

  @override
  String get peerSecurityFailed =>
      'Secure connection verification failed. Check the device address and pairing state, and pair again if needed.';

  @override
  String get peerServiceUnavailable =>
      'The device connection service is not ready or has closed. Reopen the app and try again.';

  @override
  String get peerStreamLimit =>
      'Too many tasks are using this connection. Wait for some to finish, then retry.';

  @override
  String get peerMessageLimit =>
      'Sync data exceeds the other device’s message size limit. Check both devices use compatible versions and retry.';

  @override
  String get peerInvalidSyncData =>
      'Received sync data does not match the current protocol. Update both devices; if it persists, provide logs for diagnosis.';

  @override
  String get peerSyncRepairFailed =>
      'Sync validation or repair failed. Keep the original files and check device storage and sync logs.';

  @override
  String get peerSnapshotChanged =>
      'The data inventory changed during sync. Retry to obtain the latest inventory.';

  @override
  String get peerSyncMigrationRequired =>
      'The other device’s sync data format needs upgrading. Update and reopen its app, then retry.';

  @override
  String get peerSpaceChanged =>
      'The device’s space or entry point changed. Refresh the device list and reconnect to the correct space.';

  @override
  String get peerRouteUnavailable =>
      'No device route is available. Check the target device and relay are online, then retry.';

  @override
  String get peerInvalidTarget =>
      'The target device identifier is missing or invalid. Refresh the device list and select the device again.';

  @override
  String get peerTargetIsLocal =>
      'The selected target is this device. Select another device to connect.';

  @override
  String get peerOperationFailed =>
      'The connection or sync operation stopped unexpectedly. Try again; if the problem persists, provide the logs for diagnosis.';

  @override
  String get peerProtocolUnavailable => 'Not provided';

  @override
  String peerErrorUnknown(String code) {
    return 'The device connection operation failed ($code). Retry; if it persists, provide logs for diagnosis.';
  }

  @override
  String peerProtocolEndpointVersions(
    String firstDevice,
    String firstVersion,
    String secondDevice,
    String secondVersion,
  ) {
    return '$firstDevice: $firstVersion · $secondDevice: $secondVersion';
  }

  @override
  String get peerPairingProtocolIncompatible =>
      'The pairing protocols are incompatible. Update both apps and pair again.';

  @override
  String get peerProtocolMismatch =>
      'The devices use different sync protocol versions. Update them to compatible versions before syncing or switching Core.';

  @override
  String get peerProtocolIdentityMissing =>
      'The other device did not provide a sync protocol identity. Check its version and reconnect.';

  @override
  String peerProtocolVersions(String localVersion, String remoteVersion) {
    return 'Local protocol: $localVersion · Remote protocol: $remoteVersion';
  }

  @override
  String get deviceSpaceLinkHealthy => 'The connection is working normally.';

  @override
  String get deviceSpaceLinkOffline =>
      'This link is unavailable. The device may still be reachable through other links.';

  @override
  String get deviceSpaceLinkAnnounced =>
      'Reported by the owning device; this device cannot observe the connection directly.';

  @override
  String get runtimeActivityTitle => 'Background tasks';

  @override
  String get runtimeActivitySyncing => 'Syncing';

  @override
  String get runtimeActivitySyncCompleted => 'Sync complete';

  @override
  String get runtimeActivityWaiting => 'Waiting to retry';

  @override
  String get runtimeActivityExpand => 'Show background tasks';

  @override
  String get runtimeActivityLoadingPackages => 'Loading extensions';

  @override
  String get peerQrTitle => 'QR connection';

  @override
  String get peerQrScan => 'Scan code';

  @override
  String get peerQrShow => 'My code';

  @override
  String get peerQrShowHint =>
      'Scan this code on another device to connect to this device.';

  @override
  String get peerQrScanHint =>
      'Scan the Operit connection code on the other device.';

  @override
  String get peerQrTrustHint =>
      'This QR code is valid for 5 minutes. Share it only with trusted devices. Confirming joins directly; this device automatically approves when it has administrator approval permissions.';

  @override
  String get peerQrConfirmJoin => 'Confirm join';

  @override
  String get peerQrConfirmJoinHint =>
      'Join this device’s space? Confirm to connect and submit the join request without entering a pairing code.';

  @override
  String get peerQrListenerRequired =>
      'Enable receiving connections in connection settings and connect to a network first.';

  @override
  String get peerQrCopy => 'Copy connection info';

  @override
  String get peerQrCopied => 'Copied';

  @override
  String get peerQrImport => 'Import QR image';

  @override
  String get peerQrPaste => 'Or paste connection info';

  @override
  String get peerQrRead => 'Read connection info';

  @override
  String get peerQrWrongDevice =>
      'This code belongs to a different device. Scan the code for the selected device.';

  @override
  String get peerPairTimeoutHint =>
      'Connection timed out: could not reach the other device. A common cause is the other device’s firewall blocking incoming connections. Try initiating the connection from the other device, or allow Operit through the other device’s firewall (especially on public networks).';

  @override
  String get peerQrImageInvalid =>
      'No QR code could be read. Choose a clear QR image smaller than 16 MB.';

  @override
  String get peerQrCameraUnavailable =>
      'Camera scanning is unavailable. Import a QR image or paste connection info instead.';

  @override
  String get peerQrCameraPermission =>
      'Camera access is required. Allow it in system settings, or import a QR image.';

  @override
  String get peerQrDevice => 'Connect device';

  @override
  String get peerQrScanAgain => 'Scan another code';

  @override
  String get peerQrMethodsHint =>
      'You can also scan a QR code to connect and join the other device’s Space.';

  @override
  String get toolParametersLabel => 'Parameters';

  @override
  String get toolResultLabel => 'Result';

  @override
  String toolGroupThinkingCount(int count) {
    return '$count thinking';
  }

  @override
  String toolGroupCallCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count calls',
      one: '$count call',
    );
    return '$_temp0';
  }

  @override
  String toolGroupSearchCount(int count) {
    return '$count search';
  }

  @override
  String toolEditedFileCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Edited $count files',
      one: 'Edited $count file',
    );
    return '$_temp0';
  }

  @override
  String get toolViewChanges => 'View changes';

  @override
  String toolViewFileDiff(String fileName) {
    return 'View diff for $fileName';
  }

  @override
  String get toolGroupCompleted => 'Completed';

  @override
  String get toolGroupExecuting => 'Executing';

  @override
  String get settingsDataTimelineTitle => 'Model usage over time';

  @override
  String get settingsDataTimelineHint =>
      'One line per model. Pinch or scroll to zoom, drag to move, and tap to inspect a time bucket.';

  @override
  String settingsDataTimelineHours(int hours) {
    return '${hours}h';
  }

  @override
  String settingsDataTimelineBucket(int minutes) {
    return '$minutes min buckets';
  }

  @override
  String settingsDataTimelineSecondsBucket(int seconds) {
    return '$seconds sec buckets';
  }

  @override
  String get settingsDataTimelineEarlier => 'Earlier';

  @override
  String get settingsDataTimelineLater => 'Later';

  @override
  String get settingsDataTimelineRecent => 'Recent 3h';

  @override
  String get settingsDataTimelineRange => 'Visible time range';

  @override
  String get settingsDataTimelineSelectModel =>
      'Select a model below to display its usage';

  @override
  String get settingsDataTimelineSpend => 'Spending (estimated)';

  @override
  String get settingsDataTimelineCacheRate => 'Cache hit rate';

  @override
  String get settingsDataTimelineSpendHint =>
      'Estimated using current model prices. Shares the time range above.';

  @override
  String get settingsDataTimelineCacheRateHint =>
      'Cached input / total input per time bucket. Idle periods have no rate.';

  @override
  String get settingsDataTimelineNoPrices => 'No matching model prices';

  @override
  String get settingsDataTimelinePricesFailed =>
      'Could not load model prices. Refresh to retry.';

  @override
  String settingsDataTimelineUnpriced(int count) {
    return '$count requests have unknown cost';
  }

  @override
  String get settingsDataTimelineKnownSpend => 'Known spending (estimated)';

  @override
  String get settingsDataDetailedStatsRangeLastDay => 'Last 24 hours';

  @override
  String get settingsDataTimelineAverageInput => 'Average input per request';

  @override
  String get settingsDataTimelineAverageInputHint =>
      'Input tokens / requests per bucket, to spot growing context sizes. Idle periods are gaps.';

  @override
  String get settingsDataTimelineCacheSavings => 'Cache savings (estimated)';

  @override
  String get settingsDataTimelineCacheSavingsHint =>
      'At current prices, cached input cost compared with regular input. Per-request billing saves 0; negative values mean a cache surcharge.';

  @override
  String settingsDataTimelineTokensPerRequest(String tokens) {
    return '$tokens tokens / request';
  }

  @override
  String settingsDataTimelineUnknownSavings(int count) {
    return 'Savings unknown for $count requests';
  }

  @override
  String get contextStatsSummaryLoadFailed =>
      'Unable to load context statistics';

  @override
  String get contextStatsDevicesLoadFailed =>
      'Unable to load device information';

  @override
  String get settingsAppearanceThemeLibrary => 'Your themes';

  @override
  String get settingsAppearanceThemeLibraryHint =>
      'Choose a look. Make it yours.';

  @override
  String get settingsAppearanceThemeActive => 'In use';

  @override
  String get settingsAppearanceThemeApply => 'Use this theme';

  @override
  String get settingsAppearanceThemeMore => 'More theme actions';

  @override
  String get settingsAppearanceThemeDuplicate => 'Create a copy';

  @override
  String get settingsAppearanceThemeUnboundHint =>
      'Keep the current look and edit without binding a saved theme.';

  @override
  String get settingsAppearanceThemeDeleteTitle => 'Delete theme';

  @override
  String settingsAppearanceThemeDeleteConfirm(String name) {
    return 'Delete “$name”? This cannot be undone.';
  }

  @override
  String get settingsAppearancePreviewCollapse => 'Collapse';

  @override
  String get settingsAppearancePreviewExpand => 'Expand';

  @override
  String get settingsAppearanceThemeNew => 'New theme';

  @override
  String get settingsAppearanceDeviceFonts => 'Device fonts';

  @override
  String get settingsAppearanceChooseDeviceFont => 'Choose device font';

  @override
  String get settingsAppearanceNoDeviceFonts => 'No matching device fonts';

  @override
  String get settingsAppearanceDeviceFontPreview =>
      'The quick brown fox · 0123456789\n字体预览：你好，世界';

  @override
  String get workspaceFileRename => 'Rename';

  @override
  String get workspaceFileCopy => 'Copy';

  @override
  String get workspaceFileCut => 'Cut';

  @override
  String get workspaceFilePaste => 'Paste';

  @override
  String get workspaceFileName => 'Name';

  @override
  String get workspaceFileInvalidName =>
      'Enter a valid name without path separators.';

  @override
  String get workspaceDeleteFolderTitle => 'Delete folder?';

  @override
  String workspaceDeleteFolderMessage(String name) {
    return 'Delete “$name” and all its contents? This cannot be undone.';
  }

  @override
  String workspaceFileOperationFailed(String error) {
    return 'File operation failed: $error';
  }

  @override
  String workspaceFileCopyName(String name, int index) {
    return '$name (copy $index)';
  }

  @override
  String get workspaceFileSaving =>
      'This file is being saved. Please try again when saving finishes.';

  @override
  String get chatBackupChooseTitle => 'Choose your backup directory';

  @override
  String get chatBackupTitle => 'Daily chat backup';

  @override
  String get chatBackupDescription =>
      'Copy the complete SQLite database file daily while the app is running and keep the latest 10 automatic backups. Includes all data stored in this database. External attachments, workspaces and separate configuration files are not copied.';

  @override
  String get chatRestoreTitle => 'Restore from a database backup';

  @override
  String get chatRestoreDescription =>
      'Open the folder containing your backups and choose the date you want to restore from.';

  @override
  String get chatRestoreChooseFolder => 'Choose backup source';

  @override
  String get chatRestoreRefresh => 'Refresh list';

  @override
  String get chatRestoreSelected => 'Restore selected backup';

  @override
  String get chatRestoreAction => 'Restore';

  @override
  String get chatRestoreCancel => 'Cancel';

  @override
  String get chatRestoreEmpty => 'This folder contains no database backups.';

  @override
  String get chatRestoreConfirmTitle => 'Restore this database backup?';

  @override
  String chatRestoreConfirmDescription(String name) {
    return 'Replace the current database file with $name. This replaces all data stored in this database. Stop running conversations first. Restoring establishes a new synchronization baseline that replaces older data on other devices.';
  }

  @override
  String get chatRestoreSuccess =>
      'Database restored. The next sync will use this copy as the source of truth.';

  @override
  String get chatRestoreOnboardingTitle => 'Restore from a previous backup';

  @override
  String get chatRestoreOnboardingDescription =>
      'Recover chats saved in an external folder before reinstalling or uninstalling';

  @override
  String get chatBackupExternalDescription =>
      'Choose a folder outside the app so backups remain after uninstall. On iPhone and iPad, choose iCloud Drive or another external file provider.';

  @override
  String get chatBackupChoose => 'Choose backup directory';

  @override
  String get chatBackupLater => 'Set up later';

  @override
  String get chatBackupChange => 'Change backup directory';

  @override
  String get chatBackupMissing =>
      'The backup directory is not configured, no longer exists or cannot be accessed. Select a directory to enable daily chat backups.';

  @override
  String get chatBackupDirectoryUnavailable =>
      'The selected folder cannot be used. Create a new directory inside an accessible folder, such as Documents or Downloads, and select that directory.';

  @override
  String get chatBackupReady =>
      'The backup directory is ready. Daily backups are checked at startup, on resume and while the app is running.';

  @override
  String get chatBackupNow => 'Back up chats now';

  @override
  String get chatBackupNever => 'No successful backup yet';

  @override
  String chatBackupLastSuccess(String time) {
    return 'Last successful backup: $time';
  }

  @override
  String get terminalDistributionsTitle => 'Download Linux distributions';

  @override
  String get terminalDistributionDownload => 'Download and install';

  @override
  String get terminalDistributionInstallAnother => 'Install another';

  @override
  String get terminalInstallQueued => 'Waiting to install';

  @override
  String get terminalInstallConnecting => 'Testing download mirrors…';

  @override
  String get terminalInstallCancelling => 'Cancelling…';

  @override
  String get terminalInstallErrorDetails => 'Error details';

  @override
  String get terminalInstallDownloading => 'Downloading root filesystem';

  @override
  String get terminalInstallVerifying => 'Verifying SHA-256';

  @override
  String get terminalInstallExtracting => 'Installing root filesystem';

  @override
  String get terminalInstallCompleted =>
      'Installed · available in terminal profiles';

  @override
  String get terminalInstallCancelled => 'Installation cancelled';

  @override
  String get terminalInstallFailed => 'Installation failed';

  @override
  String get terminalProfileWslDistribution => 'WSL distribution';

  @override
  String get terminalProfileWslDistributionRequired =>
      'Select a WSL distribution.';

  @override
  String get terminalProfileWslHelp =>
      'Install a WSL distribution on the Windows device running Core, then reopen this dialog.';

  @override
  String get appUpdateUnavailableTitle => 'Update temporarily unavailable';

  @override
  String get appUpdatePlanning =>
      'Checking for updates and selecting a download source…';

  @override
  String get appUpdateSelectingSource => 'Selecting a download source…';

  @override
  String get appUpdateAwaitingBase => 'The original installer is required';

  @override
  String get appUpdateValidatingBase => 'Verifying the selected installer…';

  @override
  String get appUpdateDownloadingPatch => 'Downloading the incremental patch…';

  @override
  String get appUpdateDownloadingFull => 'Downloading the full installer…';

  @override
  String get appUpdateVerifyingBase => 'Verifying the original installer…';

  @override
  String get appUpdateVerifyingPatch => 'Verifying the incremental patch…';

  @override
  String get appUpdateExpandingBase => 'Preparing the original installer…';

  @override
  String get appUpdateVerifyingExpandedBase => 'Verifying update files…';

  @override
  String get appUpdateApplyingPatch => 'Applying the patch…';

  @override
  String get appUpdateRestoringPackage => 'Creating the new installer…';

  @override
  String get appUpdateVerifyingPackage => 'Verifying the new installer…';

  @override
  String get appUpdateSavingPackage => 'Saving the installer…';

  @override
  String get appUpdatePreparingFiles => 'Preparing update files…';

  @override
  String get appUpdateReady =>
      'Update downloaded and verified. Confirm to install.';

  @override
  String get appUpdatePreparingInstall => 'Preparing to install…';

  @override
  String get appUpdateInstalling =>
      'Starting installation. The app will restart shortly…';

  @override
  String get appUpdateRestartRequired =>
      'Download complete. Restart to install the new version.';

  @override
  String get appUpdateInstallSubmitted =>
      'Installation requested. Confirm in the system dialog.';

  @override
  String get appUpdatePermissionRequired =>
      'App installation permission required';

  @override
  String get appUpdateUpdateIncomplete => 'Update incomplete';

  @override
  String get appUpdateInstallIncomplete => 'Installation incomplete';

  @override
  String get appUpdatePreparingDownload => 'Preparing to download the update…';

  @override
  String get appUpdateTitle => 'Update Operit';

  @override
  String get appUpdateNoOriginalInstaller => 'I no longer have the installer';

  @override
  String get appUpdateChooseInstaller => 'Select';

  @override
  String get appUpdateBackground => 'Update in background';

  @override
  String get appUpdateCancel => 'Cancel update';

  @override
  String get appUpdateOpenRelease => 'Open release page';

  @override
  String get appUpdateContinueInstall => 'Continue installation';

  @override
  String get appUpdateRetry => 'Retry update';

  @override
  String get appUpdateReinstall => 'Reinstall';

  @override
  String get appUpdateRestartInstall => 'Restart and install';

  @override
  String get appUpdateReopenInstaller => 'Reopen installer';

  @override
  String get appUpdateRestartUpdate => 'Restart and update';

  @override
  String get appUpdateSelectOriginalInstaller =>
      'Select the original installer used to install this app. Once verified, the incremental patch will be downloaded and applied to create the new installer.';

  @override
  String get appUpdateProcessingHelp =>
      'Update files are being processed on this device. Creating the installer may take a while. You can continue in the background and select the Operit logo later to check progress.';

  @override
  String get appUpdateDownloadHelp =>
      'After downloading, the installer is verified and kept until you confirm the update. You can close this window and select the Operit logo later to check progress.';

  @override
  String get appUpdatePermissionHelp =>
      'Grant the system permission, then select Continue installation. The installer has been kept.';

  @override
  String get appUpdateReadyHelp =>
      'Select “Restart and update” to begin installation. Your system may ask for permission to install.';

  @override
  String get appUpdateRestartHelp =>
      'Select “Restart and install” to close the app, install the new version, and reopen it.';

  @override
  String get appUpdateSystemInstallHelp =>
      'Confirm in the system installer and reopen Operit when installation finishes. You can reopen the installer if you closed it.';

  @override
  String get appUpdateInstallerKept =>
      'The installer has been kept. You can retry without downloading it again.';

  @override
  String get appUpdateReleaseNotes => 'What’s new';

  @override
  String get appUpdateAvailableTitle => 'Update available';

  @override
  String get appUpdateNow => 'Update now';

  @override
  String get appUpdateAvailable => 'A new version of Operit is available';

  @override
  String get appUpdatePromptReady =>
      'The update is ready. Confirm to restart and install it.';

  @override
  String get appUpdatePromptAvailable =>
      'Update to get the latest features and improvements.';

  @override
  String get appUpdateCurrentVersion => 'Current version';

  @override
  String get appUpdateLatestVersion => 'Latest version';

  @override
  String get appUpdatePromptLater =>
      'You can continue the update later by selecting the Operit logo in the sidebar.';

  @override
  String get appUpdateOpenReleaseFailed => 'Could not open the release page';

  @override
  String get appUpdateViewProgress => 'View update progress';

  @override
  String get appUpdateFailedRetry => 'Update failed. Select to retry.';

  @override
  String appUpdateUnavailableHelp(String version, String baseVersion) {
    return 'The installer required for this update could not be retrieved, and no full installer is available. Download the installer for $version, or find the original installer for $baseVersion and retry.';
  }

  @override
  String appUpdateAvailableVersion(String version) {
    return 'Version $version is available';
  }

  @override
  String appUpdateInstalledVersion(String version) {
    return 'Current version: $version';
  }

  @override
  String appUpdateOriginalVersionPrompt(String version) {
    return 'Do you still have the original installer for version $version?';
  }

  @override
  String appUpdatePatchSize(String size) {
    return 'Incremental download: about $size';
  }

  @override
  String appUpdateStepProgress(int percent) {
    return 'Current step: $percent%';
  }

  @override
  String appUpdateElapsed(String duration) {
    return 'Elapsed: $duration';
  }

  @override
  String appUpdateDownloadSizePending(String size) {
    return '$size · Checking file size';
  }

  @override
  String appUpdateBadgeAvailable(String version) {
    return 'Version $version is available. Select to update.';
  }

  @override
  String get apiErrorInvalidParametersTitle => 'Invalid request parameters';

  @override
  String get apiErrorReasoningContentTitle =>
      'Use a provider that supports reasoning replay';

  @override
  String get apiErrorReasoningContentMessage =>
      'The request involves reasoning_content. In model settings, select a provider type that supports sending reasoning content back, such as DeepSeek or OpenAI Compatible, and make sure it matches your API endpoint.';

  @override
  String get apiErrorInvalidParametersMessage =>
      'The API could not process the request parameters. Check the model name, capabilities, and parameters, and review the original error.';

  @override
  String get apiErrorInvalidKeyTitle => 'Invalid API key';

  @override
  String get apiErrorInvalidKeyMessage =>
      'The server rejected the API key. Check that it is correct, complete, and active.';

  @override
  String get apiErrorBillingTitle => 'Insufficient API balance';

  @override
  String get apiErrorBillingMessage =>
      'Your API balance is too low or your quota is exhausted. Check your balance and billing with the API provider.';

  @override
  String get apiErrorBlockedTitle => 'Request blocked by server';

  @override
  String get apiErrorBlockedMessage =>
      'The API server refused the request. Contact the provider to check for security or access restrictions.';

  @override
  String get apiErrorNotFoundTitle => 'Endpoint or model not found';

  @override
  String get apiErrorNotFoundMessage =>
      'The API server could not find the resource. Check the server address, endpoint path, and model name.';

  @override
  String get apiErrorUnsupportedMethodTitle => 'Request method not supported';

  @override
  String get apiErrorUnsupportedMethodMessage =>
      'The server does not support this request method or operation. Check the provider type and API protocol.';

  @override
  String get apiErrorUnsupportedContentTitle => 'Unsupported request content';

  @override
  String get apiErrorUnsupportedContentMessage =>
      'The server does not accept this content type. Check the provider protocol, media format, and custom headers.';

  @override
  String get apiErrorProxyAuthTitle => 'Proxy authentication failed';

  @override
  String get apiErrorProxyAuthMessage =>
      'The network proxy requires authentication. Check the proxy credentials and authentication settings.';

  @override
  String get apiErrorTimeoutTitle => 'API request timed out';

  @override
  String get apiErrorTimeoutMessage =>
      'The request or a server connection timed out. Check your network connection and the provider status, then retry.';

  @override
  String get apiErrorConflictTitle => 'Request conflicts with resource state';

  @override
  String get apiErrorConflictMessage =>
      'The API server reported a conflict. Review the original error for details.';

  @override
  String get apiErrorLengthRequiredTitle => 'Request content length required';

  @override
  String get apiErrorLengthRequiredMessage =>
      'The API requires a declared content length. Contact the provider to confirm its requirements.';

  @override
  String get apiErrorTooLargeTitle => 'Request too large';

  @override
  String get apiErrorTooLargeMessage =>
      'The message, attachments, address, or headers exceed the server limit. See the original error to find what to reduce.';

  @override
  String get apiErrorLockedTitle => 'Resource locked';

  @override
  String get apiErrorLockedMessage =>
      'The API server temporarily locked the resource. Retry later or contact the provider.';

  @override
  String get apiErrorTooEarlyTitle => 'Server is not ready for this request';

  @override
  String get apiErrorTooEarlyMessage =>
      'The server considered the request premature. Retry later.';

  @override
  String get apiErrorUpgradeRequiredTitle => 'API protocol upgrade required';

  @override
  String get apiErrorUpgradeRequiredMessage =>
      'The server requires a different protocol version. Check the server address and provider protocol settings.';

  @override
  String get apiErrorRateLimitedTitle => 'Request rate limited or blocked';

  @override
  String get apiErrorRateLimitedMessage =>
      'The API throttled or blocked the request. Retry later or contact the provider.';

  @override
  String get apiErrorLegalRestrictionTitle =>
      'Service unavailable due to regional or legal restrictions';

  @override
  String get apiErrorLegalRestrictionMessage =>
      'The server refused access because of regional or legal restrictions. Ask the provider where the service is available.';

  @override
  String get apiErrorInterruptedTitle => 'Request interrupted or blocked';

  @override
  String get apiErrorInterruptedMessage =>
      'The request was interrupted. Share the original error with the provider to check for a security block, gateway issue, or closed connection.';

  @override
  String get apiErrorInternalTitle => 'Internal API server error';

  @override
  String get apiErrorInternalMessage =>
      'The API server encountered an internal error. Retry later or share the original error with the provider.';

  @override
  String get apiErrorGatewayTitle => 'Invalid API gateway response';

  @override
  String get apiErrorGatewayMessage =>
      'The gateway did not receive a valid upstream response. Retry later or contact the provider.';

  @override
  String get apiErrorUnavailableTitle => 'API service temporarily unavailable';

  @override
  String get apiErrorUnavailableMessage =>
      'The service may be under maintenance, overloaded, or out of capacity. Retry later or contact the provider.';

  @override
  String get apiErrorOriginTitle => 'API origin server unreachable';

  @override
  String get apiErrorOriginMessage =>
      'The gateway could not connect to the origin server. Contact the API provider to check for outages or routing problems.';

  @override
  String get apiErrorTlsTitle => 'API server TLS or certificate error';

  @override
  String get apiErrorTlsMessage =>
      'TLS negotiation or certificate validation failed between the gateway and the origin server. Contact the API provider.';

  @override
  String get apiErrorStorageTitle => 'API server storage exhausted';

  @override
  String get apiErrorStorageMessage =>
      'The API server has insufficient storage to complete the request. Contact the provider.';

  @override
  String get apiErrorClientTitle => 'API server refused the request';

  @override
  String get apiErrorClientMessage =>
      'The API server returned a request error. Review the original error and check your API configuration.';

  @override
  String get apiErrorServerTitle => 'API server error';

  @override
  String get apiErrorServerMessage =>
      'The server could not complete the request. Send the status code and original error to the provider.';

  @override
  String apiErrorHttpTitle(int status, String title) {
    return 'HTTP $status: $title';
  }

  @override
  String apiErrorOriginal(String error) {
    return 'Original error:\n$error';
  }

  @override
  String get apiErrorModelExistsTitle => 'Model already exists';

  @override
  String get apiErrorModelListTitle => 'Could not fetch models';

  @override
  String get apiErrorModelListMessage =>
      'No model list was received. Check the provider address, access key, and network connection.';

  @override
  String get apiErrorNetworkTitle => 'Network connection failed';

  @override
  String get apiErrorNetworkMessage =>
      'Could not reach the model provider. Check the network connection and server address.';

  @override
  String get apiErrorModelConfigTitle => 'Model configuration failed';

  @override
  String get apiErrorModelConfigMessage =>
      'The model configuration operation failed. Review the original error for details.';

  @override
  String apiErrorModelExistsMessage(String modelId, String providerName) {
    return 'Model “$modelId” has already been added to provider “$providerName”.';
  }

  @override
  String get chatCopyMessage => 'Copy message';

  @override
  String get chatEditResend => 'Edit and resend';

  @override
  String get chatRollbackHere => 'Roll back to here';

  @override
  String get chatRegenerate => 'Regenerate';

  @override
  String get chatEditMemory => 'Edit memory';

  @override
  String get chatPlaySpeech => 'Generate or play speech';

  @override
  String get chatDeleteVariant => 'Delete current variant';

  @override
  String get chatReply => 'Reply';

  @override
  String get chatInsertSummary => 'Insert summary';

  @override
  String get chatCreateBranch => 'Create branch';

  @override
  String get chatMultiSelect => 'Select messages';

  @override
  String get chatMultiSelectExit => 'Exit selection';

  @override
  String get chatSelectionClear => 'Clear selection';

  @override
  String get chatSelectionAll => 'Select all';

  @override
  String get chatSelectionCopy => 'Copy selected messages';

  @override
  String get chatGenerateShareImage => 'Create share image';

  @override
  String get chatSelectionDelete => 'Delete selected messages';

  @override
  String get chatEditMessage => 'Edit message';

  @override
  String get chatEditorVisual => 'Visual';

  @override
  String get chatPlainText => 'Plain text';

  @override
  String get chatMarkdownSource => 'Markdown source';

  @override
  String get chatCopyPlainText => 'Copy plain text';

  @override
  String get chatCopyMarkdown => 'Copy Markdown source';

  @override
  String get chatMessageCopied => 'Message copied to clipboard';

  @override
  String get chatSaveResend => 'Save and resend';

  @override
  String get chatUpdateMemory => 'Update memory';

  @override
  String get chatEditorPlainTextContent => 'Plain text content';

  @override
  String get chatEditorParts => 'Content blocks';

  @override
  String get chatEditorAddText => 'Add text';

  @override
  String get chatEditorAddTag => 'Add tag';

  @override
  String get chatEditorText => 'Text';

  @override
  String get chatEditorTextHint => 'Enter text';

  @override
  String get chatEditorEditTag => 'Edit tag';

  @override
  String get chatEditorTagName => 'Tag name';

  @override
  String get chatEditorTagHint => 'For example, custom_tag';

  @override
  String get chatEditorAttributes => 'Attributes (optional)';

  @override
  String get chatEditorAttributesHint => 'For example, type=\"note\"';

  @override
  String get chatEditorContent => 'Content';

  @override
  String get chatRollbackConfirmTitle => 'Roll back the workspace?';

  @override
  String get chatResendConfirmTitle => 'Edit and resend the message?';

  @override
  String get chatRollbackConfirmMessage =>
      'This restores the workspace to its state before this message and deletes this and all later messages.';

  @override
  String get chatResendConfirmMessage =>
      'This restores the workspace to its state before this message and sends the edited message again.';

  @override
  String get chatRollbackConfirm => 'Roll back';

  @override
  String get chatNoWorkspaceChanges => 'No workspace file changes detected.';

  @override
  String get chatShareImageGenerating => 'Creating share image…';

  @override
  String chatSelectionCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count messages selected',
      one: '$count message selected',
    );
    return '$_temp0';
  }

  @override
  String chatSelectionDeleteConfirm(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Delete the $count selected messages?',
      one: 'Delete the selected message?',
    );
    return '$_temp0';
  }

  @override
  String chatCopyFailed(String error) {
    return 'Copy failed: $error';
  }

  @override
  String chatPlainTextConversionFailed(String error) {
    return 'Could not convert to plain text: $error';
  }

  @override
  String chatPlaySpeechFailed(String error) {
    return 'Could not generate or play speech: $error';
  }

  @override
  String chatShareImageFailed(String error) {
    return 'Could not create the share image: $error';
  }

  @override
  String chatWorkspaceChangeLines(String change, int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count lines',
      one: '$count line',
    );
    return '$change · $_temp0';
  }

  @override
  String get speechTitle => 'Read aloud';

  @override
  String get speechIdle => 'Idle';

  @override
  String get speechPreparing => 'Generating speech';

  @override
  String get speechPlaying => 'Playing';

  @override
  String get speechStopped => 'Stopped';

  @override
  String get speechError => 'Error';

  @override
  String speechQueue(int count) {
    return 'Queue: $count';
  }

  @override
  String get speechTestText => 'Hello! This is the Operit voice preview.';

  @override
  String get speechTtsMissingId =>
      'Cannot preview without a TTS configuration ID';

  @override
  String get speechTtsPreviewPlaying => 'TTS preview started';

  @override
  String get speechTtsProviders => 'TTS providers';

  @override
  String get speechAddTtsProvider => 'Add TTS provider';

  @override
  String get speechSttCurrentCannotDelete =>
      'The active STT configuration cannot be deleted';

  @override
  String get speechDeleteSttProvider => 'Delete STT provider';

  @override
  String get speechSttProviders => 'STT providers';

  @override
  String get speechAddSttProvider => 'Add STT provider';

  @override
  String get speechEditProvider => 'Edit provider';

  @override
  String get speechPreview => 'Preview';

  @override
  String get speechGlobalActive => 'Global default';

  @override
  String get speechSetGlobal => 'Set as global default';

  @override
  String get speechNoSttProviders =>
      'No speech recognition providers configured';

  @override
  String get speechCurrentCannotDelete =>
      'The active configuration cannot be deleted';

  @override
  String get speechEditTtsProvider => 'Edit TTS provider';

  @override
  String get speechProviderType => 'Provider type';

  @override
  String get speechProviderName => 'Provider name';

  @override
  String get speechHttpMethod => 'HTTP method';

  @override
  String get speechBodyTemplate => 'Request body template';

  @override
  String get speechPipelineJson => 'Response pipeline JSON';

  @override
  String get speechAddTtsVoice => 'Add TTS voice';

  @override
  String get speechCustomVoice => 'Custom voice';

  @override
  String get speechEnterVoice => 'Enter the model and voice manually';

  @override
  String get speechModelVoiceRequired => 'Enter a model or a voice';

  @override
  String get speechCustomTtsVoice => 'Custom TTS voice';

  @override
  String get speechModelRequired => 'Model is required';

  @override
  String get speechVoice => 'Voice';

  @override
  String get speechVoiceRequired => 'Voice is required';

  @override
  String get speechLanguageTag => 'Language tag (optional, e.g. en-US)';

  @override
  String get speechModelLocale => 'Model / locale';

  @override
  String get speechSystemVoiceName => 'System voice name (optional)';

  @override
  String get speechEditTtsVoice => 'Edit TTS voice';

  @override
  String get speechTestVoice => 'Test voice';

  @override
  String get speechAudioFormat => 'Audio format';

  @override
  String get speechSpeed => 'Speed';

  @override
  String get speechNewTtsProvider => 'New TTS provider';

  @override
  String get speechModelVersion => 'Model ID@version';

  @override
  String get speechNewSttProvider => 'New STT provider';

  @override
  String get speechEditSttProvider => 'Edit STT provider';

  @override
  String get speechMultipart => 'Multipart request settings';

  @override
  String get speechAudioField => 'Audio field name';

  @override
  String get speechModelField => 'Model field name';

  @override
  String get speechModelFieldHelp =>
      'Leave blank if the endpoint does not accept a model parameter';

  @override
  String get speechLanguageField => 'Language field name';

  @override
  String get speechTranscriptJsonPath => 'Transcript JSONPath';

  @override
  String get speechModelNotNeeded => 'This endpoint does not require a model';

  @override
  String get speechReloadModels => 'Reload models';

  @override
  String get speechModelIdHelp =>
      'Enter a supported model ID or select a preset';

  @override
  String get speechPresetModel => 'Select preset model';

  @override
  String get speechNoLocalSttModels => 'No local STT models installed';

  @override
  String get speechChooseModel => 'Select a model';

  @override
  String get speechChooseSttModel => 'Select an STT model';

  @override
  String speechPreviewTitle(String voice) {
    return 'Preview · $voice';
  }

  @override
  String speechPreviewFailed(String error) {
    return 'TTS preview failed: $error';
  }

  @override
  String speechDeleteTtsConfigFailed(String error) {
    return 'Could not delete TTS configuration: $error';
  }

  @override
  String speechLoadConfigFailed(String error) {
    return 'Could not load speech settings: $error';
  }

  @override
  String speechDeleteSttConfirm(String name) {
    return 'Delete “$name” and its recognition settings?';
  }

  @override
  String speechSttFailed(String error) {
    return 'STT operation failed: $error';
  }

  @override
  String speechModelsFailed(String error) {
    return 'Could not load models: $error';
  }

  @override
  String speechFieldRequired(String label) {
    return '$label is required';
  }

  @override
  String speechFieldPositive(String label) {
    return '$label must be positive';
  }

  @override
  String get onboardingStorageRequired =>
      'Both the runtime and workspace directories are required';

  @override
  String get onboardingFetchModelsFirst => 'Fetch available models first';

  @override
  String get onboardingChooseDefaultModel => 'Select a default model';

  @override
  String get onboardingPickSnapshot => 'Choose snapshot';

  @override
  String get onboardingPickSnapshotHelp =>
      'Select an Operit1 snapshot in the file picker.';

  @override
  String get onboardingUploadSnapshot => 'Upload snapshot';

  @override
  String get onboardingInspectSnapshot => 'Inspect snapshot';

  @override
  String get onboardingInspectSnapshotHelp =>
      'Inspecting the contents of the Operit1 snapshot…';

  @override
  String get onboardingSnapshotRequired => 'Select an Operit1 snapshot file';

  @override
  String get onboardingPrepareImport => 'Prepare import';

  @override
  String get onboardingPrepareMigration =>
      'Preparing to migrate the contents of the Operit1 snapshot…';

  @override
  String get onboardingWait => 'Please wait';

  @override
  String get onboardingAgree => 'Agree';

  @override
  String get onboardingSaving => 'Saving…';

  @override
  String get onboardingConfirm => 'Confirm';

  @override
  String get onboardingPreparing => 'Preparing…';

  @override
  String get onboardingContinue => 'Continue';

  @override
  String get onboardingFetching => 'Fetching…';

  @override
  String get onboardingReading => 'Reading…';

  @override
  String get onboardingImporting => 'Importing…';

  @override
  String get onboardingWorking => 'Working…';

  @override
  String get onboardingDone => 'Done';

  @override
  String get onboardingAgreement => 'User agreement';

  @override
  String get onboardingStorage => 'Storage locations';

  @override
  String get onboardingMode => 'Setup method';

  @override
  String get onboardingModelSetup => 'Model setup';

  @override
  String get onboardingImportSetup => 'Import settings';

  @override
  String get onboardingDeviceSpace => 'Device space';

  @override
  String get onboardingPermissions => 'System permissions';

  @override
  String get onboardingWelcome => 'Welcome';

  @override
  String get onboardingPreparingRuntime => 'Preparing the local runtime';

  @override
  String get onboardingSkip => 'Skip';

  @override
  String get onboardingPreviousPage => 'Previous page';

  @override
  String get onboardingStart => 'Start';

  @override
  String get onboardingTagline => 'Make everyday tasks easier';

  @override
  String get onboardingChooseMode => 'Choose how to get started';

  @override
  String get onboardingChooseModeHelp =>
      'Set up a new environment, import Operit1 data, join an existing device space, or restore chats from a backup.';

  @override
  String get onboardingQuickStart => 'Quick start';

  @override
  String get onboardingQuickStartHelp =>
      'Configure a model provider to complete basic setup';

  @override
  String get onboardingImportLegacyHelp =>
      'Import settings and data from the previous version';

  @override
  String get onboardingJoinExisting => 'Join an existing device space';

  @override
  String get onboardingJoinExistingHelp =>
      'Find a nearby device space and sync models and data after joining';

  @override
  String get onboardingJoinSpace => 'Join a device space';

  @override
  String get onboardingJoinSpaceHelp =>
      'Select Add device, choose a nearby device, and pair with it. Settings and data sync after an administrator approves the request.';

  @override
  String get onboardingConfirmStorage => 'Confirm local storage locations';

  @override
  String get onboardingConfirmStorageHelp =>
      'Runtime data and workspace data are stored separately. Enter paths or choose each directory.';

  @override
  String get onboardingRuntimeDirectory => 'Runtime directory';

  @override
  String get onboardingWorkspaceDirectory => 'Workspace directory';

  @override
  String get onboardingReadingPaths => 'Reading storage paths';

  @override
  String get onboardingStorageMountHelp =>
      'These directories store runtime state and user workspaces separately. The local host mounts them after you confirm.';

  @override
  String get onboardingPrepareSnapshotHelp => 'Preparing the Operit1 snapshot…';

  @override
  String get onboardingImportSnapshotHelp =>
      'Use a snapshot exported by the latest version of Operit1 to migrate settings, chats, character cards, and resources to Operit2.';

  @override
  String get onboardingReadingSnapshot => 'Reading snapshot';

  @override
  String get onboardingPickSnapshotFile => 'Choose snapshot file';

  @override
  String get onboardingMigrationContents => 'Data available to migrate';

  @override
  String get onboardingChats => 'Chats';

  @override
  String get onboardingMessages => 'Messages';

  @override
  String get onboardingPreferenceFiles => 'Preference files';

  @override
  String get onboardingResourceFiles => 'Resource files';

  @override
  String get onboardingExternalResources => 'External resources';

  @override
  String get onboardingImportInProgress => 'Importing the snapshot…';

  @override
  String get onboardingImportContinueHelp =>
      'Select Continue to migrate the entire snapshot.';

  @override
  String get onboardingEndpoint => 'Server address';

  @override
  String get onboardingCompleteModel => 'Complete model setup';

  @override
  String get onboardingCompleteModelHelp =>
      'Select a model provider, enter your API key, and fetch and select a default model.';

  @override
  String get onboardingModelProvider => 'Model provider';

  @override
  String get onboardingModelProviderRequired => 'Select a model provider';

  @override
  String get onboardingContinueModel => 'Continue setup';

  @override
  String get onboardingFetchingModels => 'Fetching models';

  @override
  String get onboardingFetchModels => 'Fetch available models';

  @override
  String get onboardingDefaultModel => 'Default model';

  @override
  String get onboardingGrantPermissions => 'Grant system permissions as needed';

  @override
  String get onboardingGrantPermissionsHelp =>
      'Grant permissions for the features you want to use. You can continue without granting any permissions. Features that require them will be unavailable.';

  @override
  String get onboardingNoPermissions =>
      'No permissions to review on this device';

  @override
  String get onboardingNoPermissionsHelp =>
      'This environment has no system permissions to configure during setup.';

  @override
  String get onboardingRefreshPermissions => 'Refresh permissions';

  @override
  String get onboardingOptional => 'Optional';

  @override
  String get onboardingRequired => 'Required';

  @override
  String get onboardingPermissionGranted => 'Granted';

  @override
  String get onboardingGrantPermission => 'Grant permission';

  @override
  String get onboardingNoAction => 'No action needed';

  @override
  String onboardingUploadProgress(int percent) {
    return 'Reading and uploading the snapshot ($percent%).';
  }

  @override
  String onboardingChooseDirectory(String label) {
    return 'Choose $label';
  }

  @override
  String onboardingDefaultChatModel(String model) {
    return 'Default chat model: $model';
  }

  @override
  String onboardingImportFailed(String error) {
    return 'Snapshot import failed\n$error';
  }

  @override
  String get onboardingAgreementTitle => 'User Agreement and Privacy Policy';

  @override
  String get onboardingAgreementHelp =>
      'Read and accept this agreement to continue setup.';

  @override
  String onboardingAgreementVersion(String version) {
    return 'Version: $version';
  }

  @override
  String onboardingAgreementWait(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'You can accept in $count seconds.',
      one: 'You can accept in $count second.',
    );
    return '$_temp0';
  }

  @override
  String get extensionsView => 'View';

  @override
  String get extensionsCloseSearch => 'Close search';

  @override
  String get extensionsSearchShortcut => 'Search (Ctrl+F)';

  @override
  String get extensionsAdd => 'Add extension';

  @override
  String get extensionsMore => 'More';

  @override
  String get extensionsCheckUpdates => 'Check for updates';

  @override
  String get extensionsEnvironment => 'Environment variables';

  @override
  String get extensionsReload => 'Reload catalog';

  @override
  String get extensionsSearchInstalled => 'Search installed extensions';

  @override
  String get extensionsSearchMarket =>
      'Search the market and official extensions';

  @override
  String get extensionsTab => 'Extensions';

  @override
  String get extensionsDrop => 'Drop to import extensions';

  @override
  String get extensionsDropTypes => 'Supports .toolpkg, .js, .ts, and .hjson';

  @override
  String get extensionsImportPlugin => 'Import plugin';

  @override
  String get extensionsSelectToolPkg => 'Choose a .toolpkg file';

  @override
  String get extensionsImportScript => 'Import script package';

  @override
  String get extensionsScriptTypes => '.js, .ts, .hjson, or .toolpkg';

  @override
  String get extensionsAddSkill => 'Add skill';

  @override
  String get extensionsSkillSources =>
      'GitHub repository, ZIP, or manual entry';

  @override
  String get extensionsAddMcp => 'Add MCP server';

  @override
  String get extensionsMcpSources => 'GitHub, ZIP, configuration, or form';

  @override
  String get extensionsAddA2a => 'Add A2A';

  @override
  String get extensionsA2aSources =>
      'Server address, Agent Card, or configuration file';

  @override
  String get extensionsAiCreate => 'Create a plugin with AI';

  @override
  String get extensionsAiCreateHelp =>
      'Describe what you need, then generate and install it in chat';

  @override
  String get extensionsAddHelp =>
      'New extensions are installed on this device by default. A ToolPkg may declare a fixed install scope. Updating a local ToolPkg with the same ID keeps its current location and configuration. You can also drag and drop files on desktop.';

  @override
  String extensionsSyncChanged(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Device space synced. $count extensions changed.',
      one: 'Device space synced. One extension changed.',
    );
    return '$_temp0';
  }

  @override
  String extensionsDropRejected(String files) {
    return 'Cannot import these files directly: $files. Use Add extension to import skills or MCP servers.';
  }

  @override
  String get marketRangeWeek => 'Past week';

  @override
  String get marketRangeMonth => 'Past month';

  @override
  String get marketRangeAll => 'All time';

  @override
  String get marketSortUpdated => 'Recently updated';

  @override
  String get marketSortDownloads => 'Most downloaded';

  @override
  String get marketSortLikes => 'Most popular';

  @override
  String marketFilterSummary(String sort, String range) {
    return 'Filter: $sort, $range';
  }

  @override
  String get marketFilterTitle => 'Filter market';

  @override
  String get marketFilterSort => 'Sort by';

  @override
  String get marketFilterPeriod => 'Time range';

  @override
  String get marketFilterUpdatedHelp =>
      'Filter by the date content was last updated.';

  @override
  String get marketFilterCategory => 'Category';

  @override
  String get marketFilterAllCategories => 'All categories';

  @override
  String get marketFilterCategoryRetry => 'Could not load categories. Retry.';

  @override
  String get marketFilterReset => 'Reset';

  @override
  String get marketFilterApply => 'Apply filters';

  @override
  String marketFilterRankingHelp(String metric) {
    return 'Rankings default to items first published in the last 30 days, ordered by total $metric. Updates do not reset the publication date.';
  }

  @override
  String get marketFilterLikes => 'likes';

  @override
  String get marketFilterDownloads => 'downloads';

  @override
  String get attachmentContext => 'Additional context';

  @override
  String get attachmentExtraInfo => 'Additional information';

  @override
  String get attachmentPastedText => 'Pasted text';

  @override
  String get attachmentResetZoom => 'Reset zoom';

  @override
  String get attachmentCloseShortcut => 'Close (Esc)';

  @override
  String get attachmentCopyContent => 'Copy content';

  @override
  String get attachmentCopied => 'Copied to clipboard';

  @override
  String get attachmentCopyLocation => 'Copy file location';

  @override
  String get attachmentClipboardImage => 'Clipboard image';

  @override
  String get chatSharePreview => 'Share image preview';

  @override
  String get chatShareSaveFile => 'Save to file';

  @override
  String get chatShareImage => 'Share image';

  @override
  String get chatShareSaveFailed => 'Could not save';

  @override
  String get chatSharePng => 'PNG image';

  @override
  String get chatShareSaved => 'Image saved';

  @override
  String get chatShareFailed => 'Could not share';

  @override
  String attachmentExpandCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Show $count attachments',
      one: 'Show attachment',
    );
    return '$_temp0';
  }

  @override
  String attachmentCollapseCount(int count) {
    return 'Collapse ($count)';
  }

  @override
  String attachmentContextCount(int count) {
    return 'Additional context · $count';
  }

  @override
  String attachmentCopyLocationPath(String path) {
    return 'Copy file location\n$path';
  }

  @override
  String attachmentLocationPath(String path) {
    return 'Saved at: $path';
  }

  @override
  String get marketCategorySearch => 'Search & research';

  @override
  String get marketCategorySearchDescription =>
      'Search engines, research tools, and knowledge retrieval';

  @override
  String get marketCategoryDevelopment => 'Development tools';

  @override
  String get marketCategoryDevelopmentDescription =>
      'Code editing, debugging, and development tools';

  @override
  String get marketCategoryAutomation => 'Automation';

  @override
  String get marketCategoryAutomationDescription =>
      'Task automation and workflows';

  @override
  String get marketCategoryDocuments => 'Documents & knowledge';

  @override
  String get marketCategoryDocumentsDescription =>
      'Document processing and knowledge management';

  @override
  String get marketCategoryMedia => 'Media & content';

  @override
  String get marketCategoryMediaDescription =>
      'Image, video, and audio processing and content creation';

  @override
  String get marketCategoryCommunication => 'Chat & communication';

  @override
  String get marketCategoryCommunicationDescription =>
      'Chat tools, messaging, and communication integrations';

  @override
  String get marketCategoryIntegration => 'Services & APIs';

  @override
  String get marketCategoryIntegrationDescription =>
      'Third-party service integrations and API tools';

  @override
  String get marketCategorySystem => 'System & data';

  @override
  String get marketCategorySystemDescription =>
      'File systems, data management, and system tools';

  @override
  String get marketCategoryProductivity => 'Business & productivity';

  @override
  String get marketCategoryProductivityDescription =>
      'Business workflows and productivity tools';

  @override
  String get marketCategoryEntertainment => 'Lifestyle & entertainment';

  @override
  String get marketCategoryEntertainmentDescription =>
      'Everyday utilities and entertainment apps';

  @override
  String get marketCategoryOther => 'Other';

  @override
  String get marketCategoryOtherDescription =>
      'Uncategorized extensions and other types';

  @override
  String get settingsCategorySpeechTitle => 'Speech & recognition';

  @override
  String get settingsCategorySpeechSubtitle => 'TTS and STT providers';

  @override
  String get settingsCategorySpeechDescription =>
      'Manage speech synthesis and recognition providers, and choose the active configuration for each.';

  @override
  String get settingsCategoryAboutTitle => 'About Operit2';

  @override
  String get settingsCategoryAboutSubtitle => 'Version, project, and license';

  @override
  String get settingsCategoryAboutDescription =>
      'View the Operit2 version, project links, and open source licenses.';

  @override
  String get aboutUpdateSection => 'Updates';

  @override
  String get aboutAppDescription =>
      'An AI workbench for terminal and desktop, with conversations, workspaces, tools, plugins, MCP, remote connections, and web access.';

  @override
  String get aboutReadingVersion => 'Reading version information…';

  @override
  String get aboutUpToDate => 'You’re on the latest version';

  @override
  String get aboutCheckingUpdates => 'Checking for updates…';

  @override
  String get aboutRetryCheck => 'Update check failed. Select to retry.';

  @override
  String get aboutCheckHint => 'Select to check for updates';

  @override
  String get aboutProject => 'Project';

  @override
  String get aboutSource => 'Project source code';

  @override
  String get aboutDocs => 'Documentation';

  @override
  String get aboutDocsSubtitle => 'README and command-line guide';

  @override
  String get aboutLicenses => 'Open source licenses';

  @override
  String get aboutLicenseSubtitle => 'Operit2 is licensed under AGPL-3.0';

  @override
  String get aboutContact => 'Contact';

  @override
  String get aboutDeveloper => 'Developer AAswordman';

  @override
  String get aboutCopyright => '© 2025–2026 Operit. All rights reserved.';

  @override
  String aboutReadVersionFailed(String error) {
    return 'Could not read version information: $error';
  }

  @override
  String aboutVersion(String version) {
    return 'Version $version';
  }

  @override
  String aboutUpdatingTo(String version) {
    return 'Updating to $version. Select to view progress.';
  }

  @override
  String aboutLinkCopied(String url) {
    return 'No app can open this link. Copied to clipboard: $url';
  }

  @override
  String get settingsToolsAdvanced => 'Advanced settings';

  @override
  String get settingsToolsReadOnly => 'Read only';

  @override
  String get settingsToolsReadWrite => 'Read and write';

  @override
  String get settingsToolsFullAccess => 'Full access';

  @override
  String get settingsToolsSandboxed => 'Sandboxed (macOS App Sandbox enabled)';

  @override
  String get settingsToolsUnsandboxed =>
      'Not sandboxed (macOS App Sandbox disabled)';

  @override
  String get settingsToolsIsolation => 'Application isolation';

  @override
  String get settingsToolsRestrictions => 'AI capability restrictions';

  @override
  String get settingsToolsConfirmCalls => 'Tool call confirmation';

  @override
  String get settingsToolsConfirmDirectCalls =>
      'Approval applies to tools the AI calls directly.';

  @override
  String get settingsToolsRuntimeEnvironment => 'Current runtime environment';

  @override
  String get settingsToolsPlatform => 'Platform';

  @override
  String get settingsToolsOuterIsolation => 'Host isolation';

  @override
  String get settingsToolsFileCapability => 'File capability';

  @override
  String get settingsToolsTerminalCapability => 'Terminal capability';

  @override
  String get settingsToolsRegistered => 'Registered';

  @override
  String get settingsToolsUnregistered => 'Unregistered';

  @override
  String get settingsToolsAuthorizations => 'Authorizations';

  @override
  String get settingsToolsStructuredCapabilities => 'Structured capabilities';

  @override
  String get settingsToolsNotGranted => 'Not granted';

  @override
  String get settingsToolsSystemRequired => 'Requires system action';

  @override
  String get settingsToolsOpenSettings => 'Open settings';

  @override
  String get settingsToolsUnavailable => 'Unavailable';

  @override
  String get settingsToolsHandle => 'Review';

  @override
  String get settingsToolsReadOnlyDescription =>
      'The AI can read the current workspace and cannot run tools that write to it.';

  @override
  String get settingsToolsReadWriteDescription =>
      'The AI can read and write to the current workspace. The in-app sandbox stays enabled.';

  @override
  String get settingsToolsFullAccessDescription =>
      'The AI can read and write to the current workspace. This mode disables the in-app sandbox.';

  @override
  String settingsToolsAuthorizationFailed(String error) {
    return 'Authorization failed: $error';
  }

  @override
  String settingsToolsItemCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count items',
      one: '$count item',
    );
    return '$_temp0';
  }

  @override
  String get settingsUsageTabAnalytics => 'Token Usage & Speed';

  @override
  String get settingsUsageTabQuotas => 'Balances & Quotas';

  @override
  String get settingsUsageDeviceScopeAll => 'All Space devices';

  @override
  String get settingsUsageDeviceScopeLocal => 'This device';

  @override
  String get settingsUsageExportJson => 'Copy JSON report';

  @override
  String get settingsUsageExportCsv => 'Copy CSV table';

  @override
  String get settingsUsageExportCopied => 'Report copied to clipboard';

  @override
  String get settingsUsageResetScopeTitle => 'Reset usage statistics';

  @override
  String get settingsUsageResetLocalOnly => 'This device only';

  @override
  String get settingsUsageResetAllSpace => 'All devices in Space';

  @override
  String get settingsUsageResetScopeWarning =>
      'Local reset keeps synced records on other devices; Space-wide reset clears history across all connected devices.';

  @override
  String get settingsUsageKpiThroughput => 'Avg generation speed';

  @override
  String settingsUsageKpiTtftMedian(String ttft) {
    return 'Median TTFT: $ttft';
  }

  @override
  String settingsUsageKpiSpeedSamples(int count) {
    return '$count streamed';
  }

  @override
  String get settingsUsageKpiReasoning => 'Reasoning';

  @override
  String get settingsUsageKpiCacheWrite => 'Cache write';

  @override
  String settingsUsageKpiSuccessRate(int ok, int err) {
    return '$ok ok · $err fail/cancel';
  }

  @override
  String get settingsUsageTimelineSpeedTitle => 'Generation speed (tok/s)';

  @override
  String settingsUsageTimelineSpeedDetail(String speed, String ttft) {
    return 'Streamed output $speed tok/s · TTFT $ttft';
  }

  @override
  String get settingsUsageTimelineNoSpeedData =>
      'No streamed requests ≥100ms in range';

  @override
  String get settingsUsageAttrModels => 'Models';

  @override
  String get settingsUsageAttrSources => 'Function & Source';

  @override
  String get settingsUsageAttrDevices => 'Space Devices';

  @override
  String get settingsUsageAttrLogs => 'Request Logs';

  @override
  String get settingsUsageColSpeed => 'Speed';

  @override
  String get settingsUsageColTtft => 'TTFT';

  @override
  String get settingsUsageColSpend => 'Est. Cost';

  @override
  String get settingsUsageColShare => 'Share';

  @override
  String get settingsUsageDeviceUnknown => 'Local / Legacy Node';

  @override
  String get settingsUsageLogFilterRecent => 'Recent';

  @override
  String get settingsUsageLogFilterTopTokens => 'Peak Tokens';

  @override
  String get settingsUsageLogFilterIssues => 'Failed / Cancelled';

  @override
  String get settingsUsageLogFilterReasoning => 'Reasoning';

  @override
  String get settingsUsageStatusCompleted => 'Completed';

  @override
  String get settingsUsageStatusCancelled => 'Cancelled';

  @override
  String get settingsUsageStatusFailed => 'Failed';

  @override
  String get settingsUsageRequestDetailTitle => 'Request Telemetry';

  @override
  String settingsUsageLatencyBreakdown(String wait, String stream) {
    return 'Wait $wait · Stream $stream';
  }

  @override
  String get settingsQuotaProbeAll => 'Refresh all';

  @override
  String get settingsQuotaCheckinAll => 'Check in all';

  @override
  String settingsQuotaCheckinAllDone(Object count) {
    return 'Pressed the check-in of $count provider(s)';
  }

  @override
  String settingsQuotaRunsOut(String amount, String when) {
    return '$amount expire $when';
  }

  @override
  String settingsQuotaLeftAmount(String amount) {
    return '$amount left';
  }

  @override
  String get settingsQuotaAside =>
      'Held apart from the plan: using it up doesn\'t stop the account';

  @override
  String get settingsQuotaCheckin => 'Check in';

  @override
  String get settingsQuotaCheckinAuto => 'Auto check-in';

  @override
  String get settingsQuotaCheckinNever => 'Not checked in yet';

  @override
  String get settingsQuotaCheckinClaimed => 'Checked in';

  @override
  String get settingsQuotaCheckinDone => 'Already checked in today';

  @override
  String get settingsQuotaCheckinIneligible =>
      'This account can\'t take part in the check-in';

  @override
  String get settingsQuotaCheckinInactive => 'No check-in event right now';

  @override
  String get settingsQuotaCheckinCaptcha =>
      'The vendor asks for a captcha: check in in its own app';

  @override
  String get settingsQuotaCheckinOwnApp =>
      'Only the vendor\'s own app can press this check-in';

  @override
  String get settingsQuotaCheckinFailed =>
      'No answer from the vendor; tried again later';

  @override
  String settingsQuotaCheckinCredit(Object credit) {
    return '+$credit credits';
  }

  @override
  String settingsQuotaCheckinStreak(Object count) {
    return '$count-day streak';
  }

  @override
  String get settingsQuotaProbeSingle => 'Refresh';

  @override
  String get settingsQuotaProbeViaNode => 'Query via Space node';

  @override
  String get settingsQuotaFilterAll => 'All';

  @override
  String get settingsQuotaFilterBalance => 'Balances';

  @override
  String get settingsQuotaFilterSubscription => 'Plans';

  @override
  String get settingsQuotaFilterLocal => 'Local';

  @override
  String get settingsQuotaFilterBudget => 'Budgets & Console';

  @override
  String get settingsQuotaRemainingLabel => 'Remaining';

  @override
  String get settingsQuotaCashLabel => 'Cash';

  @override
  String get settingsQuotaGrantedLabel => 'Granted';

  @override
  String get settingsQuotaUsedLabel => 'Used';

  @override
  String get settingsQuotaDailyUsedLabel => 'Today';

  @override
  String get settingsQuotaMonthlyUsedLabel => 'Month';

  @override
  String settingsQuotaKeyPoolCount(int count) {
    return '$count pool keys';
  }

  @override
  String get settingsQuotaStatusOk => 'Active';

  @override
  String get settingsQuotaStatusUnauthorized => 'Unauthorized';

  @override
  String get settingsQuotaStatusError => 'Error';

  @override
  String get settingsQuotaStatusStale => 'Not queried';

  @override
  String get settingsQuotaStatusUnsupported => 'No Public API';

  @override
  String settingsQuotaProbedBy(String device, String time) {
    return 'Queried by $device · $time';
  }

  @override
  String get settingsQuotaOpenConsole => 'Console';

  @override
  String get settingsQuotaProtocolConfig => 'Protocol';

  @override
  String get settingsQuotaSetBudget => 'Budget Cap';

  @override
  String get settingsQuotaEditBudget => 'Edit Budget';

  @override
  String settingsQuotaBudgetProgress(String spent, String limit) {
    return '$spent / $limit this cycle';
  }

  @override
  String get settingsQuotaBudgetExceeded => 'Budget alert threshold reached';

  @override
  String get settingsQuotaDialogBudgetLimit => 'Monthly spending cap';

  @override
  String get settingsQuotaDialogResetDay => 'Cycle reset day (1-28)';

  @override
  String get settingsQuotaDialogAlertPct => 'Alert threshold (%)';

  @override
  String get settingsQuotaDialogProtocolLabel => 'Balance query protocol';

  @override
  String get settingsQuotaDialogCustomPath => 'Custom URL / relative path';

  @override
  String get settingsQuotaDialogAmountJsonPath => 'Amount JSON dot path';

  @override
  String get settingsQuotaDialogCurrencyJsonPath =>
      'Currency JSON dot path (optional)';

  @override
  String get settingsQuotaDialogClear => 'Remove';

  @override
  String get settingsQuotaEmptyProviders => 'No model providers configured yet';

  @override
  String get settingsQuotaLocalZeroCost => 'On-device inference · Zero API fee';

  @override
  String get settingsUsageColStatus => 'Status';

  @override
  String get settingsUsageColTime => 'Time';

  @override
  String get settingsUsageModeStream => 'Stream';

  @override
  String get settingsUsageModeNonStream => 'Standard';

  @override
  String get settingsUsageTopModelsTitle => 'Model Distribution & Token Mix';

  @override
  String get settingsUsageTokenMixLabel => 'Token composition';

  @override
  String get settingsUsageDirectInputLabel => 'Direct input';

  @override
  String get settingsUsageNoModelsInRange => 'No model traffic in this window';

  @override
  String get settingsUsageKpiNoPriceHint => 'No model pricing matched';

  @override
  String get settingsUsageKpiStreamHint => 'Needs streamed reply ≥100ms';

  @override
  String settingsUsageHeatmapWeeks(int weeks) {
    return '$weeks-week activity';
  }

  @override
  String get settingsQuotaSummaryTotalRemaining => 'Tracked Balance';

  @override
  String settingsQuotaSummaryProviders(int ready, int total) {
    return '$ready active · $total configured';
  }

  @override
  String settingsQuotaSummaryAlertCount(int count) {
    return '$count alerts';
  }

  @override
  String settingsUsageHeatmapSubtitle(int weeks) {
    return 'Daily usage over the last $weeks weeks';
  }

  @override
  String get settingsUsageHeatmapMetricTokens => 'Token';

  @override
  String get settingsUsageHeatmapMetricRequests => 'Requests';

  @override
  String get settingsUsageHeatmapMetricCost => 'Cost';

  @override
  String get settingsUsageWeekdayMon => 'Mon';

  @override
  String get settingsUsageWeekdayWed => 'Wed';

  @override
  String get settingsUsageWeekdayFri => 'Fri';

  @override
  String get settingsUsageWeekdaySun => 'Sun';

  @override
  String get peerRelayReceiving => 'Relay';

  @override
  String get peerRelayReceivingHint =>
      'After server authorization, online devices with the same discovery group token appear in Add device. Clear the address to disable.';

  @override
  String get peerRelayServer => 'Relay address';

  @override
  String get peerRelayRegistrationToken => 'Server access token';

  @override
  String get peerRelayRegistrationTokenHint =>
      'Provided by the relay operator to authorize service use. Leave blank to keep the saved access token for this relay.';

  @override
  String get peerRelayDevice => 'Discovered through relay';

  @override
  String get peerRelayDiscoveryToken => 'Discovery group token';

  @override
  String get peerRelayDiscoveryTokenHint =>
      'Choose any value. Devices using the same value discover each other; no server registration is needed.';

  @override
  String get peerRelayDiscoveryTokenInvalid =>
      'Enter a discovery group token (1–256 bytes).';

  @override
  String get appUpdateDownloadOptions => 'Download options';

  @override
  String get appUpdateDownloadSource => 'Download source';

  @override
  String get appUpdateSourceAutomatic => 'Automatic (recommended)';

  @override
  String get appUpdateSourceDirect => 'GitHub direct';

  @override
  String get appUpdateSourceHelp =>
      'A manual choice uses only that source. Switching during a download starts it again.';

  @override
  String get appUpdateBrowserDownload => 'Download full installer in browser';

  @override
  String get appUpdateBrowserDirectHelp =>
      'Download directly from GitHub in your browser, then install manually.';

  @override
  String get appUpdateBrowserSourceHelp =>
      'Download from the selected source in your browser, then install manually.';

  @override
  String get appUpdateBrowserOpened => 'Browser download opened';

  @override
  String get appUpdateBrowserOpenedHelp =>
      'Finish downloading in your browser, then open the installer. The in-app download has stopped; browser progress is not shown here.';

  @override
  String get appUpdateDownloadInApp => 'Download in app';

  @override
  String get extensionQuickOpen => 'Open details';

  @override
  String get extensionQuickHideFromAi => 'Hide from AI';

  @override
  String get extensionQuickShowToAi => 'Show to AI';

  @override
  String get extensionQuickUpdate => 'Update';

  @override
  String get extensionQuickCopyId => 'Copy ID';

  @override
  String get extensionQuickIdCopied => 'ID copied';

  @override
  String get creatorSignOutDescription =>
      'You will not be able to publish or manage market content after signing out. Installed extensions are unaffected, and you can sign in again at any time.';

  @override
  String get creatorGithubConnected => 'GitHub connected';

  @override
  String get creatorSignInHeading => 'Sign in to GitHub and start creating';

  @override
  String get creatorSignInDescription =>
      'Publish plugins, skills and MCPs, track reviews, and receive comment and review notifications.';

  @override
  String get creatorSignInGithub => 'Sign in to GitHub';

  @override
  String get settingsSectionAdd => 'Add';

  @override
  String get settingsAppearanceHue => 'Hue';

  @override
  String get settingsAppearanceSaturation => 'Saturation';

  @override
  String get settingsAppearanceBrightness => 'Brightness';

  @override
  String get settingsAppearancePresets => 'Presets';

  @override
  String get settingsModelAddProvider => 'Add model provider';

  @override
  String get settingsModelCurrentMain => 'Current main model';

  @override
  String settingsModelContextLengthValue(String value) {
    return 'Context length: $value';
  }

  @override
  String settingsModelFollowingMainCount(int following, int total) {
    return '$following/$total follow the main model';
  }

  @override
  String settingsModelAdvancedConfigurations(int count) {
    return 'More advanced and multimodal configurations ($count)';
  }

  @override
  String settingsModelIndependentConfigurations(int count) {
    return '$count independent configurations';
  }

  @override
  String get a2aTaskTitle => 'A2A task';

  @override
  String get a2aTaskMessage => 'Task or follow-up message';

  @override
  String get a2aTaskIdOptional => 'Task ID (leave blank for a new task)';

  @override
  String get a2aContextIdOptional => 'Context ID (optional)';

  @override
  String get a2aQueryTask => 'Get task';

  @override
  String get a2aRequestCancel => 'Request cancellation';

  @override
  String get a2aHeadersInvalid => 'Headers must be a JSON string map';

  @override
  String get a2aAdd => 'Add A2A';

  @override
  String get a2aEdit => 'Edit A2A';

  @override
  String get a2aImportDescription =>
      'Connect other agents to collaborate on tasks. Connections are managed as extensions.';

  @override
  String get a2aServiceAddress => 'Service address';

  @override
  String get a2aJsonConfig => 'JSON configuration';

  @override
  String get a2aConfig => 'A2A configuration';

  @override
  String get a2aIdHelp =>
      'Letters, digits, dots, underscores or hyphens; package name is a2a.ID';

  @override
  String get a2aAddressLabel => 'Service or Agent Card address';

  @override
  String get a2aHeadersLabel => 'Headers (JSON)';

  @override
  String get a2aHeadersHelp =>
      'Add authentication headers such as Authorization';

  @override
  String get a2aReadCard => 'Read Agent Card';

  @override
  String get a2aImportFile => 'Import from configuration file';

  @override
  String get a2aProcessing => 'Processing…';

  @override
  String get skillImportTitle => 'Add skill';

  @override
  String get skillImportDirect => 'Write manually';

  @override
  String get skillImportRepository => 'Repository URL';

  @override
  String get skillImportId => 'Skill ID';

  @override
  String get skillImportDescription => 'Description';

  @override
  String get skillImportContent => 'Content';

  @override
  String get skillImportContentHint =>
      'Write instructions for using this skill';

  @override
  String get skillImportChooseZip => 'Select a ZIP file';

  @override
  String get skillImportImportedNotLoaded =>
      'Skill files were imported but could not be loaded. Refresh the extensions list and check the skill scan errors.';

  @override
  String skillImportAttachmentCount(int count) {
    return 'Attachments $count';
  }

  @override
  String skillImportLoadFailed(String errors) {
    return 'Failed to load skills:\n$errors';
  }

  @override
  String skillImportNoneAdded(String result) {
    return 'No new skills imported: $result';
  }

  @override
  String get chatIntroGreeting => 'How can I help you?';

  @override
  String get chatIntroSubtitle => 'Your new chat is ready';

  @override
  String get chatPreviousVariant => 'Previous response variant';

  @override
  String get chatNextVariant => 'Next response variant';

  @override
  String get chatScrollToBottom => 'Scroll to bottom';

  @override
  String get chatContextCheckpoint => 'Context checkpoint';

  @override
  String chatSummaryTimingAndTokens(
    String summary,
    int duration,
    String input,
    String output,
  ) {
    return '$summary · ${duration}s · Input $input Output $output';
  }

  @override
  String chatSummaryTiming(String summary, int duration) {
    return '$summary · ${duration}s';
  }

  @override
  String chatSummaryTokens(String summary, String input, String output) {
    return '$summary · Input $input Output $output';
  }

  @override
  String get spaceGraphRelationships => 'Device relationships';

  @override
  String get spaceGraphTopology => 'Connection topology';

  @override
  String get spaceGraphShowTopology => 'Explore connections';

  @override
  String get spaceGraphShowRelationships => 'Back to relationships';

  @override
  String get spaceGraphDeviceDetails => 'View device and connections';

  @override
  String get spaceGraphRelationshipsHint =>
      'Hover or select a device · Select the center to explore connections';

  @override
  String get spaceGraphTopologyHint =>
      'Blue: paired · Teal: automatic · See details for dashed link status';

  @override
  String get spaceGraphPairedConnection => 'Paired connection';

  @override
  String get spaceGraphAutomaticConnection => 'Automatic Space connection';

  @override
  String spaceGraphActiveConnections(int count) {
    return '$count local links';
  }

  @override
  String get spaceGraphEmpty =>
      'Your space is ready. Connect another device to get started.';

  @override
  String spaceGraphDeviceCount(int count) {
    return '$count devices';
  }

  @override
  String get spaceGraphCompactRelationshipsHint =>
      'Tap a device for details · Tap the center for connections';

  @override
  String get spaceGraphCompactTopologyHint =>
      'Blue: paired · Teal: automatic · Dashed: see details';

  @override
  String get spaceGraphNoConnections => 'No recorded connections';

  @override
  String spaceGraphProtocolVersion(int version) {
    return 'Protocol v$version';
  }

  @override
  String get spaceGraphOnline => 'Connected';

  @override
  String get spaceGraphConnecting => 'Establishing local link';

  @override
  String get spaceGraphOffline => 'Not connected';

  @override
  String get spaceGraphVersionMismatch =>
      'Version incompatible · Connection unavailable';

  @override
  String get spaceGraphAnnounced => 'Reported by peer';

  @override
  String get spaceGraphUnknown => 'Unknown';

  @override
  String get extensionScopeChoose => 'Choose where to store';

  @override
  String get extensionScopeDevice => 'This device only';

  @override
  String get extensionScopeDeviceDescription =>
      'Content and configuration stay on this device and are not synced.';

  @override
  String get extensionScopeSpace => 'Device space';

  @override
  String get extensionScopeSpaceDescription =>
      'Content, configuration and enabled state sync to other devices in the space. Secrets in the configuration are also shared.';

  @override
  String chatAttachmentHostError(String error) {
    return 'Unable to read attachment host capabilities: $error';
  }

  @override
  String chatAttachmentAddError(String error) {
    return 'Failed to add attachment: $error';
  }

  @override
  String chatAttachmentFileError(String name, String error) {
    return 'Failed to add attachment $name: $error';
  }

  @override
  String get chatCannotRollback => 'Cannot roll back';

  @override
  String get chatCannotEditAndResend => 'Cannot edit and resend';

  @override
  String get chatWorkspaceSnapshotOverwritten =>
      'Only the latest workspace changes can be restored. This message’s snapshot was overwritten by later changes; use Git to manage the files.';

  @override
  String get chatRegenerateBusy =>
      'This conversation is busy. Wait for it to finish before regenerating.';

  @override
  String chatInsertSummaryError(String error) {
    return 'Failed to insert summary: $error';
  }

  @override
  String get creatorPending => 'Pending review';

  @override
  String get creatorApproved => 'Approved';

  @override
  String get creatorChangesRequested => 'Changes requested';

  @override
  String get creatorRejected => 'Rejected';

  @override
  String get creatorWithdrawn => 'Removed';

  @override
  String get creatorReasonMetadataIncomplete => 'Incomplete metadata';

  @override
  String get creatorReasonInstallInvalid =>
      'Invalid installation configuration';

  @override
  String get creatorReasonRepositoryUnreachable => 'Repository unreachable';

  @override
  String get creatorReasonRepositoryInvalid =>
      'Repository content violates requirements';

  @override
  String get creatorReasonEntryUnusable => 'Entry unusable';

  @override
  String get creatorReasonLowQuality => 'Quality too low';

  @override
  String get creatorReasonAiHallucination => 'AI hallucination issues';

  @override
  String get creatorReasonSecurityRisk => 'Security risk';

  @override
  String get creatorReasonDuplicate => 'Duplicate submission';

  @override
  String get creatorReasonPolicyViolation => 'Platform policy violation';

  @override
  String get creatorNotListed => 'Not listed';

  @override
  String get creatorPendingListing => 'Awaiting listing';

  @override
  String get creatorPublished => 'Published';

  @override
  String get creatorSubmitted => 'Submitted';

  @override
  String get creatorReviewDetails => 'Review details';

  @override
  String get creatorRemove => 'Remove';

  @override
  String get creatorPublishVersion => 'Publish new version';

  @override
  String get creatorSubmitRevision => 'Submit revised version';

  @override
  String get creatorConfirmRemove => 'Confirm removal';

  @override
  String creatorCooldownHoursMinutes(int hours, int minutes) {
    return '${hours}h ${minutes}m';
  }

  @override
  String creatorCooldownHours(int hours) {
    return '${hours}h';
  }

  @override
  String creatorCooldownMinutes(int minutes) {
    return '${minutes}m';
  }

  @override
  String creatorUpdatedAt(String kind, String date) {
    return '$kind · Updated $date';
  }

  @override
  String creatorRevisionCooldown(String duration) {
    return 'Revised submissions are still on cooldown. Wait $duration.';
  }

  @override
  String creatorWithdrawMessage(String title) {
    return '“$title” will be removed from the market and others will no longer be able to find or install it. Your publishing repository will remain, and you can publish a new version to list it again.';
  }

  @override
  String get skillImportZipButton => 'Select ZIP file';

  @override
  String get extensionDependencyIssues => 'Plugin dependency issues';

  @override
  String extensionDependencyIssueTitle(String pluginName, String status) {
    return '$pluginName · $status';
  }

  @override
  String get extensionDependencyMissing => 'Not installed';

  @override
  String get extensionDependencyDisabled => 'Not enabled';

  @override
  String get extensionDependencyIncompatible => 'Incompatible version';

  @override
  String get extensionDependencyUnresolved => 'Unresolved dependency';

  @override
  String get extensionDependencySuspended => 'Dependency paused';

  @override
  String get extensionDependencySuspendedBy => 'Paused by another plugin';

  @override
  String get extensionDependencyMissingDescription =>
      'This required plugin is not installed.';

  @override
  String get extensionDependencyDisabledDescription =>
      'The required plugin is installed but is not enabled.';

  @override
  String get extensionDependencyIncompatibleDescription =>
      'The required plugin\'s version does not meet the range declared in the manifest.';

  @override
  String get extensionDependencyUnresolvedDescription =>
      'The required plugin has a circular or unmet dependency. The current plugin has stopped loading.';

  @override
  String get extensionDependencySuspendedDescription =>
      'The required plugin is paused by the active workspace. Disabling that workspace restores its previous enabled state.';

  @override
  String extensionDependencySuspendedByDescription(String pluginName) {
    return 'Paused by the workspace of “$pluginName”. Plugin data and the previous enabled state are preserved.';
  }

  @override
  String extensionDependencyMinVersion(String version) {
    return 'Requires ≥ $version';
  }

  @override
  String extensionDependencyMaxVersion(String version) {
    return 'Requires ≤ $version';
  }

  @override
  String extensionDependencyInstalledVersion(String version) {
    return 'Installed v$version';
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
    return 'Developer Mode';
  }
  @override
  String get settingsCategoryDeveloperSubtitle {
    return 'Advanced maintenance tools';
  }
  @override
  String get settingsCategoryDeveloperDescription {
    return 'Repair chat-deletion residue and edit the local usage ledger. For advanced users only.';
  }
  @override
  String get developerResidueSection {
    return 'Residue cleanup';
  }
  @override
  String get developerResidueDescription {
    return 'When a chat is deleted during an in-flight workspace transfer, orphaned records can remain and cause repeated deletions or transfer failures. Scan first, then clean.';
  }
  @override
  String get developerResidueScan {
    return 'Scan residue';
  }
  @override
  String get developerResidueClean {
    return 'Clean residue';
  }
  @override
  String get developerResidueScanning {
    return 'Scanning…';
  }
  @override
  String get developerResidueCleaning {
    return 'Cleaning…';
  }
  @override
  String developerResidueResult(String matched, String removed) {
    return 'Matched $matched row(s); removed $removed row(s).';
  }
  @override
  String developerResidueScanResult(String matched) {
    return 'Found $matched orphaned row(s) (read-only).';
  }
  @override
  String get developerResidueNoResidue {
    return 'No residue found. Nothing to clean.';
  }
  @override
  String get developerUsageSection {
    return 'Usage ledger editor';
  }
  @override
  String get developerUsageDescription {
    return 'Edit local token usage records. Changes are validated and applied in a single transaction. Use with care.';
  }
  @override
  String get developerUsageRefresh {
    return 'Refresh';
  }
  @override
  String developerUsageLoadError(String error) {
    return 'Failed to load usage ledger: $error';
  }
  @override
  String developerResidueError(String error) {
    return 'Maintenance command failed: $error';
  }
  @override
  String developerUsageRow(String id) {
    return 'Row #$id';
  }
  @override
  String get developerUsageRequests {
    return 'Requests';
  }
  @override
  String get developerUsageInput {
    return 'Input (uncached)';
  }
  @override
  String get developerUsageCached {
    return 'Cached input';
  }
  @override
  String get developerUsageCacheWrite {
    return 'Cache write';
  }
  @override
  String get developerUsageTotalInput {
    return 'Total input';
  }
  @override
  String get developerUsageOutput {
    return 'Output';
  }
  @override
  String get developerUsageEdit {
    return 'Edit';
  }
  @override
  String get developerUsageSave {
    return 'Save';
  }
  @override
  String get developerUsageCancel {
    return 'Cancel';
  }
  @override
  String developerUsageSaved(String id) {
    return 'Ledger row #$id updated.';
  }
  @override
  String get developerUsageInvalid {
    return 'Enter a non-negative whole number.';
  }
}
