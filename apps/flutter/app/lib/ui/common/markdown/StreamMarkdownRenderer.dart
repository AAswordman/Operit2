// ignore_for_file: file_names

import 'dart:async';
import 'dart:collection';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../core/logging/ClientLogger.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../interactions/MessagePressShield.dart';
import 'EnhancedCodeBlock.dart';
import 'MarkdownDataCard.dart';
import 'EnhancedTableBlock.dart';
import 'MarkdownNodeGrouper.dart';
import 'MarkdownSelectionArea.dart';
import 'MarkdownTextReveal.dart';
import 'MarkdownBlockQuote.dart';
import 'MarkdownFootnotes.dart';
import 'MarkdownImageRenderer.dart';
import 'MarkdownInlineSpannable.dart';
import 'MarkdownSpanRangeIndex.dart';
import 'MarkdownLatexBlock.dart';
import 'StreamMarkdownRendererState.dart';
import '../../features/chat/components/part/CustomXmlRenderer.dart';
import 'Utf16Text.dart';

part 'CanvasMarkdownNodeRenderer.dart';

typedef MarkdownContentSplitter =
    Future<List<core_proxy.MarkdownStreamEvent>> Function(String content);

/// Cache hits are synchronous so a complete reply can paint in its first frame.
FutureOr<List<MarkdownNodeStable>> prepareReplyMarkdown(
  String content,
  MarkdownContentSplitter split,
) {
  final cached = _staticMarkdownNodeCache.get(content);
  if (cached != null) return cached;
  return split(sanitizeUtf16(content)).then((events) {
    final nodes = markdownNodesFromEvents(events);
    _staticMarkdownNodeCache.put(content, nodes);
    return nodes;
  });
}

/// Reports whether a Markdown surface is preparing its first content layout.
class MarkdownLayoutNotification extends Notification {
  /// Identifies one surface so containing rows can track nested preparation.
  const MarkdownLayoutNotification({
    required this.source,
    required this.isPending,
  });

  final Object source;
  final bool isPending;
}

class StreamMarkdownRenderer extends StatefulWidget {
  const StreamMarkdownRenderer({
    super.key,
    required this.content,
    required this.isStreaming,
    required this.textColor,
    required this.backgroundColor,
    this.nodeGrouper = const NoopMarkdownNodeGrouper(),
    this.mergeRender = const NoopMarkdownNodeMergeRender(),
    this.contentStream,
    this.rendererId,
    this.state,
    this.onLinkClick,
    this.showThinkingProcess = true,
    this.initialThinkingExpanded = false,
    this.allowExpandedThinkingFullHeight = false,
    this.selectionRoot = true,
    this.preparedNodes,
    this.onContentReady,
    this.onStreamDone,
    this.onStreamError,
    this.scrollController,
    this.scrollPhysics,
    this.scrollPadding = EdgeInsets.zero,
    required this.splitMarkdownContent,
  });

  final String content;
  final bool isStreaming;
  final Color textColor;
  final Color backgroundColor;
  final MarkdownNodeGrouper nodeGrouper;
  final MarkdownNodeMergeRender mergeRender;
  final Stream<Object>? contentStream;
  final String? rendererId;
  final StreamMarkdownRendererState? state;
  final void Function(String url)? onLinkClick;
  final bool showThinkingProcess;
  final bool initialThinkingExpanded;
  final bool allowExpandedThinkingFullHeight;
  final bool selectionRoot;
  final List<MarkdownNodeStable>? preparedNodes;
  final VoidCallback? onContentReady;
  final VoidCallback? onStreamDone;
  final VoidCallback? onStreamError;

  /// When supplied, owns a bounded, lazy viewport instead of a node column.
  /// Do not wrap this mode in another vertical scroll view.
  final ScrollController? scrollController;
  final ScrollPhysics? scrollPhysics;
  final EdgeInsetsGeometry scrollPadding;
  final MarkdownContentSplitter splitMarkdownContent;

  @override
  State<StreamMarkdownRenderer> createState() => _StreamMarkdownRendererState();
}

const Duration markdownStreamRenderInterval = Duration(milliseconds: 200);
const Duration _nodeFadeInDuration = Duration(milliseconds: 800);

class _StreamMarkdownRendererState extends State<StreamMarkdownRenderer> {
  StreamSubscription<Object>? _subscription;
  Timer? _renderTimer;
  late String _rendererId;
  late StreamMarkdownRendererState _rendererState;
  bool _streamDone = false;
  bool _streamDoneNotified = false;
  int _startGeneration = 0;
  Stopwatch? _staticPreparation;
  int _staticSplitMicros = 0;
  int _staticNodesMicros = 0;
  bool _staticCacheHit = false;

  @override
  void initState() {
    super.initState();
    _rendererId = _computeRendererId();
    _rendererState = widget.state ?? StreamMarkdownRendererState();
    _startCurrentContent();
  }

  @override
  void didUpdateWidget(covariant StreamMarkdownRenderer oldWidget) {
    super.didUpdateWidget(oldWidget);
    final nextRendererId = _computeRendererId();
    final stateChanged =
        widget.state != null && widget.state != oldWidget.state;
    if (stateChanged) {
      _rendererState = widget.state!;
    }
    final streamChanged = oldWidget.contentStream != widget.contentStream;
    final staticContentChanged =
        widget.contentStream == null && oldWidget.content != widget.content;
    if (nextRendererId != _rendererId ||
        stateChanged ||
        widget.preparedNodes != oldWidget.preparedNodes ||
        streamChanged ||
        staticContentChanged) {
      _rendererId = nextRendererId;
      _startCurrentContent();
    } else if (oldWidget.onContentReady != widget.onContentReady &&
        widget.contentStream == null &&
        _rendererState.streamParsingCompletedSuccessfully) {
      _notifyContentReady(_startGeneration);
    }
    if (oldWidget.isStreaming != widget.isStreaming &&
        widget.contentStream != null) {
      _synchronizeRenderNodes(isStreaming: !_streamDone);
    }
  }

  /// Computes the stable identity used to preserve one renderer state.
  String _computeRendererId() {
    final explicitRendererId = widget.rendererId;
    if (explicitRendererId != null) {
      return explicitRendererId;
    }
    final stream = widget.contentStream;
    if (stream != null) {
      return 'renderer-${identityHashCode(stream)}';
    }
    return 'static-renderer-${widget.content.hashCode}';
  }

  /// Starts rendering the current static content or live content stream.
  void _startCurrentContent() {
    final generation = ++_startGeneration;
    _subscription?.cancel();
    _renderTimer?.cancel();
    _renderTimer = null;
    _streamDoneNotified = false;

    final stream = widget.contentStream;
    _streamDone = stream == null;
    _staticPreparation = stream == null ? (Stopwatch()..start()) : null;
    _staticSplitMicros = 0;
    _staticNodesMicros = 0;
    _staticCacheHit = false;
    if (stream == null) {
      final cachedNodes =
          widget.preparedNodes ?? _staticMarkdownNodeCache.get(widget.content);
      if (cachedNodes != null) {
        _staticCacheHit = true;
        _rendererState.reset();
        _streamDone = true;
        _rendererState.collectedContent.write(widget.content);
        _rendererState.streamParsingCompletedSuccessfully = true;
        _rendererState.renderNodes.addAll(cachedNodes);
        for (var index = 0; index < cachedNodes.length; index++) {
          _rendererState.nodeAnimationStates[_nodeKeyForIndex(
                _rendererId,
                index,
              )] =
              true;
        }
        _notifyContentReady(generation);
        return;
      }
      _loadStaticContent(sanitizeUtf16(widget.content), generation).catchError((
        Object error,
        StackTrace stackTrace,
      ) {
        if (mounted && generation == _startGeneration) {
          _handleMarkdownError(error, stackTrace);
        }
      });
      return;
    }

    // Keep the parsed snapshot visible until the first replay frame.
    final initial =
        _staticMarkdownNodeCache.get(widget.content) ??
        (_rendererState.renderNodes.isEmpty
            ? null
            : List<MarkdownNodeStable>.of(_rendererState.renderNodes));
    _rendererState.reset();
    if (initial != null) {
      _rendererState.renderNodes.addAll(initial);
      for (var i = 0; i < initial.length; i++) {
        _rendererState.nodeAnimationStates[_nodeKeyForIndex(_rendererId, i)] =
            true;
      }
    }
    _subscribe(stream);
  }

  Future<void> _loadStaticContent(String content, int generation) async {
    final events = await widget.splitMarkdownContent(content);
    if (!mounted || generation != _startGeneration) {
      return;
    }
    _staticSplitMicros = _staticPreparation!.elapsedMicroseconds;
    // Keep the live tree visible until the persisted source has been parsed.
    _rendererState.reset();
    for (final event in events) {
      _applyMarkdownEvent(event);
    }
    _rendererState.eventBuilder.complete();
    _streamDone = true;
    _rendererState.streamParsingCompletedSuccessfully = true;
    _synchronizeRenderNodes(isStreaming: false);
    _staticMarkdownNodeCache.put(content, _rendererState.renderNodes);
    _staticNodesMicros =
        _staticPreparation!.elapsedMicroseconds - _staticSplitMicros;
    for (var index = 0; index < _rendererState.renderNodes.length; index++) {
      _rendererState.nodeAnimationStates[_nodeKeyForIndex(_rendererId, index)] =
          true;
    }
    setState(() {});
    _notifyContentReady(generation);
  }

  /// Reports first paint and separates slow parser round trips from local preparation and layout.
  void _notifyContentReady(int generation) {
    final callback = widget.onContentReady;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted ||
          generation != _startGeneration ||
          widget.contentStream != null) {
        return;
      }
      final timer = _staticPreparation;
      _staticPreparation = null;
      if (timer != null &&
          timer.elapsedMilliseconds >= 200 &&
          ClientLogger.isInitialized) {
        ClientLogger.v(
          'chat_render.markdown rendererId=$_rendererId '
          'chars=${widget.content.length} cacheHit=$_staticCacheHit '
          'splitMs=${_staticSplitMicros ~/ 1000} '
          'nodesMs=${_staticNodesMicros ~/ 1000} '
          'toFirstPaintMs=${timer.elapsedMilliseconds}',
          tag: 'ChatRenderTrace',
          verboseLevel: VerboseLevel.level2,
        );
      }
      callback?.call();
    });
  }

  /// Subscribes to Markdown events and schedules incremental node syncs.
  void _subscribe(Stream<Object> stream) {
    _subscription = stream
        .map(_applyMarkdownEvent)
        .listen(
          (needsRender) {
            if (needsRender && !_streamDone) {
              _renderTimer ??= Timer(
                markdownStreamRenderInterval,
                _flushRenderNodes,
              );
            }
          },
          onDone: () {
            if (_streamDone) return;
            if (mounted) {
              setState(_completeLiveStreamRender);
            } else {
              _completeLiveStreamRender();
            }
            _notifyStreamDone();
          },
          onError: _handleMarkdownError,
        );
  }

  /// Terminates only the failed surface and retains its parsed nodes for inspection.
  void _handleMarkdownError(Object error, StackTrace stackTrace) {
    // Report failure before waiting for transport cancellation to finish.
    unawaited(_subscription?.cancel());
    ClientLogger.e(
      'Markdown parsing failed for $_rendererId',
      tag: 'StreamMarkdownRenderer',
      error: error,
      stackTrace: stackTrace,
    );
    _renderTimer?.cancel();
    _renderTimer = null;
    _streamDone = true;
    _rendererState.eventBuilder.complete();
    _rendererState.streamParsingCompletedSuccessfully = false;
    if (mounted) {
      setState(() => _synchronizeRenderNodes(isStreaming: false));
      widget.onStreamError?.call();
    }
  }

  /// Completes live parsing and synchronizes the final render nodes.
  void _completeLiveStreamRender() {
    if (!_streamDone) {
      _rendererState.eventBuilder.complete();
    }
    _streamDone = true;
    _rendererState.streamParsingCompletedSuccessfully = true;
    _renderTimer?.cancel();
    _renderTimer = null;
    _synchronizeRenderNodes(isStreaming: false);
  }

  /// Reports that the live Markdown stream has reached its terminal event.
  void _notifyStreamDone() {
    if (_streamDoneNotified) {
      return;
    }
    _streamDoneNotified = true;
    widget.onStreamDone?.call();
  }

  /// Synchronizes mutable Markdown nodes into visible render nodes.
  void _flushRenderNodes() {
    _renderTimer = null;
    if (!mounted) {
      return;
    }
    setState(() => _synchronizeRenderNodes(isStreaming: !_streamDone));
  }

  /// Rebuilds stable render nodes while preserving existing animation keys.
  void _synchronizeRenderNodes({required bool isStreaming}) {
    final nextNodes = _rendererState.eventBuilder.toStableNodes(
      isStreaming: isStreaming && widget.isStreaming,
    );
    for (var index = 0; index < nextNodes.length; index++) {
      _rendererState.nodeAnimationStates.putIfAbsent(
        _nodeKeyForIndex(_rendererId, index),
        () => false,
      );
    }
    _rendererState.renderNodes
      ..clear()
      ..addAll(nextNodes);
  }

  /// Applies a semantic event and reports whether it changed this surface.
  bool _applyMarkdownEvent(Object event) {
    final eventType = _rendererState.applyEvent(event);
    switch (eventType) {
      case 'reset':
        _streamDone = false;
        break;
      case 'completed':
        // applyEvent has already finalized the node builder.
        _streamDone = true;
        if (mounted) {
          setState(_completeLiveStreamRender);
        } else {
          _completeLiveStreamRender();
        }
        _notifyStreamDone();
        return false;
    }
    return eventType.isNotEmpty &&
        eventType != 'chunk' &&
        eventType != 'savepoint';
  }

  /// Releases the row reservation before this surface leaves its ancestors.
  @override
  void deactivate() {
    MarkdownLayoutNotification(
      source: this,
      isPending: false,
    ).dispatch(context);
    super.deactivate();
  }

  @override
  void dispose() {
    _renderTimer?.cancel();
    _subscription?.cancel();
    super.dispose();
  }

  /// Builds the Markdown node column inside a stable selection boundary.
  @override
  Widget build(BuildContext context) {
    MarkdownLayoutNotification(
      source: this,
      isPending:
          _rendererState.renderNodes.isEmpty &&
          !_rendererState.streamParsingCompletedSuccessfully,
    ).dispatch(context);
    final content = MarkdownNodeColumn(
      nodes: _rendererState.renderNodes,
      rendererId: _rendererId,
      textColor: widget.textColor,
      backgroundColor: widget.backgroundColor,
      nodeGrouper: widget.nodeGrouper,
      mergeRender: widget.mergeRender,
      xmlNodeStreams: widget.isStreaming && !_streamDone
          ? _rendererState.xmlNodeStreams
          : const {},
      xmlMarkdownEventStreams: _rendererState.xmlMarkdownEventStreams,
      nodeAnimationStates: _rendererState.nodeAnimationStates,
      animateNewNodes: widget.contentStream != null,
      onLinkClick: widget.onLinkClick,
      showThinkingProcess: widget.showThinkingProcess,
      initialThinkingExpanded: widget.initialThinkingExpanded,
      allowExpandedThinkingFullHeight: widget.allowExpandedThinkingFullHeight,
      splitMarkdownContent: widget.splitMarkdownContent,
      scrollController: widget.scrollController,
      scrollPhysics: widget.scrollPhysics,
      scrollPadding: widget.scrollPadding,
    );
    final inheritedFootnotes = MarkdownFootnoteScope.maybeOf(context);
    final scopedContent = MarkdownFootnoteScope(
      definitions: {
        ...?inheritedFootnotes?.definitions,
        for (final node in _rendererState.renderNodes)
          if (node.type == MarkdownNodeType.footnoteDefinition)
            node.sourcePrefix: node,
      },
      definitionBuilder: (definition) => CanvasMarkdownNodeRenderer(
        nodeKey: 'footnote-${definition.sourcePrefix}',
        node: definition,
        textColor: widget.textColor,
        backgroundColor: widget.backgroundColor,
        isLastNode: true,
        onLinkClick: widget.onLinkClick,
        splitMarkdownContent: widget.splitMarkdownContent,
      ),
      child: content,
    );
    if (!widget.selectionRoot) {
      return scopedContent;
    }
    return MarkdownSelectionArea(child: scopedContent);
  }
}

const double _markdownParagraphBreakHeight = 4;
const double _markdownParagraphBottomPadding = 6;
const double _markdownListItemBottomPadding = 2;
const int _markdownViewportWidgetCacheLimit = 128;
final _StaticMarkdownNodeCache _staticMarkdownNodeCache =
    _StaticMarkdownNodeCache(maxEntries: 192);

class _StaticMarkdownNodeCache {
  _StaticMarkdownNodeCache({required this.maxEntries});

  final int maxEntries;
  int _characters = 0;
  final LinkedHashMap<String, List<MarkdownNodeStable>> _items =
      LinkedHashMap<String, List<MarkdownNodeStable>>();

  List<MarkdownNodeStable>? get(String content) {
    final value = _items.remove(content);
    if (value == null) {
      return null;
    }
    _items[content] = value;
    return value;
  }

  void put(String content, List<MarkdownNodeStable> nodes) {
    if (content.length > 128 * 1024) return;
    if (_items.remove(content) == null) _characters += content.length;
    _items[content] = List<MarkdownNodeStable>.unmodifiable(nodes);
    while (_items.length > maxEntries || _characters > 512 * 1024) {
      final oldest = _items.keys.first;
      _characters -= oldest.length;
      _items.remove(oldest);
    }
  }
}

/// Shares node fades, grouping and row identity across parsed and typed message content.
class MarkdownNodeColumn extends StatefulWidget {
  /// Creates the shared lazy layout for parsed nodes and typed message parts.
  const MarkdownNodeColumn({
    super.key,
    required this.nodes,
    required this.rendererId,
    required this.textColor,
    required this.backgroundColor,
    required this.nodeGrouper,
    required this.mergeRender,
    required this.xmlNodeStreams,
    required this.xmlMarkdownEventStreams,
    required this.showThinkingProcess,
    required this.initialThinkingExpanded,
    required this.allowExpandedThinkingFullHeight,
    required this.splitMarkdownContent,
    required this.scrollController,
    required this.scrollPhysics,
    required this.scrollPadding,
    this.nodeAnimationStates,
    this.onLinkClick,
    this.nodeRenderer,
    this.animateNewNodes = false,
  });

  final List<MarkdownNodeStable> nodes;
  final String rendererId;
  final Color textColor;
  final Color backgroundColor;
  final MarkdownNodeGrouper nodeGrouper;
  final MarkdownNodeMergeRender mergeRender;
  final Map<int, Stream<String>> xmlNodeStreams;
  final Map<int, Stream<Object>> xmlMarkdownEventStreams;
  final bool showThinkingProcess;
  final bool initialThinkingExpanded;
  final bool allowExpandedThinkingFullHeight;
  final MarkdownContentSplitter splitMarkdownContent;
  final ScrollController? scrollController;
  final ScrollPhysics? scrollPhysics;
  final EdgeInsetsGeometry scrollPadding;
  final Map<String, bool>? nodeAnimationStates;
  final void Function(String url)? onLinkClick;
  final Widget Function(int index)? nodeRenderer;
  final bool animateNewNodes;

  /// Preserves node and group identities across streamed revisions.
  @override
  State<MarkdownNodeColumn> createState() => _MarkdownNodeColumnState();
}

class _MarkdownNodeColumnState extends State<MarkdownNodeColumn> {
  final Map<String, bool> _nodeVisibility = {};
  final Set<String> _scheduledVisibility = {};
  final Map<String, _CachedSingleMarkdownNode> _singleNodeCache =
      <String, _CachedSingleMarkdownNode>{};
  final Map<String, _CachedMarkdownGroup> _groupCache =
      <String, _CachedMarkdownGroup>{};
  final Map<int, _CachedMarkdownMergeMatch> _mergeMatchCache = {};
  final Map<String, _CachedMarkdownMerge> _mergeCache = {};

  @override
  void didUpdateWidget(covariant MarkdownNodeColumn oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.rendererId != widget.rendererId ||
        oldWidget.textColor != widget.textColor ||
        oldWidget.backgroundColor != widget.backgroundColor ||
        oldWidget.nodeGrouper != widget.nodeGrouper ||
        oldWidget.mergeRender != widget.mergeRender ||
        oldWidget.onLinkClick != widget.onLinkClick ||
        oldWidget.showThinkingProcess != widget.showThinkingProcess ||
        oldWidget.initialThinkingExpanded != widget.initialThinkingExpanded ||
        oldWidget.allowExpandedThinkingFullHeight !=
            widget.allowExpandedThinkingFullHeight ||
        oldWidget.splitMarkdownContent != widget.splitMarkdownContent ||
        oldWidget.nodeRenderer != widget.nodeRenderer) {
      _singleNodeCache.clear();
      _groupCache.clear();
      _mergeMatchCache.clear();
      _mergeCache.clear();
    }
    if (oldWidget.rendererId != widget.rendererId) {
      _nodeVisibility.clear();
      _scheduledVisibility.clear();
    }
    _mergeMatchCache.removeWhere(
      (_, cached) => cached.match.endIndexInclusive >= widget.nodes.length,
    );
    _mergeCache.removeWhere(
      (_, cached) => cached.match.endIndexInclusive >= widget.nodes.length,
    );
  }

  @override
  Widget build(BuildContext context) {
    final visibility = widget.nodeAnimationStates ?? _nodeVisibility;
    final retained = {
      for (var index = 0; index < widget.nodes.length; index++)
        _nodeKeyForIndex(widget.rendererId, index),
    };
    visibility.removeWhere((key, _) => !retained.contains(key));
    _scheduledVisibility.removeWhere((key) => !retained.contains(key));
    final added = <String>[];
    for (final key in retained) {
      visibility.putIfAbsent(
        key,
        () => widget.nodeAnimationStates != null || !widget.animateNewNodes,
      );
      if (visibility[key] == false && _scheduledVisibility.add(key)) {
        added.add(key);
      }
    }
    if (added.isNotEmpty) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        setState(() {
          for (final key in added) {
            if (visibility.containsKey(key)) visibility[key] = true;
            _scheduledVisibility.remove(key);
          }
        });
      });
    }
    final groupedItems = widget.nodeGrouper.group(
      widget.nodes,
      widget.rendererId,
    );
    final lastRenderableIndex = _lastRenderableNodeIndex(widget.nodes);
    final liveSingleKeys = <String>{};
    final liveGroupKeys = <String>{};

    bool isVisibleAt(int index) {
      final key = _nodeKeyForIndex(widget.rendererId, index);
      return visibility[key] == true;
    }

    Widget renderXmlContent({
      required String xmlContent,
      required bool isStreaming,
      required Color textColor,
      Stream<String>? xmlStream,
      Map<String, String>? xmlAttributes,
      bool? xmlIsClosed,
      LiveXmlSource? liveXmlSource,
      Stream<Object>? xmlMarkdownEventStream,
      String? renderInstanceKey,
    }) {
      return CustomXmlRenderer(
        key: renderInstanceKey == null
            ? null
            : ValueKey<String>(renderInstanceKey),
        xmlContent: xmlContent,
        xmlAttributes: xmlAttributes,
        xmlIsClosed: xmlIsClosed,
        liveXmlSource: liveXmlSource,
        isStreaming: isStreaming,
        textColor: textColor,
        xmlStream: xmlStream,
        xmlMarkdownEventStream: xmlMarkdownEventStream,
        showThinkingProcess: widget.showThinkingProcess,
        initialThinkingExpanded: widget.initialThinkingExpanded,
        allowExpandedThinkingFullHeight: widget.allowExpandedThinkingFullHeight,
        splitMarkdownContent: widget.splitMarkdownContent,
      );
    }

    Widget renderNodeAt(int index) {
      final renderer = widget.nodeRenderer;
      if (renderer != null) return renderer(index);
      final node = widget.nodes[index];
      if (node.type == MarkdownNodeType.xmlBlock) {
        return renderXmlContent(
          xmlContent: node.content,
          xmlAttributes: node.xmlAttributes,
          xmlIsClosed: node.xmlIsClosed,
          liveXmlSource: node.liveXmlSource,
          isStreaming: node.isStreaming,
          textColor: widget.textColor,
          xmlStream: widget.xmlNodeStreams[index],
          xmlMarkdownEventStream: widget.xmlMarkdownEventStreams[index],
        );
      }
      return CanvasMarkdownNodeRenderer(
        key: ValueKey<String>(_nodeKeyForIndex(widget.rendererId, index)),
        nodeKey: _nodeKeyForIndex(widget.rendererId, index),
        node: node,
        nestedMarkdownEventStream: widget.xmlMarkdownEventStreams[index],
        textColor: widget.textColor,
        backgroundColor: widget.backgroundColor,
        isLastNode: index == lastRenderableIndex,
        onLinkClick: widget.onLinkClick,
        splitMarkdownContent: widget.splitMarkdownContent,
      );
    }

    Widget renderAnimatedNodeAt(int index) {
      final node = widget.nodes[index];
      final cacheKey = _nodeKeyForIndex(widget.rendererId, index);
      liveSingleKeys.add(cacheKey);
      final isVisible = isVisibleAt(index);
      final isLastNode = index == lastRenderableIndex;
      final xmlStream = widget.xmlNodeStreams[index];
      final xmlMarkdownEventStream = widget.xmlMarkdownEventStreams[index];
      final cached = _singleNodeCache[cacheKey];
      if (cached != null &&
          cached.node == node &&
          cached.isVisible == isVisible &&
          cached.isLastNode == isLastNode &&
          identical(cached.xmlStream, xmlStream) &&
          identical(cached.xmlMarkdownEventStream, xmlMarkdownEventStream)) {
        return cached.widget;
      }
      late final Widget rendered;
      if (_canTypewriteNode(node.type)) {
        rendered = renderNodeAt(index);
      } else {
        rendered = _AnimatedMarkdownNode(
          isVisible: isVisible,
          child: renderNodeAt(index),
        );
      }
      _singleNodeCache[cacheKey] = _CachedSingleMarkdownNode(
        node: node,
        isVisible: isVisible,
        isLastNode: isLastNode,
        xmlStream: xmlStream,
        xmlMarkdownEventStream: xmlMarkdownEventStream,
        widget: rendered,
      );
      // Reuse visible widgets during zoom without retaining the whole file as
      // the user scrolls. Slivers still dispose offscreen elements and states.
      while (widget.scrollController != null &&
          _singleNodeCache.length > _markdownViewportWidgetCacheLimit) {
        _singleNodeCache.remove(_singleNodeCache.keys.first);
      }
      return rendered;
    }

    /// Renders one merge match using the start node's visibility.
    ///
    /// A later matching result must not replay fade-in: the call node already
    /// revealed this slot, so the merged row inherits that same visibility.
    Widget renderMergeMatch(
      MarkdownMergeMatch match,
      String renderInstanceKeyPrefix,
    ) {
      final mergeKey =
          'merge-${widget.rendererId}-$renderInstanceKeyPrefix-${match.stableKey}';
      final nodes = widget.nodes.sublist(
        match.startIndex,
        match.endIndexInclusive + 1,
      );
      final xmlStreams = <Stream<String>?>[
        for (var i = match.startIndex; i <= match.endIndexInclusive; i++)
          widget.xmlNodeStreams[i],
      ];
      final xmlMarkdownEventStreams = <Stream<Object>?>[
        for (var i = match.startIndex; i <= match.endIndexInclusive; i++)
          widget.xmlMarkdownEventStreams[i],
      ];
      final isVisible = isVisibleAt(match.startIndex);
      final cached = _mergeCache[mergeKey];
      if (cached != null &&
          cached.match.startIndex == match.startIndex &&
          cached.match.endIndexInclusive == match.endIndexInclusive &&
          cached.isVisible == isVisible &&
          _markdownNodeListEquals(cached.nodes, nodes) &&
          _streamListIdentical(cached.xmlStreams, xmlStreams) &&
          _streamListIdentical(
            cached.xmlMarkdownEventStreams,
            xmlMarkdownEventStreams,
          )) {
        return cached.widget;
      }
      final rendered = KeyedSubtree(
        key: ValueKey<String>(mergeKey),
        child: _AnimatedMarkdownNode(
          isVisible: isVisible,
          child: widget.mergeRender.renderMerge(
            match: match,
            nodes: widget.nodes,
            rendererId: widget.rendererId,
            textColor: widget.textColor,
            xmlRenderer: renderXmlContent,
            xmlStreamResolver: (index) => widget.xmlNodeStreams[index],
            xmlMarkdownEventStreamResolver: (index) =>
                widget.xmlMarkdownEventStreams[index],
            renderInstanceKey: mergeKey,
          ),
        ),
      );
      _mergeCache[mergeKey] = _CachedMarkdownMerge(
        match: match,
        nodes: nodes,
        xmlStreams: xmlStreams,
        xmlMarkdownEventStreams: xmlMarkdownEventStreams,
        isVisible: isVisible,
        widget: rendered,
      );
      while (widget.scrollController != null &&
          _mergeCache.length > _markdownViewportWidgetCacheLimit) {
        _mergeCache.remove(_mergeCache.keys.first);
      }
      return rendered;
    }

    /// Reuses closed source ranges while allowing pending matches to acquire results.
    MarkdownMergeMatch? matchAt(int index, int endIndexInclusive) {
      final cached = _mergeMatchCache[index];
      if (cached != null &&
          cached.match.endIndexInclusive <= endIndexInclusive &&
          cached.matches(widget.nodes)) {
        return cached.match;
      }
      final match = widget.mergeRender.match(
        nodes: widget.nodes,
        startIndex: index,
        endIndexInclusive: endIndexInclusive,
      );
      _mergeMatchCache.remove(index);
      if (match != null) {
        _validateMarkdownMergeMatch(match, index, endIndexInclusive);
        if (!match.canExtend) {
          _mergeMatchCache[index] = _CachedMarkdownMergeMatch(
            match: match,
            nodes: widget.nodes.sublist(index, match.endIndexInclusive + 1),
          );
        }
      }
      while (widget.scrollController != null &&
          _mergeMatchCache.length > _markdownViewportWidgetCacheLimit) {
        _mergeMatchCache.remove(_mergeMatchCache.keys.first);
      }
      return match;
    }

    /// Renders a source range after applying the configured merge strategy.
    Iterable<Widget Function()> mergedRangeBuilders({
      required int startIndex,
      required int endIndexInclusive,
      required String renderInstanceKeyPrefix,
      required MarkdownNodePredicate shouldRenderNode,
    }) sync* {
      var index = startIndex;
      while (index <= endIndexInclusive) {
        final match = matchAt(index, endIndexInclusive);
        if (match != null) {
          yield () => renderMergeMatch(match, renderInstanceKeyPrefix);
          index = match.endIndexInclusive + 1;
          continue;
        }
        if (shouldRenderNode(widget.nodes[index])) {
          final nodeIndex = index;
          yield () => renderAnimatedNodeAt(nodeIndex);
        }
        index += 1;
      }
    }

    List<Widget> renderMergedRange({
      required int startIndex,
      required int endIndexInclusive,
      required String renderInstanceKeyPrefix,
      required MarkdownNodePredicate shouldRenderNode,
    }) => [
      for (final build in mergedRangeBuilders(
        startIndex: startIndex,
        endIndexInclusive: endIndexInclusive,
        renderInstanceKeyPrefix: renderInstanceKeyPrefix,
        shouldRenderNode: shouldRenderNode,
      ))
        build(),
    ];

    Widget renderGroupItem(MarkdownGroupItem group) {
      final cacheKey = 'group-${widget.rendererId}-${group.stableKey}';
      liveGroupKeys.add(cacheKey);
      final isVisible = isVisibleAt(group.startIndex);
      final isLastNode = group.endIndexInclusive == lastRenderableIndex;
      final slice = <MarkdownNodeStable>[
        for (
          var index = group.startIndex;
          index <= group.endIndexInclusive;
          index++
        )
          widget.nodes[index],
      ];
      final xmlStreams = <Stream<String>?>[
        for (
          var index = group.startIndex;
          index <= group.endIndexInclusive;
          index++
        )
          widget.xmlNodeStreams[index],
      ];
      final xmlMarkdownEventStreams = <Stream<Object>?>[
        for (
          var index = group.startIndex;
          index <= group.endIndexInclusive;
          index++
        )
          widget.xmlMarkdownEventStreams[index],
      ];
      final nodeVisibilities = <bool>[
        for (
          var index = group.startIndex;
          index <= group.endIndexInclusive;
          index++
        )
          isVisibleAt(index),
      ];
      final cached = _groupCache[cacheKey];
      if (cached != null &&
          cached.group.startIndex == group.startIndex &&
          cached.group.endIndexInclusive == group.endIndexInclusive &&
          cached.group.stableKey == group.stableKey &&
          cached.isVisible == isVisible &&
          cached.isLastNode == isLastNode &&
          _markdownNodeListEquals(cached.nodes, slice) &&
          _boolListEquals(cached.nodeVisibilities, nodeVisibilities) &&
          _streamListIdentical(cached.xmlStreams, xmlStreams) &&
          _streamListIdentical(
            cached.xmlMarkdownEventStreams,
            xmlMarkdownEventStreams,
          )) {
        return cached.widget;
      }
      final rendered = widget.nodeGrouper.renderGroup(
        group: group,
        nodes: widget.nodes,
        rendererId: widget.rendererId,
        isVisible: isVisible,
        isLastNode: isLastNode,
        textColor: widget.textColor,
        xmlRenderer: renderXmlContent,
        mergeRender: renderMergedRange,
        xmlStreamResolver: (index) => widget.xmlNodeStreams[index],
        xmlMarkdownEventStreamResolver: (index) =>
            widget.xmlMarkdownEventStreams[index],
        onLinkClick: widget.onLinkClick,
        fillMaxWidth: true,
        textStyle: Theme.of(context).textTheme.bodyMedium!,
      );
      _groupCache[cacheKey] = _CachedMarkdownGroup(
        group: group,
        nodes: List<MarkdownNodeStable>.unmodifiable(slice),
        xmlStreams: List<Stream<String>?>.unmodifiable(xmlStreams),
        xmlMarkdownEventStreams: List<Stream<Object>?>.unmodifiable(
          xmlMarkdownEventStreams,
        ),
        isVisible: isVisible,
        isLastNode: isLastNode,
        nodeVisibilities: List<bool>.unmodifiable(nodeVisibilities),
        widget: rendered,
      );
      while (widget.scrollController != null &&
          _groupCache.length > _markdownViewportWidgetCacheLimit) {
        _groupCache.remove(_groupCache.keys.first);
      }
      return rendered;
    }

    final builders = <Widget Function()>[];
    var itemOffset = 0;
    while (itemOffset < groupedItems.length) {
      final item = groupedItems[itemOffset];
      if (item is MarkdownGroupItem) {
        builders.add(() => renderGroupItem(item));
        itemOffset += 1;
        continue;
      }
      final single = item as MarkdownSingleItem;
      final rangeStart = single.index;
      var rangeEnd = rangeStart;
      itemOffset += 1;
      while (itemOffset < groupedItems.length) {
        final next = groupedItems[itemOffset];
        if (next is! MarkdownSingleItem || next.index != rangeEnd + 1) {
          break;
        }
        rangeEnd = next.index;
        itemOffset += 1;
      }
      builders.addAll(
        mergedRangeBuilders(
          startIndex: rangeStart,
          endIndexInclusive: rangeEnd,
          renderInstanceKeyPrefix: 'root-$rangeStart',
          shouldRenderNode: _renderEveryMarkdownNode,
        ),
      );
    }

    if (widget.scrollController != null) {
      return ListView.builder(
        controller: widget.scrollController,
        physics: widget.scrollPhysics,
        padding: widget.scrollPadding,
        itemCount: builders.length,
        itemBuilder: (context, index) => builders[index](),
      );
    }

    final children = [for (final build in builders) build()];
    _singleNodeCache.removeWhere((key, value) => !liveSingleKeys.contains(key));
    _groupCache.removeWhere((key, value) => !liveGroupKeys.contains(key));

    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: children,
    );
  }
}

class _CachedSingleMarkdownNode {
  const _CachedSingleMarkdownNode({
    required this.node,
    required this.isVisible,
    required this.isLastNode,
    required this.xmlStream,
    required this.xmlMarkdownEventStream,
    required this.widget,
  });

  final MarkdownNodeStable node;
  final bool isVisible;
  final bool isLastNode;
  final Stream<String>? xmlStream;
  final Stream<Object>? xmlMarkdownEventStream;
  final Widget widget;
}

/// Retains the immutable source of a match that cannot absorb later nodes.
class _CachedMarkdownMergeMatch {
  /// Stores a detached range snapshot so mutable render lists cannot alter it.
  const _CachedMarkdownMergeMatch({required this.match, required this.nodes});

  final MarkdownMergeMatch match;
  final List<MarkdownNodeStable> nodes;

  /// Invalidates reuse when any node in the owned range changes.
  bool matches(List<MarkdownNodeStable> current) {
    for (var offset = 0; offset < nodes.length; offset++) {
      if (nodes[offset] != current[match.startIndex + offset]) return false;
    }
    return true;
  }
}

/// Reuses an unchanged merged subtree independently of its surrounding group.
class _CachedMarkdownMerge {
  /// Freezes the range, stream identities, and visibility used to build a subtree.
  const _CachedMarkdownMerge({
    required this.match,
    required this.nodes,
    required this.xmlStreams,
    required this.xmlMarkdownEventStreams,
    required this.isVisible,
    required this.widget,
  });

  final MarkdownMergeMatch match;
  final List<MarkdownNodeStable> nodes;
  final List<Stream<String>?> xmlStreams;
  final List<Stream<Object>?> xmlMarkdownEventStreams;
  final bool isVisible;
  final Widget widget;
}

class _CachedMarkdownGroup {
  const _CachedMarkdownGroup({
    required this.group,
    required this.nodes,
    required this.xmlStreams,
    required this.xmlMarkdownEventStreams,
    required this.isVisible,
    required this.isLastNode,
    required this.nodeVisibilities,
    required this.widget,
  });

  final MarkdownGroupItem group;
  final List<MarkdownNodeStable> nodes;
  final List<Stream<String>?> xmlStreams;
  final List<Stream<Object>?> xmlMarkdownEventStreams;
  final bool isVisible;
  final bool isLastNode;
  final List<bool> nodeVisibilities;
  final Widget widget;
}

/// Compares cached per-node visibility snapshots for a rendered group.
bool _boolListEquals(List<bool> left, List<bool> right) {
  if (left.length != right.length) {
    return false;
  }
  for (var index = 0; index < left.length; index++) {
    if (left[index] != right[index]) {
      return false;
    }
  }
  return true;
}

/// Includes every node when rendering a non-grouped Markdown range.
bool _renderEveryMarkdownNode(MarkdownNodeStable node) {
  return true;
}

/// Validates that a merge strategy owns a forward range inside its request.
void _validateMarkdownMergeMatch(
  MarkdownMergeMatch match,
  int requestedStartIndex,
  int requestedEndIndexInclusive,
) {
  if (match.startIndex != requestedStartIndex ||
      match.endIndexInclusive < requestedStartIndex ||
      match.endIndexInclusive > requestedEndIndexInclusive) {
    throw StateError(
      'Invalid Markdown merge range ${match.startIndex}..'
      '${match.endIndexInclusive} for $requestedStartIndex..'
      '$requestedEndIndexInclusive.',
    );
  }
}

bool _streamListIdentical<T>(List<Stream<T>?> left, List<Stream<T>?> right) {
  if (left.length != right.length) {
    return false;
  }
  for (var index = 0; index < left.length; index++) {
    if (!identical(left[index], right[index])) {
      return false;
    }
  }
  return true;
}

bool _markdownNodeListEquals(
  List<MarkdownNodeStable> left,
  List<MarkdownNodeStable> right,
) {
  if (identical(left, right)) {
    return true;
  }
  if (left.length != right.length) {
    return false;
  }
  for (var index = 0; index < left.length; index++) {
    if (left[index] != right[index]) {
      return false;
    }
  }
  return true;
}

String _nodeKeyForIndex(String rendererId, int index) {
  if (rendererId.startsWith('static-')) {
    return 'static-node-$rendererId-$index';
  }
  return 'node-$rendererId-$index';
}

class _AnimatedMarkdownNode extends StatefulWidget {
  const _AnimatedMarkdownNode({required this.isVisible, required this.child});

  final bool isVisible;
  final Widget child;

  @override
  State<_AnimatedMarkdownNode> createState() => _AnimatedMarkdownNodeState();
}

class _AnimatedMarkdownNodeState extends State<_AnimatedMarkdownNode>
    with SingleTickerProviderStateMixin {
  late final AnimationController _controller;
  late final Animation<double> _opacity;

  @override
  void initState() {
    super.initState();
    _controller = AnimationController(
      vsync: this,
      duration: _nodeFadeInDuration,
      value: widget.isVisible ? 1 : 0,
    );
    _opacity = CurvedAnimation(parent: _controller, curve: Curves.linear);
  }

  @override
  void didUpdateWidget(covariant _AnimatedMarkdownNode oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.isVisible == widget.isVisible) {
      return;
    }
    if (widget.isVisible) {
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
    return FadeTransition(
      opacity: _opacity,
      child: RepaintBoundary(child: widget.child),
    );
  }
}

/// Finds the final node that can own a visible streaming indicator.
int _lastRenderableNodeIndex(List<MarkdownNodeStable> nodes) {
  for (var index = nodes.length - 1; index >= 0; index--) {
    final node = nodes[index];
    if (_hasMarkdownNodeContent(node)) {
      return index;
    }
  }
  return -1;
}

/// Core may retain separator newlines as inline nodes after a visible block.
bool _hasMarkdownNodeContent(MarkdownNodeStable node) =>
    node.liveXmlSource != null ||
    node.type == MarkdownNodeType.xmlBlock && node.xmlTagName != null ||
    node.content.trim().isNotEmpty ||
    node.children.any(_hasMarkdownNodeContent);

bool _canTypewriteNode(MarkdownNodeType type) {
  return type == MarkdownNodeType.plainText ||
      type == MarkdownNodeType.header ||
      type == MarkdownNodeType.orderedList ||
      type == MarkdownNodeType.unorderedList ||
      type == MarkdownNodeType.footnoteDefinition;
}

int _markdownVisibleLength(String text, List<MarkdownNodeStable> children) {
  if (children.isEmpty) return text.characters.length;
  var length = 0;
  for (final child in children) {
    length +=
        (child.type == MarkdownNodeType.inlineLatex ||
            child.type == MarkdownNodeType.footnoteReference)
        ? 1
        : _markdownVisibleLength(child.content, child.children);
  }
  return length;
}
