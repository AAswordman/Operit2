import 'dart:ffi';
import 'dart:io';

import 'package:ffi/ffi.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/BackgroundCoreProxy.dart';
import 'package:operit2/core/bridge/FfiCoreProxy.dart';
import 'package:operit2/core/bridge/FfiCoreTransport.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';

/// Compares cold history calls across the production direct and worker bridges.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  final libraryPath = Platform.environment['OPERIT_MARKDOWN_BENCH_LIBRARY'];
  test(
    'Markdown snapshot worker transport benchmark',
    () async {
      final library = DynamicLibrary.open(libraryPath!);
      final connect = library
          .lookupFunction<Pointer<Utf8> Function(), Pointer<Utf8> Function()>(
            'markdown_bench_connect',
          );
      final free = library
          .lookupFunction<
            Void Function(Pointer<Utf8>),
            void Function(Pointer<Utf8>)
          >('markdown_bench_free_descriptor');
      TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
          .setMockMethodCallHandler(const MethodChannel('operit/runtime'), (
            call,
          ) async {
            expect(call.method, 'connectCoreFfi');
            final descriptor = connect();
            try {
              return descriptor.toDartString();
            } finally {
              free(descriptor);
            }
          });
      final directTransport = FfiCoreTransport();
      final direct = FfiCoreProxy(transport: directTransport);
      const worker = BackgroundCoreProxy();
      addTearDown(() async {
        await worker.close();
        await directTransport.close();
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
            .setMockMethodCallHandler(
              const MethodChannel('operit/runtime'),
              null,
            );
      });
      const pattern =
          '# 标题\n\n正文 **bold** and [link](https://example.com)\n\n'
          '- 第一行\n- 第二行\n\n```rust\nlet x = 1;\n```\n\n';
      var sequence = 0;
      for (final count in [20, 200, 1000]) {
        final content = List.filled(count, pattern).join();
        for (final (name, proxy) in [('direct', direct), ('worker', worker)]) {
          final request = CoreCallRequest(
            requestId: 'markdown-${sequence++}',
            target: 'markdown-benchmark',
            methodName: 'splitMarkdownContent',
            args: {'content': content},
          );
          final clock = Stopwatch()..start();
          final response = await proxy.callBytes(request);
          final waitMicros = clock.elapsedMicroseconds;
          final events = decodeNativeCoreResult<List<CoreLinkStructView>>(
            response,
            decode: (reader) => readCoreLinkList<CoreLinkStructView>(
              reader,
              readCoreLinkStruct,
            ),
          );
          var payloadCharacters = 0;
          for (final event in events) {
            payloadCharacters +=
                event.read('type', (reader) => reader.readString()).length +
                (event
                        .read<String?>(
                          'value',
                          (reader) => reader.readNullable(reader.readString),
                          missing: () => null,
                        )
                        ?.length ??
                    0);
          }
          expect(events, isNotEmpty);
          expect(payloadCharacters, greaterThan(content.length));
          // ignore: avoid_print
          print(
            'MARKDOWN_WORKER name=$name chars=${content.length} events=${events.length} '
            'waitMs=${waitMicros / 1000} totalMs=${clock.elapsedMicroseconds / 1000}',
          );
          final metrics = decodeNativeCoreResult(
            await proxy.callBytes(
              CoreCallRequest(
                requestId: 'metrics-${sequence++}',
                target: 'markdown-benchmark',
                methodName: 'metrics',
                args: const {},
              ),
            ),
          );
          // ignore: avoid_print
          print('MARKDOWN_NATIVE name=$name metrics=$metrics');
        }
      }
    },
    skip: libraryPath == null
        ? 'Set OPERIT_MARKDOWN_BENCH_LIBRARY to a release fixture'
        : false,
  );
}
