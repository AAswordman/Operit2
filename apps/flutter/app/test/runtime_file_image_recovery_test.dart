import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/ui/common/markdown/MarkdownFileScope.dart';
import 'package:operit2/ui/common/markdown/MarkdownRemoteImage.dart';
import 'package:operit2/ui/features/chat/components/style/input/common/ChatAttachmentImagePreview.dart';

final _png = base64Decode(
  'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAAXNSR0IArs4c6QAAAARnQU1BAACxjwv8YQUAAAAJcEhZcwAADsMAAA7DAcdvqGQAAAANSURBVBhXY2Bg+P8fAAMCAf/Jsq3uAAAAAElFTkSuQmCC',
);

Widget _view(GeneratedCoreProxyClients clients, String kind) => switch (kind) {
  'attachment' => ChatAttachmentImagePreview(
    attachmentPath: '/operitapp/outputs/family/photo.png',
    fileName: 'photo.png',
    sourceNodeId: 'origin',
    allowRemote: false,
    clients: clients,
  ),
  _ => MarkdownFileScope(
    basePath: '/operitapp/outputs/family',
    nodeId: 'origin',
    clients: clients,
    child: MarkdownRemoteImage(url: 'photo.$kind', enablePreview: false),
  ),
};

Widget _page(List<Widget> children) => MaterialApp(
  home: Scaffold(
    body: Column(
      children: [
        for (final child in children)
          SizedBox(width: 100, height: 100, child: child),
      ],
    ),
  ),
);

/// Deliver the materialization event and rebuild the retry and attachment futures before decoding.
Future<void> _settleImages(WidgetTester tester) async {
  for (var frame = 0; frame < 3; frame++) {
    await tester.pump();
  }
  for (final element in find.byType(Image).evaluate()) {
    final image = element.widget as Image;
    await tester.runAsync(() => precacheImage(image.image, element));
  }
  await tester.pumpAndSettle();
  await tester.runAsync(() => Future<void>.delayed(Duration.zero));
  await tester.pumpAndSettle();
}

void main() {
  for (final kind in ['png', 'svg', 'attachment']) {
    testWidgets(
      '$kind recovers on materialization without rebuilding its parent',
      (tester) async {
        final bridge = _FileBridge();
        final clients = GeneratedCoreProxyClients(bridge);
        await tester.pumpWidget(_page([_view(clients, kind)]));
        await tester.pumpAndSettle();
        expect(find.byIcon(Icons.broken_image_outlined), findsOneWidget);
        expect(bridge.activeWatches, 1);
        final failedReads = bridge.reads;
        await tester.pump(const Duration(seconds: 30));
        expect(
          bridge.reads,
          failedReads,
          reason: 'no polling or snapshot retry loop',
        );

        bridge.available = true;
        bridge.materialized.add(1);
        await _settleImages(tester);
        expect(find.byIcon(Icons.broken_image_outlined), findsNothing);
        if (kind == 'svg') {
          expect(find.byType(SvgPicture), findsOneWidget);
        } else {
          expect(
            tester.widget<RawImage>(find.byType(RawImage)).image,
            isNotNull,
          );
        }
        expect(
          bridge.activeWatches,
          0,
          reason: 'success releases the Core watch',
        );
        final loadedReads = bridge.reads;
        bridge.materialized.add(2);
        await tester.pumpAndSettle();
        expect(
          bridge.reads,
          loadedReads,
          reason: 'loaded images keep their cache',
        );
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox());
        await bridge.materialized.close();
      },
    );
  }

  testWidgets('cached sibling failures share a watch and both recover', (
    tester,
  ) async {
    final bridge = _FileBridge();
    final clients = GeneratedCoreProxyClients(bridge);
    await tester.pumpWidget(
      _page([_view(clients, 'png'), _view(clients, 'png')]),
    );
    await tester.pumpAndSettle();
    expect(find.byIcon(Icons.broken_image_outlined), findsNWidgets(2));
    expect(bridge.activeWatches, 1);
    expect(bridge.totalWatches, 1);
    bridge.available = true;
    bridge.materialized.add(1);
    await _settleImages(tester);
    expect(find.byIcon(Icons.broken_image_outlined), findsNothing);
    expect(find.byType(RawImage), findsNWidgets(2));
    expect(bridge.activeWatches, 0);
    await tester.pumpWidget(const SizedBox());
    await bridge.materialized.close();
  });

  testWidgets(
    'disposing missing images releases their watch and prevents retries',
    (tester) async {
      final bridge = _FileBridge();
      final clients = GeneratedCoreProxyClients(bridge);
      await tester.pumpWidget(_page([_view(clients, 'attachment')]));
      await tester.pumpAndSettle();
      expect(bridge.activeWatches, 1);
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      await tester.runAsync(() => Future<void>.delayed(Duration.zero));
      await tester.pumpAndSettle();
      expect(bridge.activeWatches, 0);
      final reads = bridge.reads;
      bridge.available = true;
      bridge.materialized.add(1);
      await tester.pumpAndSettle();
      expect(bridge.reads, reads);
      expect(tester.takeException(), isNull);
      await bridge.materialized.close();
    },
  );
}

class _FileBridge extends OperitRuntimeBridge {
  final materialized = StreamController<int>.broadcast();
  bool available = false;
  int reads = 0;
  int activeWatches = 0;
  int totalWatches = 0;

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    final args = request.args as Map;
    if (request.methodName == 'readFileBytes') {
      expect(args['localOnly'], isTrue);
      expect(args['preferLocal'], isTrue);
    } else {
      expect(request.methodName, 'readMessageImage');
      expect(args['fullResolution'], isFalse);
    }
    expect(args['sourceNode'], 'origin');
    reads++;
    if (!available) throw StateError('not downloaded');
    final bytes = (args['path'] as String).endsWith('.svg')
        ? utf8.encode(
            '<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10"><rect width="10" height="10" fill="red"/></svg>',
          )
        : _png;
    return encodeCoreLink({'Ok': Uint8List.fromList(bytes)});
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) async* {
    expect(request.propertyName, 'materializedFilesRevisionFlow');
    totalWatches++;
    activeWatches++;
    CoreEvent event(int revision) => CoreEvent.raw(
      requestId: request.requestId,
      target: request.target,
      propertyName: request.propertyName,
      kind: 'Changed',
      valueBytes: encodeCoreLink(revision),
      decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
    );
    try {
      yield event(0);
      yield* materialized.stream.map(event);
    } finally {
      activeWatches--;
    }
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}
