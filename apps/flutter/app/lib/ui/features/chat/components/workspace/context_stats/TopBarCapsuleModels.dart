// ignore_for_file: file_names

import 'package:operit2/l10n/legacy_ru_ui.dart';
import 'dart:math' as math;

import 'package:flutter/material.dart';

import '../../../../../../core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import '../../../../../../l10n/generated/app_localizations.dart';
import '../../style/MessageHeaderMetadata.dart';
import '../../style/input/common/InputProcessingStatusLane.dart';

/// Semantic visual tone of the elongated top-bar status capsule.
enum TopBarCapsuleTone { idle, active, success, warning, error }

/// Kinetic icon style rendered in the leading slot of the top-bar capsule.
enum TopBarCapsuleIconKind {
  usageRing,
  compacting,
  completedBurst,
  routingFiber,
  executingCompute,
  linkAlert,
}

/// Visual sub-mode inside the context usage block.
enum ContextVisualMode { segmented, telemetry }

/// Display strategy for the single-line dynamic peer node label.
enum NodeLabelDisplayMode { auto, nameOnly, taskOnly }

/// Visual activity state of an optical-fiber curve connecting two nodes.
enum FiberLinkState { idle, active, preview, handoff, bidirectional, broken }

/// Effective context budget derived from the model cap and summary ratio.
class ContextBudgetSnapshot {
  const ContextBudgetSnapshot({
    required this.effectiveLimit,
    required this.rawMaxTokens,
    required this.compressionRatio,
  });

  /// Context ceiling used for percentage, capacity bar fill, and headroom.
  /// When auto-summary is enabled (`0 < ratio < 1`), this is `rawMaxTokens * ratio`.
  final int effectiveLimit;

  /// Full configured model max context capacity shown alongside as supplement.
  final int rawMaxTokens;

  /// Active summary threshold ratio when it lowers [effectiveLimit] below [rawMaxTokens].
  final double? compressionRatio;

  bool get hasLimit => effectiveLimit > 0;

  bool get hasCompressionSupplement =>
      rawMaxTokens > 0 && effectiveLimit > 0 && effectiveLimit < rawMaxTokens;
}

/// Resolves the active context limit and supplementary model cap from [summary].
ContextBudgetSnapshot resolveContextBudget(
  core_proxy.ChatInputMenuSummary? summary,
) {
  if (summary == null || summary.maxContextTokens <= 0) {
    return const ContextBudgetSnapshot(
      effectiveLimit: 0,
      rawMaxTokens: 0,
      compressionRatio: null,
    );
  }
  final rawMax = summary.maxContextTokens;
  final ratio = summary.summaryThresholdRatio;
  if (ratio != null && ratio.isFinite && ratio > 0 && ratio < 1.0) {
    final compressed = math.max(1, (rawMax * ratio).round());
    return ContextBudgetSnapshot(
      effectiveLimit: compressed,
      rawMaxTokens: rawMax,
      compressionRatio: compressed < rawMax ? ratio : null,
    );
  }
  return ContextBudgetSnapshot(
    effectiveLimit: rawMax,
    rawMaxTokens: rawMax,
    compressionRatio: null,
  );
}

/// Formats a normalized `0.0..1.0` cache hit ratio (e.g. `0%`, `81.2%`, `100%`).
String formatCacheHitPercentage(double ratio) {
  final clamped = ratio.clamp(0.0, 1.0) * 100.0;
  final fixed = clamped.toStringAsFixed(1);
  return fixed.endsWith('.0')
      ? '${fixed.substring(0, fixed.length - 2)}%'
      : '$fixed%';
}

/// One segment displayed in the Scheme A context usage bar.
class ContextSegmentEntry {
  const ContextSegmentEntry({
    required this.id,
    required this.label,
    required this.tokens,
    required this.color,
  });

  final String id;
  final String label;
  final int tokens;
  final Color color;
}

/// Immutable presentation snapshot consumed by [TopBarDynamicCapsule].
class TopBarCapsulePresentation {
  const TopBarCapsulePresentation({
    required this.iconKey,
    required this.iconKind,
    required this.tone,
    required this.label,
    required this.tooltip,
    this.compactLabel,
    this.progressFraction,
    this.contextPercentage,
  });

  final String iconKey;
  final TopBarCapsuleIconKind iconKind;
  final TopBarCapsuleTone tone;
  final String label;
  final String tooltip;
  final String? compactLabel;
  final double? progressFraction;
  final double? contextPercentage;
}

/// Aggregated state inputs used to derive [TopBarCapsulePresentation].
class TopBarActivitySnapshot {
  const TopBarActivitySnapshot({
    required this.summary,
    required this.loadingSummary,
    required this.summaryFailed,
    required this.processingState,
    required this.routeStatus,
    required this.routeFailed,
    required this.topology,
    required this.compacting,
    required this.recentCompactedSavedTokens,
    required this.recentCompactCompleted,
    required this.switchingDeviceId,
    required this.recentSwitchedDeviceName,
  });

  final core_proxy.ChatInputMenuSummary? summary;
  final bool loadingSummary;
  final bool summaryFailed;
  final core_proxy.InputProcessingState processingState;
  final core_proxy.BindingRouteStatus? routeStatus;
  final bool routeFailed;
  final core_proxy.RuntimeDeviceSpaceTopology? topology;
  final bool compacting;
  final int? recentCompactedSavedTokens;
  final bool recentCompactCompleted;
  final String? switchingDeviceId;
  final String? recentSwitchedDeviceName;
}

/// Resolves live activity inputs into a decoupled capsule presentation.
///
/// Additional runtime states can be inserted into the priority chain below
/// without modifying the capsule widget itself.
class TopBarCapsuleResolver {
  const TopBarCapsuleResolver._();

  static TopBarCapsulePresentation resolve(
    TopBarActivitySnapshot snapshot,
    AppLocalizations l10n,
  ) {
    final pct = _contextUsagePercentage(snapshot.summary);
    final ownerDevice = _resolveOwnerDevice(snapshot);
    final ownerShort = _resolveOwnerShortLabel(snapshot, ownerDevice);

    // 1. Node handoff / route switching
    final switchingId = snapshot.switchingDeviceId;
    final routeTransitioning =
        snapshot.routeStatus != null &&
        snapshot.routeStatus!.activeNodeId.isNotEmpty &&
        snapshot.routeStatus!.activeNodeId != snapshot.routeStatus!.ownerNodeId;
    if (switchingId != null || routeTransitioning) {
      final targetId = switchingId ?? snapshot.routeStatus!.ownerNodeId;
      final targetDevice = _findDevice(snapshot.topology, targetId);
      final targetShort = targetDevice != null
          ? shortDeviceLabel(
              targetDevice,
              isLocal: targetDevice.deviceId == snapshot.topology?.currentDeviceId,
            )
          : ruUiText('节点');
      return TopBarCapsulePresentation(
        iconKey: 'routing',
        iconKind: TopBarCapsuleIconKind.routingFiber,
        tone: TopBarCapsuleTone.active,
        label: (isRussianUi ? 'Передача → $targetShort' : '交接 → $targetShort'),
        tooltip: (isRussianUi ? 'Задача передаётся на $targetShort' : '正在将任务路由交接至 $targetShort'),
        progressFraction: 0.65,
        contextPercentage: pct,
      );
    }

    // 2. Recent route handoff completion pulse
    if (snapshot.recentSwitchedDeviceName case final switchedName?) {
      return TopBarCapsulePresentation(
        iconKey: 'completed',
        iconKind: TopBarCapsuleIconKind.completedBurst,
        tone: TopBarCapsuleTone.success,
        label: (isRussianUi ? 'Активно: $switchedName' : '已切换 · $switchedName'),
        tooltip: (isRussianUi ? 'Задача передана на $switchedName' : '任务已交接至 $switchedName'),
        contextPercentage: pct,
      );
    }

    // 3. Context summarization / compaction
    final isSummarizing =
        snapshot.compacting || snapshot.processingState.tag == 'Summarizing';
    if (isSummarizing) {
      final stageProgress = snapshot.processingState.tag == 'Summarizing'
          ? summaryStageProgress(snapshot.processingState.message)
          : 0.35;
      final stageLabel = _compactStageLabel(snapshot.processingState, l10n);
      return TopBarCapsulePresentation(
        iconKey: 'compacting',
        iconKind: TopBarCapsuleIconKind.compacting,
        tone: TopBarCapsuleTone.active,
        label: stageLabel,
        tooltip: stageLabel,
        progressFraction: stageProgress.clamp(0.15, 0.95),
        contextPercentage: pct,
      );
    }

    // 4. Recent compaction completion pulse
    if (snapshot.recentCompactCompleted) {
      final saved = snapshot.recentCompactedSavedTokens;
      final label = saved != null && saved > 0
          ? (isRussianUi ? 'Сжато · Сэкономлено: ${formatCompactTokenCount(saved)}' : '压缩完毕 · 省 ${formatCompactTokenCount(saved)}')
          : ruUiText('压缩完毕');
      return TopBarCapsulePresentation(
        iconKey: 'completed',
        iconKind: TopBarCapsuleIconKind.completedBurst,
        tone: TopBarCapsuleTone.success,
        label: label,
        tooltip: label,
        contextPercentage: pct,
      );
    }

    // 5. Route error or unreachable owner node
    if (snapshot.routeFailed || snapshot.routeStatus?.ownerReachable == false) {
      final nodeLabel = ownerShort ?? ruUiText('执行节点');
      return TopBarCapsulePresentation(
        iconKey: 'link-alert',
        iconKind: TopBarCapsuleIconKind.linkAlert,
        tone: TopBarCapsuleTone.error,
        label: (isRussianUi ? '$nodeLabel · Не в сети' : '$nodeLabel · 离线'),
        tooltip: (isRussianUi ? 'Нет связи с узлом $nodeLabel' : '无法连接到执行节点 $nodeLabel'),
        contextPercentage: pct,
      );
    }

    // 6. Active model / tool execution
    final processing = snapshot.processingState;
    if (_isActiveExecutionState(processing)) {
      final activity = _executionActivityLabel(processing);
      final prefix = ownerShort != null ? '$ownerShort · ' : '';
      return TopBarCapsulePresentation(
        iconKey: 'executing',
        iconKind: TopBarCapsuleIconKind.executingCompute,
        tone: TopBarCapsuleTone.active,
        label: '$prefix$activity',
        tooltip: '$prefix$activity',
        compactLabel: switch (processing.tag) {
          'ExecutingTool' || 'ToolProgress' => ruUiText('调用工具'),
          'ProcessingToolResult' => ruUiText('处理结果'),
          _ => activity,
        },
        contextPercentage: pct,
      );
    }

    // 7. Error state from chat processing
    if (processing.tag == 'Error') {
      final nodeLabel = ownerShort ?? ruUiText('会话');
      return TopBarCapsulePresentation(
        iconKey: 'link-alert',
        iconKind: TopBarCapsuleIconKind.linkAlert,
        tone: TopBarCapsuleTone.error,
        label: (isRussianUi ? '$nodeLabel · Ошибка' : '$nodeLabel · 异常'),
        tooltip: processing.message.trim().isNotEmpty
            ? processing.message.trim()
            : ruUiText('执行发生异常'),
        contextPercentage: pct,
      );
    }

    // 8. Idle telemetry ring + percentage + active node
    final budget = resolveContextBudget(snapshot.summary);
    final String idleLabel;
    if (snapshot.loadingSummary) {
      idleLabel = ownerShort != null ? '... · $ownerShort' : '...';
    } else if (pct == null) {
      idleLabel = ownerShort ?? '';
    } else {
      final pctText = '${pct.toStringAsFixed(0)}%';
      idleLabel = ownerShort != null ? '$pctText · $ownerShort' : pctText;
    }
    final pctTooltip = snapshot.loadingSummary
        ? l10n.loading
        : pct == null
        ? '--'
        : '${pct.toStringAsFixed(0)}%';
    final limitHint = budget.hasCompressionSupplement
        ? (isRussianUi ? ' (порог сжатия ${formatCompactTokenCount(budget.effectiveLimit)} / макс. ${formatCompactTokenCount(budget.rawMaxTokens)})' : '（压缩阈值 ${formatCompactTokenCount(budget.effectiveLimit)} / 最大 ${formatCompactTokenCount(budget.rawMaxTokens)}）')
        : '';
    final cacheRate = snapshot.summary?.cacheHitRate;
    final cacheHint = cacheRate != null
        ? (isRussianUi ? ' · Из кэша: ${formatCacheHitPercentage(cacheRate)}' : ' · 缓存命中 ${formatCacheHitPercentage(cacheRate)}')
        : '';
    final tone = pct != null && pct >= 90
        ? TopBarCapsuleTone.error
        : pct != null && pct >= 80
        ? TopBarCapsuleTone.warning
        : TopBarCapsuleTone.idle;
    return TopBarCapsulePresentation(
      iconKey: 'ring-$pctTooltip-${tone.name}',
      iconKind: TopBarCapsuleIconKind.usageRing,
      tone: tone,
      label: idleLabel,
      tooltip: snapshot.summaryFailed
          ? l10n.contextStatsSummaryLoadFailed
          : (isRussianUi ? 'Контекст: $pctTooltip$limitHint$cacheHint${ownerShort != null ? ' · $ownerShort' : ''}' : '上下文占用 $pctTooltip$limitHint$cacheHint${ownerShort != null ? ' · $ownerShort' : ''}'),
      contextPercentage: pct,
    );
  }

  static double? _contextUsagePercentage(core_proxy.ChatInputMenuSummary? s) {
    final budget = resolveContextBudget(s);
    if (s == null || !budget.hasLimit) return null;
    return s.currentWindowSize / budget.effectiveLimit * 100;
  }

  static core_proxy.RuntimeDeviceSpaceDevice? _resolveOwnerDevice(
    TopBarActivitySnapshot snapshot,
  ) {
    final topology = snapshot.topology;
    if (topology == null) return null;
    final ownerId = snapshot.routeStatus?.ownerIsLocal == true
        ? topology.currentDeviceId
        : snapshot.routeStatus?.ownerNodeId;
    if (ownerId == null || ownerId.isEmpty) return null;
    return _findDevice(topology, ownerId);
  }

  static String? _resolveOwnerShortLabel(
    TopBarActivitySnapshot snapshot,
    core_proxy.RuntimeDeviceSpaceDevice? ownerDevice,
  ) {
    final topology = snapshot.topology;
    if (ownerDevice != null) {
      return shortDeviceLabel(
        ownerDevice,
        isLocal: ownerDevice.deviceId == topology?.currentDeviceId,
      );
    }
    if (snapshot.routeStatus?.ownerIsLocal == true) {
      return ruUiText('本机');
    }
    return null;
  }

  static core_proxy.RuntimeDeviceSpaceDevice? _findDevice(
    core_proxy.RuntimeDeviceSpaceTopology? topology,
    String id,
  ) {
    if (topology == null) return null;
    for (final device in topology.devices) {
      if (device.deviceId == id) return device;
    }
    return null;
  }

  static String _compactStageLabel(
    core_proxy.InputProcessingState state,
    AppLocalizations l10n,
  ) {
    if (state.tag != 'Summarizing') return ruUiText('正在压缩中…');
    final msg = inputProcessingStatusText(l10n, state);
    if (msg.isEmpty) return ruUiText('正在压缩中…');
    return msg;
  }

  static bool _isActiveExecutionState(core_proxy.InputProcessingState state) {
    return switch (state.tag) {
      'Processing' ||
      'Connecting' ||
      'Receiving' ||
      'ExecutingTool' ||
      'ToolProgress' ||
      'ProcessingToolResult' ||
      'ExecutingPlan' => true,
      _ => false,
    };
  }

  static String _executionActivityLabel(core_proxy.InputProcessingState state) {
    return switch (state.tag) {
      'ExecutingTool' || 'ToolProgress' =>
        state.toolName.trim().isNotEmpty ? state.toolName.trim() : ruUiText('执行工具'),
      'ProcessingToolResult' =>
        state.toolName.trim().isNotEmpty ? (isRussianUi ? 'Обработка: ${state.toolName.trim()}' : '整理 ${state.toolName.trim()}') : ruUiText('处理结果'),
      'Connecting' => ruUiText('连接模型'),
      'Receiving' => ruUiText('生成中'),
      'ExecutingPlan' => ruUiText('执行计划'),
      'Processing' => ruUiText('处理中'),
      _ => ruUiText('运行中'),
    };
  }
}

/// Formats a concise node name for capsule and topology chips.
String shortDeviceLabel(
  core_proxy.RuntimeDeviceSpaceDevice device, {
  required bool isLocal,
}) {
  if (isLocal) return ruUiText('本机');
  final trimmed = device.deviceName.trim();
  if (trimmed.isEmpty) return device.platform;
  final firstWord = trimmed.split(RegExp(r'\s+')).first;
  if (trimmed.length <= 12) return trimmed;
  return firstWord.length <= 12 ? firstWord : '${firstWord.substring(0, 11)}…';
}
