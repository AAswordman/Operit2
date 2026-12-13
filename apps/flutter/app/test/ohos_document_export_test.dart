import 'dart:io';

import 'package:file_selector_ohos/file_selector_ohos.dart';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';

/// Supplies a document grant without opening a device picker.
class _Selector extends FileSelectorOhos {
  /// Returns the picker URI unchanged.
  @override
  Future<FileSaveLocation?> getSaveLocation({
    List<XTypeGroup>? acceptedTypeGroups,
    SaveDialogOptions options = const SaveDialogOptions(),
  }) async => FileSaveLocation('file://docs/Download/test.log');
}

/// Checks the private payload lifetime across native completion and failure.
void main() {
  final messenger = TestWidgetsFlutterBinding.ensureInitialized().defaultBinaryMessenger;
  const channel = MethodChannel('dev.flutter.packages.file_selector_ohos/save');
  for (final fail in [false, true]) {
    test('document URI copy releases staging, failure=$fail', () async {
      late File staged;
      messenger.setMockMethodCallHandler(channel, (call) async {
        expect(call.method, 'copyFileFromPath');
        expect(call.arguments['destinationUri'], 'file://docs/Download/test.log');
        staged = File(call.arguments['sourcePath'] as String);
        expect(await staged.readAsBytes(), [0, 128, 255]);
        if (fail) throw PlatformException(code: 'COPY_FAILED');
        return null;
      });
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
      final save = _Selector().saveFile(file: XFile.fromData(Uint8List.fromList([0, 128, 255])));
      if (fail) {
        await expectLater(save, throwsA(isA<PlatformException>()));
      } else {
        expect((await save)?.path, 'file://docs/Download/test.log');
      }
      expect(await staged.parent.exists(), isFalse);
    });
  }
}
