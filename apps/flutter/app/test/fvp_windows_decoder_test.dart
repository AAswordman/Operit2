import 'dart:ffi' hide Size;
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:fvp/fvp.dart' show FVPControllerExtensions;
import 'package:fvp/src/fvp_platform_interface.dart';
import 'package:fvp/src/video_player_mdk.dart';
import 'package:operit2/ui/features/chat/components/workspace/file_preview/WorkspaceVideoControllerFactory.dart';
import 'package:operit2/ui/theme/ThemeVideoAssetLoader.dart';
import 'package:operit_ui/operit_ui.dart';
import 'package:video_player_platform_interface/video_player_platform_interface.dart';

/// Exercises the actual decoder with Windows FVP/MDK DLLs on the loader path.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final enabled = Platform.environment['OPERIT_FVP_NATIVE_TEST'] == '1';
  late VideoPlayerPlatform previousPlayer;
  late FvpPlatform previousTextures;
  late MdkVideoPlayerPlatform platform;
  late _Textures textures;

  setUpAll(() {
    if (!enabled) return;
    // flutter_tester does not register the Windows plugin that enables posts
    // from MDK worker threads to Dart. Invoke that plugin lifecycle explicitly.
    DynamicLibrary.open(
      'fvp.dll',
    ).lookupFunction<Void Function(), void Function()>('MdkCallbacksStartup')();
  });
  tearDownAll(() {
    if (!enabled) return;
    DynamicLibrary.open(
      'fvp.dll',
    ).lookupFunction<Void Function(), void Function()>(
      'MdkCallbacksShutdown',
    )();
  });

  setUp(() {
    previousPlayer = VideoPlayerPlatform.instance;
    previousTextures = FvpPlatform.instance;
    textures = _Textures();
    FvpPlatform.instance = textures;
    platform = MdkVideoPlayerPlatform();
    VideoPlayerPlatform.instance = platform;
  });
  tearDown(() {
    VideoPlayerPlatform.instance = previousPlayer;
    FvpPlatform.instance = previousTextures;
  });

  test(
    'avatar playback excludes AAC without muting a concurrent normal video',
    () async {
      // Synthetic 64x32 teal H.264 and one second of silent stereo AAC.
      const clip = 'test/fixtures/avatar_with_silent_audio.mp4';
      final bytes = await File(clip).readAsBytes();
      final handles = <WorkspaceVideoControllerHandle>[];
      try {
        final players = await Future.wait([
          for (final pixels in <int?>[16, 80, null])
            createWorkspaceVideoController(
              bytes,
              clip,
              silentPreviewPixels: pixels,
            ).then((handle) {
              handles.add(handle);
              return handle.controller;
            }),
        ]);
        final avatar = players.first;
        final normal = players.last;
        expect(avatar.getMediaInfo()?.audio, hasLength(1));
        expect(textures.sizes[avatar.playerId], const Size(32, 16));
        expect(textures.sizes[players[1].playerId], const Size(64, 32));
        expect(textures.sizes[normal.playerId], const Size(64, 32));
        expect(avatar.getActiveAudioTracks(), isEmpty);
        expect(normal.getActiveAudioTracks(), [0]);
        await avatar.setLooping(true);
        for (var i = 0; i < 4; i++) {
          await avatar.play();
          await Future<void>.delayed(const Duration(milliseconds: 125));
          await avatar.pause();
          expect(avatar.value.hasError, isFalse);
        }
        expect(avatar.getActiveAudioTracks(), isEmpty);
        expect(normal.getActiveAudioTracks(), [0]);
      } finally {
        for (final handle in handles) {
          await handle.controller.dispose();
          await handle.disposeSource();
        }
      }
      expect(textures.active, isEmpty);
    },
    skip: !enabled,
  );

  test(
    'native decoder opens the streamed file used by video backgrounds',
    () async {
      final request = ThemeVideoAssetLoader(
        resolver: _DecoderAssets(),
        reference: 'test/fixtures/background_video.mp4',
      );
      try {
        final controller = await request.initialize();
        expect(controller.value.isInitialized, isTrue);
        expect(controller.value.size.width, 32);
        expect(controller.value.size.height, 32);
        expect(controller.value.volume, 0);
        expect(controller.value.isLooping, isTrue);
      } finally {
        await request.dispose(throwOnFailure: true);
      }
      expect(textures.active, isEmpty);
    },
    skip: !enabled,
  );

  test('native invalid media fails locally and releases the player', () async {
    final request = ThemeVideoAssetLoader(
      resolver: _DecoderAssets(),
      reference: 'pubspec.yaml',
    );
    try {
      await expectLater(
        request.initialize(),
        throwsA(
          isA<ThemeAssetFailure>().having(
            (failure) => (failure.cause as PlatformException).code,
            'native error',
            'media open error',
          ),
        ),
      );
    } finally {
      await request.dispose();
    }
    expect(textures.active, isEmpty);
  }, skip: !enabled);

  test(
    'failed native creations retain separate IDs until subscription and cleanup',
    () async {
      final data = DataSource(
        sourceType: DataSourceType.network,
        uri: Uri.dataFromBytes([1, 2, 3], mimeType: 'video/mp4').toString(),
      );
      final ids = <int>[];
      try {
        ids.add((await platform.create(data))!);
        ids.add((await platform.create(data))!);
        expect(ids[0], isNot(ids[1]));
        // A delayed controller subscription must not emit an unhandled Zone error.
        await Future<void>.delayed(Duration.zero);
        for (final id in ids) {
          await expectLater(
            platform.videoEventsFor(id),
            emitsError(
              isA<PlatformException>().having(
                (error) => error.code,
                'code',
                'media open error',
              ),
            ),
          );
        }
      } finally {
        for (final id in ids) {
          await platform.dispose(id);
        }
      }
    },
    skip: !enabled,
  );
}

/// Supplies real local file frames to the platform adapter.
class _DecoderAssets implements ThemeMediaAssetResolver {
  /// Feeds the real decoder from file chunks instead of a data URL.
  @override
  Stream<Uint8List> readStream(String reference) => File(reference).openRead().map(Uint8List.fromList);
  @override
  Future<Uint8List> readBytes(String reference) => throw StateError('Whole-video reads are forbidden');
}

/// Replaces only texture allocation; media loading and decoding use real MDK.
class _Textures extends FvpPlatform {
  final active = <int>{};
  final sizes = <int, Size>{};
  int _next = 1;

  /// Records a texture allocation after MDK has obtained valid video geometry.
  @override
  Future<int> createTexture(
    int playerHandle,
    int width,
    int height,
    bool tunnel,
  ) async {
    final id = _next++;
    active.add(id);
    sizes[id] = Size(width.toDouble(), height.toDouble());
    return id;
  }

  /// Records native player teardown without requesting a GPU surface.
  @override
  Future<void> releaseTexture(int playerHandle, int textureId) async {
    active.remove(textureId);
  }

  /// Avoids system audio configuration in decoder checks.
  @override
  Future<void> setMixWithOthers(bool mixWithOthers) async {}
}
