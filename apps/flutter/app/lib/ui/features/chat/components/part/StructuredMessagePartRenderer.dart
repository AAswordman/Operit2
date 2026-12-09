// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';

import '../../../../../core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import '../../../../common/markdown/MarkdownNodeGrouper.dart';
import '../../../../common/markdown/StreamMarkdownRenderer.dart';
import '../../../../common/markdown/StreamMarkdownRendererState.dart';
import 'CustomXmlRenderer.dart';
import 'ToolDisplayComponents.dart';

/// Renders live and completed assistant parts through one Markdown surface.
class StreamingStructuredMessageRenderer extends StatefulWidget {
  const StreamingStructuredMessageRenderer({
    super.key,
    required this.parts,
    required this.contentStream,
    this.isComplete = false,
    required this.textColor,
    required this.backgroundColor,
    required this.showThinkingProcess,
    required this.nodeGrouper,
    this.mergeRender = const NoopMarkdownNodeMergeRender(),
    required this.streamState,
    this.rendererId,
    this.onLinkClick,
    this.initialThinkingExpanded = false,
    this.allowExpandedThinkingFullHeight = false,
    this.splitMarkdownContent,
  });

  final List<core_proxy.MessagePart> parts;
  final Stream<Object>? contentStream;
  final bool isComplete;
  final Color textColor;
  final Color backgroundColor;
  final bool showThinkingProcess;
  final MarkdownNodeGrouper nodeGrouper;
  final MarkdownNodeMergeRender mergeRender;
  final StreamMarkdownRendererState streamState;
  final String? rendererId;
  final void Function(String url)? onLinkClick;
  final bool initialThinkingExpanded;
  final bool allowExpandedThinkingFullHeight;
  final MarkdownContentSplitter? splitMarkdownContent;

  /// Creates state that keeps one physical stream attached to one renderer.
  @override
  State<StreamingStructuredMessageRenderer> createState() =>
      _StreamingStructuredMessageRendererState();
}

class _StreamingStructuredMessageRendererState
    extends State<StreamingStructuredMessageRenderer> {
  StreamSubscription<Object>? _subscription;
  Stream<Object>? _source;
  List<core_proxy.MessagePart> _parts = [];
  final Map<String, StringBuffer> _textBuffers = {};
  final Set<String> _dirtyText = {};
  final Map<String, List<core_proxy.MessagePart>> _checkpoints = {};
  final Map<String, StreamMarkdownRendererState> _markdownStates = {};
  final Map<String, ReplayMarkdownEventStream> _markdownStreams = {};
  Timer? _renderTimer;
  bool _done = false;
  Object? _error;

  /// Attaches once to the native semantic event stream.
  @override
  void initState() {
    super.initState();
    _parts = List.of(widget.parts);
    _attach(widget.contentStream);
  }

  /// Publishes persisted revisions without restarting a working physical stream.
  @override
  void didUpdateWidget(covariant StreamingStructuredMessageRenderer oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.isComplete || widget.contentStream == null) {
      _subscription?.cancel();
      _subscription = null;
      _source = null;
      _parts = List.of(widget.parts);
      _textBuffers.clear();
      _dirtyText.clear();
      _done = true;
    } else if (_source == null ||
        _error != null && !identical(_source, widget.contentStream)) {
      _attach(widget.contentStream);
    }
  }

  /// Replays canonical events, retaining checkpoints as semantic snapshots.
  void _attach(Stream<Object>? source) {
    if (source == null || widget.isComplete) return;
    _subscription?.cancel();
    _source = source;
    _done = false;
    _error = null;
    _parts = [];
    _textBuffers.clear();
    _dirtyText.clear();
    for (final stream in _markdownStreams.values) {
      stream.close();
    }
    _markdownStreams.clear();
    _checkpoints.clear();
    _subscription = source.listen(
      _onEvent,
      onError: (Object error) {
        if (mounted) setState(() => _error = error);
      },
      onDone: () {
        _flushText();
        _textBuffers.clear();
        if (mounted) setState(() => _done = true);
      },
    );
  }

  /// Applies typed deltas; neither prose nor tool data is parsed for semantic tags.
  void _onEvent(Object raw) {
    final transport = raw as core_proxy.MarkdownStreamEvent;
    final markdown = _markdownStreams[transport.chatId];
    if (markdown != null) {
      if (!markdown.isClosed) {
        markdown.add(transport);
        if (transport.eventType == 'completed') markdown.close();
      }
      return;
    }
    switch (transport.eventType) {
      case 'messageEvent':
        final event = core_proxy.AiResponseEvent.fromJson(
          jsonDecode(transport.value!) as Map<String, Object?>,
        );
        switch (event.tag) {
          case 'part':
            final part = event.value! as core_proxy.MessagePart;
            _textBuffers.remove(part.partId);
            _dirtyText.remove(part.partId);
            _ensureMarkdown(part);
            final index = _parts.indexWhere(
              (existing) => existing.partId == part.partId,
            );
            if (index < 0) {
              _parts.add(part);
            } else {
              _parts[index] = part;
            }
          case 'text_delta':
            final id = event.partId;
            final index = _parts.indexWhere((part) => part.partId == id);
            if (index < 0 &&
                event.kind == core_proxy.MessagePartKind.toolCall) {
              throw StateError(
                'Argument deltas require an announced tool call',
              );
            }
            final part = index < 0
                ? core_proxy.MessagePart(
                    partId: id,
                    sequence: _parts.length,
                    kind: event.kind!,
                    content: '',
                    toolCallId: null,
                    toolName: null,
                    attributes: const {},
                  )
                : _parts[index];
            _textBuffers
                .putIfAbsent(id, () => StringBuffer(part.content))
                .write(event.text);
            _dirtyText.add(id);
            _ensureMarkdown(part);
            if (index < 0) _parts.add(part);
          case 'checkpoint':
            _flushText();
            _checkpoints[event.value! as String] = List.of(_parts);
          case 'restore':
            final id = event.value! as String;
            final saved = _checkpoints[id];
            if (saved == null) {
              throw StateError('Unknown semantic checkpoint: $id');
            }
            _parts = List.of(saved);
            _textBuffers.clear();
            _dirtyText.clear();
            final retained = {for (final part in _parts) part.partId};
            for (final id in _markdownStreams.keys.toList()) {
              if (!retained.contains(id)) _markdownStreams.remove(id)!.close();
            }
          case 'round_committed':
            break;
          default:
            throw StateError('Unknown message event: ${event.tag}');
        }
      case 'completed':
        _done = true;
      case 'error':
        _error = StateError(transport.value ?? 'Message generation failed');
      default:
        throw StateError(
          'Unexpected semantic transport: ${transport.eventType}',
        );
    }
    _renderTimer ??= Timer(markdownStreamRenderInterval, () {
      _renderTimer = null;
      if (mounted) setState(() {});
    });
  }

  /// Materializes changed text only for a rendered frame or an immutable checkpoint.
  void _flushText() {
    if (_dirtyText.isEmpty) return;
    for (var index = 0; index < _parts.length; index++) {
      final part = _parts[index];
      if (!_dirtyText.remove(part.partId)) continue;
      _parts[index] = core_proxy.MessagePart(
        partId: part.partId,
        sequence: part.sequence,
        kind: part.kind,
        content: _textBuffers[part.partId]!.toString(),
        toolCallId: part.toolCallId,
        toolName: part.toolName,
        attributes: part.attributes,
        arguments: part.arguments,
        providerData: part.providerData,
        incomplete: part.incomplete,
      );
    }
  }

  /// Buffers native Markdown events until the corresponding keyed surface attaches.
  void _ensureMarkdown(core_proxy.MessagePart part) {
    if (part.kind == core_proxy.MessagePartKind.markdown ||
        part.kind == core_proxy.MessagePartKind.thinking) {
      _markdownStreams.putIfAbsent(part.partId, ReplayMarkdownEventStream.new);
    }
  }

  /// Releases the one event subscription and pending display tick.
  @override
  void dispose() {
    _renderTimer?.cancel();
    _subscription?.cancel();
    for (final stream in _markdownStreams.values) {
      stream.close();
    }
    super.dispose();
  }

  /// Renders every part by kind, matching tool results exclusively by call identity.
  @override
  Widget build(BuildContext context) {
    _flushText();
    final results = <String, core_proxy.MessagePart>{
      for (final part in _parts)
        if (part.kind == core_proxy.MessagePartKind.toolResult &&
            part.toolCallId != null)
          part.toolCallId!: part,
    };
    final calls = <String>{
      for (final part in _parts)
        if (part.kind == core_proxy.MessagePartKind.toolCall &&
            part.toolCallId != null)
          part.toolCallId!,
    };
    final children = <Widget>[];
    final nodes = <MarkdownNodeStable>[];
    for (final part in _parts) {
      final key = ValueKey<String>(part.partId);
      final toolCallComplete =
          !part.incomplete &&
          part.arguments != null &&
          part.toolName?.isNotEmpty == true &&
          part.toolCallId?.isNotEmpty == true;
      final streaming = _source != null && !_done && !widget.isComplete;
      switch (part.kind) {
        case core_proxy.MessagePartKind.markdown:
          if (part.content.isEmpty) continue;
          children.add(
            StreamMarkdownRenderer(
              key: key,
              content: part.content,
              isStreaming: streaming,
              contentStream: _source == null || widget.isComplete
                  ? null
                  : _markdownStreams[part.partId]?.stream,
              textColor: widget.textColor,
              backgroundColor: widget.backgroundColor,
              state: _markdownStates.putIfAbsent(
                part.partId,
                StreamMarkdownRendererState.new,
              ),
              onLinkClick: widget.onLinkClick,
              rendererId: '${widget.rendererId}-${part.partId}',
              splitMarkdownContent: widget.splitMarkdownContent!,
            ),
          );
        case core_proxy.MessagePartKind.thinking:
        case core_proxy.MessagePartKind.status:
          if (part.kind == core_proxy.MessagePartKind.thinking &&
              !widget.showThinkingProcess) {
            continue;
          }
          children.add(
            SemanticMessagePart(
              key: key,
              part: part,
              textColor: widget.textColor,
              isStreaming: streaming,
              markdownEventStream: _source == null || widget.isComplete
                  ? null
                  : _markdownStreams[part.partId]?.stream,
              splitMarkdownContent: widget.splitMarkdownContent!,
              initialThinkingExpanded: widget.initialThinkingExpanded,
              allowExpandedThinkingFullHeight:
                  widget.allowExpandedThinkingFullHeight,
            ),
          );
        case core_proxy.MessagePartKind.toolCall:
          final result = results[part.toolCallId];
          final display = toolDisplayFromAttributes(
            result?.attributes ?? part.attributes,
          );
          final arguments = part.arguments;
          final presentation = toolCallComplete
              ? ToolPresentation.fromStructuredCall(
                  part.toolName!,
                  arguments!,
                  callId: part.toolCallId!,
                  result: result?.content ?? '',
                  isSuccess: result == null
                      ? null
                      : result.attributes['status']?.toLowerCase() == 'success',
                  display: display,
                  resultData: decodeToolMetadata(
                    result?.attributes['result_data'],
                  ),
                )
              : ToolPresentation(
                  toolName: part.toolName ?? '',
                  icon: toolDisplayIcon(display?.icon),
                  parameterSummary: part.content,
                  result: result?.content ?? '',
                  isSuccess: result == null
                      ? null
                      : result.attributes['status']?.toLowerCase() == 'success',
                  fileDiffs: const [],
                  display: display,
                );
          children.add(
            ToolCallRow(
              key: key,
              presentation: presentation,
              isStreaming: streaming && result == null,
            ),
          );
        case core_proxy.MessagePartKind.toolResult:
          if (calls.contains(part.toolCallId)) continue;
          children.add(
            ToolCallRow(
              key: key,
              presentation: ToolPresentation.fromResult(
                part.toolName!,
                part.content,
                isSuccess:
                    part.attributes['status']?.toLowerCase() == 'success',
                display: toolDisplayFromAttributes(part.attributes),
                resultData: decodeToolMetadata(part.attributes['result_data']),
              ),
              isStreaming: false,
            ),
          );
      }
      // Reuse layout metadata for grouping; no XML source is generated or parsed.
      nodes.add(
        MarkdownNodeStable(
          stableKey: part.partId,
          type: part.kind == core_proxy.MessagePartKind.markdown
              ? MarkdownNodeType.plainText
              : MarkdownNodeType.xmlBlock,
          content: part.content,
          isStreaming: streaming,
          xmlTagName: switch (part.kind) {
            core_proxy.MessagePartKind.thinking => 'think',
            core_proxy.MessagePartKind.toolCall => 'tool',
            core_proxy.MessagePartKind.toolResult => 'tool_result',
            core_proxy.MessagePartKind.status =>
              part.attributes['type'] == 'search' ? 'search' : 'status',
            core_proxy.MessagePartKind.markdown => null,
          },
          xmlAttributes: {if (part.toolName != null) 'name': part.toolName!},
          xmlIsClosed: part.kind == core_proxy.MessagePartKind.toolCall
              ? toolCallComplete
              : !part.incomplete,
        ),
      );
    }
    final rendererId = widget.rendererId ?? 'semantic-message';
    final grouped = <Widget>[
      for (final item in widget.nodeGrouper.group(nodes, rendererId))
        if (item is MarkdownSingleItem)
          children[item.index]
        else if (item is MarkdownGroupItem)
          widget.nodeGrouper.renderGroup(
            group: item,
            nodes: nodes,
            rendererId: rendererId,
            isVisible: true,
            isLastNode: item.endIndexInclusive == nodes.length - 1,
            textColor: widget.textColor,
            xmlRenderer:
                ({
                  required xmlContent,
                  required isStreaming,
                  required textColor,
                  xmlStream,
                  xmlMarkdownEventStream,
                  renderInstanceKey,
                }) => throw StateError('Semantic groups render typed children'),
            mergeRender:
                ({
                  required startIndex,
                  required endIndexInclusive,
                  required renderInstanceKeyPrefix,
                  required shouldRenderNode,
                }) => [
                  for (
                    var index = startIndex;
                    index <= endIndexInclusive;
                    index++
                  )
                    if (shouldRenderNode(nodes[index])) children[index],
                ],
            xmlStreamResolver: (index) =>
                nodes[index].isStreaming ? const Stream<String>.empty() : null,
            xmlMarkdownEventStreamResolver: (index) =>
                _markdownStreams[nodes[index].stableKey]?.stream,
            onLinkClick: widget.onLinkClick,
            fillMaxWidth: true,
            textStyle: TextStyle(color: widget.textColor),
          ),
    ];
    if (_error != null) {
      grouped.add(
        Text(
          _error.toString(),
          style: TextStyle(color: Theme.of(context).colorScheme.error),
        ),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: grouped,
    );
  }
}
