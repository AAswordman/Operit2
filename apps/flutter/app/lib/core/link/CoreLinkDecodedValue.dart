// ignore_for_file: file_names
part of 'CoreLinkCodec.dart';

/// Carries a fully decoded, isolate-sendable Link value from its execution owner.
class CoreLinkDecodedValue {
  /// Wraps prepared data without serializing it back into MessagePack on the UI isolate.
  const CoreLinkDecodedValue(this.value);
  final Object? value;
}

/// Resolves every lazy field and detaches native allocations before crossing isolate owners.
Object? materializeCoreLinkValue(Object? value) {
  if (value is Uint8List) return Uint8List.fromList(value);
  if (value is List) {
    return [for (final item in value) materializeCoreLinkValue(item)];
  }
  if (value is Map) {
    return <String, Object?>{
      for (final entry in value.entries)
        entry.key as String: materializeCoreLinkValue(entry.value),
    };
  }
  if (value == null || value is String || value is num || value is bool) {
    return value;
  }
  throw FormatException(
    'Unsupported prepared Link value: ${value.runtimeType}',
  );
}

/// Binds schema readers to prepared Dart values without binary or UTF-8 decoding.
class _CoreLinkObjectReader implements CoreLinkValueReader {
  /// Starts at one prepared value and retains only the UI-owned stream binding factory.
  _CoreLinkObjectReader(Object? value, this.factory) {
    _values.add(value);
  }
  final CoreEmbeddedStreamFactory? factory;
  final ListQueue<Object?> _values = ListQueue<Object?>();

  /// Takes one semantic value in the same order as the schema reader protocol.
  Object? _take() {
    if (_values.isEmpty) {
      throw const FormatException('Prepared Link value exhausted');
    }
    return _values.removeFirst();
  }

  /// Verifies the generated schema consumed its entire value.
  @override
  void expectDone() {
    if (_values.isNotEmpty) {
      throw const FormatException('Unconsumed prepared Link values');
    }
  }

  /// Returns one value whose complete decoding already happened in the worker.
  @override
  Object? readValue() => _take();

  /// Opens only the stream subscription binding on the consumer isolate.
  @override
  Stream<T> readEmbeddedStream<T>(
    T Function(CoreLinkValueReader reader) decode,
  ) {
    final value = _take();
    if (value is! Map) {
      throw const FormatException('Invalid embedded stream descriptor');
    }
    final descriptor = value[r'$coreStream'];
    final open = factory;
    if (descriptor is! Map ||
        descriptor['streamId'] is! String ||
        descriptor['target'] is! String ||
        descriptor['propertyName'] is! String ||
        open == null) {
      throw StateError('Embedded Core stream requires a stream factory');
    }
    return open<T>(
      descriptor['streamId'] as String,
      descriptor['target'] as String,
      descriptor['propertyName'] as String,
      descriptor['args'],
      decode,
    );
  }

  /// Preserves prepared payloads through generic list and Flow decoders.
  @override
  Object readValueBytes() => CoreLinkDecodedValue(_take());

  /// Expands a positional schema container without decoding its values.
  @override
  int readArrayLength() {
    final value = _take();
    if (value is! List) {
      throw const FormatException('Expected a prepared Link array');
    }
    for (var i = value.length - 1; i >= 0; i--) {
      _values.addFirst(value[i]);
    }
    return value.length;
  }

  /// Exposes map entries to enum schema readers in their existing order.
  @override
  int readMapLength() {
    final value = _take();
    if (value is! Map) {
      throw const FormatException('Expected a prepared Link map');
    }
    for (final entry in value.entries.toList().reversed) {
      _values.addFirst(entry.value);
      _values.addFirst(entry.key);
    }
    return value.length;
  }

  /// Reads an already decoded string.
  @override
  String readString() => _take() as String;

  /// Reads an already decoded boolean.
  @override
  bool readBool() => _take() as bool;

  /// Reads an already decoded integer.
  @override
  int readInt() => _take() as int;

  /// Normalizes a numeric schema field without binary conversion.
  @override
  double readDouble() => (_take() as num).toDouble();

  /// Returns binary data already detached from the native allocation owner.
  @override
  Uint8List readBytes() => _take() as Uint8List;

  /// Consumes the null value only when present.
  @override
  bool readNull() {
    if (_values.isEmpty) {
      throw const FormatException('Prepared Link value exhausted');
    }
    if (_values.first != null) return false;
    _take();
    return true;
  }

  /// Reads an optional field through its generated schema.
  @override
  T? readNullable<T>(T Function() decode) => readNull() ? null : decode();

  /// Discards one already prepared value in constant time.
  @override
  void skipValue() {
    _take();
  }

  /// Inspects a positional enum discriminator without decoding bytes.
  @override
  bool isNextString() => _values.isNotEmpty && _values.first is String;
}
