// ignore_for_file: file_names

import 'package:flutter/material.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../../../l10n/AppLocalization.dart';

/// Reuse the node that opened this replica. The transcript must not issue
/// another discovery request or treat a remote turn as local work.
class MossReplica extends InheritedWidget {
  const MossReplica({
    super.key,
    required this.nodeId,
    this.greeting,
    this.onActivity,
    required this.headerHeight,
    required super.child,
  });

  final String nodeId;
  final String? greeting;
  final ValueChanged<bool>? onActivity;
  final double headerHeight;

  static double headerHeightOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<MossReplica>()?.headerHeight ??
      0;

  static String? greetingOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<MossReplica>()?.greeting;

  static String? localNodeOf(BuildContext context) =>
      context.dependOnInheritedWidgetOfExactType<MossReplica>()?.nodeId;

  static void reportActivity(BuildContext context, bool busy) {
    final report = context.dependOnInheritedWidgetOfExactType<MossReplica>()?.onActivity;
    if (report != null) report(busy);
  }

  @override
  bool updateShouldNotify(MossReplica oldWidget) =>
      nodeId != oldWidget.nodeId ||
      onActivity != oldWidget.onActivity ||
      greeting != oldWidget.greeting ||
      headerHeight != oldWidget.headerHeight;
}

/// A synced assistant placeholder has no local stream. Only acknowledge a
/// matching, unfinished pair. Never infer failure or trigger another send.
bool mossAwaitingRemoteReply(
  List<core.ChatMessage> messages,
  String? localNode,
) {
  if (localNode == null || localNode.isEmpty || messages.length < 2) {
    return false;
  }
  final reply = messages.last;
  final user = messages[messages.length - 2];
  if (reply.sender != 'ai' ||
      user.sender != 'user' ||
      reply.completedAt != 0 ||
      reply.contentStream != null ||
      reply.displayMode == core.ChatMessageDisplayMode.hiddenPlaceholder ||
      reply.pluginExtensions.containsKey('host.moss.receipt') ||
      reply.pluginExtensions.containsKey('host.moss.artifacts')) {
    return false;
  }
  final turn = reply.pluginExtensions['host.moss.turn'];
  final origin = user.pluginExtensions['host.moss.turn'];
  if (turn is! Map ||
      origin is! Map ||
      origin['status'] != 'accepted' ||
      turn['status'] != 'streaming' ||
      turn['userTimestamp'] != user.timestamp ||
      origin['userTimestamp'] != user.timestamp ||
      turn['id'] != origin['id'] ||
      turn['worker'] != origin['worker']) {
    return false;
  }
  final id = turn['id'];
  final worker = turn['worker'];
  return id is String &&
      id.isNotEmpty &&
      worker is String &&
      worker.trim().isNotEmpty &&
      worker != localNode &&
      reply.parts.every(
        (part) =>
            part.kind == core.MessagePartKind.markdown &&
            part.content.trim().isEmpty,
      );
}

String mossRemoteReplyLabel(
  BuildContext context,
) => switch (Localizations.localeOf(context).languageCode) {
  'zh' => '另一台设备已接收消息，回复尚未同步。可继续聊天。',
  'fr' =>
    'Message reçu sur un autre appareil. Réponse non synchronisée. Vous pouvez continuer.',
  _ =>
    'Received on another device. Reply not yet synced. You can keep chatting.',
};

/// Ephemeral feedback. Raw tool names, arguments and status text stay private.
String mossActivityLabel(
  BuildContext context,
  core.InputProcessingState state,
) {
  final language = Localizations.localeOf(context).languageCode;
  if (state.message == 'moss_submitting') {
    return switch (language) {
      'zh' => '正在发送…',
      'fr' => 'Envoi…',
      _ => 'Sending…',
    };
  }
  if (state.tag == 'ExecutingTool' &&
      state.toolName == 'manage_moss_schedules') {
    return switch (language) {
      'zh' => '正在确认任务状态…',
      'fr' => 'Vérification de la tâche…',
      _ => 'Checking task status…',
    };
  }
  if (state.tag == 'ExecutingTool' || state.tag == 'ToolProgress') {
    if (state.toolName == 'generate_video') {
      return language == 'zh' ? '正在生成视频…' : 'Generating video…';
    }
    if (state.toolName == 'generate_image') {
      return language == 'zh' ? '正在生成图片…' : 'Generating image…';
    }
    return switch (language) {
      'zh' => '正在执行，等待结果…',
      'fr' => 'Exécution en cours…',
      _ => 'Working on your request…',
    };
  }
  if (state.tag == 'ProcessingToolResult' ||
      state.message == 'enhanced_receiving_tool_result') {
    return switch (language) {
      'zh' => '正在整理结果…',
      'fr' => 'Préparation du résultat…',
      _ => 'Preparing the result…',
    };
  }
  return context.l10n.processingMessage;
}

/// A live message owns the placeholder until its first visible Markdown.
class MossReplyActivity extends InheritedWidget {
  const MossReplyActivity({
    super.key,
    required this.label,
    required super.child,
  });

  final String label;

  static bool inMoss(BuildContext context) =>
      context.getInheritedWidgetOfExactType<MossReplyActivity>() != null;

  static Widget? placeholder(BuildContext context, Color textColor) {
    final activity = context
        .dependOnInheritedWidgetOfExactType<MossReplyActivity>();
    if (activity == null) return null;
    return Semantics(
      liveRegion: true,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          SizedBox.square(
            dimension: 13,
            child: CircularProgressIndicator(
              strokeWidth: 1.6,
              color: textColor,
            ),
          ),
          const SizedBox(width: 9),
          Flexible(
            child: Text(activity.label, style: TextStyle(color: textColor)),
          ),
        ],
      ),
    );
  }

  @override
  bool updateShouldNotify(MossReplyActivity oldWidget) =>
      label != oldWidget.label;
}
