// ignore_for_file: file_names
part of 'MossExtensions.dart';

String _targetLabel(BuildContext context, _Catalog catalog, String id) {
  if (id == 'auto') return _label(context, '自动选择设备', 'Automatic');
  final device = catalog.devices[id];
  if (device == null) return '${_label(context, '已不可用', 'Unavailable')} · $id';
  return [
    if (device.local) _label(context, '本机', 'This device'),
    if (device.name.isNotEmpty) device.name,
    if (device.name.isEmpty || catalog.devices.values.any((d) => d.id != id && d.name == device.name)) id,
    if (device.platform.isNotEmpty) device.platform,
    if (!device.online) _label(context, '离线', 'Offline'),
  ].join(' · ');
}

class _ConnectorPanel extends StatefulWidget {
  const _ConnectorPanel({required this.clients, required this.catalog, required this.id});
  final GeneratedCoreProxyClients clients;
  final _Catalog catalog;
  final String id;

  @override
  State<_ConnectorPanel> createState() => _ConnectorPanelState();
}

/// A trial is always a read against the saved binding. A draft never changes
/// its destination, and no trial runs merely because the user opened the card.
class _ConnectorPanelState extends State<_ConnectorPanel> {
  late _Catalog _catalog = widget.catalog;
  _Connector get _connector => _catalog.connectors.singleWhere((c) => c.id == widget.id);
  late _Binding _draft = _connector.binding;
  bool get _dirty => _draft != _connector.binding;
  final _input = TextEditingController();
  final _output = GlobalKey();
  String? _busy;
  bool _stale = false;
  bool _saved = false;
  Object? _error;
  List<_Probe>? _probes;
  _Answer? _result;
  String tr(String zh, String en) => _label(context, zh, en);

  @override
  void dispose() {
    _input.dispose();
    super.dispose();
  }

  void _edit({String? target, String? server, bool? enabled}) {
    setState(() {
      _draft = (
        enabled: enabled ?? _draft.enabled,
        target: target ?? _draft.target,
        server: server ?? _draft.server,
      );
      _saved = false;
      _error = null;
      _probes = null;
      _result = null;
    });
  }

  Future<void> _perform(String action) async {
    if (_busy != null) return;
    final inspect = action == 'inspect' || action == 'import';
    final write = action == 'set_connector';
    final read = action == 'probe' || action == 'run';
    final catalog = _catalog;
    final connector = _connector;
    final clients = widget.clients;
    if (!inspect && (_stale || (read && (_dirty || !connector.enabled)))) return;
    setState(() {
      _busy = action;
      _error = null;
      _saved = false;
      _result = null;
      // A new query performs fresh discovery. Never show an earlier probe next to its reply.
      _probes = null;
    });
    try {
      if (action == 'import') {
        await _import(context, clients);
        if (!mounted) return;
      }
      final node = await clients.serverCoreNodeRouter.localNodeId();
      if (!mounted) return;
      if (node != catalog.local) {
        _stale = true;
        throw StateError(tr('身份已切换，请重新打开扩展中心。', 'Identity changed. Reopen Extensions.'));
      }
      final command = <String, Object?>{
        'action': inspect ? 'inspect' : action,
        if (!inspect) ...{'id': connector.id, 'expectedRevision': catalog.revision},
        if (write) ...{
          'enabled': _draft.enabled, 'target': _draft.target, 'server': _draft.server,
        },
        if (action == 'run') 'input': _input.text.trim(),
      };
      final reply = await _send(clients, node, command);
      if (!mounted) return;
      if (action == 'probe') {
        final rows = catalog.probes(connector, reply);
        // The local device is intentionally a client when hosting is off.
        _probes = connector.target == 'auto' && connector.server.isEmpty
            ? rows.where((row) => row.id != catalog.local || row.available).toList()
            : rows;
      } else if (action == 'run') {
        _result = catalog.answer(connector, reply);
      } else {
        final next = _Catalog(reply, node);
        next.verifyChange(command);
        final updated = next.connectors.singleWhere((c) => c.id == connector.id);
        // Import changes the local MCP registry independently of this draft.
        if (action != 'import' || !_dirty || next.revision != catalog.revision) {
          _draft = updated.binding;
        }
        if (updated.binding != connector.binding || updated.method != connector.method) {
          _input.clear();
        }
        _catalog = next;
        _saved = write;
        _stale = false;
      }
    } catch (error) {
      if (!mounted) return;
      _error = error;
      if (!read) _stale = true;
    } finally {
      if (mounted) {
        setState(() => _busy = null);
        if (read || _error != null) {
          WidgetsBinding.instance.addPostFrameCallback((_) {
            final result = _output.currentContext;
            if (mounted && result != null && ModalRoute.of(context)?.isCurrent == true) {
              Scrollable.ensureVisible(result, alignment: .22);
            }
          });
        }
      }
    }
  }

  Future<void> _source() async {
    try {
      if (!await launchUrl(_connector.source, mode: LaunchMode.externalApplication)) {
        throw StateError(_connector.source.toString());
      }
    } catch (error) {
      if (mounted) setState(() => _error = error);
    }
  }

  Future<void> _discard() async {
    if (_busy == 'set_connector' || !_dirty || _stale) return;
    final discard = await showDialog<bool>(
      context: context,
      builder: (dialog) => AlertDialog(
        title: Text(tr('放弃未保存的更改？', 'Discard unsaved changes?')),
        actions: [
          _Button(id: 'keep-draft', icon: Icons.edit_outlined, text: tr('继续编辑', 'Keep editing'),
            onTap: () => Navigator.pop(dialog, false)),
          _Button(id: 'discard-draft', icon: Icons.close, text: tr('放弃', 'Discard'),
            onTap: () => Navigator.pop(dialog, true)),
        ],
      ),
    );
    if (mounted && discard == true) Navigator.pop(context);
  }

  Widget _choices({
    required String id,
    required String title,
    required String selected,
    required Map<String, String> options,
    required ValueChanged<String> onChange,
  }) {
    final colors = MossChrome.of(context);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _Title(title),
        const SizedBox(height: 7),
        Wrap(
          spacing: 6, runSpacing: 6,
          children: [
            for (final entry in options.entries)
              MossPress(
                key: ValueKey('$id-${entry.key}'),
                selected: selected == entry.key,
                onTap: _busy != null || _stale ? null : () => onChange(entry.key),
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: selected == entry.key ? colors.selected : colors.composer,
                    borderRadius: BorderRadius.circular(15),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(horizontal: 13, vertical: 11),
                    child: Text(entry.value, style: TextStyle(
                      color: selected == entry.key ? colors.onSelected : colors.text,
                      fontSize: 14, fontWeight: selected == entry.key ? FontWeight.w600 : FontWeight.normal,
                    )),
                  ),
                ),
              ),
          ],
        ),
      ],
    );
  }

  Widget _configuration(_Connector connector) {
    final editable = _busy == null && !_stale;
    final validTarget = _catalog.hasTarget(_draft.target);
    final validServer = _catalog.hasServer(_draft.server);
    return _Panel(
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        _Toggle(
          id: 'connector-enabled',
          title: tr('允许本机 MOSS 使用', 'Enable for MOSS here'),
          description: tr(connector.description, connector.descriptionEn),
          active: _draft.enabled,
          onTap: editable ? () => _edit(enabled: !_draft.enabled) : null,
        ),
        const SizedBox(height: 12),
        _choices(
          id: 'target',
          title: tr('从哪台设备调用', 'Where to run'),
          selected: _draft.target,
          options: {
            'auto': _targetLabel(context, _catalog, 'auto'),
            for (final id in _catalog.devices.keys) id: _targetLabel(context, _catalog, id),
          },
          onChange: (value) => _edit(target: value),
        ),
        if (!validTarget)
          _Problem('${tr('原设备已不可用，请重新选择。', 'The previous device is unavailable. Choose a device.')} ${_draft.target}'),
        const SizedBox(height: 8),
        _Note(tr(
          '自动选择会检查同一设备空间中可用的服务。指定设备后，查询只发给它。',
          'Automatic checks services in this Space. A fixed choice sends queries only to that device.',
        )),
        const SizedBox(height: 18),
        _choices(
          id: 'server',
          title: tr('本机提供的 MCP 服务', 'MCP server hosted here'),
          selected: _draft.server,
          options: {
            '': tr('本机不提供', 'Do not host here'),
            for (final server in _catalog.servers) server: server,
          },
          onChange: (value) => _edit(server: value),
        ),
        if (!validServer)
          _Problem('${tr('服务已移除，请解绑或重新选择。', 'Server removed. Unbind or choose another.')} ${_draft.server}'),
        const SizedBox(height: 8),
        _Note(tr(
          '只用其他设备的服务时，选「本机不提供」。启用并绑定本机服务后，同一空间的设备可按现有权限调用这一项。',
          'Leave this unbound to use a remote service. An enabled local binding shares this operation with devices in this Space under their existing permissions.',
        )),
        if (_draft.enabled && _draft.target == _catalog.local && _draft.server.isEmpty)
          _Problem(tr(
            '已指定本机，请绑定本机服务才能查询。',
            'This device is the target. Bind a local server to run queries.',
          )),
        const SizedBox(height: 8),
        _Note(tr('服务名示例 · ${connector.defaultServer}', 'Example server · ${connector.defaultServer}')),
        Wrap(spacing: 10, children: [
          _Button(
            id: 'connector-import', icon: Icons.add_rounded,
            text: tr('本机导入 MCP', 'Import MCP here'),
            onTap: editable ? () => _perform('import') : null,
          ),
          _Button(
            id: 'connector-source', icon: Icons.open_in_new_rounded,
            text: tr('原项目与部署说明', 'Project and setup'),
            onTap: _busy == null ? _source : null,
          ),
        ]),
        if (_dirty && !_stale) ...[
          const SizedBox(height: 12),
          _Button(
            id: 'connector-save', icon: Icons.check_rounded, primary: true,
            text: tr('保存选择', 'Save choices'),
            onTap: editable && (!_draft.enabled || (validServer && validTarget))
                ? () => _perform('set_connector') : null,
          ),
        ],
        if (_saved)
          Align(alignment: Alignment.centerLeft, child: _Status(tr('已保存', 'Saved'), active: true)),
      ]),
    );
  }

  Widget _trial(_Connector connector) {
    final arg = connector.argument;
    final label = switch (arg) {
      'query' => tr('搜索关键词（最多 200 字）', 'Search terms (up to 200 characters)'),
      'book_id' => tr('书籍 ID（正整数）', 'Book ID (positive number)'),
      'date' => tr('日期（YYYY-MM-DD）', 'Date (YYYY-MM-DD)'),
      _ => '',
    };
    final blocked = _busy != null || _stale;
    final valid = _catalog.hasTarget(connector.target);
    return _Panel(
      child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
        _Title(tr('只读试用', 'Read-only trial')),
        const SizedBox(height: 6),
        _Note('${_targetLabel(context, _catalog, connector.target)} · ${connector.method}'),
        if (_dirty || !connector.enabled || !valid || _stale)
          _Note(_stale
              ? tr('请刷新后确认当前配置。', 'Refresh to verify the current settings.')
              : tr('启用并保存有效的设备选择后即可检查和查询。', 'Enable and save a valid device selection to check or query.'))
        else ...[
          const SizedBox(height: 10),
          if (arg != 'none')
            TextField(
              key: const ValueKey('connector-input'),
              controller: _input,
              enabled: !blocked,
              autocorrect: false,
              keyboardType: arg == 'book_id' ? TextInputType.number : TextInputType.text,
              decoration: InputDecoration(labelText: label, border: const OutlineInputBorder()),
              onChanged: (_) => setState(() => _result = null),
            ),
          const SizedBox(height: 10),
          Wrap(spacing: 8, runSpacing: 8, children: [
            _Button(
              id: 'connector-probe', icon: Icons.sensors_rounded,
              text: tr('检查设备', 'Check devices'),
              onTap: blocked ? null : () => _perform('probe'),
            ),
            _Button(
              id: 'connector-run', icon: Icons.search_rounded, primary: true,
              text: tr('查询', 'Query'),
              onTap: blocked || (arg != 'none' && _input.text.trim().isEmpty)
                  ? null : () => _perform('run'),
            ),
          ]),
        ],
        SizedBox(key: _output, height: 8),
        if (_error case final error?) _Problem(error),
        if (_probes case final rows?) ...[
          if (rows.isEmpty)
            _Note(connector.target == 'auto' && connector.server.isEmpty
                ? tr('本机不提供服务。请在同一空间的其他设备上启用此扩展并绑定服务。',
                    'Hosting is off here. Enable this extension and bind a service on another device in this Space.')
                : tr('尚无可检查的设备。', 'No devices to check.')),
          for (final device in rows)
            Padding(
              padding: const EdgeInsets.only(top: 8),
              child: Column(crossAxisAlignment: CrossAxisAlignment.start, children: [
                _Status(
                  device.available ? tr('可用', 'Available') : tr('不可用', 'Unavailable'),
                  active: device.available, warning: !device.available,
                ),
                _Note('${device.name} · ${device.id}'),
                if (device.error case final message? when message.isNotEmpty) _Problem(message),
              ]),
            ),
        ],
        if (_result case final answer?) ...[
          const SizedBox(height: 8),
          _Title(tr('查询结果', 'Query result')),
          _Note('${answer.name} · ${answer.node} · ${answer.method}'),
          const SizedBox(height: 10),
          SelectableText(
            answer.text.isEmpty ? tr('没有匹配的内容。', 'No matching content.') : answer.text,
            key: const ValueKey('connector-result'),
            style: TextStyle(color: MossChrome.of(context).ink, height: 1.5),
          ),
        ],
      ]),
    );
  }

  @override
  Widget build(BuildContext context) {
    final connector = _connector;
    return PopScope<void>(
      canPop: (!_dirty || _stale) && _busy != 'set_connector',
      onPopInvokedWithResult: (popped, _) {
        if (!popped) unawaited(_discard());
      },
      child: _Page(
        title: tr(connector.title, connector.titleEn),
        busy: _busy != null,
        onRefresh: _dirty && !_stale ? null : () => _perform('inspect'),
        child: Column(crossAxisAlignment: CrossAxisAlignment.stretch, children: [
          _configuration(connector),
          const SizedBox(height: 14),
          _trial(connector),
        ]),
      ),
    );
  }
}
