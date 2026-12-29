// ignore_for_file: file_names
part of 'MossMemoryPage.dart';

class _MemorySheet extends StatefulWidget {
  const _MemorySheet({
    required this.record,
    required this.folder,
    required this.clients,
    required this.request,
    required this.sharing,
    required this.startEditing,
    required this.hasPersona,
  });
  final _Record? record;
  final GeneratedCoreProxyClients clients;
  final String folder;
  final Future<_Record> Function(_Record command) request;
  final bool sharing;
  final bool startEditing, hasPersona;

  @override
  State<_MemorySheet> createState() => _MemorySheetState();
}

typedef _Draft = ({
  String folder,
  String name,
  String text,
  bool shared,
  int? expiry,
});

class _MemorySheetState extends State<_MemorySheet> {
  final _body = TextEditingController();
  final _name = TextEditingController();
  final _scroll = ScrollController();
  final _message = ValueNotifier<String?>(null);
  Timer? _clearMessage;
  late _Record? _note = widget.record;
  late bool _editing = widget.startEditing;
  final _keys = FocusNode(
    debugLabel: 'Memory sheet shortcuts',
    skipTraversal: true,
  );
  bool _changed = false,
      _saving = false,
      _comparing = false,
      _confirming = false;
  late String _folderId;
  late bool _shared;
  int? _expiry;
  Object? _error;
  String? _refreshPath;
  late _Draft _original;
  String tr(String zh, String en, String fr) => _label(context, zh, en, fr);
  Color get _accent => MemoryArtwork.values.byName(_folderId).night;
  bool get _canShare =>
      !_measured &&
      const {
        'preferences',
        'experiences',
        'skills',
        'routes',
      }.contains(_folderId);
  bool get _measured =>
      (_note?['path'] as String?)?.startsWith('routes/observed/') == true;
  bool get _trackedFolder => _folderId == 'persona' || _folderId == 'skills';
  bool get _ratedFolder => _folderId == 'experiences' || _folderId == 'skills';
  List<Map> _maps(String key) =>
      (_note?[key] as List?)?.cast<Map>() ?? const <Map>[];
  List<Map> get _alternatives => _maps('alternatives');
  bool get _conflict => _alternatives.isNotEmpty;
  bool get _paused =>
      (_note?['feedback'] as Map?)?['helpful'] == false ||
      _note?['paused'] == true;
  bool get _blocked => _note?['promptBlocked'] == true;
  bool get _expired {
    final end = _note?['expiresAt'] as int?;
    return end != null && end <= _clock;
  }

  int get _clock => DateTime.now().millisecondsSinceEpoch;
  bool get _adoptable =>
      _note?['confirmed'] == false && !_conflict && !_blocked && !_expired;
  bool get _active =>
      _note?['confirmed'] == true &&
      !_paused &&
      !_blocked &&
      !_expired &&
      !_conflict;
  _Draft get _draft => (
    folder: _folderId,
    name: _name.text,
    text: _body.text,
    shared: _shared,
    expiry: _expiry,
  );
  String get _path =>
      _note?['path'] as String? ??
      (_name.text.trim().isEmpty
          ? _folderId
          : '$_folderId/${_name.text.trim()}');
  String _source(Object? source) => mossMemorySourceLabel(context, source);

  @override
  void initState() {
    super.initState();
    _resetDraft();
  }

  void _resetDraft() {
    final note = _note;
    final path = (note?['path'] as String?)?.split('/');
    _folderId = path?.first ?? widget.folder;
    _name.text = path?.skip(1).join('/') ?? '';
    _body.text = note?['text'] as String? ?? '';
    _shared = note?['shared'] as bool? ?? (_canShare && _folderId != 'skills');
    _expiry = note?['confirmed'] == false && note?['source'] == 'learned'
        ? null
        : note?['expiresAt'] as int?;
    _original = _draft;
    _comparing = false;
    _error = null;
  }

  @override
  void dispose() {
    _clearMessage?.cancel();
    _keys.dispose();
    _message.dispose();
    _scroll.dispose();
    _name.dispose();
    _body.dispose();
    super.dispose();
  }

  void _top() {
    _keys.requestFocus();
    if (_scroll.hasClients) _scroll.jumpTo(0);
    _message.value = null;
  }

  void _notify(String value) {
    _clearMessage?.cancel();
    _message.value = value;
    _clearMessage = Timer(
      const Duration(milliseconds: 2300),
      () => _message.value = null,
    );
  }

  void _edit({String? prior}) {
    _top();
    setState(() {
      _resetDraft();
      if (prior != null) _body.text = prior;
      _editing = true;
    });
    if (prior != null) {
      _notify(
        tr(
          '已载入旧版正文，保存后生效',
          'Earlier text loaded. Save to apply.',
          'Texte chargé. Enregistrez pour appliquer.',
        ),
      );
    }
  }

  Future<void> _exit() async {
    if (_saving || _confirming || ModalRoute.isCurrentOf(context) != true) {
      return;
    }
    if (_editing && _draft != _original) {
      final discard = await _confirm(
        tr(
          '放弃这次修改？',
          'Discard these changes?',
          'Abandonner les modifications ?',
        ),
        tr(
          '未保存的内容会丢失。',
          'Unsaved changes will be lost.',
          'Les modifications non enregistrées seront perdues.',
        ),
        tr('放弃修改', 'Discard', 'Abandonner'),
        cancel: tr('继续编辑', 'Keep editing', 'Continuer'),
      );
      if (!mounted || !discard) return;
    }
    if (_editing && _note != null) {
      _top();
      setState(() {
        _resetDraft();
        _editing = false;
      });
      return;
    }
    Navigator.pop(context, _changed);
  }

  Future<void> _forget() async {
    final ok = await _confirm(
      tr('忘掉这条记忆？', 'Forget this memory?', 'Oublier cette mémoire ?'),
      _trackedFolder
          ? tr(
              '同步移除当前条目。原对话和已经写入本机 Git 的历史版本会保留。',
              'Remove across devices. The original chat and existing local Git versions remain.',
              'Supprimer sur tous les appareils. La conversation et les versions Git locales sont conservées.',
            )
          : tr(
              '同步移除这条记忆及修订。原对话会保留。',
              'Remove this note and its revisions across devices. The original chat stays available.',
              'Supprimer cette mémoire et ses révisions sur tous les appareils. La conversation reste disponible.',
            ),
      tr('忘掉', 'Forget', 'Oublier'),
    );
    if (ok && mounted) await _write({'kind': 'forget', ..._version});
  }

  _Record get _version => {
    'path': _path,
    'version': _note?['version'] ?? 0,
    if (_conflict)
      'resolveVersions': [for (final entry in _alternatives) entry['version']],
  };
  void _saveShortcut() {
    final composing = _body.value.composing;
    if (composing.isValid && !composing.isCollapsed) return;
    unawaited(_submit());
  }

  Future<void> _submit() async {
    if (_saving || _confirming || _measured || !(_editing || _adoptable)) {
      return;
    }
    _keys.requestFocus();
    final text = _body.text.trim();
    if (text.isEmpty ||
        (_name.text.trim().isEmpty &&
            const {
              'projects',
              'devices',
              'life',
              'timeline',
              'experiences',
              'skills',
              'routes',
            }.contains(_folderId))) {
      _fail(
        tr(
          '请填写名称和内容',
          'Enter a name and text',
          'Saisissez un nom et un contenu',
        ),
      );
      return;
    }
    if (_body.text.runes.length > 2400) {
      _fail(
        tr(
          '记忆内容不能超过 2400 字符',
          'Use at most 2400 characters',
          'Limite de 2400 caractères',
        ),
      );
      return;
    }
    if (_expiry != null && _expiry! <= _clock) {
      _fail(
        tr(
          '请选择未来的日期或改为长期。',
          'Choose a future date or no expiry.',
          'Choisissez une date future ou aucune expiration.',
        ),
      );
      return;
    }
    if (_draft == _original && _active && !_comparing) {
      _top();
      setState(() => _editing = false);
      _notify(tr('内容没有变化', 'No changes', 'Aucune modification'));
      return;
    }
    await _write({
      'kind': 'save',
      ..._version,
      'text': text,
      'shared': _canShare && _shared,
      'expiresAt': _expiry,
    });
  }

  Future<void> _feedback(bool helpful) async {
    if (_saving || !_active || _editing) return;
    if (!helpful) {
      final ok = await _confirm(
        tr('暂停使用这条记忆？', 'Pause this memory?', 'Suspendre cette mémoire ?'),
        tr(
          'MOSS 会记下这次反馈，直到你重新确认才会再次使用。',
          'MOSS will record the feedback and stop using this memory until you confirm it again.',
          'MOSS enregistre cet avis et suspend cette mémoire jusqu’à votre prochaine confirmation.',
        ),
        tr('暂停使用', 'Pause', 'Suspendre'),
      );
      if (!mounted || !ok) return;
    }
    await _write({'kind': 'feedback', ..._version, 'helpful': helpful});
  }

  void _fail(Object error) {
    _top();
    setState(() => _error = error);
  }

  Future<void> _write(_Record command) async {
    if (_saving || _refreshPath != null) return;
    final path = command['path'] as String;
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      await widget.request(command);
      if (!mounted) return;
      _changed = true;
      if (const {
        'persona',
        'human/name',
        'relationship/assistant_name',
        'relationship/greeting',
        'preferences/collaboration',
      }.contains(path)) {
        MossProfileEdits.of(widget.clients).profileSaved();
      }
      if (command['kind'] == 'forget') {
        Navigator.pop(context, true);
        return;
      }
      _refreshPath = path;
      await _readSaved();
      if (mounted && _refreshPath == null) {
        _notify(
          command['kind'] == 'feedback'
              ? tr('反馈已记录', 'Feedback recorded', 'Avis enregistré')
              : tr(
                  '已保存到本机',
                  'Saved on this device',
                  'Enregistré sur cet appareil',
                ),
        );
      }
    } catch (error) {
      if (mounted) _fail(error);
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  // A write has already succeeded. A failed read can only retry the read.
  Future<void> _readSaved() async {
    final path = _refreshPath!;
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      final result = await widget.request({'kind': 'read', 'path': path});
      if (!mounted) return;
      _top();
      setState(() {
        _note = result;
        _resetDraft();
        _editing = false;
        _refreshPath = null;
      });
    } catch (error) {
      if (!mounted) return;
      _top();
      setState(() {
        _editing = false;
        _error = error;
      });
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Future<void> _compareLatest() async {
    if (_saving || _note == null) return;
    final draft = _draft;
    setState(() => _saving = true);
    try {
      final note = await widget.request({'kind': 'read', 'path': _path});
      if (!mounted) return;
      _top();
      setState(() {
        _note = note;
        _resetDraft();
        if (_editing) {
          _body.text = draft.text;
          _shared = draft.shared;
          _expiry = draft.expiry;
          _comparing = true;
        }
      });
    } catch (error) {
      if (mounted) _fail(error);
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Future<void> _growth() async {
    var restored = false;
    await openMossGrowth(
      context,
      widget.clients,
      path: _path,
      onRestored: () => restored = true,
    );
    if (!mounted || !restored) return;
    if (_folderId == 'persona') {
      MossProfileEdits.of(widget.clients).profileSaved();
    }
    Navigator.pop(context, true);
  }

  Future<void> _chooseFolder() async {
    final id = await _folderPrompt();
    if (!mounted || id == null || id == _folderId) return;
    setState(() {
      _folderId = id;
      _shared = _canShare && id != 'skills';
      _error = null;
      if (id == 'persona') _name.clear();
    });
  }

  Future<void> _pickDate() async {
    final choice = await _presentMemory<_ExpiryChoice>(
      context,
      secondary: true,
      child: _ExpiryCalendar(_accent, _expiry),
    );
    if (choice == null || !mounted) return;
    final day = choice.day;
    setState(() {
      _expiry = day == null
          ? null
          : DateTime(
              day.year,
              day.month,
              day.day,
              23,
              59,
              59,
            ).millisecondsSinceEpoch;
      _error = null;
    });
  }

  Future<void> _chooseBrowserDevice() async {
    if (_saving) return;
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      final result = await widget.request({'kind': 'browser_devices'});
      if (!mounted) return;
      final devices = (result['devices'] as List).cast<Map>();
      if (devices.isEmpty) {
        _fail(
          tr(
            '没有可执行浏览器任务的在线设备',
            'No browser device is online',
            'Aucun appareil disponible',
          ),
        );
        return;
      }
      final selected = await _presentMemory<String>(
        context,
        secondary: true,
        child: Builder(
          builder: (ctx) => _SheetPrompt(
            tr('首选浏览器设备', 'Preferred browser device', 'Appareil préféré'),
            _accent,
            _SheetBlock([
              for (final device in devices) _deviceChoice(ctx, device),
            ]),
          ),
        ),
      );
      if (!mounted || selected == null) return;
      _name.text = 'browser';
      _body.text = selected;
    } catch (error) {
      if (mounted) _fail(error);
    } finally {
      if (mounted) setState(() => _saving = false);
    }
  }

  Widget _deviceChoice(BuildContext ctx, Map device) {
    final id = device['nodeId'] as String;
    final selected = id == _body.text.trim();
    return Tooltip(
      message: id,
      child: MossPress(
        label: id,
        selected: selected,
        onTap: () => Navigator.pop(ctx, id),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 13),
          child: Row(
            children: [
              Icon(Icons.devices_outlined, size: 21, color: _accent),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      device['name'] as String,
                      style: const TextStyle(
                        color: _frost,
                        fontWeight: FontWeight.w600,
                        height: 1.45,
                      ),
                    ),
                    const SizedBox(height: 4),
                    Text(
                      '${device['platform']}  ·  ${id.length > 16 ? '…${id.substring(id.length - 12)}' : id}',
                      style: const TextStyle(fontSize: 12, color: _subtle),
                    ),
                  ],
                ),
              ),
              const SizedBox(width: 6),
              Icon(
                selected
                    ? Icons.check_circle_rounded
                    : Icons.chevron_right_rounded,
                size: 18,
                color: selected ? _accent : _subtle,
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _compare(Map version, {required bool current}) {
    final text = version['text'] as String;
    return MemoryPanel(
      margin: const EdgeInsets.only(top: 12),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (current && _alternatives.isNotEmpty)
              Text(
                tr(
                  '多个设备同时编辑，已暂停使用。比较后在下方编辑合并正文，并确认使用范围。',
                  'Conflicting edits are paused. Compare the versions, then edit the text below and confirm its scope.',
                  'Conflit de versions. Comparez, modifiez le texte et confirmez sa portée.',
                ),
                style: TextStyle(color: MemoryInk.of(context).danger),
              ),
            Text(
              [
                current
                    ? tr('本机当前版本', 'Current here', 'Version locale')
                    : tr('并发版本', 'Concurrent edit', 'Autre version'),
                _source(version['source']),
                _date(context, version['updatedAt'] as int),
                if (version['expiresAt'] case final int end)
                  '${tr('到期', 'Expires', 'Expiration')} ${_date(context, end)}',
                version['shared'] == true
                    ? tr(
                        '允许普通对话',
                        'Ordinary chats allowed',
                        'Discussions autorisées',
                      )
                    : tr('仅 Moss 使用', 'Moss only', 'MOSS uniquement'),
              ].join(' · '),
            ),
            SelectableText('Space #${version['version']}'),
            const SizedBox(height: 6),
            MossGrowthDiff(
              value: text,
              other: current ? _body.text : _note!['text'] as String,
              color: MemoryInk.of(context).gold,
            ),
            MemoryPill(
              onPressed: _saving
                  ? null
                  : () => setState(() {
                      _body.text = text;
                      _shared = version['shared'] == true;
                      _expiry = version['expiresAt'] as int?;
                    }),
              child: Text(
                tr('载入此版本', 'Use this text and scope', 'Charger cette version'),
              ),
            ),
          ],
        ),
      ),
    );
  }

  String get _status {
    if (_conflict) return tr('版本冲突', 'Conflict', 'Conflit');
    if (_blocked) return tr('已停用', 'Blocked', 'Bloquée');
    if (_paused) return tr('已暂停', 'Paused', 'En pause');
    if (_expired) return tr('已过期', 'Expired', 'Expirée');
    if (_note?['ready'] == true) {
      return tr('待确认', 'Ready to review', 'À confirmer');
    }
    if (_adoptable) return tr('学习中', 'Learning', 'En apprentissage');
    return tr('已生效', 'Active', 'Active');
  }

  String get _mode => _note == null
      ? tr('添加记忆', 'Add memory', 'Ajouter')
      : _editing
      ? tr('编辑记忆', 'Edit memory', 'Modifier la mémoire')
      : tr('记忆详情', 'Memory details', 'Détails de la mémoire');

  Widget _cover(bool compact, double inset) {
    final note = _note;
    return _SheetCover(
      key: ValueKey(_folderId),
      folder: _folderId,
      compact: compact,
      learned: note?['source'] == 'learned',
      inset: inset,
      title: note == null
          ? tr('记住一件事', 'Remember something', 'À retenir')
          : _memoryTitle(context, _path),
      routePath: _measured ? _path : null,
      mode: _mode,
      status: note == null ? null : _status,
      warning: !_active,
      source: note == null ? null : _source(note['source']),
      date: note == null ? null : _date(context, note['updatedAt'] as int),
      close: _saving ? null : _exit,
    );
  }

  Widget _notice() {
    return Padding(
      padding: const EdgeInsets.only(bottom: 14),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (_refreshPath != null)
            Text(
              tr(
                '修改已保存，重新读取详情失败。',
                'Saved, but unable to reload details.',
                'Enregistré, mais impossible de relire les détails.',
              ),
            ),
          SelectableText(
            '$_error',
            style: const TextStyle(color: _coral, fontSize: 14),
          ),
          if (_refreshPath != null)
            _SheetAction(
              tr('重新读取', 'Reload', 'Recharger'),
              _saving ? null : _readSaved,
              icon: Icons.refresh_rounded,
            )
          else if (_note != null)
            _SheetAction(
              _editing
                  ? tr(
                      '保留草稿并比较最新版',
                      'Keep draft and compare latest',
                      'Conserver le brouillon et comparer',
                    )
                  : tr('重新读取', 'Reload', 'Recharger'),
              _saving ? null : _compareLatest,
              icon: Icons.refresh_rounded,
            ),
        ],
      ),
    );
  }

  Widget _textField({bool name = false}) {
    final title = name
        ? tr('名称', 'Name', 'Nom')
        : tr('记忆内容', 'Memory', 'Contenu');
    final normal = OutlineInputBorder(
      borderRadius: BorderRadius.circular(name ? 15 : 18),
      borderSide: const BorderSide(color: Color(0x2dcce3ff)),
    );
    return Semantics(
      label: title,
      child: TextField(
        key: ValueKey(name ? 'memory-name' : 'memory-text'),
        controller: name ? _name : _body,
        readOnly: _saving,
        keyboardType: name ? TextInputType.text : TextInputType.multiline,
        textInputAction: name ? TextInputAction.next : TextInputAction.newline,
        minLines: name ? 1 : 6,
        maxLines: name ? 1 : 12,
        cursorColor: _accent,
        style: TextStyle(
          color: _frost,
          fontSize: name ? 14 : 16,
          height: name ? 1.4 : 1.76,
        ),
        decoration: InputDecoration(
          contentPadding: EdgeInsets.symmetric(
            horizontal: name ? 13 : 16,
            vertical: name ? 12 : 14,
          ),
          hintText: name
              ? tr('记忆名称', 'Memory name', 'Nom de la mémoire')
              : tr(
                  '写下你希望 MOSS 记住的事…',
                  'What should MOSS remember?',
                  'Que doit retenir MOSS ?',
                ),
          hintStyle: const TextStyle(color: _subtle),
          isDense: true,
          filled: true,
          fillColor: const Color(0x9106182a),
          enabledBorder: normal,
          border: normal,
          focusedBorder: normal.copyWith(
            borderSide: BorderSide(color: _accent),
          ),
        ),
      ),
    );
  }

  Widget _newName() => LayoutBuilder(
    builder: (context, box) {
      final picker = _SheetAction(
        _folder(context, _folderId),
        _saving ? null : _chooseFolder,
        key: const ValueKey('memory-folder-picker'),
        icon: _symbol(_folderId),
        compact: true,
      );
      if (_folderId == 'persona') {
        return Align(
          alignment: AlignmentDirectional.centerStart,
          child: picker,
        );
      }
      return Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (box.maxWidth < 315 ||
              MediaQuery.textScalerOf(context).scale(14) > 17) ...[
            picker,
            const SizedBox(height: 6),
            _textField(name: true),
          ] else
            Row(
              children: [
                Flexible(flex: 2, child: picker),
                const SizedBox(width: 10),
                Expanded(flex: 3, child: _textField(name: true)),
              ],
            ),
          const SizedBox(height: 6),
          Text(
            tr(
              '可用 / 分层，名称支持文字、数字、_ 和 -',
              'Use / for subfolders, letters, digits, _ and - for names.',
              'Utilisez / pour les dossiers et des lettres, chiffres, _ ou - pour les noms.',
            ),
            style: const TextStyle(color: _subtle, fontSize: 12, height: 1.4),
          ),
        ],
      );
    },
  );

  Widget _content(bool compact) {
    final note = _note;
    final heading = _SheetHeading(
      Icons.edit_note_rounded,
      tr('记忆内容', 'Memory', 'Contenu'),
      _accent,
    );
    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (_error != null) _notice(),
        if (_editing && (_conflict || _comparing)) ...[
          _compare(note!, current: true),
          for (final other in _alternatives) _compare(other, current: false),
          const SizedBox(height: 14),
        ],
        if (note == null) ...[_newName(), const SizedBox(height: 16)],
        if (_editing) ...[
          Row(
            children: [
              Expanded(child: heading),
              ValueListenableBuilder(
                valueListenable: _body,
                builder: (_, value, child) {
                  final n = value.text.runes.length;
                  return Text(
                    '$n / 2400',
                    style: TextStyle(
                      fontSize: 12,
                      color: n > 2400 ? _coral : _subtle,
                    ),
                  );
                },
              ),
            ],
          ),
          SizedBox(height: compact ? 10 : 14),
          _textField(),
          if (_folderId == 'routes' &&
              (note == null || note['path'] == 'routes/browser')) ...[
            const SizedBox(height: 10),
            _SheetAction(
              tr(
                '选择首选浏览器设备',
                'Choose preferred browser device',
                'Choisir l’appareil préféré',
              ),
              _saving ? null : _chooseBrowserDevice,
              icon: Icons.devices_outlined,
            ),
          ],
        ] else if (note != null) ...[
          heading,
          SizedBox(height: compact ? 9 : 14),
          SelectableText(
            note['text'] as String,
            key: const ValueKey('memory-content'),
            style: TextStyle(
              color: const Color(0xffe1ebf7),
              fontSize: compact ? 15 : 16,
              height: compact ? 1.8 : 1.94,
              letterSpacing: .16,
            ),
          ),
          if (_conflict || _blocked || _expired || _adoptable || _measured) ...[
            const SizedBox(height: 16),
            _SheetHint(
              _conflict
                  ? tr(
                      '多个设备同时编辑，已暂停使用。请比较版本并确认合并。',
                      'Conflicting edits are paused. Compare the versions before merging.',
                      'Conflit de versions. Comparez les modifications avant de fusionner.',
                    )
                  : _measured
                  ? tr(
                      '自动测量记录只可查看或忘掉。',
                      'Automatic measurements can be viewed or forgotten.',
                      'Les mesures automatiques peuvent être consultées ou oubliées.',
                    )
                  : _blocked
                  ? tr(
                      '这条记忆含敏感信息或提示控制内容，已停止用于对话。请修改后保存。',
                      'Sensitive data or prompt controls detected. Edit this note before use.',
                      'Cette note contient des données sensibles ou des instructions de contrôle. Modifiez-la avant utilisation.',
                    )
                  : _expired
                  ? tr(
                      '这条记忆已过期，修改有效期后可重新使用。',
                      'Change the expiry date to use this memory again.',
                      'Modifiez la date d’expiration pour réactiver cette mémoire.',
                    )
                  : _paused
                  ? tr(
                      '这条记忆已暂停使用，重新确认后 MOSS 才会再次使用。',
                      'Paused until you confirm this memory again.',
                      'En pause jusqu’à votre confirmation.',
                    )
                  : tr(
                      '这条记忆尚未生效，确认后 MOSS 才会使用。',
                      'Confirm to let MOSS use this memory.',
                      'Confirmez pour permettre à MOSS d’utiliser cette mémoire.',
                    ),
              _active ? _accent : MemoryInk.brass,
              icon: Icons.info_outline_rounded,
            ),
          ],
          if (_ratedFolder && _active) ...[
            SizedBox(height: compact ? 16 : 24),
            const ColoredBox(color: _fineLine, child: SizedBox(height: 1)),
            const SizedBox(height: 10),
            Wrap(
              alignment: WrapAlignment.spaceBetween,
              spacing: 6,
              runSpacing: 4,
              crossAxisAlignment: WrapCrossAlignment.center,
              children: [
                Text(
                  tr(
                    '这条记忆有帮助吗？',
                    'Was this helpful?',
                    'Cette mémoire est-elle utile ?',
                  ),
                  style: const TextStyle(fontSize: 12.5, color: _subtle),
                ),
                Wrap(
                  spacing: 6,
                  children: [
                    _SheetAction(
                      (note['feedback'] as Map?)?['helpful'] == true
                          ? tr('已记录', 'Recorded', 'Enregistré')
                          : tr('有帮助', 'Helpful', 'Utile'),
                      _saving ? null : () => _feedback(true),
                      icon: Icons.thumb_up_outlined,
                      compact: true,
                      selected: note['feedback'] != null,
                    ),
                    _SheetAction(
                      tr(
                        '无效并暂停',
                        'Unhelpful and pause',
                        'Inutile et suspendre',
                      ),
                      _saving ? null : () => _feedback(false),
                      icon: Icons.pause_circle_outline_rounded,
                      compact: true,
                    ),
                  ],
                ),
              ],
            ),
          ],
        ],
      ],
    );
  }

  Widget _settings(bool compact) {
    final note = _note;
    final history = _maps('history');
    final runs = _maps('observations');
    final evidence = (note?['evidence'] as List?)?.cast<int>() ?? const <int>[];
    final count = runs.isNotEmpty ? runs.length : evidence.length;
    final end = _editing ? _expiry : note?['expiresAt'] as int?;
    final scope = note != null && !_active
        ? tr('暂不使用', 'Inactive', 'Inactive')
        : _shared && _canShare && widget.sharing
        ? tr('普通对话可用', 'Ordinary chats', 'Discussions')
        : tr('仅 MOSS 使用', 'MOSS only', 'MOSS uniquement');
    final links = <Widget>[
      if (count > 0 || note?['feedback'] != null)
        _SheetRow(
          Icons.layers_outlined,
          count == 0
              ? tr('使用反馈', 'Feedback', 'Avis')
              : runs.isEmpty
              ? tr('记忆依据', 'Evidence', 'Indices')
              : tr('执行证据', 'Run evidence', 'Exécutions observées'),
          _accent,
          value: count == 0 ? null : tr('$count 条', '$count', '$count'),
          tap: () => _evidence(runs, evidence),
        ),
      if (history.isNotEmpty)
        _SheetRow(
          Icons.history_rounded,
          tr('修订记录', 'Revision history', 'Historique'),
          _accent,
          value: tr(
            '${history.length} 版',
            '${history.length}',
            '${history.length}',
          ),
          tap: () => _revisions(history),
        ),
      if (_trackedFolder && note != null)
        _SheetRow(
          Icons.account_tree_outlined,
          tr('本机 Git 历史', 'Local Git history', 'Historique Git local'),
          _accent,
          tap: _growth,
        ),
      if (_folderId == 'pending' && _active)
        _SheetRow(
          Icons.schedule_outlined,
          tr('设置定时跟进', 'Schedule follow-up', 'Planifier le suivi'),
          _accent,
          tap: () => openMossScheduleDialog(
            context,
            clients: widget.clients,
            instruction: _body.text.trim(),
          ),
        ),
    ];
    final privateSkill = _folderId == 'skills' && !_shared;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: [
        _SheetHeading(
          Icons.tune_rounded,
          _editing
              ? tr('使用设置', 'Settings', 'Réglages')
              : tr('使用方式', 'Usage', 'Utilisation'),
          _accent,
        ),
        SizedBox(height: compact ? 10 : 14),
        _SheetBlock([
          if (_editing && _canShare)
            _SheetRow(
              Icons.chat_bubble_outline_rounded,
              tr(
                '允许普通对话使用',
                'Available in ordinary chats',
                'Utiliser dans les discussions',
              ),
              _accent,
              key: const ValueKey('memory-sharing'),
              toggled: _shared,
              tap: () => setState(() => _shared = !_shared),
            )
          else
            _SheetRow(
              _canShare
                  ? Icons.chat_bubble_outline_rounded
                  : Icons.lock_outline_rounded,
              tr('使用范围', 'Scope', 'Portée'),
              _accent,
              value: scope,
            ),
          _SheetRow(
            Icons.calendar_today_outlined,
            _adoptable &&
                    !_editing &&
                    note?['source'] == 'learned' &&
                    end != null
                ? tr('候选保留至', 'Review by', 'À examiner avant')
                : tr('有效期', 'Expires', 'Expiration'),
            _accent,
            key: const ValueKey('memory-expiry'),
            tap: _editing ? _pickDate : null,
            value: end == null
                ? tr('长期', 'No expiry', 'Sans expiration')
                : _expiryDate(end),
          ),
        ]),
        const SizedBox(height: 10),
        Row(
          children: [
            const SizedBox(width: 4),
            const Icon(
              Icons.cloud_done_outlined,
              color: Color(0xff9acabd),
              size: 16,
            ),
            const SizedBox(width: 7),
            Expanded(
              child: Text(
                tr(
                  '通过 Space 同步到其他设备',
                  'Syncs across devices via Space',
                  'Synchronisation via Space',
                ),
                style: const TextStyle(
                  color: _subtle,
                  fontSize: 12,
                  height: 1.6,
                ),
              ),
            ),
          ],
        ),
        if (!_editing && links.isNotEmpty) ...[
          const SizedBox(height: 14),
          _SheetBlock(links),
        ],
        if (_editing ||
            _trackedFolder ||
            (_canShare && _shared && !widget.sharing)) ...[
          const SizedBox(height: 14),
          _SheetHint(
            [
              if (_canShare && _shared && !widget.sharing)
                tr(
                  '记忆设置中已关闭普通对话共享。',
                  'Sharing is off in Memory settings.',
                  'Le partage global est désactivé.',
                ),
              if (_editing)
                _canShare
                    ? tr(
                        '关闭后，只有 MOSS 能读取这条记忆。设备同步不受影响。',
                        'Turning this off limits access to MOSS. Space still syncs the note.',
                        'Désactiver limite l’accès à MOSS sans modifier la synchronisation.',
                      )
                    : tr(
                        '这类记忆仅供 MOSS 使用。',
                        'Only MOSS can use this memory.',
                        'Réservée à MOSS.',
                      ),
              if (privateSkill)
                tr(
                  '私有技能不写入 Git。',
                  'Private skills stay outside Git.',
                  'Compétences privées exclues de Git.',
                )
              else if (_editing && _folderId == 'skills')
                tr(
                  '确认共享后，符合条件的技能会保存在各设备的本机 Git 中。',
                  'Eligible shared skills are recorded in each device’s local Git history.',
                  'Les compétences partagées éligibles sont enregistrées dans le Git local de chaque appareil.',
                )
              else if (_trackedFolder &&
                  note?['gitTracked'] == false &&
                  !_editing)
                tr(
                  '当前版本未纳入本机 Git。',
                  'Current version excluded from Git.',
                  'Version exclue de Git.',
                ),
              if (_trackedFolder)
                tr(
                  '删除或转为私有不会清除已有的 Git 版本。',
                  'Deleting or making private preserves earlier Git versions.',
                  'Les anciennes versions Git sont conservées.',
                ),
            ].join(' '),
            _accent,
          ),
        ],
      ],
    );
  }

  Widget _footer(bool compact) {
    final note = _note;
    final children = <Widget>[
      if (_editing) ...[
        _SheetAction(
          MaterialLocalizations.of(context).cancelButtonLabel,
          _exit,
          key: const ValueKey('memory-cancel'),
        ),
        _SheetAction(
          _conflict
              ? tr('确认合并', 'Resolve', 'Résoudre')
              : _adoptable
              ? tr('确认采用', 'Confirm', 'Confirmer')
              : note == null
              ? tr('添加记忆', 'Add memory', 'Ajouter')
              : tr('保存修改', 'Save changes', 'Enregistrer'),
          _submit,
          icon: Icons.check_rounded,
          gold: true,
          key: const ValueKey('memory-save'),
        ),
      ] else ...[
        _SheetAction(
          tr('忘掉这条记忆', 'Forget this memory', 'Oublier cette mémoire'),
          _forget,
          key: const ValueKey('memory-forget'),
          icon: MediaQuery.sizeOf(context).width <= 360
              ? null
              : Icons.delete_outline_rounded,
          danger: true,
          compact: compact,
        ),
        if (!_measured)
          _SheetAction(
            _conflict
                ? tr('比较版本', 'Compare', 'Comparer')
                : _adoptable
                ? tr('编辑', 'Edit', 'Modifier')
                : tr('编辑记忆', 'Edit memory', 'Modifier'),
            _edit,
            key: const ValueKey('memory-edit'),
            icon: Icons.edit_outlined,
            gold: !_adoptable,
            compact: compact && _adoptable,
          ),
        if (_adoptable && !_measured)
          _SheetAction(
            tr('确认采用', 'Confirm', 'Confirmer'),
            _submit,
            key: const ValueKey('memory-adopt'),
            icon: Icons.check_rounded,
            gold: true,
          ),
      ],
    ];
    if (_refreshPath != null) {
      return Align(
        alignment: Alignment.centerRight,
        child: _SheetAction(
          MaterialLocalizations.of(context).closeButtonLabel,
          _exit,
        ),
      );
    }
    return LayoutBuilder(
      builder: (context, box) {
        final crowded =
            box.maxWidth < 440 ||
            MediaQuery.textScalerOf(context).scale(14) > 18;
        if (_editing && crowded) {
          return Row(
            children: [
              Expanded(child: children.first),
              const SizedBox(width: 8),
              Expanded(flex: 2, child: children.last),
            ],
          );
        }
        if (_editing || crowded || _measured) {
          return Wrap(
            alignment: _editing
                ? WrapAlignment.end
                : WrapAlignment.spaceBetween,
            spacing: crowded ? 4 : 10,
            runSpacing: 2,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: children,
          );
        }
        return Wrap(
          alignment: WrapAlignment.spaceBetween,
          crossAxisAlignment: WrapCrossAlignment.center,
          spacing: 8,
          runSpacing: 4,
          children: [
            children.first,
            Wrap(
              alignment: WrapAlignment.end,
              spacing: 10,
              runSpacing: 4,
              children: children.skip(1).toList(),
            ),
          ],
        );
      },
    );
  }

  double _drag = 0;

  Widget _grip() => Positioned(
    top: 0,
    left: 0,
    right: 0,
    child: Center(
      child: GestureDetector(
        key: const ValueKey('memory-grip'),
        behavior: HitTestBehavior.opaque,
        onVerticalDragUpdate: (d) =>
            setState(() => _drag = math.max(0, _drag + d.delta.dy)),
        onVerticalDragCancel: () => setState(() => _drag = 0),
        onVerticalDragEnd: (d) {
          final exit = _drag >= 72 || d.velocity.pixelsPerSecond.dy > 700;
          setState(() => _drag = 0);
          if (exit) _exit();
        },
        child: SizedBox(
          width: 138,
          height: 26,
          child: Center(
            child: Container(
              width: 34,
              height: 4,
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(3),
                color: const Color(0x57b9cdeb),
              ),
            ),
          ),
        ),
      ),
    ),
  );

  Widget _columns(bool compact, bool medium) {
    if (_refreshPath != null) {
      return _error == null ? const SizedBox(height: 48) : _notice();
    }
    if (compact) {
      return Column(
        key: const ValueKey('memory-stack'),
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: [_content(true), const SizedBox(height: 20), _settings(true)],
      );
    }
    return Row(
      key: const ValueKey('memory-columns'),
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Expanded(child: _content(false)),
        SizedBox(width: medium ? 21 : 30),
        SizedBox(width: medium ? 247 : 275, child: _settings(false)),
      ],
    );
  }

  Widget _toast() => IgnorePointer(
    child: ValueListenableBuilder(
      valueListenable: _message,
      builder: (context, message, _) => message == null
          ? const SizedBox.shrink()
          : Center(
              child: Semantics(
                liveRegion: true,
                child: Container(
                  decoration: BoxDecoration(
                    color: const Color(0xff20354c),
                    borderRadius: BorderRadius.circular(24),
                    border: Border.all(color: _accent.withValues(alpha: .18)),
                  ),
                  padding: const EdgeInsets.symmetric(
                    horizontal: 18,
                    vertical: 10,
                  ),
                  child: Text(
                    message,
                    textAlign: TextAlign.center,
                    style: const TextStyle(fontSize: 13, color: _frost),
                  ),
                ),
              ),
            ),
    ),
  );

  Widget _layout(double width, double height) {
    final mobile = width <= 480;
    final compact =
        width <= 710 || MediaQuery.textScalerOf(context).scale(14) > 18;
    final medium = width <= 825;
    final inset = compact
        ? (width <= 360 ? 16.0 : 20.0)
        : medium
        ? 24.0
        : 32.0;
    final radius = compact ? 26.0 : 30.0;
    final duration = MediaQuery.disableAnimationsOf(context) || _drag > 0
        ? Duration.zero
        : const Duration(milliseconds: 160);
    final margin = mobile
        ? EdgeInsets.only(top: height < 480 ? 4 : 18)
        : compact
        ? const EdgeInsets.all(14)
        : const EdgeInsets.symmetric(horizontal: 28, vertical: 24);
    final content = SingleChildScrollView(
      key: const ValueKey('memory-scroll'),
      controller: _scroll,
      keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Stack(children: [_cover(compact, inset), if (mobile) _grip()]),
          Padding(
            padding: EdgeInsets.fromLTRB(
              inset,
              compact ? 19 : 26,
              inset,
              compact ? 20 : 24,
            ),
            child: _columns(compact, medium),
          ),
        ],
      ),
    );
    final actions = Container(
      key: const ValueKey('memory-footer'),
      padding: EdgeInsets.fromLTRB(
        inset,
        compact ? 11 : 15,
        inset,
        compact ? 12 : 17,
      ),
      decoration: const BoxDecoration(
        color: Color(0x800a1b2c),
        border: Border(top: BorderSide(color: _fineLine)),
      ),
      child: SafeArea(top: false, child: _footer(compact)),
    );
    return Padding(
      padding: margin,
      child: Align(
        alignment: mobile ? Alignment.bottomCenter : Alignment.center,
        child: ConstrainedBox(
          constraints: BoxConstraints(maxWidth: compact ? 510 : 876),
          child: AnimatedContainer(
            key: const ValueKey('memory-sheet'),
            duration: duration,
            transform: Matrix4.translationValues(0, _drag, 0),
            clipBehavior: Clip.antiAlias,
            decoration: BoxDecoration(
              borderRadius: BorderRadius.vertical(
                top: Radius.circular(radius),
                bottom: Radius.circular(mobile ? 0 : radius),
              ),
              border: Border.all(
                color: Color.alphaBlend(
                  _accent.withValues(alpha: .29),
                  const Color(0xff0b2136),
                ),
              ),
              gradient: LinearGradient(
                begin: Alignment.topLeft,
                end: Alignment.bottomRight,
                colors: [
                  const Color(0xff152c45),
                  Color.alphaBlend(
                    _accent.withValues(alpha: .04),
                    const Color(0xff0c1b2d),
                  ),
                ],
              ),
              boxShadow: const [
                BoxShadow(
                  color: Color(0x90010917),
                  blurRadius: 60,
                  offset: Offset(0, 26),
                ),
              ],
            ),
            child: Stack(
              children: [
                ExcludeFocus(
                  excluding: _saving,
                  child: AbsorbPointer(
                    absorbing: _saving,
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        Flexible(child: content),
                        ConstrainedBox(
                          constraints: BoxConstraints(
                            maxHeight:
                                math.max(0, height - margin.vertical - 2) * .66,
                          ),
                          child: SingleChildScrollView(
                            primary: false,
                            child: actions,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
                if (_saving)
                  const Positioned(
                    left: 0,
                    right: 0,
                    top: 0,
                    child: MemoryProgress(),
                  ),
                Positioned(
                  left: 14,
                  right: 14,
                  bottom: mobile ? 78 : 86,
                  child: _toast(),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) => PopScope<bool>(
    canPop: false,
    onPopInvokedWithResult: (popped, result) {
      if (!popped) _exit();
    },
    child: CallbackShortcuts(
      bindings: {
        const SingleActivator(LogicalKeyboardKey.escape): _exit,
        if (_editing) ...{
          const SingleActivator(LogicalKeyboardKey.enter, control: true):
              _saveShortcut,
          const SingleActivator(LogicalKeyboardKey.enter, meta: true):
              _saveShortcut,
        },
      },
      child: Focus(
        focusNode: _keys,
        autofocus: true,
        child: LayoutBuilder(
          builder: (context, box) => _layout(box.maxWidth, box.maxHeight),
        ),
      ),
    ),
  );
}
