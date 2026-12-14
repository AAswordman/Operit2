// ignore_for_file: file_names

import 'dart:async';
import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/l10n/AppLocalization.dart';
import '../components/ApiKeyTextField.dart';
import '../components/SettingsControlStyles.dart';
import '../components/SettingsSatinControls.dart';
import '../data/UsageFormatters.dart';

/// Magpie-inspired inline API key pool editor: supports inline single/batch
/// adding, copy-all, per-key rate/concurrency/spend settings, preferred key
/// selection, enable/disable toggling, removal, and health checks.
class ApiKeyPoolEditor extends StatefulWidget {
  const ApiKeyPoolEditor({
    super.key,
    required this.entries,
    required this.onChanged,
    this.preferredKeyIndex = 0,
    this.onPreferredChanged,
    this.onTestEntry,
    this.onTestingChanged,
    this.onResetHealth,
    this.keySnapshots = const <String, core.KeyQuotaSnapshot>{},
    this.compact = false,
  });

  final List<core.ApiKeyInfo> entries;
  final ValueChanged<List<core.ApiKeyInfo>> onChanged;
  final int preferredKeyIndex;
  final ValueChanged<int>? onPreferredChanged;
  final Future<core.ApiKeyInfo> Function(core.ApiKeyInfo)? onTestEntry;
  final ValueChanged<bool>? onTestingChanged;
  final Future<void> Function()? onResetHealth;
  final Map<String, core.KeyQuotaSnapshot> keySnapshots;
  final bool compact;

  @override
  State<ApiKeyPoolEditor> createState() => _ApiKeyPoolEditorState();
}

class _ApiKeyPoolEditorState extends State<ApiKeyPoolEditor> {
  bool _testing = false;
  bool _pause = false;
  int _tested = 0;
  int _total = 0;
  bool _addingInline = false;
  bool _addingBulk = false;
  bool _copiedAll = false;
  String? _copiedKeyId;
  Timer? _copyTimer;
  final _inlineNameController = TextEditingController();
  final _inlineKeyController = TextEditingController();
  final _inlineFocusNode = FocusNode();
  final _field = GlobalKey<FormFieldState<List<core.ApiKeyInfo>>>();

  @override
  void dispose() {
    _copyTimer?.cancel();
    _inlineNameController.dispose();
    _inlineKeyController.dispose();
    _inlineFocusNode.dispose();
    super.dispose();
  }

  void _change(List<core.ApiKeyInfo> entries) {
    widget.onChanged(entries);
    _field.currentState?.didChange(entries);
  }

  core.ApiKeyInfo _copy(core.ApiKeyInfo entry, Map<String, Object?> changes) =>
      core.ApiKeyInfo.fromJson({...entry.toJson(), ...changes});

  core.ApiKeyInfo _account(String key, {String name = ''}) => core.ApiKeyInfo(
    id: _newId(),
    key: key,
    name: name,
    isEnabled: true,
    availabilityStatus: core.ApiKeyAvailabilityStatus.untested,
    usageCount: 0,
    lastUsed: 0,
    errorCount: 0,
    priceRate: null,
    maxConcurrentRequests: null,
    spendCap: null,
    protocolFilter: null,
    modelFilters: const <String>[],
  );

  void _replace(core.ApiKeyInfo entry) => _change([
    for (final current in widget.entries)
      current.id == entry.id ? entry : current,
  ]);

  String _newId() {
    final random = Random.secure();
    return List.generate(
      16,
      (_) => random.nextInt(256).toRadixString(16).padLeft(2, '0'),
    ).join();
  }

  Iterable<String> _splitKeyTokens(String text) {
    return text
        .split(RegExp(r'[\r\n,\s]+'))
        .map((value) => value.trim())
        .where((value) => value.isNotEmpty);
  }

  Iterable<String> _newKeys(String text, {bool multiSeparator = false}) {
    final seen = widget.entries.map((entry) => entry.key.trim()).toSet();
    final parts = multiSeparator
        ? _splitKeyTokens(text)
        : text
              .split(RegExp(r'\r?\n'))
              .map((value) => value.trim())
              .where((value) => value.isNotEmpty);
    return parts.where((value) => seen.add(value));
  }

  int get _effectivePreferredIndex {
    if (widget.entries.isEmpty) {
      return -1;
    }
    if (widget.preferredKeyIndex >= 0 &&
        widget.preferredKeyIndex < widget.entries.length &&
        widget.entries[widget.preferredKeyIndex].isEnabled) {
      return widget.preferredKeyIndex;
    }
    return widget.entries.indexWhere((entry) => entry.isEnabled);
  }

  void _makePreferred(int index) {
    if (index < 0 || index >= widget.entries.length) {
      return;
    }
    final entry = widget.entries[index];
    final updatedEntry = entry.isEnabled
        ? entry
        : _copy(entry, {'isEnabled': true});
    if (widget.onPreferredChanged != null) {
      if (!entry.isEnabled) {
        _replace(updatedEntry);
      }
      widget.onPreferredChanged!(index);
      return;
    }
    final reordered = <core.ApiKeyInfo>[
      updatedEntry,
      for (var i = 0; i < widget.entries.length; i++)
        if (i != index) widget.entries[i],
    ];
    _change(reordered);
  }

  void _startInlineAdd({bool bulk = false}) {
    setState(() {
      _addingInline = true;
      _addingBulk = bulk;
      _inlineNameController.clear();
      _inlineKeyController.clear();
    });
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        _inlineFocusNode.requestFocus();
      }
    });
  }

  void _cancelInlineAdd() {
    setState(() {
      _addingInline = false;
      _addingBulk = false;
      _inlineNameController.clear();
      _inlineKeyController.clear();
    });
  }

  void _submitInlineAdd() {
    final raw = _inlineKeyController.text.trim();
    if (raw.isEmpty) {
      return;
    }
    if (_addingBulk) {
      final fresh = _newKeys(raw, multiSeparator: true).map(_account).toList();
      if (fresh.isEmpty) {
        _cancelInlineAdd();
        return;
      }
      _change([...widget.entries, ...fresh]);
      _cancelInlineAdd();
      return;
    }
    final freshSingle = _newKeys(raw, multiSeparator: true).toList();
    if (freshSingle.isEmpty) {
      return;
    }
    if (freshSingle.length > 1) {
      _change([...widget.entries, ...freshSingle.map(_account)]);
      _cancelInlineAdd();
      return;
    }
    final name = _inlineNameController.text.trim();
    _change([...widget.entries, _account(freshSingle.first, name: name)]);
    _cancelInlineAdd();
  }

  void _onInlineKeyChanged(String value) {
    if (!_addingBulk) {
      final tokens = _splitKeyTokens(value).toList();
      if (tokens.length >= 2) {
        setState(() {
          _addingBulk = true;
        });
        return;
      }
    }
    setState(() {});
  }

  Future<void> _copySingleKey(core.ApiKeyInfo entry) async {
    await Clipboard.setData(ClipboardData(text: entry.key.trim()));
    if (!mounted) {
      return;
    }
    _copyTimer?.cancel();
    setState(() {
      _copiedKeyId = entry.id;
      _copiedAll = false;
    });
    _copyTimer = Timer(const Duration(milliseconds: 1400), () {
      if (mounted) {
        setState(() => _copiedKeyId = null);
      }
    });
  }

  Future<void> _copyAllKeys() async {
    if (widget.entries.isEmpty) {
      return;
    }
    final payload = widget.entries
        .map((entry) => entry.key.trim())
        .where((k) => k.isNotEmpty)
        .join('\n');
    await Clipboard.setData(ClipboardData(text: payload));
    if (!mounted) {
      return;
    }
    _copyTimer?.cancel();
    setState(() {
      _copiedAll = true;
      _copiedKeyId = null;
    });
    _copyTimer = Timer(const Duration(milliseconds: 1600), () {
      if (mounted) {
        setState(() => _copiedAll = false);
      }
    });
  }

  /// Opens the Satin key detail modal to edit key string, name, rate, limits.
  Future<void> _edit(core.ApiKeyInfo entry) async {
    final result = await showSatinModalDialog<_ApiKeyEditOutcome>(
      context: context,
      builder: (_) => _EditApiKeyDialog(
        entry: entry,
        existingEntries: widget.entries,
        formatNum: _formatNum,
      ),
    );
    if (!mounted || result == null) {
      return;
    }
    if (result.deleted) {
      _change(widget.entries.where((other) => other.id != entry.id).toList());
    } else if (result.changes != null) {
      _replace(_copy(entry, result.changes!));
    }
  }

  InputDecoration _keyDialogFieldDecoration(
    BuildContext context, {
    required String label,
    required SettingsSatinPalette satin,
    String? hint,
  }) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final radius = BorderRadius.circular(11);
    return InputDecoration(
      labelText: label,
      hintText: hint,
      isDense: true,
      filled: true,
      fillColor: satin.trackFill,
      contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
      border: OutlineInputBorder(
        borderRadius: radius,
        borderSide: BorderSide(color: satin.trackBorder, width: 0.85),
      ),
      enabledBorder: OutlineInputBorder(
        borderRadius: radius,
        borderSide: BorderSide(color: satin.trackBorder, width: 0.85),
      ),
      focusedBorder: OutlineInputBorder(
        borderRadius: radius,
        borderSide: BorderSide(
          color: scheme.primary.withValues(alpha: 0.72),
          width: 1.15,
        ),
      ),
    );
  }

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

  String _formatNum(double value) {
    if ((value - value.roundToDouble()).abs() < 1e-9) {
      return value.round().toString();
    }
    return value
        .toStringAsFixed(4)
        .replaceFirst(RegExp(r'0+$'), '')
        .replaceFirst(RegExp(r'\.$'), '');
  }

  String _status(
    AppLocalizations l10n,
    core.ApiKeyAvailabilityStatus status,
  ) => switch (status) {
    core.ApiKeyAvailabilityStatus.untested => l10n.settingsModelPoolUntested,
    core.ApiKeyAvailabilityStatus.available => l10n.settingsModelPoolAvailable,
    core.ApiKeyAvailabilityStatus.unavailable =>
      l10n.settingsModelPoolUnavailable,
  };

  String _masked(core.ApiKeyInfo entry) {
    final key = entry.key.trim();
    if (key.length <= 6) {
      final tail = key.length <= 4 ? key : key.substring(key.length - 4);
      return '•••• $tail';
    }
    final prefix = key.length >= 10 && key.contains('-')
        ? '${key.substring(0, (key.indexOf('-') + 3).clamp(3, 6))}..'
        : '•••';
    final tail = key.substring(key.length - 4);
    return '$prefix$tail';
  }

  Widget _magpiePill(
    BuildContext context,
    String text, {
    bool highlight = false,
  }) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1.5),
      decoration: BoxDecoration(
        color: highlight
            ? scheme.primary.withValues(alpha: isDark ? 0.16 : 0.10)
            : scheme.onSurface.withValues(alpha: isDark ? 0.06 : 0.045),
        borderRadius: BorderRadius.circular(5.5),
        border: Border.all(
          color: highlight
              ? scheme.primary.withValues(alpha: isDark ? 0.36 : 0.28)
              : scheme.outlineVariant.withValues(alpha: 0.24),
          width: 0.75,
        ),
      ),
      child: Text(
        text,
        style: theme.textTheme.labelSmall?.copyWith(
          fontSize: 10,
          fontWeight: highlight ? FontWeight.w600 : FontWeight.w500,
          color: highlight
              ? (isDark ? scheme.onSurface : scheme.primary)
              : scheme.onSurfaceVariant,
        ),
      ),
    );
  }

  Widget _row(
    BuildContext context,
    AppLocalizations l10n,
    core.ApiKeyInfo entry,
    int index,
    int preferredIndex,
  ) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final isPreferred = index == preferredIndex && entry.isEnabled;
    final statusIcon = !entry.isEnabled
        ? Icons.pause_circle_outline_rounded
        : switch (entry.availabilityStatus) {
            core.ApiKeyAvailabilityStatus.available =>
              Icons.check_circle_rounded,
            core.ApiKeyAvailabilityStatus.unavailable =>
              Icons.error_outline_rounded,
            core.ApiKeyAvailabilityStatus.untested =>
              Icons.check_circle_outline_rounded,
          };
    final statusColor = !entry.isEnabled
        ? scheme.onSurfaceVariant.withValues(alpha: 0.5)
        : switch (entry.availabilityStatus) {
            core.ApiKeyAvailabilityStatus.available => const Color(0xFF65CE98),
            core.ApiKeyAvailabilityStatus.unavailable => scheme.error,
            core.ApiKeyAvailabilityStatus.untested =>
              scheme.onSurfaceVariant.withValues(alpha: 0.75),
          };
    final copiedThis = _copiedKeyId == entry.id;

    final infoColumn = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        Row(
          children: <Widget>[
            Flexible(
              child: Text(
                entry.name.isEmpty
                    ? _masked(entry)
                    : '${entry.name} · ${_masked(entry)}',
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodyMedium?.copyWith(
                  fontSize: 12.5,
                  fontWeight: FontWeight.w600,
                  color: entry.isEnabled
                      ? scheme.onSurface
                      : scheme.onSurface.withValues(alpha: 0.48),
                  fontFamily: entry.name.isEmpty ? 'monospace' : null,
                ),
              ),
            ),
            if (widget.keySnapshots[entry.id] case final kSnap?
                when kSnap.balance?.totalBalance != null) ...<Widget>[
              const SizedBox(width: 6),
              Container(
                padding: const EdgeInsets.symmetric(
                  horizontal: 6,
                  vertical: 1.5,
                ),
                decoration: BoxDecoration(
                  color: const Color(0xFF10B981).withValues(
                    alpha: isDark ? 0.16 : 0.10,
                  ),
                  borderRadius: BorderRadius.circular(5.5),
                  border: Border.all(
                    color: const Color(0xFF10B981).withValues(
                      alpha: isDark ? 0.34 : 0.25,
                    ),
                    width: 0.7,
                  ),
                ),
                child: Text(
                  formatCurrencyWithCode(
                    kSnap.balance!.currency,
                    kSnap.balance!.totalBalance!,
                  ),
                  style: theme.textTheme.labelSmall?.copyWith(
                    fontSize: 10,
                    fontWeight: FontWeight.w700,
                    color: const Color(0xFF10B981),
                  ),
                ),
              ),
            ],
            const SizedBox(width: 4),
            Tooltip(
              message: copiedThis
                  ? l10n.settingsModelPoolCopied
                  : MaterialLocalizations.of(context).copyButtonLabel,
              child: InkWell(
                borderRadius: BorderRadius.circular(6),
                onTap: () => unawaited(_copySingleKey(entry)),
                child: Padding(
                  padding: const EdgeInsets.all(3),
                  child: Icon(
                    copiedThis ? Icons.check_rounded : Icons.copy_rounded,
                    size: 13.5,
                    color: copiedThis
                        ? const Color(0xFF65CE98)
                        : scheme.onSurfaceVariant.withValues(alpha: 0.72),
                  ),
                ),
              ),
            ),
            Tooltip(
              message: l10n.settingsModelEditApiKey,
              child: InkWell(
                borderRadius: BorderRadius.circular(6),
                onTap: _testing ? null : () => _edit(entry),
                child: Padding(
                  padding: const EdgeInsets.all(3),
                  child: Icon(
                    Icons.edit_outlined,
                    size: 13.5,
                    color: scheme.onSurfaceVariant.withValues(alpha: 0.72),
                  ),
                ),
              ),
            ),
          ],
        ),
        const SizedBox(height: 3),
        Wrap(
          spacing: 5,
          runSpacing: 4,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: <Widget>[
            _magpiePill(context, _status(l10n, entry.availabilityStatus)),
            if (entry.protocolFilter != null && entry.protocolFilter!.isNotEmpty)
              _magpiePill(context, entry.protocolFilter!.toUpperCase()),
            if (entry.priceRate != null)
              _magpiePill(
                context,
                '×${_formatNum(entry.priceRate!)}',
                highlight: true,
              ),
            if (entry.maxConcurrentRequests != null &&
                entry.maxConcurrentRequests! > 0)
              _magpiePill(
                context,
                '${l10n.settingsModelPoolConcurrencyLimit} ${entry.maxConcurrentRequests}',
              ),
            if (entry.spendCap != null && entry.spendCap! > 0)
              _magpiePill(context, '\$${_formatNum(entry.spendCap!)}'),
            if (entry.usageCount > 0 || entry.errorCount > 0)
              Text(
                '${entry.usageCount} / ${entry.errorCount}',
                style: theme.textTheme.labelSmall?.copyWith(
                  fontSize: 10.5,
                  color: scheme.onSurfaceVariant,
                ),
              ),
          ],
        ),
      ],
    );

    final actionButtons = Wrap(
      spacing: 2,
      runSpacing: 4,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: <Widget>[
        Semantics(
          toggled: entry.isEnabled,
          child: Tooltip(
            message: entry.isEnabled
                ? l10n.settingsModelPoolStopUsing
                : l10n.settingsModelPoolUseToo,
            child: InkWell(
              borderRadius: BorderRadius.circular(7),
              onTap: _testing
                  ? null
                  : () =>
                      _replace(_copy(entry, {'isEnabled': !entry.isEnabled})),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 4),
                child: Text(
                  entry.isEnabled ? l10n.disable : l10n.enable,
                  style: theme.textTheme.labelSmall?.copyWith(
                    fontSize: 11.5,
                    color: scheme.onSurfaceVariant,
                    fontWeight: FontWeight.w500,
                  ),
                ),
              ),
            ),
          ),
        ),
        if (widget.entries.length > 1 || !entry.isEnabled)
          InkWell(
            borderRadius: BorderRadius.circular(7),
            onTap: _testing
                ? null
                : () => _change(
                    widget.entries
                        .where((other) => other.id != entry.id)
                        .toList(),
                  ),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 4),
              child: Text(
                l10n.delete,
                style: theme.textTheme.labelSmall?.copyWith(
                  fontSize: 11.5,
                  color: scheme.onSurfaceVariant,
                  fontWeight: FontWeight.w500,
                ),
              ),
            ),
          ),
        if (isPreferred)
          _magpiePill(context, l10n.settingsModelPoolPreferred, highlight: true)
        else
          InkWell(
            borderRadius: BorderRadius.circular(7),
            onTap: _testing ? null : () => _makePreferred(index),
            child: Container(
              padding: const EdgeInsets.symmetric(
                horizontal: 7.5,
                vertical: 3.5,
              ),
              decoration: BoxDecoration(
                color: scheme.onSurface.withValues(
                  alpha: isDark ? 0.06 : 0.045,
                ),
                borderRadius: BorderRadius.circular(7),
                border: Border.all(
                  color: scheme.outlineVariant.withValues(alpha: 0.30),
                  width: 0.75,
                ),
              ),
              child: Text(
                l10n.settingsModelPoolSetPreferred,
                style: theme.textTheme.labelSmall?.copyWith(
                  fontSize: 11,
                  fontWeight: FontWeight.w600,
                  color: scheme.onSurface,
                ),
              ),
            ),
          ),
      ],
    );

    return Container(
      key: ValueKey('account-row-${entry.id}'),
      margin: const EdgeInsets.only(bottom: 5),
      decoration: BoxDecoration(
        color: isPreferred
            ? Color.alphaBlend(
                scheme.primary.withValues(alpha: isDark ? 0.07 : 0.04),
                satin.trackFill.withValues(alpha: isDark ? 0.86 : 0.72),
              )
            : satin.trackFill.withValues(alpha: isDark ? 0.68 : 0.55),
        borderRadius: BorderRadius.circular(10),
        border: Border.all(
          color: isPreferred
              ? scheme.primary.withValues(alpha: isDark ? 0.34 : 0.26)
              : satin.trackBorder.withValues(alpha: 0.65),
          width: 0.85,
        ),
      ),
      child: InkWell(
        borderRadius: BorderRadius.circular(10),
        onTap: _testing ? null : () => _edit(entry),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
          child: LayoutBuilder(
            builder: (context, constraints) {
              final narrow = constraints.maxWidth < 430;
              if (narrow) {
                return Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        Padding(
                          padding: const EdgeInsets.only(top: 2),
                          child: Icon(
                            statusIcon,
                            size: 15.5,
                            color: statusColor,
                          ),
                        ),
                        const SizedBox(width: 8),
                        Expanded(child: infoColumn),
                      ],
                    ),
                    const SizedBox(height: 6),
                    Align(
                      alignment: AlignmentDirectional.centerEnd,
                      child: actionButtons,
                    ),
                  ],
                );
              }
              return Row(
                crossAxisAlignment: CrossAxisAlignment.center,
                children: <Widget>[
                  Icon(statusIcon, size: 15.5, color: statusColor),
                  const SizedBox(width: 8),
                  Expanded(child: infoColumn),
                  const SizedBox(width: 8),
                  actionButtons,
                ],
              );
            },
          ),
        ),
      ),
    );
  }

  Widget _buildInlineComposer(
    BuildContext context,
    AppLocalizations l10n,
    SettingsSatinPalette satin,
  ) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final tokenCount = _splitKeyTokens(_inlineKeyController.text).length;

    return Container(
      margin: const EdgeInsets.only(top: 4, bottom: 4),
      padding: const EdgeInsets.fromLTRB(11, 10, 11, 10),
      decoration: BoxDecoration(
        color: Color.alphaBlend(
          scheme.primary.withValues(alpha: isDark ? 0.05 : 0.03),
          satin.trackFill,
        ),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: scheme.primary.withValues(alpha: isDark ? 0.35 : 0.25),
          width: 0.9,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          if (!_addingBulk) ...<Widget>[
            TextField(
              controller: _inlineNameController,
              style: theme.textTheme.bodyMedium?.copyWith(fontSize: 13),
              decoration: _keyDialogFieldDecoration(
                context,
                label: l10n.settingsModelPoolOptionalName,
                satin: satin,
              ),
            ),
            const SizedBox(height: 8),
            TextField(
              key: const ValueKey('pool-key-input'),
              controller: _inlineKeyController,
              focusNode: _inlineFocusNode,
              keyboardType: TextInputType.multiline,
              minLines: 1,
              maxLines: 3,
              textInputAction: TextInputAction.done,
              onChanged: _onInlineKeyChanged,
              onSubmitted: (_) => _submitInlineAdd(),
              style: theme.textTheme.bodyMedium?.copyWith(
                fontSize: 13,
                fontFamily: 'monospace',
              ),
              decoration: _keyDialogFieldDecoration(
                context,
                label: l10n.settingsModelApiKey,
                hint: 'sk-...',
                satin: satin,
              ),
            ),
          ] else ...<Widget>[
            TextField(
              key: const ValueKey('pool-key-input'),
              controller: _inlineKeyController,
              focusNode: _inlineFocusNode,
              maxLines: 4,
              minLines: 3,
              onChanged: (_) => setState(() {}),
              style: theme.textTheme.bodyMedium?.copyWith(
                fontSize: 12.5,
                fontFamily: 'monospace',
              ),
              decoration: _keyDialogFieldDecoration(
                context,
                label: l10n.settingsModelPoolBulkPaste,
                hint: l10n.settingsModelPoolBulkHint,
                satin: satin,
              ),
            ),
          ],
          const SizedBox(height: 9),
          Wrap(
            alignment: WrapAlignment.spaceBetween,
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: 8,
            runSpacing: 8,
            children: <Widget>[
              Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  InkWell(
                    borderRadius: BorderRadius.circular(7),
                    onTap: () => setState(() => _addingBulk = !_addingBulk),
                    child: Padding(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 6,
                        vertical: 4,
                      ),
                      child: Text(
                        _addingBulk
                            ? l10n.settingsModelPoolSingleKey
                            : l10n.settingsModelPoolBulkPaste,
                        style: theme.textTheme.labelMedium?.copyWith(
                          fontSize: 12,
                          color: scheme.primary,
                          fontWeight: FontWeight.w600,
                        ),
                      ),
                    ),
                  ),
                  if (_addingBulk && tokenCount > 0) ...<Widget>[
                    const SizedBox(width: 8),
                    _magpiePill(context, '$tokenCount', highlight: true),
                  ],
                ],
              ),
              Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  SatinModalActionButton(
                    label: l10n.cancel,
                    onPressed: _cancelInlineAdd,
                  ),
                  const SizedBox(width: 8),
                  SatinModalActionButton(
                    label: l10n.settingsSectionAdd,
                    primary: true,
                    onPressed: _inlineKeyController.text.trim().isEmpty
                        ? null
                        : _submitInlineAdd,
                  ),
                ],
              ),
            ],
          ),
        ],
      ),
    );
  }

  Widget _actionStripButton(
    BuildContext context, {
    required IconData icon,
    required String label,
    required VoidCallback? onTap,
    String? tooltip,
    bool accent = false,
  }) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);

    Widget tile = InkWell(
      borderRadius: BorderRadius.circular(9),
      onTap: onTap,
      child: Container(
        height: 34,
        padding: const EdgeInsets.symmetric(horizontal: 10),
        decoration: BoxDecoration(
          color: satin.trackFill.withValues(alpha: isDark ? 0.52 : 0.42),
          borderRadius: BorderRadius.circular(9),
          border: Border.all(
            color: satin.trackBorder.withValues(alpha: 0.55),
            width: 0.8,
          ),
        ),
        child: Row(
          children: <Widget>[
            Icon(
              icon,
              size: 15,
              color: accent ? const Color(0xFF65CE98) : scheme.onSurfaceVariant,
            ),
            const SizedBox(width: 8),
            Expanded(
              child: Text(
                label,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: theme.textTheme.bodyMedium?.copyWith(
                  fontSize: 12.5,
                  fontWeight: FontWeight.w500,
                  color: accent
                      ? const Color(0xFF65CE98)
                      : scheme.onSurfaceVariant,
                ),
              ),
            ),
          ],
        ),
      ),
    );
    if (tooltip != null) {
      tile = Tooltip(message: tooltip, child: tile);
    }
    return tile;
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final satin = SettingsSatinPalette.of(theme);
    final preferredIndex = _effectivePreferredIndex;

    return Padding(
      padding: EdgeInsets.only(bottom: widget.compact ? 6 : 12),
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
                  child: Row(
                    children: [
                      Text(
                        l10n.settingsModelProviderAccounts,
                        style: theme.textTheme.bodyMedium?.copyWith(
                          fontWeight: OperitFontWeight.bold,
                          fontSize: 13.5,
                        ),
                      ),
                      if (widget.entries.isNotEmpty) ...[
                        const SizedBox(width: 8),
                        _magpiePill(
                          context,
                          '${widget.entries.where((e) => e.isEnabled).length}/${widget.entries.length}',
                        ),
                      ],
                    ],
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
                  onPressed: _testing ? null : () => _startInlineAdd(),
                ),
              ],
            ),
            const SizedBox(height: 6),
            for (var i = 0; i < widget.entries.length; i++)
              _row(context, l10n, widget.entries[i], i, preferredIndex),
            AnimatedSize(
              duration: const Duration(milliseconds: 220),
              curve: Curves.easeOutCubic,
              alignment: Alignment.topCenter,
              child: _addingInline
                  ? _buildInlineComposer(context, l10n, satin)
                  : Column(
                      crossAxisAlignment: CrossAxisAlignment.stretch,
                      children: [
                        if (widget.entries.length > 1)
                          LayoutBuilder(
                            builder: (context, constraints) {
                              final addBtn = _actionStripButton(
                                context,
                                icon: Icons.add_circle_outline_rounded,
                                label: l10n.settingsModelPoolAddAnotherKey,
                                onTap:
                                    _testing ? null : () => _startInlineAdd(),
                              );
                              final copyBtn = _actionStripButton(
                                context,
                                icon: _copiedAll
                                    ? Icons.check_circle_outline_rounded
                                    : Icons.copy_all_rounded,
                                label: _copiedAll
                                    ? l10n.settingsModelPoolCopied
                                    : l10n.settingsModelPoolCopyAll(
                                        widget.entries.length,
                                      ),
                                onTap: _copyAllKeys,
                                accent: _copiedAll,
                              );
                              if (constraints.maxWidth >= 420) {
                                return Row(
                                  children: [
                                    Expanded(child: addBtn),
                                    const SizedBox(width: 8),
                                    Expanded(child: copyBtn),
                                  ],
                                );
                              }
                              return Column(
                                crossAxisAlignment: CrossAxisAlignment.stretch,
                                children: [
                                  addBtn,
                                  const SizedBox(height: 5),
                                  copyBtn,
                                ],
                              );
                            },
                          )
                        else
                          _actionStripButton(
                            context,
                            icon: Icons.add_circle_outline_rounded,
                            label: l10n.settingsModelPoolAddAnotherKey,
                            onTap: _testing ? null : () => _startInlineAdd(),
                          ),
                      ],
                    ),
            ),
            if (field.errorText case final error?)
              Padding(
                padding: const EdgeInsets.only(top: 6),
                child: Text(
                  error,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: theme.colorScheme.error,
                  ),
                ),
              ),
            if (_testing) ...[
              const SizedBox(height: 6),
              const LinearProgressIndicator(),
              const SizedBox(height: 4),
              Text(l10n.settingsModelTestProgress(_tested, _total)),
            ],
            if (widget.onTestEntry == null && widget.entries.isNotEmpty)
              Padding(
                padding: const EdgeInsets.only(top: 5),
                child: Text(
                  l10n.settingsModelPoolNeedsModel,
                  style: theme.textTheme.bodySmall?.copyWith(
                    fontSize: 11.5,
                    color: theme.colorScheme.onSurfaceVariant,
                  ),
                ),
              ),
          ],
        ),
      ),
    );
  }
}

class _ApiKeyEditOutcome {
  const _ApiKeyEditOutcome.deleted() : deleted = true, changes = null;
  const _ApiKeyEditOutcome.saved(this.changes) : deleted = false;

  final bool deleted;
  final Map<String, Object?>? changes;
}

class _EditApiKeyDialog extends StatefulWidget {
  const _EditApiKeyDialog({
    required this.entry,
    required this.existingEntries,
    required this.formatNum,
  });

  final core.ApiKeyInfo entry;
  final List<core.ApiKeyInfo> existingEntries;
  final String Function(double) formatNum;

  @override
  State<_EditApiKeyDialog> createState() => _EditApiKeyDialogState();
}

class _EditApiKeyDialogState extends State<_EditApiKeyDialog> {
  final _form = GlobalKey<FormState>();
  late final TextEditingController _nameController;
  late final TextEditingController _keyController;
  late final TextEditingController _rateController;
  late final TextEditingController _concurrencyController;
  late final TextEditingController _spendCapController;
  late String _protocolFilter;

  @override
  void initState() {
    super.initState();
    final entry = widget.entry;
    _nameController = TextEditingController(text: entry.name);
    _keyController = TextEditingController(text: entry.key);
    _rateController = TextEditingController(
      text: entry.priceRate == null ? '' : widget.formatNum(entry.priceRate!),
    );
    _concurrencyController = TextEditingController(
      text: entry.maxConcurrentRequests == null
          ? ''
          : entry.maxConcurrentRequests.toString(),
    );
    _spendCapController = TextEditingController(
      text: entry.spendCap == null ? '' : widget.formatNum(entry.spendCap!),
    );
    _protocolFilter = entry.protocolFilter ?? '';
  }

  @override
  void dispose() {
    _nameController.dispose();
    _keyController.dispose();
    _rateController.dispose();
    _concurrencyController.dispose();
    _spendCapController.dispose();
    super.dispose();
  }

  InputDecoration _fieldDecoration(
    BuildContext context, {
    required String label,
    required SettingsSatinPalette satin,
    String? hint,
  }) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final radius = BorderRadius.circular(11);
    return InputDecoration(
      labelText: label,
      hintText: hint,
      isDense: true,
      filled: true,
      fillColor: satin.trackFill,
      contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
      border: OutlineInputBorder(
        borderRadius: radius,
        borderSide: BorderSide(color: satin.trackBorder, width: 0.85),
      ),
      enabledBorder: OutlineInputBorder(
        borderRadius: radius,
        borderSide: BorderSide(color: satin.trackBorder, width: 0.85),
      ),
      focusedBorder: OutlineInputBorder(
        borderRadius: radius,
        borderSide: BorderSide(
          color: scheme.primary.withValues(alpha: 0.72),
          width: 1.15,
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final viewport = MediaQuery.sizeOf(context);
    final width = (viewport.width - 48).clamp(300.0, 480.0).toDouble();

    return SatinModalShell(
      width: width,
      animateDimensions: false,
      child: Form(
        key: _form,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Padding(
              padding: const EdgeInsets.fromLTRB(18, 13, 14, 11),
              child: Row(
                children: <Widget>[
                  Container(
                    width: 28,
                    height: 28,
                    decoration: BoxDecoration(
                      color: scheme.primary.withValues(
                        alpha: isDark ? 0.16 : 0.10,
                      ),
                      borderRadius: BorderRadius.circular(8),
                    ),
                    child: Icon(
                      Icons.vpn_key_outlined,
                      size: 15,
                      color: scheme.primary,
                    ),
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Text(
                      l10n.settingsModelEditApiKey,
                      style: theme.textTheme.titleMedium?.copyWith(
                        fontSize: 15,
                        fontWeight: FontWeight.w700,
                      ),
                    ),
                  ),
                  SatinModalIconButton(
                    icon: Icons.close_rounded,
                    tooltip: MaterialLocalizations.of(context).closeButtonTooltip,
                    onPressed: () => Navigator.pop(context),
                  ),
                ],
              ),
            ),
            Container(
              height: 0.85,
              color: scheme.outlineVariant.withValues(alpha: 0.24),
            ),
            Flexible(
              child: SingleChildScrollView(
                padding: const EdgeInsets.fromLTRB(18, 14, 18, 10),
                child: Column(
                  mainAxisSize: MainAxisSize.min,
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    TextField(
                      controller: _nameController,
                      decoration: _fieldDecoration(
                        context,
                        label: l10n.settingsModelApiKeyName,
                        satin: satin,
                      ),
                    ),
                    const SizedBox(height: 11),
                    Theme(
                      data: theme.copyWith(
                        inputDecorationTheme: theme.inputDecorationTheme
                            .copyWith(
                              isDense: true,
                              filled: true,
                              fillColor: satin.trackFill,
                              border: OutlineInputBorder(
                                borderRadius: BorderRadius.circular(11),
                                borderSide: BorderSide(
                                  color: satin.trackBorder,
                                  width: 0.85,
                                ),
                              ),
                            ),
                      ),
                      child: ApiKeyTextField(
                        key: const ValueKey('pool-key-input'),
                        controller: _keyController,
                        labelText: l10n.settingsModelApiKey,
                        validator: (text) {
                          final key = text?.trim() ?? '';
                          if (key.isEmpty) return l10n.required;
                          final duplicate = widget.existingEntries.any(
                            (other) =>
                                other.id != widget.entry.id &&
                                other.key.trim() == key,
                          );
                          return duplicate
                              ? l10n.settingsModelProviderAlreadyAdded
                              : null;
                        },
                      ),
                    ),
                    const SizedBox(height: 11),
                    Row(
                      children: <Widget>[
                        Expanded(
                          child: TextFormField(
                            controller: _rateController,
                            keyboardType: const TextInputType.numberWithOptions(
                              decimal: true,
                            ),
                            decoration: _fieldDecoration(
                              context,
                              label: l10n.settingsModelPoolKeyPriceRate,
                              hint: '1.0',
                              satin: satin,
                            ),
                            validator: (value) {
                              final text = value?.trim() ?? '';
                              if (text.isEmpty) return null;
                              final parsed = double.tryParse(text);
                              if (parsed == null ||
                                  !parsed.isFinite ||
                                  parsed <= 0 ||
                                  parsed > 1000) {
                                return '0 < r ≤ 1000';
                              }
                              return null;
                            },
                          ),
                        ),
                        const SizedBox(width: 10),
                        Expanded(
                          child: TextFormField(
                            controller: _concurrencyController,
                            keyboardType: TextInputType.number,
                            decoration: _fieldDecoration(
                              context,
                              label: l10n.settingsModelPoolConcurrencyLimit,
                              hint: l10n.settingsModelPoolUnlimited,
                              satin: satin,
                            ),
                            validator: (value) {
                              final text = value?.trim() ?? '';
                              if (text.isEmpty) return null;
                              final parsed = int.tryParse(text);
                              if (parsed == null || parsed < 0) {
                                return l10n.settingsModelProviderInvalidNumber;
                              }
                              return null;
                            },
                          ),
                        ),
                      ],
                    ),
                    const SizedBox(height: 11),
                    Row(
                      children: <Widget>[
                        Expanded(
                          child: TextFormField(
                            controller: _spendCapController,
                            keyboardType: const TextInputType.numberWithOptions(
                              decimal: true,
                            ),
                            decoration: _fieldDecoration(
                              context,
                              label: l10n.settingsModelPoolSpendCap,
                              hint: l10n.settingsModelPoolUnlimited,
                              satin: satin,
                            ),
                            validator: (value) {
                              final text = value?.trim() ?? '';
                              if (text.isEmpty) return null;
                              final parsed = double.tryParse(text);
                              if (parsed == null ||
                                  !parsed.isFinite ||
                                  parsed < 0) {
                                return l10n.settingsModelProviderInvalidNumber;
                              }
                              return null;
                            },
                          ),
                        ),
                        const SizedBox(width: 10),
                        Expanded(
                          child: DropdownButtonFormField<String>(
                            initialValue: _protocolFilter,
                            isExpanded: true,
                            decoration: _fieldDecoration(
                              context,
                              label: 'Protocol',
                              satin: satin,
                            ),
                            items: const <DropdownMenuItem<String>>[
                              DropdownMenuItem(value: '', child: Text('Any')),
                              DropdownMenuItem(
                                value: 'openai',
                                child: Text('OpenAI'),
                              ),
                              DropdownMenuItem(
                                value: 'anthropic',
                                child: Text('Anthropic'),
                              ),
                              DropdownMenuItem(
                                value: 'responses',
                                child: Text('Responses'),
                              ),
                              DropdownMenuItem(
                                value: 'gemini',
                                child: Text('Gemini'),
                              ),
                            ],
                            onChanged: (value) =>
                                setState(() => _protocolFilter = value ?? ''),
                          ),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
            Container(
              height: 0.85,
              color: scheme.outlineVariant.withValues(alpha: 0.24),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 10, 16, 12),
              child: Row(
                children: <Widget>[
                  SatinModalActionButton(
                    label: l10n.delete,
                    icon: Icons.delete_outline_rounded,
                    destructive: true,
                    onPressed: () => Navigator.pop(
                      context,
                      const _ApiKeyEditOutcome.deleted(),
                    ),
                  ),
                  const Spacer(),
                  SatinModalActionButton(
                    label: l10n.cancel,
                    onPressed: () => Navigator.pop(context),
                  ),
                  const SizedBox(width: 8),
                  SatinModalActionButton(
                    label: l10n.save,
                    primary: true,
                    onPressed: () {
                      if (_form.currentState!.validate()) {
                        final key = _keyController.text.trim();
                        final rateText = _rateController.text.trim();
                        final concText = _concurrencyController.text.trim();
                        final capText = _spendCapController.text.trim();
                        final parsedRate = rateText.isEmpty
                            ? null
                            : double.tryParse(rateText);
                        final parsedConc = concText.isEmpty
                            ? null
                            : int.tryParse(concText);
                        final parsedCap = capText.isEmpty
                            ? null
                            : double.tryParse(capText);
                        Navigator.pop(
                          context,
                          _ApiKeyEditOutcome.saved(<String, Object?>{
                            'name': _nameController.text.trim(),
                            'key': key,
                            'priceRate': parsedRate,
                            'maxConcurrentRequests':
                                parsedConc != null && parsedConc > 0
                                ? parsedConc
                                : null,
                            'spendCap': parsedCap != null && parsedCap > 0
                                ? parsedCap
                                : null,
                            'protocolFilter': _protocolFilter.isEmpty
                                ? null
                                : _protocolFilter,
                            if (key != widget.entry.key) ...{
                              'availabilityStatus': 'UNTESTED',
                              'usageCount': 0,
                              'lastUsed': 0,
                              'errorCount': 0,
                            },
                          }),
                        );
                      }
                    },
                  ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}
