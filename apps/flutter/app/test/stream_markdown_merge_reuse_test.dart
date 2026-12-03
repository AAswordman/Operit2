import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/ui/common/markdown/MarkdownNodeGrouper.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRendererState.dart';
import 'package:operit2/ui/features/chat/components/part/ThinkToolsXmlNodeGrouper.dart';
import 'package:operit2/ui/features/chat/components/part/ToolCallResultMergeRender.dart';

/// Counts source matching and subtree preparation independently of Flutter builds.
class _CountingToolMerge extends ToolCallResultMergeRender {
  final Map<int, int> matches = {};
  final Map<int, int> renders = {};

  /// Records source matching so completed history must not be rescanned.
  @override
  MarkdownMergeMatch? match({
    required List<MarkdownNodeStable> nodes,
    required int startIndex,
    required int endIndexInclusive,
  }) {
    matches.update(startIndex, (value) => value + 1, ifAbsent: () => 1);
    return super.match(
      nodes: nodes,
      startIndex: startIndex,
      endIndexInclusive: endIndexInclusive,
    );
  }

  /// Counts expensive merged subtree preparation for each source range.
  @override
  Widget renderMerge({
    required MarkdownMergeMatch match,
    required List<MarkdownNodeStable> nodes,
    required String rendererId,
    required Color textColor,
    required MarkdownXmlRenderer xmlRenderer,
    required Stream<String>? Function(int) xmlStreamResolver,
    required Stream<Object>? Function(int) xmlMarkdownEventStreamResolver,
    required String renderInstanceKey,
  }) {
    renders.update(match.startIndex, (value) => value + 1, ifAbsent: () => 1);
    return super.renderMerge(
      match: match,
      nodes: nodes,
      rendererId: rendererId,
      textColor: textColor,
      xmlRenderer: xmlRenderer,
      xmlStreamResolver: xmlStreamResolver,
      xmlMarkdownEventStreamResolver: xmlMarkdownEventStreamResolver,
      renderInstanceKey: renderInstanceKey,
    );
  }
}

/// Creates a tool identity with stable call IDs and semantic parameters.
MarkdownNodeStable _call(int id) => MarkdownNodeStable(
  type: MarkdownNodeType.xmlBlock,
  content: '',
  isStreaming: false,
  xmlTagName: 'tool',
  xmlAttributes: {'name': 'edit_file', 'call_id': '$id'},
  xmlChildren: [
    MarkdownXmlChildStable(
      index: 0,
      tagName: 'param',
      attributes: const {'name': 'path'},
      body: 'file-$id.md',
      isClosed: true,
    ),
  ],
  xmlIsClosed: true,
);

/// Creates a typed diff result whose payload identity reveals unwanted reparsing.
MarkdownNodeStable _result(int id, {String text = 'new', bool closed = true}) =>
    MarkdownNodeStable(
      type: MarkdownNodeType.xmlBlock,
      content: '',
      isStreaming: !closed,
      xmlTagName: 'tool_result',
      xmlAttributes: {
        'name': 'edit_file',
        'status': 'success',
        'display': jsonEncode({
          'label': {'en': 'Edit'},
          'icon': 'edit',
          'targetParameter': 'path',
          'resultRenderer': 'fileDiff',
        }),
        'result_data': jsonEncode({
          'operation': {'path': 'file-$id.md'},
          'diffContent': '@@ -1 +1 @@\n-old\n+$text',
        }),
      },
      xmlBody: text,
      xmlIsClosed: closed,
    );

/// Keeps parser identity stable while directly supplying immutable semantic nodes.
Future<List<MarkdownStreamEvent>> _unusedSplit(String _) async => const [];

/// Tests reuse with an expanded group and an otherwise idle live stream.
Widget _surface(
  StreamMarkdownRendererState state,
  Stream<Object> stream,
  _CountingToolMerge merge, {
  Color color = Colors.black,
}) => MaterialApp(
  home: Scaffold(
    body: StreamMarkdownRenderer(
      rendererId: 'merge-reuse',
      content: '',
      isStreaming: true,
      state: state,
      contentStream: stream,
      textColor: color,
      backgroundColor: Colors.white,
      nodeGrouper: const ThinkToolsXmlNodeGrouper(
        showThinkingProcess: true,
        forceExpandGroups: true,
      ),
      mergeRender: merge,
      splitMarkdownContent: _unusedSplit,
    ),
  ),
);

/// Exercises completed history, pending matches, live results, and reset invalidation.
void main() {
  testWidgets('tail output preserves completed merge matching and widgets', (
    tester,
  ) async {
    final state = StreamMarkdownRendererState();
    final stream = StreamController<Object>.broadcast();
    final merge = _CountingToolMerge();
    await tester.pumpWidget(_surface(state, stream.stream, merge));
    state.renderNodes.addAll([_call(0), _result(0)]);
    await tester.pumpWidget(_surface(state, stream.stream, merge));
    await tester.pump();
    final first = tester.widget<MergedToolCallResultRow>(
      find.byType(MergedToolCallResultRow),
    );
    final matches = merge.matches[0];
    final renders = merge.renders[0];

    state.renderNodes.addAll([_call(1), _result(1)]);
    await tester.pumpWidget(_surface(state, stream.stream, merge));
    await tester.pump();
    expect(merge.matches[0], matches);
    expect(merge.renders[0], renders);
    expect(
      tester
          .widgetList<MergedToolCallResultRow>(
            find.byType(MergedToolCallResultRow),
          )
          .first,
      same(first),
    );
    expect(merge.renders[2], 1);

    // A historical edit must invalidate the affected row, not its neighbor.
    state.renderNodes[1] = _result(0, text: 'corrected');
    await tester.pumpWidget(_surface(state, stream.stream, merge));
    await tester.pump();
    final corrected = tester
        .widgetList<MergedToolCallResultRow>(
          find.byType(MergedToolCallResultRow),
        )
        .first;
    expect(corrected.resultText, 'corrected');
    expect(corrected, isNot(same(first)));
    expect(merge.renders[2], 1);

    // Presentation changes also invalidate cached widgets.
    await tester.pumpWidget(
      _surface(state, stream.stream, merge, color: Colors.red),
    );
    await tester.pump();
    expect(
      tester
          .widgetList<MergedToolCallResultRow>(
            find.byType(MergedToolCallResultRow),
          )
          .first
          .textColor,
      Colors.red,
    );
    await tester.pumpWidget(const SizedBox.shrink());
    await stream.close();
  });

  testWidgets(
    'partial batch results reuse completed rows and their decoded data',
    (tester) async {
      final state = StreamMarkdownRendererState();
      final stream = StreamController<Object>.broadcast();
      final merge = _CountingToolMerge();
      await tester.pumpWidget(_surface(state, stream.stream, merge));
      state.renderNodes.addAll([_call(0), _call(1), _result(0)]);
      await tester.pumpWidget(_surface(state, stream.stream, merge));
      await tester.pump();
      final before = tester
          .widgetList<MergedToolCallResultRow>(
            find.byType(MergedToolCallResultRow),
          )
          .toList();
      expect(before[1].isStreaming, isTrue);

      state.renderNodes.add(_result(1, text: 'partial', closed: false));
      await tester.pumpWidget(_surface(state, stream.stream, merge));
      await tester.pump();
      final partial = tester
          .widgetList<MergedToolCallResultRow>(
            find.byType(MergedToolCallResultRow),
          )
          .toList();
      expect(partial[0], same(before[0]));
      expect(partial[0].resultData, same(before[0].resultData));
      expect(partial[1].isStreaming, isTrue);

      state.renderNodes[3] = _result(1, text: 'finished');
      await tester.pumpWidget(_surface(state, stream.stream, merge));
      await tester.pump();
      final after = tester
          .widgetList<MergedToolCallResultRow>(
            find.byType(MergedToolCallResultRow),
          )
          .toList();
      expect(after[0], same(before[0]));
      expect(after[1].resultText, 'finished');
      expect(after[1].isStreaming, isFalse);

      // Rollback removes cached results; the remaining call must become pending.
      state.renderNodes
        ..clear()
        ..add(_call(0));
      await tester.pumpWidget(_surface(state, stream.stream, merge));
      await tester.pump();
      final pending = tester.widget<MergedToolCallResultRow>(
        find.byType(MergedToolCallResultRow),
      );
      expect(pending.isStreaming, isTrue);
      expect(pending.resultData, isNull);
      state.renderNodes.add(_result(0, text: 'replayed'));
      await tester.pumpWidget(_surface(state, stream.stream, merge));
      await tester.pump();
      expect(
        tester
            .widget<MergedToolCallResultRow>(
              find.byType(MergedToolCallResultRow),
            )
            .resultText,
        'replayed',
      );
      await tester.pumpWidget(const SizedBox.shrink());
      await stream.close();
    },
  );
}
