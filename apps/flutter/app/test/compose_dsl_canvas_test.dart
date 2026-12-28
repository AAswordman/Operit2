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
      Widget canvas(bool reduced) => MaterialApp(
        home: MediaQuery(
          data: MediaQueryData(disableAnimations: reduced),
          child: Center(
            child: RepaintBoundary(
              key: capture,
              child: buildComposeDslLayoutForTest(
                node: const {
                  'type': 'Canvas',
                  'props': {
                    'width': 100,
                    'height': 100,
                    'commands': [
                      {
                        'type': 'Circle',
                        'cx': center,
                        'cy': center,
                        'radius': 48,
                        'brush': {
                          'type': 'RadialGradient',
                          'colors': ['#FF0000', '#0000FF'],
                        },
                      },
                      {
                        'type': 'DrawRibbon',
                        'cx': center,
                        'cy': center,
                        'radius': 22,
                        'width': 7,
                        'amplitude': 3,
                        'angle': 0,
                        'tilt': .4,
                        'phase': 0,
                        'speed': 1,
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
      expect(listEquals(first, await pixels()), isFalse);
      await tester.pumpWidget(canvas(true));
      await tester.pump(const Duration(milliseconds: 450));
      expect(listEquals(first, await pixels()), isTrue);
      expect(tester.hasRunningAnimations, isFalse);
    },
  );
}
