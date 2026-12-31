// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/foundation.dart' show listEquals, setEquals;
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import 'package:image_picker_platform_interface/image_picker_platform_interface.dart';
import 'package:mime/mime.dart';

import '../../../../core/application/PluginHotReload.dart';
import '../../../../core/host/FileSaveService.dart';
import '../../../../core/host/SelectedFileInput.dart';
import '../../../../core/host/IncomingAttachmentService.dart';
import '../../../../core/link/CoreLinkProtocol.dart';
import '../../../../core/logging/ClientLogger.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../data/preferences/UserPreferencesManager.dart';
import '../../../../data/preferences/VoiceInputPreferences.dart';
import '../components/ChatCompactionMessage.dart';
import '../components/ChatToastMessage.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../common/contributions/ChatAttachmentResult.dart';
import '../../../common/contributions/EmbeddedContributionDialog.dart';
import '../../../common/contributions/ContributionPresentationResult.dart';
import '../../../common/ChatAvatarScope.dart';
import '../../../common/contributions/ToolPkgChatUiCatalog.dart';
import '../../../main/navigation/ToolPkgCatalogChangeBus.dart';
import '../../../main/MainLayoutController.dart';
import '../../../main/TopBarController.dart';
import '../../../main/components/TopBarTitleText.dart';
import '../PendingChatDraftHandler.dart';
import '../components/ChatScreenContent.dart';
import '../components/ChatFileDownloadDialog.dart';
import '../components/ChatScrollNavigator.dart'
    show ChatMessageNavigationController;
import '../../../common/ChatResponsePresentation.dart';
import '../components/ChatMessageLocatorHost.dart';
import '../components/ChatRuntimeScope.dart';
import '../components/MessageEditorDialog.dart';
import '../components/attachments/AttachmentViewerDialog.dart';
import '../components/WorkspaceChangeConfirmDialog.dart';
import '../components/WorkspaceShell.dart';
import '../components/ChatMessageSlotHost.dart';
import '../components/NewChatIntro.dart';
import '../components/style/input/agent/AgentModelSelectorPopup.dart';
import '../components/style/input/common/EnabledMcpServersDialog.dart';
import '../components/style/input/common/MentionSuggestionPanel.dart';
import '../components/style/input/common/MentionTokenUtils.dart';
import '../components/style/input/common/PendingQueueMessageItem.dart';
import '../components/style/input/common/SlashCommandCatalog.dart';
import '../components/workspace/ChatContextStatsTopBarButton.dart';
import '../components/workspace/WorkspaceLayoutMetrics.dart';
import '../components/workspace/WorkspaceSession.dart';
import '../components/workspace/WorkspaceTopBarButton.dart';
import '../voice_input/ChatVoiceInputSession.dart';
import '../voice_input/CoreChatVoiceInput.dart';
import '../viewmodel/ChatSelectionTransition.dart';
import '../viewmodel/ChatReplyReceipts.dart';
import '../viewmodel/ChatViewModel.dart';
import '../../../common/components/M3LoadingIndicator.dart';

const String _packageAttachmentPrefix = 'package_attach:';
const String _workspaceMentionAttachmentPrefix = 'workspace_mention:';

/// Derives text inserted by one editing update from the previous selection.
String? _insertedTextFromInputChange({
  required TextEditingValue previousValue,
  required TextEditingValue proposedValue,
}) {
  final selection = previousValue.selection;
  final previousText = previousValue.text;
  if (!selection.isValid ||
      selection.start > previousText.length ||
      selection.end > previousText.length) {
    return null;
  }
  final prefix = previousText.substring(0, selection.start);
  final suffix = previousText.substring(selection.end);
  final proposedText = proposedValue.text;
  if (proposedText.length < prefix.length + suffix.length ||
      !proposedText.startsWith(prefix) ||
      !proposedText.endsWith(suffix)) {
    return null;
  }
  final insertedTextEnd = proposedText.length - suffix.length;
  return proposedText.substring(selection.start, insertedTextEnd);
}

/// Returns clipboard text when it exactly matches the insertion modulo line endings.
String? _pastedTextFromClipboard({
  required TextEditingValue previousValue,
  required TextEditingValue proposedValue,
  required String clipboardText,
}) {
  final insertedText = _insertedTextFromInputChange(
    previousValue: previousValue,
    proposedValue: proposedValue,
  );
  if (insertedText == null ||
      _normalizedLineEndings(insertedText) !=
          _normalizedLineEndings(clipboardText)) {
    return null;
  }
  return clipboardText;
}

/// Normalizes platform line-ending conventions for exact clipboard comparison.
String _normalizedLineEndings(String value) {
  return value.replaceAll('\r\n', '\n').replaceAll('\r', '\n');
}

class AIChatScreen extends StatelessWidget {
  /// Creates the full host-owned AI chat screen.
  const AIChatScreen({super.key, this.viewModel});

  final ChatViewModel? viewModel;

  /// Builds the full chat surface owned by the main application host.
  @override
  Widget build(BuildContext context) {
    return _AIChatSurface(viewModel: viewModel, embedded: false);
  }
}

/// Renders AI chat content without the host workspace or top-bar integration.
class AIChatEmbed extends StatelessWidget {
  /// Creates an embedded host chat, optionally bound to one conversation.
  const AIChatEmbed({
    super.key,
    this.viewModel,
    this.chatId,
    this.showInput = true,
    this.clients = const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge()),
  }) : assert(viewModel == null || chatId == null);

  final ChatViewModel? viewModel;
  final String? chatId;
  final bool showInput;
  final GeneratedCoreProxyClients clients;

  /// Uses a local chat selection for an explicitly identified conversation.
  @override
  Widget build(BuildContext context) {
    final target = chatId;
    if (target != null) {
      return _BoundAIChatEmbed(
        key: ValueKey(target),
        clients: clients,
        chatId: target,
        showInput: showInput,
      );
    }
    return _AIChatSurface(
      viewModel: viewModel,
      embedded: true,
      showInput: showInput,
    );
  }
}

/// Binds the existing host chat surface without changing the main chat runtime.
class _BoundAIChatEmbed extends StatefulWidget {
  /// Creates a conversation-owned embed on the supplied host client.
  const _BoundAIChatEmbed({
    required this.clients,
    required this.chatId,
    required this.showInput,
    super.key,
  });

  final GeneratedCoreProxyClients clients;
  final String chatId;
  final bool showInput;

  /// Owns the local selection before mounting native chat subscriptions.
  @override
  State<_BoundAIChatEmbed> createState() => _BoundAIChatEmbedState();
}

class _BoundAIChatEmbedState extends State<_BoundAIChatEmbed> {
  late final _chatCore = widget.clients.chatRuntimeHolderMainForSlot(
    'embedded-chat:${widget.chatId}',
  );
  late final _viewModel = ChatViewModel.withChatObservation(
    bridge: widget.clients.bridge,
    chat: _chatCore,
    observationChat: widget.clients.chatRuntimeHolderMain,
  );
  late final Future<void> _binding = _chatCore.switchChatLocal(
    chatId: widget.chatId,
  );

  /// Renders the shared chat after its exact conversation is selected, or exposes the binding error.
  @override
  Widget build(BuildContext context) {
    return FutureBuilder<void>(
      future: _binding,
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          return Center(child: SelectableText(snapshot.error.toString()));
        }
        if (snapshot.connectionState != ConnectionState.done) {
          return const Center(child: M3LoadingIndicator());
        }
        return _AIChatSurface(
          viewModel: _viewModel,
          embedded: true,
          showInput: widget.showInput,
          draftStoreKey: 'embedded-chat:${widget.chatId}',
        );
      },
    );
  }
}

class _AIChatSurface extends StatefulWidget {
  /// Creates the shared implementation for a full chat screen or embedded chat.
  const _AIChatSurface({
    required this.viewModel,
    required this.embedded,
    this.showInput = true,
    this.draftStoreKey = 'main',
  });

  final ChatViewModel? viewModel;
  final bool embedded;
  final bool showInput;
  final String draftStoreKey;

  /// Creates the state shared by the full and embedded chat surfaces.
  @override
  State<_AIChatSurface> createState() => _AIChatSurfaceState();
}

enum _BusyDraftSendMode { queue, guide, wait }

enum _QueuedMessageSendMode { automatic, wait }

class _ChatInputDraft {
  TextEditingValue value = TextEditingValue.empty;
  ChatUiMessage? reply;

  void clearReplyIfUnchanged(ChatUiMessage? submitted) {
    if (identical(reply, submitted)) reply = null;
  }
}

final Map<String, Map<String?, _ChatInputDraft>> _chatInputDraftStores = {};

class _ChatContentData {
  const _ChatContentData({
    required this.loading,
    required this.waitingForChatSync,
    required this.errorMessage,
    required this.currentChatId,
    required this.hasOlderDisplayHistory,
    required this.hasNewerDisplayHistory,
    required this.isLoadingDisplayWindow,
    required this.isMultiSelectMode,
    required this.selectedMessageTimestamps,
    required this.chatUiContext,
    required this.isPreparingChatSwitch,
    required this.showChatSwitchLoading,
    required this.pendingQueueMessages,
    required this.waitingMessages,
    required this.isPendingQueueExpanded,
    required this.toolPermissionRequests,
    required this.attachments,
  });

  final bool loading;
  final bool waitingForChatSync;
  final String? errorMessage;
  final String? currentChatId;
  final bool hasOlderDisplayHistory;
  final bool hasNewerDisplayHistory;
  final bool isLoadingDisplayWindow;
  final bool isMultiSelectMode;
  final Set<int> selectedMessageTimestamps;
  final ChatUiContext? chatUiContext;
  final bool isPreparingChatSwitch;
  final bool showChatSwitchLoading;
  final List<PendingQueueMessageItem> pendingQueueMessages;
  final List<PendingQueueMessageItem> waitingMessages;
  final bool isPendingQueueExpanded;
  final List<core_proxy.RuntimeHostInteractionToolPermissionRequest>
  toolPermissionRequests;
  final List<AttachmentInfo> attachments;

  /// Compares screen structure independently of the live processing subscription.
  bool hasSamePresentation(_ChatContentData other) =>
      loading == other.loading &&
      waitingForChatSync == other.waitingForChatSync &&
      errorMessage == other.errorMessage &&
      currentChatId == other.currentChatId &&
      hasOlderDisplayHistory == other.hasOlderDisplayHistory &&
      hasNewerDisplayHistory == other.hasNewerDisplayHistory &&
      isLoadingDisplayWindow == other.isLoadingDisplayWindow &&
      isMultiSelectMode == other.isMultiSelectMode &&
      setEquals(selectedMessageTimestamps, other.selectedMessageTimestamps) &&
      chatUiContext == other.chatUiContext &&
      isPreparingChatSwitch == other.isPreparingChatSwitch &&
      showChatSwitchLoading == other.showChatSwitchLoading &&
      listEquals(pendingQueueMessages, other.pendingQueueMessages) &&
      listEquals(waitingMessages, other.waitingMessages) &&
      isPendingQueueExpanded == other.isPendingQueueExpanded &&
      listEquals(toolPermissionRequests, other.toolPermissionRequests) &&
      listEquals(attachments, other.attachments);
}

class _MentionDeletionNormalization {
  /// Creates the normalized input value and removed mention token metadata.
  const _MentionDeletionNormalization({
    required this.value,
    this.removedMentionToken,
  });

  final TextEditingValue value;
  final String? removedMentionToken;
}

class _AIChatSurfaceState extends State<_AIChatSurface> {
  static const Duration _chatSwitchLoadingDelay = Duration(milliseconds: 180);

  late final ChatViewModel _viewModel = widget.viewModel ?? ChatViewModel();
  final TextEditingController _messageController = TextEditingController();
  TextEditingValue _previousMessageInputValue = TextEditingValue.empty;
  final FocusNode _inputFocusNode = FocusNode();
  final _emptyWindow = ChatTranscriptWindow('');
  final _windows = <String, ChatTranscriptWindow>{};
  // Share one row budget across complete display windows. Never retain a
  // controller, subscription or widget for an inactive conversation.
  final _transcripts =
      <String, ({List<ChatUiMessage> rows, String? directory, String? avatar})>{};
  Set<String> _streamingChats = const {};
  final _liveReplySnapshots = LiveReplySnapshots();
  StreamSubscription<List<String>>? _activeReplies;
  ChatTranscriptWindow get _visibleWindow =>
      _windows[_currentChatId] ?? _emptyWindow;
  final _messageNavigation = ChatMessageNavigationController();
  String? _voiceToolChatId;
  StreamSubscription<ChatVoiceTarget?>? _voiceTargets;
  late final ChatVoiceInputSession _voiceInput = ChatVoiceInputSession(
    core: CoreChatVoiceInput(_viewModel.clients.servicesSttRecognitionService),
    selectedConfigId: () =>
        _viewModel.clients.preferencesSttConfigManager.getSelectedSttConfigId(),
    commit: _commitVoiceTranscript,
    loadSettings: VoiceInputPreferences(clients: _viewModel.clients).load,
  );
  late final Map<String?, _ChatInputDraft> _inputDraftsByChatId;
  _ChatInputDraft _draftForChat(String? chatId) =>
      _inputDraftsByChatId.putIfAbsent(chatId, _ChatInputDraft.new);
  List<ChatUiMessage> _messages = const [];
  List<AttachmentInfo> _attachments = const <AttachmentInfo>[];
  Set<String>? _attachmentHostCapabilities;
  late final ValueNotifier<_ChatContentData> _chatContentDataNotifier;
  final _chatMessagesNotifier = ValueNotifier<List<ChatUiMessage>>(const []);
  late final ValueNotifier<String?> _toastMessageNotifier;
  final ValueNotifier<core_proxy.InputProcessingState>
  _inputProcessingStateNotifier =
      ValueNotifier<core_proxy.InputProcessingState>(
        core_proxy.InputProcessingState.idle(),
      );

  bool _loading = true;
  bool _chatExists = false;
  Completer<bool>? _pendingChatSync;
  final Set<String> _regeneratingChatIds = <String>{};
  core_proxy.InputProcessingState _inputProcessingState =
      core_proxy.InputProcessingState.idle();
  String? _errorMessage;
  Object? _chatFlowError;
  String? _chatFlowErrorMessage;
  StreamSubscription<String?>? _currentChatIdSubscription;
  StreamSubscription<List<core_proxy.ChatHistoryListItem>>?
  _chatHistoryItemsSubscription;
  String? _requestedChatFlowChatId;

  /// Expires composer presentations on pending as well as committed selections.
  int _chatSelectionGeneration = 0;
  int? _lastChatSelectionTransitionGeneration;
  StreamSubscription<core_proxy.ChatToastEvent?>? _toastEventSubscription;
  TopBarController? _topBarController;
  MainLayoutController? _mainLayoutController;
  final Object _topBarTitleOwner = Object();
  final Object _topBarActionsOwner = Object();
  final Object _mainLayoutOwner = Object();
  late final MainLayoutAttachmentBuilder _workspaceMainLayoutAttachment =
      _buildWorkspaceMainLayoutAttachment;
  String _currentChatTitle = '';
  ChatUiContext? _chatUiContext;
  int _chatUiContextGeneration = 0;
  StreamSubscription<void>? _chatUiCatalogSubscription;
  String? _currentChatId;
  Timer? _busyStateCheck;
  Timer? _fileSyncPreviewTimer;
  bool _checkingFileSync = false;
  final Set<String> _fileSyncPromptedChats = {};
  String? _currentWorkspacePath;
  String? _currentFileDirectory;
  List<core_proxy.Workspace> _workspaces = const <core_proxy.Workspace>[];
  Map<String, core_proxy.ChatHistoryListItem> _chatHistoryItemsById =
      const <String, core_proxy.ChatHistoryListItem>{};
  StreamSubscription<List<core_proxy.Workspace>>? _workspacesSubscription;
  String? _toastMessage;
  ChatUiMessage? get _replyToMessage =>
      _inputDraftsByChatId[_currentChatId]?.reply;
  bool _isMultiSelectMode = false;
  Set<int> _selectedMessageTimestamps = const <int>{};
  bool _hasOlderDisplayHistory = false;
  bool _hasNewerDisplayHistory = false;
  bool _isLoadingDisplayWindow = false;
  bool _isPreparingChatSwitch = false;
  bool _showChatSwitchLoading = false;
  Timer? _chatSwitchLoadingTimer;
  String? _pendingChatSwitchTargetId;
  late bool _workspaceOpen;
  late WorkspaceSession _workspaceSession;
  bool _isCurrentMainScreen = true;
  bool _topBarActionsUpdateScheduled = false;
  bool _pendingQueueEnqueueInFlight = false;
  bool _waitingSendInFlight = false;
  bool _cameraRequestInFlight = false;
  bool _isApplyingChatDraft = false;
  List<core_proxy.RuntimeHostInteractionToolPermissionRequest>
  _toolPermissionRequests =
      const <core_proxy.RuntimeHostInteractionToolPermissionRequest>[];
  final MentionSuggestionController _mentionSuggestionController =
      MentionSuggestionController();
  bool _showMentionSuggestionPanel = false;
  bool _mentionShowsCommands = false;
  String _mentionSearchQuery = '';
  String? _mentionSuggestionTriggerChar;

  late final _receipts = ChatReplyReceipts(_viewModel.clients);
  late final StreamSubscription<Map<String, String>> _replySubscription;
  late final AppLifecycleListener _replyLifecycle;
  Map<String, String> _unreadReplies = const {};
  bool _receiptScheduled = false;

  /// Waits for a rendered frame, since messages and peer receipts arrive independently.
  void _scheduleReplyReceipt() {
    if (_receiptScheduled || !_unreadReplies.containsKey(_currentChatId))
      return;
    _receiptScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _receiptScheduled = false;
      if (!mounted ||
          WidgetsBinding.instance.lifecycleState != AppLifecycleState.resumed ||
          (!widget.embedded && !_isCurrentMainScreen) ||
          !TickerMode.valuesOf(context).enabled ||
          ModalRoute.of(context)?.isCurrent == false) {
        return;
      }
      final id = _currentChatId;
      if (id == null || id != _requestedChatFlowChatId) return;
      final revision = _unreadReplies[id];
      if (revision == null) return;
      for (final message in _chatMessagesNotifier.value.reversed) {
        if (message.sender == 'ai' &&
            '${message.timestamp}:${message.selectedVariantIndex}' ==
                revision) {
          _unreadReplies.remove(id);
          unawaited(
            _receipts.acknowledge(id, revision).catchError((Object error) {
              debugPrint('Failed to acknowledge reply: $error');
            }),
          );
          break;
        }
      }
    });
    WidgetsBinding.instance.ensureVisualUpdate();
  }

  /// Initializes chat state and subscriptions.
  @override
  void initState() {
    super.initState();
    _replyLifecycle = AppLifecycleListener(onResume: _scheduleReplyReceipt);
    _chatMessagesNotifier.addListener(_scheduleReplyReceipt);
    _replySubscription = _receipts.watch().listen(
      (replies) {
        _unreadReplies = replies;
        _scheduleReplyReceipt();
      },
      onError: (Object error) =>
          debugPrint('Failed to watch chat replies: $error'),
    );
    _inputDraftsByChatId = _chatInputDraftStores.putIfAbsent(
      widget.draftStoreKey,
      () => <String?, _ChatInputDraft>{},
    );
    _chatContentDataNotifier = ValueNotifier<_ChatContentData>(
      _currentChatContentData(),
    );
    _toastMessageNotifier = ValueNotifier<String?>(_toastMessage);
    _workspaceSession = WorkspaceShell.session;
    _workspaceOpen = _workspaceSession.isOpen;
    if (!widget.embedded) {
      _workspaceSession.onOpenRequested = _openWorkspace;
    }
    _watchChatFlows();
    _activeReplies = _viewModel.chatCore.activeStreamingChatIdsFlow().listen(
      (ids) {
        final active = ids.toSet();
        for (final id in _streamingChats.difference(active)) {
          unawaited(_refreshFinishedTranscript(id));
        }
        _streamingChats = active;
        _liveReplySnapshots.retainActive(ids);
      },
      onError: (Object error) => _liveReplySnapshots.clear(),
    );
    _watchToastEvent();
    _workspacesSubscription = _viewModel
        .clients
        .repositoryWorkspacePreferenceStore
        .allWorkspacesFlow()
        .listen((workspaces) {
          if (!mounted) return;
          _workspaces = List<core_proxy.Workspace>.unmodifiable(workspaces);
          _updateTopBarTitle();
        });
    _chatHistoryItemsSubscription = _viewModel.clients.chatRuntimeHolderMain
        .chatHistoryListItemsFlow()
        .listen(
          (histories) {
            if (!mounted) return;
            _chatHistoryItemsById = <String, core_proxy.ChatHistoryListItem>{
              for (final history in histories) history.id: history,
            };
          },
          onError: (Object error, StackTrace stackTrace) {
            debugPrint(
              'Failed to watch chat context labels: $error\n$stackTrace',
            );
          },
        );
    _chatUiCatalogSubscription = ToolPkgCatalogChangeBus.listen(
      _requestChatUiContextRefresh,
    );
    PluginHotReload.revision.addListener(_requestChatUiContextRefresh);
    unawaited(_reloadChatUiContext());
    // Metadata can arrive after the chat row. Core uses the local manifest to
    // activate small downloads or request confirmation for larger downloads.
    _fileSyncPreviewTimer = Timer.periodic(
      const Duration(seconds: 3),
      (_) => unawaited(_checkChatFileDownload()),
    );
    if (!widget.embedded) {
      ChatSelectionTransition.requests.addListener(_onChatSelectionTransition);
      PendingChatDraftHandler.revision.addListener(_consumePendingChatDraft);
      _onChatSelectionTransition();
    }
    _messageController.addListener(_onMessageControllerChanged);
    unawaited(_loadLongPastedTextInputSettings());
    unawaited(_loadAttachmentHostCapabilities());
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (!widget.embedded) _consumePendingChatDraft();
      if (!widget.embedded) {
        unawaited(_recoverLostCameraPhoto());
      }
    });
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _scheduleReplyReceipt();
    if (widget.embedded) {
      _isCurrentMainScreen = false;
      return;
    }
    _topBarController = TopBarScope.of(context);
    _mainLayoutController = MainLayoutScope.of(context);
    final wasCurrent = _isCurrentMainScreen;
    _isCurrentMainScreen = MainScreenActivityScope.isCurrentScreenOf(context);
    if (!wasCurrent && _isCurrentMainScreen) unawaited(_reloadChatUiContext());
    _updateIncomingAttachmentReceiver();
    if (_isCurrentMainScreen) {
      _updateTopBarTitle();
      _scheduleTopBarActionsUpdate();
    } else {
      _topBarController?.clearActions(owner: _topBarActionsOwner);
      _topBarController?.clearTitleContent(owner: _topBarTitleOwner);
      _mainLayoutController?.clearAttachment(owner: _mainLayoutOwner);
      _mainLayoutController?.clearWorkspaceDockDestination(
        owner: _mainLayoutOwner,
      );
    }
  }

  /// Releases chat state and subscriptions.
  @override
  void dispose() {
    _finishChatSyncWait(false);
    IncomingAttachmentService.instance.clearComposer(this);
    _saveCurrentInputDraft();
    ChatSelectionTransition.requests.removeListener(_onChatSelectionTransition);
    PendingChatDraftHandler.revision.removeListener(_consumePendingChatDraft);
    _messageController.removeListener(_onMessageControllerChanged);
    _messageController.dispose();
    _mentionSuggestionController.dispose();
    _inputFocusNode.dispose();
    _emptyWindow.dispose();
    for (final window in _windows.values) {
      window.dispose();
    }
    _messageNavigation.dispose();
    _chatContentDataNotifier.dispose();
    _replyLifecycle.dispose();
    _replySubscription.cancel();
    _chatMessagesNotifier.dispose();
    _toastMessageNotifier.dispose();
    _inputProcessingStateNotifier.dispose();
    _activeReplies?.cancel();
    _currentChatIdSubscription?.cancel();
    _chatSwitchLoadingTimer?.cancel();
    _busyStateCheck?.cancel();
    _fileSyncPreviewTimer?.cancel();
    _toastEventSubscription?.cancel();
    _chatHistoryItemsSubscription?.cancel();
    _workspacesSubscription?.cancel();
    unawaited(_chatUiCatalogSubscription?.cancel());
    PluginHotReload.revision.removeListener(_requestChatUiContextRefresh);
    unawaited(_voiceTargets?.cancel());
    _voiceInput.dispose();
    _topBarController?.clearActions(owner: _topBarActionsOwner);
    _topBarController?.clearTitleContent(owner: _topBarTitleOwner);
    _mainLayoutController?.clearAttachment(owner: _mainLayoutOwner);
    _mainLayoutController?.clearWorkspaceDockDestination(
      owner: _mainLayoutOwner,
    );
    if (_workspaceSession.onOpenRequested == _openWorkspace) {
      _workspaceSession.detachPluginState();
      _workspaceSession.onOpenRequested = null;
    }
    super.dispose();
  }

  /// Reads attachment capabilities from the active runtime's host descriptor.
  Future<void> _loadAttachmentHostCapabilities() async {
    try {
      final descriptor = await _viewModel.clients.servicesRuntimeHostInfoService
          .runtimeHostDescriptor();
      if (!mounted) return;
      setState(
        () => _attachmentHostCapabilities = descriptor.capabilities.toSet(),
      );
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Unable to read attachment host capabilities',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) {
        _showLocalToast(context.l10n.chatAttachmentHostError(error.toString()));
      }
    }
  }

  /// Checks an exact host capability identifier without platform-specific UI logic.
  bool _hasAttachmentHostCapability(String id) =>
      _attachmentHostCapabilities?.lookup(id) != null;

  /// Runs one attachment action and presents its actual failure to the user.
  Future<void> _runAttachmentAction(Future<void> Function() action) async {
    try {
      await action();
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Attachment action failed',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) {
        _showLocalToast(context.l10n.chatAttachmentAddError(error.toString()));
      }
    }
  }

  /// Loads the global long-paste conversion settings used by this chat surface.
  Future<void> _loadLongPastedTextInputSettings() async {
    try {
      await const UserPreferencesManager().loadLongPastedTextInputSettings();
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Unable to load long pasted text preferences',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
    }
  }

  void _consumePendingChatDraft() {
    if (!mounted) {
      return;
    }
    final draft = PendingChatDraftHandler.takePendingDraft();
    if (draft == null || draft.isEmpty) {
      return;
    }
    _messageController.text = draft;
    _messageController.selection = TextSelection.collapsed(
      offset: draft.length,
    );
    _inputFocusNode.requestFocus();
  }

  void _onMessageControllerChanged() {
    final previousValue = _previousMessageInputValue;
    final proposedValue = _messageController.value;
    if (_isApplyingChatDraft) {
      _previousMessageInputValue = proposedValue;
      return;
    }
    final normalization = _normalizeMentionDeletion(
      previousValue,
      proposedValue,
    );
    final acceptedValue = normalization.value;
    if (acceptedValue != proposedValue) {
      _applyMessageControllerValue(acceptedValue);
    }
    if (previousValue.text != acceptedValue.text) _cancelChatSyncWait();
    _previousMessageInputValue = acceptedValue;
    final removedMentionToken = normalization.removedMentionToken;
    if (removedMentionToken != null &&
        !_hasMentionToken(acceptedValue.text, removedMentionToken)) {
      unawaited(
        _removeMentionAttachments(removedMentionToken).catchError((
          Object error,
          StackTrace stackTrace,
        ) {
          ClientLogger.e(
            'Failed to remove mention attachments',
            tag: 'AIChatScreen',
            error: error,
            stackTrace: stackTrace,
          );
        }),
      );
    }
    final settings = UserPreferencesManager.longPastedTextInputSettings.value;
    final insertedText = _insertedTextFromInputChange(
      previousValue: previousValue,
      proposedValue: acceptedValue,
    );
    if (settings.enabled &&
        insertedText != null &&
        insertedText.runes.length > settings.threshold) {
      unawaited(
        _convertLongPastedText(
          previousValue: previousValue,
          proposedValue: acceptedValue,
          chatId: _currentChatId,
        ),
      );
      return;
    }
    _recordMessageInputChange(acceptedValue);
  }

  /// Persists and dispatches one accepted message input editing value.
  void _recordMessageInputChange(TextEditingValue value) {
    _saveInputDraft(value);
    _updateMentionSuggestionState(value);
    unawaited(
      _viewModel
          .dispatchChatInputChanged(
            chatId: _currentChatId,
            text: value.text,
            selectionStart: value.selection.start,
            selectionEnd: value.selection.end,
            attachmentCount: _attachments.length,
          )
          .catchError((Object error, StackTrace stackTrace) {
            ClientLogger.e(
              'chat input change hook failed',
              tag: 'AIChatScreen',
              error: error,
              stackTrace: stackTrace,
            );
          }),
    );
  }

  /// Applies a controller value without re-entering accepted input processing.
  void _applyMessageControllerValue(TextEditingValue value) {
    _isApplyingChatDraft = true;
    try {
      _messageController.value = value;
    } finally {
      _isApplyingChatDraft = false;
    }
  }

  /// Expands a single backspace at a committed mention into full-token deletion.
  _MentionDeletionNormalization _normalizeMentionDeletion(
    TextEditingValue previous,
    TextEditingValue proposed,
  ) {
    if (!previous.selection.isValid ||
        !proposed.selection.isValid ||
        previous.selection.start != previous.selection.end ||
        proposed.selection.start != proposed.selection.end ||
        previous.text.length != proposed.text.length + 1) {
      return _MentionDeletionNormalization(value: proposed);
    }

    final oldCursor = _clampedTextOffset(
      previous.selection.start,
      previous.text.length,
    );
    final newCursor = _clampedTextOffset(
      proposed.selection.start,
      proposed.text.length,
    );
    if (newCursor != oldCursor - 1) {
      return _MentionDeletionNormalization(value: proposed);
    }

    final expectedText = previous.text.replaceRange(newCursor, oldCursor, '');
    if (expectedText != proposed.text) {
      return _MentionDeletionNormalization(value: proposed);
    }

    final mentionToken = findMentionTokenEndingAtCursor(
      previous.text,
      oldCursor,
    );
    if (mentionToken == null) {
      return _MentionDeletionNormalization(value: proposed);
    }

    final removedMentionToken = previous.text
        .substring(mentionToken.start + 1, mentionToken.contentEndExclusive)
        .trim();
    final normalizedText = previous.text.replaceRange(
      mentionToken.start,
      mentionToken.endExclusive,
      '',
    );
    return _MentionDeletionNormalization(
      value: proposed.copyWith(
        text: normalizedText,
        selection: TextSelection.collapsed(offset: mentionToken.start),
        composing: TextRange.empty,
      ),
      removedMentionToken: removedMentionToken.isEmpty
          ? null
          : removedMentionToken,
    );
  }

  /// Clamps an editing offset into the available text range.
  int _clampedTextOffset(int offset, int textLength) {
    if (offset < 0) {
      return 0;
    }
    if (offset > textLength) {
      return textLength;
    }
    return offset;
  }

  /// Updates the visible mention suggestion state from the accepted input.
  void _updateMentionSuggestionState(TextEditingValue value) {
    final activeMention = findActiveMentionTrigger(value);
    if (activeMention == null) {
      _clearMentionSuggestionState();
      return;
    }
    final showsCommands = activeMention.isLeadingSlashCommand(value.text);
    final changed =
        !_showMentionSuggestionPanel ||
        _mentionShowsCommands != showsCommands ||
        _mentionSuggestionTriggerChar != activeMention.triggerChar ||
        _mentionSearchQuery != activeMention.query;
    if (!changed) {
      return;
    }
    void assign() {
      _showMentionSuggestionPanel = true;
      _mentionShowsCommands = showsCommands;
      _mentionSuggestionTriggerChar = activeMention.triggerChar;
      _mentionSearchQuery = activeMention.query;
    }

    if (!mounted) {
      assign();
      return;
    }
    setState(assign);
  }

  /// Clears the active mention suggestion state.
  void _clearMentionSuggestionState() {
    _mentionSuggestionController.resetSelection();
    if (!_showMentionSuggestionPanel &&
        !_mentionShowsCommands &&
        _mentionSuggestionTriggerChar == null &&
        _mentionSearchQuery.isEmpty) {
      return;
    }
    void clear() {
      _showMentionSuggestionPanel = false;
      _mentionShowsCommands = false;
      _mentionSuggestionTriggerChar = null;
      _mentionSearchQuery = '';
    }

    if (!mounted) {
      clear();
      return;
    }
    setState(clear);
  }

  bool _useEnglishSlashCommands() {
    final code = Localizations.localeOf(context).languageCode.toLowerCase();
    return !code.startsWith('zh');
  }

  void _clearComposerCommandInput() {
    _clearMentionSuggestionState();
    final chatId = _currentChatId;
    if (chatId != null) {
      _draftForChat(chatId).value = TextEditingValue.empty;
    }
    _applyMessageControllerValue(TextEditingValue.empty);
    _previousMessageInputValue = TextEditingValue.empty;
  }

  KeyEventResult _handleMentionKeyEvent(KeyEvent event) {
    if (!_showMentionSuggestionPanel ||
        !_mentionSuggestionController.hasItems) {
      return KeyEventResult.ignored;
    }
    if (event is! KeyDownEvent && event is! KeyRepeatEvent) {
      return KeyEventResult.ignored;
    }
    final key = event.logicalKey;
    if (key == LogicalKeyboardKey.arrowDown) {
      _mentionSuggestionController.moveSelection(1);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.arrowUp) {
      _mentionSuggestionController.moveSelection(-1);
      return KeyEventResult.handled;
    }
    if (key == LogicalKeyboardKey.tab) {
      return _mentionSuggestionController.acceptSelected()
          ? KeyEventResult.handled
          : KeyEventResult.ignored;
    }
    if (key == LogicalKeyboardKey.escape) {
      _clearMentionSuggestionState();
      return KeyEventResult.handled;
    }
    return KeyEventResult.ignored;
  }

  bool _handleMentionEnter() {
    if (!_showMentionSuggestionPanel ||
        !_mentionSuggestionController.hasItems) {
      return false;
    }
    return _mentionSuggestionController.acceptSelected();
  }

  Future<void> _selectSlashCommand(
    SlashCommandOption option, {
    bool completeOnly = false,
  }) async {
    if (completeOnly || option.acceptsArguments) {
      if (!_replaceCurrentMentionToken(option.name)) {
        return;
      }
      _clearMentionSuggestionState();
      return;
    }
    _clearComposerCommandInput();
    await _executeSlashCommandOption(option, const <String>[]);
  }

  Future<bool> _tryHandleSubmittedSlashCommand(String trimmedText) async {
    if (!trimmedText.startsWith('/')) {
      return false;
    }
    final body = trimmedText.substring(1).trimLeft();
    if (body.isEmpty) {
      return false;
    }
    final firstWhitespace = body.indexOf(RegExp(r'\s'));
    final commandName =
        (firstWhitespace == -1 ? body : body.substring(0, firstWhitespace))
            .toLowerCase();
    final rest = firstWhitespace == -1
        ? ''
        : body.substring(firstWhitespace + 1).trim();

    final commands = await loadSlashCommandOptions(
      _viewModel,
      useEnglish: _useEnglishSlashCommands(),
    );
    if (!mounted) {
      return true;
    }
    final option = findSlashCommandByName(commands, commandName);
    if (option == null) {
      return false;
    }

    if (!option.acceptsArguments && rest.isNotEmpty) {
      _showLocalToast(
        context.l10n.uiAIChatScreenTryHandleSubmittedSlashCommand(
          (option.usage).toString(),
        ),
      );
      return true;
    }

    final List<String> args;
    if (rest.isEmpty) {
      args = const <String>[];
    } else {
      try {
        args = splitSlashCommandTokens(rest);
      } on FormatException catch (error) {
        _showLocalToast(error.message);
        return true;
      }
    }

    _clearComposerCommandInput();
    await _executeSlashCommandOption(option, args);
    return true;
  }

  Future<void> _executeSlashCommandOption(
    SlashCommandOption option,
    List<String> args,
  ) async {
    switch (option.kind) {
      case SlashCommandKind.builtin:
        await _executeBuiltinSlashCommand(option.builtinId!);
        return;
      case SlashCommandKind.plugin:
        await _executePluginSlashCommand(option, args);
        return;
    }
  }

  Future<void> _executeBuiltinSlashCommand(
    BuiltinSlashCommandId commandId,
  ) async {
    switch (commandId) {
      case BuiltinSlashCommandId.newChat:
        final chatCore = _viewModel.chatCore;
        newChatIntroArmed.value = true;
        try {
          await chatCore.createNewChat(
            setAsCurrentChat: true,
            sourceChatId: null,
            parentChatId: null,
            workspaceId: null,
            input: null,
          );
        } catch (error, stackTrace) {
          newChatIntroArmed.value = false;
          ClientLogger.e(
            'Failed to create new chat from slash command',
            tag: 'AIChatScreen',
            error: error,
            stackTrace: stackTrace,
          );
          if (mounted) {
            _showLocalToast(
              context.l10n.uiAIChatScreenExecuteBuiltinSlashCommand(
                (error).toString(),
              ),
            );
          }
        }
        return;
      case BuiltinSlashCommandId.undo:
        _undoLastUserMessage();
        return;
      case BuiltinSlashCommandId.compact:
        final chatId = _activeChatIdForMessageAction();
        if (chatId == null) {
          _showLocalToast(context.l10n.chatPleaseCreateNewChat);
          return;
        }
        await _compactCurrentChat(chatId);
        return;
      case BuiltinSlashCommandId.fork:
        final chatId = _activeChatIdForMessageAction();
        if (chatId == null) {
          _showLocalToast(context.l10n.chatPleaseCreateNewChat);
          return;
        }
        await _forkCurrentChat();
        return;
      case BuiltinSlashCommandId.exportChat:
        final chatId = _activeChatIdForMessageAction();
        if (chatId == null) {
          _showLocalToast(context.l10n.chatPleaseCreateNewChat);
          return;
        }
        await _exportCurrentChatJson(chatId);
        return;
      case BuiltinSlashCommandId.terminal:
        _workspaceSession.requestOpenTerminal();
        return;
      case BuiltinSlashCommandId.mcp:
        await showEnabledMcpServersDialog(
          context: context,
          clients: _viewModel.clients,
        );
        return;
      case BuiltinSlashCommandId.model:
        await _openModelSelectorDialog();
        return;
    }
  }

  void _undoLastUserMessage() {
    final chatId = _activeChatIdForMessageAction();
    if (chatId == null) {
      _showLocalToast(context.l10n.chatPleaseCreateNewChat);
      return;
    }
    if (_isQueueBlocked) {
      _showLocalToast(context.l10n.uiAIChatScreenUndoLastUserMessage);
      return;
    }
    if (_hasNewerDisplayHistory) {
      _showLocalToast(context.l10n.uiAIChatScreenUndoLastUserMessage2);
      return;
    }
    int? lastUserTimestamp;
    for (var i = _messages.length - 1; i >= 0; i -= 1) {
      if (_messages[i].sender == 'user') {
        lastUserTimestamp = _messages[i].timestamp;
        break;
      }
    }
    if (lastUserTimestamp == null) {
      _showLocalToast(context.l10n.uiAIChatScreenUndoLastUserMessage3);
      return;
    }
    _requestRollbackToMessage(lastUserTimestamp);
  }

  Future<void> _compactCurrentChat(String chatId) async {
    if (_isQueueBlocked) {
      _showLocalToast(
        context.l10n.uiAIChatScreenCompactCurrentChat,
        chatId: chatId,
      );
      return;
    }
    try {
      final compacted = await _viewModel.compactChat(chatId);
      if (!mounted) {
        return;
      }
      _showLocalToast(
        compacted
            ? context.l10n.uiAIChatScreenCompactCurrentChat2
            : context.l10n.uiChatContextStatsTopBarButtonTriggerCompaction,
        chatId: chatId,
      );
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to compact conversation from slash command',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) {
        _showLocalToast(chatCompactionFailure(context.l10n, error), chatId: chatId);
      }
    }
  }

  Future<void> _forkCurrentChat() async {
    if (_hasNewerDisplayHistory) {
      _showLocalToast(context.l10n.uiAIChatScreenForkCurrentChat);
      return;
    }
    if (_messages.isEmpty) {
      _showLocalToast(context.l10n.uiAIChatScreenForkCurrentChat2);
      return;
    }
    try {
      await _createBranch(_messages.last.timestamp);
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to fork conversation from slash command',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) {
        _showLocalToast(
          context.l10n.uiAIChatScreenForkCurrentChat3((error).toString()),
        );
      }
    }
  }

  Future<void> _exportCurrentChatJson(String chatId) async {
    try {
      final rawJson = await _viewModel.clients.chatRuntimeHolderMain
          .exportChatHistoriesToJson();
      final decoded = jsonDecode(rawJson);
      if (decoded is! Map<String, dynamic>) {
        throw const FormatException('Unexpected chat export payload');
      }
      final rawChats = decoded['chats'];
      Map<String, dynamic>? matchedChat;
      if (rawChats is List) {
        for (final entry in rawChats) {
          if (entry is Map && entry['id']?.toString() == chatId) {
            matchedChat = Map<String, dynamic>.from(entry);
            break;
          }
        }
      }
      if (matchedChat == null) {
        if (mounted) {
          _showLocalToast(context.l10n.uiAIChatScreenExportCurrentChatJson);
        }
        return;
      }

      final workspaceId = matchedChat['workspaceId']?.toString();
      final matchedWorkspaces = <Map<String, dynamic>>[];
      final rawWorkspaces = decoded['workspaces'];
      if (workspaceId != null &&
          workspaceId.isNotEmpty &&
          rawWorkspaces is List) {
        for (final entry in rawWorkspaces) {
          if (entry is Map && entry['id']?.toString() == workspaceId) {
            matchedWorkspaces.add(Map<String, dynamic>.from(entry));
          }
        }
      }

      final archive = <String, dynamic>{
        if (decoded.containsKey('archiveType'))
          'archiveType': decoded['archiveType'],
        if (decoded.containsKey('formatVersion'))
          'formatVersion': decoded['formatVersion'],
        if (decoded.containsKey('exportedAt'))
          'exportedAt': decoded['exportedAt'],
        'workspaces': matchedWorkspaces,
        'chats': <Map<String, dynamic>>[matchedChat],
      };
      final formattedJson = const JsonEncoder.withIndent('  ').convert(archive);
      final safeId = chatId.replaceAll(RegExp(r'[^a-zA-Z0-9_-]'), '_');
      final savedPath = await FileSaveService.saveBytes(
        bytes: Uint8List.fromList(utf8.encode(formattedJson)),
        name: 'operit-chat-$safeId.json',
        mimeType: 'application/json',
        acceptedTypeGroups: const <XTypeGroup>[
          XTypeGroup(label: 'JSON', extensions: <String>['json']),
        ],
      );
      if (savedPath != null && savedPath.trim().isNotEmpty && mounted) {
        _showLocalToast(context.l10n.savedTo(savedPath));
      }
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to export current chat from slash command',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) {
        _showLocalToast(
          context.l10n.uiAIChatScreenExportCurrentChatJson2((error).toString()),
        );
      }
    }
  }

  Future<void> _openModelSelectorDialog() {
    final maxDialogHeight = (MediaQuery.sizeOf(context).height * 0.72).clamp(
      280.0,
      440.0,
    );
    return showDialog<void>(
      context: context,
      builder: (dialogContext) => Dialog(
        backgroundColor: Colors.transparent,
        elevation: 0,
        insetPadding: const EdgeInsets.all(24),
        child: SizedBox(
          width: 300,
          child: ConstrainedBox(
            constraints: BoxConstraints(maxHeight: maxDialogHeight),
            child: AgentModelSelectorPopup(
              viewModel: _viewModel,
              currentChatId: _currentChatId,
              onDismiss: () => Navigator.of(dialogContext).pop(),
              onModelChanged: (modelId, {providerTypeId, providerName}) {},
            ),
          ),
        ),
      ),
    );
  }

  Future<void> _executePluginSlashCommand(
    SlashCommandOption option,
    List<String> args,
  ) async {
    try {
      final result = await _viewModel.clients.application.runCoreCommand(
        args: <String>['plugin', 'exec', option.name, ...args],
      );
      if (!mounted) {
        return;
      }
      if (result is! Map<Object?, Object?>) {
        throw StateError('Invalid core command output');
      }
      final stderr = result['stderr']?.toString().trim() ?? '';
      final stdout = result['stdout']?.toString().trim() ?? '';
      final output = stderr.isNotEmpty ? stderr : stdout;
      if (output.isEmpty) {
        _showLocalToast(
          context.l10n.uiAIChatScreenExecutePluginSlashCommand(
            (option.name).toString(),
          ),
        );
        return;
      }
      if (!output.contains('\n') && output.length <= 100) {
        _showLocalToast(output);
        return;
      }
      await _showSlashCommandOutputDialog(
        title: '/${option.name}',
        content: output,
      );
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to run plugin slash command /${option.name}',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) {
        _showLocalToast(
          context.l10n.uiAIChatScreenExecutePluginSlashCommand2(
            (option.name).toString(),
            (error).toString(),
          ),
        );
      }
    }
  }

  Future<void> _showSlashCommandOutputDialog({
    required String title,
    required String content,
  }) {
    final l10n = context.l10n;
    return showDialog<void>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: Text(title),
        content: SizedBox(
          width: 520,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxHeight: 400),
            child: SingleChildScrollView(
              child: SelectableText(
                content,
                style: Theme.of(dialogContext).textTheme.bodyMedium,
              ),
            ),
          ),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () {
              unawaited(Clipboard.setData(ClipboardData(text: content)));
              _showLocalToast(context.l10n.attachmentCopied);
            },
            child: Text(context.l10n.workspaceFileCopy),
          ),
          FilledButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: Text(l10n.close),
          ),
        ],
      ),
    );
  }

  /// Replaces the active mention token with the selected token text.
  bool _replaceCurrentMentionToken(String token) {
    final trimmedToken = token.trim();
    if (trimmedToken.isEmpty) {
      return false;
    }

    final current = _messageController.value;
    final activeMention = findActiveMentionTrigger(current);
    if (activeMention == null) {
      return false;
    }
    final text = current.text;
    final cursor = _clampedTextOffset(current.selection.start, text.length);
    final before = text.substring(0, activeMention.triggerIndex);
    final after = text.substring(cursor);
    final insertion = StringBuffer()
      ..write(activeMention.triggerChar)
      ..write(trimmedToken);
    if (after.isEmpty || !isMentionWhitespace(after.substring(0, 1))) {
      insertion.write(' ');
    }
    final insertedText = insertion.toString();
    final nextText = before + insertedText + after;
    _messageController.value = TextEditingValue(
      text: nextText,
      selection: TextSelection.collapsed(
        offset: before.length + insertedText.length,
      ),
      composing: TextRange.empty,
    );
    _inputFocusNode.requestFocus();
    return true;
  }

  /// Selects a package suggestion from the active mention panel.
  Future<void> _selectMentionPackage(String packageName) async {
    final trimmedPackageName = packageName.trim();
    if (trimmedPackageName.isEmpty) {
      return;
    }
    if (!_replaceCurrentMentionToken(trimmedPackageName)) {
      return;
    }
    _clearMentionSuggestionState();
    final attachmentPath = '$_packageAttachmentPrefix$trimmedPackageName';
    await _handleSpecialAttachment(attachmentPath);
    if (!_hasMentionToken(_messageController.text, trimmedPackageName)) {
      await _removeAttachment(attachmentPath);
    }
  }

  /// Selects a workspace entry suggestion from the active mention panel.
  Future<void> _selectMentionWorkspaceEntry(String relativePath) async {
    final normalizedRelativePath = _normalizeWorkspaceMentionPath(relativePath);
    if (normalizedRelativePath.isEmpty) {
      return;
    }
    if (!_replaceCurrentMentionToken(normalizedRelativePath)) {
      return;
    }
    _clearMentionSuggestionState();
    final attachmentPath =
        '$_workspaceMentionAttachmentPrefix$normalizedRelativePath';
    await _handleSpecialAttachment(attachmentPath);
    if (!_hasMentionToken(_messageController.text, normalizedRelativePath)) {
      await _removeAttachment(attachmentPath);
    }
  }

  /// Removes package and workspace attachments linked to one mention token.
  Future<void> _removeMentionAttachments(String token) async {
    final trimmedToken = token.trim();
    if (trimmedToken.isEmpty) {
      return;
    }
    await _viewModel.removeAttachment('$_packageAttachmentPrefix$trimmedToken');
    await _viewModel.removeAttachment(
      '$_workspaceMentionAttachmentPrefix$trimmedToken',
    );
    await _refreshAttachments();
  }

  /// Reports whether the text still has an exact mention token.
  bool _hasMentionToken(String text, String token) {
    final trimmedToken = token.trim();
    if (trimmedToken.isEmpty) {
      return false;
    }
    for (final mentionToken in findMentionTokens(text)) {
      final value = text.substring(
        mentionToken.start + 1,
        mentionToken.contentEndExclusive,
      );
      if (value == trimmedToken) {
        return true;
      }
    }
    return false;
  }

  /// Normalizes a workspace mention path for the input token and attachment id.
  String _normalizeWorkspaceMentionPath(String relativePath) {
    var normalizedPath = relativePath.trim().replaceAll(r'\', '/');
    while (normalizedPath.startsWith('/')) {
      normalizedPath = normalizedPath.substring(1);
    }
    while (normalizedPath.endsWith('/')) {
      normalizedPath = normalizedPath.substring(0, normalizedPath.length - 1);
    }
    return normalizedPath;
  }

  /// Converts a verified long clipboard insertion into a text attachment.
  Future<void> _convertLongPastedText({
    required TextEditingValue previousValue,
    required TextEditingValue proposedValue,
    required String? chatId,
  }) async {
    try {
      final clipboardData = await Clipboard.getData(Clipboard.kTextPlain);
      final clipboardText = clipboardData?.text;
      if (clipboardText == null) {
        _recordDeferredMessageInputChange(chatId, proposedValue);
        return;
      }
      final pastedText = _pastedTextFromClipboard(
        previousValue: previousValue,
        proposedValue: proposedValue,
        clipboardText: clipboardText,
      );
      if (pastedText == null) {
        _recordDeferredMessageInputChange(chatId, proposedValue);
        return;
      }
      if (!_matchesPendingLongPaste(chatId, proposedValue)) {
        return;
      }
      await _viewModel.attachPastedText(pastedText);
      if (!_matchesPendingLongPaste(chatId, proposedValue)) {
        return;
      }
      try {
        await _refreshAttachments();
      } catch (error, stackTrace) {
        ClientLogger.e(
          'Unable to refresh attachments after converting pasted text',
          tag: 'AIChatScreen',
          error: error,
          stackTrace: stackTrace,
        );
      }
      if (!_matchesPendingLongPaste(chatId, proposedValue)) {
        return;
      }
      _isApplyingChatDraft = true;
      _messageController.value = previousValue;
      _isApplyingChatDraft = false;
      _previousMessageInputValue = previousValue;
      _recordMessageInputChange(previousValue);
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Unable to convert pasted text to an attachment',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      _recordDeferredMessageInputChange(chatId, proposedValue);
    }
  }

  /// Records a deferred input update while it still belongs to the active chat.
  void _recordDeferredMessageInputChange(
    String? chatId,
    TextEditingValue proposedValue,
  ) {
    if (_matchesPendingLongPaste(chatId, proposedValue)) {
      _recordMessageInputChange(proposedValue);
    }
  }

  /// Checks whether a long-paste conversion still targets the active editor value.
  bool _matchesPendingLongPaste(
    String? chatId,
    TextEditingValue proposedValue,
  ) {
    return mounted &&
        _currentChatId == chatId &&
        _messageController.value == proposedValue;
  }

  void _saveCurrentInputDraft() {
    _saveInputDraft(_messageController.value);
  }

  /// Stores one editing value as the active chat's current draft.
  void _saveInputDraft(TextEditingValue value) {
    _draftForChat(_currentChatId).value = value;
  }

  void _restoreInputDraftForChat(String? chatId) {
    final value = _inputDraftsByChatId[chatId]?.value ?? TextEditingValue.empty;
    _attachments = const [];
    unawaited(
      _refreshAttachments().catchError((Object error, StackTrace stackTrace) {
        ClientLogger.e(
          'Failed to load chat draft attachments',
          tag: 'AIChatScreen',
          error: error,
          stackTrace: stackTrace,
        );
      }),
    );
    _isApplyingChatDraft = true;
    _messageController.value = value;
    _isApplyingChatDraft = false;
    _showMentionSuggestionPanel = false;
    _mentionSuggestionTriggerChar = null;
    _mentionSearchQuery = '';
  }

  bool get _isQueueBlocked {
    return _loading || _inputProcessingState.isProcessing;
  }

  /// Enqueues the current draft in the Rust-owned queue for the active chat.
  void _enqueueDraftToPendingQueue() {
    unawaited(_enqueueDraftToPendingQueueInRuntime());
  }

  /// Commits the current draft to the Rust-owned queue without losing a changed draft.
  Future<void> _enqueueDraftToPendingQueueInRuntime() async {
    final draftText = _messageController.text.trim();
    final chatId = _currentChatId;
    if (_pendingQueueEnqueueInFlight ||
        _waitingSendInFlight ||
        (draftText.isEmpty && _attachments.isEmpty) ||
        chatId == null) {
      return;
    }
    _pendingQueueEnqueueInFlight = true;
    final submittedAttachments = _attachments;
    final reply = _replyToMessage;
    try {
      await _viewModel.enqueuePendingQueueMessage(
        chatId: chatId,
        messageText: draftText,
        attachments: submittedAttachments,
        replyToMessage: reply,
      );
      _clearSubmittedDraft(chatId, draftText, reply: reply);
      if (!mounted || _currentChatId != chatId) {
        return;
      }
      await _refreshAttachments();
      if (!mounted || _currentChatId != chatId) {
        return;
      }
      _showLocalToast(context.l10n.chatQueueAdded);
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to enqueue pending chat message',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
    } finally {
      _pendingQueueEnqueueInFlight = false;
    }
  }

  /// Clears only the draft version accepted by Core, preserving newer typing.
  void _clearSubmittedDraft(
    String chatId,
    String submittedText, {
    ChatUiMessage? reply,
  }) {
    final savedDraft = _inputDraftsByChatId[chatId];
    savedDraft?.clearReplyIfUnchanged(reply);
    if (savedDraft != null && savedDraft.value.text.trim() == submittedText) {
      savedDraft.value = TextEditingValue.empty;
    }
    if (!mounted || _currentChatId != chatId) {
      return;
    }
    if (_messageController.text.trim() == submittedText) {
      _clearMentionSuggestionState();
      _messageController.clear();
    }
  }

  /// Deletes one message from the Rust-owned queue for the active chat.
  void _deletePendingQueueMessage(int id) {
    unawaited(_deletePendingQueueMessageInRuntime(id));
  }

  /// Applies a pending-message deletion through the chat runtime.
  Future<void> _deletePendingQueueMessageInRuntime(int id) async {
    final chatId = _currentChatId;
    if (chatId == null) {
      return;
    }
    try {
      await _viewModel.deletePendingQueueMessage(chatId: chatId, messageId: id);
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to delete pending chat message',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
    }
  }

  /// Moves one Rust-owned queue item into the input editor for the active chat.
  void _editPendingQueueMessage(int id) {
    unawaited(_editPendingQueueMessageInRuntime(id));
  }

  /// Atomically takes a queue item before placing it in the active input editor.
  Future<void> _editPendingQueueMessageInRuntime(int id) async {
    final chatId = _currentChatId;
    if (chatId == null) {
      return;
    }
    try {
      final item = await _viewModel.takePendingQueueMessage(
        chatId: chatId,
        messageId: id,
        toComposer: true,
      );
      if (item == null) {
        return;
      }
      // Core has already restored the attachments to this chat. Complete that
      // same draft even if the user navigated away during the call.
      final draft = _draftForChat(chatId);
      final visible = mounted && _currentChatId == chatId;
      final existing = visible ? _messageController.text : draft.value.text;
      final text = [item.text, existing].where((s) => s.isNotEmpty).join('\n');
      draft.reply = item.replyToMessage ?? draft.reply;
      draft.value = TextEditingValue(
        text: text,
        selection: TextSelection.collapsed(offset: item.text.length),
      );
      if (!visible) return;
      _messageController.value = draft.value;
      _inputFocusNode.requestFocus();
      if (item.attachments.isNotEmpty) await _refreshAttachments();
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to edit pending chat message',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
    }
  }

  Future<void> _withdrawWaitingMessage(String? chatId, int id) async {
    if (chatId == null || chatId != _currentChatId) return;
    try {
      if (await _viewModel.withdrawWaitingMessage(chatId, id) &&
          mounted &&
          _currentChatId == chatId) {
        _showLocalToast(context.l10n.chatQueueAdded);
      }
    } catch (error) {
      if (mounted) _showLocalToast(error.toString(), chatId: chatId);
    }
  }

  void _sendPendingQueueMessage(int id) {
    unawaited(
      _submitQueueItem(
        id,
        _isQueueBlocked
            ? _QueuedMessageSendMode.wait
            : _QueuedMessageSendMode.automatic,
      ),
    );
  }

  /// The first request to claim an item owns its delivery, even across chat switches.
  Future<void> _submitQueueItem(int id, _QueuedMessageSendMode mode) async {
    final chatId = _currentChatId;
    if (chatId == null) return;
    try {
      final item = await _viewModel.takePendingQueueMessage(
        chatId: chatId,
        messageId: id,
      );
      if (item != null) await _sendQueuedItemNow(chatId, item, mode);
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to submit pending chat message',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) _showLocalToast(error.toString(), chatId: chatId);
    }
  }

  /// Runs queue submission hooks and sends the item to its owning chat.
  Future<void> _sendQueuedItemNow(
    String queueChatId,
    PendingQueueMessageItem item,
    _QueuedMessageSendMode mode,
  ) async {
    var accepted = false;
    try {
      final decision = await _viewModel.prepareQueuedSubmission(
        queueChatId,
        item,
      );
      final blocked = decision?.action == chatInputActionBlock;
      final consumed = decision?.action == chatInputActionConsume;
      final notice = decision?.message;
      if (mounted &&
          notice != null &&
          notice.trim().isNotEmpty &&
          (blocked || consumed || decision!.timedOut)) {
        _showLocalToast(notice, chatId: queueChatId);
      }
      if (blocked || consumed) {
        accepted = consumed;
        return;
      }
      final text =
          (decision?.action == chatInputActionReplace
                  ? decision?.text ?? item.text
                  : item.text)
              .trim();
      if (text.isEmpty && item.attachments.isEmpty) return;
      switch (mode) {
        case _QueuedMessageSendMode.wait:
          await _viewModel.waitForToolMessage(
            chatId: queueChatId,
            messageText: text,
            attachments: item.attachments,
            replyToMessage: item.replyToMessage,
            fromComposer: false,
          );
        case _QueuedMessageSendMode.automatic:
          await _viewModel.sendUserMessage(
            text,
            chatIdOverride: queueChatId,
            attachments: item.attachments,
            fromComposer: false,
            replyToMessage: item.replyToMessage,
          );
      }
      accepted = true;
    } finally {
      if (!accepted) {
        await _viewModel.restorePendingQueueMessage(
          chatId: queueChatId,
          message: item,
        );
      }
    }
  }

  /// Persists the pending-queue expanded state through the chat runtime.
  void _setPendingQueueExpanded(bool expanded) {
    unawaited(_setPendingQueueExpandedInRuntime(expanded));
  }

  /// Applies a queue-expansion change to the currently active chat.
  Future<void> _setPendingQueueExpandedInRuntime(bool expanded) async {
    final chatId = _currentChatId;
    if (chatId == null) {
      return;
    }
    try {
      await _viewModel.setPendingQueueExpanded(
        chatId: chatId,
        isExpanded: expanded,
      );
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to update pending queue expanded state',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
    }
  }

  void _showLocalToast(String message, {String? chatId}) {
    if (!mounted || message.trim().isEmpty) {
      return;
    }
    final labeledMessage = _withChatContext(
      message,
      chatId: chatId ?? _currentChatId,
    );
    _toastMessage = labeledMessage;
    _toastMessageNotifier.value = labeledMessage;
  }

  /// Resolves notice labels only from the conversation that produced the notice.
  String _withChatContext(String message, {required String? chatId}) {
    final displayMessage =
        chatCompactionMessage(context.l10n, message) ?? message;
    final history = chatId == null ? null : _chatHistoryItemsById[chatId];
    return chatToastMessage(
      displayMessage,
      chatId: chatId,
      projectName: history?.workspaceName,
      groupName: history?.group,
      chatTitle:
          history?.title ??
          (chatId == _currentChatId ? _currentChatTitle : null),
      fallbackProjectName: chatId == _currentChatId
          ? _getBoundWorkspaceName() ??
                context.l10n.uiDrawerContentWorkspaceLabel
          : context.l10n.uiDrawerContentWorkspaceLabel,
    );
  }

  /// Publishes a composer snapshot only while its requesting chat remains selected.
  Future<void> _refreshAttachments() async {
    final chatId = _currentChatId;
    final attachments = await _viewModel.attachments(chatId);
    if (!mounted || _currentChatId != chatId) {
      return;
    }
    _applyComposerAttachments(attachments);
  }

  /// Keep a waiting send intact when the initial attachment read changes nothing.
  void _applyComposerAttachments(List<AttachmentInfo> attachments) {
    if (!listEquals(_attachments, attachments)) _finishChatSyncWait(false);
    _attachments = attachments;
    _publishChatContentData();
  }

  /// Selects only image metadata and streams content into the receiving Host.
  Future<void> _handleAttachImage() =>
      _handleSelectedAttachments(imagesOnly: true);

  /// Selects file metadata without materializing complete files in the picker.
  Future<void> _handleAttachFile() => _handleSelectedAttachments();

  Future<void> _handleSelectedAttachments({bool imagesOnly = false}) async {
    var files = <SelectedFileInput>[];
    final chatId = _currentChatId;
    try {
      files = await SelectedFileInput.pick(imagesOnly: imagesOnly);
      for (final file in files) {
        if (!mounted || _currentChatId != chatId) break;
        await _viewModel.attachSelectedFile(
          file,
          expectedChatId: chatId,
          isCancelled: () => !mounted || _currentChatId != chatId,
        );
      }
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to upload selected attachment',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) {
        _showLocalToast(
          context.l10n.chatAttachmentAddError(error.toString()),
          chatId: chatId,
        );
      }
    } finally {
      // Also release later selections if an upload fails or the screen is closed.
      for (final file in files) {
        try {
          await file.close();
        } catch (error) {
          ClientLogger.e(
            'Failed to close selected attachment',
            tag: 'AIChatScreen',
            error: error,
          );
        }
      }
      if (mounted) await _refreshAttachments();
    }
  }

  Future<void> _handleAttachmentPaths(List<String> paths) async {
    final chatId = _currentChatId;
    for (final path in paths) {
      if (!mounted || _currentChatId != chatId) break;
      final input = await SelectedFileInput.fromXFile(XFile(path));
      await _viewModel.attachSelectedFile(
        input,
        expectedChatId: chatId,
        isCancelled: () => !mounted || _currentChatId != chatId,
      );
    }
    await _refreshAttachments();
  }

  /// Binds external delivery only after the selected main conversation is ready.
  void _updateIncomingAttachmentReceiver() {
    if (widget.embedded ||
        !_isCurrentMainScreen ||
        _isPreparingChatSwitch ||
        _currentChatId == null ||
        _requestedChatFlowChatId != _currentChatId ||
        _chatFlowError != null) {
      IncomingAttachmentService.instance.clearComposer(this);
      return;
    }
    IncomingAttachmentService.instance.installComposer(
      this,
      _handleIncomingFiles,
    );
  }

  /// Attaches a share batch to the captured conversation using the drop upload path.
  Future<void> _handleIncomingFiles(List<SelectedFileInput> files) async {
    final chatId = _currentChatId;
    final generation = _chatSelectionGeneration;

    /// Cancels the captured batch when its owning surface or selection expires.
    bool cancelled() => !mounted || generation != _chatSelectionGeneration;
    for (final file in files) {
      try {
        await _viewModel.attachSelectedFile(
          file,
          expectedChatId: chatId,
          isCancelled: cancelled,
        );
      } catch (error, stack) {
        ClientLogger.e(
          'Failed to attach shared file ${file.name}',
          tag: 'AIChatScreen',
          error: error,
          stackTrace: stack,
        );
        if (mounted) {
          _showLocalToast(
            context.l10n.chatAttachmentFileError(file.name, error.toString()),
          );
        }
      }
    }
    if (mounted) await _refreshAttachments();
  }

  /// Adds pasted image payloads to the current attachment list.
  Future<void> _handlePastedImages(
    List<PastedImageAttachmentPayload> images,
  ) async {
    for (final image in images) {
      await _viewModel.attachPastedImage(image);
    }
    await _refreshAttachments();
  }

  /// Adds a runtime-owned special attachment through the shared chat boundary.
  Future<void> _handleSpecialAttachment(String filePath) async {
    await _viewModel.handleAttachment(filePath);
    await _refreshAttachments();
  }

  Future<void> _handleAttachPackage(String packageName) {
    return _handleSpecialAttachment('package_attach:$packageName');
  }

  Future<void> _handleAttachWorkspaceFile(String relativePath) {
    final normalizedRelativePath = _normalizeWorkspaceMentionPath(relativePath);
    if (normalizedRelativePath.isEmpty) {
      return Future<void>.value();
    }
    return _handleSpecialAttachment(
      '$_workspaceMentionAttachmentPrefix$normalizedRelativePath',
    );
  }

  /// Recovers the camera result after Android recreates the activity/process.
  Future<void> _recoverLostCameraPhoto() async {
    if (_cameraRequestInFlight) return;
    _cameraRequestInFlight = true;
    try {
      final response = await ImagePickerPlatform.instance.getLostData();
      if (!mounted || response.isEmpty) return;
      if (response.exception != null) throw response.exception!;
      final files =
          response.files ??
          (response.file == null ? <XFile>[] : <XFile>[response.file!]);
      await _handleCapturedPhotos(files);
    } on UnimplementedError {
      // Some picker implementations have no interrupted-capture recovery.
    } on MissingPluginException {
      // No picker is registered on this host.
    } catch (error, stackTrace) {
      _reportCameraError(error, stackTrace);
    } finally {
      _cameraRequestInFlight = false;
    }
  }

  void _reportCameraError(Object error, StackTrace stackTrace) {
    ClientLogger.e(
      'Failed to capture or recover camera photo',
      tag: 'AIChatScreen',
      error: error,
      stackTrace: stackTrace,
    );
    if (!mounted) return;
    final fallback = context.l10n.attachmentCameraUnavailable;
    _showLocalToast(
      error is PlatformException ? error.message ?? fallback : fallback,
    );
  }

  /// Streams captured photos after inspecting only a bounded image header.
  Future<void> _handleCapturedPhotos(List<XFile> files) async {
    final chatId = _currentChatId;
    for (final file in files) {
      if (!mounted || _currentChatId != chatId) return;
      final header = await file.openRead(0, 32).first;
      final mimeType =
          lookupMimeType(file.name, headerBytes: header) ??
          file.mimeType ??
          'image/jpeg';
      if (!mimeType.startsWith('image/')) {
        throw StateError('Camera returned a non-image file');
      }
      final input = await SelectedFileInput.fromXFile(
        file,
        name:
            'camera_${DateTime.now().microsecondsSinceEpoch}.${extensionFromMime(mimeType)}',
        mimeType: mimeType,
      );
      await _viewModel.attachSelectedFile(
        input,
        expectedChatId: chatId,
        isCancelled: () => !mounted || _currentChatId != chatId,
      );
    }
    if (mounted) await _refreshAttachments();
  }

  Future<void> _handleTakePhoto() async {
    if (_cameraRequestInFlight) return;
    _cameraRequestInFlight = true;
    try {
      final file = await ImagePickerPlatform.instance.getImageFromSource(
        source: ImageSource.camera,
      );
      if (mounted && file != null) {
        await _handleCapturedPhotos([file]);
      }
    } catch (error, stackTrace) {
      _reportCameraError(error, stackTrace);
    } finally {
      _cameraRequestInFlight = false;
    }
  }

  /// Checks both chat identity and selection generation for one open presentation.
  bool _isPluginAttachmentRequestCurrent(ChatAttachmentRequest request) {
    return mounted &&
        request.isCurrent(
          currentChatId: _currentChatId,
          requestedChatId: _requestedChatFlowChatId,
          currentSelectionGeneration: _chatSelectionGeneration,
          switching: _isPreparingChatSwitch,
        );
  }

  /// Registers validated generic text or committed files for the requesting chat.
  Future<void> _handlePluginAttachment(
    Object? value,
    String? expectedChatId,
    ChatAttachmentRequest request,
  ) async {
    if (expectedChatId != request.chatId ||
        !_isPluginAttachmentRequestCurrent(request)) {
      throw StateError(
        'The attachment presentation belongs to an expired chat selection.',
      );
    }
    final attachment = ChatAttachmentResult.fromPresentationValue(value);
    try {
      switch (attachment) {
        case ChatUiTextAttachment():
          final bytes = Uint8List.fromList(utf8.encode(attachment.content));
          await _viewModel.attachSelectedFile(
            SelectedFileInput.fromStream(
              name: attachment.name,
              byteLength: bytes.length,
              mimeType: attachment.mediaType,
              stream: Stream<Uint8List>.value(bytes),
            ),
            expectedChatId: request.chatId,
            isCancelled: () => !_isPluginAttachmentRequestCurrent(request),
          );
        case ChatUiFileAttachment():
          await _viewModel.clients.chatRuntimeHolderMain.attachUploadedFile(
            attachment: attachment.attachment,
            expectedChatId: request.chatId,
          );
      }
      if (_isPluginAttachmentRequestCurrent(request)) {
        await _refreshAttachments();
      }
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to attach plugin contribution',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      rethrow;
    }
  }

  /// Adds document context through the same draft attachment path as pasted text.
  Future<void> _attachWorkspaceFileQuote(String fileName, String text) async {
    final chatId = _currentChatId;
    if (chatId == null) return;
    final request = ChatAttachmentRequest(
      chatId: chatId,
      chatSelectionGeneration: _chatSelectionGeneration,
    );
    if (!_isPluginAttachmentRequestCurrent(request)) return;
    final label = context.l10n.uiAIChatScreenAttachWorkspaceFileQuote;
    try {
      await _viewModel.attachPastedText('$label: $fileName\n\n$text');
      if (!_isPluginAttachmentRequestCurrent(request)) return;
      final attachments = await _viewModel.attachments(chatId);
      if (_isPluginAttachmentRequestCurrent(request)) {
        _applyComposerAttachments(attachments);
      }
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to attach workspace selection',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      if (_isPluginAttachmentRequestCurrent(request)) {
        _showLocalToast(
          AppLocalizationContext
              .current
              .uiAIChatScreenAttachWorkspaceFileQuote2,
        );
      }
    }
  }

  Future<void> _removeAttachment(String filePath) async {
    await _viewModel.removeAttachment(filePath);
    await _refreshAttachments();
  }

  void _previewAttachment(AttachmentInfo attachment) {
    showDialog<void>(
      context: context,
      barrierColor: Colors.transparent,
      builder: (dialogContext) => AttachmentViewerDialog(
        visible: true,
        attachment: ChatAttachment(
          id: attachment.filePath,
          filename: attachment.fileName,
          mimeType: attachment.mimeType,
          size: attachment.fileSize,
          content: attachment.content,
          path: attachment.vfsPath ?? attachment.filePath,
          nodeId: attachment.nodeId,
        ),
        onDismiss: () => Navigator.of(dialogContext).pop(),
      ),
    );
  }

  void _watchToastEvent() {
    _toastEventSubscription?.cancel();
    _toastEventSubscription = _viewModel.watchToastEvent().listen(
      (event) {
        if (!mounted || event == null || event.message.trim().isEmpty) {
          return;
        }
        final labeledMessage = _withChatContext(
          event.message,
          chatId: event.chatId ?? _currentChatId,
        );
        _toastMessage = labeledMessage;
        _toastMessageNotifier.value = labeledMessage;
      },
      onError: (Object error, StackTrace stackTrace) {
        debugPrint('Failed to watch toast event: $error\n$stackTrace');
      },
    );
  }

  void _dismissToast() {
    if (mounted) {
      _toastMessage = null;
      _toastMessageNotifier.value = null;
    }
    _viewModel.clearToastEvent().catchError((
      Object error,
      StackTrace stackTrace,
    ) {
      debugPrint('Failed to clear toast event: $error\n$stackTrace');
    });
  }

  /// Opens the independent chat-scoped message and state streams for this surface.
  void _watchChatFlows() {
    _currentChatIdSubscription?.cancel();
    _currentChatIdSubscription = _viewModel
        .watchCurrentChatId()
        .distinct()
        .listen(_bindChatFlows, onError: _handleChatFlowError);
  }

  // Retain message data only. A live stream belongs to its original binding.
  ChatUiMessage _snapshotMessage(ChatUiMessage row) {
    if (row.contentStream == null) return row;
    return core_proxy.ChatMessage(
      sender: row.sender,
      parts: row.parts,
      timestamp: row.timestamp,
      roleName: row.roleName,
      pluginExtensions: row.pluginExtensions,
      selectedVariantIndex: row.selectedVariantIndex,
      variantCount: row.variantCount,
      provider: row.provider,
      modelName: row.modelName,
      inputTokens: row.inputTokens,
      outputTokens: row.outputTokens,
      cachedInputTokens: row.cachedInputTokens,
      sentAt: row.sentAt,
      outputDurationMs: row.outputDurationMs,
      waitDurationMs: row.waitDurationMs,
      completedAt: row.completedAt,
      displayMode: row.displayMode,
      isFavorite: row.isFavorite,
      contentStream: null,
    );
  }

  // Refresh once when a background reply ends. A later navigation or eviction
  // owns the entry and must not be overwritten by this asynchronous read.
  Future<void> _refreshFinishedTranscript(String id) async {
    final saved = _transcripts[id];
    if (saved == null) return;
    try {
      final rows = await _viewModel
          .watchMessages(id)
          .timeout(const Duration(seconds: 5))
          .first;
      if (!mounted || !identical(_transcripts[id]?.rows, saved.rows)) return;
      _storeTranscript(id, rows, saved.directory, saved.avatar);
    } catch (error) {
      debugPrint('Background transcript refresh failed: $error');
    }
  }

  void _storeTranscript(
    String id,
    List<ChatUiMessage> rows,
    String? directory,
    String? avatar,
  ) {
    const budget = 512;
    _transcripts.remove(id);
    if (rows.isEmpty) return;
    final start = rows.length > budget ? rows.length - budget : 0;
    var count = rows.length - start;
    for (final saved in _transcripts.values) {
      count += saved.rows.length;
    }
    while (count > budget) {
      count -= _transcripts.remove(_transcripts.keys.first)!.rows.length;
    }
    _transcripts[id] = (
      rows: start == 0 && rows.every((row) => row.contentStream == null)
          ? rows
          : rows.skip(start).map(_snapshotMessage).toList(growable: false),
      directory: directory,
      avatar: avatar,
    );
  }

  void _pruneChatWindows() {
    for (final id in _windows.keys.toList()) {
      if (id == _currentChatId ||
          id == _requestedChatFlowChatId ||
          id == _pendingChatSwitchTargetId)
        continue;
      final window = _windows.remove(id)!;
      window.retire();
    }
  }

  /// Only the selected conversation may publish composer state or request actions.
  void _bindChatFlows(String? chatId, {bool retryClosed = true}) {
    _watchToolVoice(null);
    _cancelChatSyncWait();
    _chatExists = false;
    _requestedChatFlowChatId = chatId;
    IncomingAttachmentService.instance.clearComposer(this);
    _chatSelectionGeneration += 1;
    _clearChatFlowError();
    if (chatId == null || chatId.isEmpty) {
      for (final window in _windows.values) {
        window.retire();
      }
      _windows.clear();
      _transcripts.clear();
      _liveReplySnapshots.clear();
      _cancelChatSwitchLoading();
      setState(() {
        _isPreparingChatSwitch = false;
        _pendingChatSwitchTargetId = null;
        _loading = false;
        _messages = const [];
        _inputDraftsByChatId.remove(_currentChatId);
        _currentChatId = null;
        _currentChatTitle = '';
        _chatUiContext = null;
        _isMultiSelectMode = false;
        _selectedMessageTimestamps = const <int>{};
        _hasOlderDisplayHistory = false;
        _hasNewerDisplayHistory = false;
        _isLoadingDisplayWindow = false;
        _toolPermissionRequests = const [];
        _restoreInputDraftForChat(null);
        _currentWorkspacePath = null;
        _currentFileDirectory = null;
        _selectWorkspaceSession();
        if (!widget.embedded) _workspaceSession.updatePluginState(null);
        _inputProcessingState = core_proxy.InputProcessingState.idle();
        _chatMessagesNotifier.value = _messages;
        _publishProcessingState();
        _setChatContentData(_currentChatContentData());
      });
      _updateTopBarActions();
      _mainLayoutController?.refreshAttachment(owner: _mainLayoutOwner);
      return;
    }
    final previous = _windows[chatId];
    if (previous != null && previous.subscription != null) {
      _pruneChatWindows();
      if (previous.state != null) {
        _applyChatWindow((messages: previous.messages, state: previous.state));
      }
      return;
    }
    _observeWindow(chatId, retryClosed: retryClosed);
  }

  /// Read by explicit ID while selection is in flight. Composer state is
  /// published only after the current-chat stream confirms the same ID.
  void _observeWindow(String chatId, {bool retryClosed = true}) {
    final window = _windows.putIfAbsent(
      chatId,
      () => ChatTranscriptWindow(chatId),
    );
    if (window.subscription != null) return;
    _pruneChatWindows();
    void previewRows(List<ChatUiMessage> rows) {
      if (!mounted ||
          !identical(_windows[chatId], window) ||
          _pendingChatSwitchTargetId != chatId ||
          rows.isEmpty)
        return;
      if (window.preview.isNotEmpty) return;
      window.preview = rows.any((row) => row.contentStream != null)
          ? rows.map(_snapshotMessage).toList(growable: false)
          : rows;
      _publishChatContentData();
    }

    final transition = ChatSelectionTransition.requests.value;
    window.subscription = _viewModel
        .watchChatWindow(
          chatId,
          onFirstMessages: previewRows,
          timer: transition?.chatId == chatId ? transition?.startedAt : null,
        )
        .listen(
          (update) {
            if (!mounted || !identical(_windows[chatId], window)) return;
            if (update.messages case final messages?) {
              window.messages = List.unmodifiable(messages);
            }
            if (update.state case final state?) window.state = state;
            if (_requestedChatFlowChatId != chatId) {
              if (update.messages != null) previewRows(window.messages);
            } else {
              _applyChatWindow((
                messages: update.messages == null ? null : window.messages,
                state: update.state,
              ));
            }
          },
          onError: (Object error, StackTrace stack) {
            if (!mounted || !identical(_windows[chatId], window)) return;
            window.subscription = null;
            if (_requestedChatFlowChatId == chatId) {
              if (retryClosed &&
                  !(error is CoreLinkError && error.isRoutePermissionDenied)) {
                _bindChatFlows(chatId, retryClosed: false);
              } else {
                _handleChatFlowError(error, stack);
              }
            }
          },
          onDone: () {
            if (!mounted || !identical(_windows[chatId], window)) return;
            window.subscription = null;
            if (_requestedChatFlowChatId != chatId) return;
            if (retryClosed) {
              _bindChatFlows(chatId, retryClosed: false);
            } else {
              _handleChatFlowError(
                StateError('Chat window stream closed for $chatId'),
                StackTrace.current,
              );
            }
          },
          cancelOnError: true,
        );
  }

  // Check only silent busy windows. Never time out the command itself.
  void _checkBusyStateLater(String chatId) {
    _busyStateCheck?.cancel();
    if (!_isQueueBlocked) return;
    final generation = _chatSelectionGeneration;
    bool current() =>
        mounted &&
        generation == _chatSelectionGeneration &&
        _currentChatId == chatId &&
        _requestedChatFlowChatId == chatId;
    _busyStateCheck = Timer(const Duration(seconds: 45), () async {
      final check = _busyStateCheck;
      if (!current() || !_isQueueBlocked) return;
      try {
        final state = await _viewModel
            .watchChatState(chatId)
            .where((value) => value.currentChatId == chatId)
            .timeout(const Duration(seconds: 10))
            .first;
        if (!current() || check != _busyStateCheck) return;
        if (state.isLoading == _loading &&
            state.inputProcessingState.tag == _inputProcessingState.tag) {
          _checkBusyStateLater(chatId);
          return;
        }
      } catch (error) {
        debugPrint('Chat state check failed: $error');
      }
      if (current() && check == _busyStateCheck) _refreshChatWatch(chatId);
    });
  }

  void _refreshChatWatch(String chatId) {
    if (!mounted ||
        _currentChatId != chatId ||
        _requestedChatFlowChatId != chatId) {
      return;
    }
    final window = _windows[chatId];
    if (window == null) return;
    unawaited(window.subscription?.cancel());
    window.subscription = null;
    _observeWindow(chatId);
  }

  /// Publishes messages under their own chat identity, including on the first frame.
  void _applyChatWindow(ChatWindowUpdate update) {
    final (:messages, :state) = update;
    if (messages != null) {
      _messages = messages;
      ClientLogger.v(
        'chat.messages_applied chatId=$_requestedChatFlowChatId count=${messages.length} '
        'firstTimestamp=${messages.firstOrNull?.timestamp} lastTimestamp=${messages.lastOrNull?.timestamp}',
        tag: 'ChatFlowTrace',
        verboseLevel: VerboseLevel.level2,
      );
    }
    if (state != null) {
      _applyChatState(state, messages != null);
      if (_currentChatId case final id?) _checkBusyStateLater(id);
    } else {
      _publishPluginMessages();
      if (_selectedMessageTimestamps.isNotEmpty) {
        final selected = {
          for (final message in _messages)
            if ((message.sender == 'user' || message.sender == 'ai') &&
                _selectedMessageTimestamps.contains(message.timestamp))
              message.timestamp,
        };
        if (!setEquals(selected, _selectedMessageTimestamps)) {
          _selectedMessageTimestamps = selected;
          _publishChatContentData();
        }
      }
      _publishProcessingState();
      _chatMessagesNotifier.value = _messages;
    }
    if (messages != null) _scheduleScrollToBottom();
  }

  /// Keeps tool names and progress out of the visible state of bubble-only replies.
  void _publishProcessingState() {
    final latest = _messages.lastOrNull;
    final hideTool =
        !_hasNewerDisplayHistory &&
        latest != null &&
        showsOnlyResponseBubbles(latest) &&
        switch (_inputProcessingState.tag) {
          'ExecutingTool' || 'ToolProgress' || 'ProcessingToolResult' => true,
          _ => false,
        };
    _inputProcessingStateNotifier.value = hideTool
        ? core_proxy.InputProcessingState.processing(
            message: 'message_processing',
          )
        : _inputProcessingState;
  }

  /// Shares the current immutable message revisions with the active workspace.
  void _publishPluginMessages() {
    if (widget.embedded) return;
    _workspaceSession.updatePluginState(_readPluginMessages);
  }

  Map<String, Object?> _readPluginMessages() => {
    'chatId': _currentChatId,
    'messages': _messages.map(pluginMessageState).toList(growable: false),
  };

  /// Applies a locally requested visual transition before routed Core state arrives.
  void _onChatSelectionTransition() {
    final request = ChatSelectionTransition.requests.value;
    if (request == null) {
      final wasPreparing = _isPreparingChatSwitch || _showChatSwitchLoading;
      _cancelChatSwitchLoading();
      if (wasPreparing) {
        _pendingChatSwitchTargetId = null;
        _pruneChatWindows();
        _mutateChatContentData(() {
          _isPreparingChatSwitch = false;
        });
      }
      _updateIncomingAttachmentReceiver();
      return;
    }
    if (request.generation != _lastChatSelectionTransitionGeneration) {
      _lastChatSelectionTransitionGeneration = request.generation;
      _chatSelectionGeneration += 1;
    }
    if (request.chatId == _currentChatId &&
        _requestedChatFlowChatId == request.chatId &&
        _windows[request.chatId]?.subscription != null) {
      _cancelChatSwitchLoading();
      ChatSelectionTransition.complete(request.chatId);
      return;
    }
    _cancelChatSwitchLoading();
    _finishChatSyncWait(false);
    _pendingChatSwitchTargetId = request.chatId;
    final saved = _transcripts[request.chatId];
    if (saved != null) {
      final target = _windows.putIfAbsent(
        request.chatId,
        () => ChatTranscriptWindow(request.chatId),
      );
      if (target.preview.isEmpty) {
        target.preview = saved.rows;
        target.previewDirectory = saved.directory;
        target.avatarUri = saved.avatar;
      }
    }
    _pruneChatWindows();
    _mutateChatContentData(() {
      _clearChatFlowError();
      _isPreparingChatSwitch = true;
      _isMultiSelectMode = false;
      _selectedMessageTimestamps = const <int>{};
    });
    void observeSelection() {
      if (mounted &&
          identical(ChatSelectionTransition.requests.value, request) &&
          _pendingChatSwitchTargetId == request.chatId) {
        _observeWindow(request.chatId);
      }
    }
    if (saved == null) {
      scheduleMicrotask(observeSelection);
      _scheduleChatSwitchLoading(request);
    } else {
      // Let the cached rows paint before initiating a second stream binding.
      // The current-chat listener may already have bound it by then.
      WidgetsBinding.instance.addPostFrameCallback((_) => observeSelection());
    }
    _updateIncomingAttachmentReceiver();
  }

  /// Delays the switch indicator so fast chat changes do not flash a spinner.
  void _scheduleChatSwitchLoading(ChatSelectionTransitionRequest request) {
    _chatSwitchLoadingTimer = Timer(_chatSwitchLoadingDelay, () {
      if (!mounted ||
          !_isPreparingChatSwitch ||
          _pendingChatSwitchTargetId != request.chatId ||
          _lastChatSelectionTransitionGeneration != request.generation) {
        return;
      }
      _showChatSwitchLoading = true;
      _publishChatContentData();
    });
  }

  /// Stops a pending or visible switch indicator without changing chat state.
  void _cancelChatSwitchLoading() {
    _chatSwitchLoadingTimer?.cancel();
    _chatSwitchLoadingTimer = null;
    _showChatSwitchLoading = false;
  }

  /// Applies one routed chat-state change without replacing the message window.
  void _applyChatState(core_proxy.ChatState state, bool messagesChanged) {
    final chatChanged = _currentChatId != state.currentChatId;
    final titleChanged = _currentChatTitle != state.currentChatTitle;
    final workspaceChanged =
        _currentWorkspacePath != state.currentWorkspacePath ||
        _currentFileDirectory != state.currentFileDirectory;
    if (chatChanged) {
      _saveCurrentInputDraft();
      final previous = _visibleWindow;
      if (previous.state?.hasNewerDisplayHistory == false) {
        _storeTranscript(
          previous.chatId,
          previous.messages,
          previous.state?.currentFileDirectory,
          _chatUiContext?.identity?.avatarUri,
        );
      }
      _currentChatId = state.currentChatId;
      _transcripts.remove(state.currentChatId);
      _visibleWindow.preview = const [];
      _pruneChatWindows();
      _fileSyncPromptedChats.remove(state.currentChatId);
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted) unawaited(_checkChatFileDownload());
      });
      _isMultiSelectMode = false;
      _selectedMessageTimestamps = const <int>{};
      _restoreInputDraftForChat(state.currentChatId);
    }
    _chatExists = state.chatExists;
    if (_chatExists) _finishChatSyncWait(!chatChanged);
    _currentChatTitle = state.currentChatTitle;
    if (chatChanged) {
      _chatUiContext = null;
      unawaited(_reloadChatUiContext());
    }
    _currentWorkspacePath = state.currentWorkspacePath;
    _currentFileDirectory = state.currentFileDirectory;
    _selectWorkspaceSession();
    if (messagesChanged || workspaceChanged) _publishPluginMessages();
    final chatFlowErrorMessage = _chatFlowErrorMessage;
    if (_chatFlowError != null) {
      _loading = false;
      _inputProcessingState = core_proxy.InputProcessingState.error(
        message: chatFlowErrorMessage!,
      );
    } else {
      _errorMessage = null;
      _loading = state.isLoading;
      _inputProcessingState = state.inputProcessingState;
    }
    _watchToolVoice(
      _inputProcessingState.tag == 'ExecutingTool' ||
              _inputProcessingState.tag == 'ToolProgress'
          ? _currentChatId
          : null,
    );
    _hasOlderDisplayHistory = state.hasOlderDisplayHistory;
    _hasNewerDisplayHistory = state.hasNewerDisplayHistory;
    _isLoadingDisplayWindow = state.isLoadingDisplayWindow;
    _toolPermissionRequests = state.toolPermissionRequests;
    if (_pendingChatSwitchTargetId == state.currentChatId) {
      _cancelChatSwitchLoading();
      _pendingChatSwitchTargetId = null;
      _isPreparingChatSwitch = false;
      ChatSelectionTransition.complete(state.currentChatId);
    }
    _publishProcessingState();
    _chatMessagesNotifier.value = _messages;
    _setChatContentData(
      _currentChatContentData(
        pendingQueueMessages: state.pendingQueueMessages,
        waitingMessages: state.waitingMessages,
        isPendingQueueExpanded: state.isPendingQueueExpanded,
      ),
    );
    if (titleChanged || chatChanged || workspaceChanged) _updateTopBarTitle();
    if ((workspaceChanged || chatChanged) && mounted) {
      setState(() {});
      _updateTopBarActions();
      _mainLayoutController?.refreshAttachment(owner: _mainLayoutOwner);
    }
    _updateIncomingAttachmentReceiver();
  }

  /// Clears the terminal error owned by the active chat-flow binding.
  void _clearChatFlowError() {
    _chatFlowError = null;
    _chatFlowErrorMessage = null;
    _errorMessage = null;
  }

  /// Surfaces an unrecoverable routed-flow failure to this chat surface.
  void _handleChatFlowError(Object error, StackTrace stackTrace) {
    ClientLogger.e(
      'chat routed flow failed',
      tag: 'AIChatScreen',
      error: error,
      stackTrace: stackTrace,
    );
    if (!mounted) {
      return;
    }
    final routePermissionDenied =
        error is CoreLinkError && error.isRoutePermissionDenied;
    final errorMessage = routePermissionDenied
        ? context.l10n.chatRoutePermissionDenied(
            error.targetNodeId!,
            error.requiredCapability!,
          )
        : error is CoreLinkError
        ? error.message
        : error.toString();
    _finishChatSyncWait(false);
    _chatFlowError = error;
    final pendingChatId = _pendingChatSwitchTargetId;
    _cancelChatSwitchLoading();
    _isPreparingChatSwitch = false;
    _pendingChatSwitchTargetId = null;
    if (pendingChatId != null) ChatSelectionTransition.complete(pendingChatId);
    IncomingAttachmentService.instance.clearComposer(this);
    _chatFlowErrorMessage = errorMessage;
    _errorMessage = errorMessage;
    _loading = false;
    if (routePermissionDenied) {
      _inputProcessingState = core_proxy.InputProcessingState.error(
        message: errorMessage,
      );
    }
    _publishChatContentData();
  }

  /// Sends one chat-scoped permission decision through the chat view model.
  Future<void> _respondToToolPermission(
    String chatId,
    String requestId,
    ChatToolPermissionResult result,
  ) {
    return _viewModel.respondToolPermissionRequest(
      chatId: chatId,
      requestId: requestId,
      result: result,
    );
  }

  /// Releases a submitted draft once, before publishing the next screen state.
  void _finishChatSyncWait(bool ready) {
    final pending = _pendingChatSync;
    _pendingChatSync = null;
    pending?.complete(ready);
  }

  /// Leaves the draft in the editor when the user cancels or changes it.
  void _cancelChatSyncWait() {
    if (_pendingChatSync == null) return;
    _finishChatSyncWait(false);
    _publishChatContentData();
  }

  /// Submits the current composer draft.
  void _sendMessage() {
    unawaited(_sendMessageWithHooks(_BusyDraftSendMode.queue));
  }

  /// Guides the active turn with the current draft instead of queueing it.
  void _guideMessage() {
    unawaited(_sendMessageWithHooks(_BusyDraftSendMode.guide));
  }

  /// Protects tool batches and lets Core handle a turn that closed during preflight.
  void _waitForToolMessage() {
    unawaited(_sendMessageWithHooks(_BusyDraftSendMode.wait));
  }

  /// Dispatches submit_requested before mutating the visible input field.
  ///
  /// Runs unawaited from [_sendMessage]; a failed hook dispatch or send must stay
  /// visible as a toast instead of surfacing only as an uncaught zone error.
  Future<void> _sendMessageWithHooks(_BusyDraftSendMode busyMode) async {
    if (_waitingSendInFlight || _pendingQueueEnqueueInFlight) return;
    if (busyMode == _BusyDraftSendMode.wait &&
        _inputProcessingState.tag == 'Summarizing') {
      busyMode = _BusyDraftSendMode.queue;
    }
    if (busyMode == _BusyDraftSendMode.wait) _waitingSendInFlight = true;
    try {
      await _sendMessageWithHooksInner(busyMode);
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to send chat message',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) {
        _showLocalToast(error.toString());
      }
    } finally {
      if (busyMode == _BusyDraftSendMode.wait) _waitingSendInFlight = false;
    }
  }

  /// Applies the submit decision before changing the composer or starting a send.
  Future<void> _sendMessageWithHooksInner(_BusyDraftSendMode busyMode) async {
    final chatId = _activeChatIdForMessageAction();
    if (chatId == null) return;
    final text = _messageController.text.trim();
    final submittedAttachments = _attachments;
    if (text.isEmpty && submittedAttachments.isEmpty) {
      return;
    }
    if (text.startsWith('/') && await _tryHandleSubmittedSlashCommand(text)) {
      return;
    }
    final wasQueueBlocked = _isQueueBlocked;
    if (wasQueueBlocked && busyMode == _BusyDraftSendMode.queue) {
      _clearMentionSuggestionState();
      _enqueueDraftToPendingQueue();
      return;
    }
    if (busyMode == _BusyDraftSendMode.guide &&
        _replyToMessage != null) {
      _showLocalToast(AppLocalizationContext.current.chatGuidanceRemoveReply);
      return;
    }
    if (_requestedChatFlowChatId != chatId || _isPreparingChatSwitch) return;
    if (!_chatExists) {
      if (_pendingChatSync != null || _chatFlowError != null) return;
      final pending = Completer<bool>();
      _pendingChatSync = pending;
      _publishChatContentData();
      if (!await pending.future || !mounted || _currentChatId != chatId) return;
    }
    final inputValue = _messageController.value;
    final reply = _replyToMessage;
    final decision = await _viewModel.dispatchChatInputSubmitRequested(
      chatId: chatId,
      text: text,
      selectionStart: inputValue.selection.start,
      selectionEnd: inputValue.selection.end,
      attachments: submittedAttachments,
      replyToMessageTimestamp: reply?.timestamp,
    );
    if (!mounted || _currentChatId != chatId) {
      return;
    }
    if (decision != null) {
      final timeoutMessage = decision.message;
      if (decision.timedOut && timeoutMessage != null) {
        _showLocalToast(timeoutMessage);
      }
      if (decision.action == chatInputActionBlock ||
          decision.action == chatInputActionConsume) {
        if (decision.action == chatInputActionConsume && decision.clearInput) {
          _clearSubmittedDraft(chatId, text, reply: reply);
          await _viewModel.consumeComposerAttachments(
            chatId,
            submittedAttachments,
          );
          if (mounted && _currentChatId == chatId) await _refreshAttachments();
        }
        final message = decision.message;
        if (message != null && message.trim().isNotEmpty) {
          _showLocalToast(message);
        }
        return;
      }
      if (decision.action == chatInputActionReplace &&
          busyMode != _BusyDraftSendMode.wait) {
        final updatedText = decision.text;
        if (updatedText != null) {
          _messageController.value = TextEditingValue(
            text: updatedText,
            selection: TextSelection.collapsed(offset: updatedText.length),
          );
        }
      }
    }

    final submittedText = _messageController.text.trim();
    if (busyMode == _BusyDraftSendMode.guide) {
      if (submittedText.isEmpty && submittedAttachments.isEmpty) {
        return;
      }
      await _viewModel.steerMessage(
        chatId: chatId,
        messageText: submittedText,
        attachments: submittedAttachments,
        fromQueue: false,
      );
      _clearSubmittedDraft(chatId, submittedText);
      if (mounted && _currentChatId == chatId && submittedAttachments.isNotEmpty) {
        await _refreshAttachments();
      }
      if (mounted && _currentChatId == chatId) {
        _showLocalToast(context.l10n.chatGuidanceAccepted);
      }
      return;
    }
    if (busyMode == _BusyDraftSendMode.wait) {
      final payload = decision?.action == chatInputActionReplace
          ? decision?.text?.trim() ?? text
          : text;
      if (payload.isEmpty && submittedAttachments.isEmpty) return;
      await _viewModel.waitForToolMessage(
        chatId: chatId,
        messageText: payload,
        attachments: submittedAttachments,
        replyToMessage: reply,
        fromComposer: true,
      );
      _clearSubmittedDraft(chatId, text, reply: reply);
      if (!mounted || _currentChatId != chatId) return;
      if (submittedAttachments.isNotEmpty) await _refreshAttachments();
      return;
    }
    if (_isQueueBlocked) {
      _enqueueDraftToPendingQueue();
      return;
    }
    _clearMentionSuggestionState();
    _messageController.clear();
    _inputFocusNode.unfocus();
    _startSendMessageText(submittedText, chatId, submittedAttachments, reply);
  }

  /// Watches plugin receivers only for the selected chat's active tool call.
  void _watchToolVoice(String? chatId) {
    if (_voiceToolChatId == chatId) return;
    _voiceToolChatId = chatId;
    unawaited(_voiceTargets?.cancel());
    _voiceTargets = null;
    _voiceInput.setTarget(null);
    if (chatId == null) return;
    _voiceTargets = ToolPkgChatUiCatalog(clients: _viewModel.clients)
        .watchVoiceInput(chatId)
        .listen(
          _voiceInput.setTarget,
          onError: (Object error, StackTrace stack) {
            _voiceInput.setTarget(null);
            ClientLogger.e(
              'Voice receiver discovery failed',
              tag: 'ChatVoice',
              error: error,
              stackTrace: stack,
            );
          },
        );
  }

  /// Replaces the draft with a finished voice transcript and refocuses it.
  void _commitVoiceTranscript(String text) {
    if (!mounted) {
      return;
    }
    _messageController.value = TextEditingValue(
      text: text,
      selection: TextSelection.collapsed(offset: text.length),
    );
    _inputFocusNode.requestFocus();
  }

  /// Starts one send while retaining the chat id that accepted the submit hook.
  void _startSendMessageText(
    String text,
    String chatId,
    List<AttachmentInfo> attachments,
    ChatUiMessage? reply,
  ) {
    if (_currentChatId != chatId) {
      return;
    }
    _clearChatFlowError();
    _mutateChatContentData(() {
      _setAutoScrollToBottom(true);
      _loading = true;
      _inputProcessingState = core_proxy.InputProcessingState.processing(
        message: 'message_processing',
      );
    });
    _scheduleScrollToBottom();
    _checkBusyStateLater(chatId);
    _sendMessageAfterNextFrame(text, chatId, attachments, reply);
  }

  /// Requests the latest display window before ChatArea follows layout growth.
  void _scheduleScrollToBottom() {
    if (!_visibleWindow.follow.value) {
      return;
    }
    if (_hasNewerDisplayHistory && !_isLoadingDisplayWindow) {
      unawaited(
        _viewModel.showLatestMessagesForCurrentChat().catchError((
          Object error,
          StackTrace stackTrace,
        ) {
          debugPrint('Failed to show latest messages: $error\n$stackTrace');
        }),
      );
      return;
    }
  }

  /// Sends the submitted text after layout has accepted the optimistic UI state.
  void _sendMessageAfterNextFrame(
    String text,
    String chatId,
    List<AttachmentInfo> attachments,
    ChatUiMessage? reply,
  ) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) {
        return;
      }
      Future<void> submit() async {
        try {
          await _viewModel.sendUserMessage(
            text,
            replyToMessage: reply,
            attachments: attachments,
            fromComposer: true,
            chatIdOverride: chatId,
          );
        } on CoreLinkError catch (error) {
          // Only a definitive admission refusal is safe to enqueue.
          if (error.code != 'COMMAND_ERROR' ||
              error.message.trim() != 'Conversation is executing: $chatId') {
            rethrow;
          }
          _refreshChatWatch(chatId);
          try {
            await _viewModel.enqueuePendingQueueMessage(
              chatId: chatId,
              messageText: text,
              attachments: attachments,
              replyToMessage: reply,
            );
          } catch (_) {
            final draft = _draftForChat(chatId);
            final previous = mounted && _currentChatId == chatId
                ? _messageController.text
                : draft.value.text;
            final restored = previous.isEmpty ? text : '$text\n$previous';
            draft.value = TextEditingValue(
              text: restored,
              selection: TextSelection.collapsed(offset: restored.length),
            );
            if (mounted && _currentChatId == chatId) {
              _messageController.value = draft.value;
            }
            rethrow;
          }
          if (mounted && _currentChatId == chatId) {
            _showLocalToast(context.l10n.chatQueueAdded);
          }
        }
      }

      submit()
          .then((_) async {
            _inputDraftsByChatId[chatId]?.clearReplyIfUnchanged(reply);
            if (!mounted || _currentChatId != chatId) {
              return null;
            }
            await _refreshAttachments();
            return null;
          })
          .catchError((Object error, StackTrace stackTrace) {
            debugPrint('Failed to send chat message: $error\n$stackTrace');
            if (!mounted) {
              return null;
            }
            if (_currentChatId != chatId) {
              return null;
            }
            _mutateChatContentData(() {
              _errorMessage = error.toString();
              _loading = false;
              _inputProcessingState = core_proxy.InputProcessingState.error(
                message: error.toString(),
              );
            });
            return null;
          });
    });
  }

  /// Cancels the active turn for the selected chat.
  void _cancelMessage() {
    final chatId = _currentChatId;
    if (chatId == null ||
        _isPreparingChatSwitch ||
        _requestedChatFlowChatId != chatId) {
      return;
    }
    _viewModel.cancelMessage(chatId).catchError((
      Object error,
      StackTrace stackTrace,
    ) {
      debugPrint('Failed to cancel chat message: $error\n$stackTrace');
    });
  }

  void _setAutoScrollToBottom(bool value) {
    _visibleWindow.follow.value = value;
  }

  /// Reads the complete lightweight message index independently of the transcript window.
  Future<List<ChatMessageLocatorPreview>> _loadMessageLocatorEntries(
    String chatId,
    String query,
  ) {
    return _viewModel.loadChatMessageLocatorPreviews(chatId, query);
  }

  Future<void> _setMessageFavorite(int timestamp, bool isFavorite) async {
    await _viewModel.setMessageFavorite(timestamp, isFavorite);
  }

  /// Returns the active chat identifier for a message action.
  String? _activeChatIdForMessageAction() {
    final chatId = _currentChatId;
    if (chatId == null || chatId.trim().isEmpty) {
      return null;
    }
    return chatId;
  }

  /// Deletes one message identified by its stable timestamp.
  Future<void> _deleteMessage(int messageTimestamp) async {
    final chatId = _activeChatIdForMessageAction();
    if (chatId == null) {
      return;
    }
    await _viewModel.deleteMessage(chatId, messageTimestamp);
  }

  /// Deletes the selected message and all following messages in one chat.
  Future<bool> _deleteMessagesFrom(int messageTimestamp) async {
    final chatId = _activeChatIdForMessageAction();
    if (chatId == null) {
      return false;
    }
    return _viewModel.deleteMessagesFrom(chatId, messageTimestamp);
  }

  Future<void> _deleteMessageVariant(int timestamp, int variantIndex) async {
    await _viewModel.deleteMessageVariant(timestamp, variantIndex);
  }

  /// Selects the displayed response variant for a message.
  Future<void> _selectMessageVariant(
    int timestamp,
    int selectedVariantIndex,
  ) async {
    await _viewModel.selectMessageVariant(timestamp, selectedVariantIndex);
  }

  /// Requests a workspace rollback anchored to a message timestamp.
  void _requestRollbackToMessage(int messageTimestamp) {
    final chatId = _activeChatIdForMessageAction();
    if (chatId == null) {
      return;
    }
    _showWorkspaceChangeConfirm(
      mode: WorkspaceChangeConfirmMode.rollback,
      chatId: chatId,
      messageTimestamp: messageTimestamp,
      onConfirm: () async {
        final draftText = await _viewModel.rollbackToMessage(
          chatId,
          messageTimestamp,
        );
        if (draftText != null && mounted) {
          _messageController.value = TextEditingValue(
            text: draftText,
            selection: TextSelection.collapsed(offset: draftText.length),
          );
          _inputFocusNode.requestFocus();
        }
      },
    );
  }

  /// Opens the editor for a message identified by its timestamp.
  void _selectMessageToEdit(ChatUiMessage message) {
    final chatId = _activeChatIdForMessageAction();
    if (chatId == null) {
      return;
    }
    showDialog<void>(
      context: context,
      builder: (context) {
        return MessageEditorDialog(
          initialText: message.editableText,
          showResendButton: message.sender == 'user',
          onSave: (content) async {
            await _viewModel.updateMessage(chatId, message.timestamp, content);
          },
          onResend: (content) async {
            if (_currentWorkspacePath != null &&
                _currentWorkspacePath!.trim().isNotEmpty) {
              await _showWorkspaceChangeConfirm(
                mode: WorkspaceChangeConfirmMode.editAndResend,
                chatId: chatId,
                messageTimestamp: message.timestamp,
                onConfirm: () async {
                  await _viewModel.rewindAndResendMessage(
                    chatId,
                    message.timestamp,
                    content,
                  );
                },
              );
            } else {
              try {
                await _viewModel.rewindAndResendMessage(
                  chatId,
                  message.timestamp,
                  content,
                );
              } catch (error, stackTrace) {
                ClientLogger.e(
                  'Failed to edit and resend message',
                  tag: 'AIChatScreen',
                  error: error,
                  stackTrace: stackTrace,
                );
                if (mounted) _showLocalToast(error.toString());
              }
            }
          },
        );
      },
    );
  }

  /// Previews file changes and runs the requested rewind for the same message.
  Future<void> _showWorkspaceChangeConfirm({
    required WorkspaceChangeConfirmMode mode,
    required String chatId,
    required int messageTimestamp,
    required Future<void> Function() onConfirm,
  }) async {
    try {
      final changes = await _viewModel.previewWorkspaceChangesForMessage(
        chatId,
        messageTimestamp,
      );
      if (!mounted) return;
      await WorkspaceChangeConfirmDialog.confirmIfAvailable(
        context: context,
        mode: mode,
        changes: changes,
        onConfirm: onConfirm,
      );
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to rewind chat history',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) _showLocalToast(error.toString());
    }
  }

  /// Regenerates one AI message identified by its timestamp.
  Future<void> _regenerateMessage(int messageTimestamp) async {
    final chatId = _activeChatIdForMessageAction();
    if (chatId == null) {
      return;
    }
    if (_isQueueBlocked || _regeneratingChatIds.contains(chatId)) {
      _showLocalToast(context.l10n.chatRegenerateBusy);
      return;
    }
    _regeneratingChatIds.add(chatId);
    try {
      await _viewModel.regenerateSingleAiMessage(chatId, messageTimestamp);
    } finally {
      _regeneratingChatIds.remove(chatId);
    }
  }

  void _insertSummary(ChatUiMessage message) {
    unawaited(
      _viewModel.insertSummary(message).catchError((
        Object error,
        StackTrace stackTrace,
      ) {
        debugPrint('Failed to insert summary: $error\n$stackTrace');
        if (mounted) {
          _showLocalToast(chatCompactionFailure(context.l10n, error));
        }
        return false;
      }),
    );
  }

  Future<void> _createBranch(int timestamp) async {
    await _viewModel.createBranch(timestamp);
  }

  void _replyToMessageTarget(ChatUiMessage message) {
    _mutateChatContentData(() {
      _finishChatSyncWait(false);
      _draftForChat(_currentChatId).reply = message;
    });
    _inputFocusNode.requestFocus();
  }

  /// Starts multi-select mode with one message timestamp selected.
  void _toggleMultiSelectMode(int messageTimestamp) {
    _mutateChatContentData(() {
      _isMultiSelectMode = true;
      _selectedMessageTimestamps = <int>{messageTimestamp};
    });
  }

  /// Toggles one message timestamp in the current selection.
  void _toggleMessageSelection(int messageTimestamp) {
    _mutateChatContentData(() {
      final next = Set<int>.of(_selectedMessageTimestamps);
      if (next.contains(messageTimestamp)) {
        next.remove(messageTimestamp);
      } else {
        next.add(messageTimestamp);
      }
      _selectedMessageTimestamps = next;
    });
  }

  void _exitMultiSelectMode() {
    _mutateChatContentData(() {
      _isMultiSelectMode = false;
      _selectedMessageTimestamps = const <int>{};
    });
  }

  void _clearMessageSelection() {
    _mutateChatContentData(() {
      _selectedMessageTimestamps = const <int>{};
    });
  }

  void _selectAllMessages() {
    _mutateChatContentData(() {
      _isMultiSelectMode = true;
      _selectedMessageTimestamps = _messages
          .where((message) {
            final sender = message.sender;
            return sender == 'user' || sender == 'ai';
          })
          .map((message) => message.timestamp)
          .toSet();
    });
  }

  Future<void> _deleteSelectedMessages() async {
    final messageTimestamps = Set<int>.of(_selectedMessageTimestamps);
    if (messageTimestamps.isEmpty) {
      return;
    }
    final chatId = _activeChatIdForMessageAction();
    if (chatId == null) {
      return;
    }
    await _viewModel.deleteMessages(chatId, messageTimestamps);
    _exitMultiSelectMode();
  }

  Future<void> _loadOlderDisplayWindow() async {
    await _viewModel.loadOlderMessagesForCurrentChat();
  }

  Future<void> _loadNewerDisplayWindow() async {
    await _viewModel.loadNewerMessagesForCurrentChat();
  }

  Future<void> _showLatestDisplayWindow() async {
    await _viewModel.showLatestMessagesForCurrentChat();
  }

  /// Requests display context after a durable plugin or package catalog change.
  void _requestChatUiContextRefresh() {
    final chatId = _voiceToolChatId;
    _watchToolVoice(null);
    _watchToolVoice(chatId);
    unawaited(_reloadChatUiContext());
  }

  /// Lets Core activate small downloads; prompts once per visit when needed.
  Future<void> _checkChatFileDownload() async {
    final chatId = _currentChatId;
    if (!mounted ||
        chatId == null ||
        _checkingFileSync ||
        _fileSyncPromptedChats.contains(chatId) ||
        ModalRoute.of(context)?.isCurrent == false) {
      return;
    }
    _checkingFileSync = true;
    try {
      final service = _viewModel.clients.application.workspaceService();
      final summary = await service.prepareChatFileDownload(chatId: chatId);
      if (!mounted || _currentChatId != chatId || !summary.requiresActivation) {
        return;
      }
      _fileSyncPromptedChats.add(chatId);
      final accepted = await showDialog<bool>(
        context: context,
        builder: (_) => ChatFileDownloadDialog(
          downloadBytes: summary.downloadBytes,
          fileCount: summary.fileCount,
        ),
      );
      if (accepted == true && mounted && _currentChatId == chatId) {
        await service.enableChatFileSync(chatId: chatId);
      }
    } catch (error, stackTrace) {
      _fileSyncPromptedChats.add(chatId);
      ClientLogger.e(
        'Failed to prepare chat file download',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted && _currentChatId == chatId) {
        _showLocalToast(error.toString());
      }
    } finally {
      _checkingFileSync = false;
    }
  }

  /// Loads the actual current chat profile without interpreting plugin bindings.
  Future<void> _reloadChatUiContext() async {
    final generation = ++_chatUiContextGeneration;
    final chatId = _currentChatId;
    try {
      final next = await ToolPkgChatUiCatalog(
        clients: _viewModel.clients,
      ).loadContext(chatId: chatId);
      if (!mounted ||
          generation != _chatUiContextGeneration ||
          chatId != _currentChatId) {
        return;
      }
      _mutateChatContentData(() => _chatUiContext = next);
      _updateTopBarTitle();
    } catch (error, stackTrace) {
      if (!mounted || generation != _chatUiContextGeneration) return;
      _mutateChatContentData(() => _chatUiContext = null);
      ClientLogger.e(
        'Failed to load registered chat UI context',
        tag: 'AIChatScreen',
        error: error,
        stackTrace: stackTrace,
      );
      _showLocalToast(error.toString());
    }
  }

  /// Opens only the plugin-provided avatar preview, not the application title.
  Future<void> _showChatAvatarPreview() async {
    final action = _chatUiContext?.avatarAction;
    if (action == null) return;
    try {
      final result = await showEmbeddedContributionDialog(
        route: action.route,
        input: action.input,
        context: context,
        clients: _viewModel.clients,
        hostState: <String, Object?>{'chatId': _currentChatId},
      );
      if (mounted &&
          result?.status == ContributionPresentationStatus.completed) {
        // Preview completion may update display data; registered routes stay valid.
        _requestChatUiContextRefresh();
      }
    } catch (error) {
      if (mounted) _showLocalToast(error.toString());
    }
  }

  String? _getBoundWorkspaceName() {
    final path = _currentWorkspacePath?.trim();
    if (path == null || path.isEmpty) {
      return null;
    }
    for (final ws in _workspaces) {
      final name = ws.name.trim();
      if (name.isEmpty) continue;
      for (final folder in ws.folders) {
        final fPath = folder.path.trim();
        if (fPath == path ||
            path.startsWith('$fPath/') ||
            path.startsWith('$fPath\\')) {
          return name;
        }
      }
    }
    final normalized = path.replaceAll('\\', '/');
    final segments = normalized
        .split('/')
        .where((s) => s.trim().isNotEmpty)
        .toList();
    if (segments.isNotEmpty) {
      return segments.last.trim();
    }
    return path;
  }

  /// Publishes a display-only application/chat title, without a tap target.
  void _updateTopBarTitle() {
    final controller = _topBarController;
    if (controller == null || !_isCurrentMainScreen) {
      return;
    }
    final workspaceName = _getBoundWorkspaceName();
    final chatTitle = _currentChatTitle.trim();

    final String primaryText;
    final String secondaryText;
    if (workspaceName != null && workspaceName.isNotEmpty) {
      primaryText = workspaceName;
      secondaryText = chatTitle;
    } else {
      primaryText = chatTitle.isNotEmpty ? chatTitle : 'New Chat';
      secondaryText = '';
    }

    controller.setTitleContent(
      TopBarTitleContent((context) {
        return TopBarTitleText(
          primaryText: primaryText,
          secondaryText: secondaryText,
          contentColor: Theme.of(context).colorScheme.onSurface,
        );
      }),
      owner: _topBarTitleOwner,
    );
  }

  void _updateTopBarActions() {
    final controller = _topBarController;
    if (controller == null || !_isCurrentMainScreen) {
      return;
    }
    controller.setActions((context) {
      return <Widget>[
        ChatContextStatsTopBarButton(
          viewModel: _viewModel,
          currentChatId: _currentChatId,
          processingStateListenable: _inputProcessingStateNotifier,
        ),
        WorkspaceTopBarButton(
          open: _workspaceOpen,
          hasBoundWorkspace: _currentWorkspacePath?.trim().isNotEmpty == true,
          onPressed: _toggleWorkspace,
        ),
      ];
    }, owner: _topBarActionsOwner);
  }

  void _scheduleTopBarActionsUpdate() {
    if (_topBarActionsUpdateScheduled) {
      return;
    }
    _topBarActionsUpdateScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _topBarActionsUpdateScheduled = false;
      if (!mounted) {
        return;
      }
      _updateTopBarActions();
    });
  }

  /// Activates the selected chat's local workspace navigation and visibility.
  void _selectWorkspaceSession() {
    if (widget.embedded) return;
    final next = WorkspaceShell.sessions.select(
      workspacePath: _currentWorkspacePath,
      chatId: _currentChatId,
    );
    if (identical(next, _workspaceSession)) return;
    _workspaceSession.detachPluginState();
    _workspaceSession.onOpenRequested = null;
    _workspaceSession = next;
    _workspaceSession.onOpenRequested = _openWorkspace;
    _workspaceOpen = next.isOpen;
  }

  /// Toggles visibility for the selected workspace.
  void _toggleWorkspace() {
    _setWorkspaceOpen(!_workspaceOpen);
  }

  /// Records visibility in the selected workspace's process-local session.
  void _setWorkspaceOpen(bool value) {
    if (_workspaceOpen == value) {
      return;
    }
    setState(() {
      _workspaceOpen = value;
      _workspaceSession.isOpen = value;
    });
    _updateTopBarActions();
    _mainLayoutController?.refreshAttachment(owner: _mainLayoutOwner);
  }

  /// Opens the side workspace for an external request from the active layout.
  void _openWorkspace() {
    _setWorkspaceOpen(true);
  }

  @override
  Widget build(BuildContext context) {
    if (widget.embedded) {
      return ChatRuntimeScope(
        chatCore: _viewModel.chatCore,
        chatId: _currentChatId,
        child: _buildChatContent(),
      );
    }
    _isCurrentMainScreen = MainScreenActivityScope.isCurrentScreenOf(context);
    _syncWorkspaceMainLayoutAttachment(_isCurrentMainScreen);
    if (_isCurrentMainScreen &&
        MediaQuery.sizeOf(context).width < workspaceTabletBreakpoint) {
      _mainLayoutController?.setWorkspaceDockDestination(
        _openWorkspace,
        owner: _mainLayoutOwner,
      );
    } else {
      _mainLayoutController?.clearWorkspaceDockDestination(
        owner: _mainLayoutOwner,
      );
    }
    return ChatRuntimeScope(
      chatCore: _viewModel.chatCore,
      chatId: _currentChatId,
      child: _buildChatContent(),
    );
  }

  /// Builds the active mention suggestion panel for the current input value.
  Widget? _buildMentionSuggestionPanel() {
    final triggerChar = _mentionSuggestionTriggerChar;
    if (!_showMentionSuggestionPanel || triggerChar == null) {
      return null;
    }
    return MentionSuggestionPanel(
      viewModel: _viewModel,
      searchQuery: _mentionSearchQuery,
      triggerChar: triggerChar,
      hasBoundWorkspace: _currentWorkspacePath?.trim().isNotEmpty == true,
      chatId: _currentChatId,
      showsCommands: _mentionShowsCommands,
      controller: _mentionSuggestionController,
      onCommandSelected: (option, {required completeOnly}) {
        unawaited(
          _selectSlashCommand(option, completeOnly: completeOnly).catchError((
            Object error,
            StackTrace stackTrace,
          ) {
            ClientLogger.e(
              'Failed to select slash command',
              tag: 'AIChatScreen',
              error: error,
              stackTrace: stackTrace,
            );
          }),
        );
      },
      onPackageSelected: (packageName) {
        unawaited(
          _selectMentionPackage(packageName).catchError((
            Object error,
            StackTrace stackTrace,
          ) {
            ClientLogger.e(
              'Failed to select mention package',
              tag: 'AIChatScreen',
              error: error,
              stackTrace: stackTrace,
            );
          }),
        );
      },
      onFileSelected: (relativePath) {
        unawaited(
          _selectMentionWorkspaceEntry(relativePath).catchError((
            Object error,
            StackTrace stackTrace,
          ) {
            ClientLogger.e(
              'Failed to select mention workspace entry',
              tag: 'AIChatScreen',
              error: error,
              stackTrace: stackTrace,
            );
          }),
        );
      },
    );
  }

  /// Builds the chat content with the current message input overlays.
  Widget _buildChatContent() {
    return ValueListenableBuilder<_ChatContentData>(
      valueListenable: _chatContentDataNotifier,
      builder: (context, data, _) {
        final attachmentRequest = ChatAttachmentRequest(
          chatId: data.currentChatId,
          chatSelectionGeneration: _chatSelectionGeneration,
        );
        final content = ChatScreenContent(
          showInput: widget.showInput,
          messagesListenable: _chatMessagesNotifier,
          previewChatId: _pendingChatSwitchTargetId,
          liveReplySnapshots: _liveReplySnapshots,
          previewMessages:
              _windows[_pendingChatSwitchTargetId]?.preview ?? const [],
          transcriptWindows: [
            for (final window in _windows.values)
              if (window.state != null ||
                  window.chatId == _pendingChatSwitchTargetId)
                window,
          ],
          loading: data.loading,
          onCancelSyncSend: data.waitingForChatSync ? _cancelChatSyncWait : null,
          errorMessage: data.errorMessage,
          messageController: _messageController,
          inputFocusNode: _inputFocusNode,
          scrollController: _visibleWindow.scroll,
          inputProcessingStateListenable: _inputProcessingStateNotifier,
          mentionSuggestionPanel: _buildMentionSuggestionPanel(),
          viewModel: _viewModel,
          currentChatId: data.currentChatId,
          fileDirectory: _currentFileDirectory,
          chatIdentity: data.chatUiContext?.identity,
          backgroundUri: data.chatUiContext?.backgroundUri,
          onIdentityTap: data.chatUiContext?.avatarAction == null
              ? null
              : _showChatAvatarPreview,
          autoScrollToBottomListenable: _visibleWindow.follow,
          hasOlderDisplayHistory: data.hasOlderDisplayHistory,
          hasNewerDisplayHistory: data.hasNewerDisplayHistory,
          isLoadingDisplayWindow: data.isLoadingDisplayWindow,
          messageNavigation: _messageNavigation,
          loadLocatorEntries: _loadMessageLocatorEntries,
          onRevealMessageForLocator: _viewModel.revealMessageForCurrentChat,
          onAutoScrollToBottomChanged: _setAutoScrollToBottom,
          onLoadOlderDisplayWindow: _loadOlderDisplayWindow,
          onLoadNewerDisplayWindow: _loadNewerDisplayWindow,
          onShowLatestDisplayWindow: _showLatestDisplayWindow,
          onToggleFavoriteMessage: _setMessageFavorite,
          onDeleteMessage: _deleteMessage,
          onDeleteMessagesFrom: _deleteMessagesFrom,
          onDeleteMessageVariant: _deleteMessageVariant,
          onSelectMessageVariant: _selectMessageVariant,
          onRollbackToMessage: _requestRollbackToMessage,
          onSelectMessageToEdit: _selectMessageToEdit,
          onRegenerateMessage: _regenerateMessage,
          onInsertSummary: _insertSummary,
          onCreateBranch: _createBranch,
          onReplyToMessage: _replyToMessageTarget,
          onToggleMultiSelectMode: _toggleMultiSelectMode,
          onToggleMessageSelection: _toggleMessageSelection,
          onExitMultiSelectMode: _exitMultiSelectMode,
          onSelectAllMessages: _selectAllMessages,
          onClearMessageSelection: _clearMessageSelection,
          onDeleteSelectedMessages: _deleteSelectedMessages,
          onRefreshRequested: _viewModel.showLatestMessagesForCurrentChat,
          isMultiSelectMode: data.isMultiSelectMode,
          selectedMessageTimestamps: data.selectedMessageTimestamps,
          isPreparingChatSwitch: data.isPreparingChatSwitch,
          showChatSwitchLoading: data.showChatSwitchLoading,
          voiceInput: _voiceInput,
          onSendMessage: _sendMessage,
          onQueueMessage: _enqueueDraftToPendingQueue,
          onGuideMessage: _guideMessage,
          onWaitForToolMessage: _waitForToolMessage,
          onCancelMessage: _cancelMessage,
          pendingQueueMessages: data.pendingQueueMessages,
          waitingMessages: data.waitingMessages,
          onWithdrawWaitingMessage: (id) =>
              unawaited(_withdrawWaitingMessage(data.currentChatId, id)),
          isPendingQueueExpanded: data.isPendingQueueExpanded,
          toolPermissionRequests: data.toolPermissionRequests,
          onToolPermissionDecision: _respondToToolPermission,
          onPendingQueueExpandedChange: _setPendingQueueExpanded,
          onDeletePendingQueueMessage: _deletePendingQueueMessage,
          onEditPendingQueueMessage: _editPendingQueueMessage,
          onSendPendingQueueMessage: _sendPendingQueueMessage,
          attachments: data.attachments,
          onAttachImage: () => _runAttachmentAction(_handleAttachImage),
          onTakePhoto:
              ImagePickerPlatform.instance.supportsImageSource(
                ImageSource.camera,
              )
              ? _handleTakePhoto
              : null,
          onPluginAttachment: (value, expectedChatId) =>
              _handlePluginAttachment(value, expectedChatId, attachmentRequest),
          onAttachFile: () => _runAttachmentAction(_handleAttachFile),
          onAttachFiles: (paths) =>
              _runAttachmentAction(() => _handleAttachmentPaths(paths)),
          onPasteImages: (images) {
            _handlePastedImages(images).catchError((
              Object error,
              StackTrace stackTrace,
            ) {
              debugPrint('Failed to attach pasted images: $error\n$stackTrace');
              return null;
            });
          },
          onAttachScreenContent:
              _hasAttachmentHostCapability('screen.capture') &&
                  _hasAttachmentHostCapability('ocr.recognition')
              ? () => _runAttachmentAction(
                  () => _handleSpecialAttachment('screen_capture'),
                )
              : null,
          onAttachNotifications:
              _hasAttachmentHostCapability('system.notifications.read')
              ? () => _runAttachmentAction(
                  () => _handleSpecialAttachment('notifications_capture'),
                )
              : null,
          onAttachLocation: _hasAttachmentHostCapability('system.location')
              ? () => _runAttachmentAction(
                  () => _handleSpecialAttachment('location_capture'),
                )
              : null,
          onAttachPackage: (packageName) {
            _handleAttachPackage(packageName).catchError((
              Object error,
              StackTrace stackTrace,
            ) {
              debugPrint('Failed to attach package: $error\n$stackTrace');
              return null;
            });
          },
          hasBoundWorkspace: _currentWorkspacePath?.trim().isNotEmpty == true,
          onAttachWorkspaceFile: (relativePath) {
            _handleAttachWorkspaceFile(relativePath).catchError((
              Object error,
              StackTrace stackTrace,
            ) {
              debugPrint(
                'Failed to attach workspace file: $error\n$stackTrace',
              );
              return null;
            });
          },
          onRemoveAttachment: (filePath) {
            _removeAttachment(filePath).catchError((
              Object error,
              StackTrace stackTrace,
            ) {
              debugPrint('Failed to remove attachment: $error\n$stackTrace');
              return null;
            });
          },
          onPreviewAttachment: _previewAttachment,
          toastMessageListenable: _toastMessageNotifier,
          onDismissToast: _dismissToast,
          onMentionEnter: _handleMentionEnter,
          onMentionKeyEvent: _handleMentionKeyEvent,
        );
        return ChatMessageLocatorHost(
          currentChatId: data.currentChatId,
          navigation: _messageNavigation,
          loadEntries: _loadMessageLocatorEntries,
          onToggleFavorite: _setMessageFavorite,
          acceptsSidebarRequests: !widget.embedded && _isCurrentMainScreen,
          child: ChatAvatarScope(
            profile: data.chatUiContext?.avatars ?? const ChatAvatarProfile(),
            child: content,
          ),
        );
      },
    );
  }

  Widget _buildWorkspaceMainLayoutAttachment(
    BuildContext context,
    Widget child,
  ) {
    return WorkspaceShell(
      workspaceSession: _workspaceSession,
      workspaceOpen: _workspaceOpen,
      onWorkspaceOpenChanged: _setWorkspaceOpen,
      currentChatId: _currentChatId,
      hasBoundWorkspace: _currentWorkspacePath?.trim().isNotEmpty == true,
      workspacePath: _currentWorkspacePath,
      fileDirectory: _currentFileDirectory,
      chatCore: _viewModel.chatCore,
      onListWorkspaceFiles: _viewModel.listWorkspaceFiles,
      onMutateWorkspaceFile: _viewModel.mutateWorkspaceFile,
      onListWorkspaceBindingDirectories:
          _viewModel.listWorkspaceBindingDirectories,
      onReadWorkspaceTextFile: _viewModel.readWorkspaceTextFile,
      onReadWorkspaceFileBytes: _viewModel.readWorkspaceFileBytes,
      onWriteWorkspaceFileBytes: _viewModel.writeWorkspaceFileBytes,
      onOpenWorkspaceFile: _viewModel.openWorkspaceFile,
      onUnbindWorkspace: _unbindWorkspace,
      onFileQuote: _attachWorkspaceFileQuote,
      child: child,
    );
  }

  void _syncWorkspaceMainLayoutAttachment(bool active) {
    final controller = _mainLayoutController;
    if (controller == null) {
      return;
    }
    if (active) {
      controller.setAttachment(
        _workspaceMainLayoutAttachment,
        owner: _mainLayoutOwner,
      );
      return;
    }
    controller.clearAttachment(owner: _mainLayoutOwner);
  }

  void _mutateChatContentData(VoidCallback mutate) {
    mutate();
    _publishChatContentData();
  }

  /// Publishes chat-state changes separately from transcript-only revisions.
  void _publishChatContentData() {
    _chatMessagesNotifier.value = _messages;
    _publishProcessingState();
    final previousContentData = _chatContentDataNotifier.value;
    _chatContentDataNotifier.value = _currentChatContentData(
      pendingQueueMessages: previousContentData.pendingQueueMessages,
      waitingMessages: previousContentData.waitingMessages,
      isPendingQueueExpanded: previousContentData.isPendingQueueExpanded,
    );
  }

  /// Publishes a screen revision only when its rendered values have changed.
  void _setChatContentData(_ChatContentData data) {
    if (!_chatContentDataNotifier.value.hasSamePresentation(data)) {
      _chatContentDataNotifier.value = data;
    }
  }

  /// Captures composer and screen state without coupling it to message updates.
  _ChatContentData _currentChatContentData({
    List<PendingQueueMessageItem> pendingQueueMessages =
        const <PendingQueueMessageItem>[],
    List<PendingQueueMessageItem> waitingMessages = const [],
    bool isPendingQueueExpanded = true,
  }) {
    return _ChatContentData(
      loading: _loading,
      waitingForChatSync: _pendingChatSync != null,
      errorMessage: _errorMessage,
      currentChatId: _currentChatId,
      hasOlderDisplayHistory: _hasOlderDisplayHistory,
      hasNewerDisplayHistory: _hasNewerDisplayHistory,
      isLoadingDisplayWindow: _isLoadingDisplayWindow,
      isMultiSelectMode: _isMultiSelectMode,
      selectedMessageTimestamps: _selectedMessageTimestamps,
      chatUiContext: _chatUiContext,
      isPreparingChatSwitch: _isPreparingChatSwitch,
      showChatSwitchLoading: _showChatSwitchLoading,
      pendingQueueMessages: List<PendingQueueMessageItem>.unmodifiable(
        pendingQueueMessages,
      ),
      waitingMessages: List<PendingQueueMessageItem>.unmodifiable(
        waitingMessages,
      ),
      isPendingQueueExpanded: isPendingQueueExpanded,
      toolPermissionRequests:
          List<
            core_proxy.RuntimeHostInteractionToolPermissionRequest
          >.unmodifiable(_toolPermissionRequests),
      attachments: List<AttachmentInfo>.unmodifiable(_attachments),
    );
  }

  Future<void> _unbindWorkspace() async {
    final chatId = _currentChatId;
    if (chatId == null) {
      throw StateError('No current chat');
    }
    await _viewModel.unbindChatFromWorkspace(chatId);
  }
}
