import 'support/markdown_event_fixture.dart';

import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/markdown/MarkdownNodeGrouper.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRendererState.dart';
import 'package:operit2/ui/common/markdown/XmlRenderPluginRegistry.dart';
import 'package:operit2/ui/features/chat/components/part/CustomXmlRenderer.dart';
import 'package:operit2/ui/features/chat/components/part/FileDiffDisplay.dart';
import 'package:operit2/ui/features/chat/components/part/StructuredMessagePartRenderer.dart';
import 'package:operit2/ui/features/chat/components/part/ThinkToolsXmlNodeGrouper.dart';
import 'package:operit2/ui/features/chat/components/part/ToolDisplayComponents.dart';

/// Verifies semantic message parts keep the established XML render behavior.
void main() {
  testWidgets(
    'streaming semantic thinking keeps its collapsed preview at the tail',
    (tester) async {
      final source = StreamController<MarkdownStreamEvent>();
      addTearDown(source.close);
      await tester.pumpWidget(
        _messagePartApp(
          const [],
          contentStream: source.stream,
          nodeGrouper: const NoopMarkdownNodeGrouper(),
          locale: const Locale('en'),
        ),
      );
      await tester.pump();
      source.add(
        _semanticEvent('text_delta', {
          'partId': 'thinking',
          'kind': 'thinking',
          'text': 'planning more work ' * 100,
        }),
      );
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 200));
      final controller = tester
          .widget<SingleChildScrollView>(find.byType(SingleChildScrollView))
          .controller!;
      expect(controller.position.maxScrollExtent, greaterThan(0));
      expect(
        controller.offset,
        closeTo(controller.position.maxScrollExtent, 0.01),
      );
      final thinking = tester.widget<CustomXmlRenderer>(
        find.byType(CustomXmlRenderer),
      );
      expect(thinking.isStreaming, isTrue);
      expect(thinking.xmlIsClosed, isFalse);
      expect(find.byType(StreamingCursor), findsOneWidget);

      source.add(
        _semanticEvent('text_delta', {
          'partId': 'thinking',
          'kind': 'thinking',
          'text': ' latest thoughts',
        }),
      );
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      final start = controller.offset;
      final end = controller.position.maxScrollExtent;
      expect(start, lessThan(end));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 64));
      expect(controller.offset, greaterThan(start));
      await tester.pump(const Duration(milliseconds: 160));
      expect(controller.offset, closeTo(end, 0.01));
      expect(find.textContaining('latest thoughts'), findsOneWidget);

      source.add(_markdownEvent('completed'));
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      expect(
        tester
            .widget<CustomXmlRenderer>(find.byType(CustomXmlRenderer))
            .xmlIsClosed,
        isTrue,
      );
      expect(find.byType(StreamingCursor), findsNothing);
      expect(find.textContaining('latest thoughts'), findsOneWidget);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('persisted thinking and status retain XML extension dispatch', (
    tester,
  ) async {
    XmlRenderPluginRegistry.register(
      ({
        required tagName,
        required xmlContent,
        required textColor,
        required isStreaming,
        required xmlStream,
      }) => switch (xmlContent) {
        '<think>xml-thinking-hook</think>' => const Text(
          'thinking hook restored',
        ),
        '<status type="processing">xml-status-hook</status>' => const Text(
          'status hook restored',
        ),
        _ => null,
      },
    );
    await tester.pumpWidget(
      _messagePartApp([
        MessagePart(
          partId: 'thinking',
          sequence: 0,
          kind: MessagePartKind.thinking,
          content: 'xml-thinking-hook',
          toolCallId: null,
          toolName: null,
          attributes: const {},
        ),
        MessagePart(
          partId: 'status',
          sequence: 1,
          kind: MessagePartKind.status,
          content: 'xml-status-hook',
          toolCallId: null,
          toolName: null,
          attributes: const {'type': 'processing'},
        ),
      ], nodeGrouper: const NoopMarkdownNodeGrouper()),
    );
    await tester.pumpAndSettle();
    expect(find.text('thinking hook restored'), findsOneWidget);
    expect(find.text('status hook restored'), findsOneWidget);
  });

  testWidgets('failed request retries restore the declared empty text part', (
    tester,
  ) async {
    final source = StreamController<MarkdownStreamEvent>();
    addTearDown(source.close);
    await tester.pumpWidget(
      _messagePartApp(
        const [],
        nodeGrouper: const NoopMarkdownNodeGrouper(),
        contentStream: source.stream,
      ),
    );
    await tester.pumpAndSettle();
    source.add(
      _semanticEvent(
        'part',
        MessagePart(
          partId: 'part-0',
          sequence: 0,
          kind: MessagePartKind.markdown,
          content: '',
          toolCallId: null,
          toolName: null,
          attributes: const {},
        ).toJson(),
      ),
    );
    source.add(_semanticEvent('checkpoint', 'request'));
    for (var attempt = 0; attempt < 5; attempt++) {
      source.add(_semanticEvent('restore', 'request'));
      for (final type in ['reset', 'chunk']) {
        source.add(
          MarkdownStreamEvent.fromJson({
            ..._markdownEvent(
              type,
              value: type == 'chunk' ? '' : null,
            ).toJson(),
            'chatId': 'part-0',
          }),
        );
      }
    }
    source.add(_markdownEvent('error', value: 'provider rejected request'));
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'semantic retries remove abandoned calls and keep XML-looking prose literal',
    (tester) async {
      final source = StreamController<MarkdownStreamEvent>();
      addTearDown(source.close);
      await tester.pumpWidget(
        _messagePartApp(
          const [],
          nodeGrouper: const NoopMarkdownNodeGrouper(),
          contentStream: source.stream,
        ),
      );
      await tester.pumpAndSettle();
      source.add(
        _semanticEvent('text_delta', {
          'partId': 'text',
          'kind': 'markdown',
          'text': '<tool name="erase">literal</tool>',
        }),
      );
      for (final type in [
        'reset',
        'markdownBlockStart',
        'markdownBlockChunk',
        'markdownBlockEnd',
      ]) {
        source.add(
          MarkdownStreamEvent.fromJson({
            ..._markdownEvent(
              type,
              value: type == 'markdownBlockChunk'
                  ? '<tool name="erase">literal</tool>'
                  : null,
              blockId: 1,
            ).toJson(),
            'chatId': 'text',
          }),
        );
      }
      source.add(_semanticEvent('checkpoint', 'retry'));
      source.add(
        _semanticEvent(
          'part',
          MessagePart(
            partId: 'call',
            sequence: 1,
            kind: MessagePartKind.toolCall,
            content: '',
            toolCallId: 'call-id',
            toolName: 'read_file',
            attributes: {},
            arguments: ToolCallArguments(
              values: {'path': ToolArgumentValue.string(text: 'README.md')},
            ),
          ).toJson(),
        ),
      );
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      expect(find.byType(ToolCallRow), findsOneWidget);
      expect(
        tester
            .widget<ToolCallRow>(find.byType(ToolCallRow))
            .presentation
            .parameters!
            .values['path']!
            .text,
        'README.md',
      );
      source.add(_semanticEvent('restore', 'retry'));
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      expect(find.byType(ToolCallRow), findsNothing);
      expect(tester.takeException(), isNull);
      source.add(_markdownEvent('completed'));
      await tester.pump(markdownStreamRenderInterval);
    },
  );

  testWidgets(
    'buffers delta bursts across checkpoints and flushes on completion',
    (tester) async {
      final source = StreamController<MarkdownStreamEvent>();
      addTearDown(source.close);
      await tester.pumpWidget(
        _messagePartApp(
          const [],
          nodeGrouper: const NoopMarkdownNodeGrouper(),
          contentStream: source.stream,
        ),
      );
      await tester.pumpAndSettle();

      /// Sends one independently framed semantic delta to the real renderer subscription.
      void delta(String text) => source.add(
        _semanticEvent('text_delta', {
          'partId': 'buffered',
          'kind': 'markdown',
          'text': text,
        }),
      );
      final prefix = List.filled(256, '中🌟').join();
      for (var index = 0; index < 256; index++) {
        delta('中🌟');
      }
      source.add(_semanticEvent('checkpoint', 'saved'));
      delta('abandoned');
      source.add(_semanticEvent('restore', 'saved'));
      delta('kept');
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      final surface = find.byKey(const ValueKey<String>('buffered'));
      expect(
        tester.widget<StreamMarkdownRenderer>(surface).content,
        '${prefix}kept',
      );
      delta('final');
      await tester.runAsync(() => source.close());
      await tester.pump();
      expect(
        tester.widget<StreamMarkdownRenderer>(surface).content,
        '${prefix}keptfinal',
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'keeps literal tags in result bodies and displays legacy errors',
    (tester) async {
      const source =
          '<content>before</content>after</content><error>literal</error>';
      await tester.pumpWidget(
        _messagePartApp(<MessagePart>[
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
      expect(rows[1].presentation.result, '<error>before</error>after</error>');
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
            parts: <MessagePart>[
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

    expect(find.byType(SemanticMessagePart), findsOneWidget);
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
      _messagePartApp(<MessagePart>[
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
      _messagePartApp(<MessagePart>[
        MessagePart(
          partId: 'tool-call',
          sequence: 0,
          kind: MessagePartKind.toolCall,
          content: '',
          toolCallId: 'call-1',
          toolName: 'read_file',
          attributes: <String, String>{},
          arguments: ToolCallArguments(
            values: {'path': ToolArgumentValue.string(text: 'README.md')},
          ),
        ),
      ], nodeGrouper: const NoopMarkdownNodeGrouper()),
    );
    await tester.pumpAndSettle();

    expect(find.byType(ToolCallRow), findsOneWidget);
    expect(find.text('read_file'), findsOneWidget);
    await tester.tap(find.text('read_file'));
    await tester.pumpAndSettle();
    final parameters = tester.widget<ToolInlineDetailSurface>(
      find.byType(ToolInlineDetailSurface),
    );
    await tester.tap(find.text(parameters.title));
    await tester.pumpAndSettle();
    expect(find.textContaining('path: README.md'), findsOneWidget);
  });

  testWidgets('preserves structured tool-result error and file-diff rendering', (
    tester,
  ) async {
    await tester.pumpWidget(
      _messagePartApp(<MessagePart>[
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
        _messagePartApp(<MessagePart>[
          MessagePart(
            partId: 'interrupted-tool',
            sequence: 0,
            kind: MessagePartKind.toolCall,
            incomplete: true,
            content: '<tool name="read_file"><param name="path">README.md',
            toolCallId: 'call-1',
            toolName: 'read_file',
            attributes: <String, String>{},
            arguments: ToolCallArguments(
              values: {'path': ToolArgumentValue.string(text: 'README.md')},
            ),
          ),
        ], nodeGrouper: const NoopMarkdownNodeGrouper()),
      );
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);
      expect(find.byType(ToolCallRow), findsOneWidget);
      expect(find.text('read_file'), findsOneWidget);
    },
  );

  testWidgets('renders tool fragments with no name identity or arguments', (
    tester,
  ) async {
    for (final fragment in ['', '<tool na', '{"text":"中文🌙']) {
      await tester.pumpWidget(
        _messagePartApp([
          MessagePart(
            partId: 'fragment',
            sequence: 0,
            kind: MessagePartKind.toolCall,
            content: fragment,
            toolCallId: null,
            toolName: null,
            attributes: const {},
          ),
        ], nodeGrouper: const NoopMarkdownNodeGrouper()),
      );
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(find.byType(ToolCallRow), findsOneWidget);
    }
  });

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

  testWidgets('groups persisted thinking and one tool call like live XML', (
    tester,
  ) async {
    await tester.pumpWidget(
      _messagePartApp(
        <MessagePart>[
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
            arguments: const ToolCallArguments(values: {}),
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

    expect(find.text('已完成 · 2 次思考 · 1 次调用'), findsOneWidget);
    expect(find.text('思考过程'), findsNothing);
    expect(find.byType(CompactToolDisplay), findsNothing);
  });

  testWidgets('keeps persisted Markdown between execution groups in order', (
    tester,
  ) async {
    await tester.pumpWidget(
      _messagePartApp(
        <MessagePart>[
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
            arguments: const ToolCallArguments(values: {}),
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
            arguments: const ToolCallArguments(values: {}),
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
              arguments: const ToolCallArguments(values: {}),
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
}

/// Wraps structured parts in the localized Material test surface.
Widget _messagePartApp(
  List<MessagePart> parts, {
  Locale? locale,
  Stream<Object>? contentStream,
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
        contentStream: contentStream,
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

/// Creates the semantic payload envelope sent by the existing Core transport.
MarkdownStreamEvent _semanticEvent(String type, Object data) => _markdownEvent(
  'messageEvent',
  value: jsonEncode({'type': type, 'data': data}),
);
