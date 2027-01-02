import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgComposeDslWebView.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgUiLauncherScreen.dart';

/// Mounts a plugin slider with a controllable action round trip.
Widget _slider(ComposeDslWebViewActionDispatcher dispatch) => MaterialApp(
  home: Scaffold(
    body: SizedBox(
      width: 320,
      child: buildComposeDslLayoutForTest(
        node: {
          'type': 'Slider',
          'props': {
            'value': 250,
            'min': 200,
            'max': 1000,
            'divisions': 16,
            'onValueChange': {'__actionId': 'changed'},
            'onValueChangeFinished': {'__actionId': 'finished'},
          },
          'children': [],
          'slots': {},
        },
        hostContext: ComposeDslWebViewHostContext(
          packageName: 'generic.slider',
          routeInstanceId: 'test',
          executionContextKey: 'test',
          dispatchAction: dispatch,
          runtimeOptionsProvider: () => {},
        ),
        onTextInput: (_, _) async => null,
        splitMarkdownContent: (_) async => [],
      ),
    ),
  ),
);

/// Verifies the actual Material slider and numeric action payloads used by plugin settings.
void main() {
  testWidgets('native slider emits changed and completed numeric values', (
    tester,
  ) async {
    final events = <(String, Object?)>[];
    await tester.pumpWidget(
      _slider((id, [payload]) async {
        events.add((id, payload));
        return null;
      }),
    );
    await tester.pump();
    expect(find.byType(Slider), findsOneWidget);
    await tester.tapAt(tester.getCenter(find.byType(Slider)));
    await tester.pump();
    expect(events, [('changed', 600.0), ('finished', 600.0)]);
    expect(tester.takeException(), isNull);
  });

  testWidgets('slow plugin skips stale drag values and gets release first', (
    tester,
  ) async {
    final events = <(String, Object?)>[];
    final first = Completer<Object?>();
    final last = Completer<Object?>();
    await tester.pumpWidget(
      _slider((id, [payload]) {
        events.add((id, payload));
        return events.length == 1 ? first.future : last.future;
      }),
    );
    final slider = find.byType(Slider);
    final gesture = await tester.startGesture(tester.getCenter(slider));
    await tester.pump(const Duration(milliseconds: 150));
    for (var step = 0; step < 5; step++) {
      await gesture.moveBy(const Offset(40, 0));
      await tester.pump();
    }
    expect(events, [('changed', 600.0)]);
    expect(tester.widget<Slider>(slider).value, 1000);
    await gesture.up();
    await tester.pump();
    expect(events, [
      ('changed', 600.0),
      ('changed', 1000.0),
      ('finished', 1000.0),
    ]);
    first.complete();
    await tester.pump();
    expect(tester.widget<Slider>(slider).value, 1000);
    last.complete();
    await tester.pumpAndSettle();
    expect(events, hasLength(3));
  });
}
