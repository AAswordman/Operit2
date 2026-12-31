import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/chat/components/style/input/common/ChatPastedImageHandler.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';

/// Covers keyboard and toolbar clipboard attachment actions.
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

      files = <String>['/tmp/copied.png'];
      controller.clear();
      tester.state<EditableTextState>(find.byType(EditableText)).showToolbar();
      await tester.pumpAndSettle();
      await tester.tap(find.text('Paste'));
      await tester.pumpAndSettle();
      expect(pasted.last, ['/tmp/copied.png']);
      expect(pasted.length, 2);
      expect(controller.text, isEmpty);
      expect(imageReads, 1); // A copied file wins over image and text reads.

      files = <String>[];
      tester.state<EditableTextState>(find.byType(EditableText)).showToolbar();
      await tester.pumpAndSettle();
      await tester.tap(find.text('Paste'));
      await tester.pumpAndSettle();
      expect(pasted.length, 2);
      expect(controller.text, 'Plain text');
      expect(imageReads, 2);
    },
    variant: const TargetPlatformVariant({TargetPlatform.windows}),
  );

  for (final withFiles in [true, false]) {
    testWidgets(
      'toolbar pastes image-only clipboard with file handler: $withFiles',
      (tester) async {
        final messenger = tester.binding.defaultBinaryMessenger;
        const runtime = MethodChannel('operit/runtime');
        final png = base64Decode(
          'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMCAO+a6d0AAAAASUVORK5CYII=',
        );
        var imageReads = 0;
        messenger.setMockMethodCallHandler(runtime, (call) async {
          switch (call.method) {
            case 'readClipboardFiles':
              return <String>[];
            case 'readClipboardImages':
              imageReads++;
              return [
                {'mimeType': 'image/png', 'bytes': png},
              ];
            default:
              return null;
          }
        });
        messenger.setMockMethodCallHandler(SystemChannels.platform, (
          call,
        ) async {
          return switch (call.method) {
            'Clipboard.hasStrings' => {'value': false},
            'Clipboard.getData' => null,
            _ => null,
          };
        });
        final focus = FocusNode();
        final controller = TextEditingController();
        addTearDown(focus.dispose);
        addTearDown(controller.dispose);
        final pasted = <PastedImageAttachmentPayload>[];
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: ChatPastedImageHandler(
                focusNode: focus,
                enabled: true,
                onPasteImages: pasted.addAll,
                onPasteFiles: withFiles ? (_) {} : null,
                child: TextField(
                  focusNode: focus,
                  controller: controller,
                  contextMenuBuilder: ChatPastedImageHandler.buildContextMenu,
                ),
              ),
            ),
          ),
        );
        await tester.tap(find.byType(TextField));
        await tester.pump();
        tester
            .state<EditableTextState>(find.byType(EditableText))
            .showToolbar();
        await tester.pumpAndSettle();
        expect(find.text('Paste'), findsOneWidget);
        await tester.tap(find.text('Paste'));
        await tester.pumpAndSettle();
        expect(imageReads, 1);
        expect(pasted, hasLength(1));
        expect(pasted.single.mimeType, 'image/png');
        expect(base64Decode(pasted.single.base64Content), png);
        expect(controller.text, isEmpty);
      },
      variant: const TargetPlatformVariant({TargetPlatform.windows}),
    );
  }
}

/// Sends the standard Windows paste shortcut through Flutter's action system.
Future<void> _sendPaste(WidgetTester tester) async {
  await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
  await tester.sendKeyEvent(LogicalKeyboardKey.keyV);
  await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
}
