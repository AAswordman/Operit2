// Runs the production App transport in a minimal Flutter AOT host, without UI rendering.
import 'dart:convert';
import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/FfiCoreProxy.dart';
import 'package:operit2/core/bridge/FfiCoreTransport.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';

/// Validates complete responses outside the measured burst interval in every build mode.
void check(Object? value, String expected) {
  if (jsonEncode(value) != expected) throw StateError('Gateway response changed');
}

/// Measures real Core replies through the production Rust bridge and AOT Dart proxy.
Future<void> main() async {
  try {
    TestWidgetsFlutterBinding.ensureInitialized();
    await ClientLogger.initialize();
    final library = DynamicLibrary.open(Platform.environment['OPERIT_BENCH_FIXTURE']!);
    final gateway = library.lookupFunction<
      Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>),
      Pointer<Utf8> Function(Pointer<Utf8>, Pointer<Utf8>)>('ffi_gateway_connect');
    final free = library.lookupFunction<Void Function(Pointer<Utf8>),
      void Function(Pointer<Utf8>)>('ffi_receiver_free_descriptor');
    var connections = 0;
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
      .setMockMethodCallHandler(const MethodChannel('operit/runtime'), (call) async {
        if (call.method != 'connectCoreFfi') throw StateError('Unexpected bootstrap call');
        connections++;
        final socket = Platform.environment['OPERIT_BENCH_GATEWAY_SOCKET']!.toNativeUtf8();
        final identity = Platform.environment['OPERIT_BENCH_GATEWAY_IDENTITY']!.toNativeUtf8();
        final Pointer<Utf8> descriptor;
        try { descriptor = gateway(socket, identity); }
        finally { calloc.free(socket); calloc.free(identity); }
        try { return descriptor.toDartString(); }
        finally { free(descriptor); }
      });
    final transport = FfiCoreTransport();
    final proxy = FfiCoreProxy(transport: transport);
    final reports = <Map<String, Object?>>[];
    for (final method in ['permission', 'history']) {
      Future<Object?> invoke(int index) async {
        if (method == 'history') {
          final event = await proxy.watchSnapshot(CoreWatchRequest(
            requestId: 'history-$index', target: 'core/chatRuntimeHolderMain',
            propertyName: 'chatHistoriesFlow', args: <String, Object?>{}));
          return event.value;
        }
        return proxy.call(CoreCallRequest(requestId: 'permission-$index',
          target: 'core/permissions.toolPermissionSystem', methodName: 'getAiPermissionMode',
          args: <String, Object?>{}));
      }
      final expected = jsonEncode(await invoke(-1));
      for (var index = 0; index < 100; index++) { check(await invoke(index), expected); }
      final samples = <int>[];
      final sequentialBatches = <int>[];
      for (var batch = 0; batch < 10; batch++) {
        final values = <Object?>[];
        final total = Stopwatch()..start();
        for (var index = 0; index < 100; index++) {
          final clock = Stopwatch()..start();
          values.add(await invoke(batch * 100 + index));
          clock.stop(); samples.add(clock.elapsedMicroseconds);
        }
        total.stop(); sequentialBatches.add(total.elapsedMicroseconds);
        for (final value in values) { check(value, expected); }
      }
      final warmBurst = await Future.wait(List.generate(100, (index) => invoke(index)));
      for (final value in warmBurst) { check(value, expected); }
      final bursts = <int>[];
      for (var batch = 0; batch < 10; batch++) {
        final clock = Stopwatch()..start();
        final values = await Future.wait(List.generate(100, (index) => invoke(batch * 100 + index)));
        clock.stop(); bursts.add(clock.elapsedMicroseconds);
        for (final value in values) { check(value, expected); }
      }
      samples.sort();
      final ordered = [...bursts]..sort();
      reports.add({'method': method, 'samples': samples.length,
        'p50Us': samples[500], 'p95Us': samples[950], 'p99Us': samples[990],
        'maxUs': samples.last, 'within1ms': samples.where((sample) => sample <= 1000).length,
        'batch100TotalUs': sequentialBatches, 'burst100TotalUs': ordered[5],
        'burst100SamplesUs': bursts, 'burst100MinUs': ordered.first, 'burst100MaxUs': ordered.last});
    }
    if (connections != 1) throw StateError('Unexpected FFI reconnection');
    await transport.close();
    final result = const JsonEncoder.withIndent('  ').convert({
      'transport': 'Real gateway Core -> standard Link -> production FFI -> production App Dart proxy',
      'mode': 'Flutter Linux AOT release host; no widgets; native fixture release', 'results': reports});
    await File(Platform.environment['OPERIT_FFI_BENCH_OUTPUT']!).writeAsString(result);
    print('OPERIT_GATEWAY_APP_BENCH $result');
    exit(0);
  } catch (error, stack) {
    stderr.writeln('$error\n$stack');
    exit(1);
  }
}
