// ignore_for_file: file_names

import 'dart:convert';

import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import 'ChatWaitTrace.dart';

/// Produces an unambiguous package-and-entry namespace without decoding plugin input.
String chatSidebarTabIdentity(String packageName, String entryId) =>
    jsonEncode(<String>[packageName, entryId]);

/// Retains a sidebar registration together with its exact owning Compose route.
class ChatSidebarTab {
  /// Stores only entries validated by the catalog reader.
  const ChatSidebarTab._({
    required this.id,
    required this.entry,
    required this.route,
    required this.plugin,
  });

  final String id;
  final core_proxy.ToolPkgNavigationEntry entry;
  final core_proxy.ToolPkgUiRoute route;
  final core_proxy.ToolPkgContainerRuntime plugin;
}

/// Validates each sidebar tab against its runtime and one owned Compose route.
Future<List<ChatSidebarTab>> loadChatSidebarTabs({
  required GeneratedCoreProxyClients clients,
  required bool useEnglish,
  String? onlyId,
  String? chatId,
}) async {
  final manager = clients.application.packageManager();
  final results = await Future.wait<Object>(<Future<Object>>[
    manager
        .getToolPkgNavigationEntries(useEnglish: useEnglish)
        .traceChatWait('sidebar.getToolPkgNavigationEntries', chatId),
    manager
        .getToolPkgUiRoutes(runtime: 'compose_dsl', useEnglish: useEnglish)
        .traceChatWait('sidebar.getToolPkgUiRoutes', chatId),
  ]);
  final entries = results[0] as List<core_proxy.ToolPkgNavigationEntry>;
  final routes = results[1] as List<core_proxy.ToolPkgUiRoute>;
  final ids = <String>{};
  final tabs = <ChatSidebarTab>[];
  for (final entry in entries) {
    if (entry.surface != 'chat_sidebar_tabs') {
      continue;
    }
    final id = chatSidebarTabIdentity(
      entry.containerPackageName,
      entry.entryId,
    );
    if (onlyId != null && id != onlyId) continue;
    if (entry.containerPackageName.trim().isEmpty ||
        entry.entryId.trim().isEmpty ||
        !ids.add(id)) {
      throw StateError('Invalid or duplicate sidebar tab registration: $id');
    }
    final plugin = await manager.getToolPkgContainerRuntime(
      containerPackageName: entry.containerPackageName,
    );
    if (plugin == null) continue;
    final route = routes
        .where(
          (route) =>
              route.containerPackageName == entry.containerPackageName &&
              route.routeId == entry.routeId,
        )
        .singleOrNull;
    if (route == null ||
        route.runtime != 'compose_dsl' ||
        route.routeId.trim().isEmpty ||
        route.screen.trim().isEmpty ||
        entry.action != null) {
      throw StateError(
        'Sidebar tab requires one exact registered Compose route: $id',
      );
    }
    tabs.add(
      ChatSidebarTab._(id: id, entry: entry, route: route, plugin: plugin),
    );
  }
  tabs.sort((left, right) => left.entry.order.compareTo(right.entry.order));
  return List<ChatSidebarTab>.unmodifiable(tabs);
}
