// ignore_for_file: file_names

import 'package:flutter/foundation.dart' show setEquals;
import 'package:flutter/material.dart';

import '../../../core/link/CoreLinkProtocol.dart' show CoreLinkError;
import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../l10n/AppLocalization.dart';
import '../../common/ApiErrorText.dart';

/// The addressed worker determines whether its background policy is editable.
/// An allowlist cannot grant device permissions.
Future<void> showMossExecutionPolicy(
  BuildContext context,
  GeneratedCoreProxyClients clients,
  Map<String, Object?> device,
) => showDialog<void>(
  context: context,
  barrierDismissible: false,
  builder: (_) => _PolicyDialog(clients: clients, device: device),
);

typedef _Model = ({String providerId, String modelId});

String _id(Object? value) {
  if (value is String && value.trim().isNotEmpty) return value;
  throw const FormatException('Invalid execution policy identifier');
}

_Model _model(Object? value) {
  if (value is! Map) throw const FormatException('Invalid model binding');
  return (providerId: _id(value['providerId']), modelId: _id(value['modelId']));
}

Set<String> _names(Object? value) {
  if (value is! List) throw const FormatException('Invalid tool list');
  return {for (final name in value) _id(name)};
}

sealed class _Policy {
  static _Policy parse(Object? value) {
    if (value is! Map) throw const FormatException('Invalid execution policy');
    if (value['readOnly'] == true) return _ReadOnlyPolicy(value);
    if (value.containsKey('readOnly') && value['readOnly'] != false) {
      throw const FormatException('Invalid policy access mode');
    }
    return _EditablePolicy(value);
  }

  _Policy(Map value) {
    if (value
        case {
          'maxConcurrent': final int concurrent,
          'maxSteps': final int steps,
          'running': final int active,
          'model': final selected,
        }
        when concurrent >= 1 &&
            concurrent <= 10 &&
            steps >= 1 &&
            steps <= 128 &&
            active >= 0) {
      maxConcurrent = concurrent;
      maxSteps = steps;
      running = active;
      model = selected == null ? null : _model(selected);
    } else {
      throw const FormatException('Invalid execution policy');
    }
  }

  late final int maxConcurrent;
  late final int maxSteps;
  late final int running;
  late final _Model? model;
}

/// The remote summary carries no write token or model/tool catalogue.
class _ReadOnlyPolicy extends _Policy {
  _ReadOnlyPolicy(Map value) : super(value) {
    if (value case {
      'restricted': final bool limited,
      'allowedCount': final int? count,
    } when count == null || count >= 0) {
      restricted = limited;
      allowedCount = count;
    } else {
      throw const FormatException('Invalid execution policy summary');
    }
  }

  late final bool restricted;
  late final int? allowedCount;
}

class _EditablePolicy extends _Policy {
  _EditablePolicy(Map value) : super(value) {
    if (value case {
      'revision': final String rev,
      'models': final List choices,
      'allowedTools': final allowed,
      'tools': final available,
    }) {
      revision = _id(rev);
      models = <_Model, String>{};
      for (final choice in choices) {
        final key = _model(choice);
        models[key] = _id((choice as Map)['name']);
      }
      tools = _names(available);
      allowedTools = allowed == null ? null : _names(allowed);
    } else {
      throw const FormatException('Invalid execution policy');
    }
  }

  late final String revision;
  late final Map<_Model, String> models;
  late final Set<String> tools;
  late final Set<String>? allowedTools;
}

class _PolicyDialog extends StatefulWidget {
  const _PolicyDialog({required this.clients, required this.device});

  final GeneratedCoreProxyClients clients;
  final Map<String, Object?> device;

  @override
  State<_PolicyDialog> createState() => _PolicyDialogState();
}

class _PolicyDialogState extends State<_PolicyDialog> {
  final _concurrent = TextEditingController();
  final _steps = TextEditingController();
  final _filter = TextEditingController();
  final _form = GlobalKey<FormState>();
  late final Object? _node = widget.device['nodeId'];
  _Policy? _policy;
  _Model? _selected;
  bool _restricted = false;
  final _allowed = <String>{};
  Object? _error;
  bool _busy = false;

  String _t(String zh, String en, String fr) =>
      switch (Localizations.localeOf(context).languageCode) {
        'zh' => zh,
        'fr' => fr,
        _ => en,
      };

  @override
  void initState() {
    super.initState();
    _load();
  }

  @override
  void dispose() {
    _concurrent.dispose();
    _steps.dispose();
    _filter.dispose();
    super.dispose();
  }

  Future<_Policy> _send(Map<String, Object?> command) async {
    final response = await widget.clients.chatRuntimeHolderMain
        .manageMossSchedules(targetNodeId: _id(_node), command: command);
    return _Policy.parse(response);
  }

  void _accept(_Policy policy) {
    _policy = policy;
    _filter.clear();
    _allowed.clear();
    if (policy is _EditablePolicy) {
      _concurrent.text = '${policy.maxConcurrent}';
      _steps.text = '${policy.maxSteps}';
      _selected = policy.model;
      _restricted = policy.allowedTools != null;
      if (policy.allowedTools case final allowed?) _allowed.addAll(allowed);
    } else {
      _concurrent.clear();
      _steps.clear();
      _selected = null;
      _restricted = false;
    }
  }

  Future<void> _load() async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _error = null;
      _policy = null;
    });
    try {
      final policy = await _send(const {'kind': 'execution_policy'});
      if (!mounted) return;
      _accept(policy);
    } catch (error) {
      if (mounted) _error = error;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  String? _selectionError(_EditablePolicy policy) {
    if (_selected != null && !policy.models.containsKey(_selected)) {
      return _t(
        '该模型已不可用，请重新选择',
        'Select an available model.',
        'Sélectionnez un modèle disponible.',
      );
    }
    if (_restricted && !policy.tools.containsAll(_allowed)) {
      return _t(
        '请移除已不可用的工具',
        'Remove unavailable tools.',
        'Retirez les outils indisponibles.',
      );
    }
    return null;
  }

  Future<void> _save() async {
    final policy = _policy;
    if (_busy ||
        policy is! _EditablePolicy ||
        !_form.currentState!.validate() ||
        _selectionError(policy) != null) {
      return;
    }
    final concurrent = int.parse(_concurrent.text.trim(), radix: 10);
    final steps = int.parse(_steps.text.trim(), radix: 10);
    final model = _selected;
    final allowed = _restricted ? Set.of(_allowed) : null;
    setState(() {
      _busy = true;
      _error = null;
    });
    try {
      final saved = await _send({
        'kind': 'set_execution_policy',
        'policy': {
          'revision': policy.revision,
          'maxConcurrent': concurrent,
          'maxSteps': steps,
          'model': model == null
              ? null
              : {'providerId': model.providerId, 'modelId': model.modelId},
          'allowedTools': allowed == null ? null : (allowed.toList()..sort()),
        },
      });
      if (!mounted) return;
      if (saved is! _EditablePolicy) {
        _accept(saved);
        return;
      }
      if (saved.maxConcurrent != concurrent ||
          saved.maxSteps != steps ||
          saved.model != model ||
          !setEquals(saved.allowedTools, allowed)) {
        throw StateError(
          _t(
            '设备确认值与提交值不同，请重新读取后核对。',
            'The device returned different settings. Reload to verify.',
            'Les valeurs renvoyées diffèrent. Rechargez pour vérifier.',
          ),
        );
      }
      Navigator.of(context).pop();
    } catch (error) {
      if (mounted) setState(() => _error = error);
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  Widget _number(
    TextEditingController controller,
    String field,
    String label,
    int max,
  ) => TextFormField(
    key: ValueKey('moss-policy-$field'),
    controller: controller,
    enabled: !_busy,
    keyboardType: TextInputType.number,
    decoration: InputDecoration(labelText: '$label · 1–$max', errorMaxLines: 3),
    autovalidateMode: AutovalidateMode.onUserInteraction,
    validator: (text) {
      final number = text == null ? null : int.tryParse(text.trim(), radix: 10);
      if (number == null || number < 1 || number > max) {
        return _t(
          '请输入 1–$max 的整数',
          'Enter an integer from 1 to $max.',
          'Entrez un entier de 1 à $max.',
        );
      }
      return null;
    },
  );

  String get _scopeNotice => _t(
    '新任务默认沿用发起对话的模型。设备策略只为未绑定模型的任务指定模型，工具仍受设备权限控制。',
    'New tasks inherit the chat model. This model applies to unbound tasks. Device permissions still apply.',
    'Les nouvelles tâches utilisent le modèle du chat. Ce réglage concerne les tâches sans modèle.',
  );

  Widget _summary(_ReadOnlyPolicy policy) {
    final theme = Theme.of(context);
    final model = policy.model;
    final count = policy.allowedCount;
    Widget entry(String label, String value) => Padding(
      padding: const EdgeInsets.only(top: 14),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(
            label,
            style: theme.textTheme.labelMedium?.copyWith(
              color: theme.colorScheme.onSurfaceVariant,
            ),
          ),
          const SizedBox(height: 3),
          Text(value, style: theme.textTheme.bodyLarge, softWrap: true),
        ],
      ),
    );
    return Column(
      key: const ValueKey('moss-policy-read-only'),
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Icon(
              Icons.lock_outline,
              size: 18,
              color: theme.colorScheme.primary,
            ),
            const SizedBox(width: 8),
            Expanded(
              child: Text(
                _t(
                  '远端策略只读，修改需要目标设备或直连管理员',
                  'Remote policy is read-only. Changes require the target device or a directly connected administrator.',
                  'Politique distante en lecture seule. Les modifications nécessitent l’appareil cible ou un administrateur connecté directement.',
                ),
              ),
            ),
          ],
        ),
        entry(
          _t('未绑定任务的模型', 'Model for unbound tasks', 'Modèle actif'),
          model == null
              ? _t(
                  '目标设备未提供具体模型',
                  'Model not reported by the device',
                  'Modèle non communiqué par l’appareil',
                )
              : '${model.providerId} / ${model.modelId}',
        ),
        entry(
          _t('并发任务上限', 'Concurrent tasks', 'Tâches simultanées'),
          _t(
            '${policy.maxConcurrent} · 正在执行 ${policy.running} 个任务',
            '${policy.maxConcurrent} · ${policy.running} running',
            '${policy.maxConcurrent} · ${policy.running} en cours',
          ),
        ),
        entry(
          _t('每个任务的步数上限', 'Steps per task', 'Étapes par tâche'),
          '${policy.maxSteps}',
        ),
        entry(
          _t('允许的工具数量', 'Allowed tools', 'Outils autorisés'),
          [
            if (count != null) _t('$count 个', '$count', '$count'),
            if (!policy.restricted)
              _t(
                '未额外限制',
                'No additional restriction',
                'Sans restriction supplémentaire',
              )
            else if (count == null)
              _t(
                '已限制，数量未提供',
                'Restricted, count unavailable',
                'Liste limitée, nombre non communiqué',
              ),
          ].join(' · '),
        ),
        const SizedBox(height: 12),
        Text(_scopeNotice, style: theme.textTheme.bodySmall),
      ],
    );
  }

  Widget _editor(_EditablePolicy policy) {
    final strings = context.l10n;
    final unavailable = strings.settingsModelPoolUnavailable;
    final selected = _selected;
    final options = <_Model?>[null, ...policy.models.keys];
    if (selected != null && !policy.models.containsKey(selected)) {
      options.add(selected);
    }
    String modelLabel(_Model? model) => model == null
        ? _t('跟随对话模型', 'Follow chat model', 'Modèle du chat')
        : '${policy.models[model] ?? unavailable} · ${model.providerId} / ${model.modelId}';
    final available = <String>{
      ..._allowed.difference(policy.tools),
      ...policy.tools,
    };
    final error = _selectionError(policy);
    return Form(
      key: _form,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(_scopeNotice),
          const SizedBox(height: 8),
          Text(
            _t(
              '正在执行 ${policy.running} 个任务',
              'Running tasks · ${policy.running}',
              'Tâches en cours · ${policy.running}',
            ),
          ),
          _number(
            _concurrent,
            'concurrent',
            _t('并发任务上限', 'Concurrent tasks', 'Tâches simultanées'),
            10,
          ),
          _number(
            _steps,
            'steps',
            _t('每个任务的步数上限', 'Steps per task', 'Étapes par tâche'),
            128,
          ),
          const SizedBox(height: 12),
          InputDecorator(
            decoration: InputDecoration(
              labelText: _t('未绑定任务的模型', 'Model for unbound tasks', 'Modèle de fond'),
            ),
            child: DropdownButtonHideUnderline(
              child: DropdownButton<int>(
                key: const ValueKey('moss-policy-model'),
                isExpanded: true,
                value: options.indexOf(selected),
                itemHeight: null,
                menuMaxHeight: 360,
                selectedItemBuilder: (context) => [
                  for (final model in options)
                    Align(
                      alignment: AlignmentDirectional.centerStart,
                      child: Text(
                        modelLabel(model),
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                ],
                items: [
                  for (final (index, model) in options.indexed)
                    DropdownMenuItem(
                      value: index,
                      enabled:
                          model == null || policy.models.containsKey(model),
                      child: Padding(
                        padding: const EdgeInsets.symmetric(vertical: 8),
                        child: Text(modelLabel(model)),
                      ),
                    ),
                ],
                onChanged: _busy
                    ? null
                    : (index) {
                        if (index != null) {
                          setState(() => _selected = options[index]);
                        }
                      },
              ),
            ),
          ),
          SwitchListTile(
            key: const ValueKey('moss-policy-restrict'),
            contentPadding: EdgeInsets.zero,
            title: Text(
              _t(
                '仅允许选中的工具',
                'Only selected tools',
                'Outils sélectionnés uniquement',
              ),
            ),
            subtitle: Text(
              _restricted
                  ? _t(
                      '已选 ${_allowed.length} 项，空列表禁用全部工具。',
                      '${_allowed.length} selected. An empty list blocks all tools.',
                      '${_allowed.length} sélectionnés. Une liste vide interdit tout outil.',
                    )
                  : _t(
                      '不额外限制设备已授权的工具',
                      'No additional tool restrictions',
                      'Sans restriction supplémentaire',
                    ),
            ),
            value: _restricted,
            onChanged: _busy
                ? null
                : (value) => setState(() => _restricted = value),
          ),
          if (_restricted) ...[
            TextField(
              key: const ValueKey('moss-policy-filter'),
              controller: _filter,
              enabled: !_busy,
              decoration: InputDecoration(
                prefixIcon: const Icon(Icons.search),
                labelText: strings.search,
              ),
            ),
            ValueListenableBuilder<TextEditingValue>(
              valueListenable: _filter,
              builder: (context, value, _) {
                final query = value.text.trim().toLowerCase();
                final tools = available
                    .where((name) => name.toLowerCase().contains(query))
                    .toList(growable: false);
                if (tools.isEmpty) {
                  return Padding(
                    padding: const EdgeInsets.symmetric(vertical: 10),
                    child: Text(
                      _t(
                        '没有匹配的工具',
                        'No matching tools',
                        'Aucun outil correspondant',
                      ),
                    ),
                  );
                }
                return ConstrainedBox(
                  constraints: const BoxConstraints(maxHeight: 224),
                  child: ListView.builder(
                    primary: false,
                    shrinkWrap: true,
                    itemCount: tools.length,
                    itemBuilder: (context, index) {
                      final tool = tools[index];
                      return CheckboxListTile(
                        key: ValueKey('moss-policy-tool-$tool'),
                        contentPadding: EdgeInsets.zero,
                        title: Tooltip(
                          message: tool,
                          child: Text(
                            tool,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                        subtitle: policy.tools.contains(tool)
                            ? null
                            : Text(unavailable),
                        value: _allowed.contains(tool),
                        onChanged: _busy
                            ? null
                            : (value) => setState(() {
                                if (value == true) {
                                  _allowed.add(tool);
                                } else {
                                  _allowed.remove(tool);
                                }
                              }),
                      );
                    },
                  ),
                );
              },
            ),
          ],
          if (error != null)
            Text(
              error,
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
        ],
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final policy = _policy;
    final error = _error;
    final node = [
      if (widget.device['name'] case final String name) name,
      if (widget.device['platform'] case final String platform) platform,
      if (_node case final String id) id,
    ].join(' · ');
    return PopScope(
      canPop: !_busy || policy == null,
      child: Dialog(
        insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 20),
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 520),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              Flexible(
                child: SingleChildScrollView(
                  padding: const EdgeInsets.fromLTRB(20, 20, 20, 8),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      Text(
                        _t(
                          '后台执行策略',
                          'Background execution policy',
                          'Exécution en arrière-plan',
                        ),
                        style: theme.textTheme.titleLarge,
                      ),
                      const SizedBox(height: 6),
                      Text(node, style: theme.textTheme.labelLarge),
                      const SizedBox(height: 14),
                      if (policy is _ReadOnlyPolicy) _summary(policy),
                      if (policy is _EditablePolicy) _editor(policy),
                      if (error != null)
                        SelectableText(
                          error is FormatException
                              ? _t(
                                  '设备返回的策略格式无效',
                                  'Invalid policy from device.',
                                  'Politique reçue non valide.',
                                )
                              : apiErrorText(
                                  error is CoreLinkError
                                      ? error.message
                                      : error.toString(),
                                  l10n,
                                ),
                          style: TextStyle(color: theme.colorScheme.error),
                        ),
                    ],
                  ),
                ),
              ),
              if (_busy) const LinearProgressIndicator(),
              Padding(
                padding: const EdgeInsets.fromLTRB(12, 6, 12, 10),
                child: OverflowBar(
                  spacing: 8,
                  alignment: MainAxisAlignment.end,
                  children: [
                    TextButton(
                      onPressed: _busy && policy != null
                          ? null
                          : () => Navigator.pop(context),
                      child: Text(
                        policy is _ReadOnlyPolicy ? l10n.close : l10n.cancel,
                      ),
                    ),
                    if (error != null)
                      TextButton(
                        key: const ValueKey('moss-policy-reload'),
                        onPressed: _busy ? null : _load,
                        child: Text(
                          policy == null
                              ? l10n.retry
                              : _t(
                                  '放弃修改并重载',
                                  'Discard and reload',
                                  'Annuler et recharger',
                                ),
                        ),
                      ),
                    if (policy is _EditablePolicy)
                      FilledButton(
                        key: const ValueKey('moss-policy-save'),
                        onPressed: _busy || _selectionError(policy) != null
                            ? null
                            : _save,
                        child: Text(l10n.save),
                      ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
