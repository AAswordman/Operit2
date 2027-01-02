// ignore_for_file: file_names

part of 'TtsSettingsPanel.dart';

sealed class _SttWorkspaceResult {
  const _SttWorkspaceResult();
}

class _SttWorkspaceSaved extends _SttWorkspaceResult {
  const _SttWorkspaceSaved(this.config);

  final core_proxy.SttConfig config;
}

class _SttWorkspaceDeleted extends _SttWorkspaceResult {
  const _SttWorkspaceDeleted(this.config);

  final core_proxy.SttConfig config;
}

/// Unified workspace for creating, selecting, and configuring an STT provider.
class _SttProviderWorkspace extends StatefulWidget {
  const _SttProviderWorkspace({
    required this.config,
    required this.isCurrent,
    required this.providerCatalogEntries,
    required this.configuredProviderTypeIds,
    required this.loadModels,
    required this.onSetCurrent,
  });

  final core_proxy.SttConfig? config;
  final bool isCurrent;
  final List<core_proxy.SttProviderCatalogEntry> providerCatalogEntries;
  final Set<String> configuredProviderTypeIds;
  final Future<List<core_proxy.AvailableSttModel>> Function(
    String providerTypeId,
  )
  loadModels;
  final Future<void> Function(String id)? onSetCurrent;

  static Future<_SttWorkspaceResult?> open({
    required BuildContext context,
    required core_proxy.SttConfig? config,
    required bool isCurrent,
    required List<core_proxy.SttProviderCatalogEntry> providerCatalogEntries,
    required Set<String> configuredProviderTypeIds,
    required Future<List<core_proxy.AvailableSttModel>> Function(
      String providerTypeId,
    )
    loadModels,
    Future<void> Function(String id)? onSetCurrent,
  }) {
    return showDialog<_SttWorkspaceResult>(
      context: context,
      builder: (context) => _SttProviderWorkspace(
        config: config,
        isCurrent: isCurrent,
        providerCatalogEntries: providerCatalogEntries,
        configuredProviderTypeIds: configuredProviderTypeIds,
        loadModels: loadModels,
        onSetCurrent: onSetCurrent,
      ),
    );
  }

  @override
  State<_SttProviderWorkspace> createState() => _SttProviderWorkspaceState();
}

class _SttProviderWorkspaceState extends State<_SttProviderWorkspace> {
  final _formKey = GlobalKey<FormState>();
  late String _providerType;
  late bool _selectingProvider;
  late bool _isCurrent;
  bool _confirmingDelete = false;
  bool _settingCurrent = false;
  String? _errorMessage;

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

  @override
  void initState() {
    super.initState();
    final config = widget.config;
    _isCurrent = widget.isCurrent;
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
    if (!_selectingProvider) {
      _loadAvailableModels();
    }
  }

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

  void _selectProviderType(core_proxy.SttProviderCatalogEntry catalog) {
    setState(() {
      _selectingProvider = false;
      _errorMessage = null;
      _providerType = catalog.providerTypeId;
      _nameController.text = catalog.displayName;
      _endpointController.text = catalog.defaultEndpoint;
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

  Future<void> _loadAvailableModels() async {
    final generation = ++_modelLoadGeneration;
    setState(() {
      _loadingModels = true;
      _modelLoadError = null;
    });
    try {
      final models = await widget.loadModels(_providerType);
      if (!mounted || generation != _modelLoadGeneration) return;
      setState(() {
        _availableModels = models;
        _loadingModels = false;
        if (_isLocalSttProviderType(_providerType) &&
            models.isNotEmpty &&
            !models.any((m) => m.model == _modelController.text.trim())) {
          _modelController.text = models.first.model;
        }
      });
    } catch (error) {
      if (!mounted || generation != _modelLoadGeneration) return;
      setState(() {
        _availableModels = const [];
        _loadingModels = false;
        _modelLoadError = '$error';
      });
    }
  }

  Future<void> _activateCurrent() async {
    final existing = widget.config;
    final onSetCurrent = widget.onSetCurrent;
    if (existing == null || onSetCurrent == null) return;
    setState(() {
      _settingCurrent = true;
      _errorMessage = null;
    });
    try {
      await onSetCurrent(existing.id);
      if (!mounted) return;
      setState(() {
        _isCurrent = true;
        _confirmingDelete = false;
      });
    } catch (error) {
      if (!mounted) return;
      setState(() => _errorMessage = '$error');
    } finally {
      if (mounted) {
        setState(() => _settingCurrent = false);
      }
    }
  }

  void _submit() {
    final l10n = context.l10n;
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
      setState(() => _errorMessage = l10n.speechChooseSttModel);
      return;
    }
    late final List<core_proxy.SttHttpHeader> headers;
    try {
      headers = localModel
          ? const <core_proxy.SttHttpHeader>[]
          : _decodeSttHeaders(_headersController.text.trim());
    } catch (error) {
      setState(() => _errorMessage = '$error');
      return;
    }
    final now = DateTime.now().millisecondsSinceEpoch;
    final existing = widget.config;
    Navigator.of(context).pop(
      _SttWorkspaceSaved(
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
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final catalog = _requiredSttProviderCatalog(
      widget.providerCatalogEntries,
      _providerType,
    );
    if (_selectingProvider) {
      return _SpeechWorkspaceShell(
        header: Text(
          widget.config == null
              ? l10n.speechNewSttProvider
              : l10n.speechEditSttProvider,
          style: Theme.of(
            context,
          ).textTheme.titleMedium?.copyWith(fontWeight: OperitFontWeight.bold),
        ),
        actions: <Widget>[
          if (_modelLoadGeneration > 0)
            _SpeechCapsuleButton(
              label: l10n.cancel,
              onTap: () => setState(() => _selectingProvider = false),
            ),
        ],
        body: Padding(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 12),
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
      );
    }

    final localModel = _isLocalSttProviderType(_providerType);
    final jsonAudio = catalog.defaultRequestBody != null;
    final existing = widget.config;

    return _SpeechWorkspaceShell(
      header: _SpeechHeaderCapsule(
        logoId: _sttLogoId(_providerType),
        providerType: _providerType,
        title: _nameController.text.trim().isNotEmpty
            ? _nameController.text.trim()
            : _sttProviderName(l10n, catalog),
        subtitle: existing == null
            ? l10n.speechNewSttProvider
            : _sttProviderName(l10n, catalog),
      ),
      actions: <Widget>[
        if (existing != null && _isCurrent)
          SettingsActivePill(label: l10n.speechGlobalActive)
        else if (existing != null)
          _SpeechCapsuleButton(
            label: l10n.speechSetGlobal,
            primary: true,
            loading: _settingCurrent,
            onTap: _settingCurrent ? null : _activateCurrent,
          ),
        if (existing != null && !_isCurrent)
          _SpeechCapsuleButton(
            label: l10n.delete,
            destructive: true,
            onTap: _settingCurrent
                ? null
                : () => setState(() {
                    _confirmingDelete = !_confirmingDelete;
                  }),
          ),
      ],
      body: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: <Widget>[
          if (_confirmingDelete && existing != null)
            _buildDeleteConfirmBanner(l10n, existing),
          if (_errorMessage != null) _buildErrorBanner(),
          Expanded(
            child: SingleChildScrollView(
              padding: const EdgeInsets.fromLTRB(16, 14, 16, 20),
              child: Form(
                key: _formKey,
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.stretch,
                  children: <Widget>[
                    _buildProviderTypeTile(l10n, catalog),
                    const SizedBox(height: 12),
                    _field(
                      _nameController,
                      l10n.speechProviderName,
                      requiredField: true,
                      onChanged: (_) => setState(() {}),
                    ),
                    if (!localModel) ...<Widget>[
                      _field(
                        _endpointController,
                        'Endpoint',
                        requiredField: true,
                      ),
                      Padding(
                        padding: const EdgeInsets.only(bottom: 10),
                        child: ApiKeyTextField(
                          controller: _apiKeyController,
                          labelText: 'API Key',
                        ),
                      ),
                    ],
                    _buildModelSection(localModel, jsonAudio),
                    if (jsonAudio)
                      ExpansionTile(
                        key: ValueKey(_providerType),
                        initiallyExpanded: _providerType == 'MULTIMODAL_STT',
                        tilePadding: EdgeInsets.zero,
                        title: Text(
                          l10n.speechJsonRequest,
                          style: Theme.of(context).textTheme.titleSmall,
                        ),
                        children: <Widget>[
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
                          _field(
                            _headersController,
                            'Headers JSON',
                            minLines: 3,
                          ),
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
                          _field(
                            _headersController,
                            'Headers JSON',
                            minLines: 3,
                          ),
                        ],
                      ),
                  ],
                ),
              ),
            ),
          ),
        ],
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
            FilledButton(
              onPressed: _loadingModels || _modelLoadError != null
                  ? null
                  : _submit,
              child: Text(l10n.save),
            ),
          ],
        ),
      ),
    );
  }

  Widget _buildDeleteConfirmBanner(
    AppLocalizations l10n,
    core_proxy.SttConfig existing,
  ) {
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
              l10n.speechDeleteSttConfirm(existing.name),
              style: Theme.of(context).textTheme.bodySmall,
            ),
          ),
          const SizedBox(width: 8),
          TextButton(
            onPressed: () => setState(() => _confirmingDelete = false),
            child: Text(l10n.cancel),
          ),
          const SizedBox(width: 4),
          FilledButton.tonalIcon(
            onPressed: () =>
                Navigator.of(context).pop(_SttWorkspaceDeleted(existing)),
            icon: const Icon(Icons.delete_outline, size: 16),
            label: Text(l10n.delete),
          ),
        ],
      ),
    );
  }

  Widget _buildErrorBanner() {
    final colorScheme = Theme.of(context).colorScheme;
    return Container(
      margin: const EdgeInsets.fromLTRB(16, 10, 16, 0),
      padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
      decoration: BoxDecoration(
        color: colorScheme.errorContainer.withValues(alpha: 0.25),
        borderRadius: BorderRadius.circular(10),
      ),
      child: Row(
        children: <Widget>[
          Expanded(
            child: Text(
              _errorMessage!,
              style: Theme.of(
                context,
              ).textTheme.bodySmall?.copyWith(color: colorScheme.error),
            ),
          ),
          IconButton(
            visualDensity: VisualDensity.compact,
            iconSize: 16,
            tooltip: context.l10n.dismissNotice,
            onPressed: () => setState(() => _errorMessage = null),
            icon: const Icon(Icons.close_rounded),
          ),
        ],
      ),
    );
  }

  Widget _buildProviderTypeTile(
    AppLocalizations l10n,
    core_proxy.SttProviderCatalogEntry catalog,
  ) {
    final colorScheme = Theme.of(context).colorScheme;
    final radius = BorderRadius.circular(12);
    return Material(
      color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.28),
      shape: RoundedRectangleBorder(
        borderRadius: radius,
        side: BorderSide(
          color: colorScheme.outlineVariant.withValues(alpha: 0.25),
        ),
      ),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        borderRadius: radius,
        onTap: () => setState(() => _selectingProvider = true),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
          child: Row(
            children: <Widget>[
              _SpeechProviderLogo(
                logoId: _sttLogoId(_providerType),
                providerType: _providerType,
                fallbackName: _sttProviderName(l10n, catalog),
                size: 30,
              ),
              const SizedBox(width: 12),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Text(
                      l10n.speechProviderType,
                      style: Theme.of(context).textTheme.labelSmall?.copyWith(
                        color: colorScheme.onSurfaceVariant,
                      ),
                    ),
                    Text(
                      _sttProviderName(l10n, catalog),
                      style: Theme.of(context).textTheme.titleSmall?.copyWith(
                        fontWeight: OperitFontWeight.medium,
                      ),
                    ),
                  ],
                ),
              ),
              Icon(
                Icons.swap_horiz_rounded,
                size: 20,
                color: colorScheme.onSurfaceVariant,
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _buildModelSection(bool localModel, bool jsonAudio) {
    final l10n = context.l10n;
    final colorScheme = Theme.of(context).colorScheme;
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
                style: TextStyle(color: colorScheme.error),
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

    final selectedModelId = _modelController.text.trim();
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        Padding(
          padding: const EdgeInsets.only(bottom: 8),
          child: Text(
            l10n.model,
            style: Theme.of(context).textTheme.labelMedium?.copyWith(
              color: colorScheme.onSurfaceVariant,
              fontWeight: OperitFontWeight.medium,
            ),
          ),
        ),
        for (
          var index = 0;
          index < _availableModels.length;
          index++
        ) ...<Widget>[
          if (index > 0) const SizedBox(height: 6),
          _buildLocalModelCard(_availableModels[index], selectedModelId),
        ],
        const SizedBox(height: 10),
      ],
    );
  }

  Widget _buildLocalModelCard(
    core_proxy.AvailableSttModel model,
    String selectedModelId,
  ) {
    final colorScheme = Theme.of(context).colorScheme;
    final selected = model.model.trim() == selectedModelId;
    final radius = BorderRadius.circular(10);
    final languages = model.languages
        .map((lang) => lang.trim().toUpperCase())
        .where((lang) => lang.isNotEmpty)
        .take(3)
        .join(' / ');

    return Material(
      color: selected
          ? colorScheme.surfaceContainerHighest.withValues(alpha: 0.45)
          : colorScheme.surfaceContainerHighest.withValues(alpha: 0.22),
      shape: RoundedRectangleBorder(
        borderRadius: radius,
        side: BorderSide(
          color: colorScheme.outlineVariant.withValues(alpha: 0.22),
        ),
      ),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        borderRadius: radius,
        onTap: () => setState(() {
          _modelController.text = model.model;
        }),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 9),
          child: Row(
            children: <Widget>[
              Container(
                width: 3,
                height: 22,
                decoration: BoxDecoration(
                  color: selected ? colorScheme.primary : Colors.transparent,
                  borderRadius: BorderRadius.circular(2),
                ),
              ),
              const SizedBox(width: 10),
              Expanded(
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: <Widget>[
                    Row(
                      children: <Widget>[
                        Flexible(
                          child: Text(
                            model.displayName,
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                            style: Theme.of(context).textTheme.bodyMedium
                                ?.copyWith(fontWeight: OperitFontWeight.medium),
                          ),
                        ),
                        if (languages.isNotEmpty) ...<Widget>[
                          const SizedBox(width: 6),
                          SettingsInfoBadge(label: languages),
                        ],
                      ],
                    ),
                    if (model.description.trim().isNotEmpty) ...<Widget>[
                      const SizedBox(height: 2),
                      Text(
                        model.description.trim(),
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style: Theme.of(context).textTheme.bodySmall?.copyWith(
                          color: colorScheme.onSurfaceVariant,
                        ),
                      ),
                    ],
                  ],
                ),
              ),
              const SizedBox(width: 8),
              Icon(
                selected
                    ? Icons.check_circle_rounded
                    : Icons.radio_button_unchecked_rounded,
                size: 18,
                color: selected
                    ? colorScheme.primary
                    : colorScheme.onSurfaceVariant.withValues(alpha: 0.5),
              ),
            ],
          ),
        ),
      ),
    );
  }

  Widget _field(
    TextEditingController controller,
    String label, {
    bool requiredField = false,
    int minLines = 1,
    String? helperText,
    Widget? suffixIcon,
    ValueChanged<String>? onChanged,
  }) {
    final l10n = context.l10n;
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
}
