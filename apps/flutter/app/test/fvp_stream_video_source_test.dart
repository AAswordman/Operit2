import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:fvp/fvp.dart';

/// Runs the same bounded source contract in native and browser video adapters.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test(
    'video adapter consumes frames and releases its seekable backing file',
    () async {
      var frames = 0;
      final bytes =
          Stream<Uint8List>.fromIterable([
            Uint8List(1024 * 1024),
            Uint8List(17),
          ]).map((chunk) {
            frames++;
            return chunk;
          });
      final source = await FvpStreamVideoSource.open(bytes);
      expect(frames, 2);
      expect(source.controller.value.isInitialized, isFalse);
      await source.controller.dispose();
      await source.disposeSource();
    },
  );

  test(
    'a failed byte stream rejects preparation before publishing a controller',
    () async {
      final error = StateError('Storage read failed');
      await expectLater(
        FvpStreamVideoSource.open(Stream.error(error)),
        throwsA(same(error)),
      );
    },
  );
}
