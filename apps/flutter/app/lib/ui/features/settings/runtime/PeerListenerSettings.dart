// ignore_for_file: file_names

import 'dart:convert';
import 'dart:math';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart';
import '../../../../l10n/generated/app_localizations.dart';
import '../../../common/components/OperitDialog.dart';
import '../../../theme/OperitFormStyles.dart';

/// Keeps connection settings and their single save action in the same dialog.
class PeerListenerSettingsDialog extends StatefulWidget {
  /// Creates the settings dialog for the current device.
  const PeerListenerSettingsDialog({
    super.key,
    required this.clients,
    this.onBusyChanged,
  });

  final GeneratedCoreProxyClients clients;
  final ValueChanged<bool>? onBusyChanged;

  /// Creates the state that coordinates form loading and saving.
  @override
  State<PeerListenerSettingsDialog> createState() =>
      _PeerListenerSettingsDialogState();
}

class _PeerListenerSettingsDialogState
    extends State<PeerListenerSettingsDialog> {
  final _formKey = GlobalKey<_PeerListenerSettingsState>();
  bool _busy = true;

  /// Keeps the dialog actions in sync with the form's busy state.
  void _busyChanged(bool busy) {
    if (!mounted) return;
    setState(() => _busy = busy);
    widget.onBusyChanged?.call(busy);
  }

  /// Closes the dialog after the form successfully saves its settings.
  Future<void> _save() async {
    final saved = await _formKey.currentState?._apply() ?? false;
    if (mounted && saved) Navigator.pop(context);
  }

  /// Builds the shared dialog shell and its save action.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return PopScope(
      canPop: !_busy,
      child: OperitDialogScaffold(
        title: l10n.deviceSpaceConnectionSettings,
        icon: const Icon(Icons.tune_rounded),
        maxWidth: 488,
        contentPadding: const EdgeInsets.fromLTRB(20, 0, 20, 16),
        showCloseButton: true,
        closeButtonEnabled: !_busy,
        actions: [
          FilledButton(
            onPressed: !_busy && _formKey.currentState?._loaded == true
                ? _save
                : null,
            child: Text(l10n.save),
          ),
        ],
        child: PeerListenerSettings(
          key: _formKey,
          clients: widget.clients,
          onBusyChanged: _busyChanged,
        ),
      ),
    );
  }
}

/// Manages node-local discovery, and explicit listener binding.
class PeerListenerSettings extends StatefulWidget {
  /// Creates the node-local connection settings panel.
  const PeerListenerSettings({
    super.key,
    required this.clients,
    this.enabled = true,
    this.onBusyChanged,
  });

  final GeneratedCoreProxyClients clients;
  final bool enabled;
  final ValueChanged<bool>? onBusyChanged;

  /// Creates state that owns the listener settings form.
  @override
  State<PeerListenerSettings> createState() => _PeerListenerSettingsState();
}

class _PeerListenerSettingsState extends State<PeerListenerSettings> {
  final _bindHost = TextEditingController();
  final _bindPort = TextEditingController();
  final _directoryUrl = TextEditingController();
  final _groupKey = TextEditingController();
  final _discoveryPort = TextEditingController();
  final _relayServer = TextEditingController();
  final _relayToken = TextEditingController();
  final _relayDiscoveryToken = TextEditingController();
  Set<PeerTransport> _transports = {};
  PeerListenerCapabilities? _capabilities;
  PeerHostPortMode? _portMode;
  bool _discoverable = false;
  bool _busy = true;
  bool _loaded = false;
  String? _error;

  /// Loads the node-local listener configuration when the panel opens.
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _load();
    });
  }

  /// Releases the address text controllers.
  @override
  void dispose() {
    _bindHost.dispose();
    _bindPort.dispose();
    _directoryUrl.dispose();
    _groupKey.dispose();
    _discoveryPort.dispose();
    _relayServer.dispose();
    _relayToken.dispose();
    _relayDiscoveryToken.dispose();
    super.dispose();
  }

  /// Loads the persisted listener configuration into the settings form.
  Future<void> _load() async {
    setState(() {
      _busy = true;
      _error = null;
    });
    widget.onBusyChanged?.call(true);
    try {
      final config = await widget.clients.server.runtimeRemoteLinkService
          .localHostConfig();
      if (config == null) {
        throw StateError('Runtime listener preferences were not initialized');
      }
      final capabilities = await widget.clients.server.runtimeRemoteLinkService
          .listenerCapabilities();
      final discovery = config.discovery;
      final relayServer = await widget.clients.server.runtimeRemoteLinkService
          .relayServer();
      final relayDiscoveryToken = await widget
          .clients
          .server
          .runtimeRemoteLinkService
          .relayDiscoveryToken();
      if (!mounted) return;
      setState(() {
        _directoryUrl.text = discovery?.directoryUrl ?? '';
        _groupKey.text = discovery?.groupKey ?? '';
        _discoveryPort.text = (discovery?.listenPort ?? 37196).toString();
        _relayServer.text = relayServer;
        _relayDiscoveryToken.text = relayDiscoveryToken;
        _capabilities = capabilities;
        _updateFields(config);
        _loaded = true;
      });
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        widget.onBusyChanged?.call(false);
      }
    }
  }

  /// Persists listener settings, reporting success only after listeners restart.
  Future<bool> _apply() async {
    if (_busy || !_loaded || !widget.enabled) return false;
    final l10n = AppLocalizations.of(context)!;
    if (_relayServer.text.trim().isNotEmpty &&
        (_relayDiscoveryToken.text.isEmpty ||
            utf8.encode(_relayDiscoveryToken.text).length > 256)) {
      setState(() => _error = l10n.peerRelayDiscoveryTokenInvalid);
      return false;
    }
    final discoverable = _discoverable;
    final activeTransports = _transports.where(_supports).toList();
    final activeDiscovery =
        discoverable && _capabilities!.discoveryAdvertisement;
    if (activeTransports.isEmpty && activeDiscovery) {
      setState(() => _error = l10n.settingsPeerDiscoveryNeedsTransport);
      return false;
    }
    final host = _bindHost.text.trim().replaceAll(RegExp(r'^\[|\]$'), '');
    final automatic = _portMode == PeerHostPortMode.automatic;
    final portText = _bindPort.text.trim();
    final port = int.tryParse(portText);
    if (host.isEmpty) {
      setState(() => _error = l10n.settingsPeerAddressRequired);
      return false;
    }
    if (port == null || port < (automatic ? 0 : 1) || port > 65535) {
      setState(() => _error = l10n.settingsPeerPortRequired);
      return false;
    }
    final directory = _directoryUrl.text.trim();
    final group = _groupKey.text.trim();
    final discoveryPort = int.tryParse(_discoveryPort.text.trim());
    final uri = Uri.tryParse(directory);
    if (discoveryPort == null ||
        discoveryPort < (directory.isEmpty && group.isNotEmpty ? 1 : 0) ||
        discoveryPort > 65535 ||
        (group.isNotEmpty &&
            (utf8.encode(group).length < 16 ||
                utf8.encode(group).length > 128)) ||
        (directory.isNotEmpty &&
            (group.isEmpty ||
                uri == null ||
                !['http', 'https'].contains(uri.scheme) ||
                uri.host.isEmpty ||
                uri.userInfo.isNotEmpty ||
                uri.hasQuery ||
                uri.hasFragment ||
                !['', '/'].contains(uri.path) ||
                utf8.encode(directory).length > 2048))) {
      setState(() => _error = l10n.settingsPeerNetworkDiscoveryInvalid);
      return false;
    }
    final discovery = directory.isEmpty && group.isEmpty
        ? null
        : PeerDiscoveryConfig(
            directoryUrl: directory,
            groupKey: group,
            listenPort: discoveryPort,
          );
    setState(() {
      _busy = true;
      _error = null;
    });
    widget.onBusyChanged?.call(true);
    final service = widget.clients.server.runtimeRemoteLinkService;
    try {
      final config = PeerHostConfig(
        bindAddress: _composeBindAddress(host, portText),
        transports: _transports.toList(),
        discoveryEnabled: discoverable,
        discovery: discovery,
        portMode: _portMode!,
        updatedAt: DateTime.now().millisecondsSinceEpoch,
      );
      await service.stopListening();
      await service.saveLocalHostConfig(config: config);
      await service.configureRelay(
        server: _relayServer.text.trim(),
        accessToken: _relayToken.text.trim(),
        discoveryToken: _relayDiscoveryToken.text,
      );
      _relayToken.clear();
      if (mounted) setState(() => _updateFields(config));
      if (activeTransports.isNotEmpty ||
          discovery != null ||
          _relayServer.text.trim().isNotEmpty) {
        await service.startListening(transports: activeTransports);
      }
      final applied = await service.localHostConfig();
      if (applied == null) {
        throw StateError('Listener configuration is missing after save');
      }
      if (!mounted) return false;
      setState(() => _updateFields(applied));
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(l10n.settingsPeerApplied)));
      return true;
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
      return false;
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        widget.onBusyChanged?.call(false);
      }
    }
  }

  /// Updates form values from the configuration persisted by the runtime.
  void _updateFields(PeerHostConfig config) {
    final parts = _splitBindAddress(config.bindAddress);
    _bindHost.text = parts.host;
    _bindPort.text = parts.port;
    _transports = config.transports.toSet();
    _portMode = config.portMode;
    _discoverable = config.discoveryEnabled;
  }

  /// Splits the persisted SocketAddr into independently editable host and port fields.
  ({String host, String port}) _splitBindAddress(String address) {
    final value = address.trim();
    if (value.startsWith('[')) {
      final close = value.indexOf(']');
      if (close > 0 && close + 1 < value.length && value[close + 1] == ':') {
        return (
          host: value.substring(1, close),
          port: value.substring(close + 2),
        );
      }
    }
    final separator = value.lastIndexOf(':');
    if (separator > 0 && value.indexOf(':') == separator) {
      return (
        host: value.substring(0, separator),
        port: value.substring(separator + 1),
      );
    }
    return (host: value.replaceFirst(RegExp(r'^\[|\]$'), ''), port: '');
  }

  /// Reassembles the Host-compatible SocketAddr after form validation.
  String _composeBindAddress(String host, String port) {
    return host.contains(':') ? '[$host]:$port' : '$host:$port';
  }

  /// Checks one inbound transport against the loaded Host capability declaration.
  bool _supports(PeerTransport transport) {
    final capabilities = _capabilities;
    return capabilities != null && capabilities.transports.contains(transport);
  }

  /// Builds the shared field styling and allows help text to wrap on phones.
  InputDecoration _fieldDecoration(
    String label, {
    String? hint,
    String? help,
    Widget? suffixIcon,
  }) {
    return InputDecoration(
      labelText: label,
      hintText: hint,
      helper: help == null ? null : Text(help),
      suffixIcon: suffixIcon,
      isDense: true,
      contentPadding: const EdgeInsets.symmetric(horizontal: 12, vertical: 14),
      border: const OutlineInputBorder(
        borderRadius: BorderRadius.all(Radius.circular(10)),
      ),
    );
  }

  /// Builds the common expandable header and its padded form body.
  Widget _expandableSection({
    required String title,
    required IconData icon,
    required List<Widget> children,
  }) {
    return ExpansionTile(
      leading: Icon(icon, size: 20),
      title: Text(title),
      children: [
        Column(
          spacing: 12,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: children,
        ),
      ],
    );
  }

  /// Builds the relay address and access fields.
  Widget _relaySection(
    AppLocalizations l10n,
    bool enabled,
    TextStyle? helpStyle,
  ) {
    return _expandableSection(
      title: l10n.peerRelayReceiving,
      icon: Icons.hub_outlined,
      children: [
        Text(l10n.peerRelayReceivingHint, style: helpStyle),
        TextField(
          key: const ValueKey('peer-relay-server'),
          controller: _relayServer,
          enabled: enabled,
          keyboardType: TextInputType.url,
          decoration: _fieldDecoration(
            l10n.peerRelayServer,
            hint: '192.0.2.1:37197',
          ),
        ),
        TextField(
          key: const ValueKey('peer-relay-token'),
          controller: _relayToken,
          enabled: enabled,
          obscureText: true,
          autocorrect: false,
          enableSuggestions: false,
          decoration: _fieldDecoration(
            l10n.peerRelayRegistrationToken,
            help: l10n.peerRelayRegistrationTokenHint,
          ),
        ),
        TextField(
          key: const ValueKey('peer-relay-discovery-token'),
          controller: _relayDiscoveryToken,
          enabled: enabled,
          autocorrect: false,
          enableSuggestions: false,
          decoration: _fieldDecoration(
            l10n.peerRelayDiscoveryToken,
            help: l10n.peerRelayDiscoveryTokenHint,
          ),
        ),
      ],
    );
  }

  /// Builds the discovery directory, transports, and listener address fields.
  Widget _advancedSection(
    BuildContext context,
    AppLocalizations l10n,
    bool enabled,
    TextStyle? helpStyle,
  ) {
    return _expandableSection(
      title: l10n.settingsPeerAdvanced,
      icon: Icons.tune_outlined,
      children: [
        Text(l10n.settingsPeerNetworkDiscoveryHelp, style: helpStyle),
        TextField(
          key: const ValueKey('peer-discovery-directory'),
          controller: _directoryUrl,
          enabled: enabled,
          keyboardType: TextInputType.url,
          decoration: _fieldDecoration(
            l10n.settingsPeerDiscoveryDirectory,
            hint: 'http://192.168.1.2:37196',
          ),
        ),
        TextField(
          key: const ValueKey('peer-discovery-group'),
          controller: _groupKey,
          enabled: enabled,
          obscureText: true,
          autocorrect: false,
          enableSuggestions: false,
          decoration: _fieldDecoration(
            l10n.settingsPeerDiscoveryGroup,
            suffixIcon: IconButton(
              tooltip: l10n.settingsPeerDiscoveryGenerateKey,
              onPressed: enabled
                  ? () {
                      final random = Random.secure();
                      _groupKey.text = base64UrlEncode(
                        List<int>.generate(24, (_) => random.nextInt(256)),
                      );
                    }
                  : null,
              icon: const Icon(Icons.refresh),
            ),
          ),
        ),
        Align(
          alignment: AlignmentDirectional.centerEnd,
          child: TextButton.icon(
            onPressed: enabled
                ? () async {
                    await Clipboard.setData(
                      ClipboardData(text: _groupKey.text),
                    );
                  }
                : null,
            icon: const Icon(Icons.copy, size: 16),
            label: Text(l10n.settingsPeerDiscoveryCopyKey),
          ),
        ),
        TextField(
          key: const ValueKey('peer-discovery-port'),
          controller: _discoveryPort,
          enabled: enabled,
          keyboardType: TextInputType.number,
          inputFormatters: [FilteringTextInputFormatter.digitsOnly],
          decoration: _fieldDecoration(
            l10n.settingsPeerDiscoveryPort,
            help: l10n.settingsPeerDiscoveryPortHelp,
          ),
        ),
        Text(l10n.settingsPeerTransportHelp, style: helpStyle),
        Wrap(
          spacing: 8,
          runSpacing: 8,
          children: [
            for (final entry in {
              PeerTransport.tcp: 'TCP',
              PeerTransport.bluetooth: 'Bluetooth',
              PeerTransport.serial: 'Serial',
              PeerTransport.http: 'HTTP',
              PeerTransport.webSocket: 'WebSocket',
            }.entries)
              FilterChip(
                visualDensity: VisualDensity.compact,
                label: Text(entry.value),
                tooltip: _supports(entry.key)
                    ? null
                    : l10n.settingsPeerTransportUnavailable(entry.value),
                selected: _transports.contains(entry.key),
                onSelected: enabled && _supports(entry.key)
                    ? (selected) => setState(() {
                        if (selected) {
                          _transports.add(entry.key);
                        } else {
                          _transports.remove(entry.key);
                        }
                      })
                    : null,
              ),
          ],
        ),
        OperitFormStyles.dropdownButtonFormField<PeerHostPortMode>(
          context,
          initialValue: _portMode,
          isExpanded: true,
          items: [
            DropdownMenuItem(
              value: PeerHostPortMode.automatic,
              child: Text(l10n.settingsPeerPortModeAutomatic),
            ),
            DropdownMenuItem(
              value: PeerHostPortMode.fixed,
              child: Text(l10n.settingsPeerPortModeFixed),
            ),
          ],
          onChanged: enabled
              ? (value) {
                  if (value != null) {
                    setState(() {
                      _portMode = value;
                      if (value == PeerHostPortMode.automatic) {
                        _bindPort.text = '0';
                      }
                    });
                  }
                }
              : null,
          decoration: _fieldDecoration(
            l10n.settingsPeerPortMode,
            help: l10n.settingsPeerPortModeHelp,
          ),
        ),
        TextField(
          key: const ValueKey('peer-bind-host'),
          controller: _bindHost,
          enabled: enabled,
          decoration: _fieldDecoration(
            l10n.settingsPeerBindAddress,
            help: l10n.settingsPeerBindAddressHelp,
          ),
        ),
        TextField(
          key: const ValueKey('peer-bind-port'),
          controller: _bindPort,
          enabled: enabled && _portMode != PeerHostPortMode.automatic,
          keyboardType: TextInputType.number,
          inputFormatters: [FilteringTextInputFormatter.digitsOnly],
          decoration: _fieldDecoration(
            l10n.settingsPeerBindPort,
            help: _portMode == PeerHostPortMode.automatic
                ? l10n.settingsPeerBindPortAutomaticHelp
                : l10n.settingsPeerBindPortHelp,
          ),
        ),
      ],
    );
  }

  /// Renders every settings section with matching card and header styling.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final enabled = widget.enabled && _loaded && !_busy;
    final helpStyle = theme.textTheme.bodySmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    return ListTileTheme(
      data: ListTileThemeData(
        contentPadding: const EdgeInsets.symmetric(horizontal: 14),
        horizontalTitleGap: 12,
        minLeadingWidth: 20,
        minTileHeight: 56,
        minVerticalPadding: 12,
        visualDensity: VisualDensity.standard,
        iconColor: colors.onSurfaceVariant,
        titleTextStyle: theme.textTheme.titleSmall,
        subtitleTextStyle: helpStyle,
      ),
      child: ExpansionTileTheme(
        data: ExpansionTileThemeData(
          shape: const Border(),
          collapsedShape: const Border(),
          textColor: colors.onSurface,
          collapsedTextColor: colors.onSurface,
          iconColor: colors.onSurfaceVariant,
          collapsedIconColor: colors.onSurfaceVariant,
          childrenPadding: const EdgeInsets.fromLTRB(14, 0, 14, 14),
        ),
        child: Column(
          spacing: 8,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            for (final section in [
              _relaySection(l10n, enabled, helpStyle),
              SwitchListTile(
                secondary: const Icon(Icons.wifi_find_rounded, size: 20),
                title: Text(l10n.settingsRuntimeEnableDiscovery),
                subtitle: Text(
                  _loaded && !_capabilities!.discoveryAdvertisement
                      ? l10n.settingsPeerDiscoveryUnavailable
                      : l10n.settingsRuntimeEnableDiscoveryDescription,
                ),
                value:
                    _discoverable &&
                    _capabilities?.discoveryAdvertisement == true,
                onChanged: enabled && _capabilities!.discoveryAdvertisement
                    ? (value) => setState(() => _discoverable = value)
                    : null,
              ),
              _advancedSection(context, l10n, enabled, helpStyle),
            ])
              Card.outlined(
                margin: EdgeInsets.zero,
                color: colors.surfaceContainerLow,
                clipBehavior: Clip.antiAlias,
                child: section,
              ),
            if (_busy) const LinearProgressIndicator(),
            if (_error != null)
              Padding(
                padding: const EdgeInsets.all(12),
                child: SelectableText(
                  _error!,
                  style: TextStyle(color: colors.error),
                ),
              ),
            if (!_loaded && !_busy)
              TextButton(onPressed: _load, child: Text(l10n.retry)),
          ],
        ),
      ),
    );
  }
}
