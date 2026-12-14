import 'dart:io';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';

void main() {
  testWidgets('capture current bubble sizing demo', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(1100, 1050);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);

    final source = _bubbleSourceImage();
    addTearDown(source.dispose);
    const captureKey = ValueKey('bubble-demo-capture');
    await tester.pumpWidget(
      MaterialApp(
        home: ThemeAssetScope(
          resolver: _Resolver(source),
          child: RepaintBoundary(key: captureKey, child: const _BubbleDemo()),
        ),
      ),
    );
    debugPrint('bubble demo mounted');
    await tester.pumpAndSettle();
    debugPrint('bubble demo settled');

    final boundary = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(captureKey),
    );
    final bytes = (await tester.runAsync(() async {
      debugPrint('bubble demo capture starting');
      final image = await boundary.toImage(pixelRatio: 1);
      debugPrint('bubble demo capture rasterized');
      final data = await image.toByteData(format: ui.ImageByteFormat.png);
      debugPrint('bubble demo encoded');
      image.dispose();
      return data!.buffer.asUint8List();
    }))!;
    await tester.runAsync(() async {
      final output = File(
        r'C:\Users\12809\Documents\ChatGPT\operit2\artifacts\bubble-current-logic-demo.png',
      );
      await output.parent.create(recursive: true);
      await output.writeAsBytes(bytes, flush: true);
    });
    expect(tester.takeException(), isNull);
  });
}

class _BubbleDemo extends StatelessWidget {
  const _BubbleDemo();

  static const _style = BubbleImageStyle(
    imagePath: 'demo-bubble.png',
    renderMode:
        ThemePreferenceDefaults.BUBBLE_IMAGE_RENDER_MODE_TILED_NINE_SLICE,
    repeatXStartRatio: 0.22,
    repeatXEndRatio: 0.78,
    repeatYStartRatio: 0.22,
    repeatYEndRatio: 0.78,
  );

  static const _stretchedStyle = BubbleImageStyle(
    imagePath: 'demo-bubble.png',
    renderMode: ThemePreferenceDefaults.BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH,
    repeatXStartRatio: 0.22,
    repeatXEndRatio: 0.78,
    repeatYStartRatio: 0.22,
    repeatYEndRatio: 0.78,
  );

  @override
  Widget build(BuildContext context) {
    return ColoredBox(
      color: const Color(0xFFF7F5F7),
      child: SingleChildScrollView(
        padding: const EdgeInsets.fromLTRB(34, 28, 34, 40),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            const Text(
              'Current BubbleSurface · varying text sizes',
              style: TextStyle(fontSize: 24, fontWeight: FontWeight.w700),
            ),
            const SizedBox(height: 8),
            const Text(
              'Same source image and slice boundaries. Only the content width and height change.',
              style: TextStyle(fontSize: 15, color: Color(0xFF6B6570)),
            ),
            const SizedBox(height: 26),
            const Text(
              '默认：重复九宫格',
              style: TextStyle(fontSize: 18, fontWeight: FontWeight.w700),
            ),
            const SizedBox(height: 12),
            _row(_style),
            const SizedBox(height: 30),
            const Text(
              '拉伸九宫格',
              style: TextStyle(fontSize: 18, fontWeight: FontWeight.w700),
            ),
            const SizedBox(height: 12),
            _row(_stretchedStyle),
          ],
        ),
      ),
    );
  }

  Widget _row(BubbleImageStyle style) {
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _sample('短文本 / 矮', style, const Size(150, 60), 'Hello'),
        const SizedBox(width: 18),
        _sample(
          '窄宽度 / 多行',
          style,
          const Size(175, 170),
          'A narrow bubble wraps the same sentence into many lines.',
        ),
        const SizedBox(width: 18),
        _sample(
          '宽文本 / 矮',
          style,
          const Size(305, 72),
          'A wide bubble keeps the sentence on fewer lines.',
        ),
        const SizedBox(width: 18),
        _sample(
          '长文本 / 高',
          style,
          const Size(265, 235),
          'Long content grows in height. The four corners stay the same while the center and edges fill the new space.',
        ),
      ],
    );
  }

  Widget _sample(String label, BubbleImageStyle style, Size size, String text) {
    return SizedBox(
      width: size.width,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            label,
            style: const TextStyle(fontSize: 13, color: Color(0xFF746B76)),
          ),
          const SizedBox(height: 7),
          SizedBox(
            width: size.width,
            height: size.height,
            child: BubbleSurface(
              color: const Color(0xFFFFD5E1),
              borderRadius: BorderRadius.circular(24),
              imageStyle: style,
              child: Padding(
                padding: const EdgeInsets.fromLTRB(16, 14, 16, 14),
                child: Align(
                  alignment: Alignment.topLeft,
                  child: Text(
                    text,
                    style: const TextStyle(
                      fontSize: 16,
                      height: 1.35,
                      color: Color(0xFF684D5D),
                    ),
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

ui.Image _bubbleSourceImage() {
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder);
  final rect = const Rect.fromLTWH(3, 3, 214, 134);
  canvas.drawRRect(
    RRect.fromRectAndRadius(rect, const Radius.circular(27)),
    Paint()..color = const Color(0xFFFFD6E3),
  );
  canvas.drawRRect(
    RRect.fromRectAndRadius(rect, const Radius.circular(27)),
    Paint()
      ..color = const Color(0xFFE6A9BC)
      ..style = PaintingStyle.stroke
      ..strokeWidth = 2,
  );
  final stripePaint = Paint()..color = const Color(0x22FFFFFF);
  for (var y = 28; y < 112; y += 14) {
    canvas.drawRect(Rect.fromLTWH(42, y.toDouble(), 136, 3), stripePaint);
  }
  final picture = recorder.endRecording();
  final image = picture.toImageSync(220, 140);
  picture.dispose();
  return image;
}

class _Resolver implements ThemeDecodedImageResolver {
  const _Resolver(this.image);

  final ui.Image image;

  @override
  ui.Image cloneImage(String reference) => image.clone();

  @override
  ui.Image? tryCloneImage(String reference) => image.clone();

  @override
  Future<Uint8List> readBytes(String reference) =>
      throw UnsupportedError('decoded fixture');
}
