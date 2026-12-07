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

/// Selects the current empty chat or the most recently updated empty candidate.
core_proxy.ChatHistoryListItem? pickReusableEmptyChat({
  required Iterable<core_proxy.ChatHistoryListItem> histories,
  String? currentChatId,
}) {
  core_proxy.ChatHistoryListItem? target;
  var targetUpdatedAt = -1;
  for (final history in histories) {
    if (history.messageCount != 0) continue;
    if (history.id == currentChatId) return history;
    final updatedAt = int.tryParse(history.updatedAt) ?? 0;
    if (updatedAt > targetUpdatedAt) {
      targetUpdatedAt = updatedAt;
      target = history;
    }
  }
  return target;
}

/// Restricts new-chat reuse to the requested workspace; null selects unbound chats.
String? pickReusableEmptyChatId({
  required List<core_proxy.ChatHistoryListItem> histories,
  required String? currentChatId,
  String? workspaceId,
}) => pickReusableEmptyChat(
  histories: histories.where((history) => history.workspaceId == workspaceId),
  currentChatId: currentChatId,
)?.id;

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
