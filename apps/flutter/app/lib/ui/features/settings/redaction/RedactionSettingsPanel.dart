// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../../../core/bridge/OperitRuntimeBridge.dart';
import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart'
    show LocalRedactionSettings, LocalRedactionRecord, LocalRedactionItem;
import '../components/SettingsSatinControls.dart';
import '../local_models/LocalModelSettingsPanel.dart';
import 'RedactionTimingChart.dart';

class RedactionSettingsPanel extends StatefulWidget {
  /// Creates the panel backed by the local model service in Core.
  const RedactionSettingsPanel({
    super.key,
    this.bridge = const ProxyCoreRuntimeBridge(),
  });

  final OperitRuntimeBridge bridge;

  /// Creates the state that displays the Core settings snapshot.
  @override
  State<RedactionSettingsPanel> createState() => _RedactionSettingsPanelState();
}

class _RedactionSettingsPanelState extends State<RedactionSettingsPanel> {
  late final _clients = GeneratedCoreProxyClients(widget.bridge);
  LocalRedactionSettings? _settings;
  bool _busy = false;
  List<LocalRedactionRecord>? _history;
  bool _loadingHistory = false;
  int? _expanded;
  int _visible = 5;
  Timer? _expiry;

  /// Loads the saved state before allowing any changes.
  @override
  void initState() {
    super.initState();
    _loadSettings();
    _loadHistory();
  }

  /// Stops the expiry timer when leaving the panel.
  @override
  void dispose() {
    _expiry?.cancel();
    super.dispose();
  }

  /// Reads masked activity independently so a history error never disables the switch.
  Future<void> _loadHistory() async {
    if (_loadingHistory) return;
    _expiry?.cancel();
    setState(() => _loadingHistory = true);
    try {
      final records = await _clients.servicesLocalModelService
          .getRedactionHistory();
      if (!mounted) return;
      _history = records;
      _expanded = records.isNotEmpty && records.first.items.isNotEmpty
          ? 0
          : null;
      _visible = 5;
      if (records.isNotEmpty) {
        final expiry = DateTime.fromMillisecondsSinceEpoch(
          records.last.timeMs,
        ).add(const Duration(hours: 24));
        final delay = expiry.difference(DateTime.now());
        _expiry = Timer(
          delay.isNegative ? const Duration(minutes: 1) : delay,
          _loadHistory,
        );
      }
    } catch (_) {
      _history = null;
    } finally {
      if (mounted) setState(() => _loadingHistory = false);
    }
  }

  /// Reads the current setting and model status from Core.
  Future<void> _loadSettings() =>
      _updateSettings(_clients.servicesLocalModelService.getRedactionSettings);

  /// Applies a toggle and waits for the persisted snapshot from Core.
  Future<void> _setEnabled(bool enabled) => _updateSettings(
    () => _clients.servicesLocalModelService.setRedactionEnabled(
      enabled: enabled,
    ),
  );

  /// Serializes requests so reads and writes cannot replace newer state.
  Future<void> _updateSettings(
    Future<LocalRedactionSettings> Function() update,
  ) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      _settings = await update();
    } catch (error) {
      debugPrint('Redaction settings request failed: $error');
      _settings = null;
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Opens the redaction catalog and refreshes the status on return.
  Future<void> _openModelSettings() async {
    if (_busy) return;
    await Navigator.of(context).push<void>(
      MaterialPageRoute<void>(
        builder: (context) => Scaffold(
          appBar: AppBar(
            title: Text(context.l10n.settingsCategoryLocalModelsTitle),
          ),
          body: SafeArea(
            child: ThemeGlassSurfaceGroup(
              child: LocalModelSettingsPanel(
                clients: _clients,
                initialKind: 'Redaction',
              ),
            ),
          ),
        ),
      ),
    );
    if (mounted) await _loadSettings();
  }

  /// Builds the compact Satin controls and explains their scope.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final bodyStyle = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    final settings = _settings;
    final canToggle =
        !_busy && settings != null && (settings.installed || settings.enabled);

    return SingleChildScrollView(
      padding: const EdgeInsets.all(12),
      child: Center(
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxWidth: 880),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              SatinSectionCard(
                title: l10n.settingsRedactionChatText,
                icon: Icons.shield_outlined,
                children: [
                  if (settings != null)
                    Semantics(
                      toggled: settings.enabled,
                      enabled: canToggle,
                      child: SatinSwitchTile(
                        icon: Icons.lock_outline_rounded,
                        title: l10n.settingsRedactionEnable,
                        value: settings.enabled,
                        onChanged: canToggle ? _setEnabled : null,
                      ),
                    ),
                  Container(
                    margin: const EdgeInsets.only(top: 8, bottom: 4),
                    padding: const EdgeInsets.all(10),
                    decoration: BoxDecoration(
                      color: SettingsSatinPalette.of(theme).primaryFill,
                      borderRadius: BorderRadius.circular(10),
                    ),
                    child: Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Icon(
                          Icons.timer_outlined,
                          size: 17,
                          color: theme.colorScheme.primary,
                        ),
                        const SizedBox(width: 8),
                        Expanded(
                          child: Text(
                            l10n.settingsRedactionDelay,
                            style: theme.textTheme.bodySmall,
                          ),
                        ),
                      ],
                    ),
                  ),
                  if (_busy)
                    Padding(
                      padding: EdgeInsets.only(top: settings == null ? 0 : 8),
                      child: const LinearProgressIndicator(),
                    ),
                  if (!_busy && settings == null) ...[
                    Text(l10n.settingsRedactionUnavailable, style: bodyStyle),
                    const SizedBox(height: 8),
                    SatinActionTile(
                      icon: Icons.refresh_rounded,
                      title: l10n.retry,
                      onTap: _loadSettings,
                    ),
                  ],
                  const SizedBox(height: 6),
                  SatinActionTile(
                    icon: Icons.memory_outlined,
                    title: l10n.settingsRedactionManageModel,
                    subtitle: settings == null
                        ? null
                        : settings.installed
                        ? 'TinyBERT  ·  ${l10n.localModelsModelInstalled}'
                        : l10n.settingsRedactionRequiresModel,
                    onTap: _busy ? null : _openModelSettings,
                  ),
                  if (settings != null &&
                      settings.enabled &&
                      !settings.installed)
                    Text(
                      l10n.settingsRedactionSendingBlocked,
                      style: bodyStyle?.copyWith(
                        color: theme.colorScheme.error,
                      ),
                    ),
                  const SizedBox(height: 10),
                  Text(
                    l10n.settingsCategoryRedactionDescription,
                    style: bodyStyle,
                  ),
                  const SizedBox(height: 4),
                  Text(l10n.settingsRedactionLimitations, style: bodyStyle),
                ],
              ),
              _activity(context),
            ],
          ),
        ),
      ),
    );
  }

  /// Shows one expanded request at a time and keeps older requests inexpensive to render.
  Widget _activity(BuildContext context) {
    final l10n = context.l10n;
    final records = _history;
    final theme = Theme.of(context);
    final hint = theme.textTheme.bodySmall?.copyWith(
      color: theme.colorScheme.onSurfaceVariant,
    );
    return SatinSectionCard(
      title: l10n.settingsRedactionHistory,
      icon: Icons.history_rounded,
      action: IconButton(
        tooltip: l10n.refresh,
        visualDensity: VisualDensity.compact,
        icon: const Icon(Icons.refresh_rounded, size: 18),
        onPressed: _loadingHistory ? null : _loadHistory,
      ),
      children: [
        if (_loadingHistory)
          const LinearProgressIndicator()
        else if (records == null)
          Text(l10n.settingsRedactionHistoryError, style: hint)
        else if (records.isEmpty)
          Padding(
            padding: const EdgeInsets.fromLTRB(8, 6, 8, 20),
            child: Center(
              child: Column(
                children: [
                  Icon(
                    Icons.shield_outlined,
                    color: theme.colorScheme.primary,
                    size: 28,
                  ),
                  const SizedBox(height: 10),
                  Text(
                    l10n.settingsRedactionEmpty,
                    style: theme.textTheme.titleSmall,
                  ),
                  const SizedBox(height: 5),
                  Text(
                    l10n.settingsRedactionEmptyHint,
                    style: hint,
                    textAlign: TextAlign.center,
                  ),
                ],
              ),
            ),
          )
        else ...[
          RedactionTimingChart(records: records),
          for (final (index, record) in records.take(_visible).indexed) ...[
            if (index > 0) const Divider(height: 1),
            _requestRow(context, record, index),
          ],
          if (records.length > _visible)
            TextButton(
              onPressed: () => setState(() => _visible += 10),
              child: Text(l10n.settingsRedactionEarlier),
            ),
          const SizedBox(height: 8),
          Text(l10n.settingsRedactionRetention, style: hint),
        ],
      ],
    );
  }

  /// Uses local dates and times for the rolling window, including requests from yesterday.
  Widget _requestRow(
    BuildContext context,
    LocalRedactionRecord record,
    int index,
  ) {
    final l10n = context.l10n;
    final local = MaterialLocalizations.of(context);
    final date = DateTime.fromMillisecondsSinceEpoch(record.timeMs);
    final time = local.formatTimeOfDay(
      TimeOfDay.fromDateTime(date),
      alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
    );
    final theme = Theme.of(context);
    final satin = SettingsSatinPalette.of(theme);
    final expandable = record.items.isNotEmpty;
    final expanded = expandable && _expanded == index;
    final tokens = record.inputTokens;
    final micros = record.elapsedMicros;
    return Column(
      children: [
        Semantics(
          expanded: expandable ? expanded : null,
          button: expandable,
          child: InkWell(
            borderRadius: BorderRadius.circular(9),
            onTap: expandable
                ? () => setState(() => _expanded = expanded ? null : index)
                : null,
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: 11, horizontal: 6),
              child: Row(
                children: [
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Row(
                          children: [
                            Expanded(
                              child: Text(
                                '${local.formatShortDate(date)}  $time',
                                style: theme.textTheme.labelLarge,
                              ),
                            ),
                            Flexible(
                              child: Text(
                                l10n.settingsRedactionCount(record.total),
                                style: theme.textTheme.labelMedium?.copyWith(
                                  color: satin.primaryLabelColor,
                                ),
                              ),
                            ),
                          ],
                        ),
                        if (tokens != null && micros != null) ...[
                          const SizedBox(height: 3),
                          Text(
                            l10n.settingsRedactionMeasurement(
                              l10n.settingsRedactionNumber(tokens),
                              l10n.settingsRedactionNumber(micros / 1000),
                            ),
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: theme.colorScheme.onSurfaceVariant,
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
                  const SizedBox(width: 10),
                  Icon(
                    !expandable
                        ? null
                        : expanded
                        ? Icons.expand_less_rounded
                        : Icons.expand_more_rounded,
                    size: 18,
                  ),
                ],
              ),
            ),
          ),
        ),
        if (expanded)
          Container(
            margin: const EdgeInsets.only(bottom: 10),
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
            decoration: BoxDecoration(
              color: satin.secondaryFill,
              borderRadius: BorderRadius.circular(11),
              border: Border.all(color: satin.secondaryBorder),
            ),
            child: LayoutBuilder(
              builder: (context, constraints) {
                final wide = constraints.maxWidth >= 530;
                final caption = theme.textTheme.labelSmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                );
                return Column(
                  children: [
                    if (wide) ...[
                      Row(
                        children: [
                          Expanded(
                            child: Text(
                              l10n.settingsRedactionMasked,
                              style: caption,
                            ),
                          ),
                          const SizedBox(width: 32),
                          Expanded(
                            child: Text(
                              l10n.settingsRedactionToken,
                              style: caption,
                            ),
                          ),
                        ],
                      ),
                      const SizedBox(height: 5),
                    ],
                    for (final (i, item) in record.items.indexed) ...[
                      if (i > 0)
                        Divider(height: 1, color: satin.secondaryBorder),
                      _replacement(context, item, wide),
                    ],
                  ],
                );
              },
            ),
          ),
      ],
    );
  }

  /// Places each masked preview next to its exact outbound token, stacking them on narrow screens.
  Widget _replacement(
    BuildContext context,
    LocalRedactionItem item,
    bool wide,
  ) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final (label, icon) = switch (item.label) {
      'PER' => (l10n.settingsRedactionTypeName, Icons.person_outline_rounded),
      'USER' => (
        l10n.settingsRedactionTypeUsername,
        Icons.alternate_email_rounded,
      ),
      'LOC' => (l10n.settingsRedactionTypeLocation, Icons.place_outlined),
      'ORG' => (l10n.settingsRedactionTypeOrganization, Icons.business_rounded),
      'HOST' => (l10n.settingsRedactionTypeHost, Icons.dns_outlined),
      'SECRET' => (l10n.settingsRedactionTypeSecret, Icons.key_rounded),
      'EMAIL' => (l10n.settingsRedactionTypeEmail, Icons.mail_outline_rounded),
      'PHONE' => (l10n.settingsRedactionTypePhone, Icons.phone_outlined),
      'ID' => (l10n.settingsRedactionTypeId, Icons.badge_outlined),
      'ACCOUNT' => (
        l10n.settingsRedactionTypeAccount,
        Icons.credit_card_outlined,
      ),
      'URL' => (l10n.settingsRedactionTypeUrl, Icons.link_rounded),
      'PATH' => (l10n.settingsRedactionTypePath, Icons.folder_outlined),
      _ => (l10n.settingsRedactionTypeSensitive, Icons.shield_outlined),
    };
    final preview = Row(
      children: [
        Icon(icon, size: 16, color: scheme.primary),
        const SizedBox(width: 8),
        Expanded(child: Text(label, style: theme.textTheme.labelMedium)),
        Expanded(
          child: Text(
            item.preview,
            textDirection: TextDirection.ltr,
            style: theme.textTheme.bodySmall,
          ),
        ),
      ],
    );
    final token = Row(
      children: [
        Expanded(
          child: Text(
            item.token,
            textDirection: TextDirection.ltr,
            style: theme.textTheme.bodySmall?.copyWith(color: scheme.primary),
          ),
        ),
        if (item.count > 1)
          Text('×${item.count}', style: theme.textTheme.labelSmall),
      ],
    );
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 10),
      child: wide
          ? Row(
              children: [
                Expanded(child: preview),
                SizedBox(
                  width: 32,
                  child: Icon(
                    Icons.arrow_forward_rounded,
                    size: 15,
                    color: scheme.outline,
                  ),
                ),
                Expanded(child: token),
              ],
            )
          : Column(
              children: [
                preview,
                const SizedBox(height: 4),
                Row(
                  children: [
                    Icon(
                      Icons.subdirectory_arrow_right_rounded,
                      size: 16,
                      color: scheme.outline,
                    ),
                    const SizedBox(width: 8),
                    Expanded(child: token),
                  ],
                ),
              ],
            ),
    );
  }
}
