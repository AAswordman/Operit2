// ignore_for_file: file_names

part of 'TtsSettingsPanel.dart';

/// Unified workspace for managing a TTS provider's voices, preview, and settings.
class _TtsProviderWorkspace extends StatefulWidget {
  const _TtsProviderWorkspace({
    required this.clients,
    required this.initialGroup,
    required this.initialCurrentConfigId,
    required this.providerCatalogEntries,
    required this.onChanged,
    required this.onCurrentChanged,
  });

  final GeneratedCoreProxyClients clients;
  final _TtsProviderGroup initialGroup;
  final String initialCurrentConfigId;
  final List<core_proxy.TtsProviderCatalogEntry> providerCatalogEntries;
  final VoidCallback onChanged;
  final ValueChanged<String> onCurrentChanged;

  static Future<void> open({
    required BuildContext context,
    required GeneratedCoreProxyClients clients,
    required _TtsProviderGroup initialGroup,
    required String initialCurrentConfigId,
    required List<core_proxy.TtsProviderCatalogEntry> providerCatalogEntries,
    required VoidCallback onChanged,
    required ValueChanged<String> onCurrentChanged,
  }) {
    return showDialog<void>(
      context: context,
      builder: (context) => _TtsProviderWorkspace(
        clients: clients,
        initialGroup: initialGroup,
        initialCurrentConfigId: initialCurrentConfigId,
        providerCatalogEntries: providerCatalogEntries,
        onChanged: onChanged,
        onCurrentChanged: onCurrentChanged,
      ),
    );
  }

  @override
  State<_TtsProviderWorkspace> createState() => _TtsProviderWorkspaceState();
}

class _TtsProviderWorkspaceState extends State<_TtsProviderWorkspace> {
  final _providerFormKey = GlobalKey<FormState>();
  final _customVoiceFormKey = GlobalKey<FormState>();

  late List<core_proxy.CoreOperitModelTtsConfigTtsConfig> _configs;
  late String _currentConfigId;
  String? _testingConfigId;
  String? _expandedVoiceId;

  bool _editingProvider = false;
  bool _confirmingDeleteProvider = false;
  bool _addingVoice = false;
  bool _loadingAvailableVoices = false;
  bool _addingCustomVoice = false;
  bool _busy = false;
  String? _statusMessage;
  bool _statusError = false;

  List<core_proxy.AvailableTtsVoice> _availableVoices = const [];
  final _customModelController = TextEditingController();
  final _customVoiceController = TextEditingController();

  late String _providerType;
  late final TextEditingController _nameController;
  late final TextEditingController _endpointController;
  late final TextEditingController _apiKeyController;
  late final TextEditingController _httpMethodController;
  late final TextEditingController _contentTypeController;
  late final TextEditingController _requestBodyController;
  late final TextEditingController _headersController;
  late final TextEditingController _responsePipelineController;

  @override
  void initState() {
    super.initState();
    _configs = List<core_proxy.CoreOperitModelTtsConfigTtsConfig>.from(
      widget.initialGroup.configs,
    );
    _currentConfigId = widget.initialCurrentConfigId;
    final first = _configs.first;
    _providerType = first.providerType;
    _nameController = TextEditingController(text: first.name);
    _endpointController = TextEditingController(text: first.endpoint);
    _apiKeyController = TextEditingController(text: first.apiKey);
    _httpMethodController = TextEditingController(text: first.httpMethod);
    _contentTypeController = TextEditingController(text: first.contentType);
    _requestBodyController = TextEditingController(text: first.requestBody);
    _headersController = TextEditingController(
      text: _encodeJsonList(first.headers),
    );
    _responsePipelineController = TextEditingController(
      text: _encodeJsonList(first.responsePipeline),
    );
  }

  @override
  void dispose() {
    _customModelController.dispose();
    _customVoiceController.dispose();
    _nameController.dispose();
    _endpointController.dispose();
    _apiKeyController.dispose();
    _httpMethodController.dispose();
    _contentTypeController.dispose();
    _requestBodyController.dispose();
    _headersController.dispose();
    _responsePipelineController.dispose();
    super.dispose();
  }

  String get _providerTitle => _configs.first.name;

  String get _providerGroupKey => _ttsProviderGroupKey(_configs.first);

  String? get _deleteProviderBlockedReason {
    final l10n = context.l10n;
    for (final config in _configs) {
      if (config.id.trim() == _currentConfigId.trim()) {
        return l10n.settingsTtsCurrentConfigCannotDelete;
      }
    }
    return null;
  }

  void _setStatus(String? message, {bool isError = false}) {
    if (!mounted) return;
    setState(() {
      _statusMessage = message;
      _statusError = isError;
    });
  }

  Future<void> _reloadGroupConfigs() async {
    final manager = widget.clients.preferencesTtsConfigManager;
    final allConfigs = await manager.getAllTtsConfigs();
    final currentId = await manager.getCurrentTtsConfigId();
    final updated =
        allConfigs
            .where(
              (config) => _ttsProviderGroupKey(config) == _providerGroupKey,
            )
            .toList()
          ..sort(_compareTtsConfig);
    if (!mounted) return;
    if (updated.isEmpty) {
      widget.onChanged();
      Navigator.of(context).pop();
      return;
    }
    setState(() {
      _configs = updated;
      _currentConfigId = currentId;
    });
    widget.onChanged();
  }

  Future<void> _setCurrent(String id) async {
    try {
      final currentId = await widget.clients.preferencesTtsConfigManager
          .setCurrentTtsConfigId(id: id);
      if (!mounted) return;
      setState(() {
        _currentConfigId = currentId;
        _statusMessage = null;
      });
      widget.onCurrentChanged(currentId);
    } catch (error) {
      _setStatus('$error', isError: true);
    }
  }

  Future<void> _previewVoice(
    core_proxy.CoreOperitModelTtsConfigTtsConfig config,
  ) async {
    final l10n = context.l10n;
    final configId = config.id.trim();
    if (configId.isEmpty) {
      _setStatus(l10n.speechTtsMissingId, isError: true);
      return;
    }
    setState(() {
      _testingConfigId = configId;
      _statusMessage = null;
    });
    try {
      await TtsPlaybackController.instance.speakWithConfig(
        bridge: widget.clients.bridge,
        ttsConfigId: configId,
        text: l10n.speechTestText,
        title: l10n.speechPreviewTitle(_ttsConfigModelVoiceText(config)),
        interrupt: true,
      );
      _setStatus(l10n.speechTtsPreviewPlaying);
    } catch (error) {
      if (error is! TtsPlaybackCancelledException) {
        _setStatus(l10n.speechPreviewFailed('$error'), isError: true);
      }
    } finally {
      if (mounted && _testingConfigId == configId) {
        setState(() {
          _testingConfigId = null;
        });
      }
    }
  }

  Future<void> _toggleAddVoice() async {
    if (_addingVoice) {
      setState(() {
        _addingVoice = false;
        _addingCustomVoice = false;
      });
      return;
    }
    setState(() {
      _addingVoice = true;
      _loadingAvailableVoices = true;
      _addingCustomVoice = false;
      _statusMessage = null;
    });
    try {
      final providerConfig = _configs.first;
      final voices = await widget.clients.preferencesTtsConfigManager
          .getAvailableTtsVoices(providerConfigId: providerConfig.id);
      final existingKeys = _configs
          .map((c) => '${c.model.trim()}\u0000${c.voice.trim()}')
          .toSet();
      final selectable = voices
          .where(
            (v) => !existingKeys.contains(
              '${v.model.trim()}\u0000${v.voice.trim()}',
            ),
          )
          .toList(growable: false);
      if (!mounted) return;
      setState(() {
        _availableVoices = selectable;
        _loadingAvailableVoices = false;
        _addingCustomVoice = selectable.isEmpty;
      });
    } catch (error) {
      if (!mounted) return;
      setState(() {
        _loadingAvailableVoices = false;
        _addingCustomVoice = true;
      });
      _setStatus('$error', isError: true);
    }
  }

  Future<void> _addAvailableVoice(core_proxy.AvailableTtsVoice voice) async {
    setState(() {
      _busy = true;
      _statusMessage = null;
    });
    try {
      await widget.clients.preferencesTtsConfigManager.addTtsVoiceFromAvailable(
        providerConfigId: _configs.first.id,
        model: voice.model,
        voice: voice.voice,
      );
      _addingVoice = false;
      await _reloadGroupConfigs();
    } catch (error) {
      _setStatus('$error', isError: true);
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  Future<void> _submitCustomVoice() async {
    if (!(_customVoiceFormKey.currentState?.validate() ?? false)) {
      return;
    }
    setState(() {
      _busy = true;
      _statusMessage = null;
    });
    try {
      await widget.clients.preferencesTtsConfigManager.createCustomTtsVoice(
        providerConfigId: _configs.first.id,
        model: _customModelController.text.trim(),
        voice: _customVoiceController.text.trim(),
      );
      _customModelController.clear();
      _customVoiceController.clear();
      _addingVoice = false;
      _addingCustomVoice = false;
      await _reloadGroupConfigs();
    } catch (error) {
      _setStatus('$error', isError: true);
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  Future<void> _saveVoiceConfig(
    core_proxy.CoreOperitModelTtsConfigTtsConfig updated,
  ) async {
    setState(() {
      _busy = true;
      _statusMessage = null;
    });
    try {
      await widget.clients.preferencesTtsConfigManager.updateTtsConfig(
        config: updated,
      );
      _expandedVoiceId = null;
      await _reloadGroupConfigs();
    } on CoreLinkError catch (error) {
      _setStatus(error.message, isError: true);
    } catch (error) {
      _setStatus('$error', isError: true);
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  Future<void> _deleteVoiceConfig(
    core_proxy.CoreOperitModelTtsConfigTtsConfig config,
  ) async {
    final l10n = context.l10n;
    final blocked = _ttsConfigDeleteBlockedReason(
      config,
      _currentConfigId,
      l10n,
    );
    if (blocked != null) {
      _setStatus(blocked, isError: true);
      return;
    }
    setState(() {
      _busy = true;
      _statusMessage = null;
    });
    try {
      await widget.clients.preferencesTtsConfigManager.deleteTtsConfig(
        id: config.id,
      );
      if (_expandedVoiceId == config.id) {
        _expandedVoiceId = null;
      }
      await _reloadGroupConfigs();
    } catch (error) {
      _setStatus(l10n.speechDeleteTtsConfigFailed('$error'), isError: true);
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  Future<void> _saveProviderSettings() async {
    final l10n = context.l10n;
    if (!(_providerFormKey.currentState?.validate() ?? false)) {
      return;
    }
    late final List<core_proxy.TtsHttpHeader> headers;
    late final List<core_proxy.TtsHttpResponsePipelineStep> responsePipeline;
    try {
      headers = _isHttpProviderType(_providerType)
          ? _decodeHeaders(_headersController.text.trim(), 'Headers JSON')
          : const <core_proxy.TtsHttpHeader>[];
      responsePipeline = _isHttpProviderType(_providerType)
          ? _decodePipeline(
              _responsePipelineController.text.trim(),
              l10n.speechPipelineJson,
            )
          : const <core_proxy.TtsHttpResponsePipelineStep>[];
    } catch (error) {
      _setStatus('$error', isError: true);
      return;
    }
    setState(() {
      _busy = true;
      _statusMessage = null;
    });
    try {
      final manager = widget.clients.preferencesTtsConfigManager;
      final now = DateTime.now().millisecondsSinceEpoch;
      final newName = _nameController.text.trim();
      final newEndpoint = _endpointController.text.trim();
      final newApiKey = _apiKeyController.text.trim();
      final newMethod = _httpMethodController.text.trim();
      final newContentType = _contentTypeController.text.trim();
      final newRequestBody = _requestBodyController.text.trim();
      final updatedConfigs = <core_proxy.CoreOperitModelTtsConfigTtsConfig>[];
      for (final config in _configs) {
        final next = core_proxy.CoreOperitModelTtsConfigTtsConfig(
          id: config.id,
          name: newName,
          providerType: _providerType,
          endpoint: newEndpoint,
          apiKey: newApiKey,
          model: config.model,
          voice: config.voice,
          responseFormat: config.responseFormat,
          speed: config.speed,
          httpMethod: newMethod,
          requestBody: newRequestBody,
          contentType: newContentType,
          headers: headers,
          responsePipeline: responsePipeline,
          createdAt: config.createdAt,
          updatedAt: now,
        );
        await manager.updateTtsConfig(config: next);
        updatedConfigs.add(next);
      }
      if (!mounted) return;
      setState(() {
        _configs = updatedConfigs..sort(_compareTtsConfig);
        _editingProvider = false;
      });
      widget.onChanged();
    } catch (error) {
      _setStatus('$error', isError: true);
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  Future<void> _deleteEntireProvider() async {
    final l10n = context.l10n;
    final blocked = _deleteProviderBlockedReason;
    if (blocked != null) {
      _setStatus(blocked, isError: true);
      return;
    }
    setState(() {
      _busy = true;
      _statusMessage = null;
    });
    try {
      final manager = widget.clients.preferencesTtsConfigManager;
      for (final config in _configs) {
        await manager.deleteTtsConfig(id: config.id);
      }
      if (!mounted) return;
      widget.onChanged();
      Navigator.of(context).pop();
    } catch (error) {
      _setStatus(l10n.settingsTtsDeleteProviderFailed('$error'), isError: true);
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _confirmingDeleteProvider = false;
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final deleteBlockedReason = _deleteProviderBlockedReason;

    return _SpeechWorkspaceShell(
      header: _SpeechHeaderCapsule(
        logoId: _ttsLogoId(_configs.first.providerType),
        providerType: _configs.first.providerType,
        title: _providerTitle,
        subtitle: '${_configs.length} ${l10n.speechVoice}',
      ),
      actions: <Widget>[
        _SpeechCapsuleButton(
          label: _editingProvider ? l10n.speechVoice : l10n.speechEditProvider,
          icon: _editingProvider
              ? Icons.graphic_eq_outlined
              : Icons.tune_outlined,
          onTap: _busy
              ? null
              : () => setState(() {
                  _editingProvider = !_editingProvider;
                  _confirmingDeleteProvider = false;
                  _statusMessage = null;
                }),
        ),
        _SpeechCapsuleButton(
          label: l10n.delete,
          tooltip: deleteBlockedReason ?? l10n.settingsTtsDeleteProvider,
          destructive: true,
          onTap: _busy || deleteBlockedReason != null
              ? null
              : () => setState(() {
                  _confirmingDeleteProvider = !_confirmingDeleteProvider;
                }),
        ),
      ],
      toolbar: _editingProvider ? null : _buildVoicesToolbar(l10n),
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          if (_confirmingDeleteProvider) _buildDeleteConfirmBanner(l10n),
          if (_statusMessage != null) _buildStatusBanner(),
          Expanded(
            child: _editingProvider
                ? _buildProviderSettingsForm(l10n)
                : _buildVoicesBody(l10n),
          ),
        ],
      ),
      footer: _editingProvider
          ? Padding(
              padding: const EdgeInsets.fromLTRB(16, 10, 16, 12),
              child: Row(
                mainAxisAlignment: MainAxisAlignment.end,
                children: <Widget>[
                  TextButton(
                    onPressed: _busy
                        ? null
                        : () => setState(() => _editingProvider = false),
                    child: Text(l10n.cancel),
                  ),
                  const SizedBox(width: 8),
                  FilledButton(
                    onPressed: _busy ? null : _saveProviderSettings,
                    child: Text(l10n.save),
                  ),
                ],
              ),
            )
          : null,
    );
  }

  Widget _buildVoicesToolbar(AppLocalizations l10n) {
    return Padding(
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 8),
      child: Row(
        children: <Widget>[
          _SpeechCapsuleButton(
            label: l10n.speechAddTtsVoice,
            icon: _addingVoice ? Icons.close_rounded : Icons.add_rounded,
            primary: !_addingVoice,
            onTap: _busy ? null : _toggleAddVoice,
          ),
          const Spacer(),
          Text(
            '${_configs.length} ${l10n.speechVoice}',
            style: Theme.of(context).textTheme.bodySmall?.copyWith(
              color: Theme.of(context).colorScheme.onSurfaceVariant,
            ),
          ),
        ],
      ),
    );
  }

  Widget _buildDeleteConfirmBanner(AppLocalizations l10n) {
    final colorScheme = Theme.of(context).colorScheme;
    return Container(
      margin: const EdgeInsets.fromLTRB(16, 12, 16, 0),
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
      decoration: BoxDecoration(
        color: colorScheme.errorContainer.withValues(alpha: 0.25),
        borderRadius: BorderRadius.circular(10),
        border: Border.all(color: colorScheme.error.withValues(alpha: 0.35)),
      ),
      child: Row(
        children: <Widget>[
          Expanded(
            child: Text(
              l10n.settingsTtsDeleteProviderConfirm(
                _providerTitle,
                _configs.length,
              ),
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
          const SizedBox(width: 8),
          TextButton(
            onPressed: _busy
                ? null
                : () => setState(() => _confirmingDeleteProvider = false),
            child: Text(l10n.cancel),
          ),
          const SizedBox(width: 4),
          FilledButton.tonalIcon(
            onPressed: _busy ? null : _deleteEntireProvider,
            icon: const Icon(Icons.delete_outline, size: 16),
            label: Text(l10n.delete),
          ),
        ],
      ),
    );
  }

  Widget _buildStatusBanner() {
    final colorScheme = Theme.of(context).colorScheme;
    return Container(
      margin: const EdgeInsets.fromLTRB(16, 10, 16, 0),
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      decoration: BoxDecoration(
        color: _statusError
            ? colorScheme.errorContainer.withValues(alpha: 0.25)
            : colorScheme.surfaceContainerHighest.withValues(alpha: 0.45),
        borderRadius: BorderRadius.circular(10),
      ),
      child: Row(
        children: <Widget>[
          Expanded(
            child: Text(
              _statusMessage!,
              style: Theme.of(context).textTheme.bodySmall?.copyWith(
                color: _statusError
                    ? colorScheme.error
                    : colorScheme.onSurfaceVariant,
              ),
            ),
          ),
          IconButton(
            visualDensity: VisualDensity.compact,
            iconSize: 16,
            tooltip: context.l10n.dismissNotice,
            onPressed: () => _setStatus(null),
            icon: const Icon(Icons.close_rounded),
          ),
        ],
      ),
    );
  }

  Widget _buildVoicesBody(AppLocalizations l10n) {
    return ListView(
      padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
      children: <Widget>[
        if (_addingVoice) ...<Widget>[
          _buildInlineAddVoicePanel(l10n),
          const SizedBox(height: 12),
        ],
        for (var index = 0; index < _configs.length; index++) ...<Widget>[
          if (index > 0) const SizedBox(height: 8),
          _TtsWorkspaceVoiceCard(
            key: ValueKey(_configs[index].id),
            config: _configs[index],
            current: _configs[index].id == _currentConfigId,
            testing: _testingConfigId == _configs[index].id,
            expanded: _expandedVoiceId == _configs[index].id,
            busy: _busy,
            deleteBlockedReason: _ttsConfigDeleteBlockedReason(
              _configs[index],
              _currentConfigId,
              l10n,
            ),
            onToggleExpand: () => setState(() {
              _expandedVoiceId = _expandedVoiceId == _configs[index].id
                  ? null
                  : _configs[index].id;
            }),
            onSetCurrent: () => _setCurrent(_configs[index].id),
            onTest: () => _previewVoice(_configs[index]),
            onSave: _saveVoiceConfig,
            onDelete: () => _deleteVoiceConfig(_configs[index]),
          ),
        ],
      ],
    );
  }

  Widget _buildInlineAddVoicePanel(AppLocalizations l10n) {
    final colorScheme = Theme.of(context).colorScheme;
    final providerConfig = _configs.first;
    final requireModel = _ttsConfigUsesPlaceholder(providerConfig, 'model');
    final requireVoice = _ttsConfigUsesPlaceholder(providerConfig, 'voice');

    return Container(
      padding: const EdgeInsets.all(12),
      decoration: BoxDecoration(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.25),
        borderRadius: BorderRadius.circular(12),
        border: Border.all(
          color: colorScheme.outlineVariant.withValues(alpha: 0.28),
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          Row(
            children: <Widget>[
              Expanded(
                child: Text(
                  _addingCustomVoice
                      ? l10n.speechCustomTtsVoice
                      : l10n.speechAddTtsVoice,
                  style: Theme.of(context).textTheme.titleSmall?.copyWith(
                    fontWeight: OperitFontWeight.bold,
                  ),
                ),
              ),
              if (_availableVoices.isNotEmpty)
                TextButton(
                  onPressed: _busy
                      ? null
                      : () => setState(() {
                          _addingCustomVoice = !_addingCustomVoice;
                        }),
                  child: Text(
                    _addingCustomVoice
                        ? l10n.speechAddTtsVoice
                        : l10n.speechCustomVoice,
                  ),
                ),
            ],
          ),
          const SizedBox(height: 8),
          if (_loadingAvailableVoices)
            const Padding(
              padding: EdgeInsets.symmetric(vertical: 16),
              child: Center(child: M3LoadingIndicator(size: 24)),
            )
          else if (!_addingCustomVoice && _availableVoices.isNotEmpty)
            ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 220),
              child: ListView.separated(
                shrinkWrap: true,
                itemCount: _availableVoices.length,
                separatorBuilder: (_, __) => const SizedBox(height: 6),
                itemBuilder: (context, index) {
                  final voice = _availableVoices[index];
                  return Material(
                    color: colorScheme.surfaceContainerLow.withValues(
                      alpha: 0.5,
                    ),
                    borderRadius: BorderRadius.circular(10),
                    child: InkWell(
                      borderRadius: BorderRadius.circular(10),
                      onTap: _busy ? null : () => _addAvailableVoice(voice),
                      child: Padding(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 10,
                          vertical: 8,
                        ),
                        child: Row(
                          children: <Widget>[
                            Expanded(
                              child: Column(
                                crossAxisAlignment: CrossAxisAlignment.start,
                                children: <Widget>[
                                  Text(
                                    _availableTtsVoiceTitle(voice),
                                    style: Theme.of(context)
                                        .textTheme
                                        .bodyMedium
                                        ?.copyWith(
                                          fontWeight: OperitFontWeight.medium,
                                        ),
                                  ),
                                  const SizedBox(height: 2),
                                  Text(
                                    _availableTtsVoiceSubtitle(voice),
                                    maxLines: 1,
                                    overflow: TextOverflow.ellipsis,
                                    style: Theme.of(context).textTheme.bodySmall
                                        ?.copyWith(
                                          color: colorScheme.onSurfaceVariant,
                                        ),
                                  ),
                                ],
                              ),
                            ),
                            Icon(
                              Icons.add_circle_outline,
                              size: 20,
                              color: colorScheme.primary,
                            ),
                          ],
                        ),
                      ),
                    ),
                  );
                },
              ),
            )
          else
            Form(
              key: _customVoiceFormKey,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  TextFormField(
                    controller: _customModelController,
                    decoration: InputDecoration(
                      labelText: l10n.speechModelLocale,
                    ),
                    validator: (value) {
                      final model = value?.trim() ?? '';
                      final voice = _customVoiceController.text.trim();
                      if (requireModel && model.isEmpty) {
                        return l10n.speechModelRequired;
                      }
                      if (model.isEmpty && voice.isEmpty) {
                        return l10n.speechModelVoiceRequired;
                      }
                      return null;
                    },
                  ),
                  const SizedBox(height: 10),
                  TextFormField(
                    controller: _customVoiceController,
                    decoration: InputDecoration(labelText: l10n.speechVoice),
                    validator: (value) {
                      final model = _customModelController.text.trim();
                      final voice = value?.trim() ?? '';
                      if (requireVoice && voice.isEmpty) {
                        return l10n.speechVoiceRequired;
                      }
                      if (model.isEmpty && voice.isEmpty) {
                        return l10n.speechModelVoiceRequired;
                      }
                      return null;
                    },
                  ),
                  const SizedBox(height: 10),
                  Row(
                    mainAxisAlignment: MainAxisAlignment.end,
                    children: <Widget>[
                      TextButton(
                        onPressed: _busy ? null : _toggleAddVoice,
                        child: Text(l10n.cancel),
                      ),
                      const SizedBox(width: 8),
                      FilledButton(
                        onPressed: _busy ? null : _submitCustomVoice,
                        child: Text(l10n.save),
                      ),
                    ],
                  ),
                ],
              ),
            ),
        ],
      ),
    );
  }

  Widget _buildProviderSettingsForm(AppLocalizations l10n) {
    final isHttpTts = _isHttpProviderType(_providerType);
    final isSystemTts = _isSystemProviderType(_providerType);
    final isLocalModelTts = _isLocalModelProviderType(_providerType);

    return SingleChildScrollView(
      padding: const EdgeInsets.fromLTRB(16, 14, 16, 20),
      child: Form(
        key: _providerFormKey,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            OperitFormStyles.dropdownButtonFormField<String>(
              context,
              initialValue: _providerType,
              decoration: InputDecoration(labelText: l10n.speechProviderType),
              items: _providerCatalogItems(widget.providerCatalogEntries),
              onChanged: (value) {
                if (value == null) return;
                final catalog = _requiredTtsProviderCatalog(
                  widget.providerCatalogEntries,
                  value,
                );
                setState(() {
                  _providerType = catalog.providerTypeId;
                  _nameController.text = catalog.displayName;
                  _endpointController.text = catalog.defaultEndpoint;
                  _httpMethodController.text = catalog.defaultHttpMethod;
                  _contentTypeController.text = catalog.defaultContentType;
                  _requestBodyController.text = catalog.defaultRequestBody;
                  _headersController.text = _encodeJsonList(
                    catalog.defaultHeaders,
                  );
                  _responsePipelineController.text = _encodeJsonList(
                    catalog.defaultResponsePipeline,
                  );
                });
              },
            ),
            const SizedBox(height: 10),
            _formField(
              _nameController,
              l10n.speechProviderName,
              requiredField: true,
            ),
            if (!isSystemTts && !isLocalModelTts) ...<Widget>[
              _formField(_endpointController, 'Endpoint', requiredField: true),
              Padding(
                padding: const EdgeInsets.only(bottom: 10),
                child: ApiKeyTextField(
                  controller: _apiKeyController,
                  labelText: 'API Key',
                ),
              ),
            ],
            if (isHttpTts)
              ExpansionTile(
                tilePadding: EdgeInsets.zero,
                childrenPadding: const EdgeInsets.only(top: 6),
                title: Text(
                  l10n.speechJsonRequest,
                  style: Theme.of(context).textTheme.titleSmall,
                ),
                children: <Widget>[
                  _formField(
                    _httpMethodController,
                    l10n.speechHttpMethod,
                    requiredField: true,
                  ),
                  _formField(_contentTypeController, 'Content-Type'),
                  _formField(
                    _requestBodyController,
                    l10n.speechBodyTemplate,
                    requiredField:
                        _httpMethodController.text.trim().toUpperCase() ==
                        'POST',
                    minLines: 4,
                  ),
                  _formField(_headersController, 'Headers JSON', minLines: 3),
                  _formField(
                    _responsePipelineController,
                    l10n.speechPipelineJson,
                    minLines: 4,
                  ),
                ],
              ),
          ],
        ),
      ),
    );
  }

  Widget _formField(
    TextEditingController controller,
    String label, {
    bool requiredField = false,
    int minLines = 1,
  }) {
    final l10n = context.l10n;
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: TextFormField(
        controller: controller,
        decoration: InputDecoration(labelText: label),
        minLines: minLines,
        maxLines: minLines == 1 ? 1 : 8,
        validator: (value) {
          final text = value?.trim() ?? '';
          if (requiredField && text.isEmpty) {
            return l10n.speechFieldRequired(label);
          }
          return null;
        },
      ),
    );
  }
}

class _TtsWorkspaceVoiceCard extends StatefulWidget {
  const _TtsWorkspaceVoiceCard({
    super.key,
    required this.config,
    required this.current,
    required this.testing,
    required this.expanded,
    required this.busy,
    required this.deleteBlockedReason,
    required this.onToggleExpand,
    required this.onSetCurrent,
    required this.onTest,
    required this.onSave,
    required this.onDelete,
  });

  final core_proxy.CoreOperitModelTtsConfigTtsConfig config;
  final bool current;
  final bool testing;
  final bool expanded;
  final bool busy;
  final String? deleteBlockedReason;
  final VoidCallback onToggleExpand;
  final VoidCallback onSetCurrent;
  final Future<void> Function() onTest;
  final Future<void> Function(core_proxy.CoreOperitModelTtsConfigTtsConfig)
  onSave;
  final Future<void> Function() onDelete;

  @override
  State<_TtsWorkspaceVoiceCard> createState() => _TtsWorkspaceVoiceCardState();
}

class _TtsWorkspaceVoiceCardState extends State<_TtsWorkspaceVoiceCard> {
  final _formKey = GlobalKey<FormState>();
  late final TextEditingController _modelController;
  late final TextEditingController _voiceController;
  late final TextEditingController _formatController;
  late double _speed;

  @override
  void initState() {
    super.initState();
    _modelController = TextEditingController(text: widget.config.model);
    _voiceController = TextEditingController(text: widget.config.voice);
    _formatController = TextEditingController(
      text: widget.config.responseFormat,
    );
    _speed = widget.config.speed.clamp(0.5, 2.0).toDouble();
  }

  @override
  void didUpdateWidget(covariant _TtsWorkspaceVoiceCard oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.config != widget.config) {
      _modelController.text = widget.config.model;
      _voiceController.text = widget.config.voice;
      _formatController.text = widget.config.responseFormat;
      _speed = widget.config.speed.clamp(0.5, 2.0).toDouble();
    }
  }

  @override
  void dispose() {
    _modelController.dispose();
    _voiceController.dispose();
    _formatController.dispose();
    super.dispose();
  }

  void _submit() {
    if (!(_formKey.currentState?.validate() ?? false)) {
      return;
    }
    final current = widget.config;
    widget.onSave(
      core_proxy.CoreOperitModelTtsConfigTtsConfig(
        id: current.id,
        name: current.name,
        providerType: current.providerType,
        endpoint: current.endpoint,
        apiKey: current.apiKey,
        model: _modelController.text.trim(),
        voice: _voiceController.text.trim(),
        responseFormat: _formatController.text.trim(),
        speed: double.parse(_speed.toStringAsFixed(2)),
        httpMethod: current.httpMethod,
        requestBody: current.requestBody,
        contentType: current.contentType,
        headers: current.headers,
        responsePipeline: current.responsePipeline,
        createdAt: current.createdAt,
        updatedAt: DateTime.now().millisecondsSinceEpoch,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final colorScheme = Theme.of(context).colorScheme;
    final config = widget.config;
    final isSystem = _isSystemProviderType(config.providerType);
    final isLocal = _isLocalModelProviderType(config.providerType);
    final requireModel = _ttsConfigUsesPlaceholder(config, 'model');
    final requireVoice = _ttsConfigUsesPlaceholder(config, 'voice');
    final radius = BorderRadius.circular(12);

    return Material(
      color: widget.current
          ? colorScheme.surfaceContainerHighest.withValues(alpha: 0.44)
          : colorScheme.surfaceContainerHighest.withValues(alpha: 0.24),
      shape: RoundedRectangleBorder(
        borderRadius: radius,
        side: BorderSide(
          color: colorScheme.outlineVariant.withValues(alpha: 0.22),
        ),
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          InkWell(
            onTap: widget.onToggleExpand,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
              child: Row(
                children: <Widget>[
                  Container(
                    width: 3,
                    height: 24,
                    decoration: BoxDecoration(
                      color: widget.current
                          ? colorScheme.primary
                          : Colors.transparent,
                      borderRadius: BorderRadius.circular(2),
                    ),
                  ),
                  const SizedBox(width: 8),
                  Icon(
                    Icons.graphic_eq_outlined,
                    size: 18,
                    color: widget.current
                        ? colorScheme.primary
                        : colorScheme.onSurfaceVariant,
                  ),
                  const SizedBox(width: 10),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        Text(
                          _ttsConfigModelVoiceText(config),
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: Theme.of(context).textTheme.bodyMedium
                              ?.copyWith(fontWeight: OperitFontWeight.medium),
                        ),
                        const SizedBox(height: 4),
                        _TtsVoiceMeta(config: config),
                      ],
                    ),
                  ),
                  const SizedBox(width: 8),
                  if (widget.testing)
                    const SizedBox.square(
                      dimension: 32,
                      child: Center(child: M3LoadingIndicator(size: 20)),
                    )
                  else
                    SettingsEntityIconButton(
                      tooltip: l10n.speechPreview,
                      icon: Icons.volume_up_outlined,
                      onPressed: () {
                        widget.onTest();
                      },
                    ),
                  const SizedBox(width: 4),
                  if (widget.current)
                    SettingsActivePill(label: l10n.speechGlobalActive)
                  else
                    SettingsSetActiveButton(
                      label: l10n.speechSetGlobal,
                      onPressed: widget.onSetCurrent,
                    ),
                  const SizedBox(width: 4),
                  Icon(
                    widget.expanded ? Icons.expand_less : Icons.expand_more,
                    size: 18,
                    color: colorScheme.onSurfaceVariant,
                  ),
                ],
              ),
            ),
          ),
          if (widget.expanded) ...<Widget>[
            Divider(
              height: 1,
              color: colorScheme.outlineVariant.withValues(alpha: 0.18),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
              child: Form(
                key: _formKey,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    TextFormField(
                      controller: _modelController,
                      decoration: InputDecoration(
                        labelText: switch (config.providerType) {
                          _TtsProviderTypes.system => l10n.speechLanguageTag,
                          _ => l10n.speechModelLocale,
                        },
                      ),
                      validator: (value) {
                        if (requireModel && (value?.trim().isEmpty ?? true)) {
                          return l10n.speechFieldRequired(
                            l10n.speechModelLocale,
                          );
                        }
                        return null;
                      },
                    ),
                    const SizedBox(height: 10),
                    TextFormField(
                      controller: _voiceController,
                      decoration: InputDecoration(
                        labelText: switch (config.providerType) {
                          _TtsProviderTypes.system =>
                            l10n.speechSystemVoiceName,
                          _ => l10n.speechVoice,
                        },
                      ),
                      validator: (value) {
                        if (requireVoice && (value?.trim().isEmpty ?? true)) {
                          return l10n.speechFieldRequired(l10n.speechVoice);
                        }
                        return null;
                      },
                    ),
                    if (!isSystem && !isLocal) ...<Widget>[
                      const SizedBox(height: 10),
                      TextFormField(
                        controller: _formatController,
                        decoration: InputDecoration(
                          labelText: l10n.speechAudioFormat,
                        ),
                        validator: (value) {
                          if (value?.trim().isEmpty ?? true) {
                            return l10n.speechFieldRequired(
                              l10n.speechAudioFormat,
                            );
                          }
                          return null;
                        },
                      ),
                    ],
                    const SizedBox(height: 8),
                    SettingsSliderRow(
                      label: l10n.speechSpeed,
                      value: _speed,
                      min: 0.5,
                      max: 2.0,
                      divisions: 30,
                      valueText: _formatTtsSpeed(_speed),
                      compact: true,
                      onChanged: (value) => setState(() => _speed = value),
                    ),
                    const SizedBox(height: 8),
                    Row(
                      children: <Widget>[
                        if (widget.deleteBlockedReason == null)
                          TextButton.icon(
                            onPressed: widget.busy ? null : widget.onDelete,
                            icon: const Icon(Icons.delete_outline, size: 18),
                            label: Text(l10n.delete),
                          )
                        else
                          Expanded(
                            child: Text(
                              widget.deleteBlockedReason!,
                              style: Theme.of(context).textTheme.bodySmall
                                  ?.copyWith(
                                    color: colorScheme.onSurfaceVariant,
                                  ),
                            ),
                          ),
                        if (widget.deleteBlockedReason == null) const Spacer(),
                        FilledButton(
                          onPressed: widget.busy ? null : _submit,
                          child: Text(l10n.save),
                        ),
                      ],
                    ),
                  ],
                ),
              ),
            ),
          ],
        ],
      ),
    );
  }
}

/// Unified workspace dialog for creating a new TTS provider configuration.
class _TtsCreateWorkspace extends StatefulWidget {
  const _TtsCreateWorkspace({required this.providerCatalogEntries});

  final List<core_proxy.TtsProviderCatalogEntry> providerCatalogEntries;

  static Future<core_proxy.CoreOperitModelTtsConfigTtsConfig?> open({
    required BuildContext context,
    required List<core_proxy.TtsProviderCatalogEntry> providerCatalogEntries,
  }) {
    return showDialog<core_proxy.CoreOperitModelTtsConfigTtsConfig>(
      context: context,
      builder: (context) =>
          _TtsCreateWorkspace(providerCatalogEntries: providerCatalogEntries),
    );
  }

  @override
  State<_TtsCreateWorkspace> createState() => _TtsCreateWorkspaceState();
}

class _TtsCreateWorkspaceState extends State<_TtsCreateWorkspace> {
  final _formKey = GlobalKey<FormState>();
  bool _selectingProvider = true;
  late String _providerType;
  late final TextEditingController _nameController;
  late final TextEditingController _endpointController;
  late final TextEditingController _apiKeyController;
  late final TextEditingController _modelController;
  late final TextEditingController _voiceController;
  late final TextEditingController _formatController;
  late double _speed;
  late final TextEditingController _httpMethodController;
  late final TextEditingController _contentTypeController;
  late final TextEditingController _requestBodyController;
  late final TextEditingController _headersController;
  late final TextEditingController _responsePipelineController;
  String? _errorMessage;

  @override
  void initState() {
    super.initState();
    final catalog =
        _findTtsProviderCatalogOrNull(
          widget.providerCatalogEntries,
          _TtsProviderTypes.system,
        ) ??
        widget.providerCatalogEntries.first;
    _providerType = catalog.providerTypeId;
    _nameController = TextEditingController(text: catalog.displayName);
    _endpointController = TextEditingController(text: catalog.defaultEndpoint);
    _apiKeyController = TextEditingController();
    _modelController = TextEditingController(text: catalog.defaultModel);
    _voiceController = TextEditingController();
    _formatController = TextEditingController(
      text: catalog.defaultResponseFormat,
    );
    _speed = 1.0;
    _httpMethodController = TextEditingController(
      text: catalog.defaultHttpMethod,
    );
    _contentTypeController = TextEditingController(
      text: catalog.defaultContentType,
    );
    _requestBodyController = TextEditingController(
      text: catalog.defaultRequestBody,
    );
    _headersController = TextEditingController(
      text: _encodeJsonList(catalog.defaultHeaders),
    );
    _responsePipelineController = TextEditingController(
      text: _encodeJsonList(catalog.defaultResponsePipeline),
    );
  }

  @override
  void dispose() {
    _nameController.dispose();
    _endpointController.dispose();
    _apiKeyController.dispose();
    _modelController.dispose();
    _voiceController.dispose();
    _formatController.dispose();
    _httpMethodController.dispose();
    _contentTypeController.dispose();
    _requestBodyController.dispose();
    _headersController.dispose();
    _responsePipelineController.dispose();
    super.dispose();
  }

  void _selectCatalog(core_proxy.TtsProviderCatalogEntry catalog) {
    setState(() {
      _selectingProvider = false;
      _errorMessage = null;
      _providerType = catalog.providerTypeId;
      _nameController.text = catalog.displayName;
      _endpointController.text = catalog.defaultEndpoint;
      _modelController.text = catalog.defaultModel;
      _voiceController.clear();
      _formatController.text = catalog.defaultResponseFormat;
      _httpMethodController.text = catalog.defaultHttpMethod;
      _contentTypeController.text = catalog.defaultContentType;
      _requestBodyController.text = catalog.defaultRequestBody;
      _headersController.text = _encodeJsonList(catalog.defaultHeaders);
      _responsePipelineController.text = _encodeJsonList(
        catalog.defaultResponsePipeline,
      );
    });
  }

  void _submit() {
    final l10n = context.l10n;
    if (!(_formKey.currentState?.validate() ?? false)) {
      return;
    }
    final isHttpTts = _isHttpProviderType(_providerType);
    late final List<core_proxy.TtsHttpHeader> headers;
    late final List<core_proxy.TtsHttpResponsePipelineStep> responsePipeline;
    try {
      headers = isHttpTts
          ? _decodeHeaders(_headersController.text.trim(), 'Headers JSON')
          : const <core_proxy.TtsHttpHeader>[];
      responsePipeline = isHttpTts
          ? _decodePipeline(
              _responsePipelineController.text.trim(),
              l10n.speechPipelineJson,
            )
          : const <core_proxy.TtsHttpResponsePipelineStep>[];
    } catch (error) {
      setState(() => _errorMessage = '$error');
      return;
    }
    final now = DateTime.now().millisecondsSinceEpoch;
    Navigator.of(context).pop(
      core_proxy.CoreOperitModelTtsConfigTtsConfig(
        id: '',
        name: _nameController.text.trim(),
        providerType: _providerType,
        endpoint: _endpointController.text.trim(),
        apiKey: _apiKeyController.text.trim(),
        model: _modelController.text.trim(),
        voice: _voiceController.text.trim(),
        responseFormat: _formatController.text.trim(),
        speed: double.parse(_speed.toStringAsFixed(2)),
        httpMethod: isHttpTts ? _httpMethodController.text.trim() : 'POST',
        requestBody: isHttpTts ? _requestBodyController.text.trim() : '',
        contentType: isHttpTts
            ? _contentTypeController.text.trim()
            : 'application/json',
        headers: headers,
        responsePipeline: responsePipeline,
        createdAt: now,
        updatedAt: now,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    if (_selectingProvider) {
      return _SpeechWorkspaceShell(
        header: Text(
          l10n.speechNewTtsProvider,
          style: Theme.of(
            context,
          ).textTheme.titleMedium?.copyWith(fontWeight: OperitFontWeight.bold),
        ),
        body: Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
          child: ProviderPicker(
            entries: [
              for (final entry in widget.providerCatalogEntries)
                ProviderPickerEntry(
                  id: entry.providerTypeId,
                  name: entry.displayName,
                  category: switch (entry.providerTypeId) {
                    'LOCAL_MODEL' || 'SYSTEM_TTS' => 'local',
                    'OPENAI_COMPATIBLE' || 'HTTP_TTS' => 'custom',
                    _ => 'vendor',
                  },
                  logoAsset:
                      providerLogoAssets[_ttsLogoId(entry.providerTypeId)],
                  onTap: () => _selectCatalog(entry),
                ),
            ],
            configuredProviderTypeIds: const <String>{},
            selectedProviderTypeId: null,
          ),
        ),
      );
    }

    final catalog = _requiredTtsProviderCatalog(
      widget.providerCatalogEntries,
      _providerType,
    );
    final isSystemTts = _isSystemProviderType(_providerType);
    final isHttpTts = _isHttpProviderType(_providerType);
    final isLocalModelTts = _isLocalModelProviderType(_providerType);
    final requireModel =
        isLocalModelTts ||
        (!isSystemTts && _ttsProviderCatalogUsesPlaceholder(catalog, 'model'));
    final requireVoice =
        isLocalModelTts ||
        (!isSystemTts && _ttsProviderCatalogUsesPlaceholder(catalog, 'voice'));

    return _SpeechWorkspaceShell(
      header: _SpeechHeaderCapsule(
        logoId: _ttsLogoId(_providerType),
        providerType: _providerType,
        title: catalog.displayName,
        subtitle: l10n.speechNewTtsProvider,
      ),
      actions: <Widget>[
        _SpeechCapsuleButton(
          label: l10n.speechProviderType,
          icon: Icons.swap_horiz_rounded,
          onTap: () => setState(() => _selectingProvider = true),
        ),
      ],
      body: SingleChildScrollView(
        padding: const EdgeInsets.fromLTRB(16, 14, 16, 20),
        child: Form(
          key: _formKey,
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: <Widget>[
              if (_errorMessage != null) ...<Widget>[
                Padding(
                  padding: const EdgeInsets.only(bottom: 10),
                  child: Text(
                    _errorMessage!,
                    style: TextStyle(
                      color: Theme.of(context).colorScheme.error,
                    ),
                  ),
                ),
              ],
              _field(
                _nameController,
                l10n.speechProviderName,
                requiredField: true,
              ),
              if (isLocalModelTts) ...<Widget>[
                _field(
                  _modelController,
                  l10n.speechModelVersion,
                  requiredField: true,
                ),
                _field(_voiceController, 'Speaker ID', requiredField: true),
              ] else if (!isSystemTts) ...<Widget>[
                _field(_endpointController, 'Endpoint', requiredField: true),
                Padding(
                  padding: const EdgeInsets.only(bottom: 10),
                  child: ApiKeyTextField(
                    controller: _apiKeyController,
                    labelText: 'API Key',
                  ),
                ),
                _field(
                  _modelController,
                  l10n.speechModelLocale,
                  requiredField: requireModel,
                ),
                _field(
                  _voiceController,
                  l10n.speechVoice,
                  requiredField: requireVoice,
                ),
                _field(
                  _formatController,
                  l10n.speechAudioFormat,
                  requiredField: true,
                ),
              ] else ...<Widget>[
                _field(_modelController, l10n.speechLanguageTag),
                _field(_voiceController, l10n.speechSystemVoiceName),
              ],
              SettingsSliderRow(
                label: l10n.speechSpeed,
                value: _speed,
                min: 0.5,
                max: 2.0,
                divisions: 30,
                valueText: _formatTtsSpeed(_speed),
                compact: true,
                onChanged: (value) => setState(() => _speed = value),
              ),
              if (isHttpTts)
                ExpansionTile(
                  tilePadding: EdgeInsets.zero,
                  initiallyExpanded: true,
                  title: Text(
                    l10n.speechJsonRequest,
                    style: Theme.of(context).textTheme.titleSmall,
                  ),
                  children: <Widget>[
                    _field(
                      _httpMethodController,
                      l10n.speechHttpMethod,
                      requiredField: true,
                      onChanged: (_) => setState(() {}),
                    ),
                    _field(_contentTypeController, 'Content-Type'),
                    _field(
                      _requestBodyController,
                      l10n.speechBodyTemplate,
                      requiredField:
                          _httpMethodController.text.trim().toUpperCase() ==
                          'POST',
                      minLines: 4,
                    ),
                    _field(_headersController, 'Headers JSON', minLines: 3),
                    _field(
                      _responsePipelineController,
                      l10n.speechPipelineJson,
                      minLines: 4,
                    ),
                  ],
                ),
            ],
          ),
        ),
      ),
      footer: Padding(
        padding: const EdgeInsets.fromLTRB(16, 10, 16, 12),
        child: Row(
          mainAxisAlignment: MainAxisAlignment.end,
          children: <Widget>[
            TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: Text(l10n.cancel),
            ),
            const SizedBox(width: 8),
            FilledButton(onPressed: _submit, child: Text(l10n.save)),
          ],
        ),
      ),
    );
  }

  Widget _field(
    TextEditingController controller,
    String label, {
    bool requiredField = false,
    int minLines = 1,
    ValueChanged<String>? onChanged,
  }) {
    final l10n = context.l10n;
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: TextFormField(
        controller: controller,
        decoration: InputDecoration(labelText: label),
        minLines: minLines,
        maxLines: minLines == 1 ? 1 : 8,
        onChanged: onChanged,
        validator: (value) {
          final text = value?.trim() ?? '';
          if (requiredField && text.isEmpty) {
            return l10n.speechFieldRequired(label);
          }
          return null;
        },
      ),
    );
  }
}
