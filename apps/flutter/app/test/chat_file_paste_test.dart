import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/chat/components/style/input/common/ChatPastedImageHandler.dart';

/// Covers clipboard file attachment through the keyboard paste action.
void main() {
  testWidgets(
    'attaches copied files instead of pasting text',
    (tester) async {
      final messenger = tester.binding.defaultBinaryMessenger;
      const runtime = MethodChannel('operit/runtime');
      var files = <String>['/tmp/report.pdf', '/tmp/data.csv'];
      var imageReads = 0;
      messenger.setMockMethodCallHandler(runtime, (call) async {
        return switch (call.method) {
          'readClipboardFiles' => files,
          'readClipboardImages' => () {
            imageReads += 1;
            return <Object?>[];
          }(),
          _ => null,
        };
      });
      messenger.setMockMethodCallHandler(SystemChannels.platform, (call) async {
        return switch (call.method) {
          'Clipboard.hasStrings' => {'value': true},
          'Clipboard.getData' => {'text': 'Plain text'},
          _ => null,
        };
      });

      final controller = TextEditingController();
      final focus = FocusNode();
      addTearDown(controller.dispose);
      addTearDown(focus.dispose);
      final pasted = <List<String>>[];
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: ChatPastedImageHandler(
              focusNode: focus,
              enabled: true,
              onPasteImages: (_) {},
              onPasteFiles: pasted.add,
              child: TextField(
                focusNode: focus,
                controller: controller,
                maxLines: null,
                contextMenuBuilder: ChatPastedImageHandler.buildContextMenu,
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.byType(TextField));
      await tester.pump();

      await _sendPaste(tester);
      await tester.pumpAndSettle();
      expect(pasted, [
        ['/tmp/report.pdf', '/tmp/data.csv'],
      ]);
      expect(controller.text, isEmpty);
      expect(imageReads, 0);

      files = <String>[];
      await _sendPaste(tester);
      await tester.pumpAndSettle();
      expect(pasted.length, 1);
      expect(controller.text, 'Plain text');
      expect(imageReads, 1);
    },
    variant: const TargetPlatformVariant({TargetPlatform.windows}),
  );
}

/// Sends the standard Windows paste shortcut through Flutter's action system.
Future<void> _sendPaste(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
}
