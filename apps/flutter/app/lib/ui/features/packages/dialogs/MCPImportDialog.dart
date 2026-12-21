import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'dart:convert';

import 'package:file_selector/file_selector.dart';
import 'package:flutter/material.dart';

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../theme/OperitFormStyles.dart';
import '../utils/MCPCommandRunner.dart';
import '../components/ExtensionScopeControls.dart';

class MCPImportResult {
  const MCPImportResult({required this.message});

  final String message;
}

class _ImportedMcpServerLifecycle {
  const _ImportedMcpServerLifecycle({
    required this.serverId,
    required this.enabled,
  });

  final String serverId;
  final bool enabled;
}

class MCPImportDialog extends StatefulWidget {
  const MCPImportDialog({super.key, required this.clients});

  final GeneratedCoreProxyClients clients;

  @override
  State<MCPImportDialog> createState() => _MCPImportDialogState();
}

enum _MCPImportMode { zip, github, config, form }

class _MCPImportDialogState extends State<MCPImportDialog> {
  final _formKey = GlobalKey<FormState>();
  final _configFormPaneKey = GlobalKey<_MCPFormConfigPaneState>();
  final _pluginIdController = TextEditingController();
  final _repoUrlController = TextEditingController();
  final _nameController = TextEditingController();
  final _mergeConfigController = TextEditingController();

  _MCPImportMode _mode = _MCPImportMode.zip;
  XFile? _zipFile;
  bool _busy = false;

  @override
  void dispose() {
    _pluginIdController.dispose();
    _repoUrlController.dispose();
    _nameController.dispose();
    _mergeConfigController.dispose();
    super.dispose();
  }

  /// Builds the import dialog with a width-aware mode selector.
  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return AlertDialog(
      icon: const Icon(Icons.cloud_outlined),
      title: Text(context.l10n.uiMCPImportDialogTitle),
      content: SizedBox(
        width: 520,
        child: _scrollableContent(
          Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              _MCPImportModeSelector(
                mode: _mode,
                enabled: !_busy,
                onChanged: (mode) => setState(() => _mode = mode),
              ),
              const SizedBox(height: 16),
              Text(
                _mode == _MCPImportMode.zip || _mode == _MCPImportMode.github
                    ? context.l10n.uiMCPImportDialogChildren
                    : context.l10n.uiMCPImportDialogChildren2,
              ),
              const SizedBox(height: 12),
              AnimatedSwitcher(
                duration: const Duration(milliseconds: 160),
                // Fade in the selected pane without retaining offscreen form controls.
                layoutBuilder: (current, _) => current!,
                child: _mode == _MCPImportMode.config
                    ? _JsonMergePane(
                        key: const ValueKey<_MCPImportMode>(
                          _MCPImportMode.config,
                        ),
                        controller: _mergeConfigController,
                        enabled: !_busy,
                      )
                    : _mode == _MCPImportMode.form
                    ? MCPFormConfigPane(
                        key: _configFormPaneKey,
                        enabled: !_busy,
                        onMergeForm: _mergeFormConfig,
                      )
                    : Form(
                        key: _formKey,
                        child: Column(
                          key: ValueKey<_MCPImportMode>(_mode),
                          mainAxisSize: MainAxisSize.min,
                          children: <Widget>[
                            if (_mode == _MCPImportMode.zip)
                              _ZipPickerRow(
                                file: _zipFile,
                                enabled: !_busy,
                                onPick: _pickZip,
                              )
                            else
                              TextFormField(
                                controller: _repoUrlController,
                                enabled: !_busy,
                                decoration: InputDecoration(
                                  labelText:
                                      context.l10n.uiMCPImportDialogLabelText,
                                  prefixIcon: Icon(Icons.link),
                                ),
                                validator: _required,
                              ),
                            const SizedBox(height: 12),
                            TextFormField(
                              controller: _pluginIdController,
                              enabled: !_busy,
                              decoration: const InputDecoration(
                                labelText: 'MCP ID',
                                prefixIcon: Icon(Icons.tag),
                              ),
                              validator: _required,
                            ),
                            const SizedBox(height: 12),
                            TextFormField(
                              controller: _nameController,
                              enabled: !_busy,
                              decoration: InputDecoration(
                                labelText: context.l10n.workspaceFileName,
                                prefixIcon: Icon(Icons.title),
                              ),
                              validator: _required,
                            ),
                            const SizedBox(height: 12),
                            Text(
                              context.l10n.uiMCPImportDialogChildren3,
                              style: Theme.of(context).textTheme.bodySmall
                                  ?.copyWith(
                                    color: Theme.of(
                                      context,
                                    ).colorScheme.onSurfaceVariant,
                                  ),
                            ),
                          ],
                        ),
                      ),
              ),
              if (_busy) ...<Widget>[
                const SizedBox(height: 16),
                LinearProgressIndicator(
                  minHeight: 2,
                  color: colorScheme.primary,
                ),
              ],
            ],
          ),
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: _busy ? null : () => Navigator.of(context).pop(),
          child: Text(context.l10n.close),
        ),
        if (_mode == _MCPImportMode.zip || _mode == _MCPImportMode.github)
          FilledButton(
            onPressed: _busy ? null : _installPlugin,
            child: Text(context.l10n.localModelsInstall),
          )
        else
          FilledButton(
            onPressed: _busy
                ? null
                : _mode == _MCPImportMode.config
                ? _mergeConfig
                : _mergeFormConfigFromPane,
            child: Text(context.l10n.uiMCPImportDialogChild),
          ),
      ],
    );
  }

  /// Keeps the content layer stable when keyboard insets change scroll overflow.
  Widget _scrollableContent(Widget content) {
    return SingleChildScrollView(child: RepaintBoundary(child: content));
  }

  Future<void> _pickZip() async {
    final file = await openFile(
      acceptedTypeGroups: const <XTypeGroup>[
        XTypeGroup(label: 'Zip', extensions: <String>['zip']),
      ],
    );
    if (file == null) {
      return;
    }
    setState(() {
      _zipFile = file;
    });
  }

  /// Uses structured MCP definitions to enforce the local deployment boundary.
  Future<String?> _chooseConfigScope(String jsonConfig) async {
    final document = jsonDecode(jsonConfig);
    if (document is! Map<String, dynamic> ||
        document['mcpServers'] is! Map<String, dynamic>) {
      throw FormatException(context.l10n.uiMCPImportDialogChooseConfigScope);
    }
    final servers = document['mcpServers'] as Map<String, dynamic>;
    if (servers.isEmpty) {
      throw FormatException(context.l10n.uiMCPImportDialogChooseConfigScope2);
    }
    for (final definition in servers.values) {
      if (definition is! Map<String, dynamic>) {
        throw FormatException(context.l10n.uiMCPImportDialogChooseConfigScope3);
      }
      final command = definition['command'];
      final url = definition['url'];
      final local = command is String && command.trim().isNotEmpty;
      final remote = url is String && url.trim().isNotEmpty;
      if (local == remote) {
        throw FormatException(context.l10n.uiMCPImportDialogChooseConfigScope4);
      }
    }
    final hasLocal = servers.values.any(
      (definition) =>
          definition['command'] is String &&
          (definition['command'] as String).trim().isNotEmpty,
    );
    if (hasLocal) return 'device';
    if (!mounted) return null;
    return chooseExtensionScope(context);
  }

  Future<void> _mergeConfig() async {
    final jsonConfig = _mergeConfigController.text.trim();
    if (jsonConfig.isEmpty) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(context.l10n.uiMCPImportDialogContent),
          behavior: SnackBarBehavior.floating,
        ),
      );
      return;
    }
    String? scope;
    try {
      scope = await _chooseConfigScope(jsonConfig);
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text(error.toString())));
      }
      return;
    }
    if (scope == null) return;
    await _run(() async {
      final lifecycles = _serverLifecyclesFromConfig(jsonConfig);
      final count = await widget.clients.permissionsMcpRuntimeMcpLocalServer
          .mergeConfigFromJsonWithScope(jsonConfig: jsonConfig, scope: scope!);
      await _applyImportedServerLifecycles(lifecycles);
      return AppLocalizationContext.current.uiMCPImportDialogMergeConfig((count).toString());
    });
  }

  Future<void> _mergeFormConfig(String jsonConfig) async {
    String? scope;
    try {
      scope = await _chooseConfigScope(jsonConfig);
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text(error.toString())));
      }
      return;
    }
    if (scope == null) return;
    await _run(() async {
      final lifecycles = _serverLifecyclesFromConfig(jsonConfig);
      final count = await widget.clients.permissionsMcpRuntimeMcpLocalServer
          .mergeConfigFromJsonWithScope(jsonConfig: jsonConfig, scope: scope!);
      await _applyImportedServerLifecycles(lifecycles);
      return AppLocalizationContext.current.uiMCPImportDialogMergeConfig((count).toString());
    });
  }

  Future<void> _mergeFormConfigFromPane() async {
    await _configFormPaneKey.currentState?.merge();
  }

  Future<void> _installPlugin() async {
    if (!_formKey.currentState!.validate()) {
      return;
    }
    if (_mode == _MCPImportMode.zip && _zipFile == null) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(context.l10n.skillImportChooseZip),
          behavior: SnackBarBehavior.floating,
        ),
      );
      return;
    }
    await _run(() {
      final pluginId = _pluginIdController.text.trim();
      final name = _nameController.text.trim();
      if (_mode == _MCPImportMode.zip) {
        return widget.clients.application
            .mcpRepository()
            .installMcpServerFromZipForFlutter(
              pluginId: pluginId,
              zipPath: _zipFile!.path,
              name: name,
              description: '',
              mcpConfig: '',
            )
            .then((path) async {
              await startMcpServer(clients: widget.clients, serverId: pluginId);
              return path;
            });
      }
      return widget.clients.application
          .mcpRepository()
          .installMcpServerWithObjectForFlutter(
            pluginId: pluginId,
            repoUrl: _repoUrlController.text.trim(),
            name: name,
            description: '',
            mcpConfig: '',
          )
          .then((path) async {
            await startMcpServer(clients: widget.clients, serverId: pluginId);
            return path;
          });
    }, successMessage: context.l10n.uiMCPImportDialogSuccessMessage);
  }

  List<_ImportedMcpServerLifecycle> _serverLifecyclesFromConfig(
    String jsonConfig,
  ) {
    final decoded = jsonDecode(jsonConfig);
    if (decoded is! Map<Object?, Object?>) {
      throw FormatException(
        context.l10n.uiMCPImportDialogServerLifecyclesFromConfig,
      );
    }
    final rawServers = decoded['mcpServers'];
    if (rawServers is! Map<Object?, Object?>) {
      throw FormatException(
        context.l10n.uiMCPImportDialogServerLifecyclesFromConfig2,
      );
    }
    final lifecycles = <_ImportedMcpServerLifecycle>[];
    for (final entry in rawServers.entries) {
      final rawServerId = entry.key;
      if (rawServerId is! String || rawServerId.trim().isEmpty) {
        throw FormatException(
          context.l10n.uiMCPImportDialogServerLifecyclesFromConfig3,
        );
      }
      final rawConfig = entry.value;
      if (rawConfig is! Map<Object?, Object?>) {
        throw FormatException(
          context.l10n.uiMCPImportDialogServerLifecyclesFromConfig4(
            (rawServerId).toString(),
          ),
        );
      }
      final rawDisabled = rawConfig['disabled'];
      if (rawDisabled != null && rawDisabled is! bool) {
        throw FormatException(
          context.l10n.uiMCPImportDialogServerLifecyclesFromConfig5(
            (rawServerId).toString(),
          ),
        );
      }
      lifecycles.add(
        _ImportedMcpServerLifecycle(
          serverId: rawServerId.trim(),
          enabled: rawDisabled != true,
        ),
      );
    }
    return lifecycles;
  }

  Future<void> _applyImportedServerLifecycles(
    List<_ImportedMcpServerLifecycle> lifecycles,
  ) async {
    for (final lifecycle in lifecycles) {
      await applyMcpServerLifecycle(
        clients: widget.clients,
        serverId: lifecycle.serverId,
        enabled: lifecycle.enabled,
      );
    }
  }

  Future<void> _run(
    Future<String> Function() action, {
    String? successMessage,
  }) async {
    setState(() {
      _busy = true;
    });
    try {
      final result = await action();
      if (!mounted) {
        return;
      }
      Navigator.of(
        context,
      ).pop(MCPImportResult(message: successMessage ?? result));
    } catch (error, stackTrace) {
      debugPrint('Failed to import MCP: $error\n$stackTrace');
      if (!mounted) {
        return;
      }
      setState(() {
        _busy = false;
      });
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(error.toString()),
          behavior: SnackBarBehavior.floating,
        ),
      );
    }
  }

  String? _required(String? value) {
    return value == null || value.trim().isEmpty ? context.l10n.required : null;
  }
}

/// Keeps the segmented selector readable at the available width and text scale.
class _MCPImportModeSelector extends StatelessWidget {
  /// Creates the selector for the current import mode.
  const _MCPImportModeSelector({
    required this.mode,
    required this.enabled,
    required this.onChanged,
  });

  final _MCPImportMode mode;
  final bool enabled;
  final ValueChanged<_MCPImportMode> onChanged;

  static List<(_MCPImportMode, String, IconData)> get _options => [
    (_MCPImportMode.zip, 'ZIP', Icons.archive_outlined),
    (_MCPImportMode.github, 'GitHub', Icons.code),
    (
      _MCPImportMode.config,
      AppLocalizationContext.current.uiMCPImportDialogOptions,
      Icons.data_object,
    ),
    (
      _MCPImportMode.form,
      AppLocalizationContext.current.uiMCPImportDialogOptions2,
      Icons.tune_outlined,
    ),
  ];

  /// Fits the original segments or arranges compact segments to fit the labels.
  @override
  Widget build(BuildContext context) {
    final painter = TextPainter(
      textDirection: Directionality.of(context),
      textScaler: MediaQuery.textScalerOf(context),
    );
    final labelStyle = Theme.of(context).textTheme.labelLarge;
    var widestLabel = 0.0;
    for (final (_, label, _) in _options) {
      painter.text = TextSpan(text: label, style: labelStyle);
      painter.layout();
      if (painter.width > widestLabel) widestLabel = painter.width;
    }
    painter.dispose();

    return LayoutBuilder(
      builder: (context, constraints) {
        final slot = constraints.maxWidth / _options.length;
        // The standard segments reserve 28 for padding, 18 for the icon and
        // 8 for its gap. Compact segments only need their label and padding.
        if (slot >= widestLabel + 54) {
          return _buildSegments(_options, showIcons: true);
        }
        if (slot >= widestLabel + 16) return _buildSegments(_options);
        return Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            _buildSegments(_options.take(2)),
            _buildSegments(_options.skip(2)),
          ],
        );
      },
    );
  }

  /// Shares the same selected mode across all segments and rows.
  Widget _buildSegments(
    Iterable<(_MCPImportMode, String, IconData)> options, {
    bool showIcons = false,
  }) {
    return SegmentedButton<_MCPImportMode>(
      segments: [
        for (final (value, label, icon) in options)
          ButtonSegment(
            value: value,
            label: Text(label, maxLines: 1, softWrap: false),
            icon: showIcons ? Icon(icon) : null,
          ),
      ],
      selected: {if (options.any((option) => option.$1 == mode)) mode},
      emptySelectionAllowed: true,
      showSelectedIcon: showIcons,
      style: showIcons
          ? null
          : const ButtonStyle(
              padding: WidgetStatePropertyAll(
                EdgeInsets.symmetric(horizontal: 8),
              ),
              tapTargetSize: MaterialTapTargetSize.padded,
            ),
      onSelectionChanged: enabled
          ? (selection) {
              if (selection.isNotEmpty) onChanged(selection.single);
            }
          : null,
    );
  }
}

class _ZipPickerRow extends StatelessWidget {
  const _ZipPickerRow({
    required this.file,
    required this.enabled,
    required this.onPick,
  });

  final XFile? file;
  final bool enabled;
  final VoidCallback onPick;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return OutlinedButton.icon(
      onPressed: enabled ? onPick : null,
      icon: const Icon(Icons.folder_zip_outlined),
      label: Align(
        alignment: Alignment.centerLeft,
        child: Text(
          file?.name ?? context.l10n.skillImportZipButton,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: TextStyle(
            color: file == null ? colorScheme.onSurfaceVariant : null,
          ),
        ),
      ),
    );
  }
}

class MCPFormConfigPane extends StatefulWidget {
  const MCPFormConfigPane({
    super.key,
    required this.enabled,
    required this.onMergeForm,
  });

  final bool enabled;
  final Future<void> Function(String jsonConfig) onMergeForm;

  @override
  State<MCPFormConfigPane> createState() => _MCPFormConfigPaneState();
}

class _MCPFormConfigPaneState extends State<MCPFormConfigPane> {
  final _formKey = GlobalKey<FormState>();
  final _serverIdController = TextEditingController();
  final _commandController = TextEditingController();
  final _argsController = TextEditingController();
  final _urlController = TextEditingController();
  final _bearerTokenController = TextEditingController();
  final _headersController = TextEditingController();
  final _envController = TextEditingController();

  bool _remote = false;
  String _type = 'streamable-http';

  @override
  void dispose() {
    _serverIdController.dispose();
    _commandController.dispose();
    _argsController.dispose();
    _urlController.dispose();
    _bearerTokenController.dispose();
    _headersController.dispose();
    _envController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Form(
          key: _formKey,
          child: _FormConfigPane(
            remote: _remote,
            type: _type,
            enabled: widget.enabled,
            serverIdController: _serverIdController,
            commandController: _commandController,
            argsController: _argsController,
            urlController: _urlController,
            bearerTokenController: _bearerTokenController,
            headersController: _headersController,
            envController: _envController,
            onRemoteChanged: (value) {
              setState(() {
                _remote = value;
              });
            },
            onTypeChanged: (value) {
              setState(() {
                _type = value;
              });
            },
          ),
        ),
      ],
    );
  }

  Future<void> merge() async {
    if (!_formKey.currentState!.validate()) {
      return;
    }
    final serverId = _serverIdController.text.trim();
    final bearerToken = _bearerTokenController.text.trim();
    final config = <String, Object?>{
      'mcpServers': <String, Object?>{
        serverId: _remote
            ? <String, Object?>{
                'url': _urlController.text.trim(),
                'type': _type,
                if (bearerToken.isNotEmpty) 'bearerToken': bearerToken,
                'headers': _parseMapLines(_headersController.text),
                'disabled': false,
                'autoApprove': <String>[],
              }
            : <String, Object?>{
                'command': _commandController.text.trim(),
                'args': _lineList(_argsController.text),
                'env': _parseMapLines(_envController.text),
                'disabled': false,
                'autoApprove': <String>[],
              },
      },
    };
    await widget.onMergeForm(_jsonEncode(config));
  }

  List<String> _lineList(String value) {
    return value
        .split('\n')
        .map((line) => line.trim())
        .where((line) => line.isNotEmpty)
        .toList(growable: false);
  }

  Map<String, String> _parseMapLines(String value) {
    final map = <String, String>{};
    for (final line in value.split('\n')) {
      final trimmed = line.trim();
      if (trimmed.isEmpty) {
        continue;
      }
      final separator = trimmed.indexOf(':');
      if (separator <= 0) {
        continue;
      }
      final key = trimmed.substring(0, separator).trim();
      final itemValue = trimmed.substring(separator + 1).trim();
      if (key.isNotEmpty) {
        map[key] = itemValue;
      }
    }
    return map;
  }

  String _jsonEncode(Object? value) {
    return const JsonEncoder.withIndent('  ').convert(value);
  }
}

class _JsonMergePane extends StatelessWidget {
  const _JsonMergePane({
    super.key,
    required this.controller,
    required this.enabled,
  });

  final TextEditingController controller;
  final bool enabled;

  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        TextField(
          controller: controller,
          enabled: enabled,
          minLines: 8,
          maxLines: 14,
          decoration: InputDecoration(
            labelText: context.l10n.uiMCPImportDialogLabelText2,
            hintText: '{\n  "mcpServers": {\n    ...\n  }\n}',
            alignLabelWithHint: true,
          ),
        ),
      ],
    );
  }
}

class _FormConfigPane extends StatelessWidget {
  const _FormConfigPane({
    required this.remote,
    required this.type,
    required this.enabled,
    required this.serverIdController,
    required this.commandController,
    required this.argsController,
    required this.urlController,
    required this.bearerTokenController,
    required this.headersController,
    required this.envController,
    required this.onRemoteChanged,
    required this.onTypeChanged,
  });

  final bool remote;
  final String type;
  final bool enabled;
  final TextEditingController serverIdController;
  final TextEditingController commandController;
  final TextEditingController argsController;
  final TextEditingController urlController;
  final TextEditingController bearerTokenController;
  final TextEditingController headersController;
  final TextEditingController envController;
  final ValueChanged<bool> onRemoteChanged;
  final ValueChanged<String> onTypeChanged;

  @override
  Widget build(BuildContext context) {
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        SegmentedButton<bool>(
          segments: <ButtonSegment<bool>>[
            ButtonSegment<bool>(
              value: false,
              icon: Icon(Icons.terminal_outlined),
              label: Text(context.l10n.local),
            ),
            ButtonSegment<bool>(
              value: true,
              icon: Icon(Icons.public_outlined),
              label: Text(context.l10n.uiMCPConfigDialogsLabel),
            ),
          ],
          selected: <bool>{remote},
          onSelectionChanged: enabled
              ? (value) => onRemoteChanged(value.single)
              : null,
        ),
        const SizedBox(height: 12),
        TextFormField(
          controller: serverIdController,
          enabled: enabled,
          decoration: InputDecoration(
            labelText: context.l10n.uiMCPImportDialogLabelText3,
            prefixIcon: Icon(Icons.tag),
          ),
          validator: _required,
        ),
        const SizedBox(height: 12),
        if (remote) ...<Widget>[
          TextFormField(
            controller: urlController,
            enabled: enabled,
            decoration: const InputDecoration(
              labelText: 'URL',
              prefixIcon: Icon(Icons.link),
            ),
            validator: _required,
          ),
          const SizedBox(height: 12),
          OperitFormStyles.dropdownButtonFormField<String>(
            context,
            initialValue: type,
            style: OperitFormStyles.dropdownTextStyle(context),
            decoration: InputDecoration(
              labelText: context.l10n.uiMCPConfigDialogsLabelText2,
            ),
            items: const <DropdownMenuItem<String>>[
              DropdownMenuItem<String>(
                value: 'streamable-http',
                child: Text('streamable-http'),
              ),
              DropdownMenuItem<String>(value: 'sse', child: Text('sse')),
            ],
            onChanged: enabled
                ? (value) {
                    if (value != null) {
                      onTypeChanged(value);
                    }
                  }
                : null,
          ),
          const SizedBox(height: 12),
          TextFormField(
            controller: bearerTokenController,
            enabled: enabled,
            obscureText: true,
            decoration: const InputDecoration(labelText: 'Bearer Token'),
          ),
          const SizedBox(height: 12),
          TextFormField(
            controller: headersController,
            enabled: enabled,
            minLines: 2,
            maxLines: 4,
            decoration: InputDecoration(
              labelText: 'Headers',
              helperText: context.l10n.uiMCPConfigDialogsHelperText,
              alignLabelWithHint: true,
            ),
          ),
        ] else ...<Widget>[
          TextFormField(
            controller: commandController,
            enabled: enabled,
            decoration: InputDecoration(
              labelText: context.l10n.uiMentionSuggestionPanelZh,
              prefixIcon: Icon(Icons.terminal_outlined),
            ),
            validator: _required,
          ),
          const SizedBox(height: 12),
          TextFormField(
            controller: argsController,
            enabled: enabled,
            minLines: 2,
            maxLines: 4,
            decoration: InputDecoration(
              labelText: context.l10n.toolParametersLabel,
              helperText: context.l10n.uiMCPConfigDialogsHelperText2,
              alignLabelWithHint: true,
            ),
          ),
          const SizedBox(height: 12),
          TextFormField(
            controller: envController,
            enabled: enabled,
            minLines: 2,
            maxLines: 4,
            decoration: InputDecoration(
              labelText: context.l10n.environmentVariables,
              helperText: context.l10n.uiMCPConfigDialogsHelperText,
              alignLabelWithHint: true,
            ),
          ),
        ],
      ],
    );
  }

  String? _required(String? value) {
    return value == null || value.trim().isEmpty
        ? AppLocalizationContext.current.required
        : null;
  }
}
