import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/markdown/MarkdownNodeGrouper.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRendererState.dart';
import 'package:operit2/ui/features/chat/components/part/StructuredMessagePartRenderer.dart';

import 'package:operit2/ui/features/chat/components/part/ThinkToolsXmlNodeGrouper.dart';
import 'package:operit2/ui/features/chat/components/part/ToolDisplayComponents.dart';
import 'support/markdown_event_fixture.dart';

/// Checks package presentation for both stored parts and live receipts.
void main() {
  testWidgets('attaches repeated and implicit waits to their own proxy', (
    tester,
  ) async {
    final first = _receipt(2, 'call-1', 'a', 'running');
    final second = _receipt(3, 'call-2', 'b', 'running');
    final progress = _receipt(5, 'wait-4', 'b', 'running');
    final failed = _receipt(7, 'wait-6', 'a', 'failed');
    final done = _receipt(9, 'wait-8', 'b', 'completed');
    await tester.pumpWidget(
      _messageApp([
        _proxyCall(),
        _proxyCall(sequence: 1, callId: 'call-2'),
        first,
        second,
        _wait(4, 'b'),
        progress,
        _wait(6),
        failed,
        _wait(8, 'b'),
        done,
        _wait(10, 'other'),
        _receipt(11, 'wait-10', 'other', 'completed'),
      ]),
    );
    await tester.pumpAndSettle();
    final rows = tester
        .widgetList<ToolCallRow>(find.byType(ToolCallRow))
        .toList();
    expect(rows, hasLength(3));
    expect(
      rows[0].presentation.result,
      '${first.content}\n\n${failed.content}',
    );
    expect(rows[0].presentation.isSuccess, isFalse);
    expect(
      rows[1].presentation.result,
      '${second.content}\n\n${progress.content}\n\n${done.content}',
    );
    expect(rows[1].presentation.isSuccess, isTrue);
    expect(rows[2].presentation.toolName, 'package_wait');
  });

  testWidgets('a folded group stays timed until its last wait finishes', (
    tester,
  ) async {
    final source = StreamController<Object>();
    addTearDown(source.close);
    await tester.pumpWidget(
      _messageApp(
        const [],
        contentStream: source.stream,
        grouper: const ThinkToolsXmlNodeGrouper(showThinkingProcess: true),
      ),
    );
    final start = DateTime.now().millisecondsSinceEpoch - 12000;

    /// Uses the stream clock for the same part boundaries as the core.
    void emit(MessagePart part, int seconds) {
      source.add(_partEvent(part));
      source.add(
        MarkdownStreamEvent.fromJson({
          'chatId': 'test',
          'type': 'messageEvent',
          'value': jsonEncode(
            AiResponseEvent.timing(
              partId: part.partId,
              atMs: start + seconds * 1000,
              completed: false,
            ).toJson(),
          ),
        }),
      );
    }

    emit(_proxyCall(), 0);
    emit(_receipt(1, 'call-1', 'a', 'running'), 1);
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);
    expect(find.byType(ToolCallRow), findsNothing);
    expect(find.textContaining('super_admin:terminal'), findsOneWidget);
    emit(
      const MessagePart(
        partId: 'text',
        sequence: 2,
        kind: MessagePartKind.markdown,
        content: 'Progress',
        toolCallId: null,
        toolName: null,
        attributes: {},
      ),
      2,
    );
    emit(_wait(3, 'a'), 3);
    emit(_receipt(4, 'wait-3', 'a', 'running'), 4);
    emit(_wait(5, 'a'), 5);
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);
    await tester.pump(const Duration(milliseconds: 300));
    final header = find.textContaining('正在执行 (');
    expect(header, findsOneWidget);
    expect(
      tester.widget<Text>(header).style!.color,
      Theme.of(tester.element(header)).colorScheme.primary,
    );
    expect(find.textContaining('1 次调用 · super_admin:terminal'), findsOneWidget);
    expect(find.byType(ToolCallRow), findsNothing);
    emit(_receipt(6, 'wait-5', 'a', 'completed'), 12);
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);
    expect(header, findsNothing);
    expect(find.text('已完成 (12s) · 1 次调用'), findsOneWidget);
    expect(find.textContaining('super_admin:terminal'), findsNothing);
    await tester.tap(find.textContaining('已完成'));
    await tester.pump();
    expect(
      tester.widget<ToolCallRow>(find.byType(ToolCallRow)).isStreaming,
      isFalse,
    );
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'keeps the reply visible when a completed proxy payload is invalid',
    (tester) async {
      await tester.pumpWidget(
        _messageApp([
          _proxyCall(params: ToolArgumentValue.string(text: 'not-json')),
          const MessagePart(
            partId: 'reply',
            sequence: 1,
            kind: MessagePartKind.markdown,
            content: 'The command completed and the reply remains readable.',
            toolCallId: null,
            toolName: null,
            attributes: {},
          ),
        ]),
      );
      await tester.pumpAndSettle();

      expect(find.text('super_admin:terminal'), findsOneWidget);
      expect(find.text('工具详情暂不可用'), findsOneWidget);
      expect(find.textContaining('reply remains readable'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'shows a pending state while streamed proxy arguments are incomplete',
    (tester) async {
      final source = StreamController<Object>();
      addTearDown(source.close);
      await tester.pumpWidget(
        _messageApp(const [], contentStream: source.stream),
      );

      source.add(
        _partEvent(_proxyCall(incomplete: true, includeParams: false)),
      );
      source.add(
        _partEvent(
          const MessagePart(
            partId: 'reply',
            sequence: 1,
            kind: MessagePartKind.markdown,
            content: 'Streaming reply remains visible.',
            toolCallId: null,
            toolName: null,
            attributes: {},
          ),
        ),
      );
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);

      expect(find.text('正在等待工具详情'), findsOneWidget);
      expect(
        tester
            .widgetList<StreamMarkdownRenderer>(
              find.byType(StreamMarkdownRenderer),
            )
            .map((renderer) => renderer.content),
        contains('Streaming reply remains visible.'),
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'package_proxy running receipts stop rendering as live cursors after model moves on',
    (tester) async {
      final source = StreamController<Object>();
      addTearDown(source.close);
      await tester.pumpWidget(
        _messageApp(
          const [],
          contentStream: source.stream,
          grouper: const ThinkToolsXmlNodeGrouper(showThinkingProcess: true),
        ),
      );
      source.add(_partEvent(_proxyCall(sequence: 0, callId: 'call-1')));
      source.add(_partEvent(_receipt(1, 'call-1', 'exec-a', 'running')));
      source.add(
        _partEvent(
          const MessagePart(
            partId: 'other-call',
            sequence: 2,
            kind: MessagePartKind.toolCall,
            content: '',
            toolCallId: 'other-1',
            toolName: 'read_file',
            arguments: ToolCallArguments(values: {}),
            attributes: {},
          ),
        ),
      );
      source.add(
        _partEvent(
          const MessagePart(
            partId: 'other-result',
            sequence: 3,
            kind: MessagePartKind.toolResult,
            content: 'ok',
            toolCallId: 'other-1',
            toolName: 'read_file',
            attributes: {'status': 'success'},
          ),
        ),
      );
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      await tester.pump(const Duration(milliseconds: 300));

      await tester.tap(find.textContaining('次调用').first);
      await tester.pump();
      final proxyRows = tester
          .widgetList<ToolCallRow>(find.byType(ToolCallRow))
          .where((row) => row.presentation.toolName == 'super_admin:terminal')
          .toList();
      expect(proxyRows, hasLength(1));
      expect(proxyRows.single.isStreaming, isFalse);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'abandoned running proxy receipt stops timing once model moves on and reply ends',
    (tester) async {
      final source = StreamController<Object>();
      addTearDown(source.close);
      await tester.pumpWidget(
        _messageApp(
          const [],
          contentStream: source.stream,
          grouper: const ThinkToolsXmlNodeGrouper(showThinkingProcess: true),
        ),
      );
      source.add(_partEvent(_proxyCall()));
      source.add(_partEvent(_receipt(1, 'call-1', 'exec-a', 'running')));
      source.add(
        _partEvent(
          const MessagePart(
            partId: 'prose-1',
            sequence: 2,
            kind: MessagePartKind.markdown,
            content: 'Switching to another check.',
            toolCallId: null,
            toolName: null,
            attributes: {},
          ),
        ),
      );
      source.add(
        _partEvent(
          const MessagePart(
            partId: 'later-call',
            sequence: 3,
            kind: MessagePartKind.toolCall,
            content: '',
            toolCallId: 'later-1',
            toolName: 'read_file',
            arguments: ToolCallArguments(values: {}),
            attributes: {},
          ),
        ),
      );
      source.add(
        _partEvent(
          const MessagePart(
            partId: 'later-result',
            sequence: 4,
            kind: MessagePartKind.toolResult,
            content: 'done',
            toolCallId: 'later-1',
            toolName: 'read_file',
            attributes: {'status': 'success'},
          ),
        ),
      );
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      await tester.pump(const Duration(milliseconds: 300));

      // The earlier group that owned the abandoned running execution is settled.
      expect(find.textContaining('正在执行'), findsOneWidget);
      expect(find.textContaining('已完成'), findsOneWidget);

      // Reply completes; no group keeps the stale running timer.
      source.add(
        const MarkdownStreamEvent(chatId: 'test', eventType: 'completed'),
      );
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      await tester.pump(const Duration(milliseconds: 300));
      expect(find.textContaining('正在执行'), findsNothing);
      expect(find.textContaining('已完成'), findsNWidgets(2));
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('error ending reply settles abandoned running proxy receipts', (
    tester,
  ) async {
    final source = StreamController<Object>();
    addTearDown(source.close);
    await tester.pumpWidget(
      _messageApp(
        const [],
        contentStream: source.stream,
        grouper: const ThinkToolsXmlNodeGrouper(showThinkingProcess: true),
      ),
    );
    source.add(_partEvent(_proxyCall()));
    source.add(_partEvent(_receipt(1, 'call-1', 'exec-a', 'running')));
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);
    expect(find.textContaining('正在执行'), findsOneWidget);

    source.add(
      const MarkdownStreamEvent(
        chatId: 'test',
        eventType: 'error',
        value: 'model request failed',
      ),
    );
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);
    await tester.pump(const Duration(milliseconds: 300));

    expect(find.textContaining('正在执行'), findsNothing);
    expect(find.textContaining('已完成'), findsOneWidget);
    final rows = tester
        .widgetList<ToolCallRow>(find.byType(ToolCallRow))
        .toList();
    // Group is folded by default; expand to verify no row is streaming.
    await tester.tap(find.textContaining('已完成'));
    await tester.pump();
    final expandedRows = tester
        .widgetList<ToolCallRow>(find.byType(ToolCallRow))
        .toList();
    expect(expandedRows, isNotEmpty);
    for (final row in expandedRows) {
      expect(row.isStreaming, isFalse);
    }
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'parallel sibling calls emitted before a running receipt do not mark it abandoned',
    (tester) async {
      final source = StreamController<Object>();
      addTearDown(source.close);
      await tester.pumpWidget(
        _messageApp(
          const [],
          contentStream: source.stream,
          grouper: const ThinkToolsXmlNodeGrouper(showThinkingProcess: true),
        ),
      );
      // Both calls were emitted in one parallel batch; sibling tool call came
      // before the proxy call's 20s timeout receipt arrived.
      source.add(_partEvent(_proxyCall(sequence: 0, callId: 'call-1')));
      source.add(
        _partEvent(
          const MessagePart(
            partId: 'sibling-call',
            sequence: 1,
            kind: MessagePartKind.toolCall,
            content: '',
            toolCallId: 'sibling-1',
            toolName: 'read_file',
            arguments: ToolCallArguments(values: {}),
            attributes: {},
          ),
        ),
      );
      source.add(_partEvent(_receipt(2, 'call-1', 'exec-a', 'running')));
      source.add(
        _partEvent(
          const MessagePart(
            partId: 'sibling-result',
            sequence: 3,
            kind: MessagePartKind.toolResult,
            content: 'ok',
            toolCallId: 'sibling-1',
            toolName: 'read_file',
            attributes: {'status': 'success'},
          ),
        ),
      );
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      await tester.pump(const Duration(milliseconds: 300));

      await tester.tap(find.textContaining('次调用').first);
      await tester.pump();
      final proxyRows = tester
          .widgetList<ToolCallRow>(find.byType(ToolCallRow))
          .where((row) => row.presentation.toolName == 'super_admin:terminal')
          .toList();
      expect(proxyRows.single.isStreaming, isTrue);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
}

/// Builds the localized structured-message surface used by these rendering cases.
Widget _messageApp(
  List<MessagePart> parts, {
  Stream<Object>? contentStream,
  MarkdownNodeGrouper grouper = const NoopMarkdownNodeGrouper(),
}) => MaterialApp(
  locale: const Locale('zh'),
  localizationsDelegates: AppLocalizations.localizationsDelegates,
  supportedLocales: AppLocalizations.supportedLocales,
  home: Scaffold(
    body: StreamingStructuredMessageRenderer(
      parts: parts,
      contentStream: contentStream,
      isComplete: contentStream == null,
      textColor: Colors.black,
      backgroundColor: Colors.white,
      showThinkingProcess: true,
      nodeGrouper: grouper,
      streamState: StreamMarkdownRendererState(),
      splitMarkdownContent: splitMarkdownEventFixture,
    ),
  ),
);

/// Creates a package call with either canonical or deliberately malformed arguments.
MessagePart _proxyCall({
  int sequence = 0,
  String callId = 'call-1',
  ToolArgumentValue? params,
  bool includeParams = true,
  bool incomplete = false,
}) => MessagePart(
  partId: 'package-$callId',
  sequence: sequence,
  kind: MessagePartKind.toolCall,
  content: '',
  toolCallId: callId,
  toolName: 'package_proxy',
  attributes: const {},
  arguments: ToolCallArguments(
    values: {
      'tool_name': ToolArgumentValue.string(text: 'super_admin:terminal'),
      if (includeParams)
        'params':
            params ??
            ToolArgumentValue.object(
              fields: const ToolCallArguments(values: {}),
            ),
    },
  ),
  incomplete: incomplete,
);

/// Builds an explicit or server-selected wait request.
MessagePart _wait(int sequence, [String? id]) => MessagePart(
  partId: 'wait-$sequence',
  sequence: sequence,
  kind: MessagePartKind.toolCall,
  content: '',
  toolName: 'package_wait',
  toolCallId: 'wait-$sequence',
  attributes: const {},
  arguments: ToolCallArguments(
    values: {
      if (id != null) 'execution_id': ToolArgumentValue.string(text: id),
    },
  ),
);

/// Wait transport succeeds even when the underlying package execution fails.
MessagePart _receipt(int sequence, String callId, String id, String status) =>
    MessagePart(
      partId: 'result-$callId',
      sequence: sequence,
      kind: MessagePartKind.toolResult,
      content: jsonEncode({
        'execution_id': id,
        'tool_name': 'super_admin:terminal',
        'status': status,
        'output': [sequence],
      }),
      toolName: callId.startsWith('wait-')
          ? 'package_wait'
          : 'super_admin:terminal',
      toolCallId: callId,
      attributes: const {'status': 'success'},
    );

/// Wraps one structured message part in the production semantic event envelope.
MarkdownStreamEvent _partEvent(MessagePart part) =>
    MarkdownStreamEvent.fromJson({
      'chatId': 'test',
      'type': 'messageEvent',
      'value': jsonEncode({'type': 'part', 'data': part.toJson()}),
    });
