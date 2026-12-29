import 'dart:async';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/host/browser/RuntimeBrowserSurfaceStream.dart';

/// Exercises actual admission and capture ownership without a network or native codec.
void main() {
  testWidgets(
    'a viewer removed before native open leaves no capture or lease timer',
    (tester) async {
      var starts = 0, stops = 0;
      final stream = RuntimeBrowserSurfaceStream(
        setMotion: (_) async {},
        start: () async {
          starts++;
        },
        stop: () async {
          stops++;
        },
        publish: (_, _, _) async {},
        reportError: (_, _) async {},
      );
      final attaching = stream.attach('viewer');
      await stream.detach('viewer');
      await attaching;
      expect(starts, 0);
      expect(stops, 0);
    },
  );

  testWidgets(
    'slow viewer admits three images and resumes from the latest image',
    (tester) async {
      final sent = <({int sequence, List<String> viewers})>[];
      var starts = 0, stops = 0;
      final stream = RuntimeBrowserSurfaceStream(
        setMotion: (_) async {},
        start: () async {
          starts++;
        },
        stop: () async {
          stops++;
        },
        publish: (_, sequence, viewers) async {
          sent.add((sequence: sequence, viewers: viewers));
        },
        reportError: (error, _) async {
          fail('$error');
        },
      );
      await stream.attach('slow');
      await stream.attach('fast');
      for (var sequence = 1; sequence <= 6; sequence++) {
        stream.offer(_frame(sequence));
        await tester.pump();
        stream.feedback('fast', sequence);
        await tester.pump();
      }
      expect(starts, 1);
      expect(
        sent
            .where((item) => item.viewers.contains('slow'))
            .map((item) => item.sequence),
        [1, 2, 3],
      );
      expect(
        sent
            .where((item) => item.viewers.contains('fast'))
            .map((item) => item.sequence),
        [1, 2, 3, 4, 5, 6],
      );
      stream.feedback('slow', 3);
      await tester.pump();
      expect(sent.last.sequence, 6);
      expect(sent.last.viewers, ['slow']);
      expect(() => stream.feedback('slow', 4), throwsStateError);
      stream.feedback('slow', 6);
      stream.feedback('slow', 6);
      await stream.detach('fast');
      expect(stops, 0);
      await stream.detach('slow');
      expect(stops, 1);
      await stream.close();
    },
  );

  testWidgets('byte credits bound large frames before the frame-count limit', (
    tester,
  ) async {
    final sent = <int>[];
    final stream = RuntimeBrowserSurfaceStream(
      setMotion: (_) async {},
      start: () async {},
      stop: () async {},
      publish: (_, sequence, _) async {
        sent.add(sequence);
      },
      reportError: (error, _) async {
        fail('$error');
      },
    );
    await stream.attach('viewer');
    for (var id = 1; id <= 4; id++) {
      stream.offer(
        RuntimeBrowserSurfacePacket(Uint8List(2 * 1024 * 1024), 1280, 720),
      );
      await tester.pump();
    }
    expect(sent, [1, 2]);
    stream.feedback('viewer', 1);
    await tester.pump();
    expect(sent, [1, 2, 4]);
    await stream.close();
  });

  testWidgets('a blocked publication keeps only the latest unsent image', (
    tester,
  ) async {
    final blocked = Completer<void>();
    final sent = <int>[];
    final stream = RuntimeBrowserSurfaceStream(
      setMotion: (_) async {},
      start: () async {},
      stop: () async {},
      publish: (_, sequence, _) async {
        sent.add(sequence);
        if (sequence == 1) await blocked.future;
      },
      reportError: (error, _) async {
        fail('$error');
      },
    );
    await stream.attach('viewer');
    for (var id = 1; id <= 100; id++) {
      stream.offer(_frame(id));
    }
    expect(sent, [1]);
    blocked.complete();
    await tester.pump();
    expect(sent, [1, 100]);
    await stream.close();
  });

  testWidgets(
    'motion preserves viewer credits and restores detail when still',
    (tester) async {
      final modes = <bool>[];
      final sent = <int>[];
      var stops = 0;
      final stream = RuntimeBrowserSurfaceStream(
        nowMillis: () => tester.binding.clock.now().millisecondsSinceEpoch,
        start: () async => modes.add(false),
        setMotion: (motion) async => modes.add(motion),
        stop: () async {
          stops++;
        },
        publish: (_, sequence, _) async => sent.add(sequence),
        reportError: (error, _) async => fail('$error'),
      );
      await stream.attach('viewer');
      final frame = RuntimeBrowserSurfacePacket(Uint8List(100000), 1280, 720);
      for (var i = 0; i < 3; i++) {
        stream.offer(frame);
        await tester.pump(const Duration(milliseconds: 30));
      }
      expect(modes, [false, true]);
      expect(stops, 0);
      stream.offer(frame);
      await tester.pump(const Duration(milliseconds: 250));
      expect(modes, [false, true]);
      expect(sent, [1, 2, 3]);
      await tester.pump(const Duration(milliseconds: 60));
      expect(modes, [false, true, false]);
      expect(stops, 0);
      stream.offer(frame);
      stream.feedback('viewer', 3);
      await tester.pump();
      expect(sent, [1, 2, 3, 5]);
      await stream.close();
      expect(stops, 1);
    },
  );

  testWidgets('static abandoned viewers expire and stop capture', (
    tester,
  ) async {
    var stops = 0;
    final stream = RuntimeBrowserSurfaceStream(
      setMotion: (_) async {},
      start: () async {},
      stop: () async {
        stops++;
      },
      publish: (_, _, _) async {},
      reportError: (_, _) async {},
      nowMillis: () => tester.binding.clock.now().millisecondsSinceEpoch,
    );
    await stream.attach('viewer');
    await tester.pump(const Duration(seconds: 9));
    expect(stops, 1);
    await stream.close();
  });

  testWidgets('late native open is stopped when its last viewer leaves', (
    tester,
  ) async {
    final opened = Completer<void>();
    var stops = 0;
    final stream = RuntimeBrowserSurfaceStream(
      setMotion: (_) async {},
      start: () => opened.future,
      stop: () async {
        stops++;
      },
      publish: (_, _, _) async {},
      reportError: (_, _) async {},
    );
    final attaching = stream.attach('viewer');
    await tester.pump();
    final closing = stream.close();
    opened.complete();
    await attaching;
    await closing;
    expect(stops, 1);
  });
}

/// Creates a small independent compressed packet for admission checks.
RuntimeBrowserSurfacePacket _frame(int value) =>
    RuntimeBrowserSurfacePacket(Uint8List.fromList([value]), 10, 10);
