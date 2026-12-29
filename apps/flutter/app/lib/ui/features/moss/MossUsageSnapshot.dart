// ignore_for_file: file_names

import 'dart:async';

import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart';
import 'MossConversation.dart';
import 'MossRequestEvidence.dart';
import 'MossUsageCounts.dart';

/// Only the routed window and the configured hard limit enter this calculation.
/// Neither the session counters nor the ordinary-chat summary threshold apply.
class MossContextWindow {
  const MossContextWindow(this.summary);

  final ChatInputMenuSummary summary;

  int? get estimate =>
      summary.currentWindowSize > 0 ? summary.currentWindowSize : null;
  int? get limit =>
      summary.maxContextTokens > 0 ? summary.maxContextTokens : null;

  double? get fraction {
    final used = estimate;
    final max = limit;
    return used == null || max == null ? null : used / max;
  }

  int? get remaining {
    final used = estimate;
    final max = limit;
    if (used == null || max == null) return null;
    return used >= max ? 0 : max - used;
  }

  static Future<MossContextWindow> read(
    GeneratedCoreProxyClients clients,
  ) async {
    final summary = await clients.chatRuntimeHolderMain
        .chatInputMenuSummary(chatId: mossConversationId)
        .timeout(const Duration(seconds: 5));
    return MossContextWindow(summary);
  }
}

/// A selected reply variant in the display window. Never retain message bodies,
/// streams, reasoning, task notification text or arbitrary plugin extensions.
class MossTurnSample {
  MossTurnSample._(ChatMessage message, this.lastRequest)
    : timestamp = message.timestamp,
      variant = message.selectedVariantIndex,
      completedAt = message.completedAt,
      waitMs = message.waitDurationMs,
      outputMs = message.outputDurationMs,
      model = message.modelName,
      counts = MossUsageCounts.turn(message);

  final int timestamp;
  final int variant;
  final int completedAt;
  final int waitMs;
  final int outputMs;
  final String model;
  final MossUsageCounts counts;
  final MossRequestEvidence? lastRequest;

  static List<MossTurnSample> fromWindow(List<ChatMessage> messages) {
    final turns = <MossTurnSample>[];
    for (final message in messages) {
      if (message.sender != 'ai') continue;
      final extensions = message.pluginExtensions;
      if (extensions.containsKey('host.moss.schedule') ||
          extensions.containsKey('host.moss.intervention') ||
          extensions.containsKey('host.chat.scheduled')) {
        continue;
      }
      final evidence = MossRequestEvidence.parse(
        extensions[MossRequestEvidence.extensionKey],
      );
      turns.add(MossTurnSample._(message, evidence));
    }
    return turns..sort((a, b) => a.timestamp.compareTo(b.timestamp));
  }
}

/// The most recent result in this display window, kept separate from turns
/// and ledger totals. A newer delivery without usage must stay unknown.
class MossBackgroundSample {
  const MossBackgroundSample._(this.timestamp, this.usage, this.lastRequest);

  final int timestamp;
  final MossBackgroundUsage usage;
  final MossRequestEvidence? lastRequest;

  static MossBackgroundSample? latestInWindow(List<ChatMessage> messages) {
    ChatMessage? latest;
    for (final message in messages) {
      if (!MossBackgroundUsage.isResult(message)) continue;
      if (latest == null || message.timestamp > latest.timestamp) {
        latest = message;
      }
    }
    if (latest == null) return null;
    final usage = MossBackgroundUsage.fromMessage(latest)!;
    final evidence = !usage.hasData
        ? null
        : MossRequestEvidence.parse(
            latest.pluginExtensions[MossRequestEvidence.extensionKey],
          );
    return MossBackgroundSample._(
      latest.timestamp,
      usage,
      evidence?.background == true ? evidence : null,
    );
  }
}

/// Observation of one Core at a point in time. A null source means the read
/// failed, while an empty list means a successful read returned no matching rows.
class MossUsageSnapshot {
  const MossUsageSnapshot({
    required this.localNodeId,
    required this.capturedAt,
    required this.window,
    required this.binding,
    required this.route,
    required this.deviceNames,
    required this.turns,
    this.latestBackground,
    required this.hasOlder,
    required this.hasNewer,
    required this.requests,
  });

  final String localNodeId;
  final DateTime capturedAt;
  final MossContextWindow? window;
  final FunctionModelBinding? binding;
  final BindingRouteStatus? route;
  final Map<String, String>? deviceNames;
  final List<MossTurnSample>? turns;
  final MossBackgroundSample? latestBackground;
  final bool? hasOlder;
  final bool? hasNewer;
  final List<UsageRequestRecord>? requests;

  /// A missing count on the most recent closed reply must not expose the
  /// previous reply's measurements as if they belonged to that turn.
  MossTurnSample? get lastClosedTurn {
    if (hasNewer != false) return null;
    return turns?.reversed.where((turn) => turn.completedAt > 0).firstOrNull;
  }

  UsageRequestRecord? get latestRequest => requests?.lastOrNull;

  static List<UsageRequestRecord> chatRequests(List<UsageRequestRecord> rows) {
    final chat = rows
        .where(
          (row) =>
              row.chatId == mossConversationId &&
              row.functionType == FunctionType.chat &&
              (row.source == UsageRequestSource.chatResponse ||
                  row.source == UsageRequestSource.toolResultResponse),
        )
        .toList();
    chat.sort((a, b) {
      final order = a.createdAtMs.compareTo(b.createdAtMs);
      return order == 0 ? a.id.compareTo(b.id) : order;
    });
    return chat;
  }

  /// A watch can deliver its snapshot before the transport acknowledges close.
  /// Stream.first waits for that acknowledgement, so the view can remain stuck
  /// even after data arrived and the stream timeout has been disarmed.
  static Future<T> _snapshot<T>(Stream<T> source, Duration timeout) {
    final result = Completer<T>();
    final subscription = source.listen(
      (value) {
        if (!result.isCompleted) result.complete(value);
      },
      onError: (Object error, StackTrace trace) {
        if (!result.isCompleted) result.completeError(error, trace);
      },
      onDone: () {
        if (!result.isCompleted) {
          result.completeError(StateError('MOSS watch closed before snapshot'));
        }
      },
    );
    return result.future.timeout(timeout).whenComplete(() {
      // Start cleanup on success, failure and timeout. A late close cannot
      // invalidate the observation or hold up other independent sources.
      subscription.cancel().ignore();
    });
  }

  /// Only open the ledger and the bounded message window on explicit inspection.
  static Future<MossUsageSnapshot> read(
    GeneratedCoreProxyClients clients,
    String localNodeId,
  ) async {
    const timeout = Duration(seconds: 6);
    const id = mossConversationId;
    final chat = clients.chatRuntimeHolderMain;
    final (
      window,
      binding,
      route,
      deviceNames,
      replies,
      page,
      requests,
    ) = await (
      _read(() => MossContextWindow.read(clients)),
      _read(() => chat.chatModelBinding(chatId: id).timeout(timeout)),
      _read(
        () => clients.serverCoreNodeRouter
            .bindingRouteStatus(key: id)
            .timeout(timeout),
      ),
      _read(() async {
        final topology = await clients.serverRuntimeRemoteLinkService
            .deviceSpaceTopology()
            .timeout(timeout);
        return {
          for (final device in topology.devices)
            if (device.deviceName.trim().isNotEmpty)
              device.deviceId: device.deviceName.trim(),
        };
      }),
      _read(() async {
        final messages = await _snapshot(
          chat.chatMessagesFlow(chatId: id),
          timeout,
        );
        return (
          turns: MossTurnSample.fromWindow(messages),
          background: MossBackgroundSample.latestInWindow(messages),
        );
      }),
      _read(() async {
        final state = await _snapshot(chat.chatStateFlow(chatId: id), timeout);
        if (state.currentChatId != id || state.isLoadingDisplayWindow) {
          throw StateError('MOSS display window is changing');
        }
        return (state.hasOlderDisplayHistory, state.hasNewerDisplayHistory);
      }),
      _read(
        () async => chatRequests(
          await clients.repositoryUsageStatisticsStore
              .getRequestRecordsByChat(chatId: id)
              .timeout(timeout),
        ),
      ),
    ).wait;
    return MossUsageSnapshot(
      localNodeId: localNodeId,
      capturedAt: DateTime.now().toUtc(),
      window: window,
      binding: binding,
      route: route,
      deviceNames: deviceNames,
      turns: replies?.turns,
      latestBackground: replies?.background,
      hasOlder: page?.$1,
      hasNewer: page?.$2,
      requests: requests,
    );
  }

  /// Project read failures separately, without copying transport errors (which
  /// can contain private configuration or paths) into the UI or JSON.
  static Future<T?> _read<T>(Future<T> Function() read) async {
    try {
      return await read();
    } catch (_) {
      return null;
    }
  }
}
