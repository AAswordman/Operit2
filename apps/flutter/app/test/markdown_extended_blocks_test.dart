import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/common/markdown/EnhancedCodeBlock.dart';
import 'package:operit2/ui/common/markdown/MarkdownNodeGrouper.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';

Widget surface(MarkdownNodeStable node) => OperitTheme(
  initialThemePreferenceSnapshot:
      UserPreferencesManager.defaultThemePreferenceSnapshot,
  initialThemeIsReady: false,
  unconfiguredChildEnabled: true,
  hostInteractionHostsEnabled: false,
  child: MaterialApp(
    home: Scaffold(
      body: CanvasMarkdownNodeRenderer(
        nodeKey: 'test',
        node: node,
        textColor: Colors.black,
        backgroundColor: Colors.white,
        isLastNode: true,
        splitMarkdownContent: (_) async => [],
      ),
    ),
  ),
);

void main() {
  testWidgets('task markers preserve nested formatting and ordered labels', (
    tester,
  ) async {
    await tester.pumpWidget(
      surface(
        const MarkdownNodeStable(
          type: MarkdownNodeType.orderedList,
          sourcePrefix: '2) ',
          isStreaming: false,
          content: '',
          children: [
            MarkdownNodeStable(
              type: MarkdownNodeType.plainText,
              content: '[X] ',
              isStreaming: false,
            ),
            MarkdownNodeStable(
              type: MarkdownNodeType.bold,
              content: 'done',
              isStreaming: false,
            ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byIcon(Icons.check_box_outlined), findsOneWidget);
    expect(find.text('2)'), findsOneWidget);
    expect(find.text('done', findRichText: true), findsOneWidget);
    await tester.pumpWidget(
      surface(
        const MarkdownNodeStable(
          type: MarkdownNodeType.unorderedList,
          sourcePrefix: '- ',
          isStreaming: false,
          content: '[ ] todo',
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byIcon(Icons.check_box_outline_blank), findsOneWidget);
    expect(find.text('todo', findRichText: true), findsOneWidget);
  });

  testWidgets('tilde fence preserves inner backticks and shorter fences', (
    tester,
  ) async {
    await tester.pumpWidget(
      surface(
        const MarkdownNodeStable(
          type: MarkdownNodeType.codeBlock,
          isStreaming: false,
          content: '~~~~md\n```\n~~~\n~~~~~\n',
        ),
      ),
    );
    final code = tester.widget<EnhancedCodeBlock>(
      find.byType(EnhancedCodeBlock),
    );
    expect(code.code, '```\n~~~');
    expect(code.language, 'md');
  });
}
