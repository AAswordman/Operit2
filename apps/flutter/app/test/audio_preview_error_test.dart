import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/ui/common/markdown/MarkdownAudioRenderer.dart';
import 'package:operit2/ui/features/chat/components/workspace/file_preview/WorkspaceMediaPreviewWidgets.dart';

/// Exercises the real audio player with errors from its platform event channel.
void main() {
  testWidgets('Decode errors stay with the affected audio preview', (
    tester,
  ) async {
    await ClientLogger.initialize();
    const channel = 'xyz.luan/audioplayers';
    const workspaceUrl = 'https://example.com/track.mp3';
    final messenger = tester.binding.defaultBinaryMessenger;
    final players = <String, MockStreamHandlerEventSink>{};
    final released = <String>[];
    messenger.setMockMethodCallHandler(
      const MethodChannel('$channel.global'),
      (_) async => null,
    );
    messenger.setMockStreamHandler(
      const EventChannel('$channel.global/events'),
      MockStreamHandler.inline(onListen: (_, _) {}),
    );
    messenger.setMockMethodCallHandler(const MethodChannel(channel), (
      call,
    ) async {
      final id = call.arguments['playerId'] as String;
      if (call.method == 'create') {
        messenger.setMockStreamHandler(
          EventChannel('$channel/events/$id'),
          MockStreamHandler.inline(
            onListen: (_, sink) {
              players[id] = sink;
            },
          ),
        );
      } else if (call.method == 'release') {
        released.add(id);
      } else if (call.method == 'setSourceUrl' &&
          call.arguments['url'] == workspaceUrl) {
        players[id]!.success({'event': 'audio.onPrepared', 'value': true});
        players[id]!.success({'event': 'audio.onDuration', 'value': 2000});
      } else if (call.method == 'setSourceUrl' || call.method == 'seek') {
        players[id]!.error(
          code: '3',
          message: 'MediaEngine error',
          details: '请求的操作中出现错误。',
        );
      }
      return null;
    });

    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Column(
            children: [
              const MarkdownAudioRenderer(
                audioMarkdown: '![audio](https://example.com/broken.mp3)',
                textColor: Colors.black,
              ),
              Expanded(
                child: WorkspaceAudioPreview(
                  uri: Uri.parse(workspaceUrl),
                  title: 'track.mp3',
                ),
              ),
            ],
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.byIcon(Icons.music_off), findsOneWidget);
    expect(released, hasLength(1));
    final sliders = tester.widgetList<Slider>(find.byType(Slider));
    expect(sliders.first.onChanged, isNull);
    expect(sliders.last.max, 2000);
    sliders.last.onChanged!(500);
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.textContaining('MediaEngine error'), findsOneWidget);
    await tester.pumpWidget(const SizedBox.shrink());
    expect(released, unorderedEquals(players.keys));
  });
}
