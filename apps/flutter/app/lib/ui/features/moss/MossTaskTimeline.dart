// ignore_for_file: file_names
part of 'MossScheduleDialog.dart';

extension _Timeline on _MossScheduleDialogState {
  String _summaryText(String raw, {required bool compact}) {
    final text = raw
        .replaceAllMapped(
          RegExp(r'\*\*([^*\n]+)\*\*|`([^`\n]+)`'),
          (m) => m[1] ?? m[2]!,
        )
        .replaceAll(RegExp(r'^#{1,6}\s+', multiLine: true), '')
        .replaceAll(RegExp(r'^[-*]\s+', multiLine: true), '• ');
    return compact ? text.replaceAll(RegExp(r'\n\s*\n'), '\n') : text;
  }

  int? _stamp(_Task task) {
    final stamp =
        task['dueAt'] ??
        task['nextRunAt'] ??
        task['firstRunAt'] ??
        task['updatedAt'];
    return stamp is int && stamp > 0 && stamp <= 8640000000000000
        ? stamp
        : null;
  }

  DateTime? _day(_Task task) {
    final at = _stamp(task);
    return at == null
        ? null
        : DateUtils.dateOnly(DateTime.fromMillisecondsSinceEpoch(at));
  }

  int _lane(_Task t) {
    if (const {
      'waiting_approval',
      'waiting_login',
      'waiting_user',
      'interrupted',
      'blocked',
      'paused',
      'failed',
    }.contains(t['status'])) {
      return 2;
    }
    if (_inFlight(t)) return 1;
    if (t['background'] != true && t['nextRunAt'] != null) return 3;
    return 4;
  }

  Color _tint(_Task t) => switch (t['status']) {
    'completed' => mossMint,
    'failed' || 'interrupted' => mossRose,
    'cancelled' || 'removing' => mossMuted,
    _ => switch (_lane(t)) {
      2 => mossGold,
      3 => mossLilac,
      _ => mossSky,
    },
  };
  IconData _stateIcon(_Task task) => switch (task['status']) {
    'completed' => Icons.check_circle_outline_rounded,
    'failed' || 'interrupted' => Icons.error_outline_rounded,
    'cancelled' => Icons.block_rounded,
    'paused' => Icons.pause_circle_outline_rounded,
    'waiting_user' ||
    'waiting_login' ||
    'waiting_approval' => Icons.chat_bubble_outline_rounded,
    'running' => Icons.graphic_eq_rounded,
    _ => Icons.schedule_rounded,
  };

  Widget _taskText(String text, Color color) => Padding(
    padding: const EdgeInsets.symmetric(vertical: 4),
    child: SelectableText(
      text,
      style: TextStyle(color: color, height: 1.5, fontSize: 14),
    ),
  );
  Widget _planStrip(List<Map> steps) => Padding(
    padding: const EdgeInsets.only(top: 9, bottom: 8),
    child: Wrap(
      spacing: 5,
      runSpacing: 5,
      children: [
        for (final step in steps)
          MossTag(
            step['key'].toString(),
            _tint({'status': step['status']}),
            icon: _stateIcon({'status': step['status']}),
          ),
      ],
    ),
  );
  Widget _taskCell(
    _TaskKey key, {
    bool first = false,
    bool last = false,
    bool focused = false,
  }) => ValueListenableBuilder<_Task?>(
    key: ValueKey(key),
    valueListenable: _cells[key]!,
    builder: (context, task, _) {
      if (task == null) return const SizedBox.shrink();
      if (focused) return _taskRow(task);
      return MossTimelineEntry(
        stamp: _stamp(task),
        first: first,
        last: last,
        color: _tint(task),
        child: _taskRow(task),
      );
    },
  );
  void _back() {
    if (_draftId != null && widget.instruction == null) {
      _change(() {
        _draftId = null;
        _externalAgent = null;
        _error = null;
        _scheduleRefresh();
      });
    } else {
      Navigator.pop(context);
    }
  }

  void _setFilter(int index) {
    if (_scroll.hasClients) _scroll.jumpTo(0);
    _change(() => _filter = index);
  }

  Widget _runPanel(MossTaskOccurrence focus) {
    final wide = MediaQuery.sizeOf(context).width >= 720;
    final target = wide ? 36.0 : 44.0;
    final close = MaterialLocalizations.of(context).closeButtonTooltip;
    final refresh = _text('刷新', 'Refresh', 'Actualiser');
    Widget tool(String label, IconData icon, VoidCallback? tap) => Tooltip(
      message: label,
      child: MossPress(
        onTap: tap,
        minimumSize: target,
        child: Center(child: Icon(icon, size: 18, color: mossMuted)),
      ),
    );
    final bar = Padding(
      padding: const EdgeInsets.fromLTRB(6, 5, 6, 3),
      child: Row(
        children: [
          Expanded(
            child: Align(
              alignment: AlignmentDirectional.centerStart,
              child: MossPress(
                minimumSize: target,
                onTap: _busy
                    ? null
                    : () {
                        _change(() => _focus = null);
                        _request(const {'kind': 'list'});
                      },
                child: Padding(
                  padding: const EdgeInsets.symmetric(horizontal: 10),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      const Icon(
                        Icons.list_alt_rounded,
                        size: 16,
                        color: mossMuted,
                      ),
                      const SizedBox(width: 7),
                      Flexible(
                        child: Text(
                          _text('查看全部任务', 'All tasks', 'Toutes les tâches'),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: const TextStyle(
                            color: mossMuted,
                            fontSize: 13,
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
          tool(
            refresh,
            Icons.refresh,
            _busy ? null : () => _request(const {'kind': 'list'}),
          ),
          tool(close, Icons.close_rounded, _back),
        ],
      ),
    );
    final body = SingleChildScrollView(
      primary: false,
      padding: const EdgeInsets.fromLTRB(16, 14, 16, 14),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          if (_error case final error?) _errorNotice(error),
          if (_refreshError case final error?) _errorNotice(error),
          if (_cells.containsKey(focus))
            _taskCell(focus, focused: true)
          else if (!_busy && _error == null && _refreshError == null)
            Text(
              _text(
                '暂未找到本次执行记录，请检查执行设备后刷新。',
                'This run is unavailable. Check the device and refresh.',
                'Exécution introuvable. Vérifiez l’appareil et actualisez.',
              ),
            ),
        ],
      ),
    );
    return CallbackShortcuts(
      bindings: {const SingleActivator(LogicalKeyboardKey.escape): _back},
      child: Focus(
        autofocus: true,
        child: Theme(
          data: mossNightTheme(context),
          child: SafeArea(
            child: Align(
              alignment: wide ? Alignment.topRight : Alignment.bottomCenter,
              child: Padding(
                padding: EdgeInsets.all(wide ? 16 : 8),
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 448),
                  child: Material(
                    key: const ValueKey('moss-task-detail-panel'),
                    color: const Color(0xff121f30),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(20),
                      side: const BorderSide(color: Color(0x35b3d1f7)),
                    ),
                    clipBehavior: Clip.antiAlias,
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        bar,
                        SizedBox(
                          height: 2,
                          child: _busy
                              ? const MemoryProgress()
                              : const Divider(
                                  height: 1,
                                  color: Color(0x1abddaff),
                                ),
                        ),
                        Flexible(child: body),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _timeline() {
    final editing = _draftId != null;
    final focus = _focus;
    if (!editing && focus != null) return _runPanel(focus);
    final small = MediaQuery.sizeOf(context).width < 550;
    final adding = _text('新建任务', 'New task', 'Nouvelle tâche');
    final refresh = _text('刷新', 'Refresh', 'Actualiser');
    final settings = _text(
      '设备与执行设置',
      'Devices and execution',
      'Appareils et exécution',
    );
    final tabs = [
      _text('全部', 'All', 'Tout'),
      _text('进行中', 'In progress', 'En cours'),
      _text('待处理', 'Attention', 'À traiter'),
      _text('定时', 'Schedules', 'Horaires'),
      _text('历史', 'History', 'Historique'),
    ];
    final visible = _tasks
        .where(
          (t) =>
              _filter == 0 ||
              (_filter == 3
                  ? t['background'] != true && t['nextRunAt'] != null
                  : _lane(t) == _filter),
        )
        .toList();
    final live = _tasks.where((t) => _lane(t) == 1).length;
    final pending = _tasks.where((t) => _lane(t) == 2).length;
    final subtitle = _text(
      '${_tasks.length} 项任务   ·   $live 项进行中   ·   $pending 项待处理',
      '${_tasks.length} tasks   ·   $live in progress   ·   $pending need attention',
      '${_tasks.length} tâches   ·   $live en cours   ·   $pending à traiter',
    );
    final notices = <Widget>[
      if (_error case final error?) _errorNotice(error),
      if (_refreshError case final error?) _errorNotice(error),
      if (!editing && _worker?.ownerReachable == false)
        Padding(
          padding: const EdgeInsets.only(bottom: 14),
          child: Text(
            _text(
              '定时设备离线。本机即时任务仍可执行。',
              'Schedule device offline. Local tasks are available.',
              'Appareil de planification hors ligne. Les tâches locales restent disponibles.',
            ),
            style: const TextStyle(color: mossGold),
          ),
        ),
    ];
    final noData = !_busy && _error == null && _refreshError == null;
    return PopScope(
      canPop: !editing || widget.instruction != null,
      onPopInvokedWithResult: (popped, _) {
        if (!popped && !_busy) _back();
      },
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.escape): () {
            if (!_busy) _back();
          },
        },
        child: Focus(
          autofocus: true,
          child: MossTimelinePage(
            maxWidth: editing ? 740 : 860,
            busy: _busy,
            bar: MemoryBar(
              leading: MemoryTool(
                tooltip: editing
                    ? AppLocalizations.of(context)!.cancel
                    : MaterialLocalizations.of(context).backButtonTooltip,
                icon: Icon(
                  editing
                      ? Icons.close_rounded
                      : Icons.arrow_back_ios_new_rounded,
                  size: 17,
                ),
                onPressed: editing && _busy ? null : _back,
              ),
              title: Text(editing ? adding : mossScheduleLabel(context)),
              actions: [
                if (!editing)
                  MemoryTool(
                    tooltip: refresh,
                    icon: const Icon(Icons.refresh),
                    onPressed: _busy
                        ? null
                        : () => _request(const {'kind': 'list'}),
                  ),
                if (!editing)
                  MemoryPill(
                    tooltip: adding,
                    primary: true,
                    icon: const Icon(Icons.add_rounded),
                    onPressed: _busy || _worker == null ? null : _newTask,
                    child: Text(adding),
                  ),
              ],
            ),
            body: editing
                ? Column(
                    children: [
                      Expanded(
                        child: SingleChildScrollView(
                          controller: _editorScroll,
                          padding: const EdgeInsets.symmetric(vertical: 14),
                          child: Container(
                            padding: EdgeInsets.all(small ? 15 : 24),
                            decoration: mossPlate(mossGold),
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.stretch,
                              children: [...notices, _editor()],
                            ),
                          ),
                        ),
                      ),
                      Padding(
                        padding: const EdgeInsets.only(bottom: 10, top: 6),
                        child: Align(
                          alignment: Alignment.centerRight,
                          child: Wrap(
                            spacing: 10,
                            children: [
                              MemoryPill(
                                onPressed: _busy ? null : _back,
                                child: Text(
                                  AppLocalizations.of(context)!.cancel,
                                ),
                              ),
                              MemoryPill.icon(
                                primary: true,
                                icon: Icon(
                                  _immediate
                                      ? Icons.play_arrow_rounded
                                      : Icons.schedule_rounded,
                                ),
                                label: Text(
                                  !_immediate
                                      ? _text(
                                          '保存任务',
                                          'Save task',
                                          'Enregistrer',
                                        )
                                      : _externalAgent != null
                                      ? _text(
                                          '创建任务',
                                          'Create task',
                                          'Créer la tâche',
                                        )
                                      : _text('开始执行', 'Start', 'Démarrer'),
                                ),
                                onPressed:
                                    _busy ||
                                        _worker == null ||
                                        (!_immediate &&
                                            !_worker!.ownerReachable)
                                    ? null
                                    : _createTask,
                              ),
                            ],
                          ),
                        ),
                      ),
                    ],
                  )
                : ListView.builder(
                    key: const PageStorageKey('moss-task-timeline'),
                    controller: _scroll,
                    padding: const EdgeInsets.only(bottom: 36),
                    cacheExtent: small ? 1400 : 650,
                    itemCount: visible.length + 1,
                    itemBuilder: (context, index) {
                      if (index == 0) {
                        return Column(
                          crossAxisAlignment: CrossAxisAlignment.stretch,
                          children: [
                            MossTimelineHeader(
                              title: _text(
                                '任务时间线',
                                'Task timeline',
                                'Chronologie',
                              ),
                              subtitle: subtitle,
                              filters: Wrap(
                                spacing: 6,
                                runSpacing: 3,
                                crossAxisAlignment: WrapCrossAlignment.center,
                                children: [
                                  for (final (i, tab) in tabs.indexed)
                                    MemoryPill(
                                      key: ValueKey('moss-task-filter-$i'),
                                      selected: _filter == i,
                                      onPressed: () => _setFilter(i),
                                      child: Text(tab),
                                    ),
                                  if (_worker != null)
                                    MemoryPill.icon(
                                      selected: _showDevices,
                                      icon: const Icon(Icons.devices_rounded),
                                      onPressed: () => _change(
                                        () => _showDevices = !_showDevices,
                                      ),
                                      label: Text(settings),
                                    ),
                                ],
                              ),
                              accessory: _showDevices
                                  ? Padding(
                                      padding: const EdgeInsets.only(top: 12),
                                      child: _executionDevices(),
                                    )
                                  : null,
                            ),
                            ...notices,
                            if (visible.isEmpty && noData)
                              Padding(
                                padding: const EdgeInsets.all(30),
                                child: Center(
                                  child: Text(
                                    _tasks.isEmpty
                                        ? _text(
                                            '还没有任务。',
                                            'No tasks yet.',
                                            'Aucune tâche.',
                                          )
                                        : _text(
                                            '此分类暂无任务',
                                            'No tasks in this category',
                                            'Aucune tâche dans cette catégorie',
                                          ),
                                    style: const TextStyle(color: mossMuted),
                                  ),
                                ),
                              ),
                          ],
                        );
                      }
                      final i = index - 1, task = visible[i];
                      return _taskCell(
                        _key(task),
                        first: i == 0 || _day(task) != _day(visible[i - 1]),
                        last:
                            i == visible.length - 1 ||
                            _day(task) != _day(visible[i + 1]),
                      );
                    },
                  ),
          ),
        ),
      ),
    );
  }
}
