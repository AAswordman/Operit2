import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgComposeDslWebView.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgUiLauncherScreen.dart';

/// Checks the native frame clock and gradient shading on the same DSL surface.
void main() {
  testWidgets(
    'radial fills and ribbons animate locally and respect reduced motion',
    (tester) async {
      const capture = ValueKey('canvas');
      const center = {'unit': 'fraction', 'value': .5};

      /// Mounts the same Canvas with the platform animation preference applied.
      Widget canvas(bool reduced, {bool compact = false}) => MaterialApp(
        home: MediaQuery(
          data: MediaQueryData(disableAnimations: reduced),
          child: Center(
            child: RepaintBoundary(
              key: capture,
              child: buildComposeDslLayoutForTest(
                node: {
                  'type': 'Canvas',
                  'props': {
                    'width': 100,
                    'height': 100,
                    'commands': [
                      {
                        'type': 'Circle',
                        'cx': compact ? 20 : center,
                        'cy': compact ? 20 : center,
                        'radius': compact ? 16 : 48,
                        'brush': {
                          'type': 'RadialGradient',
                          'colors': compact
                              ? ['#00FF00', '#AAFFFF']
                              : ['#FF0000', '#0000FF'],
                        },
                      },
                      {
                        'type': 'DrawRibbon',
                        'cx': compact ? 20 : center,
                        'cy': compact ? 20 : center,
                        'radius': compact ? 10 : 22,
                        'width': 7,
                        'amplitude': 3,
                        'angle': 0,
                        'tilt': compact ? 1.25 : .4,
                        'phase': 0,
                        'speed': compact ? -3 : 1,
                        'brush': {
                          'type': 'VerticalGradient',
                          'colors': ['#00FF00', '#FFFFFF'],
                        },
                      },
                    ],
                  },
                },
                hostContext: ComposeDslWebViewHostContext(
                  packageName: 'test.canvas',
                  routeInstanceId: 'canvas',
                  executionContextKey: 'canvas',
                  dispatchAction: (_, [payload]) async => null,
                  runtimeOptionsProvider: () => {},
                ),
                onTextInput: (_, _) async => null,
                splitMarkdownContent: (_) async => [],
              ),
            ),
          ),
        ),
      );

      /// Captures the actual painted frame without asking the plugin for a new tree.
      Future<Uint8List> pixels() async => (await tester.runAsync(() async {
        final surface = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(capture),
        );
        final image = await surface.toImage();
        final data = await image.toByteData(format: ui.ImageByteFormat.rawRgba);
        image.dispose();
        return data!.buffer.asUint8List();
      }))!;

      await tester.pumpWidget(canvas(false));
      final first = await pixels();
      expect(first[3], 0);
      expect(first[4 * 5050], greaterThan(240));
      expect(first[4 * 5095 + 2], greaterThan(220));
      await tester.pump(const Duration(milliseconds: 450));
      final moving = await pixels();
      expect(listEquals(first, moving), isFalse);

      // Retarget the same canvas, including an interruption during the move.
      await tester.pumpWidget(canvas(false, compact: true));
      expect(listEquals(moving, await pixels()), isTrue);
      await tester.pump(const Duration(milliseconds: 190));
      final during = await pixels();
      expect(during[4 * 3535], greaterThan(60));
      expect(during[4 * 3535 + 1], greaterThan(60));
      await tester.pumpWidget(canvas(false));
      expect(listEquals(during, await pixels()), isTrue);
      await tester.pump(const Duration(milliseconds: 90));
      final returning = await pixels();
      await tester.pumpWidget(canvas(false, compact: true));
      expect(listEquals(returning, await pixels()), isTrue);
      await tester.pump(const Duration(milliseconds: 400));
      final compact = await pixels();
      expect(compact[4 * 5050 + 3], 0);
      expect(compact[4 * 2020 + 1], greaterThan(200));
      await tester.pumpWidget(canvas(true));
      await tester.pump(const Duration(milliseconds: 450));
      expect(listEquals(first, await pixels()), isTrue);
      expect(tester.hasRunningAnimations, isFalse);
    },
  );
}
