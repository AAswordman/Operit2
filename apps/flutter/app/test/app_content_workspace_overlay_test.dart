import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/ui/common/components/AdaptiveSidePanel.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceTopBarButton.dart';
import 'package:operit2/ui/main/MainLayoutController.dart';
import 'package:operit2/ui/main/TopBarController.dart';
import 'package:operit2/ui/main/components/AppContent.dart';
import 'package:operit2/ui/main/navigation/AppNavigationModels.dart';
import 'package:operit2/ui/main/screens/OperitScreens.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

/// Checks workspace attachment above the toolbar without recreating the chat.
void main() {
  testWidgets('workspace button updates its Chinese action after activation', (
    tester,
  ) async {
    var open = false;
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: StatefulBuilder(
            builder: (context, setState) => WorkspaceTopBarButton(
              open: open,
              hasBoundWorkspace: true,
              onPressed: () => setState(() => open = !open),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final button = find.semantics.byPredicate(
      (node) => node.getSemanticsData().flagsCollection.isButton,
    );
    expect(button.evaluate().single.label, '打开工作区');
    expect(button.evaluate().single.tooltip, '打开工作区');
    tester.semantics.tap(button);
    await tester.pumpAndSettle();
    expect(button.evaluate().single.label, '关闭工作区');
    expect(button.evaluate().single.tooltip, '关闭工作区');
    tester.semantics.tap(button);
    await tester.pumpAndSettle();
    expect(open, isFalse);
  });

  for (final width in [402.0, 900.0]) {
    testWidgets('workspace covers the toolbar and retains chat at $width', (
      tester,
    ) async {
      tester.view.physicalSize = Size(width, 820);
      tester.view.devicePixelRatio = 1;
      tester.view.padding = const FakeViewPadding(top: 24);
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPadding);
      final layout = MainLayoutController();
      final topBar = TopBarController();
      final entry = RouteEntry(instanceId: 'chat', routeId: 'ai_chat');
      final router = AppRouterState(entry);
      final open = ValueNotifier<bool>(false);
      topBar.setActions((_) => [
        WorkspaceTopBarButton(
          open: false,
          hasBoundWorkspace: true,
          onPressed: () => open.value = true,
        ),
      ]);
      addTearDown(layout.dispose);
      addTearDown(topBar.dispose);
      addTearDown(router.dispose);
      addTearDown(open.dispose);
      await tester.pumpWidget(
        OperitTheme(
          initialThemePreferenceSnapshot:
              UserPreferencesManager.defaultThemePreferenceSnapshot,
          initialThemeIsReady: false,
          unconfiguredChildEnabled: true,
          hostInteractionHostsEnabled: false,
          child: MainLayoutScope(
            controller: layout,
            child: Scaffold(
              body: AppContent(
                routerState: router,
                currentScreen: const _ChatRoute(),
                currentRouteEntry: entry,
                currentRouteTitle: 'Chat title',
                useTabletLayout: width >= 600,
                isTabletSidebarExpanded: false,
                canGoBack: false,
                enableNavigationAnimation: false,
                isNavigatingBack: false,
                topBarController: topBar,
                appBarEntries: [
                  for (var i = 0; i < (width >= 600 ? 2 : 1); i++)
                    NavigationEntrySpec(
                      entryId: 'plugin.$i',
                      routeId: 'route.$i',
                      surface: NavigationSurface.appBar,
                      title: 'Plugin $i',
                      icon: Icons.mic,
                    ),
                ],
                onGoBack: () {},
                onNavigationButtonPressed: () {},
                onAppBarEntrySelected: (_) {},
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final chat = tester.state(find.byType(TextField));
      await tester.enterText(find.byType(TextField), 'Keep this draft');
      final owner = Object();
      layout.setAttachment(
        (_, child) => ValueListenableBuilder<bool>(
          valueListenable: open,
          builder: (context, value, _) => AdaptiveSidePanel(
            open: value,
            onOpenChanged: (value) => open.value = value,
            layout: SidePanelLayout.overlay,
            animate: false,
            panel: ColoredBox(
              key: const ValueKey('workspace-surface'),
              color: Theme.of(context).colorScheme.surface,
              child: SafeArea(
                child: Align(
                  alignment: Alignment.topRight,
                  child: IconButton(
                    tooltip: 'Close workspace',
                    onPressed: () => open.value = false,
                    icon: const Icon(Icons.close),
                  ),
                ),
              ),
            ),
            child: child,
          ),
        ),
        owner: owner,
      );
      await tester.pumpAndSettle();
      expect(tester.state(find.byType(TextField)), same(chat));
      final workspaceButton = find.byType(WorkspaceTopBarButton);
      final workspaceIcon = find.descendant(
        of: workspaceButton,
        matching: find.byType(SvgPicture),
      );
      final pluginIcon = find.byIcon(
        width >= 600 ? Icons.extension_outlined : Icons.mic,
      );
      expect(
        tester.getCenter(workspaceIcon).dx - tester.getCenter(pluginIcon).dx,
        32,
      );
      final endGap = width - tester.getRect(workspaceButton).right;
      expect(endGap, width >= 600 ? 8 : 0);
      for (var cycle = 0; cycle < 2; cycle++) {
        await tester.tap(workspaceButton);
        await tester.pumpAndSettle();
        final surface = tester.getRect(
          find.byKey(const ValueKey('workspace-surface')),
        );
        expect(surface.top, 0);
        expect(surface.height, 820);
        expect(find.text('Chat title').hitTestable(), findsNothing);
        expect(
          tester.getRect(find.byTooltip('Close workspace')).top,
          greaterThanOrEqualTo(24),
        );
        await tester.tap(find.byTooltip('Close workspace'));
        await tester.pumpAndSettle();
        expect(open.value, isFalse);
        expect(find.text('Chat title').hitTestable(), findsOneWidget);
        expect(find.text('Keep this draft'), findsOneWidget);
        expect(tester.state(find.byType(TextField)), same(chat));
      }
      layout.clearAttachment(owner: owner);
      await tester.pumpAndSettle();
      expect(tester.state(find.byType(TextField)), same(chat));
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }
}

class _ChatRoute extends OperitScreen {
  /// Creates a chat fixture that owns its bottom system inset.
  const _ChatRoute()
    : super(routeTypeName: 'Chat', handlesBottomSafeArea: true);

  /// Builds retained editable content under the real main toolbar.
  @override
  Widget build(BuildContext context) => const TextField();
}
