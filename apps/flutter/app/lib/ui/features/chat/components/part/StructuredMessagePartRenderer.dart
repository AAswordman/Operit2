// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import '../../../../../core/bridge/OperitRuntimeBridge.dart'
    show ChatWatchInterrupted;
import '../../../../../core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import '../../../../../data/preferences/UserPreferencesManager.dart';
import '../../../../common/markdown/MarkdownNodeGrouper.dart';
import '../../../../common/markdown/MarkdownInlineSpannable.dart';
import '../../../../common/markdown/StreamMarkdownRenderer.dart';
import '../../../../common/markdown/StreamMarkdownRendererState.dart';
import '../../../../common/markdown/MarkdownSelectionArea.dart';
import '../../../moss/MossArtifacts.dart';
import '../../../moss/MossReplyActivity.dart';
import 'CustomXmlRenderer.dart';
import 'MinimalChatActivity.dart';
import 'ThinkToolsXmlNodeGrouper.dart';
import 'ToolDisplayComponents.dart';

typedef _PartView = ({
  core_proxy.MessagePart part,
  core_proxy.MessagePart? result,
  List<core_proxy.MessagePart> waits,
  bool streaming,
});

/// The transcript owns turn activity. Only an already subscribed renderer can
/// keep receiving events while the current reply has no stream descriptor.
class ChatReplyStreamScope extends InheritedWidget {
  const ChatReplyStreamScope({
    super.key,
    required this.awaitingDescriptor,
    required super.child,
  });

  final bool awaitingDescriptor;

  static ChatReplyStreamScope? maybeOf(BuildContext context) =>
      context.getInheritedWidgetOfExactType<ChatReplyStreamScope>();

  @override
  bool updateShouldNotify(ChatReplyStreamScope oldWidget) =>
      awaitingDescriptor != oldWidget.awaitingDescriptor;
}

typedef _PackageReceipt = ({String? id, String? status});

/// Reads only the execution envelope. Ordinary proxy results are business data.
_PackageReceipt _readPackageReceipt(String content) {
  const ordinary = (id: null, status: null);
  if (!content.startsWith('{')) return ordinary;
  try {
    if (jsonDecode(content) case {
      'execution_id': final String id,
      'status': final String status,
    } when id.isNotEmpty) {
      return (id: id, status: status);
    }
  } on FormatException {
    // Text results and truncated output can start with an opening brace.
    return ordinary;
  }
  return ordinary;
}

/// Applies the shared display preference to both chat styles without replacing the live stream.
Widget buildAssistantMessageContent({
  required core_proxy.ChatMessage message,
  required String rendererId,
  required Color textColor,
  required Color backgroundColor,
  required bool showThinkingProcess,
  required StreamMarkdownRendererState streamState,
  required MarkdownContentSplitter? splitMarkdownContent,
  required TextStyle markdownTypography,
  void Function(String url)? onLinkClick,
  bool initialThinkingExpanded = false,
  bool allowExpandedThinkingFullHeight = false,
  bool forceExpandGroups = false,
}) => ValueListenableBuilder<ToolDisplayMode>(
  valueListenable: UserPreferencesManager.toolDisplayMode,
  builder: (context, mode, _) {
    return StreamingStructuredMessageRenderer(
      parts: message.parts,
      contentStream: message.contentStream,
      isComplete: message.completedAt > 0,
      textColor: textColor,
      backgroundColor: backgroundColor,
      nodeGrouper: ThinkToolsXmlNodeGrouper(
        showThinkingProcess: showThinkingProcess,
        forceExpandGroups: forceExpandGroups,
        mode: mode,
        replyDuration: message.completedAt > 0
            ? Duration(milliseconds: message.outputDurationMs)
            : null,
      ),
      autoExpandFileDiffs: mode != ToolDisplayMode.detailed,
      streamState: streamState,
      onLinkClick: onLinkClick,
      rendererId: rendererId,
      showThinkingProcess: showThinkingProcess,
      initialThinkingExpanded: initialThinkingExpanded,
      allowExpandedThinkingFullHeight: allowExpandedThinkingFullHeight,
      splitMarkdownContent: splitMarkdownContent,
      markdownTypography: markdownTypography,
    );
  },
);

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
    this.autoExpandFileDiffs = true,
    this.initialThinkingExpanded = false,
    this.allowExpandedThinkingFullHeight = false,
    this.splitMarkdownContent,
    this.markdownTypography = defaultMarkdownTypography,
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
  final bool autoExpandFileDiffs;
  final bool initialThinkingExpanded;
  final bool allowExpandedThinkingFullHeight;
  final MarkdownContentSplitter? splitMarkdownContent;
  final TextStyle markdownTypography;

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
  final Map<String, int> _partIndices = {};

  /// Restores lookup order together with the canonical snapshot.
  void _replaceParts(Iterable<core_proxy.MessagePart> parts) {
    _parts = List.of(parts);
    _partIndices.clear();
    for (var index = 0; index < _parts.length; index++) {
      _partIndices[_parts[index].partId] = index;
    }
  }

  /// Adds a new part in arrival order without scanning prior activity.
  void _appendPart(core_proxy.MessagePart part) {
    _partIndices[part.partId] = _parts.length;
    _parts.add(part);
  }

  final Map<String, StringBuffer> _textBuffers = {};
  final Set<String> _dirtyText = {};
  final Map<String, int> _activityStarts = {};
  final _receipts = Expando<_PackageReceipt>();

  /// Keeps decoded identities tied to immutable results across streaming frames.
  _PackageReceipt _receipt(core_proxy.MessagePart result) =>
      _receipts[result] ??= _readPackageReceipt(result.content);

  int? _activityCompletedAtMs;
  final Map<String, List<core_proxy.MessagePart>> _checkpoints = {};
  final Map<String, StreamMarkdownRendererState> _markdownStates = {};
  final Map<String, ReplayMarkdownEventStream> _markdownStreams = {};
  final Map<String, ValueNotifier<_PartView>> _partViews = {};
  final Map<String, Widget> _partWidgets = {};
  final List<_PartView> _presentations = [];
  final Map<String, ActivityCounts> _embeddedActivity = {};
  bool _activityExpanded = false;
  bool _activityRefreshScheduled = false;
  bool get _minimal => UserPreferencesManager.minimalChatActivity.value;
  Timer? _renderTimer;
  bool _layoutDirty = false;
  bool _receivingSnapshot = false;
  Set<String> _snapshotParts = const {};
  bool _done = false;
  Object? _error;

  /// Attaches once to the native semantic event stream.
  @override
  void initState() {
    super.initState();
    UserPreferencesManager.minimalChatActivity.addListener(_onModeChanged);
    _replaceParts(widget.parts);
    _attach(widget.contentStream);
  }

  /// Only the layout changes. Keep the live subscription and Markdown buffers.
  void _onModeChanged() {
    setState(() {
      _activityExpanded = false;
      _embeddedActivity.clear();
      _partWidgets.clear();
    });
  }

  void _toggleActivity() {
    setState(() {
      _activityExpanded = !_activityExpanded;
      _partWidgets.clear();
    });
  }

  /// Markdown blocks finish parsing independently. Coalesce changed XML counts
  /// into one reply update after layout, ignoring ordinary text deltas.
  void _reportEmbeddedActivity(String id, ActivityCounts counts) {
    if (counts.calls + counts.thinking + counts.searches == 0) {
      if (_embeddedActivity.remove(id) == null) return;
    } else {
      if (_embeddedActivity[id] == counts) return;
      _embeddedActivity[id] = counts;
    }
    if (_activityRefreshScheduled) return;
    _activityRefreshScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _activityRefreshScheduled = false;
      if (mounted && _minimal) setState(() {});
    });
  }

  /// Publishes persisted revisions without restarting a working physical stream.
  @override
  void didUpdateWidget(covariant StreamingStructuredMessageRenderer oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.textColor != widget.textColor ||
        oldWidget.backgroundColor != widget.backgroundColor ||
        oldWidget.showThinkingProcess != widget.showThinkingProcess ||
        oldWidget.autoExpandFileDiffs != widget.autoExpandFileDiffs ||
        oldWidget.initialThinkingExpanded != widget.initialThinkingExpanded ||
        oldWidget.allowExpandedThinkingFullHeight !=
            widget.allowExpandedThinkingFullHeight ||
        oldWidget.onLinkClick != widget.onLinkClick ||
        oldWidget.splitMarkdownContent != widget.splitMarkdownContent) {
      _partWidgets.clear();
    }
    final reply = ChatReplyStreamScope.maybeOf(context);
    if (widget.contentStream == null &&
        !widget.isComplete &&
        !_done &&
        _subscription != null &&
        oldWidget.rendererId == widget.rendererId &&
        reply?.awaitingDescriptor == true) {
      return;
    }
    if (widget.isComplete || widget.contentStream == null) {
      _flushText();
      _detachSource();
      if (reply != null) {
        // A saved answer can match the live text byte for byte. Its parser
        // must still finish, and a transport error cannot override the save.
        _closeMarkdownStreams();
        if (widget.isComplete) _error = null;
      }
      final oldParts = {for (final part in _parts) part.partId: part};
      for (final part in widget.parts) {
        if (oldParts[part.partId]?.content != part.content) {
          _markdownStreams.remove(part.partId)?.close();
        }
      }
      _replaceParts(widget.parts);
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
    _detachSource();
    _source = source;
    _receivingSnapshot = false;
    _snapshotParts = const {};
    _done = false;
    _error = null;
    _replaceParts(const []);
    _clearPartViews();
    _activityExpanded = false;
    _embeddedActivity.clear();
    _textBuffers.clear();
    _dirtyText.clear();
    for (final stream in _markdownStreams.values) {
      stream.close();
    }
    _markdownStreams.clear();
    _checkpoints.clear();
    _activityStarts.clear();
    _activityCompletedAtMs = null;
    _subscription = source.listen(
      _onEvent,
      onError: (Object error) {
        _finishResponse();
        if (mounted) {
          setState(() {
            _error = error;
            _done = true;
          });
        }
      },
      onDone: () {
        _flushText();
        _textBuffers.clear();
        _finishResponse();
        if (mounted) setState(() => _done = true);
      },
    );
  }

  void _detachSource() {
    _subscription?.cancel();
    _subscription = null;
    _source = null;
  }

  /// A retained subscription has no current descriptor to own it after a
  /// terminal event. Keep its rendered text until the saved parts arrive.
  void _finishResponse() {
    if (widget.contentStream == null) _detachSource();
    _closeMarkdownStreams();
  }

  /// Applies typed deltas; neither prose nor tool data is parsed for semantic tags.
  void _onEvent(Object raw) {
    final transport = raw as core_proxy.MarkdownStreamEvent;
    final markdown = _markdownStreams[transport.chatId];
    if (markdown != null) {
      if (!markdown.isClosed) {
        markdown.add(transport);
        if (transport.eventType == 'completed' &&
            transport.parentBlockId == null) {
          markdown.close();
          _layoutDirty = true;
          _scheduleFrame();
        }
      }
      return;
    }
    switch (transport.eventType) {
      case 'messageSnapshotStart':
        _receivingSnapshot = true;
        return;
      case 'messageSnapshotEnd':
        _receivingSnapshot = false;
        _flushText();
        _snapshotParts = {for (final part in _parts) part.partId};
        for (final stream in _markdownStreams.values) {
          stream.markSnapshotEnd(transport);
        }
        _layoutDirty = false;
        setState(() {});
        const MarkdownSnapshotLayoutNotification().dispatch(context);
        return;
      case 'messageEvent':
        final event = core_proxy.AiResponseEvent.fromJson(
          jsonDecode(transport.value!) as Map<String, Object?>,
        );
        switch (event.tag) {
          case 'part':
            _layoutDirty = true;
            final part = event.value! as core_proxy.MessagePart;
            _textBuffers.remove(part.partId);
            _dirtyText.remove(part.partId);
            _ensureMarkdown(part);
            final index = _partIndices[part.partId];
            if (index == null) {
              _appendPart(part);
            } else {
              _parts[index] = part;
            }
          case 'text_delta':
            final id = event.partId;
            final index = _partIndices[id];
            if (index == null &&
                event.kind == core_proxy.MessagePartKind.toolCall) {
              throw StateError(
                'Argument deltas require an announced tool call',
              );
            }
            final part = index == null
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
            if (index == null ||
                part.content.isEmpty && event.text.isNotEmpty ||
                part.content.trim().isEmpty && event.text.trim().isNotEmpty) {
              _layoutDirty = true;
            }
            _textBuffers
                .putIfAbsent(id, () => StringBuffer(part.content))
                .write(event.text);
            _dirtyText.add(id);
            _ensureMarkdown(part);
            if (index == null) _appendPart(part);
            // The mounted Markdown surface consumes its own native events.
            // Materialize semantic text at the next layout, checkpoint or end.
            if (!_layoutDirty &&
                part.kind == core_proxy.MessagePartKind.markdown) {
              return;
            }
          case 'checkpoint':
            _flushText();
            _checkpoints[event.value! as String] = List.of(_parts);
          case 'restore':
            _layoutDirty = true;
            final id = event.value! as String;
            final saved = _checkpoints[id];
            if (saved == null) {
              throw StateError('Unknown semantic checkpoint: $id');
            }
            _replaceParts(saved);
            _textBuffers.clear();
            _dirtyText.clear();
            final retained = {for (final part in _parts) part.partId};
            _activityStarts.removeWhere((id, _) => !retained.contains(id));
            _embeddedActivity.removeWhere((id, _) => !retained.contains(id));
            for (final id in _markdownStreams.keys.toList()) {
              if (!retained.contains(id)) _markdownStreams.remove(id)!.close();
            }
          case 'round_committed':
            _checkpoints.clear();
          case 'timing':
            if (event.completed) {
              _activityCompletedAtMs = event.atMs;
            } else {
              _activityStarts[event.partId] = event.atMs;
            }
            _layoutDirty = true;
          default:
            throw StateError('Unknown message event: ${event.tag}');
        }
      case 'completed':
        _layoutDirty = true;
        _done = true;
        _finishResponse();
      case 'error':
        _layoutDirty = true;
        _error = StateError(transport.value ?? 'Message generation failed');
        _done = true;
        _finishResponse();
      default:
        throw StateError(
          'Unexpected semantic transport: ${transport.eventType}',
        );
    }
    _scheduleFrame();
  }

  /// Rebuilds layout only for structural changes; text frames notify their own mounted surface.
  void _scheduleFrame() {
    if (_receivingSnapshot) return;
    _renderTimer ??= Timer(markdownStreamRenderInterval, () {
      _renderTimer = null;
      _flushText();
      if (_layoutDirty && mounted) {
        _layoutDirty = false;
        setState(() {});
      }
    });
  }

  /// Materializes changed text only for a rendered frame or an immutable checkpoint.
  void _flushText() {
    if (_dirtyText.isEmpty) return;
    for (final id in _dirtyText) {
      final index = _partIndices[id]!;
      final part = _parts[index];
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
      final notifier = _partViews[part.partId];
      if (notifier != null) {
        notifier.value = (
          part: _parts[index],
          result: notifier.value.result,
          waits: notifier.value.waits,
          streaming: notifier.value.streaming,
        );
      }
      final visibleIndex = _presentations.indexWhere(
        (view) => view.part.partId == part.partId,
      );
      if (visibleIndex >= 0) {
        final view = _presentations[visibleIndex];
        _presentations[visibleIndex] = (
          part: _parts[index],
          result: view.result,
          waits: view.waits,
          streaming: view.streaming,
        );
      }
    }
    _dirtyText.clear();
  }

  /// Buffers native Markdown events until the corresponding keyed surface attaches.
  void _ensureMarkdown(core_proxy.MessagePart part) {
    if (part.kind == core_proxy.MessagePartKind.markdown ||
        part.kind == core_proxy.MessagePartKind.thinking) {
      _markdownStreams.putIfAbsent(part.partId, ReplayMarkdownEventStream.new);
    }
  }

  /// Completes part-local renderers when the owning generation terminates.
  void _closeMarkdownStreams() {
    for (final stream in _markdownStreams.values) {
      stream.close();
    }
  }

  /// Releases presentation caches when a generation or message identity is replaced.
  void _clearPartViews() {
    for (final notifier in _partViews.values) {
      notifier.dispose();
    }
    _partViews.clear();
    _partWidgets.clear();
  }

  /// Creates mounted part surfaces only when the shared layout requests a visible row.
  Widget _renderNodeAt(int index) {
    final view = _presentations[index];
    final notifier = _partViews.putIfAbsent(
      view.part.partId,
      () => ValueNotifier(view),
    );
    return _partWidgets.putIfAbsent(view.part.partId, () {
      final id = view.part.partId;
      // Keep the grouper stable across text deltas so the Markdown layout
      // can reuse already-rendered paragraphs and interactive XML blocks.
      final embeddedGrouper =
          _minimal && view.part.kind == core_proxy.MessagePartKind.markdown
          ? MinimalActivityGrouper(
              expanded: _activityExpanded,
              showThinkingProcess: widget.showThinkingProcess,
              onCounts: (counts, _) {
                _reportEmbeddedActivity(id, counts);
                return null;
              },
            )
          : const NoopMarkdownNodeGrouper();
      return ValueListenableBuilder<_PartView>(
        key: ValueKey('semantic-part-$id'),
        valueListenable: notifier,
        builder: (context, view, _) =>
            _buildPart(context, view, embeddedGrouper),
      );
    });
  }

  /// Builds a single changed part; hidden groups never decode results or instantiate Markdown details.
  Widget _buildPart(
    BuildContext context,
    _PartView view,
    MarkdownNodeGrouper embeddedGrouper,
  ) {
    final part = view.part;
    final result = view.result;
    final key = ValueKey<String>(part.partId);
    switch (part.kind) {
      case core_proxy.MessagePartKind.markdown:
        return StreamMarkdownRenderer(
          key: key,
          nodeGrouper: embeddedGrouper,
          mergeRender: _minimal
              ? widget.mergeRender
              : const NoopMarkdownNodeMergeRender(),
          content: part.content,
          isStreaming: view.streaming,
          contentStream: _markdownStreams[part.partId]?.stream,
          textColor: widget.textColor,
          backgroundColor: widget.backgroundColor,
          state: _markdownStates.putIfAbsent(
            part.partId,
            StreamMarkdownRendererState.new,
          ),
          onLinkClick: widget.onLinkClick,
          rendererId: '${widget.rendererId}-${part.partId}',
          splitMarkdownContent: widget.splitMarkdownContent!,
          selectionRoot: false,
          showThinkingProcess: widget.showThinkingProcess,
          initialThinkingExpanded: widget.initialThinkingExpanded,
          allowExpandedThinkingFullHeight:
              widget.allowExpandedThinkingFullHeight,
        );
      case core_proxy.MessagePartKind.thinking:
      case core_proxy.MessagePartKind.status:
        return SemanticMessagePart(
          key: key,
          part: part,
          textColor: widget.textColor,
          isStreaming: view.streaming,
          markdownEventStream: _markdownStreams[part.partId]?.stream,
          splitMarkdownContent: widget.splitMarkdownContent!,
          initialThinkingExpanded: widget.initialThinkingExpanded,
          allowExpandedThinkingFullHeight:
              widget.allowExpandedThinkingFullHeight,
        );
      case core_proxy.MessagePartKind.toolCall:
        final display =
            toolDisplayFromAttributes(part.attributes) ??
            toolDisplayFromAttributes(result?.attributes ?? const {});
        final complete =
            !part.incomplete &&
            part.arguments != null &&
            part.toolName?.isNotEmpty == true &&
            part.toolCallId?.isNotEmpty == true;
        final resultText = view.waits.isEmpty
            ? result?.content ?? ''
            : [
                result!.content,
                for (final wait in view.waits) wait.content,
              ].join('\n\n');
        final success = result == null
            ? null
            : _toolResultSuccess(result) &&
                  (view.waits.isEmpty ||
                      _receipt(view.waits.last).status != 'failed');
        final presentation = complete
            ? ToolPresentation.fromStructuredCall(
                part.toolName!,
                part.arguments!,
                callId: part.toolCallId!,
                detailsUnavailableStatus: context.l10n.toolDetailsUnavailable,
                result: resultText,
                isSuccess: success,
                display: display,
                resultData: decodeToolMetadata(
                  result?.attributes['result_data'],
                ),
              )
            : ToolPresentation(
                toolName: structuredToolTarget(
                  part.toolName ?? '',
                  part.arguments,
                ).$1,
                icon: toolDisplayIcon(display?.icon),
                result: resultText,
                isSuccess: success,
                fileDiffs: const [],
                display: display,
                detailsStatus: view.streaming
                    ? context.l10n.toolDetailsPending
                    : context.l10n.toolDetailsUnavailable,
              );
        return ToolCallRow(
          key: key,
          autoExpandFileDiffs: widget.autoExpandFileDiffs,
          presentation: presentation,
          isStreaming: view.streaming,
        );
      case core_proxy.MessagePartKind.toolResult:
        return ToolCallRow(
          key: key,
          autoExpandFileDiffs: widget.autoExpandFileDiffs,
          presentation: ToolPresentation.fromResult(
            part.toolName!,
            part.content,
            isSuccess: _toolResultSuccess(part),
            display: toolDisplayFromAttributes(part.attributes),
            resultData: decodeToolMetadata(part.attributes['result_data']),
          ),
          isStreaming: false,
        );
    }
  }

  /// Releases the one event subscription and pending display tick.
  @override
  void dispose() {
    UserPreferencesManager.minimalChatActivity.removeListener(_onModeChanged);
    _renderTimer?.cancel();
    _detachSource();
    _closeMarkdownStreams();
    _clearPartViews();
    super.dispose();
  }

  /// Joins waits across intervening prose and tool groups without changing the transcript.
  ({Map<String, List<core_proxy.MessagePart>> waits, Set<String> hidden})
  _groupPackageWaits(
    List<core_proxy.MessagePart> ordered,
    Map<String, core_proxy.MessagePart> results,
  ) {
    final owners = <String, String>{};
    final waits = <String, List<core_proxy.MessagePart>>{};
    final hidden = <String>{};
    for (final call in ordered) {
      if (call.kind != core_proxy.MessagePartKind.toolCall) continue;
      final callId = call.toolCallId;
      if (callId == null) continue;
      final result = results[callId];
      if (call.toolName == 'package_proxy' && result != null) {
        final id = _receipt(result).id;
        if (id != null) owners[id] = callId;
      } else if (call.toolName == 'package_wait') {
        // A wait without an explicit ID selects its execution on the server.
        final argument = call.arguments?.values['execution_id'];
        final id = result != null
            ? _receipt(result).id
            : argument?.tag == 'string'
            ? argument!.text
            : null;
        final owner = owners[id];
        if (owner == null) continue;
        hidden.add(callId);
        if (result != null) (waits[owner] ??= []).add(result);
      }
    }
    return (waits: waits, hidden: hidden);
  }

  /// Renders every part by kind, matching tool results exclusively by call identity.
  @override
  Widget build(BuildContext context) {
    // Parent rebuilds must not mount partially replayed parts between batches.
    if (_receivingSnapshot && !_done) return const SizedBox.shrink();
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
    _presentations.clear();
    final nodes = <MarkdownNodeStable>[];
    // Canonical snapshots and stream events already preserve message order.
    // A late part can arrive after a higher sequence and split one activity
    // group. Sequence values are reliable when unique; live placeholders may
    // temporarily reuse a sequence, in which case event arrival is canonical.
    final sequenceNumbers = _parts.map((part) => part.sequence).toSet();
    final hasUniqueSequences = sequenceNumbers.length == _parts.length;
    var ordered = hasUniqueSequences
        ? (List.of(_parts)
            ..sort((left, right) => left.sequence.compareTo(right.sequence)))
        : _parts;
    final live = _source != null && !_done && !widget.isComplete;
    var failedCalls = 0;
    // A native replay can finish before ChatArea receives the saved version.
    // A changed Markdown part must stop replaying its original image events.
    if (!live && _source != null && MossReplyActivity.inMoss(context)) {
      final visible = mossOutputParts(ordered);
      for (var index = 0; index < ordered.length; index++) {
        if (identical(ordered[index], visible[index])) continue;
        final id = ordered[index].partId;
        final replay = _markdownStreams.remove(id);
        if (replay != null) {
          replay.close();
          _markdownStates.remove(id);
        }
      }
      ordered = visible;
    }
    final packages = _groupPackageWaits(ordered, results);
    final lastContent = ordered.lastIndexWhere(
      (part) =>
          part.content.trim().isNotEmpty ||
          part.kind == core_proxy.MessagePartKind.toolCall,
    );
    for (var index = 0; index < ordered.length; index++) {
      final part = ordered[index];
      if (part.kind == core_proxy.MessagePartKind.toolCall &&
          packages.hidden.contains(part.toolCallId))
        continue;
      final result = results[part.toolCallId];
      final waits =
          packages.waits[part.toolCallId] ?? const <core_proxy.MessagePart>[];
      final receipt =
          part.kind == core_proxy.MessagePartKind.toolCall &&
              part.toolName == 'package_proxy' &&
              result != null
          ? _receipt(waits.isEmpty ? result : waits.last)
          : null;
      final running = receipt?.status == 'running';
      final toolCallComplete =
          !part.incomplete &&
          part.arguments != null &&
          part.toolName?.isNotEmpty == true &&
          part.toolCallId?.isNotEmpty == true;
      final streaming =
          live &&
          switch (part.kind) {
            core_proxy.MessagePartKind.toolCall => result == null || running,
            core_proxy.MessagePartKind.markdown ||
            core_proxy.MessagePartKind.thinking =>
              index == lastContent &&
                  _markdownStreams[part.partId]?.isClosed != true,
            core_proxy.MessagePartKind.status ||
            core_proxy.MessagePartKind.toolResult => false,
          };
      if (part.kind == core_proxy.MessagePartKind.markdown &&
              part.content.isEmpty ||
          part.kind == core_proxy.MessagePartKind.thinking &&
              !widget.showThinkingProcess ||
          part.kind == core_proxy.MessagePartKind.toolResult &&
              calls.contains(part.toolCallId)) {
        continue;
      }
      final notifier = _partViews[part.partId];
      final previous = notifier?.value.waits;
      final view = (
        part: part,
        result: result,
        waits: previous != null && listEquals(previous, waits)
            ? previous
            : waits,
        streaming: streaming,
      );
      if (_minimal &&
          part.kind == core_proxy.MessagePartKind.toolCall &&
          view.result != null &&
          !_toolResultSuccess(view.result!)) {
        failedCalls++;
      }
      _presentations.add(view);
      if (notifier != null) notifier.value = view;
      // Reuse layout metadata for grouping; no XML source is generated or parsed.
      nodes.add(
        MarkdownNodeStable(
          stableKey: part.partId,
          activityStartedAtMs: _activityStarts[part.partId],
          activityCompletedAtMs: _activityCompletedAtMs,
          backgroundExecution: running || waits.isNotEmpty
              ? (
                  running: running,
                  completedAtMs: running
                      ? null
                      : _activityStarts[waits.last.partId],
                )
              : null,
          type: part.kind == core_proxy.MessagePartKind.markdown
              ? MarkdownNodeType.plainText
              : MarkdownNodeType.xmlBlock,
          content: part.content,
          isStreaming: streaming,
          xmlTagName: switch (part.kind) {
            core_proxy.MessagePartKind.thinking => 'think',
            core_proxy.MessagePartKind.toolCall => 'tool',
            core_proxy.MessagePartKind.toolResult => 'tool_result',
            core_proxy.MessagePartKind.status => 'status',
            core_proxy.MessagePartKind.markdown => null,
          },
          toolArguments: part.arguments,
          xmlAttributes: {
            if (result?.attributes['display'] case final display?)
              'display': display,
            ...part.attributes,
            if (part.toolName != null) 'name': part.toolName!,
          },
          xmlIsClosed: part.kind == core_proxy.MessagePartKind.toolCall
              ? toolCallComplete
              : !streaming,
        ),
      );
    }
    if (live && lastContent < 0) {
      final pending = MossReplyActivity.placeholder(context, widget.textColor);
      if (pending != null) return pending;
    }
    final rendererId = widget.rendererId ?? 'semantic-message';
    final grouped = <Widget>[
      MarkdownSelectionArea(
        child: MarkdownNodeColumn(
          nodes: nodes,
          rendererId: rendererId,
          textColor: widget.textColor,
          backgroundColor: widget.backgroundColor,
          nodeGrouper: _minimal
              ? MinimalActivityGrouper(
                  expanded: _activityExpanded,
                  showThinkingProcess: widget.showThinkingProcess,
                  embedded: _embeddedActivity,
                  pairedFailures: failedCalls,
                  onCounts: (counts, start) => MinimalActivitySummary(
                    key: ValueKey('minimal-activity-$rendererId'),
                    counts: counts,
                    expanded: _activityExpanded,
                    onToggle: _toggleActivity,
                    live: live,
                    startedAtMs: start,
                    completedAtMs: _activityCompletedAtMs,
                    textColor: widget.textColor,
                  ),
                )
              : widget.nodeGrouper,
          mergeRender: const NoopMarkdownNodeMergeRender(),
          xmlNodeStreams: {
            for (var i = 0; i < nodes.length; i++)
              // Group lifetime follows the reply; individual cursors follow their part.
              if (live && nodes[i].type == MarkdownNodeType.xmlBlock)
                i: const Stream<String>.empty(),
          },
          xmlMarkdownEventStreams: {
            for (var i = 0; i < nodes.length; i++)
              if (_markdownStreams[nodes[i].stableKey] case final stream?)
                i: stream.stream,
          },
          showThinkingProcess: widget.showThinkingProcess,
          initialThinkingExpanded: widget.initialThinkingExpanded,
          allowExpandedThinkingFullHeight:
              widget.allowExpandedThinkingFullHeight,
          splitMarkdownContent: widget.splitMarkdownContent!,
          scrollController: null,
          scrollPhysics: null,
          scrollPadding: EdgeInsets.zero,
          nodeRenderer: _renderNodeAt,
          animateNewNodes: _source != null,
          initiallyVisibleKeys: _snapshotParts,
        ),
      ),
    ];
    // Keep the interruption for reattachment without attributing it to the AI.
    if (_error != null && _error is! ChatWatchInterrupted) {
      grouped.add(
        Text(
          _error.toString(),
          style: TextStyle(color: Theme.of(context).colorScheme.error),
        ),
      );
    }
    return MarkdownTypography(
      style: widget.markdownTypography,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: grouped,
      ),
    );
  }
}

/// Preserves the XML result contract where an absent status denotes success.
bool _toolResultSuccess(core_proxy.MessagePart result) {
  final status = result.attributes['status']?.trim().toLowerCase();
  return status == null || status.isEmpty || status == 'success';
}
