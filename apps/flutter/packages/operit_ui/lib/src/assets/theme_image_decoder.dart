import 'dart:math' as math;
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter_svg/flutter_svg.dart' show SvgBytesLoader, vg;

/// Largest width or height a theme image may have.
const int themeImageMaxDimension = 4096;

/// Largest pixel count a theme image may have.
const int themeImageMaxPixels = 16777216;

/// Returns the largest size that stays inside the theme image bounds.
(int, int) themeImageFittedSize(int width, int height) {
  if (width <= 0 || height <= 0) {
    throw FormatException('theme image dimensions are invalid');
  }
  final scale = math.min(
    1.0,
    math.min(
      themeImageMaxDimension / math.max(width, height),
      math.sqrt(themeImageMaxPixels / (width * height)),
    ),
  );
  return (
    math.max(1, (width * scale).floor()),
    math.max(1, (height * scale).floor()),
  );
}

/// Fits a cover image to its physical display size without upscaling pixels.
(int, int) _decodeSize(int width, int height, ui.Size? target) {
  final scale = target != null && target.isFinite && !target.isEmpty
      ? math.min(1.0, math.max(target.width / width, target.height / height))
      : 1.0;
  return (
    math.max(1, (width * scale).ceil()),
    math.max(1, (height * scale).ceil()),
  );
}

/// Decodes theme images through Flutter's shared renderer.
///
/// SVG packages pass the Rust contract's bounded static-SVG subset check
/// before reaching this function. Bubble assets keep their intrinsic dimensions;
/// backgrounds use the requested physical display size on every platform.
Future<ui.Image> decodeThemeImageBytes(
  String reference,
  Uint8List bytes, {
  ui.Size? targetSize,
  bool allowOversized = false,
}) async {
  if (reference.toLowerCase().endsWith('.svg')) {
    final pictureInfo = await vg.loadPicture(SvgBytesLoader(bytes), null);
    try {
      final size = pictureInfo.size;
      if (!size.width.isFinite ||
          !size.height.isFinite ||
          size.width <= 0 ||
          size.height <= 0) {
        throw FormatException(
          'SVG intrinsic dimensions are invalid: $reference',
        );
      }
      final width = size.width.ceil();
      final height = size.height.ceil();
      if (width > themeImageMaxDimension ||
          height > themeImageMaxDimension ||
          width * height > themeImageMaxPixels) {
        throw FormatException(
          'SVG pixel dimensions exceed v1 bounds: $reference',
        );
      }
      final (targetWidth, targetHeight) = _decodeSize(
        width,
        height,
        targetSize,
      );
      final recorder = ui.PictureRecorder();
      ui.Canvas(recorder)
        ..scale(targetWidth / width, targetHeight / height)
        ..drawPicture(pictureInfo.picture);
      final picture = recorder.endRecording();
      try {
        return await picture.toImage(targetWidth, targetHeight);
      } finally {
        picture.dispose();
      }
    } finally {
      pictureInfo.picture.dispose();
    }
  }

  final buffer = await ui.ImmutableBuffer.fromUint8List(bytes);
  ui.ImageDescriptor? descriptor;
  ui.Codec? codec;
  try {
    descriptor = await ui.ImageDescriptor.encoded(buffer);
    final (maxWidth, maxHeight) = themeImageFittedSize(
      descriptor.width,
      descriptor.height,
    );
    if (!allowOversized &&
        (maxWidth != descriptor.width || maxHeight != descriptor.height)) {
      throw FormatException(
        'Theme image dimensions exceed v1 bounds: $reference',
      );
    }
    final (targetWidth, targetHeight) = _decodeSize(
      maxWidth,
      maxHeight,
      targetSize,
    );
    codec = await descriptor.instantiateCodec(
      targetWidth: targetWidth,
      targetHeight: targetHeight,
    );
    if (codec.frameCount != 1) {
      throw FormatException(
        'Theme images must contain one static frame: $reference',
      );
    }
    final frame = await codec.getNextFrame();
    return frame.image;
  } finally {
    codec?.dispose();
    descriptor?.dispose();
    buffer.dispose();
  }
}
