// ignore_for_file: file_names
import 'package:flutter/widgets.dart';
import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core;

/// Returns the directory context owned by this message, independent of live text.
({String? basePath, String? nodeId}) markdownFileContextForParts(
  List<core.MessagePart> parts,
) {
  for (final part in parts) {
    final base = part.attributes['file_base_path']?.trim();
    if (base != null && base.isNotEmpty) {
      return (basePath: base, nodeId: part.attributes['file_node_id']);
    }
  }
  return (basePath: null, nodeId: null);
}

class MarkdownFileScope extends InheritedWidget {
  const MarkdownFileScope({
    super.key,
    required this.basePath,
    required this.nodeId,
    this.liveChatId,
    this.messageTimestamp,
    required this.clients,
    required super.child,
  });

  /// Associates live output with its executing chat until the message carries its own origin.
  factory MarkdownFileScope.forParts({
    Key? key,
    required List<core.MessagePart> parts,
    required GeneratedCoreProxyClients clients,
    required Widget child,
    String? fallbackBasePath,
    String? liveChatId,
    int? messageTimestamp,
  }) {
    final context = markdownFileContextForParts(parts);
    return MarkdownFileScope(
      key: key,
      basePath: context.basePath ?? fallbackBasePath,
      nodeId: context.nodeId,
      liveChatId: context.nodeId == null ? liveChatId : null,
      messageTimestamp: messageTimestamp,
      clients: clients,
      child: child,
    );
  }
  final String? basePath;
  final String? nodeId;
  final String? liveChatId;
  final int? messageTimestamp;
  final GeneratedCoreProxyClients clients;
  static MarkdownFileScope? maybeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<MarkdownFileScope>();
  @override
  bool updateShouldNotify(MarkdownFileScope oldWidget) =>
      basePath != oldWidget.basePath ||
      nodeId != oldWidget.nodeId ||
      liveChatId != oldWidget.liveChatId ||
      messageTimestamp != oldWidget.messageTimestamp ||
      clients != oldWidget.clients;
}
