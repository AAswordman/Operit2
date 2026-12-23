import 'dart:ui' show SemanticsAction, SemanticsActionEvent, SemanticsRole;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgComposeDslWebView.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgUiLauncherScreen.dart';

/// Builds a controlled DSL tab row and pager with the editor's feedback path.
Future<({ValueNotifier<int> selected, List<int> changes, List<int> clicks})>
mountPager(
  WidgetTester tester, {
  bool stableLabels = false,
  int? disabledTab,
}) async {
  final selected = ValueNotifier<int>(0);
  final changes = <int>[];
  final clicks = <int>[];
  addTearDown(selected.dispose);
  final host = ComposeDslWebViewHostContext(
    packageName: 'generic.pager',
    routeInstanceId: 'pager-test',
    executionContextKey: 'pager-test',
    dispatchAction: (id, [payload]) async {
      if (id == 'page-changed') {
        final page = payload as int;
        changes.add(page);
        selected.value = page;
      } else {
        clicks.add(int.parse(id));
        selected.value = int.parse(id);
      }
      return null;
    },
    runtimeOptionsProvider: () => {},
  );
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: SizedBox(
          width: 360,
          height: 500,
          child: ValueListenableBuilder<int>(
            valueListenable: selected,
            builder: (context, page, _) => buildComposeDslLayoutForTest(
              node: {
                'type': 'Column',
                'props': {'fillMaxSize': true},
                'children': [
                  {
                    'type': 'PrimaryTabRow',
                    'props': {'selectedTabIndex': page},
                    'slots': {
                      'tabs': [
                        for (var index = 0; index < 3; index++)
                          {
                            'type': 'Tab',
                            'props': {
                              'selected': page == index,
                              if (stableLabels) 'semanticsLabel': 'Tab $index',
                              'enabled': index != disabledTab,
                              'onClick': {'__actionId': '$index'},
                            },
                            'children': [
                              {
                                'type': 'Text',
                                'props': {'text': 'Tab $index'},
                              },
                            ],
                          },
                      ],
                    },
                  },
                  {
                    'type': 'HorizontalPager',
                    'props': {
                      'key': 'controlled-pager',
                      'weight': 1,
                      'fillMaxWidth': true,
                      'currentPage': page,
                      'onPageChanged': {'__actionId': 'page-changed'},
                    },
                    'children': [
                      for (var index = 0; index < 3; index++)
                        {
                          'type': 'Box',
                          'props': {'fillMaxSize': true},
                          'children': [
                            {
                              'type': 'Text',
                              'props': {'text': 'Page $index'},
                            },
                          ],
                        },
                    ],
                  },
                ],
              },
              hostContext: host,
              splitMarkdownContent: (_) async => [],
              onTextInput: (_, _) async => null,
            ),
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  return (selected: selected, changes: changes, clicks: clicks);
}

/// Checks the selected tab and the actual page after animations settle.
void expectPage(WidgetTester tester, ValueNotifier<int> selected, int page) {
  expect(selected.value, page);
  expect(tester.widget<TabBar>(find.byType(TabBar)).controller!.index, page);
  expect(
    tester.widget<PageView>(find.byType(PageView)).controller!.page,
    closeTo(page.toDouble(), 0.001),
  );
  expect(find.text('Page $page').hitTestable(), findsOneWidget);
  expect(tester.takeException(), isNull);
}

/// Reproduces cross-page tab clicks and checks user-driven pager updates.
void main() {
  testWidgets(
    'Compose semantics tabs keep stable labels selection and actions',
    (tester) async {
      final semantics = tester.ensureSemantics();
      final pager = await mountPager(
        tester,
        stableLabels: true,
        disabledTab: 1,
      );
      expect(find.bySemanticsLabel(RegExp(r'^Tab [0-2]$')), findsNWidgets(3));
      for (var index = 0; index < 3; index += 1) {
        final target = find.bySemanticsLabel('Tab $index');
        expect(target, findsOneWidget);
        final tab = tester.getSemantics(target);
        expect(
          tab,
          isSemantics(
            label: 'Tab $index',
            hasSelectedState: true,
            isSelected: index == 0,
            hasEnabledState: true,
            isEnabled: index != 1,
            hasTapAction: index != 1,
          ),
        );
        expect(tab.getSemanticsData().role, SemanticsRole.tab);
        expect(tab.childrenCount, 0);
      }
      tester.binding.performSemanticsAction(
        SemanticsActionEvent(
          type: SemanticsAction.tap,
          viewId: tester.view.viewId,
          nodeId: tester.getSemantics(find.bySemanticsLabel('Tab 2')).id,
        ),
      );
      await tester.pumpAndSettle();
      expectPage(tester, pager.selected, 2);
      expect(pager.clicks, [2]);
      expect(pager.changes, [2]);
      expect(
        tester.getSemantics(find.bySemanticsLabel('Tab 2')),
        isSemantics(label: 'Tab 2', isSelected: true, hasTapAction: true),
      );
      expect(
        tester.getSemantics(find.bySemanticsLabel('Tab 0')),
        isSemantics(label: 'Tab 0', isSelected: false),
      );
      await tester.pumpWidget(const SizedBox.shrink());
      semantics.dispose();
    },
  );

  testWidgets('tab clicks skip intermediate pages in both directions', (
    tester,
  ) async {
    final pager = await mountPager(tester);
    await tester.tap(find.text('Tab 2'));
    await tester.pumpAndSettle();
    expectPage(tester, pager.selected, 2);
    expect(pager.changes, [2]);

    await tester.tap(find.text('Tab 0'));
    await tester.pumpAndSettle();
    expectPage(tester, pager.selected, 0);
    expect(pager.changes, [2, 0]);
  });

  testWidgets('latest tab click replaces a running page animation', (
    tester,
  ) async {
    final pager = await mountPager(tester);
    await tester.tap(find.text('Tab 2'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    await tester.tap(find.text('Tab 0'));
    await tester.pumpAndSettle();
    expectPage(tester, pager.selected, 0);
    expect(pager.changes, [0]);
  });

  testWidgets('swiping keeps the selected tab in sync without snapping back', (
    tester,
  ) async {
    final pager = await mountPager(tester);
    await tester.drag(find.byType(PageView), const Offset(-280, 0));
    await tester.pumpAndSettle();
    expectPage(tester, pager.selected, 1);
    expect(pager.changes, [1]);

    await tester.drag(find.byType(PageView), const Offset(280, 0));
    await tester.pumpAndSettle();
    expectPage(tester, pager.selected, 0);
    expect(pager.changes, [1, 0]);
  });

  testWidgets('a user drag can interrupt a tab animation', (tester) async {
    final pager = await mountPager(tester);
    await tester.tap(find.text('Tab 2'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 100));
    await tester.drag(find.byType(PageView), const Offset(280, 0));
    await tester.pumpAndSettle();
    expectPage(tester, pager.selected, 0);
    expect(pager.changes.last, 0);
  });
}
