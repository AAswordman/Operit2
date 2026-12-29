// ignore_for_file: file_names
part of 'MossMemoryPage.dart';

class _SheetPrompt extends StatelessWidget {
  const _SheetPrompt(
    this.title,
    this.accent,
    this.content, {
    this.actions = const [],
  });
  final String title;
  final Color accent;
  final Widget content;
  final List<Widget> actions;
  @override
  Widget build(BuildContext context) {
    final compact = MediaQuery.sizeOf(context).width <= 360;
    return Center(
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 16),
        child: Container(
          key: const ValueKey('memory-prompt'),
          constraints: const BoxConstraints(maxWidth: 436),
          decoration: BoxDecoration(
            color: const Color(0xff12273c),
            borderRadius: BorderRadius.circular(24),
            border: Border.all(color: accent.withValues(alpha: .27)),
            boxShadow: const [
              BoxShadow(
                blurRadius: 36,
                color: Color(0x55010917),
                offset: Offset(0, 14),
              ),
            ],
          ),
          padding: EdgeInsets.fromLTRB(
            compact ? 15 : 22,
            17,
            compact ? 15 : 22,
            20,
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Row(
                children: [
                  Expanded(
                    child: Semantics(
                      namesRoute: true,
                      header: true,
                      child: Text(
                        title,
                        style: const TextStyle(
                          fontSize: 18,
                          fontWeight: FontWeight.w600,
                          height: 1.4,
                          color: _frost,
                        ),
                      ),
                    ),
                  ),
                  MemoryTool(
                    scenic: true,
                    tooltip: MaterialLocalizations.of(
                      context,
                    ).closeButtonTooltip,
                    icon: const Icon(Icons.close_rounded),
                    onPressed: () => Navigator.pop(context),
                  ),
                ],
              ),
              const SizedBox(height: 12),
              Flexible(
                child: SingleChildScrollView(
                  primary: false,
                  child: DefaultTextStyle(
                    style: TextStyle(
                      color: const Color(0xffc5d6e8),
                      fontSize: 14,
                      height: 1.7,
                      fontFamily: Theme.of(
                        context,
                      ).textTheme.bodyMedium?.fontFamily,
                    ),
                    child: content,
                  ),
                ),
              ),
              if (actions.isNotEmpty) ...[
                const SizedBox(height: 18),
                Wrap(
                  alignment: WrapAlignment.end,
                  spacing: 10,
                  runSpacing: 6,
                  children: actions,
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

class _SheetEvent extends StatelessWidget {
  const _SheetEvent({
    required this.label,
    required this.at,
    required this.content,
    required this.icon,
    required this.tint,
    this.action,
  });
  final String label, content;
  final int at;
  final IconData icon;
  final Color tint;
  final Widget? action;
  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.only(bottom: 10),
    child: _SheetBlock([
      Padding(
        padding: const EdgeInsets.all(15),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Wrap(
              spacing: 10,
              runSpacing: 4,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Icon(icon, color: tint, size: 16),
                    const SizedBox(width: 6),
                    Flexible(
                      child: Text(
                        label,
                        style: TextStyle(fontSize: 12, color: tint),
                      ),
                    ),
                  ],
                ),
                Text(
                  _date(context, at, precise: true),
                  style: const TextStyle(fontSize: 12, color: _subtle),
                ),
              ],
            ),
            if (content.isNotEmpty) ...[
              const SizedBox(height: 7),
              SelectableText(
                content,
                style: const TextStyle(
                  color: _frost,
                  fontSize: 14,
                  height: 1.7,
                ),
              ),
            ],
            if (action != null) ...[const SizedBox(height: 10), action!],
          ],
        ),
      ),
    ]),
  );
}

typedef _ExpiryChoice = ({DateTime? day});

class _ExpiryCalendar extends StatefulWidget {
  const _ExpiryCalendar(this.accent, this.initial);
  final Color accent;
  final int? initial;
  @override
  State<_ExpiryCalendar> createState() => _ExpiryCalendarState();
}

class _ExpiryCalendarState extends State<_ExpiryCalendar> {
  late final today = DateUtils.dateOnly(DateTime.now());
  late final last = DateTime(today.year + 20);
  late final selected = widget.initial == null
      ? null
      : DateUtils.dateOnly(
          DateTime.fromMillisecondsSinceEpoch(widget.initial!),
        );
  late DateTime month = DateUtils.addMonthsToMonthDate(
    selected != null && !selected!.isBefore(today) && !selected!.isAfter(last)
        ? selected!
        : today,
    0,
  );
  String tr(String zh, String en, String fr) => _label(context, zh, en, fr);
  void pick(DateTime? day) => Navigator.pop<_ExpiryChoice>(context, (day: day));

  Future<void> _year() async {
    final year = await _presentMemory<int>(
      context,
      secondary: true,
      child: Builder(
        builder: (ctx) => _SheetPrompt(
          tr('选择年份', 'Choose year', 'Choisir l’année'),
          widget.accent,
          Wrap(
            spacing: 6,
            runSpacing: 6,
            children: [
              for (int y = today.year; y <= last.year; y++)
                _SheetAction(
                  '$y',
                  () => Navigator.pop(ctx, y),
                  compact: true,
                  selected: y == month.year,
                ),
            ],
          ),
        ),
      ),
    );
    if (!mounted || year == null) return;
    final target = DateTime(year, month.month);
    setState(
      () => month = target.isAfter(last)
          ? last
          : target.isBefore(today)
          ? DateTime(today.year, today.month)
          : target,
    );
  }

  @override
  Widget build(BuildContext context) {
    final local = MaterialLocalizations.of(context);
    final firstWeekday = Localizations.localeOf(context).languageCode == 'zh'
        ? 1
        : local.firstDayOfWeekIndex;
    final start = (month.weekday - firstWeekday) % 7;
    final count = DateUtils.getDaysInMonth(month.year, month.month);
    final nextMonth = DateUtils.addMonthsToMonthDate(today, 1);
    final nextDay = math.min(
      today.day,
      DateUtils.getDaysInMonth(nextMonth.year, nextMonth.month),
    );
    Widget move(int delta) {
      final to = DateUtils.addMonthsToMonthDate(month, delta);
      final enabled =
          !to.isAfter(last) && !to.isBefore(DateTime(today.year, today.month));
      return MemoryTool(
        scenic: true,
        tooltip: delta < 0
            ? local.previousMonthTooltip
            : local.nextMonthTooltip,
        icon: Icon(
          delta < 0 ? Icons.chevron_left_rounded : Icons.chevron_right_rounded,
        ),
        onPressed: enabled ? () => setState(() => month = to) : null,
      );
    }

    Widget cell(int n) {
      if (n < 1 || n > count) return const Expanded(child: SizedBox.shrink());
      final date = DateTime(month.year, month.month, n);
      final enabled = !date.isBefore(today) && !date.isAfter(last);
      final active = date == selected;
      return Expanded(
        child: MossPress(
          selected: active,
          label: local.formatFullDate(date),
          onTap: enabled ? () => pick(date) : null,
          child: Center(
            child: Container(
              width: 36,
              height: 36,
              alignment: Alignment.center,
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(13),
                color: active ? widget.accent : Colors.transparent,
                border: date == today
                    ? Border.all(color: widget.accent.withValues(alpha: .4))
                    : null,
              ),
              child: ExcludeSemantics(
                child: FittedBox(
                  fit: BoxFit.scaleDown,
                  child: Text(
                    local.formatDecimal(n),
                    style: TextStyle(
                      color: active
                          ? MemoryInk.shadow
                          : enabled
                          ? _frost
                          : _subtle.withValues(alpha: .42),
                      fontSize: 14,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
    }

    return _SheetPrompt(
      tr('设置有效期', 'Set expiry', 'Date d’expiration'),
      widget.accent,
      Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Row(
            children: [
              move(-1),
              Expanded(
                child: Center(
                  child: _SheetAction(
                    local.formatMonthYear(month),
                    _year,
                    compact: true,
                  ),
                ),
              ),
              move(1),
            ],
          ),
          const SizedBox(height: 10),
          Row(
            children: [
              for (int i = 0; i < 7; i++)
                Expanded(
                  child: Center(
                    child: Text(
                      local.narrowWeekdays[(i + firstWeekday) % 7],
                      style: const TextStyle(color: _subtle, fontSize: 12),
                    ),
                  ),
                ),
            ],
          ),
          for (int i = 0; i < start + count; i += 7)
            Row(
              children: [for (int j = 0; j < 7; j++) cell(i + j - start + 1)],
            ),
          const SizedBox(height: 10),
          LayoutBuilder(
            builder: (context, box) {
              final options = [
                _SheetAction(
                  tr('长期', 'No expiry', 'Sans expiration'),
                  () => pick(null),
                  selected: selected == null,
                  compact: true,
                  expand: true,
                  key: const ValueKey('memory-expiry-none'),
                ),
                _SheetAction(
                  tr('一周后', 'In a week', 'Dans une semaine'),
                  () => pick(DateUtils.addDaysToDate(today, 7)),
                  compact: true,
                  expand: true,
                  key: const ValueKey('memory-expiry-week'),
                ),
                _SheetAction(
                  tr('一个月后', 'In a month', 'Dans un mois'),
                  () =>
                      pick(DateTime(nextMonth.year, nextMonth.month, nextDay)),
                  compact: true,
                  expand: true,
                  key: const ValueKey('memory-expiry-month'),
                ),
              ];
              return Wrap(
                alignment: WrapAlignment.center,
                spacing: 7,
                runSpacing: 4,
                children: [
                  for (final option in options)
                    SizedBox(width: (box.maxWidth - 14) / 3, child: option),
                ],
              );
            },
          ),
        ],
      ),
    );
  }
}

extension _MemoryPrompts on _MemorySheetState {
  Future<bool> _confirm(
    String title,
    String explanation,
    String accept, {
    String? cancel,
  }) async {
    if (_saving || _confirming) return false;
    _confirming = true;
    try {
      final answer = await _presentMemory<bool>(
        context,
        secondary: true,
        child: Builder(
          builder: (ctx) => _SheetPrompt(
            title,
            _accent,
            Text(explanation),
            actions: [
              _SheetAction(
                cancel ?? MaterialLocalizations.of(ctx).cancelButtonLabel,
                () => Navigator.pop(ctx, false),
              ),
              _SheetAction(
                accept,
                () => Navigator.pop(ctx, true),
                danger: true,
                key: const ValueKey('memory-accept'),
              ),
            ],
          ),
        ),
      );
      return answer == true;
    } finally {
      _confirming = false;
    }
  }

  Future<void> _revisions(List<Map> history) async {
    final selected = await _presentMemory<String>(
      context,
      secondary: true,
      child: Builder(
        builder: (ctx) => _SheetPrompt(
          tr('修订记录', 'Revision history', 'Historique'),
          _accent,
          Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              for (final (index, prior) in history.indexed)
                _SheetEvent(
                  label: _source(prior['source']),
                  at: prior['updatedAt'] as int,
                  icon: Icons.history,
                  tint: _accent,
                  content: prior['text'] as String,
                  action: _measured
                      ? null
                      : _SheetAction(
                          tr(
                            '载入编辑器',
                            'Load into editor',
                            'Charger dans l’éditeur',
                          ),
                          () => Navigator.pop(ctx, prior['text'] as String),
                          compact: true,
                          icon: Icons.restore,
                          key: ValueKey('memory-revision-$index'),
                        ),
                ),
            ],
          ),
        ),
      ),
    );
    if (mounted && selected != null) _edit(prior: selected);
  }

  Future<void> _evidence(List<Map> runs, List<int> stamps) {
    // Old notes only provide timestamps. Group equal display times without
    // collapsing distinct execution observations or counting them as successes.
    final bySecond = <int, int>{};
    if (runs.isEmpty) {
      for (final stamp in stamps) {
        final second = stamp ~/ Duration.millisecondsPerSecond;
        bySecond.update(second, (n) => n + 1, ifAbsent: () => 1);
      }
    }
    final successes = runs.where((e) => e['success'] == true);
    final days = successes
        .map((e) => (e['at'] as int) ~/ Duration.millisecondsPerDay)
        .toSet();
    final count = successes.length;
    final failed = runs.length - count;
    final feedback = _note?['feedback'] as Map?;
    return _presentMemory<void>(
      context,
      secondary: true,
      child: _SheetPrompt(
        runs.isNotEmpty
            ? tr('执行证据', 'Run evidence', 'Exécutions observées')
            : stamps.isEmpty
            ? tr('使用反馈', 'Feedback', 'Avis')
            : tr('记忆依据', 'Evidence', 'Indices'),
        _accent,
        Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (runs.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(bottom: 12),
                child: Text(
                  [
                    tr('成功 $count 次', 'Successful $count', 'Réussites $count'),
                    tr('失败 $failed 次', 'Failed $failed', 'Échecs $failed'),
                    tr(
                      '跨 ${days.length} 个 UTC 日',
                      'UTC days ${days.length}',
                      'Jours UTC ${days.length}',
                    ),
                  ].join(' · '),
                ),
              ),
            if (feedback != null)
              _SheetEvent(
                label: feedback['helpful'] == true
                    ? tr('反馈有效', 'Reported helpful', 'Avis positif')
                    : tr(
                        '反馈无效 · 已暂停',
                        'Reported unsuccessful · paused',
                        'Échec signalé · en pause',
                      ),
                at: feedback['at'] as int,
                icon: Icons.chat_bubble_outline_rounded,
                tint: _accent,
                content: 'Space #${feedback['version']}',
              ),
            for (final event in runs)
              _SheetEvent(
                label: event['success'] == true
                    ? tr('执行成功', 'Successful', 'Réussite')
                    : tr('执行失败', 'Failed', 'Échec'),
                at: event['at'] as int,
                icon: event['success'] == true
                    ? Icons.check_circle_outline
                    : Icons.error_outline,
                tint: event['success'] == true ? _accent : _coral,
                content:
                    '${tr('来源消息', 'Source message', 'Message source')} · ${_date(context, event['messageAt'] as int, precise: true)}',
              ),
            if (bySecond.isNotEmpty) ...[
              Padding(
                padding: const EdgeInsets.only(bottom: 12),
                child: Text(
                  tr(
                    '这些记录只包含来源时间，未记录执行结果。',
                    'Only source times are available. No outcomes were recorded.',
                    'Seules les dates des sources sont disponibles. Aucun résultat enregistré.',
                  ),
                ),
              ),
              for (final group in bySecond.entries)
                _SheetEvent(
                  label: tr(
                    '${group.value} 条依据',
                    'Evidence · ${group.value}',
                    'Indices · ${group.value}',
                  ),
                  at: group.key * Duration.millisecondsPerSecond,
                  icon: Icons.schedule_rounded,
                  tint: _accent,
                  content: '',
                ),
            ],
          ],
        ),
      ),
    );
  }

  Future<String?> _folderPrompt() => _presentMemory<String>(
    context,
    secondary: true,
    child: Builder(
      builder: (ctx) => _SheetPrompt(
        tr('选择分类', 'Choose category', 'Choisir la catégorie'),
        _accent,
        LayoutBuilder(
          builder: (context, box) {
            final two =
                box.maxWidth > 254 &&
                MediaQuery.textScalerOf(context).scale(14) <= 17;
            return Wrap(
              spacing: 6,
              runSpacing: 6,
              children: [
                for (final id in _libraryOrder.where(
                  (id) => id != 'persona' || !widget.hasPersona,
                ))
                  SizedBox(
                    width: two ? (box.maxWidth - 6) / 2 : box.maxWidth,
                    child: MossPress(
                      key: ValueKey('memory-category-$id'),
                      onTap: () => Navigator.pop(ctx, id),
                      selected: id == _folderId,
                      child: Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 11,
                          vertical: 10,
                        ),
                        decoration: BoxDecoration(
                          color: id == _folderId
                              ? _accent.withValues(alpha: .1)
                              : const Color(0x0facdbff),
                          borderRadius: BorderRadius.circular(16),
                          border: Border.all(
                            color: id == _folderId
                                ? _accent.withValues(alpha: .55)
                                : _fineLine,
                          ),
                        ),
                        child: Row(
                          children: [
                            Icon(
                              _symbol(id),
                              size: 17,
                              color: MemoryArtwork.values.byName(id).night,
                            ),
                            const SizedBox(width: 8),
                            Expanded(
                              child: Text(
                                _folder(context, id),
                                style: const TextStyle(
                                  fontSize: 13,
                                  height: 1.4,
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  ),
              ],
            );
          },
        ),
      ),
    ),
  );
}
