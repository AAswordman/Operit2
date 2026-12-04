// ignore_for_file: file_names

import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../../data/preferences/UserPreferencesManager.dart';

/// Inherits only the selected chat's workspace while the native tab is selected.
Future<String?> sidebarNewChatWorkspaceId({
  required GeneratedCoreProxyClients clients,
  required List<core_proxy.ChatHistoryListItem> histories,
  required String? currentChatId,
}) async {
  final tabId = await UserPreferencesManager(
    clients: clients,
  ).loadChatSidebarTab();
  if (tabId != UserPreferencesManager.CHAT_SIDEBAR_WORKSPACE_TAB) return null;
  for (final history in histories) {
    if (history.id == currentChatId) return history.workspaceId;
  }
  return null;
}

/// Picks an existing empty conversation for reuse so startup and plain
/// new-chat requests stop accumulating blank conversations.
///
/// The current conversation wins when it is already empty; otherwise the most
/// recently updated empty conversation inside [workspaceId] is returned. A null
/// workspace selects unbound conversations. Null means a new chat is needed.
String? pickReusableEmptyChatId({
  required List<core_proxy.ChatHistoryListItem> histories,
  required String? currentChatId,
  String? workspaceId,
}) {
  if (currentChatId != null) {
    for (final history in histories) {
      if (history.id == currentChatId &&
          history.messageCount == 0 &&
          history.workspaceId == workspaceId) {
        return currentChatId;
      }
    }
  }
  String? target;
  var targetUpdatedAt = -1;
  for (final history in histories) {
    if (history.messageCount != 0 || history.workspaceId != workspaceId) {
      continue;
    }
    final updatedAt = int.tryParse(history.updatedAt) ?? 0;
    if (updatedAt > targetUpdatedAt) {
      targetUpdatedAt = updatedAt;
      target = history.id;
    }
  }
  return target;
}

/// Loads the conversation list and resolves the reusable empty conversation.
Future<String?> reusableEmptyChatId({
  required GeneratedChatRuntimeHolderMainCoreProxy chatRuntimeHolderMain,
  required String? currentChatId,
  String? workspaceId,
}) async {
  final histories = await chatRuntimeHolderMain
      .chatHistoryListItemsFlow()
      .first;
  return pickReusableEmptyChatId(
    histories: histories,
    currentChatId: currentChatId,
    workspaceId: workspaceId,
  );
}
