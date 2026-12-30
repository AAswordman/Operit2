import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgComposeDslWebView.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgUiLauncherScreen.dart';

/// Builds one text slot for the production DSL renderer.
Map<String, Object?> _text(String value) => {
  'type': 'Text',
  'props': {'text': value},
};

/// Renders a navigation tree and records its dispatched actions.
Future<void> _pump(
  WidgetTester tester,
  Map<String, Object?> node,
  List<String> actions,
) async {
  await tester.pumpWidget(
    MaterialApp(
      home: Scaffold(
        body: buildComposeDslLayoutForTest(
          node: node,
          hostContext: ComposeDslWebViewHostContext(
            packageName: 'test.navigation',
            routeInstanceId: 'test',
            executionContextKey: 'test',
            dispatchAction: (id, [payload]) async {
              actions.add(id);
              return null;
            },
            runtimeOptionsProvider: () => {},
          ),
          onTextInput: (_, _) async => null,
          splitMarkdownContent: (_) async => [],
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

/// Exercises drawer gestures and controlled rail destinations.
void main() {
  for (final type in ['ModalNavigationDrawer', 'DismissibleNavigationDrawer']) {
    testWidgets('$type gates dragging without blocking item clicks', (
      tester,
    ) async {
      final actions = <String>[];
      for (final enabled in [false, true]) {
        await _pump(tester, {
          'type': type,
          'props': {'gesturesEnabled': enabled},
          'slots': {
            'drawerContent': [
              {
                'type': 'NavigationDrawerItem',
                'props': {
                  'selected': true,
                  'onClick': {'__actionId': 'inbox'},
                },
                'slots': {
                  'label': [_text('Inbox')],
                },
              },
            ],
            'content': [_text('Body')],
          },
        }, actions);
        final bodyX = tester.getTopLeft(find.text('Body')).dx;
        expect(bodyX, type == 'ModalNavigationDrawer' ? 0 : 304);
        await tester.tap(find.text('Inbox'));
        await tester.dragFrom(const Offset(280, 30), const Offset(-250, 0));
        await tester.pumpAndSettle();
        expect(
          find.text('Inbox').hitTestable(),
          enabled ? findsNothing : findsOneWidget,
        );
        if (enabled) {
          expect(tester.getTopLeft(find.text('Body')).dx, 0);
          await tester.dragFrom(const Offset(4, 30), const Offset(250, 0));
          await tester.pumpAndSettle();
          expect(find.text('Inbox').hitTestable(), findsOneWidget);
          expect(tester.getTopLeft(find.text('Body')).dx, bodyX);
        }
      }
      expect(actions, ['inbox', 'inbox']);
    });
  }

  for (final type in ['NavigationRail', 'ShortNavigationBar']) {
    testWidgets('$type dispatches only enabled destinations', (tester) async {
      final actions = <String>[];
      await _pump(tester, {
        'type': type,
        'props': {'contentColor': '#123456'},
        'children': [
          for (final name in ['Home', 'Locked'])
            {
              'type': '${type}Item',
              'props': {
                'selected': name == 'Home',
                'enabled': name != 'Locked',
                if (type == 'NavigationRail') 'alwaysShowLabel': true,
                'onClick': {'__actionId': name},
              },
              'slots': {
                'icon': [_text(name[0])],
                'label': [_text(name)],
              },
            },
        ],
      }, actions);
      await tester.tap(find.text('Locked'));
      await tester.tap(find.text('Home'));
      expect(actions, ['Home']);
    });
  }

  testWidgets(
    'wide rail follows item expansion, header padding and visibility',
    (tester) async {
      final actions = <String>[];

      /// Supplies the same controlled state to both destinations.
      Future<void> rail(bool expanded, bool hide) => _pump(tester, {
        'type': 'ModalWideNavigationRail',
        'props': {
          'height': 320,
          'expandedHeaderTopPadding': 24,
          'hideOnCollapse': hide,
          'verticalArrangement': 'end',
        },
        'slots': {
          'header': [_text('Header')],
          'content': [
            for (final name in ['Home', 'Locked'])
              {
                'type': 'WideNavigationRailItem',
                'props': {
                  'railExpanded': expanded,
                  'selected': name == 'Home',
                  'enabled': name != 'Locked',
                  'onClick': {'__actionId': name},
                },
                'slots': {
                  'icon': [_text(name[0])],
                  'label': [_text(name)],
                },
              },
          ],
        },
      }, actions);

      await rail(true, true);
      expect(tester.getTopLeft(find.text('Header')).dy, 24);
      expect(
        tester.getCenter(find.text('H')).dx,
        lessThan(tester.getCenter(find.text('Home')).dx),
      );
      expect(tester.getCenter(find.text('Locked')).dy, greaterThan(260));
      await tester.tap(find.text('Locked'));
      await tester.tap(find.text('Home'));
      await rail(false, false);
      expect(tester.getTopLeft(find.text('Header')).dy, 0);
      expect(
        tester.getCenter(find.text('H')).dy,
        lessThan(tester.getCenter(find.text('Home')).dy),
      );
      await tester.tap(find.text('Locked'));
      await tester.tap(find.text('Home'));
      expect(actions, ['Home', 'Home']);
      await rail(false, true);
      expect(find.text('Header'), findsNothing);
      expect(find.text('Home'), findsNothing);
    },
  );
}
