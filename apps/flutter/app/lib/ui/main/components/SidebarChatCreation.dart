// ignore_for_file: file_names

import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../../data/preferences/UserPreferencesManager.dart';
import '../../features/moss/MossConversation.dart';
import '../../common/contributions/ChatSidebarTabCatalog.dart';
import 'ChatHistoryTree.dart';

/// Inherits its workspace and only a visible root group from an unbound chat.
Future<({String? workspaceId, String? groupName})> sidebarNewChatLocation({
  required GeneratedCoreProxyClients clients,
  required List<core_proxy.ChatHistoryListItem> histories,
  required String? currentChatId,
}) async {
  final tabId = await UserPreferencesManager(
    clients: clients,
  ).loadChatSidebarTab();
  if (tabId != UserPreferencesManager.CHAT_SIDEBAR_WORKSPACE_TAB) {
    final tabs = await loadChatSidebarTabs(
      clients: clients,
      useEnglish: false,
      onlyId: tabId,
    );
    if (tabs.isNotEmpty) return (workspaceId: null, groupName: null);
  }
  for (final history in histories) {
    if (history.id != currentChatId) continue;
    final workspaceId = history.workspaceId?.trim();
    if (workspaceId != null && workspaceId.isNotEmpty) {
      return (workspaceId: workspaceId, groupName: null);
    }
    final tree = ChatHistoryTree([
      for (final chat in histories)
        if (chat.workspaceId == history.workspaceId) chat,
    ]);
    final branch = tree.matching((chat) => chat.id == currentChatId);
    final root = tree.roots.singleWhere((chat) => branch.contains(chat.id));
    final group = root.group?.trim();
    return (
      workspaceId: null,
      groupName: group == null || group.isEmpty ? null : group,
    );
  }
  return (workspaceId: null, groupName: null);
}

/// Assigns the native group before opening the new conversation.
Future<String> createSidebarConversation({
  required GeneratedCoreProxyClients clients,
  required String? workspaceId,
  required String? groupName,
}) async {
  final core = clients.chatRuntimeHolderMain;
  final id = await core.createNewChat(
    setAsCurrentChat: groupName == null,
    sourceChatId: null,
    parentChatId: null,
    workspaceId: workspaceId,
    input: null,
  );
  if (groupName != null) {
    await core.updateChatGroups(chatIds: [id], groupName: groupName);
    await core.switchChat(chatId: id);
  }
  return id;
}

/// Selects the latest untitled, empty draft for startup navigation.
core_proxy.ChatHistoryListItem? pickReusableEmptyChat({
  required Iterable<core_proxy.ChatHistoryListItem> histories,
}) {
  core_proxy.ChatHistoryListItem? target;
  var targetUpdatedAt = -1;
  for (final history in histories) {
    final title = history.title.trim();
    if (history.id == mossConversationId || history.messageCount != 0 ||
        (title.isNotEmpty && title != 'New Chat')) {
      continue;
    }
    final updatedAt = int.tryParse(history.updatedAt) ?? 0;
    if (updatedAt > targetUpdatedAt) {
      targetUpdatedAt = updatedAt;
      target = history;
    }
  }
  return target;
}
