// ignore_for_file: file_names

import 'dart:math';
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../../../../l10n/generated/app_localizations.dart';
import '../components/ApiKeyTextField.dart';
import '../components/SettingsControlStyles.dart';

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
  final _field = GlobalKey<FormFieldState<List<core.ApiKeyInfo>>>();

  /// Updates the provider draft and refreshes the list’s form feedback.
  void _change(List<core.ApiKeyInfo> entries) {
    widget.onChanged(entries);
    _field.currentState?.didChange(entries);
  }

  /// Copies an entry while preserving imported identity and usage metadata.
  core.ApiKeyInfo _copy(core.ApiKeyInfo entry, Map<String, Object?> changes) =>
      core.ApiKeyInfo.fromJson({...entry.toJson(), ...changes});

  /// Creates one enabled, untested account.
  core.ApiKeyInfo _account(String key) => core.ApiKeyInfo(
    id: _newId(),
    key: key,
    name: '',
    isEnabled: true,
    availabilityStatus: core.ApiKeyAvailabilityStatus.untested,
    usageCount: 0,
    lastUsed: 0,
    errorCount: 0,
  );

  /// Replaces one draft entry by stable identity.
  void _replace(core.ApiKeyInfo entry) => _change([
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

  /// Parses nonempty keys that are absent from the account list.
  Iterable<String> _newKeys(String text) {
    final seen = widget.entries.map((entry) => entry.key.trim()).toSet();
    return text
        .split(RegExp(r'\r?\n'))
        .map((value) => value.trim())
        .where((value) => value.isNotEmpty && seen.add(value));
  }

  /// Opens the shared entry form for a new batch or a saved key.
  Future<void> _edit([core.ApiKeyInfo? entry]) async {
    final l10n = AppLocalizations.of(context)!;
    final name = TextEditingController(text: entry?.name);
    final keyText = TextEditingController(text: entry?.key);
    final form = GlobalKey<FormState>();
    final route = DialogRoute<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(
          entry == null
              ? l10n.settingsModelAddApiKey
              : l10n.settingsModelEditApiKey,
        ),
        content: Form(
          key: form,
          child: SizedBox(
            width: 480,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: [
                if (entry != null) ...[
                  TextField(
                    controller: name,
                    decoration: InputDecoration(
                      labelText: l10n.settingsModelApiKeyName,
                    ),
                  ),
                  const SizedBox(height: 12),
                ],
                ApiKeyTextField(
                  key: const ValueKey('pool-key-input'),
                  controller: keyText,
                  labelText: l10n.settingsModelApiKey,
                  helperText: entry == null
                      ? l10n.settingsModelPoolPaste
                      : null,
                  maxLines: entry == null ? 3 : 1,
                  validator: (text) {
                    final key = text?.trim() ?? '';
                    if (key.isEmpty) return l10n.required;
                    final duplicate = entry == null
                        ? _newKeys(key).isEmpty
                        : widget.entries.any(
                            (other) =>
                                other.id != entry.id && other.key.trim() == key,
                          );
                    return duplicate
                        ? l10n.settingsModelProviderAlreadyAdded
                        : null;
                  },
                ),
              ],
            ),
          ),
        ),
        scrollable: true,
        actions: [
          if (entry != null)
            TextButton(
              onPressed: () => Navigator.pop(context, false),
              child: Text(l10n.delete),
            ),
          TextButton(
            onPressed: () => Navigator.pop(context),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () {
              if (form.currentState!.validate()) Navigator.pop(context, true);
            },
            child: Text(entry == null ? l10n.settingsSectionAdd : l10n.save),
          ),
        ],
      ),
    );
    final saved = await Navigator.of(context).push(route);
    if (mounted && saved != null) {
      if (saved && entry == null) {
        _change([...widget.entries, ..._newKeys(keyText.text).map(_account)]);
      } else if (entry != null && saved) {
        final key = keyText.text.trim();
        _replace(
          _copy(entry, {
            'name': name.text.trim(),
            'key': key,
            if (key != entry.key) ...{
              'availabilityStatus': 'UNTESTED',
              'usageCount': 0,
              'lastUsed': 0,
              'errorCount': 0,
            },
          }),
        );
      } else if (entry != null) {
        _change(widget.entries.where((other) => other.id != entry.id).toList());
      }
    }
    await route.completed;
    name.dispose();
    keyText.dispose();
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
        _change(workingPool);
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
      _change([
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
    return '•••• $tail'.trimRight();
  }

  /// Keeps the account summary on one line with an independent trailing toggle.
  Widget _row(AppLocalizations l10n, core.ApiKeyInfo entry) => ListTile(
    key: ValueKey('account-row-${entry.id}'),
    dense: true,
    contentPadding: EdgeInsets.zero,
    minTileHeight: 32,
    minVerticalPadding: 0,
    horizontalTitleGap: 8,
    onTap: _testing ? null : () => _edit(entry),
    title: Text.rich(
      TextSpan(
        text: entry.name.isEmpty ? _masked(entry) : entry.name,
        children: [
          TextSpan(
            style: TextStyle(
              color: Theme.of(context).colorScheme.onSurfaceVariant,
            ),
            text: [
              if (entry.name.isNotEmpty) _masked(entry),
              _status(l10n, entry.availabilityStatus),
              if (entry.usageCount > 0 || entry.errorCount > 0)
                '${entry.usageCount} / ${entry.errorCount}',
            ].map((value) => ' · $value').join(),
          ),
        ],
      ),
      maxLines: 1,
      overflow: TextOverflow.ellipsis,
    ),
    trailing: Semantics(
      toggled: entry.isEnabled,
      child: SettingsEntityIconButton(
        tooltip: entry.isEnabled
            ? l10n.settingsModelPoolStopUsing
            : l10n.settingsModelPoolUseToo,
        icon: entry.isEnabled
            ? Icons.check_circle_rounded
            : Icons.circle_outlined,
        onPressed: _testing
            ? null
            : () => _replace(_copy(entry, {'isEnabled': !entry.isEnabled})),
      ),
    ),
  );

  /// Builds compact controls that also fit the mobile provider dialog.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: FormField<List<core.ApiKeyInfo>>(
        key: _field,
        initialValue: widget.entries,
        autovalidateMode: AutovalidateMode.onUserInteractionIfError,
        validator: (entries) =>
            entries!.any(
              (entry) =>
                  entry.isEnabled &&
                  entry.key.trim().isNotEmpty &&
                  entry.availabilityStatus !=
                      core.ApiKeyAvailabilityStatus.unavailable,
            )
            ? null
            : l10n.settingsModelPoolNoEligible,
        builder: (field) => Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              children: [
                Expanded(
                  child: Text(
                    l10n.settingsModelProviderAccounts,
                    style: theme.textTheme.bodyMedium?.copyWith(
                      fontWeight: OperitFontWeight.bold,
                    ),
                  ),
                ),
                if (widget.entries.isNotEmpty) ...[
                  SettingsEntityIconButton(
                    tooltip: l10n.settingsModelPoolClearMarks,
                    icon: Icons.restart_alt_rounded,
                    onPressed: _testing ? null : _resetHealth,
                  ),
                  if (widget.onTestEntry != null)
                    SettingsEntityIconButton(
                      tooltip: _testing
                          ? l10n.pause
                          : l10n.settingsModelPoolTest,
                      icon: _testing
                          ? Icons.pause_rounded
                          : Icons.speed_outlined,
                      onPressed: _testing
                          ? () => setState(() => _pause = true)
                          : _test,
                    ),
                ],
                SettingsEntityIconButton(
                  tooltip: l10n.settingsModelAddApiKey,
                  icon: Icons.add_rounded,
                  onPressed: _testing ? null : () => _edit(),
                ),
              ],
            ),
            if (widget.entries.isNotEmpty) const Divider(height: 8),
            for (final entry in widget.entries) _row(l10n, entry),
            if (field.errorText case final error?)
              Text(
                error,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.error,
                ),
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
    );
  }
}
