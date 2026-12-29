import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/MessageEditorDialog.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';
import 'package:operit2/ui/features/moss/MossConversation.dart';
import 'package:operit2/ui/features/moss/MossResultCards.dart';

/// Verifies editable chat text preserves every semantic assistant part.
void main() {
  test('Moss displays each output once and preserves the source message', () {
    const path = '/operitapp/outputs/travel/japan-trip-plan.md';
    const body =
        '文档保存在：`$path`\n[查看]($path)\n`/operitapp/outputs/travel/预算 比较.html`';
    final message = _message(
      sender: 'ai',
      parts: const [
        MessagePart(
          partId: 'a',
          sequence: 0,
          kind: MessagePartKind.markdown,
          content: body,
          toolCallId: null,
          toolName: null,
          attributes: {'file_node_id': 'desktop'},
        ),
      ],
    );
    expect(mossOutputPaths(body), [
      path,
      '/operitapp/outputs/travel/预算 比较.html',
    ]);
    expect(
      mossDisplayResult(message).displayText,
      contains('文档保存在：`japan-trip-plan.md`'),
    );
    expect(
      mossDisplayResult(message).parts.single.attributes['file_node_id'],
      'desktop',
    );
    expect(message.displayText, body);
    expect(mossOutputPaths('/operitapp/outputs/a/../private.key'), isEmpty);
    expect(
      mossOutputPaths('https://example.com/operitapp/outputs/a/report.md'),
      isEmpty,
    );
  });

  test('Moss shows each browser screenshot at most once in a saved reply', () {
    const path =
        '/operitapp/outputs/demo/moss-browser-0123456789abcdef0123456789abcdef.jpg';
    const other =
        '/operitapp/outputs/demo/moss-browser-0123456789abcdef0123456789abcdea.jpg';
    const body =
        'Done.\n![Shared page](<$path> "Screenshot")\n![浏览器截图]($path)\n'
        '![Second screenshot]($other)\n![External](https://example.org/image.jpg)';
    const parts = [
      MessagePart(
        partId: 'answer',
        sequence: 0,
        kind: MessagePartKind.markdown,
        content: body,
        toolCallId: null,
        toolName: null,
        attributes: {},
      ),
    ];
    final historical = _message(sender: 'ai', parts: parts);
    final visible = mossDisplayResult(historical).displayText;
    expect(path.allMatches(visible), hasLength(1));
    expect(other.allMatches(visible), hasLength(1));
    expect(visible, contains('![External](https://example.org/image.jpg)'));
    expect(mossOutputPaths(historical.displayText), [path, other]);

    final withBrowserCard = _message(
      sender: 'ai',
      parts: parts,
      extensions: const {
        'host.moss.browser': {
          'nodeId': 'desktop',
          'windowId': 'tab',
          'screenshot': path,
        },
      },
    );
    expect(mossDisplayResult(withBrowserCard).displayText, isNot(contains(path)));
    expect(mossDisplayResult(withBrowserCard).displayText, contains(other));
    expect(withBrowserCard.displayText, body);
  });

  testWidgets('Moss preview keeps the last frame and resumes after a frame error', (
    tester,
  ) async {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    final bridge = _MossPreviewBridge();
    final message = _message(
      sender: 'ai',
      parts: const [],
      extensions: const {
        'host.moss.browser': {'nodeId': 'desktop', 'windowId': 'test-tab'},
      },
    );
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('en'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: MossResultCards(
            message: message,
            clients: GeneratedCoreProxyClients(bridge),
            split: null,
            liveBrowser: true,
          ),
        ),
      ),
    );
    await tester.pump();
    expect(find.text('Browser · Live preview'), findsOneWidget);
    expect(find.byType(Image), findsOneWidget);

    await tester.pump(const Duration(milliseconds: 850));
    await tester.pump();
    expect(find.text('Frame unavailable · Retrying'), findsOneWidget);
    expect(find.byType(Image), findsOneWidget);

    await tester.pump(const Duration(seconds: 3));
    await tester.pump();
    expect(find.text('Browser · Live preview'), findsOneWidget);

    await tester.pump(const Duration(milliseconds: 850));
    await tester.pump();
    expect(find.text('Tab closed'), findsOneWidget);
    await tester.pump(const Duration(seconds: 6));
    expect(bridge.calls, 4);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  test('Moss displays the completed answer without tool activity', () {
    MessagePart part(int sequence, MessagePartKind kind, String content) =>
        MessagePart(
          partId: 'part-$sequence',
          sequence: sequence,
          kind: kind,
          content: content,
          toolCallId: null,
          toolName: null,
          attributes: const {},
        );

    final process = [
      part(0, MessagePartKind.markdown, 'I will inspect the schedule.'),
      part(1, MessagePartKind.toolCall, 'Tool arguments'),
      part(2, MessagePartKind.toolResult, 'Raw result'),
      part(3, MessagePartKind.thinking, 'Intermediate reasoning'),
      part(4, MessagePartKind.status, 'Executing tool'),
    ];
    final user = _message(
      sender: 'user',
      parts: [part(0, MessagePartKind.markdown, 'Pause the current task')],
    );
    final answer = _message(
      sender: 'ai',
      parts: [...process, part(5, MessagePartKind.markdown, 'Task paused.')],
    );
    expect(mossVisibleMessages([user]).single, same(user));
    expect(
      mossVisibleMessages([_message(sender: 'ai', parts: process)]),
      isEmpty,
    );
    expect(mossVisibleMessages([answer]).single.displayText, 'Task paused.');
    const live = Stream<MarkdownStreamEvent>.empty();
    final streaming = _message(sender: 'ai', parts: process, stream: live);
    final projected = mossVisibleMessages([streaming]).single;
    expect(projected.contentStream, same(live));
    expect(projected.parts, isEmpty);
    expect(answer.parts, hasLength(6));
  });

  test('reconstructs complete assistant markup for memory editing', () {
    final message = _message(
      sender: 'ai',
      parts: <MessagePart>[
        MessagePart(
          partId: 'status',
          sequence: 4,
          kind: MessagePartKind.status,
          content: 'careful',
          toolCallId: null,
          toolName: null,
          attributes: <String, String>{'z': 'last', 'type': 'warning'},
        ),
        MessagePart(
          partId: 'markdown',
          sequence: 0,
          kind: MessagePartKind.markdown,
          content: 'Answer',
          toolCallId: null,
          toolName: null,
          attributes: <String, String>{},
        ),
        MessagePart(
          partId: 'thinking',
          sequence: 1,
          kind: MessagePartKind.thinking,
          content: 'reasoning',
          toolCallId: null,
          toolName: null,
          attributes: <String, String>{},
        ),
        MessagePart(
          partId: 'tool-call',
          sequence: 2,
          kind: MessagePartKind.toolCall,
          content: '',
          toolCallId: 'call&1',
          toolName: 'read<file',
          attributes: const <String, String>{},
          arguments: ToolCallArguments(
            values: {
              'z': ToolArgumentValue.string(text: 'last'),
              'path': ToolArgumentValue.string(text: 'A & B'),
            },
          ),
        ),
        MessagePart(
          partId: 'tool-result',
          sequence: 3,
          kind: MessagePartKind.toolResult,
          content: '<payload>',
          toolCallId: 'call&1',
          toolName: 'read<file',
          attributes: <String, String>{
            'status': 'success',
            'detail': 'A & "B"',
          },
        ),
      ],
    );

    expect(message.displayText, 'Answercareful');
    expect(
      message.editableText,
      'Answer'
      '<think>reasoning</think>'
      '<tool name="read&lt;file" call_id="call&amp;1">'
      '<param name="path">A &amp; B</param>'
      '<param name="z">last</param>'
      '</tool>'
      '<tool_result name="read&lt;file" call_id="call&amp;1" '
      'detail="A &amp; &quot;B&quot;" status="success">'
      '<payload></tool_result>'
      '<status type="warning" z="last">careful</status>',
    );
  });

  test('keeps user editing text as visible markdown', () {
    final message = _message(
      sender: 'user',
      parts: const <MessagePart>[
        MessagePart(
          partId: 'markdown',
          sequence: 0,
          kind: MessagePartKind.markdown,
          content: 'User text',
          toolCallId: null,
          toolName: null,
          attributes: <String, String>{},
        ),
      ],
    );

    expect(message.editableText, 'User text');
  });

  test('keeps summary editing text in display order', () {
    final message = _message(
      sender: 'summary',
      parts: const <MessagePart>[
        MessagePart(
          partId: 'second',
          sequence: 1,
          kind: MessagePartKind.markdown,
          content: 'Second paragraph.',
          toolCallId: null,
          toolName: null,
          attributes: {},
        ),
        MessagePart(
          partId: 'first',
          sequence: 0,
          kind: MessagePartKind.markdown,
          content: 'Summary **memory**.\n\n',
          toolCallId: null,
          toolName: null,
          attributes: {},
        ),
      ],
    );

    expect(message.editableText, 'Summary **memory**.\n\nSecond paragraph.');
  });

  test('allows editing an empty summary', () {
    expect(_message(sender: 'summary', parts: const []).editableText, isEmpty);
  });

  testWidgets('opens and saves the summary memory editor', (tester) async {
    final message = _message(
      sender: 'summary',
      parts: const <MessagePart>[
        MessagePart(
          partId: 'summary',
          sequence: 0,
          kind: MessagePartKind.markdown,
          content: 'Original summary.',
          toolCallId: null,
          toolName: null,
          attributes: {},
        ),
      ],
    );
    String? saved;
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => showDialog<void>(
                context: context,
                builder: (context) => MessageEditorDialog(
                  initialText: message.editableText,
                  showResendButton: message.sender == 'user',
                  onSave: (content) async {
                    saved = content;
                  },
                  onResend: (_) async {
                    fail('Summary cannot be resent');
                  },
                ),
              ),
              child: const Text('Edit summary'),
            ),
          ),
        ),
      ),
    );
    await tester.tap(find.text('Edit summary'));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.text('Original summary.'), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'Updated **summary**.');
    expect(find.text('编辑消息'), findsOneWidget);
    await tester.tap(find.text('保存'));
    await tester.pumpAndSettle();
    expect(saved, 'Updated **summary**.');
    expect(tester.takeException(), isNull);
  });
}

class _MossPreviewBridge extends OperitRuntimeBridge {
  int calls = 0;

  final Uint8List _frame = base64Decode(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAAXNSR0IArs4c6QAAAARnQU1BAACxjwv8YQUAAAAJcEhZcwAADsMAAA7DAcdvqGQAAAANSURBVBhXY2Bg+P8fAAMCAf/Jsq3uAAAAAElFTkSuQmCC',
  );

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    expect(request.methodName, 'captureDeviceFrame');
    calls++;
    if (calls == 2 || calls == 4) {
      throw CoreLinkError(
        code: 'INTERNAL_ERROR',
        message: calls == 2 ? 'Frame timed out' : 'MOSS_BROWSER_TAB_CLOSED',
      );
    }
    return encodeCoreLink({
      'Ok': {
        'data': _frame,
        'width': 1,
        'height': 1,
        'sourceWidth': 1,
        'sourceHeight': 1,
      },
    });
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) => throw UnimplementedError();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      throw UnimplementedError();
}

/// Creates a complete UI message fixture with the supplied semantic parts.
ChatUiMessage _message({
  required String sender,
  required List<MessagePart> parts,
  Stream<MarkdownStreamEvent>? stream,
  Map<String, Object?> extensions = const {},
}) {
  return ChatMessage(
    pluginExtensions: extensions,
    sender: sender,
    parts: parts,
    timestamp: 1,
    roleName: sender,
    selectedVariantIndex: 0,
    variantCount: 1,
    provider: 'test',
    modelName: 'test',
    inputTokens: 0,
    outputTokens: 0,
    cachedInputTokens: 0,
    sentAt: 0,
    outputDurationMs: 0,
    waitDurationMs: 0,
    completedAt: stream == null ? 1 : 0,
    displayMode: ChatMessageDisplayMode.normal,
    isFavorite: false,
    contentStream: stream,
  );
}
