import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/browser/BrowserSurfaceImageController.dart';

/// Verifies asynchronous decode ownership and cumulative retirement on the actual controller.
void main() {
  testWidgets(
    'decodes one image at a time and skips superseded pending frames',
    (tester) async {
      final decoded = <int>[];
      final completions = <Completer<ui.Image>>[];
      final retired = <int>[];
      final controller = BrowserSurfaceImageController(
        onRetired: retired.add,
        onError: (error) => fail('$error'),
        decode: (data) {
          decoded.add(data.single);
          final result = Completer<ui.Image>();
          completions.add(result);
          return result.future;
        },
      );
      controller.setActive(true);
      controller.offer(Uint8List.fromList([1]), 1);
      controller.offer(Uint8List.fromList([2]), 2);
      controller.offer(Uint8List.fromList([3]), 3);
      expect(decoded, [1]);
      completions[0].complete(await tester.runAsync(_image));
      await tester.pump();
      expect(decoded, [1, 3]);
      expect(retired, [1]);
      expect(controller.image, isNotNull);
      completions[1].complete(await tester.runAsync(_image));
      await tester.pump();
      expect(retired, [1, 3]);
      expect(controller.image, isNotNull);
      controller.dispose();
    },
  );

  testWidgets(
    'hiding invalidates a late image and never retires it into a new lease',
    (tester) async {
      final pending = Completer<ui.Image>();
      final retired = <int>[];
      final controller = BrowserSurfaceImageController(
        onRetired: retired.add,
        onError: (error) => fail('$error'),
        decode: (_) => pending.future,
      );
      controller.setActive(true);
      controller.offer(Uint8List(1), 4);
      controller.setActive(false);
      controller.setActive(true);
      pending.complete(await tester.runAsync(_image));
      await tester.pump();
      expect(retired, isEmpty);
      expect(controller.image, isNull);
      controller.dispose();
    },
  );
}

/// Produces a genuine engine image so disposal follows Flutter's native contract.
Future<ui.Image> _image() {
  final result = Completer<ui.Image>();
  ui.decodeImageFromPixels(
    Uint8List(4),
    1,
    1,
    ui.PixelFormat.rgba8888,
    result.complete,
  );
  return result.future;
}
