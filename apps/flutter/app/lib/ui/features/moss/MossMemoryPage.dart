// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_svg/flutter_svg.dart';

import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../common/contributions/EmbeddedPluginSurfaceCatalog.dart';
import '../packages/screens/ToolPkgUiLauncherScreen.dart';
import 'MossGrowthPage.dart';
import 'MossMemoryControls.dart';
import 'MossMemoryCard.dart';
import 'MossMemoryConstellation.dart';
import 'MossMemoryTree.dart';
import 'MossPress.dart';
import 'MossScheduleDialog.dart';
import 'MossSetup.dart';

part 'MossMemoryLibrary.dart';
part 'MossMemorySheet.dart';
part 'MossMemorySheetChrome.dart';
part 'MossMemoryPrompts.dart';
part 'MossMemoryViews.dart';

typedef _Record = Map<String, Object?>;

String _label(BuildContext context, String zh, String en, String fr) =>
    switch (Localizations.localeOf(context).languageCode) {
      'zh' => zh,
      'fr' => fr,
      _ => en,
    };

String mossMemoryLabel(BuildContext context) =>
    _label(context, '长期记忆', 'Memory', 'Mémoire');

Future<void> openMossMemory(
  BuildContext context,
  GeneratedCoreProxyClients clients,
) => Navigator.of(context, rootNavigator: true).push<void>(
  MaterialPageRoute<void>(builder: (_) => MossMemoryPage(clients: clients)),
);

const _folders = {
  'human': ('关于我', 'About me', 'À mon sujet'),
  'relationship': ('相处方式', 'Relationship', 'Relation'),
  'experiences': ('经验', 'Lessons', 'Expériences'),
  'skills': ('技能', 'Skills', 'Compétences'),
  'persona': ('人设', 'Persona', 'Personnalité'),
  'preferences': ('偏好', 'Preferences', 'Préférences'),
  'life': ('生活', 'Life', 'Vie'),
  'goals': ('目标', 'Goals', 'Objectifs'),
  'current': ('近期状态', 'Current context', 'Contexte actuel'),
  'timeline': ('经历', 'Timeline', 'Chronologie'),
  'projects': ('项目', 'Projects', 'Projets'),
  'pending': ('待跟进', 'Follow-ups', 'Suivi'),
  'devices': ('设备', 'Devices', 'Appareils'),
  'routes': ('设备路由', 'Routing', 'Routage'),
};
final _libraryOrder = _folders.keys.toList(growable: false);

String _folder(BuildContext context, String name) {
  final labels = _folders[name]!;
  return _label(context, labels.$1, labels.$2, labels.$3);
}

String _two(int value) => value.toString().padLeft(2, '0');

String _date(BuildContext context, int milliseconds, {bool precise = false}) {
  final local = MaterialLocalizations.of(context);
  final time = DateTime.fromMillisecondsSinceEpoch(milliseconds);
  final chinese = Localizations.localeOf(context).languageCode == 'zh';
  if (precise || chinese) {
    final day = chinese && !precise && time.year == DateTime.now().year
        ? '${time.month}月${time.day}日'
        : local.formatShortDate(time);
    final seconds = precise ? ':${_two(time.second)}' : '';
    return '$day ${_two(time.hour)}:${_two(time.minute)}$seconds';
  }
  return '${local.formatShortDate(time)} ${local.formatTimeOfDay(TimeOfDay.fromDateTime(time))}';
}

String _expiryDate(int milliseconds) {
  final date = DateTime.fromMillisecondsSinceEpoch(milliseconds);
  return '${date.year}.${_two(date.month)}.${_two(date.day)}';
}

String _memoryTitle(BuildContext context, String path) {
  String tr(String zh, String en, String fr) => _label(context, zh, en, fr);
  if (path.startsWith('routes/observed/')) {
    final node = path.substring('routes/observed/'.length).characters;
    final label = node.length > 14 ? '…${node.takeLast(8)}' : node.toString();
    return '${tr('浏览器实测', 'Browser timings', 'Mesures du navigateur')} · $label';
  }
  final pieces = path.split('/');
  return switch (path) {
    'human/name' => tr('我的称呼', 'My name', 'Mon nom'),
    'relationship/assistant_name' => tr(
      '助手称呼',
      'Assistant name',
      'Nom de l’assistant',
    ),
    'relationship/greeting' => tr('欢迎语', 'Greeting', 'Accueil'),
    'preferences/collaboration' => tr('协作偏好', 'Collaboration', 'Collaboration'),
    'routes/browser' => tr(
      '首选浏览器设备',
      'Preferred browser device',
      'Appareil préféré',
    ),
    _ =>
      pieces.length == 1
          ? _folder(context, pieces.first)
          : pieces.skip(1).join(' / '),
  };
}

IconData _symbol(String folder) => switch (folder) {
  'skills' => Icons.auto_awesome_outlined,
  'experiences' => Icons.menu_book_outlined,
  'persona' => Icons.face_outlined,
  'relationship' => Icons.forum_outlined,
  'human' => Icons.person_outline,
  'devices' => Icons.devices_outlined,
  'goals' => Icons.flag_outlined,
  'projects' => Icons.folder_open_outlined,
  'pending' => Icons.checklist_rounded,
  'routes' => Icons.alt_route_rounded,
  'timeline' => Icons.history_rounded,
  'preferences' => Icons.tune_rounded,
  'life' => Icons.park_outlined,
  'current' => Icons.today_outlined,
  _ => Icons.grid_view_rounded,
};

class MossMemoryPage extends StatefulWidget {
  const MossMemoryPage({super.key, required this.clients});

  final GeneratedCoreProxyClients clients;

  @override
  State<MossMemoryPage> createState() => _MossMemoryPageState();
}

class _MossMemoryPageState extends State<MossMemoryPage> {
  final _search = TextEditingController();
  final _items = <_Record>[];
  _Record? _settings;
  String _filter = '';
  String _query = '';
  int _total = 0;
  int _now = 0;
  bool _busy = false;
  bool _sheetOpen = false;
  bool _debug = false;
  bool _library = false;
  bool _showOptions = false;
  bool _searching = false;
  final _libraryScroll = ScrollController(keepScrollOffset: false);
  Object? _error;
  Timer? _refresh;
  EmbeddedPluginSurfaceCatalog? _visualCatalog;

  void _changingView(bool busy) => setState(() {
    _busy = busy;
    if (busy) _error = null;
  });

  String tr(String zh, String en, String fr) => _label(context, zh, en, fr);

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  @override
  void dispose() {
    _visualCatalog?.dispose();
    _refresh?.cancel();
    _search.dispose();
    _libraryScroll.dispose();
    super.dispose();
  }

  Future<_Record> _request(_Record command) async {
    final clients = widget.clients;
    final reply = await clients.chatRuntimeHolderMain.manageMossMemory(
      targetNodeId: await clients.serverCoreNodeRouter.localNodeId(),
      command: command,
    );
    return _Record.from(reply as Map);
  }

  Future<void> _load({_Record? change, bool more = false}) async {
    if (_busy) return;
    _refresh?.cancel();
    setState(() {
      _error = null;
      _busy = true;
    });
    try {
      if (change != null) await _request(change);
      final result = await _request({
        'kind': 'list',
        'prefix': _filter,
        'query': _query,
        'offset': more ? _items.length : 0,
      });
      if (!mounted) return;
      final loaded = _Record.from(result['settings'] as Map);
      final style = loaded['visual'] as String;
      if (style.startsWith('toolpkg:')) _catalog();
      _settings = loaded;
      _total = result['total'] as int;
      _now = result['now'] as int;
      if (!more) _items.clear();
      _items.addAll(
        (result['entries'] as List).map((item) => _Record.from(item as Map)),
      );
      _watchReview();
    } catch (error) {
      _error = error;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  void _watchReview() {
    if (_settings?['reviewRequested'] == true) {
      _refresh = Timer(const Duration(seconds: 8), () => _load());
    }
  }

  Future<void> _edit({String? path}) async {
    if (_busy) return;
    _refresh?.cancel();
    setState(() {
      _error = null;
      _busy = true;
    });
    try {
      final creating = path == null;
      final folder = _filter.isEmpty ? 'preferences' : _filter;
      var hasPersona = false;
      if (creating) {
        // A filtered or paged list cannot establish whether the singleton exists.
        final setup = await _request({'kind': 'setup_status'});
        if (!mounted) return;
        hasPersona = (setup['fields'] as Map).containsKey('persona');
      }
      final target = creating && folder == 'persona' && hasPersona
          ? 'persona'
          : path;
      final record = target == null
          ? null
          : await _request({'kind': 'read', 'path': target});
      if (!mounted) return;
      setState(() => _sheetOpen = true);
      final changed = await _presentMemory<bool>(
        context,
        child: _MemorySheet(
          record: record,
          folder: folder,
          hasPersona: hasPersona,
          startEditing: creating,
          clients: widget.clients,
          request: _request,
          sharing: _settings?['sharing'] == true,
        ),
      );
      if (!mounted) return;
      if (changed != true) {
        // A read-only visit must not collapse the loaded pages to page one.
        _watchReview();
        return;
      }
    } catch (error) {
      _error = error;
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _sheetOpen = false;
        });
      }
    }
    if (mounted && _error == null) await _load();
  }

  Future<void> _configure({bool? learning, bool? sharing}) => _load(
    change: {
      'kind': 'settings',
      'revision': _settings!['revision'],
      'learning': learning ?? _settings!['learning'],
      'sharing': sharing ?? _settings!['sharing'],
    },
  );

  Widget _options(_Record settings) {
    final learning = settings['learning'] == true;
    final queued = settings['reviewRequested'] == true;
    final last = settings['lastReview'] as int;
    final generated = settings['lastModelReview'] as int?;
    final failure = settings['reviewError'] as String?;
    return Column(
      children: [
        if (settings['personaPending'] == true)
          MemoryOption(
            leading: const Icon(Icons.rate_review_outlined),
            title: Text(
              tr(
                '人设草稿待确认',
                'Review persona proposal',
                'Examiner la proposition de personnalité',
              ),
            ),
            subtitle: Text(
              tr(
                '尚未生效，可比较、编辑或放弃。',
                'Inactive until you confirm. Compare, edit or dismiss.',
                'Non appliquée. Comparez, modifiez ou écartez.',
              ),
            ),
            trailing: const Icon(Icons.chevron_right),
            onTap: _busy
                ? null
                : () async {
                    await showMossSetup(context, widget.clients);
                    if (mounted) await _load();
                  },
          ),
        MemorySwitch(
          title: Text(
            tr(
              '普通对话使用 Moss 经验',
              'Use Moss experience in chats',
              'Partager avec les discussions',
            ),
          ),
          subtitle: Text(
            tr(
              '共享已确认的偏好、经验、技能和路由。',
              'Share confirmed preferences, lessons, skills and routes.',
              'Préférences, expériences, compétences et routage confirmés.',
            ),
          ),
          value: settings['sharing'] == true,
          onChanged: _busy ? null : (value) => _configure(sharing: value),
        ),
        MemorySwitch(
          title: Text(
            tr('自动学习', 'Automatic learning', 'Apprentissage automatique'),
          ),
          subtitle: Text(
            tr(
              '明确的长期偏好直接生效。经验和技能须确认后使用。进入分类查看积累中的证据。',
              'Explicit lasting preferences apply immediately. Confirm lessons and skills before use. Open a category to inspect observations.',
              'Préférences durables explicites appliquées immédiatement. Confirmez les expériences et compétences. Consultez les observations par catégorie.',
            ),
          ),
          value: learning,
          onChanged: _busy ? null : (value) => _configure(learning: value),
        ),
        MemoryOption(
          title: Text(
            tr('后台整理', 'Background review', 'Révision en arrière-plan'),
          ),
          subtitle: failure != null
              ? Text(
                  failure,
                  style: TextStyle(color: MemoryInk.of(context).danger),
                )
              : last == 0
              ? null
              : Text(
                  [
                    '${tr('上次检查', 'Last check', 'Dernier examen')} ${_date(context, last)}',
                    if (generated != null && generated > 0)
                      '${tr('上次模型整理', 'Last model review', 'Dernière analyse du modèle')} ${_date(context, generated)}',
                  ].join('\n'),
                ),
          trailing: MemoryPill(
            onPressed: _busy || queued || !learning
                ? null
                : () => _load(change: {'kind': 'review'}),
            child: Text(
              queued
                  ? tr('等待整理', 'Queued', 'En attente')
                  : tr('立即整理', 'Review now', 'Réviser'),
            ),
          ),
        ),
      ],
    );
  }

  Widget _item(_Record entry, {bool scenic = false}) {
    final path = entry['path'] as String;
    final pieces = path.split('/');
    final category = _folder(context, pieces.first);
    final title = _memoryTitle(context, path);
    final expiry = entry['expiresAt'] as int?;
    final evidence = entry['evidenceCount'] as int?;
    final status = [
      if (scenic && pieces.length > 1) category,
      if (entry['conflict'] == true)
        tr('版本冲突 · 暂停使用', 'Conflict · paused', 'Conflit · en pause')
      else if (entry['paused'] == true)
        tr('已暂停', 'Paused', 'En pause')
      else if (expiry != null && expiry <= _now)
        tr('已过期', 'Expired', 'Expirée')
      else if (entry['ready'] == true)
        tr('证据已满足 · 待确认', 'Ready to review', 'À confirmer')
      else if (entry['confirmed'] != true)
        tr('学习中', 'Learning', 'En apprentissage')
      else if (entry['shared'] == true && _settings?['sharing'] == true)
        tr('普通对话可用', 'Shared', 'Partagée')
      else
        tr('仅 Moss 使用', 'Moss only', 'MOSS uniquement'),
    ];
    return MossMemoryCard(
      key: ValueKey('memory-$path'),
      title: title,
      scenic: true,
      collection: scenic ? null : category,
      timestamp: scenic ? null : _date(context, entry['updatedAt'] as int),
      evidence:
          evidence != null &&
              evidence > 0 &&
              const {'experiences', 'skills'}.contains(pieces.first)
          ? tr('$evidence 条证据', 'Evidence · $evidence', 'Indices · $evidence')
          : null,
      note: entry['text'] as String,
      status: status.join(' · '),
      icon: _symbol(pieces.first),
      artwork: MemoryArtwork.values.byName(pieces.first),
      alert:
          entry['conflict'] == true ||
          entry['paused'] == true ||
          entry['ready'] == true ||
          (expiry != null && expiry <= _now),
      onTap: _busy ? null : () => _edit(path: path),
    );
  }

  Future<void> _history() async {
    await openMossGrowth(context, widget.clients);
    if (mounted) await _load();
  }

  void _browse(String folder, {bool search = false}) {
    if (_busy) return;
    final query = _library ? _search.text.trim() : '';
    if (_libraryScroll.hasClients) _libraryScroll.jumpTo(0);
    _search.text = query;
    setState(() {
      _query = query;
      _library = true;
      _filter = folder;
      _searching = search;
      _items.clear();
      _total = 0;
    });
    _load();
  }

  void _back() {
    if (_library || _showOptions) {
      if (_busy) return;
      setState(() {
        _showOptions = false;
        _library = false;
        _query = '';
        _filter = '';
        _items.clear();
        _total = 0;
        _search.clear();
      });
      _load();
    } else {
      Navigator.maybePop(context);
    }
  }

  Widget _action(
    String title,
    IconData icon,
    VoidCallback? onTap, {
    String? id,
    bool active = false,
    bool scenic = false,
  }) => MemoryTool(
    key: id == null ? null : ValueKey(id),
    tooltip: title,
    icon: Icon(icon),
    onPressed: onTap,
    active: active,
    scenic: scenic,
  );

  Widget _folderGrid(List<Widget> cards) => LayoutBuilder(
    builder: (context, box) {
      final ratio = MediaQuery.textScalerOf(context).scale(14) / 14;
      final columns = (box.maxWidth / 156 / ratio.clamp(1.0, 1.5))
          .floor()
          .clamp(1, 4);
      return Wrap(
        spacing: 12,
        runSpacing: 12,
        children: [
          for (final card in cards)
            SizedBox(
              width: (box.maxWidth - (columns - 1) * 12) / columns,
              child: card,
            ),
        ],
      );
    },
  );

  Widget _empty({bool scenic = false}) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 20, horizontal: 12),
    child: Text(
      tr('这里还没有记忆', 'No memories here yet', 'Aucune mémoire ici'),
      textAlign: TextAlign.center,
      style: TextStyle(
        color: scenic ? MemoryInk.moon.quiet : MemoryInk.of(context).quiet,
      ),
    ),
  );

  Widget _sidebars(_Record settings, bool wide, double width) {
    Widget heading(String label, {Widget? action}) => Padding(
      padding: const EdgeInsets.only(left: 5, bottom: 7),
      child: Row(
        children: [
          Container(
            width: 3,
            height: 14,
            decoration: BoxDecoration(
              color: MemoryInk.brass,
              borderRadius: BorderRadius.circular(2),
            ),
          ),
          const SizedBox(width: 9),
          Expanded(
            child: Text(
              label,
              style: const TextStyle(
                fontSize: 16,
                color: Color(0xfff8f6ef),
                height: 1.35,
                fontWeight: FontWeight.w600,
              ),
            ),
          ),
          ?action,
        ],
      ),
    );
    final all = MemoryPill(
      scenic: true,
      onPressed: _busy ? null : () => _browse(''),
      child: Text(tr('查看全部', 'View all', 'Tout voir')),
    );
    final folders = [
      for (final key in _libraryOrder.take(4))
        MossMemoryCard(
          key: ValueKey('moss-folder-$key'),
          title: _folder(context, key),
          artwork: MemoryArtwork.values.byName(key),
          icon: _symbol(key),
          scenic: true,
          caption: wide ? _caption(key) : null,
          onTap: _busy ? null : () => _browse(key),
        ),
    ];
    final left = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        heading(tr('记忆分类', 'Categories', 'Catégories'), action: all),
        if (wide)
          for (final card in folders)
            Padding(padding: const EdgeInsets.only(bottom: 11), child: card)
        else
          _folderGrid(folders),
      ],
    );
    final pending = settings['personaPending'] == true;
    final right = Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        heading(
          tr('记忆摘要', 'Highlights', 'Aperçu'),
          action: _action(
            mossGrowthLabel(context),
            Icons.history_rounded,
            _busy ? null : _history,
            scenic: true,
          ),
        ),
        if (pending)
          Padding(
            padding: const EdgeInsets.only(bottom: 12),
            child: MossMemoryCard(
              title: tr(
                '人设草稿待确认',
                'Review persona proposal',
                'Examiner la proposition',
              ),
              note: tr(
                '比较、修改或放弃草稿',
                'Compare, edit or dismiss',
                'Comparer, modifier ou rejeter',
              ),
              icon: Icons.edit_note_rounded,
              artwork: MemoryArtwork.persona,
              status: tr('尚未生效', 'Inactive', 'En attente'),
              alert: true,
              scenic: true,
              onTap: _busy
                  ? null
                  : () async {
                      await showMossSetup(context, widget.clients);
                      if (mounted) await _load();
                    },
            ),
          ),
        if (_items.isEmpty && !_busy && !pending)
          Container(decoration: MemoryInk.shell(), child: _empty(scenic: true)),
        for (final e in _items.take(pending ? 2 : 3))
          Padding(
            padding: const EdgeInsets.only(bottom: 11),
            child: _item(e, scenic: true),
          ),
        if (_total > _items.take(pending ? 2 : 3).length)
          Align(
            alignment: Alignment.centerRight,
            child: MemoryPill(
              scenic: true,
              onPressed: _busy ? null : () => _browse(''),
              child: Text(tr('全部记忆', 'All memories', 'Toutes les mémoires')),
            ),
          ),
      ],
    );
    if (!wide) {
      return Padding(
        padding: const EdgeInsets.fromLTRB(16, 14, 16, 36),
        child: Column(children: [left, const SizedBox(height: 18), right]),
      );
    }
    final span = (width * .216).clamp(194.0, 318.0);
    Widget rail(Widget content, String name) => SizedBox(
      width: span,
      child: Align(
        alignment: const Alignment(0, -.14),
        child: SingleChildScrollView(
          primary: false,
          key: PageStorageKey(name),
          padding: const EdgeInsets.symmetric(vertical: 10),
          child: content,
        ),
      ),
    );
    return Padding(
      padding: EdgeInsets.symmetric(
        horizontal: (width * .032).clamp(16.0, 58.0),
      ),
      child: Row(
        mainAxisAlignment: MainAxisAlignment.spaceBetween,
        children: [
          rail(left, 'memory-categories'),
          rail(right, 'memory-highlights'),
        ],
      ),
    );
  }

  Widget _bar(bool home, bool wide) {
    final options = tr('记忆设置', 'Memory settings', 'Réglages');
    final add = tr('添加记忆', 'Add memory', 'Ajouter');
    final scenic = home || _library;
    return MemoryBar(
      scenic: scenic,
      leading: _action(
        MaterialLocalizations.of(context).backButtonTooltip,
        Icons.arrow_back_ios_new_rounded,
        _back,
        scenic: scenic,
        id: 'moss-memory-back',
      ),
      title: home && _settings != null
          ? MossPress(
              key: const ValueKey('moss-memory-views'),
              label: tr('记忆视图', 'Memory views', 'Vues de mémoire'),
              onTap: _busy ? null : _chooseVisual,
              minimumSize: 40,
              child: Row(mainAxisSize: MainAxisSize.min, children: [
                Text(mossMemoryLabel(context), style: TextStyle(
                  fontFamily: Theme.of(context).textTheme.titleMedium?.fontFamily,
                )),
                const Icon(Icons.expand_more_rounded, color: Color(0xffbcd2ec), size: 19),
              ]),
            )
          : Text(_showOptions ? options : mossMemoryLabel(context)),
      actions: [
        if (home) ...[
          _action(
            tr('搜索', 'Search', 'Chercher'),
            Icons.search_rounded,
            _busy ? null : () => _browse('', search: true),
            scenic: true,
          ),
          _action(
            options,
            Icons.settings_outlined,
            _busy ? null : () => setState(() => _showOptions = true),
            scenic: true,
          ),
          if (_settings?['visual'] == 'golden_tree') _action(
            tr('黄金树生长预览', 'Tree controls', 'Réglages de l’arbre'),
            Icons.tune_rounded,
            () => setState(() => _debug = !_debug),
            scenic: true,
            id: 'moss-tree-debug',
            active: _debug,
          ),
        ] else ...[
          if (_library)
            _action(
              mossGrowthLabel(context),
              Icons.history_rounded,
              _busy ? null : _history,
              scenic: true,
            ),
          _action(
            tr('刷新', 'Refresh', 'Actualiser'),
            Icons.refresh_rounded,
            _busy ? null : () => _load(),
            scenic: scenic,
          ),
        ],
        if (!_showOptions)
          MemoryPill(
            onPressed: _busy ? null : () => _edit(),
            primary: true,
            scenic: scenic,
            icon: const Icon(Icons.add_rounded, size: 18),
            tooltip: wide ? null : add,
            child: wide ? Text(add) : null,
          ),
      ],
    );
  }

  @override
  Widget build(BuildContext context) {
    final settings = _settings;
    final home = !_library && !_showOptions;
    final ink = MemoryInk.of(context);
    return PopScope(
      canPop: home,
      onPopInvokedWithResult: (popped, result) {
        if (!popped && !home) _back();
      },
      child: Scaffold(
        backgroundColor: home || _library ? const Color(0xff081321) : ink.base,
        body: SafeArea(
          child: LayoutBuilder(
            builder: (context, box) {
              final wide = box.maxWidth >= 880 && box.maxHeight >= 445;
              final bar = _bar(home, wide || box.maxWidth >= 500);
              final error = _error;
              final notice = error == null
                  ? null
                  : MemoryPanel(
                      child: Padding(
                        padding: const EdgeInsets.all(14),
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Text('$error', style: TextStyle(color: ink.danger)),
                            MemoryPill(
                              onPressed: () => _load(),
                              child: Text(tr('重试', 'Retry', 'Réessayer')),
                            ),
                          ],
                        ),
                      ),
                    );
              if (home && settings != null) {
                final scene = _visual(settings, wide, box, bar);
                return Stack(
                  fit: StackFit.expand,
                  children: [
                    if (wide) scene else SingleChildScrollView(child: scene),
                    if (_busy && !_sheetOpen)
                      const Positioned(
                        left: 0,
                        right: 0,
                        top: 0,
                        child: MemoryProgress(),
                      ),
                    if (notice != null)
                      Align(
                        alignment: Alignment.center,
                        child: SingleChildScrollView(child: notice),
                      ),
                  ],
                );
              }
              return MemoryLandscape(
                scenic: _library,
                child: Column(
                  children: [
                    bar,
                    SizedBox(
                      height: 2,
                      child: _busy && !_sheetOpen
                          ? const MemoryProgress()
                          : null,
                    ),
                    Expanded(
                      child: _library
                          ? _collection(box, notice)
                          : Center(
                              child: ConstrainedBox(
                                constraints: const BoxConstraints(
                                  maxWidth: 760,
                                ),
                                child: ListView(
                                  padding: const EdgeInsets.fromLTRB(
                                    16,
                                    8,
                                    16,
                                    64,
                                  ),
                                  children: [
                                    ?notice,
                                    if (settings != null && _showOptions)
                                      _options(settings),
                                  ],
                                ),
                              ),
                            ),
                    ),
                  ],
                ),
              );
            },
          ),
        ),
      ),
    );
  }
}
