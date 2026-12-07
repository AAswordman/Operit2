// ignore_for_file: file_names

part of 'TtsSettingsPanel.dart';

class _SttConfigDialog extends StatefulWidget {
  const _SttConfigDialog({
    required this.config,
    required this.providerCatalogEntries,
    required this.configuredProviderTypeIds,
    required this.loadModels,
  });

  final core_proxy.SttConfig? config;
  final List<core_proxy.SttProviderCatalogEntry> providerCatalogEntries;
  final Set<String> configuredProviderTypeIds;
  final Future<List<core_proxy.AvailableSttModel>> Function(
    String providerTypeId,
  )
  loadModels;

  /// Opens the STT provider editor and returns one validated configuration.
  static Future<core_proxy.SttConfig?> show({
    required BuildContext context,
    required core_proxy.SttConfig? config,
    required List<core_proxy.SttProviderCatalogEntry> providerCatalogEntries,
    required Set<String> configuredProviderTypeIds,
    required Future<List<core_proxy.AvailableSttModel>> Function(
      String providerTypeId,
    )
    loadModels,
  }) {
    return showDialog<core_proxy.SttConfig>(
      context: context,
      builder: (context) => _SttConfigDialog(
        config: config,
        providerCatalogEntries: providerCatalogEntries,
        configuredProviderTypeIds: configuredProviderTypeIds,
        loadModels: loadModels,
      ),
    );
  }

  /// Creates mutable STT provider dialog state.
  @override
  State<_SttConfigDialog> createState() => _SttConfigDialogState();
}

class _SttConfigDialogState extends State<_SttConfigDialog> {
  final _formKey = GlobalKey<FormState>();
  late String _providerType;
  late bool _selectingProvider;
  late final TextEditingController _requestBodyController;
  late final TextEditingController _nameController;
  late final TextEditingController _endpointController;
  late final TextEditingController _apiKeyController;
  late final TextEditingController _modelController;
  late final TextEditingController _fileFieldController;
  late final TextEditingController _modelFieldController;
  late final TextEditingController _languageFieldController;
  late final TextEditingController _responsePathController;
  late final TextEditingController _headersController;
  List<core_proxy.AvailableSttModel> _availableModels = const [];
  bool _loadingModels = true;
  int _modelLoadGeneration = 0;
  String? _modelLoadError;

  /// Initializes controllers from one config or the first catalog entry.
  @override
  void initState() {
    super.initState();
    final config = widget.config;
    _selectingProvider = config == null;
    final catalog = config == null
        ? widget.providerCatalogEntries.first
        : _requiredSttProviderCatalog(
            widget.providerCatalogEntries,
            config.providerType,
          );
    _providerType = catalog.providerTypeId;
    _nameController = TextEditingController(
      text: config?.name ?? catalog.displayName,
    );
    _endpointController = TextEditingController(
      text: config?.endpoint ?? catalog.defaultEndpoint,
    );
    _apiKeyController = TextEditingController(text: config?.apiKey ?? '');
    _modelController = TextEditingController(
      text: config?.model ?? catalog.defaultModel,
    );
    _fileFieldController = TextEditingController(
      text: config?.fileFieldName ?? catalog.defaultFileFieldName,
    );
    _modelFieldController = TextEditingController(
      text: config?.modelFieldName ?? catalog.defaultModelFieldName,
    );
    _languageFieldController = TextEditingController(
      text: config?.languageFieldName ?? catalog.defaultLanguageFieldName,
    );
    _responsePathController = TextEditingController(
      text: config?.responseTextJsonPath ?? catalog.defaultResponseTextJsonPath,
    );
    _headersController = TextEditingController(
      text: _encodeJsonList(config?.headers ?? catalog.defaultHeaders),
    );
    _requestBodyController = TextEditingController(
      text: config == null ? catalog.defaultRequestBody : config.requestBody,
    );
    if (!_selectingProvider) _loadAvailableModels();
  }

  /// Releases every STT provider text controller.
  @override
  void dispose() {
    _nameController.dispose();
    _endpointController.dispose();
    _apiKeyController.dispose();
    _modelController.dispose();
    _fileFieldController.dispose();
    _modelFieldController.dispose();
    _languageFieldController.dispose();
    _responsePathController.dispose();
    _headersController.dispose();
    _requestBodyController.dispose();
    super.dispose();
  }

  /// Loads catalog or installed models for the selected STT provider.
  Future<void> _loadAvailableModels() async {
    final generation = ++_modelLoadGeneration;
    setState(() {
      _loadingModels = true;
      _modelLoadError = null;
    });
    try {
      final models = await widget.loadModels(_providerType);
      if (!mounted || generation != _modelLoadGeneration) {
        return;
      }
      setState(() {
        _availableModels = models;
        _loadingModels = false;
      });
    } catch (error) {
      if (!mounted || generation != _modelLoadGeneration) {
        return;
      }
      setState(() {
        _availableModels = const [];
        _loadingModels = false;
        _modelLoadError = '$error';
      });
    }
  }

  /// Applies one provider catalog entry and refreshes its model list.
  void _selectProviderType(core_proxy.SttProviderCatalogEntry catalog) {
    if (catalog.providerTypeId == _providerType) {
      setState(() => _selectingProvider = false);
      if (_modelLoadGeneration == 0) _loadAvailableModels();
      return;
    }
    setState(() {
      _selectingProvider = false;
      _providerType = catalog.providerTypeId;
      _nameController.text = catalog.displayName;
      _endpointController.text = catalog.defaultEndpoint;
      _apiKeyController.clear();
      _modelController.text = catalog.defaultModel;
      _fileFieldController.text = catalog.defaultFileFieldName;
      _modelFieldController.text = catalog.defaultModelFieldName;
      _languageFieldController.text = catalog.defaultLanguageFieldName;
      _responsePathController.text = catalog.defaultResponseTextJsonPath;
      _headersController.text = _encodeJsonList(catalog.defaultHeaders);
      _requestBodyController.text = catalog.defaultRequestBody ?? '';
    });
    _loadAvailableModels();
  }

  /// Builds the STT provider configuration form.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final catalog = _requiredSttProviderCatalog(
      widget.providerCatalogEntries,
      _providerType,
    );
    final title = Text(
      widget.config == null
          ? l10n.speechNewSttProvider
          : l10n.speechEditSttProvider,
    );
    if (_selectingProvider) {
      final size = MediaQuery.sizeOf(context);
      return AlertDialog(
        insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
        title: title,
        contentPadding: const EdgeInsets.fromLTRB(16, 16, 16, 0),
        content: SizedBox(
          width: 560,
          height: (size.height * 0.58).clamp(160.0, 500.0),
          child: ProviderPicker(
            entries: [
              for (final entry in widget.providerCatalogEntries)
                ProviderPickerEntry(
                  id: entry.providerTypeId,
                  name: _sttProviderName(l10n, entry),
                  category: switch (entry.providerTypeId) {
                    'LOCAL_MODEL' => 'local',
                    'OPENAI_COMPATIBLE' ||
                    'HTTP_STT' ||
                    'MULTIMODAL_STT' => 'custom',
                    _ => 'vendor',
                  },
                  logoAsset:
                      providerLogoAssets[_sttLogoId(entry.providerTypeId)],
                  onTap: () => _selectProviderType(entry),
                ),
            ],
            configuredProviderTypeIds: widget.configuredProviderTypeIds,
            selectedProviderTypeId: _modelLoadGeneration == 0
                ? null
                : _providerType,
          ),
        ),
        actions: [
          TextButton(
            onPressed: () {
              if (_modelLoadGeneration == 0) {
                Navigator.of(context).pop();
              } else {
                setState(() => _selectingProvider = false);
              }
            },
            child: Text(l10n.cancel),
          ),
        ],
      );
    }
    final localModel = _isLocalSttProviderType(_providerType);
    final jsonAudio = catalog.defaultRequestBody != null;
    return AlertDialog(
      title: title,
      content: SizedBox(
        width: 560,
        child: SingleChildScrollView(
          child: Form(
            key: _formKey,
            child: Column(
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                ListTile(
                  contentPadding: EdgeInsets.zero,
                  leading: ProviderLogo(
                    providerTypeId: _sttLogoId(_providerType),
                    fallbackName: _sttProviderName(l10n, catalog),
                    size: 34,
                  ),
                  title: Text(_sttProviderName(l10n, catalog)),
                  trailing: const Icon(Icons.swap_horiz_rounded),
                  onTap: () => setState(() => _selectingProvider = true),
                ),
                const SizedBox(height: 10),
                _field(
                  _nameController,
                  l10n.speechProviderName,
                  requiredField: true,
                ),
                if (!localModel) ...<Widget>[
                  _field(_endpointController, 'Endpoint', requiredField: true),
                  Padding(
                    padding: const EdgeInsets.only(bottom: 10),
                    child: ApiKeyTextField(
                      controller: _apiKeyController,
                      labelText: 'API Key',
                    ),
                  ),
                ],
                _buildModelField(localModel, jsonAudio),
                if (jsonAudio)
                  ExpansionTile(
                    key: ValueKey(_providerType),
                    initiallyExpanded: _providerType == 'MULTIMODAL_STT',
                    tilePadding: EdgeInsets.zero,
                    title: Text(l10n.speechJsonRequest),
                    children: [
                      _field(
                        _requestBodyController,
                        l10n.speechBodyTemplate,
                        requiredField: true,
                        minLines: 4,
                        helperText:
                            r'{audioBase64} · {audioDataUrl} · {audioMimeType} · {audioFormat} · {model} · {language}',
                      ),
                      _field(
                        _responsePathController,
                        l10n.speechTranscriptJsonPath,
                        requiredField: true,
                      ),
                      _field(_headersController, 'Headers JSON', minLines: 3),
                    ],
                  )
                else if (!localModel)
                  ExpansionTile(
                    tilePadding: EdgeInsets.zero,
                    childrenPadding: EdgeInsets.zero,
                    title: Text(
                      l10n.speechMultipart,
                      style: Theme.of(context).textTheme.titleSmall,
                    ),
                    children: <Widget>[
                      _field(
                        _fileFieldController,
                        l10n.speechAudioField,
                        requiredField: true,
                      ),
                      _field(
                        _modelFieldController,
                        l10n.speechModelField,
                        helperText: l10n.speechModelFieldHelp,
                        onChanged: (_) => setState(() {}),
                      ),
                      _field(
                        _languageFieldController,
                        l10n.speechLanguageField,
                      ),
                      _field(
                        _responsePathController,
                        l10n.speechTranscriptJsonPath,
                        requiredField: true,
                      ),
                      _field(_headersController, 'Headers JSON', minLines: 3),
                    ],
                  ),
              ],
            ),
          ),
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
        FilledButton(
          onPressed: _loadingModels || _modelLoadError != null ? null : _submit,
          child: Text(l10n.save),
        ),
      ],
    );
  }

  /// Builds an editable remote model field or an installed local model selector.
  Widget _buildModelField(bool localModel, bool jsonAudio) {
    final l10n = AppLocalizations.of(context)!;
    if (!localModel &&
        !jsonAudio &&
        _modelFieldController.text.trim().isEmpty) {
      return Padding(
        padding: const EdgeInsets.only(bottom: 10),
        child: Text(l10n.speechModelNotNeeded),
      );
    }
    if (_loadingModels) {
      return const Padding(
        padding: EdgeInsets.only(bottom: 10),
        child: SizedBox(
          height: 48,
          child: Center(child: M3LoadingIndicator(size: 24)),
        ),
      );
    }
    final loadError = _modelLoadError;
    if (loadError != null) {
      return Padding(
        padding: const EdgeInsets.only(bottom: 10),
        child: Row(
          children: <Widget>[
            Expanded(
              child: Text(
                l10n.speechModelsFailed(loadError),
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ),
            IconButton(
              onPressed: _loadAvailableModels,
              icon: const Icon(Icons.refresh),
              tooltip: l10n.speechReloadModels,
            ),
          ],
        ),
      );
    }
    if (!localModel) {
      return _field(
        _modelController,
        l10n.model,
        requiredField: true,
        helperText: l10n.speechModelIdHelp,
        suffixIcon: _availableModels.isEmpty
            ? null
            : PopupMenuButton<String>(
                tooltip: l10n.speechPresetModel,
                icon: const Icon(Icons.arrow_drop_down),
                onSelected: (model) => _modelController.text = model,
                itemBuilder: (context) => _availableModels
                    .map(
                      (model) => PopupMenuItem<String>(
                        value: model.model,
                        child: Text(model.displayName),
                      ),
                    )
                    .toList(growable: false),
              ),
      );
    }
    if (_availableModels.isEmpty) {
      return Padding(
        padding: const EdgeInsets.only(bottom: 10),
        child: InputDecorator(
          decoration: InputDecoration(labelText: l10n.model),
          child: Text(l10n.speechNoLocalSttModels),
        ),
      );
    }
    String? selectedModel;
    for (final model in _availableModels) {
      if (model.model == _modelController.text.trim()) {
        selectedModel = model.model;
      }
    }
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: OperitFormStyles.dropdownButtonFormField<String>(
        context,
        key: ValueKey<String?>(selectedModel),
        initialValue: selectedModel,
        isExpanded: true,
        decoration: InputDecoration(labelText: l10n.model),
        items: _availableModels
            .map(
              (model) => DropdownMenuItem<String>(
                value: model.model,
                child: Text(
                  model.displayName,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
              ),
            )
            .toList(growable: false),
        onChanged: (value) {
          if (value != null) {
            _modelController.text = value;
          }
        },
        validator: (value) => value == null ? l10n.speechChooseModel : null,
      ),
    );
  }

  /// Builds one reusable STT text form field.
  Widget _field(
    TextEditingController controller,
    String label, {
    bool requiredField = false,
    int minLines = 1,
    String? helperText,
    Widget? suffixIcon,
    ValueChanged<String>? onChanged,
  }) {
    final l10n = AppLocalizations.of(context)!;
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: TextFormField(
        controller: controller,
        onChanged: onChanged,
        decoration: InputDecoration(
          labelText: label,
          helperText: helperText,
          helperMaxLines: 3,
          suffixIcon: suffixIcon,
        ),
        minLines: minLines,
        maxLines: minLines == 1 ? 1 : 8,
        validator: (value) {
          if (requiredField && (value?.trim().isEmpty ?? true)) {
            return l10n.speechFieldRequired(label);
          }
          return null;
        },
      ),
    );
  }

  /// Validates and returns one STT provider configuration.
  void _submit() {
    final l10n = AppLocalizations.of(context)!;
    if (!(_formKey.currentState?.validate() ?? false)) {
      return;
    }
    final localModel = _isLocalSttProviderType(_providerType);
    final jsonAudio =
        _requiredSttProviderCatalog(
          widget.providerCatalogEntries,
          _providerType,
        ).defaultRequestBody !=
        null;
    if ((localModel ||
            jsonAudio ||
            _modelFieldController.text.trim().isNotEmpty) &&
        _modelController.text.trim().isEmpty) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(l10n.speechChooseSttModel)));
      return;
    }
    late final List<core_proxy.SttHttpHeader> headers;
    try {
      headers = localModel
          ? const <core_proxy.SttHttpHeader>[]
          : _decodeSttHeaders(_headersController.text.trim());
    } catch (error) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text('$error')));
      return;
    }
    final now = DateTime.now().millisecondsSinceEpoch;
    final existing = widget.config;
    Navigator.of(context).pop(
      core_proxy.SttConfig(
        id: existing?.id ?? '',
        name: _nameController.text.trim(),
        providerType: _providerType,
        endpoint: localModel ? '' : _endpointController.text.trim(),
        apiKey: localModel ? '' : _apiKeyController.text.trim(),
        model: _modelController.text.trim(),
        fileFieldName: localModel ? '' : _fileFieldController.text.trim(),
        modelFieldName: localModel ? '' : _modelFieldController.text.trim(),
        languageFieldName: localModel
            ? ''
            : _languageFieldController.text.trim(),
        requestBody: jsonAudio ? _requestBodyController.text.trim() : null,
        responseTextJsonPath: localModel
            ? r'$.text'
            : _responsePathController.text.trim(),
        headers: headers,
        createdAt: existing?.createdAt ?? now,
        updatedAt: now,
      ),
    );
  }
}

/// Returns whether one STT provider type uses installed local models.
bool _isLocalSttProviderType(String providerType) {
  return providerType.trim().toUpperCase() == 'LOCAL_MODEL';
}

/// Uses localized names for the general-purpose providers.
String _sttProviderName(
  AppLocalizations l10n,
  core_proxy.SttProviderCatalogEntry entry,
) {
  return switch (entry.providerTypeId) {
    'MULTIMODAL_STT' => l10n.speechMultimodalStt,
    _ => entry.displayName,
  };
}

/// Maps STT providers to their model provider logos.
String _sttLogoId(String providerType) {
  return switch (providerType) {
    'OPENAI_COMPATIBLE' => 'OPENAI',
    _ => providerType.replaceFirst(RegExp(r'_STT$'), ''),
  };
}

/// Returns one exact STT provider catalog entry.
core_proxy.SttProviderCatalogEntry _requiredSttProviderCatalog(
  List<core_proxy.SttProviderCatalogEntry> entries,
  String providerType,
) {
  final normalized = providerType.trim().toUpperCase();
  for (final entry in entries) {
    if (entry.providerTypeId.trim().toUpperCase() == normalized) {
      return entry;
    }
  }
  throw StateError('STT provider catalog not found: $providerType');
}

/// Decodes STT request headers from a structured JSON list.
List<core_proxy.SttHttpHeader> _decodeSttHeaders(String raw) {
  return _decodeJsonList(
    raw,
    'Headers JSON',
  ).map(core_proxy.SttHttpHeader.fromJson).toList(growable: false);
}
