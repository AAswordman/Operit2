import 'dart:convert';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgComposeDslWebView.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgUiLauncherScreen.dart';
import 'package:operit2/ui/features/packages/screens/compose_dsl/automation_cursor.dart';

/// Fixture exported through the production SDK with
/// OPERIT_AUTOMATION_PREVIEW_TREE=apps/flutter/app/test/fixtures/automation_indicator.json
/// node --test tools/tests/automatic_ui_base.test.mjs
void main() {
  final tree =
      jsonDecode(
            File('test/fixtures/automation_indicator.json').readAsStringSync(),
          )
          as Map<String, dynamic>;
  const capture = ValueKey('capture');

  Widget screen({
    bool reduced = false,
    Map<String, Object?> props = const {},
  }) => MaterialApp(
    home: MediaQuery(
      data: MediaQueryData(disableAnimations: reduced),
      child: RepaintBoundary(
        key: capture,
        child: buildComposeDslLayoutForTest(
          node: {
            ...tree,
            'props': {...tree['props'] as Map, ...props},
          },
          onTextInput: (_, _) async => null,
          hostContext: ComposeDslWebViewHostContext(
            packageName: 'com.operit.ui_automation',
            routeInstanceId: 'indicator',
            executionContextKey: 'indicator-test',
            dispatchAction: (_, [payload]) async => null,
            runtimeOptionsProvider: () => {},
          ),
          splitMarkdownContent: (_) async => [],
        ),
      ),
    ),
  );

  void viewport(WidgetTester tester, Size size, [double density = 1]) {
    tester.view.physicalSize = size;
    tester.view.devicePixelRatio = density;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
  }

  Future<Uint8List> pixels(WidgetTester tester) async =>
      (await tester.runAsync(() async {
        final boundary = tester.renderObject<RenderRepaintBoundary>(
          find.byKey(capture),
        );
        final image = await boundary.toImage();
        final bytes = (await image.toByteData(
          format: ui.ImageByteFormat.rawRgba,
        ))!.buffer.asUint8List();
        image.dispose();
        return bytes;
      }))!;

  // Opaque pixels bound the arrow, excluding shadows and ripples.
  Rect ink(Uint8List bytes, [int width = 640]) {
    var rect = Rect.zero;
    for (var i = 0; i < bytes.length ~/ 4; i++) {
      if (bytes[i * 4 + 3] < 230) continue;
      final pixel = Rect.fromLTWH(
        (i % width).toDouble(),
        (i ~/ width).toDouble(),
        1,
        1,
      );
      rect = rect.isEmpty ? pixel : rect.expandToInclude(pixel);
    }
    return rect;
  }

  for (final density in [1.0, 1.5, 2.0, 3.0]) {
    testWidgets(
      'physical pointer maps to logical coordinates at DPR $density',
      (tester) async {
        viewport(tester, const Size(640, 360) * density, density);
        await tester.pumpWidget(screen());
        await tester.pump(const Duration(milliseconds: 500));
        expect(
          tester.getSize(find.byType(ComposeAutomationCursor)),
          const Size(640, 360),
        );
        final bounds = ink(await pixels(tester));
        expect(bounds.left, closeTo(120 / density, 2));
        expect(bounds.top, closeTo(180 / density, 2));
        expect(bounds.width, inInclusiveRange(24, 31));
        expect(bounds.height, lessThan(34));
        await tester.pumpWidget(const SizedBox());
      },
    );
  }

  testWidgets('macOS uses AppKit points and excludes the cropped title bar', (
    tester,
  ) async {
    debugDefaultTargetPlatformOverride = TargetPlatform.macOS;
    try {
      viewport(tester, const Size(1280, 720), 2);
      await tester.pumpWidget(screen(reduced: true));
      expect(ink(await pixels(tester)).left, closeTo(120, 2));
      await tester.pumpWidget(
        screen(
          reduced: true,
          props: {
            'sequence': 2,
            'x': 640,
            'y': 400,
            'sourceWidth': 1280,
            'sourceHeight': 760,
          },
        ),
      );
      final projected = ink(await pixels(tester));
      expect(projected.left, closeTo(320, 2));
      expect(projected.top, closeTo(180, 2));
      await tester.pumpWidget(const SizedBox());
    } finally {
      debugDefaultTargetPlatformOverride = null;
    }
  });

  testWidgets(
    'curved motion retargets from the painted tip and rests until completion',
    (tester) async {
      viewport(tester, const Size(640, 360));
      await tester.pumpWidget(screen());
      await tester.pump(const Duration(milliseconds: 500));
      await tester.pumpWidget(screen(props: {'sequence': 2, 'x': 520}));
      await tester.pump(const Duration(milliseconds: 160));
      final mid = ink(await pixels(tester));
      expect(mid.left, closeTo(320, 3));
      expect(mid.top, lessThan(145));
      await tester.pumpWidget(
        screen(props: {'sequence': 3, 'x': 460, 'y': 300}),
      );
      final next = ink(await pixels(tester));
      expect(next.left, closeTo(mid.left, 2));
      expect(next.top, closeTo(mid.top, 2));
      await tester.pump(const Duration(milliseconds: 900));
      expect(ink(await pixels(tester)).left, closeTo(460, 2));
      expect(tester.binding.hasScheduledFrame, isFalse);
      final resting = await pixels(tester);
      await tester.pump(const Duration(minutes: 2));
      expect(await pixels(tester), orderedEquals(resting));
      expect(tester.binding.hasScheduledFrame, isFalse);
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets(
    'repeat click triggers a new ring, swipe follows the scaled preview',
    (tester) async {
      viewport(tester, const Size(640, 360));
      await tester.pumpWidget(screen());
      await tester.pump(const Duration(milliseconds: 500));
      final still = await pixels(tester);
      await tester.pumpWidget(screen(props: {'sequence': 2}));
      await tester.pump(const Duration(milliseconds: 100));
      final pressed = await pixels(tester);
      int alpha(Uint8List values, int x, int y) =>
          values[(640 * y + x) * 4 + 3];
      expect(alpha(still, 105, 180), 0);
      expect(alpha(pressed, 105, 180), greaterThan(0));
      await tester.pumpWidget(
        screen(
          props: {
            'sequence': 3,
            'sourceWidth': 1280,
            'sourceHeight': 720,
            'x': 240,
            'y': 360,
            'endX': 1040,
            'endY': 360,
            'holdMillis': 500,
          },
        ),
      );
      await tester.pump(const Duration(milliseconds: 250));
      expect(ink(await pixels(tester)).center.dx, inInclusiveRange(315, 350));
      await tester.pump(const Duration(milliseconds: 800));
      expect(ink(await pixels(tester)).left, closeTo(520, 2));
      await tester.pumpWidget(const SizedBox());
    },
  );

  testWidgets('compact portrait preview keeps a small cursor on target', (tester) async {
    viewport(tester, const Size(135, 216));
    await tester.pumpWidget(
      screen(reduced: true, props: {'sequence': 2, 'x': 42, 'y': 90}),
    );
    final bounds = ink(await pixels(tester), 135);
    expect(bounds.left, closeTo(42, 2));
    expect(bounds.top, closeTo(90, 2));
    expect(bounds.width, inInclusiveRange(14, 20));
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('reduced motion snaps to target and keeps the arrow inside', (
    tester,
  ) async {
    viewport(tester, const Size(640, 360));
    await tester.pumpWidget(screen(reduced: true));
    await tester.pumpWidget(
      screen(reduced: true, props: {'sequence': 2, 'x': 639, 'y': 359}),
    );
    final before = await pixels(tester);
    expect(ink(before).width, inInclusiveRange(24, 31));
    expect(ink(before).right, closeTo(640, 2));
    expect(tester.binding.hasScheduledFrame, isFalse);
    await tester.pump(const Duration(minutes: 2));
    expect(await pixels(tester), orderedEquals(before));
    await tester.pumpWidget(const SizedBox());
  });
}
