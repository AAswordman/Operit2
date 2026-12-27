// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/gestures.dart' show PointerDeviceKind;
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;
import 'package:flutter/rendering.dart' show ScrollDirection;

import 'package:operit2/core/proxy/ToolArguments.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import '../../../../../util/ChatMarkupRegex.dart';
import '../../../../common/interactions/ChainedScrollController.dart';
import '../../../../common/interactions/MessagePressShield.dart';
import '../../../../common/markdown/MarkdownNodeGrouper.dart';
import 'ChatActivityRowStyle.dart';
import 'ToolDisplayComponents.dart';

const Duration _groupFadeDuration = Duration(milliseconds: 800);
const Duration _contentFadeDuration = Duration(milliseconds: 200);
const Duration _arrowRotationDuration = Duration(milliseconds: 300);
const Duration _instantDuration = Duration.zero;

class ThinkToolsXmlNodeGrouper extends MarkdownNodeGrouper {
  const ThinkToolsXmlNodeGrouper({
    required this.showThinkingProcess,
    this.forceExpandGroups = false,
    this.mode = ToolDisplayMode.standard,
    this.replyDuration,
  });

  final bool showThinkingProcess;
  final bool forceExpandGroups;
  final ToolDisplayMode mode;
  final Duration? replyDuration;

  /// Invalidates the cached groups when presentation settings or timing change.
  @override
  bool operator ==(Object other) {
    return identical(this, other) ||
        other is ThinkToolsXmlNodeGrouper &&
            other.showThinkingProcess == showThinkingProcess &&
            other.forceExpandGroups == forceExpandGroups &&
            other.mode == mode &&
            other.replyDuration == replyDuration;
  }

  /// Matches the grouping and timing fields used for equality.
  @override
  int get hashCode {
    return Object.hash(
      showThinkingProcess,
      forceExpandGroups,
      mode,
      replyDuration,
    );
  }

  /// Groups consecutive thinking, tool and search activity in any order.
  @override
  List<MarkdownGroupedItem> group(
    List<MarkdownNodeStable> nodes,
    String rendererId,
  ) {
    if (mode == ToolDisplayMode.detailed) {
      return const NoopMarkdownNodeGrouper().group(nodes, rendererId);
    }
    if (mode == ToolDisplayMode.minimal) {
      final answer = _lastReplyIndex(nodes);
      // Trailing status parts belong to the disclosure, even after the answer.
      return [
        if (nodes.length > 1 || nodes.isNotEmpty && answer < 0)
          MarkdownGroupItem(
            startIndex: 0,
            endIndexInclusive: nodes.length - 1,
            stableKey: 'reply-activity',
          ),
        if (answer >= 0) MarkdownSingleItem(answer),
      ];
    }
    // Ordinary tool groups stop at visible Markdown.
    final out = <MarkdownGroupedItem>[];
    var i = 0;
    while (i < nodes.length) {
      final node = nodes[i];

      if (node.type != MarkdownNodeType.xmlBlock ||
          !_isGroupActivityTag(_extractXmlTagName(node))) {
        out.add(MarkdownSingleItem(i++));
        continue;
      }

      var j = i;
      var hasCallOrSearch = false;
      while (j < nodes.length) {
        final next = nodes[j];
        if (_isToolGroupingSeparatorNode(next)) {
          j++;
          continue;
        }
        if (next.type != MarkdownNodeType.xmlBlock) {
          break;
        }
        final nextTag = _extractXmlTagName(next);
        if (nextTag == 'meta') {
          j++;
          continue;
        }
        if (!_isGroupActivityTag(nextTag)) {
          break;
        }
        hasCallOrSearch |= nextTag == 'tool' || nextTag == 'search';
        j++;
      }

      if (hasCallOrSearch) {
        out.add(
          MarkdownGroupItem(
            startIndex: i,
            endIndexInclusive: j - 1,
            stableKey: 'think-tools-${node.stableKey}',
          ),
        );
        i = j;
      } else {
        out.add(MarkdownSingleItem(i));
        i++;
      }
    }

    return out;
  }

  /// Selects activity tags using the current thinking visibility setting.
  bool _isGroupActivityTag(String? tag) {
    return switch (tag) {
      'tool' || 'tool_result' || 'search' => true,
      'think' || 'thinking' => showThinkingProcess,
      _ => false,
    };
  }

  /// Resets manual disclosure only when the user changes display modes.
  @override
  Widget renderGroup({
    required MarkdownGroupItem group,
    required List<MarkdownNodeStable> nodes,
    required String rendererId,
    required bool isVisible,
    required bool isLastNode,
    required Color textColor,
    required MarkdownXmlRenderer xmlRenderer,
    required MarkdownNodeRangeMergeRender mergeRender,
    required Stream<String>? Function(int index) xmlStreamResolver,
    required Stream<Object>? Function(int index) xmlMarkdownEventStreamResolver,
    required void Function(String url)? onLinkClick,
    required bool fillMaxWidth,
    required TextStyle textStyle,
  }) {
    return _ThinkToolsXmlGroup(
      key: ValueKey<String>(
        'group-$rendererId-${group.stableKey}-$forceExpandGroups-${mode.name}',
      ),
      group: group,
      nodes: nodes,
      isVisible: isVisible,
      isLastNode: isLastNode,
      textColor: textColor,
      mergeRender: mergeRender,
      xmlStreamResolver: xmlStreamResolver,
      forceExpandGroups: forceExpandGroups,
      mode: mode,
      replyDuration: replyDuration,
    );
  }
}

class _ThinkToolsXmlGroup extends StatefulWidget {
  const _ThinkToolsXmlGroup({
    super.key,
    required this.group,
    required this.nodes,
    required this.isVisible,
    required this.isLastNode,
    required this.textColor,
    required this.mergeRender,
    required this.xmlStreamResolver,
    required this.forceExpandGroups,
    required this.mode,
    required this.replyDuration,
  });

  final MarkdownGroupItem group;
  final List<MarkdownNodeStable> nodes;
  final bool isVisible;
  final bool isLastNode;
  final Color textColor;
  final MarkdownNodeRangeMergeRender mergeRender;
  final Stream<String>? Function(int index) xmlStreamResolver;
  final bool forceExpandGroups;
  final ToolDisplayMode mode;
  final Duration? replyDuration;

  @override
  State<_ThinkToolsXmlGroup> createState() => _ThinkToolsXmlGroupState();
}

class _ThinkToolsXmlGroupState extends State<_ThinkToolsXmlGroup> {
  static const double _maxBodyHeight = 420;

  bool _expanded = false;
  bool _wasRunning = false;
  bool _foreground = false;
  bool _followLatest = true;
  int _bodyOrigin = 0;
  int _previousToolCount = 0;
  bool _bodyTouched = false;
  bool _scrollScheduled = false;
  ScrollDirection _bodyScrollDirection = ScrollDirection.idle;
  final Set<int> _activeBodyScrollPointers = <int>{};
  final ScrollController _bodyScrollController = ChainedScrollController();
  final ValueNotifier<int> _elapsedSeconds = ValueNotifier<int>(0);
  Timer? _tickerTimer;

  @override
  void dispose() {
    _tickerTimer?.cancel();
    _elapsedSeconds.dispose();
    _bodyScrollController.dispose();
    super.dispose();
  }

  void _scheduleFollowLatest() {
    if (_scrollScheduled ||
        !_expanded ||
        !_foreground ||
        !_followLatest ||
        _activeBodyScrollPointers.isNotEmpty) {
      return;
    }
    _scrollScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _scrollScheduled = false;
      if (!mounted ||
          !_expanded ||
          !_foreground ||
          !_followLatest ||
          _activeBodyScrollPointers.isNotEmpty ||
          !_bodyScrollController.hasClients ||
          _bodyScrollController.position.isScrollingNotifier.value) {
        return;
      }
      final position = _bodyScrollController.position;
      if (position.pixels != position.maxScrollExtent) {
        _bodyScrollController.jumpTo(position.maxScrollExtent);
      }
    });
    WidgetsBinding.instance.ensureVisualUpdate();
  }

  /// Holds off queued jumps while touch or trackpad gestures take ownership.
  void _handleBodyPointerStart(PointerEvent event) {
    _bodyTouched = true;
    _activeBodyScrollPointers.add(event.pointer);
  }

  void _handleBodyPointerEnd(PointerEvent event) {
    _activeBodyScrollPointers.remove(event.pointer);
    _scheduleFollowLatest();
  }

  /// Follows body size changes and user scrolling in this group's viewport.
  bool _handleBodyScrollNotification(Notification notification) {
    // Shrink-wrapped viewports can leave nested notifications at depth zero,
    // so also verify which scrollable actually sent the notification.
    final source = switch (notification) {
      ScrollNotification(depth: 0, :final context) => context,
      ScrollMetricsNotification(depth: 0, :final context) => context,
      _ => null,
    };
    if (source == null ||
        !_bodyScrollController.hasClients ||
        Scrollable.maybeOf(source)?.position !=
            _bodyScrollController.position) {
      return false;
    }
    if (notification is UserScrollNotification) {
      _bodyScrollDirection = notification.direction;
      if (_bodyScrollDirection == ScrollDirection.forward) {
        _followLatest = false;
      } else if (_bodyScrollDirection == ScrollDirection.reverse) {
        _followLatest = notification.metrics.extentAfter <= 1;
      }
    } else if (notification is ScrollUpdateNotification &&
        (_bodyScrollDirection != ScrollDirection.idle ||
            notification.dragDetails != null)) {
      // Wheel/trackpad updates can have no dragDetails. Pause on the first
      // upward movement; resume only after the user actually reaches bottom.
      final delta = notification.scrollDelta ?? 0;
      if (delta < 0) {
        _followLatest = false;
      } else if (delta > 0 && notification.metrics.extentAfter <= 1) {
        _followLatest = true;
      }
    } else if (notification is ScrollEndNotification ||
        notification is ScrollMetricsNotification) {
      _scheduleFollowLatest();
    }
    return false;
  }

  /// Extends the active summary with the latest tool and its declared target.
  TextSpan? _toolPreview(BuildContext context, MarkdownNodeStable node) {
    final name = node.xmlAttributes?['name'];
    if (name == null || name.isEmpty) return null;
    final (tool, parameters) = structuredToolTarget(name, node.toolArguments);
    final display = toolDisplayFromAttributes(node.xmlAttributes);
    final label =
        display?.labelFor(Localizations.localeOf(context), tool) ?? tool;
    final parameter = display?.targetParameter;
    final target = parameter == null
        ? null
        : parameters?.values[parameter]?.toDisplayText();
    return TextSpan(
      text: ' · $label',
      children: [
        if (target != null && target.isNotEmpty)
          TextSpan(
            text: '  $target',
            style: TextStyle(
              color: widget.textColor.withValues(alpha: 0.65),
              fontWeight: OperitFontWeight.regular,
            ),
          ),
      ],
    );
  }

  /// Keeps the initial tail at a fixed origin, just like the chat transcript.
  /// Later rows grow forward without renumbering any mounted history rows.
  Widget _buildBodyList(
    List<Widget> children,
    int toolCount, {
    required bool live,
  }) {
    final headerHeight =
        ChatActivityRowStyle.iconSize +
        ChatActivityRowStyle.headerPadding.vertical;
    // A centered viewport needs a bounded height. Tool headers alone give
    // a lower bound even when a plugin hides an entire thinking entry.
    final fillsViewport = toolCount * headerHeight >= _maxBodyHeight;
    // A replay may arrive in batches after a short first frame. Anchor the
    // first full batch before layout, but never move an interactive viewport.
    final firstFullBatch =
        _bodyOrigin == 0 &&
        !_bodyTouched &&
        _followLatest &&
        (toolCount - _previousToolCount) * headerHeight >= _maxBodyHeight &&
        _bodyScrollController.hasClients &&
        _bodyScrollController.position.hasContentDimensions &&
        _bodyScrollController.position.maxScrollExtent == 0;
    _previousToolCount = toolCount;
    if (!fillsViewport) {
      _bodyOrigin = 0;
    } else if (!_bodyScrollController.hasClients ||
        firstFullBatch ||
        _bodyOrigin > children.length) {
      _bodyOrigin = live ? children.length : 0;
    }
    final origin = _bodyOrigin;
    const center = ValueKey('activity-tail');

    return Padding(
      padding: const EdgeInsets.only(right: 14),
      child: CustomScrollView(
        controller: _bodyScrollController,
        // The group already owns a scrollbar outside the content padding.
        scrollBehavior: ScrollConfiguration.of(
          context,
        ).copyWith(scrollbars: false),
        primary: false,
        shrinkWrap: origin == 0,
        center: origin == 0 ? null : center,
        anchor: origin == 0 ? 0 : 1,
        semanticChildCount: children.length,
        slivers: [
          if (origin > 0)
            SliverList(
              delegate: SliverChildBuilderDelegate(
                (_, index) => children[origin - index - 1],
                childCount: origin,
                semanticIndexCallback: (_, index) => origin - index - 1,
              ),
            ),
          SliverList(
            key: center,
            delegate: SliverChildBuilderDelegate(
              (_, index) => children[origin + index],
              childCount: children.length - origin,
              semanticIndexOffset: origin,
            ),
          ),
        ],
      ),
    );
  }

  /// Updates the group header and applies automatic disclosure on execution transitions.
  @override
  Widget build(BuildContext context) {
    final minimal = widget.mode == ToolDisplayMode.minimal;
    final endExclusive = widget.group.endIndexInclusive + 1;
    final slice = widget.nodes.sublist(widget.group.startIndex, endExclusive);
    final tags = slice
        .where((node) => node.type == MarkdownNodeType.xmlBlock)
        .map(_extractXmlTagName)
        .toList();
    final toolCount = tags.where((tag) => tag == 'tool').length;
    final searchCount = tags.where((tag) => tag == 'search').length;
    final thinkCount = tags
        .where((tag) => tag == 'think' || tag == 'thinking')
        .length;

    final tailNodes = widget.nodes.sublist(endExclusive);
    final hasLiveXmlStream =
        Iterable<int>.generate(slice.length, (index) => index).any(
          (index) =>
              widget.xmlStreamResolver(widget.group.startIndex + index) != null,
        );
    // A group can include trailing separators beyond the last visible node.
    final isLastContentGroup =
        widget.isLastNode || tailNodes.every(_isToolGroupingSeparatorNode);
    final executions = slice.map((node) => node.backgroundExecution).nonNulls;
    // The reply stays live between a final tool receipt and the next part.
    _foreground = hasLiveXmlStream && isLastContentGroup;
    final autoExpand = widget.mode == ToolDisplayMode.whileRunning;
    final isExecutionActive = autoExpand
        ? hasLiveXmlStream && slice.any(_isRunningTool)
        : _foreground ||
              hasLiveXmlStream &&
                  executions.any((execution) => execution.running);
    if (autoExpand && _wasRunning != isExecutionActive) {
      _wasRunning = isExecutionActive;
      _expanded = isExecutionActive;
    }

    if (isExecutionActive) {
      _tickerTimer ??= Timer.periodic(const Duration(seconds: 1), (_) {
        _elapsedSeconds.value++;
      });
    } else {
      _tickerTimer?.cancel();
      _tickerTimer = null;
    }

    // A late receipt extends an earlier phase past the following prose.
    int? finishedAt = isLastContentGroup
        ? slice.map((node) => node.activityCompletedAtMs).nonNulls.lastOrNull
        : tailNodes
              .map((node) => node.activityStartedAtMs)
              .nonNulls
              .firstOrNull;
    for (final execution in executions) {
      final end = execution.completedAtMs;
      if (end != null && (finishedAt == null || end > finishedAt)) {
        finishedAt = end;
      }
    }

    final l10n = context.l10n;

    /// Refreshes the clock without rebuilding the disclosure body.
    String buildDynamicTitle() {
      final startedAt = slice
          .map((node) => node.activityStartedAtMs)
          .nonNulls
          .firstOrNull;
      final completedAt = isExecutionActive
          ? DateTime.now().millisecondsSinceEpoch
          : finishedAt;
      final duration = startedAt != null && completedAt != null
          ? Duration(milliseconds: completedAt - startedAt)
          : Duration.zero;
      if (minimal) {
        // Live timing comes from the stream. Persisted replies store their output duration.
        return formatExecutionDuration(widget.replyDuration ?? duration);
      }
      final counts = <String>[
        if (thinkCount > 0) l10n.toolGroupThinkingCount(thinkCount),
        if (toolCount > 0) l10n.toolGroupCallCount(toolCount),
        if (searchCount > 0 && toolCount == 0)
          l10n.toolGroupSearchCount(searchCount),
      ];
      final countsSummary = counts.isEmpty
          ? l10n.toolGroupCallCount(toolCount)
          : counts.join(' · ');

      final timeSuffix = duration.inSeconds > 0
          ? ' (${formatExecutionDuration(duration)})'
          : '';
      final title = isExecutionActive
          ? l10n.toolGroupExecuting
          : l10n.toolGroupCompleted;
      return '$title$timeSuffix · $countsSummary';
    }

    if (widget.forceExpandGroups) {
      _expanded = true;
    }
    _scheduleFollowLatest();
    final latest = !minimal && isExecutionActive && !_expanded
        ? slice.reversed
              .where(
                (node) =>
                    _extractXmlTagName(node) == 'tool' &&
                    node.backgroundExecution?.running != false,
              )
              .firstOrNull
        : null;
    final preview = latest == null ? null : _toolPreview(context, latest);
    final headerColor = isExecutionActive
        ? Theme.of(context).colorScheme.primary
        : widget.textColor.withValues(alpha: 0.7);

    final scrollBehavior = ScrollConfiguration.of(context);
    final title = ValueListenableBuilder<int>(
      valueListenable: _elapsedSeconds,
      builder: (context, _, _) => Text.rich(
        TextSpan(
          text: buildDynamicTitle(),
          children: [if (preview != null) preview],
        ),
        maxLines: 1,
        softWrap: false,
        overflow: preview == null ? TextOverflow.ellipsis : TextOverflow.clip,
        style: Theme.of(context).textTheme.bodySmall?.copyWith(
          color: headerColor,
          fontWeight: OperitFontWeight.medium,
        ),
      ),
    );

    return AnimatedOpacity(
      opacity: widget.forceExpandGroups || widget.isVisible ? 1 : 0,
      duration: widget.forceExpandGroups
          ? _instantDuration
          : _groupFadeDuration,
      child: RepaintBoundary(
        child: Padding(
          padding: const EdgeInsets.fromLTRB(0, 0, 0, 4),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              SelectionContainer.disabled(
                child: MessagePressShieldRegion(
                  child: InkWell(
                    onTap: () {
                      setState(() {
                        _expanded = !_expanded;
                      });
                    },
                    borderRadius: BorderRadius.circular(6),
                    child: Padding(
                      padding: ChatActivityRowStyle.headerPadding,
                      child: Row(
                        children: [
                          if (minimal) ...[
                            Icon(
                              Icons.schedule_rounded,
                              size: 14,
                              color: headerColor,
                            ),
                            const SizedBox(width: 4),
                          ],
                          Flexible(
                            child: preview == null
                                ? title
                                : ScrollConfiguration(
                                    behavior: scrollBehavior.copyWith(
                                      scrollbars: false,
                                      dragDevices: {
                                        ...scrollBehavior.dragDevices,
                                        PointerDeviceKind.mouse,
                                      },
                                    ),
                                    child: SingleChildScrollView(
                                      key: ValueKey(latest!.stableKey),
                                      scrollDirection: Axis.horizontal,
                                      child: title,
                                    ),
                                  ),
                          ),
                          const SizedBox(width: 4),
                          AnimatedRotation(
                            turns: _expanded ? 0.25 : 0,
                            duration: widget.forceExpandGroups
                                ? _instantDuration
                                : _arrowRotationDuration,
                            child: Icon(
                              Icons.keyboard_arrow_right,
                              size: 18,
                              color: headerColor,
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                ),
              ),
              _ThinkToolsContentVisibility(
                visible: _expanded,
                duration: widget.forceExpandGroups
                    ? _instantDuration
                    : _contentFadeDuration,
                builder: (context) {
                  final answer = minimal ? _lastReplyIndex(widget.nodes) : -1;
                  final bodyChildren = widget.mergeRender(
                    startIndex: widget.group.startIndex,
                    endIndexInclusive: widget.group.endIndexInclusive,
                    renderInstanceKeyPrefix: 'group-${widget.group.stableKey}',
                    shouldRenderNode: minimal
                        ? (node) =>
                              answer < 0 ||
                              node.stableKey != widget.nodes[answer].stableKey
                        : _renderToolGroupXmlNode,
                  );
                  return Padding(
                    padding: const EdgeInsets.only(top: 2, bottom: 4),
                    child: ConstrainedBox(
                      constraints: const BoxConstraints(
                        maxHeight: _maxBodyHeight,
                      ),
                      child: NotificationListener<Notification>(
                        onNotification: _handleBodyScrollNotification,
                        child: Listener(
                          onPointerDown: _handleBodyPointerStart,
                          onPointerUp: _handleBodyPointerEnd,
                          onPointerCancel: _handleBodyPointerEnd,
                          onPointerPanZoomStart: _handleBodyPointerStart,
                          onPointerPanZoomEnd: _handleBodyPointerEnd,
                          child: Scrollbar(
                            controller: _bodyScrollController,
                            child: _buildBodyList(
                              bodyChildren,
                              toolCount,
                              live: _foreground,
                            ),
                          ),
                        ),
                      ),
                    ),
                  );
                },
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _ThinkToolsContentVisibility extends StatefulWidget {
  const _ThinkToolsContentVisibility({
    required this.visible,
    required this.duration,
    required this.builder,
  });

  final bool visible;
  final Duration duration;
  final WidgetBuilder builder;

  @override
  State<_ThinkToolsContentVisibility> createState() =>
      _ThinkToolsContentVisibilityState();
}

class _ThinkToolsContentVisibilityState
    extends State<_ThinkToolsContentVisibility>
    with SingleTickerProviderStateMixin {
  late final AnimationController _controller;
  late final Animation<double> _alpha;
  late bool _present;
  Widget? _body;

  @override
  void initState() {
    super.initState();
    _present = widget.visible;
    _controller =
        AnimationController(
          vsync: this,
          duration: widget.duration,
          value: widget.visible ? 1 : 0,
        )..addStatusListener((status) {
          if (status == AnimationStatus.dismissed && _present) {
            setState(() {
              _present = false;
            });
          }
        });
    _alpha = CurvedAnimation(parent: _controller, curve: Curves.linear);
  }

  @override
  void didUpdateWidget(covariant _ThinkToolsContentVisibility oldWidget) {
    super.didUpdateWidget(oldWidget);
    _controller.duration = widget.duration;
    if (oldWidget.visible == widget.visible) {
      return;
    }
    if (widget.visible) {
      setState(() {
        _present = true;
      });
      _controller.forward();
    } else {
      _controller.reverse();
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    if (!_present) {
      _body = null;
      return const SizedBox.shrink();
    }
    // Closing reuses the last visible tree for its exit fade. Do not prepare
    // updated details while collapsed, including during the outgoing animation.
    if (widget.visible) _body = widget.builder(context);
    return FadeTransition(opacity: _alpha, child: _body);
  }
}

/// Ends automatic expansion on the last tool receipt, even while the reply stays live.
bool _isRunningTool(MarkdownNodeStable node) {
  if (node.backgroundExecution case final execution?) return execution.running;
  final tag = _extractXmlTagName(node);
  return node.isStreaming && (tag == 'tool' || tag == 'search');
}

/// Keeps a complete Markdown part intact, including lists, code and paragraph breaks.
int _lastReplyIndex(List<MarkdownNodeStable> nodes) => nodes.lastIndexWhere(
  (node) =>
      node.type == MarkdownNodeType.plainText && node.content.trim().isNotEmpty,
);

/// Reads the normalized activity kind from layout metadata.
String? _extractXmlTagName(MarkdownNodeStable node) {
  return ChatMarkupRegex.normalizeToolLikeTagName(node.xmlTagName);
}

/// Identifies layout-only Markdown nodes inside one XML grouping sequence.
bool _isToolGroupingSeparatorNode(MarkdownNodeStable node) {
  return node.type == MarkdownNodeType.htmlBreak ||
      node.type == MarkdownNodeType.plainText && node.content.trim().isEmpty ||
      node.type == MarkdownNodeType.xmlBlock &&
          node.content.trim().isEmpty &&
          node.xmlTagName == null;
}

/// Includes only XML nodes in the visible body of a tool group.
bool _renderToolGroupXmlNode(MarkdownNodeStable node) {
  return node.type == MarkdownNodeType.xmlBlock;
}

/// Formats execution or stopwatch duration into compact human-readable text
/// with carryover: <60s -> Xs, 60s~59m59s -> Xmin [Ys], >=1h -> Xh [Ymin] [Zs].
String formatExecutionDuration(Duration duration) {
  final seconds = duration.inSeconds;
  if (seconds <= 0) return '0s';
  return [
    if (seconds >= 3600) '${seconds ~/ 3600}h',
    if (seconds % 3600 >= 60) '${seconds % 3600 ~/ 60}min',
    if (seconds % 60 > 0) '${seconds % 60}s',
  ].join(' ');
}
