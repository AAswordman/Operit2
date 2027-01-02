import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/features/packages/components/StoreVisuals.dart';
import 'package:operit2/ui/features/packages/components/StoreCards.dart';
import 'package:operit2/ui/features/packages/components/StoreOfficialExtensionRow.dart';
import 'package:operit2/ui/features/packages/model/ExtensionCatalogController.dart';
import 'package:operit2/ui/features/packages/model/ToolPkgDependencyGraph.dart';
import 'package:operit2/ui/features/packages/components/ExtensionAvatar.dart';
import 'package:operit2/ui/features/packages/components/ToolPkgDependencyTree.dart';
import 'package:operit2/ui/features/packages/screens/StoreBrowseScreen.dart';
import 'package:operit2/ui/features/packages/screens/MarketPane.dart';
import 'package:operit2/ui/features/packages/screens/OfficialExtensionsScreen.dart';
import 'package:operit2/ui/features/packages/market/MarketStatsSupport.dart';
import 'package:operit2/ui/features/packages/screens/PackageManagerScreen.dart';
import 'package:operit2/ui/features/packages/dialogs/PackageEnvironmentVariablesDialog.dart';
import 'package:operit2/ui/features/packages/dialogs/ToolPkgSubpackageDialog.dart';
import 'package:operit2/ui/features/packages/screens/ExtensionDetailScreen.dart';
import 'package:operit2/ui/main/MainLayoutController.dart';
import 'package:operit2/ui/main/TopBarController.dart';
import 'package:operit2/ui/main/components/AppContent.dart';
import 'package:operit2/ui/main/navigation/AppNavigationModels.dart';
import 'package:operit2/ui/main/navigation/ToolPkgCatalogChangeBus.dart';
import 'package:operit2/ui/main/screens/OperitScreens.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

void main() {
  final binding = TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() {
    // The catalog interaction assertions use the Chinese application labels.
    binding.platformDispatcher.localesTestValue = const [Locale('zh')];
  });
  tearDown(binding.platformDispatcher.clearLocalesTestValue);

  for (final width in [390.0, 1000.0]) {
    for (final animate in [true, false]) {
      testWidgets(
        'official list retains scroll through detail and installation at $width (animation: $animate)',
        (tester) async {
          tester.view.physicalSize = Size(width, 720);
          tester.view.devicePixelRatio = 1;
          addTearDown(tester.view.reset);
          final bridge = _CatalogBridge();
          bridge.bundledCandidates.addAll([
            for (var i = 0; i < 50; i++)
              core_proxy.ExtensionCatalogCandidate(
                id: 'official_$i',
                kind: 'toolpkg',
                displayName: 'Official $i',
                description: 'Offline extension $i',
                version: '1.0.0',
                authors: const ['Operit'],
                category: 'ToolPkg',
                requiredScope: 'device',
                toolCount: 1,
                subpackageCount: 0,
              ),
          ]);
          bridge.onBundledImported = (id) {
            bridge.bundledCandidates.removeWhere((candidate) => candidate.id == id);
            bridge.dependencyEntries.add(
              _entry(id: id, kind: 'toolpkg', source: 'bundled'),
            );
          };
          final clients = GeneratedCoreProxyClients(bridge);
          final topBar = TopBarController();
          final layout = MainLayoutController();
          final router = AppRouterState(RouteEntry(routeId: 'home'));
          addTearDown(topBar.dispose);
          addTearDown(layout.dispose);
          addTearDown(router.dispose);
          addTearDown(AppRouterGateway.clear);
          var navigatingBack = false;

          /// Returns through the same shell back action used by the top bar.
          void back() {
            navigatingBack = true;
            router.pop();
            topBar.clear();
          }

          AppRouterGateway.install(
            handler: (routeId, args, source) {
              navigatingBack = false;
              router.navigate(routeId: routeId, args: args, source: source);
              topBar.clear();
            },
            reset: (routeId, args, source) {
              router.resetTo(
                RouteEntry(routeId: routeId, args: args, source: source),
              );
            },
          );
          router.navigate(routeId: 'native.official_extensions');
          await tester.pumpWidget(
            OperitTheme(
              initialThemePreferenceSnapshot:
                  UserPreferencesManager.defaultThemePreferenceSnapshot,
              initialThemeIsReady: false,
              unconfiguredChildEnabled: true,
              hostInteractionHostsEnabled: false,
              child: MainLayoutScope(
                controller: layout,
                child: TopBarScope(
                  controller: topBar,
                  child: ListenableBuilder(
                    listenable: router,
                    builder: (context, _) {
                      final entry = router.currentEntry;
                      final screen = switch (entry.routeId) {
                        'native.official_extensions' => _OfficialListRoute(
                          clients,
                        ),
                        'native.extension_detail' => _DependencyDetailRoute(
                          id: entry.args['id']! as String,
                          clients: clients,
                        ),
                        'home' => const _CatalogScreen(
                          SizedBox(),
                          inList: true,
                        ),
                        _ => throw StateError(
                          'Unexpected route: ${entry.routeId}',
                        ),
                      };
                      return Scaffold(
                        body: AppContent(
                          routerState: router,
                          currentScreen: screen,
                          currentRouteEntry: entry,
                          currentRouteTitle: screen.title ?? '',
                          useTabletLayout: width >= 600,
                          isTabletSidebarExpanded: false,
                          canGoBack: router.canPop,
                          enableNavigationAnimation: animate,
                          isNavigatingBack: navigatingBack,
                          topBarController: topBar,
                          appBarEntries: const [],
                          onGoBack: back,
                          onNavigationButtonPressed: () {},
                          onAppBarEntrySelected: (_) {},
                        ),
                      );
                    },
                  ),
                ),
              ),
            ),
          );
          await tester.pumpAndSettle();
          final list = find.byType(
            OfficialExtensionsScreen,
            skipOffstage: false,
          );
          final backTooltip = MaterialLocalizations.of(
            tester.element(list),
          ).backButtonTooltip;
          final original = tester.state(list);
          final scrollable = find.descendant(
            of: list,
            matching: find.byType(Scrollable, skipOffstage: false),
            skipOffstage: false,
          );
          final position = tester.state<ScrollableState>(scrollable).position;
          await tester.drag(
            find.byType(CustomScrollView),
            const Offset(0, -1300),
          );
          await tester.pumpAndSettle();
          final offset = position.pixels;
          expect(offset, greaterThan(0));
          final row = find
              .byType(StoreOfficialExtensionRow)
              .hitTestable()
              .at(2);
          final candidate = tester
              .widget<StoreOfficialExtensionRow>(row)
              .candidate;
          bridge.dependencyRuntimes.add(_toolpkgRuntime(id: candidate.id));

          for (final install in [false, true]) {
            await tester.tap(find.text(candidate.displayName));
            await tester.pumpAndSettle();
            expect(router.currentEntry.routeId, 'native.extension_detail');
            expect(list, findsOneWidget);
            expect(tester.state(list), same(original));
            expect(TickerMode.valuesOf(tester.element(list)).enabled, isFalse);
            if (install) {
              await tester.tap(find.text('安装'));
              await tester.pumpAndSettle();
              expect(bridge.imports, [candidate.id]);
            }
            await tester.tap(find.byTooltip(backTooltip));
            await tester.pumpAndSettle();
            expect(tester.state(list), same(original));
            expect(
              tester.state<ScrollableState>(scrollable).position,
              same(position),
            );
            expect(position.pixels, closeTo(offset, 0.1));
            expect(find.text(candidate.displayName), findsOneWidget);
            expect(
              find.byType(ExtensionDetailScreen, skipOffstage: false),
              findsNothing,
            );
          }
          expect(bridge.marketRequests, isEmpty);
          await tester.tap(find.byTooltip(backTooltip));
          await tester.pumpAndSettle();
          // Disabled entrance motion can settle before shell cleanup runs.
          await tester.pump(const Duration(milliseconds: 500));
          await tester.pumpAndSettle();
          expect(router.currentEntry.routeId, 'home');
          expect(list, findsNothing);
          // Catalog recency uses wall-clock time, independently of test frames.
          await tester.runAsync(
            () => Future<void>.delayed(ExtensionCatalogController.recentWindow),
          );
          await tester.pump(ExtensionCatalogController.recentWindow);
          expect(tester.takeException(), isNull);
        },
      );
    }
  }

  group('local package import scope', () {
    test('rejects mismatched names before installing a package', () async {
      final bridge = _CatalogBridge();
      final controller = ExtensionCatalogController.of(
        GeneratedCoreProxyClients(bridge),
      );
      addTearDown(controller.dispose);
      for (final (name, toolPkgOnly) in const [
        ('plugin.toolpkg.zip', true),
        ('script.js', true),
        ('unnamed', false),
        ('source.ts', false),
        ('metadata.hjson', false),
      ]) {
        await expectLater(
          controller.importPackageFile(
            '/private/cache/$name',
            scope: defaultExtensionInstallScope,
            requireToolPkg: toolPkgOnly,
          ),
          throwsA(isA<PackageSelectionError>().having(
            (error) => error.toString(),
            'message',
            allOf(contains(name), contains('.toolpkg'), isNot(contains('/private'))),
          )),
        );
      }
      expect(bridge.packageFileImports, isEmpty);
    });

    for (final installedScope in <String>['device', 'space']) {
      for (final requireToolPkg in <bool>[false, true]) {
        test('same ID ToolPkg update keeps $installedScope scope '
            '(requireToolPkg: $requireToolPkg)', () async {
          const id = 'local.plugin';
          const path = '/operitapp/data/downloads/updated.toolpkg';
          final bridge = _CatalogBridge()
            ..fileInstalledEntry = _entry(
              id: id,
              kind: 'toolpkg',
              source: 'manual',
              scope: installedScope,
              enabled: true,
            )
            ..fileImportedEntry = _entry(
              id: id,
              kind: 'toolpkg',
              source: 'manual',
              scope: installedScope,
              enabled: true,
              version: '2.0.0',
            )
            ..fileImportResult = _fileImportResult(
              id: id,
              format: 'toolpkg',
              scope: installedScope,
            )
            ..rejectScopeChanges = true;
          final controller = ExtensionCatalogController.of(
            GeneratedCoreProxyClients(bridge),
          );
          addTearDown(controller.dispose);

          await controller.importPackageFile(
            path,
            scope: defaultExtensionInstallScope,
            requireToolPkg: requireToolPkg,
          );

          expect(bridge.packageFileImports, <String>[path]);
          expect(bridge.scopeMoveRequests, isEmpty);
          expect(bridge.scopeMoves, isEmpty);
          final entry = controller.findEntry('toolpkg', id)!;
          expect(entry.scope, installedScope);
          expect(entry.version, '2.0.0');
          expect(entry.activationState, 'enabled');
          expect(bridge.snapshotReads, 1);
          expect(controller.isBusy('import:$path'), isFalse);
        });
      }
    }

    for (final coreScope in <String>['device', 'space']) {
      test('new ToolPkg keeps Core-selected $coreScope scope', () async {
        const id = 'new.plugin';
        const path = '/operitapp/data/downloads/new.toolpkg';
        final bridge = _CatalogBridge()
          ..fileImportedEntry = _entry(
            id: id,
            kind: 'toolpkg',
            source: 'manual',
            scope: coreScope,
          )
          ..fileImportResult = _fileImportResult(
            id: id,
            format: 'toolpkg',
            scope: coreScope,
          )
          ..rejectScopeChanges = true;
        final controller = ExtensionCatalogController.of(
          GeneratedCoreProxyClients(bridge),
        );
        addTearDown(controller.dispose);

        await controller.importPackageFile(
          path,
          scope: defaultExtensionInstallScope,
          requireToolPkg: true,
        );

        expect(bridge.packageFileImports, <String>[path]);
        expect(bridge.scopeMoveRequests, isEmpty);
        expect(controller.findEntry('toolpkg', id)!.scope, coreScope);
        expect(
          controller.findEntry('toolpkg', id)!.activationState,
          'disabled',
        );
      });
    }

    test(
      'failed Core import refreshes the old owner without moving it',
      () async {
        const id = 'local.plugin';
        const path = '/operitapp/data/downloads/broken.toolpkg';
        final bridge = _CatalogBridge()
          ..fileInstalledEntry = _entry(
            id: id,
            kind: 'toolpkg',
            source: 'manual',
            scope: 'space',
          )
          ..fileImportFailure = StateError('Core import failed');
        final controller = ExtensionCatalogController.of(
          GeneratedCoreProxyClients(bridge),
        );
        addTearDown(controller.dispose);
        final changes = <ToolPkgCatalogChange>[];
        final subscription = ToolPkgCatalogChangeBus.listenChanges(changes.add);
        addTearDown(subscription.cancel);

        await expectLater(
          controller.importPackageFile(
            path,
            scope: defaultExtensionInstallScope,
            requireToolPkg: true,
          ),
          throwsA(
            predicate<Object>(
              (error) => error.toString().contains('Core import failed'),
            ),
          ),
        );

        expect(bridge.packageFileImports, <String>[path]);
        expect(bridge.scopeMoveRequests, isEmpty);
        expect(bridge.snapshotReads, 1);
        expect(controller.findEntry('toolpkg', id)!.scope, 'space');
        expect(controller.findEntry('toolpkg', id)!.version, '1.0.0');
        expect(controller.isBusy('import:$path'), isFalse);
        expect(changes, isEmpty);
      },
    );

    for (final (format, extension) in <(String, String)>[
      ('javascript', 'js'),
      ('javascript', 'JS'),
    ]) {
      test('.$extension import still applies the requested scope', () async {
        const id = 'local.script';
        final path = '/operitapp/data/downloads/source.$extension';
        final bridge = _CatalogBridge()
          ..fileImportedEntry = _entry(id: id, kind: 'script', source: 'manual')
          ..fileImportResult = _fileImportResult(
            id: id,
            format: format,
            scope: 'device',
          );
        final controller = ExtensionCatalogController.of(
          GeneratedCoreProxyClients(bridge),
        );
        addTearDown(controller.dispose);

        await controller.importPackageFile(
          path,
          scope: 'space',
          requireToolPkg: false,
        );

        expect(bridge.packageFileImports, <String>[path]);
        expect(bridge.scopeMoves, <String>[id]);
        expect(
          bridge.scopeMoveRequests,
          <({String kind, String id, String scope})>[
            (kind: 'package', id: id, scope: 'space'),
          ],
        );
        expect(controller.findEntry('script', id)!.scope, 'space');
      });
    }
  });

  for (final kind in <String>['toolpkg', 'script']) {
    test('failed $kind removal keeps the entry installed', () async {
      const id = 'local.package';
      final bridge = _CatalogBridge()
        ..fileInstalledEntry = _entry(id: id, kind: kind, source: 'manual')
        ..packageDeleteSucceeds = false;
      final controller = ExtensionCatalogController.of(
        GeneratedCoreProxyClients(bridge),
      );
      addTearDown(controller.dispose);
      final changes = <ToolPkgCatalogChange>[];
      final subscription = ToolPkgCatalogChangeBus.listenChanges(changes.add);
      addTearDown(subscription.cancel);

      await controller.refresh();
      final entry = controller.findEntry(kind, id)!;
      await expectLater(
        controller.remove(entry),
        throwsA(
          isA<StateError>().having(
            (error) => error.message,
            'message',
            contains(id),
          ),
        ),
      );

      expect(bridge.snapshotReads, 2);
      expect(controller.findEntry(kind, id), isNotNull);
      expect(
        controller.isBusy(ExtensionCatalogController.entryKey(entry)),
        isFalse,
      );
      expect(changes, isEmpty);
    });
  }

  for (final kind in <String>['skill', 'toolpkg']) {
    testWidgets('removing a $kind returns to the searchable package list', (
      tester,
    ) async {
      if (kind == 'toolpkg') {
        tester.view.physicalSize = const Size(390, 844);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);
      }
      final bridge = _CatalogBridge()..externalToolpkg = kind == 'toolpkg';
      final clients = GeneratedCoreProxyClients(bridge);
      final topBar = TopBarController();
      final layout = MainLayoutController();
      final router = AppRouterState(RouteEntry(routeId: 'packages'));
      addTearDown(topBar.dispose);
      addTearDown(layout.dispose);
      addTearDown(router.dispose);
      addTearDown(AppRouterGateway.clear);
      AppRouterGateway.install(
        handler: (routeId, args, source) {
          router.navigate(routeId: routeId, args: args, source: source);
          topBar.clear();
        },
        reset: (routeId, args, source) {
          router.resetTo(
            RouteEntry(routeId: routeId, args: args, source: source),
          );
          topBar.clear();
        },
      );
      await tester.pumpWidget(
        OperitTheme(
          initialThemePreferenceSnapshot:
              UserPreferencesManager.defaultThemePreferenceSnapshot,
          initialThemeIsReady: false,
          unconfiguredChildEnabled: true,
          hostInteractionHostsEnabled: false,
          child: MainLayoutScope(
            controller: layout,
            child: TopBarScope(
              controller: topBar,
              child: ListenableBuilder(
                listenable: router,
                builder: (context, child) {
                  final entry = router.currentEntry;
                  final inList = entry.routeId == 'packages';

                  /// Uses the shell back stack for Navigator.maybePop requests.
                  void goBack() {
                    router.pop();
                    topBar.clear();
                  }

                  return PopScope(
                    canPop: false,
                    onPopInvokedWithResult: (didPop, result) {
                      if (!didPop) goBack();
                    },
                    child: Scaffold(
                      body: AppContent(
                        routerState: router,
                        currentScreen: _CatalogScreen(
                          inList
                              ? PackageManagerScreen(clients: clients)
                              : ExtensionDetailScreen(
                                  kind: kind,
                                  id: kind,
                                  clients: clients,
                                ),
                          inList: inList,
                        ),
                        currentRouteEntry: entry,
                        currentRouteTitle: inList ? '包管理' : '扩展详情',
                        useTabletLayout: false,
                        isTabletSidebarExpanded: false,
                        canGoBack: router.canPop,
                        enableNavigationAnimation: true,
                        isNavigatingBack: inList,
                        topBarController: topBar,
                        appBarEntries: const <NavigationEntrySpec>[],
                        onGoBack: goBack,
                        onNavigationButtonPressed: () {},
                        onAppBarEntrySelected: (_) {},
                      ),
                    ),
                  );
                },
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byTooltip('搜索（Ctrl+F）'), findsOneWidget);
      await tester.tap(find.text('Demo $kind'));
      await tester.pumpAndSettle();
      if (kind == 'toolpkg') {
        await tester.tap(find.byIcon(Icons.more_vert_rounded).last);
        await tester.pumpAndSettle();
        await tester.tap(find.widgetWithText(PopupMenuItem<String>, '移除扩展'));
        await tester.pumpAndSettle();
        expect(bridge.toolpkgDeleted, isFalse);
      } else {
        await tester.scrollUntilVisible(
          find.text('移除扩展'),
          350,
          scrollable: find
              .descendant(
                of: find.byType(ExtensionDetailScreen),
                matching: find.byWidgetPredicate(
                  (widget) =>
                      widget is Scrollable &&
                      widget.axisDirection == AxisDirection.down,
                ),
              )
              .first,
        );
        await tester.ensureVisible(find.text('移除'));
        await tester.pumpAndSettle();
        await tester.tap(find.text('移除'));
        await tester.pumpAndSettle();
        await tester.ensureVisible(find.widgetWithText(FilledButton, '移除'));
        await tester.pumpAndSettle();
      }
      await tester.tap(find.widgetWithText(FilledButton, '移除'));
      await tester.pumpAndSettle();
      expect(
        kind == 'skill' ? bridge.skillDeleted : bridge.toolpkgDeleted,
        isTrue,
      );
      expect(router.currentEntry.routeId, 'packages');
      expect(find.byTooltip('搜索（Ctrl+F）'), findsOneWidget);
      expect(find.byTooltip('更多'), findsOneWidget);
      await tester.tap(find.byTooltip('搜索（Ctrl+F）'));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextField), 'demo');
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('关闭搜索'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('更多'));
      await tester.pumpAndSettle();
      expect(find.text('重新加载目录'), findsOneWidget);
      await tester.tap(find.text('重新加载目录'));
      await tester.pumpAndSettle();
      expect(find.byTooltip('搜索（Ctrl+F）'), findsOneWidget);
      expect(find.byTooltip('更多'), findsOneWidget);
      expect(tester.takeException(), isNull);
    });
  }

  for (final hasStandaloneRoute in [false, true]) {
    testWidgets('detail opens only standalone routes ($hasStandaloneRoute)', (
      tester,
    ) async {
      const title = core_proxy.LocalizedText(values: {'en': 'Test UI'});
      final entries = [
        (id: 'conversation', surface: 'workspace'),
        (id: 'attachment', surface: 'chat_attachments'),
        (id: 'action', surface: 'toolbox'),
        (id: 'unsupported', surface: 'toolbox'),
        if (hasStandaloneRoute) (id: 'settings', surface: 'toolbox'),
      ];
      final routeIds = ['internal', for (final entry in entries) entry.id];
      final bridge = _CatalogBridge()
        ..enabled = true
        ..runtime = _toolpkgRuntime(
          uiRoutes: [
            for (final id in routeIds)
              core_proxy.ToolPkgUiRouteRuntime(
                id: id,
                routeId: 'toolpkg:toolpkg:ui:$id',
                runtime: id == 'unsupported' ? 'unknown' : 'compose_dsl',
                screen: '$id.ui.js',
                screenExport: null,
                title: title,
                keepAlive: false,
              ),
          ],
          navigationEntries: [
            for (final entry in entries)
              core_proxy.ToolPkgNavigationEntryRuntime(
                id: entry.id,
                routeId: 'toolpkg:toolpkg:ui:${entry.id}',
                surface: entry.surface,
                params: null,
                title: title,
                icon: null,
                action: entry.id == 'action'
                    ? const core_proxy.ToolPkgNavigationActionHookRuntime(
                        function: 'onTap',
                        functionSource: null,
                      )
                    : null,
                order: 0,
              ),
          ],
        );
      await tester.pumpWidget(
        _manager(
          bridge,
          child: ExtensionDetailScreen(
            kind: 'toolpkg',
            id: 'toolpkg',
            clients: GeneratedCoreProxyClients(bridge),
          ),
        ),
      );
      await tester.pumpAndSettle();

      final open = find.text('打开');
      expect(open, hasStandaloneRoute ? findsOneWidget : findsNothing);
      if (hasStandaloneRoute) {
        await tester.tap(open);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        expect(bridge.requestedUiModules, ['settings']);
      }
    });
  }

  testWidgets('detail asks which standalone interface to open', (tester) async {
    final bridge = _CatalogBridge()
      ..enabled = true
      ..runtime = _toolpkgRuntime(
        uiRoutes: [
          for (final id in ['first', 'second', 'conversation', 'internal'])
            core_proxy.ToolPkgUiRouteRuntime(
              id: id,
              routeId: 'toolpkg:toolpkg:ui:$id',
              runtime: 'compose_dsl',
              screen: '$id.ui.js',
              screenExport: null,
              title: core_proxy.LocalizedText(values: {'zh': '界面 $id'}),
              keepAlive: false,
            ),
        ],
        navigationEntries: [
          for (final entry in [
            (id: 'first', surface: 'main_sidebar_plugins'),
            (id: 'first', surface: 'toolbox'),
            (id: 'second', surface: 'app_bar'),
            (id: 'conversation', surface: 'chat_sidebar_tabs'),
          ])
            core_proxy.ToolPkgNavigationEntryRuntime(
              id: '${entry.surface}_${entry.id}',
              routeId: 'toolpkg:toolpkg:ui:${entry.id}',
              surface: entry.surface,
              params: null,
              title: core_proxy.LocalizedText(values: {'zh': '界面 ${entry.id}'}),
              icon: null,
              action: null,
              order: 0,
            ),
        ],
      );
    await tester.pumpWidget(
      _manager(
        bridge,
        child: ExtensionDetailScreen(
          kind: 'toolpkg',
          id: 'toolpkg',
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('打开'));
    await tester.pumpAndSettle();
    expect(find.text('选择要打开的界面'), findsOneWidget);
    expect(find.text('界面 first'), findsOneWidget);
    expect(find.text('界面 second'), findsOneWidget);
    expect(find.text('界面 conversation'), findsNothing);
    expect(find.text('界面 internal'), findsNothing);
    expect(bridge.requestedUiModules, isEmpty);
    await tester.tap(find.text('界面 second'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(bridge.requestedUiModules, ['second']);
  });

  testWidgets('script details edit the selected environment variable', (
    tester,
  ) async {
    const id = 'demo_script';
    final bridge = _CatalogBridge()
      ..fileInstalledEntry = _entry(id: id, kind: 'script', source: 'manual')
      ..packageTools = const core_proxy.ToolPackage(
        name: id,
        description: core_proxy.LocalizedText(values: {}),
        displayName: core_proxy.LocalizedText(values: {}),
        tools: [],
        states: [],
        env: [_tokenVariable],
        isBuiltIn: false,
        enabledByDefault: false,
        category: 'Other',
        author: [],
      );
    await tester.pumpWidget(
      _manager(
        bridge,
        child: ExtensionDetailScreen(
          kind: 'script',
          id: id,
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('TOKEN'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('TOKEN'));
    await tester.pumpAndSettle();
    final field = find.byKey(const ValueKey('package-env:$id:TOKEN'));
    expect(tester.widget<TextField>(field).controller!.text, 'stored');
    expect(_environmentAvatar(tester).entry.id, id);
    expect(
      find.descendant(
        of: find.byType(PackageEnvironmentVariablesDialog),
        matching: find.text('Demo $id'),
      ),
      findsOneWidget,
    );
    final input = find.descendant(of: field, matching: find.byType(EditableText));
    expect(tester.widget<EditableText>(input).focusNode.hasFocus, isTrue);
  });

  testWidgets('script overflow menu offers environment only when declared', (
    tester,
  ) async {
    const id = 'demo_script';
    final bridge = _CatalogBridge()
      ..fileInstalledEntry = _entry(id: id, kind: 'script', source: 'manual')
      ..packageTools = const core_proxy.ToolPackage(
        name: id,
        description: core_proxy.LocalizedText(values: {}),
        displayName: core_proxy.LocalizedText(values: {}),
        tools: [],
        states: [],
        env: [_tokenVariable],
        isBuiltIn: false,
        enabledByDefault: false,
        category: 'Other',
        author: [],
      );
    await tester.pumpWidget(
      _manager(
        bridge,
        child: ExtensionDetailScreen(
          kind: 'script',
          id: id,
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byIcon(Icons.more_vert_rounded));
    await tester.pumpAndSettle();
    expect(find.text('环境变量'), findsOneWidget);
    await tester.tap(find.text('环境变量'));
    await tester.pumpAndSettle();
    expect(find.byType(PackageEnvironmentVariablesDialog), findsOneWidget);
    expect(
      tester
          .widget<TextField>(
            find.byKey(const ValueKey('package-env:$id:TOKEN')),
          )
          .controller!
          .text,
      'stored',
    );
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();

    final emptyBridge = _CatalogBridge()
      ..fileInstalledEntry = _entry(id: id, kind: 'script', source: 'manual')
      ..packageTools = const core_proxy.ToolPackage(
        name: id,
        description: core_proxy.LocalizedText(values: {}),
        displayName: core_proxy.LocalizedText(values: {}),
        tools: [],
        states: [],
        env: [],
        isBuiltIn: false,
        enabledByDefault: false,
        category: 'Other',
        author: [],
      );
    await tester.pumpWidget(
      _manager(
        emptyBridge,
        child: ExtensionDetailScreen(
          kind: 'script',
          id: id,
          clients: GeneratedCoreProxyClients(emptyBridge),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byIcon(Icons.more_vert_rounded));
    await tester.pumpAndSettle();
    expect(find.text('复制 ID'), findsOneWidget);
    expect(find.text('环境变量'), findsNothing);
  });

  testWidgets('toolpkg overflow aggregates all env subpackages into one owner', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(400, 1400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    core_proxy.ToolPkgSubpackageInfo sub(
      String packageName,
      String id,
      bool enabled,
    ) => core_proxy.ToolPkgSubpackageInfo(
      packageName: packageName,
      subpackageId: id,
      displayName: 'Child $id',
      description: '',
      enabledByDefault: true,
      toolCount: 1,
      enabled: enabled,
    );
    core_proxy.ToolPackage pkg(String name, List<core_proxy.EnvVar> env) =>
        core_proxy.ToolPackage(
          name: name,
          description: const core_proxy.LocalizedText(values: {}),
          displayName: core_proxy.LocalizedText(values: {'zh': name}),
          tools: const [],
          states: const [],
          env: env,
          isBuiltIn: false,
          enabledByDefault: true,
          category: 'toolpkg',
          author: const [],
        );
    const enabledChild = 'com.demo.alpha';
    const disabledChild = 'com.demo.beta';
    const plainChild = 'com.demo.plain';
    final children = [
      sub(enabledChild, 'alpha', true),
      sub(disabledChild, 'beta', false),
      sub(plainChild, 'plain', false),
    ];
    final bridge = _CatalogBridge()
      ..enabled = true
      ..details = core_proxy.ToolPkgContainerDetails(
        packageName: 'toolpkg',
        displayName: 'Demo toolpkg',
        description: 'Demo description',
        version: '1.0.0',
        apiVersion: '2.0.0',
        logoResourceKey: null,
        logoMimeType: null,
        author: <String>['Operit'],
        requires: <core_proxy.ToolPkgManifestRequirement>[],
        resourceCount: 0,
        workspaceTemplateCount: 0,
        uiModuleCount: 0,
        toolboxUiModules: const <core_proxy.ToolPkgToolboxUiModule>[],
        subpackages: children,
        workspaceTemplates: const <core_proxy.ToolPkgWorkspaceTemplate>[],
      )
      ..availablePackages = {
        enabledChild: pkg(enabledChild, const [_tokenVariable]),
        disabledChild: pkg(disabledChild, const [_tokenVariable]),
        plainChild: pkg(plainChild, const []),
      }
      ..environmentValues = {
        enabledChild: const {'TOKEN': 'shared-token'},
      };
    await tester.pumpWidget(
      _manager(
        bridge,
        child: ExtensionDetailScreen(
          kind: 'toolpkg',
          id: 'toolpkg',
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byIcon(Icons.more_vert_rounded));
    await tester.pumpAndSettle();
    expect(find.text('环境变量'), findsOneWidget);
    await tester.tap(find.text('环境变量'));
    await tester.pumpAndSettle();
    final dialog = find.byType(PackageEnvironmentVariablesDialog);
    expect(dialog, findsOneWidget);
    expect(
      find.descendant(of: dialog, matching: find.text(enabledChild)),
      findsWidgets,
    );
    expect(
      find.descendant(of: dialog, matching: find.text(disabledChild)),
      findsOneWidget,
    );
    expect(
      find.descendant(of: dialog, matching: find.text(plainChild)),
      findsNothing,
    );
    // ExpansionTiles render one shared field per installation owner; expand
    // the second section to prove the same controller is reused.
    await tester.tap(find.text(disabledChild));
    await tester.pumpAndSettle();
    final fieldA = find.byKey(
      const ValueKey('package-env:$enabledChild:TOKEN'),
    );
    final fieldB = find.byKey(
      const ValueKey('package-env:$disabledChild:TOKEN'),
    );
    expect(fieldA, findsOneWidget);
    expect(fieldB, findsOneWidget);
    expect(
      identical(
        tester.widget<TextField>(fieldA).controller,
        tester.widget<TextField>(fieldB).controller,
      ),
      isTrue,
    );
    expect(
      tester.widget<TextField>(fieldA).controller!.text,
      'shared-token',
    );
    await tester.enterText(fieldA, 'updated-token');
    await tester.tap(find.text('保存'));
    await tester.pumpAndSettle();
    expect(bridge.environmentWrites, 1);
    expect(bridge.environmentValues['toolpkg'], {'TOKEN': 'updated-token'});
    expect(tester.takeException(), isNull);
  });

  testWidgets('detail menu hides environment for skill, mcp and script without env', (
    tester,
  ) async {
    for (final kind in const ['skill', 'mcp']) {
      final bridge = _CatalogBridge();
      await tester.pumpWidget(
        _manager(
          bridge,
          child: ExtensionDetailScreen(
            kind: kind,
            id: kind,
            clients: GeneratedCoreProxyClients(bridge),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byIcon(Icons.more_vert_rounded));
      await tester.pumpAndSettle();
      expect(find.text('环境变量'), findsNothing);
      await tester.tapAt(const Offset(10, 10));
      await tester.pumpAndSettle();
    }
  });

  testWidgets('toolpkg without env subpackages hides overflow environment', (
    tester,
  ) async {
    final sub = core_proxy.ToolPkgSubpackageInfo(
      packageName: 'com.demo.plain',
      subpackageId: 'plain',
      displayName: 'Plain',
      description: '',
      enabledByDefault: true,
      toolCount: 0,
      enabled: true,
    );
    final bridge = _CatalogBridge()
      ..enabled = true
      ..details = core_proxy.ToolPkgContainerDetails(
        packageName: 'toolpkg',
        displayName: 'Demo toolpkg',
        description: 'Demo description',
        version: '1.0.0',
        apiVersion: '2.0.0',
        logoResourceKey: null,
        logoMimeType: null,
        author: <String>['Operit'],
        requires: const <core_proxy.ToolPkgManifestRequirement>[],
        resourceCount: 0,
        workspaceTemplateCount: 0,
        uiModuleCount: 0,
        toolboxUiModules: const <core_proxy.ToolPkgToolboxUiModule>[],
        subpackages: [sub],
        workspaceTemplates: const <core_proxy.ToolPkgWorkspaceTemplate>[],
      )
      ..availablePackages = {
        'com.demo.plain': core_proxy.ToolPackage(
          name: 'com.demo.plain',
          description: const core_proxy.LocalizedText(values: {}),
          displayName: const core_proxy.LocalizedText(values: {'zh': 'Plain'}),
          tools: const [],
          states: const [],
          env: const [],
          isBuiltIn: false,
          enabledByDefault: true,
          category: 'toolpkg',
          author: const [],
        ),
      };
    await tester.pumpWidget(
      _manager(
        bridge,
        child: ExtensionDetailScreen(
          kind: 'toolpkg',
          id: 'toolpkg',
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byIcon(Icons.more_vert_rounded));
    await tester.pumpAndSettle();
    expect(find.text('复制 ID'), findsOneWidget);
    expect(find.text('环境变量'), findsNothing);
  });

  testWidgets('tapping a subpackage opens its detail dialog with its tools', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(400, 1400);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.reset);
    const subpackage = core_proxy.ToolPkgSubpackageInfo(
      packageName: 'com.operit.daily_life.life',
      subpackageId: 'life',
      displayName: '日常生活工具包',
      description: '完整的子包说明文字',
      enabledByDefault: true,
      toolCount: 2,
      enabled: true,
    );
    final bridge = _CatalogBridge()
      ..enabled = true
      ..details = const core_proxy.ToolPkgContainerDetails(
        packageName: 'toolpkg',
        displayName: 'Demo toolpkg',
        description: 'Demo description',
        version: '1.0.0',
        apiVersion: '2.0.0',
        logoResourceKey: null,
        logoMimeType: null,
        author: <String>['Operit'],
        requires: <core_proxy.ToolPkgManifestRequirement>[],
        resourceCount: 0,
        workspaceTemplateCount: 0,
        uiModuleCount: 0,
        toolboxUiModules: <core_proxy.ToolPkgToolboxUiModule>[],
        subpackages: <core_proxy.ToolPkgSubpackageInfo>[subpackage],
        workspaceTemplates: <core_proxy.ToolPkgWorkspaceTemplate>[],
      )
      ..packageTools = core_proxy.ToolPackage(
        name: subpackage.packageName,
        description: const core_proxy.LocalizedText(values: <String, String>{}),
        tools: <core_proxy.PackageTool>[
          core_proxy.PackageTool(
            name: 'life_now',
            description: const core_proxy.LocalizedText(
              values: <String, String>{'zh': '读取当前时间'},
            ),
            parameters: const <core_proxy.PackageToolParameter>[
              core_proxy.PackageToolParameter(
                name: 'zone',
                description: core_proxy.LocalizedText(
                  values: <String, String>{'zh': '时区'},
                ),
                parameterType: 'string',
                requiredValue: true,
              ),
            ],
            script: '',
            advice: false,
          ),
        ],
        states: const <core_proxy.ToolPackageState>[],
        env: const <core_proxy.EnvVar>[_tokenVariable],
        isBuiltIn: true,
        enabledByDefault: true,
        displayName: const core_proxy.LocalizedText(
          values: <String, String>{'zh': '日常生活工具包'},
        ),
        category: 'toolpkg',
        author: const <String>['Operit'],
      );
    await tester.pumpWidget(
      _manager(
        bridge,
        child: ExtensionDetailScreen(
          kind: 'toolpkg',
          id: 'toolpkg',
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('日常生活工具包'));
    await tester.tap(find.text('日常生活工具包'));
    await tester.pumpAndSettle();
    expect(bridge.requestedPackageTools, [subpackage.packageName]);
    final dialog = find.byType(ToolPkgSubpackageDialog);
    expect(dialog, findsOneWidget);
    expect(
      find.descendant(of: dialog, matching: find.text('完整的子包说明文字')),
      findsOneWidget,
    );
    expect(find.text('com.operit.daily_life.life · 2 个工具'), findsOneWidget);
    expect(find.text('life_now'), findsOneWidget);
    expect(find.text('读取当前时间'), findsOneWidget);
    expect(find.text('zone *'), findsOneWidget);
    await tester.tap(find.text('配置环境变量'));
    await tester.pumpAndSettle();
    expect(_environmentAvatar(tester).entry.id, 'toolpkg');
    expect(
      find.descendant(
        of: find.byType(PackageEnvironmentVariablesDialog),
        matching: find.text(subpackage.displayName),
      ),
      findsOneWidget,
    );
    expect(
      find.byKey(ValueKey('package-env:${subpackage.packageName}:TOKEN')),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('dependency notices follow language changes and plugin names', (
    tester,
  ) async {
    const ownerId = 'com.operit.coding_suite';
    final bridge = _CatalogBridge()
      ..runtime = _toolpkgRuntime(
        displayNames: const {
          'zh': '角色卡',
          'en': 'Character Cards',
          'fr': 'Fiches de personnage',
        },
        dependencyIssues: const [
          core_proxy.ToolPkgDependencyIssue(
            id: ownerId,
            code: 'suspended_by',
            requiredMinVersion: null,
            requiredMaxVersion: null,
            installedVersion: null,
            enabled: true,
          ),
        ],
      )
      ..dependencyRuntimes.add(
        _toolpkgRuntime(
          id: ownerId,
          displayNames: const {
            'zh': '编程套装',
            'en': 'Coding Suite',
            'fr': 'Suite de programmation',
          },
        ),
      );
    await tester.pumpWidget(
      _manager(
        bridge,
        child: ExtensionDetailScreen(
          kind: 'toolpkg',
          id: 'toolpkg',
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    );
    for (final (language, heading, title, description) in [
      ('zh', '暂停原因', '角色卡 · 已暂停', '这两个插件不能同时使用。关闭「编程套装」后，本插件会自动恢复，数据和设置不会丢失。'),
      (
        'en',
        'Why this plugin is paused',
        'Character Cards · Paused',
        'This plugin cannot run while “Coding Suite” is enabled. Turn off “Coding Suite” to resume it. Your data and settings are safe.',
      ),
      (
        'fr',
        'Motif de la pause',
        'Fiches de personnage · En pause',
        'Ce plugin ne peut pas fonctionner tant que « Suite de programmation » est activé. Désactivez « Suite de programmation » pour le relancer. Vos données et réglages sont conservés.',
      ),
    ]) {
      binding.platformDispatcher.localesTestValue = [Locale(language)];
      await tester.pumpAndSettle();
      expect(find.text(heading), findsOneWidget);
      expect(find.text(title), findsOneWidget);
      expect(find.text(description), findsOneWidget);
      expect(find.textContaining(ownerId), findsNothing);
      expect(tester.takeException(), isNull);
    }
  });

  for (final replacement in <String?>[null, 'official_extra']) {
    testWidgets('deprecated plugin detail with replacement $replacement', (
      tester,
    ) async {
      final bridge = _CatalogBridge()..dependencyRuntimes.add(_toolpkgRuntime(id: 'retired'));
      bridge.dependencyEntries.add(
        _entry(
          id: 'retired',
          kind: 'toolpkg',
          source: 'bundled',
          deprecated: true,
          replacement: replacement,
        ),
      );
      await tester.pumpWidget(
        _manager(
          bridge,
          child: ExtensionDetailScreen(
            kind: 'toolpkg',
            id: 'retired',
            clients: GeneratedCoreProxyClients(bridge),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('已废弃'), findsOneWidget);
      final expected = replacement == null ? findsNothing : findsOneWidget;
      expect(find.text('建议改用 official_extra'), expected);
      expect(find.text('Official Extra'), expected);
    });
  }

  for (final hasRequired in <bool>[true, false]) {
    testWidgets('detail shows optional dependencies (required: $hasRequired)', (
      tester,
    ) async {
      final bridge = _CatalogBridge()
        ..runtime = _toolpkgRuntime(
          requires: hasRequired
              ? const [
                  core_proxy.ToolPkgManifestRequirement(
                    id: 'com.operit.subagents',
                    description: '',
                    minVersion: '0.1.4',
                    maxVersion: null,
                  ),
                ]
              : const [],
          optionalRequires: const [
            core_proxy.ToolPkgManifestRequirement(
              id: 'com.operit.qqbot_bundle',
              description: 'QQ 渠道',
              minVersion: '1.1.6',
              maxVersion: '2.0.0',
            ),
            core_proxy.ToolPkgManifestRequirement(
              id: 'com.operit.wechat_bot',
              description: '',
              minVersion: '1.0.7',
              maxVersion: null,
            ),
          ],
        );
      await tester.pumpWidget(
        _manager(
          bridge,
          child: ExtensionDetailScreen(
            kind: 'toolpkg',
            id: 'toolpkg',
            clients: GeneratedCoreProxyClients(bridge),
          ),
        ),
      );
      await tester.pumpAndSettle();

      final tree = find.byType(ToolPkgDependencyTree);
      await tester.ensureVisible(tree);
      expect(find.text('插件依赖'), findsOneWidget);
      expect(find.text('可选 0/2'), findsOneWidget);
      expect(find.text('com.operit.qqbot_bundle'), findsOneWidget);
      expect(find.text('≥ 1.1.6 · ≤ 2.0.0'), findsOneWidget);
      expect(find.text('com.operit.wechat_bot'), findsOneWidget);
      expect(find.text('≥ 1.0.7'), findsOneWidget);
      expect(find.text('必需 0/1'), hasRequired ? findsOneWidget : findsNothing);
      if (hasRequired) {
        expect(find.text('com.operit.subagents'), findsOneWidget);
        expect(find.text('≥ 0.1.4'), findsOneWidget);
      }
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets(
    'installed dependencies show identity, status and open detail routes',
    (tester) async {
      tester.view.physicalSize = const Size(400, 1800);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final bridge = _CatalogBridge()
        ..runtime = _toolpkgRuntime(
          requires: [
            _requirement('助手', min: '1.0.0'),
            _requirement('旧版本', min: '2.0.0'),
            _requirement('停用'),
            _requirement('缺失'),
          ],
        )
        ..dependencyEntries.addAll([
          _entry(id: '助手', kind: 'toolpkg', source: 'manual', enabled: true),
          _entry(id: '旧版本', kind: 'toolpkg', source: 'manual', enabled: true),
          _entry(id: '停用', kind: 'toolpkg', source: 'manual'),
        ]);
      String? route;
      Map<String, Object?>? routeArgs;
      AppRouterGateway.install(
        handler: (routeId, args, source) {
          route = routeId;
          routeArgs = args;
        },
        reset: (routeId, args, source) {},
      );
      addTearDown(AppRouterGateway.clear);
      await tester.pumpWidget(
        _manager(
          bridge,
          child: ExtensionDetailScreen(
            kind: 'toolpkg',
            id: 'toolpkg',
            clients: GeneratedCoreProxyClients(bridge),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.byType(ToolPkgDependencyTree));
      await tester.pumpAndSettle();
      expect(find.text('1/4'), findsOneWidget);
      expect(find.text('必需 1/4'), findsOneWidget);
      for (final id in ['助手', '旧版本', '停用']) {
        expect(find.text('Demo $id'), findsOneWidget);
        expect(
          find.byTooltip(
            'Demo $id · ${id == '助手'
                ? '已满足'
                : id == '旧版本'
                ? '版本不满足'
                : '未启用'} · 查看版本要求',
          ),
          findsOneWidget,
        );
        await tester.ensureVisible(find.text('Demo $id'));
        await tester.pumpAndSettle();
        await tester.tap(find.text('Demo $id'));
        await tester.pumpAndSettle();
        expect(route, 'native.extension_detail');
        expect(routeArgs, containsPair('kind', 'toolpkg'));
        expect(routeArgs, containsPair('id', id));
      }
      expect(find.byType(CatalogEntryAvatar), findsNWidgets(4));
      await tester.ensureVisible(find.text('缺失'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('缺失'));
      await tester.pumpAndSettle();
      expect(find.text('未安装'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'detail expands and deduplicates required and optional dependency chains',
    (tester) async {
      tester.view.physicalSize = const Size(400, 1800);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final bridge = _CatalogBridge()
        ..runtime = _toolpkgRuntime(
          requires: [_requirement('助手')],
          optionalRequires: [_requirement('QQ')],
        )
        ..dependencyRuntimes.addAll([
          _toolpkgRuntime(
            id: '助手',
            requires: [_requirement('共享'), _requirement('缺失')],
          ),
          _toolpkgRuntime(
            id: 'QQ',
            requires: [_requirement('共享'), _requirement('渠道服务')],
          ),
          _toolpkgRuntime(id: '共享'),
        ])
        ..dependencyEntries.addAll([
          for (final id in ['助手', 'QQ', '共享'])
            _entry(id: id, kind: 'toolpkg', source: 'manual', enabled: true),
        ]);
      await tester.pumpWidget(
        _manager(
          bridge,
          child: ExtensionDetailScreen(
            kind: 'toolpkg',
            id: 'toolpkg',
            clients: GeneratedCoreProxyClients(bridge),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.byType(ToolPkgDependencyTree));
      await tester.pumpAndSettle();
      expect(find.text('必需 1/3'), findsOneWidget);
      expect(find.text('可选 0/2'), findsOneWidget);
      // Shared nodes appear as a link under their second parent, while the
      // summary still counts each plugin once.
      expect(find.text('Demo 共享'), findsNWidgets(2));
      expect(find.byTooltip('共享依赖，已在树中展开'), findsOneWidget);
      expect(
        tester.getTopLeft(find.text('Demo 共享').first).dx,
        greaterThan(tester.getTopLeft(find.text('Demo 助手')).dx),
      );
      await tester.ensureVisible(
        find.byTooltip('Demo 共享 · 已满足 · 查看版本要求').first,
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Demo 共享 · 已满足 · 查看版本要求').first);
      await tester.pumpAndSettle();
      expect(find.text('Demo 助手需要'), findsOneWidget);
      expect(find.text('Demo QQ需要'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'dependency detail navigation restores each page scroll and releases popped pages',
    (tester) async {
      tester.view.physicalSize = const Size(390, 720);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final bridge = _CatalogBridge()
        ..runtime = _toolpkgRuntime(
          requires: [
            _requirement('child'),
            for (var i = 0; i < 18; i++) _requirement('root.missing.$i'),
          ],
        )
        ..dependencyRuntimes.addAll([
          _toolpkgRuntime(
            id: 'child',
            requires: [
              _requirement('leaf'),
              for (var i = 0; i < 12; i++) _requirement('child.missing.$i'),
            ],
          ),
          _toolpkgRuntime(id: 'leaf'),
        ])
        ..dependencyEntries.addAll([
          for (final id in ['child', 'leaf'])
            _entry(id: id, kind: 'toolpkg', source: 'manual', enabled: true),
        ]);
      final clients = GeneratedCoreProxyClients(bridge);
      final topBar = TopBarController();
      final layout = MainLayoutController();
      final router = AppRouterState(
        RouteEntry(
          routeId: 'native.extension_detail',
          args: {'kind': 'toolpkg', 'id': 'toolpkg'},
        ),
      );
      addTearDown(topBar.dispose);
      addTearDown(layout.dispose);
      addTearDown(router.dispose);
      addTearDown(AppRouterGateway.clear);
      var navigatingBack = false;
      void back() {
        navigatingBack = true;
        router.pop();
        topBar.clear();
      }

      AppRouterGateway.install(
        handler: (routeId, args, source) {
          navigatingBack = false;
          router.navigate(routeId: routeId, args: args, source: source);
          topBar.clear();
        },
        reset: (routeId, args, source) {
          router.resetTo(
            RouteEntry(routeId: routeId, args: args, source: source),
          );
        },
      );
      await tester.pumpWidget(
        OperitTheme(
          initialThemePreferenceSnapshot:
              UserPreferencesManager.defaultThemePreferenceSnapshot,
          initialThemeIsReady: false,
          unconfiguredChildEnabled: true,
          hostInteractionHostsEnabled: false,
          child: MainLayoutScope(
            controller: layout,
            child: TopBarScope(
              controller: topBar,
              child: ListenableBuilder(
                listenable: router,
                builder: (context, _) {
                  final entry = router.currentEntry;
                  return AppContent(
                    routerState: router,
                    currentScreen: _DependencyDetailRoute(
                      id: entry.args['id']! as String,
                      clients: clients,
                    ),
                    currentRouteEntry: entry,
                    currentRouteTitle: '扩展详情',
                    useTabletLayout: false,
                    isTabletSidebarExpanded: false,
                    canGoBack: router.canPop,
                    enableNavigationAnimation: true,
                    isNavigatingBack: navigatingBack,
                    topBarController: topBar,
                    appBarEntries: const [],
                    onGoBack: back,
                    onNavigationButtonPressed: () {},
                    onAppBarEntrySelected: (_) {},
                  );
                },
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      Finder page(String id) => find.byWidgetPredicate(
        (widget) => widget is ExtensionDetailScreen && widget.id == id,
        skipOffstage: false,
      );
      ScrollPosition position(String id) => tester
          .state<ScrollableState>(
            find
                .descendant(
                  of: page(id),
                  matching: find.byType(Scrollable),
                  skipOffstage: false,
                )
                .first,
          )
          .position;
      final originalRoot = tester.state(page('toolpkg'));
      await tester.ensureVisible(find.text('Demo child').first);
      await tester.pumpAndSettle();
      final rootOffset = position('toolpkg').pixels;
      expect(rootOffset, greaterThan(0));
      await tester.tap(find.text('Demo child').first);
      await tester.pumpAndSettle();
      expect(tester.state(page('toolpkg')), same(originalRoot));
      final originalChild = tester.state(page('child'));
      await tester.ensureVisible(find.text('Demo leaf'));
      await tester.pumpAndSettle();
      final childOffset = position('child').pixels;
      expect(childOffset, greaterThan(0));
      await tester.tap(find.text('Demo leaf'));
      await tester.pumpAndSettle();
      back();
      await tester.pumpAndSettle();
      expect(page('leaf'), findsNothing);
      expect(tester.state(page('child')), same(originalChild));
      expect(position('child').pixels, closeTo(childOffset, 0.1));
      back();
      await tester.pumpAndSettle();
      expect(page('child'), findsNothing);
      expect(tester.state(page('toolpkg')), same(originalRoot));
      expect(position('toolpkg').pixels, closeTo(rootOffset, 0.1));
      expect(tester.takeException(), isNull);
    },
  );

  for (final width in [280.0, 320.0, 390.0]) {
    testWidgets(
      'dependency tree fits a $width pixel screen with deep shared branches',
      (tester) async {
        tester.view.physicalSize = Size(width, 720);
        tester.view.devicePixelRatio = 1;
        addTearDown(tester.view.resetPhysicalSize);
        addTearDown(tester.view.resetDevicePixelRatio);
        final root = _toolpkgRuntime(
          requires: [_requirement('0')],
          optionalRequires: [_requirement('1')],
        );
        final runtimes = [
          root,
          for (var i = 0; i < 7; i++)
            _toolpkgRuntime(
              id: '$i',
              requires: i == 6
                  ? [_requirement('0')]
                  : [_requirement('${i + 1}')],
            ),
        ];
        final graph = ToolPkgDependencyGraph(
          root: root,
          runtimes: runtimes,
          installed: [
            for (var i = 0; i < 7; i++)
              _entry(
                id: '$i',
                kind: 'toolpkg',
                source: 'manual',
                enabled: true,
              ),
          ],
        );
        final tree = ToolPkgDependencyTree(
          clients: GeneratedCoreProxyClients(_CatalogBridge()),
          rootId: root.packageName,
          nodes: graph.nodes.toList(),
        );
        await tester.pumpWidget(
          _manager(
            _CatalogBridge(),
            child: SingleChildScrollView(
              child: Padding(padding: const EdgeInsets.all(12), child: tree),
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(find.byType(CatalogEntryAvatar), findsNWidgets(9));
        expect(
          find.descendant(
            of: find.byType(ToolPkgDependencyTree),
            matching: find.byType(Divider),
          ),
          findsNothing,
        );
        expect(find.byTooltip('共享依赖，已在树中展开'), findsNWidgets(2));
        expect(tester.takeException(), isNull);
        final first = find.text('Demo 0').first;
        final second = find.text('Demo 1').first;
        expect(
          (tester.getTopLeft(second).dy - tester.getTopLeft(first).dy),
          lessThanOrEqualTo(52),
        );
      },
    );
  }

  test(
    'dependency graph promotes shared optional subtrees and stops cycles',
    () {
      final root = _toolpkgRuntime(
        requires: [_requirement('a'), _requirement('b')],
        optionalRequires: [_requirement('shared')],
      );
      final graph = ToolPkgDependencyGraph(
        root: root,
        runtimes: [
          root,
          _toolpkgRuntime(id: 'a', requires: [_requirement('b')]),
          _toolpkgRuntime(id: 'b', requires: [_requirement('shared')]),
          _toolpkgRuntime(
            id: 'shared',
            requires: [_requirement('leaf'), _requirement('toolpkg')],
          ),
          _toolpkgRuntime(id: 'leaf'),
        ],
        installed: [
          for (final id in ['toolpkg', 'a', 'b', 'shared', 'leaf'])
            _entry(id: id, kind: 'toolpkg', source: 'manual', enabled: true),
        ],
      );
      expect(graph.nodes.map((node) => node.id).toSet(), {
        'a',
        'b',
        'shared',
        'leaf',
      });
      expect(graph.nodes.every((node) => node.required), isTrue);
      expect(
        graph.nodes.firstWhere((node) => node.id == 'shared').sources.length,
        2,
      );
      expect(
        graph.nodes.firstWhere((node) => node.id == 'a').state,
        ToolPkgDependencyState.cycle,
      );
      expect(
        graph.nodes.firstWhere((node) => node.id == 'leaf').state,
        ToolPkgDependencyState.satisfied,
      );
    },
  );

  for (final (version, min, max, expected)
      in <(String, String?, String?, ToolPkgDependencyState)>[
        ('v1.0.0', '1.0.0', '1.0.0', ToolPkgDependencyState.satisfied),
        ('1.0.0+local', '1.0.0', '1.0.0', ToolPkgDependencyState.satisfied),
        ('1.0.0-preview.1', '1.0.0', null, ToolPkgDependencyState.incompatible),
        ('1.0.0', null, '0.9.0', ToolPkgDependencyState.incompatible),
        ('invalid', '1.0.0', null, ToolPkgDependencyState.incompatible),
      ]) {
    test('dependency bounds $min <= $version <= $max', () {
      final root = _toolpkgRuntime(
        requires: [_requirement('a', min: min, max: max)],
      );
      final graph = ToolPkgDependencyGraph(
        root: root,
        runtimes: [
          root,
          _toolpkgRuntime(id: 'a'),
        ],
        installed: [
          _entry(
            id: 'a',
            kind: 'toolpkg',
            source: 'manual',
            enabled: true,
            version: version,
          ),
        ],
      );
      expect(graph.nodes.single.state, expected);
    });
  }

  testWidgets('detail hides empty dependency sections', (tester) async {
    final bridge = _CatalogBridge();
    await tester.pumpWidget(
      _manager(
        bridge,
        child: ExtensionDetailScreen(
          kind: 'toolpkg',
          id: 'toolpkg',
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(ToolPkgDependencyTree), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('MCP startup error stays visible until a successful retry', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(900, 1800));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    const detail =
        'MCP start failed: mcp\n'
        'Remote MCP HTTP request failed with status 401: Bad credentials';
    final bridge = _CatalogBridge()..mcpStartupFailure = StateError(detail);
    await tester.pumpWidget(
      _manager(
        bridge,
        child: ExtensionDetailScreen(
          kind: 'mcp',
          id: 'mcp',
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('启动'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('启动'));
    await tester.pumpAndSettle();
    // Let the transient message disappear before inspecting the detail page.
    await tester.pump(const Duration(seconds: 6));
    await tester.pumpAndSettle();
    final scrollable = find.descendant(
      of: find.byType(ExtensionDetailScreen),
      matching: find.byWidgetPredicate(
        (widget) =>
            widget is Scrollable && widget.axisDirection == AxisDirection.down,
      ),
    ).first;
    tester.state<ScrollableState>(scrollable).position.jumpTo(0);
    await tester.pumpAndSettle();
    expect(find.text('MCP 服务启动失败'), findsOneWidget);
    expect(find.textContaining('Bad credentials'), findsOneWidget);
    expect(bridge.mcpStartAttempts, 1);

    bridge.mcpStartupFailure = null;
    await tester.scrollUntilVisible(find.text('启动'), 500, scrollable: scrollable);
    await tester.pumpAndSettle();
    await tester.tap(find.text('启动'));
    await tester.pumpAndSettle();
    tester.state<ScrollableState>(scrollable).position.jumpTo(0);
    await tester.pumpAndSettle();
    expect(find.text('MCP 服务启动失败'), findsNothing);
    expect(find.textContaining('Bad credentials'), findsNothing);
    expect(bridge.mcpStartAttempts, 2);
    expect(tester.takeException(), isNull);
  });

  testWidgets('library groups every kind and regroups by status', (
    tester,
  ) async {
    final bridge = _CatalogBridge();
    await tester.pumpWidget(_manager(bridge));
    await tester.pumpAndSettle();

    expect(find.text('Demo toolpkg'), findsOneWidget);
    expect(find.text('Demo skill'), findsOneWidget);
    expect(find.text('Demo mcp'), findsOneWidget);
    expect(_sectionHeader('插件'), findsOneWidget);
    expect(_sectionHeader('技能'), findsOneWidget);

    await tester.tap(find.text('按状态'));
    await tester.pumpAndSettle();
    expect(_sectionHeader('已启用'), findsOneWidget);
    expect(_sectionHeader('已停用'), findsOneWidget);
    expect(_sectionHeader('插件'), findsNothing);
    expect(bridge.snapshotReads, greaterThanOrEqualTo(1));
    expect(tester.takeException(), isNull);
  });

  testWidgets('a library switch enables only its own extension', (
    tester,
  ) async {
    final changes = <bool>[];
    final bridge = _CatalogBridge()..onEnabledChanged = changes.add;
    await tester.pumpWidget(_manager(bridge));
    await tester.pumpAndSettle();

    final switches = find.byType(Switch);
    expect(switches, findsNWidgets(3));
    expect(tester.widget<Switch>(switches.first).value, isFalse);

    await tester.tap(switches.first);
    await tester.pumpAndSettle();

    expect(changes, <bool>[true]);
    expect(
      tester
          .widgetList<Switch>(find.byType(Switch))
          .every((item) => item.value),
      isTrue,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets('official extensions with a declared scope install directly', (
    tester,
  ) async {
    final bridge = _CatalogBridge();
    await tester.pumpWidget(_manager(bridge));
    await tester.pumpAndSettle();
    await tester.tap(find.text('市场'));
    await tester.pumpAndSettle();

    expect(find.text('Official Extra'), findsOneWidget);
    final install = find.text('获取').first;
    await tester.ensureVisible(install);
    await tester.tap(install);
    await tester.pumpAndSettle();

    expect(bridge.imports, <String>['official_extra']);
    expect(tester.takeException(), isNull);
  });

  testWidgets('official see all opens an offline list with install actions', (
    tester,
  ) async {
    final bridge = _CatalogBridge();
    String? openedRoute;
    AppRouterGateway.install(
      handler: (routeId, args, source) => openedRoute = routeId,
      reset: (routeId, args, source) => openedRoute = routeId,
    );
    addTearDown(AppRouterGateway.clear);
    await tester.pumpWidget(_manager(bridge));
    await tester.pumpAndSettle();
    await tester.tap(find.text('市场'));
    await tester.pumpAndSettle();

    final seeAll = find.descendant(
      of: _sectionHeader('官方扩展'),
      matching: find.byType(StoreSeeAllButton),
    );
    expect(seeAll, findsOneWidget);
    await tester.ensureVisible(seeAll);
    await tester.tap(seeAll);
    expect(openedRoute, 'native.official_extensions');

    bridge.marketRequests.clear();
    await tester.pumpWidget(
      _manager(
        bridge,
        child: OfficialExtensionsScreen(
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.text('Official Extra'), findsOneWidget);
    expect(bridge.marketRequests, isEmpty);
    await tester.tap(find.text('获取'));
    await tester.pumpAndSettle();
    expect(bridge.imports, <String>['official_extra']);
    expect(tester.takeException(), isNull);
  });

  testWidgets('paused plugins and local copies stay out of attention', (
    tester,
  ) async {
    final bridge = _CatalogBridge()
      ..dependencyEntries.add(
        _entry(
          id: 'characters',
          kind: 'toolpkg',
          source: 'builtin',
          enabled: true,
          scope: 'space',
          runtimeState: 'paused',
        ),
      )
      ..shadowed.addAll(const [
        core_proxy.ShadowedExtension(kind: 'package', id: 'characters'),
        core_proxy.ShadowedExtension(kind: 'skill', id: 'skill'),
      ]);
    await tester.pumpWidget(_manager(bridge));
    await tester.pumpAndSettle();
    expect(find.text('需要处理'), findsNothing);
    await tester.tap(find.text('按状态'));
    await tester.pumpAndSettle();
    expect(_sectionHeader('已暂停'), findsOneWidget);
    expect(find.text('Demo characters'), findsOneWidget);
    await tester.tap(find.byTooltip('更多'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('管理重复副本'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('全选'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('删除所选'));
    await tester.pumpAndSettle();
    expect(bridge.shadowed, hasLength(2));
    expect(find.text('删除本机副本'), findsOneWidget);
    await tester.tap(find.text('删除'));
    await tester.pumpAndSettle();
    expect(bridge.shadowed, isEmpty);
    expect(bridge.deletedDiagnostics, isEmpty);
    expect(find.text('Demo characters'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('detail removes only its own local copy after confirmation', (
    tester,
  ) async {
    final bridge = _CatalogBridge()
      ..shadowed.addAll(const [
        core_proxy.ShadowedExtension(kind: 'skill', id: 'skill'),
        core_proxy.ShadowedExtension(kind: 'package', id: 'skill'),
      ]);
    await tester.pumpWidget(
      _manager(
        bridge,
        child: ExtensionDetailScreen(
          kind: 'skill',
          id: 'skill',
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('删除本机副本'));
    await tester.tap(find.text('删除本机副本'));
    await tester.pumpAndSettle();
    expect(bridge.shadowed, hasLength(2));
    await tester.tap(find.text('删除'));
    await tester.pumpAndSettle();
    expect(bridge.shadowed.single.kind, 'package');
    expect(bridge.skillDeleted, isFalse);
    expect(find.text('删除本机副本'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('load diagnostics only offer deletion for installed sources', (
    tester,
  ) async {
    final bridge = _CatalogBridge();
    bridge.diagnostics.addAll(const <core_proxy.ExtensionCatalogDiagnostic>[
      core_proxy.ExtensionCatalogDiagnostic(
        sourcePath: 'assets/plugins/buildin/failed.toolpkg',
        packageId: null,
        displayName: 'Bundled load failure',
        code: 'toolpkg_load_failed',
        message: 'Syntax error',
        packageKind: 'toolpkg',
        canDelete: false,
      ),
      core_proxy.ExtensionCatalogDiagnostic(
        sourcePath: '/runtime/extensions/device/packages/broken.toolpkg',
        packageId: null,
        displayName: 'Broken installed archive',
        code: 'toolpkg_load_failed',
        message: 'Invalid archive',
        packageKind: 'toolpkg',
        canDelete: true,
      ),
    ]);
    await tester.pumpWidget(_manager(bridge));
    await tester.pumpAndSettle();
    await tester.tap(find.text('2 条加载诊断'));
    await tester.pumpAndSettle();

    expect(find.byTooltip('此加载错误没有可删除的安装来源'), findsOneWidget);
    expect(find.byIcon(Icons.warning_amber_rounded), findsNothing);
    expect(find.byTooltip('删除失败来源'), findsOneWidget);
    await tester.tap(find.byTooltip('删除失败来源'));
    await tester.pumpAndSettle();

    expect(bridge.deletedDiagnostics, <String>[
      '/runtime/extensions/device/packages/broken.toolpkg',
    ]);
    expect(find.text('Broken installed archive'), findsNothing);
    expect(find.text('Bundled load failure'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('failed local and market imports can be cleared from diagnostics', (
    tester,
  ) async {
    const path = '/storage/emulated/0/Download/Apktool-3.0.3-Operit.toolpkg';
    const marketPath =
        '/operitapp/data/cache/toolpkg/.market-download-123/qqbot-1.5.2.toolpkg';
    final bridge = _CatalogBridge();
    bridge.diagnostics.addAll(const <core_proxy.ExtensionCatalogDiagnostic>[
      core_proxy.ExtensionCatalogDiagnostic(
        sourcePath: path,
        packageId: null,
        displayName: path,
        code: 'import_failed',
        message: 'Cannot access file at path: $path',
        packageKind: 'package',
        canDelete: true,
      ),
      core_proxy.ExtensionCatalogDiagnostic(
        sourcePath: marketPath,
        packageId: null,
        displayName: marketPath,
        code: 'market_import_failed',
        message: 'A package with this name already exists',
        packageKind: 'market_artifact',
        canDelete: true,
      ),
    ]);
    await tester.pumpWidget(_manager(bridge));
    await tester.pumpAndSettle();
    await tester.tap(find.text('2 条加载诊断'));
    await tester.pumpAndSettle();

    expect(find.byTooltip('删除失败记录'), findsNWidgets(2));
    await tester.tap(find.byTooltip('删除失败记录').last);
    await tester.pumpAndSettle();
    expect(bridge.deletedDiagnostics, <String>[marketPath]);
    expect(find.text(marketPath), findsNothing);
    expect(find.text(path), findsOneWidget);

    await tester.tap(find.byTooltip('删除失败记录'));
    await tester.pumpAndSettle();

    expect(bridge.deletedDiagnostics, <String>[marketPath, path]);
    expect(find.text(path), findsNothing);
    expect(find.text('已经全部处理完了。'), findsOneWidget);
    expect(find.text('1 条加载诊断'), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('location grouping separates shared and device-only extensions', (
    tester,
  ) async {
    final bridge = _CatalogBridge();
    await tester.pumpWidget(_manager(bridge));
    await tester.pumpAndSettle();
    expect(find.text('设备'), findsNothing);
    await tester.tap(find.text('按位置'));
    await tester.pumpAndSettle();

    expect(_sectionHeader('设备空间'), findsOneWidget);
    expect(_sectionHeader('仅本机'), findsOneWidget);
    expect(find.text('Demo skill'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  for (final committedRange in [
    TextRange.empty,
    const TextRange.collapsed(2),
  ]) {
    testWidgets(
      'market search updates on composition-only commit $committedRange',
      (tester) async {
        tester.platformDispatcher.localesTestValue = const [Locale('zh')];
        addTearDown(tester.platformDispatcher.clearLocalesTestValue);
        final bridge = _CatalogBridge()..marketTotal = 4;
        bridge.marketPages[('updated', 1)] = [
          const core_proxy.MarketEntrySummary(
            id: 'alpha',
            type: 'package',
            title: 'Alpha',
          ),
          core_proxy.MarketEntrySummary.fromJson({
            'id': 'unrelated',
            'type': 'package',
            'title': 'Other plugin',
          }),
        ];
        bridge.marketPages[('updated', 2)] = [
          const core_proxy.MarketEntrySummary(
            id: 'beta',
            type: 'package',
            title: 'Beta',
          ),
          core_proxy.MarketEntrySummary.fromJson({
            'id': 'search',
            'type': 'package',
            'title': '搜索助手',
          }),
        ];
        await tester.pumpWidget(_manager(bridge));
        await tester.pumpAndSettle();
        await tester.tap(find.text('市场'));
        await tester.pumpAndSettle();
        await tester.tap(find.byTooltip('搜索（Ctrl+F）'));
        await tester.pumpAndSettle();

        tester.testTextInput.updateEditingValue(
          const TextEditingValue(
            text: '搜索',
            selection: TextSelection.collapsed(offset: 2),
            composing: TextRange(start: 0, end: 2),
          ),
        );
        await tester.pumpAndSettle();
        expect(tester.widget<MarketPane>(find.byType(MarketPane)).query, '');

        tester.testTextInput.updateEditingValue(
          TextEditingValue(
            text: '搜索',
            selection: const TextSelection.collapsed(offset: 2),
            composing: committedRange,
          ),
        );
        await tester.pumpAndSettle();
        expect(tester.widget<MarketPane>(find.byType(MarketPane)).query, '搜索');
        expect(find.text('搜索助手'), findsOneWidget);
        expect(find.text('Other plugin'), findsNothing);

        await tester.enterText(find.byType(TextField), 'no-match');
        await tester.pumpAndSettle();
        expect(find.text('市场里没有找到「no-match」'), findsOneWidget);

        tester.testTextInput.updateEditingValue(
          const TextEditingValue(
            text: '搜索',
            selection: TextSelection.collapsed(offset: 2),
            composing: TextRange(start: 0, end: 2),
          ),
        );
        await tester.pumpAndSettle();
        expect(
          tester.widget<MarketPane>(find.byType(MarketPane)).query,
          'no-match',
        );
        await tester.testTextInput.receiveAction(TextInputAction.search);
        await tester.pumpAndSettle();
        expect(tester.widget<MarketPane>(find.byType(MarketPane)).query, '搜索');
        expect(find.text('搜索助手'), findsOneWidget);

        await tester.tap(find.byTooltip('关闭搜索'));
        await tester.pumpAndSettle();
        expect(tester.widget<MarketPane>(find.byType(MarketPane)).query, '');
        expect(tester.takeException(), isNull);
        expect(
          bridge.marketRequests.where((request) => request.$1 == 'updated'),
          [('updated', 1), ('updated', 2)],
        );
        await tester.pumpWidget(const SizedBox.shrink());
      },
    );
  }

  for (final failExtraPage in [false, true]) {
    testWidgets(
      'recommendations read at most three recent pages (failure: $failExtraPage)',
      (tester) async {
        final bridge = _CatalogBridge()..marketTotal = 20;
        core_proxy.MarketEntrySummary entry(String id, int downloads) =>
            core_proxy.MarketEntrySummary.fromJson({
              'id': id,
              'type': 'package',
              'title': id,
              'updatedAt': '2026-11-05T12:00:00Z',
              'downloads': downloads,
            });
        bridge.marketPages[('updated', 1)] = [
          entry('first', 1),
          entry('first-b', 0),
        ];
        bridge.marketPages[('updated', 2)] = [
          entry('second', 10),
          entry('second-b', 0),
        ];
        bridge.marketPages[('updated', 3)] = [
          entry('third', 1000),
          entry('third-b', 0),
        ];
        bridge.marketPages[('downloads', 1)] = [
          entry('old-downloads', 1000000),
        ];
        bridge.marketPages[('likes', 1)] = [entry('old-likes', 1000000)];
        if (failExtraPage) bridge.failedMarketPage = 2;
        await tester.pumpWidget(_manager(bridge));
        await tester.pumpAndSettle();
        await tester.tap(find.text('市场'));
        await tester.pumpAndSettle();
        expect(
          bridge.marketRequests.where((request) => request.$1 == 'updated'),
          [('updated', 1), ('updated', 2), ('updated', 3)],
        );
        expect(
          tester
              .widget<StoreFeaturedBanner>(
                find.byType(StoreFeaturedBanner).first,
              )
              .entry
              .id,
          'third',
        );
        expect(
          tester
              .widgetList<StoreFeaturedBanner>(find.byType(StoreFeaturedBanner))
              .map((banner) => banner.entry.id),
          isNot(contains(startsWith('old-'))),
        );
        expect(find.text('推荐 · 插件'), findsWidgets);
        expect(find.text('市场暂时无法连接'), findsNothing);
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
      },
    );
  }

  testWidgets(
    'recent listings group rows by date; other sorts have no date headings',
    (tester) async {
      final bridge = _CatalogBridge();
      final entries = [
        for (final (id, date) in [
          ('a', '2026-11-05'),
          ('b', '2026-11-05'),
          ('c', '2026-11-04'),
        ])
          core_proxy.MarketEntrySummary.fromJson({
            'id': id,
            'type': 'package',
            'title': id,
            'updatedAt': '${date}T12:00:00Z',
          }),
      ];
      bridge.marketTotal = entries.length;
      bridge.marketPageSize = entries.length;
      bridge.marketPages[('updated', 1)] = entries;
      bridge.marketPages[('downloads', 1)] = entries;
      final sort = ValueNotifier(MarketSortOption.updated);
      addTearDown(sort.dispose);
      await tester.pumpWidget(
        _manager(
          bridge,
          child: ValueListenableBuilder(
            valueListenable: sort,
            builder: (context, value, child) => StoreMarketListing(
              clients: GeneratedCoreProxyClients(bridge),
              sort: value,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('2026-11-05'), findsOneWidget);
      expect(find.text('2026-11-04'), findsOneWidget);
      expect(find.text('a'), findsOneWidget);
      expect(find.text('b'), findsOneWidget);
      sort.value = MarketSortOption.downloads;
      await tester.pumpAndSettle();
      expect(find.text('2026-11-05'), findsNothing);
      expect(find.text('2026-11-04'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'Chinese market categories show localized titles and descriptions',
    (tester) async {
      tester.platformDispatcher.localesTestValue = const [Locale('zh')];
      addTearDown(tester.platformDispatcher.clearLocalesTestValue);
      final bridge = _CatalogBridge();
      bridge.categories.add(
        const core_proxy.MarketCategoryInfo(
          id: 'search_research',
          name: 'Search & Research',
          description: 'Search engines, research tools, knowledge retrieval',
        ),
      );
      await tester.pumpWidget(_manager(bridge));
      await tester.pumpAndSettle();
      await tester.tap(find.text('市场'));
      await tester.pumpAndSettle();
      await tester.scrollUntilVisible(
        find.text('搜索与研究'),
        250,
        scrollable: find.descendant(
          of: find.byType(MarketPane),
          matching: find.byWidgetPredicate(
            (widget) =>
                widget is Scrollable &&
                widget.axisDirection == AxisDirection.down,
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('Search & Research'), findsNothing);
      expect(find.text('搜索引擎、研究工具与知识检索'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
}

Finder _sectionHeader(String title) => find.byWidgetPredicate(
  (widget) => widget is StoreSectionHeader && widget.title == title,
);

/// Renders the shell top bar the screen fills, so tabs are reachable.
Widget _manager(_CatalogBridge bridge, {Widget? child}) {
  final topBar = TopBarController();
  addTearDown(topBar.dispose);
  return OperitTheme(
    initialThemePreferenceSnapshot:
        UserPreferencesManager.defaultThemePreferenceSnapshot,
    initialThemeIsReady: false,
    unconfiguredChildEnabled: true,
    hostInteractionHostsEnabled: false,
    child: TopBarScope(
      controller: topBar,
      child: AnimatedBuilder(
        animation: topBar,
        child:
            child ??
            PackageManagerScreen(clients: GeneratedCoreProxyClients(bridge)),
        builder: (context, child) => Scaffold(
          appBar: AppBar(
            title: topBar.titleContent?.content(context),
            actions: topBar.actions?.call(context),
          ),
          body: child,
        ),
      ),
    ),
  );
}

core_proxy.ExtensionCatalogEntry _entry({
  required String id,
  required String kind,
  required String source,
  bool deprecated = false,
  String? replacement,
  bool enabled = false,
  bool hasUi = false,
  String runtimeState = 'ready',
  String scope = 'device',
  String version = '1.0.0',
}) {
  return core_proxy.ExtensionCatalogEntry(
    id: id,
    kind: kind,
    source: source,
    displayName: 'Demo $id',
    deprecated: deprecated,
    replacement: replacement,
    description: 'Demo description',
    version: version,
    authors: const <String>['Operit'],
    category: kind,
    scope: scope,
    activationState: enabled ? 'enabled' : 'disabled',
    runtimeState: runtimeState,
    updateState: 'noSource',
    isCustomized: false,
    marketEntryId: null,
    installedMarketVersionId: null,
    logoResourceKey: null,
    logoMimeType: null,
    toolCount: 0,
    subpackageCount: 0,
    uiModuleCount: 0,
    hasUi: hasUi,
    chatSidebarEntryIds: const <String>[],
    dependencyIssueCount: 0,
  );
}

Map<String, Object?> _fileImportResult({
  required String id,
  required String format,
  required String scope,
}) {
  final extension = switch (format) {
    'javascript' => 'js',
    'typescript' => 'ts',
    _ => format,
  };
  return <String, Object?>{
    'packageName': id,
    'packageFormat': format,
    'storedPath': '/operitapp/data/extensions/$scope/packages/$id.$extension',
    'sourceNotice': null,
  };
}

/// Locates the installation avatar in the open environment editor.
CatalogEntryAvatar _environmentAvatar(WidgetTester tester) => tester.widget(
  find.descendant(
    of: find.byType(PackageEnvironmentVariablesDialog),
    matching: find.byType(CatalogEntryAvatar),
  ),
);

const _tokenVariable = core_proxy.EnvVar(
  name: 'TOKEN',
  description: core_proxy.LocalizedText(values: {}),
  requiredValue: true,
  defaultValue: null,
);

class _CatalogBridge extends OperitRuntimeBridge {
  core_proxy.ToolPkgContainerRuntime runtime = _toolpkgRuntime();
  core_proxy.ToolPkgContainerDetails? details;
  core_proxy.ToolPackage? packageTools;
  Map<String, core_proxy.ToolPackage> availablePackages = const {};
  Map<String, Map<String, String>> environmentValues = const {};
  int environmentWrites = 0;
  final requestedPackageTools = <String>[];
  final requestedUiModules = <String>[];
  final dependencyRuntimes = <core_proxy.ToolPkgContainerRuntime>[];
  final dependencyEntries = <core_proxy.ExtensionCatalogEntry>[];
  bool skillDeleted = false;
  bool externalToolpkg = false;
  bool toolpkgDeleted = false;
  bool packageDeleteSucceeds = true;
  int snapshotReads = 0;
  final marketPages = <(String, int), List<core_proxy.MarketEntrySummary>>{};
  final marketRequests = <(String, int)>[];
  int marketTotal = 0;
  int marketPageSize = 2;
  int? failedMarketPage;
  final categories = <core_proxy.MarketCategoryInfo>[];
  bool enabled = false;
  Object? mcpStartupFailure;
  int mcpStartAttempts = 0;
  final imports = <String>[];
  void Function(String id)? onBundledImported;
  final bundledCandidates = <core_proxy.ExtensionCatalogCandidate>[
    const core_proxy.ExtensionCatalogCandidate(
      id: 'official_extra',
      kind: 'toolpkg',
      displayName: 'Official Extra',
      description: 'Offline extension',
      version: '1.1.0',
      authors: <String>['Operit'],
      category: 'ToolPkg',
      requiredScope: 'device',
      toolCount: 1,
      subpackageCount: 0,
    ),
  ];
  final scopeMoves = <String>[];
  final scopeMoveRequests = <({String kind, String id, String scope})>[];
  final packageFileImports = <String>[];
  Map<String, Object?>? fileImportResult;
  core_proxy.ExtensionCatalogEntry? fileInstalledEntry;
  core_proxy.ExtensionCatalogEntry? fileImportedEntry;
  Object? fileImportFailure;
  bool rejectScopeChanges = false;
  final shadowed = <core_proxy.ShadowedExtension>[];
  final diagnostics = <core_proxy.ExtensionCatalogDiagnostic>[];
  final deletedDiagnostics = <String>[];
  void Function(bool enabled)? onEnabledChanged;

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    return switch (request.propertyName) {
      'extensionCatalogRevisionFlow' => Stream<CoreEvent>.multi((controller) {
        controller.add(_event(request, 1));
        final subscription = ToolPkgCatalogChangeBus.listenChanges((_) {
          controller.add(_event(request, 1));
        });
        controller.onCancel = () {
          unawaited(subscription.cancel());
        };
      }),
      // Watches stay open like Core's, so nothing resubscribes mid-test.
      'deviceSpaceSnapshotFlow' => Stream<CoreEvent>.multi((controller) {
        controller.add(_event(request, _deviceSpace().toJson()));
      }),
      'spaceSyncProgressFlow' => Stream<CoreEvent>.multi((controller) {
        controller.add(_event(request, <Object?>[]));
      }),
      _ => throw StateError('Unexpected watch: ${request.propertyName}'),
    };
  }

  CoreEvent _event(CoreWatchRequest request, Object? value) => CoreEvent.raw(
    requestId: request.requestId,
    target: request.target,
    propertyName: request.propertyName,
    kind: 'Changed',
    valueBytes: encodeCoreLink(value),
    decodeValue: decodeCoreLink<Object?>,
  );

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async =>
      encodeCoreLink({'Ok': await call(request)});

  @override
  Future<Object?> call(CoreCallRequest request) async {
    switch (request.methodName) {
      case 'getAllMCPServers':
        return <String, Object?>{
          'mcp': <String, Object?>{'url': 'https://api.githubcopilot.com/mcp/'},
        };
      case 'getAllPluginMetadata':
      case 'getAllServerStatus':
        return <String, Object?>{};
      case 'runCoreCommand':
        expect((request.args as Map)['args'], <String>['mcp', 'start', 'mcp']);
        mcpStartAttempts += 1;
        final failure = mcpStartupFailure;
        if (failure != null) throw failure;
        return <String, Object?>{'stdout': 'MCP server started: mcp', 'stderr': ''};
      case 'readSkillContent':
        return '# Demo skill';
      case 'deleteSkill':
        skillDeleted = true;
        return true;
      case 'getToolPkgContainerRuntimes':
        return <Object?>[
          runtime.toJson(),
          for (final item in dependencyRuntimes) item.toJson(),
        ];
      case 'getToolPkgContainerDetails':
        return details?.toJson();
      case 'getExecutableAvailablePackages':
        return {packageTools!.name: packageTools!.toJson()};
      case 'getAvailablePackages':
        return {
          for (final entry in availablePackages.entries)
            entry.key: entry.value.toJson(),
        };
      case 'getEnabledPackageNames':
        return <String>[
          if (enabled) runtime.packageName,
          for (final subpackage in details?.subpackages ?? const <core_proxy.ToolPkgSubpackageInfo>[])
            if (subpackage.enabled) subpackage.packageName,
        ];
      case 'getPackageEnvironment':
        final packageName = (request.args as Map)['packageName'] as String;
        if (packageTools == null || packageTools!.name != packageName) {
          return {
            'ownerId': runtime.packageName,
            'variables': Map<String, String>.of(
              environmentValues[runtime.packageName] ??
                  const <String, String>{},
            ),
          };
        }
        return {
          'ownerId': packageTools!.category == 'toolpkg'
              ? 'toolpkg'
              : packageTools!.name,
          'variables': {'TOKEN': 'stored'},
        };
      case 'editPackageEnvironment':
        final args = request.args as Map;
        environmentWrites++;
        environmentValues = {
          ...environmentValues,
          runtime.packageName: {
            ...?environmentValues[runtime.packageName],
            for (final entry in (args['changes'] as Map).entries)
              if (entry.value != null) entry.key as String: entry.value as String,
          },
        };
        return null;
      case 'getPackageTools':
        final packageName = (request.args as Map)['packageName'] as String;
        requestedPackageTools.add(packageName);
        return packageTools?.toJson();
      case 'getToolPkgComposeDslScript':
        requestedUiModules.add((request.args as Map)['uiModuleId'] as String);
        return 'module.exports = {};';
      case 'getToolPkgComposeDslScreenPath':
        return '${(request.args as Map)['uiModuleId']}.ui.js';
      case 'acquireToolPkgExecutionEngine':
        return Completer<Object?>().future;
      case 'releaseToolPkgExecutionEngine':
        return null;
      case 'deletePackage':
        if (!packageDeleteSucceeds) {
          return false;
        }
        toolpkgDeleted = true;
        return true;
      case 'getExtensionCatalogSnapshot':
        snapshotReads += 1;
        return _snapshot().toJson();
      case 'addPackageFileFromExternalStorageResult':
        packageFileImports.add((request.args as Map)['filePath'] as String);
        final failure = fileImportFailure;
        if (failure != null) throw failure;
        final result = fileImportResult;
        if (result == null) {
          throw StateError('Package import result is missing');
        }
        fileInstalledEntry = fileImportedEntry ?? fileInstalledEntry;
        return result;
      case 'deleteShadowedExtension':
        final args = request.args as Map;
        shadowed.removeWhere(
          (copy) => copy.kind == args['kind'] && copy.id == args['id'],
        );
        return null;
      case 'deleteExtensionCatalogDiagnostic':
        final diagnostic = (request.args as Map)['diagnostic'] as Map;
        final path = diagnostic['sourcePath'] as String;
        deletedDiagnostics.add(path);
        diagnostics.removeWhere((item) => item.sourcePath == path);
        return true;
      case 'getInstalledMarketVersions':
        return <String, String>{};
      case 'getPublishablePackageSources':
        return <Object?>[];
      case 'isLoggedIn':
        return false;
      case 'get_list_page':
        final args = request.args as Map;
        final sort = args['sort'] as String;
        final page = args['page'] as int;
        marketRequests.add((sort, page));
        if (page == failedMarketPage) {
          throw StateError('Extra page unavailable');
        }
        return core_proxy.MarketListPage(
          generatedAt: null,
          sort: sort,
          page: page,
          pageSize: marketPageSize,
          total: marketTotal,
          items: marketPages[(sort, page)] ?? <core_proxy.MarketEntrySummary>[],
        ).toJson();
      case 'get_manifest':
        return core_proxy.MarketManifest(
          ok: true,
          marketVersion: 1,
          generatedAt: null,
          types: <core_proxy.MarketTypeInfo>[],
          formatVersions: <core_proxy.MarketFormatInfo>[],
          categories: categories,
          states: <core_proxy.MarketStateInfo>[],
        ).toJson();
      case 'enableToolPkgContainer':
        enabled = true;
        onEnabledChanged?.call(true);
        return 'Enabled';
      case 'importBundledExternalToolPkgContainer':
        final id = (request.args as Map)['containerPackageName'] as String;
        imports.add(id);
        onBundledImported?.call(id);
        return 'Imported';
      case 'setExtensionScope':
        final scopeArgs = request.args as Map;
        final id = scopeArgs['id'] as String;
        final scope = scopeArgs['scope'] as String;
        scopeMoves.add(id);
        scopeMoveRequests.add((
          kind: scopeArgs['kind'] as String,
          id: id,
          scope: scope,
        ));
        final current = fileInstalledEntry;
        if (current != null && current.id == id) {
          if (rejectScopeChanges && current.scope != scope) {
            throw StateError('Plugin database scope moves are not supported');
          }
          fileInstalledEntry = _entry(
            id: current.id,
            kind: current.kind,
            source: current.source,
            scope: scope,
            enabled: current.activationState == 'enabled',
            version: current.version,
          );
        }
        return null;
    }
    throw StateError('Unexpected catalog call: ${request.methodName}');
  }

  core_proxy.RuntimeDeviceSpaceSnapshot _deviceSpace() {
    return const core_proxy.RuntimeDeviceSpaceSnapshot(
      space: core_proxy.CoreSpace(
        spaceId: 'space',
        spaceName: 'Home',
        spaceRevision: 1,
        members: <String>['this'],
      ),
      topology: core_proxy.RuntimeDeviceSpaceTopology(
        currentDeviceId: 'this',
        devices: <core_proxy.RuntimeDeviceSpaceDevice>[
          core_proxy.RuntimeDeviceSpaceDevice(
            deviceId: 'this',
            userName: 'tester',
            deviceName: 'Desk',
            platform: 'windows',
            model: 'PC',
            coreVersion: null,
            protocolVersion: 1,
            online: true,
            relayHops: null,
            relayPath: <String>[],
            currentIdentity: null,
          ),
        ],
        connections: <core_proxy.RuntimeDeviceSpaceConnection>[],
      ),
    );
  }

  core_proxy.ExtensionCatalogSnapshot _snapshot() {
    final toolpkg = _entry(
      id: 'toolpkg',
      kind: 'toolpkg',
      source: externalToolpkg ? 'manual' : 'builtin',
      enabled: enabled,
      hasUi: runtime.navigationEntries.isNotEmpty,
    );
    return core_proxy.ExtensionCatalogSnapshot(
      revision: 1,
      installed: <core_proxy.ExtensionCatalogEntry>[
        if (!toolpkgDeleted) toolpkg,
        ...dependencyEntries,
        ?fileInstalledEntry,
        if (!skillDeleted)
          _entry(
            id: 'skill',
            kind: 'skill',
            source: 'market',
            enabled: true,
            scope: 'space',
          ),
        _entry(id: 'mcp', kind: 'mcp', source: 'manual', enabled: true),
      ],
      bundledAvailable: bundledCandidates,
      shadowed: List.of(shadowed),
      diagnostics: List<core_proxy.ExtensionCatalogDiagnostic>.of(diagnostics),
    );
  }
}

core_proxy.ToolPkgManifestRequirement _requirement(
  String id, {
  String? min,
  String? max,
}) => core_proxy.ToolPkgManifestRequirement(
  id: id,
  description: '',
  minVersion: min,
  maxVersion: max,
);

/// Supplies complete metadata for the external plugin used by the delete flow.
core_proxy.ToolPkgContainerRuntime _toolpkgRuntime({
  String id = 'toolpkg',
  Map<String, String> displayNames = const {},
  List<core_proxy.ToolPkgDependencyIssue> dependencyIssues = const [],
  List<core_proxy.ToolPkgManifestRequirement> requires = const [],
  List<core_proxy.ToolPkgManifestRequirement> optionalRequires = const [],
  List<core_proxy.ToolPkgUiRouteRuntime> uiRoutes = const [],
  List<core_proxy.ToolPkgNavigationEntryRuntime> navigationEntries = const [],
}) => core_proxy.ToolPkgContainerRuntime(
  packageName: id,
  displayName: core_proxy.LocalizedText(
    values: {'en': 'Demo $id', ...displayNames},
  ),
  description: core_proxy.LocalizedText(values: {'en': 'Demo description'}),
  version: '1.0.0',
  apiVersion: '2.0.0',
  publicApi: null,
  publicApis: [],
  requires: requires,
  suspends: [],
  optionalRequires: optionalRequires,
  dependencyIssues: dependencyIssues,
  manifestExtensions: {},
  author: ['Operit'],
  mainEntry: 'main.js',
  themes: [],
  license: null,
  sourceType: core_proxy.ToolPkgSourceType.externalValue,
  sourcePath: '/runtime/extensions/device/packages/demo.toolpkg',
  subpackages: [],
  resources: [],
  wasmModules: [],
  workflowTemplates: [],
  workspaceTemplates: [],
  uiModules: [],
  uiRoutes: uiRoutes,
  chatComposerSlots: [],
  navigationEntries: navigationEntries,
  desktopWidgets: [],
  appLifecycleHooks: [],
  messageProcessingPlugins: [],
  messageTransformHooks: [],
  messageStreamTransforms: [],
  xmlRenderPlugins: [],
  inputMenuTogglePlugins: [],
  chatInputHooks: [],
  chatViewHooks: [],
  chatMessageHooks: [],
  chatLifecycleHooks: [],
  chatMessageMenuItems: [],
  chatRuntimeHooks: [],
  chatResponseHooks: [],
  hostEventHooks: [],
  toolLifecycleHooks: [],
  toolPermissionHooks: [],
  networkTlsProfiles: false,
  promptInputHooks: [],
  promptHistoryHooks: [],
  promptEstimateHistoryHooks: [],
  systemPromptComposeHooks: [],
  toolPromptComposeHooks: [],
  promptFinalizeHooks: [],
  promptEstimateFinalizeHooks: [],
  summaryGenerateHooks: [],
  coreCommands: [],
  aiProviders: [],
  manifestExtensionHandlers: [],
  logoResource: null,
  marketOrigin: null,
);

/// Runs the real package pages inside the retained shell page host.
class _CatalogScreen extends OperitScreen {
  const _CatalogScreen(this.child, {required this.inList})
    : super(routeTypeName: 'Catalog', keepAlive: inList);

  final Widget child;
  final bool inList;

  /// Keeps one retained page for the package list and one for the detail.
  @override
  String stableScreenKey() => inList ? 'packages' : 'detail';

  /// Supplies the page with the test runtime connection.
  @override
  Widget build(BuildContext context) => child;
}

/// Uses the production route retention policy with an in-memory Core connection.
class _DependencyDetailRoute extends ExtensionDetailScreenRoute {
  const _DependencyDetailRoute({required super.id, required this.clients})
    : super(kind: 'toolpkg');
  final GeneratedCoreProxyClients clients;
  @override
  Widget build(BuildContext context) =>
      ExtensionDetailScreen(kind: kind, id: id, clients: clients);
}

/// Uses the official list's production retention policy with a test connection.
class _OfficialListRoute extends OfficialExtensionsScreenRoute {
  /// Supplies the in-memory Core connection without overriding route retention.
  const _OfficialListRoute(this.clients);
  final GeneratedCoreProxyClients clients;

  /// Builds the real offline list and its catalog subscription lifecycle.
  @override
  Widget build(BuildContext context) =>
      OfficialExtensionsScreen(clients: clients);
}
