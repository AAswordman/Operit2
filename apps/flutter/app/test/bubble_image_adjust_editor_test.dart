import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/appearance/BubbleImageAdjustEditor.dart';

/// Checks live draft rendering, compact controls, and the source nine-slice grid.
void main() {
  test('nine-patch import checks marker bounds before applying the theme', () {
    expect(bubbleRepeatRangeFromMarkers([5, 94], 100), (0.05, 0.95));
    expect(bubbleRepeatRangeFromMarkers([5], 100), (0.05, 0.05 + 0.01));
    expect(
      () => bubbleRepeatRangeFromMarkers([50], 200),
      throwsFormatException,
    );
    expect(
      () => bubbleRepeatRangeFromMarkers([4, 94], 100),
      throwsFormatException,
    );
    expect(
      () => bubbleRepeatRangeFromMarkers([5, 95], 100),
      throwsFormatException,
    );
  });

  testWidgets('editor keeps both repeat ranges within theme limits', (
    tester,
  ) async {
    final sourceImage = _sourceImage();
    addTearDown(sourceImage.dispose);
    late BubbleImageStyle draft;
    await tester.pumpWidget(
      _editor(
        sourceImage,
        onChanged: (value) => draft = value,
        initialStyle: const BubbleImageStyle(
          imagePath: 'source.png',
          renderMode:
              ThemePreferenceDefaults.BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH,
          repeatXStartRatio: 0.05,
          repeatXEndRatio: 0.95,
          repeatYStartRatio: 0.06,
          repeatYEndRatio: 0.94,
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('九宫格'));
    await tester.pumpAndSettle();

    final sliders = tester.widgetList<Slider>(find.byType(Slider)).toList();
    expect(sliders.map((slider) => slider.value), [0.05, 0.95, 0.06, 0.94]);
    for (final index in [0, 2]) {
      final start = sliders[index];
      final end = sliders[index + 1];
      expect(start.min, 0.05);
      expect(start.max, 0.90);
      expect(end.min, start.value + 0.01);
      expect(end.max, 0.95);
      end.onChanged!(end.min);
    }
    await tester.pump();
    expect(draft.repeatXEndRatio, draft.repeatXStartRatio + 0.01);
    expect(draft.repeatYEndRatio, draft.repeatYStartRatio + 0.01);

    for (final index in [0, 2]) {
      final start = tester.widget<Slider>(find.byType(Slider).at(index));
      start.onChanged!(start.max);
    }
    await tester.pump();
    expect(draft.repeatXStartRatio, 0.90);
    expect(draft.repeatYStartRatio, 0.90);
    expect(draft.repeatXEndRatio, 0.91);
    expect(draft.repeatYEndRatio, 0.91);
    expect(tester.takeException(), isNull);
  });

  testWidgets('nine-patch keeps slice markers near the source edges', (
    tester,
  ) async {
    final sourceImage = _columnCoordinateImage();
    addTearDown(sourceImage.dispose);
    const captureKey = ValueKey('edge-slice-capture');
    await tester.pumpWidget(
      MaterialApp(
        home: ThemeAssetScope(
          resolver: _ImageResolver(sourceImage),
          child: Center(
            child: RepaintBoundary(
              key: captureKey,
              child: SizedBox(
                width: 200,
                height: 100,
                child: BubbleSurface(
                  color: Colors.white,
                  borderRadius: BorderRadius.zero,
                  imageStyle: const BubbleImageStyle(
                    imagePath: 'source.png',
                    renderMode: ThemePreferenceDefaults
                        .BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH,
                    repeatXStartRatio: 0.01,
                    repeatXEndRatio: 0.99,
                    repeatYStartRatio: 0.35,
                    repeatYEndRatio: 0.65,
                  ),
                  child: const SizedBox.expand(),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final boundary = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(captureKey),
    );
    final pixels = (await tester.runAsync(() async {
      final capture = await boundary.toImage(pixelRatio: 1);
      final data = await capture.toByteData(format: ui.ImageByteFormat.rawRgba);
      capture.dispose();
      return data;
    }))!;

    int redAt(int x) => pixels.getUint8((50 * 200 + x) * 4);
    // The center slice begins at source pixel 1 and ends at pixel 99. These
    // samples therefore come from source columns 2 and 97 respectively. The
    // former 5%-95% clamp incorrectly classified them as fixed edge pixels.
    expect(redAt(3), 2);
    expect(redAt(195), 97);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  for (final renderMode in [
    ThemePreferenceDefaults.BUBBLE_IMAGE_RENDER_MODE_TILED_NINE_SLICE,
    ThemePreferenceDefaults.BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH,
  ]) {
    testWidgets(
      'only image zoom changes painted caps across message sizes in $renderMode',
      (tester) async {
        final recorder = ui.PictureRecorder();
        final canvas = Canvas(recorder);
        canvas.drawColor(Colors.white, BlendMode.src);
        // Distinct corner colors and a small dot in each repeated tile.
        for (var i = 0; i < 4; i++) {
          canvas.drawRect(
            Rect.fromLTWH(i.isOdd ? 650 : 0, i >= 2 ? 650 : 0, 350, 350),
            Paint()..color = Color.fromARGB(255, i * 50, 0, 0),
          );
        }
        canvas.drawRect(
          const Rect.fromLTWH(350, 350, 100, 100),
          Paint()..color = Colors.black,
        );
        final picture = recorder.endRecording();
        final image = picture.toImageSync(1000, 1000);
        picture.dispose();
        addTearDown(image.dispose);
        final resolver = _ImageResolver(image);
        const captureKey = ValueKey('zoom-capture');
        for (final scale in [1.0, 1.8, 3.0]) {
          for (final (width, height) in [
            (88, 44),
            (320, 44),
            (320, 68),
            (320, 200),
          ]) {
            await tester.pumpWidget(
              MaterialApp(
                home: ThemeAssetScope(
                  resolver: resolver,
                  child: Center(
                    child: RepaintBoundary(
                      key: captureKey,
                      child: SizedBox(
                        width: width.toDouble(),
                        height: height.toDouble(),
                        child: BubbleSurface(
                          color: Colors.white,
                          borderRadius: BorderRadius.zero,
                          imageStyle: BubbleImageStyle(
                            imagePath: 'large.png',
                            imageScale: scale,
                            renderMode: renderMode,
                          ),
                          child: const SizedBox.expand(),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            );
            await tester.pumpAndSettle();
            final boundary = tester.renderObject<RenderRepaintBoundary>(
              find.byKey(captureKey),
            );
            final pixels = (await tester.runAsync(() async {
              final capture = await boundary.toImage(pixelRatio: 1);
              final bytes = await capture.toByteData(
                format: ui.ImageByteFormat.rawRgba,
              );
              capture.dispose();
              return bytes;
            }))!;
            int red(int x, int y) => pixels.getUint8((y * width + x) * 4);
            final cap = (14 * scale).round();
            for (var i = 0; i < 4; i++) {
              final x = i.isOdd ? width - 1 : 0;
              final y = i >= 2 ? height - 1 : 0;
              final reason = 'corner $i in $width x $height at $scale';
              expect(red(x, y), i * 50, reason: reason);
              expect(
                Iterable.generate(
                  width,
                  (j) => red(j, y),
                ).where((r) => r == i * 50).length,
                math.min(cap, width ~/ 2),
                reason: reason,
              );
              expect(
                Iterable.generate(
                  height,
                  (j) => red(x, j),
                ).where((r) => r == i * 50).length,
                math.min(cap, height ~/ 2),
                reason: reason,
              );
            }
            if (renderMode ==
                    ThemePreferenceDefaults
                        .BUBBLE_IMAGE_RENDER_MODE_TILED_NINE_SLICE &&
                height > 2 * cap &&
                width > 2 * cap) {
              final period = (12 * scale).round();
              for (var dx = 0; dx < width - 2 * cap; dx++) {
                expect(red(cap + dx, cap), dx % period < period ~/ 3 ? 0 : 255);
              }
              for (var dy = 0; dy < height - 2 * cap; dy++) {
                expect(red(cap, cap + dy), dy % period < period ~/ 3 ? 0 : 255);
              }
            }
          }
        }
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
      },
    );
  }

  testWidgets('phone shows the live draft beside the original across tabs', (
    tester,
  ) async {
    final sourceImage = _sourceImage();
    addTearDown(sourceImage.dispose);
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(360, 720);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    BubbleImageStyle? draft;
    await tester.pumpWidget(
      _editor(sourceImage, onChanged: (value) => draft = value),
    );
    await tester.pumpAndSettle();
    final source = find.byType(BubbleSliceSourceGuide);
    final preview = find.byType(BubbleSurface);
    final tabs = find.byType(TabBar);
    final sourceBounds = tester.getRect(source);
    final previewBounds = tester.getRect(preview);
    expect(find.text('原图'), findsOneWidget);
    expect(find.text('实时预览'), findsOneWidget);
    expect(find.byType(Tab), findsNWidgets(3));
    expect(sourceBounds.right, lessThan(previewBounds.left));
    expect(sourceBounds.bottom, tester.getTopLeft(tabs).dy);
    expect(previewBounds.bottom, lessThan(tester.getTopLeft(tabs).dy));
    expect(sourceBounds.height, lessThan(280));
    final sliders = find.byType(Slider);
    expect(sliders, findsNWidgets(4));
    expect(
      tester.getTopLeft(sliders.at(0)).dy,
      tester.getTopLeft(sliders.at(1)).dy,
    );
    final drag = await tester.startGesture(tester.getCenter(sliders.first));
    await drag.moveBy(const Offset(24, 0));
    await tester.pump();
    expect(draft!.cropLeftRatio, greaterThan(0));
    expect(tester.widget<BubbleSurface>(preview).imageStyle, same(draft));
    await drag.up();
    await tester.pumpAndSettle();
    expect(tester.getRect(source), sourceBounds);

    await tester.tap(find.text('九宫格'));
    await tester.pumpAndSettle();
    expect(tester.getRect(source), sourceBounds);
    expect(tester.getRect(preview), previewBounds);
    expect(sliders, findsNWidgets(4));
    await tester.tap(sliders.first);
    await tester.pumpAndSettle();
    expect(draft!.repeatXStartRatio, isNot(0.35));
    expect(tester.widget<BubbleSurface>(preview).imageStyle, same(draft));
    final viewer = tester.widget<InteractiveViewer>(
      find.byType(InteractiveViewer),
    );
    viewer.transformationController!.value = Matrix4.diagonal3Values(2, 2, 1);
    await tester.pump();
    await tester.tap(find.text('图片缩放'));
    await tester.pumpAndSettle();
    expect(sliders, findsNWidgets(3));
    await tester.tap(sliders.first);
    await tester.pumpAndSettle();
    expect(draft!.imageScale, isNot(1));
    expect(tester.widget<BubbleSurface>(preview).imageStyle, same(draft));
    expect(tester.getRect(preview), previewBounds);
    final insetSlider = tester.widget<Slider>(sliders.at(1));
    insetSlider.onChanged!(48);
    await tester.pump();
    final padding = tester.widget<BubbleSurface>(preview).child as Padding;
    expect(padding.padding, const EdgeInsets.fromLTRB(48, 12, 12, 12));
    expect(
      tester
          .widget<InteractiveViewer>(find.byType(InteractiveViewer))
          .transformationController!
          .value
          .getMaxScaleOnAxis(),
      2,
    );
    await tester.tap(find.byTooltip('完整显示原图'));
    await tester.pump();
    expect(viewer.transformationController!.value.isIdentity(), isTrue);
    expect(tester.takeException(), isNull);
  });

  for (final size in [const Size(320, 568), const Size(840, 400)]) {
    testWidgets('editor fits $size with enlarged text', (tester) async {
      final sourceImage = _sourceImage();
      addTearDown(sourceImage.dispose);
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = size;
      addTearDown(tester.view.resetDevicePixelRatio);
      addTearDown(tester.view.resetPhysicalSize);
      await tester.pumpWidget(_editor(sourceImage, textScale: 1.6));
      await tester.pumpAndSettle();
      await tester.tap(find.text('九宫格'));
      await tester.pumpAndSettle();
      final source = tester.getRect(find.byType(BubbleSliceSourceGuide));
      final preview = tester.getRect(find.byType(BubbleSurface));
      expect(source.height, greaterThan(100));
      expect(source.right, lessThan(preview.left));
      expect(
        preview.bottom,
        lessThan(tester.getTopLeft(find.byType(TabBar)).dy),
      );
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('source grid crosses all nine regions and retains cropped pixels', (
    tester,
  ) async {
    final sourceImage = _sourceImage();
    addTearDown(sourceImage.dispose);
    const captureKey = ValueKey('source-capture');
    await tester.pumpWidget(
      MaterialApp(
        home: ThemeAssetScope(
          resolver: _ImageResolver(sourceImage),
          child: Center(
            child: RepaintBoundary(
              key: captureKey,
              child: const SizedBox(
                width: 300,
                height: 300,
                child: BubbleSliceSourceGuide(
                  imageStyle: BubbleImageStyle(
                    imagePath: 'source.png',
                    cropLeftRatio: 0.1,
                    cropTopRatio: 0.1,
                    cropRightRatio: 0.1,
                    cropBottomRatio: 0.1,
                    repeatXStartRatio: 0.25,
                    repeatXEndRatio: 0.75,
                    repeatYStartRatio: 0.25,
                    repeatYEndRatio: 0.75,
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final boundary = tester.renderObject<RenderRepaintBoundary>(
      find.byKey(captureKey),
    );
    final pixels = (await tester.runAsync(() async {
      final capture = await boundary.toImage(pixelRatio: 1);
      final data = await capture.toByteData(format: ui.ImageByteFormat.rawRgba);
      capture.dispose();
      return data;
    }))!;
    // Both vertical cuts extend above and below the center cell.
    for (final point in [
      const Offset(90, 50),
      const Offset(210, 250),
      const Offset(50, 90),
      const Offset(250, 210),
    ]) {
      final offset = (point.dy.toInt() * 300 + point.dx.toInt()) * 4;
      expect(
        pixels.getUint8(offset + 2),
        greaterThan(pixels.getUint8(offset) + 40),
      );
    }
    // Cropped-out pixels remain present but dimmed; retained pixels stay white.
    expect(pixels.getUint8((15 * 300 + 15) * 4), inInclusiveRange(110, 125));
    expect(pixels.getUint8((50 * 300 + 50) * 4), 255);
    expect(tester.takeException(), isNull);
  });
}

/// Builds a localized editor without runtime or filesystem dependencies.
Widget _editor(
  ui.Image image, {
  ValueChanged<BubbleImageStyle>? onChanged,
  BubbleImageStyle? initialStyle,
  double textScale = 1,
}) {
  return MaterialApp(
    locale: const Locale('zh'),
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    supportedLocales: AppLocalizations.supportedLocales,
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(
        context,
      ).copyWith(textScaler: TextScaler.linear(textScale)),
      child: child!,
    ),
    home: Scaffold(
      appBar: AppBar(title: const Text('调整用户气泡图片')),
      body: ThemeAssetScope(
        resolver: _ImageResolver(image),
        child: BubbleImageAdjustEditor(
          initialStyle:
              initialStyle ?? const BubbleImageStyle(imagePath: 'source.png'),
          onChanged: onChanged ?? (_) {},
          initialContentPadding: const EdgeInsets.all(12),
          onContentPaddingChanged: (_) {},
          previewBuilder: (context, style, padding) => BubbleSurface(
            color: Colors.white,
            borderRadius: BorderRadius.circular(12),
            imageStyle: style,
            child: Padding(
              padding: padding,
              child: const Text('preview result'),
            ),
          ),
        ),
      ),
    ),
  );
}

/// Creates a uniform image so guide colors and crop shading can be sampled.
ui.Image _sourceImage() {
  final recorder = ui.PictureRecorder();
  Canvas(recorder).drawColor(Colors.white, BlendMode.src);
  final picture = recorder.endRecording();
  final image = picture.toImageSync(100, 100);
  picture.dispose();
  return image;
}

/// Encodes each source column in its red channel to expose slice coordinates.
ui.Image _columnCoordinateImage() {
  final recorder = ui.PictureRecorder();
  final canvas = Canvas(recorder);
  for (var x = 0; x < 100; x++) {
    canvas.drawRect(
      Rect.fromLTWH(x.toDouble(), 0, 1, 100),
      Paint()..color = Color.fromARGB(255, x, 0, 0),
    );
  }
  final picture = recorder.endRecording();
  final image = picture.toImageSync(100, 100);
  picture.dispose();
  return image;
}

class _ImageResolver implements ThemeDecodedImageResolver {
  /// Shares a prepared image with each rendered source view.
  const _ImageResolver(this.image);

  final ui.Image image;

  /// Clones a prepared image for independent widget ownership.
  @override
  ui.Image cloneImage(String reference) => image.clone();

  /// Supplies the prepared image synchronously during widget tests.
  @override
  ui.Image? tryCloneImage(String reference) => image.clone();

  /// Rejects byte reads because this fixture provides already decoded pixels.
  @override
  Future<Uint8List> readBytes(String reference) =>
      throw UnsupportedError('decoded fixture');
}
