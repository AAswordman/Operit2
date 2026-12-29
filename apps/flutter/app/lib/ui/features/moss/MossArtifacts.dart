// ignore_for_file: file_names

import 'dart:convert';
import 'dart:typed_data';

import 'package:crypto/crypto.dart';
import 'package:mime/mime.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;

const mossArtifactsKey = 'host.moss.artifacts';

/// A modern turn can have zero eligible outputs (including a denied write).
/// Never promote a path in its summary to a legacy file reference.
bool mossUsesArtifactReferences(core.ChatMessage message) {
  final extensions = message.pluginExtensions;
  final schedule = extensions['host.moss.schedule'];
  return extensions.containsKey(mossArtifactsKey) ||
      extensions.containsKey('host.moss.turn') ||
      extensions.containsKey('host.moss.usage') ||
      extensions.containsKey('host.moss.receipt') ||
      schedule is Map && (schedule.containsKey('attempt') || schedule['plan'] == true);
}

/// This is a binding check, not an access token. Core still authorizes reads.
String mossArtifactId(String worker, String path) =>
    sha256.convert(utf8.encode('$worker\u0000$path')).toString();

bool _validWorker(String id) =>
    id.length > 1 && id.length <= 320 && id.runes.length <= 160 &&
    !id.contains(RegExp(r'[:/\\\s\x00-\x1f\x7f]')) &&
    !const {'http', 'https', 'file', 'content', 'vfs', 'operit-vfs', 'data', 'blob', 'media'}
        .contains(id.toLowerCase());

class _DigestResult implements Sink<Digest> {
  late Digest value;

  @override
  void add(Digest data) => value = data;

  @override
  void close() {}
}

const _outputRoot = '/operitapp/outputs/';
final _outputPattern = RegExp(
  r'''(?:^|[\s\x60(<"'\[：:，。])(/operitapp/outputs/[a-zA-Z0-9_-]+/[^\s\x60<>"'?#\\()\[\]，。；：]+?\.[A-Za-z0-9]{1,12})(?=$|[\s\x60)>"'\]，。；：,;!！])''',
  multiLine: true,
);
final _quotedOutput = RegExp(
  r'''\x60(/operitapp/outputs/[^\x60\r\n]+\.[a-zA-Z0-9]{1,12})\x60''',
);
final _angleOutput = RegExp(
  r'''<(/operitapp/outputs/[^<>\r\n]+\.[a-zA-Z0-9]{1,12})>''',
);

bool isMossOutputPath(String path) {
  if (!path.startsWith(_outputRoot) ||
      path.length > 1024 || utf8.encode(path).length > 1024 ||
      path.endsWith('.operit-ref.json') ||
      path.contains(RegExp(r'[%\\?#:<>"|*\x00-\x1f\x7f]'))) {
    return false;
  }
  final segments = path.substring(_outputRoot.length).split('/');
  return segments.length >= 2 &&
      segments.every((part) => part.trim() == part &&
          part.isNotEmpty && part != '.operit' && !part.endsWith('.'));
}

/// Historical replies can name a report in a Markdown link, inline code or plain text.
List<String> mossOutputPaths(String text) {
  final paths = <String>{};
  final matches = [
    ..._quotedOutput.allMatches(text).take(8),
    ..._angleOutput.allMatches(text).take(8),
    ..._outputPattern.allMatches(text).take(16),
  ]..sort((a, b) => a.start.compareTo(b.start));
  for (final match in matches) {
    final path = match[1]!;
    if (isMossOutputPath(path)) paths.add(path);
    if (paths.length == 8) break;
  }
  return paths.toList(growable: false);
}

/// A saved reference belongs to one producer and one version of a file.
/// Historical messages only carried a path and optional routing context.
class MossArtifact {
  const MossArtifact._({
    required this.path,
    required this.worker,
    required this.mime,
    this.artifactId,
    this.version,
    this.bytes,
    this.localOnly = false,
  });

  final String path;
  final String? worker;
  final String mime;
  final String? artifactId;
  final String? version;
  final int? bytes;
  final bool localOnly;

  String get name => path.split('/').last;
  bool get image => mime.startsWith('image/');

  /// A path can be overwritten between delivery and display, even with
  /// another file of the very same length. Hash only on explicit access.
  Future<bool> matchesVersion(Uint8List data, {bool Function()? active}) async {
    if (version == null) return true;
    if (data.length != bytes) return false;
    const chunk = 256 * 1024;
    if (data.length <= chunk) return sha256.convert(data).toString() == version;
    // Slice the original buffer in place. Do not copy the entire bridge
    // response into another isolate or retain it in the chat row.
    final result = _DigestResult();
    final input = sha256.startChunkedConversion(result);
    try {
      for (var start = 0; start < data.length; start += chunk) {
        if (start != 0) await Future<void>.delayed(Duration.zero);
        if (active != null && !active()) return false;
        final end = start + chunk < data.length ? start + chunk : data.length;
        input.add(Uint8List.sublistView(data, start, end));
      }
    } finally {
      input.close();
    }
    return result.value.toString() == version;
  }
  static final _version = RegExp(r'^[0-9a-f]{64}$');

  static MossArtifact _historical(String path, String? worker) =>
      MossArtifact._(
        path: path,
        worker: worker,
        mime: lookupMimeType(path) ?? 'application/octet-stream',
      );

  static MossArtifact? _read(Object? raw) {
    if (raw case {
      'artifactId': String id,
      'path': String path,
      'worker': String worker,
      'name': String name,
      'mime': String mime,
      'version': String version,
      'bytes': int bytes,
    }) {
      if (!isMossOutputPath(path) ||
          name != path.split('/').last ||
          !_validWorker(worker) ||
          id != mossArtifactId(worker, path) ||
          !_version.hasMatch(version) ||
          !_mediaType.hasMatch(mime) ||
          bytes < 0) {
        return null;
      }
      return MossArtifact._(
        localOnly: raw['localOnly'] == true,
        artifactId: id,
        path: path,
        worker: worker,
        mime: mime.toLowerCase(),
        version: version,
        bytes: bytes,
      );
    }
    return null;
  }

  static final _mediaType = RegExp(r'^[a-zA-Z0-9!#$&^_.+-]+/[a-zA-Z0-9!#$&^_.+-]+$');
}

typedef MossArtifacts = ({List<MossArtifact> items, bool invalid});

/// Shared by the conversation and the results page. A malformed envelope
/// cannot be interpreted as a link in Markdown.
MossArtifacts mossArtifactEnvelope(Object? envelope){
  final items = <MossArtifact>[];
  var invalid = false;
    if (envelope case {'items': List entries}) {
      // Core binds each output to its producer. A schedule or turn may be
      // coordinated by another node, including outside a multi-step plan.
      final ids = <(String?, String?, String?)>{};
      final sources = <(String?, String, String?)>{};
      for (final raw in entries) {
        final file = MossArtifact._read(raw);
        if (file == null) {
          invalid = true;
          continue;
        }
        if (ids.add((file.worker, file.artifactId, file.version)) &&
            sources.add((file.worker, file.path, file.version))) {
          items.add(file);
        }
      }
    } else {
      invalid = true;
    }

  return (items: items, invalid: invalid);
}

/// Namespace presence selects the persisted contract, including an empty list.
/// An invalid item cannot cause the prose to be interpreted as file authority.
MossArtifacts mossArtifactsForMessage(core.ChatMessage message) {
  final extensions = message.pluginExtensions;
  final items = <MossArtifact>[];
  if (mossUsesArtifactReferences(message)) {
    if (!extensions.containsKey(mossArtifactsKey)) {
      return (items: items, invalid: false);
    }
    final envelope = extensions[mossArtifactsKey];
    // Never infer the file's owner from a live browser tab. The screenshot
    // can be captured on a different device than its verified file.
    return mossArtifactEnvelope(envelope);
  }

  var invalid = false;
  final parts = message.parts
      .where((p) => p.kind == core.MessagePartKind.markdown)
      .toList()
    ..sort((a, b) => a.sequence.compareTo(b.sequence));
  final paths = <String>{};
  for (final part in parts) {
    final worker = switch (extensions['host.moss.schedule']) {
      {'worker': String id} when id.isNotEmpty => id,
      _ => part.attributes['file_node_id'],
    };
    if (worker != null && !_validWorker(worker)) {
      invalid = true;
      continue;
    }
    for (final path in mossOutputPaths(part.content)) {
      if (paths.add(path)) items.add(MossArtifact._historical(path, worker));
      if (paths.length == 8) break;
    }
    if (paths.length == 8) break;
  }
  if (extensions['host.moss.browser'] case {
    'screenshot': String path,
    'nodeId': String node,
  } when isMossOutputPath(path) && _validWorker(node)) {
    // The tab's node identifies the live browser only. Old screenshots
    // that do not carry a file owner may use a local copy, never that tab
    // as an inferred remote file service.
    if (paths.add(path)) {
      final schedule = extensions['host.moss.schedule'];
      final worker = schedule is Map ? schedule['worker'] : null;
      if (worker == null || worker is String && _validWorker(worker)) {
        items.add(MossArtifact._historical(path, worker as String?));
      } else {
        invalid = true;
      }
    }
  }
  return (items: items, invalid: invalid);
}

// Protect fenced samples and inline code before considering image syntax.
// Only absolute output destinations participate. Other images retain their
// own URL, file scope and rendering semantics.
final _inlineOutput = RegExp(
  r'''(^[ \t]{0,3}(\x60{3,}|~{3,})[^\n]*\n[\s\S]*?(?:^[ \t]{0,3}\2[ \t]*\r?$|(?![\s\S])))'''
  r'''|(?<!\\)(\x60+)[^\x60\r\n]*\3'''
  r'''|(?<!\\)(!?)\[((?:\\.|[^\]\\\r\n])*)\]\(\s*(?:<(/operitapp/outputs/[^<>\r\n]+)>|(/operitapp/outputs/[^\s<>]+?))(?:[ \t]+(?:"[^"\r\n]*"|'[^'\r\n]*'))?\s*\)''',
  multiLine: true,
);

/// Projects ordered parts without mutating replay buffers, tool data or history.
List<core.MessagePart> mossOutputParts(
  List<core.MessagePart> ordered, {
  bool structured = false,
  Set<String> cardFiles = const {},
  Set<String> shorten = const {},
}) {
  final seen = {...cardFiles};
  String shortenPaths(String text) {
    for (final path in shorten) {
      if (!text.contains(path)) continue;
      text = text.replaceAll(
        RegExp(r'(?<![\w:/(<])' + RegExp.escape(path) + r'(?![\w/])'),
        path.split('/').last,
      );
    }
    return text;
  }

  return ordered.map((part) {
    if (part.kind != core.MessagePartKind.markdown ||
        !part.content.contains(_outputRoot)) {
      return part;
    }
    final content = part.content.splitMapJoin(
      _inlineOutput,
      onMatch: (match) {
        if (match[1] != null) return match[0]!;
        if (match[3] != null) return shortenPaths(match[0]!);
        final path = match[6] ?? match[7]!;
        if (!isMossOutputPath(path)) return match[5]!;
        // A path-only link could reopen a later revision. Keep its caption
        // and leave access to the card that checks the delivered digest.
        if (structured) {
          if (match[4] == '!' && cardFiles.contains(path)) return '';
          final caption = match[5]!;
          return caption.isEmpty ? path.split('/').last : shortenPaths(caption);
        }
        if (match[4] != '!') return match[0]!;
        if (!cardFiles.contains(path) && lookupMimeType(path)?.startsWith('image/') != true) {
          return match[0]!;
        }
        return seen.add(path) ? match[0]! : '';
      },
      onNonMatch: shortenPaths,
    );
    if (content == part.content) return part;
    return core.MessagePart(
      partId: part.partId,
      sequence: part.sequence,
      kind: part.kind,
      content: content.trim().isEmpty ? '' : content,
      toolCallId: part.toolCallId,
      toolName: part.toolName,
      attributes: part.attributes,
      arguments: part.arguments,
      providerData: part.providerData,
      incomplete: part.incomplete,
    );
  }).toList(growable: false);
}
