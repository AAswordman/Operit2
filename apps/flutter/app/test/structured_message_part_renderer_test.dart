import 'support/markdown_event_fixture.dart';

import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/util/ChatMarkupRegex.dart';
import 'package:operit2/ui/common/markdown/MarkdownNodeGrouper.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRendererState.dart';
import 'package:operit2/ui/features/chat/components/part/CustomXmlRenderer.dart';
import 'package:operit2/ui/features/chat/components/part/FileDiffDisplay.dart';
import 'package:operit2/ui/features/chat/components/part/StructuredMessagePartRenderer.dart';
import 'package:operit2/ui/features/chat/components/part/ThinkToolsXmlNodeGrouper.dart';
import 'package:operit2/ui/features/chat/components/part/ToolDisplayComponents.dart';

/// Verifies semantic message parts keep the established XML render behavior.
void main() {
  testWidgets(
    'keeps literal tags in result bodies and displays legacy errors',
    (tester) async {
      const source =
          '<content>before</content>after</content><error>literal</error>'
          ' &lt; &amp; &quot; &gt; </tool_result> <meta>literal</meta>';
      await tester.pumpWidget(
        _messagePartApp(const <MessagePart>[
          MessagePart(
            partId: 'literal-result',
            sequence: 0,
            kind: MessagePartKind.toolResult,
            content: source,
            toolCallId: 'call-1',
            toolName: 'read_file',
            attributes: <String, String>{'status': 'success'},
          ),
          MessagePart(
            partId: 'legacy-error',
            sequence: 1,
            kind: MessagePartKind.toolResult,
            content: '<error>before</error>after</error>',
            toolCallId: 'call-2',
            toolName: 'read_file',
            attributes: <String, String>{'status': 'error'},
          ),
        ], nodeGrouper: const NoopMarkdownNodeGrouper()),
      );
      await tester.pumpAndSettle();
      final rows = tester
          .widgetList<ToolCallRow>(find.byType(ToolCallRow))
          .toList();
      expect(rows[0].presentation.result, source);
      expect(rows[1].presentation.result, 'before</error>after');
    },
  );

  testWidgets('renders semantic thinking with the shared thinking panel', (
    tester,
  ) async {
    await tester.pumpWidget(
      MaterialApp(
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: StreamingStructuredMessageRenderer(
            parts: const <MessagePart>[
              MessagePart(
                partId: 'thinking',
                sequence: 0,
                kind: MessagePartKind.thinking,
                content: 'reasoning',
                toolCallId: null,
                toolName: null,
                attributes: <String, String>{},
              ),
            ],
            textColor: Colors.black,
            backgroundColor: Colors.white,
            showThinkingProcess: true,
            contentStream: null,
            streamState: StreamMarkdownRendererState(),
            splitMarkdownContent: _splitMarkdownContent,
            nodeGrouper: const NoopMarkdownNodeGrouper(),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.byType(CustomXmlRenderer), findsOneWidget);
    expect(find.byType(ExpansionTile), findsNothing);
  });

  testWidgets('keeps streamed thinking body mounted when height toggles', (
    tester,
  ) async {
    var listenCount = 0;
    final markdownController = StreamController<Object>(
      onListen: () {
        listenCount += 1;
      },
    );
    addTearDown(markdownController.close);

    await tester.pumpWidget(
      MaterialApp(
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: SizedBox(
            width: 360,
            child: CustomXmlRenderer(
              xmlContent: '<think>streaming body',
              isStreaming: true,
              textColor: Colors.black,
              xmlStream: const Stream<String>.empty(),
              xmlMarkdownEventStream: markdownController.stream,
              showThinkingProcess: true,
              initialThinkingExpanded: true,
              splitMarkdownContent: _splitMarkdownContent,
            ),
          ),
        ),
      ),
    );

    markdownController
      ..add(_markdownEvent('markdownBlockStart', blockId: 1))
      ..add(
        _markdownEvent(
          'markdownBlockChunk',
          blockId: 1,
          value: 'streaming body',
        ),
      );
    await tester.pump(const Duration(milliseconds: 240));
    await tester.pump();

    final bodyToggle = find.byKey(
      const ValueKey<String>('thinking-body-toggle'),
    );
    expect(bodyToggle, findsOneWidget);

    tester.widget<GestureDetector>(bodyToggle).onTap!();
    await tester.pump(const Duration(milliseconds: 120));
    tester.widget<GestureDetector>(bodyToggle).onTap!();
    await tester.pump(const Duration(milliseconds: 120));

    expect(listenCount, 1);
  });

  testWidgets('renders completion status with the established status card', (
    tester,
  ) async {
    await tester.pumpWidget(
      _messagePartApp(const <MessagePart>[
        MessagePart(
          partId: 'status',
          sequence: 0,
          kind: MessagePartKind.status,
          content: 'ignored completion body',
          toolCallId: null,
          toolName: null,
          attributes: <String, String>{'type': 'completion'},
        ),
      ], nodeGrouper: const NoopMarkdownNodeGrouper()),
    );
    await tester.pumpAndSettle();

    expect(find.text('✓ Task completed'), findsOneWidget);
  });

  testWidgets('uses the shared tool row for completed structured tool calls', (
    tester,
  ) async {
    await tester.pumpWidget(
      _messagePartApp(const <MessagePart>[
        MessagePart(
          partId: 'tool-call',
          sequence: 0,
          kind: MessagePartKind.toolCall,
          content: '',
          toolCallId: 'call-1',
          toolName: 'read_file',
          attributes: <String, String>{'path': 'README.md'},
        ),
      ], nodeGrouper: const NoopMarkdownNodeGrouper()),
    );
    await tester.pumpAndSettle();

    expect(find.byType(ToolCallRow), findsOneWidget);
    expect(find.text('read_file'), findsOneWidget);
    // The row header only reveals the details section; the parameter payload
    // lives in a ToolInlineDetailSurface that starts collapsed by design, so a
    // second tap on its own header is required before the text is rendered.
    await tester.tap(find.text('read_file'));
    await tester.pumpAndSettle();
    expect(find.textContaining('path: README.md'), findsNothing);
    await tester.tap(find.text('Parameters'));
    await tester.pumpAndSettle();
    expect(find.textContaining('path: README.md'), findsOneWidget);
  });

  testWidgets('preserves structured tool-result error and file-diff rendering', (
    tester,
  ) async {
    await tester.pumpWidget(
      _messagePartApp(const <MessagePart>[
        MessagePart(
          partId: 'tool-result-error',
          sequence: 0,
          kind: MessagePartKind.toolResult,
          content: 'permission denied',
          toolCallId: 'call-1',
          toolName: 'read_file',
          attributes: <String, String>{'status': 'FAILED'},
        ),
        MessagePart(
          partId: 'tool-result-diff',
          sequence: 1,
          kind: MessagePartKind.toolResult,
          content:
              '<file-diff path="lib/main.dart" details="updated">+line</file-diff>',
          toolCallId: 'call-2',
          toolName: 'apply_file',
          attributes: <String, String>{
            'status': 'SUCCESS',
            'display': '{"label":{"en":"Edit"},"resultRenderer":"fileDiff"}',
          },
        ),
      ], nodeGrouper: const NoopMarkdownNodeGrouper()),
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text('read_file'));
    await tester.pumpAndSettle();

    expect(find.text('permission denied'), findsOneWidget);
    expect(find.byType(FileDiffDisplay), findsOneWidget);
    expect(
      tester.widget<FileDiffDisplay>(find.byType(FileDiffDisplay)).diff.path,
      'lib/main.dart',
    );
    expect(find.textContaining('line'), findsWidgets);
  });

  testWidgets(
    'renders an interrupted tool call through the partial XML renderer',
    (tester) async {
      await tester.pumpWidget(
        _messagePartApp(
          const <MessagePart>[
            MessagePart(
              partId: 'interrupted-tool',
              sequence: 0,
              kind: MessagePartKind.toolCall,
              content: '<tool name="read_file"><param name="path">README.md',
              toolCallId: 'call-1',
              toolName: 'read_file',
              attributes: <String, String>{'path': 'README.md'},
            ),
          ],
          nodeGrouper: const NoopMarkdownNodeGrouper(),
          splitMarkdownContent: _splitInterruptedToolContent,
        ),
      );
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);
      expect(find.byType(ToolCallRow), findsOneWidget);
      expect(find.text('read_file'), findsOneWidget);
    },
  );

  testWidgets(
    'replays persisted display and typed results without a tool registry',
    (tester) async {
      await tester.pumpWidget(
        _messagePartApp([
          MessagePart(
            partId: 'persisted-result',
            sequence: 0,
            kind: MessagePartKind.toolResult,
            content: 'remote prose',
            toolCallId: 'call-42',
            toolName: 'example:z42',
            attributes: {
              'status': 'success',
              'display': jsonEncode({
                'label': {'en': 'Inspect & verify'},
                'icon': 'folder',
                'resultRenderer': 'directory',
              }),
              'result_data': jsonEncode({
                '__type': 'DirectoryListingData',
                'path': '/remote/workspace',
                'entries': [
                  {'name': 'kept.txt', 'isDirectory': false, 'size': 12},
                ],
              }),
            },
          ),
        ], nodeGrouper: const NoopMarkdownNodeGrouper()),
      );
      await tester.pumpAndSettle();
      expect(find.text('Inspect & verify'), findsOneWidget);
      await tester.tap(find.text('Inspect & verify'));
      await tester.pumpAndSettle();
      expect(find.text('kept.txt'), findsOneWidget);
      expect(find.text('/remote/workspace'), findsOneWidget);
    },
  );

  testWidgets('keeps trailing persisted thinking separate from a tool group', (
    tester,
  ) async {
    await tester.pumpWidget(
      _messagePartApp(
        const <MessagePart>[
          MessagePart(
            partId: 'thinking-1',
            sequence: 0,
            kind: MessagePartKind.thinking,
            content: 'need current time',
            toolCallId: null,
            toolName: null,
            attributes: <String, String>{},
          ),
          MessagePart(
            partId: 'tool-call-1',
            sequence: 1,
            kind: MessagePartKind.toolCall,
            content: '',
            toolCallId: 'call-1',
            toolName: 'daily_life:get_current_time',
            attributes: <String, String>{},
          ),
          MessagePart(
            partId: 'tool-result-1',
            sequence: 2,
            kind: MessagePartKind.toolResult,
            content: '03:08 AM',
            toolCallId: 'call-1',
            toolName: 'daily_life:get_current_time',
            attributes: <String, String>{
              'status': 'SUCCESS',
              'display': '{"label":{"en":"Edit"},"resultRenderer":"fileDiff"}',
            },
          ),
          MessagePart(
            partId: 'thinking-2',
            sequence: 3,
            kind: MessagePartKind.thinking,
            content: 'answer in Chinese',
            toolCallId: null,
            toolName: null,
            attributes: <String, String>{},
          ),
        ],
        locale: const Locale('zh'),
        nodeGrouper: const ThinkToolsXmlNodeGrouper(showThinkingProcess: true),
      ),
    );
    await tester.pumpAndSettle();

    expect(find.text('已完成 · 1 次思考 · 1 次调用'), findsOneWidget);
    expect(find.text('思考过程'), findsOneWidget);
    expect(find.byType(CompactToolDisplay), findsNothing);
  });

  testWidgets('keeps persisted Markdown between execution groups in order', (
    tester,
  ) async {
    await tester.pumpWidget(
      _messagePartApp(
        const <MessagePart>[
          MessagePart(
            partId: 'thinking-1',
            sequence: 0,
            kind: MessagePartKind.thinking,
            content: 'first plan',
            toolCallId: null,
            toolName: null,
            attributes: <String, String>{},
          ),
          MessagePart(
            partId: 'tool-call-1',
            sequence: 1,
            kind: MessagePartKind.toolCall,
            content: '',
            toolCallId: 'call-1',
            toolName: 'read_file',
            attributes: <String, String>{},
          ),
          MessagePart(
            partId: 'tool-result-1',
            sequence: 2,
            kind: MessagePartKind.toolResult,
            content: 'first result',
            toolCallId: 'call-1',
            toolName: 'read_file',
            attributes: <String, String>{
              'status': 'SUCCESS',
              'display': '{"label":{"en":"Edit"},"resultRenderer":"fileDiff"}',
            },
          ),
          MessagePart(
            partId: 'markdown-1',
            sequence: 3,
            kind: MessagePartKind.markdown,
            content: 'Persisted intermediate A',
            toolCallId: null,
            toolName: null,
            attributes: <String, String>{},
          ),
          MessagePart(
            partId: 'thinking-2',
            sequence: 4,
            kind: MessagePartKind.thinking,
            content: 'second plan',
            toolCallId: null,
            toolName: null,
            attributes: <String, String>{},
          ),
          MessagePart(
            partId: 'tool-call-2',
            sequence: 5,
            kind: MessagePartKind.toolCall,
            content: '',
            toolCallId: 'call-2',
            toolName: 'grep_code',
            attributes: <String, String>{},
          ),
          MessagePart(
            partId: 'tool-result-2',
            sequence: 6,
            kind: MessagePartKind.toolResult,
            content: 'second result',
            toolCallId: 'call-2',
            toolName: 'grep_code',
            attributes: <String, String>{
              'status': 'SUCCESS',
              'display': '{"label":{"en":"Edit"},"resultRenderer":"fileDiff"}',
            },
          ),
          MessagePart(
            partId: 'markdown-2',
            sequence: 7,
            kind: MessagePartKind.markdown,
            content: 'Persisted intermediate B',
            toolCallId: null,
            toolName: null,
            attributes: <String, String>{},
          ),
        ],
        locale: const Locale('zh'),
        nodeGrouper: const ThinkToolsXmlNodeGrouper(showThinkingProcess: true),
      ),
    );
    await tester.pumpAndSettle();

    final groupHeaders = find.text('已完成 · 1 次思考 · 1 次调用');
    final markdownA = find.text('Persisted intermediate A', findRichText: true);
    final markdownB = find.text('Persisted intermediate B', findRichText: true);
    expect(groupHeaders, findsNWidgets(2));
    expect(markdownA, findsOneWidget);
    expect(markdownB, findsOneWidget);
    expect(
      tester.getTopLeft(groupHeaders.at(0)).dy,
      lessThan(tester.getTopLeft(markdownA).dy),
    );
    expect(
      tester.getTopLeft(markdownA).dy,
      lessThan(tester.getTopLeft(groupHeaders.at(1)).dy),
    );
    expect(
      tester.getTopLeft(groupHeaders.at(1)).dy,
      lessThan(tester.getTopLeft(markdownB).dy),
    );
  });

  testWidgets(
    'restores persisted execution duration on historical message header',
    (tester) async {
      await tester.pumpWidget(
        _messagePartApp(
          <MessagePart>[
            MessagePart(
              partId: 'thinking-1',
              sequence: 0,
              kind: MessagePartKind.thinking,
              content: 'plan time lookup',
              toolCallId: null,
              toolName: null,
              attributes: <String, String>{},
            ),
            MessagePart(
              partId: 'call-1',
              sequence: 1,
              kind: MessagePartKind.toolCall,
              content: '',
              toolCallId: 'call-1',
              toolName: 'daily_life:get_current_time',
              attributes: <String, String>{},
            ),
          ],
          locale: const Locale('zh'),
          nodeGrouper: const ThinkToolsXmlNodeGrouper(
            showThinkingProcess: true,
            defaultCompletedDuration: Duration(seconds: 75),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('已完成 (1min 15s) · 1 次思考 · 1 次调用'), findsOneWidget);
    },
  );

  testWidgets('semantic meta parts never render provider metadata', (
    tester,
  ) async {
    await tester.pumpWidget(
      _messagePartApp(const <MessagePart>[
        MessagePart(
          partId: 'meta-1',
          sequence: 0,
          kind: MessagePartKind.meta,
          content: 'eyJyZWFzb25pbmdfaWQiOiJyczEifQ==',
          toolCallId: null,
          toolName: null,
          attributes: <String, String>{
            'provider': 'openai:responses_reasoning',
          },
        ),
        MessagePart(
          partId: 'markdown-1',
          sequence: 1,
          kind: MessagePartKind.markdown,
          content: 'Visible answer',
          toolCallId: null,
          toolName: null,
          attributes: <String, String>{},
        ),
      ], nodeGrouper: const NoopMarkdownNodeGrouper()),
    );
    await tester.pumpAndSettle();

    expect(find.text('Visible answer', findRichText: true), findsOneWidget);
    expect(find.textContaining('eyJ'), findsNothing);
    expect(find.textContaining('<meta'), findsNothing);
  });

  testWidgets('historical markdown strips provider meta before XML parsing', (
    tester,
  ) async {
    // A tool-result body with literal tags precedes the metadata, mirroring
    // the reported leak where broken XML parsing exposed the raw payload.
    await tester.pumpWidget(
      _messagePartApp(const <MessagePart>[
        MessagePart(
          partId: 'markdown-1',
          sequence: 0,
          kind: MessagePartKind.markdown,
          content:
              'Answer<meta provider="openai:responses_reasoning">'
              'eyJyZWFzb25pbmdfaWQiOiJyczEifQ==</meta> tail'
              '<meta provider="gemini:thought_signature">c2ln</meta>',
          toolCallId: null,
          toolName: null,
          attributes: <String, String>{},
        ),
      ], nodeGrouper: const NoopMarkdownNodeGrouper()),
    );
    await tester.pumpAndSettle();

    expect(find.textContaining('eyJ'), findsNothing);
    expect(find.textContaining('<meta'), findsNothing);
    expect(find.textContaining('c2ln'), findsNothing);
  });

  group('ChatMarkupRegex.removeProviderMetaTags', () {
    test('strips only whitelisted providers including interrupted payloads', () {
      expect(
        ChatMarkupRegex.removeProviderMetaTags(
          'before<meta provider="openai:responses_reasoning">PAYLOAD</meta>after',
        ),
        'beforeafter',
      );
      expect(
        ChatMarkupRegex.removeProviderMetaTags(
          'before<META PROVIDER="Gemini:Thought_Signature">SIG</META>after',
        ),
        'beforeafter',
      );
      // Interrupted metadata drops its unclosed payload to the end.
      expect(
        ChatMarkupRegex.removeProviderMetaTags(
          'before<meta provider="openai:responses_output_item">eyJp',
        ),
        'before',
      );
    });

    test('keeps user prose and unknown providers untouched', () {
      const prose = 'Use <meta charset="utf-8"> in HTML.';
      expect(ChatMarkupRegex.removeProviderMetaTags(prose), prose);
      const unknown =
          'x<meta provider="custom:thing">data</meta>y';
      expect(ChatMarkupRegex.removeProviderMetaTags(unknown), unknown);
      const metadata = '<metadata>keep</metadata>';
      expect(ChatMarkupRegex.removeProviderMetaTags(metadata), metadata);
    });
  });
}

/// Wraps structured parts in the localized Material test surface.
Widget _messagePartApp(
  List<MessagePart> parts, {
  Locale? locale,
  required MarkdownNodeGrouper nodeGrouper,
  Future<List<MarkdownStreamEvent>> Function(String) splitMarkdownContent =
      _splitMarkdownContent,
}) {
  return MaterialApp(
    locale: locale,
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    supportedLocales: AppLocalizations.supportedLocales,
    home: Scaffold(
      body: StreamingStructuredMessageRenderer(
        parts: parts,
        contentStream: null,
        textColor: Colors.black,
        backgroundColor: Colors.white,
        showThinkingProcess: true,
        streamState: StreamMarkdownRendererState(),
        splitMarkdownContent: splitMarkdownContent,
        nodeGrouper: nodeGrouper,
      ),
    ),
  );
}

/// Produces a complete plain Markdown event sequence for renderer tests.
Future<List<MarkdownStreamEvent>> _splitMarkdownContent(String content) =>
    splitMarkdownEventFixture(content);

/// Supplies Core's unfinished XML metadata while asserting that serialization retained the source.
Future<List<MarkdownStreamEvent>> _splitInterruptedToolContent(
  String content,
) async {
  expect(content, '<tool name="read_file"><param name="path">README.md');
  return [
    for (final type in [
      'markdownBlockStart',
      'markdownBlockChunk',
      'markdownBlockEnd',
    ])
      MarkdownStreamEvent(
        chatId: 'test',
        eventType: type,
        value: type == 'markdownBlockChunk' ? content : null,
        id: null,
        blockId: 1,
        inlineId: null,
        parentBlockId: null,
        nodeType: 'XmlBlock',
        headerLevel: null,
        xml: const MarkdownXmlStreamEvent(
          tagName: 'tool',
          attributes: {'name': 'read_file'},
          bodyChunk: null,
          children: [],
          isClosed: false,
        ),
      ),
    _markdownEvent('completed'),
  ];
}

/// Creates a generated Markdown stream event for renderer tests.
MarkdownStreamEvent _markdownEvent(String type, {String? value, int? blockId}) {
  return MarkdownStreamEvent(
    chatId: 'test',
    eventType: type,
    value: value,
    id: null,
    blockId: blockId,
    inlineId: null,
    parentBlockId: null,
    nodeType: null,
    headerLevel: null,
    xml: null,
  );
}
