part of 'CoreLinkCodec.dart';

const _linkSnapshotHeader = 32;
const _linkSnapshotNodeBytes = 24;
final _indexedSpans = Expando<(_IndexedSnapshot, int, int)>(
  'Link indexed ranges',
);

/// Reuses wire field names and their hashes across every model in a frame.
final _indexedFieldNames = <String, (List<int>, int)>{};

/// Owns producer-built offsets while retaining the original shared region.
class _IndexedSnapshot {
  /// Validates fixed metadata without traversing the payload or its index entries.
  _IndexedSnapshot(this.bytes) : data = ByteData.sublistView(bytes) {
    if (bytes.length < _linkSnapshotHeader ||
        !_matches(bytes) ||
        data.getUint32(24, Endian.little) != bytes.length ||
        count == 0 ||
        root >= count ||
        nodes + count * _linkSnapshotNodeBytes > bytes.length) {
      throw const FormatException('Invalid indexed Link snapshot');
    }
  }
  final Uint8List bytes;
  final ByteData data;
  late final int count = data.getUint32(12, Endian.little);
  late final int root = data.getUint32(20, Endian.little);
  late final int nodes = _linkSnapshotHeader + data.getUint32(8, Endian.little);

  /// Recognizes the explicitly versioned shared snapshot representation.
  static bool _matches(Uint8List bytes) =>
      bytes.length >= 8 &&
      bytes[0] == 0xc1 &&
      bytes[1] == 79 &&
      bytes[2] == 80 &&
      bytes[3] == 73 &&
      bytes[4] == 68 &&
      bytes[5] == 88 &&
      bytes[6] == 1 &&
      bytes[7] == 0;

  /// Reads a checked region-relative index word.
  int number(int offset) {
    if (offset < 0 || offset > bytes.length - 4)
      throw const FormatException('Invalid Link index offset');
    return data.getUint32(offset, Endian.little);
  }

  /// Selects one fixed-width node record without scanning earlier values.
  int word(int node, int field) {
    if (node < 0 || node >= count)
      throw const FormatException('Invalid Link node');
    return number(nodes + node * _linkSnapshotNodeBytes + field * 4);
  }

  /// Retains a value's byte range and its index context for later typed decoding.
  Uint8List value(int node) {
    final start = _linkSnapshotHeader + word(node, 0);
    final end = start + word(node, 1);
    if (start < _linkSnapshotHeader || end > nodes)
      throw const FormatException('Invalid Link value range');
    final view = sliceCoreLinkBytes(bytes, start, end);
    _indexedSpans[view] = (this, start, node);
    return view;
  }

  /// Opens a known node without allocating Expando-backed intermediate slices.
  _IndexedReader reader(int node, CoreEmbeddedStreamFactory? factory) {
    final start = _linkSnapshotHeader + word(node, 0);
    final end = start + word(node, 1);
    if (start < _linkSnapshotHeader || end > nodes) {
      throw const FormatException('Invalid Link value range');
    }
    final view = Uint8List.sublistView(bytes, start, end);
    final buffers = _sharedDecodeBuffers[bytes];
    if (buffers != null) attachCoreLinkBuffers(view, buffers);
    return _IndexedReader(view, (
      this,
      start,
      node,
    ), embeddedStreamFactory: factory);
  }

  /// Compares a field's wire bytes without decoding a temporary Dart string.
  bool _matchesField(int node, List<int> name) {
    var offset = _linkSnapshotHeader + word(node, 0);
    final end = offset + word(node, 1);
    final marker = bytes[offset++];
    final int length;
    if ((marker & 0xe0) == 0xa0) {
      length = marker & 0x1f;
    } else if (marker == 0xd9) {
      length = bytes[offset++];
    } else if (marker == 0xda) {
      length = data.getUint16(offset);
      offset += 2;
    } else if (marker == 0xdb) {
      length = data.getUint32(offset);
      offset += 4;
    } else {
      throw const FormatException('Link field key must be a string');
    }
    if (offset + length != end)
      throw const FormatException('Invalid Link field key');
    if (length != name.length) return false;
    for (var index = 0; index < length; index++) {
      if (bytes[offset + index] != name[index]) return false;
    }
    return true;
  }

  /// Locates a sequential reader position in the producer-sorted offset table.
  int nodeAt(int offset) {
    var low = 0;
    var high = count;
    final wire = offset - _linkSnapshotHeader;
    while (low < high) {
      final mid = (low + high) ~/ 2;
      if (word(mid, 0) < wire) {
        low = mid + 1;
      } else {
        high = mid;
      }
    }
    if (low == count || word(low, 0) != wire)
      throw const FormatException('Link value has no index');
    return low;
  }

  /// Reads a direct child node from a list or map index table.
  int child(int node, int index) {
    final children = word(node, 3) * (word(node, 5) == 0 ? 1 : 2);
    if (index < 0 || index >= children)
      throw const FormatException('Invalid Link child index');
    final child = number(word(node, 2) + index * 4);
    if (child >= count) throw const FormatException('Invalid Link child node');
    return child;
  }

  /// Looks up a named field using the hash table built by Core.
  int? field(int node, String name) {
    final capacity = word(node, 5);
    if (capacity == 0 || (capacity & (capacity - 1)) != 0)
      throw const FormatException('Link value is not a map');
    final (wireName, hash) = _indexedFieldNames.putIfAbsent(name, () {
      if (_indexedFieldNames.length == 256) {
        _indexedFieldNames.remove(_indexedFieldNames.keys.first);
      }
      final wire = utf8.encode(name);
      var hash = 5381;
      for (final byte in wire) {
        hash = ((hash * 33) ^ byte) & 0xffffffff;
      }
      return (wire, hash);
    });
    var bucket = hash & (capacity - 1);
    for (var visited = 0; visited < capacity; visited++) {
      final entry = number(word(node, 4) + bucket * 4);
      if (entry == 0) return null;
      final key = child(node, (entry - 1) * 2);
      if (_matchesField(key, wireName)) return child(node, (entry - 1) * 2 + 1);
      bucket = (bucket + 1) & (capacity - 1);
    }
    throw const FormatException('Invalid Link field index');
  }
}

/// Reads scalars normally and consumes indexed containers without visiting their children.
class _IndexedReader extends _CoreLinkMessagePackReader {
  /// Binds one original value range to its producer-built index.
  _IndexedReader(
    Uint8List bytes,
    this.span, {
    CoreEmbeddedStreamFactory? embeddedStreamFactory,
  }) : super._(bytes, embeddedStreamFactory: embeddedStreamFactory);
  final (_IndexedSnapshot, int, int) span;

  /// Reuses the known node ID for direct field and list-element access.
  int _currentNode() => _offset == 0 && span.$3 >= 0
      ? span.$3
      : span.$1.nodeAt(span.$2 + _offset);

  /// Advances by one checked, producer-recorded length.
  void _advance(int node) {
    final length = span.$1.word(node, 1);
    _require(length);
    _offset += length;
  }

  /// Returns a lightweight view and advances by the indexed value length.
  CoreLinkStructView takeView() {
    final node = _currentNode();
    _advance(node);
    return CoreLinkStructView._indexed(span.$1, node, _embeddedStreamFactory);
  }

  /// Skips a complete value using its length instead of scanning its contents.
  @override
  void skipValue() => _advance(_currentNode());

  /// Retains an indexed slice without scanning or allocating a container view.
  @override
  Uint8List readValueBytes() {
    final node = _currentNode();
    _advance(node);
    return span.$1.value(node);
  }

  /// Constructs only a container view; individual values are decoded on access.
  @override
  Object? readValue() {
    _require(1);
    final marker = _bytes[_offset];
    if ((marker & 0xf0) == 0x90 || marker == 0xdc || marker == 0xdd) {
      return _LazyLinkList<Object?>(takeView(), (reader) => reader.readValue());
    }
    if ((marker & 0xf0) == 0x80 || marker == 0xde || marker == 0xdf) {
      return _LazyLinkMap<String, Object?>(
        takeView(),
        (reader) => reader.readValue(),
      );
    }
    return super.readValue();
  }
}

/// Retains a struct's backing memory and decodes each requested field once.
class CoreLinkStructView {
  /// Retains a producer-indexed value without constructing any field objects.
  CoreLinkStructView._indexed(this._snapshot, this._node, this._factory)
    : _wire = null;

  /// Retains ordinary Link bytes until their fields are requested.
  CoreLinkStructView._wire(this._wire, this._factory)
    : _snapshot = null,
      _node = 0;

  final _IndexedSnapshot? _snapshot;
  final int _node;
  final Uint8List? _wire;
  final CoreEmbeddedStreamFactory? _factory;
  final _cache = <String, Object?>{};
  Map<String, Uint8List>? _fields;
  List<Uint8List>? _items;

  /// Distinguishes schema containers using constant-size metadata.
  bool get isMap {
    final snapshot = _snapshot;
    if (snapshot != null) return snapshot.word(_node, 5) != 0;
    final marker = _wire![0];
    return (marker & 0xf0) == 0x80 || marker == 0xde || marker == 0xdf;
  }

  /// Reads container metadata without decoding any contained values.
  int get length {
    final snapshot = _snapshot;
    if (snapshot != null) return snapshot.word(_node, 3);
    final reader = _CoreLinkMessagePackReader(_wire!);
    final marker = _wire[0];
    return (marker & 0xf0) == 0x80 || marker == 0xde || marker == 0xdf
        ? reader.readMapLength()
        : reader.readArrayLength();
  }

  /// Creates a reader that retains the same allocation and embedded-stream owner.
  CoreLinkValueReader _reader(Object bytes) => _CoreLinkMessagePackReader(
    bytes as Uint8List,
    embeddedStreamFactory: _factory,
  );

  /// Checks a named field using the same wire index as generated getters.
  bool containsField(String name) => _field(name) != null;

  /// Resolves a field through shared indices or the ordinary byte carrier's field ranges.
  Uint8List? _field(String name) {
    final snapshot = _snapshot;
    if (snapshot != null) {
      final child = snapshot.field(_node, name);
      return child == null ? null : snapshot.value(child);
    }
    if (_fields == null) {
      final fields = <String, Uint8List>{};
      final reader = _reader(_wire!);
      final count = reader.readMapLength();
      for (var index = 0; index < count; index++) {
        final key = reader.readString();
        if (fields.containsKey(key))
          throw FormatException('Duplicate Link field: $key');
        fields[key] = reader.readValueBytes() as Uint8List;
      }
      reader.expectDone();
      _fields = fields;
    }
    return _fields![name];
  }

  /// Decodes one getter on first access, preserving schema-required field errors.
  T read<T>(
    String name,
    T Function(CoreLinkValueReader reader) decode, {
    T Function()? missing,
  }) {
    if (_cache.containsKey(name)) return _cache[name] as T;
    final snapshot = _snapshot;
    final child = snapshot?.field(_node, name);
    final wire = snapshot == null ? _field(name) : null;
    if (child == null && wire == null) {
      if (missing == null) throw FormatException('Missing Link field: $name');
      final value = missing();
      _cache[name] = value;
      return value;
    }
    final reader = snapshot == null
        ? _reader(wire!)
        : snapshot.reader(child!, _factory);
    final value = decode(reader);
    reader.expectDone();
    _cache[name] = value;
    return value;
  }

  /// Returns one array element's range using its direct offset entry.
  Object element(int index) {
    RangeError.checkValidIndex(index, this, null, length);
    final snapshot = _snapshot;
    if (snapshot != null) return snapshot.value(snapshot.child(_node, index));
    if (_items == null) {
      final reader = _reader(_wire!);
      final count = reader.readArrayLength();
      _items = List.generate(
        count,
        (_) => reader.readValueBytes() as Uint8List,
        growable: false,
      );
      reader.expectDone();
    }
    return _items![index];
  }

  /// Uses direct node offsets when a list's producer already indexed its elements.
  CoreLinkValueReader _elementReader(int index) {
    final snapshot = _snapshot;
    return snapshot == null
        ? _reader(element(index))
        : snapshot.reader(snapshot.child(_node, index), _factory);
  }

  /// Decodes map keys only when callers actually enumerate them.
  Iterable<String> get keys sync* {
    final snapshot = _snapshot;
    if (snapshot != null) {
      for (var index = 0; index < length; index++) {
        yield _reader(
          snapshot.value(snapshot.child(_node, index * 2)),
        ).readString();
      }
    } else {
      _field('');
      yield* _fields!.keys;
    }
  }
}

/// Consumes one struct as a lightweight view over the received allocation.
CoreLinkStructView _readCoreLinkView(CoreLinkValueReader reader) {
  if (reader is _CoreLinkMessagePackReader) {
    final shared = reader._takeSharedValue();
    if (shared != null) return _readCoreLinkView(shared);
  }
  return reader is _IndexedReader
      ? reader.takeView()
      : CoreLinkStructView._wire(
          reader.readValueBytes() as Uint8List,
          reader is _CoreLinkMessagePackReader
              ? reader._embeddedStreamFactory
              : null,
        );
}

/// Consumes a schema struct while validating only its container metadata.
CoreLinkStructView readCoreLinkStruct(CoreLinkValueReader reader) {
  final view = _readCoreLinkView(reader);
  if (!view.isMap) throw const FormatException('Expected a Link structure');
  return view;
}

/// Creates a fixed-length list whose element models are constructed only on access.
List<T> readCoreLinkList<T>(
  CoreLinkValueReader reader,
  T Function(CoreLinkValueReader reader) decode,
) => _LazyLinkList<T>(_readCoreLinkView(reader), decode);

/// Decodes each map key and value using their independently generated schemas.
Map<K, V> readCoreLinkMap<K, V>(
  CoreLinkValueReader reader,
  K Function(CoreLinkValueReader reader) decodeKey,
  V Function(CoreLinkValueReader reader) decodeValue,
) {
  final length = reader.readMapLength();
  final result = <K, V>{};
  for (var index = 0; index < length; index++) {
    final key = decodeKey(reader);
    result[key] = decodeValue(reader);
  }
  return result;
}

class _LazyLinkList<T> extends ListBase<T> {
  /// Retains one list index and its schema decoder without constructing elements.
  factory _LazyLinkList(
    CoreLinkStructView view,
    T Function(CoreLinkValueReader reader) decode,
  ) {
    if (view.isMap) throw const FormatException('Expected a Link list');
    return _LazyLinkList.fromIndex(view.length, (index) {
      final reader = view._elementReader(index);
      final value = decode(reader);
      reader.expectDone();
      return value;
    });
  }

  /// Maps an existing offset-backed sequence without enumerating it.
  _LazyLinkList.fromIndex(this._length, this._read);
  final int _length;
  final T Function(int index) _read;
  final _values = <int, T>{};
  @override
  int get length => _length;
  @override
  set length(int value) =>
      throw UnsupportedError('Link lists have fixed length');

  /// Reads and caches only the requested element.
  @override
  T operator [](int index) {
    RangeError.checkValidIndex(index, this);
    return _values.putIfAbsent(index, () => _read(index));
  }

  /// Keeps caller edits local instead of mutating the immutable shared region.
  @override
  void operator []=(int index, T value) {
    RangeError.checkValidIndex(index, this);
    _values[index] = value;
  }
}

class _LazyLinkMap<K, V> extends MapBase<K, V> {
  /// Retains map fields and decoders while leaving values in shared memory.
  _LazyLinkMap(this.view, this.decodeValue) {
    if (!view.isMap) throw const FormatException('Expected a Link map');
  }
  final CoreLinkStructView view;
  final V Function(CoreLinkValueReader reader) decodeValue;
  Map<K, V>? _editable;
  @override
  int get length => _editable?.length ?? view.length;

  /// Checks the shared field index without enumerating or decoding values.
  @override
  bool containsKey(Object? key) =>
      _editable?.containsKey(key) ?? (key is String && view.containsField(key));

  /// Decodes and caches only the requested shared field.
  @override
  V? operator [](Object? key) {
    if (_editable != null) return _editable![key];
    if (key is! String) return null;
    return view.read<V?>(key, decodeValue, missing: () => null);
  }

  /// Enumerates keys without materializing values.
  @override
  Iterable<K> get keys => _editable?.keys ?? view.keys.cast<K>();

  /// Materializes an owned map only when a caller edits the received snapshot.
  Map<K, V> _write() =>
      _editable ??= {for (final key in keys) key: this[key] as V};

  /// Writes to a local copy while leaving shared pages immutable.
  @override
  void operator []=(K key, V value) => _write()[key] = value;

  /// Removes from an owned map without changing the producer's snapshot.
  @override
  V? remove(Object? key) => _write().remove(key);

  /// Clears the local value without reading the shared snapshot.
  @override
  void clear() => _editable = <K, V>{};
}
