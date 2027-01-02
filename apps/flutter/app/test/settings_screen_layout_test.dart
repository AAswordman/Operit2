import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/components/RetainedPage.dart';
import 'package:operit2/ui/features/settings/about/AboutOperitScreen.dart';
import 'package:operit2/ui/features/settings/components/SettingsCategoryList.dart';
import 'package:operit2/ui/features/settings/models/SettingsModels.dart';
import 'package:operit2/ui/features/settings/screens/SettingsScreen.dart';
import 'package:operit2/ui/main/MainLayoutController.dart';
import 'package:operit2/ui/main/TopBarController.dart';
import 'package:operit2/ui/main/components/AppContent.dart';
import 'package:operit2/ui/main/navigation/AppNavigationModels.dart';
import 'package:operit2/ui/main/screens/OperitScreens.dart';
import 'package:operit2/ui/main/screens/ScreenRouteRegistry.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:package_info_plus/package_info_plus.dart';

/// Verifies responsive settings layouts with installed application metadata.
void main() {
  setUp(() {
    PackageInfo.setMockInitialValues(
      appName: 'Operit2',
      packageName: 'app.operit',
      version: '2.0.0',
      buildNumber: '15',
      buildSignature: '',
    );
  });

  testWidgets('phone settings link directly to the token usage report', (
    tester,
  ) async {
    RouteEntry? openedRoute;
    AppRouterGateway.install(
      handler: (routeId, args, source) {
        openedRoute = RouteEntry(routeId: routeId, args: args, source: source);
      },
      reset: (routeId, args, source) => fail('Unexpected route reset'),
    );
    addTearDown(AppRouterGateway.clear);

    final availableWidth = ValueNotifier<double>(390);
    final hidden = ValueNotifier<bool>(false);
    final topBar = TopBarController();
    addTearDown(availableWidth.dispose);
    addTearDown(hidden.dispose);
    addTearDown(topBar.dispose);
    await _pumpSettings(
      tester,
      availableWidth,
      hidden,
      topBar,
      initialCategory: null,
    );
    await tester.pumpAndSettle();

    await tester.tap(find.text('Token Usage Report'));
    expect(
      openedRoute?.routeId,
      ScreenRouteRegistry.routeIdOf(const SettingsScreenRoute()),
    );
    expect(openedRoute?.args['category'], SettingsCategory.usage.name);
    expect(
      ScreenRouteRegistry.screenFromEntry(openedRoute!),
      isA<SettingsScreenRoute>().having(
        (screen) => screen.category,
        'category',
        SettingsCategory.usage,
      ),
    );
  });

  for (final width in <double>[340, 520, 759, 760, 920]) {
    testWidgets('settings use their available width: $width', (tester) async {
      final availableWidth = ValueNotifier<double>(width);
      final hidden = ValueNotifier<bool>(false);
      final topBar = TopBarController();
      addTearDown(availableWidth.dispose);
      addTearDown(hidden.dispose);
      addTearDown(topBar.dispose);
      await _pumpSettings(tester, availableWidth, hidden, topBar);
      await tester.pumpAndSettle();

      expect(
        find.byType(SettingsCategoryList),
        width >= 760 ? findsOneWidget : findsNothing,
      );
      expect(
        tester.getSize(find.byType(AboutOperitScreen)).width,
        width >= 760 ? width - 260 : width,
      );
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('cached settings retain layout until reactivated after resizing', (
    tester) async {
    final availableWidth = ValueNotifier<double>(920);
    final hidden = ValueNotifier<bool>(false);
    final topBar = TopBarController();
    addTearDown(availableWidth.dispose);
    addTearDown(hidden.dispose);
    addTearDown(topBar.dispose);
    await _pumpSettings(tester, availableWidth, hidden, topBar);
    await tester.pumpAndSettle();
    final state = tester.state(find.byType(SettingsScreen));

    hidden.value = true;
    await tester.pumpAndSettle();
    for (final width in <double>[800, 760, 744, 640, 520, 340, 520, 760, 920,
      ]) {
      availableWidth.value = width;
      await tester.pump();
      expect(
        tester.state(find.byType(SettingsScreen, skipOffstage: false)),
        same(state),
      );
      expect(
        find.byType(SettingsCategoryList, skipOffstage: false),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    }
    availableWidth.value = 340;
    await tester.pump();
    hidden.value = false;
    await tester.pumpAndSettle();
    expect(find.byType(SettingsCategoryList), findsNothing);
    expect(tester.getSize(find.byType(AboutOperitScreen)).width, 340);
    expect(tester.state(find.byType(SettingsScreen)), same(state));
    expect(tester.takeException(), isNull);
  },
  );

  testWidgets('wide settings place detail top bar in right pane', (
    tester,
  ) async {
    final availableWidth = ValueNotifier<double>(920);
    final hidden = ValueNotifier<bool>(false);
    final topBar = TopBarController();
    addTearDown(availableWidth.dispose);
    addTearDown(hidden.dispose);
    addTearDown(topBar.dispose);

    await _pumpSettings(tester, availableWidth, hidden, topBar);
    await tester.pumpAndSettle();

    expect(topBar.titleContent, isNull);
    final detailTopBar = find.byType(ThemeTopBarChrome);
    expect(detailTopBar, findsOneWidget);
    expect(tester.getTopLeft(detailTopBar).dx, 260);
    expect(tester.getSize(detailTopBar).width, 920 - 260);
    expect(
      find.descendant(of: detailTopBar, matching: find.text(
          AppLocalizations.of(
            tester.element(detailTopBar),
          )!.settingsCategoryAboutTitle,
        ),
      ),
      findsOneWidget,
    );
    expect(tester.getTopLeft(find.text('Settings')).dx, lessThan(260));

    availableWidth.value = 600;
    await tester.pumpAndSettle();
    expect(find.byType(ThemeTopBarChrome), findsNothing);
    expect(topBar.titleContent, isNotNull);
  });

  testWidgets('settings categories expose one selectable semantic action', (
    tester,
  ) async {
    var selected = SettingsCategory.model;
    final actions = <SettingsCategory>[];
    await tester.pumpWidget(
      OperitTheme(
        initialThemePreferenceSnapshot:
            UserPreferencesManager.defaultThemePreferenceSnapshot,
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: Scaffold(
          body: StatefulBuilder(
            builder: (context, setState) => SettingsCategoryList(
              selectedCategory: selected,
              onCategorySelected: (category) => setState(() {
                actions.add(category);
                selected = category;
              }),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final l10n = AppLocalizations.of(
      tester.element(find.byType(SettingsCategoryList)),
    )!;
    final model = SettingsCategorySpec.of(SettingsCategory.model, l10n);
    final local = SettingsCategorySpec.of(SettingsCategory.localModels, l10n);
    final modelNode = find.semantics.byLabel(
      RegExp(
        '^${RegExp.escape(model.title)}[\\s\\S]*${RegExp.escape(model.subtitle)}\$',
      ),
    );
    final localNode = find.semantics.byLabel(
      RegExp(
        '^${RegExp.escape(local.title)}[\\s\\S]*${RegExp.escape(local.subtitle)}\$',
      ),
    );
    for (final finder in [modelNode, localNode]) {
      expect(finder.evaluate(), hasLength(1));
      final data = finder.evaluate().single.getSemanticsData();
      expect(data.flagsCollection.isButton, isTrue);
      expect(data.hasAction(ui.SemanticsAction.tap), isTrue);
    }
    expect(
      modelNode.evaluate().single.flagsCollection.isSelected,
      ui.Tristate.isTrue,
    );
    expect(
      localNode.evaluate().single.flagsCollection.isSelected,
      ui.Tristate.isFalse,
    );
    tester.semantics.tap(localNode);
    await tester.pumpAndSettle();
    expect(actions, [SettingsCategory.localModels]);
    expect(
      modelNode.evaluate().single.flagsCollection.isSelected,
      ui.Tristate.isFalse,
    );
    expect(
      localNode.evaluate().single.flagsCollection.isSelected,
      ui.Tristate.isTrue,
    );
  });

  testWidgets('AppContent delegates wide settings top bar and back control', (
    tester,
  ) async {
    final previousLanguage = UserPreferencesManager.appLanguage.value;
    UserPreferencesManager.appLanguage.value = AppLanguage.chinese;
    addTearDown(
      () => UserPreferencesManager.appLanguage.value = previousLanguage,
    );
    tester.view.physicalSize = const Size(920, 900);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);

    final topBar = TopBarController();
    final layout = MainLayoutController();
    final entry = RouteEntry(
      instanceId: 'settings-about',
      routeId: ScreenRouteRegistry.routeIdOf(const SettingsScreenRoute()),
      args: <String, Object?>{'category': SettingsCategory.about.name},
    );
    final router = AppRouterState(entry);
    var wentBack = false;
    NavigationEntrySpec? tappedAppBarEntry;
    addTearDown(topBar.dispose);
    addTearDown(layout.dispose);
    addTearDown(router.dispose);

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
            child: Scaffold(
              body: AppContent(
                routerState: router,
                currentScreen: const SettingsScreenRoute(
                  category: SettingsCategory.about,
                ),
                currentRouteEntry: entry,
                currentRouteTitle: 'Settings',
                useTabletLayout: true,
                isTabletSidebarExpanded: false,
                canGoBack: true,
                enableNavigationAnimation: false,
                isNavigatingBack: false,
                topBarController: topBar,
                appBarEntries: const <NavigationEntrySpec>[
                  NavigationEntrySpec(
                    entryId: 'appbar.sample',
                    routeId: 'sample',
                    surface: NavigationSurface.appBar,
                    title: 'Sample Action',
                    icon: Icons.extension_outlined,
                  ),
                ],
                onGoBack: () => wentBack = true,
                onNavigationButtonPressed: () {},
                onAppBarEntrySelected: (selected) =>
                    tappedAppBarEntry = selected,
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();

    final detailTopBar = find.byType(ThemeTopBarChrome);
    expect(detailTopBar, findsOneWidget);
    expect(tester.getTopLeft(detailTopBar).dx, 260);
    expect(
      find.descendant(of: detailTopBar, matching: find.text(
          AppLocalizations.of(
            tester.element(detailTopBar),
          )!.settingsCategoryAboutTitle,
        ),
      ),
      findsOneWidget,
    );
    expect(
      find.descendant(of: detailTopBar, matching: find.byIcon(Icons.arrow_back),
      ),
      findsNothing,
    );

    final backButton = find.byIcon(Icons.arrow_back);
    expect(backButton, findsOneWidget);
    expect(find.byTooltip('后退'), findsOneWidget);
    expect(find.byTooltip('Back'), findsNothing);
    expect(tester.getTopLeft(backButton).dx, lessThan(260));
    await tester.tap(backButton);
    expect(wentBack, isTrue);

    final appBarButton = find.descendant(
      of: detailTopBar,
      matching: find.byIcon(Icons.extension_outlined),
    );
    expect(appBarButton, findsOneWidget);
    await tester.tap(appBarButton);
    expect(tappedAppBarEntry?.entryId, 'appbar.sample');
  });
}

/// Renders responsive settings inside a resizable desktop navigation area.
Future<void> _pumpSettings(
  WidgetTester tester,
  ValueNotifier<double> availableWidth,
  ValueNotifier<bool> hidden,
  TopBarController topBar, {
  SettingsCategory? initialCategory = SettingsCategory.about,
}) async {
  // A desktop window stays wide while navigation leaves less space for settings.
  tester.view.physicalSize = const Size(1200, 900);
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
      child: TopBarScope(
        controller: topBar,
        child: Scaffold(
          body: Align(
            alignment: Alignment.centerLeft,
            child: ValueListenableBuilder<double>(
              valueListenable: availableWidth,
              child: ValueListenableBuilder<bool>(
                valueListenable: hidden,
                child: SettingsScreen(initialCategory: initialCategory),
                builder: (context, offstage, child) =>
                    RetainedPage(active: !offstage, child: child!),
              ),
              builder: (context, width, child) =>
                  SizedBox(width: width, child: child),
            ),
          ),
        ),
      ),
    ),
  );
}
