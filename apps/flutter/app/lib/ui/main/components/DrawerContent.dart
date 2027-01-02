// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:operit_folder_access/operit_folder_access.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../../core/bridge/OperitRuntimeBridge.dart';
import '../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../core/logging/ClientLogger.dart';
import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import 'package:operit2/l10n/AppLocalization.dart';
import '../../common/contributions/ChatSidebarTabHost.dart';
import '../../features/chat/viewmodel/ChatReplyReceipts.dart';
import '../../features/chat/viewmodel/ChatSelectionTransition.dart';
import '../../features/chat/viewmodel/ChatMessageLookupRequests.dart';
import '../../features/chat/components/NewChatIntro.dart';
import '../../features/chat/components/workspace/WorkspaceUnbindDialog.dart';
import '../../features/chat/components/workspace/WorkspaceCreateDialog.dart';
import '../navigation/AppNavigationModels.dart';
import '../layout/SidebarDockController.dart';
import '../layout/NavigationLayoutMetrics.dart';
import '../layout/SidebarDockPreferences.dart';
import '../screens/ScreenRouteRegistry.dart';
import '../../theme/OperitTheme.dart';
import '../../window/DetachedChatWindowLauncher.dart';
import '../../window/OperitWindowPlatform.dart';
import 'CollapsedDrawerContent.dart';
import 'DrawerConversationState.dart';
import 'ChatHistoryTree.dart';
import '../../common/components/M3LoadingIndicator.dart';
import 'DrawerContentDialogs.dart';
import 'NavigationDrawerAppearance.dart';
import 'SidebarMoreMenu.dart';
import 'SidebarChatCreation.dart';

part 'DrawerContentGroups.dart';
part 'DrawerContentDesktop.dart';
part 'DrawerContentList.dart';

enum _WorkspaceBindingChoice { existing, folder, create }

class DrawerContent extends StatefulWidget {
  /// Receives generic chat metadata; plugin tabs own all subject-specific views.
  const DrawerContent({
    super.key,
    required this.navigationEntries,
    required this.pluginEntries,
    required this.selectedRouteId,
    required this.appearance,
    required this.histories,
    required this.activeStreamingChatIds,
    this.attention = const {},
    required this.currentChatId,
    required this.errorMessage,
    required this.loading,
    required this.onNavigationEntrySelected,
    required this.onConversationActivated,
    this.onCollapseSidebar,
    this.onPluginDockDragChanged,
    this.conversationsOnly = false,
    this.bridge = const ProxyCoreRuntimeBridge(),
  });

  final List<NavigationEntrySpec> navigationEntries;
  final List<NavigationEntrySpec> pluginEntries;
  final String selectedRouteId;
  final NavigationDrawerAppearance appearance;
  final List<core_proxy.ChatHistoryListItem> histories;
  final Set<String> activeStreamingChatIds;
  final Map<String, DrawerAttention> attention;
  final String? currentChatId;
  final String? errorMessage;
  final bool loading;
  final ValueChanged<NavigationEntrySpec> onNavigationEntrySelected;
  final VoidCallback onConversationActivated;
  final VoidCallback? onCollapseSidebar;
  final ValueChanged<bool>? onPluginDockDragChanged;
  final OperitRuntimeBridge bridge;

  /// Hides global navigation when hosted beside the fixed desktop rail.
  final bool conversationsOnly;

  /// Creates the native workspace consumer and real registered-tab surface.
  @override
  State<DrawerContent> createState() => _DrawerContentState();
}

class _DrawerContentState extends State<DrawerContent> {
  static const int _previewLimit = 4;
  static const int _previewStep = 10;
  late _DrawerHistoryIndex _historyIndex = _DrawerHistoryIndex(widget.histories);
  final ScrollController _historyScrollController = ScrollController();
  final TextEditingController _searchController = TextEditingController();
  Set<String> _collapsedSections = const {};
  // Null identifies the recent list, separate from every directory.
  final _previewExtras = <String?, int>{};
  final Set<String> _expandedChatBranches = <String>{};
  Set<SidebarDirectory> _pinnedDirectories = const <SidebarDirectory>{};
  bool _searchExpanded = false;
  String? _errorMessage;
  bool _groupMutationPending = false;
  List<core_proxy.Workspace> _workspaces = const <core_proxy.Workspace>[];
  int _workspaceLoadGeneration = 0;
  StreamSubscription<List<core_proxy.Workspace>>? _workspacesSubscription;
  late final StreamSubscription<SidebarDirectoryState> _directorySubscription;

  late final StreamSubscription<Map<String, String>> _repliesSubscription;
  Set<String> _unreadChatIds = const {};

  /// Uses the actual receiving bridge for native conversation operations.
  GeneratedCoreProxyClients get _clients =>
      GeneratedCoreProxyClients(widget.bridge);

  /// Returns the shared canonical chat runtime without creating business managers.
  GeneratedChatRuntimeHolderMainCoreProxy get _chatCoreProxy =>
      _clients.chatRuntimeHolderMain;

  SidebarDockPreferences get _directoryPreferences =>
      SidebarDockPreferences(clients: _clients);

  /// Observes native workspace search independently of plugin-owned tab state.
  @override
  void initState() {
    super.initState();
    _repliesSubscription = ChatReplyReceipts(_clients).watch().listen(
      (replies) => setState(() => _unreadChatIds = replies.keys.toSet()),
      onError: (Object error) => debugPrint('Failed to watch chat replies: $error'),
    );
    _searchController.addListener(_onSearchChanged);
    unawaited(_loadWorkspaces());
    _workspacesSubscription = _clients.repositoryWorkspacePreferenceStore
        .allWorkspacesFlow()
        .listen(
          (workspaces) {
            if (!mounted) return;
            setState(() {
              _workspaces = List<core_proxy.Workspace>.unmodifiable(workspaces);
            });
          },
          onError: (Object error) {
            debugPrint('Failed to watch workspaces: $error');
          },
        );
    _directorySubscription = _directoryPreferences.watchDirectories().listen(
      (directories) {
        if (!mounted) return;
        setState(() {
          _pinnedDirectories = directories.pinned;
          _collapsedSections = directories.collapsed;
        });
      },
      onError: (Object error) {
        debugPrint('Failed to watch sidebar directories: $error');
        if (mounted) _showGroupError(error);
      },
    );
  }

  /// Clears local errors only after fresh canonical drawer state arrives.
  @override
  void didUpdateWidget(covariant DrawerContent oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.errorMessage != widget.errorMessage) _errorMessage = null;
    if (!identical(oldWidget.histories, widget.histories)) {
      _historyIndex = _DrawerHistoryIndex(widget.histories);
      if (_workspaceMembershipChanged(oldWidget.histories)) {
        unawaited(_loadWorkspaces());
      }
    }
  }

  /// Checks the immutable snapshots without allocating two full history strings.
  bool _workspaceMembershipChanged(List<core_proxy.ChatHistoryListItem> before) {
    final after = widget.histories;
    if (before.length != after.length) return true;
    for (var i = 0; i < after.length; i++) {
      final a = before[i];
      final b = after[i];
      if (a.id != b.id ||
          a.workspaceId != b.workspaceId ||
          a.workspaceName != b.workspaceName) {
        return true;
      }
    }
    return false;
  }

  Future<void> _loadWorkspaces() async {
    final generation = ++_workspaceLoadGeneration;
    try {
      final workspaces = await _clients.application
          .workspaceService()
          .listWorkspaces();
      if (!mounted || generation != _workspaceLoadGeneration) return;
      setState(() {
        _workspaces = List<core_proxy.Workspace>.unmodifiable(workspaces);
      });
    } catch (error, stackTrace) {
      debugPrint('Failed to load workspaces: $error\n$stackTrace');
      if (!mounted || generation != _workspaceLoadGeneration) return;
      setState(() => _errorMessage = error.toString());
    }
  }

  /// Releases native controllers without modifying persisted plugin tab selection.
  @override
  void dispose() {
    unawaited(_workspacesSubscription?.cancel());
    unawaited(_directorySubscription.cancel());
    _searchController.removeListener(_onSearchChanged);
    _repliesSubscription.cancel();
    _searchController.dispose();
    _historyScrollController.dispose();
    super.dispose();
  }

  /// Rebuilds the native workspace projection when the search query changes.
  void _onSearchChanged() {
    if (widget.conversationsOnly && _historyScrollController.hasClients) {
      _historyScrollController.jumpTo(0);
    }
    setState(() {});
  }

  /// Toggles only the native search control, not plugin registration parameters.
  void _toggleSearchExpanded() {
    if (widget.conversationsOnly && _searchExpanded) {
      _searchController.clear();
    }
    setState(() => _searchExpanded = !_searchExpanded);
  }

  Future<void> _showBindWorkspaceDialog(
    core_proxy.ChatHistoryListItem history,
  ) async {
    final chatId = history.id;
    if (chatId.trim().isEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(context.l10n.uiDrawerContentContent)),
      );
      return;
    }
    final choice = await showDialog<_WorkspaceBindingChoice>(
      context: context,
      builder: (context) => SimpleDialog(
        title: Text(context.l10n.uiDrawerContentTitle),
        children: <Widget>[
          if (_workspaces.any(
            (workspace) =>
                workspace.id.isNotEmpty && workspace.id != history.workspaceId,
          ))
            SimpleDialogOption(
              onPressed: () =>
                  Navigator.of(context).pop(_WorkspaceBindingChoice.existing),
              child: ListTile(
                contentPadding: EdgeInsets.zero,
                leading: Icon(Icons.folder_special_outlined),
                title: Text(context.l10n.uiDrawerContentTitle2),
                subtitle: Text(context.l10n.uiDrawerContentSubtitle),
              ),
            ),
          SimpleDialogOption(
            onPressed: () =>
                Navigator.of(context).pop(_WorkspaceBindingChoice.folder),
            child: ListTile(
              contentPadding: EdgeInsets.zero,
              leading: Icon(Icons.folder_open_outlined),
              title: Text(context.l10n.uiDrawerContentTitle3),
              subtitle: Text(context.l10n.uiDrawerContentSubtitle2),
            ),
          ),
          SimpleDialogOption(
            onPressed: () =>
                Navigator.of(context).pop(_WorkspaceBindingChoice.create),
            child: ListTile(
              contentPadding: EdgeInsets.zero,
              leading: Icon(Icons.create_new_folder_outlined),
              title: Text(context.l10n.uiDrawerContentTitle4),
              subtitle: Text(context.l10n.uiDrawerContentSubtitle3),
            ),
          ),
        ],
      ),
    );
    if (!mounted || choice == null) return;

    switch (choice) {
      case _WorkspaceBindingChoice.existing:
        await _showMoveConversationToWorkspaceDialog(history);
      case _WorkspaceBindingChoice.folder:
        final source = await OperitFolderAccess.pickWorkspaceDirectory();
        if (!mounted || source == null) return;
        await _runGroupMutation(
          () => _chatCoreProxy.bindChatToWorkspace(
            chatId: chatId,
            workspace: source.encode(),
          ),
        );
      case _WorkspaceBindingChoice.create:
        await showDialog<void>(
          context: context,
          builder: (_) => WorkspaceCreateDialog(
            onCreateWorkspace: (name, folderSource) async {
              if (folderSource != null) {
                await _chatCoreProxy.createAndBindWorkspaceFromFolder(
                  chatId: chatId,
                  name: name,
                  source: folderSource,
                );
              } else {
                await _chatCoreProxy.createAndBindWorkspace(
                  chatId: chatId,
                  name: name,
                );
              }
              if (mounted) await _loadWorkspaces();
            },
          ),
        );
    }
  }

  /// Opens an existing navigation entry using its exact registered host identity.
  void _openNavigation(String id) {
    final matches = widget.navigationEntries.where(
      (entry) => entry.entryId == id,
    );
    if (matches.length != 1) {
      throw StateError('Unknown or ambiguous navigation entry: $id');
    }
    widget.onNavigationEntrySelected(matches.single);
  }

  /// Runs the original switch, navigation and drawer-close chain after tab validation.
  Future<void> _activateChat(String chatId) async {
    final switchStartedAt = Stopwatch()..start();
    if (mounted) setState(() => _errorMessage = null);
    try {
      if (chatId != widget.currentChatId) ChatSelectionTransition.begin(chatId);
      widget.onConversationActivated();
      await _chatCoreProxy.switchChat(chatId: chatId);
      ClientLogger.v(
        'chat_switch.command_completed chatId=$chatId elapsedMs=${switchStartedAt.elapsedMilliseconds}',
        tag: 'ChatSwitchTrace',
        verboseLevel: VerboseLevel.level2,
      );
    } catch (error, stackTrace) {
      ChatSelectionTransition.complete(chatId);
      debugPrint('Failed to switch chat: $error\n$stackTrace');
      if (mounted) setState(() => _errorMessage = error.toString());
      rethrow;
    }
  }

  /// Creates a fresh chat so workspace creation never moves an existing one.
  Future<void> _createSidebarWorkspace() async {
    String? createdChat;
    await showDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (_) => WorkspaceCreateDialog(
        onCreateWorkspace: (name, folderSource) async {
          final id = await _chatCoreProxy.createNewChat(
            setAsCurrentChat: false,
            sourceChatId: null,
            parentChatId: null,
            workspaceId: null,
            input: null,
          );
          try {
            if (folderSource != null) {
              await _chatCoreProxy.createAndBindWorkspaceFromFolder(
                chatId: id,
                name: name,
                source: folderSource,
              );
            } else {
              await _chatCoreProxy.createAndBindWorkspace(chatId: id, name: name);
            }
          } catch (_) {
            await _chatCoreProxy.deleteChatHistory(chatId: id);
            rethrow;
          }
          createdChat = id;
        },
      ),
    );
    final id = createdChat;
    if (!mounted || id == null) return;
    newChatIntroArmed.value = true;
    await _runGroupMutation(() => _activateChat(id));
  }

  /// Keeps the same split button in desktop and drawer layouts.
  Widget _workspaceCreateBar() => _WorkspaceCreateBar(
    appearance: widget.appearance,
    onCreateConversation: () =>
        unawaited(_createConversation(inheritWorkspace: true)),
    onCreateGroup: () => unawaited(_createWorkspaceGroup(_unboundSection())),
    onCreateWorkspace: () => unawaited(_createSidebarWorkspace()),
  );

  /// Provides the group destination even before the first unbound chat exists.
  _WorkspaceSection _unboundSection({ChatHistoryTree? tree}) => _WorkspaceSection(
    tree: tree,
    key: 'workspace:unbound',
    label: context.l10n.uiDrawerContentWorkspaceLabel,
    canCreate: true,
  );

  /// Creates in an explicit workspace or inherits the selected native location.
  Future<void> _createConversation({
    String? workspaceId,
    bool inheritWorkspace = false,
  }) async {
    final onActivated = widget.onConversationActivated;
    newChatIntroArmed.value = true;
    if (mounted) setState(() => _errorMessage = null);
    try {
      String? groupName;
      if (inheritWorkspace) {
        final location = await sidebarNewChatLocation(
          clients: _clients,
          histories: widget.histories,
          currentChatId: widget.currentChatId,
        );
        workspaceId = location.workspaceId;
        groupName = location.groupName;
      }
      await createSidebarConversation(
        clients: _clients,
        workspaceId: workspaceId,
        groupName: groupName,
      );
      onActivated();
    } catch (error) {
      newChatIntroArmed.value = false;
      if (mounted) {
        setState(() => _errorMessage = error.toString());
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  /// Reports native row failures while keeping the selected registered tab intact.
  Future<void> _switchConversation(
    core_proxy.ChatHistoryListItem history,
  ) async {
    try {
      await _activateChat(history.id);
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  /// Presents the retained generic conversation-title editor.
  Future<void> _showRenameConversationDialog(
    core_proxy.ChatHistoryListItem history,
  ) async {
    final title = await showDialog<String>(
      context: context,
      useRootNavigator: true,
      builder: (context) {
        return RenameConversationDialog(history: history);
      },
    );
    if (!mounted || title == null) {
      return;
    }
    await _updateConversationTitle(history, title);
  }

  /// Confirms a swipe deletion before calling the canonical conversation API.
  Future<void> _showDeleteConversationDialog(
    core_proxy.ChatHistoryListItem history,
  ) async {
    final confirmed = await showDialog<bool>(
      context: context,
      useRootNavigator: true,
      builder: (context) {
        return DeleteConversationDialog(history: history);
      },
    );
    if (!mounted || confirmed != true) {
      return;
    }
    await _deleteConversation(history);
  }

  /// Shares the host's current theme and desktop launcher with all sidebar tabs.
  Future<void> _openConversationInWindow(
    core_proxy.ChatHistoryListItem history,
  ) => DetachedChatWindowLauncher.openChat(
    chatId: history.id,
    title: history.title,
    themePreferenceSnapshot: OperitTheme.of(context).themePreferenceSnapshot,
  );

  /// Presents native workspace actions for a canonical conversation row.
  Future<void> _showConversationActionDialog(
    core_proxy.ChatHistoryListItem history,
  ) async {
    final canMoveUp = _canMoveConversationRelative(history, -1);
    final canMoveDown = _canMoveConversationRelative(history, 1);
    final action = await showDialog<ConversationAction>(
      context: context,
      useRootNavigator: true,
      builder: (context) {
        return ConversationActionDialog(
          history: history,
          canOpenInWindow: operitSupportsDesktopMultiWindow,
          canMoveUp: canMoveUp,
          canMoveDown: canMoveDown,
          canMoveToWorkspace: _workspaces.any(
            (workspace) => workspace.id != history.workspaceId,
          ),
        );
      },
    );
    if (!mounted || action == null) {
      return;
    }
    switch (action) {
      case ConversationAction.searchMessages:
        await _openMessageLookup(history);
      case ConversationAction.viewFavorites:
        await _openMessageLookup(history, favoritesOnly: true);
      case ConversationAction.openInWindow:
        await _openConversationInWindow(history);
      case ConversationAction.rename:
        await _showRenameConversationDialog(history);
      case ConversationAction.moveUp:
        await _moveConversationRelative(history, -1);
      case ConversationAction.moveDown:
        await _moveConversationRelative(history, 1);
      case ConversationAction.bindWorkspace:
        await _showBindWorkspaceDialog(history);
      case ConversationAction.moveToWorkspace:
        await _showMoveConversationToWorkspaceDialog(history);
      case ConversationAction.togglePinned:
        await _updateConversationPinned(history);
      case ConversationAction.toggleLocked:
        await _updateConversationLocked(history);
      case ConversationAction.promoteToRoot:
        await _runGroupMutation(
          () => _chatCoreProxy.promoteChatToRoot(chatId: history.id),
        );
      case ConversationAction.unbindWorkspace:
        await _showUnbindConversationWorkspaceDialog(history);
      case ConversationAction.delete:
        await _deleteConversation(history);
    }
  }

  Future<void> _openMessageLookup(
    core_proxy.ChatHistoryListItem history, {
    bool favoritesOnly = false,
  }) async {
    try {
      await _activateChat(history.id);
    } catch (_) {
      // Activation already exposes its failure in the sidebar.
      return;
    }
    ChatMessageLookupRequests.open(history.id, favoritesOnly: favoritesOnly);
  }

  Future<void> _showMoveConversationToWorkspaceDialog(
    core_proxy.ChatHistoryListItem history,
  ) async {
    final workspaceId = await showDialog<String>(
      context: context,
      useRootNavigator: true,
      builder: (context) => WorkspacePickerDialog(
        workspaces: _workspaces,
        currentWorkspaceId: history.workspaceId,
        onDeleteWorkspace: (workspace) => _deleteWorkspaceById(
          workspace.id,
          workspace.name,
        ),
        onRemoveWorkspaceTag: (workspace) =>
            _removeWorkspaceTagById(workspace.id, workspace.name),
      ),
    );
    if (!mounted || workspaceId == null) return;
    await _moveConversationToWorkspace(history, workspaceId);
  }

  /// Persists the workspace selected by the picker or a sidebar drop.
  Future<void> _moveConversationToWorkspace(
    core_proxy.ChatHistoryListItem history,
    String workspaceId,
  ) {
    return _runGroupMutation(
      () => _chatCoreProxy.moveChatToWorkspace(
        chatId: history.id,
        workspaceId: workspaceId,
      ),
    );
  }

  /// Detaches every chat from a workspace while keeping its record and files.
  Future<void> _unbindWorkspaceById(String workspaceId, String name) async {
    if (workspaceId.trim().isEmpty || _groupMutationPending) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: const Text('解除绑定'),
        content: Text(
          '确定解除工作区“$name”下所有会话的绑定吗？\n\n工作区记录与文件都会保留，之后可以重新绑定。',
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(context).pop(false),
            child: Text(context.l10n.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.of(context).pop(true),
            child: const Text('解除绑定'),
          ),
        ],
      ),
    );
    if (!mounted || confirmed != true) return;
    await _runGroupMutation(() async {
      await _chatCoreProxy.unbindWorkspace(workspaceId: workspaceId);
      await _loadWorkspaces();
    });
  }

  /// Clears workspace content while preserving the `.operit` created with it.
  Future<void> _resetWorkspaceById(String workspaceId, String name) async {
    if (workspaceId.trim().isEmpty || _groupMutationPending) return;
    final confirmed = await WorkspaceDangerConfirmDialog.show(
      context,
      title: '重置工作区',
      description: '确定重置工作区“$name”吗？\n\n其中的所有内容将被清空，仅保留创建工作区时生成的 .operit 配置。此操作不可撤销，请先备份重要文件。',
      confirmLabel: '确认重置',
    );
    if (!mounted || confirmed != true) return;
    await _runGroupMutation(() async {
      await _chatCoreProxy.resetWorkspace(workspaceId: workspaceId);
      await _loadWorkspaces();
    });
  }

  /// Removes the Operit workspace tag without deleting folder contents.
  Future<void> _removeWorkspaceTagById(String workspaceId, String name) async {
    if (workspaceId.trim().isEmpty || _groupMutationPending) return;
    final confirmed = await WorkspaceDangerConfirmDialog.show(
      context,
      title: '去除工作区标签',
      description: '确定去除工作区“$name”的标签吗？\n\n会话绑定与工作区记录将被清除；若目录为应用创建且仍保留默认 .operit 配置，也会一并清除。文件夹中的其他文件会保留，之后将不再作为 Operit 工作区显示。',
      confirmLabel: '去除标签',
    );
    if (!mounted || confirmed != true) return;
    await _runGroupMutation(() async {
      await _chatCoreProxy.removeWorkspaceTag(workspaceId: workspaceId);
      await _clearWorkspaceDirectoryPreferences(workspaceId);
      await _loadWorkspaces();
    });
  }

  Future<void> _clearWorkspaceDirectoryPreferences(String workspaceId) async {
    await _directoryPreferences.setDirectoryPinned(
      SidebarDirectory.workspace(workspaceId),
      false,
    );
    for (final layout in ['mobile', 'desktop']) {
      await _directoryPreferences.setSectionCollapsed(
        '$layout:workspace:$workspaceId',
        false,
      );
    }
  }

  /// Unbinds chats and deletes the workspace with typed confirmation.
  Future<void> _deleteWorkspaceById(
    String workspaceId,
    String name, {
    bool recordMissing = false,
  }) async {
    if (workspaceId.trim().isEmpty || _groupMutationPending) return;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => DeleteWorkspaceDialog(
        name: name,
        recordMissing: recordMissing,
      ),
    );
    if (!mounted || confirmed != true) return;
    await _runGroupMutation(() async {
      await _chatCoreProxy.deleteWorkspace(workspaceId: workspaceId);
      await _clearWorkspaceDirectoryPreferences(workspaceId);
      await _loadWorkspaces();
    });
  }

  Future<void> _deleteWorkspace(_WorkspaceSection section) async {
    final workspaceId = section.workspaceId;
    if (workspaceId == null || _groupMutationPending) return;
    await _deleteWorkspaceById(
      workspaceId,
      section.label,
      recordMissing: !section.canCreate,
    );
  }

  /// Lets a conversation detach an exact workspace binding even when its record is missing.
  Future<void> _showUnbindConversationWorkspaceDialog(
    core_proxy.ChatHistoryListItem history,
  ) async {
    await showDialog<void>(
      context: context,
      useRootNavigator: true,
      builder: (dialogContext) => WorkspaceUnbindDialog(
        onUnbindWorkspace: () async {
          final currentHistory = widget.histories
              .where((chat) => chat.id == history.id)
              .single;
          if (currentHistory.workspaceId != history.workspaceId) {
            throw StateError(dialogContext.l10n.workspaceUnbindChanged);
          }
          await _chatCoreProxy.unbindChatFromWorkspace(chatId: history.id);
        },
      ),
    );
  }

  /// Deletes a conversation and reports a policy refusal in the drawer.
  Future<void> _deleteConversation(
    core_proxy.ChatHistoryListItem history,
  ) async {
    setState(() {
      _errorMessage = null;
    });
    try {
      final deleted = await _chatCoreProxy.deleteChatHistory(
        chatId: history.id,
      );
      if (deleted || !mounted) {
        return;
      }
      final l10n = context.l10n;
      setState(() {
        _errorMessage = l10n.chatLockedCannotDelete;
      });
    } catch (error, stackTrace) {
      debugPrint('Failed to delete chat history: $error\n$stackTrace');
      if (!mounted) {
        return;
      }
      setState(() {
        _errorMessage = error.toString();
      });
    }
  }

  /// Commits only the native conversation title through its existing runtime operation.
  Future<void> _updateConversationTitle(
    core_proxy.ChatHistoryListItem history,
    String title,
  ) async {
    final normalizedTitle = title.trim();
    if (normalizedTitle.isEmpty || normalizedTitle == history.title) {
      return;
    }
    setState(() {
      _errorMessage = null;
    });
    try {
      await _chatCoreProxy.updateChatTitle(
        chatId: history.id,
        title: normalizedTitle,
      );
    } catch (error, stackTrace) {
      debugPrint('Failed to update chat title: $error\n$stackTrace');
      if (!mounted) {
        return;
      }
      setState(() {
        _errorMessage = error.toString();
      });
    }
  }

  Future<void> _updateConversationPinned(
    core_proxy.ChatHistoryListItem history,
  ) async {
    setState(() {
      _errorMessage = null;
    });
    try {
      await _chatCoreProxy.updateChatPinned(
        chatId: history.id,
        pinned: !history.pinned,
      );
    } catch (error, stackTrace) {
      debugPrint('Failed to update chat pinned state: $error\n$stackTrace');
      if (!mounted) {
        return;
      }
      setState(() {
        _errorMessage = error.toString();
      });
    }
  }

  Future<void> _updateConversationLocked(
    core_proxy.ChatHistoryListItem history,
  ) async {
    setState(() {
      _errorMessage = null;
    });
    try {
      await _chatCoreProxy.updateChatLocked(
        chatId: history.id,
        locked: !history.locked,
      );
    } catch (error, stackTrace) {
      debugPrint('Failed to update chat locked state: $error\n$stackTrace');
      if (!mounted) {
        return;
      }
      setState(() {
        _errorMessage = error.toString();
      });
    }
  }

  /// Groups unbound conversations together and preserves bound workspace identities.
  String _workspaceKey(core_proxy.ChatHistoryListItem history) {
    final id = history.workspaceId?.trim();
    return id == null || id.isEmpty ? 'workspace:unbound' : 'workspace:$id';
  }

  /// Distinguishes missing workspace records from conversations without a binding.
  String _workspaceLabel(core_proxy.ChatHistoryListItem history) {
    final id = history.workspaceId?.trim();
    if (id == null || id.isEmpty) {
      return context.l10n.uiDrawerContentWorkspaceLabel;
    }
    final name = history.workspaceName?.trim();
    if (name == null || name.isEmpty) {
      return context.l10n.uiDrawerContentWorkspaceLabel2;
    }
    return name;
  }

  bool _matchesHistory(core_proxy.ChatHistoryListItem history, String query) =>
      query.isEmpty ||
      history.title.toLowerCase().contains(query) ||
      (history.group ?? context.l10n.uiDrawerContentMatchesHistory)
          .toLowerCase()
          .contains(query) ||
      _workspaceLabel(history).toLowerCase().contains(query);

  /// Projects workspaces in display order, filtering branches only during search.
  List<_WorkspaceSection> _workspaceSections() {
    final query = _searchController.text.trim().toLowerCase();
    final historiesByWorkspace = _historyIndex.byWorkspace;

    /// Keeps each match's ancestors and preserves the original row order.
    ChatHistoryTree? visibleTree(ChatHistoryTree? tree) {
      if (query.isEmpty || tree == null) return tree;
      final ids = tree.matching((history) => _matchesHistory(history, query));
      if (ids.isEmpty) return null;
      if (ids.length == tree.histories.length) return tree;
      return ChatHistoryTree([
        for (final history in tree.histories)
          if (ids.contains(history.id)) history,
      ]);
    }

    final sections = <_WorkspaceSection>[];
    final unbound = visibleTree(historiesByWorkspace[null]);
    if (unbound != null) sections.add(_unboundSection(tree: unbound));

    final knownWorkspaceIds = <String>{};
    for (final workspace in _workspaces) {
      final workspaceId = workspace.id.trim();
      if (workspaceId.isEmpty) continue;
      knownWorkspaceIds.add(workspaceId);
      final tree = historiesByWorkspace[workspaceId];
      final workspaceMatches =
          query.isEmpty ||
          workspace.name.toLowerCase().contains(query) ||
          workspace.folders.any(
            (folder) => folder.path.toLowerCase().contains(query),
          );
      final visible = workspaceMatches ? tree : visibleTree(tree);
      if (!workspaceMatches && visible == null) continue;
      final section = _WorkspaceSection(
        tree: visible,
        key: 'workspace:$workspaceId',
        label: workspace.name,
        workspace: workspace,
        workspaceId: workspaceId,
        subtitle: workspace.folders.isEmpty
            ? null
            : workspace.folders.first.path,
        canCreate: true,
      );
      sections.add(section);
    }

    for (final entry in historiesByWorkspace.entries) {
      final workspaceId = entry.key;
      if (workspaceId == null || knownWorkspaceIds.contains(workspaceId)) {
        continue;
      }
      final visible = visibleTree(entry.value);
      if (visible == null) continue;
      final first = entry.value.histories.first;
      final section = _WorkspaceSection(
        tree: visible,
        key: _workspaceKey(first),
        label: _workspaceLabel(first),
        workspaceId: workspaceId,
        canCreate: false,
      );
      sections.add(section);
    }
    return [
      ...sections.where(
        (section) => _pinnedDirectories.contains(
          SidebarDirectory.workspace(section.workspaceId),
        ),
      ),
      ...sections.where(
        (section) => !_pinnedDirectories.contains(
          SidebarDirectory.workspace(section.workspaceId),
        ),
      ),
    ];
  }

  void _showGroupError(Object error) =>
      setState(() => _errorMessage = error.toString());

  /// Keeps desktop and mobile headings independent across drawer recreation.
  String _sectionKey(String id) =>
      widget.conversationsOnly ? 'desktop:$id' : 'mobile:$id';

  /// Reads the saved state independently of temporary search results.
  bool _isCollapsed(String id) => _collapsedSections.contains(_sectionKey(id));

  /// The preference subscription publishes the committed state to the drawer.
  Future<void> _toggleSection(String id) async {
    try {
      await _directoryPreferences.setSectionCollapsed(
        _sectionKey(id),
        !_isCollapsed(id),
      );
    } catch (error) {
      if (mounted) _showGroupError(error);
    }
  }

  /// Reveals one more page or resets the preview after the last page.
  void _advancePreview(String? key, bool complete) => setState(() {
    if (complete) {
      _previewExtras.remove(key);
    } else {
      _previewExtras[key] = (_previewExtras[key] ?? 0) + _previewStep;
    }
  });

  /// Limits native reordering to conversations within the same workspace.
  bool _canMoveConversationRelative(
    core_proxy.ChatHistoryListItem history,
    int delta,
  ) {
    final index = widget.histories.indexWhere((item) => item.id == history.id);
    final target = index + delta;
    return index >= 0 &&
        target >= 0 &&
        target < widget.histories.length &&
        _workspaceKey(history) == _workspaceKey(widget.histories[target]);
  }

  /// Moves a native workspace row without reading a role or plugin selection field.
  Future<void> _moveConversationRelative(
    core_proxy.ChatHistoryListItem history,
    int delta,
  ) async {
    if (!_canMoveConversationRelative(history, delta)) return;
    final index = widget.histories.indexWhere((item) => item.id == history.id);
    final reordered = List<core_proxy.ChatHistoryListItem>.of(widget.histories);
    reordered.insert(index + delta, reordered.removeAt(index));
    await _saveOrder(reordered, history);
  }

  /// Reorders within a workspace or changes the binding across workspaces.
  Future<void> _moveConversationTo(
    core_proxy.ChatHistoryListItem moved,
    core_proxy.ChatHistoryListItem target,
  ) async {
    if (moved.id == target.id) return;
    if (_workspaceKey(moved) != _workspaceKey(target)) {
      return _moveConversationToWorkspace(moved, target.workspaceId!.trim());
    }
    final from = widget.histories.indexWhere((item) => item.id == moved.id);
    final to = widget.histories.indexWhere((item) => item.id == target.id);
    if (from < 0 || to < 0) {
      throw StateError('The reordered conversation is no longer present.');
    }
    final reordered = List<core_proxy.ChatHistoryListItem>.of(widget.histories);
    reordered.insert(to, reordered.removeAt(from));
    await _runGroupMutation(() => _saveOrder(reordered, moved));
  }

  /// Persists native ordering through the generic canonical conversation operation.
  Future<void> _saveOrder(
    List<core_proxy.ChatHistoryListItem> reordered,
    core_proxy.ChatHistoryListItem moved,
  ) async {
    try {
      await _chatCoreProxy.updateChatOrder(
        reorderedHistories: reordered,
        movedItem: moved,
      );
    } catch (error) {
      if (mounted) setState(() => _errorMessage = error.toString());
    }
  }

  bool get _isChatRouteSelected =>
      widget.selectedRouteId ==
      ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.aiChat);

  /// Builds a native row with the original pin, lock, title, delete and detached-window actions.
  Widget _historyRow(
    core_proxy.ChatHistoryListItem history, {
    bool recent = false,
    int childCount = 0,
    bool childrenExpanded = false,
  }) => ConversationDrawerItem(
    key: ValueKey('${recent ? 'recent' : 'workspace'}-chat:${history.id}'),
    history: history,
    title: history.title,
    selected: _isChatRouteSelected && widget.currentChatId == history.id,
    isRunning: widget.activeStreamingChatIds.contains(history.id) &&
        !widget.attention.containsKey(history.id),
    attention: widget.attention[history.id],
    unread: _unreadChatIds.contains(history.id),
    appearance: widget.appearance,
    nested: false,
    childToggle: childCount == 0
        ? null
        : Tooltip(
            message: childrenExpanded
                ? context.l10n.uiDrawerContentMessage
                : context.l10n.uiDrawerContentMessage2((childCount).toString()),
            child: SizedBox(
              width: 20,
              height: 20,
              child: InkWell(
                key: ValueKey('chat-children:${history.id}'),
                borderRadius: BorderRadius.circular(6),
                onTap: () => setState(() {
                  if (!_expandedChatBranches.remove(history.id)) {
                    _expandedChatBranches.add(history.id);
                  }
                }),
                child: Icon(
                  childrenExpanded
                      ? Icons.keyboard_arrow_up
                      : Icons.keyboard_arrow_down,
                  size: 16,
                  color: widget.appearance.itemColor.withValues(alpha: 0.78),
                ),
              ),
            ),
          ),
    workspaceStyle: true,
    onClick: () => unawaited(_switchConversation(history)),
    onSearchMessages: () => unawaited(_openMessageLookup(history)),
    onViewFavorites: () =>
        unawaited(_openMessageLookup(history, favoritesOnly: true)),
    onRename: () => unawaited(_showRenameConversationDialog(history)),
    onBindWorkspace: () => unawaited(_showBindWorkspaceDialog(history)),
    onTogglePinned: () => unawaited(_updateConversationPinned(history)),
    onToggleLocked: () => unawaited(_updateConversationLocked(history)),
    onDelete: () => unawaited(_deleteConversation(history)),
    onSwipeDelete: () => unawaited(_showDeleteConversationDialog(history)),
    onLongPress: () => unawaited(_showConversationActionDialog(history)),
    canDetach: operitSupportsDesktopMultiWindow,
    onDetach: () => unawaited(
      DetachedChatWindowLauncher.openChat(
        chatId: history.id,
        title: history.title,
        themePreferenceSnapshot: OperitTheme.of(
          context,
        ).themePreferenceSnapshot,
      ).catchError((Object error, StackTrace stackTrace) {
        if (mounted) setState(() => _errorMessage = error.toString());
      }),
    ),
    onMoveTo: (moved) {
      if (recent) return;
      unawaited(_moveConversationTo(moved, history));
    },
    canAcceptDrop: (moved) =>
        !recent &&
        !_groupMutationPending &&
        (_workspaceKey(moved) == _workspaceKey(history) ||
            _workspaces.any(
              (workspace) => workspace.id.trim() == history.workspaceId?.trim(),
            )),
  );

  Widget _sidebarHeader(Widget tabs) {
    final onCollapse = widget.onCollapseSidebar;
    final desktopHeader = useTabletLayoutForContext(context);
    final topPadding = MediaQuery.paddingOf(context).top;
    final header = Padding(
      padding: EdgeInsets.only(top: desktopHeader ? topPadding : 26, right: 12),
      child: Row(
        children: <Widget>[
          Expanded(
            child: SidebarInfoCard(
              brandName: 'Operit',
              appearance: widget.appearance,
              trailing: tabs,
            ),
          ),
          if (onCollapse != null) ...<Widget>[
            const SizedBox(width: 4),
            ThemeSidebarButtonSurface(
              appearance: widget.appearance,
              color: Colors.transparent,
              borderRadius: BorderRadius.circular(8),
              child: IconButton(
                tooltip: widget.conversationsOnly
                    ? context.l10n.uiDrawerContentTooltip
                    : context.l10n.uiDrawerContentTooltip2,
                onPressed: onCollapse,
                icon: Icon(
                  Icons.chevron_left,
                  size: 20,
                  color: widget.appearance.itemColor.withValues(alpha: 0.82),
                ),
                visualDensity: VisualDensity.compact,
                padding: EdgeInsets.zero,
                constraints: const BoxConstraints(minWidth: 28, minHeight: 28),
              ),
            ),
          ],
        ],
      ),
    );
    return desktopHeader
        ? SizedBox(
            height: topPadding + ThemeTopBarChrome.toolbarHeight,
            child: header,
          )
        : header;
  }

  /// Separates the phone drawer's major sections using the active sidebar palette.
  Widget _sectionDivider({double height = 20}) => Divider(
    height: height,
    thickness: 1,
    indent: 20,
    endIndent: 20,
    color: widget.appearance.dividerColor,
  );

  /// Adds plugin navigation to the native workspace's existing scrolling surface.
  List<Widget> _pluginNavigationSlivers() => <Widget>[
    if (!widget.conversationsOnly && widget.pluginEntries.isNotEmpty)
      SliverToBoxAdapter(child: _pluginNavigationContent()),
  ];

  /// Sizes plugin navigation to its content for the owning sidebar scroll.
  Widget _pluginNavigationContent() => Column(
    mainAxisSize: MainAxisSize.min,
    children: <Widget>[
      _sectionDivider(height: 24),
      for (final entry in widget.pluginEntries)
        PluginNavigationDrawerItem(
          key: ValueKey(entry.entryId),
          entry: entry,
          selected: widget.selectedRouteId == entry.routeId,
          appearance: widget.appearance,
          onClick: () => widget.onNavigationEntrySelected(entry),
          onDockDragChanged: widget.onPluginDockDragChanged,
        ),
      SidebarDockEndDropTarget(
        controller: SidebarDockScope.maybeOf(context),
        location: SidebarDockLocation.primary,
        height: 18,
      ),
    ],
  );

  /// Uses the original native sliver layout, with no plugin UI route or loading substitution.
  Widget _workspaceContent(BuildContext context, {Widget? tabs}) {
    if (widget.conversationsOnly) {
      return _desktopWorkspaceContent(context, tabs: tabs);
    }
    final sections = _workspaceSections();
    final searching = _searchController.text.trim().isNotEmpty;
    final error = _errorMessage ?? widget.errorMessage;
    return Stack(
      children: <Widget>[
        CustomScrollView(
          controller: _historyScrollController,
          key: const PageStorageKey<String>('drawer-history-scroll'),
          primary: false,
          slivers: <Widget>[
            if (tabs != null) ...<Widget>[
              SliverToBoxAdapter(child: _sidebarHeader(tabs)),
              const SliverToBoxAdapter(child: SizedBox(height: 12)),
            ],
            SliverToBoxAdapter(
              child: RepaintBoundary(
                key: const ValueKey('workspace-create-toolbar'),
                child: Padding(
                  padding: const EdgeInsetsDirectional.only(
                    start: 14,
                    end: 12,
                    bottom: 8,
                  ),
                  child: Row(
                    children: <Widget>[
                      Expanded(child: _workspaceCreateBar()),
                      const SizedBox(width: 8),
                      _ToolbarIconButton(
                        icon: _searchExpanded
                            ? Icons.search_off_rounded
                            : Icons.search_rounded,
                        tooltip: _searchExpanded
                            ? context.l10n.uiDrawerContentTooltip3
                            : context.l10n.uiCollapsedDrawerContentHintText,
                        appearance: widget.appearance,
                        active: _searchExpanded || searching,
                        onClick: _toggleSearchExpanded,
                      ),
                    ],
                  ),
                ),
              ),
            ),
            SliverToBoxAdapter(
              child: AnimatedSize(
                duration: const Duration(milliseconds: 180),
                curve: Curves.easeOutCubic,
                child: _searchExpanded
                    ? Padding(
                        padding: const EdgeInsetsDirectional.only(
                          start: 12,
                          end: 12,
                          bottom: 12,
                        ),
                        child: ConversationSearchField(
                          controller: _searchController,
                          appearance: widget.appearance,
                        ),
                      )
                    : const SizedBox.shrink(),
              ),
            ),
            if (error != null)
              SliverToBoxAdapter(
                child: SidebarStatusText(
                  text: error,
                  appearance: widget.appearance,
                ),
              ),
            _workspaceHistorySliver(sections, searching),
            if (sections.isEmpty && !widget.loading)
              SliverToBoxAdapter(
                child: SidebarStatusText(
                  text: searching
                      ? context.l10n.uiDrawerContentText
                      : context.l10n.uiDrawerContentText2,
                  appearance: widget.appearance,
                ),
              ),
            ..._pluginNavigationSlivers(),
            const SliverToBoxAdapter(child: SizedBox(height: 16)),
          ],
        ),
        if (widget.loading && widget.histories.isEmpty && error == null)
          Positioned.fill(
            child: IgnorePointer(
              child: Center(
                child: M3LoadingIndicator(
                  color: widget.appearance.statusAvailableColor,
                ),
              ),
            ),
          ),
      ],
    );
  }

  /// Keeps global navigation outside plugin content while embedding the real tab host.
  @override
  Widget build(BuildContext context) {
    final theme = OperitTheme.of(context);
    return Column(
      children: <Widget>[
        Expanded(
          child: ChatSidebarTabHost(
            clients: _clients,
            chats: widget.histories,
            currentChatId: _isChatRouteSelected ? widget.currentChatId : null,
            activeStreamingChatIds: widget.activeStreamingChatIds,
            headerBuilder: (context, tabs) => Column(
              children: <Widget>[
                _sidebarHeader(tabs),
                const SizedBox(height: 12),
              ],
            ),
            workspaceBuilder: _workspaceContent,
            workspaceWithTabsBuilder: (context, tabs) =>
                _workspaceContent(context, tabs: tabs),
            pluginFooter:
                widget.conversationsOnly || widget.pluginEntries.isEmpty
                ? null
                : _pluginNavigationContent(),
            onActivateChat: _activateChat,
            onOpenChatInWindow: operitSupportsDesktopMultiWindow
                ? _openConversationInWindow
                : null,
          ),
        ),
        if (!widget.conversationsOnly) ...<Widget>[
          _sectionDivider(height: 1),
          Padding(
            padding: const EdgeInsets.fromLTRB(14, 8, 14, 16),
            child: Row(
              children: <Widget>[
                Expanded(
                  child: BottomSidebarAction(
                    icon: Icons.inventory_2_outlined,
                    label: context.l10n.packageManager,
                    appearance: widget.appearance,
                    selected:
                        widget.selectedRouteId ==
                        ScreenRouteRegistry.routeIdOf(
                          ScreenRouteRegistry.packageManager,
                        ),
                    onClick: () => _openNavigation('main.package_manager'),
                  ),
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: BottomSidebarAction(
                    icon: Icons.settings_outlined,
                    label: context.l10n.settings,
                    appearance: widget.appearance,
                    selected:
                        widget.selectedRouteId ==
                        ScreenRouteRegistry.routeIdOf(
                          ScreenRouteRegistry.settings,
                        ),
                    onClick: () => _openNavigation('main.settings'),
                  ),
                ),
                const SizedBox(width: 8),
                Builder(
                  builder: (buttonContext) => _BottomThemeToggleButton(
                    appearance: widget.appearance,
                    darkThemeActive: theme.isDark(context),
                    onToggle: () => theme.toggle(buttonContext),
                  ),
                ),
              ],
            ),
          ),
        ],
      ],
    );
  }
}

class _WorkspaceCreateBar extends StatelessWidget {
  /// Creates the production new-chat action with the sidebar button material.
  const _WorkspaceCreateBar({
    required this.onCreateConversation,
    required this.onCreateGroup,
    required this.onCreateWorkspace,
    required this.appearance,
  });
  final VoidCallback? onCreateConversation;
  final VoidCallback onCreateGroup;
  final VoidCallback onCreateWorkspace;
  final NavigationDrawerAppearance appearance;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    final enabled = onCreateConversation != null;
    final contentColor = enabled
        ? scheme.onPrimaryContainer
        : scheme.onSurface.withValues(alpha: 0.38);
    return SizedBox(
      height: 34,
      child: ThemeSidebarButtonSurface(
        appearance: appearance,
        color: enabled
            ? scheme.primaryContainer
            : scheme.onSurface.withValues(alpha: 0.08),
        borderRadius: BorderRadius.circular(17),
        child: Row(
          children: [
            Expanded(
              child: InkWell(
                key: const ValueKey('workspace-create-chat'),
                borderRadius: BorderRadius.circular(17),
                hoverColor: contentColor.withValues(alpha: 0.08),
                focusColor: contentColor.withValues(alpha: 0.10),
                splashColor: contentColor.withValues(alpha: 0.10),
                highlightColor: contentColor.withValues(alpha: 0.10),
                onTap: onCreateConversation,
                child: Center(
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Icon(Icons.add_rounded, size: 17, color: contentColor),
                      const SizedBox(width: 6),
                      Flexible(
                        child: Text(
                          context.l10n.uiCollapsedDrawerContentTooltip,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: TextStyle(
                            fontSize: 13,
                            fontWeight: OperitFontWeight.medium,
                            color: contentColor,
                            letterSpacing: -0.1,
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
            VerticalDivider(
              width: 1,
              thickness: 1,
              indent: 8,
              endIndent: 8,
              color: contentColor.withValues(alpha: 0.3),
            ),
            SizedBox.square(
              dimension: 34,
              child: SidebarMoreMenuButton<VoidCallback>(
                key: const ValueKey('workspace-create-menu'),
                color: contentColor,
                position: PopupMenuPosition.under,
                onSelected: (create) => create(),
                actions: [
                  SidebarMenuAction(
                    value: onCreateGroup,
                    icon: Icons.create_new_folder_outlined,
                    label: context.l10n.uiDrawerContentLabel,
                  ),
                  SidebarMenuAction(
                    value: onCreateWorkspace,
                    icon: Icons.workspaces_outline,
                    label: context.l10n.workspaceCreateTitle,
                  ),
                ],
                child: Icon(
                  Icons.keyboard_arrow_down_rounded,
                  size: 18,
                  color: contentColor,
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _WorkspaceSection {
  /// Retains complete native conversation rows for grouping, preview and search.
  _WorkspaceSection({
    required this.key,
    required this.label,
    this.workspaceId,
    this.workspace,
    this.tree,
    this.subtitle,
    required this.canCreate,
  });
  final String key;
  final String label;
  final String? workspaceId;
  final core_proxy.Workspace? workspace;
  final String? subtitle;
  final bool canCreate;
  final ChatHistoryTree? tree;
}

enum _WorkspaceQuickAction {
  createChat,
  createGroup,
  settings,
  togglePinned,
  unbind,
  reset,
  removeTag,
  delete,
}

class _WorkspaceHeader extends StatelessWidget {
  const _WorkspaceHeader({
    super.key,
    required this.label,
    this.subtitle,
    this.unbound = false,
    this.flat = false,
    required this.pinned,
    required this.expanded,
    required this.appearance,
    required this.canCreate,
    required this.onToggleExpanded,
    required this.onCreateConversation,
    this.onCreateGroup,
    this.onSettings,
    required this.onTogglePinned,
    this.onUnbind,
    this.onReset,
    this.onRemoveTag,
    this.onDelete,
  });

  final String label;
  final String? subtitle;
  final bool unbound;
  final bool flat;
  final bool pinned;
  final bool expanded;
  final NavigationDrawerAppearance appearance;
  final bool canCreate;
  final VoidCallback onToggleExpanded;
  final VoidCallback onCreateConversation;
  final VoidCallback? onCreateGroup;
  final VoidCallback? onSettings;
  final VoidCallback onTogglePinned;
  final VoidCallback? onUnbind;
  final VoidCallback? onReset;
  final VoidCallback? onRemoveTag;
  final VoidCallback? onDelete;

  void _select(_WorkspaceQuickAction action) {
    switch (action) {
      case _WorkspaceQuickAction.createChat:
        onCreateConversation();
      case _WorkspaceQuickAction.createGroup:
        onCreateGroup?.call();
      case _WorkspaceQuickAction.settings:
        onSettings?.call();
      case _WorkspaceQuickAction.togglePinned:
        onTogglePinned();
      case _WorkspaceQuickAction.unbind:
        onUnbind?.call();
      case _WorkspaceQuickAction.reset:
        onReset?.call();
      case _WorkspaceQuickAction.removeTag:
        onRemoveTag?.call();
      case _WorkspaceQuickAction.delete:
        onDelete?.call();
    }
  }

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsetsDirectional.only(start: 14, end: 12),
    child: InkWell(
      borderRadius: BorderRadius.circular(8),
      onTap: onToggleExpanded,
      child: Padding(
        padding: const EdgeInsetsDirectional.fromSTEB(8, 4, 6, 4),
        child: Row(
          children: <Widget>[
            if (!unbound && !flat) ...<Widget>[
              Icon(
                Icons.folder_outlined,
                size: 15,
                color: appearance.itemColor.withValues(alpha: 0.82),
              ),
              const SizedBox(width: 7),
            ],
            Expanded(
              child: Tooltip(
                message: subtitle?.trim().isNotEmpty == true
                    ? subtitle!
                    : label,
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.labelLarge?.copyWith(
                    color: appearance.titleColor,
                    fontSize: 12.5,
                    fontWeight: OperitFontWeight.medium,
                  ),
                ),
              ),
            ),
            if (pinned) ...<Widget>[
              const SizedBox(width: 4),
              Icon(
                Icons.push_pin_rounded,
                size: 13,
                color: appearance.itemColor.withValues(alpha: 0.65),
              ),
            ],
            const SizedBox(width: 4),
            _WorkspaceActionsMenu(
              appearance: appearance,
              pinned: pinned,
              canCreate: canCreate,
              canCreateGroup: onCreateGroup != null,
              canConfigure: onSettings != null,
              canUnbind: onUnbind != null,
              canReset: onReset != null,
              canRemoveTag: onRemoveTag != null,
              onSelected: _select,
              canDelete: onDelete != null,
            ),
            const SizedBox(width: 4),
            Icon(
              expanded ? Icons.expand_less : Icons.expand_more,
              size: 18,
              color: appearance.itemColor.withValues(alpha: 0.70),
            ),
          ],
        ),
      ),
    ),
  );
}

class _BottomThemeToggleButton extends StatelessWidget {
  const _BottomThemeToggleButton({
    required this.appearance,
    required this.darkThemeActive,
    required this.onToggle,
  });

  final NavigationDrawerAppearance appearance;
  final bool darkThemeActive;
  final VoidCallback onToggle;

  @override
  Widget build(BuildContext context) => ThemeBottomThemeToggleButton(
    appearance: appearance,
    darkThemeActive: darkThemeActive,
    tooltip: darkThemeActive
        ? context.l10n.uiCollapsedDrawerContentTooltip2
        : context.l10n.uiCollapsedDrawerContentTooltip3,
    onToggle: onToggle,
  );
}

class _ToolbarIconButton extends StatelessWidget {
  const _ToolbarIconButton({
    required this.icon,
    required this.tooltip,
    required this.appearance,
    required this.onClick,
    this.active = false,
  });

  final IconData icon;
  final String tooltip;
  final NavigationDrawerAppearance appearance;
  final VoidCallback onClick;
  final bool active;

  @override
  Widget build(BuildContext context) {
    return ThemeDrawerToolbarIconButton(
      icon: icon,
      tooltip: tooltip,
      appearance: appearance,
      onClick: onClick,
      active: active,
    );
  }
}

class _HistoryLimitButton extends StatelessWidget {
  /// Creates the inline control for a group's conversation preview.
  const _HistoryLimitButton({
    super.key,
    required this.icon,
    required this.label,
    required this.desktop,
    required this.appearance,
    required this.onClick,
  });

  final IconData icon;
  final String label;
  final bool desktop;
  final NavigationDrawerAppearance appearance;
  final VoidCallback onClick;

  /// Renders the reversible preview toggle inline with its conversation group.
  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: EdgeInsetsDirectional.only(start: desktop ? 28.5 : 38, end: 12),
      child: TextButton(
        onPressed: onClick,
        style: TextButton.styleFrom(
          padding: EdgeInsets.zero,
          alignment: AlignmentDirectional.centerStart,
          minimumSize: Size(0, desktop ? 26 : 30),
          tapTargetSize: MaterialTapTargetSize.shrinkWrap,
          foregroundColor: appearance.itemColor.withValues(alpha: 0.6),
          textStyle: Theme.of(context).textTheme.labelSmall?.copyWith(
            fontSize: 11,
            fontWeight: OperitFontWeight.regular,
          ),
        ),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Flexible(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
              ),
            ),
            const SizedBox(width: 3),
            Icon(icon, size: 14),
          ],
        ),
      ),
    );
  }
}

class _WorkspaceActionsMenu extends StatelessWidget {
  const _WorkspaceActionsMenu({
    required this.appearance,
    required this.pinned,
    required this.canCreate,
    required this.canCreateGroup,
    required this.canConfigure,
    this.canUnbind = false,
    this.canReset = false,
    this.canRemoveTag = false,
    required this.canDelete,
    required this.onSelected,
  });

  final NavigationDrawerAppearance appearance;
  final bool pinned;
  final bool canCreate;
  final bool canCreateGroup;
  final bool canConfigure;
  final bool canUnbind;
  final bool canReset;
  final bool canRemoveTag;
  final bool canDelete;
  final ValueChanged<_WorkspaceQuickAction> onSelected;

  @override
  Widget build(BuildContext context) =>
      SidebarMoreMenuButton<_WorkspaceQuickAction>(
        compact: true,
        tooltip: context.l10n.uiDrawerContentTooltip4,
        color: appearance.itemColor.withValues(alpha: 0.78),
        onSelected: onSelected,
        actions: <SidebarMenuAction<_WorkspaceQuickAction>>[
          SidebarMenuAction(
            value: _WorkspaceQuickAction.createChat,
            icon: Icons.add_comment_outlined,
            label: context.l10n.uiCollapsedDrawerContentTooltip,
            enabled: canCreate,
          ),
          if (canCreateGroup)
            SidebarMenuAction(
              value: _WorkspaceQuickAction.createGroup,
              icon: Icons.create_new_folder_outlined,
              label: context.l10n.uiDrawerContentLabel,
              enabled: canCreate,
            ),
          if (canConfigure)
            SidebarMenuAction(
              value: _WorkspaceQuickAction.settings,
              icon: Icons.settings_outlined,
              label: context.l10n.workspaceSetupTitle,
            ),
          SidebarMenuAction(
            value: _WorkspaceQuickAction.togglePinned,
            icon: pinned ? Icons.push_pin_outlined : Icons.push_pin_rounded,
            label: pinned ? context.l10n.unpin : context.l10n.pin,
          ),
          if (canUnbind)
            SidebarMenuAction(
              value: _WorkspaceQuickAction.unbind,
              icon: Icons.link_off,
              label: '解除绑定',
              dividerBefore: true,
            ),
          if (canReset)
            SidebarMenuAction(
              value: _WorkspaceQuickAction.reset,
              icon: Icons.restart_alt_rounded,
              label: '重置工作区',
              danger: true,
            ),
          if (canRemoveTag)
            SidebarMenuAction(
              value: _WorkspaceQuickAction.removeTag,
              icon: Icons.link_off_rounded,
              label: '去除工作区标签',
            ),
          if (canDelete)
            SidebarMenuAction(
              value: _WorkspaceQuickAction.delete,
              icon: Icons.delete_outline_rounded,
              label: '解绑并删除工作区',
              dividerBefore: !canUnbind && !canReset && !canRemoveTag,
              danger: true,
            ),
        ],
      );
}
