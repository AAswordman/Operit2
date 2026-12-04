// ignore_for_file: file_names

import 'package:flutter/material.dart';

import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../l10n/generated/app_localizations.dart';
import '../../../common/components/M3LoadingIndicator.dart';
import '../../../theme/OperitGlassSurface.dart';
import '../components/SettingsControlStyles.dart';

/// Developer-only maintenance panel.
///
/// Exposes two opt-in operations backed by the `developer` core command:
/// chat-deletion residue scan/cleanup and bounded edits to the local usage
/// ledger. Both commands write through transactions and never touch live chat
/// data, so this panel is safe to open but the actions remain deliberate.
class DeveloperSettingsPanel extends StatefulWidget {
  const DeveloperSettingsPanel({super.key, GeneratedCoreProxyClients? clients})
    : clients = clients ?? const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  final GeneratedCoreProxyClients clients;

  @override
  State<DeveloperSettingsPanel> createState() => _DeveloperSettingsPanelState();
}

class _DeveloperSettingsPanelState extends State<DeveloperSettingsPanel> {
  bool _residueBusy = false;
  String? _residueMessage;
  bool _residueError = false;

  bool _ledgerLoading = true;
  List<_LedgerRow> _rows = <_LedgerRow>[];
  String? _ledgerError;
  int? _editingId;

  @override
  void initState() {
    super.initState();
    _loadLedger();
  }

  Future<Map<Object?, Object?>> _runCommand(List<String> args) async {
    final value = await widget.clients.application.runCoreCommand(args: args);
    if (value is! Map<Object?, Object?>) {
      throw StateError('Invalid core command output');
    }
    final stderr = value['stderr']?.toString().trim() ?? '';
    if (stderr.isNotEmpty) {
      throw StateError(stderr);
    }
    return value;
  }

  Future<void> _scanResidue() async {
    final l10n = AppLocalizations.of(context)!;
    setState(() {
      _residueBusy = true;
      _residueMessage = null;
      _residueError = false;
    });
    try {
      final value = await _runCommand(<String>['developer', 'residue', 'scan']);
      final matched = _readInt(value['jsonStdout'], 'totalMatched');
      if (!mounted) return;
      setState(() {
        _residueMessage = matched == 0
            ? l10n.developerResidueNoResidue
            : l10n.developerResidueScanResult('$matched');
      });
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _residueError = true;
        _residueMessage = l10n.developerResidueError('$error');
      });
    } finally {
      if (mounted) setState(() => _residueBusy = false);
    }
  }

  Future<void> _cleanResidue() async {
    final l10n = AppLocalizations.of(context)!;
    setState(() {
      _residueBusy = true;
      _residueMessage = null;
      _residueError = false;
    });
    try {
      final value = await _runCommand(<String>['developer', 'residue', 'clean']);
      final matched = _readInt(value['jsonStdout'], 'totalMatched');
      final removed = _readInt(value['jsonStdout'], 'totalRemoved');
      if (!mounted) return;
      setState(() {
        _residueMessage = l10n.developerResidueResult('$matched', '$removed');
      });
      await _loadLedger();
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _residueError = true;
        _residueMessage = l10n.developerResidueError('$error');
      });
    } finally {
      if (mounted) setState(() => _residueBusy = false);
    }
  }

  Future<void> _loadLedger() async {
    final l10n = AppLocalizations.of(context)!;
    setState(() {
      _ledgerLoading = true;
      _ledgerError = null;
    });
    try {
      final value = await _runCommand(<String>['developer', 'usage', 'list']);
      final rows = _parseLedger(value['jsonStdout']);
      if (!mounted) return;
      setState(() {
        _rows = rows;
        _ledgerLoading = false;
      });
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _ledgerError = l10n.developerUsageLoadError('$error');
        _ledgerLoading = false;
      });
    }
  }

  Future<void> _saveRow(_LedgerRow row) async {
    final l10n = AppLocalizations.of(context)!;
    final args = <String>['developer', 'usage', 'set', '${row.id}'];
    if (row.requestsController.text.trim().isNotEmpty) {
      args.addAll(<String>['--requests', row.requestsController.text.trim()]);
    }
    if (row.inputController.text.trim().isNotEmpty) {
      args.addAll(<String>['--uncached-input', row.inputController.text.trim()]);
    }
    if (row.cachedController.text.trim().isNotEmpty) {
      args.addAll(<String>['--cached-input', row.cachedController.text.trim()]);
    }
    if (row.cacheWriteController.text.trim().isNotEmpty) {
      args.addAll(<String>['--cache-write', row.cacheWriteController.text.trim()]);
    }
    if (row.totalInputController.text.trim().isNotEmpty) {
      args.addAll(<String>['--total-input', row.totalInputController.text.trim()]);
    }
    if (row.outputController.text.trim().isNotEmpty) {
      args.addAll(<String>['--output', row.outputController.text.trim()]);
    }
    if (args.length == 4) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.developerUsageInvalid)),
      );
      return;
    }
    try {
      await _runCommand(args);
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.developerUsageSaved('${row.id}'))),
      );
      setState(() => _editingId = null);
      await _loadLedger();
    } catch (error) {
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.developerResidueError('$error'))),
      );
    }
  }

  int _readInt(Object? json, String key) {
    if (json is Map<Object?, Object?>) {
      final value = json[key];
      if (value is num) return value.toInt();
    }
    return 0;
  }

  List<_LedgerRow> _parseLedger(Object? json) {
    if (json is! List<Object?>) return <_LedgerRow>[];
    final rows = <_LedgerRow>[];
    for (final entry in json) {
      if (entry is! Map<Object?, Object?>) continue;
      final id = (entry['id'] as num?)?.toInt();
      if (id == null) continue;
      final values = entry['values'];
      if (values is! Map<Object?, Object?>) continue;
      rows.add(_LedgerRow(
        id: id,
        requests: _asText(values['requestCount']),
        input: _asText(values['uncachedInputTokens']),
        cached: _asText(values['cachedInputTokens']),
        cacheWrite: _asText(values['cacheWriteTokens']),
        totalInput: _asText(values['totalInputTokens']),
        output: _asText(values['outputTokens']),
      ));
    }
    return rows;
  }

  String _asText(Object? value) => value == null ? '' : value.toString();

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return ListView(
      padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
      children: <Widget>[
        _buildResidueCard(l10n),
        const SizedBox(height: 12),
        _buildLedgerCard(l10n),
      ],
    );
  }

  Widget _buildResidueCard(AppLocalizations l10n) {
    return OperitGlassSurface(
      color: Theme.of(context).colorScheme.surfaceContainerHighest.withValues(alpha: 0.34),
      layer: OperitGlassSurfaceLayer.control,
      borderRadius: BorderRadius.circular(16),
      border: Border.all(
        color: Theme.of(context).colorScheme.outlineVariant.withValues(alpha: 0.18),
      ),
      material: true,
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Row(
              children: <Widget>[
                Icon(Icons.cleaning_services_outlined, color: Theme.of(context).colorScheme.primary),
                const SizedBox(width: 10),
                Text(
                  l10n.developerResidueSection,
                  style: Theme.of(context).textTheme.titleMedium?.copyWith(fontWeight: FontWeight.w800),
                ),
              ],
            ),
            const SizedBox(height: 8),
            Text(
              l10n.developerResidueDescription,
              style: Theme.of(context).textTheme.bodySmall,
            ),
            const SizedBox(height: 12),
            Wrap(
              spacing: 8,
              children: <Widget>[
                FilledButton.tonal(
                  onPressed: _residueBusy ? null : _scanResidue,
                  child: Text(l10n.developerResidueScan),
                ),
                FilledButton(
                  onPressed: _residueBusy ? null : _cleanResidue,
                  child: Text(l10n.developerResidueClean),
                ),
              ],
            ),
            if (_residueBusy) ...<Widget>[
              const SizedBox(height: 12),
              const M3LoadingIndicator(),
            ],
            if (_residueMessage != null) ...<Widget>[
              const SizedBox(height: 12),
              Text(
                _residueMessage!,
                style: Theme.of(context).textTheme.bodyMedium?.copyWith(
                  color: _residueError ? Theme.of(context).colorScheme.error : null,
                ),
              ),
            ],
          ],
        ),
      ),
    );
  }

  Widget _buildLedgerCard(AppLocalizations l10n) {
    return OperitGlassSurface(
      color: Theme.of(context).colorScheme.surfaceContainerHighest.withValues(alpha: 0.34),
      layer: OperitGlassSurfaceLayer.control,
      borderRadius: BorderRadius.circular(16),
      border: Border.all(
        color: Theme.of(context).colorScheme.outlineVariant.withValues(alpha: 0.18),
      ),
      material: true,
      child: Padding(
        padding: const EdgeInsets.all(16),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Row(
              children: <Widget>[
                Icon(Icons.data_object_outlined, color: Theme.of(context).colorScheme.primary),
                const SizedBox(width: 10),
                Text(
                  l10n.developerUsageSection,
                  style: Theme.of(context).textTheme.titleMedium?.copyWith(fontWeight: FontWeight.w800),
                ),
                const Spacer(),
                IconButton(
                  tooltip: l10n.developerUsageRefresh,
                  icon: const Icon(Icons.refresh_outlined),
                  onPressed: _loadLedger,
                ),
              ],
            ),
            const SizedBox(height: 8),
            Text(l10n.developerUsageDescription, style: Theme.of(context).textTheme.bodySmall),
            const SizedBox(height: 12),
            if (_ledgerLoading)
              const M3LoadingIndicator()
            else if (_ledgerError != null)
              Text(_ledgerError!, style: TextStyle(color: Theme.of(context).colorScheme.error))
            else if (_rows.isEmpty)
              Text(l10n.developerResidueNoResidue, style: Theme.of(context).textTheme.bodyMedium)
            else
              for (final row in _rows) _buildLedgerRow(l10n, row),
          ],
        ),
      ),
    );
  }

  Widget _buildLedgerRow(AppLocalizations l10n, _LedgerRow row) {
    final editing = _editingId == row.id;
    return Card(
      margin: const EdgeInsets.only(bottom: 10),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Row(
              children: <Widget>[
                Text(
                  l10n.developerUsageRow('${row.id}'),
                  style: Theme.of(context).textTheme.titleSmall?.copyWith(fontWeight: FontWeight.w800),
                ),
                const Spacer(),
                if (!editing)
                  TextButton(
                    onPressed: () => setState(() => _editingId = row.id),
                    child: Text(l10n.developerUsageEdit),
                  ),
              ],
            ),
            if (!editing)
              Wrap(
                spacing: 12,
                runSpacing: 4,
                children: <Widget>[
                  _infoChip(l10n.developerUsageRequests, row.requests),
                  _infoChip(l10n.developerUsageInput, row.input),
                  _infoChip(l10n.developerUsageCached, row.cached),
                  _infoChip(l10n.developerUsageCacheWrite, row.cacheWrite),
                  _infoChip(l10n.developerUsageTotalInput, row.totalInput),
                  _infoChip(l10n.developerUsageOutput, row.output),
                ],
              )
            else ...<Widget>[
              _editField(l10n.developerUsageRequests, row.requestsController),
              _editField(l10n.developerUsageInput, row.inputController),
              _editField(l10n.developerUsageCached, row.cachedController),
              _editField(l10n.developerUsageCacheWrite, row.cacheWriteController),
              _editField(l10n.developerUsageTotalInput, row.totalInputController),
              _editField(l10n.developerUsageOutput, row.outputController),
              const SizedBox(height: 8),
              Row(
                children: <Widget>[
                  TextButton(
                    onPressed: () => setState(() => _editingId = null),
                    child: Text(l10n.developerUsageCancel),
                  ),
                  const SizedBox(width: 8),
                  FilledButton(
                    onPressed: () => _saveRow(row),
                    child: Text(l10n.developerUsageSave),
                  ),
                ],
              ),
            ],
          ],
        ),
      ),
    );
  }

  Widget _infoChip(String label, String value) {
    return Chip(
      label: RichText(
        text: TextSpan(
          children: <TextSpan>[
            TextSpan(text: '$label: ', style: TextStyle(color: Theme.of(context).colorScheme.onSurfaceVariant)),
            TextSpan(text: value.isEmpty ? '-' : value),
          ],
        ),
      ),
    );
  }

  Widget _editField(String label, TextEditingController controller) {
    return Padding(
      padding: const EdgeInsets.only(bottom: 8),
      child: TextField(
        controller: controller,
        keyboardType: TextInputType.number,
        decoration: InputDecoration(
          labelText: label,
          border: const OutlineInputBorder(),
          isDense: true,
        ),
      ),
    );
  }
}

class _LedgerRow {
  _LedgerRow({
    required this.id,
    required this.requests,
    required this.input,
    required this.cached,
    required this.cacheWrite,
    required this.totalInput,
    required this.output,
  }) : requestsController = TextEditingController(text: requests),
       inputController = TextEditingController(text: input),
       cachedController = TextEditingController(text: cached),
       cacheWriteController = TextEditingController(text: cacheWrite),
       totalInputController = TextEditingController(text: totalInput),
       outputController = TextEditingController(text: output);

  final int id;
  final String requests;
  final String input;
  final String cached;
  final String cacheWrite;
  final String totalInput;
  final String output;

  final TextEditingController requestsController;
  final TextEditingController inputController;
  final TextEditingController cachedController;
  final TextEditingController cacheWriteController;
  final TextEditingController totalInputController;
  final TextEditingController outputController;
}
