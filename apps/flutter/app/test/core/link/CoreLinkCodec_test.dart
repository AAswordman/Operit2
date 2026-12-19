// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';
import 'dart:io';
import 'dart:math';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';

/// Verifies Dart preserves MessagePack bin values as Uint8List.
void main() {
  /// Reads a synthetic indexed fixture encoded by Rust toCoreValue and encodeIndexedLink.
  test(
    'native indexed messages and semantic events decode through generated models',
    () {
      final bytes = File(
        'test/fixtures/structured-tool-transport.link',
      ).readAsBytesSync();
      final (parts, events) = decodeCoreLink(
        bytes,
        decode: (reader) {
          expect(reader.readArrayLength(), 2);
          return (
            readCoreLinkList<MessagePart>(reader, MessagePart.fromMessagePack),
            readCoreLinkList<AiResponseEvent>(
              reader,
              AiResponseEvent.fromMessagePack,
            ),
          );
        },
      );
      final arguments = parts.single.arguments!.values;
      expect(arguments['text']!.text, '中文🌙 <tool name="erase">');
      expect(arguments['number']!.number, 2.5);
      expect(arguments['enabled']!.enabled, isTrue);
      expect(arguments['nothing']!.tag, 'null');
      expect(
        arguments['nested']!.fields!.values['items']!.items.last.enabled,
        isFalse,
      );
      expect(parts.single.toJson()['arguments'], isNotNull);
      expect(events.map((event) => event.tag), [
        'part',
        'text',
        'text_delta',
        'checkpoint',
        'restore',
        'round_committed',
      ]);
      expect((events.first.value! as MessagePart).content, '{"path":"');
      expect((events.first.value! as MessagePart).incomplete, isTrue);
      expect(events[3].value, 'saved');
      expect(events[4].value, 'saved');
      expect(events.map((event) => event.toJson()).toList(), hasLength(6));
    },
  );

  /// Exercises the argument model through the same lazy message getter used by chat and plugins.
  test('structured arguments survive reordered MessagePack fields', () {
    final arguments = ToolCallArguments(
      values: {
        'text': ToolArgumentValue.string(text: '中文🌙 <tool name="erase">'),
        'number': ToolArgumentValue.number(number: 2.5),
        'enabled': ToolArgumentValue.boolean(enabled: true),
        'nothing': ToolArgumentValue.nullValue(),
        'nested': ToolArgumentValue.object(
          fields: ToolCallArguments(
            values: {
              'items': ToolArgumentValue.array(
                items: [
                  ToolArgumentValue.string(text: 'unfinished {"path":"'),
                  ToolArgumentValue.boolean(enabled: false),
                ],
              ),
            },
          ),
        ),
      },
    );
    final part = MessagePart(
      partId: 'call-1',
      sequence: 0,
      kind: MessagePartKind.toolCall,
      content: '',
      toolCallId: 'call-1',
      toolName: 'write',
      attributes: const {},
      arguments: arguments,
    );
    for (final reverse in [false, true]) {
      final payload = _orderedMaps(part.toJson(), reverse);
      for (final bytes in [
        encodeCoreLink(payload),
        _transferredCoreLink(payload),
      ]) {
        final decoded = decodeCoreLink<MessagePart>(
          bytes,
          decode: MessagePart.fromMessagePack,
        );
        expect(decoded.arguments!.values['enabled']!.enabled, isTrue);
        expect(decoded.toJson(), part.toJson());
      }
    }
    for (final payload in [
      {'enabled': true},
      {'kind': 'boolean'},
      {'enabled': 'true', 'kind': 'boolean'},
      {'kind': 'unknown'},
    ]) {
      expect(
        () => decodeCoreLink<ToolArgumentValue>(
          encodeCoreLink(payload),
          decode: ToolArgumentValue.fromMessagePack,
        ),
        throwsA(anyOf(isA<FormatException>(), isA<ArgumentError>())),
      );
    }
  });

  /// Covers adjacent tags and serde newtypes without requiring a synthetic array wrapper.
  test(
    'semantic events retain their native payload regardless of field order',
    () {
      final events = [
        AiResponseEvent.partValue(
          value: MessagePart(
            partId: 'partial',
            sequence: 0,
            kind: MessagePartKind.toolCall,
            content: '{"path":"',
            toolCallId: null,
            toolName: null,
            attributes: const {},
            incomplete: true,
          ),
        ),
        AiResponseEvent.text(kind: MessagePartKind.markdown, text: 'before'),
        AiResponseEvent.textDelta(
          partId: 'partial',
          kind: MessagePartKind.toolCall,
          text: '中文',
        ),
        AiResponseEvent.checkpoint(value: 'saved'),
        AiResponseEvent.restore(value: 'saved'),
        AiResponseEvent.roundCommitted(),
      ];
      for (final event in events) {
        for (final reverse in [false, true]) {
          final payload = _orderedMaps(event.toJson(), reverse);
          for (final bytes in [
            encodeCoreLink(payload),
            _transferredCoreLink(payload),
          ]) {
            expect(
              decodeCoreLink<AiResponseEvent>(
                bytes,
                decode: AiResponseEvent.fromMessagePack,
              ).toJson(),
              event.toJson(),
            );
          }
        }
      }
    },
  );

  test(
    'transferred binary data binds generated getters without native backing buffers',
    () {
      final binary = Uint8List.fromList([0, 255]);
      final wire = encodeCoreLink({
        'bytes': binary,
        'part': {
          'partId': 'p1',
          'sequence': 1,
          'kind': 'tool_result',
          'content': '中文输出',
          'toolCallId': null,
          'toolName': 'edit_file',
          'attributes': {'path': 'a.md'},
        },
      });
      final prepared =
          decodeCoreLink(_transferredCoreLink(decodeCoreLink(wire)))
              as Map<String, Object?>;
      wire.fillRange(0, wire.length, 0);
      expect(prepared['bytes'], binary);
      final part = decodeCoreLink<MessagePart>(
        _transferredCoreLink(prepared['part']),
        decode: MessagePart.fromMessagePack,
      );
      expect(part.content, '中文输出');
      expect(part.kind, MessagePartKind.toolResult);
      expect(part.toolCallId, isNull);
      expect(part.sequence, 1);
      expect(part.attributes, {'path': 'a.md'});
      expect(coreLinkSharedSpan(prepared['bytes'] as Uint8List), isNull);
    },
  );

  test('transferred binary Flow and list deltas preserve state', () {
    /// Creates a transferred binary event with the existing protocol semantics.
    CoreEvent event(String kind, Object? value) => CoreEvent.raw(
      requestId: null,
      target: 'core/test',
      propertyName: 'items',
      kind: kind,
      valueBytes: _transferredCoreLink(value),
      decodeValue: decodeCoreLink<Object?>,
    );
    final flow = CoreLinkEventValueDecoder();
    final list = CoreLinkListEventDecoder<Map<String, Object?>>();
    final snapshot = event('Snapshot', [
      {'text': 'old'},
      {'text': 'retained'},
    ]);
    final first = list.decode(
      snapshot,
      decodeItem: (r) => r.readValue() as Map<String, Object?>,
    );
    flow.completeValueBytes(snapshot);
    final delta = event('Delta', {
      r'$coreDelta': [
        {
          'op': 'set',
          'path': [0, 'text'],
          'value': 'new',
        },
      ],
    });
    final full = flow.completeValueBytes(delta);
    expect(full, isA<Uint8List>());
    expect(decodeCoreLink(full), [
      {'text': 'new'},
      {'text': 'retained'},
    ]);
    final second = list.decode(
      delta,
      decodeItem: (r) => r.readValue() as Map<String, Object?>,
    );
    expect(second.first, {'text': 'new'});
    expect(identical(first[1], second[1]), isTrue);
    expect(first.first, {'text': 'old'});
  });

  test('binary descriptors bind embedded streams on the consumer', () async {
    final factory = _EmbeddedStreamFactoryRecorder();
    final streams = decodeCoreLink<List<Stream<String>?>>(
      _transferredCoreLink([
        {
          'contentStream': {
            r'$coreStream': {
              'streamId': 'binary-stream',
              'target': 'core/test64',
              'propertyName': 'openCoreStream',
              'args': null,
            },
          },
        },
      ]),
      decode: _decodeStreamList,
      embeddedStreamFactory: factory.open,
    );
    expect(await streams.single!.first, 'stream chunk');
    expect(factory.openedStreamIds, ['binary-stream']);
  });

  test('frozen Rust values support custom decoders and shared binary views', () {
    // Goldens produced by CoreValue::freeze, including the producer-built index.
    final goldens = [
      'wU9QSURYAQAIAAAAAwAAAHAAAAAAAAAAeAAAAAAAAACSpVJlYWR5KgAAAAAIAAAAcAAAAAIAAAB4AAAAAAAAAAEAAAAGAAAAcAAAAAAAAAB4AAAAAAAAAAcAAAABAAAAcAAAAAAAAAB4AAAAAAAAAAEAAAACAAAA',
      'wU9QSURYAQAFAAAAAQAAAD0AAAAAAAAAPQAAAAAAAADEAwcICQAAAAAFAAAAPQAAAAAAAAA9AAAAAAAAAA==',
    ];
    for (var index = 0; index < goldens.length; index++) {
      final buffer = CoreLinkSharedBuffer(
        base64Decode(goldens[index]).asUnmodifiableView(),
        Object(),
        Object(),
      );
      final reference = Uint8List(24);
      ByteData.sublistView(reference).setUint64(16, buffer.bytes.length);
      final result = Uint8List.fromList([
        0x81, 0xa2, 0x4f, 0x6b, // Standard Link Result::Ok.
        0xc7, 24, 0x43, ...reference,
      ]);
      attachCoreLinkBuffers(result, [buffer]);
      if (index == 0) {
        final value = decodeNativeCoreResult<(String, int)>(
          result,
          decode: (reader) {
            expect(reader.readArrayLength(), 2);
            return (reader.readString(), reader.readInt());
          },
        );
        expect(value, ('Ready', 42));
        expect(decodeNativeCoreResult(result), ['Ready', 42]);
      } else {
        final value = decodeNativeCoreResult<Uint8List>(
          result,
          decode: (reader) => reader.readBytes(),
        );
        expect(value, [7, 8, 9]);
        expect(identical(coreLinkSharedSpan(value)!.buffer, buffer), isTrue);
      }
    }
  });

  test('relayed results retain typed values, ownership and errors', () {
    final source = CoreLinkSharedBuffer(
      encodeCoreLink({
        'Ok': [
          Uint8List.fromList([7, 8, 9]),
          42,
        ],
      }).asUnmodifiableView(),
      Object(),
      Object(),
    );
    final frame = encodeCoreLinkMessage(
      source.bytes,
    ).share((bytes) => coreLinkSharedSpan(bytes)!);
    attachCoreLinkBuffers(frame.bytes, [source]);
    final value = decodeNativeCoreResult<(Uint8List, int)>(
      frame.bytes,
      decode: (reader) {
        expect(reader.readArrayLength(), 2);
        return (reader.readBytes(), reader.readInt());
      },
    );
    expect(value.$1, [7, 8, 9]);
    expect(value.$2, 42);
    expect(identical(coreLinkSharedSpan(value.$1)!.buffer, source), isTrue);
    for (final invalid in [
      <Object?>[],
      Uint8List(0),
      {'Ok': 1, 'Err': {}},
      {'Other': 1},
    ]) {
      expect(
        () => decodeNativeCoreResult(encodeCoreLink(invalid)),
        throwsA(isA<Exception>()),
      );
    }
  });

  test('relayed snapshots and watches share lazy event decoding', () {
    final payload = Uint8List.fromList(
      List.generate(1024, (index) => index % 251),
    );
    for (final body in [
      {
        'value': payload,
        'kind': 'Snapshot',
        'propertyName': 'items',
        'target': 'core/test',
        'requestId': 'request',
      },
    ]) {
      final snapshot = decodeNativeCoreWatchSnapshotResult(
        encodeCoreLink(
          encodeCoreLink({
            'Ok': {'body': body, 'type': 'Snapshot'},
          }),
        ),
      );
      expect(snapshot.value, payload);
      final source = CoreLinkSharedBuffer(
        encodeCoreLink({
          'Ok': {'body': body, 'type': 'Event'},
        }).asUnmodifiableView(),
        Object(),
        Object(),
      );
      final bytes = encodeCoreLinkMessage([
        'subscription',
        source.bytes,
      ]).share((bytes) => coreLinkSharedSpan(bytes)!);
      attachCoreLinkBuffers(bytes.bytes, [source]);
      final watch = decodeNativeCoreWatchFrame(bytes.bytes);
      expect(watch.subscriptionId, 'subscription');
      expect(watch.event.value, payload);
      expect(
        identical(
          coreLinkSharedSpan(watch.event.value as Uint8List)!.buffer,
          source,
        ),
        isTrue,
      );
    }
  });

  test(
    'shared reference validation and Flow reconstruction preserve ownership',
    () {
      final buffer = CoreLinkSharedBuffer(
        Uint8List.fromList([2, 4, 6, 8]).asUnmodifiableView(),
        Object(),
        Object(),
      );
      final value = sliceCoreLinkBytes(buffer.bytes, 1, 3);
      final shared = encodeCoreLinkMessage(
        value,
      ).share((bytes) => coreLinkSharedSpan(bytes)!);
      expect(shared.bytes.length, 27);
      expect(() => decodeCoreLink(shared.bytes), throwsFormatException);
      attachCoreLinkBuffers(shared.bytes, [buffer]);
      final decoded = decodeCoreLink<Uint8List>(shared.bytes);
      expect(decoded, [4, 6]);
      expect(identical(coreLinkSharedSpan(decoded)!.buffer, buffer), isTrue);
      for (final entry in [(2, 0x41), (10, 1), (18, 9), (26, 9)]) {
        final invalid = Uint8List.fromList(shared.bytes)..[entry.$1] = entry.$2;
        attachCoreLinkBuffers(invalid, [buffer]);
        expect(() => decodeCoreLink(invalid), throwsFormatException);
      }
      final decoder = CoreLinkEventValueDecoder();
      final snapshot = encodeCoreLinkMessage({
        'data': value,
        'count': 0,
      }).share((bytes) => coreLinkSharedSpan(bytes)!);
      attachCoreLinkBuffers(snapshot.bytes, [buffer]);
      decoder.completeValueBytes(
        CoreEvent.raw(
          requestId: 'shared',
          target: 'core/test7',
          propertyName: 'flow',
          kind: 'Snapshot',
          valueBytes: snapshot.bytes,
          decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
        ),
      );
      final rebuilt = decoder.completeValueBytes(
        _rawCoreEvent(
          kind: 'Delta',
          value: {
            r'$coreDelta': [
              {
                'op': 'set',
                'path': ['count'],
                'value': 1,
              },
            ],
          },
        ),
      );
      final result = decodeCoreLink<Map>(rebuilt);
      expect(result['count'], 1);
      expect(
        identical(
          coreLinkSharedSpan(result['data'] as Uint8List)!.buffer,
          buffer,
        ),
        isTrue,
      );
    },
  );

  test(
    'message spans fill only the exact destination and preserve nested bytes',
    () {
      for (final length in [0, 1, 255, 256, 65535, 65536, 1048576]) {
        final binary = Uint8List.fromList(
          List.generate(length, (i) => i & 255),
        );
        final args = [
          binary,
          {'next': binary, 'text': 'after 中文'},
          1.5,
          false,
        ];
        final message = encodeNativeCorePushItem('push', 7, args);
        final expected = encodeCoreLink(['push', 7, args]);
        final guarded = Uint8List(message.length + 2)
          ..fillRange(0, message.length + 2, 0x7b);
        message.writeTo(Uint8List.sublistView(guarded, 1, guarded.length - 1));
        expect(guarded.first, 0x7b);
        expect(guarded.last, 0x7b);
        expect(Uint8List.sublistView(guarded, 1, guarded.length - 1), expected);
        expect(decodeCoreLink(message.toBytes()), ['push', 7, args]);
        expect(
          () => message.writeTo(Uint8List(message.length - 1)),
          throwsArgumentError,
        );
      }
    },
  );

  test(
    'string wire bytes match the standard UTF-8 encoder at every prefix boundary',
    () {
      for (final length in [0, 1, 31, 32, 255, 256, 65535, 65536]) {
        _expectUtf8Wire('a' * length);
      }
      for (final value in [
        '\u0000\u007f\u0080\u07ff\u0800\ud7ff\ue000\uffff',
        '中文 café 😀 𐐷',
        '\ufeffBOM',
        String.fromCharCodes([0xd800, 0xd800, 0xdc00, 0xdc00, 0xdbff]),
        '汉' * 85,
        '汉' * 86,
        '汉' * 21845,
        '汉' * 21846,
      ]) {
        _expectUtf8Wire(value);
      }
    },
  );

  test(
    'UTF-8 encoding preserves all UTF-16 code units and randomized surrogate sequences',
    () {
      _expectUtf8Wire(String.fromCharCodes(List.generate(65536, (i) => i)));
      final random = Random(28471);
      for (var round = 0; round < 80; round++) {
        _expectUtf8Wire(
          String.fromCharCodes(
            List.generate(round * 17, (_) => random.nextInt(65536)),
          ),
        );
      }
    },
  );

  test(
    'string range decoding stays strict and never consumes adjacent values',
    () {
      for (final malformed in [
        [0xc0, 0x80],
        [0xed, 0xa0, 0x80],
        [0xf4, 0x90, 0x80, 0x80],
        [0xe6, 0xb1],
        [0x80],
      ]) {
        final encoded = Uint8List.fromList([
          0x92,
          0xa0 | malformed.length,
          ...malformed,
          0xa1,
          0x78,
        ]);
        expect(() => decodeCoreLink<Object?>(encoded), throwsFormatException);
      }
      expect(decodeCoreLink<Object?>(encodeCoreLink(['\ufeff中文😀', 'next'])), [
        '中文😀',
        'next',
      ]);
    },
  );

  test(
    'contiguous output survives growth with nested values, floats and binary data',
    () {
      final payload = {
        'values': List.generate(
          150,
          (i) => {'text': 'text-$i-${'中😀' * 20}', 'number': i - 75},
        ),
        'float': -1234.5,
        'data': Uint8List.fromList(List.generate(65536, (i) => i & 255)),
        'tail': [null, true, false, 'done'],
      };
      final encoded = encodeCoreLink(payload);
      expect(decodeCoreLink<Object?>(encoded), payload);
      final retained = Uint8List.fromList(encoded);
      encodeCoreLink({'other': 'x' * 200000});
      expect(encoded, retained);
    },
  );

  test(
    'full flow events retain their original bytes and isolate delta state',
    () {
      final decoder = CoreLinkEventValueDecoder();
      for (final kind in ['Snapshot', 'Changed']) {
        final event = _rawCoreEvent(kind: kind, value: {'count': 1});
        final bytes = decoder.completeValueBytes(event);
        expect(identical(bytes, event.valueBytes), isTrue);
        final returned = decodeCoreLink<Map<Object?, Object?>>(bytes);
        returned['count'] = 99;
        final delta = decoder.completeValueBytes(
          _rawCoreEvent(
            kind: 'Delta',
            value: {
              r'$coreDelta': [
                {
                  'op': 'set',
                  'path': ['other'],
                  'value': 2,
                },
              ],
            },
          ),
        );
        expect(decodeCoreLink<Object?>(delta), {'count': 1, 'other': 2});
      }
    },
  );

  test('full stream events reach typed decoding with the original bytes', () {
    final decoder = CoreLinkStreamEventValueDecoder();
    for (final kind in ['Snapshot', 'Changed']) {
      final bytes = encodeCoreLink({'text': 'full value'});
      final event = CoreEvent.raw(
        requestId: 'stream-1',
        target: 'core/test7',
        propertyName: 'updates',
        kind: kind,
        valueBytes: bytes,
        decodeValue: (_) => throw StateError('generic decoding must stay lazy'),
      );
      var typedCalls = 0;
      final result = decoder.decode(
        event,
        decode: (received) {
          expect(identical(received, bytes), isTrue);
          typedCalls++;
          return decodeCoreLink<String>(
            received,
            decode: (reader) {
              expect(reader.readMapLength(), 1);
              expect(reader.readString(), 'text');
              return reader.readString();
            },
          );
        },
      );
      expect(result, 'full value');
      expect(typedCalls, 1);
    }
  });

  test('full stream lists replace earlier values without retaining a base', () {
    final decoder = CoreLinkStreamEventValueDecoder();
    List<List<int>> read(Object bytes) => decodeCoreLink<List<List<int>>>(
      bytes,
      decode: (reader) => List.generate(
        reader.readArrayLength(),
        (_) => List.generate(reader.readArrayLength(), (_) => reader.readInt()),
      ),
    );
    final first = decoder.decode(
      _rawCoreEvent(
        kind: 'Changed',
        value: [
          [1, 2],
        ],
      ),
      decode: read,
    );
    first.single[0] = 99;
    final second = decoder.decode(
      _rawCoreEvent(
        kind: 'Changed',
        value: [
          [],
          [3],
        ],
      ),
      decode: read,
    );
    expect(second, [
      [],
      [3],
    ]);
    second.last.add(4);
    expect(first, [
      [99, 2],
    ]);
    expect(
      decoder.decode(
        _rawCoreEvent(kind: 'Changed', value: []),
        decode: read,
      ),
      isEmpty,
    );
  });

  test(
    'full stream decoding rejects delta and terminal events before decoding',
    () {
      final decoder = CoreLinkStreamEventValueDecoder();
      for (final kind in ['Delta', 'Completed', 'Unknown']) {
        expect(
          () => decoder.decode(
            _rawCoreEvent(kind: kind, value: {r'$coreDelta': []}),
            decode: (_) =>
                fail('unsupported event must never reach typed decoding'),
          ),
          throwsFormatException,
        );
      }
      expect(
        () => decoder.decode(
          CoreEvent(
            requestId: null,
            target: 'core/test7',
            propertyName: 'updates',
            kind: 'Changed',
            value: null,
          ),
          decode: (_) => fail('missing bytes must never reach typed decoding'),
        ),
        throwsStateError,
      );
    },
  );

  test('full stream decoding preserves typed payload validation', () {
    final decoder = CoreLinkStreamEventValueDecoder();
    expect(
      () => decoder.decode(
        _rawCoreEvent(kind: 'Changed', value: 'wrong scalar type'),
        decode: (bytes) =>
            decodeCoreLink<int>(bytes, decode: (reader) => reader.readInt()),
      ),
      throwsFormatException,
    );
    final bytes = Uint8List.fromList([
      ...encodeCoreLink(1),
      ...encodeCoreLink(2),
    ]);
    expect(
      () => decoder.decode(
        CoreEvent.raw(
          requestId: null,
          target: 'core/test7',
          propertyName: 'updates',
          kind: 'Changed',
          valueBytes: bytes,
          decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
        ),
        decode: (bytes) =>
            decodeCoreLink<int>(bytes, decode: (reader) => reader.readInt()),
      ),
      throwsFormatException,
    );
  });

  test('full stream decoding preserves embedded stream routing', () async {
    final decoder = CoreLinkStreamEventValueDecoder();
    final factory = _EmbeddedStreamFactoryRecorder();
    final event = _rawCoreEvent(
      kind: 'Changed',
      value: [
        {
          'contentStream': {
            r'$coreStream': {
              'streamId': 'stream-ai',
              'target': 'core/test64',
              'propertyName': 'openCoreStream',
              'args': {'streamId': 'stream-ai'},
            },
          },
        },
      ],
    );
    final result = decoder.decode(
      event,
      decode: (bytes) => decodeCoreLink<List<Stream<String>?>>(
        bytes,
        decode: _decodeStreamList,
        target: event.target,
        embeddedStreamFactory: factory.open,
      ),
    );
    expect(factory.openedStreamIds, ['stream-ai']);
    expect(await result.single!.single, 'stream chunk');
  });

  test(
    'message outcomes preserve native tags through JSON and MessagePack',
    () {
      final payloads = <Map<String, Object?>>[
        {
          'type': 'committed',
          'status': 'completed',
          'userMessageTimestamp': 123,
          'assistant': {'messageTimestamp': 456, 'variantIndex': 2},
        },
        {
          'type': 'committed',
          'status': 'cancelled',
          'userMessageTimestamp': null,
          'assistant': null,
        },
        {'type': 'not_persisted', 'status': 'completed'},
        {'type': 'blocked', 'message': 'Blocked by input hook'},
        {'type': 'blocked', 'message': null},
        {
          'type': 'consumed',
          'metadata': {'owner': 'character_cards'},
        },
      ];
      for (final payload in payloads) {
        final fromJson = MessageSendOutcome.fromJson(payload);
        expect(fromJson.toJson(), payload);
        final fromMessagePack = decodeCoreLink<MessageSendOutcome>(
          encodeCoreLink(payload),
          decode: MessageSendOutcome.fromMessagePack,
        );
        expect(fromMessagePack.toJson(), payload);
        expect(
          decodeCoreLink<MessageSendOutcome>(
            _transferredCoreLink(payload),
            decode: MessageSendOutcome.fromMessagePack,
          ).toJson(),
          payload,
        );
        if (payload['type'] == 'blocked' || payload['type'] == 'consumed') {
          expect(fromJson.status, isNull);
          expect(fromMessagePack.status, isNull);
        }
      }
    },
  );

  /// Verifies arrays are growable at decode time without copying the decoded tree.
  test('raw decoding creates independently growable nested arrays', () {
    final bytes = encodeCoreLink([
      {
        'tokens': ['old'],
      },
      [],
    ]);
    final first = decodeCoreLink<List<Object?>>(bytes);
    final second = decodeCoreLink<List<Object?>>(bytes);
    final tokens = (first[0] as Map<String, Object?>)['tokens'] as List;
    tokens.add('new');
    tokens.removeAt(0);
    (first[1] as List).add(1);
    first.add('tail');
    expect(first, [
      {
        'tokens': ['new'],
      },
      [1],
      'tail',
    ]);
    expect(second, [
      {
        'tokens': ['old'],
      },
      [],
    ]);
    expect(encodeCoreLink(second), bytes);
  });

  test('snapshot and delta byte values cannot mutate the retained base', () {
    final decoder = CoreLinkEventValueDecoder();
    Map<String, Object?> read(CoreLinkValueReader reader) =>
        reader.readValue() as Map<String, Object?>;
    for (final kind in ['Snapshot', 'Changed']) {
      final event = _rawCoreEvent(
        kind: kind,
        value: {
          'bytes': Uint8List.fromList([1, 2]),
          'count': 0,
        },
      );
      final snapshot = decoder.decodeValue(event, decode: read);
      (snapshot['bytes'] as Uint8List)[0] = 99;
      for (var count = 1; count <= 2; count++) {
        final result = decoder.decodeValue(
          _rawCoreEvent(
            kind: 'Delta',
            value: {
              r'$coreDelta': [
                {
                  'op': 'set',
                  'path': ['count'],
                  'value': count,
                },
              ],
            },
          ),
          decode: read,
        );
        expect(result['bytes'], [1, 2]);
        expect(result['count'], count);
        (result['bytes'] as Uint8List)[0] = 88;
      }
    }
  });

  test('typed tree reader traverses nested empty arrays across deltas', () {
    final decoder = CoreLinkEventValueDecoder();
    List<List<int>> read(CoreLinkValueReader reader) => List.generate(
      reader.readArrayLength(),
      (_) => List.generate(reader.readArrayLength(), (_) => reader.readInt()),
    );
    expect(
      decoder.decodeValue(
        _rawCoreEvent(
          kind: 'Snapshot',
          value: [
            [],
            [1, 2],
            [],
            [3],
          ],
        ),
        decode: read,
      ),
      [
        [],
        [1, 2],
        [],
        [3],
      ],
    );
    expect(
      decoder.decodeValue(
        _rawCoreEvent(
          kind: 'Delta',
          value: {
            r'$coreDelta': [
              {
                'op': 'set',
                'path': [1, 0],
                'value': 9,
              },
              {
                'op': 'remove',
                'path': [1, 1],
              },
              {
                'op': 'set',
                'path': [2, 0],
                'value': 4,
              },
            ],
          },
        ),
        decode: read,
      ),
      [
        [],
        [9],
        [4],
        [3],
      ],
    );
    expect(
      decoder.decodeValue(
        _rawCoreEvent(kind: 'Delta', value: {r'$coreDelta': []}),
        decode: read,
      ),
      [
        [],
        [9],
        [4],
        [3],
      ],
    );
    expect(
      () => CoreLinkEventValueDecoder().decodeValue(
        _rawCoreEvent(kind: 'Delta', value: {r'$coreDelta': []}),
        decode: read,
      ),
      throwsStateError,
    );
  });

  test(
    'error labels stay concise while diagnostics retain the full native trace',
    () {
      final trace = List.generate(
        100,
        (index) => '$index: <unknown>',
      ).join('\n');
      final error = CoreLinkError(
        code: 'INTERNAL_ERROR',
        message: 'watch request=42 object=4 property=progress',
        backtrace: trace,
      );
      expect(
        error.toString(),
        'INTERNAL_ERROR: watch request=42 object=4 property=progress',
      );
      expect(error.toDiagnosticString(), contains(trace));
      expect(error.backtrace, trace);
    },
  );
  test('route permission errors expose structured client state', () {
    const error = CoreLinkError(
      code: 'ROUTE_PERMISSION_DENIED',
      message: 'switch_core target lacks runtime.execute',
      details: <String, Object?>{
        'method': 'switch_core',
        'requiredCapability': 'runtime.execute',
        'targetNodeId': 'windows-node',
      },
    );

    expect(error.isRoutePermissionDenied, isTrue);
    expect(error.requiredCapability, 'runtime.execute');
    expect(error.targetNodeId, 'windows-node');
    expect(error.deniedMethod, 'switch_core');
  });

  test('native bytes use MessagePack bin', () {
    final encoded = encodeCoreLink(Uint8List.fromList(<int>[1, 2, 3, 4]));

    expect(encoded, Uint8List.fromList(<int>[0xc4, 4, 1, 2, 3, 4]));
    expect(decodeCoreLink(encoded), Uint8List.fromList(<int>[1, 2, 3, 4]));
  });

  test('uint64 is decoded without dart2js uint64 accessors', () {
    final decoded = decodeCoreLink(
      Uint8List.fromList(<int>[0xcf, 0, 0, 0, 1, 0, 0, 0, 0]),
    );

    expect(decoded, 0x100000000);
  });

  test('int64 is decoded without dart2js int64 accessors', () {
    final decoded = decodeCoreLink(
      Uint8List.fromList(<int>[
        0xd3,
        0xff,
        0xff,
        0xff,
        0xff,
        0x7f,
        0xff,
        0xff,
        0xff,
      ]),
    );

    expect(decoded, -2147483649);
  });

  test('large integers roundtrip through MessagePack 64-bit forms', () {
    expect(encodeCoreLink(0x100000000).first, 0xcf);
    expect(decodeCoreLink(encodeCoreLink(0x100000000)), 0x100000000);

    expect(encodeCoreLink(-2147483649).first, 0xd3);
    expect(decodeCoreLink(encodeCoreLink(-2147483649)), -2147483649);
  });

  test('native core call uses a fixed MessagePack tuple', () {
    const request = CoreCallRequest(
      requestId: 'request-1',
      target: 'core/test15',
      methodName: 'getCards',
      args: <String, Object?>{'includeArchived': false},
    );

    final encoded = encodeNativeCoreCallRequest(request).toBytes();
    final decoded = decodeCoreLink(encoded) as List<Object?>;

    expect(encoded.first, 0x94);
    expect(decoded, <Object?>[
      'request-1',
      'core/test15',
      'getCards',
      <String, Object?>{'includeArchived': false},
    ]);
  });

  test('native results use the standard Link Result schema', () {
    expect(
      decodeNativeCoreResult(
        encodeCoreLink({
          'Ok': {'cardCount': 1},
        }),
      ),
      {'cardCount': 1},
    );
    final error = {
      'code': 'CARD_NOT_FOUND',
      'message': 'Card does not exist',
      'details': {'cardId': 'card-1'},
      'location': {'file': 'CharacterCardManager.rs', 'line': 28, 'column': 7},
      'backtrace': 'native backtrace',
    };
    for (final bytes in [
      encodeCoreLink({'Err': error}),
      encodeCoreLink(encodeCoreLink({'Err': error})),
    ]) {
      expect(
        () => decodeNativeCoreResult(bytes),
        throwsA(
          isA<CoreLinkError>()
              .having((error) => error.code, 'code', 'CARD_NOT_FOUND')
              .having((error) => error.details, 'details', {'cardId': 'card-1'})
              .having(
                (error) => error.location?.file,
                'location',
                'CharacterCardManager.rs',
              )
              .having((error) => error.backtrace, 'trace', 'native backtrace'),
        ),
      );
    }
  });

  test('native push and watch requests use fixed MessagePack tuples', () {
    const request = CorePushRequest(
      requestId: 'push-1',
      target: 'core/test41',
      methodName: 'interact',
    );

    expect(
      decodeCoreLink(encodeNativeCorePushOpenRequest(request).toBytes()),
      <Object?>['push-1', 'core/test41', 'interact', <String, Object?>{}],
    );
    expect(
      decodeCoreLink(encodeNativeCorePushItem('push-1', 4, true).toBytes()),
      <Object?>['push-1', 4, true],
    );

    const watchRequest = CoreWatchRequest(
      requestId: 'watch-1',
      target: 'core/test15',
      propertyName: 'cards',
      args: null,
    );
    expect(
      decodeCoreLink(
        encodeNativeCoreWatchSnapshotRequest(watchRequest).toBytes(),
      ),
      <Object?>['watch-1', 'core/test15', 'cards', null],
    );
    expect(
      decodeCoreLink(
        encodeNativeCoreWatchStreamRequest(
          'subscription-1',
          watchRequest,
        ).toBytes(),
      ),
      <Object?>['subscription-1', 'watch-1', 'core/test15', 'cards', null],
    );
  });

  test('browser reverse stream items use their serializable map form', () {
    const command = RuntimeBrowserCommand(
      action: 'interact',
      sessionId: 'session-1',
      url: null,
      script: null,
      payloadJson: '{"type":"pointer"}',
      userAgent: null,
      headers: <String, String>{},
    );

    final decoded =
        decodeCoreLink(
              encodeNativeCorePushItem(
                'browser-push-1',
                0,
                command.toJson(),
              ).toBytes(),
            )
            as List<Object?>;

    expect(decoded[2], command.toJson());
    expect(decoded[2], isNot(isA<RuntimeBrowserCommand>()));
  });

  test('native watches decode standard events without value conversion', () {
    final body = {
      'requestId': 'watch-1',
      'target': 'core/test15',
      'propertyName': 'cards',
      'kind': 'Snapshot',
      'value': ['card-1'],
    };
    final snapshot = decodeNativeCoreWatchSnapshotResult(
      encodeCoreLink({
        'Ok': {'type': 'Snapshot', 'body': body},
      }),
    );
    expect(snapshot.requestId, 'watch-1');
    expect(snapshot.target, 'core/test15');
    expect(snapshot.kind, 'Snapshot');
    final frame = decodeNativeCoreWatchFrame(
      encodeCoreLink([
        'subscription-1',
        {
          'Ok': {
            'type': 'Event',
            'body': {
              ...body,
              'requestId': null,
              'kind': 'Completed',
              'value': null,
            },
          },
        },
      ]),
    );
    expect(frame.subscriptionId, 'subscription-1');
    expect(frame.event.requestId, isNull);
    expect(frame.event.kind, 'Completed');
    expect(
      () => decodeNativeCoreWatchFrame(
        encodeCoreLink([
          'subscription-1',
          {
            'Err': {
              'code': 'LINK_WATCH_CHANNEL_ERROR',
              'message': 'watch channel closed',
            },
          },
        ]),
      ),
      throwsA(
        isA<CoreLinkError>().having(
          (error) => error.code,
          'code',
          'LINK_WATCH_CHANNEL_ERROR',
        ),
      ),
    );
  });

  test(
    'watch event decoder applies deltas before embedded stream decoding',
    () async {
      final decoder = CoreLinkEventValueDecoder();
      final factory = _EmbeddedStreamFactoryRecorder();
      final snapshot = _rawCoreEvent(
        kind: 'Snapshot',
        value: <Object?>[
          <String, Object?>{'contentStream': null, 'text': 'waiting'},
        ],
      );

      final first = decoder.decodeValue<List<Stream<String>?>>(
        snapshot,
        decode: _decodeStreamList,
        embeddedStreamFactory: factory.open,
      );

      expect(first.single, isNull);

      final delta = _rawCoreEvent(
        kind: 'Delta',
        value: <String, Object?>{
          r'$coreDelta': <Object?>[
            <String, Object?>{
              'op': 'set',
              'path': <Object?>[0, 'contentStream'],
              'value': <String, Object?>{
                r'$coreStream': <String, Object?>{
                  'streamId': 'stream-ai',
                  'target': 'core/test64',
                  'propertyName': 'openCoreStream',
                  'args': <String, Object?>{'streamId': 'stream-ai'},
                },
              },
            },
          ],
        },
      );

      final second = decoder.decodeValue<List<Stream<String>?>>(
        delta,
        decode: _decodeStreamList,
        embeddedStreamFactory: factory.open,
      );

      expect(factory.openedStreamIds, <String>['stream-ai']);
      expect(await second.single!.first, 'stream chunk');
    },
  );

  test('list deltas decode only touched items and retain other identities', () {
    final decoder = CoreLinkListEventDecoder<Map<String, Object?>>();
    var decodedItems = 0;

    /// Decodes one test item and records the number of typed decodes.
    Map<String, Object?> readItem(CoreLinkValueReader reader) {
      decodedItems += 1;
      return reader.readValue() as Map<String, Object?>;
    }

    final first = decoder.decode(
      _rawCoreEvent(
        kind: 'Snapshot',
        value: [
          {'text': 'old', 'other': 7},
          {'text': 'unchanged'},
        ],
      ),
      decodeItem: readItem,
    );
    expect(decodedItems, 0);
    final second = decoder.decode(
      _rawCoreEvent(
        kind: 'Delta',
        value: {
          r'$coreDelta': [
            {
              'op': 'set',
              'path': [0, 'text'],
              'value': 'new',
            },
            {
              'op': 'set',
              'path': [0, 'other'],
              'value': 8,
            },
            {
              'op': 'set',
              'path': [2],
              'value': {'text': 'appended'},
            },
          ],
        },
      ),
      decodeItem: readItem,
    );
    expect(decodedItems, 0);
    expect(second, [
      {'text': 'new', 'other': 8},
      {'text': 'unchanged'},
      {'text': 'appended'},
    ]);
    expect(identical(first[1], second[1]), isTrue);
    expect(first[0], {'text': 'old', 'other': 7});

    final third = decoder.decode(
      _rawCoreEvent(
        kind: 'Delta',
        value: {
          r'$coreDelta': [
            {
              'op': 'remove',
              'path': [2],
            },
            {
              'op': 'remove',
              'path': [0, 'other'],
            },
          ],
        },
      ),
      decodeItem: readItem,
    );
    expect(decodedItems, 4);
    expect(third, [
      {'text': 'new'},
      {'text': 'unchanged'},
    ]);
    expect(identical(second[1], third[1]), isTrue);
    final fourth = decoder.decode(
      _rawCoreEvent(kind: 'Delta', value: {r'$coreDelta': []}),
      decodeItem: readItem,
    );
    expect(decodedItems, 5);
    expect(identical(third[0], fourth[0]), isTrue);
    final changed = decoder.decode(
      _rawCoreEvent(
        kind: 'Changed',
        value: [
          {'text': 'reset'},
        ],
      ),
      decodeItem: readItem,
    );
    expect(changed, [
      {'text': 'reset'},
    ]);
    expect(decodedItems, 6);
  });

  test(
    'list deltas attach new embedded streams without reopening other items',
    () async {
      final decoder = CoreLinkListEventDecoder<Stream<String>?>();
      final factory = _EmbeddedStreamFactoryRecorder();

      /// Reads the embedded stream field of a single test item.
      Stream<String>? readItem(CoreLinkValueReader reader) {
        final fieldCount = reader.readMapLength();
        Stream<String>? stream;
        for (var index = 0; index < fieldCount; index += 1) {
          final field = reader.readString();
          if (field == 'contentStream') {
            stream = reader.readNullable<Stream<String>>(
              () => reader.readEmbeddedStream<String>(
                (item) => item.readString(),
              ),
            );
          } else {
            reader.skipValue();
          }
        }
        return stream;
      }

      final first = decoder.decode(
        _rawCoreEvent(
          kind: 'Snapshot',
          value: [
            {'contentStream': null},
            {'contentStream': null},
          ],
        ),
        decodeItem: readItem,
        embeddedStreamFactory: factory.open,
      );
      expect(first, [null, null]);
      final second = decoder.decode(
        _rawCoreEvent(
          kind: 'Delta',
          value: {
            r'$coreDelta': [
              {
                'op': 'set',
                'path': [0, 'contentStream'],
                'value': {
                  r'$coreStream': {
                    'streamId': 'stream-ai',
                    'target': 'core/test64',
                    'propertyName': 'openCoreStream',
                    'args': {'streamId': 'stream-ai'},
                  },
                },
              },
            ],
          },
        ),
        decodeItem: readItem,
        embeddedStreamFactory: factory.open,
      );
      expect(factory.openedStreamIds, isEmpty);
      expect(await second.first!.first, 'stream chunk');
      decoder.decode(
        _rawCoreEvent(kind: 'Delta', value: {r'$coreDelta': []}),
        decodeItem: readItem,
        embeddedStreamFactory: factory.open,
      );
      expect(factory.openedStreamIds, ['stream-ai']);
    },
  );

  test(
    'long list decodes one changed message without decoding its history',
    () {
      final decoder = CoreLinkListEventDecoder<Map<String, Object?>>();
      var decodedItems = 0;

      /// Counts typed item decodes in the long-history transport test.
      Map<String, Object?> readItem(CoreLinkValueReader reader) {
        decodedItems += 1;
        return reader.readValue() as Map<String, Object?>;
      }

      final history = decoder.decode(
        _rawCoreEvent(
          kind: 'Snapshot',
          value: List.generate(
            1000,
            (index) => {'id': index, 'content': 'text'},
          ),
        ),
        decodeItem: readItem,
      );
      expect(decodedItems, 0);
      final updated = decoder.decode(
        _rawCoreEvent(
          kind: 'Delta',
          value: {
            r'$coreDelta': [
              {
                'op': 'set',
                'path': [999, 'content'],
                'value': 'streaming',
              },
            ],
          },
        ),
        decodeItem: readItem,
      );
      expect(decodedItems, 0);
      expect(identical(history.first, updated.first), isTrue);
      expect(updated.last['content'], 'streaming');
      expect(decodedItems, 2);
    },
  );

  /// Verifies nested append and removal preserve the optimized list's retained base.
  test('list deltas mutate nested arrays across consecutive events', () {
    for (final kind in ['Snapshot', 'Changed']) {
      final decoder = CoreLinkListEventDecoder<Map<String, Object?>>();
      var decodedItems = 0;

      /// Counts typed decodes to ensure untouched history remains shared.
      Map<String, Object?> readItem(CoreLinkValueReader reader) {
        decodedItems += 1;
        return reader.readValue() as Map<String, Object?>;
      }

      final original = decoder.decode(
        _rawCoreEvent(
          kind: kind,
          value: [
            {
              'segments': [
                {
                  'tokens': ['old'],
                },
              ],
              'bytes': Uint8List.fromList([1, 2]),
            },
            {'text': 'unchanged'},
          ],
        ),
        decodeItem: readItem,
      );
      final appended = decoder.decode(
        _rawCoreEvent(
          kind: 'Delta',
          value: {
            r'$coreDelta': [
              {
                'op': 'set',
                'path': [0, 'segments', 0, 'tokens', 1],
                'value': 'new',
              },
              {
                'op': 'set',
                'path': [0, 'segments', 1],
                'value': {'tokens': []},
              },
            ],
          },
        ),
        decodeItem: readItem,
      );
      expect(appended[0]['segments'], [
        {
          'tokens': ['old', 'new'],
        },
        {'tokens': []},
      ]);
      expect(original[0]['segments'], [
        {
          'tokens': ['old'],
        },
      ]);
      expect(appended[0]['bytes'], isA<Uint8List>());
      expect(appended[0]['bytes'], [1, 2]);
      expect(identical(original[1], appended[1]), isTrue);
      expect(decodedItems, 3);

      final removed = decoder.decode(
        _rawCoreEvent(
          kind: 'Delta',
          value: {
            r'$coreDelta': [
              {
                'op': 'remove',
                'path': [0, 'segments', 0, 'tokens', 0],
              },
              {
                'op': 'remove',
                'path': [0, 'segments', 1],
              },
            ],
          },
        ),
        decodeItem: readItem,
      );
      expect(removed[0]['segments'], [
        {
          'tokens': ['new'],
        },
      ]);
      expect(appended[0]['segments'], [
        {
          'tokens': ['old', 'new'],
        },
        {'tokens': []},
      ]);
      expect(identical(original[1], removed[1]), isTrue);
      expect(decodedItems, 4);
    }
  });

  /// Verifies a root replacement can be patched further in the same delta batch.
  test('list delta root replacements own mutable nested arrays', () {
    final decoder = CoreLinkListEventDecoder<Map<String, Object?>>();

    /// Reads one item without changing the wire tree's collection semantics.
    Map<String, Object?> readItem(CoreLinkValueReader reader) =>
        reader.readValue() as Map<String, Object?>;

    decoder.decode(
      _rawCoreEvent(
        kind: 'Snapshot',
        value: [
          {'text': 'old'},
        ],
      ),
      decodeItem: readItem,
    );
    final result = decoder.decode(
      _rawCoreEvent(
        kind: 'Delta',
        value: {
          r'$coreDelta': [
            {
              'op': 'set',
              'path': [],
              'value': [
                {'tokens': []},
              ],
            },
            {
              'op': 'set',
              'path': [0, 'tokens', 0],
              'value': 'new',
            },
          ],
        },
      ),
      decodeItem: readItem,
    );
    expect(result, [
      {
        'tokens': ['new'],
      },
    ]);
  });

  /// Verifies replaced and appended elements are mutable before their first typed decode.
  test('list delta pending elements support nested growth and shrinkage', () {
    for (final index in [0, 1]) {
      final decoder = CoreLinkListEventDecoder<Map<String, Object?>>();

      /// Reads one item so the regression exercises raw MessagePack array decoding.
      Map<String, Object?> readItem(CoreLinkValueReader reader) =>
          reader.readValue() as Map<String, Object?>;

      final original = decoder.decode(
        _rawCoreEvent(
          kind: 'Snapshot',
          value: [
            {'text': 'original'},
          ],
        ),
        decodeItem: readItem,
      );
      final result = decoder.decode(
        _rawCoreEvent(
          kind: 'Delta',
          value: {
            r'$coreDelta': [
              {
                'op': 'set',
                'path': [index],
                'value': {
                  'tokens': ['old'],
                },
              },
              {
                'op': 'set',
                'path': [index, 'tokens', 1],
                'value': 'new',
              },
              {
                'op': 'remove',
                'path': [index, 'tokens', 0],
              },
            ],
          },
        ),
        decodeItem: readItem,
      );
      expect(result[index], {
        'tokens': ['new'],
      });
      expect(result.length, index + 1);
      expect(original, [
        {'text': 'original'},
      ]);
      if (index == 1) {
        expect(identical(original[0], result[0]), isTrue);
      }
    }
  });

  /// Preserves unread revisions and discards partial edits on malformed batches.
  test('list edits follow shifted entries and isolate lazy revisions', () {
    final decoder = CoreLinkListEventDecoder<Map<String, Object?>>();

    /// Reads a complete item only when the caller indexes its revision.
    Map<String, Object?> readItem(CoreLinkValueReader reader) =>
        reader.readValue() as Map<String, Object?>;

    /// Applies one batch without forcing evaluation of the preceding one.
    List<Map<String, Object?>> apply(List<Object?> operations) =>
        decoder.decode(
          _rawCoreEvent(kind: 'Delta', value: {r'$coreDelta': operations}),
          decodeItem: readItem,
        );

    decoder.decode(
      _rawCoreEvent(
        kind: 'Snapshot',
        value: [
          {'parts': []},
          {
            'parts': ['a'],
          },
        ],
      ),
      decodeItem: readItem,
    );
    final first = apply([
      {
        'op': 'set',
        'path': [1, 'parts', 1],
        'value': 'b',
      },
      {
        'op': 'remove',
        'path': [0],
      },
      {
        'op': 'set',
        'path': [0, 'parts', 2],
        'value': 'c',
      },
    ]);
    expect(
      () => apply([
        {
          'op': 'remove',
          'path': [0, 'parts', 0],
        },
        {
          'op': 'remove',
          'path': [0, 'parts', 9],
        },
      ]),
      throwsFormatException,
    );
    final next = apply([
      {
        'op': 'set',
        'path': [0, 'parts', 2],
        'value': 'd',
      },
    ]);
    expect(next.single['parts'], ['a', 'b', 'd']);
    expect(first.single['parts'], ['a', 'b', 'c']);
  });

  test('list decoder rejects a delta before the first snapshot', () {
    expect(
      () => CoreLinkListEventDecoder<int>().decode(
        _rawCoreEvent(kind: 'Delta', value: {r'$coreDelta': []}),
        decodeItem: (reader) => reader.readInt(),
      ),
      throwsStateError,
    );
  });
}

/// Reorders wire maps recursively, including nested enum payloads, without changing their values.
Object? _orderedMaps(Object? value, bool reverse) {
  if (value is Map<String, Object?>) {
    final keys = value.keys.toList()..sort();
    return <String, Object?>{
      for (final key in reverse ? keys.reversed : keys)
        key: _orderedMaps(value[key], reverse),
    };
  }
  if (value is List<Object?>) {
    return value.map((item) => _orderedMaps(item, reverse)).toList();
  }
  return value;
}

/// Compares complete MessagePack string bytes against the SDK UTF-8 oracle.
void _expectUtf8Wire(String value) {
  final bytes = utf8.encode(value);
  final length = bytes.length;
  final prefix = switch (length) {
    <= 31 => [0xa0 | length],
    <= 255 => [0xd9, length],
    <= 65535 => [0xda, length >> 8, length & 255],
    _ => [
      0xdb,
      (length >> 24) & 255,
      (length >> 16) & 255,
      (length >> 8) & 255,
      length & 255,
    ],
  };
  expect(encodeCoreLink(value), Uint8List.fromList([...prefix, ...bytes]));
}

/// Creates one raw Core watch event for protocol decoder tests.
CoreEvent _rawCoreEvent({required String kind, required Object? value}) {
  return CoreEvent.raw(
    requestId: 'watch-1',
    target: 'core/test7',
    propertyName: 'chatMessagesFlow',
    kind: kind,
    valueBytes: encodeCoreLink(value),
    decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
  );
}

/// Decodes the small stream-holder shape used by the incremental codec test.
List<Stream<String>?> _decodeStreamList(CoreLinkValueReader reader) {
  final length = reader.readArrayLength();
  return List<Stream<String>?>.generate(length, (_) {
    final fieldCount = reader.readMapLength();
    Stream<String>? contentStream;
    for (var index = 0; index < fieldCount; index += 1) {
      final key = reader.readString();
      if (key == 'contentStream') {
        contentStream = reader.readNullable<Stream<String>>(
          () => reader.readEmbeddedStream<String>((item) => item.readString()),
        );
        continue;
      }
      reader.skipValue();
    }
    return contentStream;
  }, growable: false);
}

/// Records embedded stream openings during codec tests.
class _EmbeddedStreamFactoryRecorder {
  final openedStreamIds = <String>[];

  /// Opens one deterministic test stream for an embedded descriptor.
  Stream<T> open<T>(
    String streamId,
    String target,
    String propertyName,
    Object? args,
    T Function(CoreLinkValueReader reader) decode,
  ) {
    openedStreamIds.add(streamId);
    return Stream<T>.value('stream chunk' as T);
  }
}

/// Copies frame storage as an isolate transfer does, retaining the common binary codec.
Uint8List _transferredCoreLink(Object? value) => restoreCoreLinkFrame([
  for (final part in coreLinkFrameParts(encodeCoreLink(value)))
    Uint8List.fromList(part),
]);
