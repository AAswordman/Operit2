import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/markdown/MarkdownNodeGrouper.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';
import 'package:operit2/ui/common/markdown/StreamMarkdownRendererState.dart';

/// Verifies nested event ownership and renderer-local parsing failures.
void main() {
  setUpAll(ClientLogger.initialize);

  test(
    'replay compacts text runs without changing live events or rollback',
    () async {
      final replay = ReplayMarkdownEventStream();
      final live = replay.stream.toList();
      final events = [
        _event('markdownBlockStart', blockId: 1),
        _event('markdownInlineStart', blockId: 1, inlineId: 1),
        for (var index = 0; index < 5000; index++) ...[
          _event('chunk', value: '中文'),
          _event('markdownInlineChunk', blockId: 1, inlineId: 1, value: '中文'),
        ],
      ];
      events.forEach(replay.add);
      expect(replay.history, hasLength(4));
      final boundary = [
        _event('savepoint', id: 's'),
        _event(
          'markdownInlineChunk',
          blockId: 1,
          inlineId: 1,
          value: 'discard',
        ),
        _event('rollback', id: 's'),
        for (final text in ['\r', '\n', 'kept', '\uD800', '\uDC00'])
          _event('markdownInlineChunk', blockId: 1, inlineId: 1, value: text),
        _event('completed'),
      ];
      boundary.forEach(replay.add);
      replay.close();
      final original = await live;
      expect(original, [...events, ...boundary]);

      /// Compares actual parser state for a live subscription and a late reader.
      (String, String) parse(List<Object> source) {
        final state = StreamMarkdownRendererState();
        source.forEach(state.applyEvent);
        return (
          state.collectedContent.toString(),
          state.nodes.single.children.single.content.toString(),
        );
      }

      final restored = parse(await replay.stream.toList());
      expect(restored, parse(original));
      expect(restored.$1, '中文' * 5000);
      expect(restored.$2, endsWith('kept��'));
    },
  );

  testWidgets('ordinary XML updates locally and switches sources on rollback', (
    tester,
  ) async {
    final controller = StreamController<Object>.broadcast();
    final state = StreamMarkdownRendererState();
    await tester.pumpWidget(
      _surface(state: state, stream: controller.stream, split: (_) async => []),
    );

    void append(String value) => controller.add(
      _event(
        'markdownBlockChunk',
        blockId: 1,
        value: value,
        xml: _metadata('note'),
      ),
    );

    controller.add(
      _event('markdownBlockStart', blockId: 1, nodeType: 'XmlBlock'),
    );
    append('<note>start');
    controller.add(_event('savepoint', id: 'note-start'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 250));
    final snapshot = state.renderNodes.single;
    expect(snapshot.content, isEmpty);

    append(' appended');
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 250));
    expect(find.text('start appended'), findsOneWidget);
    expect(state.renderNodes.single, same(snapshot));

    append(' discarded');
    controller.add(_event('rollback', id: 'note-start'));
    append(' restored</note>');
    controller.add(
      _event(
        'markdownBlockEnd',
        blockId: 1,
        xml: _metadata('note', body: 'start restored', closed: true),
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 250));
    expect(find.text('start restored'), findsOneWidget);
    expect(state.renderNodes.single.content, '<note>start restored</note>');
    await tester.pumpWidget(const SizedBox());
    await controller.close();
  });

  testWidgets('expanded thinking deltas reuse the outer XML snapshot', (
    tester,
  ) async {
    final controller = StreamController<Object>.broadcast();
    final state = StreamMarkdownRendererState();
    await tester.pumpWidget(
      _surface(state: state, stream: controller.stream, split: (_) async => []),
    );
    controller.add(
      _event('markdownBlockStart', blockId: 1, nodeType: 'XmlBlock'),
    );
    controller.add(
      _event(
        'markdownBlockChunk',
        blockId: 1,
        value: '<think>outer body:',
        xml: _metadata('think'),
      ),
    );
    for (final event in _nestedEvents().skip(2).take(3)) {
      controller.add(event);
    }
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 250));
    final header = find.byIcon(Icons.psychology_outlined);
    await tester.tap(header);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 250));
    final snapshot = state.renderNodes.single;

    final addition = '${' long streaming text' * 320} latest thought';
    controller.add(_event('chunk', value: addition));
    controller.add(
      _event(
        'markdownInlineChunk',
        blockId: 2,
        inlineId: 1,
        parent: 1,
        value: addition,
      ),
    );
    controller.add(
      _event(
        'markdownBlockChunk',
        blockId: 1,
        value: addition,
        xml: _metadata('think'),
      ),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 250));
    expect(state.renderNodes.single, same(snapshot));
    expect(
      find.textContaining('latest thought', findRichText: true),
      findsWidgets,
    );
    await tester.pump();
    final position = tester
        .widget<ListView>(find.byType(ListView))
        .controller!
        .position;
    expect(position.maxScrollExtent, greaterThan(0));
    expect(position.pixels, position.maxScrollExtent);

    // Only the viewport and its cache should mount Markdown paragraphs.
    for (var id = 3; id <= 102; id++) {
      controller.add(_event('markdownBlockStart', blockId: id, parent: 1));
      controller.add(
        _event('markdownInlineStart', blockId: id, inlineId: 1, parent: 1),
      );
      controller.add(
        _event(
          'markdownInlineChunk',
          blockId: id,
          inlineId: 1,
          parent: 1,
          value: 'paragraph $id.',
        ),
      );
      controller.add(_event('markdownBlockEnd', blockId: id, parent: 1));
    }
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 250));
    await tester.pump();
    await tester.pump();
    expect(
      find.textContaining('paragraph 102.', findRichText: true),
      findsWidgets,
    );
    expect(
      find.textContaining('paragraph 50.', findRichText: true),
      findsNothing,
    );
    position.jumpTo(0);
    await tester.pump();
    expect(
      find.textContaining('latest thought', findRichText: true),
      findsWidgets,
    );
    expect(
      find.textContaining('paragraph 102.', findRichText: true),
      findsNothing,
    );

    await tester.tap(header);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 250));
    expect(
      find.text(addition.substring(addition.length - 1000)),
      findsOneWidget,
    );
    await tester.pumpWidget(const SizedBox());
    await controller.close();
  });

  for (final live in [false, true]) {
    testWidgets('routes nested thinking events for live=$live', (tester) async {
      final controller = StreamController<Object>.broadcast();
      final state = StreamMarkdownRendererState();
      final events = _nestedEvents();
      await tester.pumpWidget(
        _surface(
          state: state,
          stream: live ? controller.stream : null,
          split: (_) async => [...events, _event('completed')],
        ),
      );
      if (live) controller.addStream(Stream.fromIterable(events));
      if (live) {
        for (var i = 0; i < 5; i++) {
          await tester.pump(const Duration(milliseconds: 250));
        }
      } else {
        await tester.pumpAndSettle();
      }

      expect(tester.takeException(), isNull);
      expect(state.streamParsingCompletedSuccessfully, !live);
      final outer = state.nodes.first;
      expect(outer.type, MarkdownNodeType.xmlBlock);
      expect(outer.xmlTagName, 'think');
      expect(outer.xmlIsClosed, isFalse);
      if (live) {
        // Thinking panels start collapsed; expand both levels to exercise
        // replay into child renderers that subscribe after events arrived.
        final thinkingHeaders = find.byIcon(Icons.psychology_outlined);
        await tester.tap(thinkingHeaders.first);
        for (var i = 0; i < 6; i++) {
          await tester.pump(const Duration(milliseconds: 250));
        }
        await tester.tap(thinkingHeaders.last);
        for (var i = 0; i < 6; i++) {
          await tester.pump(const Duration(milliseconds: 250));
        }
        final renderers = tester.widgetList<StreamMarkdownRenderer>(
          find.byType(StreamMarkdownRenderer),
        );
        expect(renderers.length, greaterThanOrEqualTo(3));
        expect(
          find.textContaining('inner body', findRichText: true),
          findsWidgets,
        );
        expect(find.textContaining('read_file'), findsWidgets);
        controller.add(_event('completed'));
        await tester.pumpAndSettle();
        expect(state.streamParsingCompletedSuccessfully, isTrue);
        expect(tester.takeException(), isNull);
      }
      await tester.pumpWidget(const SizedBox());
      await controller.close();
    });
  }

  for (final live in [false, true]) {
    testWidgets('contains missing XML parent 21 for live=$live', (
      tester,
    ) async {
      final controller = StreamController<Object>.broadcast();
      final state = StreamMarkdownRendererState();
      var errors = 0;
      final events = [
        _event('chunk', value: 'retained source'),
        _event('chunk', parent: 21, value: 'orphaned thinking body'),
      ];
      await tester.pumpWidget(
        _surface(
          state: state,
          stream: live ? controller.stream : null,
          split: (_) async => events,
          onError: () => errors++,
        ),
      );
      if (live) await controller.addStream(Stream.fromIterable(events));
      await tester.pumpAndSettle();

      expect(tester.takeException(), isNull);
      expect(errors, 1);
      expect(state.streamParsingCompletedSuccessfully, isFalse);
      expect(state.collectedContent.toString(), 'retained source');
      await tester.pumpWidget(const SizedBox());
      await controller.close();
    });
  }

  test(
    'restores nested stream ownership with the saved event history',
    () async {
      final state = StreamMarkdownRendererState();
      final builder = state.eventBuilder;
      builder.startBlock(
        blockId: 1,
        type: MarkdownNodeType.xmlBlock,
        headerLevel: null,
      );
      builder.appendXmlMarkdownEvent(
        parentBlockId: 1,
        event: 'nested start',
        xmlBlockId: 3,
      );
      builder.savepoint('saved');
      builder.appendXmlMarkdownEvent(parentBlockId: 3, event: 'discarded body');
      builder.rollback('saved');

      expect(builder.xmlMarkdownStreamOwner(3), 1);
      final replay = state.xmlMarkdownEventStreams[0]!.toList();
      builder.appendXmlMarkdownEvent(parentBlockId: 3, event: 'retained body');
      builder.complete();
      expect(await replay, ['nested start', 'retained body']);
      expect(() => builder.xmlMarkdownStreamOwner(3), throwsStateError);
      state.reset();
    },
  );

  testWidgets('keeps static event parsing failures local', (tester) async {
    final state = StreamMarkdownRendererState();
    var errors = 0;
    await tester.pumpWidget(
      _surface(
        state: state,
        stream: null,
        split: (_) async => [
          _event('chunk', value: 'retained static content'),
          _event('markdownBlockChunk', blockId: 99, value: 'invalid'),
        ],
        onError: () => errors++,
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(errors, 1);
    expect(state.streamParsingCompletedSuccessfully, isFalse);
    expect(state.collectedContent.toString(), 'retained static content');
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('keeps event parsing errors inside the renderer stream', (
    tester,
  ) async {
    final controller = StreamController<Object>.broadcast();
    final state = StreamMarkdownRendererState();
    var errors = 0;
    await tester.pumpWidget(
      _surface(
        state: state,
        stream: controller.stream,
        split: (_) async => const [],
        onError: () => errors++,
      ),
    );
    controller.add(_event('chunk', value: 'original text'));
    controller.add(_event('markdownBlockChunk', blockId: 99, value: 'invalid'));
    await tester.pump();

    expect(tester.takeException(), isNull);
    expect(errors, 1);
    expect(state.streamParsingCompletedSuccessfully, isFalse);
    expect(state.collectedContent.toString(), 'original text');
    final closed = controller.close();
    await tester.pump();
    await closed;
    expect(state.streamParsingCompletedSuccessfully, isFalse);
    expect(errors, 1);
    await tester.pumpWidget(const SizedBox());
  });
}

/// Builds an isolated localized renderer using an explicit event source.
Widget _surface({
  required StreamMarkdownRendererState state,
  required Stream<Object>? stream,
  required MarkdownContentSplitter split,
  VoidCallback? onError,
}) {
  return MaterialApp(
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    supportedLocales: AppLocalizations.supportedLocales,
    home: Scaffold(
      body: StreamMarkdownRenderer(
        content:
            'nested thinking routing regression ${identityHashCode(state)}',
        contentStream: stream,
        isStreaming: stream != null,
        state: state,
        textColor: Colors.black,
        backgroundColor: Colors.white,
        onStreamError: onError,
        splitMarkdownContent: split,
      ),
    ),
  );
}

/// Models the depth-first Rust event order with unique block identities.
List<MarkdownStreamEvent> _nestedEvents() {
  return [
    _event('markdownBlockStart', blockId: 1, nodeType: 'XmlBlock'),
    _event(
      'markdownBlockChunk',
      blockId: 1,
      nodeType: 'XmlBlock',
      value: '<think>outer body:<think>inner body',
      xml: _metadata('think'),
    ),
    _event('markdownBlockStart', blockId: 2, parent: 1),
    _event('markdownInlineStart', blockId: 2, inlineId: 1, parent: 1),
    _event(
      'markdownInlineChunk',
      blockId: 2,
      inlineId: 1,
      parent: 1,
      value: 'outer body:',
    ),
    _event('markdownBlockStart', blockId: 3, parent: 1, nodeType: 'XmlBlock'),
    _event(
      'markdownBlockChunk',
      blockId: 3,
      parent: 1,
      nodeType: 'XmlBlock',
      value: '<think>inner body',
      xml: _metadata('think'),
    ),
    _event('chunk', parent: 3, value: 'inner body'),
    _event('markdownBlockStart', blockId: 4, parent: 3),
    _event('markdownInlineStart', blockId: 4, inlineId: 1, parent: 3),
    _event(
      'markdownInlineChunk',
      blockId: 4,
      inlineId: 1,
      parent: 3,
      value: 'inner body',
    ),
    _event('markdownBlockStart', blockId: 5, parent: 3, nodeType: 'XmlBlock'),
    _event(
      'markdownBlockChunk',
      blockId: 5,
      parent: 3,
      nodeType: 'XmlBlock',
      value: '<tool name="read_file">file.txt</tool>',
      xml: _metadata('tool', body: 'file.txt', closed: true),
    ),
  ];
}

/// Creates transport metadata without requiring Flutter to reparse XML.
MarkdownXmlStreamEvent _metadata(
  String tag, {
  String? body,
  bool closed = false,
}) {
  return MarkdownXmlStreamEvent(
    tagName: tag,
    attributes: tag == 'tool' ? {'name': 'read_file'} : {},
    bodyChunk: body,
    children: const [],
    isClosed: closed,
  );
}

/// Creates one Rust-shaped event with explicit nesting and optional XML data.
MarkdownStreamEvent _event(
  String type, {
  String? id,
  int? blockId,
  int? inlineId,
  int? parent,
  String? value,
  String? nodeType,
  MarkdownXmlStreamEvent? xml,
}) {
  return MarkdownStreamEvent(
    chatId: 'routing-test',
    eventType: type,
    value: value,
    id: id,
    blockId: blockId,
    inlineId: inlineId,
    parentBlockId: parent,
    nodeType: nodeType,
    headerLevel: null,
    xml: xml,
  );
}
