// ignore_for_file: file_names

import 'package:flutter/material.dart';

import '../../../../../util/ChatMarkupRegex.dart';
import '../../../../common/markdown/MarkdownNodeGrouper.dart';
import 'ToolDisplayComponents.dart';

/// Merges ordered tool calls with any results that have arrived so far.
class ToolCallResultMergeRender extends MarkdownNodeMergeRender {
  const ToolCallResultMergeRender();

  @override
  MarkdownMergeMatch? match({
    required List<MarkdownNodeStable> nodes,
    required int startIndex,
    required int endIndexInclusive,
  }) {
    if (startIndex < 0 ||
        startIndex >= nodes.length ||
        endIndexInclusive >= nodes.length ||
        startIndex > endIndexInclusive) {
      throw RangeError.range(startIndex, 0, endIndexInclusive, 'startIndex');
    }
    final first = _toolMergeIdentity(nodes[startIndex]);
    if (first?.kind != _ToolMergeNodeKind.call) {
      return null;
    }

    final callNames = <String>[];
    var resultCount = 0;
    var readingResults = false;
    var lastToolIndex = startIndex;
    for (var index = startIndex; index <= endIndexInclusive; index += 1) {
      final node = nodes[index];
      if (_isToolMergeSeparator(node)) {
        continue;
      }
      final parsed = _toolMergeIdentity(node);
      if (!readingResults && parsed?.kind == _ToolMergeNodeKind.call) {
        callNames.add(parsed!.matchToolName);
        lastToolIndex = index;
        continue;
      }
      if (parsed?.kind == _ToolMergeNodeKind.result &&
          resultCount < callNames.length &&
          parsed!.matchToolName == callNames[resultCount]) {
        readingResults = true;
        resultCount += 1;
        lastToolIndex = index;
        continue;
      }
      break;
    }
    return MarkdownMergeMatch(
      startIndex: startIndex,
      endIndexInclusive: lastToolIndex,
      stableKey: 'tool-calls-$startIndex',
      canExtend: resultCount != callNames.length,
    );
  }

  /// Defers payload decoding to mounted rows and preserves completed rows in live batches.
  @override
  Widget renderMerge({
    required MarkdownMergeMatch match,
    required List<MarkdownNodeStable> nodes,
    required String rendererId,
    required Color textColor,
    required MarkdownXmlRenderer xmlRenderer,
    required Stream<String>? Function(int index) xmlStreamResolver,
    required Stream<Object>? Function(int index) xmlMarkdownEventStreamResolver,
    required String renderInstanceKey,
  }) => _MergedToolCallRows(
    nodes: nodes.sublist(match.startIndex, match.endIndexInclusive + 1),
    startIndex: match.startIndex,
    renderInstanceKey: renderInstanceKey,
    textColor: textColor,
  );
}

/// Owns parsed nodes and completed row widgets for one growing call/result batch.
class _MergedToolCallRows extends StatefulWidget {
  /// Captures an immutable range independently of the renderer's mutable node list.
  const _MergedToolCallRows({
    required this.nodes,
    required this.startIndex,
    required this.renderInstanceKey,
    required this.textColor,
  });

  final List<MarkdownNodeStable> nodes;
  final int startIndex;
  final String renderInstanceKey;
  final Color textColor;

  /// Keeps parsing and row reuse local to the mounted merged range.
  @override
  State<_MergedToolCallRows> createState() => _MergedToolCallRowsState();
}

class _MergedToolCallRowsState extends State<_MergedToolCallRows> {
  final Map<int, (MarkdownNodeStable, _ToolMergeNode?)> _parsedNodes = {};
  final Map<int, _CachedToolCallRow> _rows = {};

  /// Reuses immutable tool payloads until their semantic source node changes.
  _ToolMergeNode? _parse(int index) {
    final source = widget.nodes[index];
    final cached = _parsedNodes[index];
    if (cached != null && cached.$1 == source) return cached.$2;
    final parsed = _parseToolMergeNode(source);
    _parsedNodes[index] = (source, parsed);
    return parsed;
  }

  /// Updates only rows whose call, result, or presentation configuration changed.
  @override
  Widget build(BuildContext context) {
    final calls = <_IndexedToolMergeNode>[];
    final results = <_IndexedToolMergeNode>[];
    for (var index = 0; index < widget.nodes.length; index++) {
      final parsed = _parse(index);
      switch (parsed?.kind) {
        case _ToolMergeNodeKind.call:
          calls.add(_IndexedToolMergeNode(index: index, node: parsed!));
          break;
        case _ToolMergeNodeKind.result:
          results.add(_IndexedToolMergeNode(index: index, node: parsed!));
          break;
        case null:
          break;
      }
    }
    final children = <Widget>[];
    final liveCalls = <int>{};
    for (var index = 0; index < calls.length; index++) {
      final call = calls[index];
      final result = index < results.length ? results[index] : null;
      final callSource = widget.nodes[call.index];
      final resultSource = result == null ? null : widget.nodes[result.index];
      final rowKey =
          '${widget.renderInstanceKey}-${call.node.callId ?? widget.startIndex + call.index}';
      liveCalls.add(call.index);
      final cached = _rows[call.index];
      if (cached != null &&
          cached.call == callSource &&
          cached.result == resultSource &&
          cached.textColor == widget.textColor &&
          cached.key == rowKey) {
        children.add(cached.widget);
        continue;
      }
      final row = MergedToolCallResultRow(
        key: ValueKey<String>(rowKey),
        toolName: call.node.toolName,
        callId: call.node.callId,
        display: call.node.display ?? result?.node.display,
        resultData: result?.node.resultData,
        parameterMarkup: call.node.parameterMarkup,
        resultText: result?.node.resultText ?? '',
        isSuccess: result?.node.isSuccess,
        textColor: widget.textColor,
        isStreaming:
            resultSource == null ||
            (resultSource.isStreaming && resultSource.xmlIsClosed != true),
      );
      _rows[call.index] = _CachedToolCallRow(
        call: callSource,
        result: resultSource,
        textColor: widget.textColor,
        key: rowKey,
        widget: row,
      );
      children.add(row);
    }
    _rows.removeWhere((index, _) => !liveCalls.contains(index));
    _parsedNodes.removeWhere((index, _) => index >= widget.nodes.length);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: children,
    );
  }
}

/// Preserves a row widget while its own call and result stay unchanged.
class _CachedToolCallRow {
  /// Stores only source snapshots and the resulting immutable widget.
  const _CachedToolCallRow({
    required this.call,
    required this.result,
    required this.textColor,
    required this.key,
    required this.widget,
  });

  final MarkdownNodeStable call;
  final MarkdownNodeStable? result;
  final Color textColor;
  final String key;
  final Widget widget;
}

enum _ToolMergeNodeKind { call, result }

class _ToolMergeNode {
  const _ToolMergeNode({
    required this.kind,
    required this.toolName,
    required this.parameterMarkup,
    required this.resultText,
    required this.isSuccess,
    this.callId,
    this.display,
    this.resultData,
  });

  final _ToolMergeNodeKind kind;
  final String toolName;
  final String parameterMarkup;
  final String resultText;
  final bool isSuccess;
  final String? callId;
  final ToolDisplayDeclaration? display;
  final Map<String, dynamic>? resultData;
}

class _IndexedToolMergeNode {
  const _IndexedToolMergeNode({required this.index, required this.node});

  final int index;
  final _ToolMergeNode node;
}

/// Adapts one call and its current result to the shared native tool row.
class MergedToolCallResultRow extends StatelessWidget {
  const MergedToolCallResultRow({
    super.key,
    required this.toolName,
    required this.parameterMarkup,
    required this.resultText,
    required this.isSuccess,
    required this.textColor,
    required this.isStreaming,
    this.callId,
    this.display,
    this.resultData,
  });

  final String toolName;
  final String? callId;
  final ToolDisplayDeclaration? display;
  final Map<String, dynamic>? resultData;
  final String parameterMarkup;
  final String resultText;
  final bool? isSuccess;
  final Color textColor;
  final bool isStreaming;

  @override
  Widget build(BuildContext context) {
    return ToolCallRow(
      presentation: ToolPresentation.fromCall(
        toolName,
        parameterMarkup,
        callId: callId,
        result: resultText,
        isSuccess: isSuccess,
        display: display,
        resultData: resultData,
      ),
      isStreaming: isStreaming,
    );
  }
}

/// Returns the most recent tool call that still lacks a matched result.
String? resolvePendingToolName(Iterable<MarkdownNodeStable> nodes) {
  final pendingCalls = <_ToolMergeIdentity>[];
  for (final node in nodes) {
    final parsed = _toolMergeIdentity(node);
    if (parsed?.kind == _ToolMergeNodeKind.call) {
      pendingCalls.add(parsed!);
      continue;
    }
    if (parsed?.kind == _ToolMergeNodeKind.result) {
      final result = parsed!;
      final matchIndex = pendingCalls.indexWhere(
        (call) => call.matchToolName == result.matchToolName,
      );
      if (matchIndex != -1) {
        pendingCalls.removeAt(matchIndex);
      }
    }
  }
  return pendingCalls.isEmpty ? null : pendingCalls.last.toolName;
}

typedef _ToolMergeIdentity = ({
  _ToolMergeNodeKind kind,
  String toolName,
  String matchToolName,
});

/// Reads matching identity without decoding display declarations or result payloads.
_ToolMergeIdentity? _toolMergeIdentity(MarkdownNodeStable node) {
  if (node.type != MarkdownNodeType.xmlBlock) {
    return null;
  }
  final normalizedTag = ChatMarkupRegex.normalizeToolLikeTagName(
    node.xmlTagName,
  );
  if (normalizedTag != 'tool' && normalizedTag != 'tool_result') {
    return null;
  }
  final toolName = node.xmlAttributes?['name']?.trim();
  if (toolName == null || toolName.isEmpty) {
    return null;
  }
  final kind = normalizedTag == 'tool'
      ? _ToolMergeNodeKind.call
      : _ToolMergeNodeKind.result;
  final matchToolName = kind == _ToolMergeNodeKind.call
      ? _resolveProxyTargetToolName(toolName, node)
      : toolName;
  if (matchToolName == null) return null;
  return (kind: kind, toolName: toolName, matchToolName: matchToolName);
}

/// Decodes presentation payloads only for a mounted merged range.
_ToolMergeNode? _parseToolMergeNode(MarkdownNodeStable node) {
  final identity = _toolMergeIdentity(node);
  if (identity == null) return null;
  final toolName = identity.toolName;
  final callId = node.xmlAttributes?['call_id']?.trim();
  final normalizedTag = identity.kind;
  if (normalizedTag == _ToolMergeNodeKind.call) {
    return _ToolMergeNode(
      kind: _ToolMergeNodeKind.call,
      toolName: toolName,
      callId: callId,
      display: toolDisplayFromAttributes(node.xmlAttributes),
      parameterMarkup: _parameterMarkup(node.xmlChildren),
      resultText: '',
      isSuccess: false,
    );
  }
  final status = node.xmlAttributes?['status']?.trim().toLowerCase();
  return _ToolMergeNode(
    kind: _ToolMergeNodeKind.result,
    toolName: toolName,
    callId: callId,
    parameterMarkup: '',
    display: toolDisplayFromAttributes(node.xmlAttributes),
    resultData: decodeToolMetadata(node.xmlAttributes?['result_data']),
    resultText: _resultText(node),
    isSuccess: status == null || status.isEmpty || status == 'success',
  );
}

String? _resolveProxyTargetToolName(String toolName, MarkdownNodeStable node) {
  if (toolName != 'proxy' && toolName != 'package_proxy') {
    return toolName;
  }
  for (final parameter in node.xmlChildren) {
    if (parameter.tagName?.toLowerCase() == 'param' &&
        parameter.attributes?['name']?.trim() == 'tool_name') {
      final targetToolName = parameter.body.trim();
      return targetToolName.isEmpty ? null : targetToolName;
    }
  }
  return toolName;
}

String _parameterMarkup(List<MarkdownXmlChildStable> children) {
  return children
      .where((child) => child.tagName != null)
      .map((child) {
        final attributes =
            child.attributes?.entries
                .map(
                  (entry) =>
                      ' ${entry.key}="${_escapeXmlAttribute(entry.value)}"',
                )
                .join() ??
            '';
        final tag = child.tagName!;
        return '<$tag$attributes>${child.body}</$tag>';
      })
      .join()
      .trim();
}

String _resultText(MarkdownNodeStable node) {
  return node.xmlBody?.trim() ?? '';
}

String _escapeXmlAttribute(String value) {
  return value
      .replaceAll('&', '&amp;')
      .replaceAll('"', '&quot;')
      .replaceAll('<', '&lt;')
      .replaceAll('>', '&gt;');
}

bool _isToolMergeSeparator(MarkdownNodeStable node) {
  if (node.type == MarkdownNodeType.plainText) {
    return node.content.trim().isEmpty;
  }
  if (node.type == MarkdownNodeType.htmlBreak) {
    return true;
  }
  if (node.type != MarkdownNodeType.xmlBlock) {
    return false;
  }
  return node.xmlTagName?.toLowerCase() == 'meta';
}
