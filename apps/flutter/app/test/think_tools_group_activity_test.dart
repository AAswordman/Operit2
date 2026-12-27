import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/common/markdown/MarkdownNodeGrouper.dart';
import 'package:operit2/ui/common/interactions/ChainedScrollController.dart';
import 'package:operit2/ui/features/chat/components/part/ThinkToolsXmlNodeGrouper.dart';

const _tool = MarkdownNodeStable(
  type: MarkdownNodeType.xmlBlock,
  content: '<tool name="custom:run"/>',
  isStreaming: true,
  xmlTagName: 'tool',
  xmlAttributes: {'name': 'custom:run'},
  xmlIsClosed: true,
);
const _think = MarkdownNodeStable(
  type: MarkdownNodeType.xmlBlock,
  content: '<think>plan</think>',
  isStreaming: false,
  xmlTagName: 'think',
  xmlIsClosed: true,
);
const _lineBreak = MarkdownNodeStable(
  type: MarkdownNodeType.htmlBreak,
  content: '\n',
  isStreaming: false,
);
const _whitespace = MarkdownNodeStable(
  type: MarkdownNodeType.plainText,
  content: ' \n ',
  isStreaming: false,
);
const _answer = MarkdownNodeStable(
  type: MarkdownNodeType.plainText,
  content: 'Answer',
  isStreaming: true,
);

/// Supplies group inputs without depending on tool presentation or generated runtime clients.
Widget _renderGroup(
  List<MarkdownNodeStable> nodes, {
  bool live = true,
  List<Widget> body = const [Text('Tool body')],
  Widget Function(Widget child)? wrap,
  TargetPlatform? platform,
  VoidCallback? onMerge,
}) {
  const grouper = ThinkToolsXmlNodeGrouper(showThinkingProcess: true);
  final group =
      grouper.group(nodes, 'activity-test').first as MarkdownGroupItem;
  final lastVisibleIndex = nodes.lastIndexWhere(
    (node) => node.content.trim().isNotEmpty,
  );
  final content = grouper.renderGroup(
    group: group,
    nodes: nodes,
    rendererId: 'activity-test',
    isVisible: true,
    isLastNode: group.endIndexInclusive == lastVisibleIndex,
    textColor: Colors.black,
    xmlRenderer:
        ({
          required xmlContent,
          required isStreaming,
          required textColor,
          xmlStream,
          xmlMarkdownEventStream,
          renderInstanceKey,
        }) => const SizedBox.shrink(),
    mergeRender:
        ({
          required startIndex,
          required endIndexInclusive,
          required renderInstanceKeyPrefix,
          required shouldRenderNode,
        }) {
          onMerge?.call();
          return body;
        },
    xmlStreamResolver: (index) =>
        live && index == 0 ? const Stream<String>.empty() : null,
    xmlMarkdownEventStreamResolver: (_) => null,
    onLinkClick: null,
    fillMaxWidth: true,
    textStyle: const TextStyle(),
  );
  return MaterialApp(
    theme: platform == null ? null : ThemeData(platform: platform),
    home: Scaffold(body: wrap?.call(content) ?? content),
  );
}

/// Opens a live group before exercising body layout and scrolling.
Future<void> _openGroup(WidgetTester tester) async {
  await tester.tap(find.textContaining('Executing'));
  await tester.pumpAndSettle();
}

void main() {
  testWidgets('a final receipt does not stop the live tail clock', (
    tester,
  ) async {
    final start = DateTime.now().millisecondsSinceEpoch - 12000;
    final settled = MarkdownNodeStable(
      type: MarkdownNodeType.xmlBlock,
      content: _tool.content,
      xmlTagName: 'tool',
      xmlIsClosed: true,
      isStreaming: false,
      activityStartedAtMs: start,
      backgroundExecution: (running: false, completedAtMs: start + 5000),
    );
    await tester.pumpWidget(_renderGroup([settled]));
    expect(
      find.textContaining(RegExp(r'Executing \(1[2-9]s\)')),
      findsOneWidget,
    );
    await tester.pumpWidget(_renderGroup([settled, _tool]));
    expect(
      find.textContaining(RegExp(r'Executing \(1[2-9]s\)')),
      findsOneWidget,
    );
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'a narrow live header scrolls without moving the disclosure arrow',
    (tester) async {
      await tester.pumpWidget(
        _renderGroup([
          _tool,
        ], wrap: (child) => SizedBox(width: 160, child: child)),
      );
      final title = find.textContaining('custom:run');
      final viewport = find.byType(SingleChildScrollView);
      final arrow = find.byIcon(Icons.keyboard_arrow_right);
      final origin = tester.getTopLeft(title);
      final arrowPosition = tester.getCenter(arrow);
      await tester.drag(viewport, const Offset(-120, 0));
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(title).dx, lessThan(origin.dx));
      expect(tester.getCenter(arrow), arrowPosition);
      expect(find.text('Tool body'), findsNothing);
      await tester.drag(viewport, const Offset(500, 0));
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(title), origin);
      await tester.tap(viewport);
      await tester.pumpAndSettle();
      expect(find.text('Tool body'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  for (final platform in TargetPlatform.values) {
    testWidgets('activity has one scrollbar on $platform', (tester) async {
      await tester.pumpWidget(
        _renderGroup(
          [_tool],
          platform: platform,
          body: const [SizedBox(height: 1600)],
          wrap: (child) => ChainedScrollScope(child: child),
        ),
      );
      await tester.pump();
      await _openGroup(tester);
      expect(
        find.byWidgetPredicate((widget) => widget is RawScrollbar),
        findsOneWidget,
      );
      final position = tester
          .state<ScrollableState>(find.byType(Scrollable))
          .position;
      final bottom = position.pixels;
      position.pointerScroll(-100);
      await tester.pump();
      expect(position.pixels, lessThan(bottom));
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }

  testWidgets('keeps activity time in transient presentation nodes', (
    tester,
  ) async {
    const completedTool = MarkdownNodeStable(
      stableKey: 'historical-call',
      type: MarkdownNodeType.xmlBlock,
      content: 'run',
      xmlTagName: 'tool',
      activityStartedAtMs: 1000,
      activityCompletedAtMs: 43000,
      isStreaming: false,
    );
    await tester.pumpWidget(_renderGroup([completedTool], live: false));
    expect(find.textContaining('Completed (42s)'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpWidget(_renderGroup([completedTool], live: false));
    expect(find.textContaining('Completed (42s)'), findsOneWidget);
  });

  testWidgets('execution clock ticks do not regenerate the group body', (
    tester,
  ) async {
    var merges = 0;
    await tester.pumpWidget(_renderGroup([_tool], onMerge: () => merges++));
    await tester.pump();
    await _openGroup(tester);
    final before = merges;
    for (var tick = 0; tick < 3; tick++) {
      await tester.pump(const Duration(seconds: 1));
      await tester.pump();
    }
    expect(merges, before);
    expect(find.text('Tool body'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('a live group opens on its last row before the fade begins', (
    tester,
  ) async {
    await tester.pumpWidget(
      _renderGroup(
        List.filled(10, _tool),
        body: const [
          SizedBox(height: 800),
          SizedBox(height: 180),
          SizedBox(height: 320),
          SizedBox(height: 28, child: Text('last tool')),
        ],
      ),
    );
    await tester.tap(find.textContaining('Executing'));
    await tester.pump();
    final viewport = find.byType(Scrollable);
    for (var frame = 0; frame < 3; frame++) {
      expect(find.text('last tool'), findsOneWidget);
      expect(
        tester.getBottomLeft(find.text('last tool')).dy,
        closeTo(tester.getBottomLeft(viewport).dy, 0.01),
      );
      await tester.pump(const Duration(milliseconds: 16));
    }
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('reopening a long live group mounts only the latest activity', (
    tester,
  ) async {
    final built = <int>{};

    /// Tracks real row construction independently of the merge descriptors.
    Widget activity(int count) => _renderGroup(
      [for (var i = 0; i < count; i++) i.isEven ? _tool : _think],
      body: List.generate(
        count,
        (index) => Builder(
          builder: (_) {
            built.add(index);
            return SizedBox(
              height: 30.0 + index % 3,
              child: Text('row $index'),
            );
          },
        ),
      ),
    );

    await tester.pumpWidget(activity(120));
    await tester.pump();
    await _openGroup(tester);
    await tester.pump(const Duration(milliseconds: 900));
    final position = tester
        .state<ScrollableState>(find.byType(Scrollable))
        .position;
    expect(position.extentAfter, 0);
    expect(built, contains(119));
    expect(built.length, lessThan(40));
    final last = tester.element(find.text('row 119'));
    expect(
      tester.getTopLeft(find.text('row 118')).dy,
      lessThan(tester.getTopLeft(find.text('row 119')).dy),
    );

    await tester.pumpWidget(activity(121));
    await tester.pump();
    expect(tester.element(find.text('row 119')), same(last));
    expect(position.extentAfter, 0);
    expect(find.text('row 120'), findsOneWidget);
    expect(built.length, lessThan(40));

    position.pointerScroll(-160);
    await tester.pump();
    final readingY = tester.getTopLeft(find.text('row 110')).dy;
    await tester.pumpWidget(activity(123));
    await tester.pump();
    expect(tester.getTopLeft(find.text('row 110')).dy, readingY);
    position.pointerScroll(10000);
    await tester.pump();
    await tester.pumpWidget(activity(124));
    await tester.pump();
    expect(position.extentAfter, 0);
    expect(find.text('row 123'), findsOneWidget);

    await tester.tap(find.textContaining('Executing'));
    await tester.pumpAndSettle();
    built.clear();
    await tester.tap(find.textContaining('Executing'));
    await tester.pumpAndSettle();
    expect(built, contains(123));
    expect(built.length, lessThan(40));
    await tester.pumpWidget(activity(3));
    await tester.pump();
    expect(find.text('row 0'), findsOneWidget);
    expect(tester.getSize(find.byType(Scrollable)).height, 93);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('batch replay and gradual growth keep only nearby rows mounted', (
    tester,
  ) async {
    final rows = <int, BuildContext>{};

    /// Counts elements still owned by the sliver, including its keep-alive bucket.
    Widget activity(int count) => _renderGroup(
      [for (var i = 0; i < count; i++) i.isEven ? _tool : _think],
      body: List.generate(
        count,
        (index) => Builder(
          builder: (context) {
            rows[index] = context;
            return SizedBox(height: 30, child: Text('item $index'));
          },
        ),
      ),
    );

    for (final counts in [
      [4, 120],
      [for (var count = 1; count <= 120; count++) count],
    ]) {
      rows.clear();
      for (final count in counts) {
        await tester.pumpWidget(activity(count));
        if (count == counts.first) await _openGroup(tester);
        await tester.pump();
      }
      await tester.pump(const Duration(milliseconds: 900));
      expect(find.text('item 119'), findsOneWidget);
      if (counts.length == 2) expect(rows.length, lessThan(40));
      expect(rows.values.where((row) => row.mounted).length, lessThan(40));
      await tester.pumpWidget(const SizedBox.shrink());
    }
  });

  testWidgets('completed activity opens at the beginning of the group', (
    tester,
  ) async {
    await tester.pumpWidget(
      _renderGroup(
        List.filled(120, _tool),
        live: false,
        body: List.generate(
          120,
          (index) => SizedBox(height: 30, child: Text('row $index')),
        ),
      ),
    );
    await tester.tap(find.textContaining('Completed'));
    await tester.pumpAndSettle();
    expect(find.text('row 0'), findsOneWidget);
    expect(find.text('row 119'), findsNothing);
  });

  Future<ScrollPosition> pumpScrollableGroup(WidgetTester tester) async {
    await tester.pumpWidget(
      _renderGroup([_tool], body: const [SizedBox(height: 1600)]),
    );
    await tester.pump();
    await _openGroup(tester);
    final position = tester
        .state<ScrollableState>(find.byType(Scrollable))
        .position;
    expect(position.extentAfter, 0);
    return position;
  }

  Future<void> appendOutput(WidgetTester tester) async {
    await tester.pumpWidget(
      _renderGroup([_tool], body: const [SizedBox(height: 1800)]),
    );
    await tester.pump();
  }

  for (final trackpad in [false, true]) {
    for (final chainedInner in [true, false]) {
      testWidgets(
        'three live layers hand off ${trackpad ? "pan" : "wheel"} from ${chainedInner ? "chained" : "ordinary"} content to chat',
        (tester) async {
          final outer = ScrollController();
          final inner = chainedInner
              ? ChainedScrollController()
              : ScrollController();
          addTearDown(outer.dispose);
          addTearDown(inner.dispose);
          await tester.pumpWidget(
            _renderGroup(
              [_tool],
              platform: TargetPlatform.macOS,
              body: [
                const SizedBox(height: 800),
                SizedBox(
                  height: 160,
                  child: SingleChildScrollView(
                    key: const ValueKey('deep-body'),
                    controller: inner,
                    physics: const ClampingScrollPhysics(),
                    child: const SizedBox(height: 800),
                  ),
                ),
              ],
              wrap: (child) => ChainedScrollScope(
                child: SizedBox(
                  height: 500,
                  child: CustomScrollView(
                    controller: outer,
                    physics: const ClampingScrollPhysics(),
                    slivers: [
                      SliverToBoxAdapter(child: child),
                      const SliverToBoxAdapter(child: SizedBox(height: 1000)),
                    ],
                  ),
                ),
              ),
            ),
          );
          await tester.pump();
          await _openGroup(tester);
          final middle = tester
              .state<ScrollableState>(find.byType(Scrollable).at(1))
              .position;
          middle.jumpTo(middle.maxScrollExtent - 14);
          middle.pointerScroll(-1);
          inner.jumpTo(inner.position.maxScrollExtent - 10);
          await tester.pump();
          final point = tester.getCenter(
            find.byKey(const ValueKey('deep-body')),
          );
          if (trackpad) {
            final gesture = await tester.createGesture(
              kind: PointerDeviceKind.trackpad,
            );
            await gesture.panZoomStart(point);
            await gesture.panZoomUpdate(point, pan: const Offset(0, -20));
            await gesture.panZoomUpdate(point, pan: const Offset(0, -100));
            await tester.pump();
            expect(outer.offset, greaterThan(0));
            final before = outer.offset;
            await gesture.panZoomUpdate(point, pan: const Offset(0, -130));
            await tester.pump();
            expect(outer.offset, closeTo(before + 30, 0.01));
            await gesture.panZoomEnd();
          } else {
            await tester.sendEventToBinding(
              PointerScrollEvent(
                position: point,
                scrollDelta: const Offset(0, 100),
              ),
            );
            await tester.pump();
            expect(outer.offset, 75);
          }
          expect(inner.offset, inner.position.maxScrollExtent);
          expect(middle.pixels, middle.maxScrollExtent);
          await tester.pumpWidget(const SizedBox.shrink());
        },
      );
    }
  }

  testWidgets('wheel scrolling up pauses live group following until bottom', (
    tester,
  ) async {
    final position = await pumpScrollableGroup(tester);
    final bottom = position.pixels;
    final center = tester.getCenter(find.byType(Scrollable));
    await tester.sendEventToBinding(
      PointerScrollEvent(position: center, scrollDelta: const Offset(0, -20)),
    );
    await tester.pump();
    expect(position.pixels, closeTo(bottom - 20, 0.1));

    await appendOutput(tester);
    expect(position.pixels, closeTo(bottom - 20, 0.1));
    await tester.pump(const Duration(seconds: 1));
    expect(position.pixels, closeTo(bottom - 20, 0.1));

    await tester.sendEventToBinding(
      PointerScrollEvent(position: center, scrollDelta: const Offset(0, 10000)),
    );
    await tester.pump();
    expect(position.extentAfter, 0);
    await tester.pumpWidget(
      _renderGroup([_tool], body: const [SizedBox(height: 2000)]),
    );
    await tester.pump();
    expect(position.extentAfter, 0);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('a slow upward drag yields to the user before leaving bottom', (
    tester,
  ) async {
    final position = await pumpScrollableGroup(tester);
    final bottom = position.pixels;
    final gesture = await tester.startGesture(
      tester.getCenter(find.byType(Scrollable)),
    );
    await gesture.moveBy(const Offset(0, 30));
    await tester.pump();
    await gesture.moveBy(const Offset(0, 10));
    await tester.pump();
    expect(position.pixels, lessThan(bottom));
    expect(position.extentAfter, lessThan(80));
    final readingOffset = position.pixels;

    await appendOutput(tester);
    expect(position.pixels, closeTo(readingOffset, 0.1));
    await gesture.up();
    await tester.pump(const Duration(seconds: 1));
    expect(position.pixels, lessThan(bottom));
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('an untouched live group keeps following appended output', (
    tester,
  ) async {
    final position = await pumpScrollableGroup(tester);
    final bottom = position.pixels;
    await appendOutput(tester);
    expect(position.pixels, greaterThan(bottom));
    expect(position.extentAfter, 0);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  for (final kind in [PointerDeviceKind.touch, PointerDeviceKind.trackpad]) {
    testWidgets('a $kind contact holds off group jumps before dragging', (
      tester,
    ) async {
      final position = await pumpScrollableGroup(tester);
      final bottom = position.pixels;
      final gesture = await tester.startGesture(
        tester.getCenter(find.byType(Scrollable)),
        kind: kind,
      );
      await appendOutput(tester);
      expect(position.pixels, bottom);
      await tester.pump(const Duration(seconds: 1));
      expect(position.pixels, bottom);

      // A stationary contact only pauses following for the gesture lifetime.
      await gesture.up();
      await tester.pump();
      expect(position.extentAfter, 0);
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }

  testWidgets('nested content scrolling does not change group follow intent', (
    tester,
  ) async {
    final innerScroll = ScrollController(initialScrollOffset: 100);
    addTearDown(innerScroll.dispose);
    Widget group(double height) => _renderGroup(
      [_tool],
      body: [
        SizedBox(
          height: height,
          child: Column(
            children: [
              const Spacer(),
              SizedBox(
                height: 300,
                child: ListView(
                  controller: innerScroll,
                  children: const [SizedBox(height: 1000)],
                ),
              ),
            ],
          ),
        ),
      ],
    );
    await tester.pumpWidget(group(1300));
    await tester.pump();
    await _openGroup(tester);
    await tester.pump(const Duration(seconds: 1));
    await tester.pump();
    final position = tester
        .state<ScrollableState>(find.byType(Scrollable).first)
        .position;
    final bottom = position.pixels;
    await tester.sendEventToBinding(
      PointerScrollEvent(
        position: tester.getCenter(find.byType(ListView).last),
        scrollDelta: const Offset(0, -20),
      ),
    );
    await tester.pump();
    expect(innerScroll.offset, 80);
    expect(position.pixels, bottom);

    await tester.pumpWidget(group(1500));
    await tester.pump();
    expect(position.pixels, greaterThan(bottom));
    expect(position.extentAfter, 0);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  for (final (description, trailing) in [
    ('no separator', <MarkdownNodeStable>[]),
    ('a line break', [_lineBreak]),
    ('whitespace', [_whitespace]),
    ('mixed separators', [_lineBreak, _whitespace]),
  ]) {
    testWidgets('keeps a live group folded with $description', (tester) async {
      await tester.pumpWidget(_renderGroup([_tool, ...trailing]));
      expect(find.textContaining('Executing'), findsOneWidget);
      expect(find.textContaining('Completed'), findsNothing);
      expect(find.byType(CircularProgressIndicator), findsNothing);
      expect(find.text('Tool body'), findsNothing);
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }

  testWidgets('appending separators does not complete an active group', (
    tester,
  ) async {
    await tester.pumpWidget(_renderGroup([_tool]));
    await tester.pumpWidget(_renderGroup([_tool, _lineBreak, _whitespace]));
    await tester.pump(const Duration(milliseconds: 250));
    expect(find.textContaining('Executing'), findsOneWidget);
    expect(find.text('Tool body'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('appending thinking keeps the same tool group active', (
    tester,
  ) async {
    await tester.pumpWidget(_renderGroup([_tool]));
    await tester.pumpWidget(_renderGroup([_tool, _lineBreak, _think, _tool]));
    await tester.pump(const Duration(milliseconds: 250));
    expect(find.textContaining('Executing'), findsOneWidget);
    expect(find.textContaining('1 thinking'), findsOneWidget);
    expect(find.textContaining('2 calls'), findsOneWidget);
    expect(find.textContaining('Completed'), findsNothing);
    expect(find.text('Tool body'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('keeps a group folded when its stream finishes', (tester) async {
    await tester.pumpWidget(_renderGroup([_tool, _lineBreak]));
    expect(find.text('Tool body'), findsNothing);
    await tester.pumpWidget(_renderGroup([_tool, _lineBreak], live: false));
    await tester.pump(const Duration(milliseconds: 250));
    expect(find.textContaining('Completed'), findsOneWidget);
    expect(find.text('Tool body'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  for (final (description, trailing) in [
    ('answer text', [_answer]),
    ('a later thinking and tool group after text', [_answer, _think, _tool]),
  ]) {
    testWidgets('keeps an earlier group folded when $description arrives', (
      tester,
    ) async {
      await tester.pumpWidget(_renderGroup([_tool]));
      await tester.pumpWidget(_renderGroup([_tool, _lineBreak, ...trailing]));
      await tester.pump(const Duration(milliseconds: 250));
      expect(find.textContaining('Completed'), findsOneWidget);
      expect(find.text('Tool body'), findsNothing);
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }

  testWidgets('preserves manual expansion after the stream finishes', (
    tester,
  ) async {
    await tester.pumpWidget(_renderGroup([_tool, _lineBreak], live: false));
    await tester.tap(find.textContaining('Completed'));
    await tester.pump(const Duration(milliseconds: 250));
    await tester.pumpWidget(_renderGroup([_tool, _lineBreak]));
    await tester.pumpWidget(_renderGroup([_tool, _lineBreak], live: false));
    await tester.pump(const Duration(milliseconds: 250));
    expect(find.textContaining('Completed'), findsOneWidget);
    expect(find.text('Tool body'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
