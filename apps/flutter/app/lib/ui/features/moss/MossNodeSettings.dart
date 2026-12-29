// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';

import '../../../core/proxy/generated/CoreProxyClients.g.dart';

typedef _Row = Map<String, Object?>;

String _label(BuildContext context, String zh, String en, String fr) =>
    switch (Localizations.localeOf(context).languageCode) {
      'zh' => zh,
      'fr' => fr,
      _ => en,
    };

String mossNodeSettingsLabel(BuildContext context) =>
    _label(context, '设备设置', 'Device settings', 'Réglages de l’appareil');

Future<void> openMossNodeSettings(
  BuildContext context, {
  required GeneratedCoreProxyClients clients,
  required String targetNodeId,
}) => Navigator.of(context, rootNavigator: true).push<void>(
  MaterialPageRoute<void>(
    builder: (_) => MossNodeSettings(
      clients: clients,
      targetNodeId: targetNodeId,
    ),
  ),
);

/// The local panel always addresses the exact node selected in the dialog.
class MossNodeSettings extends StatefulWidget {
  const MossNodeSettings({
    super.key,
    required this.clients,
    required this.targetNodeId,
  });

  final GeneratedCoreProxyClients clients;
  final String targetNodeId;

  @override
  State<MossNodeSettings> createState() => _MossNodeSettingsState();
}

class _MossNodeSettingsState extends State<MossNodeSettings> {
  _Row? _snapshot;
  Object? _error;
  String? _receipt;
  bool _busy = false;
  int _generation = 0;

  String tr(String zh, String en, String fr) => _label(context, zh, en, fr);

  @override
  void initState() {
    super.initState();
    unawaited(_refresh());
  }

  @override
  void didUpdateWidget(MossNodeSettings oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.targetNodeId != oldWidget.targetNodeId ||
        widget.clients != oldWidget.clients) {
      _snapshot = null;
      _receipt = null;
      unawaited(_refresh());
    }
  }

  Future<_Row> _send(String node, _Row command) async {
    final clients = widget.clients;
    final local = await clients.serverCoreNodeRouter.localNodeId();
    if (!mounted || node != widget.targetNodeId || clients != widget.clients) {
      throw StateError('Device selection changed');
    }
    final result = _Row.from(
      await clients.chatRuntimeHolderMain.manageMossNodeSettings(
        command: {'kind': 'node_settings', 'nodeId': node, ...command},
      ) as Map,
    );
    if (result['kind'] != 'node_settings' ||
        result['nodeId'] != node ||
        result['action'] != command['action'] ||
        result['observedAt'] is! int ||
        (result['permissions'] as Map)['callerNodeId'] != local) {
      throw StateError('Unverified node settings response');
    }
    return result;
  }

  Future<void> _refresh({String? receipt}) async {
    final generation = ++_generation;
    final node = widget.targetNodeId;
    setState(() {
      _busy = true;
      _error = null;
      _receipt = receipt;
      _snapshot = null;
    });
    try {
      final result = await _send(node, const {'action': 'inspect'});
      if (!mounted || generation != _generation) return;
      _snapshot = result;
    } catch (error) {
      if (mounted && generation == _generation) _error = error;
    } finally {
      if (mounted && generation == _generation) setState(() => _busy = false);
    }
  }

  String _pluginName(_Row plugin) {
    final language = Localizations.localeOf(context).languageCode;
    final name = (plugin['names'] as Map)[language] as String?;
    return [?name, plugin['id']].join(' · ');
  }

  String _state(bool enabled) => enabled
      ? tr('已启用', 'Enabled', 'Activé')
      : tr('已停用', 'Disabled', 'Désactivé');

  Future<void> _change(_Row plugin, bool enabled) async {
    if (_busy) return;
    final generation = _generation;
    final node = widget.targetNodeId;
    final deviceName = _snapshot!['name'] as String;
    final name = _pluginName(plugin);
    final revision = plugin['revision'] as String;
    final confirmed = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        scrollable: true,
        title: Text(enabled
            ? tr('在此设备启用插件？', 'Enable on this device?', 'Activer sur cet appareil ?')
            : tr('在此设备停用插件？', 'Disable on this device?', 'Désactiver sur cet appareil ?')),
        content: Text([
          deviceName,
          node,
          '$name · v${plugin['version']}',
          '${_state(plugin['configured'] as bool)} → ${_state(enabled)}',
          tr('只修改该设备的安装，随后读回核验。', 'Only this device changes. The result will be read back.',
              'Seule cette installation sera modifiée puis vérifiée.'),
        ].join('\n')),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(MaterialLocalizations.of(context).cancelButtonLabel),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(tr('确认更改', 'Confirm change', 'Confirmer')),
          ),
        ],
      ),
    );
    if (!mounted || confirmed != true || generation != _generation) return;
    setState(() {
      _busy = true;
      _receipt = null;
      _error = null;
    });
    try {
      final result = await _send(node, {
        'action': 'set_plugin',
        'plugin': plugin['id'],
        'enabled': enabled,
        'expectedRevision': revision,
      });
      if (!mounted || generation != _generation) return;
      final after = _Row.from(result['plugin'] as Map);
      if (result['verified'] != true || result['after'] != enabled ||
          result['before'] is! bool || result['beforeConfigured'] is! bool ||
          result['changed'] is! bool ||
          result['changed'] != (result['beforeConfigured'] != enabled) ||
          result['status'] != (result['changed'] == true ? 'updated' : 'already_set') ||
          after['id'] != plugin['id'] || after['scope'] != 'device' ||
          after['enabled'] != enabled || after['configured'] != enabled) {
        throw StateError(tr('尚未核实插件状态，请刷新此设备。', 'State unverified. Refresh this device.',
            'État non vérifié. Actualisez cet appareil.'));
      }
      final status = result['changed'] == true
          ? tr('已读回核实', 'Verified', 'Vérifié')
          : tr('原本已是此状态，未写入', 'Already set. No write.', 'Déjà configuré. Aucune écriture.');
      // Reload the full projection because another plugin may depend on this one.
      await _refresh(
        receipt: '$status · $name\n${_state(result['beforeConfigured'] as bool)} → ${_state(enabled)}',
      );
    } catch (error) {
      if (mounted && generation == _generation) {
        setState(() {
          _snapshot = null;
          _busy = false;
          _error = error;
        });
      }
    }
  }

  String _reason(String code) => switch (code) {
    'space_owned' => tr('Space 共享安装，不能只修改此设备', 'Space installation. Not device-specific.',
        'Installation Space partagée entre appareils.'),
    'permission_hook' => tr('参与工具审批，请到插件管理查看', 'Provides tool approvals. Open plugin management.',
        'Gère les autorisations. Consultez les extensions.'),
    'required_by_active_plugin' => tr('其他已启用插件依赖此项', 'Required by another active plugin',
        'Requis par une autre extension active'),
    'would_suspend_plugins' => tr('会影响其他插件，请到插件管理处理', 'Affects other plugins. Open plugin management.',
        'Affecte d’autres extensions. Consultez les extensions.'),
    'unavailable_dependencies' => tr('依赖未满足', 'Dependencies unavailable', 'Dépendances indisponibles'),
    'registry_changing' => tr('配置与运行状态正在变化，请刷新', 'Registry changing. Refresh to compare.',
        'État en cours de modification. Actualisez.'),
    _ => code,
  };

  Widget _plugin(_Row entry, bool allowed) {
    final configured = entry['configured'] as bool;
    final effective = entry['enabled'] as bool;
    final blocked = entry['blocked'] as String?;
    final editable = allowed && blocked == null && entry['scope'] == 'device';
    return SwitchListTile(
      key: ValueKey<String>(entry['id'] as String),
      title: Text(_pluginName(entry)),
      subtitle: Text([
        'v${entry['version']}',
        if (entry['scope'] == 'device') tr('本设备', 'This device', 'Cet appareil'),
        if (configured != effective)
          '${tr('配置', 'Configured', 'Configuration')} ${_state(configured)}',
        '${tr('实际', 'Effective', 'État effectif')} ${_state(effective)}',
        if (blocked != null) _reason(blocked),
      ].join(' · ')),
      value: configured,
      onChanged: !editable || _busy ? null : (value) => _change(entry, value),
    );
  }

  Widget _model(String label, Object? value, {bool moss = false}) {
    final binding = value as Map?;
    return ListTile(
      dense: true,
      title: Text(label),
      subtitle: Text(
        binding == null && !moss
            ? tr('未设置', 'Not configured', 'Non configuré')
            : binding == null || binding['followsChat'] == true
                ? tr('跟随对话模型', 'Follows chat', 'Utilise le modèle de discussion')
                : '${binding['providerId']} · ${binding['modelId']}',
      ),
    );
  }

  List<Widget> _details(_Row snapshot) {
    final permissions = snapshot['permissions'] as Map;
    final features = snapshot['capabilities'] as Map;
    final models = snapshot['models'] as Map;
    final allowed = permissions['canSetPlugin'] == true;
    final time = DateTime.fromMillisecondsSinceEpoch(snapshot['observedAt'] as int);
    final local = MaterialLocalizations.of(context);
    final labels = {
      'files': tr('文件', 'Files', 'Fichiers'),
      'terminal': tr('终端', 'Terminal', 'Terminal'),
      'browser': tr('浏览器', 'Browser', 'Navigateur'),
      'ui': tr('界面操作', 'UI automation', 'Automatisation'),
    };
    final plugins = (snapshot['plugins'] as List).cast<Map>();
    final roles = {
      'runtimeExecute': tr('执行任务', 'Run tasks', 'Exécuter'),
      'storageProvide': tr('提供存储', 'Provide storage', 'Stockage'),
      'networkRelay': tr('中继', 'Relay', 'Relais'),
      'canViewDevices': tr('查看设备', 'View devices', 'Voir les appareils'),
    };
    Widget chips(Map values, Map<String, String> names) => Wrap(
      spacing: 6,
      runSpacing: 4,
      children: [
        for (final item in names.entries)
          Chip(
            avatar: Icon(
              values[item.key] == true ? Icons.check_circle_outline : Icons.block,
              size: 18,
            ),
            label: Text(item.value),
          ),
      ],
    );
    return [
      Text('${snapshot['name']} · ${snapshot['platform']}',
          style: Theme.of(context).textTheme.titleLarge),
      SelectableText(widget.targetNodeId),
      Text([
        permissions['remote'] == true
            ? tr('远端读回', 'Read from peer', 'Lu sur le pair')
            : tr('本机读回', 'Read locally', 'Lu localement'),
        local.formatShortDate(time),
        local.formatTimeOfDay(TimeOfDay.fromDateTime(time)),
      ].join(' · ')),
      const SizedBox(height: 12),
      Card(
        child: Padding(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(tr('设备能力', 'Host capabilities', 'Fonctions de l’appareil')),
              chips(features, labels),
              const Divider(),
              Text(tr('权限 · 只读', 'Permissions · read only', 'Autorisations · lecture seule')),
              Text('${tr('目标身份', 'Target role', 'Rôle cible')} · ${permissions['targetRole']}'),
              Text('${tr('调用方身份', 'Caller role', 'Rôle appelant')} · ${permissions['callerRole']}'),
              Text('${tr('目标 AI 权限', 'Target AI access', 'Accès IA cible')} · ${permissions['aiMode']}'),
              chips(permissions, roles),
              if (!allowed)
                Text(tr('只读。远端更改需要调用方为管理员，目标设备的 AI 权限为 Full。',
                    'Read only. Remote changes require an administrator and Full AI access on the target.',
                    'Lecture seule. Un administrateur et l’accès IA Full sur la cible sont requis.')),
            ],
          ),
        ),
      ),
      Card(
        child: ExpansionTile(
          title: Text(tr('模型绑定 · 只读', 'Model bindings · read only', 'Modèles · lecture seule')),
          children: [
            _model(tr('默认对话', 'Default chat', 'Discussion'), models['chat']),
            _model('Moss', models['moss'], moss: true),
            _model(tr('记忆整理', 'Memory review', 'Mémoire'), models['memory']),
          ],
        ),
      ),
      const SizedBox(height: 16),
      Text(tr('插件', 'Plugins', 'Extensions'), style: Theme.of(context).textTheme.titleMedium),
      Text(tr('开关显示配置值，实际状态取自设备的插件管理器。', 'Switches show settings. Effective state comes from the device registry.',
          'Les interrupteurs indiquent la configuration. Le registre indique l’état effectif.')),
      if (plugins.isEmpty)
        Text(tr('没有已注册的 ToolPkg 插件。', 'No registered ToolPkg plugins.', 'Aucune extension ToolPkg.')),
      for (final plugin in plugins) _plugin(_Row.from(plugin), allowed),
    ];
  }

  @override
  Widget build(BuildContext context) => Scaffold(
    appBar: AppBar(
      title: Text(mossNodeSettingsLabel(context)),
      actions: [
        IconButton(
          onPressed: _busy ? null : _refresh,
          icon: const Icon(Icons.refresh),
          tooltip: tr('刷新当前设备', 'Refresh device', 'Actualiser'),
        ),
      ],
    ),
    body: SafeArea(
      child: Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 780),
          child: ListView(
            padding: const EdgeInsets.fromLTRB(16, 12, 16, 48),
            children: [
              if (_busy) const LinearProgressIndicator(),
              if (_receipt != null) Card(
                child: Padding(padding: const EdgeInsets.all(12), child: Text(_receipt!)),
              ),
              if (_error != null) ...[
                SelectableText(widget.targetNodeId),
                Text(tr('当前状态未核实，请刷新后再操作。', 'Current state unverified. Refresh before changing it.',
                    'État non vérifié. Actualisez avant toute modification.')),
                SelectableText('$_error', style: TextStyle(color: Theme.of(context).colorScheme.error)),
                OutlinedButton(onPressed: _busy ? null : _refresh,
                    child: Text(tr('重新读取', 'Read again', 'Relire'))),
              ],
              if (_snapshot case final data?) ..._details(data),
            ],
          ),
        ),
      ),
    ),
  );
}
