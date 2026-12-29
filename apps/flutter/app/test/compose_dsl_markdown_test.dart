import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/common/markdown/MarkdownTextReveal.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgComposeDslWebView.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgUiLauncherScreen.dart';

import 'support/markdown_event_fixture.dart';
import 'support/semantic_markdown_fixture.dart';

/// Mounts a real Markdown instruction while preserving its position across updates.
Widget _surface(Map<String, Object?> props, MarkdownContentSplitter split) =>
    MaterialApp(
      home: Scaffold(
        body: buildComposeDslLayoutForTest(
          node: {
            'type': 'Markdown',
            'props': props,
            'children': [],
            'slots': {},
          },
          hostContext: ComposeDslWebViewHostContext(
            packageName: 'markdown',
            routeInstanceId: 'test',
            executionContextKey: 'test',
            dispatchAction: (_, [payload]) async => null,
            runtimeOptionsProvider: () => {},
          ),
          onTextInput: (_, _) async => null,
          splitMarkdownContent: split,
        ),
      ),
    );

/// Checks the rendered link and footnote controls and the live paragraph identity.
void main() {
  testWidgets('dialog policy updates cached links and footnotes', (
    tester,
  ) async {
    final source = semanticMarkdownFixtures.singleWhere(
      (item) => (item['source'] as String).startsWith('相邻[^a]'),
    )['source'];
    for (final enabled in [false, true]) {
      await tester.pumpWidget(
        _surface({
          'text': source,
          'fontSize': 12,
          if (!enabled) 'enableDialogs': false,
        }, splitSemanticMarkdownFixture),
      );
      await tester.pumpAndSettle();
      final paragraph = tester.widget<RichText>(
        find.byWidgetPredicate(
          (w) => w is RichText && w.text.toPlainText().contains('清晰'),
        ),
      );
      final index = paragraph.text.toPlainText().indexOf('清晰');
      final link =
          paragraph.text.getSpanForPosition(TextPosition(offset: index))
              as TextSpan;
      expect(link.style!.fontSize, closeTo(12, .01));
      expect(link.recognizer, enabled ? isNotNull : isNull);
      // Tap the inline reference, not its matching definition below the paragraph.
      await tester.tap(find.text('[a]').first);
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), enabled ? findsOneWidget : findsNothing);
    }
  });

  testWidgets(
    'tagged revisions continue the same reveal and isolate the preview',
    (tester) async {
      /// Sends the cumulative body as the plan plugin does.
      Future<void> render(String text, String? tag) async {
        await tester.pumpWidget(
          _surface({
            'text': text,
            'streamTagName': ?tag,
          }, splitMarkdownEventFixture),
        );
        await tester.pump();
      }

      final reveal = find.byType(MarkdownTextReveal);
      await render('plan', 'plantodo');
      final first = tester.element(reveal);
      await render('plan step', 'plantodo');
      expect(tester.element(reveal), same(first));
      expect(tester.widget<MarkdownTextReveal>(reveal).text, 'plan step');
      expect(tester.widget<MarkdownTextReveal>(reveal).animation.value, 4);
      await render('other', 'another');
      expect(tester.element(reveal), isNot(same(first)));
      await render('plan step', null);
      expect(reveal, findsNothing);
      expect(find.text('plan step', findRichText: true), findsOneWidget);
    },
  );
}
