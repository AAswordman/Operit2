// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'MossMemoryCard.dart';
import 'MossMemoryControls.dart';

import '../../../core/proxy/generated/CoreProxyClients.g.dart';

typedef _Record = Map<String, Object?>;

String _label(BuildContext context, String zh, String en, String fr) =>
    switch (Localizations.localeOf(context).languageCode) {
      'zh' => zh,
      'fr' => fr,
      _ => en,
    };

String mossGrowthLabel(BuildContext context) =>
    _label(context, '成长记录', 'Growth history', 'Historique');

Future<void> openMossGrowth(
  BuildContext context,
  GeneratedCoreProxyClients clients, {
  String? path,
  VoidCallback? onRestored,
}) => Navigator.of(context, rootNavigator: true).push<void>(
  MaterialPageRoute<void>(
    builder: (_) =>
        MossGrowthPage(clients: clients, path: path, onRestored: onRestored),
  ),
);

Future<_Record> _request(
  GeneratedCoreProxyClients clients,
  _Record command,
) async {
  final reply = await clients.chatRuntimeHolderMain.manageMossMemory(
    targetNodeId: await clients.serverCoreNodeRouter.localNodeId(),
    command: command,
  );
  return _Record.from(reply as Map);
}

String _title(BuildContext context, String path) => path == 'persona'
    ? _label(context, '人设', 'Persona', 'Personnalité')
    : path.substring('skills/'.length);

String _action(BuildContext context, _Record row) => switch (row['action']) {
  'add' => _label(context, '新增', 'Added', 'Ajout'),
  'update' => _label(context, '修改', 'Edited', 'Modification'),
  'remove' => _label(context, '停止记录', 'Removed from Git tip', 'Retrait'),
  'restore' => _label(context, '回滚', 'Restored', 'Restauration'),
  _ => throw StateError('Unknown growth action'),
};

String mossMemorySourceLabel(
  BuildContext context,
  Object? source,
) => switch (source) {
  'user' => _label(context, '手动编辑', 'Edited by you', 'Modification manuelle'),
  'moss' => _label(
    context,
    '对话中由 Moss 写入',
    'Saved in chat',
    'Enregistré en discussion',
  ),
  'explicit' => _label(
    context,
    '明确偏好',
    'Explicit preference',
    'Préférence explicite',
  ),
  'approved' => _label(
    context,
    '用户确认',
    'Confirmed by you',
    'Confirmé par vous',
  ),
  'learned' => _label(context, '自动学习', 'Learned', 'Apprentissage'),
  'replica' => _label(context, '本机收录', 'Recorded locally', 'Enregistré ici'),
  _ => _label(context, '来源未记录', 'Origin unavailable', 'Origine inconnue'),
};

String _source(BuildContext context, _Record row) {
  final origin = row['origin'];
  return [
    if (origin != null) mossMemorySourceLabel(context, origin),
    if (origin == null || row['source'] == 'replica')
      mossMemorySourceLabel(context, row['source']),
    if (row['conflict'] == true)
      _label(context, '版本冲突', 'Conflicting versions', 'Conflit de versions'),
  ].join(' · ');
}

String _time(BuildContext context, _Record row) {
  final stamp = DateTime.fromMillisecondsSinceEpoch(row['at'] as int);
  final locale = MaterialLocalizations.of(context);
  return '${locale.formatMediumDate(stamp)} ${locale.formatTimeOfDay(TimeOfDay.fromDateTime(stamp))}';
}

class MossGrowthPage extends StatefulWidget {
  const MossGrowthPage({
    super.key,
    required this.clients,
    this.path,
    this.onRestored,
  });
  final GeneratedCoreProxyClients clients;
  final String? path;
  final VoidCallback? onRestored;

  @override
  State<MossGrowthPage> createState() => _MossGrowthPageState();
}

class _MossGrowthPageState extends State<MossGrowthPage> {
  final _records = <_Record>[];
  String? _category;
  bool _busy = false;
  bool _more = false;
  Object? _error;
  String tr(String zh, String en, String fr) => _label(context, zh, en, fr);

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load({bool append = false}) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
      if (!append) {
        _records.clear();
        _more = false;
      }
    });
    try {
      final result = await _request(widget.clients, {
        'kind': 'growth',
        if (_category != null) 'category': _category,
        if (widget.path != null) 'path': widget.path,
        'offset': _records.length,
      });
      if (!mounted) return;
      final ids = _records.map((row) => row['id']).toSet();
      for (final record in (result['records'] as List).cast<Map>()) {
        if (ids.add(record['id'])) _records.add(_Record.from(record));
      }
      _more = result['more'] == true;
    } catch (error) {
      _error = error;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _open(_Record row) async {
    final restored = await Navigator.of(context).push<bool>(
      MaterialPageRoute<bool>(
        builder: (_) => _RevisionPage(clients: widget.clients, row: row),
      ),
    );
    if (!mounted || restored != true) return;
    widget.onRestored?.call();
    ScaffoldMessenger.of(context).showSnackBar(
      SnackBar(
        content: Text(
          tr(
            '已回滚此项，其他内容保持不变。',
            'Only this item was restored.',
            'Seul cet élément a été restauré.',
          ),
        ),
      ),
    );
    await _load();
  }

  Widget _recordCard(_Record row) {
    final path = row['path'] as String;
    final persona = path == 'persona';
    return MossMemoryCard(
      key: ValueKey<String>(row['id'] as String),
      icon: persona ? Icons.face_outlined : Icons.auto_awesome_outlined,
      artwork: persona ? MemoryArtwork.persona : MemoryArtwork.skills,
      collection: persona
          ? tr('人设', 'Persona', 'Personnalité')
          : tr('技能', 'Skills', 'Compétences'),
      title: _title(context, path),
      note: _source(context, row),
      status: _action(context, row),
      timestamp: _time(context, row),
      alert: row['conflict'] == true || row['action'] == 'remove',
      onTap: _busy ? null : () => _open(row),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final path = widget.path;
    return Scaffold(
      backgroundColor: MemoryInk.of(context).base,
      appBar: MemoryBar(
        title: Text(mossGrowthLabel(context)),
        actions: [
          MemoryTool(
            tooltip: tr('刷新', 'Refresh', 'Actualiser'),
            onPressed: _busy ? null : () => _load(),
            icon: const Icon(Icons.refresh),
          ),
        ],
      ),
      body: MemoryLandscape(
        child: SafeArea(
          child: Center(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 1080),
              child: Padding(
                padding: const EdgeInsets.fromLTRB(16, 8, 16, 0),
                child: CustomScrollView(
                  slivers: [
                    SliverToBoxAdapter(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [
                          MemoryPanel(
                            margin: EdgeInsets.zero,

                            child: Padding(
                              padding: const EdgeInsets.all(16),
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: [
                                  Row(
                                    children: [
                                      Icon(
                                        Icons.history,
                                        color: MemoryInk.of(context).gold,
                                      ),
                                      const SizedBox(width: 10),
                                      Expanded(
                                        child: Text(
                                          path == null
                                              ? tr(
                                                  '本机 Git 历史',
                                                  'Local Git history',
                                                  'Historique Git local',
                                                )
                                              : _title(context, path),
                                          style: theme.textTheme.titleMedium,
                                        ),
                                      ),
                                    ],
                                  ),
                                  const SizedBox(height: 8),
                                  Text(
                                    tr(
                                      'Space 同步当前记忆。本机 Git 只记录非敏感人设和已确认的共享技能。删除或转为私有后仍保留旧版本。',
                                      'Space syncs memory. Local Git tracks non-sensitive personas and confirmed shared skills. Older versions remain after removal or a switch to private use.',
                                      'Space synchronise la mémoire. Git conserve localement la personnalité non sensible et les compétences partagées confirmées, même après retrait.',
                                    ),
                                    style: theme.textTheme.bodyMedium,
                                  ),
                                ],
                              ),
                            ),
                          ),
                          if (path == null) ...[
                            const SizedBox(height: 12),
                            Wrap(
                              spacing: 8,
                              children: [
                                for (final option in <String?, String>{
                                  null: tr('全部', 'All', 'Tout'),
                                  'persona': tr(
                                    '人设',
                                    'Persona',
                                    'Personnalité',
                                  ),
                                  'skills': tr('技能', 'Skills', 'Compétences'),
                                }.entries)
                                  MemoryChoice(
                                    label: Text(option.value),
                                    selected: option.key == _category,
                                    onSelected: _busy
                                        ? null
                                        : (_) {
                                            if (_category == option.key) return;
                                            _category = option.key;
                                            _load();
                                          },
                                  ),
                              ],
                            ),
                          ],
                          const SizedBox(height: 12),
                          if (_busy) const MemoryProgress(),
                          if (_error != null) ...[
                            SelectableText(
                              '$_error',
                              style: TextStyle(
                                color: MemoryInk.of(context).danger,
                              ),
                            ),
                            MemoryPill(
                              onPressed: () => _load(),
                              child: Text(tr('重试', 'Retry', 'Réessayer')),
                            ),
                          ],
                          if (_records.isEmpty && !_busy && _error == null)
                            Padding(
                              padding: const EdgeInsets.symmetric(vertical: 48),
                              child: Text(
                                tr(
                                  '暂无记录。保存人设或确认共享技能后，版本会出现在这里。',
                                  'Save a persona or confirm a shared skill to start its history.',
                                  'Enregistrez une personnalité ou confirmez une compétence partagée pour commencer.',
                                ),
                                textAlign: TextAlign.center,
                              ),
                            ),
                        ],
                      ),
                    ),
                    MemoryDeck(
                      count: _records.length,
                      itemBuilder: (_, index) => _recordCard(_records[index]),
                    ),
                    if (_more)
                      SliverToBoxAdapter(
                        child: Center(
                          child: MemoryPill(
                            onPressed: _busy ? null : () => _load(append: true),
                            child: Text(
                              tr('加载更多', 'Load more', 'Afficher plus'),
                            ),
                          ),
                        ),
                      ),
                    const SliverToBoxAdapter(child: SizedBox(height: 40)),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _RevisionPage extends StatefulWidget {
  const _RevisionPage({required this.clients, required this.row});
  final GeneratedCoreProxyClients clients;
  final _Record row;

  @override
  State<_RevisionPage> createState() => _RevisionPageState();
}

class _RevisionPageState extends State<_RevisionPage> {
  _Record? _detail;
  bool _busy = false;
  Object? _error;
  String get _path => widget.row['path'] as String;
  String tr(String zh, String en, String fr) => _label(context, zh, en, fr);

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    setState(() {
      _busy = true;
      _error = null;
      _detail = null;
    });
    try {
      _detail = await _request(widget.clients, {
        'kind': 'revision',
        'id': widget.row['id'],
        'path': _path,
      });
    } catch (error) {
      _error = error;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Future<void> _restore(bool before) async {
    final detail = _detail!;
    final target = detail[before ? 'before' : 'after'] as String?;
    final yes = await showDialog<bool>(
      context: context,
      builder: (context) => MemoryDialog(
        title: Text(
          tr(
            '只回滚这一项？',
            'Restore just this item?',
            'Restaurer cet élément seul ?',
          ),
        ),
        content: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                _title(context, _path),
                style: Theme.of(context).textTheme.titleMedium,
              ),
              const SizedBox(height: 8),
              Text(tr('当前内容', 'Current text', 'Texte actuel')),
              _text(detail['current'] as String?),
              const Divider(),
              Text(
                target == null
                    ? tr(
                        '将移除此项。',
                        'This item will be removed.',
                        'Cet élément sera supprimé.',
                      )
                    : tr('恢复为', 'Restore to', 'Restaurer vers'),
              ),
              if (target != null) _text(target),
              const SizedBox(height: 12),
              Text(
                tr(
                  '会创建一个新版本，当前内容通过 Space 同步。',
                  'Creates a new version and syncs the resulting content through Space.',
                  'Une nouvelle version sera créée et synchronisée via Space.',
                ),
              ),
            ],
          ),
        ),
        actions: [
          MemoryPill(
            onPressed: () => Navigator.pop(context, false),
            child: Text(MaterialLocalizations.of(context).cancelButtonLabel),
          ),
          MemoryPill(
            primary: true,
            onPressed: () => Navigator.pop(context, true),
            child: Text(tr('确认回滚', 'Confirm restore', 'Confirmer')),
          ),
        ],
      ),
    );
    if (yes != true || !mounted) return;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      await _request(widget.clients, {
        'kind': 'restore',
        'path': _path,
        'id': detail['id'],
        'version': detail['version'],
        'before': before,
      });
      if (mounted) Navigator.pop(context, true);
    } catch (error) {
      if (mounted) {
        setState(() {
          _error = error;
          _busy = false;
          _detail = null;
        });
      }
    }
  }

  Widget _text(String? value) =>
      SelectableText(value ?? tr('无内容', 'No entry', 'Aucune entrée'));

  Widget _version(_Record detail, bool before) {
    final theme = Theme.of(context);
    final value = detail[before ? 'before' : 'after'] as String?;
    final current = detail['current'] == value;
    final color = before
        ? MemoryInk.of(context).danger
        : MemoryInk.of(context).gold;
    return MemoryPanel(
      margin: const EdgeInsets.only(bottom: 14),
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Icon(
                  before
                      ? Icons.remove_circle_outline
                      : Icons.add_circle_outline,
                  color: color,
                ),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    before
                        ? tr('改动前', 'Before', 'Avant')
                        : tr('改动后', 'After', 'Après'),
                    style: theme.textTheme.titleMedium,
                  ),
                ),
                if (current && detail['locked'] != true)
                  Text(
                    tr('当前版本', 'Current', 'Actuelle'),
                    style: theme.textTheme.labelMedium,
                  ),
              ],
            ),
            const SizedBox(height: 12),
            if (value == null)
              _text(null)
            else
              MossGrowthDiff(
                value: value,
                other: detail[before ? 'after' : 'before'] as String?,
                color: color,
              ),
            if (!current && detail['locked'] != true)
              Align(
                alignment: AlignmentDirectional.centerEnd,
                child: MemoryPill.icon(
                  onPressed: _busy ? null : () => _restore(before),
                  icon: const Icon(Icons.restore),
                  label: Text(
                    value == null
                        ? tr(
                            '移除此项',
                            'Remove this item',
                            'Supprimer cet élément',
                          )
                        : tr(
                            '恢复此版本',
                            'Restore this version',
                            'Restaurer cette version',
                          ),
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final row = widget.row;
    return Scaffold(
      backgroundColor: MemoryInk.of(context).base,
      appBar: MemoryBar(
        title: Text(_title(context, _path)),
        actions: [
          MemoryTool(
            onPressed: _busy ? null : _load,
            icon: const Icon(Icons.refresh),
            tooltip: tr('刷新', 'Refresh', 'Actualiser'),
          ),
        ],
      ),
      body: MemoryLandscape(
        child: SafeArea(
          child: Center(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 760),
              child: ListView(
                padding: const EdgeInsets.all(16),
                children: [
                  Text(
                    '${_action(context, row)} · ${_source(context, row)} · ${_time(context, row)}',
                    style: theme.textTheme.titleMedium,
                  ),
                  const SizedBox(height: 6),
                  SelectableText(
                    'Git ${(row['id'] as String).substring(0, 12)}',
                    style: theme.textTheme.labelMedium,
                  ),
                  const SizedBox(height: 18),
                  if (_busy) const MemoryProgress(),
                  if (_error != null) ...[
                    SelectableText(
                      '$_error',
                      style: TextStyle(color: MemoryInk.of(context).danger),
                    ),
                    MemoryPill(
                      onPressed: _load,
                      child: Text(
                        tr(
                          '刷新后再试',
                          'Refresh and retry',
                          'Actualiser et réessayer',
                        ),
                      ),
                    ),
                  ],
                  if (_detail case final detail?) ...[
                    if (detail['memoryVersion'] case final int version)
                      SelectableText(
                        tr(
                          '本机收录的 Space 版本 $version',
                          'Space version recorded here $version',
                          'Version Space enregistrée ici $version',
                        ),
                      ),
                    if (detail['authoredAt'] case final int time)
                      Text(
                        '${tr('内容写入时间', 'Authored', 'Rédigé le')} ${_time(context, {'at': time})}',
                      ),
                    if (detail['version'] case final int version)
                      Text(
                        detail['current'] == null
                            ? tr('已移除', 'Currently removed', 'Retiré')
                            : tr(
                                '当前 Space 版本 $version',
                                'Current Space version $version',
                                'Version Space actuelle $version',
                              ),
                      ),
                    if (detail['conflict'] == true)
                      Text(
                        tr(
                          '同一路径有多个版本。请先在长期记忆中比较并选择。',
                          'Compare conflicting versions in Memory before restoring.',
                          'Comparez les versions en conflit dans Mémoire avant la restauration.',
                        ),
                        style: TextStyle(color: MemoryInk.of(context).danger),
                      )
                    else if (detail['pendingConfirmation'] == true)
                      Text(
                        tr(
                          '请先在「相处方式」中处理人设草稿。',
                          'Review the persona draft in Working together first.',
                          'Examinez le brouillon de personnalité dans Collaborer avec MOSS.',
                        ),
                      )
                    else if (detail['locked'] == true)
                      Padding(
                        padding: const EdgeInsets.only(bottom: 16),
                        child: Text(
                          tr(
                            '此项包含私人内容或尚未确认。请先在长期记忆中检查，当前内容不会被覆盖。',
                            'This item is private or pending review. Check Memory before restoring it.',
                            'Cet élément est privé ou en attente. Vérifiez la mémoire avant toute restauration.',
                          ),
                        ),
                      ),
                    _version(detail, true),
                    _version(detail, false),
                  ],
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

/// Highlight the changed span without splitting a grapheme cluster.
class MossGrowthDiff extends StatelessWidget {
  const MossGrowthDiff({
    super.key,
    required this.value,
    required this.other,
    required this.color,
  });
  final String value;
  final String? other;
  final Color color;

  @override
  Widget build(BuildContext context) {
    final text = value.characters.toList();
    final peer = (other ?? '').characters.toList();
    var start = 0;
    var end = 0;
    while (start < text.length &&
        start < peer.length &&
        text[start] == peer[start]) {
      start++;
    }
    while (end < text.length - start &&
        end < peer.length - start &&
        text[text.length - 1 - end] == peer[peer.length - 1 - end]) {
      end++;
    }
    return SelectableText.rich(
      TextSpan(
        style: Theme.of(context).textTheme.bodyLarge,
        children: [
          TextSpan(text: text.take(start).join()),
          TextSpan(
            text: text.sublist(start, text.length - end).join(),
            style: TextStyle(backgroundColor: color.withValues(alpha: .16)),
          ),
          TextSpan(text: text.skip(text.length - end).join()),
        ],
      ),
    );
  }
}
