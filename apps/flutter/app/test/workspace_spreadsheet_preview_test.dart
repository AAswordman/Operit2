import 'dart:convert';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/chat/components/workspace/file_preview/WorkspaceDocumentPreviewParsers.dart';
import 'package:operit2/ui/features/chat/components/workspace/file_preview/WorkspaceSpreadsheetPreview.dart';

/// Wait for a decode or query isolate outside the fake clock.
Future<void> _finish(WidgetTester tester) async {
  for (var i = 0; i < 100; i++) {
    if (find.byType(CircularProgressIndicator).evaluate().isEmpty &&
        find.byType(LinearProgressIndicator).evaluate().isEmpty) {
      break;
    }
    await tester.runAsync(
      () => Future<void>.delayed(const Duration(milliseconds: 20)),
    );
    await tester.pump();
  }
  await tester.pumpAndSettle(
    const Duration(milliseconds: 100),
    EnginePhase.sendSemanticsUpdate,
    const Duration(seconds: 3),
  );
}

/// Check field boundaries, lazy rendering, selection and header actions.
void main() {
  test('quoted newlines and escaped quotes stay in their cells', () {
    expect(
      workspaceSpreadsheetPreviewRows(
        utf8.encode('a,b,c\r\n"a,b","two\n""lines""",\r\n'),
        'x.csv',
      ),
      [
        ['a', 'b', 'c'],
        ['a,b', 'two\n"lines"', ''],
      ],
    );
  });

  testWidgets('window both axes and query all rows', (tester) async {
    final data = StringBuffer(
      'name,seconds,${List.generate(48, (i) => 'field$i').join(',')}\n',
    );
    for (int i = 10000; i > 0; i--) {
      data.writeln('item$i,$i,${'x,' * 47}tail$i');
    }
    String? copied;
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      SystemChannels.platform,
      (call) async {
        if (call.method == 'Clipboard.setData') {
          copied = call.arguments['text'] as String;
        }
        return null;
      },
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: WorkspaceSpreadsheetPreview(
            bytes: utf8.encode(data.toString()),
            fileName: 'x.csv',
          ),
        ),
      ),
    );
    await _finish(tester);
    expect(
      find.byType(Text, skipOffstage: false).evaluate().length,
      lessThan(300),
    );
    expect(find.text('item10000'), findsOneWidget);
    expect(find.text('tail10000', skipOffstage: false), findsNothing);
    final mouse = await tester.startGesture(
      tester.getCenter(find.text('item10000')),
      kind: PointerDeviceKind.mouse,
    );
    await mouse.moveTo(tester.getCenter(find.text('9999').first));
    await mouse.up();
    await tester.pump();
    await tester.tap(find.byIcon(Icons.copy));
    expect(copied, 'item10000\t10000\nitem9999\t9999');
    await tester.tap(find.byIcon(Icons.unfold_more).at(1));
    await tester.pump();
    await _finish(tester);
    expect(find.text('item2'), findsOneWidget);
    await tester.tap(find.byIcon(Icons.filter_alt_outlined).first);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'item9999');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pump();
    await _finish(tester);
    await tester.tap(find.text('A  name'));
    await tester.pump();
    await tester.tap(find.byIcon(Icons.copy));
    expect(copied, 'name\nitem9999');
  });
}
