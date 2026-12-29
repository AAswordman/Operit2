import 'dart:async';
import 'dart:convert';

import 'support/compose_session_fixture.dart';

import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatMessageLookupRequests.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';
import 'package:operit2/ui/common/OperitLogoMark.dart';
import 'package:operit2/core/application/PluginHotReload.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/host/AppToastController.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/contributions/ChatSidebarTabCatalog.dart';
import 'package:operit2/ui/common/contributions/ChatSidebarTabHost.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgUiLauncherScreen.dart';
import 'package:operit2/ui/features/chat/components/NewChatIntro.dart';
import 'package:operit2/ui/main/components/CollapsedDrawerContent.dart';
import 'package:operit2/ui/main/components/DrawerContent.dart';
import 'package:operit2/ui/main/components/DrawerConversationState.dart';
import 'package:operit2/ui/main/components/SidebarChatCreation.dart';
import 'package:operit2/ui/main/layout/TabletLayout.dart';
import 'package:operit2/ui/main/layout/NavigationSidebarState.dart';
import 'package:operit2/ui/main/components/NavigationDrawerAppearance.dart';
import 'package:operit2/ui/main/navigation/AppNavigationModels.dart';
import 'package:operit2/ui/main/screens/ScreenRouteRegistry.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:operit2/ui/window/DesktopWindowChrome.dart';
import 'package:operit2/ui/main/navigation/ToolPkgCatalogChangeBus.dart';
import 'package:operit2/data/preferences/AppLanguage.dart';

const _tabPreference = 'chat_sidebar_tab_v1';
const _preferenceFile = 'user_preferences.preferences.json';
const _workspaceKey = ValueKey('native-workspace-content');

/// Covers real sidebar registrations, embedded routes, and validated host activation.
void main() {
  setUp(() => UserPreferencesManager.appLanguage.value = AppLanguage.chinese);
  tearDown(() => UserPreferencesManager.appLanguage.value = AppLanguage.system);
  testWidgets('desktop retains sidebar session across chat themes', (
    tester,
  ) async {
    final bridge = _registry();
    bridge.preferences[_tabPreference] = chatSidebarTabIdentity(
      'owner.first',
      'history',
    );
    final expanded = ValueNotifier(true);
    final chats = [_chat('chat-a'), _chat('chat-b')];

    /// Changes the selected chat without changing the chat catalog.
    DrawerConversationState selected(String id) => DrawerConversationState(
      histories: chats,
      currentChatId: id,
      loading: false,
    );

    final conversations = ValueNotifier(selected('chat-a'));
    addTearDown(expanded.dispose);
    addTearDown(conversations.dispose);
    await tester.pumpWidget(_tabletSidebar(bridge, expanded, conversations));
    await tester.pumpAndSettle();
    final launcher = find.byType(ToolPkgUiLauncherScreen);
    final session = tester.state(launcher);
    final theme = OperitTheme.of(tester.element(find.byType(TabletLayout)));
    final original = theme.themePreferenceSnapshot;
    final frosted = ThemePreferenceSnapshot.fromJson({
      ...original.toJson(),
      'transparentSurfaceEnabled': true,
      'sidebarSurfaceStyle': 'frosted',
    });
    for (final snapshot in [frosted, original]) {
      conversations.value = selected(snapshot == frosted ? 'chat-b' : 'chat-a');
      theme.setInitialThemePreferenceSnapshot(snapshot);
      await tester.pumpWidget(_tabletSidebar(bridge, expanded, conversations));
      expect(session.mounted, isTrue);
      await tester.pumpAndSettle();
      expect(tester.state(launcher), same(session));
    }
  });

  testWidgets(
    'moss opens a native route without replacing the saved sidebar tab',
    (tester) async {
      final bridge = _registry()..entries.clear();
      const workspaceTab = UserPreferencesManager.CHAT_SIDEBAR_WORKSPACE_TAB;
      bridge.preferences[_tabPreference] = workspaceTab;
      final l10n = lookupAppLocalizations(const Locale('en'));
      final moss = ScreenRouteRegistry.mainSidebarEntries(l10n).singleWhere(
        (entry) => entry.entryId == ScreenRouteRegistry.mossEntryId,
      );
      final route = ScreenRouteRegistry.hostRouteSpecs(
        l10n,
      ).singleWhere((route) => route.routeId == moss.routeId);
      expect(route.runtime, RouteRuntime.native);
      final selected = <NavigationEntrySpec>[];
      var workspaceOpened = false;

      Widget drawer({required bool expanded, String? routeId}) => _nativeDrawer(
        bridge,
        expanded: expanded,
        currentChatId: null,
        onActivated: () => workspaceOpened = true,
        navigationEntries: [moss],
        onNavigationEntrySelected: selected.add,
        selectedRouteId: routeId,
      );

      await tester.pumpWidget(drawer(expanded: true));
      await tester.pumpAndSettle();
      await tester.tap(find.text('moss'));
      expect(selected, [moss]);
      expect(bridge.preferences[_tabPreference], workspaceTab);

      await tester.pumpWidget(drawer(expanded: true, routeId: moss.routeId));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('workspace-create-toolbar')).hitTestable(),
        findsNothing,
      );
      expect(
        find.byKey(const ValueKey('moss-sidebar-main-chat')).hitTestable(),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('moss-sidebar-browser')).hitTestable(),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('moss-sidebar-memory')).hitTestable(),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('moss-sidebar-results')).hitTestable(),
        findsOneWidget,
      );
      expect(find.byKey(const ValueKey('moss-sidebar-search')), findsOneWidget);
      expect(find.byKey(const ValueKey('moss-sidebar-agents')).hitTestable(), findsOneWidget);
      expect(find.byKey(const ValueKey('moss-sidebar-setup')), findsOneWidget);
      expect(find.byKey(const ValueKey('moss-sidebar-deployment')), findsOneWidget);
      expect(find.byKey(const ValueKey('moss-sidebar-extensions')), findsOneWidget);
      expect(find.byKey(const ValueKey('moss-sidebar-growth')), findsNothing);
      expect(
        find.byKey(const ValueKey('moss-sidebar-schedule')).hitTestable(),
        findsOneWidget,
      );
      await tester.tap(
        find.byKey(const ValueKey('chat-sidebar-workspace-tab')).hitTestable(),
      );
      expect(workspaceOpened, isTrue);

      await tester.pumpWidget(drawer(expanded: false, routeId: moss.routeId));
      await tester.pumpAndSettle();
      expect(find.byIcon(Icons.add_comment_outlined), findsNothing);
      expect(find.byKey(const ValueKey('moss-rail-results')).hitTestable(), findsOneWidget);
      expect(find.byKey(const ValueKey('moss-rail-agents')).hitTestable(), findsOneWidget);
      expect(
        find.byKey(const ValueKey('moss-rail-browser')).hitTestable(),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('moss-rail-memory')).hitTestable(),
        findsOneWidget,
      );
      expect(find.byKey(const ValueKey('moss-rail-extensions')), findsOneWidget);
      expect(
        find.byKey(const ValueKey('moss-rail-schedule')).hitTestable(),
        findsOneWidget,
      );

      await tester.pumpWidget(drawer(expanded: false));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('moss'));
      expect(selected, [moss, moss]);
    },
  );

  testWidgets('MOSS rail opens browser discovery beside the chat', (tester) async {
    final bridge = _registry()..entries.clear();
    final expanded = ValueNotifier(false);
    final route = ValueNotifier(ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.moss));
    final conversations = ValueNotifier(const DrawerConversationState(loading: false));
    addTearDown(expanded.dispose);
    addTearDown(route.dispose);
    addTearDown(conversations.dispose);
    await tester.pumpWidget(
      _tabletSidebar(bridge, expanded, conversations, selectedRoute: route),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('moss-rail-browser')));
    await tester.pumpAndSettle();
    expect(expanded.value, isTrue);
    expect(find.byType(Dialog), findsNothing);
    expect(find.text('Desktop content'), findsOneWidget);
    expect(find.byKey(const ValueKey('moss-sidebar-browser-refresh')), findsOneWidget);
    expect(
      bridge.calls.where((call) => call.methodName == 'deviceSpaceTopology'),
      hasLength(1),
    );
    await tester.tap(find.byKey(const ValueKey('moss-sidebar-browser')));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('moss-sidebar-browser-refresh')), findsNothing);
    expect(expanded.value, isTrue);
  });

  testWidgets(
    'desktop conversation panel animates beside a fixed navigation rail',
    (tester) async {
      final bridge = _registry();
      bridge.entries.removeWhere(
        (entry) =>
            entry.containerPackageName != 'owner.first' ||
            entry.surface != 'chat_sidebar_tabs',
      );
      bridge.preferences[_tabPreference] = chatSidebarTabIdentity(
        'owner.first',
        'history',
      );
      final expanded = ValueNotifier(false);
      final conversations = ValueNotifier(
        DrawerConversationState(
          histories: [_chat('chat-a')],
          currentChatId: 'chat-a',
          loading: false,
        ),
      );
      addTearDown(expanded.dispose);
      addTearDown(conversations.dispose);
      final launcher = find.byType(ToolPkgUiLauncherScreen);
      final collapsed = find.byType(CollapsedDrawerContent);
      final drawer = find.byType(DrawerContent);
      final content = find.text('Desktop content');
      await tester.pumpWidget(_tabletSidebar(bridge, expanded, conversations));
      await tester.pumpAndSettle();
      expect(collapsed, findsOneWidget);
      expect(drawer, findsNothing);
      expect(launcher, findsNothing);
      expect(tester.getTopLeft(content).dx, 56);
      expect(
        bridge.calls.where(
          (call) => call.methodName == 'openComposeDslSession',
        ),
        isEmpty,
      );

      expanded.value = true;
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 279));
      expect(collapsed, findsOneWidget);
      expect(drawer, findsNothing);
      expect(launcher, findsNothing);
      await tester.pump(const Duration(milliseconds: 1));
      expect(drawer, findsOneWidget);
      expect(tester.getTopLeft(content).dx, 336);
      await tester.pumpAndSettle();
      expect(collapsed, findsOneWidget);
      final firstSession = tester.state(launcher);

      expanded.value = false;
      await tester.pump();
      expect(collapsed, findsOneWidget);
      await tester.pump(const Duration(milliseconds: 159));
      expect(tester.getTopLeft(content).dx, 336);
      await tester.pump(const Duration(milliseconds: 1));
      await tester.pump(const Duration(milliseconds: 140));
      expect(tester.getTopLeft(content).dx, greaterThan(56));
      expect(tester.getTopLeft(content).dx, lessThan(336));
      await tester.pumpAndSettle();
      expect(tester.getTopLeft(content).dx, 56);
      expect(drawer, findsNothing);
      expect(launcher, findsNothing);
      expect(firstSession.mounted, isFalse);

      conversations.value = DrawerConversationState(
        histories: [_chat('chat-b')],
        currentChatId: 'chat-b',
        loading: false,
      );
      expanded.value = true;
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 280));
      await tester.pumpAndSettle();
      expect(tester.state(launcher), isNot(same(firstSession)));
      final latest = bridge.renderedStates.last['chatSidebar'] as Map;
      expect(latest['currentChatId'], 'chat-b');
      expect(((latest['chats'] as List).single as Map)['id'], 'chat-b');
      expect(
        bridge.calls
            .where((call) => call.methodName == 'openComposeDslSession')
            .length,
        2,
      );
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpAndSettle();
    },
  );

  testWidgets(
    'desktop navigation stays fixed across chat and settings',
    (tester) async {
      final bridge = _registry();
      final expanded = ValueNotifier(true);
      final selectedRoute = ValueNotifier(
        ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.aiChat),
      );
      final conversations = ValueNotifier(
        const DrawerConversationState(loading: false),
      );
      addTearDown(expanded.dispose);
      addTearDown(selectedRoute.dispose);
      addTearDown(conversations.dispose);
      await tester.pumpWidget(
        _tabletSidebar(
          bridge,
          expanded,
          conversations,
          selectedRoute: selectedRoute,
        ),
      );
      await tester.pumpAndSettle();
      final rail = find.byKey(const ValueKey('desktop-primary-navigation'));
      final originalRect = tester.getRect(rail);
      final themeToggle = find.byKey(const ValueKey('desktop-theme-toggle'));
      final themeToggleRect = tester.getRect(themeToggle);
      expect(themeToggle.hitTestable(), findsOneWidget);
      expect(themeToggleRect.size, const Size(40, 40));
      expect(themeToggleRect.center.dx, originalRect.center.dx);
      expect(
        themeToggleRect.center.dy,
        greaterThan(
          tester.getCenter(find.byIcon(Icons.inventory_2_outlined)).dy,
        ),
      );
      expect(
        themeToggleRect.center.dy,
        lessThan(tester.getCenter(find.byIcon(Icons.settings_outlined)).dy),
      );
      expect(find.byTooltip('切换黑夜模式'), findsOneWidget);
      expect(originalRect.width, 56);
      expect(find.byType(DrawerContent), findsOneWidget);
      expect(find.byType(BottomSidebarAction), findsNothing);
      expect(find.text('Operit'), findsOneWidget);
      expect(find.byType(SidebarInfoCard), findsOneWidget);

      await tester.tap(find.byIcon(Icons.settings_outlined));
      await tester.pumpAndSettle();
      expect(
        selectedRoute.value,
        ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.settings),
      );
      expect(find.byType(DrawerContent), findsNothing);
      expect(tester.getRect(rail), originalRect);
      expect(themeToggle.hitTestable(), findsOneWidget);
      expect(tester.getRect(themeToggle), themeToggleRect);
      expect(tester.getTopLeft(find.text('Desktop content')).dx, 57);

      expanded.value = false;
      await tester.pumpAndSettle();
      await tester.tap(find.byIcon(Icons.chat_bubble_outline));
      await tester.pumpAndSettle();
      expect(expanded.value, isTrue);
      expect(find.byType(DrawerContent), findsOneWidget);
      expect(tester.getRect(rail), originalRect);
      expect(themeToggle.hitTestable(), findsOneWidget);
      expect(tester.getRect(themeToggle), themeToggleRect);
      expect(tester.getTopLeft(find.text('Desktop content')).dx, 337);

      await tester.tap(find.byIcon(Icons.chat_bubble_outline));
      await tester.pumpAndSettle();
      expect(expanded.value, isFalse);
      expect(find.byType(DrawerContent), findsNothing);
      expect(tester.getRect(rail), originalRect);
      expect(tester.getTopLeft(find.text('Desktop content')).dx, 57);

      await tester.tap(find.byIcon(Icons.chat_bubble_outline));
      await tester.pumpAndSettle();
      expect(expanded.value, isTrue);
      expect(find.byType(DrawerContent), findsOneWidget);
      expect(tester.getRect(rail), originalRect);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpAndSettle();
    },
    variant: TargetPlatformVariant({TargetPlatform.macOS}),
  );

  for (final initialRoute in [
    ScreenRouteRegistry.aiChat,
    ScreenRouteRegistry.settings,
  ]) {
    testWidgets(
      'desktop new chat preserves collapsed sidebar from $initialRoute',
      (tester) async {
        final bridge = _registry();
        final expanded = ValueNotifier(false);
        final selectedRoute = ValueNotifier(
          ScreenRouteRegistry.routeIdOf(initialRoute),
        );
        final conversations = ValueNotifier(
          const DrawerConversationState(loading: false),
        );
        addTearDown(expanded.dispose);
        addTearDown(selectedRoute.dispose);
        addTearDown(conversations.dispose);
        addTearDown(() => newChatIntroArmed.value = false);
        await tester.pumpWidget(
          _tabletSidebar(
            bridge,
            expanded,
            conversations,
            selectedRoute: selectedRoute,
          ),
        );
        await tester.pumpAndSettle();

        await tester.tap(find.byIcon(Icons.add_comment_outlined));
        await tester.pumpAndSettle();

        expect(
          bridge.calls.where((call) => call.methodName == 'createNewChat'),
          hasLength(1),
        );
        expect(
          selectedRoute.value,
          ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.aiChat),
        );
        expect(expanded.value, isFalse);
        expect(find.byType(DrawerContent), findsNothing);
        expect(newChatIntroArmed.value, isTrue);
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
        await tester.pumpAndSettle();
      },
      variant: TargetPlatformVariant({TargetPlatform.macOS}),
    );
  }

  for (final topInset in <double>[0, 24]) {
    for (final pluginTab in <bool>[false, true]) {
      testWidgets(
        'desktop sidebar header stays aligned with the top bar '
        '(top inset: $topInset, plugin tab: $pluginTab)',
        (tester) async {
          tester.view.devicePixelRatio = 1;
          addTearDown(tester.view.resetDevicePixelRatio);
          tester.view.padding = FakeViewPadding(top: topInset);
          tester.view.viewPadding = FakeViewPadding(top: topInset);
          addTearDown(tester.view.resetPadding);
          addTearDown(tester.view.resetViewPadding);
          final bridge = _registry();
          bridge.preferences[_tabPreference] = pluginTab
              ? chatSidebarTabIdentity('owner.first', 'history')
              : UserPreferencesManager.CHAT_SIDEBAR_WORKSPACE_TAB;
          final expanded = ValueNotifier(false);
          final conversations = ValueNotifier(
            const DrawerConversationState(loading: false),
          );
          addTearDown(expanded.dispose);
          addTearDown(conversations.dispose);
          await tester.pumpWidget(
            _tabletSidebar(
              bridge,
              expanded,
              conversations,
              content: Column(
                children: [
                  ThemeTopBarChrome(
                    title: const Text('Chat title'),
                    contentColor: Colors.white,
                    contentForeground: Colors.black,
                    topPadding: topInset,
                  ),
                  const Expanded(child: SizedBox.expand()),
                ],
              ),
            ),
          );
          await tester.pumpAndSettle();
          final title = find.text('Chat title');
          final centerY = tester.getCenter(title).dy;
          expect(
            centerY,
            closeTo(
              DesktopContentPanel.contentInsets.top +
                  topInset +
                  ThemeTopBarChrome.toolbarHeight / 2,
              0.01,
            ),
          );
          expect(
            tester.getCenter(find.byType(OperitLogoMark)).dy,
            closeTo(centerY, 0.01),
          );

          expanded.value = true;
          await tester.pumpAndSettle();
          expect(
            tester.getCenter(find.text('Operit')).dy,
            closeTo(centerY, 0.01),
          );
          expect(
            tester.getCenter(find.byTooltip('收起会话列表')).dy,
            closeTo(centerY, 0.01),
          );
          expect(tester.getCenter(title).dy, closeTo(centerY, 0.01));
          expect(tester.takeException(), isNull);

          await tester.tap(find.byTooltip('收起会话列表'));
          await tester.pumpAndSettle();
          expect(
            tester.getCenter(find.byType(OperitLogoMark)).dy,
            closeTo(centerY, 0.01),
          );
          expect(tester.getCenter(title).dy, closeTo(centerY, 0.01));
          await tester.pumpWidget(const SizedBox.shrink());
          await tester.pumpAndSettle();
        },
        variant: TargetPlatformVariant({
          TargetPlatform.android,
          TargetPlatform.macOS,
          TargetPlatform.windows,
          TargetPlatform.linux,
        }),
      );
    }
  }

  testWidgets('desktop drawer cancels pending transitions on rapid toggles', (
    tester,
  ) async {
    final bridge = _registry();
    bridge.entries.removeWhere(
      (entry) =>
          entry.containerPackageName != 'owner.first' ||
          entry.surface != 'chat_sidebar_tabs',
    );
    final expanded = ValueNotifier(false);
    final conversations = ValueNotifier(
      DrawerConversationState(histories: [_chat('chat-a')], loading: false),
    );
    addTearDown(expanded.dispose);
    addTearDown(conversations.dispose);
    await tester.pumpWidget(_tabletSidebar(bridge, expanded, conversations));
    await tester.pumpAndSettle();

    expanded.value = true;
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    expanded.value = false;
    await tester.pump();
    await tester.pumpAndSettle();
    expect(find.byType(DrawerContent), findsNothing);
    expect(find.byType(CollapsedDrawerContent), findsOneWidget);
    expect(tester.getTopLeft(find.text('Desktop content')).dx, 56);

    expanded.value = true;
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 280));
    await tester.pumpAndSettle();
    expanded.value = false;
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 80));
    expanded.value = true;
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 280));
    await tester.pumpAndSettle();
    expect(find.byType(DrawerContent), findsOneWidget);
    expect(find.byType(CollapsedDrawerContent), findsOneWidget);
    expect(tester.getTopLeft(find.text('Desktop content')).dx, 336);
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpAndSettle();
  });

  testWidgets('prepared data reaches the first embedded DSL inputs', (
    tester,
  ) async {
    final bridge = _registry();
    final preparation = ChatSidebarPreparation(
      clients: GeneratedCoreProxyClients(bridge),
    );
    addTearDown(preparation.dispose);
    await preparation.prepare([_chat('chat-a')]);
    await tester.pumpWidget(
      ChatSidebarPreparationScope(
        preparation: preparation,
        child: _host(bridge),
      ),
    );
    await tester.pumpAndSettle();
    await _openFirstTab(tester);
    expect(_launcher(tester).initialState['chatSidebarPrepared'], {
      'cached': true,
    });
    expect(bridge.renderedStates.first['chatSidebarPrepared'], {
      'cached': true,
    });
  });

  test(
    'prepares opaque data without creating an engine or Compose session',
    () async {
      final bridge = _PreparationBridge();
      final preparation = ChatSidebarPreparation(
        clients: GeneratedCoreProxyClients(bridge),
      );
      addTearDown(preparation.dispose);
      await preparation.prepare(const []);
      expect(
        preparation.read(
          chatSidebarTabIdentity('plugin.one', 'roles'),
          const [],
        ),
        {'seed': 'plugin.one'},
      );
      expect(bridge.calls, [
        'getToolPkgPublicApiOwners',
        'invokeToolPkgPublicApi',
      ]);
      await preparation.prepare(const []);
      expect(bridge.invocations, 1);
    },
  );

  test(
    'ignores old history responses and never uses them for new chats',
    () async {
      final bridge = _PreparationBridge();
      final old = Completer<Object?>();
      bridge.responses.add(old.future);
      final preparation = ChatSidebarPreparation(
        clients: GeneratedCoreProxyClients(bridge),
      );
      addTearDown(preparation.dispose);
      final first = preparation.prepare(const []);
      await _flushPreparation();
      final chats = [_preparationChat('new')];
      await preparation.prepare(chats);
      final id = chatSidebarTabIdentity('plugin.one', 'roles');
      expect(preparation.read(id, const []), isNull);
      old.complete({
        'entries': [
          {
            'entryId': 'roles',
            'data': {'seed': 'obsolete'},
          },
        ],
      });
      await first;
      expect(preparation.read(id, chats), {'seed': 'plugin.one'});
    },
  );

  test(
    'provider failure does not block another provider or normal route loading',
    () async {
      final bridge = _PreparationBridge()
        ..owners = ['plugin.one', 'plugin.two'];
      bridge.responses.add(
        Future<Object?>.value({
          'entries': [
            {'entryId': 'roles'},
          ],
        }),
      );
      final preparation = ChatSidebarPreparation(
        clients: GeneratedCoreProxyClients(bridge),
      );
      addTearDown(preparation.dispose);
      await preparation.prepare(const []);
      expect(
        preparation.read(
          chatSidebarTabIdentity('plugin.one', 'roles'),
          const [],
        ),
        isNull,
      );
      expect(
        preparation.read(
          chatSidebarTabIdentity('plugin.two', 'roles'),
          const [],
        ),
        {'seed': 'plugin.two'},
      );
    },
  );

  test('plugin hot reload invalidates the cache and prepares again', () async {
    final bridge = _PreparationBridge();
    final preparation = ChatSidebarPreparation(
      clients: GeneratedCoreProxyClients(bridge),
    );
    addTearDown(preparation.dispose);
    await preparation.prepare(const []);
    PluginHotReload.revision.value++;
    await _flushPreparation();
    expect(bridge.invocations, 2);
  });

  test(
    'catalog-only refresh retains unchanged prepared data without notifying',
    () async {
      final bridge = _PreparationBridge();
      final preparation = ChatSidebarPreparation(
        clients: GeneratedCoreProxyClients(bridge),
      );
      addTearDown(preparation.dispose);
      await preparation.prepare(const []);
      final pending = Completer<Object?>();
      bridge.responses.add(pending.future);
      var notifications = 0;
      preparation.addListener(() => notifications++);
      ToolPkgCatalogChangeBus.notifyCatalogChanged(reloadPluginCode: false);
      await _flushPreparation();
      final id = chatSidebarTabIdentity('plugin.one', 'roles');
      expect(preparation.read(id, const []), {'seed': 'plugin.one'});
      expect(notifications, 0);
      pending.complete({
        'entries': [
          {
            'entryId': 'roles',
            'data': {'seed': 'plugin.one'},
          },
        ],
      });
      await _flushPreparation();
      expect(bridge.invocations, 2);
      expect(notifications, 0);

      bridge.owners = [];
      ToolPkgCatalogChangeBus.notifyCatalogChanged(reloadPluginCode: false);
      await _flushPreparation();
      expect(preparation.read(id, const []), isNull);
      expect(notifications, 1);
    },
  );

  test('disposing during a preparation rejects late publication', () async {
    final bridge = _PreparationBridge();
    final pending = Completer<Object?>();
    bridge.responses.add(pending.future);
    final preparation = ChatSidebarPreparation(
      clients: GeneratedCoreProxyClients(bridge),
    );
    var notifications = 0;
    preparation.addListener(() => notifications++);
    final work = preparation.prepare(const []);
    await _flushPreparation();
    preparation.dispose();
    final before = notifications;
    pending.complete({
      'entries': [
        {
          'entryId': 'roles',
          'data': {'seed': 'late'},
        },
      ],
    });
    await work;
    expect(notifications, before);
  });

  TestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(ClientLogger.initialize);
  tearDown(() {
    newChatIntroArmed.value = false;
    AppToastController.instance.reset();
  });

  test('tab identity namespaces owners without delimiter collisions', () {
    expect(
      chatSidebarTabIdentity('owner.first', 'history'),
      isNot(chatSidebarTabIdentity('owner.second', 'history')),
    );
    expect(
      chatSidebarTabIdentity('a::b', 'c'),
      isNot(chatSidebarTabIdentity('a', 'b::c')),
    );
    expect(
      chatSidebarTabIdentity('owner.first', 'history'),
      jsonEncode(['owner.first', 'history']),
    );
  });

  test('summary exposes native folder metadata but no plugin role fields', () {
    final summary = chatSidebarSummary(_chat('chat-a'));
    expect(summary, {
      'id': 'chat-a',
      'title': 'Title chat-a',
      'updatedAt': '2026-10-08T12:00:00Z',
      'displayOrder': 3,
      'workspaceId': 'workspace-a',
      'workspaceName': 'Workspace A',
      'locked': true,
      'pinned': true,
      'group': 'legacy-native-folder',
      'parentChatId': null,
    });
    expect(summary.keys.toSet(), {
      'id',
      'title',
      'updatedAt',
      'displayOrder',
      'workspaceId',
      'workspaceName',
      'locked',
      'pinned',
      'group',
      'parentChatId',
    });
  });

  test('only exact well-shaped chat activation results are accepted', () {
    expect(chatSidebarActivation(null), isNull);
    expect(chatSidebarActivation({'preview': true}), isNull);
    expect(
      chatSidebarActivation({'type': 'toolpkg.presentation.complete'}),
      isNull,
    );
    expect(
      chatSidebarActivation({
        'type': 'toolpkg.chat.activate',
        'chatId': 'chat-a',
      }),
      'chat-a',
    );
    for (final malformed in <Object?>[
      {'type': 'toolpkg.chat.activate'},
      {'type': 'toolpkg.chat.activate', 'chatId': ''},
      {'type': 'toolpkg.chat.activate', 'chatId': ' '},
      {'type': 'toolpkg.chat.activate', 'chatId': 42},
      {'type': 'toolpkg.chat.activate', 'chatId': 'chat-a', 'selection': {}},
    ]) {
      expect(() => chatSidebarActivation(malformed), throwsFormatException);
    }
  });

  for (final type in [
    'toolpkg.chat.searchMessages',
    'toolpkg.chat.viewFavorites',
  ]) {
    test('$type requires an exact chat request', () {
      expect(chatSidebarLookupRequest(null), isNull);
      final request = chatSidebarLookupRequest({
        'type': type,
        'chatId': 'chat-a',
      })!;
      expect(request.chatId, 'chat-a');
      expect(request.favoritesOnly, type == 'toolpkg.chat.viewFavorites');
      for (final malformed in <Object?>[
        {'type': type},
        {'type': type, 'chatId': ' '},
        {'type': type, 'chatId': 42},
        {'type': type, 'chatId': 'chat-a', 'extra': true},
      ]) {
        expect(
          () => chatSidebarLookupRequest(malformed),
          throwsFormatException,
        );
      }
    });
  }

  test(
    'detached-window requests require exactly type and a nonblank chatId',
    () {
      expect(chatSidebarWindowRequest(null), isNull);
      expect(
        chatSidebarWindowRequest({
          'type': 'toolpkg.chat.activate',
          'chatId': 'chat-a',
        }),
        isNull,
      );
      expect(
        chatSidebarWindowRequest({
          'type': 'toolpkg.chat.openInWindow',
          'chatId': 'chat-a',
        }),
        'chat-a',
      );
      for (final malformed in <Object?>[
        {'type': 'toolpkg.chat.openInWindow'},
        {'type': 'toolpkg.chat.openInWindow', 'chatId': ' '},
        {'type': 'toolpkg.chat.openInWindow', 'chatId': 42},
        {
          'type': 'toolpkg.chat.openInWindow',
          'chatId': 'chat-a',
          'title': 'untrusted',
        },
      ]) {
        expect(
          () => chatSidebarWindowRequest(malformed),
          throwsFormatException,
        );
      }
    },
  );

  test('new tab preference does not read or migrate legacy grouping', () async {
    final bridge = _registry();
    bridge.preferences['chat_history_grouping_mode'] = 'character';
    final preferences = UserPreferencesManager(
      clients: GeneratedCoreProxyClients(bridge),
    );
    expect(
      await preferences.loadChatSidebarTab(),
      UserPreferencesManager.CHAT_SIDEBAR_WORKSPACE_TAB,
    );
    expect(
      await preferences.chatSidebarTabFlow().first,
      UserPreferencesManager.CHAT_SIDEBAR_WORKSPACE_TAB,
    );
    final tabId = chatSidebarTabIdentity('owner.second', 'history');
    await preferences.saveChatSidebarTab(tabId);
    expect(await preferences.loadChatSidebarTab(), tabId);
    expect(bridge.preferences[_tabPreference], tabId);
    expect(bridge.preferences['chat_history_grouping_mode'], 'character');
    expect(
      bridge.calls
          .where((call) => call.methodName == 'getPreferences')
          .map((call) => (call.args as Map)['keys']),
      everyElement([_tabPreference]),
    );
  });

  test('corrupt or blank tab preferences fail explicitly', () async {
    final bridge = _registry();
    bridge.preferences[_tabPreference] = ' ';
    final preferences = UserPreferencesManager(
      clients: GeneratedCoreProxyClients(bridge),
    );
    await expectLater(preferences.loadChatSidebarTab(), throwsFormatException);
    await expectLater(
      preferences.chatSidebarTabFlow().first,
      throwsFormatException,
    );
    await expectLater(preferences.saveChatSidebarTab(''), throwsArgumentError);
    expect(
      bridge.calls.where((call) => call.methodName == 'setPreferences'),
      isEmpty,
    );
  });

  testWidgets(
    'embedded sidebar content and footer share the outer scroll and resize live',
    (tester) async {
      final bridge = _registry();
      final clients = GeneratedCoreProxyClients(bridge);
      const footer = Text('Plugin footer');
      await tester.pumpWidget(
        _host(bridge, clients: clients, pluginFooter: footer),
      );
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final launcher = find.byType(ToolPkgUiLauncherScreen);
      final pluginSliver = find
          .descendant(of: launcher, matching: find.byType(SliverMainAxisGroup))
          .first;
      final initialHeight = tester
          .renderObject<RenderSliver>(pluginSliver)
          .geometry!
          .scrollExtent;
      final scroll = find.descendant(
        of: launcher,
        matching: find.byType(Scrollable),
      );
      expect(scroll, findsOneWidget);
      final scrollState = tester.state<ScrollableState>(scroll);
      expect(scrollState.position.maxScrollExtent, 0);
      final initialFooterTop = tester
          .getTopLeft(find.text('Plugin footer', skipOffstage: false))
          .dy;
      bridge.extraRows = 60;
      await tester.pumpWidget(
        _host(
          bridge,
          clients: clients,
          pluginFooter: footer,
          currentChatId: null,
        ),
      );
      await tester.pumpAndSettle();
      expect(
        tester.renderObject<RenderSliver>(pluginSliver).geometry!.scrollExtent,
        greaterThan(initialHeight + 600),
      );
      expect(scrollState.position.maxScrollExtent, greaterThan(600));
      expect(
        tester.getTopLeft(find.text('Plugin footer', skipOffstage: false)).dy,
        greaterThan(initialFooterTop + 600),
      );
      await tester.drag(scroll, const Offset(0, -1200));
      await tester.pumpAndSettle();
      expect(scrollState.position.pixels, greaterThan(0));
      bridge.extraRows = 0;
      await tester.pumpWidget(
        _host(bridge, clients: clients, pluginFooter: footer),
      );
      await tester.pumpAndSettle();
      expect(
        tester.renderObject<RenderSliver>(pluginSliver).geometry!.scrollExtent,
        initialHeight,
      );
      expect(scrollState.position.maxScrollExtent, 0);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'lazy plugin rows share host chrome and scrolling submits no Compose commands',
    (tester) async {
      final bridge = _registry()
        ..lazyContent = true
        ..extraRows = 200;
      await tester.pumpWidget(
        _host(bridge, pluginFooter: const Text('Plugin footer')),
      );
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final launcher = find.byType(ToolPkgUiLauncherScreen);
      final scroll = find.descendant(
        of: launcher,
        matching: find.byType(Scrollable),
      );
      expect(scroll, findsOneWidget);
      expect(find.text('Sidebar row 199'), findsNothing);
      expect(
        find.textContaining('Sidebar row').evaluate().length,
        lessThan(40),
      );
      final commands = bridge.compose.commands.length;
      final reads = bridge.catalogReads;
      await tester.scrollUntilVisible(
        find.text('Sidebar row 199'),
        1000,
        scrollable: scroll,
        maxScrolls: 20,
      );
      await tester.pumpAndSettle();
      expect(find.text('Sidebar row 199'), findsOneWidget);
      expect(find.text('Sidebar row 0'), findsNothing);
      expect(
        find.textContaining('Sidebar row').evaluate().length,
        lessThan(40),
      );
      expect(bridge.compose.commands.length, commands);
      expect(bridge.catalogReads, reads);
      expect(
        tester.state(
          find.ancestor(
            of: find.text('Plugin footer', skipOffstage: false),
            matching: find.byType(Scrollable),
          ),
        ),
        same(tester.state(scroll)),
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'completed action continues delivering detached session commits',
    (tester) async {
      final bridge = _registry()..lazyContent = true;
      await tester.pumpWidget(_host(bridge));
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      await tester.tap(find.text('Preview only'));
      await tester.pumpAndSettle();
      final requestId = bridge.compose.commands
          .lastWhere((command) => command.operation == 'action')
          .requestId;
      for (var tick = 1; tick <= 3; tick++) {
        final tree = Map<String, Object?>.from(
          (jsonDecode(_render({})) as Map)['tree'] as Map,
        );
        ((tree['children'] as List).first as Map)['props'] = {
          'text': 'Detached tick $tick',
          'onClick': {'__actionId': 'preview'},
        };
        bridge.compose.publishDetachedUpdate(requestId, tree);
        await tester.pumpAndSettle();
        expect(find.text('Detached tick $tick'), findsOneWidget);
        expect(tester.takeException(), isNull);
      }
      final gate = Completer<void>();
      bridge.nextActionRead = gate.future;
      await tester.tap(find.text('Detached tick 3'));
      await tester.pump();
      final activeRequestId = bridge.compose.commands.last.requestId;
      final tree = Map<String, Object?>.from(
        (jsonDecode(_render({})) as Map)['tree'] as Map,
      );
      ((tree['children'] as List).first as Map)['props'] = {
        'text': 'Active request update',
      };
      bridge.compose.publishDetachedUpdate(activeRequestId, tree);
      await tester.pumpAndSettle();
      expect(find.text('Active request update'), findsOneWidget);
      ((tree['children'] as List).first as Map)['props'] = {
        'text': 'Original timer continues',
      };
      bridge.compose.publishDetachedUpdate(requestId, tree);
      await tester.pumpAndSettle();
      expect(find.text('Original timer continues'), findsOneWidget);
      gate.complete();
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'native plugin navigation joins the embedded tab outer scroll without another viewport',
    (tester) async {
      final bridge = _registry();
      final entries = List<NavigationEntrySpec>.generate(
        25,
        (index) => NavigationEntrySpec(
          entryId: 'plugin-$index',
          routeId: 'plugin-route-$index',
          surface: NavigationSurface.mainSidebarPlugins,
          title: 'Plugin destination $index',
          icon: Icons.extension,
        ),
      );
      await tester.pumpWidget(
        _nativeDrawer(
          bridge,
          expanded: true,
          currentChatId: 'chat-a',
          onActivated: () {},
          pluginEntries: entries,
        ),
      );
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final launcher = find.byType(ToolPkgUiLauncherScreen);
      final scroll = find.descendant(
        of: launcher,
        matching: find.byType(Scrollable),
      );
      expect(scroll, findsOneWidget);
      final footerScroll = find.ancestor(
        of: find.text('Plugin destination 24', skipOffstage: false),
        matching: find.byType(Scrollable),
      );
      expect(footerScroll, findsOneWidget);
      expect(tester.state(scroll), same(tester.state(footerScroll)));
      expect(
        tester.state<ScrollableState>(scroll).position.maxScrollExtent,
        greaterThan(0),
      );
      await tester.drag(scroll, const Offset(0, -1200));
      await tester.pumpAndSettle();
      expect(
        tester.state<ScrollableState>(scroll).position.pixels,
        greaterThan(0),
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'host input updates preserve pending action ownership and deliver its completed activation',
    (tester) async {
      final bridge = _registry(), activated = <String>[];
      final clients = GeneratedCoreProxyClients(bridge);
      await tester.pumpWidget(
        _host(bridge, clients: clients, onActivate: activated.add),
      );
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final gate = Completer<void>();
      bridge.nextActionRead = gate.future;
      await tester.tap(find.text('Activate current'));
      await tester.pump();
      await tester.pumpWidget(
        _host(
          bridge,
          clients: clients,
          currentChatId: null,
          onActivate: activated.add,
        ),
      );
      await tester.pumpAndSettle();
      expect(activated, isEmpty);
      gate.complete();
      await tester.pumpAndSettle();
      expect(activated, ['chat-a']);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('workspace and arbitrary owners share no hardcoded role tab', (
    tester,
  ) async {
    final bridge = _registry();
    await tester.pumpWidget(_host(bridge));
    await tester.pumpAndSettle();
    expect(find.byKey(_workspaceKey), findsOneWidget);
    expect(
      find.byKey(const ValueKey('chat-sidebar-workspace-tab')),
      findsOneWidget,
    );
    for (final owner in ['owner.first', 'owner.second']) {
      expect(find.byKey(_tabKey(owner)), findsOneWidget);
    }
    expect(find.text('Toolbox entry'), findsNothing);
    expect(find.byType(ToolPkgUiLauncherScreen), findsNothing);
    expect(bridge.preferences.containsKey(_tabPreference), isFalse);
  });

  testWidgets(
    'native workspace remains usable while the plugin catalog is pending',
    (tester) async {
      final bridge = _registry();
      final pending = Completer<void>();
      bridge.nextCatalogRead = pending.future;
      await tester.pumpWidget(_host(bridge));
      await tester.pumpAndSettle();
      expect(find.byKey(_workspaceKey), findsOneWidget);
      expect(find.byType(CircularProgressIndicator), findsNothing);
      expect(bridge.catalogReads, 1);
      pending.complete();
      await tester.pumpAndSettle();
      expect(find.byKey(_tabKey('owner.first')), findsOneWidget);
    },
  );

  testWidgets(
    'a broken plugin catalog cannot replace the native workspace with an error',
    (tester) async {
      final bridge = _registry();
      bridge.routes.clear();
      await tester.pumpWidget(_host(bridge));
      await tester.pumpAndSettle();
      expect(find.byKey(_workspaceKey), findsOneWidget);
      expect(
        find.byKey(const ValueKey('chat-sidebar-tab-error')),
        findsNothing,
      );
      expect(find.byType(ToolPkgUiLauncherScreen), findsNothing);
    },
  );

  testWidgets(
    'the built-in workspace can scroll its own brand and capsule header',
    (tester) async {
      final bridge = _registry();
      bridge.routes.clear();
      await tester.pumpWidget(
        _host(
          bridge,
          workspaceWithTabsBuilder: (context, tabs) => CustomScrollView(
            key: _workspaceKey,
            slivers: [
              SliverToBoxAdapter(child: tabs),
              const SliverToBoxAdapter(child: Text('Built-in history')),
            ],
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Built-in history'), findsOneWidget);
      expect(
        find.descendant(
          of: find.byKey(_workspaceKey),
          matching: find.byKey(const ValueKey('chat-sidebar-segmented-switch')),
        ),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('chat-sidebar-tab-error')),
        findsNothing,
      );
    },
  );

  testWidgets(
    'tab embeds its owning route and forwards opaque input untouched',
    (tester) async {
      final bridge = _registry();
      await tester.pumpWidget(_host(bridge));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.byKey(_tabKey('owner.second')));
      await tester.tap(find.byKey(_tabKey('owner.second')));
      await tester.pumpAndSettle();
      final launcher = _launcher(tester);
      expect(launcher.plugin.packageName, 'owner.second');
      expect(launcher.initialRouteId, 'history-route');
      expect(launcher.embeddedScreenPath, 'ui/history.js');
      expect(launcher.showLauncherChrome, isFalse);
      expect(launcher.initialState, {
        'input': _input('owner.second'),
        'chatSidebarCapabilities': {'openInWindow': false},
        'chatSidebar': {
          'chats': [chatSidebarSummary(_chat('chat-a'))],
          'currentChatId': 'chat-a',
          'activeStreamingChatIds': ['chat-a'],
        },
      });
      expect(find.byType(Dialog), findsNothing);
      expect(find.byKey(_workspaceKey), findsNothing);
      expect(
        bridge.calls
            .where((call) => call.methodName == 'openComposeDslSession')
            .last
            .args,
        containsPair('containerPackageName', 'owner.second'),
      );
    },
  );

  testWidgets(
    'switching visited tabs preserves execution leases and loaded trees',
    (tester) async {
      final bridge = _registry();
      await tester.pumpWidget(_host(bridge));
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final mounted = tester.state(find.byType(ToolPkgUiLauncherScreen));
      final initialRenders = bridge.calls
          .where((call) => call.methodName == 'openComposeDslSession')
          .length;
      final acquisitions = bridge.calls
          .where((call) => call.methodName == 'acquireToolPkgExecutionEngine')
          .length;
      for (var i = 0; i < 3; i++) {
        await tester.tap(
          find.byKey(const ValueKey('chat-sidebar-workspace-tab')),
        );
        await tester.pumpAndSettle();
        expect(find.byKey(_workspaceKey), findsOneWidget);
        await _openFirstTab(tester);
        expect(
          identical(
            tester.state(find.byType(ToolPkgUiLauncherScreen)),
            mounted,
          ),
          isTrue,
        );
      }
      expect(
        bridge.calls
            .where((call) => call.methodName == 'openComposeDslSession')
            .length,
        initialRenders,
      );
      expect(
        bridge.calls
            .where((call) => call.methodName == 'acquireToolPkgExecutionEngine')
            .length,
        acquisitions,
      );
      expect(
        bridge.calls.where(
          (call) => call.methodName == 'releaseToolPkgExecutionEngine',
        ),
        isEmpty,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('ordinary Compose results do not activate a chat', (
    tester,
  ) async {
    final bridge = _registry();
    final activated = <String>[];
    await tester.pumpWidget(_host(bridge, onActivate: activated.add));
    await tester.pumpAndSettle();
    await _openFirstTab(tester);
    await tester.tap(find.text('Preview only'));
    await tester.pumpAndSettle();
    expect(activated, isEmpty);
    expect(bridge.historyReads, 0);
    expect(find.byType(ToolPkgUiLauncherScreen), findsOneWidget);
  });

  testWidgets(
    'activation validates a newly created chat using a fresh Core watch',
    (tester) async {
      final bridge = _registry();
      final activated = <String>[];
      await tester.pumpWidget(_host(bridge, onActivate: activated.add));
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      bridge.chats.add(_chat('chat-created'));
      await tester.tap(find.text('Activate newly created'));
      await tester.pumpAndSettle();
      expect(activated, ['chat-created']);
      expect(bridge.historyReads, 1);
      expect(bridge.catalogReads, 2);
    },
  );

  testWidgets('missing chats and malformed activations are explicit errors', (
    tester,
  ) async {
    final bridge = _registry();
    final activated = <String>[];
    await tester.pumpWidget(_host(bridge, onActivate: activated.add));
    await tester.pumpAndSettle();
    await _openFirstTab(tester);
    await tester.tap(find.text('Activate missing'));
    await tester.pumpAndSettle();
    expect(activated, isEmpty);
    expect(find.textContaining('conversation does not exist'), findsOneWidget);
    await tester.tap(find.text('Malformed activation'));
    await tester.pumpAndSettle();
    expect(activated, isEmpty);
    expect(
      find.textContaining('exactly type and a nonblank chatId'),
      findsOneWidget,
    );
  });

  testWidgets(
    'ordinary and duplicate results cannot release an in-flight activation',
    (tester) async {
      final bridge = _registry();
      final started = <String>[];
      final release = Completer<void>();
      await tester.pumpWidget(
        _host(
          bridge,
          onActivateAsync: (chatId) async {
            started.add(chatId);
            await release.future;
          },
        ),
      );
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final callback = _launcher(tester).onActionResult!;
      callback({'type': 'toolpkg.chat.activate', 'chatId': 'chat-a'});
      await tester.pumpAndSettle();
      expect(started, ['chat-a']);
      callback({'preview': true});
      callback({'type': 'toolpkg.chat.activate', 'chatId': 'chat-a'});
      await tester.pumpAndSettle();
      callback({'type': 'toolpkg.chat.activate', 'chatId': 'chat-a'});
      await tester.pumpAndSettle();
      expect(started, ['chat-a']);
      expect(
        find.textContaining('activation is already running'),
        findsOneWidget,
      );
      await tester.pump(const Duration(seconds: 2));
      final log = await tester.runAsync(ClientLogger.readText);
      expect(
        log,
        contains('operation=sidebar.onActivateChat chatId=chat-a phase=pending'),
      );
      expect(log, contains('ChatSidebarTabHost.dart:'));
      release.complete();
      await tester.pumpAndSettle();
    },
  );

  testWidgets(
    'unrelated catalog refresh retains the session and its action callback',
    (tester) async {
      final bridge = _registry()
        ..lazyContent = true
        ..extraRows = 200;
      final activated = <String>[];
      final preparation = ChatSidebarPreparation(
        clients: GeneratedCoreProxyClients(bridge),
      );
      addTearDown(preparation.dispose);
      await preparation.prepare([_chat('chat-a')]);
      await tester.pumpWidget(
        ChatSidebarPreparationScope(
          preparation: preparation,
          child: _host(bridge, onActivate: activated.add),
        ),
      );
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final launcher = find.byType(ToolPkgUiLauncherScreen);
      final session = tester.state(launcher);
      final callback = _launcher(tester).onActionResult!;
      final scroll = find.descendant(
        of: launcher,
        matching: find.byType(Scrollable),
      );
      await tester.drag(scroll, const Offset(0, -300));
      await tester.pumpAndSettle();
      final position = tester.state<ScrollableState>(scroll).position;
      final offset = position.pixels;
      expect(offset, greaterThan(0));
      final commands = bridge.compose.commands.length;
      final pending = Completer<void>();
      bridge.nextCatalogRead = pending.future;
      bridge.entries.removeWhere((entry) => entry.surface == 'toolbox');
      ToolPkgCatalogChangeBus.notifyCatalogChanged(reloadPluginCode: false);
      await tester.pump();
      expect(tester.state(launcher), same(session));
      expect(position.pixels, offset);

      pending.complete();
      await tester.pumpAndSettle();
      expect(tester.state(launcher), same(session));
      expect(position.pixels, offset);
      expect(bridge.compose.commands.length, commands);
      expect(
        bridge.calls.where(
          (call) => call.methodName == 'openComposeDslSession',
        ),
        hasLength(1),
      );
      callback({'type': 'toolpkg.chat.activate', 'chatId': 'chat-a'});
      await tester.pumpAndSettle();
      expect(activated, ['chat-a']);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'adding and removing another tab preserves visited sidebar sessions',
    (tester) async {
      final bridge = _registry();
      await tester.pumpWidget(_host(bridge));
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final first = tester.state(find.byType(ToolPkgUiLauncherScreen));
      await tester.tap(find.byKey(_tabKey('owner.second')));
      await tester.pumpAndSettle();
      final second = tester.state(find.byType(ToolPkgUiLauncherScreen));
      await _openFirstTab(tester);
      final launchers = find.byType(
        ToolPkgUiLauncherScreen,
        skipOffstage: false,
      );

      bridge.entries.add(_entry('owner.third'));
      bridge.routes.add(_route('owner.third'));
      ToolPkgCatalogChangeBus.notifyCatalogChanged(reloadPluginCode: false);
      await tester.pumpAndSettle();
      expect(tester.stateList(launchers), containsAll([first, second]));
      expect(find.byKey(_tabKey('owner.third')), findsOneWidget);

      bridge.entries.removeWhere(
        (entry) => entry.containerPackageName == 'owner.second',
      );
      bridge.routes.removeWhere(
        (route) => route.containerPackageName == 'owner.second',
      );
      ToolPkgCatalogChangeBus.notifyCatalogChanged(reloadPluginCode: false);
      await tester.pumpAndSettle();
      expect(tester.state(find.byType(ToolPkgUiLauncherScreen)), same(first));
      expect(first.mounted, isTrue);
      expect(second.mounted, isFalse);
      expect(
        bridge.calls.where(
          (call) => call.methodName == 'openComposeDslSession',
        ),
        hasLength(2),
      );
    },
  );

  testWidgets(
    'changed tab registration replaces only its own session and callbacks',
    (tester) async {
      final bridge = _registry();
      final activated = <String>[];
      await tester.pumpWidget(_host(bridge, onActivate: activated.add));
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final first = tester.state(find.byType(ToolPkgUiLauncherScreen));
      final staleCallback = _launcher(tester).onActionResult!;
      await tester.tap(find.byKey(_tabKey('owner.second')));
      await tester.pumpAndSettle();
      final second = tester.state(find.byType(ToolPkgUiLauncherScreen));
      await _openFirstTab(tester);

      bridge.entries[0] = core.ToolPkgNavigationEntry.fromJson({
        ...bridge.entries[0].toJson(),
        'params': {'changed': true},
      });
      ToolPkgCatalogChangeBus.notifyCatalogChanged(reloadPluginCode: false);
      await tester.pumpAndSettle();
      expect(first.mounted, isFalse);
      expect(second.mounted, isTrue);
      expect(_launcher(tester).initialState['input'], {'changed': true});
      expect(
        bridge.calls.where(
          (call) => call.methodName == 'openComposeDslSession',
        ),
        hasLength(3),
      );
      staleCallback({'type': 'toolpkg.chat.activate', 'chatId': 'chat-a'});
      await tester.pumpAndSettle();
      expect(activated, isEmpty);
      expect(find.textContaining('no longer current'), findsOneWidget);
    },
  );

  testWidgets(
    'a sidebar missing the selected tab cannot interrupt another chat switch',
    (tester) async {
      final bridge = _registry(chats: [_chat('chat-a'), _chat('chat-b')]);
      final activated = <String>[];
      final primary = Expanded(
        child: _host(bridge, chats: bridge.chats, onActivate: activated.add),
      );
      await tester.pumpWidget(
        Row(textDirection: TextDirection.ltr, children: [primary]),
      );
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final session = tester.state(find.byType(ToolPkgUiLauncherScreen));
      final pending = Completer<void>();
      bridge.nextHistoryRead = pending.future;
      _launcher(tester).onActionResult!({
        'type': 'toolpkg.chat.activate',
        'chatId': 'chat-b',
      });
      await tester.pumpAndSettle();
      expect(bridge.historyReads, 1);

      // The second host reads a different catalog but shares the same preferences.
      bridge.entries.clear();
      await tester.pumpWidget(
        Row(
          textDirection: TextDirection.ltr,
          children: [
            primary,
            Expanded(child: _host(bridge)),
          ],
        ),
      );
      await tester.pumpAndSettle();
      pending.complete();
      await tester.pumpAndSettle();
      expect(activated, ['chat-b']);
      expect(tester.state(find.byType(ToolPkgUiLauncherScreen)), same(session));
      expect(find.byKey(_workspaceKey), findsOneWidget);
      expect(
        bridge.preferences[_tabPreference],
        chatSidebarTabIdentity('owner.first', 'history'),
      );
    },
  );

  testWidgets('a late workspace save cannot undo a newer tab selection', (
    tester,
  ) async {
    final bridge = _registry();
    await tester.pumpWidget(_host(bridge));
    await tester.pumpAndSettle();
    await _openFirstTab(tester);
    final pending = Completer<void>();
    bridge.nextPreferenceResponse = pending.future;
    await tester.tap(find.byKey(const ValueKey('chat-sidebar-workspace-tab')));
    await tester.pumpAndSettle();
    expect(find.byKey(_workspaceKey), findsOneWidget);
    await _openFirstTab(tester);
    pending.complete();
    await tester.pumpAndSettle();
    expect(find.byKey(_workspaceKey), findsNothing);
    expect(_launcher(tester).plugin.packageName, 'owner.first');
  });

  for (final phase in ['startup', 'catalog refresh', 'preference change']) {
    testWidgets('unavailable tab only changes the local view: $phase', (
      tester,
    ) async {
      final bridge = _registry();
      final savedId = chatSidebarTabIdentity('owner.first', 'history');
      if (phase == 'catalog refresh') {
        await tester.pumpWidget(_host(bridge));
        await tester.pumpAndSettle();
        await _openFirstTab(tester);
      }
      bridge.entries.removeWhere(
        (entry) => entry.containerPackageName == 'owner.first',
      );
      if (phase == 'startup') bridge.preferences[_tabPreference] = savedId;
      if (phase == 'catalog refresh') {
        ToolPkgCatalogChangeBus.notifyCatalogChanged(reloadPluginCode: false);
      } else {
        await tester.pumpWidget(_host(bridge));
      }
      await tester.pumpAndSettle();
      if (phase == 'preference change') {
        bridge.commitPreferences({_tabPreference: savedId});
        await tester.pumpAndSettle();
      }
      expect(bridge.preferences[_tabPreference], savedId);
      expect(find.byKey(_workspaceKey), findsOneWidget);
      expect(find.textContaining('Bad state:'), findsNothing);

      bridge.entries.add(_entry('owner.first'));
      ToolPkgCatalogChangeBus.notifyCatalogChanged(reloadPluginCode: false);
      await tester.pumpAndSettle();
      expect(_launcher(tester).plugin.packageName, 'owner.first');
    });
  }

  testWidgets(
    'disabled runtime discovered during activation invalidates cached content',
    (tester) async {
      final bridge = _registry();
      final activated = <String>[];
      await tester.pumpWidget(_host(bridge, onActivate: activated.add));
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      bridge.disabledOwners.add('owner.first');
      _launcher(tester).onActionResult!({
        'type': 'toolpkg.chat.activate',
        'chatId': 'chat-a',
      });
      await tester.pumpAndSettle();
      expect(activated, isEmpty);
      expect(find.byType(ToolPkgUiLauncherScreen), findsNothing);
      expect(find.byKey(_workspaceKey), findsOneWidget);
      expect(
        bridge.preferences[_tabPreference],
        chatSidebarTabIdentity('owner.first', 'history'),
      );
    },
  );

  testWidgets(
    'code replacement reloads a tab even when its registration is unchanged',
    (tester) async {
      final bridge = _registry();
      final activated = <String>[];
      await tester.pumpWidget(_host(bridge, onActivate: activated.add));
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final session = tester.state(find.byType(ToolPkgUiLauncherScreen));
      final staleCallback = _launcher(tester).onActionResult!;
      ToolPkgCatalogChangeBus.notifyCatalogChanged();
      await tester.pumpAndSettle();
      expect(session.mounted, isFalse);
      expect(
        tester.state(find.byType(ToolPkgUiLauncherScreen)),
        isNot(same(session)),
      );
      expect(
        bridge.calls.where(
          (call) => call.methodName == 'openComposeDslSession',
        ),
        hasLength(2),
      );
      staleCallback({'type': 'toolpkg.chat.activate', 'chatId': 'chat-a'});
      await tester.pumpAndSettle();
      expect(activated, isEmpty);
      expect(find.textContaining('no longer current'), findsOneWidget);
    },
  );

  testWidgets(
    'hot reload rejects callbacks belonging to the previous catalog generation',
    (tester) async {
      final bridge = _registry();
      final activated = <String>[];
      await tester.pumpWidget(_host(bridge, onActivate: activated.add));
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final staleCallback = _launcher(tester).onActionResult!;
      PluginHotReload.revision.value += 1;
      await tester.pumpAndSettle();
      staleCallback({'type': 'toolpkg.chat.activate', 'chatId': 'chat-a'});
      await tester.pumpAndSettle();
      expect(activated, isEmpty);
      expect(find.textContaining('no longer current'), findsOneWidget);
      expect(find.byType(ToolPkgUiLauncherScreen), findsOneWidget);
    },
  );

  testWidgets(
    'selection changes during authoritative chat validation reject activation',
    (tester) async {
      final bridge = _registry();
      final activated = <String>[];
      await tester.pumpWidget(_host(bridge, onActivate: activated.add));
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final gate = Completer<void>();
      bridge.nextHistoryRead = gate.future;
      _launcher(tester).onActionResult!({
        'type': 'toolpkg.chat.activate',
        'chatId': 'chat-a',
      });
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('chat-sidebar-workspace-tab')),
      );
      await tester.pumpAndSettle();
      gate.complete();
      await tester.pumpAndSettle();
      expect(activated, isEmpty);
      expect(find.byKey(_workspaceKey), findsOneWidget);
      expect(find.textContaining('selection changed'), findsOneWidget);
    },
  );

  for (final type in [
    'toolpkg.chat.searchMessages',
    'toolpkg.chat.viewFavorites',
  ]) {
    testWidgets(
      'plugin $type validates and activates before requesting lookup',
      (tester) async {
        final bridge = _registry();
        final activated = <String>[];
        final activation = Completer<void>();
        await tester.pumpWidget(
          _host(
            bridge,
            onActivate: activated.add,
            onActivateAsync: (_) => activation.future,
          ),
        );
        await tester.pumpAndSettle();
        await _openFirstTab(tester);
        _launcher(tester).onActionResult!({'type': type, 'chatId': 'chat-a'});
        await tester.pumpAndSettle();
        expect(activated, ['chat-a']);
        expect(ChatMessageLookupRequests.requests.value, isNull);
        activation.complete();
        await tester.pumpAndSettle();
        final request = ChatMessageLookupRequests.requests.value!;
        expect(request.chatId, 'chat-a');
        expect(request.favoritesOnly, type == 'toolpkg.chat.viewFavorites');
        ChatMessageLookupRequests.consume(request);
        expect(bridge.historyReads, 1);
        expect(bridge.catalogReads, 2);
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets(
    'detached windows validate current metadata without activating the chat',
    (tester) async {
      final bridge = _registry();
      final activated = <String>[];
      final opened = <core.ChatHistoryListItem>[];
      await tester.pumpWidget(
        _host(
          bridge,
          onActivate: activated.add,
          onOpenChatInWindow: (chat) async {
            opened.add(chat);
          },
        ),
      );
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      expect(_launcher(tester).initialState['chatSidebarCapabilities'], {
        'openInWindow': true,
      });
      bridge.chats[0] = _chat('chat-a', title: 'Fresh window title');
      _launcher(tester).onActionResult!({
        'type': 'toolpkg.chat.openInWindow',
        'chatId': 'chat-a',
      });
      await tester.pumpAndSettle();
      expect(opened.single.title, 'Fresh window title');
      expect(opened.single.id, 'chat-a');
      expect(activated, isEmpty);
      expect(bridge.historyReads, 1);
      expect(bridge.catalogReads, 2);
    },
  );

  testWidgets(
    'detached-window actions reject unsupported hosts and missing chats',
    (tester) async {
      final bridge = _registry();
      final clients = GeneratedCoreProxyClients(bridge);
      final opened = <core.ChatHistoryListItem>[];
      await tester.pumpWidget(_host(bridge, clients: clients));
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      expect(_launcher(tester).initialState['chatSidebarCapabilities'], {
        'openInWindow': false,
      });
      _launcher(tester).onActionResult!({
        'type': 'toolpkg.chat.openInWindow',
        'chatId': 'chat-a',
      });
      await tester.pumpAndSettle();
      expect(
        find.textContaining('Detached chat windows are not available'),
        findsOneWidget,
      );
      expect(bridge.historyReads, 0);
      await tester.pumpWidget(
        _host(
          bridge,
          clients: clients,
          onOpenChatInWindow: (chat) async {
            opened.add(chat);
          },
        ),
      );
      await tester.pumpAndSettle();
      expect(_launcher(tester).initialState['chatSidebarCapabilities'], {
        'openInWindow': true,
      });
      _launcher(tester).onActionResult!({
        'type': 'toolpkg.chat.openInWindow',
        'chatId': 'missing-chat',
      });
      await tester.pumpAndSettle();
      expect(opened, isEmpty);
      expect(
        find.textContaining('conversation does not exist'),
        findsOneWidget,
      );
    },
  );

  testWidgets(
    'leaving the sidebar tab while validating a window request does not open a window',
    (tester) async {
      final bridge = _registry();
      final gate = Completer<void>();
      final opened = <core.ChatHistoryListItem>[];
      await tester.pumpWidget(
        _host(
          bridge,
          onOpenChatInWindow: (chat) async {
            opened.add(chat);
          },
        ),
      );
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      bridge.nextHistoryRead = gate.future;
      _launcher(tester).onActionResult!({
        'type': 'toolpkg.chat.openInWindow',
        'chatId': 'chat-a',
      });
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('chat-sidebar-workspace-tab')),
      );
      await tester.pumpAndSettle();
      gate.complete();
      await tester.pumpAndSettle();
      expect(opened, isEmpty);
      expect(find.textContaining('selection changed'), findsOneWidget);
    },
  );

  testWidgets(
    'drawer only supplies an active chat to plugin tabs on the chat route',
    (tester) async {
      final bridge = _registry();
      bridge.preferences[_tabPreference] = chatSidebarTabIdentity(
        'owner.first',
        'history',
      );
      Future<void> showRoute(String route) async {
        await tester.pumpWidget(
          _nativeDrawer(
            bridge,
            expanded: true,
            currentChatId: 'chat-a',
            histories: [_chat('chat-a')],
            selectedRouteId: route,
            onActivated: () {},
          ),
        );
        await tester.pumpAndSettle();
      }

      final chatRoute = ScreenRouteRegistry.routeIdOf(
        ScreenRouteRegistry.aiChat,
      );
      await showRoute(chatRoute);
      final element = tester.element(find.byType(ToolPkgUiLauncherScreen));
      expect(
        (_launcher(tester).initialState['chatSidebar'] as Map)['currentChatId'],
        'chat-a',
      );
      await showRoute(
        ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.settings),
      );
      expect(
        tester.element(find.byType(ToolPkgUiLauncherScreen)),
        same(element),
      );
      expect(
        (bridge.renderedStates.last['chatSidebar'] as Map)['currentChatId'],
        isNull,
      );
      await showRoute(chatRoute);
      expect(
        (bridge.renderedStates.last['chatSidebar'] as Map)['currentChatId'],
        'chat-a',
      );
    },
  );

  testWidgets(
    'live generic state updates preserve the embedded launcher instance',
    (tester) async {
      final bridge = _registry();
      final clients = GeneratedCoreProxyClients(bridge);
      await tester.pumpWidget(_host(bridge, clients: clients));
      await tester.pumpAndSettle();
      await _openFirstTab(tester);
      final oldElement = tester.element(find.byType(ToolPkgUiLauncherScreen));
      final initialCommand = bridge.compose.commands.lastWhere(
        (command) => command.operation == 'render',
      );
      expect(initialCommand.runtimeOptions['state'], isA<Map>());
      expect(initialCommand.runtimeOptions['memo'], isA<Map>());
      final commandBoundary = bridge.compose.commands.length;
      final chat = _chat('chat-b');
      await tester.pumpWidget(
        _host(
          bridge,
          clients: clients,
          chats: [chat],
          currentChatId: 'chat-b',
          streamingChatIds: {'chat-b'},
        ),
      );
      await tester.pumpAndSettle();
      expect(
        tester.element(find.byType(ToolPkgUiLauncherScreen)),
        same(oldElement),
      );
      expect(_launcher(tester).initialState['input'], _input('owner.first'));
      expect(_launcher(tester).initialState['chatSidebar'], {
        'chats': [chatSidebarSummary(chat)],
        'currentChatId': 'chat-b',
        'activeStreamingChatIds': ['chat-b'],
      });
      expect(
        bridge.renderedStates.last['chatSidebar'],
        _launcher(tester).initialState['chatSidebar'],
      );
      final laterCommands = bridge.compose.commands.skip(commandBoundary);
      expect(laterCommands, isNotEmpty);
      for (final command in laterCommands) {
        expect(command.runtimeOptions.containsKey('state'), isFalse);
        expect(command.runtimeOptions.containsKey('memo'), isFalse);
      }
      expect(
        laterCommands
            .singleWhere((command) => command.operation == 'render')
            .runtimeOptions['__operit_update_inputs'],
        isTrue,
      );
    },
  );

  testWidgets(
    'peer preference changes select registered routes without rebuilding the catalog',
    (tester) async {
      final bridge = _registry();
      await tester.pumpWidget(_host(bridge));
      await tester.pumpAndSettle();
      final initialReads = bridge.catalogReads;
      bridge.commitPreferences({
        _tabPreference: chatSidebarTabIdentity('owner.second', 'history'),
      });
      await tester.pumpAndSettle();
      expect(_launcher(tester).plugin.packageName, 'owner.second');
      expect(bridge.catalogReads, initialReads);
    },
  );

  testWidgets(
    'cross-owner and duplicate routes are not rendered as valid tabs',
    (tester) async {
      final bridge = _registry();
      bridge.preferences[_tabPreference] = chatSidebarTabIdentity(
        'owner.first',
        'history',
      );
      bridge.routes.removeWhere(
        (route) => route.containerPackageName == 'owner.first',
      );
      await tester.pumpWidget(_host(bridge));
      await tester.pumpAndSettle();
      expect(
        find.textContaining('one exact registered Compose route'),
        findsOneWidget,
      );
      expect(find.byType(ToolPkgUiLauncherScreen), findsNothing);
      bridge.routes.addAll([_route('owner.first'), _route('owner.first')]);
      ToolPkgCatalogChangeBus.notifyCatalogChanged();
      await tester.pumpAndSettle();
      expect(
        find.textContaining('one exact registered Compose route'),
        findsOneWidget,
      );
      expect(find.byType(ToolPkgUiLauncherScreen), findsNothing);
    },
  );
  for (final width in <double>[320, 520]) {
    testWidgets(
      'flat workspace preview expands its conversation list at width $width',
      (tester) async {
        await tester.binding.setSurfaceSize(Size(width, 800));
        addTearDown(() => tester.binding.setSurfaceSize(null));
        final bridge = _registry();
        final histories = List.generate(
          6,
          (index) => core.ChatHistoryListItem.fromJson({
            ..._chat('preview-$index').toJson(),
            'pinned': false,
          }),
        );
        await tester.pumpWidget(
          _nativeDrawer(
            bridge,
            expanded: true,
            currentChatId: null,
            histories: histories,
            onActivated: () {},
          ),
        );
        await tester.pumpAndSettle();
        final preview = find.byKey(
          const ValueKey('history-limit:workspace:workspace-a'),
        );
        expect(
          find.byKey(
            const ValueKey(
              'workspace-group:workspace:workspace-a::group:legacy-native-folder',
            ),
          ),
          findsNothing,
        );
        expect(find.text('展开更多 2'), findsOneWidget);

        await tester.tap(find.text('展开更多 2'));
        await tester.pumpAndSettle();
        expect(find.text('Title preview-5'), findsOneWidget);
        await tester.tap(
          find.descendant(
            of: preview,
            matching: find.byIcon(Icons.expand_less),
          ),
        );
        await tester.pumpAndSettle();
        expect(find.text('Title preview-5'), findsNothing);
        expect(find.text('展开更多 2'), findsOneWidget);
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets(
    'bound workspace chats are flat while unbound chats retain groups',
    (tester) async {
      final histories = <core.ChatHistoryListItem>[
        _chat('bound-grouped', group: 'Project Folder'),
        _chat('bound-ungrouped', group: null),
        _chat('unbound-grouped', workspaceId: null, group: 'Personal Folder'),
        _chat('unbound-ungrouped', workspaceId: null, group: null),
      ];
      final bridge = _registry(chats: histories);
      await tester.pumpWidget(
        _nativeDrawer(
          bridge,
          expanded: true,
          currentChatId: null,
          histories: histories,
          onActivated: () {},
        ),
      );
      await tester.pumpAndSettle();

      expect(
        find.byKey(
          const ValueKey(
            'workspace-group:workspace:workspace-a::group:Project Folder',
          ),
        ),
        findsNothing,
      );
      expect(
        find.byKey(
          const ValueKey(
            'workspace-group:workspace:unbound::group:Personal Folder',
          ),
        ),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('workspace-group:workspace:unbound')),
        findsOneWidget,
      );
      for (final title in <String>[
        'Title bound-grouped',
        'Title bound-ungrouped',
        'Title unbound-grouped',
        'Title unbound-ungrouped',
      ]) {
        expect(find.text(title), findsOneWidget);
      }
      expect(find.text('未分组'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  for (final expanded in <bool>[true, false]) {
    for (final source in <String?>[
      'chat-a',
      'chat-b',
      'ungrouped',
      'child',
      'cross-workspace-child',
      'missing-chat',
      null,
    ]) {
      testWidgets(
        '${expanded ? 'expanded' : 'collapsed'} native create inherits only an unbound visible group for $source',
        (tester) async {
          final bridge = _registry();
          var activations = 0;
          await tester.pumpWidget(
            _nativeDrawer(
              bridge,
              expanded: expanded,
              currentChatId: source,
              histories: [
                _chat('other-chat', workspaceId: 'workspace-other'),
                _chat('chat-a'),
                _chat('chat-b', workspaceId: null),
                _chat('ungrouped', group: null),
                _chat(
                  'child',
                  parentChatId: 'chat-a',
                  group: 'stale-child-group',
                ),
                _chat(
                  'cross-workspace-child',
                  parentChatId: 'other-chat',
                  group: 'local-group',
                ),
              ],
              onActivated: () => activations++,
            ),
          );
          await tester.pumpAndSettle();
          await tester.tap(
            expanded
                ? find.byKey(const ValueKey('workspace-create-chat'))
                : find.byIcon(Icons.add_comment_outlined),
          );
          await tester.pumpAndSettle();
          final request = bridge.calls.singleWhere(
            (call) => call.methodName == 'createNewChat',
          );
          final grouped = <String>{'chat-b'}.contains(source);
          expect(request.args, {
            'setAsCurrentChat': !grouped,
            'sourceChatId': null,
            'parentChatId': null,
            'workspaceId':
                <String>{
                  'chat-a',
                  'ungrouped',
                  'child',
                  'cross-workspace-child',
                }.contains(source)
                ? 'workspace-a'
                : null,
            'input': null,
          });
          final creationCalls = bridge.calls
              .where(
                (call) => <String>{
                  'createNewChat',
                  'updateChatGroups',
                  'switchChat',
                }.contains(call.methodName),
              )
              .toList();
          expect(
            creationCalls.map((call) => call.methodName),
            grouped
                ? ['createNewChat', 'updateChatGroups', 'switchChat']
                : ['createNewChat'],
          );
          if (grouped) {
            expect(creationCalls[1].args, {
              'chatIds': ['new-chat-id'],
              'groupName': source == 'cross-workspace-child'
                  ? 'local-group'
                  : 'legacy-native-folder',
            });
            expect(creationCalls[2].args, {'chatId': 'new-chat-id'});
          }
          expect(activations, 1);
          expect(newChatIntroArmed.value, isTrue);
          expect(
            bridge.calls.where(
              (call) => call.methodName == 'chatConfiguration',
            ),
            isEmpty,
          );
        },
      );
    }
    testWidgets(
      '${expanded ? 'expanded' : 'collapsed'} creation error neither activates nor arms intro',
      (tester) async {
        final bridge = _registry();
        bridge.createError = StateError('Authoritative create failure');
        var activations = 0;
        await tester.pumpWidget(
          _nativeDrawer(
            bridge,
            expanded: expanded,
            currentChatId: 'chat-a',
            onActivated: () => activations++,
          ),
        );
        await tester.pumpAndSettle();
        await tester.tap(
          expanded
              ? find.byKey(const ValueKey('workspace-create-chat'))
              : find.byIcon(Icons.add_comment_outlined),
        );
        await tester.pumpAndSettle();
        expect(activations, 0);
        expect(newChatIntroArmed.value, isFalse);
        expect(
          find.textContaining('Authoritative create failure'),
          findsWidgets,
        );
        // Corner notices own process-wide timers beyond the drawer's lifecycle.
        AppToastController.instance.reset();
      },
    );
  }

  testWidgets('collapsed create delegates empty draft replacement to the core', (
    tester,
  ) async {
    final emptyChats = [
      _chat('chat-a', title: '', workspaceId: null, messageCount: 0),
      _chat('chat-b', workspaceId: null, messageCount: 3),
    ];
    final bridge = _registry(chats: emptyChats);
    var activations = 0;
    await tester.pumpWidget(
      _nativeDrawer(
        bridge,
        expanded: false,
        currentChatId: 'chat-a',
        histories: emptyChats,
        onActivated: () => activations++,
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byIcon(Icons.add_comment_outlined));
    await tester.pumpAndSettle();
    // The core owns draft deletion and fresh IDs for every new-chat entry point.
    expect(
      bridge.calls.where((call) => call.methodName == 'createNewChat'),
      hasLength(1),
    );
    expect(activations, 1);
    expect(newChatIntroArmed.value, isTrue);
  });

  test('new chat checks the selected plugin runtime and owning route', () async {
    final bridge = _registry();
    final tabId = chatSidebarTabIdentity('owner.first', 'history');
    bridge.preferences[_tabPreference] = tabId;

    /// Resolves the destination for the same chat as local registrations change.
    Future<({String? workspaceId, String? groupName})> location() =>
        sidebarNewChatLocation(
          clients: GeneratedCoreProxyClients(bridge),
          histories: bridge.chats,
          currentChatId: 'chat-a',
        );

    bridge.disabledOwners.add('owner.first');
    expect(await location(), (workspaceId: 'workspace-a', groupName: null));
    expect(bridge.preferences[_tabPreference], tabId);

    bridge.disabledOwners.remove('owner.first');
    bridge.routes.removeWhere(
      (route) => route.containerPackageName == 'owner.first',
    );
    await expectLater(
      location(),
      throwsA(
        isA<StateError>().having(
          (error) => error.message,
          'message',
          contains('one exact registered Compose route'),
        ),
      ),
    );
  });

  testWidgets(
    'collapsed creation respects the available tab and committed changes',
    (tester) async {
      final bridge = _registry();
      bridge.preferences[_tabPreference] = chatSidebarTabIdentity(
        'owner.first',
        'history',
      );
      await tester.pumpWidget(
        _nativeDrawer(
          bridge,
          expanded: false,
          currentChatId: 'chat-a',
          histories: [_chat('chat-a')],
          onActivated: () {},
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byIcon(Icons.add_comment_outlined));
      await tester.pumpAndSettle();
      final tab = bridge.entries.removeAt(0);
      await tester.tap(find.byIcon(Icons.add_comment_outlined));
      await tester.pumpAndSettle();
      bridge.entries.insert(0, tab);
      bridge.commitPreferences({
        _tabPreference: UserPreferencesManager.CHAT_SIDEBAR_WORKSPACE_TAB,
      });
      await tester.tap(find.byIcon(Icons.add_comment_outlined));
      await tester.pumpAndSettle();
      final requests = bridge.calls
          .where((call) => call.methodName == 'createNewChat')
          .toList();
      expect(requests.map((call) => (call.args as Map)['workspaceId']), [
        null,
        'workspace-a',
        'workspace-a',
      ]);
      expect(
        requests.map((call) => (call.args as Map)['setAsCurrentChat']),
        everyElement(isTrue),
      );
      expect(
        bridge.calls.where((call) => call.methodName == 'updateChatGroups'),
        isEmpty,
      );
    },
  );

  testWidgets(
    'native row reordering uses only the approved generic canonical order arguments',
    (tester) async {
      final bridge = _registry();
      final first = _chat('chat-a');
      final second = _chat('chat-b');
      await tester.pumpWidget(
        _nativeDrawer(
          bridge,
          expanded: true,
          currentChatId: null,
          histories: [first, second],
          onActivated: () {},
        ),
      );
      await tester.pumpAndSettle();
      final target = tester
          .widgetList<ConversationDrawerItem>(
            find.byType(ConversationDrawerItem),
          )
          .singleWhere((row) => row.history.id == second.id);
      target.onMoveTo(first);
      await tester.pumpAndSettle();
      final request = bridge.calls.singleWhere(
        (call) => call.methodName == 'updateChatOrder',
      );
      final args = request.args as Map;
      expect(args.keys.toSet(), {'reorderedHistories', 'movedItem'});
      expect(
        (args['reorderedHistories'] as List).map((item) => (item as Map)['id']),
        ['chat-b', 'chat-a'],
      );
      expect((args['movedItem'] as Map)['id'], 'chat-a');
    },
  );
}

/// Mounts the real expanded or collapsed native sidebar without a production host bootstrap.
Widget _nativeDrawer(
  _SidebarRegistryBridge bridge, {
  required bool expanded,
  required String? currentChatId,
  required VoidCallback onActivated,
  List<core.ChatHistoryListItem> histories = const [],
  List<NavigationEntrySpec> pluginEntries = const [],
  List<NavigationEntrySpec> navigationEntries = const [],
  ValueChanged<NavigationEntrySpec>? onNavigationEntrySelected,
  String? selectedRouteId,
}) => OperitTheme(
  initialThemePreferenceSnapshot:
      UserPreferencesManager.defaultThemePreferenceSnapshot,
  initialThemeIsReady: false,
  unconfiguredChildEnabled: true,
  hostInteractionHostsEnabled: false,
  child: Scaffold(
    body: SizedBox(
      width: 420,
      child: expanded
          ? DrawerContent(
              navigationEntries: navigationEntries,
              pluginEntries: pluginEntries,
              selectedRouteId:
                  selectedRouteId ??
                  ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.aiChat),
              appearance: _appearance,
              histories: histories,
              activeStreamingChatIds: const {},
              currentChatId: currentChatId,
              errorMessage: null,
              loading: false,
              bridge: bridge,
              onNavigationEntrySelected: onNavigationEntrySelected ?? (_) {},
              onConversationActivated: onActivated,
            )
          : CollapsedDrawerContent(
              navigationEntries: [
                ...navigationEntries,
                const NavigationEntrySpec(
                  entryId: 'main.ai_chat',
                  routeId: 'native-chat',
                  surface: NavigationSurface.mainSidebarAi,
                  title: 'Chat',
                  icon: Icons.chat,
                ),
                const NavigationEntrySpec(
                  entryId: 'main.package_manager',
                  routeId: 'native-packages',
                  surface: NavigationSurface.mainSidebarAi,
                  title: 'Packages',
                  icon: Icons.extension,
                ),
                const NavigationEntrySpec(
                  entryId: 'main.settings',
                  routeId: 'native-settings',
                  surface: NavigationSurface.mainSidebarAi,
                  title: 'Settings',
                  icon: Icons.settings,
                ),
              ],
              pluginEntries: pluginEntries,
              selectedRouteId:
                  selectedRouteId ??
                  ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.aiChat),
              appearance: _appearance,
              currentChatId: currentChatId,
              histories: histories,
              bridge: bridge,
              onNavigationEntrySelected: onNavigationEntrySelected ?? (_) {},
              onConversationNavigationPressed: onActivated,
              onConversationActivated: onActivated,
            ),
    ),
  ),
);

const _appearance = NavigationDrawerAppearance(
  containerColor: Colors.white,
  titleColor: Colors.black,
  statusAvailableColor: Colors.blue,
  itemColor: Colors.black87,
  buttonContainerColor: Colors.white70,
  selectedContainerColor: Colors.blue,
  selectedContentColor: Colors.white,
  dividerColor: Colors.black12,
  transparentSurfaceEnabled: false,
);

/// Mounts the production tab host with authoritative generated clients and no modal.
Widget _host(
  _SidebarRegistryBridge bridge, {
  GeneratedCoreProxyClients? clients,
  List<core.ChatHistoryListItem>? chats,
  String? currentChatId = 'chat-a',
  Set<String> streamingChatIds = const {'chat-a'},
  void Function(String)? onActivate,
  Future<void> Function(String)? onActivateAsync,
  Widget Function(BuildContext, Widget)? workspaceWithTabsBuilder,
  Widget? pluginFooter,
  Future<void> Function(core.ChatHistoryListItem)? onOpenChatInWindow,
}) => OperitTheme(
  initialThemePreferenceSnapshot:
      UserPreferencesManager.defaultThemePreferenceSnapshot,
  initialThemeIsReady: false,
  unconfiguredChildEnabled: true,
  hostInteractionHostsEnabled: false,
  child: MaterialApp(
    locale: const Locale('zh'),
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    supportedLocales: AppLocalizations.supportedLocales,
    home: Scaffold(
      body: SizedBox(
        width: 520,
        child: ChatSidebarTabHost(
          clients: clients ?? GeneratedCoreProxyClients(bridge),
          chats: chats ?? [_chat('chat-a')],
          currentChatId: currentChatId,
          activeStreamingChatIds: streamingChatIds,
          workspaceWithTabsBuilder: workspaceWithTabsBuilder,
          pluginFooter: pluginFooter,
          onOpenChatInWindow: onOpenChatInWindow,
          workspaceBuilder: (_) =>
              const Text('Native workspace', key: _workspaceKey),
          onActivateChat: (chatId) async {
            onActivate?.call(chatId);
            if (onActivateAsync != null) {
              await onActivateAsync(chatId);
            }
          },
        ),
      ),
    ),
  ),
);

/// Selects a real registered chip before dispatching any Compose action.
Future<void> _openFirstTab(WidgetTester tester) async {
  await tester.tap(find.byKey(_tabKey('owner.first')));
  await tester.pumpAndSettle();
}

/// Reads the actual embedded launcher after registry and preference resolution.
ToolPkgUiLauncherScreen _launcher(WidgetTester tester) => tester
    .widget<ToolPkgUiLauncherScreen>(find.byType(ToolPkgUiLauncherScreen));

/// Matches the collision-safe identity of the actual registered navigation item.
ValueKey<String> _tabKey(String owner) =>
    ValueKey('chat-sidebar-tab:${chatSidebarTabIdentity(owner, 'history')}');

/// Creates explicit registry fixtures for two unrelated packages and a toolbox entry.
_SidebarRegistryBridge _registry({List<core.ChatHistoryListItem>? chats}) =>
    _SidebarRegistryBridge(
      entries: [
        _entry('owner.first'),
        _entry('owner.second'),
        _entry('owner.toolbox', surface: 'toolbox'),
      ],
      routes: [_route('owner.first'), _route('owner.second')],
      chats: chats ?? [_chat('chat-a')],
    );

/// Supplies nested plugin input that the host must never decode into native modes.
Object _input(String owner) => {
  'view': 'plugin-owned-view',
  'selection': [
    owner,
    null,
    {'mode': 'opaque', 'card': 'not-a-host-field'},
  ],
};

/// Builds real NavigationEntry metadata using the shared surface registration model.
core.ToolPkgNavigationEntry _entry(
  String owner, {
  String surface = 'chat_sidebar_tabs',
}) => core.ToolPkgNavigationEntry(
  containerPackageName: owner,
  toolPkgId: owner,
  entryId: 'history',
  routeId: 'history-route',
  params: _input(owner),
  surface: surface,
  title: surface == 'toolbox' ? 'Toolbox entry' : 'History $owner',
  description: '',
  action: null,
  icon: 'chat',
  order: owner == 'owner.first' ? 1 : 2,
);

/// Resolves the same route ID independently in each owning package namespace.
core.ToolPkgUiRoute _route(String owner) => core.ToolPkgUiRoute(
  containerPackageName: owner,
  toolPkgId: owner,
  routeId: 'history-route',
  uiModuleId: 'history-route',
  runtime: 'compose_dsl',
  screen: 'ui/history.js',
  title: 'History $owner',
  description: '',
  moduleSpec: const {},
  keepAlive: false,
);

/// Decodes the generated canonical DTO while proving legacy metadata never enters tab state.
core.ChatHistoryListItem _chat(
  String id, {
  String? title,
  String? workspaceId = 'workspace-a',
  int messageCount = 1,
  String? group = 'legacy-native-folder',
  String? parentChatId,
}) => core.ChatHistoryListItem.fromJson({
  'id': id,
  'title': title ?? 'Title $id',
  'updatedAt': '2026-10-08T12:00:00Z',
  'displayOrder': 3,
  'messageCount': messageCount,
  'workspaceId': workspaceId,
  'workspaceName': workspaceId == null ? null : 'Workspace A',
  'locked': true,
  'pinned': true,
  'group': group,
  'parentChatId': parentChatId,
  'characterCardName': 'legacy-card-not-forwarded',
  'characterGroupId': 'legacy-subject-not-forwarded',
});

/// Exercises generated catalog, preference, watch, and Compose render codecs.
class _SidebarRegistryBridge extends OperitRuntimeBridge {
  /// Requires an explicit registry and canonical chat snapshot for each test.
  _SidebarRegistryBridge({
    required this.entries,
    required this.routes,
    required this.chats,
  });

  late final compose = ComposeSessionFixture(
    render: (state) {
      renderedStates.add(Map<String, Object?>.from(state));
      final tree = Map<String, Object?>.from(
        (jsonDecode(_render(state)) as Map)['tree'] as Map,
      );
      if (lazyContent) tree['type'] = 'LazyColumn';
      for (var index = 0; index < extraRows; index++) {
        (tree['children'] as List).add({
          'type': 'Text',
          'props': {'text': 'Sidebar row $index'},
          'children': <Object?>[],
          'slots': <String, Object?>{},
        });
      }
      return tree;
    },
    action: _action,
  );

  final List<core.ToolPkgNavigationEntry> entries;
  final List<core.ToolPkgUiRoute> routes;
  final List<core.ChatHistoryListItem> chats;
  final Map<String, String> preferences = {};
  final Map<String, Object?> directoryPreferences = {};
  final List<CoreCallRequest> calls = [];
  final List<Map<String, Object?>> renderedStates = [];
  final Set<String> disabledOwners = {};
  final Map<CoreWatchRequest, StreamController<CoreEvent>> _preferenceWatches =
      {};
  Future<void>? nextHistoryRead;
  Future<void>? nextPreferenceResponse;
  Future<void>? nextActionRead;
  Future<void>? nextCatalogRead;
  Object? createError;
  bool lazyContent = false;
  int extraRows = 0;
  int catalogReads = 0;
  int historyReads = 0;

  /// Publishes a committed canonical preference snapshot through actual watch events.
  void commitPreferences(Map<String, String> values) {
    preferences
      ..clear()
      ..addAll(values);
    for (final entry in _preferenceWatches.entries) {
      entry.value.add(_event(entry.key, Map<String, String>.of(preferences)));
    }
  }

  /// Implements only calls made by the production embedded sidebar and preferences.
  List<Map<String, Object?>> _workspaceValues() {
    final workspaces = <String, Map<String, Object?>>{};
    for (final chat in chats) {
      final id = chat.workspaceId;
      final name = chat.workspaceName;
      if (id == null || name == null) continue;
      workspaces[id] = <String, Object?>{
        'id': id,
        'name': name,
        'folders': <Object?>[],
        'createdAt': 0,
        'updatedAt': 0,
      };
    }
    return workspaces.values.toList(growable: false);
  }

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request);
    final args = request.args as Map<String, Object?>;
    Object? value;
    switch (request.methodName) {
      case 'deviceSpaceTopology':
        value = {
          'currentDeviceId': 'local',
          'connections': [],
          'devices': [],
        };
      case 'getPreferences':
        final fileName = args['fileName'];
        if (fileName == _preferenceFile) {
          value = <String, String>{
            for (final key in (args['keys'] as List).cast<String>())
              if (preferences[key] case final String stored) key: stored,
          };
        } else if (fileName == 'sidebar_dock.preferences.json') {
          value = <String, Object?>{
            for (final key in (args['keys'] as List).cast<String>())
              if (directoryPreferences.containsKey(key))
                key: directoryPreferences[key],
          };
        } else {
          throw StateError('Unexpected preference file: $fileName');
        }
      case 'getPreference':
        expect(args['fileName'], 'sidebar_dock.preferences.json');
        value = directoryPreferences[args['key']];
      case 'setPreference':
        expect(args['fileName'], 'sidebar_dock.preferences.json');
        directoryPreferences[args['key'] as String] = args['value'];
        value = null;
      case 'removePreference':
        expect(args['fileName'], 'sidebar_dock.preferences.json');
        directoryPreferences.remove(args['key']);
        value = null;
      case 'setPreferences':
        expectSync(args['fileName'], _preferenceFile);
        commitPreferences({
          ...preferences,
          ...(args['values'] as Map).cast<String, String>(),
        });
        if (nextPreferenceResponse case final Future<void> pending) {
          nextPreferenceResponse = null;
          await pending;
        }
        value = null;
      case 'listWorkspaces':
        value = _workspaceValues();
      case 'getToolPkgPublicApiOwners':
        value = [
          {
            'containerPackageName': 'owner.first',
            'apiName': ChatSidebarPreparation.api,
          },
        ];
      case 'invokeToolPkgPublicApi':
        value = {
          'entries': [
            {
              'entryId': 'history',
              'data': {'cached': true},
            },
          ],
        };
      case 'getToolPkgNavigationEntries':
        catalogReads += 1;
        if (nextCatalogRead case final Future<void> pending) {
          nextCatalogRead = null;
          await pending;
        }
        value = entries.map((entry) => entry.toJson()).toList();
      case 'getToolPkgUiRoutes':
        expectSync(args['runtime'], 'compose_dsl');
        value = routes.map((route) => route.toJson()).toList();
      case 'getToolPkgContainerRuntime':
        final owner = args['containerPackageName'] as String;
        value = disabledOwners.contains(owner)
            ? null
            : _runtime(owner).toJson();
      case 'createNewChat':
        if (createError case final Object error) throw error;
        value = 'new-chat-id';
      case 'updateChatOrder':
      case 'updateChatGroups':
      case 'switchChat':
        value = null;
      case 'acquireToolPkgExecutionEngine':
      case 'releaseToolPkgExecutionEngine':
        value = null;
      case 'readToolPkgTextResource':
        expect(args['resourcePath'], 'ui/history.js');
        value = 'export default function render() {}';
      case 'openComposeDslSession':
        value = compose.open();
      default:
        throw StateError('Unexpected sidebar call: ${request.methodName}');
    }
    return encodeCoreLink({'Ok': value});
  }

  /// Provides authoritative history snapshots and serialized real Compose action events.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    if (request.propertyName == 'mossTasksFlow') {
      return Stream<CoreEvent>.value(_event(request, const []));
    }
    if (request.propertyName == 'preferencesFlow') {
      final fileName = (request.args as Map)['fileName'];
      if (fileName == 'chat_replies.preferences.json') {
        return Stream.value(_event(request, <String, Object?>{}));
      }
      if (fileName == 'sidebar_dock.preferences.json') {
        return Stream<CoreEvent>.value(
          _event(request, Map<String, Object?>.of(directoryPreferences)),
        );
      }
      expect(fileName, _preferenceFile);
      late final StreamController<CoreEvent> controller;
      controller = StreamController<CoreEvent>(
        onListen: () => controller.add(
          _event(request, Map<String, String>.of(preferences)),
        ),
        onCancel: () => _preferenceWatches.remove(request),
      );
      _preferenceWatches[request] = controller;
      return controller.stream;
    }
    if (request.propertyName == 'allWorkspacesFlow') {
      return Stream<CoreEvent>.value(_event(request, _workspaceValues()));
    }
    if (request.propertyName == 'chatHistoryListItemsFlow') {
      historyReads += 1;
      final gate = nextHistoryRead;
      nextHistoryRead = null;
      return _historyEvents(request, gate);
    }
    if (request.propertyName == 'updates') {
      return compose.updates(request);
    }
    throw StateError('Unexpected sidebar watch: ${request.propertyName}');
  }

  /// Releases deliberately blocked snapshots without substituting stale host chat state.
  Stream<CoreEvent> _historyEvents(
    CoreWatchRequest request,
    Future<void>? gate,
  ) async* {
    await gate;
    yield _event(request, chats.map((chat) => chat.toJson()).toList());
  }

  /// Delivers plugin actions through the retained session result path.
  Future<Object?> _action(Map<String, Object?> state, String actionId) async {
    final gate = nextActionRead;
    nextActionRead = null;
    await gate;
    return switch (actionId) {
      'preview' => {'preview': true},
      'activate' => {'type': 'toolpkg.chat.activate', 'chatId': 'chat-a'},
      'created' => {'type': 'toolpkg.chat.activate', 'chatId': 'chat-created'},
      'missing' => {'type': 'toolpkg.chat.activate', 'chatId': 'missing-chat'},
      'malformed' => {'type': 'toolpkg.chat.activate', 'chatId': ''},
      _ => throw StateError('Unexpected sidebar action: $actionId'),
    };
  }

  /// Submits only production Compose session commands.
  @override
  Future<CorePushSink> push(CorePushRequest request) => compose.submit(request);

  /// Rejects snapshot API calls because production consumers use generated watch streams.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw StateError('Unexpected sidebar snapshot');
}

/// Encodes a generated-client-compatible committed Core watch value.
CoreEvent _event(CoreWatchRequest request, Object? value) => CoreEvent.raw(
  requestId: request.requestId,
  target: request.target,
  propertyName: request.propertyName,
  kind: 'Changed',
  valueBytes: encodeCoreLink(value),
  decodeValue: decodeCoreLink<Object?>,
);

/// Renders interactive DSL nodes without bypassing production action dispatch.
String _render(Map<String, Object?> state, {Object? result}) => jsonEncode({
  'tree': {
    'type': 'Column',
    'props': {},
    'children': [
      for (final entry in const {
        'preview': 'Preview only',
        'activate': 'Activate current',
        'created': 'Activate newly created',
        'missing': 'Activate missing',
        'malformed': 'Malformed activation',
      }.entries)
        {
          'type': 'Button',
          'props': {
            'text': entry.value,
            'onClick': {'__actionId': entry.key},
          },
          'children': <Object?>[],
          'slots': <String, Object?>{},
        },
    ],
    'slots': <String, Object?>{},
  },
  'state': state,
  'memo': <String, Object?>{},
  'actionResult': result,
});

/// Supplies complete real runtime metadata for the registered embedded Compose route.
core.ToolPkgContainerRuntime _runtime(String owner) =>
    core.ToolPkgContainerRuntime(
      suspends: const [],
      optionalRequires: const [],
      messageStreamTransforms: const [],
      messageTransformHooks: const [],
      chatLifecycleHooks: const [],
      packageName: owner,
      displayName: const core.LocalizedText(
        values: {'default': 'Sidebar test package'},
      ),
      description: const core.LocalizedText(
        values: {'default': 'Registry fixture'},
      ),
      version: '1.0.0',
      apiVersion: '2.0.0',
      publicApi: null,
      publicApis: const [],
      requires: const [],
      dependencyIssues: const [],
      manifestExtensions: const {},
      author: const ['Operit'],
      mainEntry: 'dist/main.js',
      themes: const [],
      license: null,
      sourceType: core.ToolPkgSourceType.externalValue,
      sourcePath: 'test',
      subpackages: const [],
      resources: const [],
      wasmModules: const [],
      workflowTemplates: const [],
      workspaceTemplates: const [],
      uiModules: const [],
      uiRoutes: const [
        core.ToolPkgUiRouteRuntime(
          id: 'history-route',
          routeId: 'history-route',
          runtime: 'compose_dsl',
          screenExport: null,
          screen: 'ui/history.js',
          title: core.LocalizedText(values: {'default': 'History'}),
          keepAlive: false,
        ),
      ],
      chatComposerSlots: const [],
      navigationEntries: const [],
      desktopWidgets: const [],
      appLifecycleHooks: const [],
      messageProcessingPlugins: const [],
      xmlRenderPlugins: const [],
      inputMenuTogglePlugins: const [],
      chatInputHooks: const [],
      chatViewHooks: const [],
      chatMessageHooks: const [],
      chatResponseHooks: const [],
      chatMessageMenuItems: const [],
      chatRuntimeHooks: const [],
      hostEventHooks: const [],
      toolLifecycleHooks: const [],
      toolPermissionHooks: const [],
      networkTlsProfiles: false,
      promptInputHooks: const [],
      promptHistoryHooks: const [],
      promptEstimateHistoryHooks: const [],
      systemPromptComposeHooks: const [],
      toolPromptComposeHooks: const [],
      promptFinalizeHooks: const [],
      promptEstimateFinalizeHooks: const [],
      summaryGenerateHooks: const [],
      coreCommands: const [],
      aiProviders: const [],
      manifestExtensionHandlers: const [],
      logoResource: null,
      marketOrigin: null,
    );

Future<void> _flushPreparation() async {
  for (var i = 0; i < 8; i++) {
    await Future<void>.delayed(Duration.zero);
  }
}

core.ChatHistoryListItem _preparationChat(String id) =>
    core.ChatHistoryListItem(
      parentChatId: null,
      id: id,
      title: id,
      updatedAt: '1',
      displayOrder: 0,
      messageCount: 0,
      workspaceId: null,
      workspaceName: null,
      locked: false,
      pinned: false,
      group: null,
    );

class _PreparationBridge extends OperitRuntimeBridge {
  final calls = <String>[];
  final responses = <Future<Object?>>[];
  List<String> owners = ['plugin.one'];
  int invocations = 0;

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request.methodName);
    final args = request.args as Map;
    Object? result;
    switch (request.methodName) {
      case 'getToolPkgPublicApiOwners':
        expect(args['apiName'], ChatSidebarPreparation.api);
        result = owners
            .map(
              (owner) => {
                'containerPackageName': owner,
                'apiName': ChatSidebarPreparation.api,
              },
            )
            .toList();
      case 'invokeToolPkgPublicApi':
        invocations++;
        expect(args['methodName'], ChatSidebarPreparation.api);
        result = responses.isEmpty
            ? {
                'entries': [
                  {
                    'entryId': 'roles',
                    'data': {'seed': args['packageName']},
                  },
                ],
              }
            : await responses.removeAt(0);
      default:
        throw StateError('Preloading must not perform ${request.methodName}');
    }
    return encodeCoreLink({'Ok': result});
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw StateError('No Compose session allowed');
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw StateError('Unexpected watch');
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      throw StateError('Unexpected watch');
}

/// Exercises the real desktop layout with a selected registered role tab.
Widget _tabletSidebar(
  _SidebarRegistryBridge bridge,
  ValueNotifier<bool> expanded,
  ValueNotifier<DrawerConversationState> conversations, {
  Widget content = const Text('Desktop content'),
  ValueNotifier<String>? selectedRoute,
}) => OperitTheme(
  initialThemePreferenceSnapshot:
      UserPreferencesManager.defaultThemePreferenceSnapshot,
  initialThemeIsReady: false,
  unconfiguredChildEnabled: true,
  hostInteractionHostsEnabled: false,
  child: MaterialApp(
    locale: const Locale('zh'),
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    supportedLocales: AppLocalizations.supportedLocales,
    home: Scaffold(
      body: AnimatedBuilder(
        animation: Listenable.merge([expanded, ?selectedRoute]),
        builder: (_, _) => TabletLayout(
          bridge: bridge,
          content: content,
          navigationEntries: [
            if (selectedRoute?.value == ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.moss))
              ScreenRouteRegistry.mainSidebarEntries(
                lookupAppLocalizations(const Locale('en')),
              ).singleWhere((entry) => entry.entryId == ScreenRouteRegistry.mossEntryId),
            const NavigationEntrySpec(
              entryId: 'main.ai_chat',
              routeId: 'native-chat',
              surface: NavigationSurface.mainSidebarAi,
              title: 'Chat',
              icon: Icons.chat,
            ),
            const NavigationEntrySpec(
              entryId: 'main.package_manager',
              routeId: 'native-packages',
              surface: NavigationSurface.mainSidebarSystem,
              title: 'Packages',
              icon: Icons.extension,
            ),
            const NavigationEntrySpec(
              entryId: 'main.settings',
              routeId: 'native-settings',
              surface: NavigationSurface.mainSidebarSystem,
              title: 'Settings',
              icon: Icons.settings,
            ),
          ],
          pluginSidebarEntries: const [],
          selectedRouteId:
              selectedRoute?.value ??
              ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.aiChat),
          drawerConversationState: conversations,
          isTabletSidebarExpanded: expanded.value,
          sidebarState: NavigationSidebarState(),
          collapsedTabletSidebarWidth: 56,
          onExpandSidebar: () => expanded.value = true,
          onCollapseSidebar: () => expanded.value = false,
          onNavigationEntrySelected: (entry) {
            selectedRoute?.value = entry.entryId == 'main.settings'
                ? ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.settings)
                : entry.routeId;
          },
          onConversationActivated: () {
            selectedRoute?.value = ScreenRouteRegistry.routeIdOf(
              ScreenRouteRegistry.aiChat,
            );
          },
        ),
      ),
    ),
  ),
);
