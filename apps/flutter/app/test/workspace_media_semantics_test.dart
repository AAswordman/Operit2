import 'dart:ui' show SemanticsAction, SemanticsActionEvent;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/workspace/file_preview/WorkspaceMediaPreviewWidgets.dart';
import 'package:video_player_platform_interface/video_player_platform_interface.dart';

void _perform(WidgetTester tester, Finder target, SemanticsAction action) {
  tester.binding.performSemanticsAction(
    SemanticsActionEvent(
      type: action,
      viewId: tester.view.viewId,
      nodeId: tester.getSemantics(target).id,
    ),
  );
}

void main() {
  late VideoPlayerPlatform originalPlatform;
  late _VideoPlatform platform;

  setUp(() {
    originalPlatform = VideoPlayerPlatform.instance;
    platform = _VideoPlatform();
    VideoPlayerPlatform.instance = platform;
  });

  tearDown(() => VideoPlayerPlatform.instance = originalPlatform);

  Future<void> openPreview(WidgetTester tester) async {
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(splashFactory: NoSplash.splashFactory),
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: WorkspaceVideoPreview(
            uri: Uri.parse('https://example.test/preview.mp4'),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('video exposes play, pause and adjustable playback time', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    try {
      await openPreview(tester);
      final l10n = AppLocalizations.of(
        tester.element(find.byType(WorkspaceVideoPreview)),
      )!;
      final progress = find.bySemanticsLabel(l10n.mediaPlaybackProgress);
      expect(progress, findsOneWidget);
      final progressId = tester.getSemantics(progress).id;
      expect(
        tester.getSemantics(progress),
        isSemantics(
          label: l10n.mediaPlaybackProgress,
          value: l10n.mediaPlaybackPosition('00:00', '01:40'),
          isSlider: true,
          hasEnabledState: true,
          isEnabled: true,
          hasIncreaseAction: true,
          hasDecreaseAction: true,
        ),
      );
      _perform(tester, progress, SemanticsAction.increase);
      await tester.pumpAndSettle();
      expect(platform.seeks, [const Duration(seconds: 5)]);
      expect(
        tester.getSemantics(progress),
        isSemantics(value: l10n.mediaPlaybackPosition('00:05', '01:40')),
      );
      _perform(tester, progress, SemanticsAction.decrease);
      await tester.pumpAndSettle();
      expect(platform.seeks.last, Duration.zero);
      expect(tester.getSemantics(progress).id, progressId);
      final play = find.byTooltip(l10n.mediaPlay);
      expect(
        tester.getSemantics(play),
        isSemantics(
          tooltip: l10n.mediaPlay,
          isButton: true,
          hasTapAction: true,
        ),
      );
      _perform(tester, play, SemanticsAction.tap);
      await tester.pump();
      expect(platform.plays, 1);
      final pause = find.byTooltip(l10n.pause);
      expect(
        tester.getSemantics(pause),
        isSemantics(tooltip: l10n.pause, isButton: true, hasTapAction: true),
      );
      final previousPauses = platform.pauses;
      _perform(tester, pause, SemanticsAction.tap);
      await tester.pump();
      expect(platform.pauses, previousPauses + 1);
      expect(find.byTooltip(l10n.mediaPlay), findsOneWidget);
    } finally {
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump();
      semantics.dispose();
    }
  });

  testWidgets('unknown playback duration disables seeking', (tester) async {
    platform.duration = Duration.zero;
    final semantics = tester.ensureSemantics();
    try {
      await openPreview(tester);
      final l10n = AppLocalizations.of(
        tester.element(find.byType(WorkspaceVideoPreview)),
      )!;
      final progress = find.bySemanticsLabel(l10n.mediaPlaybackProgress);
      expect(
        tester.getSemantics(progress),
        isSemantics(
          label: l10n.mediaPlaybackProgress,
          value: l10n.mediaPlaybackPosition('00:00', '00:00'),
          isSlider: true,
          hasEnabledState: true,
          isEnabled: false,
          hasIncreaseAction: false,
          hasDecreaseAction: false,
        ),
      );
      _perform(tester, progress, SemanticsAction.increase);
      await tester.pump();
      expect(platform.seeks, isEmpty);
    } finally {
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump();
      semantics.dispose();
    }
  });
}

class _VideoPlatform extends VideoPlayerPlatform {
  Duration duration = const Duration(seconds: 100);
  Duration position = Duration.zero;
  final seeks = <Duration>[];
  int plays = 0;
  int pauses = 0;

  @override
  Future<void> init() async {}

  @override
  Future<int?> createWithOptions(VideoCreationOptions options) async => 1;

  @override
  Stream<VideoEvent> videoEventsFor(int playerId) => Stream.value(
    VideoEvent(
      eventType: VideoEventType.initialized,
      duration: duration,
      size: const Size(320, 180),
    ),
  );

  @override
  Future<void> dispose(int playerId) async {}

  @override
  Future<void> setLooping(int playerId, bool looping) async {}

  @override
  Future<void> setVolume(int playerId, double volume) async {}

  @override
  Future<void> setPlaybackSpeed(int playerId, double speed) async {}

  @override
  Future<void> play(int playerId) async {
    plays++;
  }

  @override
  Future<void> pause(int playerId) async {
    pauses++;
  }

  @override
  Future<void> seekTo(int playerId, Duration value) async {
    position = value;
    seeks.add(value);
  }

  @override
  Future<Duration> getPosition(int playerId) async => position;

  @override
  Widget buildViewWithOptions(VideoViewOptions options) => const SizedBox();
}
