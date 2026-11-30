// ignore_for_file: file_names

import 'dart:math';
import 'package:flutter/material.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../../../../l10n/generated/app_localizations.dart';
import '../components/ApiKeyTextField.dart';

/// Edits a provider's accounts, one key each, without writing application preferences.
///
/// Every provider that takes a key shows this list; a single key is one row. Requests rotate
/// over the enabled accounts.
class ApiKeyPoolEditor extends StatefulWidget {
  /// Creates the account list and an optional explicit credential probe.
  const ApiKeyPoolEditor({
    super.key,
    required this.entries,
    required this.onChanged,
    this.onTestEntry,
    this.onTestingChanged,
    this.onResetHealth,
  });
  final List<core.ApiKeyInfo> entries;
  final ValueChanged<List<core.ApiKeyInfo>> onChanged;
  final Future<core.ApiKeyInfo> Function(core.ApiKeyInfo)? onTestEntry;
  final ValueChanged<bool>? onTestingChanged;
  final Future<void> Function()? onResetHealth;

  /// Creates state for draft dialogs and sequential availability probes.
  @override
  State<ApiKeyPoolEditor> createState() => _ApiKeyPoolEditorState();
}

class _ApiKeyPoolEditorState extends State<ApiKeyPoolEditor> {
  bool _testing = false;
  bool _pause = false;
  int _tested = 0;
  int _total = 0;
  String? _renamingId;
  final _addingController = TextEditingController();
  final _renameController = TextEditingController();

  @override
  void dispose() {
    _addingController.dispose();
    _renameController.dispose();
    super.dispose();
  }

  /// Copies an entry while preserving imported identity and usage metadata.
  core.ApiKeyInfo _copy(core.ApiKeyInfo entry, Map<String, Object?> changes) =>
      core.ApiKeyInfo.fromJson({...entry.toJson(), ...changes});

  /// Creates one enabled, untested account.
  core.ApiKeyInfo _account(String key, {String name = ''}) => core.ApiKeyInfo(
    id: _newId(),
    key: key,
    name: name,
    isEnabled: true,
    availabilityStatus: core.ApiKeyAvailabilityStatus.untested,
    usageCount: 0,
    lastUsed: 0,
    errorCount: 0,
  );

  /// Replaces one draft entry by stable identity.
  void _replace(core.ApiKeyInfo entry) => widget.onChanged([
    for (final current in widget.entries)
      current.id == entry.id ? entry : current,
  ]);

  /// Creates an opaque identifier without including the credential in metadata.
  String _newId() {
    final random = Random.secure();
    return List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
  }

  /// Adds every new line of pasted text as an account, skipping keys already listed.
  void _add(String text) {
    final seen = widget.entries.map((entry) => entry.key.trim()).toSet();
    final keys = text
        .split(RegExp(r'\r?\n'))
        .map((value) => value.trim())
        .where((value) => value.isNotEmpty && seen.add(value))
        .toList();
    if (keys.isNotEmpty) {
      widget.onChanged([
        ...widget.entries,
        for (final key in keys) _account(key),
      ]);
    }
    _addingController.clear();
  }

  /// Collects a new key or name for one account, keeping its place in the list.
  Future<void> _edit(core.ApiKeyInfo entry) async {
    final l10n = AppLocalizations.of(context)!;
    final name = TextEditingController(text: entry.name);
    final keyText = TextEditingController(text: entry.key);
    final form = GlobalKey<FormState>();
    final route = DialogRoute<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(l10n.settingsModelEditApiKey),
        content: SizedBox(
          width: 480,
          child: SingleChildScrollView(
            child: Form(
              key: form,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                children: [
                  TextFormField(
                    controller: name,
                    decoration: InputDecoration(
                      labelText: l10n.settingsModelApiKeyName,
                    ),
                  ),
                  const SizedBox(height: 12),
                  ApiKeyTextField(
                    key: const ValueKey('pool-key-input'),
                    controller: keyText,
                    labelText: l10n.settingsModelApiKey,
                  ),
                ],
              ),
            ),
          ),
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () {
              if (form.currentState!.validate()) Navigator.pop(context, true);
            },
            child: Text(l10n.save),
          ),
        ],
      ),
    );
    final saved = await Navigator.of(context).push(route);
    if (saved == true && mounted) {
      final changed = keyText.text.trim() != entry.key;
      final duplicate = widget.entries.any(
        (current) =>
            current.id != entry.id && current.key.trim() == keyText.text.trim(),
      );
      if (!duplicate && keyText.text.trim().isNotEmpty) {
        _replace(
          _copy(entry, {
            'name': name.text.trim(),
            'key': keyText.text.trim(),
            if (changed) ...{
              'availabilityStatus': 'UNTESTED',
              'usageCount': 0,
              'lastUsed': 0,
              'errorCount': 0,
            },
          }),
        );
      }
    }
    await route.completed;
    name.dispose();
    keyText.dispose();
  }

  /// Renames one account in place when its inline field is submitted or left.
  void _commitRename(core.ApiKeyInfo entry, String name) {
    if (_renamingId != entry.id) {
      return;
    }
    setState(() => _renamingId = null);
    final trimmed = name.trim();
    if (trimmed != entry.name) {
      _replace(_copy(entry, {'name': trimmed}));
    }
  }

  /// Tests enabled, untested entries and pauses after any in-flight probe finishes.
  Future<void> _test() async {
    final pending = widget.entries
        .where(
          (entry) =>
              entry.isEnabled &&
              entry.availabilityStatus ==
                  core.ApiKeyAvailabilityStatus.untested,
        )
        .toList();
    setState(() {
      _testing = true;
      _pause = false;
      _tested = 0;
      _total = pending.length;
    });
    widget.onTestingChanged?.call(true);
    var workingPool = List.of(widget.entries);
    try {
      for (final entry in pending) {
        if (_pause || !mounted) break;
        final result = await widget.onTestEntry!(entry);
        if (!mounted) break;
        workingPool = [
          for (final current in workingPool)
            current.id == result.id ? result : current,
        ];
        widget.onChanged(workingPool);
        setState(() => _tested++);
      }
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text(error.toString())));
      }
    } finally {
      if (mounted) {
        setState(() => _testing = false);
        widget.onTestingChanged?.call(false);
      }
    }
  }

  /// Clears explicit test marks and the runtime's temporary credential fault state.
  Future<void> _resetHealth() async {
    try {
      await widget.onResetHealth?.call();
      if (!mounted) return;
      widget.onChanged([
        for (final entry in widget.entries)
          _copy(entry, {'availabilityStatus': 'UNTESTED'}),
      ]);
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  /// Maps persisted availability values to localized labels.
  String _status(
    AppLocalizations l10n,
    core.ApiKeyAvailabilityStatus status,
  ) => switch (status) {
    core.ApiKeyAvailabilityStatus.untested => l10n.settingsModelPoolUntested,
    core.ApiKeyAvailabilityStatus.available => l10n.settingsModelPoolAvailable,
    core.ApiKeyAvailabilityStatus.unavailable =>
      l10n.settingsModelPoolUnavailable,
  };

  /// Shows the key's last characters only, so a list never prints a credential.
  String _masked(core.ApiKeyInfo entry) {
    final key = entry.key.trim();
    final tail = key.length <= 4 ? '' : key.substring(key.length - 4);
    return '••••••••$tail';
  }

  /// Builds the name, or the masked key for an unnamed account, and its inline rename field.
  Widget _name(AppLocalizations l10n, core.ApiKeyInfo entry) {
    final style = Theme.of(context).textTheme.bodyMedium;
    if (_renamingId == entry.id) {
      return Focus(
        key: ValueKey('account-rename-${entry.id}'),
        onFocusChange: (focused) {
          if (!focused && _renamingId == entry.id) {
            _commitRename(entry, _renameController.text);
          }
        },
        child: TextField(
          autofocus: true,
          controller: _renameController,
          style: style,
          decoration: InputDecoration(hintText: l10n.settingsModelApiKeyName),
          onSubmitted: (value) => _commitRename(entry, value),
        ),
      );
    }
    final label = entry.name.isEmpty ? _masked(entry) : entry.name;
    return InkWell(
      key: ValueKey('account-name-${entry.id}'),
      onTap: _testing
          ? null
          : () => setState(() {
              _renameController.text = entry.name;
              _renamingId = entry.id;
            }),
      child: Text(label, maxLines: 1, overflow: TextOverflow.ellipsis),
    );
  }

  /// Builds one account row: its switch, name, masked key and actions.
  Widget _row(AppLocalizations l10n, core.ApiKeyInfo entry) => Padding(
    key: ValueKey('account-row-${entry.id}'),
    padding: const EdgeInsets.symmetric(vertical: 2),
    child: Row(
      children: [
        Tooltip(
          message: entry.isEnabled
              ? l10n.settingsModelPoolStopUsing
              : l10n.settingsModelPoolUseToo,
          child: Checkbox(
            value: entry.isEnabled,
            onChanged: _testing
                ? null
                : (value) =>
                      _replace(_copy(entry, {'isEnabled': value ?? true})),
          ),
        ),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              _name(l10n, entry),
              Text(
                '${entry.name.isEmpty ? '' : '${_masked(entry)} · '}${_status(l10n, entry.availabilityStatus)} · ${entry.usageCount} / ${entry.errorCount}',
                style: Theme.of(context).textTheme.bodySmall,
              ),
            ],
          ),
        ),
        IconButton(
          tooltip: l10n.settingsModelEditApiKey,
          onPressed: _testing ? null : () => _edit(entry),
          icon: const Icon(Icons.edit_outlined),
        ),
        IconButton(
          tooltip: l10n.delete,
          onPressed: _testing
              ? null
              : () => widget.onChanged([
                  for (final current in widget.entries)
                    if (current.id != entry.id) current,
                ]),
          icon: const Icon(Icons.delete_outline),
        ),
      ],
    ),
  );

  /// Builds compact controls that also fit the mobile provider dialog.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: InputDecorator(
        decoration: const InputDecoration(
          contentPadding: EdgeInsets.symmetric(horizontal: 12, vertical: 4),
        ),
        child: FormField<bool>(
          validator: (_) {
            final enabled = widget.entries.where(
              (entry) => entry.isEnabled && entry.key.trim().isNotEmpty,
            );
            return !enabled.any(
                  (entry) =>
                      entry.availabilityStatus !=
                      core.ApiKeyAvailabilityStatus.unavailable,
                )
                ? l10n.settingsModelPoolNoEligible
                : null;
          },
          builder: (field) => Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Wrap(
                alignment: WrapAlignment.spaceBetween,
                crossAxisAlignment: WrapCrossAlignment.center,
                spacing: 4,
                children: [
                  Text(
                    l10n.settingsModelProviderAccounts,
                    style: theme.textTheme.bodyMedium?.copyWith(
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                  Wrap(
                    spacing: 4,
                    children: [
                      if (widget.entries.isNotEmpty)
                        TextButton(
                          onPressed: _testing ? null : _resetHealth,
                          child: Text(l10n.settingsModelPoolClearMarks),
                        ),
                      if (widget.onTestEntry != null)
                        TextButton(
                          onPressed: _testing
                              ? () => setState(() => _pause = true)
                              : _test,
                          child: Text(
                            _testing ? l10n.pause : l10n.settingsModelPoolTest,
                          ),
                        ),
                    ],
                  ),
                ],
              ),
              for (final entry in widget.entries) _row(l10n, entry),
              Row(
                key: const ValueKey('account-add-row'),
                children: [
                  Expanded(
                    child: ApiKeyTextField(
                      key: const ValueKey('account-add-input'),
                      controller: _addingController,
                      labelText: l10n.settingsModelProviderAddAccountKey,
                      helperText: l10n.settingsModelPoolPaste,
                      maxLines: 3,
                    ),
                  ),
                  IconButton(
                    tooltip: l10n.settingsModelAddApiKey,
                    onPressed: _testing
                        ? null
                        : () => _add(_addingController.text),
                    icon: const Icon(Icons.add),
                  ),
                ],
              ),
              if (field.hasError)
                Text(
                  field.errorText!,
                  style: TextStyle(color: theme.colorScheme.error),
                ),
              if (_testing) ...[
                const LinearProgressIndicator(),
                Text(l10n.settingsModelTestProgress(_tested, _total)),
              ],
              if (widget.onTestEntry == null && widget.entries.isNotEmpty)
                Text(
                  l10n.settingsModelPoolNeedsModel,
                  style: theme.textTheme.bodySmall,
                ),
            ],
          ),
        ),
      ),
    );
  }
}
