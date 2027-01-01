// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';

import 'package:operit2/core/bridge/CoreProxy.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/bridge/ProxyCoreRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/core/browser/BrowserSessions.dart';
import 'package:operit2/ui/features/chat/components/workspace/terminal/WorkspaceTerminalSessions.dart';

/// Verifies generated reverse-stream clients serialize structured item values.
void main() {
  test('a failed browser write releases the stream and stale input', () async {
    await ClientLogger.initialize();
    final bridge = _PausedBrowserBridge();
    final browser = BrowserSessions(clients: GeneratedCoreProxyClients(bridge));
    await browser.interact('tab', {'type': 'key'});
    final failed = bridge.sink;
    await failed.entered.future;
    await browser.interact('tab', {'type': 'pointer', 'eventType': 'down'});
    await browser.interact('tab', {
      'type': 'surfaceFeedback',
      'viewerId': 'v',
      'sequence': 1,
    });
    failed.resume.completeError(
      const CoreLinkError(code: 'INTERNAL_ERROR', message: 'connection abort'),
    );
    await Future<void>.delayed(Duration.zero);
    expect(failed.closed, isTrue);
    expect(failed.items, hasLength(1));

    final next = bridge._pausedSink = _PausedBrowserSink();
    next.resume.complete();
    await browser.interact('tab', {'type': 'surfaceStart', 'viewerId': 'v'});
    await Future<void>.delayed(Duration.zero);
    final sent = next.items.single as Map;
    expect(jsonDecode(sent['payloadJson'] as String)['type'], 'surfaceStart');
  });

  test(
    'paused browser input coalesces decode feedback until the writer resumes',
    () async {
      final bridge = _PausedBrowserBridge();
      final browser = BrowserSessions(
        clients: GeneratedCoreProxyClients(bridge),
      );
      await browser.interact('session', {
        'type': 'surfaceFeedback',
        'viewerId': 'viewer',
        'sequence': 1,
      });
      await bridge.sink.entered.future;
      for (var sequence = 2; sequence <= 100; sequence++) {
        await browser.interact('session', {
          'type': 'surfaceFeedback',
          'viewerId': 'viewer',
          'sequence': sequence,
        });
      }
      expect(bridge.sink.items, hasLength(1));
      bridge.sink.resume.complete();
      await bridge.sink.second.future;
      expect(bridge.sink.items, hasLength(2));
      expect(
        jsonDecode(
          (bridge.sink.items.last as Map)['payloadJson'] as String,
        )['sequence'],
        100,
      );
    },
  );

  test(
    'browser feedback bypasses queued scrolling without losing input order',
    () async {
      final bridge = _PausedBrowserBridge();
      final browser = BrowserSessions(
        clients: GeneratedCoreProxyClients(bridge),
      );
      await browser.interact('tab', {'type': 'surfaceStart', 'viewerId': 'v'});
      await bridge.sink.entered.future;
      for (var i = 0; i < 12; i++) {
        await browser.interact('tab', {'type': 'scroll', 'dx': 0, 'dy': 2});
      }
      await browser.interact('tab', {'type': 'pointer', 'eventType': 'down'});
      await browser.interact('tab', {'type': 'scroll', 'dx': 0, 'dy': -1});
      await browser.interact('tab', {
        'type': 'surfaceFeedback',
        'viewerId': 'v',
        'sequence': 3,
      });
      bridge.sink.resume.complete();
      await bridge.sink.second.future;
      await Future<void>.delayed(Duration.zero);
      final sent = bridge.sink.items
          .map((item) => jsonDecode((item as Map)['payloadJson'] as String))
          .toList();
      expect(sent.map((item) => item['type']), [
        'surfaceStart',
        'surfaceFeedback',
        'scroll',
        'pointer',
        'scroll',
      ]);
      expect(sent[2]['dy'], 24);
      expect(sent.last['dy'], -1);
    },
  );

  test(
    'device session clients preserve node targets across call watch and push',
    () async {
      final bridge = _DeviceSessionBridge();
      final clients = GeneratedCoreProxyClients(bridge);
      final browser = BrowserSessions(
        clients: clients,
        targetNodeId: 'device-b',
      );
      final terminal = WorkspaceTerminalSessions(
        clients: clients,
        targetNodeId: 'device-b',
      );

      expect(await browser.listSessions(), isEmpty);
      expect(await terminal.listSessions(), isEmpty);
      await browser.close('same-id');
      await terminal.closePtySession('same-id');
      await browser.watchEvents('same-id').toList();
      final output = await clients.servicesRuntimeTerminalService
          .terminalPtyOutput(sessionId: 'same-id', targetNodeId: 'device-b')
          .single;
      expect(output, [0, 127, 255]);
      await clients.servicesRuntimeBrowserService.submitBrowserInteractions(
        targetNodeId: 'device-b',
        commands: const Stream<RuntimeBrowserCommand>.empty(),
      );

      expect(bridge.calls.map((request) => request.methodName), [
        'listBrowserSessions',
        'listTerminalSessions',
        'closeBrowserSession',
        'closeTerminalPty',
      ]);
      for (final request in bridge.calls) {
        expect((request.args as Map)['targetNodeId'], 'device-b');
      }
      expect(bridge.watches.map((request) => request.propertyName), [
        'browserSessionEvents',
        'terminalPtyOutput',
      ]);
      for (final request in bridge.watches) {
        expect((request.args as Map)['targetNodeId'], 'device-b');
        expect((request.args as Map)['sessionId'], 'same-id');
      }
      expect((bridge.pushRequest!.args as Map)['targetNodeId'], 'device-b');
      await BrowserSessions(clients: clients).listSessions();
      expect((bridge.calls.last.args as Map)['targetNodeId'], isNull);
    },
  );

  test('concurrent compose submissions own distinct push streams', () async {
    final bridge = _ConcurrentPushBridge();
    final clients = GeneratedCoreProxyClients(bridge);

    await Future.wait([
      for (var index = 0; index < 1024; index++)
        clients.servicesComposeDslSessionService.submit(
          sessionId: 'session-$index',
          commands: const Stream<ToolPkgComposeDslCommand>.empty(),
        ),
    ]);

    expect(bridge.requests, hasLength(1024));
    expect(
      bridge.requests.map((request) => request.requestId).toSet(),
      hasLength(1024),
    );
    expect(bridge.sinks.every((sink) => sink.closed), isTrue);
  });

  test(
    'device space watch decodes membership and online changes together',
    () async {
      final bridge = _DeviceSpaceBridge();
      final snapshots = await GeneratedCoreProxyClients(
        bridge,
      ).server.runtimeRemoteLinkService.deviceSpaceSnapshotFlow().toList();
      expect(bridge.watchRequest?.propertyName, 'deviceSpaceSnapshotFlow');
      expect(snapshots.map((s) => s.space.members.length), [1, 2, 2]);
      expect(snapshots.map((s) => s.topology.devices.length), [1, 2, 2]);
      expect(snapshots[1].topology.devices.last.online, isTrue);
      expect(snapshots[2].topology.devices.last.online, isFalse);
    },
  );
  test('browser interaction stream sends a Link map', () async {
    final bridge = _RecordingBridge();
    const command = RuntimeBrowserCommand(
      action: 'interact',
      sessionId: 'session-1',
      url: null,
      script: null,
      payloadJson: '{"type":"pointer"}',
      userAgent: null,
      headers: <String, String>{},
    );
    final client = GeneratedCoreProxyClients(
      bridge,
    ).servicesRuntimeBrowserService;

    await client.submitBrowserInteractions(
      targetNodeId: null,
      commands: Stream<RuntimeBrowserCommand>.value(command),
    );

    expect(bridge.pushRequest?.methodName, 'submitBrowserInteractions');
    expect(bridge.sink.items, <Object?>[command.toJson()]);
    expect(bridge.sink.closed, isTrue);
  });

  test('chatMessagesFlow reconstructs delta stream descriptors', () async {
    final bridge = _GeneratedFlowBridge();
    final client = GeneratedCoreProxyClients(bridge).chatRuntimeHolderMain;

    final snapshots = await client
        .chatMessagesFlow(chatId: 'chat-1')
        .take(2)
        .toList();

    expect(bridge.watchRequest?.propertyName, 'chatMessagesFlow');
    expect(snapshots.first.single.contentStream, isNull);
    final contentStream = snapshots.last.single.contentStream;
    expect(contentStream, isNotNull);
    expect(await contentStream!.first.then((event) => event.value), 'hello');
    expect(bridge.openedStreamIds, <String>['stream-ai']);
  });

  test(
    'chatMessagesFlow preserves embedded stream identity by stream id',
    () async {
      final proxy = _GeneratedFlowCoreProxy();
      final client = GeneratedCoreProxyClients(
        ProxyCoreRuntimeBridge(coreProxy: proxy),
      ).chatRuntimeHolderMain;

      final snapshots = await client
          .chatMessagesFlow(chatId: 'chat-1')
          .take(2)
          .toList();

      final firstStream = snapshots.first.single.contentStream;
      final secondStream = snapshots.last.single.contentStream;
      expect(firstStream, isNotNull);
      expect(identical(firstStream, secondStream), isTrue);
      expect(await firstStream!.first.then((event) => event.value), 'hello');
      expect(proxy.embeddedWatchOpenCount, 1);
    },
  );

  test(
    'completed embedded stream descriptor preserves wrapper identity',
    () async {
      final proxy = _GeneratedFlowCoreProxy();
      final bridge = ProxyCoreRuntimeBridge(coreProxy: proxy);
      final firstStream = bridge.openEmbeddedCoreStream<MarkdownStreamEvent>(
        'stream-ai',
        'core/test64',
        'openCoreStream',
        <String, Object?>{'streamId': 'stream-ai'},
        MarkdownStreamEvent.fromMessagePack,
      );

      expect(await firstStream.map((event) => event.value).toList(), <String?>[
        'hello',
      ]);

      final secondStream = bridge.openEmbeddedCoreStream<MarkdownStreamEvent>(
        'stream-ai',
        'core/test64',
        'openCoreStream',
        <String, Object?>{'streamId': 'stream-ai'},
        MarkdownStreamEvent.fromMessagePack,
      );

      expect(identical(firstStream, secondStream), isTrue);
      expect(await secondStream.map((event) => event.value).toList(), <String?>[
        'hello',
      ]);
      expect(proxy.embeddedWatchOpenCount, 2);
    },
  );

  test('embedded stream values retain slices of their source bytes', () async {
    final proxy = _GeneratedFlowCoreProxy();
    final bridge = ProxyCoreRuntimeBridge(coreProxy: proxy);
    final bytes = encodeCoreLink(Uint8List.fromList([7, 9]));
    proxy.embeddedValueBytes = bytes;
    final values = await bridge
        .openEmbeddedCoreStream<Uint8List>(
          'binary-stream',
          'core/test64',
          'openCoreStream',
          null,
          (reader) => reader.readBytes(),
        )
        .toList();
    expect(values.single, [7, 9]);
    bytes[bytes.length - 1] = 42;
    expect(values.single, [7, 42]);
    expect(proxy.embeddedWatchOpenCount, 1);
  });
}

/// Records the values a generated Core client submits to its Link bridge.
class _RecordingBridge extends OperitRuntimeBridge {
  final _RecordingPushSink sink = _RecordingPushSink();
  CorePushRequest? pushRequest;

  /// Rejects encoded calls because this test only exercises reverse streams.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) {
    throw UnimplementedError();
  }

  /// Rejects direct calls because this test only exercises reverse streams.
  @override
  Future<Object?> call(CoreCallRequest request) {
    throw UnimplementedError();
  }

  /// Captures the generated stream open request and returns its recording sink.
  @override
  Future<CorePushSink> push(CorePushRequest request) async {
    pushRequest = request;
    return sink;
  }

  /// Rejects embedded streams because this test only exercises reverse streams.
  @override
  Stream<T> openEmbeddedCoreStream<T>(
    String streamId,
    String target,
    String propertyName,
    Object? args,
    T Function(CoreLinkValueReader reader) decode,
  ) {
    throw UnimplementedError();
  }

  /// Rejects snapshots because this test only exercises reverse streams.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) {
    throw UnimplementedError();
  }

  /// Rejects watch streams because this test only exercises reverse streams.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    throw UnimplementedError();
  }
}

/// Captures generated service addresses while preserving the binary PTY payload.
class _DeviceSessionBridge extends _RecordingBridge {
  final calls = <CoreCallRequest>[];
  final watches = <CoreWatchRequest>[];

  /// Supplies the list and close responses expected by the owned session clients.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request);
    return encodeCoreLink({'Ok': switch (request.methodName) {
        'listBrowserSessions' || 'listTerminalSessions' => <Object?>[],
        'closeBrowserSession' || 'closeTerminalPty' => null,
        _ => throw StateError('Unexpected call ${request.methodName}'),
      }});
  }

  /// Emits raw terminal bytes and an empty browser event stream for the selected device.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) async* {
    watches.add(request);
    if (request.propertyName == 'terminalPtyOutput') {
      yield _rawGeneratedEvent(
        request,
        'Changed',
        Uint8List.fromList([0, 127, 255]),
      );
    }
  }
}

/// Records ordered Link values produced by a generated reverse-stream client.
class _RecordingPushSink implements CorePushSink {
  final List<Object?> items = <Object?>[];
  var closed = false;

  /// Records one submitted Link value.
  @override
  Future<void> add(Object? args) async {
    items.add(args);
  }

  /// Records completion of the reverse stream.
  @override
  Future<void> close() async {
    closed = true;
  }
}

/// Gives the browser's real generated reverse-stream writer a blocked first send.
class _PausedBrowserBridge extends _RecordingBridge {
  var _pausedSink = _PausedBrowserSink();

  /// Exposes the transport gate with its concrete test controls.
  @override
  _PausedBrowserSink get sink => _pausedSink;
}

class _PausedBrowserSink extends _RecordingPushSink {
  final entered = Completer<void>();
  final resume = Completer<void>();
  final second = Completer<void>();

  /// Blocks transport capacity while preserving the actual async input subscription.
  @override
  Future<void> add(Object? args) async {
    items.add(args);
    if (items.length == 1) {
      entered.complete();
      await resume.future;
    } else if (!second.isCompleted) {
      second.complete();
    }
  }
}

/// Enforces the shared runtime's duplicate-id rejection for concurrent streams.
class _ConcurrentPushBridge extends _RecordingBridge {
  final List<CorePushRequest> requests = [];
  final List<_RecordingPushSink> sinks = [];
  final Set<String> _openedIds = {};

  /// Reserves each request id and gives every accepted stream its own sink.
  @override
  Future<CorePushSink> push(CorePushRequest request) async {
    if (!_openedIds.add(request.requestId)) {
      throw const CoreLinkError(
        code: 'PUSH_ALREADY_EXISTS',
        message: 'Link push stream already exists',
      );
    }
    requests.add(request);
    final sink = _RecordingPushSink();
    sinks.add(sink);
    return sink;
  }
}

/// Emits generated watch events that mimic a streamed AI message update.
class _DeviceSpaceBridge extends _GeneratedFlowBridge {
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) async* {
    watchRequest = request;
    for (var step = 0; step < 3; step++) {
      final members = ['ios', if (step > 0) 'mac'];
      yield _rawGeneratedEvent(request, 'Snapshot', {
        'space': {
          'spaceId': 'space-test',
          'spaceName': 'test',
          'spaceRevision': step == 0 ? 1 : 2,
          'members': members,
        },
        'topology': {
          'currentDeviceId': 'ios',
          'connections': <Object?>[],
          'devices': [
            for (final id in members)
              {
                'deviceId': id,
                'userName': '',
                'deviceName': id,
                'platform': id,
                'model': 'test',
                'coreVersion': null,
                'currentIdentity': null,
                'online': id == 'ios' || step == 1,
              },
          ],
        },
      });
    }
  }
}

class _GeneratedFlowBridge extends OperitRuntimeBridge {
  CoreWatchRequest? watchRequest;
  final openedStreamIds = <String>[];

  /// Rejects encoded calls because this test only exercises generated watches.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) {
    throw UnimplementedError();
  }

  /// Rejects direct calls because this test only exercises generated watches.
  @override
  Future<Object?> call(CoreCallRequest request) {
    throw UnimplementedError();
  }

  /// Rejects client-owned streams because this test only exercises generated watches.
  @override
  Future<CorePushSink> push(CorePushRequest request) {
    throw UnimplementedError();
  }

  /// Opens one deterministic embedded Markdown stream.
  @override
  Stream<T> openEmbeddedCoreStream<T>(
    String streamId,
    String target,
    String propertyName,
    Object? args,
    T Function(CoreLinkValueReader reader) decode,
  ) {
    openedStreamIds.add(streamId);
    return Stream<T>.value(
      const MarkdownStreamEvent(
            chatId: 'chat-1',
            eventType: 'text',
            value: 'hello',
            id: null,
            blockId: null,
            inlineId: null,
            parentBlockId: null,
            nodeType: null,
            headerLevel: null,
            xml: null,
          )
          as T,
    );
  }

  /// Rejects snapshots because this test only exercises stream watches.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) {
    throw UnimplementedError();
  }

  /// Emits a full chat snapshot followed by an incremental stream descriptor.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) async* {
    watchRequest = request;
    yield _rawGeneratedEvent(request, 'Snapshot', <Object?>[
      _chatMessageValue(contentStream: null),
    ]);
    yield _rawGeneratedEvent(request, 'Delta', <String, Object?>{
      r'$coreDelta': <Object?>[
        <String, Object?>{
          'op': 'set',
          'path': <Object?>[0, 'contentStream'],
          'value': _streamDescriptorValue('stream-ai'),
        },
      ],
    });
  }
}

/// Emits generated watch events through the production ProxyCoreRuntimeBridge path.
class _GeneratedFlowCoreProxy extends CoreProxy {
  CoreWatchRequest? outerWatchRequest;
  Uint8List embeddedValueBytes = encodeCoreLink(
    _markdownStreamEventValue('hello'),
  );
  var embeddedWatchOpenCount = 0;

  /// Rejects offline rescue calls because this test only exercises watch streams.
  @override
  Future<Object?> dataRescue(Map<String, Object?> request) {
    throw UnimplementedError();
  }

  /// Rejects storage default reads because this test only exercises watch streams.
  @override
  Future<Map<Object?, Object?>> runtimeStorageDefaults() {
    throw UnimplementedError();
  }

  /// Rejects storage path normalization because this test only exercises watch streams.
  @override
  Future<Map<Object?, Object?>> runtimeStoragePaths(
    String runtimeRoot,
    String workspaceRoot,
  ) {
    throw UnimplementedError();
  }

  /// Rejects storage root writes because this test only exercises watch streams.
  @override
  Future<void> setRuntimeStorageRoots(
    String runtimeRoot,
    String workspaceRoot,
  ) {
    throw UnimplementedError();
  }

  /// Rejects bootstrap reads because this test only exercises watch streams.
  @override
  Future<String?> runtimeBootstrapRead() {
    throw UnimplementedError();
  }

  /// Rejects bootstrap writes because this test only exercises watch streams.
  @override
  Future<void> runtimeBootstrapWrite(String content) {
    throw UnimplementedError();
  }

  /// Rejects application restarts because this test only exercises watch streams.
  @override
  Future<void> restartApplication() {
    throw UnimplementedError();
  }

  /// Rejects identity switches because this test only exercises watch streams.
  @override
  Future<String> switchRuntimeIdentity(
    String runtimeRoot,
    String workspaceRoot,
  ) {
    throw UnimplementedError();
  }

  /// Rejects gateway stops because this test only exercises watch streams.
  @override
  Future<void> stopGateway() {
    throw UnimplementedError();
  }

  /// Rejects encoded calls because this test only exercises generated watches.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) {
    throw UnimplementedError();
  }

  /// Rejects client-owned streams because this test only exercises generated watches.
  @override
  Future<CorePushSink> push(CorePushRequest request) {
    throw UnimplementedError();
  }

  /// Rejects snapshots because this test only exercises stream watches.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) {
    throw UnimplementedError();
  }

  /// Emits chat flow updates and embedded markdown stream events.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) async* {
    if (request.propertyName == 'chatMessagesFlow') {
      outerWatchRequest = request;
      final descriptor = _streamDescriptorValue('stream-ai');
      yield _rawGeneratedEvent(request, 'Snapshot', <Object?>[
        _chatMessageValue(contentStream: descriptor),
      ]);
      yield _rawGeneratedEvent(request, 'Delta', <String, Object?>{
        r'$coreDelta': <Object?>[
          <String, Object?>{
            'op': 'set',
            'path': <Object?>[0, 'contentStream'],
            'value': descriptor,
          },
        ],
      });
      return;
    }
    if (request.propertyName == 'openCoreStream') {
      embeddedWatchOpenCount += 1;
      yield CoreEvent.raw(
        requestId: request.requestId,
        target: request.target,
        propertyName: request.propertyName,
        kind: 'Snapshot',
        valueBytes: embeddedValueBytes,
        decodeValue: (_) =>
            throw StateError('embedded values require typed decoding'),
      );
      yield _rawGeneratedEvent(request, 'Completed', null);
      return;
    }
    throw StateError('unexpected core watch: ${request.propertyName}');
  }
}

/// Creates one raw watch event for the generated proxy test bridge.
CoreEvent _rawGeneratedEvent(
  CoreWatchRequest request,
  String kind,
  Object? value,
) {
  return CoreEvent.raw(
    requestId: request.requestId,
    target: request.target,
    propertyName: request.propertyName,
    kind: kind,
    valueBytes: encodeCoreLink(value),
    decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
  );
}

/// Builds the minimal complete ChatMessage Link map required by generated decoding.
Map<String, Object?> _chatMessageValue({required Object? contentStream}) {
  return <String, Object?>{
    'sender': 'ai',
    'parts': <Object?>[],
    'timestamp': 1,
    'roleName': '',
    'selectedVariantIndex': 0,
    'variantCount': 1,
    'provider': '',
    'modelName': '',
    'inputTokens': 0,
    'outputTokens': 0,
    'cachedInputTokens': 0,
    'sentAt': 0,
    'outputDurationMs': 0,
    'waitDurationMs': 0,
    'completedAt': 0,
    'displayMode': 'NORMAL',
    'isFavorite': false,
    'contentStream': contentStream,
    'pluginExtensions': <String, Object?>{},
  };
}

/// Builds one embedded stream descriptor in the Link wire shape.
Map<String, Object?> _streamDescriptorValue(String streamId) {
  return <String, Object?>{
    r'$coreStream': <String, Object?>{
      'streamId': streamId,
      'target': 'core/test64',
      'propertyName': 'openCoreStream',
      'args': <String, Object?>{'streamId': streamId},
    },
  };
}

/// Builds the minimal MarkdownStreamEvent Link map required by embedded decoding.
Map<String, Object?> _markdownStreamEventValue(String value) {
  return const MarkdownStreamEvent(
    chatId: 'chat-1',
    eventType: 'text',
    value: null,
    id: null,
    blockId: null,
    inlineId: null,
    parentBlockId: null,
    nodeType: null,
    headerLevel: null,
    xml: null,
  ).toJson()..['value'] = value;
}
