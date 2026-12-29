import 'support/markdown_event_fixture.dart';
import 'support/semantic_markdown_fixture.dart';

import 'dart:async';
import 'dart:convert';
import 'dart:collection';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/markdown/MarkdownNodeGrouper.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRendererState.dart';
import 'package:operit2/ui/common/markdown/MarkdownTextReveal.dart';
import 'package:operit2/ui/common/markdown/XmlRenderPluginRegistry.dart';
import 'package:operit2/ui/features/chat/components/part/CustomXmlRenderer.dart';
import 'package:operit2/ui/features/chat/components/part/FileDiffDisplay.dart';
import 'package:operit2/ui/features/chat/components/part/MinimalChatActivity.dart';
import 'package:operit2/ui/features/chat/components/part/StructuredMessagePartRenderer.dart';
import 'package:operit2/ui/features/chat/components/part/ThinkToolsXmlNodeGrouper.dart';
import 'package:operit2/ui/features/chat/components/part/ToolCallResultMergeRender.dart';
import 'package:operit2/ui/features/chat/components/part/ToolDisplayComponents.dart';

/// Verifies semantic message parts keep the established XML render behavior.
void main() {
  group('minimal chat activity', () {
    const grouper = ThinkToolsXmlNodeGrouper(showThinkingProcess: true);
    final setting = UserPreferencesManager.minimalChatActivity;
    final header = find.byType(MinimalActivitySummary);

    setUp(() {
      final previous = setting.value;
      setting.value = true;
      addTearDown(() => setting.value = previous);
    });

    testWidgets('one summary restores steps around visible prose and status', (
      tester,
    ) async {
      await tester.pumpWidget(
        _messagePartApp([
          _activityPart(MessagePartKind.thinking),
          _minimalPart(1, MessagePartKind.toolCall, call: 'a'),
          _minimalPart(2, MessagePartKind.markdown, text: 'Between steps'),
          _minimalPart(3, MessagePartKind.toolCall, call: 'b'),
          _minimalPart(4, MessagePartKind.toolResult, call: 'b'),
          _minimalPart(
            5,
            MessagePartKind.toolResult,
            call: 'a',
            text: 'permission denied',
            attributes: const {'status': 'FAILED'},
          ),
          _minimalPart(
            6,
            MessagePartKind.status,
            attributes: const {'type': 'completion'},
          ),
          _minimalPart(7, MessagePartKind.markdown, text: 'Final answer'),
        ], nodeGrouper: grouper),
      );
      await tester.pumpAndSettle();
      final prose = find.text('Between steps', findRichText: true);
      expect(header, findsOneWidget);
      expect(find.textContaining('2 calls'), findsOneWidget);
      expect(find.text('1 failed'), findsOneWidget);
      expect(prose, findsOneWidget);
      expect(find.text('✓ Task completed'), findsOneWidget);
      expect(find.text('Final answer', findRichText: true), findsOneWidget);
      expect(find.byType(ToolCallRow), findsNothing);
      expect(find.byType(SemanticMessagePart), findsOneWidget);

      await tester.tap(header);
      await tester.pumpAndSettle();
      final rows = find.byType(ToolCallRow);
      expect(rows, findsNWidgets(2));
      expect(
        tester.widget<ToolCallRow>(rows.first).presentation.isSuccess,
        isFalse,
      );
      expect(
        tester.getTopLeft(rows.first).dy,
        lessThan(tester.getTopLeft(prose).dy),
      );
      expect(
        tester.getTopLeft(rows.last).dy,
        greaterThan(tester.getTopLeft(prose).dy),
      );
      await tester.tap(header);
      await tester.pumpAndSettle();
      expect(rows, findsNothing);
      expect(prose, findsOneWidget);
    });

    testWidgets('live updates respect disclosure and keep one subscription', (
      tester,
    ) async {
      final source = StreamController<MarkdownStreamEvent>();
      addTearDown(source.close);
      await tester.pumpWidget(
        _messagePartApp(
          const [],
          contentStream: source.stream,
          nodeGrouper: grouper,
        ),
      );
      Future<void> send(MessagePart part) async {
        source.add(_semanticEvent('part', part.toJson()));
        await tester.pump();
        await tester.pump(markdownStreamRenderInterval);
      }

      await send(_activityPart(MessagePartKind.thinking));
      expect(header, findsOneWidget);
      expect(find.byType(SemanticMessagePart), findsNothing);
      await send(_minimalPart(1, MessagePartKind.toolCall, call: 'a'));
      expect(find.byType(ToolCallRow), findsNothing);
      expect(find.textContaining('Executing'), findsOneWidget);
      await tester.tap(header);
      await tester.pump();
      await send(_minimalPart(2, MessagePartKind.toolCall, call: 'b'));
      expect(find.byType(ToolCallRow), findsNWidgets(2));
      await tester.tap(header);
      await tester.pump();
      await send(_minimalPart(3, MessagePartKind.toolResult, call: 'a'));
      expect(find.byType(ToolCallRow), findsNothing);
      setting.value = false;
      await tester.pump();
      expect(header, findsNothing);
      expect(find.byType(ToolCallRow), findsNWidgets(2));
      setting.value = true;
      await tester.pump();
      await send(_minimalPart(4, MessagePartKind.toolResult, call: 'b'));
      expect(source.hasListener, isTrue);
      source.add(_markdownEvent('completed'));
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      expect(header, findsOneWidget);
      expect(find.textContaining('Executing'), findsNothing);
      expect(find.byType(ToolCallRow), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    });

    testWidgets(
      'embedded activity shares the reply header and honors hidden thinking',
      (tester) async {
        await tester.pumpWidget(
          _messagePartApp(
            [
              _activityPart(MessagePartKind.thinking),
              _minimalPart(1, MessagePartKind.toolCall, call: 'a'),
              _minimalPart(
                2,
                MessagePartKind.markdown,
                text:
                    '<think>private</think><tool name="read_file"></tool>'
                    '<tool_result name="read_file">done</tool_result>Answer',
              ),
            ],
            showThinkingProcess: false,
            mergeRender: const ToolCallResultMergeRender(),
            nodeGrouper: const ThinkToolsXmlNodeGrouper(
              showThinkingProcess: false,
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(header, findsOneWidget);
        expect(
          tester.widget<MinimalActivitySummary>(header).counts.thinking,
          0,
        );
        expect(tester.widget<MinimalActivitySummary>(header).counts.calls, 2);
        expect(find.text('Answer', findRichText: true), findsOneWidget);
        expect(find.byType(ToolCallRow), findsNothing);
        await tester.tap(header);
        await tester.pumpAndSettle();
        expect(
          find.textContaining('private', findRichText: true),
          findsNothing,
        );
        expect(find.byType(ToolCallRow), findsNWidgets(2));
      },
    );

    testWidgets('a file diff stays closed until its own tool row is opened', (
      tester,
    ) async {
      await tester.pumpWidget(
        _messagePartApp([
          _minimalPart(
            0,
            MessagePartKind.toolResult,
            call: 'edit',
            text:
                '<file-diff path="main.dart" details="updated">+line</file-diff>',
            attributes: const {
              'display': '{"label":{"en":"Edit"},"resultRenderer":"fileDiff"}',
            },
          ),
        ], nodeGrouper: grouper),
      );
      await tester.pumpAndSettle();
      expect(find.byType(ToolCallRow), findsNothing);
      await tester.tap(header);
      await tester.pumpAndSettle();
      expect(find.byType(FileDiffDisplay), findsNothing);
      await tester.tap(find.text('Edit'));
      await tester.pumpAndSettle();
      expect(find.byType(FileDiffDisplay), findsOneWidget);
    });
  });

  testWidgets('keeps streamed paragraphs in arrival order across tool rounds', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(800, 10000);
    addTearDown(tester.view.resetPhysicalSize);
    final source = StreamController<MarkdownStreamEvent>();
    addTearDown(source.close);
    await tester.pumpWidget(
      _messagePartApp(
        const [],
        contentStream: source.stream,
        nodeGrouper: const NoopMarkdownNodeGrouper(),
      ),
    );
    source.add(
      _semanticEvent(
        'part',
        const MessagePart(
          partId: 'part-0',
          sequence: 0,
          kind: MessagePartKind.markdown,
          content: '',
          toolCallId: null,
          toolName: null,
          attributes: {},
        ).toJson(),
      ),
    );
    final expected = <String>[];
    for (var round = 0; round < 32; round++) {
      final id = 'round-$round';
      final text = 'Paragraph $round';
      expected.add(text);
      if (round > 0) {
        // Provider metadata starts empty; later text can continue that part.
        source.add(
          _semanticEvent(
            'part',
            MessagePart(
              partId: id,
              sequence: 0,
              kind: MessagePartKind.markdown,
              content: '',
              toolCallId: null,
              toolName: null,
              attributes: const {},
            ).toJson(),
          ),
        );
      }
      source.add(
        _semanticEvent('text_delta', {
          'partId': id,
          'kind': 'markdown',
          'text': text,
        }),
      );
      source.add(
        _semanticEvent('part', {
          ..._activityPart(MessagePartKind.toolCall).toJson(),
          'partId': 'call-$round',
          'toolCallId': 'call-$round',
        }),
      );
      source.add(_semanticEvent('round_committed', const {}));
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      expect(
        tester
            .widgetList<StreamMarkdownRenderer>(
              find.byType(StreamMarkdownRenderer),
            )
            .map((renderer) => renderer.content),
        expected,
        reason: 'New tool activity must not move earlier paragraphs',
      );
    }
    await tester.pumpWidget(const SizedBox.shrink());
    expect(tester.takeException(), isNull);
  });

  testWidgets('restores an active reply and animates only subsequent output', (
    tester,
  ) async {
    final source = StreamController<MarkdownStreamEvent>();
    addTearDown(source.close);
    await tester.pumpWidget(
      _messagePartApp(
        const [],
        contentStream: source.stream,
        nodeGrouper: const ThinkToolsXmlNodeGrouper(showThinkingProcess: true),
      ),
    );
    const text = 'Already visible';
    final call = _activityPart(MessagePartKind.toolCall);
    source
      ..add(_markdownEvent('messageSnapshotStart'))
      ..add(_semanticEvent('part', call.toJson()));
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);
    expect(find.byType(AnimatedOpacity), findsNothing);
    source.add(
      _semanticEvent('text_delta', {
        'partId': 'answer',
        'kind': 'markdown',
        'text': text,
      }),
    );
    for (final event in await splitMarkdownEventFixture(text)) {
      if (event.eventType == 'completed' ||
          event.eventType == 'markdownBlockEnd') {
        continue;
      }
      source.add(
        MarkdownStreamEvent.fromJson({...event.toJson(), 'chatId': 'answer'}),
      );
    }
    source.add(_markdownEvent('messageSnapshotEnd'));
    await tester.pump();
    await tester.pump();
    await tester.pump();
    final groups = find.byType(AnimatedOpacity);
    final groupFade = find.descendant(
      of: groups,
      matching: find.byType(FadeTransition),
    );
    expect(tester.widget<FadeTransition>(groupFade).opacity.value, 1);
    final reveal = find.byType(MarkdownTextReveal);
    expect(
      tester.widget<MarkdownTextReveal>(reveal).animation.value,
      text.length,
    );
    expect(find.byType(StreamingCursor), findsOneWidget);

    const suffix = ' and more';
    source
      ..add(
        _semanticEvent('text_delta', {
          'partId': 'answer',
          'kind': 'markdown',
          'text': suffix,
        }),
      )
      ..add(
        const MarkdownStreamEvent(
          chatId: 'answer',
          eventType: 'markdownBlockChunk',
          blockId: 1,
          value: suffix,
        ),
      );
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);
    final animation = tester.widget<MarkdownTextReveal>(reveal).animation;
    expect(animation.value, text.length);
    await tester.pump(markdownStreamRenderInterval);
    expect(animation.value, text.length + suffix.length);

    source.add(
      _semanticEvent('part', {
        ...call.toJson(),
        'partId': 'new-call',
        'toolCallId': 'call-2',
        'sequence': 2,
      }),
    );
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);
    expect(tester.widgetList<AnimatedOpacity>(groups).map((w) => w.opacity), [
      1,
      0,
    ]);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('replays producer timing after execution ends offscreen', (
    tester,
  ) async {
    final source = ReplayMarkdownEventStream();
    await tester.pumpWidget(
      _messagePartApp(
        const [],
        contentStream: source.stream,
        nodeGrouper: const ThinkToolsXmlNodeGrouper(showThinkingProcess: true),
      ),
    );
    source.add(
      _semanticEvent('part', _activityPart(MessagePartKind.toolCall).toJson()),
    );
    source.add(
      _semanticEvent('timing', {
        'partId': 'activity',
        'atMs': 1000,
        'completed': false,
      }),
    );
    source.add(_semanticEvent('round_committed', const {}));
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);
    await tester.pumpWidget(const SizedBox.shrink());
    source.add(
      _semanticEvent('timing', {
        'partId': 'activity',
        'atMs': 43000,
        'completed': true,
      }),
    );
    source.add(_markdownEvent('completed'));
    source.close();
    await tester.pumpWidget(
      _messagePartApp(
        const [],
        contentStream: source.stream,
        nodeGrouper: const ThinkToolsXmlNodeGrouper(showThinkingProcess: true),
      ),
    );
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);
    expect(find.textContaining('Completed (42s)'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpWidget(
      _messagePartApp(
        [_activityPart(MessagePartKind.toolCall)],
        nodeGrouper: const ThinkToolsXmlNodeGrouper(showThinkingProcess: true),
      ),
    );
    expect(find.textContaining('Completed ('), findsNothing);
    expect(find.textContaining('Completed'), findsOneWidget);
  });

  testWidgets(
    'text deltas rebuild only their part and never rerun message grouping',
    (tester) async {
      final source = StreamController<MarkdownStreamEvent>();
      addTearDown(source.close);
      final grouper = _CountingGrouper();
      var statusBuilds = 0;
      var thinkingBuilds = 0;
      XmlRenderPluginRegistry.register(({
        required tagName,
        required xmlContent,
        required textColor,
        required isStreaming,
        required xmlStream,
      }) {
        if (xmlContent == '<status>stable-status</status>') statusBuilds++;
        if (xmlContent.startsWith('<think>local-thinking')) thinkingBuilds++;
        return null;
      });
      await tester.pumpWidget(
        _messagePartApp(
          const [],
          contentStream: source.stream,
          nodeGrouper: grouper,
        ),
      );
      source.add(
        _semanticEvent(
          'part',
          MessagePart(
            partId: 'stable',
            sequence: 0,
            kind: MessagePartKind.status,
            content: 'stable-status',
            toolCallId: null,
            toolName: null,
            attributes: const {},
          ).toJson(),
        ),
      );
      source.add(
        _semanticEvent('part', {
          ..._activityPart(MessagePartKind.toolCall).toJson(),
          'sequence': 1,
        }),
      );
      source.add(
        _semanticEvent(
          'part',
          MessagePart(
            partId: 'result',
            sequence: 2,
            kind: MessagePartKind.toolResult,
            content: 'done',
            toolCallId: 'call-1',
            toolName: 'read_file',
            attributes: const {},
          ).toJson(),
        ),
      );
      source.add(
        _semanticEvent(
          'part',
          MessagePart(
            partId: 'thinking',
            sequence: 3,
            kind: MessagePartKind.thinking,
            content: 'local-thinking',
            toolCallId: null,
            toolName: null,
            attributes: const {},
          ).toJson(),
        ),
      );
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      await tester.pump();
      final groups = grouper.builds;
      final stable = statusBuilds;
      final before = thinkingBuilds;
      final row = tester.widget<ToolCallRow>(find.byType(ToolCallRow));
      for (var frame = 0; frame < 5; frame++) {
        source.add(
          _semanticEvent('text_delta', {
            'partId': 'thinking',
            'kind': 'thinking',
            'text': ' next',
          }),
        );
        await tester.pump();
        await tester.pump(markdownStreamRenderInterval);
      }
      expect(thinkingBuilds, greaterThan(before));
      expect(statusBuilds, stable);
      expect(grouper.builds, groups);
      expect(tester.widget<ToolCallRow>(find.byType(ToolCallRow)), same(row));
      await tester.pumpWidget(const SizedBox.shrink());
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'collapsed groups mount no rows and defer large argument formatting until details open',
    (tester) async {
      final arguments = _CountingArguments({
        'text': ToolArgumentValue.string(text: 'large payload ' * 10000),
      });
      final parts = [
        MessagePart(
          partId: 'call',
          sequence: 0,
          kind: MessagePartKind.toolCall,
          content: '',
          toolCallId: 'call',
          toolName: 'read_file',
          attributes: const {},
          arguments: ToolCallArguments(values: arguments),
        ),
        MessagePart(
          partId: 'result',
          sequence: 1,
          kind: MessagePartKind.toolResult,
          content: 'done',
          toolCallId: 'call',
          toolName: 'read_file',
          attributes: const {},
        ),
      ];
      await tester.pumpWidget(
        _messagePartApp(
          parts,
          locale: const Locale('zh'),
          nodeGrouper: const ThinkToolsXmlNodeGrouper(
            showThinkingProcess: true,
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byType(ToolCallRow), findsNothing);
      expect(find.byType(ToolInlineDetailSurface), findsNothing);
      expect(arguments.entryReads, 0);
      await tester.tap(find.text('已完成 · 1 次调用'));
      await tester.pumpAndSettle();
      expect(find.byType(ToolCallRow), findsOneWidget);
      expect(
        arguments.entryReads,
        0,
        reason:
            'even the visible row header must not format the entire payload',
      );
      await tester.tap(find.text('read_file'));
      await tester.pumpAndSettle();
      expect(
        arguments.entryReads,
        0,
        reason: 'the parameter section remains folded inside the open row',
      );
      final parameters = tester.widget<ToolInlineDetailSurface>(
        find.byType(ToolInlineDetailSurface).first,
      );
      await tester.tap(find.text(parameters.title));
      await tester.pumpAndSettle();
      expect(arguments.entryReads, greaterThan(0));
      await tester.tap(find.text('已完成 · 1 次调用'));
      await tester.pumpAndSettle();
      expect(find.byType(ToolCallRow), findsNothing);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('collapsed thinking never splits or mounts its Markdown body', (
    tester,
  ) async {
    var splits = 0;
    Future<List<MarkdownStreamEvent>> split(String content) {
      splits++;
      return _splitMarkdownContent(content);
    }

    final part = MessagePart(
      partId: 'thinking',
      sequence: 0,
      kind: MessagePartKind.thinking,
      content: 'long thought ' * 1000,
      toolCallId: null,
      toolName: null,
      attributes: const {},
    );
    await tester.pumpWidget(
      _messagePartApp(
        [part],
        locale: const Locale('en'),
        nodeGrouper: const NoopMarkdownNodeGrouper(),
        splitMarkdownContent: split,
      ),
    );
    await tester.pumpAndSettle();
    expect(splits, 0);
    expect(find.byType(StreamMarkdownRenderer), findsNothing);
    await tester.tap(find.text('Thinking Process').first);
    await tester.pumpAndSettle();
    expect(splits, 1);
    await tester.tap(find.text('Thinking Process').first);
    await tester.pumpAndSettle();
    expect(find.byType(StreamMarkdownRenderer), findsNothing);
    expect(splits, 1);
    await tester.pumpWidget(const SizedBox.shrink());
  });
  for (final kind in [
    MessagePartKind.thinking,
    MessagePartKind.status,
    MessagePartKind.toolCall,
  ]) {
    testWidgets('live ${kind.name} retains the shared 800ms node fade', (
      tester,
    ) async {
      final source = StreamController<MarkdownStreamEvent>();
      addTearDown(source.close);
      await tester.pumpWidget(
        _messagePartApp(
          const [],
          contentStream: source.stream,
          nodeGrouper: const NoopMarkdownNodeGrouper(),
        ),
      );
      final part = _activityPart(kind);
      source.add(_semanticEvent('part', part.toJson()));
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      final surface = kind == MessagePartKind.toolCall
          ? find.byType(ToolCallRow)
          : find.byType(SemanticMessagePart);
      final fade = find
          .ancestor(of: surface, matching: find.byType(FadeTransition))
          .first;
      expect(tester.widget<FadeTransition>(fade).opacity.value, 0);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(
        tester.widget<FadeTransition>(fade).opacity.value,
        closeTo(0.5, 0.02),
      );
      await tester.pump(const Duration(milliseconds: 400));
      expect(tester.widget<FadeTransition>(fade).opacity.value, 1);
      source.add(_semanticEvent('part', part.toJson()));
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      expect(
        tester.widget<FadeTransition>(fade).opacity.value,
        1,
        reason: 'updates must not replay the entrance',
      );
      await tester.pumpWidget(
        _messagePartApp([part], nodeGrouper: const NoopMarkdownNodeGrouper()),
      );
      expect(
        tester.widget<FadeTransition>(fade).opacity.value,
        1,
        reason: 'publishing history must preserve visibility',
      );
      await tester.pumpWidget(const SizedBox.shrink());
      expect(tester.takeException(), isNull);
    });
  }

  for (final (ending, override) in <(String, bool?)>[
    ('answer', null),
    ('completed', null),
    ('error', null),
    ('closed', null),
    ('completed', false),
    ('completed', true),
  ]) {
    testWidgets('group disclosure between parts: $ending / $override', (
      tester,
    ) async {
      final source = StreamController<MarkdownStreamEvent>();
      addTearDown(source.close);
      await tester.pumpWidget(
        _messagePartApp(
          const [],
          contentStream: source.stream,
          nodeGrouper: const ThinkToolsXmlNodeGrouper(
            showThinkingProcess: true,
          ),
        ),
      );

      /// Lets frame batching and disclosure animations finish between events.
      Future<void> publish(MarkdownStreamEvent event) async {
        source.add(event);
        await tester.pump();
        await tester.pump(markdownStreamRenderInterval);
        await tester.pump(const Duration(milliseconds: 300));
      }

      for (var round = 0; round < 3; round++) {
        final thinkingId = 'thinking-$round';
        await publish(
          _semanticEvent('part', {
            ..._activityPart(MessagePartKind.thinking).toJson(),
            'partId': thinkingId,
            'sequence': round * 3,
          }),
        );
        if (override == true || round == 0) {
          expect(find.byType(StreamingCursor), findsOneWidget);
        }
        await publish(
          MarkdownStreamEvent.fromJson({
            ..._markdownEvent('completed').toJson(),
            'chatId': thinkingId,
          }),
        );
        expect(find.byType(StreamingCursor), findsNothing);
        if (round > 0) {
          expect(find.textContaining('Executing'), findsOneWidget);
          expect(
            find.byType(ToolCallRow),
            override != true ? findsNothing : findsNWidgets(round),
          );
        }
        await publish(
          _semanticEvent('part', {
            ..._activityPart(MessagePartKind.toolCall).toJson(),
            'partId': 'call-$round',
            'toolCallId': 'call-$round',
            'sequence': round * 3 + 1,
          }),
        );
        if (round == 0) {
          expect(find.byType(ToolCallRow), findsNothing);
          if (override != null) {
            await tester.tap(find.textContaining('Executing').first);
            await tester.pump();
            final fade = find
                .ancestor(
                  of: find.byType(CustomScrollView),
                  matching: find.byType(FadeTransition),
                )
                .first;
            expect(
              tester.widget<FadeTransition>(fade).opacity.value,
              lessThan(1),
            );
            await tester.pump(const Duration(milliseconds: 800));
            expect(tester.widget<FadeTransition>(fade).opacity.value, 1);
            if (!override) {
              await tester.tap(find.textContaining('Executing').first);
              await tester.pump(const Duration(milliseconds: 300));
            }
          }
        }
        final row = find.byType(ToolCallRow).last;
        final rowState = override != true ? null : tester.state(row);
        if (override == true) {
          expect(tester.widget<ToolCallRow>(row).isStreaming, isTrue);
        }
        await publish(
          _semanticEvent('part', {
            ..._activityPart(MessagePartKind.toolCall).toJson(),
            'kind': 'tool_result',
            'partId': 'result-$round',
            'toolCallId': 'call-$round',
            'sequence': round * 3 + 2,
            'content': 'done',
          }),
        );
        expect(find.textContaining('Executing'), findsOneWidget);
        expect(find.textContaining('Completed'), findsNothing);
        expect(
          find.byType(ToolCallRow),
          override != true ? findsNothing : findsNWidgets(round + 1),
        );
        if (override == true) {
          expect(tester.state(row), same(rowState));
          expect(tester.widget<ToolCallRow>(row).isStreaming, isFalse);
          expect(
            tester.widget<ToolCallRow>(row).presentation.isSuccess,
            isTrue,
            reason: 'XML results without status denote success',
          );
        }
        expect(find.byType(StreamingCursor), findsNothing);
      }
      if (ending == 'closed') {
        await tester.runAsync(() => source.close());
      } else {
        await publish(
          ending == 'answer'
              ? _semanticEvent('text_delta', {
                  'partId': 'answer',
                  'kind': 'markdown',
                  'text': 'answer',
                })
              : _markdownEvent(ending),
        );
      }
      await tester.pumpAndSettle();
      expect(find.textContaining('Executing'), findsNothing);
      expect(find.textContaining('Completed'), findsOneWidget);
      expect(
        find.byType(ToolCallRow),
        override == true ? findsNWidgets(3) : findsNothing,
      );
      await tester.pumpWidget(const SizedBox.shrink());
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('late earlier activity keeps the live group in sequence order', (
    tester,
  ) async {
    final source = StreamController<MarkdownStreamEvent>();
    addTearDown(source.close);
    await tester.pumpWidget(
      _messagePartApp(
        const [],
        contentStream: source.stream,
        nodeGrouper: const ThinkToolsXmlNodeGrouper(showThinkingProcess: true),
      ),
    );

    // Some producers announce the tool before flushing the preceding think
    // part. Arrival order must not make the active group appear completed.
    source.add(
      _semanticEvent('part', {
        ..._activityPart(MessagePartKind.toolCall).toJson(),
        'partId': 'tool',
        'sequence': 1,
      }),
    );
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);
    expect(find.textContaining('Executing'), findsOneWidget);

    source.add(
      _semanticEvent('part', {
        ..._activityPart(MessagePartKind.thinking).toJson(),
        'partId': 'thinking',
        'sequence': 0,
      }),
    );
    await tester.pump();
    await tester.pump(markdownStreamRenderInterval);

    expect(find.textContaining('Executing'), findsOneWidget);
    expect(find.textContaining('1 thinking · 1 call'), findsOneWidget);
    expect(find.textContaining('Completed'), findsNothing);
    await tester.pumpWidget(const SizedBox.shrink());
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'thinking stops its live animation when the answer starts or fails',
    (tester) async {
      final source = StreamController<MarkdownStreamEvent>();
      addTearDown(source.close);
      await tester.pumpWidget(
        _messagePartApp(
          const [],
          contentStream: source.stream,
          nodeGrouper: const NoopMarkdownNodeGrouper(),
        ),
      );
      source.add(
        _semanticEvent(
          'part',
          _activityPart(MessagePartKind.thinking).toJson(),
        ),
      );
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      expect(
        tester
            .widget<SemanticMessagePart>(find.byType(SemanticMessagePart))
            .isStreaming,
        isTrue,
      );
      source.add(
        _semanticEvent('text_delta', {
          'partId': 'answer',
          'kind': 'markdown',
          'text': 'answer',
        }),
      );
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      expect(
        tester
            .widget<SemanticMessagePart>(find.byType(SemanticMessagePart))
            .isStreaming,
        isFalse,
      );
      source.add(_markdownEvent('error', value: 'request rejected'));
      await tester.pumpAndSettle();
      expect(find.byType(StreamingCursor), findsNothing);
      expect(find.textContaining('request rejected'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  for (final showThinking in [true, false]) {
    testWidgets(
      'closing embedded thinking keeps the answer streaming (show=$showThinking)',
      (tester) async {
        final source = StreamController<MarkdownStreamEvent>();
        addTearDown(source.close);
        const part = MessagePart(
          partId: 'answer',
          sequence: 0,
          kind: MessagePartKind.markdown,
          content: '<think>plan</think>\n\nVisible answer',
          toolCallId: null,
          toolName: null,
          attributes: {},
        );
        final grouper = ThinkToolsXmlNodeGrouper(
          showThinkingProcess: showThinking,
        );
        await tester.pumpWidget(
          _messagePartApp(
            const [],
            contentStream: source.stream,
            showThinkingProcess: showThinking,
            nodeGrouper: grouper,
          ),
        );
        source.add(_semanticEvent('part', part.toJson()));
        for (final event in await splitMarkdownEventFixture(part.content)) {
          source.add(
            MarkdownStreamEvent.fromJson({
              ...event.toJson(),
              'chatId': part.partId,
            }),
          );
          if (event.eventType == 'markdownBlockEnd' &&
              event.xml?.tagName == 'think') {
            source.add(
              MarkdownStreamEvent.fromJson({
                'chatId': part.partId,
                'type': 'completed',
                'parentBlockId': event.blockId,
              }),
            );
          }
        }
        await tester.pump();
        await tester.pump(markdownStreamRenderInterval);
        await tester.pumpAndSettle();
        final answer = find.textContaining(
          'Visible answer',
          findRichText: true,
        );
        expect(answer, findsOneWidget);
        expect(
          find.byIcon(Icons.psychology_outlined),
          showThinking ? findsOneWidget : findsNothing,
        );
        await tester.pumpWidget(
          _messagePartApp(
            const [part],
            showThinkingProcess: showThinking,
            nodeGrouper: grouper,
          ),
        );
        await tester.pumpAndSettle();
        expect(answer, findsOneWidget);
      },
    );
  }

  testWidgets(
    'embedded XML still obeys hidden-thinking and expansion preferences',
    (tester) async {
      final part = MessagePart(
        partId: 'xml',
        sequence: 0,
        kind: MessagePartKind.markdown,
        content: '<think>hidden reasoning</think>',
        toolCallId: null,
        toolName: null,
        attributes: const {},
      );
      await tester.pumpWidget(
        _messagePartApp(
          [part],
          showThinkingProcess: false,
          nodeGrouper: const NoopMarkdownNodeGrouper(),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('hidden reasoning'), findsNothing);
      await tester.pumpWidget(
        _messagePartApp(
          [part],
          showThinkingProcess: true,
          initialThinkingExpanded: true,
          nodeGrouper: const NoopMarkdownNodeGrouper(),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('hidden reasoning', findRichText: true), findsOneWidget);
      expect(
        tester
            .widget<CustomXmlRenderer>(find.byType(CustomXmlRenderer))
            .initialThinkingExpanded,
        isTrue,
      );
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'Markdown reveal survives the final persisted snapshot and forwards XML preferences',
    (tester) async {
      final source = StreamController<MarkdownStreamEvent>();
      addTearDown(source.close);
      final part = MessagePart(
        partId: 'answer',
        sequence: 0,
        kind: MessagePartKind.markdown,
        content: semanticMarkdownInlineSource,
        toolCallId: null,
        toolName: null,
        attributes: const {},
      );
      await tester.pumpWidget(
        _messagePartApp(
          const [],
          contentStream: source.stream,
          nodeGrouper: const NoopMarkdownNodeGrouper(),
          showThinkingProcess: false,
          splitMarkdownContent: splitSemanticMarkdownFixture,
        ),
      );
      source.add(_semanticEvent('part', part.toJson()));
      for (final event in semanticMarkdownEvents(
        semanticMarkdownInlineSource,
      )) {
        if (event.eventType == 'completed' ||
            event.eventType == 'markdownBlockEnd') {
          continue;
        }
        source.add(
          MarkdownStreamEvent.fromJson({...event.toJson(), 'chatId': 'answer'}),
        );
      }
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      final renderer = find.byKey(const ValueKey<String>('answer'));
      final rendered = tester.widget<StreamMarkdownRenderer>(renderer);
      expect(rendered.showThinkingProcess, isFalse);
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      expect(find.byType(MarkdownTextReveal), findsWidgets);
      source.add(
        _semanticEvent('part', {
          ..._activityPart(MessagePartKind.toolCall).toJson(),
          'sequence': 1,
        }),
      );
      await tester.pump();
      await tester.pump(markdownStreamRenderInterval);
      expect(
        tester.widget<StreamMarkdownRenderer>(renderer).isStreaming,
        isFalse,
      );
      expect(
        find.descendant(of: renderer, matching: find.byType(StreamingCursor)),
        findsNothing,
        reason:
            'an earlier Markdown block must release its cursor before the message completes',
      );
      final state = tester.state(renderer);
      final retainedStream = rendered.contentStream;
      source.add(_markdownEvent('completed'));
      await tester.pumpAndSettle();
      await tester.pumpWidget(
        _messagePartApp(
          [part],
          nodeGrouper: const NoopMarkdownNodeGrouper(),
          showThinkingProcess: false,
          splitMarkdownContent: splitSemanticMarkdownFixture,
        ),
      );
      await tester.pumpAndSettle();
      expect(tester.state(renderer), same(state));
      expect(
        tester.widget<StreamMarkdownRenderer>(renderer).contentStream,
        same(retainedStream),
      );
      expect(find.byType(MarkdownTextReveal), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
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
          '<content>before</content>after</content><error>literal</error>'
          '<tool_result>nested</tool_result></tool>&quot;&gt;&amp;';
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

  testWidgets('provider replay data never enters visible Markdown', (
    tester,
  ) async {
    await tester.pumpWidget(
      _messagePartApp([
        MessagePart(
          partId: 'body',
          sequence: 0,
          kind: MessagePartKind.markdown,
          content: 'visible answer',
          toolCallId: null,
          toolName: null,
          attributes: const {},
          providerData: const MessageProviderData(
            geminiThoughtSignature: 'PRIVATE-SIGNATURE',
            responsesReasoning: [
              ResponseReasoning(
                reasoningId: 'r1',
                encryptedContent: 'PRIVATE-REASONING',
              ),
            ],
          ),
        ),
      ], nodeGrouper: const NoopMarkdownNodeGrouper()),
    );
    await tester.pumpAndSettle();
    expect(
      tester
          .widget<StreamMarkdownRenderer>(find.byType(StreamMarkdownRenderer))
          .content,
      'visible answer',
    );
    expect(find.textContaining('PRIVATE-'), findsNothing);
    expect(tester.takeException(), isNull);
  });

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
          _activityPart(MessagePartKind.thinking),
          MessagePart.fromJson({
            ..._activityPart(MessagePartKind.toolCall).toJson(),
            'partId': 'tool-call-1',
            'sequence': 1,
          }),
          MessagePart.fromJson({
            ..._activityPart(MessagePartKind.toolCall).toJson(),
            'partId': 'tool-result-1',
            'sequence': 2,
            'kind': 'tool_result',
            'content': '03:08 AM',
            'attributes': <String, String>{
              'status': 'SUCCESS',
              'display': '{"label":{"en":"Edit"},"resultRenderer":"fileDiff"}',
            },
          }),
          MessagePart.fromJson({
            ..._activityPart(MessagePartKind.thinking).toJson(),
            'partId': 'thinking-2',
            'sequence': 3,
          }),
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

  testWidgets(
    'live expansion keeps rows mounted between calls until the answer starts',
    (tester) async {
      final mode = UserPreferencesManager.toolDisplayMode;
      addTearDown(() => mode.value = ToolDisplayMode.standard);
      final source = StreamController<MarkdownStreamEvent>();
      addTearDown(source.close);
      await tester.pumpWidget(_toolDisplayApp(const [], stream: source.stream));

      /// Publishes a real tool part and advances the renderer and disclosure frames.
      Future<void> publish(MessagePart part) async {
        source.add(_semanticEvent('part', part.toJson()));
        await tester.pump();
        await tester.pump(markdownStreamRenderInterval);
        await tester.pump(const Duration(milliseconds: 300));
        await tester.pump();
      }

      final call = _activityPart(MessagePartKind.toolCall);
      await publish(call);
      expect(find.byType(ToolCallRow), findsNothing);
      mode.value = ToolDisplayMode.whileRunning;
      await tester.pump();
      expect(find.byType(ToolCallRow), findsOneWidget);
      final rows = find.byType(ToolCallRow);
      final firstRow = tester.state(rows.first);
      await publish(_toolResult);
      expect(tester.state(rows.first), same(firstRow));
      expect(tester.widget<ToolCallRow>(rows.first).isStreaming, isFalse);
      expect(find.textContaining('Executing'), findsOneWidget);
      await publish(
        MessagePart.fromJson({
          ...call.toJson(),
          'partId': 'next',
          'toolCallId': 'call-2',
          'sequence': 3,
        }),
      );
      expect(rows, findsNWidgets(2));
      expect(tester.state(rows.first), same(firstRow));
      mode.value = ToolDisplayMode.standard;
      await tester.pump();
      expect(rows, findsNothing);
      mode.value = ToolDisplayMode.whileRunning;
      await tester.pump();
      await publish(
        MessagePart.fromJson({
          ..._toolResult.toJson(),
          'partId': 'receipt-2',
          'toolCallId': 'call-2',
          'sequence': 4,
        }),
      );
      expect(rows, findsNWidgets(2));
      await publish(
        MessagePart.fromJson({
          ..._activityPart(MessagePartKind.markdown).toJson(),
          'partId': 'answer',
          'sequence': 5,
        }),
      );
      expect(rows, findsNothing);
      expect(find.textContaining('Completed'), findsOneWidget);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    'one transcript switches between linear, flat and time-only activity',
    (tester) async {
      final mode = UserPreferencesManager.toolDisplayMode;
      addTearDown(() => mode.value = ToolDisplayMode.standard);
      final intro = _activityPart(MessagePartKind.markdown);
      await tester.pumpWidget(
        _toolDisplayApp([
          intro,
          MessagePart.fromJson({
            ..._activityPart(MessagePartKind.toolCall).toJson(),
            'partId': 'call',
            'sequence': 1,
            'arguments': ToolCallArguments(
              values: {'path': ToolArgumentValue.string(text: 'test.md')},
            ).toJson(),
          }),
          _toolResult,
          const MessagePart(
            partId: 'edit',
            sequence: 3,
            kind: MessagePartKind.toolCall,
            toolName: 'apply_file',
            toolCallId: 'call-2',
            content: '',
            arguments: ToolCallArguments(values: {}),
            attributes: {
              'display': '{"label":{"en":"Edit"},"resultRenderer":"fileDiff"}',
            },
          ),
          const MessagePart(
            partId: 'edit-result',
            sequence: 4,
            kind: MessagePartKind.toolResult,
            toolName: 'apply_file',
            toolCallId: 'call-2',
            content:
                '<file-diff path="test.md" details="updated">+line</file-diff>',
            attributes: {},
          ),
          MessagePart.fromJson({
            ...intro.toJson(),
            'partId': 'final',
            'sequence': 5,
            'content': 'Final reply',
          }),
        ]),
      );
      await tester.pumpAndSettle();
      final before = find.text('planning', findRichText: true);
      final answer = find.text('Final reply', findRichText: true);
      expect(before, findsOneWidget);
      expect(answer, findsOneWidget);
      expect(find.byType(ToolCallRow), findsNothing);
      mode.value = ToolDisplayMode.detailed;
      await tester.pumpAndSettle();
      expect(find.byIcon(Icons.keyboard_arrow_right), findsNothing);
      expect(find.byType(ToolCallRow), findsNWidgets(2));
      expect(find.text('read_file'), findsOneWidget);
      expect(find.text('Edit'), findsOneWidget);
      expect(find.byType(ToolInlineDetailSurface), findsNothing);
      expect(find.byType(FileDiffDisplay), findsNothing);
      await tester.tap(find.text('read_file'));
      await tester.pumpAndSettle();
      expect(find.text('tool output'), findsOneWidget);
      expect(find.textContaining('path: test.md'), findsNothing);
      final parameters = tester.widget<ToolInlineDetailSurface>(
        find.byType(ToolInlineDetailSurface).first,
      );
      await tester.tap(find.text(parameters.title));
      await tester.pumpAndSettle();
      expect(find.textContaining('path: test.md'), findsOneWidget);
      expect(find.byType(FileDiffDisplay), findsNothing);
      mode.value = ToolDisplayMode.minimal;
      await tester.pumpAndSettle();
      expect(find.text('42s'), findsOneWidget);
      expect(find.textContaining('Completed'), findsNothing);
      expect(before, findsNothing);
      expect(find.byType(ToolCallRow), findsNothing);
      expect(answer, findsOneWidget);
      await tester.tap(find.text('42s'));
      await tester.pumpAndSettle();
      expect(before, findsOneWidget);
      expect(find.byType(ToolCallRow), findsNWidgets(2));
      expect(answer, findsOneWidget);
    },
  );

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
}

const _toolResult = MessagePart(
  partId: 'receipt',
  sequence: 2,
  kind: MessagePartKind.toolResult,
  content: 'tool output',
  toolCallId: 'call-1',
  toolName: 'read_file',
  attributes: {},
);

/// Uses the same preference binding as both chat styles for live and persisted replies.
Widget _toolDisplayApp(
  List<MessagePart> parts, {
  Stream<MarkdownStreamEvent>? stream,
}) => MaterialApp(
  localizationsDelegates: AppLocalizations.localizationsDelegates,
  supportedLocales: AppLocalizations.supportedLocales,
  home: Scaffold(
    body: SingleChildScrollView(
      child: buildAssistantMessageContent(
        message: ChatMessage(
          sender: 'ai',
          parts: parts,
          timestamp: 1000,
          roleName: '',
          pluginExtensions: const {},
          selectedVariantIndex: 0,
          variantCount: 1,
          provider: '',
          modelName: '',
          inputTokens: 0,
          outputTokens: 0,
          cachedInputTokens: 0,
          sentAt: 1000,
          outputDurationMs: stream == null ? 42000 : 0,
          waitDurationMs: 0,
          completedAt: stream == null ? 43000 : 0,
          displayMode: ChatMessageDisplayMode.normal,
          isFavorite: false,
          contentStream: stream,
        ),
        rendererId: 'tool-display',
        textColor: Colors.black,
        backgroundColor: Colors.white,
        showThinkingProcess: true,
        streamState: StreamMarkdownRendererState(),
        splitMarkdownContent: _splitMarkdownContent,
        markdownTypography: const TextStyle(),
      ),
    ),
  ),
);

/// Wraps structured parts in the localized Material test surface.
Widget _messagePartApp(
  List<MessagePart> parts, {
  Locale? locale,
  Stream<Object>? contentStream,
  bool showThinkingProcess = true,
  bool initialThinkingExpanded = false,
  required MarkdownNodeGrouper nodeGrouper,
  MarkdownNodeMergeRender mergeRender = const NoopMarkdownNodeMergeRender(),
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
        showThinkingProcess: showThinkingProcess,
        initialThinkingExpanded: initialThinkingExpanded,
        streamState: StreamMarkdownRendererState(),
        splitMarkdownContent: splitMarkdownContent,
        nodeGrouper: nodeGrouper,
        mergeRender: mergeRender,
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

/// Counts layout passes separately from the changing part's own subtree.
class _CountingGrouper extends NoopMarkdownNodeGrouper {
  int builds = 0;

  /// Records message layout work while retaining ordinary grouping behavior.
  @override
  List<MarkdownGroupedItem> group(
    List<MarkdownNodeStable> nodes,
    String rendererId,
  ) {
    builds++;
    return super.group(nodes, rendererId);
  }
}

/// Measures full argument enumeration without changing its typed values.
class _CountingArguments extends MapBase<String, ToolArgumentValue> {
  /// Wraps typed arguments without enumerating their values.
  _CountingArguments(this.data);
  final Map<String, ToolArgumentValue> data;
  int entryReads = 0;

  /// Records full payload traversal separately from cheap presence checks.
  @override
  Iterable<MapEntry<String, ToolArgumentValue>> get entries {
    entryReads++;
    return data.entries;
  }

  /// Reads a value without counting a full payload traversal.
  @override
  ToolArgumentValue? operator [](Object? key) => data[key];

  /// Preserves ordinary map writes for the counting fixture.
  @override
  void operator []=(String key, ToolArgumentValue value) => data[key] = value;

  /// Clears the wrapped fixture values.
  @override
  void clear() => data.clear();

  /// Exposes keys without traversing parameter values.
  @override
  Iterable<String> get keys => data.keys;

  /// Removes a wrapped fixture value.
  @override
  ToolArgumentValue? remove(Object? key) => data.remove(key);
}

/// Supplies distinct identities for interleaved reply steps and their results.
MessagePart _minimalPart(
  int sequence,
  MessagePartKind kind, {
  String? call,
  String text = '',
  Map<String, String> attributes = const {},
}) => MessagePart(
  partId: 'part-$sequence',
  sequence: sequence,
  kind: kind,
  content: text,
  toolCallId: call,
  toolName: call == null ? null : 'read_file',
  attributes: attributes,
  arguments: kind == MessagePartKind.toolCall
      ? const ToolCallArguments(values: {})
      : null,
);

/// Builds activity identities for live-versus-history presentation checks.
MessagePart _activityPart(MessagePartKind kind) => MessagePart(
  partId: 'activity',
  sequence: 0,
  kind: kind,
  content: kind == MessagePartKind.toolCall ? '' : 'planning',
  toolCallId: kind == MessagePartKind.toolCall ? 'call-1' : null,
  toolName: kind == MessagePartKind.toolCall ? 'read_file' : null,
  attributes: const {},
  arguments: kind == MessagePartKind.toolCall
      ? const ToolCallArguments(values: {})
      : null,
);
