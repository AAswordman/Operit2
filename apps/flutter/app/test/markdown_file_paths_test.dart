import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/ui/common/markdown/MarkdownFileScope.dart';
import 'package:operit2/ui/common/markdown/MarkdownImagePreview.dart';
import 'package:operit2/ui/common/markdown/MarkdownImageRenderer.dart';
import 'package:operit2/ui/common/markdown/MarkdownRemoteImage.dart';
import 'package:operit2/core/logging/ClientLogger.dart';

void main() {
  setUpAll(ClientLogger.initialize);
  for (final (source, expected) in [
    ('chart.png', 'chart.png'),
    ('./chart.png', 'chart.png'),
    ('images/chart.png', 'images/chart.png'),
    ('../shared/chart.png', '../shared/chart.png'),
    ('./中文%20图.png', '中文 图.png'),
    ('https://example.com/chart.png', 'https://example.com/chart.png'),
  ]) {
    testWidgets(
      'relative file scope retains its owner and preview for $source',
      (tester) async {
        final bridge = _ScopedImageBridge();
        final clients = GeneratedCoreProxyClients(bridge);
        const base = '/operitapp/outputs/family';
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: MarkdownFileScope(
                basePath: base,
                nodeId: 'origin',
                messageTimestamp: 42,
                clients: clients,
                child: MarkdownRemoteImage(url: source),
              ),
            ),
          ),
        );
        await _settleImages(tester);
        expect(bridge.sources, [expected]);
        expect(find.byIcon(Icons.broken_image_outlined), findsNothing);
        await tester.tap(find.byType(Image));
        await _settleImages(tester);
        final scope = MarkdownFileScope.maybeOf(
          tester.element(find.byType(MarkdownImagePreview)),
        )!;
        expect(scope.basePath, base);
        expect(scope.nodeId, 'origin');
        expect(scope.clients, same(clients));
        expect(bridge.sources.every((path) => path == expected), isTrue);
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets(
    'a failed remote image shows only one caption',
    (tester) async {
      final bridge = _ScopedImageBridge(offline: true);
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: MarkdownFileScope(
              basePath: '/operitapp/outputs/family',
              nodeId: 'origin',
              clients: GeneratedCoreProxyClients(bridge),
              child: const MarkdownImageRenderer(
                imageMarkdown: '![Corridor](images/chart.png)',
                textColor: Colors.black,
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(bridge.sources, ['images/chart.png']);
      expect(find.byIcon(Icons.broken_image_outlined), findsOneWidget);
      expect(find.text('Corridor'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );
}

Future<void> _settleImages(WidgetTester tester) async {
  await tester.pump();
  for (final element in find.byType(Image).evaluate()) {
    final image = element.widget as Image;
    await tester.runAsync(() => precacheImage(image.image, element));
  }
  await tester.pumpAndSettle();
}

class _ScopedImageBridge extends OperitRuntimeBridge {
  _ScopedImageBridge({this.offline = false});
  final bool offline;
  final sources = <String>[];
  final bytes = base64Decode(
    'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAAXNSR0IArs4c6QAAAARnQU1BAACxjwv8YQUAAAAJcEhZcwAADsMAAA7DAcdvqGQAAAANSURBVBhXY2Bg+P8fAAMCAf/Jsq3uAAAAAElFTkSuQmCC',
  );

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    expect(request.methodName, 'readMessageImage');
    final args = request.args as Map;
    final path = args['path'] as String;
    expect(args['directory'], '/operitapp/outputs/family');
    expect(args['sourceNode'], 'origin');
    expect(args['fullResolution'], sources.isNotEmpty);
    if (!offline) expect(args['messageTimestamp'], 42);
    sources.add(path);
    if (offline) {
      throw StateError('offline');
    }
    return encodeCoreLink({'Ok': bytes});
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) async* {
    if (request.propertyName == 'materializedFilesRevisionFlow') return;
    expect(request.propertyName, 'imageBytes');
    sources.add((request.args as Map)['url'] as String);
    yield CoreEvent.raw(
      requestId: request.requestId,
      target: request.target,
      propertyName: request.propertyName,
      kind: 'Changed',
      valueBytes: encodeCoreLink({
        'bytes': bytes,
        'displayUrl': null,
        'error': null,
      }),
      decodeValue: (data) => decodeCoreLink<Object?>(data),
    );
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError('Images must not upload content');

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError('Images use the existing stream contract');
}
