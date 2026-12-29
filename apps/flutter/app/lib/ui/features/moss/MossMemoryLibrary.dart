// ignore_for_file: file_names
part of 'MossMemoryPage.dart';

extension _MemoryLibrary on _MossMemoryPageState {
  String _caption(String folder) => switch (folder) {
    '' => tr(
      '浏览各分类中的记忆',
      'Browse across categories',
      'Parcourir les catégories',
    ),
    'human' => tr('称呼与个人信息', 'Name and identity', 'Nom et identité'),
    'relationship' => tr('助手与协作习惯', 'Working together', 'Collaboration'),
    'experiences' => tr('积累的做法与心得', 'Lessons learned', 'Acquis'),
    'skills' => tr('可以复用的能力', 'Reusable skills', 'Compétences'),
    'persona' => tr('性格与表达风格', 'Personality and voice', 'Personnalité et ton'),
    'preferences' => tr(
      '长期偏好与习惯',
      'Lasting preferences',
      'Préférences durables',
    ),
    'life' => tr('日常生活与安排', 'Daily life and routines', 'Vie quotidienne'),
    'goals' => tr('想要达成的目标', 'What you want to achieve', 'Vos objectifs'),
    'current' => tr('最近在关注的事', 'Recent context', 'Contexte récent'),
    'timeline' => tr('过去发生的事', 'Past events', 'Événements passés'),
    'projects' => tr('项目背景与进展', 'Context and progress', 'Contexte et progrès'),
    'pending' => tr('还需要跟进的事', 'Open follow-ups', 'Points à suivre'),
    'devices' => tr(
      '设备信息与能力',
      'Devices and capabilities',
      'Appareils et capacités',
    ),
    'routes' => tr(
      '设备选择与执行记录',
      'Device choices and runs',
      'Choix et exécutions',
    ),
    _ => throw StateError('Unknown memory folder $folder'),
  };

  String _nameOf(String id) => id.isEmpty
      ? tr('全部记忆', 'All memories', 'Toutes les mémoires')
      : _folder(context, id);

  Widget _directory(ValueChanged<String> select) {
    final groups = {
      0: tr('常用', 'Quick access', 'Accès rapide'),
      4: tr('个人与日常', 'Personal', 'Au quotidien'),
      10: tr('工作与设备', 'Work & devices', 'Travail et appareils'),
    };
    Widget link(String id) {
      final selected = id == _filter;
      final tint = selected || id.isEmpty
          ? MemoryInk.brass
          : MemoryArtwork.values.byName(id).night;
      return MossPress(
        key: ValueKey('memory-directory-$id'),
        selected: selected,
        onTap: _busy ? null : () => select(id),
        child: AnimatedContainer(
          duration: MediaQuery.disableAnimationsOf(context)
              ? Duration.zero
              : const Duration(milliseconds: 180),
          constraints: const BoxConstraints(minHeight: 44),
          padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 7),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(16),
            border: Border.all(
              color: selected ? const Color(0x66ffda92) : Colors.transparent,
            ),
            gradient: LinearGradient(
              colors: selected
                  ? const [Color(0x37f5cd8c), Color(0x13f5cd8c)]
                  : const [Colors.transparent, Colors.transparent],
            ),
          ),
          child: Row(
            children: [
              Icon(_symbol(id), size: 17, color: tint),
              const SizedBox(width: 9),
              Expanded(
                child: Text(
                  _nameOf(id),
                  style: TextStyle(
                    fontSize: 13.5,
                    height: 1.32,
                    color: selected ? MemoryInk.brass : const Color(0xffdfebfa),
                    fontWeight: selected ? FontWeight.w600 : FontWeight.w500,
                  ),
                ),
              ),
              if (id.isEmpty)
                const Icon(
                  Icons.chevron_right_rounded,
                  color: MemoryInk.brass,
                  size: 17,
                ),
            ],
          ),
        ),
      );
    }

    return LayoutBuilder(
      builder: (context, box) {
        final columns =
            box.maxWidth >= 226 &&
                MediaQuery.textScalerOf(context).scale(14) <= 16
            ? 2
            : 1;
        return Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            link(''),
            for (int i = 0; i < _libraryOrder.length; i += columns) ...[
              if (groups[i] case final title?)
                Padding(
                  padding: const EdgeInsets.fromLTRB(13, 17, 8, 6),
                  child: Row(
                    children: [
                      Flexible(
                        child: Text(
                          title,
                          style: TextStyle(
                            fontWeight: FontWeight.w500,
                            fontSize: 12,
                            letterSpacing: .5,
                            color: MemoryInk.moon.quiet,
                          ),
                        ),
                      ),
                      const SizedBox(width: 12),
                      const Expanded(
                        child: ColoredBox(
                          color: Color(0x22bad8fa),
                          child: SizedBox(height: 1),
                        ),
                      ),
                    ],
                  ),
                ),
              Row(
                children: [
                  Expanded(child: link(_libraryOrder[i])),
                  if (columns == 2 && i + 1 < _libraryOrder.length)
                    Expanded(child: link(_libraryOrder[i + 1])),
                ],
              ),
            ],
          ],
        );
      },
    );
  }

  Future<void> _chooseDirectory() async {
    FocusScope.of(context).unfocus();
    final next = await showDialog<String>(
      context: context,
      builder: (sheet) => Dialog(
        backgroundColor: Colors.transparent,
        elevation: 0,
        insetPadding: const EdgeInsets.symmetric(horizontal: 15, vertical: 22),
        child: Container(
          constraints: const BoxConstraints(maxWidth: 420),
          decoration: MemoryInk.shell(radius: 26).copyWith(
            gradient: const LinearGradient(
              begin: Alignment.topLeft,
              end: Alignment.bottomRight,
              colors: [Color(0xff1b324c), Color(0xff0a192c)],
            ),
          ),
          padding: const EdgeInsets.fromLTRB(14, 10, 14, 18),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Row(
                children: [
                  const SizedBox(width: 10),
                  Expanded(
                    child: Text(
                      tr('记忆分类', 'Categories', 'Catégories'),
                      style: TextStyle(
                        fontWeight: FontWeight.w600,
                        fontSize: 17,
                        color: MemoryInk.moon.foreground,
                      ),
                    ),
                  ),
                  MemoryTool(
                    scenic: true,
                    tooltip: MaterialLocalizations.of(sheet).closeButtonTooltip,
                    icon: const Icon(Icons.close_rounded),
                    onPressed: () => Navigator.pop(sheet),
                  ),
                ],
              ),
              Flexible(
                child: SingleChildScrollView(
                  child: _directory((id) => Navigator.pop(sheet, id)),
                ),
              ),
            ],
          ),
        ),
      ),
    );
    if (mounted && next != null && next != _filter) _browse(next);
  }

  Widget _searchBox() => TextField(
    key: const ValueKey('memory-search'),
    autofocus: _searching,
    controller: _search,
    cursorColor: MemoryInk.brass,
    style: TextStyle(color: MemoryInk.moon.foreground, fontSize: 14),
    textInputAction: TextInputAction.search,
    decoration: memoryInput(
      context,
      scenic: true,
      hintText: tr(
        '搜索记忆内容或路径',
        'Search notes or paths',
        'Rechercher dans les mémoires',
      ),
      prefixIcon: const Icon(Icons.search_rounded, size: 20),
      suffixIcon: ValueListenableBuilder(
        valueListenable: _search,
        builder: (context, value, _) {
          if (value.text.isEmpty && _query.isEmpty) {
            return const SizedBox.shrink();
          }
          final submit =
              value.text.trim() != _query && value.text.trim().isNotEmpty;
          return _action(
            submit
                ? tr('搜索', 'Search', 'Chercher')
                : tr('清空', 'Clear', 'Effacer'),
            submit ? Icons.arrow_forward_rounded : Icons.close_rounded,
            _busy
                ? null
                : () {
                    if (!submit) _search.clear();
                    _browse(_filter);
                  },
            scenic: true,
            id: 'memory-search-action',
          );
        },
      ),
    ),
    onSubmitted: (_) => _browse(_filter),
  );

  Widget _collection(BoxConstraints box, Widget? notice) {
    final wide = box.maxWidth >= 950;
    final count = tr(
      '$_total 条',
      '$_total ${_total == 1 ? 'entry' : 'entries'}',
      '$_total élément${_total == 1 ? '' : 's'}',
    );
    final noResults = _items.isEmpty && !_busy && notice == null;
    final inset = wide ? 28.0 : 16.0;
    return Align(
      alignment: Alignment.topCenter,
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 1472),
        child: Padding(
          padding: EdgeInsets.fromLTRB(inset, 8, inset, 0),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              if (wide) ...[
                Container(
                  width: 278,
                  margin: const EdgeInsets.only(bottom: 24),
                  decoration: MemoryInk.shell(radius: 26),
                  child: SingleChildScrollView(
                    primary: false,
                    padding: const EdgeInsets.fromLTRB(13, 14, 13, 20),
                    child: _directory((id) {
                      if (id != _filter) _browse(id);
                    }),
                  ),
                ),
                const SizedBox(width: 24),
              ],
              Expanded(
                child: CustomScrollView(
                  controller: _libraryScroll,
                  key: const ValueKey('memory-collection'),
                  keyboardDismissBehavior:
                      ScrollViewKeyboardDismissBehavior.onDrag,
                  slivers: [
                    SliverToBoxAdapter(
                      child: _LibraryHeader(
                        title: _nameOf(_filter),
                        caption: _caption(_filter),
                        count: _busy && _items.isEmpty || notice != null
                            ? null
                            : count,
                        onChoose: wide || _busy ? null : _chooseDirectory,
                        showPicker: !wide,
                        pickerLabel: tr(
                          '切换分类',
                          'Switch category',
                          'Changer de catégorie',
                        ),
                        search: _searchBox(),
                      ),
                    ),
                    if (notice != null) SliverToBoxAdapter(child: notice),
                    if (noResults) SliverToBoxAdapter(child: _emptyLibrary()),
                    MemoryDeck(
                      count: _items.length,
                      itemBuilder: (_, index) => _item(_items[index]),
                    ),
                    if (_items.length < _total)
                      SliverToBoxAdapter(
                        child: Center(
                          child: MemoryPill(
                            scenic: true,
                            onPressed: _busy ? null : () => _load(more: true),
                            child: Text(
                              '${tr('加载更多', 'Load more', 'Afficher plus')}  ${_items.length} / $_total',
                            ),
                          ),
                        ),
                      ),
                    const SliverToBoxAdapter(child: SizedBox(height: 32)),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _emptyLibrary() {
    final searching = _query.isNotEmpty;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 36),
      decoration: MemoryInk.shell(),
      child: Column(
        children: [
          Icon(
            searching ? Icons.search_off_rounded : _symbol(_filter),
            size: 32,
            color: MemoryInk.brass,
          ),
          const SizedBox(height: 14),
          Text(
            searching
                ? tr('找不到匹配的记忆', 'No matching memories', 'Aucun résultat')
                : tr('这里还没有记忆', 'No memories here yet', 'Aucune mémoire ici'),
            textAlign: TextAlign.center,
            style: TextStyle(color: MemoryInk.moon.foreground, fontSize: 16),
          ),
          const SizedBox(height: 16),
          MemoryPill.icon(
            scenic: true,
            onPressed: searching
                ? () {
                    _search.clear();
                    _browse(_filter);
                  }
                : () => _edit(),
            icon: Icon(searching ? Icons.clear_rounded : Icons.add_rounded),
            label: Text(
              searching
                  ? tr('清除搜索', 'Clear search', 'Effacer la recherche')
                  : tr(
                      '写下第一条',
                      'Write the first entry',
                      'Ajouter une première note',
                    ),
            ),
          ),
        ],
      ),
    );
  }
}

class _LibraryHeader extends StatelessWidget {
  const _LibraryHeader({
    required this.title,
    required this.caption,
    required this.count,
    required this.onChoose,
    required this.showPicker,
    required this.pickerLabel,
    required this.search,
  });
  final String title, caption, pickerLabel;
  final String? count;
  final VoidCallback? onChoose;
  final bool showPicker;
  final Widget search;

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final broad =
          box.maxWidth >= 680 &&
          MediaQuery.textScalerOf(context).scale(14) < 18;
      final heading = Padding(
        padding: EdgeInsets.fromLTRB(broad ? 27 : 18, 18, 12, 18),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: [
            Wrap(
              spacing: 10,
              runSpacing: 6,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Semantics(
                  header: true,
                  child: Text(
                    title,
                    style: TextStyle(
                      color: MemoryInk.moon.foreground,
                      fontWeight: FontWeight.w600,
                      fontSize: broad ? 26 : 22,
                      height: 1.25,
                    ),
                  ),
                ),
                if (showPicker)
                  MemoryTool(
                    key: const ValueKey('memory-picker'),
                    scenic: true,
                    tooltip: pickerLabel,
                    icon: const Icon(Icons.keyboard_arrow_down_rounded),
                    onPressed: onChoose,
                  ),
                if (count != null)
                  Text(
                    count!,
                    style: const TextStyle(
                      fontSize: 13,
                      color: MemoryInk.brass,
                    ),
                  ),
              ],
            ),
            const SizedBox(height: 7),
            Text(
              caption,
              style: TextStyle(
                color: MemoryInk.moon.quiet,
                fontSize: 13,
                height: 1.5,
              ),
            ),
          ],
        ),
      );
      return Padding(
        padding: const EdgeInsets.only(bottom: 18),
        child: Column(
          children: [
            Container(
              clipBehavior: Clip.antiAlias,
              decoration: MemoryInk.shell(radius: 26),
              child: Stack(
                alignment: Alignment.centerLeft,
                children: [
                  Positioned.fill(
                    child: RepaintBoundary(
                      child: Stack(
                        fit: StackFit.expand,
                        children: [
                          Image.asset(
                            'assets/images/moss_tree/night.webp',
                            cacheWidth: 960,
                            fit: BoxFit.cover,
                            alignment: const Alignment(0, .83),
                            excludeFromSemantics: true,
                          ),
                          Positioned(
                            right: broad ? 6 : -36,
                            top: broad ? -52 : -26,
                            width: broad ? 225 : 164,
                            child: Image.asset(
                              'assets/images/moss_tree/world.webp',
                              cacheWidth: 480,
                              excludeFromSemantics: true,
                            ),
                          ),
                          DecoratedBox(
                            decoration: BoxDecoration(
                              gradient: LinearGradient(
                                stops: [0, broad ? .38 : .48, 1],
                                colors: const [
                                  Color(0xff122842),
                                  Color(0xdb102238),
                                  Color(0x26081829),
                                ],
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                  ),
                  ConstrainedBox(
                    constraints: BoxConstraints(minHeight: broad ? 132 : 112),
                    child: Row(
                      children: [
                        Expanded(child: heading),
                        if (broad)
                          SizedBox(
                            width: (box.maxWidth * .36).clamp(244.0, 360.0),
                            child: search,
                          ),
                        SizedBox(
                          width: broad
                              ? 178
                              : (box.maxWidth * .21).clamp(0.0, 112.0),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
            ),
            if (!broad) ...[const SizedBox(height: 14), search],
          ],
        ),
      );
    },
  );
}
