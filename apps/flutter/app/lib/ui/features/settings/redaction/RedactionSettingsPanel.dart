// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../../../core/bridge/OperitRuntimeBridge.dart';
import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart'
    show LocalRedactionSettings;
import '../components/SettingsSatinControls.dart';
import '../local_models/LocalModelSettingsPanel.dart';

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

  /// Loads the saved state before allowing any changes.
  @override
  void initState() {
    super.initState();
    _loadSettings();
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
          constraints: const BoxConstraints(maxWidth: 640),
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
                        icon: Icons.shield_outlined,
                        title: l10n.settingsRedactionEnable,
                        value: settings.enabled,
                        onChanged: canToggle ? _setEnabled : null,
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
                  const SizedBox(height: 8),
                  Text(
                    l10n.settingsCategoryRedactionDescription,
                    style: bodyStyle,
                  ),
                  const SizedBox(height: 4),
                  Text(l10n.settingsRedactionLimitations, style: bodyStyle),
                ],
              ),
              SatinSectionCard(
                title: l10n.settingsRedactionLocalModel,
                icon: Icons.memory_outlined,
                children: [
                  if (settings != null && !settings.installed) ...[
                    Text(
                      settings.enabled
                          ? l10n.settingsRedactionSendingBlocked
                          : l10n.settingsRedactionRequiresModel,
                      style: settings.enabled
                          ? bodyStyle?.copyWith(color: theme.colorScheme.error)
                          : bodyStyle,
                    ),
                    const SizedBox(height: 8),
                  ],
                  SatinActionTile(
                    icon: Icons.memory_outlined,
                    title: l10n.settingsRedactionManageModel,
                    subtitle: settings == null
                        ? null
                        : settings.installed
                        ? l10n.localModelsModelInstalled
                        : l10n.localModelsModelNotInstalled,
                    onTap: _busy ? null : _openModelSettings,
                  ),
                ],
              ),
            ],
          ),
        ),
      ),
    );
  }
}
