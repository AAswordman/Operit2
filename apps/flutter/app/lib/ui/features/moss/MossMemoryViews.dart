// ignore_for_file: file_names
part of 'MossMemoryPage.dart';

const _memorySurface = 'moss_memory_view';

/// The selected view receives counts only. All editing, search and navigation
/// keep using the native memory page, including when a view is uninstalled.
extension _MemoryViews on _MossMemoryPageState {
  EmbeddedPluginSurfaceCatalog _catalog() {
    final catalog = _visualCatalog ??= EmbeddedPluginSurfaceCatalog(
      clients: widget.clients,
      surfaces: const {_memorySurface},
    );
    catalog.bindClients(widget.clients);
    catalog.setLanguage(Localizations.localeOf(context).languageCode);
    return catalog;
  }

  Future<void> _chooseVisual() async {
    if (_busy || _settings == null) return;
    final current = _settings!['visual'] as String;
    final catalog = _catalog();
    final clients = widget.clients;
    final picked = await showModalBottomSheet<String>(
      context: context,
      useSafeArea: true,
      isScrollControlled: true,
      backgroundColor: const Color(0xff0d2034),
      constraints: BoxConstraints(
        maxWidth: 520,
        maxHeight: MediaQuery.sizeOf(context).height * .82,
      ),
      builder: (sheet) {
        Widget option(String id, String title, String detail, IconData icon) {
          final selected = id == current;
          return MossPress(
            key: ValueKey('moss-view-$id'),
            selected: selected,
            onTap: () => Navigator.pop(sheet, id),
            child: Container(
              margin: const EdgeInsets.only(top: 9),
              padding: const EdgeInsets.all(15),
              decoration: BoxDecoration(
                color: selected
                    ? const Color(0xff193c53)
                    : const Color(0xff132b41),
                borderRadius: BorderRadius.circular(18),
                border: Border.all(
                  color: selected
                      ? const Color(0xff78cfc9)
                      : const Color(0x253bacdb),
                ),
              ),
              child: Row(
                children: [
                  Icon(icon, color: const Color(0xff91e2db)),
                  const SizedBox(width: 14),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          title,
                          style: const TextStyle(
                            fontSize: 16,
                            color: Colors.white,
                            fontWeight: FontWeight.w600,
                          ),
                        ),
                        const SizedBox(height: 4),
                        Text(
                          detail,
                          style: const TextStyle(
                            fontSize: 13,
                            color: Color(0xffb4c6d9),
                          ),
                        ),
                      ],
                    ),
                  ),
                  if (selected)
                    const Padding(
                      padding: EdgeInsetsDirectional.only(start: 8),
                      child: Icon(
                        Icons.check_circle_rounded,
                        color: Color(0xff91e2db),
                      ),
                    ),
                ],
              ),
            ),
          );
        }

        return SafeArea(
          child: ListenableBuilder(
            listenable: catalog,
            builder: (c, _) => ListView(
              shrinkWrap: true,
              padding: const EdgeInsets.fromLTRB(18, 22, 18, 28),
              children: [
                Text(
                  tr('记忆视图', 'Memory views', 'Vues de mémoire'),
                  style: const TextStyle(
                    color: Colors.white,
                    fontSize: 21,
                    fontWeight: FontWeight.w600,
                  ),
                ),
                const SizedBox(height: 7),
                Text(
                  tr(
                    '切换视图不会更改记忆、学习或同步设置。',
                    'Changing views keeps your memories, learning and sync settings.',
                    'Changer de vue conserve vos souvenirs et vos réglages.',
                  ),
                  style: const TextStyle(color: Color(0xffb4c6d9)),
                ),
                option(
                  'constellation',
                  tr('记忆星图', 'Constellations', 'Constellations'),
                  tr(
                    '按类别探索记忆，点亮的星群可以直接打开。',
                    'Tap a constellation to browse its memories.',
                    'Touchez une constellation pour ouvrir ses souvenirs.',
                  ),
                  Icons.auto_awesome_rounded,
                ),
                option(
                  'golden_tree',
                  tr('黄金树', 'Golden tree', 'Arbre doré'),
                  tr(
                    '根据记忆领域、更新天数与实践经历生长。',
                    'See growth across topics, days and practice.',
                    'Suivez les thèmes, les jours et la pratique.',
                  ),
                  Icons.park_outlined,
                ),
                option(
                  'plain',
                  tr('简洁列表', 'Simple list', 'Liste simple'),
                  tr(
                    '只看分类与摘要，关闭场景绘制。',
                    'Show folders and highlights without a scene.',
                    'Afficher uniquement les catégories et les résumés.',
                  ),
                  Icons.view_list_outlined,
                ),
                const SizedBox(height: 22),
                Text(
                  tr('插件视图', 'Plugin views', 'Vues des extensions'),
                  style: const TextStyle(color: Colors.white, fontSize: 16),
                ),
                const SizedBox(height: 6),
                Text(
                  tr(
                    '仅选中的视图会收到各类记忆的条数和最近更新时间。插件自身权限单独管理。',
                    'This view receives category counts and last update times. Other plugin permissions are separate.',
                    'La vue reçoit les nombres et dates de mise à jour par catégorie. Les autres droits sont indépendants.',
                  ),
                  style: const TextStyle(
                    color: Color(0xffb4c6d9),
                    fontSize: 13,
                  ),
                ),
                if (catalog.error != null)
                  Text(
                    catalog.error.toString(),
                    style: const TextStyle(color: Color(0xffffb2a7)),
                  )
                else if (catalog.entries.isEmpty)
                  Padding(
                    padding: const EdgeInsets.only(top: 12),
                    child: Text(
                      tr(
                        '尚未发现已启用的记忆视图插件',
                        'No enabled memory view plugins found.',
                        'Aucune vue active.',
                      ),
                      style: const TextStyle(color: Color(0xffa7bac9)),
                    ),
                  ),
                for (final item in catalog.entries)
                  option(
                    'toolpkg:${item.identity}',
                    item.entry.title,
                    item.entry.containerPackageName,
                    Icons.extension_outlined,
                  ),
              ],
            ),
          ),
        );
      },
    );
    if (picked == null ||
        !mounted ||
        current == picked ||
        _busy ||
        widget.clients.bridge != clients.bridge) {
      return;
    }
    if (picked.startsWith('toolpkg:') &&
        !catalog.entries.any((e) => 'toolpkg:${e.identity}' == picked)) {
      return;
    }
    _changingView(true);
    try {
      final node = await clients.serverCoreNodeRouter.localNodeId();
      final response = await clients.chatRuntimeHolderMain
          .manageMossNodeSettings(
            command: {
              'kind': 'extensions',
              'action': 'set_visual',
              'nodeId': node,
              'previous': current,
              'visual': picked,
            },
          );
      if (!mounted || widget.clients.bridge != clients.bridge) return;
      if (response is! Map || response['visual'] != picked) {
        throw const FormatException('Memory view changed.');
      }
      _settings!['visual'] = picked;
      _debug = false;
    } catch (error) {
      _error = error;
    } finally {
      if (mounted) _changingView(false);
    }
  }

  Widget _visual(_Record settings, bool wide, BoxConstraints box, Widget bar) {
    final style = settings['visual'] as String;
    final sidebars = _sidebars(settings, wide, box.maxWidth);
    if (style == 'golden_tree') {
      final extent = settings['treeExtent'];
      if (extent is! int || extent < 0 || extent > 1000) {
        return Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            bar,
            Text(
              tr(
                '黄金树数据无效，请切换视图。',
                'Invalid tree data. Select another view.',
                'Données invalides. Changez de vue.',
              ),
              style: const TextStyle(color: Colors.white),
            ),
          ],
        );
      }
      return MossMemoryTree(
        key: const ValueKey('moss-tree'),
        growth: extent / 1000,
        debug: _debug,
        onHistory: _history,
        wide: wide,
        toolbar: bar,
        sidebars: sidebars,
      );
    }
    if (style == 'plain') {
      final list = Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 720),
          child: _sidebars(settings, false, math.min(box.maxWidth, 720.0)),
        ),
      );
      return Column(
        key: const ValueKey('moss-plain'),
        mainAxisSize: MainAxisSize.min,
        children: [
          bar,
          if (wide)
            Expanded(child: SingleChildScrollView(child: list))
          else
            list,
        ],
      );
    }
    final stats = <String, ({int count, int last})>{
      for (final e in (settings['landscape'] as Map).entries)
        e.key as String: (
          count: e.value['count'] as int,
          last: e.value['last'] as int,
        ),
    };
    final total = stats.values.fold<int>(0, (sum, row) => sum + row.count);
    final scene = style == 'constellation'
        ? MossMemoryConstellation(
            key: const ValueKey('moss-constellation'),
            labels: {for (final id in _libraryOrder) id: _folder(context, id)},
            stats: stats,
            onBrowse: (id) => _browse(id),
            onHistory: _history,
            historyLabel: mossGrowthLabel(context),
          )
        : _packageVisual(style, stats, total);
    final centerWidth = wide
        ? box.maxWidth -
              2 *
                  ((box.maxWidth * .216).clamp(194.0, 318.0) +
                      (box.maxWidth * .032).clamp(16.0, 58.0) +
                      6)
        : box.maxWidth;
    return DecoratedBox(
      decoration: const BoxDecoration(
        gradient: RadialGradient(
          center: Alignment(0, -.12),
          radius: 1.07,
          colors: [Color(0xff122c47), Color(0xff0a192c), Color(0xff061020)],
        ),
      ),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          bar,
          if (wide)
            Expanded(
              child: Stack(
                fit: StackFit.expand,
                children: [
                  sidebars,
                  Center(
                    child: SizedBox(
                      width: centerWidth,
                      height: double.infinity,
                      child: scene,
                    ),
                  ),
                ],
              ),
            )
          else ...[
            SizedBox(
              height: (box.maxWidth * 1.02).clamp(334.0, 488.0),
              child: scene,
            ),
            sidebars,
          ],
        ],
      ),
    );
  }

  Widget _packageVisual(
    String style,
    Map<String, ({int count, int last})> stats,
    int total,
  ) {
    final catalog = _visualCatalog!;
    final snapshot = {
      for (final e in stats.entries)
        e.key: {'count': e.value.count, 'last': e.value.last},
    };
    return ListenableBuilder(
      listenable: catalog,
      builder: (c, _) {
        final entry = catalog.entries
            .where((e) => 'toolpkg:${e.identity}' == style)
            .firstOrNull;
        if (entry == null || catalog.error != null) {
          return Center(
            child: MemoryPill(
              scenic: true,
              onPressed: _chooseVisual,
              child: Text(
                tr(
                  '视图不可用 · 重新选择',
                  'View unavailable · Choose view',
                  'Vue indisponible · Changer',
                ),
              ),
            ),
          );
        }
        final locale = Localizations.localeOf(c).languageCode;
        // Mount only this exact owner. Never pass note bodies or drafts.
        return ClipRect(
          child: ToolPkgUiLauncherScreen(
            key: ValueKey((
              widget.clients.bridge,
              entry.mountIdentity,
              locale,
              snapshot.toString(),
            )),
            clients: widget.clients,
            plugin: entry.plugin,
            initialRouteId: entry.route.routeId,
            embeddedScreenPath: entry.route.screen,
            initialModuleSpec: entry.route.moduleSpec,
            showLauncherChrome: false,
            showLoadingIndicator: false,
            initialState: {
              'input': entry.entry.params,
              'landscape': snapshot,
              'total': total,
              'locale': locale,
            },
          ),
        );
      },
    );
  }
}
