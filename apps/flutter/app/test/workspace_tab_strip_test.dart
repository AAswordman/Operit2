import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceTabModels.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceFileOpener.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceTabStrip.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

Widget _app(Widget child) => OperitTheme(
  initialThemePreferenceSnapshot:
      UserPreferencesManager.defaultThemePreferenceSnapshot,
  initialThemeIsReady: false,
  unconfiguredChildEnabled: true,
  hostInteractionHostsEnabled: false,
  child: MaterialApp(
    locale: const Locale('zh'),
    supportedLocales: AppLocalizations.supportedLocales,
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    home: Scaffold(
      body: Align(alignment: Alignment.topLeft, child: child),
    ),
  ),
);

List<WorkspaceTab> _tabs() => [
  const WorkspaceTab(
    kind: WorkspaceTabKind.home,
    title: 'Home',
    icon: Icons.home,
    closable: false,
  ),
  const WorkspaceTab(
    kind: WorkspaceTabKind.filePreview,
    title: 'a.txt',
    icon: Icons.description,
  ),
  const WorkspaceTab(
    kind: WorkspaceTabKind.terminal,
    title: 'bash',
    icon: Icons.terminal,
  ),
  const WorkspaceTab(
    kind: WorkspaceTabKind.browser,
    title: 'Web',
    icon: Icons.public,
  ),
];

Future<void> _rightClick(WidgetTester tester, String title) async {
  await tester.tap(
    find.text(title),
    buttons: kSecondaryMouseButton,
    kind: PointerDeviceKind.mouse,
  );
  await tester.pumpAndSettle();
}

void main() {
  for (final width in [390.0, 1024.0]) {
    testWidgets(
      'file applications open in an anchored compact menu at $width',
      (tester) async {
        tester.view.devicePixelRatio = 1;
        tester.view.physicalSize = Size(width, 600);
        addTearDown(tester.view.resetDevicePixelRatio);
        addTearDown(tester.view.resetPhysicalSize);
        final openers = WorkspaceFileOpener.builtInsForPath('index.html');
        WorkspaceFileOpener? selected;
        await tester.pumpWidget(
          _app(
            WorkspaceTabStrip(
              tabs: const [
                WorkspaceTab(
                  kind: WorkspaceTabKind.filePreview,
                  title: 'index.html',
                  icon: Icons.description,
                  filePath: 'index.html',
                  previewKind: WorkspaceFilePreviewKind.html,
                ),
              ],
              selectedIndex: 0,
              onSelected: (_) {},
              onClosed: (_) {},
              onCloseTabs: (_) async {},
              onOpenWith: (tab, position) async {
                selected = await WorkspaceFileOpener.showMenu(
                  tester.element(find.byType(WorkspaceTabStrip)),
                  openers: openers,
                  selectedIdentity: openers.first.identity,
                  position: position,
                );
              },
            ),
          ),
        );
        await tester.pumpAndSettle();
        final button = find.byTooltip('打开方式');
        final trigger = tester.getRect(button);
        expect(trigger.size, const Size.square(18));
        await tester.tap(button);
        await tester.pumpAndSettle();
        expect(find.byType(SimpleDialog), findsNothing);
        expect(find.text('文本编辑器'), findsOneWidget);
        expect(find.text('网页预览'), findsOneWidget);
        expect(find.byIcon(Icons.check), findsOneWidget);
        final item = tester.getRect(
          find.byType(PopupMenuItem<WorkspaceFileOpener>).first,
        );
        expect(item.width, lessThanOrEqualTo(220));
        expect(item.height, 32);
        expect(item.top, greaterThanOrEqualTo(trigger.bottom));
        await tester.tap(find.text('网页预览'));
        await tester.pumpAndSettle();
        expect(selected?.kind, WorkspaceFilePreviewKind.html);
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets('compact docked plugin tab can return to the sidebar', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 600);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    int? closedIndex;
    await tester.pumpWidget(
      _app(
        WorkspaceTabStrip(
          tabs: const [
            WorkspaceTab(
              kind: WorkspaceTabKind.plugin,
              title: 'Docked plugin',
              icon: Icons.extension_outlined,
              pluginEntryId: 'plugin.entry',
              closable: false,
            ),
          ],
          selectedIndex: 0,
          onSelected: (_) {},
          onClosed: (index) => closedIndex = index,
          onCloseTabs: (_) async {},
        ),
      ),
    );
    await tester.tap(find.byIcon(Icons.close));
    expect(closedIndex, 0);
  });

  for (final width in [390.0, 1024.0]) {
    testWidgets('file opener has a fixed trailing button at width $width', (
      tester,
    ) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = Size(width, 600);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      final tabs = _tabs();
      WorkspaceTab? chosen;
      WorkspaceTab? dropped;
      int? selected;
      const targetKey = ValueKey('tab-drop-target');
      await tester.pumpWidget(
        _app(
          Column(
            children: [
              WorkspaceTabStrip(
                tabs: tabs,
                selectedIndex: 0,
                onSelected: (index) => selected = index,
                onClosed: (_) => fail('Open with must not close the tab'),
                onCloseTabs: (_) async {},
                onOpenWith: (tab, position) async => chosen = tab,
              ),
              Expanded(
                child: DragTarget<WorkspaceTabDragPayload>(
                  onAcceptWithDetails: (details) => dropped = details.data.tab,
                  builder: (_, _, _) => const SizedBox.expand(key: targetKey),
                ),
              ),
            ],
          ),
        ),
      );
      await tester.pumpAndSettle();
      final fileTab = find.byTooltip('a.txt');
      final button = find.byTooltip('打开方式');
      final close = find.descendant(
        of: fileTab,
        matching: find.byIcon(Icons.close),
      );
      expect(button, findsOneWidget);
      expect(
        tester.getRect(button).left,
        greaterThan(tester.getCenter(close).dx),
      );
      final drag = await tester.startGesture(
        tester.getCenter(find.text('a.txt')),
      );
      await tester.pump(kLongPressTimeout + const Duration(milliseconds: 50));
      expect(find.byType(PopupMenuItem<int>), findsNothing);
      expect(chosen, isNull);
      await drag.moveTo(tester.getCenter(find.byKey(targetKey)));
      await tester.pump();
      await drag.up();
      await tester.pumpAndSettle();
      expect(dropped, same(tabs[1]));

      await tester.tap(button);
      await tester.pumpAndSettle();
      expect(chosen, same(tabs[1]));
      expect(selected, isNull);

      chosen = null;
      await _rightClick(tester, 'a.txt');
      await tester.tap(find.text('打开方式'));
      await tester.pumpAndSettle();
      expect(chosen, same(tabs[1]));
    });
  }
  for (final width in [390.0, 1024.0]) {
    for (final direction in TextDirection.values) {
      for (final tabCount in [1, 2]) {
        testWidgets(
          'tab strip fills pane and starts at its leading edge: $width, $direction, $tabCount tabs',
          (tester) async {
            tester.view.devicePixelRatio = 1;
            tester.view.physicalSize = Size(width, 600);
            addTearDown(tester.view.resetDevicePixelRatio);
            addTearDown(tester.view.resetPhysicalSize);
            final paneKey = GlobalKey();
            final tabs = _tabs().take(tabCount).toList();
            await tester.pumpWidget(
              _app(
                Directionality(
                  textDirection: direction,
                  child: SizedBox(
                    key: paneKey,
                    width: 300,
                    child: Column(
                      children: [
                        WorkspaceTabStrip(
                          tabs: tabs,
                          selectedIndex: 0,
                          onSelected: (_) {},
                          onClosed: (_) {},
                          onCloseTabs: (_) async {},
                        ),
                        const Expanded(child: SizedBox.expand()),
                      ],
                    ),
                  ),
                ),
              ),
            );
            await tester.pumpAndSettle();

            final paneRect = tester.getRect(find.byKey(paneKey));
            final stripRect = tester.getRect(find.byType(WorkspaceTabStrip));
            expect(stripRect.left, paneRect.left);
            expect(stripRect.right, paneRect.right);
            final homeRect = tester.getRect(find.byTooltip('Home'));
            final leadingInset = direction == TextDirection.ltr
                ? homeRect.left - paneRect.left
                : paneRect.right - homeRect.right;
            expect(leadingInset, inInclusiveRange(8, 10));
            expect(tester.takeException(), isNull);
          },
        );
      }
    }
  }
  testWidgets('tab context menu stays at the click in an offset pane overlay', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1440, 900);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final paneKey = GlobalKey();
    await tester.pumpWidget(
      _app(
        Stack(
          children: [
            Positioned(
              left: 900,
              top: 64,
              right: 0,
              bottom: 0,
              child: Overlay(
                key: paneKey,
                initialEntries: [
                  OverlayEntry(
                    builder: (context) => Align(
                      alignment: Alignment.topLeft,
                      child: WorkspaceTabStrip(
                        tabs: _tabs(),
                        selectedIndex: 2,
                        onSelected: (_) {},
                        onClosed: (_) {},
                        onCloseTabs: (_) async {},
                      ),
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
    final click = tester.getCenter(find.text('bash'));
    await _rightClick(tester, 'bash');
    final pane = tester.getRect(find.byKey(paneKey));
    final menuItem = tester.getRect(find.byType(PopupMenuItem<int>).first);
    expect(menuItem.left, greaterThanOrEqualTo(pane.left));
    expect(click.dx, inInclusiveRange(menuItem.left, menuItem.right));
    expect(menuItem.top - click.dy, inInclusiveRange(0, 10));
    expect(tester.takeException(), isNull);
  });

  for (final width in [390.0, 1024.0]) {
    for (final entry in <String, List<int>>{
      '关闭': [2],
      '关闭其他': [1, 3],
      '关闭右侧': [3],
      '关闭全部': [1, 2, 3],
    }.entries) {
      testWidgets('tab context menu ${entry.key} at width $width', (
        tester,
      ) async {
        tester.view.devicePixelRatio = 1;
        tester.view.physicalSize = Size(width, 600);
        addTearDown(tester.view.resetDevicePixelRatio);
        addTearDown(tester.view.resetPhysicalSize);
        final tabs = _tabs();
        List<WorkspaceTab>? targets;
        int? selected;
        await tester.pumpWidget(
          _app(
            WorkspaceTabStrip(
              tabs: tabs,
              selectedIndex: 1,
              onSelected: (index) => selected = index,
              onClosed: (_) => fail('Menu bypassed the batch close handler'),
              onCloseTabs: (value) async => targets = value,
            ),
          ),
        );
        await tester.pumpAndSettle();
        await _rightClick(tester, 'bash');
        expect(find.byType(PopupMenuItem<int>), findsNWidgets(4));
        expect(selected, isNull);
        await tester.tap(find.text(entry.key));
        await tester.pumpAndSettle();
        expect(targets, entry.value.map((index) => tabs[index]).toList());
        expect(targets, isNot(contains(tabs.first)));
        expect(tester.takeException(), isNull);
      });
    }
  }

  testWidgets('home and empty close groups have disabled menu actions', (
    tester,
  ) async {
    await tester.pumpWidget(
      _app(
        WorkspaceTabStrip(
          tabs: [_tabs().first],
          selectedIndex: 0,
          onSelected: (_) {},
          onClosed: (_) => fail('Home cannot be closed'),
          onCloseTabs: (_) async => fail('No closable tabs'),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await _rightClick(tester, 'Home');
    expect(
      tester
          .widgetList<PopupMenuItem<int>>(find.byType(PopupMenuItem<int>))
          .every((item) => !item.enabled),
      isTrue,
    );
  });

  testWidgets('menu keeps tab identities when tabs change while it is open', (
    tester,
  ) async {
    final tabs = _tabs();
    final expected = [tabs[1], tabs[3]];
    List<WorkspaceTab>? targets;
    await tester.pumpWidget(
      _app(
        WorkspaceTabStrip(
          tabs: tabs,
          selectedIndex: 1,
          onSelected: (_) {},
          onClosed: (_) {},
          onCloseTabs: (value) async => targets = value,
        ),
      ),
    );
    await tester.pumpAndSettle();
    await _rightClick(tester, 'bash');
    tabs.removeAt(1);
    tabs.add(
      const WorkspaceTab(
        kind: WorkspaceTabKind.filePreview,
        title: 'new.txt',
        icon: Icons.description,
      ),
    );
    await tester.tap(find.text('关闭其他'));
    await tester.pumpAndSettle();
    expect(targets, expected);
  });

  for (final width in [390.0, 1024.0]) {
    testWidgets('long file and terminal titles stay bounded at $width', (
      tester,
    ) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = Size(width, 600);
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      final tabs = [
        _tabs().first,
        for (final kind in [
          WorkspaceTabKind.filePreview,
          WorkspaceTabKind.terminal,
        ])
          WorkspaceTab(
            kind: kind,
            title: '${kind.name}_${'very_long_name_' * 40}',
            icon: Icons.description,
          ),
      ];
      await tester.pumpWidget(
        _app(
          SizedBox(
            width: 300,
            child: WorkspaceTabStrip(
              tabs: tabs,
              selectedIndex: 0,
              onSelected: (_) {},
              onClosed: (_) {},
              onCloseTabs: (_) async {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      for (final tab in tabs.skip(1)) {
        final tooltip = find.byTooltip(tab.title);
        expect(tooltip, findsOneWidget);
        expect(tester.getSize(tooltip).width, lessThanOrEqualTo(180));
        final text = tester.widget<Text>(find.text(tab.title));
        expect(text.overflow, TextOverflow.ellipsis);
        expect(text.maxLines, 1);
      }
      final scrollable = tester.state<ScrollableState>(
        find.descendant(
          of: find.byType(WorkspaceTabStrip),
          matching: find.byType(Scrollable),
        ),
      );
      expect(scrollable.position.maxScrollExtent, lessThan(260));
      expect(tester.takeException(), isNull);
    });
  }
}
