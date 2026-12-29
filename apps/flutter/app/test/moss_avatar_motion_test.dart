import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show PlatformException;
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/ui/features/moss/MossAvatar.dart';
import 'package:operit2/ui/features/moss/MossDashboard.dart';
import 'package:video_player_platform_interface/video_player_platform_interface.dart';

class _MotionBridge extends Fake implements OperitRuntimeBridge {
  final commands = <Map>[];
  String? phase;
  int reads = 0;
  bool idleVideo = false;
  final assets = <String>[];
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'mossAvatarBytes') {
      if (idleVideo) {
        assets.add((request.args as Map)['asset'] as String);
        return encodeCoreLink({
          'Ok': Uint8List.fromList([1, 2, 3]),
        });
      }
      return encodeCoreLink({'Err': 'No player in this test'});
    }
    expect(request.methodName, 'mossAvatar');
    final command = (request.args as Map)['command'] as Map;
    if (command['kind'] == 'status') {
      reads++;
    } else {
      commands.add(command);
      phase = command['kind'] == 'cancelMotion' ? 'cancelled' : 'planning';
    }
    return encodeCoreLink({
      'Ok': {
        'enabled': true,
        'active': {'portrait': 'original.png'},
        'pending': idleVideo
            ? {'idle': 'clip.mp4'}
            : {'portrait': 'new.png', 'thinking': 'existing.gif'},
        'motionJob': phase == null
            ? null
            : {'id': 'job', 'phase': phase, 'total': 3, 'finished': 0},
      },
    });
  }
}

// Keep the real video controller and simulate loss of its native surface.
class _Playback extends VideoPlayerPlatform {
  int opened = 0;
  bool muted = false;
  bool looping = false;
  final playing = <int>[];
  final disposed = <int>[];
  final frames = StreamController<VideoEvent>();

  @override
  Future<void> init() async {}
  @override
  Future<int> createWithOptions(VideoCreationOptions options) async => ++opened;
  @override
  Stream<VideoEvent> videoEventsFor(int playerId) {
    if (playerId == 1) {
      return Stream.error(
        PlatformException(code: 'device', message: 'create device failed'),
      );
    }
    frames.add(
      VideoEvent(
        eventType: VideoEventType.initialized,
        duration: const Duration(seconds: 5),
        size: const Size.square(768),
      ),
    );
    return frames.stream;
  }

  @override
  Future<void> dispose(int playerId) async => disposed.add(playerId);
  @override
  Future<void> setVolume(int playerId, double volume) async =>
      muted = volume == 0;
  @override
  Future<void> setLooping(int playerId, bool looping) async =>
      this.looping = looping;
  @override
  Future<void> play(int playerId) async => playing.add(playerId);
  @override
  Future<void> pause(int playerId) async {}
  @override
  Future<void> setPlaybackSpeed(int playerId, double speed) async {}
  @override
  Future<Duration> getPosition(int playerId) async =>
      const Duration(milliseconds: 240);
  @override
  Widget buildViewWithOptions(VideoViewOptions options) => const SizedBox();
}

void main() {
  setUpAll(ClientLogger.initialize);

  testWidgets('retry plays the saved idle video and never regenerates it', (
    tester,
  ) async {
    final original = VideoPlayerPlatform.instance;
    final video = _Playback();
    VideoPlayerPlatform.instance = video;
    addTearDown(() {
      VideoPlayerPlatform.instance = original;
      unawaited(video.frames.close());
    });
    final bridge = _MotionBridge()..idleVideo = true;
    final avatar = MossAvatarController(GeneratedCoreProxyClients(bridge));
    addTearDown(avatar.dispose);
    await avatar.refresh();
    await tester.pumpWidget(
      const MaterialApp(home: Scaffold(body: SizedBox())),
    );
    unawaited(
      showMossDashboard(
        tester.element(find.byType(Scaffold)),
        avatar,
        'MOSS',
        () {},
      ),
    );
    // Stream subscription cancellation can complete outside the fake clock.
    Future<void> settleVideo() async {
      await tester.pumpAndSettle();
      await tester.runAsync(() => Future<void>.delayed(Duration.zero));
      await tester.pumpAndSettle();
    }

    await settleVideo();
    expect(find.text('Apply'), findsNothing);
    expect(bridge.assets, ['clip.mp4']);
    expect(video.opened, 1);
    expect(find.text('Retry preview'), findsOneWidget);
    expect(video.disposed, [1]);
    await tester.tap(find.text('Retry preview'));
    await settleVideo();
    expect(bridge.assets, ['clip.mp4', 'clip.mp4']);
    expect(bridge.commands, isEmpty);
    expect(video.playing, contains(2));
    expect(video.muted, isTrue);
    expect(video.looping, isTrue);
    expect(find.text('Apply'), findsOneWidget);
    video.frames.addError(
      PlatformException(code: 'device', message: 'surface lost'),
    );
    await settleVideo();
    expect(find.text('Apply'), findsNothing);
    expect(find.text('Retry preview'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
    await settleVideo();
    expect(video.disposed, [1, 2]);
  });

  testWidgets('one picture, no prompt, bulk creation, progress and stop', (
    tester,
  ) async {
    final bridge = _MotionBridge();
    final avatar = MossAvatarController(GeneratedCoreProxyClients(bridge));
    addTearDown(avatar.dispose);
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(360, 760);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    await tester.pumpWidget(
      const MaterialApp(home: Scaffold(body: SizedBox())),
    );
    unawaited(
      showMossDashboard(
        tester.element(find.byType(Scaffold)),
        avatar,
        'MOSS',
        () {},
      ),
    );
    await tester.pumpAndSettle();
    final preview = tester.getRect(find.byType(AvatarMedia));
    final title = tester.getRect(find.text('MOSS'));
    expect(preview.width, greaterThan(200));
    expect(title.top, greaterThan(preview.bottom));
    expect(title.height, lessThan(preview.height / 6));
    expect(tester.takeException(), isNull);

    Future<void> tap(String label) async {
      final target = find.text(label);
      await tester.ensureVisible(target);
      await tester.pumpAndSettle();
      await tester.tap(target);
      await tester.pumpAndSettle();
    }

    await tap('Edit appearance');
    await tap('Create 3 GIFs');
    expect(bridge.commands.single, {
      'kind': 'animate',
      'slot': 'set',
      'reference': 'new.png',
      'format': 'gif',
      'prompt': '',
    });
    expect(avatar.creatingMotion, isTrue);
    final reads = bridge.reads;
    await tester.pump(const Duration(seconds: 2));
    expect(bridge.reads, greaterThan(reads));
    await tap('Stop');
    expect(bridge.commands.last['job'], 'job');
    expect(avatar.creatingMotion, isFalse);
    expect(avatar.active(MossMotion.portrait), 'original.png');
    expect(avatar.pending(MossMotion.thinking), 'existing.gif');
    await tap('Compare');
    expect(find.text('Applied · Portrait'), findsOneWidget);
    expect(find.text('Greeting'), findsOneWidget);
    await tap('Create 3 videos');
    expect(bridge.commands.last['reference'], 'original.png');
    expect(bridge.commands.last['format'], 'video');
    await tap('Stop');
    await tap('Greeting');
    expect(find.text('Reference · Greeting'), findsOneWidget);
    expect(
      tester.widget<AvatarMedia>(find.byType(AvatarMedia)).asset,
      'new.png',
    );
    await tap('Thinking');
    expect(
      tester.widget<AvatarMedia>(find.byType(AvatarMedia)).asset,
      'existing.gif',
    );
    await tap('Create GIF');
    expect(bridge.commands.last['slot'], 'thinking');
    expect(bridge.commands.last['reference'], 'new.png');
    await tap('Stop');
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
