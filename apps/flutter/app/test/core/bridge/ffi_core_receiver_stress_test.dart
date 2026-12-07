import 'dart:async';
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';
import 'dart:isolate';

import 'package:ffi/ffi.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/FfiCoreProxy.dart';
import 'package:operit2/core/bridge/FfiCoreTransport.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';

/// Builds the production Rust transport with a deterministic test Core.
Future<DynamicLibrary> _loadFixture() async {
  final output = await Directory('build/native_tests').create(recursive: true);
  final manifest = Directory.current.uri
      .resolve('../native/operit-flutter-bridge/tests/ffi-receiver/Cargo.toml')
      .toFilePath();
  final result = await Process.run(
    'cargo',
    [
      'build',
      '--offline',
      '--release',
      '--manifest-path',
      manifest,
      '--target-dir',
      '${output.absolute.path}/cargo',
      '--message-format=json',
    ],
    environment: {...Platform.environment, 'RUSTFLAGS': '-Awarnings'},
  );
  final messages = const LineSplitter()
      .convert(result.stdout as String)
      .map((line) => jsonDecode(line) as Map<String, dynamic>)
      .toList();
  if (result.exitCode != 0) {
    final errors = messages
        .where((entry) => entry['reason'] == 'compiler-message')
        .map((entry) => entry['message']['rendered'])
        .join('\n');
    throw StateError(
      'Native receiver fixture failed: ${result.stderr}\n$errors',
    );
  }
  final artifact = messages.singleWhere(
    (entry) =>
        entry['reason'] == 'compiler-artifact' &&
        entry['target']['name'] == 'operit_ffi_receiver_fixture',
  );
  return DynamicLibrary.open((artifact['filenames'] as List).first as String);
}

/// Checks every byte and the binary ranges returned by the native test source.
void _checkValue(Object? value, int seed, int size) {
  final items = value as List;
  expect(items[0], seed);
  for (final (index, length) in [
    (1, size),
    (2, size),
    (3, size - size ~/ 2),
    (4, 0),
  ]) {
    final bytes = items[index] as Uint8List;
    expect(bytes.length, length);
    expect(bytes.every((byte) => byte == seed % 251), isTrue);
  }
}

/// Allocates and releases short-lived Dart objects to exercise native finalizers during delivery.
Future<void> _memoryPressure() async {
  for (var round = 0; round < 8; round++) {
    final pressure = List.generate(
      8,
      (index) => Uint8List(1024 * 1024)..[0] = index,
    );
    expect(pressure.last[0], 7);
    await Future<void>.delayed(Duration.zero);
  }
}

/// Waits until all requested gates have been reached on the other side of FFI.
Future<void> _waitForGates(int mask, int Function() entered) async {
  final clock = Stopwatch()..start();
  while (entered() & mask != mask) {
    if (clock.elapsed >= const Duration(seconds: 5)) {
      fail('Gates $mask did not enter. Observed ${entered()}.');
    }
    await Future<void>.delayed(const Duration(milliseconds: 5));
  }
}

class _OutboxProbe {
  /// Adds the test post callback while keeping the production transport intact.
  _OutboxProbe(DynamicLibrary library, String descriptor) {
    final abi = jsonDecode(descriptor) as Map<String, dynamic>;
    final session = Pointer<Void>.fromAddress(
      int.parse(abi['session'] as String),
    );
    abi['attach'] = library
        .lookup<NativeFunction<Void Function()>>('ffi_receiver_attach_probe')
        .address
        .toString();
    this.descriptor = jsonEncode(abi);
    final readDepth = library
        .lookupFunction<
          UintPtr Function(Pointer<Void>),
          int Function(Pointer<Void>)
        >('ffi_receiver_outbox_depth');
    depth = () => readDepth(session);
    posts = library.lookupFunction<UintPtr Function(), int Function()>(
      'ffi_receiver_accepted_posts',
    );
    arm = library.lookupFunction<Void Function(Uint32), void Function(int)>(
      'ffi_receiver_arm_post_gate',
    );
  }

  late final String descriptor;
  late final int Function() depth;
  late final int Function() posts;
  late final void Function(int) arm;
}

/// Runs the real FFI receiver on a Dart isolate that can be blocked on demand.
Future<void> _runBlockedReceiver(
  (String, int, int, int, int, SendPort) bootstrap,
) async {
  final (descriptor, blockAddress, callGate, receiverGate, watchGate, reports) =
      bootstrap;
  final transport = FfiCoreTransport.fromDescriptor(descriptor);
  final proxy = FfiCoreProxy(transport: transport);
  final commands = ReceivePort();
  try {
    final reply = proxy.call(
      CoreCallRequest(
        requestId: 'receiver-pending-call',
        target: 'receiver-fixture',
        methodName: 'suspend',
        args: callGate,
      ),
    );
    final watch = watchGate == 0
        ? null
        : proxy
              .watchStream(
                CoreWatchRequest(
                  requestId: 'paused-receiver-watch',
                  target: 'receiver-fixture',
                  propertyName: 'burst',
                  args: {
                    'gate': watchGate,
                    'count': 8192,
                    'seed': 0,
                    'size': 8192,
                  },
                ),
              )
              .map((event) => (event.value as List)[0] as int)
              .toList();
    reports.send(commands.sendPort);
    await commands.first;
    Pointer<NativeFunction<Void Function(Uint32)>>.fromAddress(
      blockAddress,
    ).asFunction<void Function(int)>()(receiverGate);
    final result = await reply;
    reports.send(watch == null ? result : (result, await watch));
  } catch (error, stack) {
    reports.send('$error\n$stack');
  } finally {
    commands.close();
    await transport.close();
  }
}

/// Exercises real Rust replies, stream batches and native ownership without malformed input.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final rounds = int.parse(
    Platform.environment['OPERIT_FFI_STRESS_ROUNDS'] ?? '20',
  );
  late DynamicLibrary library;
  late FfiCoreTransport transport;
  late FfiCoreProxy proxy;
  late int connections;
  late Map<String, dynamic> descriptor;
  late int Function() entered;
  late void Function(int) release;

  setUpAll(() async {
    library = await _loadFixture();
    entered = library.lookupFunction<Uint32 Function(), int Function()>(
      'ffi_receiver_entered',
    );
    release = library.lookupFunction<Void Function(Uint32), void Function(int)>(
      'ffi_receiver_release',
    );
  });
  setUp(() async {
    await ClientLogger.initialize();
    await ClientLogger.clear();
    connections = 0;
    transport = FfiCoreTransport();
    proxy = FfiCoreProxy(transport: transport);
    final connect = library
        .lookupFunction<Pointer<Utf8> Function(), Pointer<Utf8> Function()>(
          'ffi_receiver_connect',
        );
    final free = library
        .lookupFunction<
          Void Function(Pointer<Utf8>),
          void Function(Pointer<Utf8>)
        >('ffi_receiver_free_descriptor');
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(const MethodChannel('operit/runtime'), (
          call,
        ) async {
          expect(call.method, 'connectCoreFfi');
          connections++;
          final socket = Platform.environment['OPERIT_BENCH_GATEWAY_SOCKET'];
          final Pointer<Utf8> encoded;
          if (socket == null) {
            encoded = connect();
          } else {
            final gateway = library
                .lookupFunction<
                  Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>),
                  Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>)
                >('ffi_gateway_connect');
            final endpoint = socket.toNativeUtf8();
            final identity = Platform
                .environment['OPERIT_BENCH_GATEWAY_IDENTITY']!
                .toNativeUtf8();
            try {
              encoded = gateway(endpoint, identity);
            } finally {
              calloc.free(endpoint);
              calloc.free(identity);
            }
          }
          try {
            final text = encoded.toDartString();
            descriptor = jsonDecode(text) as Map<String, dynamic>;
            return text;
          } finally {
            free(encoded);
          }
        });
  });
  tearDown(() async {
    await transport.close();
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(const MethodChannel('operit/runtime'), null);
  });

  /// Identifies each operation independently from the transport correlation counter.
  CoreCallRequest call(String id, Object? args, [String method = 'echo']) =>
      CoreCallRequest(
        requestId: id,
        target: 'receiver-fixture',
        methodName: method,
        args: args,
      );

  /// Opens finite and slow streams through the real Rust stream owner.
  CoreWatchRequest watch(
    String id,
    String property,
    int count,
    int seed,
    int size,
  ) => CoreWatchRequest(
    requestId: id,
    target: 'receiver-fixture',
    propertyName: property,
    args: {'count': count, 'seed': seed, 'size': size},
  );

  for (final (method, count, firstBit) in [
    ('suspend', 12, 0),
    ('block', 1, 12),
  ]) {
    test('native mixed traffic progresses with $count $method calls held', () async {
      const deadline = Duration(seconds: 5);
      final held = <Future<Object?>>[];
      var mask = 0;

      /// Keeps another Watch pending while proving the cancel acknowledgement returns.
      Future<void> cancelWatch() async {
        final first = Completer<void>();
        final subscription = proxy
            .watchStream(watch('cancel', 'slow', 128, 0, 127))
            .listen((_) {
              if (!first.isCompleted) first.complete();
            }, onError: first.completeError);
        try {
          await first.future.timeout(deadline);
        } finally {
          await subscription.cancel().timeout(deadline);
        }
      }

      /// Checks one stream's sequence while bursts compete for the same outbox.
      Future<void> consumeWatch(int index) async {
        final size = index.isEven ? 0 : 64 * 1024;
        var received = 0;
        await for (final event in proxy.watchStream(
          watch('mixed-watch-$index', 'burst', 256, index * 256, size),
        )) {
          _checkValue(event.value, index * 256 + received, size);
          received++;
        }
        expect(received, 256);
      }

      /// Checks the ordered Push data and close acknowledgement during the same burst.
      Future<void> pushItems() async {
        final sink = await proxy.push(
          const CorePushRequest(
            requestId: 'mixed-push',
            target: 'receiver-fixture',
            methodName: 'ordered',
          ),
        );
        try {
          for (var index = 0; index < 64; index++) {
            await sink.add(index);
          }
        } finally {
          await sink.close();
        }
      }

      try {
        for (var index = 0; index < count; index++) {
          final gate = 1 << (firstBit + index);
          mask |= gate;
          held.add(proxy.call(call('held-$index', gate, method)));
        }
        await _waitForGates(mask, entered);
        final clock = Stopwatch()..start();
        await Future.wait([
          cancelWatch(),
          pushItems(),
          ...List.generate(12, consumeWatch),
          ...List.generate(256, (index) async {
            expect(await proxy.call(call('echo-$index', index)), index);
          }),
          ...List.generate(32, (index) async {
            final snapshot = await proxy.watchSnapshot(
              watch('snapshot-$index', 'snapshot', 0, index, 0),
            );
            expect((snapshot.value as Map)['seed'], index);
          }),
        ], eagerError: true).timeout(deadline);
        print(
          'mixed method=$method held=$count elapsedMs=${clock.elapsedMilliseconds}',
        );
      } finally {
        release(mask);
        final replies = await Future.wait(held).timeout(deadline);
        expect(
          replies,
          List.generate(count, (index) => 1 << (firstBit + index)),
        );
      }
      expect(connections, 1);
    });
  }

  test(
    'native receiver stall isolates connections and drains after release',
    () async {
      const deadline = Duration(seconds: 5);
      const callGate = 1 << 13;
      const receiverGate = 1 << 14;
      const rustGate = 1 << 15;
      final address = library
          .lookup<NativeFunction<Void Function(Uint32)>>('ffi_receiver_block')
          .address;
      final descriptor = (await const MethodChannel(
        'operit/runtime',
      ).invokeMethod<String>('connectCoreFfi'))!;
      final reports = ReceivePort();
      final commands = Completer<SendPort>();
      final reply = Completer<Object?>();
      reports.listen((message) {
        if (message is SendPort) {
          commands.complete(message);
        } else {
          reply.complete(message);
        }
      });
      final isolate = await Isolate.spawn(_runBlockedReceiver, (
        descriptor,
        address,
        callGate,
        receiverGate,
        0,
        reports.sendPort,
      ));
      Future<Object?>? blockedCall;
      try {
        final mailbox = await commands.future.timeout(deadline);
        await _waitForGates(callGate, entered);
        mailbox.send(null);
        await _waitForGates(receiverGate, entered);
        blockedCall = proxy.call(call('simultaneous-block', rustGate, 'block'));
        await _waitForGates(rustGate, entered);
        release(callGate);
        final clock = Stopwatch()..start();
        await Future.wait(
          List.generate(256, (index) async {
            expect(await proxy.call(call('independent-$index', index)), index);
          }),
        ).timeout(deadline);
        final independentMs = clock.elapsedMilliseconds;
        await expectLater(
          reply.future.timeout(const Duration(milliseconds: 250)),
          throwsA(isA<TimeoutException>()),
        );
        release(receiverGate);
        expect(await reply.future.timeout(deadline), callGate);
        print('receiver stall independentCalls=256 elapsedMs=$independentMs');
      } finally {
        release(callGate | receiverGate | rustGate);
        if (blockedCall != null) {
          expect(await blockedCall.timeout(deadline), rustGate);
        }
        if (!reply.isCompleted) isolate.kill();
        reports.close();
      }
      expect(connections, 2);
    },
  );

  test('outbox watch flood with live Dart and a parked native post', () async {
    const deadline = Duration(seconds: 15);
    final descriptor = (await const MethodChannel(
      'operit/runtime',
    ).invokeMethod<String>('connectCoreFfi'))!;
    final probe = _OutboxProbe(library, descriptor);
    final target = FfiCoreTransport.fromDescriptor(probe.descriptor);
    final receiver = FfiCoreProxy(transport: target);

    /// Validates every sequence while generating mixed small and large frames.
    Future<void> flood(int streams, int frames) async {
      await Future.wait(
        List.generate(streams, (index) async {
          final seed = index * frames;
          var next = seed;
          await for (final event in receiver.watchStream(
            watch(
              'flood-$index',
              'burst',
              frames,
              seed,
              index.isEven ? 0 : 8192,
            ),
          )) {
            expect((event.value as List)[0], next++);
          }
          expect(next - seed, frames);
        }),
      ).timeout(deadline);
    }

    try {
      for (final streams in [4, 16, 48]) {
        var peak = 0;
        var fullSamples = 0;
        final timer = Timer.periodic(const Duration(milliseconds: 1), (_) {
          final depth = probe.depth();
          if (depth > peak) peak = depth;
          if (depth == 64) fullSamples++;
        });
        final clock = Stopwatch()..start();
        try {
          await Future.wait([
            flood(streams, 512),
            Future.wait(
              List.generate(256, (index) async {
                expect(
                  await receiver.call(call('flood-call-$index', index)),
                  index,
                );
              }),
            ),
          ]).timeout(deadline);
        } finally {
          timer.cancel();
        }
        expect(probe.depth(), 0);
        print(
          'outbox live streams=$streams events=${streams * 512} calls=256 peak=$peak fullSamples=$fullSamples elapsedMs=${clock.elapsedMilliseconds}',
        );
      }

      const postGate = 1 << 19;
      const callGate = 1 << 20;
      final posts = probe.posts();
      probe.arm(postGate);
      final watched = flood(32, 512);
      try {
        await _waitForGates(postGate, entered);
        final clock = Stopwatch()..start();
        while (probe.depth() < 64) {
          if (clock.elapsed > deadline)
            fail('Outbox depth was ${probe.depth()}');
          await Future<void>.delayed(const Duration(milliseconds: 1));
        }
        final fillMs = clock.elapsedMilliseconds;
        release(callGate);
        final ping = receiver.call(
          call('behind-full-outbox', callGate, 'suspend'),
        );
        await expectLater(
          ping.timeout(const Duration(seconds: 1)),
          throwsA(isA<TimeoutException>()),
        );
        expect(probe.depth(), 64);
        expect(probe.posts(), posts);
        final callEnteredWhileFull = entered() & callGate != 0;
        release(postGate);
        expect(await ping.timeout(deadline), callGate);
        print(
          'outbox parked nativePost peak=64 fillMs=$fillMs observedHoldMs=1000 callEnteredWhileFull=$callEnteredWhileFull',
        );
      } finally {
        probe.arm(0);
        release(postGate | callGate);
        await watched;
      }
      expect(probe.depth(), 0);
    } finally {
      await target.close();
    }
  });

  test('outbox while the Dart receive isolate is synchronously parked', () async {
    const deadline = Duration(seconds: 15);
    const callGate = 1 << 21;
    const receiverGate = 1 << 22;
    const watchGate = 1 << 23;
    final address = library
        .lookup<NativeFunction<Void Function(Uint32)>>('ffi_receiver_block')
        .address;
    final descriptor = (await const MethodChannel(
      'operit/runtime',
    ).invokeMethod<String>('connectCoreFfi'))!;
    final probe = _OutboxProbe(library, descriptor);
    final reports = ReceivePort();
    final commands = Completer<SendPort>();
    final reply = Completer<Object?>();
    final subscription = reports.listen((message) {
      if (message is SendPort) {
        commands.complete(message);
      } else {
        reply.complete(message);
      }
    });
    final isolate = await Isolate.spawn(_runBlockedReceiver, (
      probe.descriptor,
      address,
      callGate,
      receiverGate,
      watchGate,
      reports.sendPort,
    ));
    try {
      await _waitForGates(callGate | watchGate, entered);
      (await commands.future.timeout(deadline)).send(null);
      await _waitForGates(receiverGate, entered);
      final before = probe.posts();
      release(callGate | watchGate);
      var peak = 0;
      final clock = Stopwatch()..start();
      while (clock.elapsedMilliseconds < 1000 || probe.posts() <= before) {
        if (clock.elapsed > deadline)
          fail('No native posts accepted while Dart was held');
        final depth = probe.depth();
        if (depth > peak) peak = depth;
        await Future<void>.delayed(const Duration(milliseconds: 1));
      }
      expect(reply.isCompleted, isFalse);
      final depthAfterHold = probe.depth();
      final accepted = probe.posts() - before;
      release(receiverGate);
      final (callReply, events) =
          (await reply.future.timeout(deadline)) as (Object?, List<int>);
      expect(callReply, callGate);
      expect(events, List.generate(8192, (index) => index));
      print(
        'outbox Dart parked events=8192 peak=$peak depthAfterHold=$depthAfterHold vmAcceptedPosts=$accepted',
      );
    } finally {
      release(callGate | receiverGate | watchGate);
      if (!reply.isCompleted) isolate.kill();
      await subscription.cancel();
      reports.close();
    }
  });

  test(
    'native cooperative worker exhaustion stops delivery until a worker is released',
    () async {
      const deadline = Duration(seconds: 5);
      const gates = 7 << 16;
      const capacity = 1024;
      const overflow = 128;
      final blockWorkers = library
          .lookupFunction<Bool Function(Uint32), bool Function(int)>(
            'ffi_receiver_block_workers',
          );
      expect(await proxy.call(call('warm', 0)).timeout(deadline), 0);
      try {
        expect(blockWorkers(gates), isTrue);
        await _waitForGates(gates, entered);
        final rejected = Completer<void>();
        var rejectionCount = 0;
        final queued = List.generate(capacity + overflow, (index) async {
          try {
            return await proxy.call(call('exhausted-$index', index));
          } on CoreLinkError catch (error) {
            if (++rejectionCount == overflow) rejected.complete();
            return error.code;
          }
        });
        await rejected.future.timeout(deadline);
        await expectLater(
          queued.first.timeout(const Duration(milliseconds: 250)),
          throwsA(isA<TimeoutException>()),
        );
        release(1 << 16);
        final replies = await Future.wait(queued).timeout(deadline);
        expect(
          replies.take(capacity),
          List.generate(capacity, (index) => index),
        );
        expect(replies.skip(capacity), everyElement('FFI_SCHEDULE'));
        print(
          'worker exhaustion recovered=$capacity rejectedBeforeRelease=$rejectionCount',
        );
      } finally {
        release(gates);
      }
      expect(connections, 1);
    },
  );

  test(
    'gateway App latency benchmark: 100 real Core calls per batch',
    () async {
      final reports = <Map<String, Object?>>[];
      for (final method in ['permission', 'history']) {
        Future<Object?> invoke(int index) async {
          if (method == 'history') {
            final event = await proxy.watchSnapshot(
              CoreWatchRequest(
                requestId: 'history-$index',
                target: 'core/chatRuntimeHolderMain',
                propertyName: 'chatHistoriesFlow',
                args: <String, Object?>{},
              ),
            );
            return event.value;
          }
          return proxy.call(
            CoreCallRequest(
              requestId: 'permission-$index',
              target: 'core/permissions.toolPermissionSystem',
              methodName: 'getAiPermissionMode',
              args: <String, Object?>{},
            ),
          );
        }

        final expected = await invoke(-1);
        for (var index = 0; index < 100; index++) {
          expect(await invoke(index), expected);
        }
        final samples = <int>[];
        final batches = <int>[];
        for (var batch = 0; batch < 10; batch++) {
          final total = Stopwatch()..start();
          for (var index = 0; index < 100; index++) {
            final timer = Stopwatch()..start();
            final value = await invoke(batch * 100 + index);
            timer.stop();
            samples.add(timer.elapsedMicroseconds);
            expect(value, expected);
          }
          batches.add(total.elapsedMicroseconds);
        }
        // Warm one complete concurrent batch before measuring steady-state batches.
        final warmBurst = await Future.wait(
          List.generate(100, (index) => invoke(index)),
        );
        for (final value in warmBurst) {
          expect(value, expected);
        }
        final burstSamples = <int>[];
        for (var batch = 0; batch < 10; batch++) {
          final burst = Stopwatch()..start();
          final values = await Future.wait(
            List.generate(100, (index) => invoke(batch * 100 + index)),
          );
          burst.stop();
          burstSamples.add(burst.elapsedMicroseconds);
          for (final value in values) {
            expect(value, expected);
          }
        }
        samples.sort();
        final sortedBursts = [...burstSamples]..sort();
        reports.add({
          'method': method,
          'samples': samples.length,
          'p50Us': samples[500],
          'p95Us': samples[950],
          'p99Us': samples[990],
          'maxUs': samples.last,
          'within1ms': samples.where((sample) => sample <= 1000).length,
          'batch100TotalUs': batches,
          'burst100TotalUs': sortedBursts[5],
          'burst100SamplesUs': burstSamples,
          'burst100MinUs': sortedBursts.first,
          'burst100MaxUs': sortedBursts.last,
        });
      }
      expect(connections, 1);
      final encoded = const JsonEncoder.withIndent('  ').convert({
        'transport':
            'Real gateway Core -> Unix socket -> production FFI -> Dart App proxy',
        'mode': 'Flutter test VM; gateway and native fixture release',
        'results': reports,
      });
      final output = Platform.environment['OPERIT_FFI_BENCH_OUTPUT'];
      if (output != null) await File(output).writeAsString(encoded);
      print('OPERIT_GATEWAY_APP_BENCH $encoded');
    },
    skip: Platform.environment['OPERIT_BENCH_GATEWAY_SOCKET'] == null,
    timeout: const Timeout(Duration(minutes: 3)),
  );

  test(
    'native latency benchmark: 100 transfers per batch',
    () async {
      const payloadBytes = [0, 1024, 65536];
      final reports = <Map<String, Object?>>[];
      for (final size in payloadBytes) {
        final payload = Uint8List.fromList(
          List.generate(size, (index) => index % 251),
        );
        // Warm the actual native scheduler, VM receive port, and production codec.
        for (var index = 0; index < 100; index++) {
          expect(await proxy.call(call('warm-$index', payload)), payload);
        }
        final sequential = <int>[];
        final batches = <int>[];
        for (var batch = 0; batch < 10; batch++) {
          final results = <Object?>[];
          final total = Stopwatch()..start();
          for (var index = 0; index < 100; index++) {
            final timer = Stopwatch()..start();
            final result = await proxy.call(call('seq-$batch-$index', payload));
            timer.stop();
            sequential.add(timer.elapsedMicroseconds);
            results.add(result);
          }
          total.stop();
          batches.add(total.elapsedMicroseconds);
          // Full byte verification runs after the measured batch, never in another request's latency.
          for (final result in results) {
            expect(result, payload);
          }
        }
        final concurrent = <int>[];
        final burst = Stopwatch()..start();
        final burstResults = await Future.wait(
          List.generate(100, (index) async {
            final timer = Stopwatch()..start();
            final result = await proxy.call(call('burst-$index', payload));
            timer.stop();
            concurrent.add(timer.elapsedMicroseconds);
            return result;
          }),
        );
        burst.stop();
        for (final result in burstResults) {
          expect(result, payload);
        }
        sequential.sort();
        concurrent.sort();
        final streamTimer = Stopwatch()..start();
        final events = await proxy
            .watchStream(watch('latency-stream-$size', 'finite', 100, 0, size))
            .toList();
        streamTimer.stop();
        expect(events.length, 100);
        for (var index = 0; index < events.length; index++) {
          _checkValue(events[index].value, index, size);
        }
        reports.add({
          'stream100TotalUs': streamTimer.elapsedMicroseconds,
          'payloadBytes': size,
          'sequentialSamples': sequential.length,
          'p50Us': sequential[sequential.length ~/ 2],
          'p95Us': sequential[(sequential.length * 0.95).floor()],
          'p99Us': sequential[(sequential.length * 0.99).floor()],
          'maxUs': sequential.last,
          'within1ms': sequential.where((sample) => sample <= 1000).length,
          'batch100TotalUs': batches,
          'burst100TotalUs': burst.elapsedMicroseconds,
          'burst100P50Us': concurrent[50],
          'burst100P99Us': concurrent[99],
        });
      }
      expect(connections, 1);
      final output = Platform.environment['OPERIT_FFI_BENCH_OUTPUT'];
      final encoded = const JsonEncoder.withIndent('  ').convert({
        'transport':
            'Rust production FFI + Host scheduler + Dart production proxy',
        'core':
            'deterministic binary echo fixture; excludes business work and gateway hop',
        'mode': 'Flutter test VM; native fixture release',
        'results': reports,
      });
      if (output != null) await File(output).writeAsString(encoded);
      // Keep performance evidence visible without turning scheduler noise into flaky assertions.
      print('OPERIT_FFI_BENCH $encoded');
    },
    timeout: const Timeout(Duration(minutes: 3)),
  );

  test(
    'native concurrent replies and shared binary slices survive allocation pressure',
    () async {
      for (var round = 0; round < rounds; round++) {
        final source = await transport.shareBytes(
          Uint8List.fromList(List.generate(8192, (index) => index % 251)),
        );
        final slice = sliceCoreLinkBytes(source, 7, 2055);
        final snapshot = await proxy.watchSnapshot(
          CoreWatchRequest(
            requestId: 'snapshot-$round',
            target: 'receiver-fixture',
            propertyName: 'items',
            args: [round, source, slice],
          ),
        );
        expect(snapshot.value, [round, source, slice]);
        expect(
          coreLinkSharedSpan((snapshot.value as List)[1] as Uint8List),
          isNotNull,
        );
        await Future.wait([
          _memoryPressure(),
          ...List.generate(128, (index) async {
            final result =
                await proxy.call(
                      call('$round-$index', [
                        index,
                        source,
                        slice,
                        Uint8List(0),
                      ]),
                    )
                    as List;
            expect(result[0], index);
            expect(result[1], source);
            expect(result[2], slice);
            expect(result[3], isEmpty);
          }),
        ]);
      }
      expect(
        connections,
        1,
        reason: 'A hidden reconnect must fail this reproduction attempt',
      );
      expect(
        await ClientLogger.readText(),
        isNot(contains('Core FFI connection failed')),
      );
    },
    timeout: const Timeout(Duration(minutes: 3)),
  );

  test(
    'native stream batches interleave with replies, cancellation and request failures',
    () async {
      for (var round = 0; round < rounds; round++) {
        await Future.wait([
          _memoryPressure(),
          ...List.generate(16, (index) async {
            final seed = round * 2048 + index * 64;
            var received = 0;
            await for (final event in proxy.watchStream(
              watch(
                'finite-$round-$index',
                'finite',
                64,
                seed,
                index.isEven ? 0 : 257,
              ),
            )) {
              _checkValue(event.value, seed + received, index.isEven ? 0 : 257);
              received++;
            }
            expect(received, 64);
          }),
          ...List.generate(32, (index) async {
            final subscription = proxy
                .watchStream(
                  watch('cancel-$round-$index', 'slow', 64, index, 127),
                )
                .listen((_) {});
            await Future<void>.delayed(Duration.zero);
            await subscription.cancel();
          }),
          ...List.generate(32, (index) async {
            await expectLater(
              proxy.call(call('error-$round-$index', null, 'error')),
              throwsA(isA<CoreLinkError>()),
            );
            expect(await proxy.call(call('alive-$round-$index', index)), index);
          }),
        ]);
      }
      expect(connections, 1, reason: 'No source failure may close the session');
      expect(
        await ClientLogger.readText(),
        isNot(contains('Core FFI connection failed')),
      );
    },
    timeout: const Timeout(Duration(minutes: 3)),
  );

  test(
    'native failed watch reports its opening error before completion',
    () async {
      final reported = await Future.wait(
        List.generate(512, (index) async {
          try {
            await proxy
                .watchStream(watch('failed-$index', 'error', 0, 0, 0))
                .toList();
            return false;
          } on CoreLinkError {
            return true;
          }
        }),
      );
      expect(connections, 1);
      expect(
        await ClientLogger.readText(),
        isNot(contains('Core FFI connection failed')),
      );
      expect(
        reported.where((value) => value).length,
        512,
        reason: 'A stream completion must not suppress an opening failure',
      );
    },
  );

  test(
    'native opening panic preserves its cause and keeps other calls alive',
    () async {
      final errors = await Future.wait(
        List.generate(16, (index) async {
          try {
            await proxy
                .watchStream(watch('panic-$index', 'panic', 0, 0, 0))
                .toList();
            fail('The opening panic must reach its listener');
          } on CoreLinkError catch (error) {
            return error;
          }
        }),
      );
      for (final error in errors) {
        expect(error.code, 'FATAL_CORE_PANIC');
        expect(error.message, 'Watch opening panicked');
      }
      expect(await proxy.call(call('after-panic', 'alive')), 'alive');
      expect(
        connections,
        1,
        reason: 'A source panic must not close the connection',
      );
    },
  );

  test(
    'native failure record survives connection closure and logger reopening',
    () async {
      expect(await proxy.call(call('setup', 'alive')), 'alive');
      final configure = library
          .lookupFunction<
            Void Function(Pointer<Utf8>),
            void Function(Pointer<Utf8>)
          >('ffi_receiver_configure_logs');
      final root = await Directory('build/native_tests').createTemp('ffi-log-');
      final path = root.absolute.path.toNativeUtf8();
      final report =
          Pointer<
                NativeFunction<Void Function(Pointer<Uint8>, UintPtr)>
              >.fromAddress(int.parse(descriptor['reportFailure'] as String))
              .asFunction<void Function(Pointer<Uint8>, int)>();
      const message = 'receiver persistence test: 原始错误\nstackTrace=original';
      final bytes = utf8.encode(message);
      final buffer = calloc<Uint8>(bytes.length);
      try {
        configure(path);
        await transport.close();
        buffer.asTypedList(bytes.length).setAll(0, bytes);
        report(buffer, bytes.length);
        expect(
          connections,
          1,
          reason: 'Logging must not reconnect the closed session',
        );
        final log = File('${root.path}/ffi.log');
        final persisted = await log.readAsString();
        expect(persisted, contains('E/CoreFfiTransport'));
        expect(persisted, contains('pid='));
        expect(persisted, contains('原始错误'));
        expect(persisted, contains('stackTrace=original'));
        configure(path);
        expect(await log.readAsString(), persisted);
      } finally {
        calloc.free(buffer);
        calloc.free(path);
      }
    },
  );
}
