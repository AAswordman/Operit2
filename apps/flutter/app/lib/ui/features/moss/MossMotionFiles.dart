// ignore_for_file: file_names
import 'dart:typed_data';

import 'package:archive/archive.dart';
import 'package:file_selector/file_selector.dart';

import 'MossAvatar.dart';

const _mib = 1024 * 1024;
const _maxPack = 128 * _mib;
const _maxEntries = 256;
const _video = {'mp4', 'webm'};
const _image = {'png', 'jpg', 'jpeg', 'gif', 'webp'};

/// A candidate is a passive asset. No preset instructions, fonts, code or
/// voice settings are interpreted. Only selected slots read the actual bytes.
class MossMotionFile {
  MossMotionFile._(this.name, this.length, this.read);
  final String name;
  final int length;
  final Future<Uint8List> Function() read;

  MossMotion? get suggested {
    final file = name.split('/').last.toLowerCase();
    return switch (file.substring(0, file.lastIndexOf('.'))) {
      'portrait' || 'cover' || 'avatar' => MossMotion.portrait,
      'idle' || 'alive_idle' || 'blink' => MossMotion.idle,
      'greeting' || 'hello' || 'wave' => MossMotion.greeting,
      'thinking' || 'think' || 'working' => MossMotion.thinking,
      'complete' || 'done' || 'happy' || 'nod' => MossMotion.complete,
      _ => null,
    };
  }
}

bool _media(String name) {
  final ext = name.split('.').last.toLowerCase();
  return name.contains('.') && (_video.contains(ext) || _image.contains(ext));
}

Future<Uint8List> _read(XFile file, int length) async {
  final bytes = Uint8List(length);
  var offset = 0;
  await for (final part in file.openRead()) {
    if (offset + part.length > length) throw const FormatException('Media size changed');
    bytes.setRange(offset, offset + part.length, part);
    offset += part.length;
  }
  if (offset != length) throw const FormatException('Incomplete media');
  return bytes;
}

/// Limit actual inflation as well as the size in the central directory.
class _MediaBuffer extends OutputMemoryStream {
  _MediaBuffer(this.cap) : super(size: cap);
  final int cap;
  void _check(int count) {
    if (count < 0 || length + count > cap) throw const FormatException('Invalid clip length');
  }
  @override
  void writeByte(int value) {
    _check(1);
    super.writeByte(value);
  }
  @override
  void writeBytes(List<int> bytes, {int? length}) {
    _check(length ?? bytes.length);
    super.writeBytes(bytes, length: length);
  }
  @override
  void writeStream(InputStream stream) {
    _check(stream.length);
    super.writeStream(stream);
  }
}

/// Read in place. ZIP paths are display names only and are never extracted.
Future<List<MossMotionFile>> mossMotionFiles(List<XFile> files) async {
  final result = <MossMotionFile>[];
  final names = <String>{};
  var total = 0;
  void add(String name, int size, Future<Uint8List> Function() read) {
    final ext = name.split('.').last.toLowerCase();
    final maximum = _video.contains(ext) ? 64 : 16;
    if (size <= 0 || size > maximum * _mib) {
      throw FormatException('Invalid media size (limit $maximum MiB) · $name');
    }
    if (name.length > 512 || name.contains(':') || name.contains(r'\') ||
        name.split('/').any((part) => part.isEmpty || part == '.' || part == '..') ||
        name.codeUnits.any((c) => c < 32) || !names.add(name.toLowerCase())) {
      throw const FormatException('Invalid or duplicate motion file name');
    }
    total += size;
    if (total > _maxPack) throw const FormatException('Motion pack exceeds 128 MiB');
    result.add(MossMotionFile._(name, size, read));
  }

  if (files.length > _maxEntries) throw const FormatException('Too many files');
  for (final file in files) {
    if (_media(file.name)) {
      final length = await file.length();
      add(file.name, length, () => _read(file, length));
    } else if (file.name.toLowerCase().endsWith('.zip')) {
      final length = await file.length();
      if (files.length != 1 || length <= 0 || length > _maxPack) {
        throw const FormatException('Select one ZIP up to 128 MiB');
      }
      final zip = ZipDirectory()..read(InputMemoryStream(await _read(file, length)));
      if (zip.fileHeaders.length > _maxEntries) throw const FormatException('Too many ZIP entries');
      for (final header in zip.fileHeaders) {
        final name = header.filename;
        if (!_media(name) || name.startsWith('__MACOSX/')) continue;
        final entry = header.file;
        if (entry == null || entry.filename != name ||
            ((entry.flags | header.generalPurposeBitFlag) & 1) != 0 ||
            (header.externalFileAttributes >> 16 & 0xf000) == 0xa000 ||
            !const {0, 8}.contains(header.compressionMethod) ||
            !const {CompressionType.none, CompressionType.deflate}.contains(entry.compressionMethod)) {
          throw const FormatException('Unsupported ZIP media entry');
        }
        add(name, header.uncompressedSize, () async {
          final output = _MediaBuffer(header.uncompressedSize);
          entry.decompress(output);
          final data = output.getBytes();
          if (data.length != header.uncompressedSize || getCrc32(data) != header.crc32) {
            throw FormatException('Incomplete motion file · $name');
          }
          return data;
        });
      }
    }
  }
  if (result.isEmpty) throw const FormatException('No supported images or videos');
  result.sort((a, b) => a.name.compareTo(b.name));
  return result;
}
