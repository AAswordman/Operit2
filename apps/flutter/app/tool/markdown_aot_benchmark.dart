/// Measures production Rust parsing and generated model reads under Dart AOT.
library;

import 'dart:ffi';
import 'dart:typed_data';

import 'package:ffi/ffi.dart';

import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';

/// Runs identical mixed Markdown through the production parser and binary codec.
void main(List<String> arguments) {
  final library = DynamicLibrary.open(arguments.first);
  final snapshot = library
      .lookupFunction<
        Pointer<Uint8> Function(Pointer<Utf8>, UintPtr, Pointer<UintPtr>),
        Pointer<Uint8> Function(Pointer<Utf8>, int, Pointer<UintPtr>)
      >('markdown_bench_snapshot');
  final free = library
      .lookupFunction<
        Void Function(Pointer<Uint8>, UintPtr),
        void Function(Pointer<Uint8>, int)
      >('markdown_bench_free_snapshot');
  const pattern =
      '# 标题\n\n正文 **bold** and [link](https://example.com)\n\n'
      '- 第一行\n- 第二行\n\n```rust\nlet x = 1;\n```\n\n';
  for (final count in [20, 200, 1000]) {
    final content = List.filled(count, pattern).join();
    final source = content.toNativeUtf8();
    final length = calloc<UintPtr>();
    try {
      for (var iteration = 0; iteration < 3; iteration++) {
        final clock = Stopwatch()..start();
        final pointer = snapshot(source, source.length, length);
        try {
          final parsed = clock.elapsedMicroseconds;
          final bytes = Uint8List.fromList(pointer.asTypedList(length.value));
          final transferred = clock.elapsedMicroseconds;
          final events = decodeCoreLink<List<MarkdownStreamEvent>>(
            bytes,
            decode: (reader) =>
                readCoreLinkList(reader, MarkdownStreamEvent.fromMessagePack),
          );
          var checksum = 0;
          for (final event in events) {
            checksum +=
                event.chatId.length +
                event.eventType.length +
                (event.id?.length ?? 0) +
                (event.value?.length ?? 0) +
                (event.blockId ?? 0) +
                (event.inlineId ?? 0) +
                (event.parentBlockId ?? 0) +
                (event.nodeType?.length ?? 0) +
                (event.headerLevel ?? 0) +
                (event.xml?.children.length ?? 0);
          }
          // ignore: avoid_print
          print(
            'MARKDOWN_AOT chars=${content.length} iteration=$iteration '
            'events=${events.length} bytes=${bytes.length} '
            'rustMs=${parsed / 1000} transferMs=${(transferred - parsed) / 1000} '
            'readMs=${(clock.elapsedMicroseconds - transferred) / 1000} '
            'totalMs=${clock.elapsedMicroseconds / 1000} checksum=$checksum',
          );
        } finally {
          free(pointer, length.value);
        }
      }
    } finally {
      calloc.free(source);
      calloc.free(length);
    }
  }
}
