import 'dart:ui' as ui;

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/ChatScrollNavigator.dart';
import 'package:operit2/ui/features/chat/components/ChatMessageLocatorHost.dart';
import 'package:operit2/ui/features/chat/components/ChatMessageLocatorPanel.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatMessageLookupRequests.dart';
import 'package:operit2/ui/features/chat/components/ChatScrollRailGeometry.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart'
    show ChatMessagePresentation;

/// Exercises the production rail geometry and real pointer gesture boundaries.
void main() {
  testWidgets('scroll and anchor updates retain the rail within one message', (
    tester,
  ) async {
    final scroll = ScrollController();
    final anchors = ValueNotifier(<int, ChatScrollMessageAnchor>{
      1: ChatScrollMessageAnchor(
        timestamp: 1,
        index: 1,
        key: GlobalKey(),
        absoluteTopPx: 400,
        heightPx: 800,
      ),
    });
    addTearDown(scroll.dispose);
    addTearDown(anchors.dispose);
    await _pumpNavigator(
      tester,
      count: 3,
      jumps: [],
      scrollController: scroll,
      anchorChanges: anchors,
    );
    scroll.jumpTo(300);
    await tester.pumpAndSettle();
    expect(_activeRailIndex(tester), 1);
    final paint = find.byKey(const ValueKey('chat-scroll-rail-paint'));
    final painter = tester.widget<CustomPaint>(paint).painter;
    final nodeId = find.semantics.byLabel('消息定位').evaluate().single.id;
    for (var offset = 301; offset <= 320; offset++) {
      scroll.jumpTo(offset.toDouble());
      anchors.value = Map.of(anchors.value);
      await tester.pump();
      expect(tester.widget<CustomPaint>(paint).painter, same(painter));
    }
    scroll.jumpTo(scroll.position.maxScrollExtent);
    await tester.pumpAndSettle();
    expect(_activeRailIndex(tester), 2);
    final rail = find.semantics.byLabel('消息定位').evaluate().single;
    expect(rail.id, nodeId);
    expect(rail.value, '3');
    expect(tester.widget<CustomPaint>(paint).painter, isNot(same(painter)));
    await tester.pumpWidget(const SizedBox.shrink());
  });

  for (final onLeft in [false, true]) {
    testWidgets(
      'slider exposes only the index, moves up to previous and down to next, left=$onLeft',
      (tester) async {
        final jumps = <int>[];
        await _pumpNavigator(tester, onLeft: onLeft, count: 3, jumps: jumps);
        final rail = find.semantics.byLabel('消息定位');
        expect(rail, findsOne);
        final node = rail.evaluate().single;
        final nodeId = node.id;
        final initial = node.getSemanticsData();
        expect(node.childrenCount, 0);
        expect(initial.flagsCollection.isSlider, isTrue);
        expect(initial.label, '消息定位');
        expect(initial.value, '3');
        expect(initial.increasedValue, '2');
        expect(initial.decreasedValue, isEmpty);
        expect(initial.hint, isEmpty);
        expect(initial.tooltip, isEmpty);
        expect(initial.hasAction(ui.SemanticsAction.decrease), isFalse);
        expect(initial.hasAction(ui.SemanticsAction.tap), isFalse);
        expect(initial.hasAction(ui.SemanticsAction.customAction), isFalse);
        expect(initial.hasAction(ui.SemanticsAction.scrollUp), isFalse);
        expect(initial.hasAction(ui.SemanticsAction.scrollDown), isFalse);
        expect(jumps, isEmpty);
        tester.semantics.performAction(rail, ui.SemanticsAction.increase);
        await tester.pumpAndSettle();
        expect(rail.evaluate().single.id, nodeId);
        final middle = rail.evaluate().single.getSemanticsData();
        expect(middle.value, initial.increasedValue);
        expect(middle.label, initial.label);
        expect(middle.value, '2');
        expect(middle.decreasedValue, initial.value);
        expect(middle.increasedValue, '1');
        expect(middle.hint, isEmpty);
        expect(middle.tooltip, isEmpty);
        expect(middle.hasAction(ui.SemanticsAction.customAction), isFalse);
        tester.semantics.performAction(rail, ui.SemanticsAction.increase);
        await tester.pumpAndSettle();
        expect(
          rail.evaluate().single.getSemanticsData().hasAction(
            ui.SemanticsAction.increase,
          ),
          isFalse,
        );
        expect(_activeRailIndex(tester), 0);
        expect(rail.evaluate().single.value, '1');
        tester.semantics.performAction(rail, ui.SemanticsAction.decrease);
        await tester.pumpAndSettle();
        expect(rail.evaluate().single.id, nodeId);
        expect(rail.evaluate().single.value, middle.value);
        expect(jumps, [1, 0, 1]);
        tester.semantics.performAction(
          rail,
          ui.SemanticsAction.didLoseAccessibilityFocus,
        );
        await tester.pumpAndSettle();
        expect(rail.evaluate().single.value, initial.value);
        expect(jumps, [1, 0, 1]);
      },
    );
  }

  testWidgets('rapid adjustments follow global history across unseen entries', (
    tester,
  ) async {
    final jumps = <int>[];
    await _pumpNavigator(
      tester,
      messages: [_message(199)],
      loadLocatorEntries: (_, _) async => [
        for (var i = 0; i < 200; i++) _preview(i),
      ],
      jumps: jumps,
    );
    final rail = find.semantics.byLabel('消息定位');
    final id = rail.evaluate().single.id;
    for (var n = 0; n < 31; n++) {
      tester.semantics.performAction(rail, ui.SemanticsAction.increase);
    }
    await tester.pumpAndSettle();
    expect(jumps, [for (var i = 198; i >= 168; i--) i]);
    expect(rail.evaluate().single.id, id);
    final data = rail.evaluate().single.getSemanticsData();
    expect(data.value, '169');
    expect(data.increasedValue, '168');
    expect(data.decreasedValue, '170');
    expect(_activeRailIndex(tester), 168);
    expect(
      _railScroll(tester).offset,
      lessThan(_railScroll(tester).position.maxScrollExtent),
    );
    await _pumpNavigator(tester, count: 3, chatId: 'other-chat', jumps: jumps);
    expect(rail.evaluate().single.value, '3');
  });

  testWidgets(
    'rail never speaks hidden content or offers moves for a single message',
    (tester) async {
      final jumps = <int>[];
      await _pumpNavigator(
        tester,
        jumps: jumps,
        count: 1,
        loadLocatorEntries: (_, _) async => [
          ChatMessageLocatorPreview(
            messageIndex: 0,
            timestamp: 0,
            sender: 'user',
            displayName: '',
            previewContent: 'private message',
            contentLength: 15,
            displayMode: 'HIDDEN_PLACEHOLDER',
            isFavorite: true,
          ),
        ],
      );
      final rail = find.semantics.byLabel('消息定位');
      final data = rail.evaluate().single.getSemanticsData();
      expect(data.label, '消息定位');
      expect(data.value, '1');
      expect(data.hint, isEmpty);
      expect(data.increasedValue, isEmpty);
      expect(data.decreasedValue, isEmpty);
      expect(data.value, isNot(contains('private message')));
      expect(data.hasAction(ui.SemanticsAction.increase), isFalse);
      expect(data.hasAction(ui.SemanticsAction.decrease), isFalse);
      expect(data.hasAction(ui.SemanticsAction.customAction), isFalse);
      expect(data.hasAction(ui.SemanticsAction.tap), isFalse);
      expect(jumps, isEmpty);
      await _pumpNavigator(tester, jumps: jumps, count: 0, chatId: 'empty');
      expect(rail, findsNothing);
    },
  );

  testWidgets('message content and favorites stay out of all slider values', (
    tester,
  ) async {
    final jumps = <int>[];
    await _pumpNavigator(
      tester,
      count: 3,
      jumps: jumps,
      loadLocatorEntries: (_, _) async => [
        for (var i = 0; i < 3; i++) _preview(i, favorite: true),
      ],
    );
    final rail = find.semantics.byLabel('消息定位');
    tester.semantics.performAction(rail, ui.SemanticsAction.increase);
    await tester.pumpAndSettle();
    final data = rail.evaluate().single.getSemanticsData();
    expect(
      [data.label, data.value, data.hint, data.tooltip],
      ['消息定位', '2', '', ''],
    );
    expect([data.increasedValue, data.decreasedValue], ['1', '3']);
    expect(jumps, [1]);
  });

  for (final onLeft in <bool>[false, true]) {
    testWidgets('rail mirrors placement and gestures with onLeft=$onLeft', (
      tester,
    ) async {
      final jumps = <int>[];
      var transcriptTaps = 0;
      await _pumpNavigator(
        tester,
        onLeft: onLeft,
        jumps: jumps,
        onTranscriptTap: () => transcriptTaps++,
      );
      final navigator = tester.getRect(find.byType(ChatScrollNavigator));
      final target = tester.getRect(
        find.byKey(const ValueKey('chat-scroll-rail-hit-target')),
      );
      expect(target.width, ChatScrollRailGeometry.interactionWidth);
      expect(
        onLeft ? target.left : target.right,
        onLeft ? navigator.left : navigator.right,
      );
      final transform = tester.widget<Transform>(
        find
            .ancestor(
              of: find.byKey(const ValueKey('chat-scroll-rail-paint')),
              matching: find.byType(Transform),
            )
            .first,
      );
      expect(transform.transform.entry(0, 0), onLeft ? -1 : 1);

      const geometry = ChatScrollRailGeometry(
        entryCount: 20,
        viewportHeight: 500,
      );
      final contact = Offset(
        onLeft ? target.left + 8 : target.right - 8,
        target.top + geometry.entryCenter(7),
      );
      final press = await tester.startGesture(contact);
      await tester.pump();
      final preview = tester.getRect(find.text('message 7'));
      expect(
        onLeft ? preview.left > target.right : preview.right < target.left,
        isTrue,
      );
      final dynamic painter = tester
          .widget<CustomPaint>(
            find.byKey(const ValueKey('chat-scroll-rail-paint')),
          )
          .painter;
      expect(painter.pointer.value.dx, closeTo(24, 0.001));
      expect(jumps, isEmpty);
      await press.moveBy(const Offset(0, ChatScrollRailGeometry.tickSpacing));
      await tester.pump();
      expect(find.text('message 8'), findsOneWidget);
      await press.up();
      await tester.pumpAndSettle();
      expect(jumps, [8]);
      expect(transcriptTaps, 0);

      await tester.tapAt(
        Offset(onLeft ? target.right + 1 : target.left - 1, contact.dy),
      );
      await tester.tapAt(
        Offset(onLeft ? navigator.right - 8 : navigator.left + 8, contact.dy),
      );
      await tester.pumpAndSettle();
      expect(transcriptTaps, 2);
      expect(jumps, [8]);
    });
  }

  testWidgets('global index navigates outside the mounted body window', (
    tester,
  ) async {
    final jumps = <int>[];
    var loads = 0;
    await _pumpNavigator(
      tester,
      jumps: jumps,
      messages: [_message(199)],
      loadLocatorEntries: (_, query) async {
        loads++;
        expect(query, isEmpty);
        return [
          for (var index = 0; index < 200; index++)
            _preview(index, favorite: index == 0),
        ];
      },
    );
    expect(loads, 1);
    final dynamic painter = tester
        .widget<CustomPaint>(
          find.byKey(const ValueKey('chat-scroll-rail-paint')),
        )
        .painter;
    expect(painter.ticks.length, 200);
    expect(painter.ticks.first.isFavorite, isTrue);
    _railScroll(tester).jumpTo(0);
    await tester.pumpAndSettle();
    final target = tester.getRect(
      find.byKey(const ValueKey('chat-scroll-rail-hit-target')),
    );
    await tester.tapAt(Offset(target.center.dx, target.top + 1));
    await tester.pumpAndSettle();
    expect(jumps, [0]);
    expect(loads, 1);
    expect(tester.takeException(), isNull);
  });

  test('horizontal proximity grows smoothly and saturates beside the rail', () {
    const geometry = ChatScrollRailGeometry(
      entryCount: 20,
      viewportHeight: 500,
    );
    expect(geometry.proximityAt(0), 0);
    var previous = 0.0;
    for (var x = 0.0; x <= ChatScrollRailGeometry.interactionWidth; x++) {
      final proximity = geometry.proximityAt(x);
      expect(proximity, inInclusiveRange(previous, 1.0));
      previous = proximity;
    }
    expect(
      geometry.proximityAt(ChatScrollRailGeometry.interactionWidth - 20),
      1,
    );
    expect(geometry.proximityAt(ChatScrollRailGeometry.interactionWidth), 1);
  });

  test('the wave saturates before contact and cannot grow farther inward', () {
    const geometry = ChatScrollRailGeometry(
      entryCount: 20,
      viewportHeight: 500,
    );
    const right =
        ChatScrollRailGeometry.interactionWidth -
        ChatScrollRailGeometry.rightInset;
    const tip = right - ChatScrollRailGeometry.maximumTickWidth;
    expect(geometry.proximityAt(tip - 4), 1);
    for (var x = tip; x <= ChatScrollRailGeometry.interactionWidth; x++) {
      expect(geometry.proximityAt(x), 1);
      expect(
        geometry.tickWidth(
          restingWidth: 10,
          tickY: 250,
          pointerY: 250,
          proximity: geometry.proximityAt(x),
        ),
        18,
      );
    }
  });

  test('the vertical wave is symmetric, bounded and peaks at the pointer', () {
    const geometry = ChatScrollRailGeometry(
      entryCount: 20,
      viewportHeight: 500,
    );
    double width(double y, double proximity) => geometry.tickWidth(
      restingWidth: 10,
      tickY: y,
      pointerY: 250,
      proximity: proximity,
    );
    expect(width(250, 1), ChatScrollRailGeometry.maximumTickWidth);
    expect(width(250, 0), 10);
    expect(width(220, 1), closeTo(width(280, 1), 0.00001));
    expect(width(250, 1), greaterThan(width(270, 1)));
    expect(width(270, 1), greaterThan(width(310, 1)));
    expect(width(250, 0.5), inExclusiveRange(10, width(250, 1)));
  });

  for (final height in <double>[61, 120, 500, 1200]) {
    test('edge scrolling follows the painted bounds at height $height', () {
      final geometry = ChatScrollRailGeometry(
        entryCount: 100,
        viewportHeight: height,
      );
      final top = geometry.top;
      final bottom = top + geometry.height;
      expect(geometry.edgeScrollFactorAt(top), -1);
      expect(geometry.edgeScrollFactorAt(top + 1), inExclusiveRange(-1, 0));
      expect(geometry.edgeScrollFactorAt((top + bottom) / 2), 0);
      expect(geometry.edgeScrollFactorAt(bottom - 1), inExclusiveRange(0, 1));
      expect(geometry.edgeScrollFactorAt(bottom), 1);
      expect(geometry.edgeScrollFactorAt(top - 100), -1);
      expect(geometry.edgeScrollFactorAt(bottom + 100), 1);
    });
  }

  test('histories that fit the rail do not request edge scrolling', () {
    const geometry = ChatScrollRailGeometry(
      entryCount: 20,
      viewportHeight: 500,
    );
    expect(geometry.edgeScrollFactorAt(0), 0);
    expect(geometry.edgeScrollFactorAt(500), 0);
  });

  for (final count in <int>[1, 20, 10000]) {
    for (final height in <double>[61, 120, 500, 1200]) {
      test(
        '$count message ticks keep their spacing and scroll mapping at height $height',
        () {
          final geometry = ChatScrollRailGeometry(
            entryCount: count,
            viewportHeight: height,
          );
          expect(geometry.top, greaterThanOrEqualTo(0));
          expect(geometry.top + geometry.height, lessThanOrEqualTo(height));
          expect(geometry.entryIndexAt(geometry.hitTop), 0);
          expect(
            geometry.entryIndexAt(
              geometry.hitTop + geometry.hitHeight,
              scrollOffset: geometry.maxScrollOffset,
            ),
            count - 1,
          );
          for (var index = 0; index < count; index++) {
            final offset = (index * ChatScrollRailGeometry.tickSpacing).clamp(
              0.0,
              geometry.maxScrollOffset,
            );
            expect(
              geometry.entryIndexAt(
                geometry.entryCenter(index, scrollOffset: offset),
                scrollOffset: offset,
              ),
              index,
            );
            if (index > 0) {
              expect(
                geometry.entryCenter(index) - geometry.entryCenter(index - 1),
                ChatScrollRailGeometry.tickSpacing,
              );
            }
          }
        },
      );
    }
  }

  testWidgets(
    'scroll boundaries highlight endpoints instead of the viewport center',
    (tester) async {
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      await _pumpNavigator(
        tester,
        jumps: <int>[],
        scrollController: scroll,
        messageAnchors: <int, ChatScrollMessageAnchor>{
          for (var index = 0; index < 20; index++)
            index: ChatScrollMessageAnchor(
              timestamp: index,
              index: index,
              key: GlobalKey(),
              absoluteTopPx: index * 100.0,
              heightPx: 100,
            ),
        },
      );
      expect(_activeRailIndex(tester), 0);
      scroll.jumpTo(500);
      await tester.pump();
      expect(_activeRailIndex(tester), 7);
      scroll.jumpTo(scroll.position.maxScrollExtent);
      await tester.pump();
      expect(_activeRailIndex(tester), 19);
      scroll.jumpTo(scroll.position.minScrollExtent);
      await tester.pump();
      expect(_activeRailIndex(tester), 0);
    },
  );

  testWidgets(
    'boundary highlights do not depend on collected message anchors',
    (tester) async {
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      await _pumpNavigator(tester, jumps: <int>[], scrollController: scroll);
      expect(_activeRailIndex(tester), 0);
      scroll.jumpTo(scroll.position.maxScrollExtent);
      await tester.pump();
      expect(_activeRailIndex(tester), 19);
    },
  );

  testWidgets(
    'a transcript without scroll range keeps its latest message active',
    (tester) async {
      final scroll = ScrollController();
      addTearDown(scroll.dispose);
      await _pumpNavigator(
        tester,
        jumps: <int>[],
        scrollController: scroll,
        contentHeight: 100,
      );
      expect(scroll.position.minScrollExtent, scroll.position.maxScrollExtent);
      expect(_activeRailIndex(tester), 19);
    },
  );

  testWidgets(
    'mouse contact previews immediately without jumping or rebuilding per move',
    (tester) async {
      final jumps = <int>[];
      await _pumpNavigator(tester, jumps: jumps);
      const geometry = ChatScrollRailGeometry(
        entryCount: 20,
        viewportHeight: 500,
      );
      final paint = find.byKey(
        const ValueKey<String>('chat-scroll-rail-paint'),
      );
      final rect = tester.getRect(paint);
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      await mouse.moveTo(
        Offset(rect.right - 8, rect.top + geometry.entryCenter(7)),
      );
      await tester.pump();
      expect(find.text('message 7'), findsOneWidget);
      expect(find.text('点击跳转'), findsNothing);
      expect(jumps, isEmpty);
      final painter = tester.widget<CustomPaint>(paint).painter;
      await mouse.moveBy(const Offset(-1, 1));
      await tester.pump(const Duration(milliseconds: 100));
      expect(tester.widget<CustomPaint>(paint).painter, same(painter));
      expect(jumps, isEmpty);
      await mouse.moveTo(Offset.zero);
      await tester.pumpAndSettle();
      expect(find.text('message 7'), findsNothing);
      await mouse.removePointer();
    },
  );

  testWidgets('preview uses identities returned by the global index', (
    tester,
  ) async {
    const names = <String>['Operit', 'Operit', '', '', '', ''];
    final messages = List<ChatMessage>.generate(
      names.length,
      (index) => _message(index, roleName: index >= 4 ? '废弃角色卡名字' : ''),
    );
    await _pumpNavigator(
      tester,
      jumps: <int>[],
      messages: messages,
      loadLocatorEntries: (_, _) async => <ChatMessageLocatorPreview>[
        for (final message in messages)
          ChatMessageLocatorPreview(
            messageIndex: message.timestamp,
            timestamp: message.timestamp,
            sender: message.sender,
            displayName: names[message.timestamp],
            previewContent: message.displayText,
            contentLength: message.displayText.length,
            displayMode: 'NORMAL',
            isFavorite: false,
          ),
      ],
    );
    final geometry = ChatScrollRailGeometry(
      entryCount: names.length,
      viewportHeight: 500,
    );
    final rect = tester.getRect(
      find.byKey(const ValueKey<String>('chat-scroll-rail-paint')),
    );
    final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await mouse.addPointer(location: Offset.zero);
    const expectedTitles = <String>[
      '用户 #1',
      'Operit',
      '用户 #3',
      'AI',
      '用户 #5',
      'AI',
    ];
    for (var index = 0; index < names.length; index++) {
      await mouse.moveTo(
        Offset(rect.right - 8, rect.top + geometry.entryCenter(index)),
      );
      await tester.pump();
      expect(find.text(expectedTitles[index]), findsOneWidget);
      expect(find.textContaining('废弃角色卡名字'), findsNothing);
      if (index.isEven) expect(find.textContaining('Operit'), findsNothing);
    }
    await mouse.removePointer();
  });

  testWidgets('touch down previews and a completed tap jumps exactly once', (
    tester,
  ) async {
    final jumps = <int>[];
    await _pumpNavigator(tester, jumps: jumps);
    const geometry = ChatScrollRailGeometry(
      entryCount: 20,
      viewportHeight: 500,
    );
    final rect = tester.getRect(
      find.byKey(const ValueKey<String>('chat-scroll-rail-paint')),
    );
    final touch = await tester.startGesture(
      Offset(rect.right - 12, rect.top + geometry.entryCenter(3)),
    );
    await tester.pump();
    expect(find.text('message 3'), findsOneWidget);
    expect(jumps, isEmpty);
    await touch.up();
    await tester.pumpAndSettle();
    expect(jumps, <int>[3]);
    expect(find.text('message 3'), findsNothing);
  });

  testWidgets('long press scrubs previews and release confirms one jump', (
    tester,
  ) async {
    final jumps = <int>[];
    await _pumpNavigator(tester, jumps: jumps);
    const geometry = ChatScrollRailGeometry(
      entryCount: 20,
      viewportHeight: 500,
    );
    final rect = tester.getRect(
      find.byKey(const ValueKey<String>('chat-scroll-rail-paint')),
    );
    final touch = await tester.startGesture(
      Offset(rect.right - 12, rect.top + geometry.entryCenter(2)),
    );
    await tester.pump();
    await tester.pump(kLongPressTimeout + const Duration(milliseconds: 50));
    await touch.moveTo(
      Offset(rect.right - 12, rect.top + geometry.entryCenter(10)),
    );
    await tester.pump();
    expect(find.text('message 10'), findsOneWidget);
    expect(jumps, isEmpty);
    await touch.up();
    await tester.pumpAndSettle();
    expect(jumps, <int>[10]);
  });

  testWidgets('the full rail region captures taps between ticks', (
    tester,
  ) async {
    final jumps = <int>[];
    var transcriptTaps = 0;
    await _pumpNavigator(
      tester,
      jumps: jumps,
      onTranscriptTap: () => transcriptTaps++,
    );
    final rect = tester.getRect(
      find.byKey(const ValueKey<String>('chat-scroll-rail-paint')),
    );
    await tester.tapAt(Offset(rect.left + 12, rect.center.dy));
    await tester.pumpAndSettle();
    expect(transcriptTaps, 0);
    expect(jumps, [10]);
  });

  for (final count in [1, 20, 100]) {
    testWidgets('whole region owns held selection with $count messages', (
      tester,
    ) async {
      final transcript = ScrollController();
      addTearDown(transcript.dispose);
      final jumps = <int>[];
      var underlyingDowns = 0;
      await _pumpNavigator(
        tester,
        count: count,
        jumps: jumps,
        scrollController: transcript,
        onTranscriptPointerDown: (_) => underlyingDowns++,
      );
      transcript.jumpTo(200);
      await tester.pumpAndSettle();
      final rail = _railScroll(tester);
      rail.jumpTo(0);
      await tester.pumpAndSettle();
      final target = tester.getRect(
        find.byKey(const ValueKey('chat-scroll-rail-hit-target')),
      );
      expect(target.width, ChatScrollRailGeometry.interactionWidth);
      final geometry = ChatScrollRailGeometry(
        entryCount: count,
        viewportHeight: 500,
      );
      // The left edge, center and right edge are the same gesture region.
      // Start between painted ticks and drift before the hold threshold.
      for (final x in [target.left + 1, target.center.dx, target.right - 1]) {
        final touch = await tester.startGesture(Offset(x, target.center.dy));
        await tester.pump(const Duration(milliseconds: 300));
        await touch.moveBy(const Offset(-8, 6));
        await tester.pump(const Duration(milliseconds: 250));
        final releaseY = target.bottom - 2;
        await touch.moveTo(Offset(target.left - 100, releaseY));
        await tester.pump();
        expect(jumps, hasLength(0));
        await touch.up();
        await tester.pumpAndSettle();
        expect(jumps, [geometry.entryIndexAt(releaseY)]);
        expect(transcript.offset, 200);
        expect(underlyingDowns, 0);
        jumps.clear();
      }
      // A gesture starting in the message area still belongs to the transcript.
      await tester.dragFrom(
        Offset(target.left - 30, target.center.dy),
        const Offset(0, -60),
      );
      await tester.pumpAndSettle();
      expect(transcript.offset, greaterThan(200));
      expect(underlyingDowns, 1);
      expect(jumps, isEmpty);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets(
    'dense history keeps separate ticks and selects endpoints after scrolling',
    (tester) async {
      final jumps = <int>[];
      await _pumpNavigator(tester, count: 5000, jumps: jumps);
      final target = find.byKey(
        const ValueKey<String>('chat-scroll-rail-hit-target'),
      );
      final rect = tester.getRect(target);
      expect(tester.getSize(target).width, 32);
      expect(
        find.byKey(const ValueKey<String>('chat-scroll-rail-paint')),
        findsOneWidget,
      );
      final scroll = _railScroll(tester);
      expect(scroll.position.maxScrollExtent, greaterThan(70000));
      await tester.tapAt(Offset(rect.center.dx, rect.bottom - 1));
      await tester.pumpAndSettle();
      expect(jumps, <int>[4999]);
      scroll.jumpTo(0);
      await tester.pumpAndSettle();
      await tester.tapAt(Offset(rect.center.dx, rect.top + 1));
      await tester.pumpAndSettle();
      expect(jumps, <int>[4999, 0]);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('the rail only captures the rightmost 32 pixels', (tester) async {
    final transcript = ScrollController();
    addTearDown(transcript.dispose);
    final jumps = <int>[];
    var underlyingDowns = 0;
    await _pumpNavigator(
      tester,
      jumps: jumps,
      scrollController: transcript,
      onTranscriptPointerDown: (_) => underlyingDowns++,
    );
    transcript.jumpTo(200);
    await tester.pumpAndSettle();
    final rect = tester.getRect(
      find.byKey(const ValueKey('chat-scroll-rail-hit-target')),
    );
    await tester.dragFrom(
      Offset(rect.right - 36, rect.center.dy),
      const Offset(0, -60),
    );
    await tester.pumpAndSettle();
    expect(transcript.offset, greaterThan(200));
    expect(underlyingDowns, 1);
    expect(jumps, isEmpty);
    expect(rect.width, 32);
  });

  testWidgets('moving immediately selects and release jumps without a hold', (
    tester,
  ) async {
    final transcript = ScrollController();
    addTearDown(transcript.dispose);
    final jumps = <int>[];
    await _pumpNavigator(
      tester,
      count: 100,
      jumps: jumps,
      scrollController: transcript,
    );
    final rail = _railScroll(tester);
    rail.jumpTo(400);
    await tester.pumpAndSettle();
    final rect = tester.getRect(
      find.byKey(const ValueKey('chat-scroll-rail-hit-target')),
    );
    final touch = await tester.startGesture(
      Offset(rect.left + 1, rect.center.dy),
    );
    await touch.moveBy(const Offset(-30, -140));
    await tester.pump();
    expect(jumps, isEmpty);
    expect(find.text('message 28'), findsOneWidget);
    await touch.up();
    await tester.pumpAndSettle();
    expect(jumps, [28]);
    expect(rail.offset, 400);
    expect(transcript.offset, 0);
  });

  testWidgets('dragging to painted edges scrolls until the finger moves away', (
    tester,
  ) async {
    final transcript = ScrollController();
    addTearDown(transcript.dispose);
    final jumps = <int>[];
    await _pumpNavigator(
      tester,
      count: 100,
      jumps: jumps,
      scrollController: transcript,
    );
    final rail = _railScroll(tester);
    rail.jumpTo(400);
    await tester.pumpAndSettle();
    final rect = tester.getRect(
      find.byKey(const ValueKey('chat-scroll-rail-hit-target')),
    );
    const geometry = ChatScrollRailGeometry(
      entryCount: 100,
      viewportHeight: 500,
    );
    expect(rect.height, 500);
    final touch = await tester.startGesture(rect.center);
    await tester.pump(const Duration(milliseconds: 250));
    expect(rail.offset, 400);
    await touch.moveTo(
      Offset(rect.left + 1, rect.top + geometry.top + geometry.height - 8),
    );
    await tester.pump(const Duration(milliseconds: 250));
    expect(rail.offset, greaterThan(400));
    expect(jumps, isEmpty);
    expect(transcript.offset, 0);
    final bottomOffset = rail.offset;
    await touch.moveTo(rect.center);
    await tester.pump(const Duration(milliseconds: 250));
    expect(rail.offset, bottomOffset);
    // The held gesture keeps scrolling even after drifting left of the target.
    await touch.moveTo(Offset(rect.left - 40, rect.top + geometry.top + 8));
    await tester.pump(const Duration(milliseconds: 250));
    expect(rail.offset, lessThan(bottomOffset));
    final releasedOffset = rail.offset;
    final selected = geometry.entryIndexAt(
      geometry.top + 8,
      scrollOffset: releasedOffset,
    );
    expect(find.text('message $selected'), findsOneWidget);
    await touch.up();
    await tester.pumpAndSettle();
    expect(jumps, [selected]);
    await tester.pump(const Duration(milliseconds: 500));
    expect(rail.offset, releasedOffset);
    expect(transcript.offset, 0);
    expect(tester.takeException(), isNull);
  });

  testWidgets('cancelling edge scrolling clears the preview without jumping', (
    tester,
  ) async {
    final jumps = <int>[];
    await _pumpNavigator(tester, count: 100, jumps: jumps);
    final rail = _railScroll(tester);
    rail.jumpTo(400);
    await tester.pumpAndSettle();
    final rect = tester.getRect(
      find.byKey(const ValueKey('chat-scroll-rail-hit-target')),
    );
    const geometry = ChatScrollRailGeometry(
      entryCount: 100,
      viewportHeight: 500,
    );
    final touch = await tester.startGesture(rect.center);
    await touch.moveTo(
      Offset(rect.center.dx, rect.top + geometry.top + geometry.height - 8),
    );
    await tester.pump(const Duration(milliseconds: 250));
    expect(rail.offset, greaterThan(400));
    await touch.cancel();
    await tester.pumpAndSettle();
    final cancelledOffset = rail.offset;
    await tester.pump(const Duration(milliseconds: 500));
    expect(rail.offset, cancelledOffset);
    expect(find.textContaining('message '), findsNothing);
    expect(jumps, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'one held drag reaches both history endpoints without overscroll',
    (tester) async {
      final jumps = <int>[];
      await _pumpNavigator(tester, count: 100, jumps: jumps);
      final rail = _railScroll(tester);
      rail.jumpTo(400);
      await tester.pumpAndSettle();
      final rect = tester.getRect(
        find.byKey(const ValueKey('chat-scroll-rail-hit-target')),
      );
      const geometry = ChatScrollRailGeometry(
        entryCount: 100,
        viewportHeight: 500,
      );
      final touch = await tester.startGesture(rect.center);
      await touch.moveTo(Offset(rect.center.dx, rect.top + geometry.top - 20));
      await tester.pump(const Duration(seconds: 2));
      expect(rail.offset, 0);
      expect(find.text('message 0'), findsOneWidget);
      final dynamic painter = tester
          .widget<CustomPaint>(
            find.byKey(const ValueKey('chat-scroll-rail-paint')),
          )
          .painter;
      expect(painter.pointer.value.dy, geometry.top);
      await touch.moveTo(
        Offset(rect.center.dx, rect.top + geometry.top + geometry.height + 20),
      );
      await tester.pump(const Duration(seconds: 2));
      expect(rail.offset, rail.position.maxScrollExtent);
      expect(find.text('message 99'), findsOneWidget);
      expect(painter.pointer.value.dy, geometry.top + geometry.height);
      expect(jumps, isEmpty);
      await touch.up();
      await tester.pumpAndSettle();
      expect(jumps, [99]);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('scrolled ticks preview and tap the same message', (
    tester,
  ) async {
    final jumps = <int>[];
    await _pumpNavigator(tester, count: 100, jumps: jumps);
    _railScroll(tester).jumpTo(320);
    await tester.pumpAndSettle();
    const geometry = ChatScrollRailGeometry(
      entryCount: 100,
      viewportHeight: 500,
    );
    final rect = tester.getRect(
      find.byKey(const ValueKey('chat-scroll-rail-paint')),
    );
    final point = Offset(
      rect.right - 12,
      rect.top + geometry.entryCenter(25, scrollOffset: 320),
    );
    final touch = await tester.startGesture(point);
    await tester.pump();
    expect(find.text('message 25'), findsOneWidget);
    await touch.up();
    await tester.pumpAndSettle();
    expect(jumps, <int>[25]);
    expect(find.text('message 25'), findsNothing);
  });

  testWidgets(
    'cancel cancels selection; drift outside preserves release selection',
    (tester) async {
      final jumps = <int>[];
      await _pumpNavigator(tester, jumps: jumps);
      final rect = tester.getRect(
        find.byKey(const ValueKey('chat-scroll-rail-hit-target')),
      );
      final touch = await tester.startGesture(rect.center);
      await tester.pump(kLongPressTimeout + const Duration(milliseconds: 50));
      await touch.cancel();
      await tester.pumpAndSettle();
      expect(jumps, isEmpty);
      final second = await tester.startGesture(rect.center);
      await tester.pump(kLongPressTimeout + const Duration(milliseconds: 50));
      await second.moveBy(const Offset(-100, 0));
      await tester.pump();
      expect(find.text('message 10'), findsOneWidget);
      await second.up();
      await tester.pumpAndSettle();
      expect(jumps, [10]);
      expect(find.textContaining('message '), findsNothing);
    },
  );

  testWidgets('mouse wheel scrolls the rail without navigating', (
    tester,
  ) async {
    final jumps = <int>[];
    await _pumpNavigator(tester, count: 100, jumps: jumps);
    final rail = _railScroll(tester);
    rail.jumpTo(320);
    await tester.pumpAndSettle();
    final rect = tester.getRect(
      find.byKey(const ValueKey('chat-scroll-rail-hit-target')),
    );
    await tester.sendEventToBinding(
      PointerScrollEvent(
        position: rect.center,
        scrollDelta: const Offset(0, 160),
      ),
    );
    await tester.pumpAndSettle();
    expect(rail.offset, 480);
    expect(jumps, isEmpty);
  });

  testWidgets('tap padding selects a visible tick after scrolling', (
    tester,
  ) async {
    final jumps = <int>[];
    await _pumpNavigator(tester, count: 100, jumps: jumps);
    _railScroll(tester).jumpTo(320);
    await tester.pumpAndSettle();
    final rect = tester.getRect(
      find.byKey(const ValueKey('chat-scroll-rail-hit-target')),
    );
    await tester.tapAt(Offset(rect.center.dx, rect.top + 1));
    await tester.pumpAndSettle();
    expect(jumps, <int>[20]);
  });

  testWidgets('rail follows transcript navigation to distant messages', (
    tester,
  ) async {
    final transcript = ScrollController();
    addTearDown(transcript.dispose);
    await _pumpNavigator(
      tester,
      count: 100,
      jumps: [],
      scrollController: transcript,
    );
    final rail = _railScroll(tester);
    expect(rail.offset, 0);
    transcript.jumpTo(transcript.position.maxScrollExtent);
    await tester.pumpAndSettle();
    expect(rail.offset, rail.position.maxScrollExtent);
    transcript.jumpTo(0);
    await tester.pumpAndSettle();
    expect(rail.offset, 0);
  });

  testWidgets('switching chat resets manual rail scrolling', (tester) async {
    await _pumpNavigator(tester, count: 100, jumps: []);
    _railScroll(tester).jumpTo(320);
    await tester.pumpAndSettle();
    await _pumpNavigator(tester, jumps: [], chatId: 'short-chat');
    final rail = _railScroll(tester);
    expect(rail.offset, 0);
    expect(rail.position.maxScrollExtent, 0);
    expect(tester.takeException(), isNull);
  });

  testWidgets('locator searches unloaded messages without changing the rail', (
    tester,
  ) async {
    final jumps = <int>[];
    final queries = <String>[];
    await _pumpNavigator(
      tester,
      withLocatorHost: true,
      jumps: jumps,
      loadLocatorEntries: (_, query) async {
        queries.add(query);
        return query.isEmpty
            ? [for (var i = 0; i < 20; i++) _preview(i)]
            : [_preview(99)];
      },
    );
    ChatMessageLookupRequests.open('rail-test');
    await tester.pumpAndSettle();
    expect(
      find.byKey(const ValueKey('message-locator-dialog')),
      findsOneWidget,
    );
    final panel = tester.getRect(find.byType(ChatMessageLocatorPanel));
    expect(panel.center.dx, closeTo(400, 1));
    expect(panel.center.dy, closeTo(300, 1));
    expect(find.byType(AppBar), findsNothing);
    expect(
      find.byKey(const ValueKey('chat-message-menu-button')),
      findsNothing,
    );

    await tester.enterText(
      find.byKey(const ValueKey('message-locator-search')),
      'old message',
    );
    await tester.pump(const Duration(milliseconds: 250));
    await tester.pumpAndSettle();
    expect(queries.last, 'old message');
    expect(_activeRailIndex(tester), 19);
    await tester.tap(find.byKey(const ValueKey('message-locator-entry-99')));
    await tester.pumpAndSettle();
    expect(jumps, [99]);
    expect(find.byKey(const ValueKey('message-locator-dialog')), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('mobile locator uses a sheet and fits above the keyboard', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(390, 844);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final jumps = <int>[];
    await _pumpNavigator(tester, withLocatorHost: true, jumps: jumps);
    ChatMessageLookupRequests.open('rail-test');
    await tester.pumpAndSettle();
    expect(find.byType(BottomSheet), findsOneWidget);
    tester.view.viewInsets = const FakeViewPadding(bottom: 300);
    addTearDown(tester.view.resetViewInsets);
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('message-locator-entry-0')));
    await tester.pumpAndSettle();
    expect(jumps, [0]);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'switching chat dismisses its locator without applying a selection',
    (tester) async {
      final jumps = <int>[];
      await _pumpNavigator(tester, withLocatorHost: true, jumps: jumps);
      ChatMessageLookupRequests.open('rail-test');
      await tester.pumpAndSettle();
      await _pumpNavigator(
        tester,
        withLocatorHost: true,
        jumps: jumps,
        chatId: 'another-chat',
      );
      expect(
        find.byKey(const ValueKey('message-locator-dialog')),
        findsNothing,
      );
      expect(
        find.byKey(const ValueKey('message-locator-search')),
        findsNothing,
      );
      expect(jumps, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'hiding the rail keeps search jumps without loading a history index',
    (tester) async {
      final navigation = ChatMessageNavigationController();
      addTearDown(navigation.dispose);
      final jumps = <int>[];
      var loads = 0;
      await _pumpNavigator(
        tester,
        showRail: false,
        navigation: navigation,
        jumps: jumps,
        loadLocatorEntries: (_, _) async {
          loads++;
          return [];
        },
      );
      navigation.jumpTo('other', 1200);
      navigation.jumpTo('rail-test', 1201);
      await tester.pump();
      expect(jumps, [1201]);
      expect(loads, 0);
    },
  );

  testWidgets(
    'keyboard requests open lookup and ignore other chat selections',
    (tester) async {
      final navigation = ChatMessageNavigationController();
      addTearDown(navigation.dispose);
      final jumps = <int>[];
      await _pumpNavigator(
        tester,
        withLocatorHost: true,
        navigation: navigation,
        jumps: jumps,
      );
      navigation.open();
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('message-locator-dialog')),
        findsOneWidget,
      );
      navigation.jumpTo('different-chat', 123);
      expect(jumps, isEmpty);
      await tester.tapAt(const Offset(10, 80));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('message-locator-dialog')),
        findsNothing,
      );
      expect(jumps, isEmpty);
    },
  );

  testWidgets(
    'sidebar lookup waits for its chat and opens favorites directly',
    (tester) async {
      final jumps = <int>[];
      await _pumpNavigator(tester, withLocatorHost: true, jumps: jumps);
      ChatMessageLookupRequests.open('another-chat', favoritesOnly: true);
      await tester.pumpAndSettle();
      expect(find.byType(ChatMessageLocatorPanel), findsNothing);
      await _pumpNavigator(
        tester,
        withLocatorHost: true,
        jumps: jumps,
        chatId: 'another-chat',
        loadLocatorEntries: (_, _) async => [
          _preview(10),
          _preview(99, favorite: true),
        ],
      );
      expect(ChatMessageLookupRequests.requests.value, isNull);
      expect(
        tester
            .widget<ChoiceChip>(find.widgetWithText(ChoiceChip, '收藏'))
            .selected,
        isTrue,
      );
      expect(
        find.byKey(const ValueKey('message-locator-entry-10')),
        findsNothing,
      );
      await tester.tap(find.byKey(const ValueKey('message-locator-entry-99')));
      await tester.pumpAndSettle();
      expect(jumps, [99]);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('favorite-only metadata changes refresh persisted rail markers', (
    tester,
  ) async {
    var loads = 0;
    var favorite = false;
    Future<List<ChatMessageLocatorPreview>> load(String _, String _) async {
      loads++;
      return [_preview(0, favorite: favorite)];
    }

    await _pumpNavigator(
      tester,
      jumps: [],
      messages: [_message(0)],
      loadLocatorEntries: load,
    );
    favorite = true;
    await _pumpNavigator(
      tester,
      jumps: [],
      messages: [_message(0, isFavorite: true)],
      loadLocatorEntries: load,
    );
    expect(loads, 2);
    final dynamic painter = tester
        .widget<CustomPaint>(
          find.byKey(const ValueKey('chat-scroll-rail-paint')),
        )
        .painter;
    expect(painter.ticks.single.isFavorite, isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('index failures stay explicit and retry the index API', (
    tester,
  ) async {
    var loads = 0;
    await _pumpNavigator(
      tester,
      jumps: [],
      messages: [_message(0, isFavorite: true)],
      loadLocatorEntries: (_, _) async {
        if (++loads == 1) throw StateError('offline');
        return [_preview(0, favorite: true)];
      },
    );
    expect(find.byKey(const ValueKey('chat-scroll-rail-paint')), findsNothing);
    await tester.tap(find.byKey(const ValueKey('chat-message-index-retry')));
    await tester.pumpAndSettle();
    expect(loads, 2);
    final dynamic painter = tester
        .widget<CustomPaint>(
          find.byKey(const ValueKey('chat-scroll-rail-paint')),
        )
        .painter;
    expect(painter.ticks.single.isFavorite, isTrue);
    expect(tester.takeException(), isNull);
  });
}

/// Finds the rail's independent native scroll controller.
ScrollController _railScroll(WidgetTester tester) => tester
    .widget<SingleChildScrollView>(
      find.descendant(
        of: find.byKey(const ValueKey('chat-scroll-rail-hit-target')),
        matching: find.byType(SingleChildScrollView),
      ),
    )
    .controller!;

/// Reads the production painter's active bucket without involving hover state.
int? _activeRailIndex(WidgetTester tester) {
  final dynamic painter = tester
      .widget<CustomPaint>(
        find.byKey(const ValueKey<String>('chat-scroll-rail-paint')),
      )
      .painter;
  return painter.activeIndex as int?;
}

/// Mounts the real navigator with in-memory previews and no native runtime.
Future<void> _pumpNavigator(
  WidgetTester tester, {
  int count = 20,
  bool onLeft = false,
  bool showRail = true,
  bool withLocatorHost = false,
  ChatMessageNavigationController? navigation,
  String chatId = 'rail-test',
  List<ChatMessage>? messages,
  LoadMessageLocatorEntries? loadLocatorEntries,
  required List<int> jumps,
  VoidCallback? onTranscriptTap,
  PointerDownEventListener? onTranscriptPointerDown,
  ScrollController? scrollController,
  double contentHeight = 2000,
  Map<int, ChatScrollMessageAnchor> messageAnchors =
      const <int, ChatScrollMessageAnchor>{},
  ValueNotifier<Map<int, ChatScrollMessageAnchor>>? anchorChanges,
}) async {
  final visibleMessages =
      messages ?? List<ChatMessage>.generate(count, _message);
  final scroll = scrollController ?? ScrollController();
  final anchors = anchorChanges ?? ValueNotifier(messageAnchors);
  if (anchorChanges == null) addTearDown(anchors.dispose);
  final messageNavigation = navigation ?? ChatMessageNavigationController();
  if (navigation == null) addTearDown(messageNavigation.dispose);
  final LoadMessageLocatorEntries load =
      loadLocatorEntries ??
      (_, _) async => <ChatMessageLocatorPreview>[
        for (final message in visibleMessages)
          ChatMessageLocatorPreview(
            messageIndex: message.timestamp,
            timestamp: message.timestamp,
            sender: message.sender,
            displayName: '',
            previewContent: message.displayText,
            contentLength: message.displayText.length,
            displayMode: 'NORMAL',
            isFavorite: message.isFavorite,
          ),
      ];

  if (scrollController == null) addTearDown(scroll.dispose);
  await tester.pumpWidget(
    MaterialApp(
      locale: const Locale('zh'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(
        body: ChatMessageLocatorHost(
          currentChatId: chatId,
          navigation: messageNavigation,
          loadEntries: load,
          onToggleFavorite: (_, _) async {},
          acceptsSidebarRequests: withLocatorHost,
          child: SizedBox(
            width: 360,
            height: 500,
            child: Stack(
              fit: StackFit.expand,
              children: <Widget>[
                if (scrollController != null)
                  Listener(
                    behavior: HitTestBehavior.opaque,
                    onPointerDown: onTranscriptPointerDown,
                    child: SingleChildScrollView(
                      controller: scroll,
                      child: SizedBox(height: contentHeight),
                    ),
                  )
                else
                  GestureDetector(
                    behavior: HitTestBehavior.opaque,
                    onTap: onTranscriptTap,
                    child: const SizedBox.expand(),
                  ),
                ChatScrollNavigator(
                  showRail: showRail,
                  onLeft: onLeft,
                  messages: visibleMessages,
                  currentChatId: chatId,
                  scrollController: scroll,
                  messageAnchors: anchors,
                  viewportHeight: 500,
                  autoScrollToBottom: true,
                  hasNewerDisplayHistory: false,
                  messageNavigation: messageNavigation,
                  loadLocatorEntries: load,
                  onRequestLatestMessages: () async {},
                  onAutoScrollToBottomChanged: (_) {},
                  onJumpToMessageTimestamp: jumps.add,
                  onJumpToMessage: jumps.add,
                  onToggleFavoriteMessage: (_, _) async {},
                  onRequestScrollToBottom: () {},
                  showNavigatorChip: true,
                  onNavigatorChipHidden: () {},
                ),
              ],
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

/// Creates one ordinary transcript message for locator geometry and previews.
ChatMessage _message(
  int index, {
  String roleName = '',
  String? identityTitle,
  bool isFavorite = false,
}) => ChatMessage(
  pluginExtensions: <String, Object?>{
    if (identityTitle != null)
      'host.chat.identity': <String, Object?>{
        'title': identityTitle,
        'avatarUri': null,
      },
  },
  sender: index.isEven ? 'user' : 'ai',
  parts: <MessagePart>[
    MessagePart(
      partId: '$index',
      sequence: 0,
      kind: MessagePartKind.markdown,
      content: 'message $index',
      toolCallId: null,
      toolName: null,
      attributes: const <String, String>{},
    ),
  ],
  timestamp: index,
  roleName: roleName,
  selectedVariantIndex: 0,
  variantCount: 1,
  provider: '',
  modelName: '',
  inputTokens: 0,
  outputTokens: 0,
  cachedInputTokens: 0,
  sentAt: 0,
  waitDurationMs: 0,
  outputDurationMs: 0,
  completedAt: 0,
  displayMode: ChatMessageDisplayMode.normal,
  isFavorite: isFavorite,
  contentStream: null,
);

ChatMessageLocatorPreview _preview(int timestamp, {bool favorite = false}) =>
    ChatMessageLocatorPreview(
      messageIndex: timestamp,
      timestamp: timestamp,
      sender: 'ai',
      displayName: 'Assistant',
      previewContent: 'message $timestamp',
      contentLength: 10,
      displayMode: 'NORMAL',
      isFavorite: favorite,
    );
