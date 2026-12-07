import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/chat/components/style/input/common/ChatPastedImageHandler.dart';

const _wordHtml = '''
<p>First fragment<a class=msocomanchor href="#_msocom_1">[AB1]</a><span
  style='mso-special-character:comment'>&nbsp;</span>.<br>Next line.</p>
<p>Second fragment<a class=msocomanchor href="#_msocom_2">[AB2]</a>.</p>
<div style='mso-element:comment-list'>
<div style='mso-element:comment'><![if !supportAnnotations]>
<div id='_com_1' class=msocomtxt><![endif]>
<span style='mso-comment-author:"A. B."'></span>
<p class=MsoCommentText><span class=MsoCommentReference>&nbsp;
<![if !supportAnnotations]><a href="#_msoanchor_1" class=msocomoff>[AB1]</a>
<![endif]></span>检查 <b>这段</b> &amp; 标点</p>
<p class=MsoCommentText>第二段</p>
<![if !supportAnnotations]></div><![endif]></div>
<div style='mso-element:comment'><div id='_com_2' class=msocomtxt>
<p><span class=MsoCommentReference><a class=msocomoff href="#_msoanchor_2">[AB2]</a>
</span>Another comment.</p></div></div></div>
''';

/// Covers both paste entry points and ordinary text on the same editor.
void main() {
  for (final useToolbar in [false, true]) {
    testWidgets(
      'pastes Word notes in the ${useToolbar ? 'toolbar' : 'keyboard'} path',
      (tester) async {
        final messenger = tester.binding.defaultBinaryMessenger;
        const runtime = MethodChannel('operit/runtime');
        var rich = true;
        messenger.setMockMethodCallHandler(runtime, (call) async {
          return switch (call.method) {
            'readClipboardHtml' when rich => _wordHtml,
            _ => null,
          };
        });
        messenger.setMockMethodCallHandler(SystemChannels.platform, (
          call,
        ) async {
          return switch (call.method) {
            'Clipboard.hasStrings' => {'value': true},
            'Clipboard.getData' => {'text': 'Plain text'},
            _ => null,
          };
        });

        final controller = TextEditingController(text: 'Before replace after');
        final focus = FocusNode();
        addTearDown(controller.dispose);
        addTearDown(focus.dispose);
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: ChatPastedImageHandler(
                focusNode: focus,
                enabled: true,
                onPasteImages: null,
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
        controller.selection = const TextSelection(
          baseOffset: 14,
          extentOffset: 7,
        );
        await tester.pump();

        if (useToolbar) {
          tester
              .state<EditableTextState>(find.byType(EditableText))
              .showToolbar();
          await tester.pumpAndSettle();
          await tester.tap(find.text('Paste'));
        } else {
          await _sendPaste(tester);
        }
        await tester.pumpAndSettle();
        const inserted =
            'First fragment[AB1].\nNext line.\nSecond fragment[AB2].'
            '\n\n- [AB1] 检查 这段 & 标点\n  第二段\n- [AB2] Another comment.';
        expect(controller.text, 'Before $inserted after');
        expect(
          controller.selection,
          TextSelection.collapsed(offset: 7 + inserted.length),
        );

        rich = false;
        controller.selection = TextSelection(
          baseOffset: 0,
          extentOffset: controller.text.length,
        );
        await _sendPaste(tester);
        await tester.pumpAndSettle();
        expect(controller.text, 'Plain text');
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
