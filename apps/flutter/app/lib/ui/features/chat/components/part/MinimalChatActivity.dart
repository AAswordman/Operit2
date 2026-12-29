// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../../util/ChatMarkupRegex.dart';
import '../../../../common/interactions/MessagePressShield.dart';
import '../../../../common/markdown/MarkdownNodeGrouper.dart';
import 'ChatActivityRowStyle.dart';
import 'ThinkToolsXmlNodeGrouper.dart' show formatExecutionDuration;

typedef ActivityCounts = ({
  int thinking,
  int calls,
  int searches,
  int failures,
});

/// Keeps the original node indices so opening a reply restores each step
/// between the same paragraphs, including steps from embedded XML.
class MinimalActivityGrouper extends NoopMarkdownNodeGrouper {
  const MinimalActivityGrouper({
    required this.expanded,
    required this.showThinkingProcess,
    required this.onCounts,
    this.embedded,
    this.pairedFailures = 0,
  });

  final bool expanded;
  final bool showThinkingProcess;

  /// Present only at the top level, where results have already been paired
  /// with their calls, leaving only standalone results in the node list.
  final Map<String, ActivityCounts>? embedded;
  final int pairedFailures;

  /// Only the reply owns a header. Nested Markdown reports its counts to it.
  final Widget? Function(ActivityCounts counts, int? startedAtMs) onCounts;

  @override
  List<MarkdownGroupedItem> group(
    List<MarkdownNodeStable> nodes,
    String rendererId,
  ) {
    final items = <MarkdownGroupedItem>[];
    int? insertAt;
    int? startedAtMs;
    var thinking = 0;
    var calls = 0;
    var results = 0;
    var searches = 0;
    var failures = pairedFailures;
    var embeddedCalls = 0;
    for (var i = 0; i < nodes.length; i++) {
      final node = nodes[i];
      final tag = node.type == MarkdownNodeType.xmlBlock
          ? ChatMarkupRegex.normalizeToolLikeTagName(node.xmlTagName)
          : null;
      switch (tag) {
        case 'think' || 'thinking':
          if (!showThinkingProcess) continue;
          thinking++;
        case 'tool':
          calls++;
        case 'tool_result':
          results++;
          final status = node.xmlAttributes?['status']?.trim().toLowerCase();
          if (status != null && status.isNotEmpty && status != 'success') {
            failures++;
          }
        case 'search':
          searches++;
        default:
          final nested = embedded?[node.stableKey];
          if (nested != null) {
            insertAt ??= items.length;
            startedAtMs ??= node.activityStartedAtMs;
            thinking += nested.thinking;
            embeddedCalls += nested.calls;
            searches += nested.searches;
            failures += nested.failures;
          }
          items.add(MarkdownSingleItem(i));
          continue;
      }
      insertAt ??= items.length;
      startedAtMs ??= node.activityStartedAtMs;
      if (expanded) items.add(MarkdownSingleItem(i));
    }
    final header = onCounts((
      thinking: thinking,
      calls: embedded == null
          ? math.max(calls, results)
          : calls + results + embeddedCalls,
      searches: searches,
      failures: failures,
    ), startedAtMs);
    if (insertAt != null && header != null) {
      items.insert(insertAt, MarkdownInlineItem(header));
    }
    return items;
  }
}

/// Only this one line ticks while the reply is running.
class MinimalActivitySummary extends StatefulWidget {
  const MinimalActivitySummary({
    super.key,
    required this.counts,
    required this.expanded,
    required this.onToggle,
    required this.live,
    required this.startedAtMs,
    required this.completedAtMs,
    required this.textColor,
  });

  final ActivityCounts counts;
  final bool expanded;
  final VoidCallback onToggle;
  final bool live;
  final int? startedAtMs;
  final int? completedAtMs;
  final Color textColor;

  @override
  State<MinimalActivitySummary> createState() => _MinimalActivitySummaryState();
}

class _MinimalActivitySummaryState extends State<MinimalActivitySummary> {
  Timer? _timer;

  @override
  void initState() {
    super.initState();
    _syncTimer();
  }

  @override
  void didUpdateWidget(MinimalActivitySummary oldWidget) {
    super.didUpdateWidget(oldWidget);
    _syncTimer();
  }

  void _syncTimer() {
    if (widget.live && widget.startedAtMs != null) {
      _timer ??= Timer.periodic(
        const Duration(seconds: 1),
        (_) => setState(() {}),
      );
    } else {
      _timer?.cancel();
      _timer = null;
    }
  }

  @override
  void dispose() {
    _timer?.cancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final counts = widget.counts;
    final theme = Theme.of(context);
    final start = widget.startedAtMs;
    final end = widget.live
        ? DateTime.now().millisecondsSinceEpoch
        : widget.completedAtMs;
    final title = [
      if (widget.live) l10n.toolGroupExecuting,
      if (counts.calls > 0) l10n.toolGroupCallCount(counts.calls),
      if (counts.thinking > 0) l10n.toolGroupThinkingCount(counts.thinking),
      if (counts.searches > 0) l10n.toolGroupSearchCount(counts.searches),
      if (start != null && end != null && end - start >= 1000)
        formatExecutionDuration(Duration(milliseconds: end - start)),
    ].join(' · ');
    final color = widget.live
        ? theme.colorScheme.primary
        : widget.textColor.withValues(alpha: 0.72);
    final style = ChatActivityRowStyle.textStyle(
      context,
    ).copyWith(color: color, fontWeight: OperitFontWeight.medium);
    return SelectionContainer.disabled(
      child: MessagePressShieldRegion(
        child: Semantics(
          button: true,
          expanded: widget.expanded,
          onExpand: widget.expanded ? null : widget.onToggle,
          onCollapse: widget.expanded ? widget.onToggle : null,
          child: InkWell(
            onTap: widget.onToggle,
            borderRadius: BorderRadius.circular(6),
            child: Padding(
              padding: ChatActivityRowStyle.headerPadding,
              child: Row(
                children: [
                  Icon(
                    Icons.layers_outlined,
                    size: ChatActivityRowStyle.iconSize,
                    color: color,
                  ),
                  const SizedBox(width: ChatActivityRowStyle.iconGap),
                  Flexible(
                    child: Text(
                      title,
                      style: style,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                    ),
                  ),
                  if (counts.failures > 0) ...[
                    const SizedBox(width: 6),
                    Flexible(
                      child: Text(
                        l10n.toolGroupFailureCount(counts.failures),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: style.copyWith(color: theme.colorScheme.error),
                      ),
                    ),
                  ],
                  AnimatedRotation(
                    turns: widget.expanded ? 0.25 : 0,
                    duration: const Duration(milliseconds: 180),
                    child: Icon(
                      Icons.keyboard_arrow_right,
                      size: 18,
                      color: color,
                    ),
                  ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}
