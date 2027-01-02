import 'dart:async';
import 'dart:ui' show PointerDeviceKind, SemanticsAction, SemanticsRole;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/common/components/RetainedPage.dart';
import 'package:operit2/ui/common/markdown/EnhancedTableBlock.dart';
import 'package:operit2/ui/common/markdown/MarkdownLatexBlock.dart';
import 'package:operit2/ui/common/markdown/MarkdownRemoteImage.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

import 'support/semantic_markdown_fixture.dart';

/// Verifies table sizing with indivisible math and wrapping prose.
void main() {
  testWidgets('table renders image blocks as previewable thumbnails', (
    tester,
  ) async {
    const source = '![默认状态](device-space.png)';
    await _pumpTable(
      tester,
      '| 截图 |\n| --- |\n| $source |',
      settle: false,
      split: (text) async {
        if (text != source) return _splitCell(text);
        return [
          for (final event in [
            'markdownBlockStart',
            'markdownBlockChunk',
            'markdownBlockEnd',
          ])
            MarkdownStreamEvent(
              chatId: 'test',
              eventType: event,
              value: event == 'markdownBlockChunk' ? text : null,
              id: null,
              blockId: 1,
              inlineId: null,
              parentBlockId: null,
              nodeType: 'Image',
              headerLevel: null,
              xml: null,
            ),
        ];
      },
    );
    final image = tester.widget<MarkdownRemoteImage>(
      find.byType(MarkdownRemoteImage),
    );
    expect(image.url, 'device-space.png');
    expect(image.alt, '默认状态');
    expect(image.enablePreview, isTrue);
    expect(find.text(source, findRichText: true), findsNothing);
  });
  testWidgets('table exposes ordered cells and reveals accessibility focus', (
    tester,
  ) async {
    const headers = ['A', 'Before (previous version)', 'C', 'D', 'E', 'F', 'G'];
    const values = ['one', 'two', 'three', 'four', 'five', 'six', 'seven'];
    await _pumpTable(
      tester,
      "| ${headers.join(' | ')} |\n| ${values.join(' | ')} |",
    );
    final viewport = tester.getRect(
      find.descendant(
        of: find.byType(EnhancedTableBlock),
        matching: find.byType(SingleChildScrollView),
      ),
    );
    expect(
      tester.getRect(find.text('G', findRichText: true)).left,
      greaterThan(viewport.right),
    );
    for (final (index, label) in [...headers, ...values].indexed) {
      final text = find.text(label, findRichText: true);
      final cell = tester.getSemantics(text);
      expect(cell.label, label);
      expect(
        cell.role,
        index < headers.length
            ? SemanticsRole.columnHeader
            : SemanticsRole.cell,
      );
      expect(cell.flagsCollection.isHidden, isFalse);
      expect(cell.indexInParent, index % headers.length);
      cell.owner!.performAction(
        cell.id,
        SemanticsAction.didGainAccessibilityFocus,
      );
      await tester.pumpAndSettle();
      final bounds = tester.getRect(text);
      expect(bounds.left, lessThan(viewport.right));
      expect(bounds.right, greaterThan(viewport.left));
      final row = cell.parent!;
      final table = tester.getTopLeft(find.byType(Table));
      final rect = MatrixUtils.transformRect(cell.transform!, cell.rect)
          .shift(
            Offset(
              0,
              index < headers.length ? 0 : row.transform!.getTranslation().y,
            ),
          )
          .shift(table);
      expect(rect, rectMoreOrLessEquals(bounds));
    }
  });

  testWidgets('accessibility focus keeps visible table cells stationary', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    const headers = ['A', 'B', 'C', 'D', 'E', 'F', 'G'];
    await _pumpTable(
      tester,
      "| ${headers.join(' | ')} |\n| ${List.filled(7, '---').join(' | ')} |\n"
      "| ${List.generate(7, (index) => 'value $index').join(' | ')} |",
    );
    final scroll = tester
        .state<ScrollableState>(
          find.descendant(
            of: find.byType(EnhancedTableBlock),
            matching: find.byType(Scrollable),
          ),
        )
        .position;
    final outerScroll = tester
        .state<ScrollableState>(
          find.ancestor(
            of: find.byType(EnhancedTableBlock),
            matching: find.byType(Scrollable),
          ),
        )
        .position;
    final outerOffset = outerScroll.pixels;
    final viewport = tester.getRect(
      find.descendant(
        of: find.byType(EnhancedTableBlock),
        matching: find.byType(SingleChildScrollView),
      ),
    );

    Future<void> focus(String label) async {
      final node = tester.getSemantics(find.text(label, findRichText: true));
      node.owner!.performAction(
        node.id,
        SemanticsAction.didGainAccessibilityFocus,
      );
      await tester.pumpAndSettle();
    }

    // Touch exploration must not recenter a cell already under the finger.
    await focus('D');
    expect(scroll.pixels, 0);

    final clipped = tester.getRect(find.text('F', findRichText: true));
    scroll.jumpTo(clipped.center.dx - viewport.right);
    await tester.pumpAndSettle();
    final offset = scroll.pixels;
    final partial = tester.getRect(find.text('F', findRichText: true));
    expect(partial.left, lessThan(viewport.right));
    expect(partial.right, greaterThan(viewport.right));
    await focus('F');
    expect(scroll.pixels, offset);

    // Linear traversal can still reveal an offscreen cell at the near edge.
    await focus('G');
    expect(scroll.pixels, greaterThan(offset));
    expect(
      tester.getRect(find.text('G', findRichText: true)).right,
      closeTo(viewport.right, 0.01),
    );
    final revealed = scroll.pixels;
    await focus('G');
    expect(scroll.pixels, revealed);
    await focus('A');
    expect(scroll.pixels, lessThan(revealed));
    expect(
      tester.getRect(find.text('A', findRichText: true)).left,
      closeTo(viewport.left, 0.01),
    );
    expect(outerScroll.pixels, outerOffset);
    await tester.pumpWidget(const SizedBox.shrink());
    semantics.dispose();
  });

  testWidgets('shares cell parsing only within the current table and parser', (
    tester,
  ) async {
    final calls = <String>[];

    /// Counts requests made through the actual table splitter.
    Future<List<MarkdownStreamEvent>> parse(String source) {
      calls.add(source);
      return _splitCell(source);
    }

    const header = '| A | B |\n|---|---|\n';
    final table = header + '| a | b |\n' * 12;
    await _pumpTable(tester, table, split: parse);
    expect(calls, ['A', 'B', 'a', 'b']);
    expect(find.text('a'), findsNWidgets(12));
    await _pumpTable(tester, '$table| a | c |', split: parse);
    expect(calls, ['A', 'B', 'a', 'b', 'c']);
    await _pumpTable(tester, table, split: (text) => parse('new $text'));
    expect(find.text('new a'), findsNWidgets(12));
    expect(calls.length, 9);
  });

  testWidgets(
    'mouse dragging the bottom scrollbar moves the table and keeps copy fixed',
    (tester) async {
      tester.view.padding = const FakeViewPadding(bottom: 34);
      addTearDown(tester.view.resetPadding);
      final headers = List.generate(8, (index) => 'Column ${index + 1}');
      final source =
          '| ${headers.join(' | ')} |\n'
          '| ${List.filled(8, '---').join(' | ')} |\n'
          '| ${List.filled(8, 'value').join(' | ')} |';
      await _pumpTable(tester, source);
      final scrollbar = find.descendant(
        of: find.byType(EnhancedTableBlock),
        matching: find.byType(Scrollbar),
      );
      expect(scrollbar, findsOneWidget);
      final scrollable = tester.state<ScrollableState>(
        find.descendant(of: scrollbar, matching: find.byType(Scrollable)),
      );
      expect(scrollable.position.maxScrollExtent, greaterThan(0));
      final copyButton = find.ancestor(
        of: find.byIcon(Icons.content_copy_rounded),
        matching: find.byType(IconButton),
      );
      final copyRect = tester.getRect(copyButton);
      final viewport = tester.getRect(scrollbar);
      final tableRect = tester.getRect(find.byType(Table));
      final blockRect = tester.getRect(find.byType(EnhancedTableBlock));
      final headerRect = tester.getRect(find.text(headers.first));
      expect(copyRect.top, greaterThan(viewport.top));
      expect(copyRect.center.dy, closeTo(headerRect.center.dy, 4));
      expect(copyRect.right, lessThan(viewport.right));
      expect(viewport.right, closeTo(blockRect.right - tableBorderWidth, 0.01));
      expect(viewport.bottom - 8, greaterThanOrEqualTo(tableRect.bottom));
      final gesture = await tester.startGesture(
        Offset(viewport.left + 30, viewport.bottom - 4),
        kind: PointerDeviceKind.mouse,
      );
      await gesture.moveBy(const Offset(120, 0));
      await gesture.up();
      await tester.pumpAndSettle();
      expect(scrollable.position.pixels, greaterThan(0));
      expect(tester.getRect(copyButton), copyRect);

      final offset = scrollable.position.pixels;
      await _pumpTable(tester, source.replaceAll('value', 'updated'));
      expect(scrollable.position.pixels, closeTo(offset, 0.01));
      scrollable.position.jumpTo(scrollable.position.maxScrollExtent);
      await tester.pumpAndSettle();
      expect(
        tester.getRect(find.text(headers.last)).right,
        lessThan(copyRect.left),
      );
      expect(tester.takeException(), isNull);
    },
    variant: TargetPlatformVariant.desktop(),
  );

  testWidgets('copy preserves the complete current Markdown table', (
    tester,
  ) async {
    String? clipboard;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          clipboard = (call.arguments as Map)['text'] as String;
        }
        return null;
      },
    );
    addTearDown(() {
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        SystemChannels.platform,
        null,
      );
    });
    const source = '| 名称 | 数量 |\n| :--- | ---: |\n| **苹果** | 2 |';
    await _pumpTable(tester, source);
    await tester.tap(find.byIcon(Icons.content_copy_rounded));
    await tester.pump();
    expect(clipboard, source);
    expect(find.byIcon(Icons.check), findsOneWidget);
    await tester.pump(const Duration(milliseconds: 1500));
    expect(find.byIcon(Icons.content_copy_rounded), findsOneWidget);

    const updated = '$source\n| 香蕉 | 3 |';
    await _pumpTable(tester, updated);
    await tester.tap(find.byIcon(Icons.content_copy_rounded));
    await tester.pump();
    expect(clipboard, updated);
    expect(find.byIcon(Icons.check), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pump(const Duration(milliseconds: 1500));
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'table parsing and shape changes survive page sleep and wake',
    (tester) async {
      final semantics = tester.ensureSemantics();
      final ready = Completer<void>();
      Future<List<MarkdownStreamEvent>> split(String source) async {
        await ready.future;
        return _splitCell(source);
      }

      await _pumpTable(tester, '| A | B |', retained: true, split: split);
      await _pumpTable(
        tester,
        '| A | B |',
        retained: true,
        active: false,
        split: split,
      );
      ready.complete();
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      for (var cycle = 0; cycle < 3; cycle++) {
        await _pumpTable(
          tester,
          '| A | B | C |\n|---|---|---|\n| one | two | three |',
          retained: true,
        );
        expect(find.text('three', findRichText: true), findsOneWidget);
        expect(tester.takeException(), isNull);
        await _pumpTable(tester, '| A |', retained: true, active: false);
        expect(tester.takeException(), isNull);
      }
      await tester.pumpWidget(const SizedBox.shrink());
      expect(tester.takeException(), isNull);
      semantics.dispose();
    },
    variant: TargetPlatformVariant.desktop(),
  );

  for (final retained in [false, true]) {
    testWidgets(
      'streaming table changes shape with retained=$retained',
      (tester) async {
        const sources = [
          '| A |',
          '| A | B |',
          '| A | B |\n|---|---|\n| one | two |',
          '| A | B |\n|---|---|\n| ${r'$\frac{x_i^2+y_i^2}{1+z_i^2}$'} | a longer table value that changes column widths |',
          '| A | B |\n|---|---|\n| short | ${r'$x$'} |',
          '| A | B | C |\n|---|---|---|\n| one | two | three |',
          '| A | B |\n|---|---|\n| one | two |',
          '| A |\n|---|\n| one |',
          '| A |',
        ];
        for (final source in sources) {
          await _pumpTable(tester, source, retained: retained);
          expect(tester.takeException(), isNull);
          expect(find.text('A', findRichText: true), findsOneWidget);
        }
      },
      variant: TargetPlatformVariant.all(),
    );
  }

  testWidgets('does not reuse empty cell results for incoming table content', (
    tester,
  ) async {
    await _pumpTable(tester, '| | | |\n|---|---|---|\n| | | |');
    final ready = Completer<void>();
    await _pumpTable(
      tester,
      '| 项目 | 计算 | 金额 |\n|---|---|---|\n| 官网 | 5 × 2000 | 10000 |',
      split: (source) async {
        await ready.future;
        return _splitCell(source);
      },
    );
    expect(find.text('项目', findRichText: true), findsOneWidget);
    expect(find.text('官网', findRichText: true), findsOneWidget);
    ready.complete();
    await tester.pumpAndSettle();
    expect(find.text('项目', findRichText: true), findsOneWidget);
    expect(find.text('10000', findRichText: true), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('keeps table cell text after real Core events resolve', (
    tester,
  ) async {
    await _pumpTable(
      tester,
      '| 名称 | 数量 |\n| --- | ---: |\n| 苹果 | **2** |',
      split: splitSemanticMarkdownFixture,
    );
    for (final text in ['名称', '数量', '苹果', '2']) {
      expect(find.text(text, findRichText: true), findsOneWidget);
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('late cell parsing cannot replace a newer source', (
    tester,
  ) async {
    final previous = Completer<List<MarkdownStreamEvent>>();
    final current = Completer<List<MarkdownStreamEvent>>();
    await _pumpTable(tester, '| 旧标题 |\n|---|', split: (_) => previous.future);
    await _pumpTable(tester, '| 新标题 |\n|---|', split: (_) => current.future);
    expect(find.text('新标题', findRichText: true), findsOneWidget);
    expect(find.text('旧标题', findRichText: true), findsNothing);
    previous.complete(await _splitCell('旧标题'));
    await tester.pumpAndSettle();
    expect(find.text('新标题', findRichText: true), findsOneWidget);
    current.complete(await _splitCell('新标题'));
    await tester.pumpAndSettle();
    expect(find.text('新标题', findRichText: true), findsOneWidget);
    expect(find.text('旧标题', findRichText: true), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('breakable formulas wrap inside their cells', (tester) async {
    final formula = List.filled(24, r'\frac{x_i^2+y_i^2}{1+z_i^2}').join('+');
    await _pumpTable(
      tester,
      '| 公式 | 指数 |\n| --- | --- |\n| \$$formula\$ | ★★★★★ |',
    );
    final math = find.byType(MarkdownInlineLatex);
    final box = tester.renderObject<RenderBox>(math);
    expect(
      box.getMaxIntrinsicWidth(double.infinity),
      greaterThan(tableMaxColumnWidth),
    );
    expect(box.size.width, lessThanOrEqualTo(tableMaxColumnWidth));
    expect(
      tester.getRect(math).right,
      lessThanOrEqualTo(
        tester.getRect(find.text('★★★★★', findRichText: true)).left,
      ),
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('indivisible formulas fit their columns and remain scrollable', (
    tester,
  ) async {
    final formula = List.filled(24, r'\frac{x_i^2+y_i^2}{1+z_i^2}').join();
    await _pumpTable(
      tester,
      '| 公式 | 指数 |\n| --- | --- |\n| \$$formula\$ | ★★★★★ |',
    );

    // One inline formula can contain several independently breakable Math runs.
    final math = find.byType(MarkdownInlineLatex);
    final mathBox = tester.renderObject<RenderBox>(math);
    final naturalWidth = mathBox.getMaxIntrinsicWidth(double.infinity);
    expect(naturalWidth, greaterThan(tableMaxColumnWidth));
    expect(mathBox.size.width, greaterThanOrEqualTo(naturalWidth - 0.01));
    expect(
      tester.getRect(math).right,
      lessThanOrEqualTo(
        tester.getRect(find.text('★★★★★', findRichText: true)).left,
      ),
    );

    final scrollable = tester.state<ScrollableState>(
      find.descendant(
        of: find.byType(EnhancedTableBlock),
        matching: find.byType(Scrollable),
      ),
    );
    expect(scrollable.position.maxScrollExtent, greaterThan(0));
    scrollable.position.jumpTo(scrollable.position.maxScrollExtent);
    await tester.pump();
    final viewport = tester.getRect(
      find.descendant(
        of: find.byType(EnhancedTableBlock),
        matching: find.byType(SingleChildScrollView),
      ),
    );
    final finalCell = tester.getRect(find.text('★★★★★', findRichText: true));
    expect(finalCell.left, greaterThanOrEqualTo(viewport.left));
    expect(finalCell.right, lessThanOrEqualTo(viewport.right));
    expect(tester.takeException(), isNull);
  });

  testWidgets('ordinary table text wraps at the preferred maximum width', (
    tester,
  ) async {
    final prose = List.filled(80, 'wrapping text').join(' ');
    await _pumpTable(tester, '| 标题 |\n| --- |\n| $prose |');

    expect(tester.getSize(find.byType(Table)).width, tableMaxColumnWidth);
    expect(
      tester.getSize(find.text(prose, findRichText: true)).height,
      greaterThan(40),
    );
    expect(tester.takeException(), isNull);
  });
}

/// Presents a narrow table using semantic cell events without a Core runtime.
Future<void> _pumpTable(
  WidgetTester tester,
  String table, {
  Future<List<MarkdownStreamEvent>> Function(String)? split,
  bool settle = true,
  bool retained = false,
  bool active = true,
}) async {
  final tableBlock = EnhancedTableBlock(
    tableText: table,
    textColor: Colors.black,
    splitMarkdownContent: split ?? _splitCell,
  );
  await tester.pumpWidget(
    OperitTheme(
      initialThemePreferenceSnapshot:
          UserPreferencesManager.defaultThemePreferenceSnapshot,
      initialThemeIsReady: false,
      unconfiguredChildEnabled: true,
      hostInteractionHostsEnabled: false,
      child: Scaffold(
        body: Align(
          alignment: Alignment.topLeft,
          child: SizedBox(
            width: 400,
            child: retained
                ? RetainedPage(
                    active: active,
                    child: SingleChildScrollView(child: tableBlock),
                  )
                : SingleChildScrollView(child: tableBlock),
          ),
        ),
      ),
    ),
  );
  if (settle) {
    await tester.pumpAndSettle();
  } else {
    // Render the parsed cell without waiting for the runtime file service.
    await tester.pump();
  }
}

/// Supplies the semantic events for one plain-text or inline-math cell.
Future<List<MarkdownStreamEvent>> _splitCell(String source) async {
  final type = source.startsWith(r'$') ? 'InlineLatex' : null;
  return [
    for (final event in [
      'markdownBlockStart',
      'markdownInlineStart',
      'markdownInlineChunk',
      'markdownBlockEnd',
      'completed',
    ])
      MarkdownStreamEvent(
        chatId: 'test',
        eventType: event,
        value: event == 'markdownInlineChunk' ? source : null,
        id: null,
        blockId: 1,
        inlineId: 1,
        parentBlockId: null,
        nodeType: event == 'markdownBlockStart' ? null : type,
        headerLevel: null,
        xml: null,
      ),
  ];
}
