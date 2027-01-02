import 'dart:async';

import 'package:flutter/gestures.dart';
import 'package:operit2/ui/features/chat/components/WorkspaceShell.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit_folder_access/operit_folder_access.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatMessageLookupRequests.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart' show ThemeGlassSurface, ThemeConversationStatusHandle;
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/host/AppToastController.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/main/components/CollapsedDrawerContent.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatSelectionTransition.dart';
import 'package:operit2/ui/main/components/DrawerContent.dart';
import 'package:operit2/ui/main/components/DrawerContentDialogs.dart'
    show WorkspaceSettingsDialog;
import 'package:operit2/ui/main/components/DrawerConversationState.dart';
import 'package:operit2/ui/main/components/ChatHistoryTree.dart';
import 'package:operit2/ui/main/components/ConversationDrag.dart';
import 'package:operit2/ui/main/components/NavigationDrawerAppearance.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:operit2/ui/main/layout/SidebarDockPreferences.dart';
import 'package:operit2/ui/main/screens/ScreenRouteRegistry.dart';

/// Verifies independent previews preserve conversation context and workspace isolation.
void main() {
  setUp(() => UserPreferencesManager.appLanguage.value = AppLanguage.chinese);
  tearDown(() {
    UserPreferencesManager.appLanguage.value = AppLanguage.system;
    AppToastController.instance.reset();
  });
  setUpAll(ClientLogger.initialize);
  test(
    'conversation tree keeps surviving orphans visible and rejects cycles',
    () {
      final parent = _history('A', 0),
          child = _history('A', 1, parentChatId: 'A-0');
      final orphan = _history('A', 2, parentChatId: 'deleted-parent');
      final tree = ChatHistoryTree([child, parent, orphan]);
      expect(tree.roots.map((chat) => chat.id), ['A-0', 'A-2']);
      expect(tree.children['A-0'], [child]);
      expect(() => ChatHistoryTree([parent, parent]), throwsStateError);
      expect(
        () => ChatHistoryTree([_history('A', 0, parentChatId: 'A-1'), child]),
        throwsStateError,
      );
    },
  );

  for (final target in [
    'workspace-chat:B-0',
    'workspace-header:workspace:B',
    'workspace-chat:A-1',
  ]) {
    testWidgets('conversation drop on $target', (tester) async {
      final bridge = _DrawerBridge();
      await _pumpDrawer(
        tester,
        bridge,
        [..._histories('A', 2), _history('B', 0)],
        conversationsOnly: true,
        viewportSize: const Size(500, 1200),
      );
      final handle = find.descendant(
        of: find.byKey(const ValueKey('workspace-chat:A-0')),
        matching: find.byType(Draggable<core.ChatHistoryListItem>),
      );
      final gesture = await tester.startGesture(tester.getCenter(handle));
      await gesture.moveBy(const Offset(0, 24));
      await tester.pump();
      final rect = tester.getRect(find.byKey(ValueKey(target)));
      await gesture.moveTo(Offset(rect.left + rect.width * 0.82, rect.center.dy));
      await tester.pump();
      await gesture.up();
      await _pumpSidebar(tester);
      final call = bridge.calls.singleWhere(
        (call) => call.methodName == 'updateChatOrder',
      );
      final moved = (call.args as Map)['movedItem'] as Map;
      expect(moved['id'], 'A-0');
      expect(moved['workspaceId'], target == 'workspace-chat:A-1' ? 'A' : 'B');
      expect(moved['parentChatId'], switch (target) {
        'workspace-chat:A-1' => 'A-1',
        'workspace-chat:B-0' => 'B-0',
        _ => null,
      });
    });
  }

  testWidgets('drop marker follows the pointer and swaps nonadjacent pinned rows', (tester) async {
    final bridge = _DrawerBridge();
    await _pumpDrawer(tester, bridge, [
      for (var i = 0; i < 3; i++) _history('设计笔记', i, pinned: true),
    ], conversationsOnly: true, viewportSize: const Size(320, 640));
    final handle = find.descendant(
      of: find.byKey(const ValueKey('workspace-chat:设计笔记-0')),
      matching: find.byType(Draggable<core.ChatHistoryListItem>),
    );
    final gesture = await tester.startGesture(tester.getCenter(handle));
    await gesture.moveBy(const Offset(0, 24));
    await tester.pump();
    final rect = tester.getRect(find.byKey(const ValueKey('workspace-chat:设计笔记-2')));
    for (final (placement, x, y) in [
      (ChatHistoryPlacement.before, 0.8, 0.1),
      (ChatHistoryPlacement.after, 0.8, 0.9),
      (ChatHistoryPlacement.child, 0.8, 0.5),
      (ChatHistoryPlacement.swap, 0.4, 0.5),
    ]) {
      await gesture.moveTo(rect.topLeft + Offset(x * rect.width, y * rect.height));
      await tester.pump();
      final marker = tester.widget<ConversationDropMarker>(find.byType(ConversationDropMarker));
      expect(marker.placement, placement);
      expect(marker.blocked, isFalse);
      expect(find.byKey(const ValueKey('conversation-drag-guide')), findsNothing);
    }
    await gesture.up();
    await _pumpSidebar(tester);
    expect(find.byKey(const ValueKey('conversation-drag-guide')), findsNothing);
    expect(find.byType(ConversationDropMarker), findsNothing);
    final call = bridge.calls.singleWhere((call) => call.methodName == 'swapChatPositions');
    expect(call.args, {'chatId': '设计笔记-0', 'targetId': '设计笔记-2'});
  });

  testWidgets('drop marker distinguishes pin insertion, unchanged order and cross-pin swap', (tester) async {
    final bridge = _DrawerBridge();
    await _pumpDrawer(tester, bridge, [
      _history('A', 0, pinned: true), _history('A', 1), _history('A', 2),
    ], viewportSize: const Size(360, 700));
    final handle = find.descendant(
      of: find.byKey(const ValueKey('workspace-chat:A-2')),
      matching: find.byType(Draggable<core.ChatHistoryListItem>),
    );
    final pinned = tester.getRect(find.byKey(const ValueKey('workspace-chat:A-0')));
    final prior = tester.getRect(find.byKey(const ValueKey('workspace-chat:A-1')));
    final gesture = await tester.startGesture(tester.getCenter(handle));
    await gesture.moveBy(const Offset(0, -20));
    await tester.pump();
    await gesture.moveTo(prior.bottomCenter - const Offset(0, 2));
    await tester.pump();
    expect(find.byIcon(Icons.block), findsOneWidget);
    await gesture.moveTo(pinned.center);
    await tester.pump();
    expect(find.byIcon(Icons.swap_vert), findsOneWidget);
    await gesture.up();
    await _pumpSidebar(tester);
    expect(find.byType(AlertDialog), findsOneWidget);
    await tester.tap(find.text('取消'));
    await _pumpSidebar(tester);
    expect(bridge.calls.where((c) => c.methodName == 'swapChatPositions'), isEmpty);
    final insert = await tester.startGesture(tester.getCenter(handle));
    await insert.moveBy(const Offset(0, -22));
    await tester.pump();
    await insert.moveTo(pinned.topCenter + const Offset(0, 2));
    await tester.pump();
    expect(find.byIcon(Icons.vertical_align_top), findsOneWidget);
    await insert.up();
    await _pumpSidebar(tester);
    final args = bridge.calls.singleWhere((call) => call.methodName == 'updateChatOrder').args as Map;
    expect((args['movedItem'] as Map)['pinned'], isTrue);
    expect((args['reorderedHistories'] as List).map((row) => row['id']), ['A-2', 'A-0', 'A-1']);
  });

  for (final desktop in [false, true]) {
    testWidgets(
      'workspace and recent previews advance independently / desktop:$desktop',
      (tester) async {
        await _pumpDrawer(
          tester,
          _DrawerBridge(),
          _histories('A', 25),
          conversationsOnly: desktop,
          showRecents: true,
          viewportSize: const Size(500, 2400),
        );
        expect(find.text('展开更多 21'), findsNWidgets(2));
        expect(_recentIds(tester), hasLength(4));
        if (desktop) {
          final project = find.byKey(const ValueKey('workspace-chat:A-0'));
          final recent = find.byKey(const ValueKey('recent-chat:A-0'));
          final recentLimit = find.byKey(const ValueKey('recent-history-limit'));
          expect(tester.getTopLeft(project).dx, tester.getTopLeft(recent).dx);
          expect(
            tester.getTopLeft(_limitButton('A')).dx,
            tester.getTopLeft(recentLimit).dx,
          );
        }
        for (final count in [14, 24, 25, 4]) {
          await tester.tap(_limitButton('A'));
          await _pumpSidebar(tester);
          expect(_workspaceIds(tester), hasLength(count));
          if (count == 14) expect(find.text('展开更多 11'), findsOneWidget);
          expect(_recentIds(tester), hasLength(4));
        }
        await tester.tap(find.byKey(const ValueKey('recent-history-limit')));
        await _pumpSidebar(tester);
        expect(_recentIds(tester), hasLength(14));
        expect(find.text('展开更多 11'), findsOneWidget);
        expect(_workspaceIds(tester), hasLength(4));
      },
    );

    testWidgets(
      'search results recycle 2000 chats / desktop:$desktop',
      (tester) async {
        final bridge = _DrawerBridge();
        await _pumpDrawer(
          tester,
          bridge,
          _histories('A', 2000),
          conversationsOnly: desktop,
          showRecents: true,
          viewportSize: const Size(320, 800),
        );
        final first = find.byKey(const ValueKey('recent-chat:A-0'));
        final original = tester.state(first);
        await tester.tap(find.byTooltip('搜索对话'));
        await _pumpSidebar(tester);
        await tester.enterText(find.byType(TextField), 'A-');
        await _pumpSidebar(tester);
        expect(tester.state(first), same(original));
        expect(
          find.byType(ConversationDrawerItem).evaluate().length,
          lessThan(80),
        );
        expect(
          find.byKey(const ValueKey('workspace-chat:A-1999')),
          findsNothing,
        );
        final controller = tester
            .widget<CustomScrollView>(find.byType(CustomScrollView))
            .controller!;
        for (var pass = 0; pass < 3; pass++) {
          controller.jumpTo(controller.position.maxScrollExtent);
          await _pumpSidebar(tester);
          expect(
            find.byType(ConversationDrawerItem).evaluate().length,
            lessThan(80),
          );
        }
        expect(
          find.byKey(const ValueKey('workspace-chat:A-1999')),
          findsOneWidget,
        );
        expect(original.mounted, isFalse);
        controller.jumpTo(0);
        await _pumpSidebar(tester);
        expect(first, findsOneWidget);
        expect(tester.state(first), isNot(same(original)));
        expect(_recentIds(tester).length, lessThan(40));
        controller.jumpTo(12000);
        await _pumpSidebar(tester);
        expect(_recentIds(tester), isNotEmpty);
        expect(_recentIds(tester), isNot(contains('A-0')));
        expect(
          find.byType(ConversationDrawerItem).evaluate().length,
          lessThan(80),
        );
        expect(tester.takeException(), isNull);
      },
    );

    testWidgets(
      'workspace branches collapse independently and search reveals ancestors / desktop:$desktop',
      (tester) async {
        final bridge = _DrawerBridge();
        final histories = [
          _history('A', 0),
          _history('A', 1, parentChatId: 'A-0'),
          _history('A', 2, parentChatId: 'A-1'),
        ];
        await _pumpDrawer(
          tester,
          bridge,
          histories,
          conversationsOnly: desktop,
          showRecents: true,
        );
        expect(_workspaceIds(tester), ['A-0']);
        await tester.tap(find.byKey(const ValueKey('chat-children:A-0')));
        await _pumpSidebar(tester);
        expect(_workspaceIds(tester), ['A-0', 'A-1']);
        await tester.tap(find.byKey(const ValueKey('chat-children:A-1')));
        await _pumpSidebar(tester);
        expect(_workspaceIds(tester), ['A-0', 'A-1', 'A-2']);
        await tester.tap(find.byKey(const ValueKey('chat-children:A-0')));
        await _pumpSidebar(tester);
        expect(_workspaceIds(tester), ['A-0']);
        await tester.tap(find.byTooltip('搜索对话'));
        await _pumpSidebar(tester);
        await tester.enterText(find.byType(TextField), 'A-2');
        await _pumpSidebar(tester);
        expect(_workspaceIds(tester), ['A-0', 'A-1', 'A-2']);
        await tester.enterText(find.byType(TextField), '');
        await _pumpSidebar(tester);
        expect(_workspaceIds(tester), ['A-0']);
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets('workspace and group headers share the recycling viewport', (
    tester,
  ) async {
    final bridge = _DrawerBridge();
    await _pumpDrawer(tester, bridge, [
      for (var project = 0; project < 200; project++)
        for (var group = 0; group < 3; group++)
          _history('P$project', group, groupName: 'G$group'),
    ], viewportSize: const Size(320, 800));

    /// Counts directory controls, including the viewport's nearby cache.
    int headers(String prefix) => find
        .byWidgetPredicate((widget) {
          final key = widget.key;
          return key is ValueKey<String> && key.value.startsWith(prefix);
        })
        .evaluate()
        .length;

    expect(headers('workspace-header:'), lessThan(10));
    expect(headers('workspace-group:'), lessThan(30));
    final controller = tester
        .widget<CustomScrollView>(find.byType(CustomScrollView))
        .controller!;
    for (var pass = 0; pass < 3; pass++) {
      controller.jumpTo(controller.position.maxScrollExtent);
      await _pumpSidebar(tester);
    }
    expect(find.byKey(const ValueKey('workspace-chat:P199-2')), findsOneWidget);
    expect(headers('workspace-header:'), lessThan(10));
    expect(headers('workspace-group:'), lessThan(30));
    expect(tester.takeException(), isNull);
  });

  testWidgets('failure and approval replace unread and running dots', (tester) async {
    final bridge = _DrawerBridge();
    bridge._preferencesFor('chat_replies.preferences.json')['reply:A-0'] = '100:1';
    final histories = _histories('A', 2);
    await _pumpDrawer(tester, bridge, histories, streamingIds: {'A-1'}, attention: {
      'A-0': DrawerAttention.failed,
      'A-1': DrawerAttention.approval,
    });

    /// Locates the status in a single workspace row.
    Finder handle(int index) => find.descendant(
      of: find.byKey(ValueKey('workspace-chat:A-$index')),
      matching: find.byType(ThemeConversationStatusHandle),
    );
    final failed = tester.widget<ThemeConversationStatusHandle>(handle(0));
    final approval = tester.widget<ThemeConversationStatusHandle>(handle(1));
    expect(failed.attentionColor, Theme.of(tester.element(handle(0))).colorScheme.error);
    expect(failed.unread, isFalse);
    expect(approval.attentionColor, Colors.orange.shade700);
    expect(approval.isRunning, isFalse);
    await _pumpDrawer(tester, bridge, histories, streamingIds: {'A-1'});
    expect(tester.widget<ThemeConversationStatusHandle>(handle(1)).isRunning, isTrue);
    expect(tester.widget<ThemeConversationStatusHandle>(handle(0)).unread, isTrue);
  });

  testWidgets('a completed reply stays visible until its revision is read', (tester) async {
    final bridge = _DrawerBridge();
    const file = 'chat_replies.preferences.json';
    final values = bridge._preferencesFor(file);
    final histories = [for (var i = 0; i < 7; i++) _history('A', i)];
    final dot = find.byKey(const ValueKey('conversation-unread-indicator'));
    values['reply:A-6'] = '100:1';
    await _pumpDrawer(tester, bridge, histories, streamingIds: {'A-6'});
    expect(dot, findsNothing);
    await _pumpDrawer(tester, bridge, histories);
    expect(dot, findsOneWidget);
    expect(_workspaceIds(tester), contains('A-6'));
    values['read:A-6'] = '100:0';
    bridge._emitPreferences(file);
    await _pumpSidebar(tester);
    expect(dot, findsOneWidget);
    values['read:A-6'] = '100:1';
    bridge._emitPreferences(file);
    await _pumpSidebar(tester);
    expect(dot, findsNothing);
    expect(_workspaceIds(tester), isNot(contains('A-6')));
  });

  testWidgets('unread and failed children do not retain preview roots', (tester) async {
    final bridge = _DrawerBridge();
    bridge._preferencesFor('chat_replies.preferences.json')['reply:A-6'] = '100:1';
    await _pumpDrawer(
      tester,
      bridge,
      [
        ..._histories('A', 6),
        _history('A', 6, parentChatId: 'A-4'),
        _history('A', 7, parentChatId: 'A-5'),
      ],
      attention: {'A-7': DrawerAttention.failed},
    );
    expect(_workspaceIds(tester), ['A-0', 'A-1', 'A-2', 'A-3']);
    expect(find.text('展开更多 2'), findsOneWidget);
    await tester.tap(_limitButton('A'));
    await _pumpSidebar(tester);
    expect(_workspaceIds(tester), containsAll(['A-4', 'A-5']));
  });

  testWidgets(
    'workspace preview retains parents of active descendants and counts roots',
    (tester) async {
      final bridge = _DrawerBridge();
      final histories = [
        for (var i = 0; i < 6; i++) _history('A', i),
        _history('A', 6, parentChatId: 'A-5'),
      ];
      await _pumpDrawer(tester, bridge, histories, streamingIds: {'A-6'});
      expect(_workspaceIds(tester), ['A-0', 'A-1', 'A-2', 'A-3', 'A-5']);
      expect(find.text('展开更多 1'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('chat-children:A-5')));
      await _pumpSidebar(tester);
      expect(_workspaceIds(tester).last, 'A-6');
      await _pumpDrawer(tester, bridge, histories, streamingIds: {'A-6'});
      expect(_workspaceIds(tester).last, 'A-6');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'children follow their parent group and missing parents remain roots',
    (tester) async {
      final bridge = _DrawerBridge();
      final histories = [
        _history('A', 0, groupName: 'Research'),
        _history('A', 1, parentChatId: 'A-0'),
        _history('A', 2, parentChatId: 'missing-parent', groupName: 'Research'),
      ];
      await _pumpDrawer(tester, bridge, histories);
      expect(_workspaceIds(tester), ['A-0', 'A-2']);
      expect(find.text('未分组'), findsNothing);
      await tester.tap(find.byKey(const ValueKey('chat-children:A-0')));
      await _pumpSidebar(tester);
      expect(_workspaceIds(tester), ['A-0', 'A-1', 'A-2']);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'desktop recents combine projects and unbound chats in activity order',
    (tester) async {
      final bridge = _DrawerBridge();
      final histories = [
        _history('A', 0, pinned: true, updatedAt: '2026-11-04T06:00:00Z'),
        _history(
          'B',
          0,
          groupName: 'Design',
          updatedAt: '2026-11-04T16:30:00+08:00',
        ),
        _history(
          'unbound',
          0,
          unbound: true,
          updatedAt: '2026-11-04T07:00:00Z',
        ),
        _history('A', 1, updatedAt: '2026-11-04T08:00:00Z'),
        _history('B', 1, updatedAt: '2026-11-04T08:00:00Z'),
        core.ChatHistoryListItem.fromJson({
          ..._history('missing', 0, updatedAt: 'invalid').toJson(),
          'workspaceName': null,
        }),
      ];
      await _pumpDrawer(
        tester,
        bridge,
        histories,
        currentChatId: 'B-0',
        conversationsOnly: true,
      );
      expect(find.text('最近会话'), findsOneWidget);
      expect(find.text('未关联项目'), findsOneWidget);
      expect(_recentIds(tester), ['B-0', 'A-1', 'B-1', 'unbound-0']);
      final recentRow = tester.widget<ConversationDrawerItem>(
        find.byKey(const ValueKey('recent-chat:B-0')),
      );
      expect(recentRow.selected, isTrue);
      expect(recentRow.history.workspaceId, 'B');
      expect(recentRow.history.group, 'Design');
      expect(recentRow.canAcceptDrop(histories[4]), isFalse);
      recentRow.onMoveTo(histories[4], ChatHistoryPlacement.after);
      await _pumpSidebar(tester);
      expect(
        bridge.calls.where((call) => call.methodName == 'updateChatOrder'),
        isEmpty,
      );
      await tester.tap(find.byKey(const ValueKey('recent-history-limit')));
      await _pumpSidebar(tester);
      expect(_recentIds(tester), [
        'B-0',
        'A-1',
        'B-1',
        'unbound-0',
        'A-0',
        'missing-0',
      ]);
      await tester.tap(find.byKey(const ValueKey('recent-history-header')));
      await _pumpSidebar(tester);
      expect(_recentIds(tester), isEmpty);
      expect(_workspaceIds(tester), [
        'unbound-0',
        'A-0',
        'A-1',
        'B-0',
        'B-1',
        'missing-0',
      ]);
      await tester.tap(find.byKey(const ValueKey('recent-history-header')));
      await _pumpSidebar(tester);
      await tester.tap(find.byKey(const ValueKey('recent-history-limit')));
      await _pumpSidebar(tester);
      expect(_recentIds(tester), ['B-0', 'A-1', 'B-1', 'unbound-0']);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'desktop recents exist with only bound chats and update with canonical metadata',
    (tester) async {
      final bridge = _DrawerBridge();
      final first = _history('A', 0, updatedAt: '2026-11-04T06:00:00Z');
      final second = _history(
        'B',
        0,
        groupName: 'Design',
        updatedAt: '2026-11-04T08:00:00Z',
      );
      await _pumpDrawer(tester, bridge, [
        first,
        second,
      ], conversationsOnly: true);
      expect(find.text('未关联项目'), findsNothing);
      expect(_recentIds(tester), ['B-0', 'A-0']);
      await tester.tap(find.byKey(const ValueKey('recent-chat:B-0')));
      await _pumpSidebar(tester);
      final activated = bridge.calls.singleWhere(
        (call) => call.methodName == 'switchChat',
      );
      expect((activated.args as Map)['chatId'], 'B-0');
      expect(
        bridge.calls.where((call) => call.methodName == 'updateChatGroups'),
        isEmpty,
      );
      expect(
        bridge.calls.where((call) => call.methodName == 'bindChatToWorkspace'),
        isEmpty,
      );
      final changed = core.ChatHistoryListItem.fromJson({
        ...first.toJson(),
        'title': 'Updated A',
        'updatedAt': '2026-11-04T09:00:00Z',
      });
      await _pumpDrawer(
        tester,
        bridge,
        [changed, second],
        currentChatId: 'B-0',
        conversationsOnly: true,
      );
      expect(_recentIds(tester), ['A-0', 'B-0']);
      expect(
        tester
            .widget<ConversationDrawerItem>(
              find.byKey(const ValueKey('recent-chat:A-0')),
            )
            .title,
        'Updated A',
      );
      for (final prefix in ['recent', 'workspace']) {
        final selected = tester.widget<ConversationDrawerItem>(
          find.byKey(ValueKey('$prefix-chat:B-0')),
        );
        expect(selected.selected, isTrue);
        expect(selected.history.workspaceId, 'B');
        expect(selected.history.group, 'Design');
      }
      await _pumpDrawer(tester, bridge, [changed], conversationsOnly: true);
      expect(_recentIds(tester), ['A-0']);
      expect(find.byKey(const ValueKey('recent-chat:B-0')), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('desktop lists flat projects and groups unbound conversations', (
    tester,
  ) async {
    await _pumpDrawer(
      tester,
      _DrawerBridge(),
      [
        _history('recent', 0, unbound: true),
        _history('recent', 1, unbound: true, groupName: 'Research'),
        _history('A', 0),
        _history('A', 1, groupName: 'Old group'),
        _history('B', 0, groupName: 'Design'),
      ],
      currentChatId: 'A-0',
      conversationsOnly: true,
    );
    expect(
      find.byKey(const ValueKey('desktop-workspace-picker')),
      findsNothing,
    );
    expect(_workspaceIds(tester), [
      'recent-0',
      'recent-1',
      'A-0',
      'A-1',
      'B-0',
    ]);
    expect(find.text('未分组'), findsOneWidget);
    expect(find.text('Research'), findsOneWidget);
    expect(find.text('Old group'), findsNothing);
    expect(find.text('Design'), findsNothing);
    final toolbar = find.byKey(const ValueKey('workspace-create-toolbar'));
    final project = find.byKey(const ValueKey('workspace-header:workspace:A'));
    expect(
      tester.getTopLeft(project).dy,
      greaterThan(tester.getBottomLeft(toolbar).dy),
    );
    final group = _unboundGroup('Research');
    await tester.tap(group);
    await _pumpSidebar(tester);
    expect(_workspaceIds(tester), ['recent-0', 'A-0', 'A-1', 'B-0']);
    await tester.tap(project);
    await _pumpSidebar(tester);
    expect(_workspaceIds(tester), ['recent-0', 'B-0']);
    await tester.tap(project);
    await _pumpSidebar(tester);
    expect(_workspaceIds(tester), ['recent-0', 'A-0', 'A-1', 'B-0']);
    await tester.tap(group);
    await _pumpSidebar(tester);
    expect(_workspaceIds(tester), [
      'recent-0',
      'recent-1',
      'A-0',
      'A-1',
      'B-0',
    ]);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'desktop creation inherits active chat and project actions stay explicit',
    (tester) async {
      final bridge = _DrawerBridge();
      final unbound = _history('recent', 0, unbound: true);
      await _pumpDrawer(
        tester,
        bridge,
        [unbound, _history('A', 0), _history('B', 0)],
        currentChatId: 'A-0',
        conversationsOnly: true,
      );
      await tester.tap(find.byKey(const ValueKey('workspace-create-chat')));
      await _pumpSidebar(tester);
      var calls = bridge.calls.where(
        (call) => call.methodName == 'createNewChat',
      );
      expect((calls.last.args as Map)['workspaceId'], 'A');
      for (final entry in [('B', 'B'), ('unbound', null)]) {
        final header = find.byKey(
          ValueKey('workspace-header:workspace:${entry.$1}'),
        );
        await tester.tap(
          find.descendant(of: header, matching: find.byTooltip('项目操作')),
        );
        await _pumpSidebar(tester);
        expect(
          find.text('新建分组'),
          entry.$2 == null ? findsOneWidget : findsNothing,
        );
        expect(
          find.text('删除工作区'),
          entry.$2 == null ? findsNothing : findsOneWidget,
        );
        await tester.tap(find.text('新建对话').last);
        await _pumpSidebar(tester);
        calls = bridge.calls.where(
          (call) => call.methodName == 'createNewChat',
        );
        expect((calls.last.args as Map)['workspaceId'], entry.$2);
      }
      expect(calls, hasLength(3));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'desktop search reveals collapsed projects and groups without changing folds',
    (tester) async {
      await _pumpDrawer(
        tester,
        _DrawerBridge(),
        [
          _history('A', 0),
          _history('B', 0, unbound: true, groupName: 'Design'),
        ],
        currentChatId: 'A-0',
        conversationsOnly: true,
      );
      await tester.tap(find.text('Design'));
      await _pumpSidebar(tester);
      await tester.tap(
        find.byKey(const ValueKey('workspace-header:workspace:unbound')),
      );
      await _pumpSidebar(tester);
      await tester.tap(find.byKey(const ValueKey('recent-history-header')));
      await _pumpSidebar(tester);
      expect(_recentIds(tester), isEmpty);
      await tester.tap(find.byTooltip('搜索对话'));
      await _pumpSidebar(tester);
      await tester.enterText(find.byType(TextField), 'B-0');
      await _pumpSidebar(tester);
      expect(_workspaceIds(tester), ['B-0']);
      expect(_recentIds(tester), ['B-0']);
      expect(find.text('Design'), findsOneWidget);
      await tester.tap(find.byTooltip('收起搜索'));
      await _pumpSidebar(tester);
      expect(_recentIds(tester), isEmpty);
      expect(_workspaceIds(tester), ['A-0']);
      await tester.tap(
        find.byKey(const ValueKey('workspace-header:workspace:unbound')),
      );
      await _pumpSidebar(tester);
      expect(find.text('Design'), findsOneWidget);
      expect(_workspaceIds(tester), ['A-0']);
      await tester.tap(find.text('Design'));
      await _pumpSidebar(tester);
      expect(_workspaceIds(tester), ['B-0', 'A-0']);
      await tester.tap(find.byTooltip('搜索对话'));
      await _pumpSidebar(tester);
      await tester.enterText(find.byType(TextField), 'no-match');
      await _pumpSidebar(tester);
      expect(find.text('没有匹配的会话'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  for (final desktop in [false, true]) {
    testWidgets('drawer restores folded headings on remount desktop:$desktop', (
      tester,
    ) async {
      final bridge = _DrawerBridge();
      final histories = [
        _history('A', 0),
        _history('B', 0, unbound: true, groupName: 'Design'),
      ];

      /// Recreates the drawer while retaining only the preference store.
      Future<void> reopen() async {
        await tester.pumpWidget(const SizedBox.shrink());
        await _pumpDrawer(
          tester,
          bridge,
          histories,
          conversationsOnly: desktop,
          showRecents: true,
        );
      }

      await reopen();
      final project = find.byKey(const ValueKey('workspace-header:workspace:A'));
      final recent = find.byKey(const ValueKey('recent-history-header'));
      for (final header in [project, recent, find.text('Design')]) {
        await tester.tap(header);
        await _pumpSidebar(tester);
      }
      await reopen();
      expect(_workspaceIds(tester), isEmpty);
      expect(_recentIds(tester), isEmpty);
      await tester.tap(project);
      await _pumpSidebar(tester);
      await reopen();
      expect(_workspaceIds(tester), ['A-0']);
      expect(_recentIds(tester), isEmpty);
    });
  }

  testWidgets(
    'desktop starts with all projects open independently of the mobile drawer',
    (tester) async {
      final bridge = _DrawerBridge();
      final histories = [_history('A', 0), _history('B', 0)];
      await _pumpDrawer(tester, bridge, histories);
      await tester.tap(find.text('B'));
      await _pumpSidebar(tester);
      expect(_workspaceIds(tester), ['A-0']);
      await _pumpDrawer(tester, bridge, histories, conversationsOnly: true);
      expect(_workspaceIds(tester), ['A-0', 'B-0']);
      await _pumpDrawer(tester, bridge, histories);
      expect(_workspaceIds(tester), ['A-0']);
      await tester.tap(find.text('B'));
      await _pumpSidebar(tester);
      expect(_workspaceIds(tester), ['A-0', 'B-0']);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'desktop isolates project previews from creation in unbound groups',
    (tester) async {
      final bridge = _DrawerBridge();
      await _pumpDrawer(
        tester,
        bridge,
        [
          ..._histories('A', 6),
          _history('B', 0, unbound: true, groupName: 'Design'),
        ],
        currentChatId: 'A-0',
        conversationsOnly: true,
      );
      expect(_workspaceIds(tester), ['B-0', 'A-0', 'A-1', 'A-2', 'A-3']);
      await tester.tap(_limitButton('A'));
      await _pumpSidebar(tester);
      expect(_workspaceIds(tester), [
        'B-0',
        'A-0',
        'A-1',
        'A-2',
        'A-3',
        'A-4',
        'A-5',
      ]);
      final group = _unboundGroup('Design');
      await tester.tap(
        find.descendant(of: group, matching: find.byTooltip('分组操作')),
      );
      await _pumpSidebar(tester);
      expect(find.text('重命名'), findsOneWidget);
      expect(find.text('解散分组'), findsOneWidget);
      await tester.tap(find.text('新建对话').last);
      await _pumpSidebar(tester);
      final created = bridge.calls.lastWhere(
        (call) => call.methodName == 'createNewChat',
      );
      expect((created.args as Map)['workspaceId'], isNull);
      final grouped = bridge.calls.lastWhere(
        (call) => call.methodName == 'updateChatGroups',
      );
      expect((grouped.args as Map)['groupName'], 'Design');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('desktop creation stays fixed while all projects scroll', (
    tester,
  ) async {
    final projects = List.generate(18, (index) => '项目 $index 的长名称用于检查窄栏显示');
    await _pumpDrawer(
      tester,
      _DrawerBridge(),
      [for (final project in projects) _history(project, 0)],
      currentChatId: '${projects.first}-0',
      conversationsOnly: true,
    );
    final toolbar = find.byKey(const ValueKey('workspace-create-toolbar'));
    final before = tester.getTopLeft(toolbar);
    final scroll = find.byKey(
      const PageStorageKey<String>('desktop-workspace-scroll'),
    );
    await tester.drag(scroll, const Offset(0, -500));
    await _pumpSidebar(tester);
    expect(tester.getTopLeft(toolbar), before);
    expect(
      find.byKey(const ValueKey('workspace-create-chat')).hitTestable(),
      findsOneWidget,
    );
    final last = find.byKey(
      ValueKey('workspace-header:workspace:${projects.last}'),
    );
    await tester.scrollUntilVisible(
      last,
      420,
      scrollable: find
          .descendant(of: scroll, matching: find.byType(Scrollable))
          .first,
    );
    await _pumpSidebar(tester);
    expect(last.hitTestable(), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('unbound groups keep controls and bound rows stay flat', (
    tester,
  ) async {
    await _pumpDrawer(tester, _DrawerBridge(), [
      _history('unbound', 0, unbound: true),
      _history('unbound', 1, unbound: true, groupName: 'Research'),
      _history('A', 0),
      _history('A', 1, groupName: 'Old group'),
    ]);
    expect(find.text('未关联项目'), findsOneWidget);
    expect(find.text('未分组'), findsOneWidget);
    expect(find.text('Research'), findsOneWidget);
    expect(find.text('Old group'), findsNothing);
    expect(_visibleIds(tester), ['unbound-0', 'unbound-1', 'A-0', 'A-1']);
    for (final row in tester.widgetList<ConversationDrawerItem>(
      find.byType(ConversationDrawerItem),
    )) {
      expect(row.nested, isFalse);
    }
    expect(
      tester.getTopLeft(find.text('A-1')).dx,
      tester.getTopLeft(find.text('A-0')).dx,
    );
    final defaultGroup = find.byKey(
      const ValueKey('workspace-group:workspace:unbound'),
    );
    expect(
      find.descendant(of: defaultGroup, matching: find.byTooltip('分组操作')),
      findsOneWidget,
    );
    await tester.tap(defaultGroup);
    await _pumpSidebar(tester);
    expect(_visibleIds(tester), ['unbound-1', 'A-0', 'A-1']);
    await tester.tap(defaultGroup);
    await _pumpSidebar(tester);
    expect(_visibleIds(tester), ['unbound-0', 'unbound-1', 'A-0', 'A-1']);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'chat activation submits Core work without waiting for another frame',
    (tester) async {
      final bridge = _DrawerBridge();
      await _pumpDrawer(tester, bridge, [_history('fast', 0)]);
      final row = tester.widget<ConversationDrawerItem>(
        find.byType(ConversationDrawerItem),
      );
      row.onClick();
      expect(
        bridge.calls.where((call) => call.methodName == 'switchChat'),
        hasLength(1),
      );
      ChatSelectionTransition.complete('fast-0');
      await tester.pump();
    },
  );

  for (final entry in <(String, bool)>[('搜索消息', false), ('查看收藏', true)]) {
    testWidgets(
      'sidebar ${entry.$1} activates the selected conversation first',
      (tester) async {
        final bridge = _DrawerBridge();
        await _pumpDrawer(tester, bridge, [
          _history('lookup', 0),
        ], currentChatId: 'another-chat');
        final l10n = AppLocalizations.of(
          tester.element(find.byType(DrawerContent)),
        )!;
        final row = find.byType(ConversationDrawerItem);
        await tester.tap(
          row,
          buttons: kSecondaryMouseButton,
          kind: PointerDeviceKind.mouse,
        );
        await _pumpSidebar(tester);
        await tester.tap(
          find.text(
            entry.$2
                ? l10n.messageLocatorViewFavorites
                : l10n.messageLocatorSearchMessages,
          ),
        );
        await _pumpSidebar(tester);
        final calls = bridge.calls.where(
          (call) => call.methodName == 'switchChat',
        );
        expect(calls, hasLength(1));
        expect((calls.single.args as Map)['chatId'], 'lookup-0');
        final request = ChatMessageLookupRequests.requests.value!;
        expect(request.chatId, 'lookup-0');
        expect(request.favoritesOnly, entry.$2);
        ChatMessageLookupRequests.consume(request);
        ChatSelectionTransition.complete('lookup-0');
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets('brand header constrains plugin tabs inside narrow drawers', (
    tester,
  ) async {
    for (final scale in [1.0, 1.4]) {
      for (final (headerWidth, tabWidth) in [(195.0, 98.0), (125.0, 245.0)]) {
        await tester.pumpWidget(
          MaterialApp(
            locale: const Locale('zh'),
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            supportedLocales: AppLocalizations.supportedLocales,
            home: Scaffold(
              body: MediaQuery(
                data: MediaQueryData(textScaler: TextScaler.linear(scale)),
                child: Align(
                  alignment: Alignment.topLeft,
                  child: SizedBox(
                    width: headerWidth,
                    child: SidebarInfoCard(
                      brandName: 'Operit',
                      appearance: const NavigationDrawerAppearance(
                        containerColor: Colors.white,
                        titleColor: Colors.black,
                        statusAvailableColor: Colors.blue,
                        itemColor: Colors.black87,
                        buttonContainerColor: Colors.white70,
                        selectedContainerColor: Colors.blue,
                        selectedContentColor: Colors.white,
                        dividerColor: Colors.black12,
                        transparentSurfaceEnabled: false,
                      ),
                      trailing: SizedBox(
                        key: const ValueKey('test-tab-switch'),
                        width: tabWidth,
                        height: 23,
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        final tabs = tester.getRect(
          find.byKey(const ValueKey('test-tab-switch')),
        );
        final brand = tester.getRect(find.text('Operit'));
        expect(tabs.right, lessThanOrEqualTo(headerWidth));
        expect(brand.right, lessThanOrEqualTo(tabs.left));
        expect(brand.width, greaterThan(0));
        if (headerWidth == 195) expect(tabs.width, 98);
      }
    }
  });

  testWidgets(
    'workspace retains the legacy compact create bar and scrolling brand header',
    (tester) async {
      await _pumpDrawer(tester, _DrawerBridge(), _histories('A', 6));
      final create = find.byKey(const ValueKey('workspace-create-chat'));
      expect(tester.getSize(create).height, 34);
      expect(
        find.descendant(of: create, matching: find.byIcon(Icons.add_rounded)),
        findsOneWidget,
      );
      expect(
        find.ancestor(of: create, matching: find.byType(FilledButton)),
        findsNothing,
      );
      final scroll = find.byKey(
        const PageStorageKey<String>('drawer-history-scroll'),
      );
      expect(
        find.descendant(of: scroll, matching: find.byType(SidebarInfoCard)),
        findsOneWidget,
      );
      expect(
        find.descendant(
          of: scroll,
          matching: find.byKey(const ValueKey('chat-sidebar-segmented-switch')),
        ),
        findsOneWidget,
      );
      expect(find.ancestor(of: create, matching: scroll), findsOneWidget);
      final surface = tester.widget<ThemeGlassSurface>(
        find
            .ancestor(of: create, matching: find.byType(ThemeGlassSurface))
            .first,
      );
      expect(surface.borderRadius, BorderRadius.circular(17));
      expect(
        surface.color,
        Theme.of(tester.element(create)).colorScheme.primaryContainer,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'conversation paint and hit bounds fill the row without moving title centers',
    (tester) async {
      final bridge = _DrawerBridge();
      await _pumpDrawer(
        tester,
        bridge,
        _histories('A', 2),
        currentChatId: 'A-0',
        conversationsOnly: true,
      );
      for (final prefix in ['recent', 'workspace']) {
        final centers = <double>[];
        for (final id in ['A-0', 'A-1']) {
          final row = find.byKey(ValueKey('$prefix-chat:$id'));
          final item = tester.widget<ConversationDrawerItem>(row);
          final rowRect = tester.getRect(row);
          final ink = find.descendant(
            of: row,
            matching: find.byWidgetPredicate(
              (widget) => widget is InkWell && widget.onTap == item.onClick,
            ),
          );
          final inkRect = tester.getRect(ink);
          final title = find.descendant(of: row, matching: find.text(id));
          centers.add(tester.getCenter(title).dy);
          expect(rowRect.height, 30);
          expect(inkRect.top, rowRect.top + 1);
          expect(inkRect.bottom, rowRect.bottom - 1);
          expect(tester.getCenter(title).dy, rowRect.center.dy);
          final material = find
              .ancestor(of: ink, matching: find.byType(Material))
              .first;
          expect(tester.getRect(material), inkRect);
          for (final y in [inkRect.top + 1, inkRect.bottom - 1]) {
            final before = bridge.calls
                .where((call) => call.methodName == 'switchChat')
                .length;
            await tester.tapAt(Offset(inkRect.center.dx, y));
            await _pumpSidebar(tester);
            final switches = bridge.calls
                .where((call) => call.methodName == 'switchChat')
                .toList();
            expect(switches.length, before + 1);
            expect((switches.last.args as Map)['chatId'], id);
          }
        }
        expect(centers[1] - centers[0], 30);
      }
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'workspace headers stay compact and conversation rows have no extra rail',
    (tester) async {
      await _pumpDrawer(tester, _DrawerBridge(), _histories('A', 2));
      final header = find.byKey(const ValueKey('workspace-header:workspace:A'));
      final containers = tester.widgetList<Container>(
        find.descendant(of: header, matching: find.byType(Container)),
      );
      expect(
        containers.where(
          (container) =>
              container.constraints?.maxWidth == 3 &&
              container.constraints?.maxHeight == 17,
        ),
        isEmpty,
      );
      for (final item in tester.widgetList<ConversationDrawerItem>(
        find.byType(ConversationDrawerItem),
      )) {
        expect(item.workspaceStyle, isTrue);
        expect(item.nested, isFalse);
      }
      await tester.tap(find.byTooltip('搜索对话'));
      await _pumpSidebar(tester);
      expect(
        find.ancestor(
          of: find.byType(ConversationSearchField),
          matching: find.byType(AnimatedSize),
        ),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('each group has an independent and reversible preview', (
    tester,
  ) async {
    final bridge = _DrawerBridge();
    await _pumpDrawer(tester, bridge, <core.ChatHistoryListItem>[
      ..._histories('A', 6),
      ..._histories('B', 6),
    ]);
    expect(_visibleIds(tester), <String>[
      'A-0',
      'A-1',
      'A-2',
      'A-3',
      'B-0',
      'B-1',
      'B-2',
      'B-3',
    ]);
    expect(find.text('展开更多 2'), findsNWidgets(2));

    await tester.tap(_limitButton('A'));
    await _pumpSidebar(tester);
    expect(find.text('收起'), findsOneWidget);
    expect(find.text('A-5'), findsOneWidget);
    expect(find.text('B-4'), findsNothing);

    await tester.tap(_limitButton('A'));
    await _pumpSidebar(tester);
    expect(find.text('A-4'), findsNothing);
    expect(find.text('B-3'), findsOneWidget);
    expect(find.text('展开更多 2'), findsNWidgets(2));
    expect(tester.takeException(), isNull);
  });

  testWidgets('collapsing a group never changes another group preview', (
    tester,
  ) async {
    await _pumpDrawer(tester, _DrawerBridge(), <core.ChatHistoryListItem>[
      ..._histories('A', 6),
      ..._histories('B', 6),
    ]);
    await tester.tap(_limitButton('A'));
    await _pumpSidebar(tester);
    await tester.tap(find.text('A'));
    await _pumpSidebar(tester);
    expect(find.text('A-0'), findsNothing);
    expect(find.text('B-3'), findsOneWidget);
    expect(find.text('B-4'), findsNothing);
    expect(_limitButton('A'), findsNothing);

    await tester.tap(find.text('A'));
    await _pumpSidebar(tester);
    expect(find.text('A-5'), findsOneWidget);
    expect(find.text('收起'), findsOneWidget);
    expect(find.text('B-4'), findsNothing);
    await tester.tap(_limitButton('A'));
    await _pumpSidebar(tester);
  });

  testWidgets(
    'previews keep current pinned and streaming conversations visible',
    (tester) async {
      final histories = <core.ChatHistoryListItem>[
        ..._histories('A', 5),
        _history('A', 5, pinned: true),
        _history('A', 6),
        _history('A', 7),
      ];
      await _pumpDrawer(
        tester,
        _DrawerBridge(),
        histories,
        currentChatId: 'A-4',
        streamingIds: <String>{'A-6'},
      );
      expect(_visibleIds(tester), <String>[
        'A-0',
        'A-1',
        'A-2',
        'A-3',
        'A-4',
        'A-5',
        'A-6',
      ]);
      expect(find.text('展开更多 1'), findsOneWidget);
      await tester.tap(_limitButton('A'));
      await _pumpSidebar(tester);
      expect(find.text('A-7'), findsOneWidget);
      await tester.tap(_limitButton('A'));
      await _pumpSidebar(tester);
      expect(find.text('A-7'), findsNothing);
      expect(
        tester
            .widgetList<ConversationDrawerItem>(
              find.byType(ConversationDrawerItem),
            )
            .singleWhere((item) => item.history.id == 'A-4')
            .selected,
        isTrue,
      );
      expect(find.text('A-5'), findsOneWidget);
      expect(find.text('A-6'), findsOneWidget);
    },
  );

  testWidgets(
    'expanded groups include new conversations without another click',
    (tester) async {
      final bridge = _DrawerBridge();
      await _pumpDrawer(tester, bridge, _histories('A', 6));
      await tester.tap(_limitButton('A'));
      await _pumpSidebar(tester);
      await _pumpDrawer(tester, bridge, _histories('A', 8));
      expect(find.text('A-7'), findsOneWidget);
      expect(find.text('收起'), findsOneWidget);
      expect(find.text('展开更多 2'), findsNothing);
      await tester.tap(_limitButton('A'));
      await _pumpSidebar(tester);
      expect(find.text('展开更多 4'), findsOneWidget);
    },
  );

  testWidgets('search includes hidden rows and preserves preview expansion', (
    tester,
  ) async {
    await _pumpDrawer(tester, _DrawerBridge(), _histories('A', 6));
    await tester.tap(find.byTooltip('搜索对话'));
    await _pumpSidebar(tester);
    await tester.enterText(find.byType(TextField), 'A-5');
    await _pumpSidebar(tester);
    expect(_workspaceIds(tester), <String>['A-5']);
    expect(_recentIds(tester), <String>['A-5']);
    expect(_limitButton('A'), findsNothing);
    await tester.enterText(find.byType(TextField), '');
    await _pumpSidebar(tester);
    expect(find.text('A-5'), findsNothing);
    await tester.tap(_limitButton('A'));
    await _pumpSidebar(tester);
    await tester.enterText(find.byType(TextField), 'A-5');
    await _pumpSidebar(tester);
    await tester.enterText(find.byType(TextField), '');
    await _pumpSidebar(tester);
    expect(find.text('A-5'), findsOneWidget);
    expect(find.text('收起'), findsOneWidget);
  });

  testWidgets(
    'switching the current conversation updates the collapsed preview',
    (tester) async {
      final bridge = _DrawerBridge();
      final histories = _histories('A', 7);
      await _pumpDrawer(tester, bridge, histories, currentChatId: 'A-6');
      expect(find.text('A-6'), findsOneWidget);
      expect(find.text('展开更多 2'), findsOneWidget);
      await _pumpDrawer(tester, bridge, histories, currentChatId: 'A-5');
      expect(find.text('A-6'), findsNothing);
      expect(find.text('A-5'), findsOneWidget);
      expect(find.text('展开更多 2'), findsOneWidget);
    },
  );

  testWidgets('workspace grouping uses the same independent previews', (
    tester,
  ) async {
    await _pumpDrawer(tester, _DrawerBridge(), <core.ChatHistoryListItem>[
      ..._histories('A', 6),
      ..._histories('B', 6),
    ]);
    final button = find.byKey(
      const ValueKey<String>('history-limit:workspace:A'),
    );
    expect(find.text('展开更多 2'), findsNWidgets(2));
    await tester.tap(button);
    await _pumpSidebar(tester);
    expect(find.text('A-5'), findsOneWidget);
    expect(find.text('B-4'), findsNothing);
    await tester.tap(button);
    await _pumpSidebar(tester);
    expect(find.text('A-5'), findsNothing);
    expect(find.text('展开更多 2'), findsNWidgets(2));
  });

  testWidgets(
    'workspace controls are native and folding performs no backend mutations',
    (tester) async {
      final bridge = _DrawerBridge();
      await _pumpDrawer(tester, bridge, _histories('A', 6));
      expect(find.text('A'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('workspace-create-group')),
        findsNothing,
      );
      expect(find.byKey(const ValueKey('workspace-bind-folder')), findsNothing);
      expect(find.text('新建对话'), findsOneWidget);
      await tester.tap(find.text('A'));
      await _pumpSidebar(tester);
      expect(find.text('A-0'), findsNothing);
      expect(
        bridge.calls.where(
          (call) =>
              call.methodName == 'updateChatOrderAndGroup' ||
              call.methodName == 'deleteChatHistory' ||
              call.methodName == 'updateChatPinned',
        ),
        isEmpty,
      );
      await tester.tap(find.text('A'));
      await _pumpSidebar(tester);
    },
  );

  testWidgets(
    'only chats without a binding share the unbound workspace header',
    (tester) async {
      final histories = [
        for (final group in [
          'pending-a',
          'pending-b',
          'unbound-a',
          'unbound-b',
        ])
          core.ChatHistoryListItem.fromJson({
            ..._history(group, 0).toJson(),
            'workspaceId': switch (group) {
              'unbound-a' || 'unbound-b' => null,
              _ => group,
            },
            'workspaceName': null,
          }),
      ];
      final bridge = _DrawerBridge();
      await _pumpDrawer(tester, bridge, histories);
      expect(find.text('未关联项目'), findsOneWidget);
      expect(find.text('项目记录缺失'), findsNWidgets(2));
      expect(_visibleIds(tester), [
        'unbound-a-0',
        'unbound-b-0',
        'pending-a-0',
        'pending-b-0',
      ]);

      final hydrated = [
        for (final history in histories)
          core.ChatHistoryListItem.fromJson({
            ...history.toJson(),
            'workspaceName': switch (history.workspaceId) {
              'pending-a' => 'Project A',
              'pending-b' => 'Project B',
              _ => null,
            },
          }),
      ];
      await _pumpDrawer(tester, bridge, hydrated);
      expect(find.text('未关联项目'), findsOneWidget);
      expect(find.text('项目记录缺失'), findsNothing);
      expect(find.text('Project A'), findsOneWidget);
      expect(find.text('Project B'), findsOneWidget);
      expect(_visibleIds(tester), [
        'unbound-a-0',
        'unbound-b-0',
        'pending-a-0',
        'pending-b-0',
      ]);
    },
  );

  for (final pointerKind in [
    PointerDeviceKind.touch,
    PointerDeviceKind.mouse,
  ]) {
    testWidgets(
      'identical in-row swipes delete valid and missing workspaces with $pointerKind',
      (tester) async {
        final bridge = _DrawerBridge();
        final histories = [
          _history('valid', 0),
          for (final id in ['missing-a', 'missing-b'])
            core.ChatHistoryListItem.fromJson({
              ..._history(id, 0).toJson(),
              'workspaceName': null,
            }),
        ];
        await _pumpDrawer(
          tester,
          bridge,
          histories,
          currentChatId: histories.first.id,
        );
        final l10n = AppLocalizations.of(
          tester.element(find.byType(DrawerContent)),
        )!;
        for (final history in histories) {
          final swipe = find.byKey(
            ValueKey<String>('conversation-${history.id}'),
          );
          final bounds = tester.getRect(swipe);
          final gesture = await tester.startGesture(
            bounds.center,
            kind: pointerKind,
          );
          for (var step = 1; step <= 10; step++) {
            await gesture.moveTo(
              bounds.center - Offset(bounds.width * step / 20, 0),
            );
            await tester.pump(const Duration(milliseconds: 16));
          }
          await gesture.up();
          await _pumpSidebar(tester);
          expect(
            find.text(l10n.deleteConversationTitle),
            findsOneWidget,
            reason: history.id,
          );
          final previous = bridge.calls
              .where((call) => call.methodName == 'deleteChatHistory')
              .length;
          await tester.tap(find.widgetWithText(TextButton, l10n.cancel));
          await _pumpSidebar(tester);
          expect(
            bridge.calls
                .where((call) => call.methodName == 'deleteChatHistory')
                .length,
            previous,
          );
          final row = tester.widget<ConversationDrawerItem>(
            find.byKey(ValueKey('workspace-chat:${history.id}')),
          );
          row.onSwipeDelete();
          await _pumpSidebar(tester);
          await tester.tap(find.widgetWithText(TextButton, l10n.delete));
          await _pumpSidebar(tester);
          final calls = bridge.calls
              .where((call) => call.methodName == 'deleteChatHistory')
              .toList();
          expect(calls, hasLength(previous + 1));
          expect((calls.last.args as Map)['chatId'], history.id);
          expect(tester.takeException(), isNull);
        }
      },
    );
  }

  testWidgets(
    'a missing workspace record does not block direct menu deletion',
    (tester) async {
      final bridge = _DrawerBridge();
      final history = core.ChatHistoryListItem.fromJson({
        ..._history('missing', 0).toJson(),
        'workspaceName': null,
      });
      await _pumpDrawer(tester, bridge, [history], currentChatId: history.id);
      expect(find.text('项目记录缺失'), findsOneWidget);
      final l10n = AppLocalizations.of(
        tester.element(find.byType(DrawerContent)),
      )!;
      await tester.tap(
        find.descendant(
          of: find.byType(ConversationDrawerItem),
          matching: find.byTooltip('更多操作'),
        ),
      );
      await _pumpSidebar(tester);
      await tester.tap(find.text('删除'));
      await _pumpSidebar(tester);
      expect(find.text(l10n.deleteConversationTitle), findsNothing);
      final calls = bridge.calls
          .where((call) => call.methodName == 'deleteChatHistory')
          .toList();
      expect(calls, hasLength(1));
      expect((calls.single.args as Map)['chatId'], history.id);
      expect(
        bridge.calls.where((call) => call.methodName == 'switchChat'),
        isEmpty,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('long-press delete does not ask for a second confirmation', (
    tester,
  ) async {
    final bridge = _DrawerBridge();
    final history = _history('valid', 0);
    await _pumpDrawer(tester, bridge, [history]);
    final l10n = AppLocalizations.of(
      tester.element(find.byType(DrawerContent)),
    )!;
    await tester.longPress(find.text(history.title));
    await _pumpSidebar(tester);
    await tester.tap(find.text(l10n.delete));
    await _pumpSidebar(tester);
    expect(find.text(l10n.deleteConversationTitle), findsNothing);
    final calls = bridge.calls
        .where((call) => call.methodName == 'deleteChatHistory')
        .toList();
    expect(calls, hasLength(1));
    expect((calls.single.args as Map)['chatId'], history.id);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'swipe confirmation and direct deletion preserve Core lock refusal',
    (tester) async {
      final bridge = _DrawerBridge(deleteAllowed: false);
      final history = core.ChatHistoryListItem.fromJson({
        ..._history('locked', 0).toJson(),
        'locked': true,
      });
      await _pumpDrawer(tester, bridge, [history]);
      final l10n = AppLocalizations.of(
        tester.element(find.byType(DrawerContent)),
      )!;
      final row = tester.widget<ConversationDrawerItem>(
        find.byType(ConversationDrawerItem),
      );
      row.onSwipeDelete();
      await _pumpSidebar(tester);
      expect(find.text(l10n.deleteConversationTitle), findsOneWidget);
      expect(
        bridge.calls.where((call) => call.methodName == 'deleteChatHistory'),
        isEmpty,
      );
      await tester.tap(find.widgetWithText(TextButton, l10n.delete));
      await _pumpSidebar(tester);
      expect(find.text(l10n.chatLockedCannotDelete), findsOneWidget);
      row.onDelete();
      await _pumpSidebar(tester);
      expect(find.text(l10n.deleteConversationTitle), findsNothing);
      expect(find.text(l10n.chatLockedCannotDelete), findsOneWidget);
      expect(
        bridge.calls.where((call) => call.methodName == 'deleteChatHistory'),
        hasLength(2),
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'a missing workspace record can be detached through the explicit chat',
    (tester) async {
      final bridge = _DrawerBridge();
      final history = core.ChatHistoryListItem.fromJson({
        ..._history('missing', 0).toJson(),
        'workspaceName': null,
      });
      await _pumpDrawer(tester, bridge, [history]);
      final row = tester.widget<ConversationDrawerItem>(
        find.byType(ConversationDrawerItem),
      );
      final l10n = AppLocalizations.of(
        tester.element(find.byType(DrawerContent)),
      )!;
      row.onLongPress();
      await _pumpSidebar(tester);
      await tester.tap(find.text(l10n.workspaceUnbindTitle));
      await _pumpSidebar(tester);
      expect(find.text(l10n.workspaceUnbindConfirmation), findsOneWidget);
      await tester.tap(
        find.widgetWithText(FilledButton, l10n.workspaceUnbindTitle),
      );
      await _pumpSidebar(tester);
      final calls = bridge.calls
          .where((call) => call.methodName == 'unbindChatFromWorkspace')
          .toList();
      expect(calls, hasLength(1));
      expect((calls.single.args as Map)['chatId'], 'missing-0');
      expect(tester.takeException(), isNull);
    },
  );

  for (final desktop in [false, true]) {
    for (final missing in [false, true]) {
      testWidgets(
        'workspace deletion confirms and clears pins / desktop:$desktop / missing:$missing',
        (tester) async {
          final bridge = _DrawerBridge();
          const directory = SidebarDirectory.workspace('A');
          bridge.directoryPreferences[directory.preferenceKey] = true;
          final histories = [
            for (var index = 0; index < 2; index++)
              core.ChatHistoryListItem.fromJson({
                ..._history('A', index).toJson(),
                if (missing) 'workspaceName': null,
              }),
          ];
          await _pumpDrawer(
            tester,
            bridge,
            histories,
            conversationsOnly: desktop,
          showRecents: true,
          );
          final header = find.byKey(
            const ValueKey('workspace-header:workspace:A'),
          );
          final l10n = AppLocalizations.of(
            tester.element(find.byType(DrawerContent)),
          )!;
          Future<void> openDelete() async {
            await tester.tap(
              find.descendant(of: header, matching: find.byTooltip('项目操作')),
            );
            await _pumpSidebar(tester);
            await tester.tap(find.text('删除工作区'));
            await _pumpSidebar(tester);
          }

          await openDelete();
          expect(
            find.textContaining(missing ? '会话和文件会保留' : '内部共享工作区和非共享工作区'),
            findsOneWidget,
          );
          expect(
            bridge.calls.where((call) => call.methodName == 'deleteWorkspace'),
            isEmpty,
          );
          await tester.tap(find.widgetWithText(TextButton, l10n.cancel));
          await _pumpSidebar(tester);
          expect(
            bridge.calls.where((call) => call.methodName == 'deleteWorkspace'),
            isEmpty,
          );
          expect(bridge.directoryPreferences[directory.preferenceKey], isTrue);
          await openDelete();
          await tester.tap(find.widgetWithText(TextButton, l10n.delete));
          await _pumpSidebar(tester);
          final calls = bridge.calls.where(
            (call) => call.methodName == 'deleteWorkspace',
          );
          expect(calls, hasLength(1));
          expect((calls.single.args as Map)['workspaceId'], 'A');
          expect(
            bridge.calls.where(
              (call) => call.methodName == 'deleteChatHistory',
            ),
            isEmpty,
          );
          expect(
            bridge.directoryPreferences.containsKey(directory.preferenceKey),
            isFalse,
          );
          if (missing) {
            await _pumpDrawer(tester, bridge, [
              for (final history in histories)
                core.ChatHistoryListItem.fromJson({
                  ...history.toJson(),
                  'workspaceId': null,
                }),
            ], conversationsOnly: desktop);
            expect(header, findsNothing);
            expect(find.text('项目记录缺失'), findsNothing);
            expect(find.text('未关联项目'), findsOneWidget);
            expect(_workspaceIds(tester), ['A-0', 'A-1']);
          }
          expect(tester.takeException(), isNull);
        },
      );
    }
  }

  testWidgets(
    'workspace cleanup errors keep the workspace available for retry',
    (tester) async {
      final bridge = _DrawerBridge(workspaceDeleteAllowed: false);
      await _pumpDrawer(tester, bridge, [_history('A', 0)]);
      final header = find.byKey(const ValueKey('workspace-header:workspace:A'));
      await tester.tap(
        find.descendant(of: header, matching: find.byTooltip('项目操作')),
      );
      await _pumpSidebar(tester);
      await tester.tap(find.text('删除工作区'));
      await _pumpSidebar(tester);
      final l10n = AppLocalizations.of(
        tester.element(find.byType(DrawerContent)),
      )!;
      await tester.tap(find.widgetWithText(TextButton, l10n.delete));
      await _pumpSidebar(tester);
      expect(header, findsOneWidget);
      expect(find.textContaining('Workspace cleanup failed'), findsWidgets);
      expect(
        bridge.calls.where((call) => call.methodName == 'removePreference'),
        isEmpty,
      );
      expect(tester.takeException(), isNull);
      AppToastController.instance.reset();
      await _pumpSidebar(tester);
    },
  );

  testWidgets('unbound conversations have no workspace deletion action', (
    tester,
  ) async {
    final bridge = _DrawerBridge();
    final chat = _history('unbound', 0, unbound: true);
    await _pumpDrawer(tester, bridge, [chat]);
    await tester.tap(
      find.descendant(
        of: find.byKey(const ValueKey('workspace-header:workspace:unbound')),
        matching: find.byTooltip('项目操作'),
      ),
    );
    await _pumpSidebar(tester);
    expect(find.text('删除工作区'), findsNothing);
  });

  testWidgets('create menu starts the first group and a new workspace', (
    tester,
  ) async {
    final bridge = _DrawerBridge();
    await _pumpDrawer(tester, bridge, _histories('A', 1), currentChatId: 'A-0');
    final menu = find.byKey(const ValueKey('workspace-create-menu'));
    await tester.tap(menu);
    await _pumpSidebar(tester);
    await tester.tap(find.text('新建分组'));
    await _pumpSidebar(tester);
    await tester.enterText(find.byType(TextFormField), 'Research');
    await tester.tap(find.widgetWithText(FilledButton, '确认'));
    await _pumpSidebar(tester);
    final create = bridge.calls.singleWhere((c) => c.methodName == 'createNewChat');
    expect((create.args as Map)['workspaceId'], isNull);
    final group = bridge.calls.singleWhere((c) => c.methodName == 'updateChatGroups');
    expect((group.args as Map)['groupName'], 'Research');
    await tester.tap(menu);
    await _pumpSidebar(tester);
    await tester.tap(find.text('创建工作区'));
    await _pumpSidebar(tester);
    await tester.enterText(find.byType(TextField), 'Project');
    await tester.tap(find.widgetWithText(FilledButton, '创建'));
    await _pumpSidebar(tester);
    final bind = bridge.calls.singleWhere((c) => c.methodName == 'createAndBindWorkspace');
    expect(bind.args, {'chatId': 'created-chat-1', 'name': 'Project'});
  });

  testWidgets('workspace settings shows folders without changing chats', (tester) async {
    final bridge = _DrawerBridge();
    bridge.foldersByWorkspace['B'] = const [
      core.WorkspaceFolder(name: 'Docs', path: '/operitapp/workspaces/B'),
      core.WorkspaceFolder(name: 'Code', path: '/operitapp/data/data/local_workspaces/B'),
      core.WorkspaceFolder(name: 'Assets', path: '/virtual/local/folders/assets'),
    ];
    await _pumpDrawer(tester, bridge, [
      _history('A', 0),
      _history('B', 0),
    ], currentChatId: 'A-0');
    final sessions = WorkspaceShell.sessions;
    final original = sessions.select(workspacePath: '/A', chatId: 'A-0');
    await tester.tap(find.descendant(
      of: find.byKey(const ValueKey('workspace-header:workspace:B')),
      matching: find.byTooltip('项目操作'),
    ));
    await _pumpSidebar(tester);
    await tester.tap(find.text('设置工作区'));
    await _pumpSidebar(tester);
    expect(find.byType(WorkspaceSettingsDialog), findsOneWidget);
    for (final folder in bridge.foldersByWorkspace['B']!) {
      expect(find.text(folder.name), findsOneWidget);
      expect(find.text(folder.path), findsOneWidget);
    }
    for (final scope in ['共享', '非共享', '外部挂载']) {
      expect(find.text(scope), findsOneWidget);
    }
    final picker = OperitFolderAccessPlatform.instance;
    addTearDown(() => OperitFolderAccessPlatform.instance = picker);
    OperitFolderAccessPlatform.instance = _WorkspaceFolderPicker();
    await tester.tap(find.byTooltip('添加文件夹'));
    await _pumpSidebar(tester);
    expect(find.text('Photos'), findsOneWidget);
    final mount = bridge.calls.singleWhere((c) => c.methodName == 'mountWorkspaceFolder');
    expect((mount.args as Map)['workspaceId'], 'B');
    expect((mount.args as Map)['source'], FolderMountSource.native('/Photos').encode());
    expect(find.byTooltip('解除挂载'), findsNWidgets(4));
    await tester.tap(find.byTooltip('解除挂载').last);
    await _pumpSidebar(tester);
    expect(find.byType(AlertDialog), findsOneWidget);
    await tester.tap(find.widgetWithText(FilledButton, '解除挂载'));
    await _pumpSidebar(tester);
    final detach = bridge.calls.singleWhere((c) => c.methodName == 'unmountWorkspaceFolder');
    expect(detach.args, {
      'workspaceId': 'B',
      'folderName': 'Photos',
      'folderPath': '/virtual/local/folders/photos',
    });
    expect(find.text('Photos'), findsNothing);
    await tester.tap(find.byTooltip('关闭'));
    await _pumpSidebar(tester);
    expect(find.byType(WorkspaceSettingsDialog), findsNothing);
    expect(bridge.calls.map((call) => call.methodName), isNot(contains('switchChat')));
    expect(bridge.calls.map((call) => call.methodName), isNot(contains('createNewChat')));
    expect(sessions.current, same(original));
    expect(original.isOpen, isFalse);
    sessions.select(workspacePath: null, chatId: null);
  });

  testWidgets('top project and group creation keep explicit ownership', (
    tester,
  ) async {
    final bridge = _DrawerBridge();
    await _pumpDrawer(tester, bridge, [
      _history('A', 0, groupName: 'Old group'),
      _history('local', 0, unbound: true, groupName: 'Research'),
    ]);
    await tester.tap(find.byKey(const ValueKey('workspace-create-chat')));
    await _pumpSidebar(tester);
    var createCalls = bridge.calls.where(
      (call) => call.methodName == 'createNewChat',
    );
    expect((createCalls.single.args as Map)['workspaceId'], isNull);
    expect((createCalls.single.args as Map)['sourceChatId'], isNull);

    await tester.tap(
      find.descendant(
        of: find.byKey(const ValueKey('workspace-header:workspace:A')),
        matching: find.byTooltip('项目操作'),
      ),
    );
    await _pumpSidebar(tester);
    await tester.tap(find.text('新建对话').last);
    await _pumpSidebar(tester);
    createCalls = bridge.calls.where(
      (call) => call.methodName == 'createNewChat',
    );
    expect(createCalls, hasLength(2));
    expect((createCalls.last.args as Map)['workspaceId'], 'A');
    expect(
      bridge.calls.where((call) => call.methodName == 'updateChatGroups'),
      isEmpty,
    );

    await tester.tap(
      find.descendant(
        of: _unboundGroup('Research'),
        matching: find.byTooltip('分组操作'),
      ),
    );
    await _pumpSidebar(tester);
    await tester.tap(find.text('新建对话').last);
    await _pumpSidebar(tester);
    createCalls = bridge.calls.where(
      (call) => call.methodName == 'createNewChat',
    );
    expect(createCalls, hasLength(3));
    expect((createCalls.last.args as Map)['workspaceId'], isNull);
    expect((createCalls.last.args as Map)['sourceChatId'], isNull);
    final groupCall = bridge.calls.singleWhere(
      (call) => call.methodName == 'updateChatGroups',
    );
    expect((groupCall.args as Map)['groupName'], 'Research');
  });

  testWidgets('dragging workspace and group headings persists their own order', (
    tester,
  ) async {
    final bridge = _DrawerBridge();
    const project = SidebarDirectory.workspace('A');
    const research = SidebarDirectory.group(workspaceId: null, groupName: 'Research');
    const design = SidebarDirectory.group(workspaceId: null, groupName: 'Design');
    for (final directory in [project, research, design]) {
      bridge.directoryPreferences[directory.preferenceKey] = true;
    }
    final histories = [
      _history('A', 0), _history('B', 0), _history('C', 0),
      _history('local', 0, groupName: 'Research', unbound: true),
      _history('local', 1, groupName: 'Design', unbound: true),
    ];
    await _pumpDrawer(tester, bridge, histories);

    /// Drags from the header grip and checks the exact operation shown before release.
    Future<void> drag(SidebarDirectory source, Offset point, PointerDeviceKind kind,
        ChatHistoryPlacement placement) async {
      final grip = find.byKey(ValueKey(source));
      final gesture = await tester.startGesture(tester.getCenter(grip), kind: kind);
      await gesture.moveBy(const Offset(0, 25));
      await tester.pump();
      await gesture.moveTo(point);
      await tester.pump();
      final marker = tester.widget<ConversationDropMarker>(find.byType(ConversationDropMarker));
      expect(marker.placement, placement);
      await gesture.up();
      await _pumpSidebar(tester);
      expect(find.byType(ConversationDropMarker), findsNothing);
    }

    await drag(project,
      tester.getCenter(find.byKey(const ValueKey('workspace-header:workspace:C'))),
      PointerDeviceKind.mouse, ChatHistoryPlacement.swap);
    expect(_workspaceIds(tester), ['C-0', 'local-0', 'local-1', 'B-0', 'A-0']);
    expect(bridge.directoryPreferences[const SidebarDirectory.workspace('C').preferenceKey], isTrue);
    await drag(research, tester.getBottomLeft(_unboundGroup('Design')) + const Offset(50, -2),
      PointerDeviceKind.touch, ChatHistoryPlacement.after);
    const expected = ['C-0', 'local-1', 'local-0', 'B-0', 'A-0'];
    expect(_workspaceIds(tester), expected);
    await tester.pumpWidget(const SizedBox.shrink());
    await _pumpDrawer(tester, bridge, histories, conversationsOnly: true,
      viewportSize: const Size(360, 1200));
    expect(_workspaceIds(tester), expected);
    expect(bridge.calls.where((call) => call.methodName == 'updateChatOrder' ||
        call.methodName == 'updateChatGroups' || call.methodName == 'swapChatPositions'), isEmpty);
  });

  testWidgets('directory pinning reorders only directories', (tester) async {
    final bridge = _DrawerBridge();
    await _pumpDrawer(tester, bridge, [
      ..._histories('A', 1),
      _history('B', 0),
      _history('local', 0, unbound: true, groupName: 'Research'),
    ]);
    await tester.tap(
      find.descendant(
        of: find.byKey(const ValueKey('workspace-header:workspace:B')),
        matching: find.byTooltip('项目操作'),
      ),
    );
    await _pumpSidebar(tester);
    await tester.tap(find.text('置顶').last);
    await _pumpSidebar(tester);
    expect(
      tester
          .getTopLeft(
            find.byKey(const ValueKey('workspace-header:workspace:B')),
          )
          .dy,
      lessThan(
        tester
            .getTopLeft(
              find.byKey(const ValueKey('workspace-header:workspace:A')),
            )
            .dy,
      ),
    );
    expect(
      bridge.directoryPreferences[(const SidebarDirectory.workspace(
        'B',
      )).preferenceKey],
      isTrue,
    );
    await tester.tap(
      find.descendant(
        of: _unboundGroup('Research'),
        matching: find.byTooltip('分组操作'),
      ),
    );
    await _pumpSidebar(tester);
    await tester.tap(find.text('置顶').last);
    await _pumpSidebar(tester);
    expect(
      bridge.directoryPreferences[(const SidebarDirectory.group(
        workspaceId: null,
        groupName: 'Research',
      )).preferenceKey],
      isTrue,
    );
    expect(
      bridge.calls.where((call) => call.methodName == 'updateChatPinned'),
      isEmpty,
    );
  });

  testWidgets(
    'renaming and dissolving a group use all members and keep chats',
    (tester) async {
      final bridge = _DrawerBridge();
      const originalDirectory = SidebarDirectory.group(
        workspaceId: null,
        groupName: 'Research',
      );
      const renamedDirectory = SidebarDirectory.group(
        workspaceId: null,
        groupName: 'Team',
      );
      bridge.directoryPreferences[originalDirectory.preferenceKey] = true;
      final histories = [
        for (var index = 0; index < 6; index++)
          _history('local', index, unbound: true, groupName: 'Research'),
      ];
      await _pumpDrawer(tester, bridge, histories);
      final menu = find.descendant(
        of: _unboundGroup('Research'),
        matching: find.byTooltip('分组操作'),
      );
      await tester.tap(menu);
      await _pumpSidebar(tester);
      await tester.tap(find.text('重命名'));
      await _pumpSidebar(tester);
      await tester.enterText(find.byType(TextFormField), 'Team');
      await tester.tap(find.text('确认'));
      await _pumpSidebar(tester);
      var groupCalls = bridge.calls
          .where((call) => call.methodName == 'updateChatGroups')
          .toList();
      expect((groupCalls.single.args as Map)['chatIds'], hasLength(6));
      expect((groupCalls.single.args as Map)['groupName'], 'Team');
      expect(
        bridge.directoryPreferences.containsKey(
          originalDirectory.preferenceKey,
        ),
        isFalse,
      );
      expect(
        bridge.directoryPreferences[renamedDirectory.preferenceKey],
        isTrue,
      );
      final renamed = histories
          .map(
            (history) => core.ChatHistoryListItem.fromJson({
              ...history.toJson(),
              'group': 'Team',
            }),
          )
          .toList();
      await _pumpDrawer(tester, bridge, renamed);

      await tester.tap(
        find.descendant(
          of: _unboundGroup('Team'),
          matching: find.byTooltip('分组操作'),
        ),
      );
      await _pumpSidebar(tester);
      await tester.tap(find.text('解散分组'));
      await _pumpSidebar(tester);
      groupCalls = bridge.calls
          .where((call) => call.methodName == 'updateChatGroups')
          .toList();
      expect(groupCalls, hasLength(2));
      expect((groupCalls.last.args as Map)['chatIds'], hasLength(6));
      expect((groupCalls.last.args as Map)['groupName'], isNull);
      expect(
        bridge.directoryPreferences.containsKey(renamedDirectory.preferenceKey),
        isFalse,
      );
      expect(
        bridge.calls.where((call) => call.methodName == 'deleteChatHistory'),
        isEmpty,
      );
    },
  );

  testWidgets(
    'binding action targets the clicked conversation with both internal areas',
    (tester) async {
      final bridge = _DrawerBridge();
      await _pumpDrawer(
        tester,
        bridge,
        _histories('A', 2),
        currentChatId: 'A-0',
      );
      await tester.tap(
        find.descendant(
          of: find.byKey(const ValueKey('workspace-chat:A-1')),
          matching: find.byTooltip('更多操作'),
        ),
      );
      await _pumpSidebar(tester);
      await tester.tap(find.text('项目绑定'));
      await _pumpSidebar(tester);
      await tester.tap(find.text('新建空白项目'));
      await _pumpSidebar(tester);
      await tester.enterText(find.byType(TextField), 'Bound project');
      await tester.tap(
        find.widgetWithText(
          FilledButton,
          AppLocalizations.of(tester.element(find.byType(TextField)))!.create,
        ),
      );
      await _pumpSidebar(tester);
      final binding = bridge.calls.singleWhere(
        (call) => call.methodName == 'createAndBindWorkspace',
      );
      expect((binding.args as Map)['chatId'], 'A-1');
      expect((binding.args as Map).containsKey('shared'), isFalse);
      expect(find.byType(SwitchListTile), findsNothing);
    },
  );

  testWidgets('renamed workspace metadata keeps preview keyed by identity', (
    tester,
  ) async {
    final bridge = _DrawerBridge();
    await _pumpDrawer(tester, bridge, _histories('A', 6));
    await tester.tap(_limitButton('A'));
    await _pumpSidebar(tester);
    final renamed = _histories('A', 6)
        .map(
          (history) => core.ChatHistoryListItem.fromJson({
            ...history.toJson(),
            'workspaceName': 'Renamed workspace',
          }),
        )
        .toList();
    await _pumpDrawer(tester, bridge, renamed);
    expect(find.text('Renamed workspace'), findsOneWidget);
    expect(find.text('A-5'), findsOneWidget);
    await tester.tap(_limitButton('A'));
    await _pumpSidebar(tester);
    expect(find.text('A-5'), findsNothing);
  });
}

/// Mounts a tall drawer so all preview rows are materialized in the test viewport.
Future<void> _pumpDrawer(
  WidgetTester tester,
  _DrawerBridge bridge,
  List<core.ChatHistoryListItem> histories, {
  String? currentChatId,
  bool conversationsOnly = false,
  bool showRecents = false,
  Set<String> streamingIds = const <String>{},
  Map<String, DrawerAttention> attention = const {},
  Size? viewportSize,
}) async {
  bridge.updateHistories(histories);
  tester.view.physicalSize =
      viewportSize ??
      (conversationsOnly ? const Size(280, 800) : const Size(500, 2400));
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    OperitTheme(
      initialThemePreferenceSnapshot:
          UserPreferencesManager.defaultThemePreferenceSnapshot,
      initialThemeIsReady: false,
      unconfiguredChildEnabled: true,
      hostInteractionHostsEnabled: false,
      child: Scaffold(
        body: DrawerContent(
          conversationsOnly: conversationsOnly,
          navigationEntries: const [],
          pluginEntries: const [],
          selectedRouteId: ScreenRouteRegistry.routeIdOf(
            ScreenRouteRegistry.aiChat,
          ),
          appearance: const NavigationDrawerAppearance(
            containerColor: Colors.white,
            titleColor: Colors.black,
            statusAvailableColor: Colors.blue,
            itemColor: Colors.black87,
            buttonContainerColor: Colors.white70,
            selectedContainerColor: Colors.blue,
            selectedContentColor: Colors.white,
            dividerColor: Colors.black12,
            transparentSurfaceEnabled: false,
          ),
          histories: histories,
          activeStreamingChatIds: streamingIds,
          attention: attention,

          currentChatId: currentChatId,
          errorMessage: null,
          loading: false,
          bridge: bridge,
          onNavigationEntrySelected: (_) {},
          onConversationActivated: () {},
        ),
      ),
    ),
  );
  await _pumpSidebar(tester);
  // Isolate project interactions from duplicate shortcuts in mobile drawer tests.
  if (!conversationsOnly && !showRecents && _recentIds(tester).isNotEmpty) {
    await tester.tap(find.byKey(const ValueKey('recent-history-header')));
    await _pumpSidebar(tester);
  }
}

/// Pumps finite sidebar transitions without waiting for streaming animations to stop.
Future<void> _pumpSidebar(WidgetTester tester) async {
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 300));
}

/// Finds one named group in the unbound conversation section.
Finder _unboundGroup(String name) =>
    find.byKey(ValueKey('workspace-group:workspace:unbound::group:$name'));

/// Finds the inline preview control for a named workspace.
Finder _limitButton(String group) =>
    find.byKey(ValueKey<String>('history-limit:workspace:$group'));

/// Reads rendered conversation IDs in their original sidebar order.
List<String> _visibleIds(WidgetTester tester) => tester
    .widgetList<ConversationDrawerItem>(find.byType(ConversationDrawerItem))
    .map((item) => item.history.id)
    .toList();

/// Reads project/group rows separately from the recent conversation shortcuts.
List<String> _workspaceIds(WidgetTester tester) => tester
    .widgetList<ConversationDrawerItem>(find.byType(ConversationDrawerItem))
    .where((item) => item.key == ValueKey('workspace-chat:${item.history.id}'))
    .map((item) => item.history.id)
    .toList();

List<String> _recentIds(WidgetTester tester) => tester
    .widgetList<ConversationDrawerItem>(find.byType(ConversationDrawerItem))
    .where((item) => item.key == ValueKey('recent-chat:${item.history.id}'))
    .map((item) => item.history.id)
    .toList();

/// Creates ordered conversations for one named group.
List<core.ChatHistoryListItem> _histories(String group, int count) =>
    <core.ChatHistoryListItem>[
      for (var index = 0; index < count; index++) _history(group, index),
    ];

/// Creates a history row with explicit grouping and state flags.
core.ChatHistoryListItem _history(
  String group,
  int index, {
  bool pinned = false,
  String? parentChatId,
  String? groupName,
  bool unbound = false,
  String updatedAt = '2026-10-06T00:00:00Z',
}) => core.ChatHistoryListItem(
  parentChatId: parentChatId,
  group: groupName,
  id: '$group-$index',
  title: '$group-$index',
  updatedAt: updatedAt,

  displayOrder: index,
  messageCount: 0,
  workspaceId: unbound ? null : group,
  workspaceName: unbound ? null : group,

  locked: false,
  pinned: pinned,
);

class _WorkspaceFolderPicker extends OperitFolderAccessPlatform {
  /// Supplies a platform directory without opening the operating system picker.
  @override
  Future<String?> pickDirectory({String? initialDirectory}) async => '/Photos';

  /// Only single folder selection is expected here.
  @override
  Future<List<String>> pickDirectories({String? initialDirectory}) => throw UnimplementedError();
}

class _DrawerBridge extends OperitRuntimeBridge {
  _DrawerBridge({
    this.deleteAllowed = true,
    this.workspaceDeleteAllowed = true,
  });

  static const String _userFile = 'user_preferences.preferences.json';
  static const String _dockFile = 'sidebar_dock.preferences.json';

  final bool deleteAllowed;
  final bool workspaceDeleteAllowed;
  final List<CoreCallRequest> calls = <CoreCallRequest>[];
  final Map<String, Map<String, Object?>> _preferences =
      <String, Map<String, Object?>>{
        _userFile: <String, Object?>{},
        _dockFile: <String, Object?>{},
        'chat_replies.preferences.json': <String, Object?>{},
      };
  final Map<String, CoreWatchRequest> _preferenceRequests = {};
  final Map<String, StreamController<CoreEvent>> _preferenceControllers = {};
  List<core.Workspace> _workspaces = <core.Workspace>[];
  final foldersByWorkspace = <String, List<core.WorkspaceFolder>>{};
  int _createdChatCount = 0;

  Map<String, Object?> get directoryPreferences => _preferences[_dockFile]!;

  void updateHistories(List<core.ChatHistoryListItem> histories) {
    final workspaces = <String, core.Workspace>{};
    for (final history in histories) {
      final id = history.workspaceId;
      final name = history.workspaceName;
      if (id == null || name == null) continue;
      workspaces[id] = core.Workspace(
        id: id,
        name: name,
        folders: foldersByWorkspace[id] ?? const <core.WorkspaceFolder>[],
        createdAt: 0,
        updatedAt: 0,
      );
    }
    _workspaces = workspaces.values.toList(growable: false);
  }

  Map<String, Object?> _preferencesFor(String fileName) {
    final values = _preferences[fileName];
    if (values == null) {
      throw StateError('Unexpected preference file: $fileName');
    }
    return values;
  }

  CoreEvent _event(CoreWatchRequest request, Object? value) => CoreEvent.raw(
    requestId: request.requestId,
    target: request.target,
    propertyName: request.propertyName,
    kind: 'Snapshot',
    valueBytes: encodeCoreLink(value),
    decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
  );

  void _emitPreferences(String fileName) {
    final request = _preferenceRequests[fileName];
    if (request == null) return;
    _preferenceControllers[fileName]?.add(
      _event(request, _preferencesFor(fileName)),
    );
  }

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request);
    final args = request.args as Map;
    switch (request.methodName) {
      case 'getPreferences':
        final values = _preferencesFor(args['fileName'] as String);
        return encodeCoreLink({
          'Ok': <String, Object?>{
            for (final key in (args['keys'] as List).cast<String>())
              if (values.containsKey(key)) key: values[key],
          },
        });
      case 'getPreference':
        return encodeCoreLink({
          'Ok': _preferencesFor(args['fileName'] as String)[args['key']],
        });
      case 'setPreference':
        final fileName = args['fileName'] as String;
        _preferencesFor(fileName)[args['key'] as String] = args['value'];
        _emitPreferences(fileName);
        return encodeCoreLink({'Ok': null});
      case 'setPreferences':
        final fileName = args['fileName'] as String;
        _preferencesFor(
          fileName,
        ).addAll((args['values'] as Map).cast<String, Object?>());
        _emitPreferences(fileName);
        return encodeCoreLink({'Ok': null});
      case 'removePreference':
        final fileName = args['fileName'] as String;
        _preferencesFor(fileName).remove(args['key']);
        _emitPreferences(fileName);
        return encodeCoreLink({'Ok': null});
      case 'removePreferences':
        final fileName = args['fileName'] as String;
        for (final key in (args['keys'] as List).cast<String>()) {
          _preferencesFor(fileName).remove(key);
        }
        _emitPreferences(fileName);
        return encodeCoreLink({'Ok': null});
      case 'mountWorkspaceFolder' || 'unmountWorkspaceFolder':
        final workspace = _workspaces.singleWhere((w) => w.id == args['workspaceId']);
        final folders = [...workspace.folders];
        if (request.methodName == 'mountWorkspaceFolder') {
          folders.add(const core.WorkspaceFolder(name: 'Photos', path: '/virtual/local/folders/photos'));
        } else {
          folders.removeWhere((folder) => folder.path == args['folderPath']);
        }
        return encodeCoreLink({'Ok': {...workspace.toJson(), 'folders': folders.map((f) => f.toJson()).toList()}});
      case 'listWorkspaces':
        return encodeCoreLink({
          'Ok': _workspaces.map((workspace) => workspace.toJson()).toList(),
        });
      case 'getToolPkgNavigationEntries' || 'getToolPkgUiRoutes':
        return encodeCoreLink({'Ok': <Object?>[]});
      case 'createNewChat':
        return encodeCoreLink({'Ok': 'created-chat-${_createdChatCount++}'});
      case 'createAndBindWorkspace':
        return encodeCoreLink({'Ok': 'created-workspace'});
      case 'updateChatOrderAndGroup' ||
          'updateChatOrder' ||
          'swapChatPositions' ||
          'updateChatGroups' ||
          'updateChatPinned' ||
          'updateChatLocked' ||
          'updateChatTitle' ||
          'switchChat' ||
          'moveChatToWorkspace' ||
          'bindChatToWorkspace' ||
          'unbindChatFromWorkspace':
        return encodeCoreLink({'Ok': null});
      case 'deleteWorkspace':
        if (!workspaceDeleteAllowed) {
          throw StateError('Workspace cleanup failed');
        }
        return encodeCoreLink({'Ok': null});
      case 'deleteChatHistory':
        return encodeCoreLink({'Ok': deleteAllowed});
    }
    throw StateError('Unexpected Core call: ${request.methodName}');
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    if (request.propertyName == 'allWorkspacesFlow') {
      return Stream<CoreEvent>.value(
        _event(
          request,
          _workspaces.map((workspace) => workspace.toJson()).toList(),
        ),
      );
    }
    if (request.propertyName != 'preferencesFlow') {
      throw StateError('Unexpected Core watch: ${request.propertyName}');
    }
    final fileName = (request.args as Map)['fileName'] as String;
    _preferenceRequests[fileName] = request;
    final controller = _preferenceControllers.putIfAbsent(
      fileName,
      () => StreamController<CoreEvent>.broadcast(),
    );
    return (() async* {
      yield _event(request, _preferencesFor(fileName));
      yield* controller.stream;
    })();
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();
}
