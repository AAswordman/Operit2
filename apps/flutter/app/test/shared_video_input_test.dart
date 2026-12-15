import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_folder_access/operit_folder_access.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  const channel = MethodChannel('operit/incoming_files');
  final messenger =
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;

  test(
    'only previewable shares can sample frames and both inputs close',
    () async {
      final calls = <String>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call.method);
        if (call.method == 'ready') {
          return [
            [
              {'token': 'photo', 'name': 'img.jpg', 'byteLength': 3},
              {
                'token': 'clip',
                'name': 'clip.mp4',
                'byteLength': 3000,
                'canRenderFrames': true,
              },
            ],
          ];
        }
        if (call.method == 'videoContactSheet') {
          expect((call.arguments as Map)['token'], 'clip');
          return Uint8List.fromList([0xff, 0xd8, 0xff]);
        }
        if (call.method == 'close') return null;
        fail('Unexpected method ${call.method}');
      });
      addTearDown(() {
        messenger.setMockMethodCallHandler(channel, null);
        channel.setMethodCallHandler(null);
      });
      final inputs = <SelectedFileInput>[];
      await OperitFolderAccessAndroid().receiveIncomingFiles(
        onFiles: inputs.addAll,
        onError: (error, stack) => fail('$error'),
      );
      expect(inputs.first.canRenderFrames, isFalse);
      await expectLater(inputs.first.videoContactSheet(), throwsStateError);
      final image = await inputs.last.videoContactSheet();
      expect(image.mimeType, 'image/jpeg');
      expect(image.name, 'clip.mp4_frames.jpg');
      expect(await image.readChunk(), [0xff, 0xd8, 0xff]);
      await image.close();
      for (final input in inputs) {
        await input.close();
        await input.close();
      }
      await expectLater(inputs.last.videoContactSheet(), throwsStateError);
      expect(calls, ['ready', 'videoContactSheet', 'close', 'close']);
    },
  );
}
