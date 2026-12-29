// ignore_for_file: file_names
import '../../../core/proxy/generated/CoreProxyClients.g.dart';

typedef CodexThread = ({
  String id,
  String title,
  String project,
  int updatedAt,
});
typedef CodexLine = ({String role, String text, int tokens});
typedef CodexTurn = ({
  String id,
  String status,
  bool compacted,
  List<CodexLine> lines,
});

class CodexHistory {
  const CodexHistory(this.clients, this.local);
  final GeneratedCoreProxyClients clients;
  final String local;

  Future<Map> read(
    String node,
    String action, {
    String? account,
    String? cursor,
    String? thread,
    bool archived = false,
  }) async {
    if (local != await clients.serverCoreNodeRouter.localNodeId()) {
      throw StateError('Device changed');
    }
    final raw = await clients.chatRuntimeHolderMain.manageMossNodeSettings(
      command: {
        'kind': 'codex_history',
        'nodeId': node,
        'action': action,
        if (archived) 'archived': true,
        'cursor': ?cursor,
        'account': ?account,
        'thread': ?thread,
      },
    );
    if (local != await clients.serverCoreNodeRouter.localNodeId() ||
        raw is! Map ||
        raw['kind'] != 'codex_history' ||
        raw['caller'] != local ||
        raw['nodeId'] != node ||
        raw['action'] != action ||
        raw['archived'] != archived ||
        raw['thread'] != thread ||
        (account != null && raw['account'] != account)) {
      throw const FormatException('Invalid session receipt');
    }
    if (action == 'list' || action == 'turns') {
      final page = raw['page'];
      if (raw['account'] is! String ||
          (raw['account'] as String).length != 64 ||
          page is! Map ||
          page['items'] is! List ||
          (page['items'] as List).length > (thread == null ? 16 : 4) ||
          (page['next'] != null &&
              (page['next'] is! String ||
                  page['next'] == cursor ||
                  (page['next'] as String).isEmpty))) {
        throw const FormatException('Invalid Codex page');
      }
    }
    return raw;
  }

  static CodexThread thread(Object? row) {
    if (row case {
      'id': final String id,
      'title': final String title,
      'updatedAt': final int updated,
      'project': final String? project,
    } when id.isNotEmpty && updated >= 0 && updated <= 8640000000000000) {
      return (id: id, title: title, project: project ?? '', updatedAt: updated);
    }
    throw const FormatException('Invalid thread');
  }

  static CodexTurn turn(Object? row) {
    if (row case {
      'id': final String id,
      'status': final String status,
      'compacted': final bool compacted,
      'lines': final List raw,
    } when id.isNotEmpty && raw.length <= 256) {
      final lines = <CodexLine>[];
      for (final item in raw) {
        if (item case {
          'role': final String role,
          'text': final String text,
          'tokens': final int tokens,
        } when (role == 'user' || role == 'assistant') && tokens > 0) {
          lines.add((role: role, text: text, tokens: tokens));
        } else {
          throw const FormatException('Invalid message');
        }
      }
      return (id: id, status: status, compacted: compacted, lines: lines);
    }
    throw const FormatException('Invalid turn');
  }
}

typedef CodexExcerpt = ({String id, String role, String text});

/// Local, reversible display projection. Never send raw history to a model.
/// Keep the starting request and most recent directions and conclusions.
/// Excerpts only. Ellipses mark omitted spans within a message.
List<CodexExcerpt> codexDigest(List<CodexTurn> newestFirst) {
  final source = <CodexExcerpt>[
    for (final turn in newestFirst.reversed)
      for (final line in turn.lines)
        (id: turn.id, role: line.role, text: line.text.trim()),
  ];
  final first = source.indexWhere((e) => e.role == 'user');
  final keep = <int>{if (first >= 0) first};
  var questions = 0;
  var answers = 0;
  for (var i = source.length - 1; i >= 0; i--) {
    if (source[i].role == 'user') {
      if (questions++ < 5) keep.add(i);
    } else if (answers++ < 5) {
      keep.add(i);
    }
  }
  final indices = keep.toList()..sort();
  return [
    for (final i in indices)
      (
        id: source[i].id,
        role: source[i].role,
        text: _excerpt(source[i].text, source[i].role == 'user' ? 110 : 220),
      ),
  ];
}

String _excerpt(String text, int budget) {
  final runes = text.runes.toList(growable: false);
  if (runes.length <= budget) return text;
  final head = budget ~/ 2;
  final tail = budget ~/ 4;
  final middle = String.fromCharCodes(runes, head, runes.length - tail);
  final signal = RegExp(
    r'失败|仍需|未完成|阻塞|待验证|待办|禁止|必须|不能|不要|注意|fail(ed|ure)?|blocked|pending|must|TODO',
    caseSensitive: false,
  ).firstMatch(middle);
  if (signal == null) {
    return '${String.fromCharCodes(runes, 0, budget - tail - 1)}…${String.fromCharCodes(runes, runes.length - tail)}';
  }
  final before = middle.substring(0, signal.start).runes.length;
  final start = head + (before > 12 ? before - 12 : 0);
  final end = (start + budget - head - tail - 2).clamp(
    start,
    runes.length - tail,
  );
  return '${String.fromCharCodes(runes, 0, head)}…${String.fromCharCodes(runes, start, end)}…${String.fromCharCodes(runes, runes.length - tail)}';
}
