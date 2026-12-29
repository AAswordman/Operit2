// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import '../../../../../data/preferences/UserPreferencesManager.dart';
import '../../../../common/ChatMessageIdentity.dart';
import '../../../../common/ModelDisplayName.dart';
import '../../../moss/MossRequestEvidence.dart';
import '../../../moss/MossUsageCounts.dart';
import '../../viewmodel/ChatViewModel.dart';

/// Returns the primary header title for a cursor-style AI message.
String cursorAiPrimaryTitle(
  ChatUiMessage message,
  ThemePreferenceSnapshot snapshot, {
  AppLocalizations? l10n,
}) {
  if (message.roleName.isEmpty ||
      readChatMessageIdentity(message)?.usesProviderLogo == true) {
    return formatModelDisplayName(message.modelName);
  }
  if (snapshot.showRoleName && message.roleName.isNotEmpty) {
    return message.roleName;
  }
  return (l10n ?? AppLocalizationContext.current).chatMessageResponse;
}

/// Returns the participant name or the actual model identity for bubble messages.
String bubbleAiPrimaryTitle(
  ChatUiMessage message,
  ThemePreferenceSnapshot snapshot,
) {
  if (message.roleName.isEmpty ||
      readChatMessageIdentity(message)?.usesProviderLogo == true) {
    return formatModelDisplayName(message.modelName);
  }
  return snapshot.showRoleName ? message.roleName : '';
}

/// Returns the compact model and provider label when enabled in preferences.
String formatModelProviderLabel(
  ChatUiMessage message,
  ThemePreferenceSnapshot snapshot,
) {
  final modelIsPrimary =
      message.roleName.isEmpty ||
      readChatMessageIdentity(message)?.usesProviderLogo == true;
  final showModel =
      !modelIsPrimary && snapshot.showModelName && message.modelName.isNotEmpty;
  final showProvider =
      snapshot.showModelProvider && message.provider.isNotEmpty;
  if (showModel && showProvider) {
    return '${formatModelDisplayName(message.modelName)} · ${message.provider}';
  }
  if (showModel) {
    return formatModelDisplayName(message.modelName);
  }
  if (showProvider) {
    return message.provider;
  }
  return '';
}

/// Formats token, cache, speed, timing, and timestamp metrics into a compact
/// summary that can wrap when displayed.
String formatMessageStatsText(
  ChatUiMessage message,
  ThemePreferenceSnapshot snapshot, {
  AppLocalizations? l10n,
  DateTime? now,
  bool compactMoss = false,
}) {
  final parts = <String>[];
  if (snapshot.showMessageTokenStats) {
    final tokenText = compactMoss
        ? _mossTurnText(message, l10n ?? AppLocalizationContext.current)
        : formatCompactTokenStats(message, l10n: l10n);
    if (tokenText.isNotEmpty) {
      parts.add(tokenText);
    }
  }
  if (snapshot.showMessageTimingStats) {
    final timingText = formatCompactTimingStats(message);
    if (timingText.isNotEmpty) {
      parts.add(timingText);
    }
  }
  if (snapshot.showMessageTimestamp) {
    final timestampText = formatSmartMessageTimestamp(message, now: now);
    if (timestampText.isNotEmpty) {
      parts.add(timestampText);
    }
  }
  return parts.join(' · ');
}

/// A reply can span many requests. Keep that scope visible on touch screens
/// where the full metadata tooltip is not always open.
String _mossTurnText(ChatUiMessage message, AppLocalizations l10n) {
  final background = MossBackgroundUsage.fromMessage(message);
  if (background != null) {
    return _backgroundText(background, l10n, compact: true);
  }
  final counts = MossUsageCounts.turn(message);
  if (!counts.hasData) return '';
  final label = switch (l10n.localeName.split('_').first) {
    'zh' => '本轮累计',
    'fr' => 'Total du tour',
    _ => 'Turn total',
  };
  String count(int? value) =>
      value == null ? '—' : formatCompactTokenCount(value);
  final rate = counts.hitRate;
  final cache = l10n.chatMessageCacheShort(
    rate == null ? '—' : '${count(counts.cached)} ${(rate * 100).round()}%',
  );
  final last = _mossLastRequestLabel(message, l10n, compact: true);
  return [
    '$label ↑${count(counts.input)} ↓${count(counts.output)} ($cache)',
    if (last != null) '· $last',
  ].join(' ');
}

/// Both layouts identify the worker by the same short alias as the usage
/// panel. Do not expose a task ID, raw node ID or prompt in this header.
String _backgroundText(
  MossBackgroundUsage usage,
  AppLocalizations l10n, {
  required bool compact,
}) {
  final language = l10n.localeName.split('_').first;
  String t(String zh, String en, String fr) => switch (language) {
    'zh' => zh,
    'fr' => fr,
    _ => en,
  };
  final id = usage.worker;
  final worker = id == null
      ? t('执行设备未知', 'Unknown worker', 'Appareil inconnu')
      : "${t('执行设备', 'Worker', 'Appareil')} ${mossUsageAlias('node', id)!.substring(0, 8)}";
  if (usage.conflict) {
    return [
      worker,
      t(
        '后台用量来源不一致',
        'Conflicting task usage',
        'Sources de consommation en conflit',
      ),
    ].join(' · ');
  }
  if (!usage.hasData) {
    return [
      worker,
      t(
        '后台用量未知',
        'Background usage unknown',
        'Consommation en arrière-plan inconnue',
      ),
    ].join(' · ');
  }

  String number(int? n) => n == null
      ? '—'
      : compact
      ? formatCompactTokenCount(n)
      : n.toString();
  String counters(MossUsageCounts? counts, {required bool total}) {
    if (counts == null || !counts.hasData) return '—';
    final io = '↑${number(counts.input)} ↓${number(counts.output)}';
    if (compact && !total) return io;
    final rate = counts.hitRate;
    final cache = l10n.chatMessageCacheShort(
      [
        number(counts.cached),
        if (rate != null) '${(rate * 100).round()}%',
      ].join(' '),
    );
    if (compact) return '$io ($cache)';
    final miss = t('未命中', 'Uncached', 'Hors cache');
    return '$io · $cache · $miss ${number(counts.uncached)}';
  }

  final total = usage.allAttempts != null
      ? t('后台任务合计', 'Task total', 'Total de la tâche')
      : (usage.attempt ?? 0) > 1
          ? t('仅第 ${usage.attempt} 次执行', 'Attempt ${usage.attempt} only',
              'Exécution ${usage.attempt} uniquement')
          : t('后台累计', 'Background total', 'Total en arrière-plan');
  final last = t('末次请求', 'Last request', 'Dernière requête');
  final index = usage.index;
  return [
    '$total ${counters(usage.allAttempts ?? usage.total, total: true)}',
    '$last${index == null ? '' : ' #$index'} ${counters(usage.reported, total: false)}',
    worker,
    if (!compact && usage.allAttempts != null)
      t('合计包含 ${usage.attempt} 次后台执行的 ${usage.requests} 次请求，末次请求按最后一次执行编号。',
          'Includes ${usage.requests} requests across ${usage.attempt} attempts. Last request index is per attempt.',
          '${usage.requests} requêtes sur ${usage.attempt} exécutions. Dernier indice par exécution.')
    else if (!compact)
      t(
        '累计取本次后台执行的 Core 计数，末次请求取服务商实报。— 表示未知。',
        'Core counts for this background execution. The last request uses the provider report. — means unknown.',
        'Compteurs du Core pour cette exécution. Dernière requête selon le fournisseur. — indique une valeur inconnue.',
      ),
  ].join(compact ? ' · ' : '\n');
}

/// Only read the two display fields on the transcript hot path. Request
/// counters and window estimates cannot substitute for a provider report.
String? _mossLastRequestLabel(
  ChatUiMessage message,
  AppLocalizations l10n, {
  required bool compact,
}) {
  final data = message.pluginExtensions[MossRequestEvidence.extensionKey];
  if (data is! Map) return null;
  final index = data['requestIndex'];
  if (index is! int || index < 1) return null;
  final input = switch (data['reportedUsage']) {
    {'totalInputTokens': final int n} when n >= 0 =>
      compact ? formatCompactTokenCount(n) : n.toString(),
    _ => '—',
  };
  return switch (l10n.localeName.split('_').first) {
    'zh' => '末次请求 #$index ↑$input',
    'fr' => 'Dernière requête #$index ↑$input',
    _ => 'Last request #$index ↑$input',
  };
}

/// Formats input, output tokens, cached input (with hit rate), and token generation speed.
String formatCompactTokenStats(
  ChatUiMessage message, {
  AppLocalizations? l10n,
}) {
  final hasTokens =
      message.inputTokens > 0 ||
      message.outputTokens > 0 ||
      message.cachedInputTokens > 0;
  if (!hasTokens) {
    return '';
  }
  final inputText = formatCompactTokenCount(message.inputTokens);
  final cachedCount = formatCompactTokenCount(message.cachedInputTokens);
  final cacheRate = formatCacheHitRate(message);
  final cachedSummary = '$cachedCount $cacheRate';
  final cachedLabel = (l10n ?? AppLocalizationContext.current)
      .chatMessageCacheShort(cachedSummary);
  final outputText = formatCompactTokenCount(message.outputTokens);
  final speedText = formatTokenSpeed(message);
  if (speedText.isEmpty) {
    return '↑$inputText ↓$outputText ($cachedLabel)';
  }
  return '↑$inputText ↓$outputText ($cachedLabel) $speedText';
}

/// Formats the cache hit rate percentage (e.g., "70%", "0%").
String formatCacheHitRate(ChatUiMessage message) {
  if (message.inputTokens <= 0 || message.cachedInputTokens <= 0) {
    return '0%';
  }
  final percent = ((message.cachedInputTokens * 100.0) / message.inputTokens)
      .round()
      .clamp(0, 100);
  return '$percent%';
}

/// Formats a token count using k/M suffixes for compact display.
String formatCompactTokenCount(int count) {
  if (count < 1000) {
    return count.toString();
  }
  if (count < 100000) {
    final value = (count / 1000).toStringAsFixed(1);
    return value.endsWith('.0')
        ? '${value.substring(0, value.length - 2)}k'
        : '${value}k';
  }
  if (count < 1000000) {
    return '${(count / 1000).round()}k';
  }
  final millions = (count / 1000000).toStringAsFixed(1);
  return millions.endsWith('.0')
      ? '${millions.substring(0, millions.length - 2)}M'
      : '${millions}M';
}

/// Formats wait and output durations into a compact timing segment.
String formatCompactTimingStats(ChatUiMessage message) {
  final hasTiming = message.waitDurationMs > 0 || message.outputDurationMs > 0;
  if (!hasTiming) {
    return '';
  }
  final waitText = formatDurationSeconds(message.waitDurationMs);
  final outputText = formatDurationSeconds(message.outputDurationMs);
  return '◷ $waitText+$outputText';
}

/// Formats token output speed in tokens per second (e.g., "25.4 t/s", "120 t/s").
String formatTokenSpeed(ChatUiMessage message) {
  // The message details menu also calls this without the chat's visual scope.
  // MOSS outputDurationMs includes tool waits and potentially several requests.
  if (message.pluginExtensions.keys.any(
    (key) => key.startsWith('host.moss.'),
  )) {
    return '';
  }
  final hasData =
      message.outputTokens > 0 ||
      message.inputTokens > 0 ||
      message.waitDurationMs > 0 ||
      message.outputDurationMs > 0 ||
      message.completedAt > 0;
  if (!hasData) {
    return '';
  }
  if (message.outputTokens <= 0 || message.outputDurationMs <= 0) {
    return '';
  }
  final speed = (message.outputTokens * 1000.0) / message.outputDurationMs;
  if (!speed.isFinite || speed <= 0) {
    return '0 t/s';
  }
  if (speed >= 100) {
    return '${speed.round()} t/s';
  }
  final formatted = speed.toStringAsFixed(1);
  return formatted.endsWith('.0')
      ? '${formatted.substring(0, formatted.length - 2)} t/s'
      : '$formatted t/s';
}

/// Formats milliseconds into compact seconds or minutes-seconds text.
String formatDurationSeconds(int durationMs) {
  if (durationMs >= 60000) {
    final minutes = durationMs ~/ 60000;
    final seconds = ((durationMs % 60000) / 1000).round();
    return '${minutes}m${seconds.toString().padLeft(2, '0')}s';
  }
  return '${(durationMs / 1000).toStringAsFixed(1)}s';
}

/// Uses delivery time for prepared messages and completion time for ordinary replies.
int _messageDisplayTimestamp(ChatUiMessage message) =>
    message.pluginExtensions.containsKey('host.chat.scheduled')
    ? message.timestamp
    : message.completedAt > 0
    ? message.completedAt
    : message.timestamp;

/// Formats the message timestamp relative to the current date to avoid truncation.
String formatSmartMessageTimestamp(ChatUiMessage message, {DateTime? now}) {
  final rawTimestamp = _messageDisplayTimestamp(message);
  if (rawTimestamp <= 0) {
    return '';
  }
  final dateTime = DateTime.fromMillisecondsSinceEpoch(rawTimestamp);
  final current = now ?? DateTime.now();
  String twoDigits(int value) => value.toString().padLeft(2, '0');
  final timePart = '${twoDigits(dateTime.hour)}:${twoDigits(dateTime.minute)}';
  final isSameDay =
      dateTime.year == current.year &&
      dateTime.month == current.month &&
      dateTime.day == current.day;
  if (isSameDay) {
    return timePart;
  }
  final monthDayPart =
      '${twoDigits(dateTime.month)}-${twoDigits(dateTime.day)} $timePart';
  if (dateTime.year == current.year) {
    return monthDayPart;
  }
  return '${dateTime.year}-$monthDayPart';
}

/// Builds a multi-line tooltip with full token (with cache, cache rate, and speed), timing, and timestamp details.
String formatMessageMetadataTooltip(
  ChatUiMessage message,
  ThemePreferenceSnapshot snapshot, {
  AppLocalizations? l10n,
  bool compactMoss = false,
  bool showDetails = false,
}) {
  final lines = <String>[];
  final identityParts = <String>[
    if ((showDetails || snapshot.showRoleName) && message.roleName.isNotEmpty)
      message.roleName,
    if ((showDetails || snapshot.showModelName) && message.modelName.isNotEmpty)
      message.modelName,
    if ((showDetails || snapshot.showModelProvider) &&
        message.provider.isNotEmpty)
      message.provider,
  ];
  if (identityParts.isNotEmpty) {
    lines.add(identityParts.join(' · '));
  }
  final showTokens = showDetails || snapshot.showMessageTokenStats;
  if (showTokens && compactMoss) {
    final background = MossBackgroundUsage.fromMessage(message);
    final counts = MossUsageCounts.turn(message);
    if (background != null) {
      lines.add(
        _backgroundText(
          background,
          l10n ?? AppLocalizationContext.current,
          compact: false,
        ),
      );
    } else if (counts.hasData) {
      final strings = l10n ?? AppLocalizationContext.current;
      final rate = counts.hitRate;
      final miss = counts.uncached?.toString() ?? '—';
      lines.add(switch (strings.localeName.split('_').first) {
        'zh' => '消息记录 · 本轮累计（含工具往返）\n未命中 $miss · — 表示无法确认',
        'fr' =>
          'Message · Total du tour, outils inclus\nHors cache $miss · — indisponible',
        _ =>
          'Message · Turn total including tool rounds\nCache misses $miss · — unavailable',
      });
      lines.add(
        strings.chatMessageTokensCachedTooltip(
          counts.input?.toString() ?? '—',
          rate == null
              ? '—'
              : '${counts.cached} (${(rate * 100).toStringAsFixed(1)}%)',
          counts.output?.toString() ?? '—',
        ),
      );
      final last = _mossLastRequestLabel(message, strings, compact: false);
      if (last != null) lines.add(last);
    }
  } else if (showTokens &&
      (message.inputTokens > 0 ||
          message.outputTokens > 0 ||
          message.cachedInputTokens > 0)) {
    final inputStr = message.inputTokens.toString();
    final cacheRate = formatCacheHitRate(message);
    final cachedStr = '${message.cachedInputTokens} ($cacheRate)';
    final outputStr = message.outputTokens.toString();
    final speedText = formatTokenSpeed(message);
    final baseTokenLine = (l10n ?? AppLocalizationContext.current)
        .chatMessageTokensCachedTooltip(inputStr, cachedStr, outputStr);
    final language = (l10n ?? AppLocalizationContext.current).localeName;
    lines.add(switch (language.split('_').first) {
      'zh' => '本轮累计用量（含工具往返）',
      'fr' => 'Total du tour, appels d’outils inclus',
      _ => 'Turn total including tool rounds',
    });
    lines.add(
      speedText.isNotEmpty ? '$baseTokenLine · $speedText' : baseTokenLine,
    );
  }
  if ((showDetails || snapshot.showMessageTimingStats) &&
      (message.waitDurationMs > 0 || message.outputDurationMs > 0)) {
    final waitSec = '${(message.waitDurationMs / 1000).toStringAsFixed(2)}s';
    final outSec = '${(message.outputDurationMs / 1000).toStringAsFixed(2)}s';
    final strings = l10n ?? AppLocalizationContext.current;
    lines.add(
      compactMoss
          ? switch (strings.localeName.split('_').first) {
              'zh' => '首响应等待 $waitSec · 后续耗时 $outSec（可能含工具等待）',
              'fr' =>
                'Première réponse après $waitSec · suite $outSec (outils compris)',
              _ =>
                'First response after $waitSec · remaining $outSec (may include tool waits)',
            }
          : strings.chatMessageTimingTooltip(waitSec, outSec),
    );
  }
  if (showDetails || snapshot.showMessageTimestamp) {
    final rawTimestamp = _messageDisplayTimestamp(message);
    if (rawTimestamp > 0) {
      final dateTime = DateTime.fromMillisecondsSinceEpoch(rawTimestamp);
      String twoDigits(int value) => value.toString().padLeft(2, '0');
      final timeStr =
          '${dateTime.year}-${twoDigits(dateTime.month)}-${twoDigits(dateTime.day)} '
          '${twoDigits(dateTime.hour)}:${twoDigits(dateTime.minute)}:${twoDigits(dateTime.second)}';
      lines.add(
        (l10n ?? AppLocalizationContext.current).chatMessageTimeTooltip(
          timeStr,
        ),
      );
    }
  }
  return lines.join('\n');
}

/// Positions a floating child near a target cursor offset while keeping it within screen bounds.
class CursorPopupLayoutDelegate extends SingleChildLayoutDelegate {
  const CursorPopupLayoutDelegate({
    required this.target,
    this.cursorOffset = const Offset(12, 16),
    this.margin = 12,
  });

  final Offset target;
  final Offset cursorOffset;
  final double margin;

  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) {
    return constraints.loosen();
  }

  @override
  Offset getPositionForChild(Size size, Size childSize) {
    double dx = target.dx + cursorOffset.dx;
    double dy = target.dy + cursorOffset.dy;

    if (dx + childSize.width + margin > size.width) {
      dx = target.dx - childSize.width - 8;
    }
    if (dy + childSize.height + margin > size.height) {
      dy = target.dy - childSize.height - 8;
    }

    final maxDx = (size.width - childSize.width - margin).clamp(
      margin,
      double.infinity,
    );
    final maxDy = (size.height - childSize.height - margin).clamp(
      margin,
      double.infinity,
    );

    return Offset(
      dx.clamp(margin, maxDx).toDouble(),
      dy.clamp(margin, maxDy).toDouble(),
    );
  }

  @override
  bool shouldRelayout(covariant CursorPopupLayoutDelegate oldDelegate) {
    return oldDelegate.target != target ||
        oldDelegate.cursorOffset != cursorOffset ||
        oldDelegate.margin != margin;
  }
}

/// Wraps a dialog widget so it appears at [anchorGlobalPosition] instead of the screen center.
class CursorAnchoredDialog extends StatelessWidget {
  const CursorAnchoredDialog({
    super.key,
    required this.anchorGlobalPosition,
    required this.child,
  });

  final Offset? anchorGlobalPosition;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (anchorGlobalPosition == null) {
      return child;
    }
    return LayoutBuilder(
      builder: (context, _) {
        final box = context.findRenderObject() as RenderBox?;
        final localTarget = box != null && box.hasSize
            ? box.globalToLocal(anchorGlobalPosition!)
            : anchorGlobalPosition!;
        return CustomSingleChildLayout(
          delegate: CursorPopupLayoutDelegate(
            target: localTarget,
            cursorOffset: const Offset(8, 8),
          ),
          child: child,
        );
      },
    );
  }
}

/// Displays a tooltip popup anchored to the current mouse cursor position
/// and dims [child] when idle until hovered or touched.
class MouseFollowingTooltip extends StatefulWidget {
  const MouseFollowingTooltip({
    super.key,
    required this.message,
    required this.child,
    this.waitDuration = const Duration(milliseconds: 250),
    this.idleOpacity = 0.38,
    this.activeOpacity = 1.0,
    this.externalActive = false,
  });

  final String message;
  final Widget child;
  final Duration waitDuration;
  final double idleOpacity;
  final double activeOpacity;
  final bool externalActive;

  @override
  State<MouseFollowingTooltip> createState() => _MouseFollowingTooltipState();
}

class _MouseFollowingTooltipState extends State<MouseFollowingTooltip> {
  static const Duration _touchActiveHoldDuration = Duration(milliseconds: 1500);

  OverlayEntry? _overlayEntry;
  Timer? _showTimer;
  Timer? _touchFadeTimer;
  Offset? _pointerGlobalPosition;
  bool _isHovered = false;
  bool _isTouched = false;

  bool get _isActive => _isHovered || _isTouched || widget.externalActive;

  void _handleEnter(PointerEnterEvent event) {
    _pointerGlobalPosition = event.position;
    if (!_isHovered) {
      setState(() {
        _isHovered = true;
      });
    }
    _scheduleShow();
  }

  void _handleHover(PointerHoverEvent event) {
    _pointerGlobalPosition = event.position;
    if (!_isHovered) {
      setState(() {
        _isHovered = true;
      });
    }
    if (_overlayEntry != null) {
      _overlayEntry!.markNeedsBuild();
    } else {
      _scheduleShow();
    }
  }

  void _handleExit(PointerExitEvent event) {
    if (_isHovered) {
      setState(() {
        _isHovered = false;
      });
    }
    _hideTooltip();
  }

  void _handlePointerDown(PointerDownEvent event) {
    _pointerGlobalPosition = event.position;
    _touchFadeTimer?.cancel();
    if (!_isTouched) {
      setState(() {
        _isTouched = true;
      });
    }
  }

  void _handlePointerEnd() {
    _touchFadeTimer?.cancel();
    _touchFadeTimer = Timer(_touchActiveHoldDuration, () {
      if (!mounted) {
        return;
      }
      setState(() {
        _isTouched = false;
      });
    });
  }

  void _scheduleShow() {
    if (widget.message.isEmpty) {
      return;
    }
    if (_showTimer?.isActive ?? false) {
      return;
    }
    _showTimer = Timer(widget.waitDuration, _showTooltip);
  }

  void _showTooltip() {
    if (!mounted || _pointerGlobalPosition == null || widget.message.isEmpty) {
      return;
    }
    if (_overlayEntry != null) {
      _overlayEntry!.markNeedsBuild();
      return;
    }
    final overlay = Overlay.maybeOf(context);
    if (overlay == null) {
      return;
    }
    _overlayEntry = OverlayEntry(
      builder: (overlayContext) {
        final pos = _pointerGlobalPosition;
        if (pos == null) {
          return const SizedBox.shrink();
        }
        final overlayBox = overlay.context.findRenderObject() as RenderBox?;
        final localPos = overlayBox != null && overlayBox.hasSize
            ? overlayBox.globalToLocal(pos)
            : pos;
        final theme = Theme.of(context);
        final colorScheme = theme.colorScheme;
        return IgnorePointer(
          child: CustomSingleChildLayout(
            delegate: CursorPopupLayoutDelegate(target: localPos),
            child: Material(
              color: Colors.transparent,
              child: Container(
                constraints: const BoxConstraints(maxWidth: 360),
                padding: const EdgeInsets.symmetric(
                  horizontal: 10,
                  vertical: 6,
                ),
                decoration: BoxDecoration(
                  color: colorScheme.inverseSurface.withValues(alpha: 0.94),
                  borderRadius: BorderRadius.circular(6),
                  boxShadow: <BoxShadow>[
                    BoxShadow(
                      color: Colors.black.withValues(alpha: 0.18),
                      blurRadius: 8,
                      offset: const Offset(0, 2),
                    ),
                  ],
                ),
                child: Text(
                  widget.message,
                  style: theme.textTheme.labelSmall?.copyWith(
                    color: colorScheme.onInverseSurface,
                    height: 1.35,
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
    overlay.insert(_overlayEntry!);
  }

  void _hideTooltip() {
    _showTimer?.cancel();
    _showTimer = null;
    _overlayEntry?.remove();
    _overlayEntry = null;
  }

  @override
  void didUpdateWidget(covariant MouseFollowingTooltip oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.message != oldWidget.message) {
      if (widget.message.isEmpty) {
        _hideTooltip();
      } else {
        _overlayEntry?.markNeedsBuild();
      }
    }
  }

  @override
  void deactivate() {
    _touchFadeTimer?.cancel();
    _touchFadeTimer = null;
    _hideTooltip();
    super.deactivate();
  }

  @override
  void dispose() {
    _touchFadeTimer?.cancel();
    _touchFadeTimer = null;
    _hideTooltip();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return MouseRegion(
      onEnter: _handleEnter,
      onHover: _handleHover,
      onExit: _handleExit,
      child: Listener(
        behavior: HitTestBehavior.translucent,
        onPointerDown: _handlePointerDown,
        onPointerUp: (_) => _handlePointerEnd(),
        onPointerCancel: (_) => _handlePointerEnd(),
        child: GestureDetector(
          behavior: HitTestBehavior.translucent,
          onLongPressStart: widget.message.isEmpty
              ? null
              : (details) {
                  _pointerGlobalPosition = details.globalPosition;
                  _showTooltip();
                },
          onLongPressEnd: widget.message.isEmpty ? null : (_) => _hideTooltip(),
          onLongPressCancel: widget.message.isEmpty ? null : _hideTooltip,
          child: AnimatedOpacity(
            opacity: _isActive ? widget.activeOpacity : widget.idleOpacity,
            duration: const Duration(milliseconds: 180),
            curve: Curves.easeOutCubic,
            child: widget.child,
          ),
        ),
      ),
    );
  }
}
