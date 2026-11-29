import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/chat/components/workspace/context_stats/TopBarCapsuleModels.dart';
import 'package:operit2/ui/features/chat/components/workspace/context_stats/TopBarDynamicCapsule.dart';

/// Verifies visible continuity across the repeating status animation boundary.
void main() {
  for (final (kind, period) in <(TopBarCapsuleIconKind, int)>[
    (TopBarCapsuleIconKind.executingCompute, 1800),
    (TopBarCapsuleIconKind.routingFiber, 1500),
    (TopBarCapsuleIconKind.compacting, 900),
  ]) {
    testWidgets('$kind paints continuously across consecutive loops', (
      tester,
    ) async {
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: TopBarDynamicCapsule(
              presentation: TopBarCapsulePresentation(
                iconKey: kind.name,
                iconKind: kind,
                tone: TopBarCapsuleTone.active,
                label: '生成中',
                tooltip: '生成中',
              ),
              isOpen: false,
              onPressed: () {},
            ),
          ),
        ),
      );
      await tester.pump();

      for (var cycle = 0; cycle < 2; cycle++) {
        await tester.pump(
          Duration(milliseconds: period - (cycle == 0 ? 1 : 2)),
        );
        final before = _iconPainter(tester);
        await tester.pump(const Duration(milliseconds: 2));
        final after = _iconPainter(tester);
        final pixels = await tester.runAsync(
          () async => (
            await _paintPixels(before.paint, const Size.square(14)),
            await _paintPixels(after.paint, const Size.square(14)),
          ),
        );
        expect(_pixelDifference(pixels!.$1, pixels.$2), lessThan(0.015));
      }
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }

  testWidgets('fiber trail finishes beyond the destination before restarting', (
    tester,
  ) async {
    final samples = await tester.runAsync(
      () async => <Uint8List>[
        for (final phase in <double>[0, 0.5, 0.8, 0.99, 1])
          await _paintPixels(
            (canvas, size) => paintRoutingFiberPulse(
              canvas,
              Path()
                ..moveTo(10, 10)
                ..lineTo(110, 10),
              phase: phase,
              color: Colors.white,
              strokeWidth: 2,
              photonRadius: 2,
            ),
            const Size(120, 20),
          ),
      ],
    );
    expect(_alphaSum(samples![0]), 0);
    expect(_alphaSum(samples[4]), 0);
    expect(_alphaSum(samples[1]), greaterThan(0));
    // The head has arrived, but its tail still travels out along the final span.
    expect(_alphaSum(samples[2]), greaterThan(0));
    expect(_alphaSum(samples[3]), greaterThan(0));
    expect(_alphaSum(samples[3]), lessThan(_alphaSum(samples[2]) * 0.1));
    expect(_alphaSum(samples[2], maxX: 75), 0);
  });
}

/// Reads the actual animated icon painter without including the capsule chrome.
CustomPainter _iconPainter(WidgetTester tester) => tester
    .widget<CustomPaint>(
      find.descendant(
        of: find.byType(TopBarDynamicCapsule),
        matching: find.byWidgetPredicate(
          (widget) =>
              widget is CustomPaint && widget.size == const Size.square(14),
        ),
      ),
    )
    .painter!;

/// Renders a painter at high resolution to compare its visible loop boundary.
Future<Uint8List> _paintPixels(
  void Function(Canvas, Size) paint,
  Size size,
) async {
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder)..scale(8);
  paint(canvas, size);
  final picture = recorder.endRecording();
  final image = picture.toImageSync(
    (size.width * 8).round(),
    (size.height * 8).round(),
  );
  final bytes = await image.toByteData(format: ui.ImageByteFormat.rawRgba);
  image.dispose();
  picture.dispose();
  return bytes!.buffer.asUint8List();
}

/// Measures average pixel change as a fraction of the full channel range.
double _pixelDifference(Uint8List before, Uint8List after) {
  var difference = 0;
  for (var i = 0; i < before.length; i++) {
    difference += (before[i] - after[i]).abs();
  }
  return difference / (before.length * 255);
}

/// Measures visible pulse coverage, optionally limited to the path's start.
int _alphaSum(Uint8List pixels, {int? maxX}) {
  var sum = 0;
  for (var i = 3; i < pixels.length; i += 4) {
    if (maxX == null || (i ~/ 4) % (120 * 8) < maxX * 8) {
      sum += pixels[i];
    }
  }
  return sum;
}
