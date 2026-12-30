import 'dart:async';
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';
import 'package:flutter/foundation.dart' show debugPrint;
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/FfiCoreProxy.dart';
import 'package:operit2/core/bridge/BackgroundCoreProxy.dart';
import 'package:operit2/core/bridge/FfiCoreTransport.dart';
import 'package:operit2/core/bridge/CoreByteTransport.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';

typedef _FixtureSendNative =
    Bool Function(
      Pointer<Void>,
      Int64,
      Pointer<Uint8>,
      UintPtr,
      Pointer<Pointer<Void>>,
      UintPtr,
    );

final class _BatchFrame extends Struct {
  external Pointer<Uint8> bytes;
  @UintPtr()
  external int length;
  external Pointer<Pointer<Void>> handles;
  @UintPtr()
  external int count;
}

late bool Function(Pointer<Void>, int, Pointer<_BatchFrame>, int)
_fixtureSendBatch;

late Pointer<Uint8> Function(int) _fixtureAllocate;
late bool Function(
  Pointer<Void>,
  int,
  Pointer<Uint8>,
  int,
  Pointer<Pointer<Void>>,
  int,
)
_fixtureSend;
late DynamicLibrary _fixtureLibrary;
late Pointer<NativeFunction<Void Function(Pointer<Void>)>>
_fixtureBufferRelease;
late Pointer<Void> Function(int) _fixtureBufferAllocate;
late Pointer<Uint8> Function(Pointer<Void>) _fixtureBufferData;
late void Function(Pointer<Void>) _fixtureBufferSeal;
late Pointer<Void> Function(Pointer<Void>) _fixtureBufferRetain;
late Pointer<Uint8> Function(Pointer<Void>) _fixtureBufferView;
late int Function(Pointer<Void>) _fixtureBufferLength;
late int Function(Pointer<Void>) _fixtureTrackAllocation;
late bool Function(int) _fixtureAllocationIsLive;
final List<String> _nativeFailures = [];

/// Captures the host log call without using a Core request or the client logger.
void _reportFailure(Pointer<Uint8> bytes, int length) {
  _nativeFailures.add(utf8.decode(bytes.asTypedList(length)));
}

/// Loads the production Rust sender in a dependency-free native test library.
Future<void> _loadPortFixture() async {
  final output = await Directory('build/native_tests').create(recursive: true);
  final manifest = Directory.current.uri
      .resolve(
        '../../../hosts/common/operit-host-native-common/tests/port-fixture/Cargo.toml',
      )
      .toFilePath();
  final result = await Process.run(
    'cargo',
    [
      'build',
      '--offline',
      '--manifest-path',
      manifest,
      '--target-dir',
      '${output.absolute.path}/cargo',
      '--message-format=json',
    ],
    environment: {...Platform.environment, 'RUSTFLAGS': '-Awarnings'},
  );
  if (result.exitCode != 0) {
    throw StateError('Native fixture failed: ${result.stderr}');
  }
  final artifacts = const LineSplitter()
      .convert(result.stdout as String)
      .map((line) => jsonDecode(line) as Map<String, dynamic>)
      .where(
        (message) =>
            message['reason'] == 'compiler-artifact' &&
            message['target']['name'] == 'operit_dart_port_fixture',
      );
  final library = (artifacts.single['filenames'] as List).first as String;
  final native = DynamicLibrary.open(library);
  _fixtureLibrary = native;
  _fixtureBufferRelease = native
      .lookup<NativeFunction<Void Function(Pointer<Void>)>>(
        'fixture_buffer_release',
      );
  _fixtureBufferAllocate = native
      .lookupFunction<
        Pointer<Void> Function(UintPtr),
        Pointer<Void> Function(int)
      >('fixture_buffer_allocate');
  _fixtureBufferData = native
      .lookupFunction<
        Pointer<Uint8> Function(Pointer<Void>),
        Pointer<Uint8> Function(Pointer<Void>)
      >('fixture_buffer_data');
  _fixtureBufferSeal = native
      .lookupFunction<
        Void Function(Pointer<Void>),
        void Function(Pointer<Void>)
      >('fixture_buffer_seal');
  _fixtureBufferRetain = native
      .lookupFunction<
        Pointer<Void> Function(Pointer<Void>),
        Pointer<Void> Function(Pointer<Void>)
      >('fixture_buffer_retain');
  _fixtureBufferView = native
      .lookupFunction<
        Pointer<Uint8> Function(Pointer<Void>),
        Pointer<Uint8> Function(Pointer<Void>)
      >('fixture_buffer_view');
  _fixtureBufferLength = native
      .lookupFunction<
        UintPtr Function(Pointer<Void>),
        int Function(Pointer<Void>)
      >('fixture_buffer_length');
  _fixtureAllocate = native
      .lookupFunction<
        Pointer<Uint8> Function(UintPtr),
        Pointer<Uint8> Function(int)
      >('fixture_allocate');
  _fixtureSend = native
      .lookupFunction<
        _FixtureSendNative,
        bool Function(
          Pointer<Void>,
          int,
          Pointer<Uint8>,
          int,
          Pointer<Pointer<Void>>,
          int,
        )
      >('fixture_send');
  _fixtureSendBatch = native
      .lookupFunction<
        Bool Function(Pointer<Void>, Int64, Pointer<_BatchFrame>, UintPtr),
        bool Function(Pointer<Void>, int, Pointer<_BatchFrame>, int)
      >('fixture_send_batch');
  _fixtureTrackAllocation = native
      .lookupFunction<
        UintPtr Function(Pointer<Void>),
        int Function(Pointer<Void>)
      >('fixture_track_allocation');
  _fixtureAllocationIsLive = native
      .lookupFunction<Bool Function(UintPtr), bool Function(int)>(
        'fixture_allocation_is_live',
      );
}

class _HostConnection {
  /// Allocates a token released by the real native allocator finalizer.
  _HostConnection({this.background = false})
    : token = calloc<UintPtr>(2).cast<Void>();

  final Pointer<Void> token;
  final bool background;
  late Pointer<Void> post;
  late int port;
  final List<List<Object?>> items = [];
  final List<String> closedPushes = [];
  final List<String> closedWatches = [];
  final Map<String, int> watches = {};
  final Map<String, int> delayed = {};
  Pointer<Uint8>? lastPayload;

  /// Publishes function pointers using the same versioned descriptor as the Rust host.
  String descriptor() => jsonEncode({
    'version': 6,
    'session': token.address.toString(),
    'attach':
        Pointer.fromFunction<
              Bool Function(Pointer<Void>, Pointer<Void>, Int64)
            >(_attach, false)
            .address
            .toString(),
    'submit':
        Pointer.fromFunction<
              Void Function(
                Pointer<Void>,
                Uint32,
                Int64,
                Pointer<Uint8>,
                UintPtr,
                Pointer<Pointer<Void>>,
                UintPtr,
              )
            >(_submit)
            .address
            .toString(),
    'allocate': Pointer.fromFunction<Pointer<Uint8> Function(UintPtr)>(
      _allocate,
    ).address.toString(),
    'bufferAllocate': _fixtureLibrary
        .lookup<NativeFunction<Pointer<Void> Function(UintPtr)>>(
          'fixture_buffer_allocate',
        )
        .address
        .toString(),
    'bufferData': _fixtureLibrary
        .lookup<NativeFunction<Pointer<Uint8> Function(Pointer<Void>)>>(
          'fixture_buffer_data',
        )
        .address
        .toString(),
    'bufferSeal': _fixtureLibrary
        .lookup<NativeFunction<Void Function(Pointer<Void>)>>(
          'fixture_buffer_seal',
        )
        .address
        .toString(),
    'bufferRetain': _fixtureLibrary
        .lookup<NativeFunction<Pointer<Void> Function(Pointer<Void>)>>(
          'fixture_buffer_retain',
        )
        .address
        .toString(),
    'bufferRelease': _fixtureBufferRelease.address.toString(),
    'free': Pointer.fromFunction<Void Function(Pointer<Uint8>, UintPtr)>(
      _free,
    ).address.toString(),
    'release': calloc.nativeFree.address.toString(),
    'reportFailure':
        Pointer.fromFunction<Void Function(Pointer<Uint8>, UintPtr)>(
          _reportFailure,
        ).address.toString(),
  });

  /// Transfers an immutable external buffer through the actual Dart VM native API.
  void send(
    int kind,
    int id,
    Uint8List payload, [
    List<CoreLinkBufferSpan> buffers = const [],
  ]) {
    final bytes = _fixtureAllocate(9 + payload.length);
    final frame = bytes.asTypedList(9 + payload.length);
    frame[0] = kind;
    ByteData.sublistView(frame).setInt64(1, id, Endian.little);
    frame.setRange(9, frame.length, payload);
    lastPayload = bytes;
    final handles = calloc<Pointer<Void>>(buffers.length + 1);
    try {
      for (var i = 0; i < buffers.length; i++) {
        handles[i] = Pointer<Void>.fromAddress(buffers[i].buffer.token as int);
      }
      expect(
        _fixtureSend(post, port, bytes, frame.length, handles, buffers.length),
        isTrue,
      );
    } finally {
      calloc.free(handles);
    }
  }

  /// Posts a batch whose binary table starts independently at zero for every frame.
  void batch(List<(int, int, CoreLinkMessage)> values) {
    final entries = calloc<_BatchFrame>(values.length);
    final tables = <Pointer<Pointer<Void>>>[];
    try {
      for (var i = 0; i < values.length; i++) {
        final (kind, id, message) = values[i];
        final shared = message.share(_shareFixture);
        final bytes = _fixtureAllocate(9 + shared.bytes.length);
        final frame = bytes.asTypedList(9 + shared.bytes.length);
        frame[0] = kind;
        ByteData.sublistView(frame).setInt64(1, id, Endian.little);
        frame.setRange(9, frame.length, shared.bytes);
        final handles = calloc<Pointer<Void>>(shared.buffers.length + 1);
        tables.add(handles);
        for (var j = 0; j < shared.buffers.length; j++) {
          handles[j] = Pointer<Void>.fromAddress(
            shared.buffers[j].buffer.token as int,
          );
        }
        entries[i].bytes = bytes;
        entries[i].length = frame.length;
        entries[i].handles = handles;
        entries[i].count = shared.buffers.length;
      }
      expect(_fixtureSendBatch(post, port, entries, values.length), isTrue);
    } finally {
      for (final handles in tables) {
        calloc.free(handles);
      }
      calloc.free(entries);
    }
  }

  /// Completes one request with a compact success result.
  void reply(int id, Object? value) {
    final message = encodeCoreLinkMessage({'Ok': value}).share(_shareFixture);
    send(0, id, message.bytes, message.buffers);
  }

  /// Emits one event before the watch-open response to exercise buffering.
  void event(int id, String subscription, String value) => send(
    1,
    id,
    encodeCoreLink([
      subscription,
      {'Ok': _watchPayload('Snapshot', value)},
    ]),
  );
}

final Map<int, _HostConnection> _connections = {};
int _allocatedBuffers = 0;
int _freedBuffers = 0;

/// Captures the VM's thread-safe post entry point and connection-specific port.
bool _attach(Pointer<Void> token, Pointer<Void> post, int port) {
  final connection = _connections[token.address]!;
  connection.post = post;
  connection.port = port;
  return true;
}

/// Allocates the request buffer exposed by the test host ABI.
Pointer<Uint8> _allocate(int length) {
  _allocatedBuffers++;
  return calloc<Uint8>(length);
}

/// Records the release of every submitted request buffer.
void _free(Pointer<Uint8> pointer, int length) {
  _freedBuffers++;
  calloc.free(pointer);
}

/// Copies input synchronously and dispatches the response after the FFI call returns.
void _submit(
  Pointer<Void> token,
  int operation,
  int id,
  Pointer<Uint8> pointer,
  int length,
  Pointer<Pointer<Void>> handles,
  int count,
) {
  final connection = _connections[token.address]!;
  final bytes = Uint8List.fromList(pointer.asTypedList(length));
  final buffers = <CoreLinkSharedBuffer>[];
  for (var i = 0; i < count; i++) {
    final token = _fixtureBufferRetain(handles[i]);
    final view = _fixtureBufferView(token)
        .asTypedList(
          _fixtureBufferLength(token),
          finalizer: _fixtureBufferRelease,
          token: token,
        )
        .asUnmodifiableView();
    buffers.add(
      CoreLinkSharedBuffer(view, token.address, _fixtureBufferRelease.address),
    );
  }
  attachCoreLinkBuffers(bytes, buffers);
  if (connection.background) {
    for (var i = 0; i < count; i++) {
      _fixtureBufferRelease.asFunction<void Function(Pointer<Void>)>()(
        handles[i],
      );
    }
    _fixtureLibrary.lookupFunction<
      Void Function(Pointer<Uint8>, UintPtr),
      void Function(Pointer<Uint8>, int)
    >('fixture_free')(
      pointer,
      ((length + sizeOf<IntPtr>() - 1) & -sizeOf<IntPtr>()) +
          count * sizeOf<IntPtr>(),
    );
  } else {
    _free(pointer, length);
  }
  scheduleMicrotask(() {
    switch (operation) {
      case 0:
        final call = decodeCoreLink<List<Object?>>(bytes);
        if (call[2] == 'delayed') {
          connection.delayed[call[0] as String] = id;
        } else {
          connection.reply(id, call[3]);
        }
      case 1:
        connection.reply(id, 'push-1');
      case 2:
        final item = decodeCoreLink<List<Object?>>(bytes);
        connection.items.add(item);
        if (item[2] == 'fail') {
          connection.send(
            0,
            id,
            encodeCoreLink({
              'Err': {'code': 'SEND_FAILED', 'message': 'send failed'},
            }),
          );
        } else {
          connection.reply(id, null);
        }
      case 3:
        connection.closedPushes.add(utf8.decode(bytes));
        if (connection.items.any((item) => item[2] == 'fail')) {
          connection.send(
            0,
            id,
            encodeCoreLink({
              'Err': {
                'code': 'PUSH_NOT_FOUND',
                'message': 'Push is not owned by this connection',
              },
            }),
          );
        } else {
          connection.reply(id, null);
        }
      case 4:
        connection.reply(
          id,
          _watchPayload('Snapshot', 'snapshot', type: 'Snapshot'),
        );
      case 5:
        final watch = decodeCoreLink<List<Object?>>(bytes);
        final subscription = watch[0] as String;
        connection.watches[subscription] = id;
        connection.event(id, subscription, 'early');
        if (watch[3] == 'openDelayed') return;
        connection.reply(id, subscription);
        if (watch[3] == 'failure') {
          connection.send(
            2,
            id,
            encodeCoreLink({
              'Err': {'code': 'WATCH_FAILED', 'message': 'source failed'},
            }),
          );
          connection.send(3, id, Uint8List(0));
        } else if (watch[3] == 'finite') {
          connection.send(3, id, Uint8List(0));
        }
      case 6:
        final closing = decodeCoreLink<List<Object?>>(bytes);
        final subscription = closing[0] as String;
        final generation = closing[1] as int;
        if (connection.watches[subscription] == generation) {
          connection.closedWatches.add(subscription);
        }
        connection.reply(id, null);
    }
  });
}

/// Creates a compact call request for transport integration tests.
CoreCallRequest _call(String id, String method, Object? args) =>
    CoreCallRequest(
      requestId: id,
      target: 'core/test7',
      methodName: method,
      args: args,
    );

/// Creates a watch whose property selects the test host's stream behavior.
CoreWatchRequest _watch(String property) => CoreWatchRequest(
  requestId: 'watch',
  target: 'core/test7',
  propertyName: property,
  args: null,
);

/// Exercises direct ABI calls and real VM port delivery without compiling the application.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  late FfiCoreTransport transport;
  late FfiCoreProxy proxy;
  late _HostConnection host;
  late List<String> platformMethods;

  setUpAll(_loadPortFixture);
  setUp(() async {
    await ClientLogger.initialize();
    await ClientLogger.clear();
  });

  setUp(() {
    platformMethods = [];
    transport = FfiCoreTransport();
    proxy = FfiCoreProxy(transport: transport);
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(const MethodChannel('operit/runtime'), (
          call,
        ) async {
          platformMethods.add(call.method);
          expect(call.method, 'connectCoreFfi');
          host = _HostConnection();
          _connections[host.token.address] = host;
          return host.descriptor();
        });
  });

  tearDown(() async {
    await transport.close();
    expect(_allocatedBuffers, _freedBuffers);
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(const MethodChannel('operit/runtime'), null);
  });

  test('VM collection releases delivered shared ownership receipts', () async {
    final messages = ReceivePort();
    final adopted = ReceivePort();
    final exit = ReceivePort();
    final isolate = await Isolate.spawn(_receiveOneEnvelope, [
      messages.sendPort,
      _fixtureLibrary
          .lookup<NativeFunction<Pointer<Void> Function(Pointer<Void>)>>(
            'fixture_buffer_retain',
          )
          .address,
      _fixtureBufferRelease.address,
      _fixtureLibrary
          .lookup<NativeFunction<UintPtr Function(Pointer<Void>)>>(
            'fixture_track_allocation',
          )
          .address,
      adopted.sendPort,
    ], onExit: exit.sendPort);
    final port = await messages.first as SendPort;
    messages.close();
    final token = _fixtureBufferAllocate(1024 * 1024);
    _fixtureBufferSeal(token);
    final handles = calloc<Pointer<Void>>()..value = token;
    final frame = _fixtureAllocate(9);
    final tokenProbe = _fixtureTrackAllocation(token);
    final payloadProbe = _fixtureTrackAllocation(
      _fixtureBufferView(token).cast(),
    );
    final metadataProbe = _fixtureTrackAllocation(frame.cast());
    expect(
      [tokenProbe, payloadProbe, metadataProbe].every(_fixtureAllocationIsLive),
      isTrue,
    );
    try {
      expect(
        _fixtureSend(
          NativeApi.postCObject.cast(),
          port.nativePort,
          frame,
          9,
          handles,
          1,
        ),
        isTrue,
      );
      _fixtureBufferRelease.asFunction<void Function(Pointer<Void>)>()(token);
      expect(_fixtureAllocationIsLive(tokenProbe), isFalse);
      final adoptedProbe = await adopted.first as int;
      final probes = [metadataProbe, payloadProbe, adoptedProbe];
      await exit.first;
      for (
        var attempt = 0;
        attempt < 16 && probes.any(_fixtureAllocationIsLive);
        attempt++
      ) {
        final pressure = List.generate(
          32,
          (index) => Uint8List(1024 * 1024)..[0] = index,
        );
        await Future<void>.delayed(const Duration(milliseconds: 10));
        expect(pressure.last[0], 31);
      }
      expect(
        probes.where(_fixtureAllocationIsLive),
        isEmpty,
        reason:
            'Metadata, shared payload and adopted handle must all be released',
      );
    } finally {
      calloc.free(handles);
      adopted.close();
      exit.close();
      isolate.kill();
    }
  });

  test('calls and snapshots use FFI after one host bootstrap', () async {
    expect(
      await proxy.call(_call('one', 'echo', Uint8List.fromList([0, 255]))),
      [0, 255],
    );
    expect(await proxy.call(_call('two', 'echo', 'text')), 'text');
    expect((await proxy.watchSnapshot(_watch('items'))).value, 'snapshot');
    expect(platformMethods, ['connectCoreFfi']);
  });

  test(
    'background owner handles calls, streams, cancellation and failed pushes',
    () async {
      final attach =
          NativeCallable<
            Void Function(Pointer<Void>, Pointer<Void>, Int64)
          >.listener((Pointer<Void> token, Pointer<Void> post, int port) {
            _attach(token, post, port);
          });
      final submit =
          NativeCallable<
            Void Function(
              Pointer<Void>,
              Uint32,
              Int64,
              Pointer<Uint8>,
              UintPtr,
              Pointer<Pointer<Void>>,
              UintPtr,
            )
          >.listener(_submit);
      const background = BackgroundCoreProxy();
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(const MethodChannel('operit/runtime'), (
            call,
          ) async {
            host = _HostConnection(background: true);
            _connections[host.token.address] = host;
            host.token.cast<UintPtr>()[0] = attach.nativeFunction.address;
            host.token.cast<UintPtr>()[1] = submit.nativeFunction.address;
            final descriptor =
                jsonDecode(host.descriptor()) as Map<String, dynamic>;
            for (final entry in {
              'attach': 'fixture_attach',
              'submit': 'fixture_submit',
              'allocate': 'fixture_allocate',
              'free': 'fixture_free',
              'reportFailure': 'fixture_report_failure',
            }.entries) {
              descriptor[entry.key] = _fixtureLibrary
                  .lookup<Void>(entry.value)
                  .address
                  .toString();
            }
            return jsonEncode(descriptor);
          });
      try {
        final result = await background.callBytes(
          _call('one', 'echo', {
            '文本': '中文',
            'binary': Uint8List.fromList([0, 255]),
            'nested': [true, null, 42],
          }),
        );
        expect(result, isA<Uint8List>());
        expect(decodeNativeCoreResult(result), {
          '文本': '中文',
          'binary': [0, 255],
          'nested': [true, null, 42],
        });
        final delayed = background.call(_call('slow', 'delayed', null));
        expect(await background.call(_call('fast', 'echo', 7)), 7);
        host.reply(host.delayed.remove('slow')!, 'done');
        expect(await delayed, 'done');
        expect(
          (await background.watchSnapshot(_watch('items'))).value,
          'snapshot',
        );
        expect(
          (await background.watchStream(_watch('finite')).toList())
              .single
              .value,
          'early',
        );
        final early = Completer<void>();
        final subscription = background
            .watchStream(_watch('openDelayed'))
            .listen((_) => early.complete());
        await early.future;
        await subscription.cancel();
        expect(host.closedWatches, isNotEmpty);
        await expectLater(
          background.watchStream(_watch('failure')).toList(),
          throwsA(
            isA<CoreLinkError>().having((e) => e.code, 'code', 'WATCH_FAILED'),
          ),
        );
        final sink = await background.push(
          const CorePushRequest(
            requestId: 'push',
            target: 'core/test7',
            methodName: 'input',
            args: null,
          ),
        );
        await Future.wait([
          sink.add('a'),
          sink.add(Uint8List.fromList([1, 2])),
        ]);
        expect(host.items.map((e) => e[1]), [0, 1]);
        await expectLater(sink.add('fail'), throwsA(isA<CoreLinkError>()));
        await expectLater(
          sink.close(),
          throwsA(
            isA<CoreLinkError>().having((e) => e.code, 'code', 'SEND_FAILED'),
          ),
        );
        expect(host.closedPushes, ['push-1']);
        final unsendable = ReceivePort();
        try {
          await expectLater(
            background
                .watchStream(
                  CoreWatchRequest(
                    requestId: 'unsendable',
                    target: 'core/test7',
                    propertyName: 'items',
                    args: unsendable,
                  ),
                )
                .toList(),
            throwsA(isA<ArgumentError>()),
          );
          expect(
            await background.call(_call('alive', 'echo', 'alive')),
            'alive',
          );
        } finally {
          unsendable.close();
        }
      } finally {
        await background.close();
        attach.close();
        submit.close();
      }
    },
  );

  test(
    'repeated owner exits release native worker sessions and terminate workers',
    () async {
      final attachments = <int, Completer<void>>{};
      final releases = <int, Completer<void>>{};
      var releaseCount = 0;
      final attach =
          NativeCallable<
            Void Function(Pointer<Void>, Pointer<Void>, Int64)
          >.listener((Pointer<Void> token, Pointer<Void> post, int port) {
            attachments.remove(token.address)!.complete();
          });
      final release = NativeCallable<Void Function(Pointer<Void>)>.listener((
        Pointer<Void> token,
      ) {
        calloc.free(token);
        releaseCount++;
        releases.remove(token.address)!.complete();
      });
      try {
        for (var cycle = 0; cycle < 20; cycle++) {
          final ownerReady = ReceivePort();
          final workerReady = ReceivePort();
          final workerExit = ReceivePort();
          final owner = await Isolate.spawn(
            _holdWorkerOwner,
            ownerReady.sendPort,
          );
          Isolate? worker;
          try {
            await ownerReady.first;
            final connection = _HostConnection(background: true);
            final attached = Completer<void>();
            final released = Completer<void>();
            attachments[connection.token.address] = attached;
            releases[connection.token.address] = released;
            connection.token.cast<UintPtr>()[0] = attach.nativeFunction.address;
            final descriptor =
                jsonDecode(connection.descriptor()) as Map<String, dynamic>;
            descriptor['attach'] = _fixtureLibrary
                .lookup<Void>('fixture_attach')
                .address
                .toString();
            descriptor['release'] = release.nativeFunction.address.toString();
            worker = await Isolate.spawn(
              runCoreWorker,
              (jsonEncode(descriptor), workerReady.sendPort, owner),
              onExit: workerExit.sendPort,
              onError: workerReady.sendPort,
              errorsAreFatal: true,
            );
            expect(await workerReady.first, isA<SendPort>());
            await attached.future;
            owner.kill(priority: Isolate.immediate);
            await released.future.timeout(const Duration(seconds: 5));
            await workerExit.first.timeout(const Duration(seconds: 5));
          } finally {
            owner.kill(priority: Isolate.immediate);
            worker?.kill(priority: Isolate.immediate);
            ownerReady.close();
            workerReady.close();
            workerExit.close();
          }
        }
        expect(releaseCount, 20);
        expect(attachments, isEmpty);
        expect(releases, isEmpty);
        expect(await proxy.call(_call('main', 'echo', 'alive')), 'alive');
      } finally {
        attach.close();
        release.close();
      }
    },
  );

  test(
    'background startup failures settle callers without a UI execution path',
    () async {
      const background = BackgroundCoreProxy();
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(
            const MethodChannel('operit/runtime'),
            (_) async => '{"version":0}',
          );
      final messages = <String?>[];
      final previousDebugPrint = debugPrint;
      debugPrint = (String? message, {int? wrapWidth}) => messages.add(message);
      try {
        await expectLater(
          background.call(_call('bad', 'echo', null)),
          throwsA(isA<RemoteError>()),
        );
        expect(messages.single, contains('Core connection worker terminated'));
        expect(messages.single, contains('runCoreWorker'));
      } finally {
        debugPrint = previousDebugPrint;
        await background.close();
      }
    },
  );

  test('background startup releases a failed host bootstrap', () async {
    const background = BackgroundCoreProxy();
    var attempts = 0;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(const MethodChannel('operit/runtime'), (
          _,
        ) async {
          attempts++;
          throw PlatformException(code: 'BOOTSTRAP_$attempts');
        });
    try {
      await expectLater(
        background.call(_call('before', 'echo', null)),
        throwsA(
          isA<PlatformException>().having((e) => e.code, 'code', 'BOOTSTRAP_1'),
        ),
      );
      await expectLater(
        background.call(_call('after', 'echo', null)),
        throwsA(
          isA<PlatformException>().having((e) => e.code, 'code', 'BOOTSTRAP_2'),
        ),
      );
      expect(attempts, 2);
    } finally {
      await background.close();
    }
  });

  test('retries connection after storage becomes configured', () async {
    var attempts = 0;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(const MethodChannel('operit/runtime'), (
          call,
        ) async {
          attempts++;
          if (attempts == 1) {
            throw PlatformException(
              code: 'OPERIT_RUNTIME_ERROR',
              message: 'Runtime and workspace roots are not configured',
            );
          }
          host = _HostConnection();
          _connections[host.token.address] = host;
          return host.descriptor();
        });
    await expectLater(
      proxy.call(_call('before', 'echo', 'before')),
      throwsA(isA<PlatformException>()),
    );
    expect(await proxy.call(_call('after', 'echo', 'ready')), 'ready');
    expect(attempts, 2);
  });

  test('concurrent replies retain their request identity', () async {
    final first = proxy.call(_call('one', 'delayed', null));
    final second = proxy.call(_call('two', 'delayed', null));
    await pumpEventQueue();
    host.reply(host.delayed['two']!, 'second');
    host.reply(host.delayed['one']!, 'first');
    expect(await Future.wait([first, second]), ['first', 'second']);
  });

  test(
    'response views share native storage and outlive the connection',
    () async {
      final source = await transport.shareBytes(Uint8List.fromList([7, 9]));
      final response = await transport.request(
        CoreTransportOperation.call,
        encodeNativeCoreCallRequest(_call('shared', 'echo', source)),
      );
      final value = decodeNativeCoreResult(response) as Uint8List;
      expect(value, [7, 9]);
      expect(() => response[0] = 255, throwsUnsupportedError);
      expect(() => value[0] = 255, throwsUnsupportedError);
      final sourceToken = coreLinkSharedSpan(source)!.buffer.token as int;
      final receivedToken = coreLinkSharedSpan(value)!.buffer.token as int;
      expect(
        _fixtureBufferView(Pointer<Void>.fromAddress(sourceToken)).address,
        _fixtureBufferView(Pointer<Void>.fromAddress(receivedToken)).address,
      );
      await proxy.call(_call('next', 'echo', 'another allocation'));
      await transport.close();
      await pumpEventQueue();
      expect(value, [7, 9]);
      expect(decodeNativeCoreResult(response), [7, 9]);
    },
  );

  test(
    'concurrent nested shared slices preserve addresses and view identity',
    () async {
      final source = await transport.shareBytes(
        Uint8List.fromList([3, 5, 7, 9]),
      );
      final slice = sliceCoreLinkBytes(source, 1, 3);
      final values = await Future.wait(
        List.generate(16, (index) async {
          final result = await transport.request(
            CoreTransportOperation.call,
            encodeNativeCoreCallRequest(
              _call('$index', 'echo', {
                'data': [source, slice],
              }),
            ),
          );
          return decodeNativeCoreResult(result) as Map;
        }),
      );
      final original = coreLinkSharedSpan(source)!;
      for (final value in values) {
        final data = value['data'] as List;
        final full = coreLinkSharedSpan(data[0] as Uint8List)!;
        final part = coreLinkSharedSpan(data[1] as Uint8List)!;
        expect(identical(full.buffer, original.buffer), isTrue);
        expect((data[1] as Uint8List).toList(), [5, 7]);
        expect(
          _fixtureBufferView(
                Pointer<Void>.fromAddress(part.buffer.token as int),
              ).address +
              part.offset,
          _fixtureBufferView(
                Pointer<Void>.fromAddress(original.buffer.token as int),
              ).address +
              1,
        );
      }
    },
  );

  test(
    'push preserves order and releases a failed stream exactly once',
    () async {
      final push = await proxy.push(
        const CorePushRequest(
          requestId: 'push',
          target: 'core/test7',
          methodName: 'input',
        ),
      );
      await Future.wait([push.add('first'), push.add('second')]);
      await expectLater(push.add('fail'), throwsA(isA<CoreLinkError>()));
      final closing = push.close();
      expect(identical(closing, push.close()), isTrue);
      await expectLater(
        closing,
        throwsA(
          isA<CoreLinkError>().having(
            (error) => error.code,
            'code',
            'SEND_FAILED',
          ),
        ),
      );
      expect(host.items.map((item) => item[1]), [0, 1, 2]);
      expect(host.closedPushes, ['push-1']);
      expect(() => push.add('late'), throwsStateError);
    },
  );

  test('rejected posts release their native allocation immediately', () async {
    await proxy.call(_call('connected', 'echo', null));
    await transport.close();
    final bytes = _fixtureAllocate(64);
    final token = _fixtureBufferAllocate(128);
    _fixtureBufferSeal(token);
    final handles = calloc<Pointer<Void>>()..value = token;
    final metadataProbe = _fixtureTrackAllocation(bytes.cast());
    final payloadProbe = _fixtureTrackAllocation(
      _fixtureBufferView(token).cast(),
    );
    final tokenProbe = _fixtureTrackAllocation(token);
    try {
      expect(
        _fixtureSend(host.post, host.port, bytes, 64, handles, 1),
        isFalse,
      );
      expect(_fixtureAllocationIsLive(metadataProbe), isFalse);
      expect(_fixtureAllocationIsLive(payloadProbe), isTrue);
      expect(_fixtureAllocationIsLive(tokenProbe), isTrue);
    } finally {
      _fixtureBufferRelease.asFunction<void Function(Pointer<Void>)>()(token);
      calloc.free(handles);
    }
    expect(_fixtureAllocationIsLive(tokenProbe), isFalse);
    expect(_fixtureAllocationIsLive(payloadProbe), isFalse);
  });

  test(
    'metadata-only batches preserve byte slots and ordered watch values',
    () async {
      final failureCount = _nativeFailures.length;
      await proxy.call(_call('metadataSetup', 'echo', null));
      final values = <Object?>[];
      final done = Completer<void>();
      proxy
          .watchStream(_watch('metadataBatch'))
          .listen(
            (event) => values.add(event.value),
            onError: done.completeError,
            onDone: done.complete,
          );
      while (host.watches.isEmpty) {
        await Future<void>.delayed(Duration.zero);
      }
      final watch = host.watches.entries.single;
      final expected = <Object?>['early'];
      for (var batch = 0; batch < 256; batch++) {
        host.batch(
          List.generate(12, (index) {
            final value = 'frame-${batch * 12 + index}'.padRight(280, '.');
            expected.add(value);
            return (
              1,
              watch.value,
              encodeCoreLinkMessage([
                watch.key,
                {'Ok': _watchPayload('Changed', value)},
              ]),
            );
          }),
        );
        await Future<void>.delayed(Duration.zero);
      }
      host.send(3, watch.value, Uint8List(0));
      await done.future;
      expect(values, expected);
      expect(platformMethods, ['connectCoreFfi']);
      expect(_nativeFailures, hasLength(failureCount));
    },
  );

  test(
    'one batch preserves independent binary tables and watch identities',
    () async {
      final firstValues = <Object?>[];
      final secondValues = <Object?>[];
      final firstDone = Completer<void>();
      final secondDone = Completer<void>();
      proxy
          .watchStream(_watch('firstBatch'))
          .listen(
            (event) => firstValues.add(event.value),
            onDone: firstDone.complete,
          );
      proxy
          .watchStream(_watch('secondBatch'))
          .listen(
            (event) => secondValues.add(event.value),
            onDone: secondDone.complete,
          );
      while (host.watches.length != 2) {
        await Future<void>.delayed(Duration.zero);
      }
      final watches = host.watches.entries.toList();
      CoreLinkMessage value(String id, List<int> bytes) =>
          encodeCoreLinkMessage([
            id,
            {'Ok': _watchPayload('Changed', Uint8List.fromList(bytes))},
          ]);
      host.batch([
        (1, watches[0].value, value(watches[0].key, [1, 2, 3])),
        (1, watches[1].value, value(watches[1].key, [9, 8, 7, 6])),
        (3, watches[0].value, CoreLinkMessage.bytes(Uint8List(0))),
        (3, watches[1].value, CoreLinkMessage.bytes(Uint8List(0))),
      ]);
      await Future.wait([firstDone.future, secondDone.future]);
      expect(firstValues, [
        'early',
        [1, 2, 3],
      ]);
      expect(secondValues, [
        'early',
        [9, 8, 7, 6],
      ]);
      expect(host.closedWatches, hasLength(2));
    },
  );

  test(
    'early events survive open acknowledgement and finite sources close',
    () async {
      final events = await proxy.watchStream(_watch('finite')).toList();
      expect(events.map((event) => event.value), ['early']);
      expect(host.closedWatches, hasLength(1));
    },
  );

  test('source failures reach the listener and release the watch', () async {
    final values = <Object?>[];
    final errors = <Object>[];
    final done = Completer<void>();
    proxy
        .watchStream(_watch('failure'))
        .listen(
          (event) => values.add(event.value),
          onError: errors.add,
          onDone: done.complete,
        );
    await done.future;
    expect(values, ['early']);
    expect(
      errors.single,
      isA<CoreLinkError>().having(
        (error) => error.code,
        'code',
        'WATCH_FAILED',
      ),
    );
    expect(host.closedWatches, hasLength(1));
  });

  test(
    'cancellation releases native state before the open acknowledgement',
    () async {
      final received = Completer<void>();
      final subscription = proxy
          .watchStream(_watch('openDelayed'))
          .listen((_) => received.complete());
      await received.future;
      final cancelling = subscription.cancel();
      final watch = host.watches.entries.single;
      await cancelling;
      expect(host.closedWatches, [watch.key]);
      host.reply(watch.value, watch.key);
    },
  );

  test(
    'closing a connection fails pending work and rejects later calls',
    () async {
      final pending = proxy.call(_call('one', 'delayed', null));
      final assertion = expectLater(pending, throwsStateError);
      await pumpEventQueue();
      await transport.close();
      await assertion;
      await expectLater(
        proxy.call(_call('two', 'echo', null)),
        throwsStateError,
      );
      final log = await ClientLogger.readText();
      expect(log, isNot(contains('Core FFI connection failed')));
    },
  );

  test(
    'independent connections do not consume each other\'s watch events',
    () async {
      final firstEvents = <Object?>[];
      final first = proxy
          .watchStream(_watch('items'))
          .listen((event) => firstEvents.add(event.value));
      await pumpEventQueue();
      final firstHost = host;
      final otherTransport = FfiCoreTransport();
      final otherProxy = FfiCoreProxy(transport: otherTransport);
      final secondEvents = <Object?>[];
      final second = otherProxy
          .watchStream(_watch('items'))
          .listen((event) => secondEvents.add(event.value));
      try {
        await pumpEventQueue();
        final secondHost = host;
        final firstWatch = firstHost.watches.entries.single;
        final secondWatch = secondHost.watches.entries.single;
        firstHost.event(firstWatch.value, firstWatch.key, 'first only');
        secondHost.event(secondWatch.value, secondWatch.key, 'second only');
        await pumpEventQueue();
        expect(firstEvents, ['early', 'first only']);
        expect(secondEvents, ['early', 'second only']);
        await first.cancel();
        expect(firstHost.closedWatches, [firstWatch.key]);
        expect(secondHost.closedWatches, isEmpty);
      } finally {
        await first.cancel();
        await second.cancel();
        await otherTransport.close();
      }
    },
  );

  test(
    'failed connections preserve the error and reconnect once for new calls',
    () async {
      final pending = proxy.call(_call('one', 'delayed', null));
      final assertion = expectLater(pending, throwsFormatException);
      await pumpEventQueue();
      _nativeFailures.clear();
      host.send(255, 0, Uint8List(0));
      await assertion;
      // The failure is recorded synchronously before any new FFI session opens.
      expect(platformMethods, ['connectCoreFfi']);
      final log = _nativeFailures.single;
      expect(log, contains('Core FFI connection failed pendingRequests=1'));
      expect(log, contains('Unknown Core FFI frame type: 255'));
      expect(log, contains('stackTrace='));
      expect(log, contains('kind=255 id=0'));
      expect(log, contains('pendingIds=[1]'));
      expect(log, contains('at=${DateTime.now().year}-'));
      final failedHost = host;
      expect(platformMethods, ['connectCoreFfi']);
      expect(
        await Future.wait([
          proxy.call(_call('two', 'echo', 'retried')),
          proxy.call(_call('three', 'echo', 'concurrent')),
        ]),
        ['retried', 'concurrent'],
      );
      expect(platformMethods, ['connectCoreFfi', 'connectCoreFfi']);
      expect(host, isNot(same(failedHost)));
      expect(host.delayed, isEmpty);
      expect(_nativeFailures, [log]);
    },
  );

  test('terminal failure closes old watches and permits a new watch', () async {
    final errors = <Object>[];
    final done = Completer<void>();
    proxy
        .watchStream(_watch('items'))
        .listen((_) {}, onError: errors.add, onDone: done.complete);
    await pumpEventQueue();
    host.send(
      4,
      0,
      encodeCoreLink({
        'Err': {
          'code': 'MODULE_DISCONNECTED',
          'message': 'module disconnected',
        },
      }),
    );
    await done.future;
    expect(errors.single, isA<CoreLinkError>());
    expect(platformMethods, ['connectCoreFfi']);
    final events = await proxy.watchStream(_watch('finite')).toList();
    expect(events.map((event) => event.value), ['early']);
    expect(platformMethods, ['connectCoreFfi', 'connectCoreFfi']);
  });

  test(
    'malformed native deliveries close with FormatException and safe diagnostics',
    () async {
      final arena = Arena();
      addTearDown(arena.releaseAll);

      /// Encodes an integer or string as a native scalar.
      Pointer<_TestDartCObject> scalar(int type, int payload) {
        final obj = arena<_TestDartCObject>();
        obj.ref.type = type;
        obj.ref.payload = payload;
        return obj;
      }

      /// Builds a native array whose children live until the test completes.
      Pointer<_TestDartCObject> arrayObj(
        List<Pointer<_TestDartCObject>> items,
      ) {
        final obj = arena<_TestDartCObject>();
        final slots = arena<Pointer<_TestDartCObject>>(items.length);
        for (var i = 0; i < items.length; i++) {
          slots[i] = items[i];
        }
        obj.ref.type = 6;
        obj.ref.payload = items.length;
        obj.ref.arrayValues = slots;
        return obj;
      }

      final postNative = NativeApi.postCObject
          .asFunction<int Function(int, Pointer<Dart_CObject>)>();
      final cases = <(String, Pointer<_TestDartCObject>)>[
        ('non-List root', scalar(3, 42)),
        ('non-List frame', arrayObj([scalar(3, 7)])),
        (
          'non-Uint8List metadata',
          arrayObj([
            arrayObj([scalar(3, 1)]),
          ]),
        ),
        (
          'string metadata',
          arrayObj([
            arrayObj([scalar(5, 'bad'.toNativeUtf8(allocator: arena).address)]),
          ]),
        ),
      ];
      for (final (label, root) in cases) {
        final hostConn = _HostConnection();
        _connections[hostConn.token.address] = hostConn;
        final directTransport = FfiCoreTransport.fromDescriptor(
          hostConn.descriptor(),
        );
        addTearDown(directTransport.close);
        addTearDown(() => _connections.remove(hostConn.token.address));
        final failureCountBefore = _nativeFailures.length;
        expect(postNative(hostConn.port, root.cast<Dart_CObject>()), isNot(0));
        await pumpEventQueue();
        final logs = _nativeFailures.sublist(failureCountBefore).join('\n');
        final expectedMessage = switch (label) {
          'non-List root' => 'Core FFI batch is not a List',
          'non-List frame' => 'Core FFI frame 0 is not a List',
          _ => 'Core FFI metadata slot is not Uint8List',
        };
        expect(
          logs,
          contains('FormatException: $expectedMessage'),
          reason: label,
        );
        expect(logs, contains('diagnostics=ffi-v1-safe'), reason: label);
        expect(logs, isNot(contains('TypeError')), reason: label);
      }
    },
  );

  test(
    'receiver diagnostics never query runtimeType on untrusted batch objects',
    () async {
      final failureCount = _nativeFailures.length;
      final hostConn = _HostConnection();
      _connections[hostConn.token.address] = hostConn;
      final directTransport = FfiCoreTransport.fromDescriptor(
        hostConn.descriptor(),
      );
      addTearDown(directTransport.close);
      addTearDown(() => _connections.remove(hostConn.token.address));
      directTransport.debugDeliverForTest(_TrapRuntimeTypeObject());
      await pumpEventQueue();
      final logs = _nativeFailures.sublist(failureCount).join('\n');
      expect(logs, contains('batchType=unknown'));
      expect(logs, isNot(contains('ffi_rx_diagnostic_error')));
    },
  );
}

/// Keeps an owning isolate alive until its simulated Flutter engine is destroyed.
void _holdWorkerOwner(SendPort ready) {
  final commands = ReceivePort('test-core-worker-owner');
  commands.listen((_) {});
  ready.send(null);
}

/// Lets VM isolate teardown exercise finalizers on a received ownership envelope.
void _receiveOneEnvelope(List<Object> arguments) {
  final parent = arguments[0] as SendPort;
  final retain =
      Pointer<
            NativeFunction<Pointer<Void> Function(Pointer<Void>)>
          >.fromAddress(arguments[1] as int)
          .asFunction<Pointer<Void> Function(Pointer<Void>)>();
  final release =
      Pointer<NativeFunction<Void Function(Pointer<Void>)>>.fromAddress(
        arguments[2] as int,
      );
  final trackAllocation =
      Pointer<NativeFunction<UintPtr Function(Pointer<Void>)>>.fromAddress(
        arguments[3] as int,
      ).asFunction<int Function(Pointer<Void>)>();
  final adopted = arguments[4] as SendPort;
  final port = ReceivePort();
  parent.send(port.sendPort);
  port.listen((dynamic message) {
    final envelope = (message as List).single as List;
    if (envelope.length != 5 || (envelope[2] as Uint8List).length != 1) {
      throw StateError('Invalid fixture ownership receipt');
    }
    final token = retain(Pointer<Void>.fromAddress(envelope[1] as int));
    final view = Pointer<Uint8>.fromAddress(
      envelope[3] as int,
    ).asTypedList(envelope[4] as int, finalizer: release, token: token);
    if (view.first != 0 || view.last != 0) {
      throw StateError('Invalid adopted binary contents');
    }
    adopted.send(trackAllocation(token));
    Isolate.exit();
  });
}

/// Publishes one fixture binary value through the same native immutable lifecycle.
CoreLinkBufferSpan _shareFixture(Uint8List bytes) {
  final shared = coreLinkSharedSpan(bytes);
  if (shared != null) return shared;
  final token = _fixtureBufferAllocate(bytes.length);
  final pointer = _fixtureBufferData(token);
  pointer.asTypedList(bytes.length).setAll(0, bytes);
  _fixtureBufferSeal(token);
  final view = pointer
      .asTypedList(bytes.length, finalizer: _fixtureBufferRelease, token: token)
      .asUnmodifiableView();
  return CoreLinkBufferSpan(
    CoreLinkSharedBuffer(view, token.address, _fixtureBufferRelease.address),
    0,
    bytes.length,
  );
}

/// Builds the standard Watch payload used by the production Link session.
Map<String, Object?> _watchPayload(
  String kind,
  Object? value, {
  String type = 'Event',
}) => {
  'type': type,
  'body': {
    'requestId': null,
    'target': 'core/test7',
    'propertyName': 'items',
    'kind': kind,
    'value': value,
  },
};

/// Layout-compatible Dart_CObject struct for constructing test-only native messages.
final class _TestDartCObject extends Struct {
  @Int32()
  external int type;

  /// Union start at offset 8: length (kArray) or int value / string pointer.
  @Int64()
  external int payload;

  /// kArray `values` field at offset 16 in native Dart_CObject.
  external Pointer<Pointer<_TestDartCObject>> arrayValues;
}

class _TrapRuntimeTypeObject {
  @override
  Type get runtimeType => throw StateError('TRAP: runtimeType queried');

  @override
  String toString() => throw StateError('TRAP: toString queried');
}
