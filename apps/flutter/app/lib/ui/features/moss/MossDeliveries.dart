// ignore_for_file: file_names
part of 'MossResultCards.dart';

String mossDeliveriesLabel(BuildContext context) =>
    _label(context, '成果', 'Results', 'Résultats');

/// Page immutable references. Only visible covers can request a verified local sample.
Future<void> openMossDeliveries(
  BuildContext context,
  GeneratedCoreProxyClients clients,
) => Navigator.of(context, rootNavigator: true).push<void>(
  PageRouteBuilder<void>(
    pageBuilder: (_, _, _) => _Deliveries(clients: clients),
    transitionsBuilder: (_, animation, _, child) =>
        FadeTransition(opacity: animation, child: child),
  ),
);

typedef _Delivery = ({int at, MossArtifact file});

class _Deliveries extends StatefulWidget {
  const _Deliveries({required this.clients});
  final GeneratedCoreProxyClients clients;
  @override
  State<_Deliveries> createState() => _DeliveriesState();
}

class _DeliveriesState extends State<_Deliveries> {
  final _items = <_Delivery>[];
  final _seen = <(String?, String?, String?)>{};
  String? _node;
  int? _before;
  bool _busy = false, _more = true, _failed = false, _invalid = false;
  int _filter = 0;
  final _scroll = ScrollController();
  final _covers = _CoverQueue();
  @override
  void dispose() {
    _scroll.dispose();
    _covers.clear();
    super.dispose();
  }

  int _epoch = 0;

  String tr(String zh, String en, String fr) => _label(context, zh, en, fr);

  @override
  void initState() {
    super.initState();
    unawaited(_load());
  }

  Future<void> _load({bool reset = false}) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _failed = false;
      if (reset) {
        _before = null;
        _epoch++;
        _covers.clear();
        if (_scroll.hasClients) _scroll.jumpTo(0);
        _items.clear();
        _seen.clear();
        _more = true;
        _invalid = false;
      }
    });
    try {
      final clients = widget.clients;
      final local = await clients.serverCoreNodeRouter.localNodeId();
      if (!mounted) return;
      _node ??= local;
      if (local != _node) throw StateError('Identity changed');
      final reply = await clients.chatRuntimeHolderMain.manageMossNodeSettings(
        command: {
          'kind': 'deliveries',
          'nodeId': local,
          if (_before != null) 'before': _before,
        },
      );
      if (!mounted) return;
      if (reply is! Map ||
          reply['nodeId'] != local ||
          reply['more'] is! bool ||
          reply['deliveries'] is! List) {
        throw const FormatException('Invalid results');
      }
      final rows = reply['deliveries'] as List;
      if (rows.isEmpty && reply['more'] == true) {
        throw const FormatException('Invalid cursor');
      }
      var cursor = _before;
      var invalid = false;
      final next = <_Delivery>[];
      for (final row in rows) {
        final at = row['timestamp'] as int;
        if (at <= 0 ||
            at > 8640000000000000 ||
            (cursor != null && at >= cursor)) {
          throw const FormatException('Invalid delivery time');
        }
        cursor = at;
        final result = mossArtifactEnvelope(row);
        invalid = invalid || result.invalid;
        next.addAll(result.items.map((file) => (at: at, file: file)));
      }
      _items.addAll(
        next.where((record) {
          final file = record.file;
          return _seen.add((file.worker, file.artifactId, file.version));
        }),
      );
      _before = cursor;
      _more = reply['more'] as bool;
      _invalid = _invalid || invalid;
    } catch (_) {
      if (mounted) _failed = true;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final tabs = [
      tr('全部', 'All', 'Tout'),
      tr('文件', 'Files', 'Fichiers'),
      tr('网页', 'Web pages', 'Pages web'),
      tr('图片', 'Images', 'Images'),
      tr('影音', 'Media', 'Médias'),
    ];
    final rows = _items
        .where((row) => _filter == 0 || _filter == _fileCategory(row.file))
        .toList();
    final locale = MaterialLocalizations.of(context);
    final devices = _items.map((e) => e.file.worker).toSet().length;
    final pages = _items.where((e) => _fileCategory(e.file) == 2).length;
    bool sameDate(int i, int j) => DateUtils.isSameDay(
      DateTime.fromMillisecondsSinceEpoch(rows[i].at),
      DateTime.fromMillisecondsSinceEpoch(rows[j].at),
    );
    return CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): () =>
            Navigator.maybePop(context),
      },
      child: Focus(
        autofocus: true,
        child: MossTimelinePage(
          bar: MemoryBar(
            title: Text(mossDeliveriesLabel(context)),
            leading: MemoryTool(
              key: const ValueKey('moss-results-back'),
              tooltip: locale.backButtonTooltip,
              icon: const Icon(Icons.arrow_back_ios_new_rounded, size: 17),
              onPressed: () => Navigator.pop(context),
            ),
            actions: [
              MemoryTool(
                tooltip: tr('刷新', 'Refresh', 'Actualiser'),
                icon: const Icon(Icons.refresh_rounded),
                onPressed: _busy ? null : () => _load(reset: true),
              ),
            ],
          ),
          busy: _busy,
          body: ListView.builder(
            controller: _scroll,
            cacheExtent: 180,
            padding: const EdgeInsets.only(bottom: 34),
            itemCount: rows.length + 2,
            itemBuilder: (ctx, index) {
              if (index == 0) {
                return MossTimelineHeader(
                  results: true,
                  title: tr(
                    '成果时间线',
                    'Delivery timeline',
                    'Chronologie des résultats',
                  ),
                  subtitle: tr(
                    '已加载 ${_items.length} 份成果   ·   $pages 个网页   ·   $devices 台设备',
                    '${_items.length} loaded   ·   $pages web pages   ·   $devices devices',
                    '${_items.length} chargés   ·   $pages pages web   ·   $devices appareils',
                  ),
                  filters: Wrap(
                    spacing: 7,
                    runSpacing: 4,
                    children: [
                      for (final (i, name) in tabs.indexed)
                        MemoryPill(
                          key: ValueKey('moss-results-tab-$i'),
                          selected: i == _filter,
                          onPressed: () {
                            _scroll.jumpTo(0);
                            setState(() => _filter = i);
                          },
                          child: Text(name),
                        ),
                    ],
                  ),
                );
              }
              if (index == rows.length + 1) {
                return Column(
                  children: [
                    if (_invalid)
                      Text(
                        tr(
                          '部分成果引用无效，已停止读取这些文件。',
                          'Some references were invalid.',
                          'Certaines références sont invalides.',
                        ),
                        style: const TextStyle(color: mossRose),
                      ),
                    if (_failed)
                      Text(
                        tr(
                          '无法加载成果，请刷新重试。',
                          'Cannot load results. Refresh to retry.',
                          'Chargement impossible. Actualisez.',
                        ),
                        style: const TextStyle(color: mossRose),
                      ),
                    if (rows.isEmpty && !_failed && !_busy)
                      Padding(
                        padding: const EdgeInsets.symmetric(vertical: 46),
                        child: Column(
                          children: [
                            const Icon(
                              Icons.layers_outlined,
                              size: 40,
                              color: mossMint,
                            ),
                            const SizedBox(height: 15),
                            Text(
                              _items.isEmpty && !_more
                                  ? tr(
                                      'MOSS 交付的文件、网页和截图会出现在这里。',
                                      'Files, web pages and screenshots from MOSS will appear here.',
                                      'Les fichiers, pages et captures livrés par MOSS apparaîtront ici.',
                                    )
                                  : tr(
                                      '已加载的成果中没有这一类。',
                                      'No matches in the loaded results.',
                                      'Aucun résultat de ce type parmi les éléments chargés.',
                                    ),
                              style: const TextStyle(color: mossMuted),
                              textAlign: TextAlign.center,
                            ),
                          ],
                        ),
                      ),
                    if (_more || _failed)
                      MemoryPill(
                        key: const ValueKey('moss-results-more'),
                        onPressed: _busy ? null : () => _load(),
                        child: Text(
                          _failed
                              ? tr('重试', 'Retry', 'Réessayer')
                              : tr(
                                  '加载更早的成果',
                                  'Load earlier results',
                                  'Résultats précédents',
                                ),
                        ),
                      ),
                  ],
                );
              }
              final i = index - 1;
              final (:at, :file) = rows[i];
              return MossTimelineEntry(
                key: ValueKey((
                  _epoch,
                  file.worker,
                  file.artifactId,
                  file.version,
                )),
                first: i == 0 || !sameDate(i, i - 1),
                last: i == rows.length - 1 || !sameDate(i, i + 1),
                stamp: at,
                color: _hue(file),
                child: _OutputStrip(
                  file: file,
                  clients: widget.clients,
                  library: _CoverRequest(_covers, widget.clients, _node!, at),
                  split: (text) => widget.clients.chatRuntimeHolderMain
                      .splitMarkdownContent(content: text),
                ),
              );
            },
          ),
        ),
      ),
    );
  }
}
