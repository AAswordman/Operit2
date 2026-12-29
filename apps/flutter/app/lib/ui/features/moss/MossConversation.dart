// ignore_for_file: file_names

import '../../../core/proxy/generated/CoreProxyModels.g.dart';
import 'MossArtifacts.dart';
import 'MossReceiptLink.dart';

/// Reserved Core conversation ID used by the native Moss route.
const mossConversationId = 'moss-main';

/// The workspace and its sidebar never select the dedicated Moss conversation.
String? workspaceChatId(String? id) => id == mossConversationId ? null : id;

/// Core filters live Moss events before dispatch. Persisted snapshots still
/// contain the complete tool history, so retain only the final answer here.
List<ChatMessage> mossVisibleMessages(List<ChatMessage> messages) {
  final visible = <ChatMessage>[];
  final receipts = <int, ChatMessage>{};
  var hasIntervention = false;
  for (final message in messages) {
    final row = message.sender == 'ai' ? _mossResult(message) : message;
    if (row == null) continue;
    hasIntervention |= row.pluginExtensions.containsKey('host.moss.intervention');
    if (message.sender == 'ai' &&
        message.contentStream == null &&
        message.pluginExtensions.containsKey('host.moss.receipt')) {
      receipts[visible.length] = message;
    }
    visible.add(row);
  }
  return receipts.isEmpty && !hasIntervention
      ? visible
      : MossReceiptWindow(visible, receipts);
}

ChatMessage? _mossResult(ChatMessage message) {
  final live = message.contentStream;
  final parts = message.parts.toList()
    ..sort((left, right) => left.sequence.compareTo(right.sequence));
  final lastTool = parts.lastIndexWhere(
    (part) =>
        part.kind == MessagePartKind.toolCall ||
        part.kind == MessagePartKind.toolResult,
  );
  final result = parts
      .skip(lastTool + 1)
      .where((part) => part.kind == MessagePartKind.markdown)
      .toList(growable: false);
  if (live == null && !result.any((part) => part.content.trim().isNotEmpty)) {
    // Never inspect pre-tool Markdown for attachments. Only the saved
    // delivery can keep a completed, text-free answer in the transcript.
    final delivery = message.pluginExtensions[mossArtifactsKey];
    if (delivery is! Map ||
        delivery['items'] is! List ||
        (delivery['items'] as List).isEmpty) {
      return null;
    }
  }
  if (result.length == parts.length) return message;
  return mossMessageWithParts(message, result);
}

ChatMessage mossMessageWithParts(
  ChatMessage message,
  List<MessagePart> result,
) => ChatMessage(
  sender: message.sender,
  parts: result,
  timestamp: message.timestamp,
  roleName: message.roleName,
  pluginExtensions: message.pluginExtensions,
  selectedVariantIndex: message.selectedVariantIndex,
  variantCount: message.variantCount,
  provider: message.provider,
  modelName: message.modelName,
  inputTokens: message.inputTokens,
  outputTokens: message.outputTokens,
  cachedInputTokens: message.cachedInputTokens,
  sentAt: message.sentAt,
  outputDurationMs: message.outputDurationMs,
  waitDurationMs: message.waitDurationMs,
  completedAt: message.completedAt,
  displayMode: message.displayMode,
  isFavorite: message.isFavorite,
  contentStream: message.contentStream,
);
