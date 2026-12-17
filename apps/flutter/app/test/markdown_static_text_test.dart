import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/common/interactions/MessagePressShield.dart';
import 'package:operit2/ui/common/markdown/MarkdownNodeGrouper.dart';
import 'package:operit2/ui/common/markdown/MarkdownTextReveal.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';

/// Verifies completed text skips reveal work while preserving text interaction.
void main() {
  testWidgets('completed paragraphs mount without reveal layout callbacks', (
    tester,
  ) async {
    final text = List.generate(
      128,
      (index) => 'Paragraph $index: 中文 👨‍👩‍👧‍👦 e\u0301',
    ).join('\n\n');
    await tester.pumpWidget(_host(_node(text)));

    expect(find.byType(MarkdownTextReveal), findsNothing);
    expect(find.byType(LayoutBuilder), findsNothing);
    expect(find.byType(RichText), findsNWidgets(128));
    expect(tester.binding.transientCallbackCount, 0);
    expect(tester.takeException(), isNull);
  });

  testWidgets('only the unfinished paragraph keeps the reveal animation', (
    tester,
  ) async {
    final prefix = '中文 👩‍💻\n\n' * 120;
    await tester.pumpWidget(_host(_node('${prefix}e', streaming: true)));
    await tester.pumpAndSettle();
    await tester.pumpWidget(
      _host(_node('${prefix}e\u0301👩', streaming: true)),
    );
    await tester.pumpAndSettle();
    await tester.pumpWidget(
      _host(_node('${prefix}e\u0301👩‍💻!', streaming: true)),
    );
    await tester.pumpAndSettle();
    final reveal = tester.widget<MarkdownTextReveal>(
      find.byType(MarkdownTextReveal),
    );
    expect(reveal.text, 'e\u0301👩‍💻!');
    expect(reveal.animation.value - reveal.revealOffset, 3);
    expect(find.byType(RichText), findsNWidgets(121));
  });

  testWidgets('paragraph nodes keep their identities while the tail streams', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(_host(_node('First paragraph', streaming: true)));
    await tester.pumpAndSettle();
    final initial = tester.getSemantics(find.text('First paragraph')).id;
    await tester.pumpWidget(
      _host(_node('First paragraph\n\nLatest paragraph', streaming: true)),
    );
    await tester.pumpAndSettle();
    expect(find.semantics.byLabel('First paragraph'), findsOneWidget);
    expect(find.semantics.byLabel('Latest paragraph'), findsOneWidget);
    final first = tester.getSemantics(find.text('First paragraph'));
    expect(first.id, initial);
    final latest = tester.getSemantics(find.text('Latest paragraph'));
    expect(first.id, isNot(latest.id));
    await tester.pumpWidget(
      _host(
        _node('First paragraph\n\nLatest paragraph updated', streaming: true),
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.getSemantics(find.text('First paragraph')).id, first.id);
    expect(
      tester.getSemantics(find.text('Latest paragraph updated')).id,
      latest.id,
    );
    await tester.pumpWidget(
      _host(_node('First paragraph\n\nLatest paragraph updated')),
    );
    await tester.pumpAndSettle();
    expect(tester.getSemantics(find.text('First paragraph')).id, first.id);
    expect(tester.takeException(), isNull);
    semantics.dispose();
  });

  testWidgets(
    'completing live text keeps its layout and enables full selection',
    (tester) async {
      const text = 'First 👨‍👩‍👧‍👦 paragraph\n\nSecond e\u0301 paragraph';
      SelectedContent? selected;

      /// Observes selection through the same region across content updates.
      void onSelectionChanged(SelectedContent? value) => selected = value;

      await tester.pumpWidget(
        _host(
          _node(text, streaming: true),
          onSelectionChanged: onSelectionChanged,
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byType(MarkdownTextReveal), findsNWidgets(2));
      final size = tester.getSize(find.byType(CanvasMarkdownNodeRenderer));
      final positions = tester
          .widgetList<RichText>(find.byType(RichText))
          .where((text) => text.text.toPlainText().contains('paragraph'))
          .map((text) => tester.getTopLeft(find.byWidget(text)))
          .toList();

      await tester.pumpWidget(
        _host(_node(text), onSelectionChanged: onSelectionChanged),
      );
      await tester.pumpAndSettle();
      expect(find.byType(MarkdownTextReveal), findsNothing);
      expect(find.byType(LayoutBuilder), findsNothing);
      expect(tester.getSize(find.byType(CanvasMarkdownNodeRenderer)), size);
      final staticPositions = tester
          .widgetList<RichText>(find.byType(RichText))
          .map((text) => tester.getTopLeft(find.byWidget(text)))
          .toList();
      expect(staticPositions, positions);
      tester
          .state<SelectableRegionState>(find.byType(SelectableRegion))
          .selectAll();
      await tester.pump();
      expect(selected?.plainText, contains('First 👨‍👩‍👧‍👦 paragraph'));
      expect(selected?.plainText, contains('Second e\u0301 paragraph'));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('completed links retain their pointer shield and tap action', (
    tester,
  ) async {
    final shield = MessagePressShieldController();
    String? opened;
    const node = MarkdownNodeStable(
      type: MarkdownNodeType.plainText,
      content: '',
      isStreaming: false,
      children: [
        MarkdownNodeStable(
          type: MarkdownNodeType.link,
          content: 'Open link',
          linkUrl: 'https://example.org',
          isStreaming: false,
        ),
      ],
    );
    await tester.pumpWidget(
      _host(node, shield: shield, onLinkClick: (url) => opened = url),
    );
    expect(find.byType(MarkdownTextReveal), findsNothing);
    final paragraph = tester.renderObject<RenderParagraph>(
      find.byType(RichText),
    );
    final linkBox = paragraph
        .getBoxesForSelection(
          const TextSelection(baseOffset: 0, extentOffset: 4),
        )
        .first;
    final gesture = await tester.startGesture(
      tester.getTopLeft(find.byType(RichText)) + linkBox.toRect().center,
      pointer: 42,
    );
    expect(shield.isPointerShielded(42), isTrue);
    await gesture.up();
    expect(shield.isPointerShielded(42), isFalse);
    expect(opened, 'https://example.org');
    expect(tester.takeException(), isNull);
  });

  testWidgets('a static node can resume typing and roll back live content', (
    tester,
  ) async {
    await tester.pumpWidget(_host(_node('Existing 👨‍👩‍👧‍👦')));
    expect(find.byType(MarkdownTextReveal), findsNothing);
    await tester.pumpWidget(
      _host(_node('Existing 👨‍👩‍👧‍👦 extended', streaming: true)),
    );
    final reveal = tester.widget<MarkdownTextReveal>(
      find.byType(MarkdownTextReveal),
    );
    expect(reveal.animation.value, 'Existing 👨‍👩‍👧‍👦'.characters.length);
    await tester.pumpAndSettle();
    await tester.pumpWidget(_host(_node('Short', streaming: true)));
    expect(
      tester
          .widget<MarkdownTextReveal>(find.byType(MarkdownTextReveal))
          .animation
          .value,
      5,
    );
    await tester.pumpWidget(_host(_node('Short')));
    expect(find.byType(MarkdownTextReveal), findsNothing);
    expect(tester.binding.transientCallbackCount, 0);
    expect(tester.takeException(), isNull);
  });
}

/// Creates a stable text node whose stream activity can change in place.
MarkdownNodeStable _node(String text, {bool streaming = false}) =>
    MarkdownNodeStable(
      type: MarkdownNodeType.plainText,
      content: text,
      isStreaming: streaming,
    );

/// Mounts the production node renderer with optional selection and link shielding.
Widget _host(
  MarkdownNodeStable node, {
  MessagePressShieldController? shield,
  ValueChanged<SelectedContent?>? onSelectionChanged,
  ValueChanged<String>? onLinkClick,
}) {
  Widget renderer = CanvasMarkdownNodeRenderer(
    nodeKey: 'message-node',
    node: node,
    textColor: Colors.black,
    backgroundColor: Colors.white,
    isLastNode: true,
    onLinkClick: onLinkClick,
    splitMarkdownContent: (_) async => [],
  );
  if (shield != null) {
    renderer = MessagePressShield(controller: shield, child: renderer);
  }
  if (onSelectionChanged != null) {
    renderer = SelectionArea(
      onSelectionChanged: onSelectionChanged,
      child: renderer,
    );
  }
  return MaterialApp(
    home: Scaffold(
      body: SingleChildScrollView(child: SizedBox(width: 360, child: renderer)),
    ),
  );
}
