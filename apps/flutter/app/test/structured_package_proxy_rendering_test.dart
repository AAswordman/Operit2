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

import 'support/markdown_event_fixture.dart';

/// Verifies malformed and incomplete package calls stay compact beside the reply.
void main() {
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
}

/// Builds the localized structured-message surface used by these rendering cases.
Widget _messageApp(List<MessagePart> parts, {Stream<Object>? contentStream}) =>
    MaterialApp(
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
          nodeGrouper: const NoopMarkdownNodeGrouper(),
          streamState: StreamMarkdownRendererState(),
          splitMarkdownContent: splitMarkdownEventFixture,
        ),
      ),
    );

/// Creates a package call with either canonical or deliberately malformed arguments.
MessagePart _proxyCall({
  ToolArgumentValue? params,
  bool includeParams = true,
  bool incomplete = false,
}) => MessagePart(
  partId: 'package-call',
  sequence: 0,
  kind: MessagePartKind.toolCall,
  content: '',
  toolCallId: 'call-1',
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

/// Wraps one structured message part in the production semantic event envelope.
MarkdownStreamEvent _partEvent(MessagePart part) =>
    MarkdownStreamEvent.fromJson({
      'chatId': 'test',
      'type': 'messageEvent',
      'value': jsonEncode({'type': 'part', 'data': part.toJson()}),
    });
