import 'dart:io';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/ui/features/chat/components/workspace/file_preview/WorkspaceMediaSource.dart';

/// Exercises actual loopback requests without creating a 400 MiB in-memory fixture.
void main() {
  test(
    'seeking reads only requested ranges and closing revokes the URL',
    () async {
      const size = 400 * 1024 * 1024;
      final reads = <(int, int)>[];
      final source = await WorkspaceMediaSource.fromReader('clip.mp4', (
        offset,
        length,
      ) async {
        reads.add((offset, length));
        final bytes = Uint8List(length);
        for (var index = 0; index < length; index++) {
          bytes[index] = (offset + index) % 251;
        }
        return WorkspaceFileRange(totalSize: size, bytes: bytes);
      });
      final client = HttpClient();
      addTearDown(() => client.close(force: true));
      addTearDown(source.close);

      /// Sends a real player-style HEAD or GET request.
      Future<HttpClientResponse> request(String method, [String? range]) async {
        final req = await client.openUrl(method, source.uri);
        if (range != null) req.headers.set('Range', range);
        return req.close();
      }

      final head = await request('HEAD');
      expect(head.contentLength, size);
      expect(head.headers.contentType?.mimeType, 'video/mp4');
      expect(head.headers.value('Accept-Ranges'), 'bytes');
      await head.drain<void>();
      final probe = await request('GET', 'bytes=0-1');
      expect(probe.statusCode, 206);
      expect(await probe.expand((bytes) => bytes).toList(), [0, 1]);
      expect(reads, [(0, 65536)]);

      final tail = await request('GET', 'bytes=-13');
      expect(
        tail.headers.value('Content-Range'),
        'bytes ${size - 13}-${size - 1}/$size',
      );
      expect(
        await tail.expand((bytes) => bytes).toList(),
        List.generate(13, (i) => (size - 13 + i) % 251),
      );
      expect(reads.last, (size - 13, 13));

      final seek = await request('GET', 'bytes=${size - 600000}-');
      expect(seek.contentLength, 600000);
      await seek.drain<void>();
      expect(reads.skip(2), [(size - 600000, 524288), (size - 75712, 75712)]);
      for (final invalid in [
        'bytes=$size-',
        'bytes=20-4',
        'bytes=-0',
        'bytes=bad',
      ]) {
        final error = await request('GET', invalid);
        expect(error.statusCode, 416);
        expect(error.headers.value('Content-Range'), 'bytes */$size');
        await error.drain<void>();
      }
      expect(reads.length, 4);
      await source.close();
      await expectLater(request('GET'), throwsA(isA<IOException>()));
    },
  );

  test(
    'a file size change interrupts the response after the cached prefix',
    () async {
      final source = await WorkspaceMediaSource.fromReader(
        'private.folder/track',
        (offset, length) async {
          return WorkspaceFileRange(
            totalSize: offset == 0 ? 100000 : 70000,
            bytes: Uint8List(length),
          );
        },
      );
      addTearDown(source.close);
      expect(source.uri.path, isNot(contains('track')));
      final client = HttpClient();
      addTearDown(() => client.close(force: true));
      final request = await client.getUrl(source.uri);
      final response = await request.close();
      expect(response.contentLength, 100000);
      await expectLater(response.drain<void>(), throwsA(isA<IOException>()));
    },
  );

  test(
    'audio requests cross the prefix boundary without duplicating bytes',
    () async {
      final source = await WorkspaceMediaSource.fromReader('track.mp3', (
        offset,
        length,
      ) async {
        final bytes = Uint8List(length)
          ..fillRange(0, length, offset == 0 ? 1 : 2);
        return WorkspaceFileRange(totalSize: 65539, bytes: bytes);
      });
      addTearDown(source.close);
      final client = HttpClient();
      addTearDown(() => client.close(force: true));
      final request = await client.getUrl(source.uri);
      request.headers.set('Range', 'bytes=65534-99999');
      final response = await request.close();
      expect(response.headers.contentType?.mimeType, 'audio/mpeg');
      expect(await response.expand((bytes) => bytes).toList(), [1, 1, 2, 2, 2]);
    },
  );
}
