// ignore_for_file: file_names

part of 'LocalModelSettingsPanel.dart';

/// Provides the shared Satin shell and a scrollable body for model dialogs.
class _LocalModelDialog extends StatelessWidget {
  /// Creates a modal with an optional close control and footer actions.
  const _LocalModelDialog({
    required this.title,
    required this.child,
    this.width = 560,
    this.icon,
    this.showClose = false,
    this.actions = const [],
  });

  final String title;
  final Widget child;
  final double width;
  final IconData? icon;
  final bool showClose;
  final List<Widget> actions;

  /// Keeps the dialog constrained to the viewport and above the keyboard.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final satin = SettingsSatinPalette.of(theme);
    return Dialog(
      backgroundColor: Colors.transparent,
      elevation: 0,
      insetPadding: EdgeInsets.zero,
      child: SatinModalShell(
        width: width,
        maxHeight: 660,
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(16),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: [
              Row(
                children: [
                  if (icon != null) ...[
                    Icon(icon, size: 20, color: satin.primaryLabelColor),
                    const SizedBox(width: 9),
                  ],
                  Expanded(
                    child: Text(title, style: theme.textTheme.titleMedium),
                  ),
                  if (showClose)
                    SatinModalIconButton(
                      icon: Icons.close,
                      tooltip: MaterialLocalizations.of(
                        context,
                      ).closeButtonTooltip,
                      onPressed: () => Navigator.of(context).pop(),
                    ),
                ],
              ),
              const SizedBox(height: 14),
              child,
              if (actions.isNotEmpty) ...[
                const SizedBox(height: 16),
                Wrap(
                  alignment: WrapAlignment.end,
                  spacing: 8,
                  runSpacing: 6,
                  children: actions,
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

/// Dialog for searching Hugging Face / ModelScope repositories or importing by owner/repo.
class _LocalModelHubDialog extends StatefulWidget {
  /// Creates a Hub browser for the preferred repository source.
  const _LocalModelHubDialog({
    required this.clients,
    required this.initialSource,
    required this.onImportSuccess,
  });

  final GeneratedCoreProxyClients clients;
  final core_proxy.LocalModelSourceKind initialSource;
  final VoidCallback onImportSuccess;

  /// Owns the search and import session.
  @override
  State<_LocalModelHubDialog> createState() => _LocalModelHubDialogState();
}

class _LocalModelHubDialogState extends State<_LocalModelHubDialog> {
  late core_proxy.LocalModelSourceKind _selectedSource;
  int _activeTab = 0;
  final TextEditingController _searchController = TextEditingController();
  final TextEditingController _directRepoController = TextEditingController();
  final TextEditingController _directRevController = TextEditingController();
  List<core_proxy.LocalModelHubRepoSummary>? _searchResults;
  bool _isSearching = false;
  int _searchEpoch = 0;
  String? _searchError;
  bool _isImporting = false;
  String? _importingRepo;

  /// Initializes the runtime-backed dialog state.
  @override
  void initState() {
    super.initState();
    _selectedSource = widget.initialSource;
  }

  /// Releases the dialog input controllers.
  @override
  void dispose() {
    _searchController.dispose();
    _directRepoController.dispose();
    _directRevController.dispose();
    super.dispose();
  }

  /// Searches the selected Hub and discards responses for an outdated source.
  Future<void> _doSearch() async {
    final query = _searchController.text.trim();
    if (query.isEmpty || _isSearching || _isImporting) {
      return;
    }
    final epoch = ++_searchEpoch;
    setState(() {
      _isSearching = true;
      _searchError = null;
    });
    try {
      final results = await widget.clients.servicesLocalModelService
          .searchHubModels(query: query, sourceKind: _selectedSource);
      if (!mounted || epoch != _searchEpoch) {
        return;
      }
      setState(() {
        _searchResults = results;
      });
    } catch (error) {
      if (!mounted || epoch != _searchEpoch) {
        return;
      }
      setState(() {
        _searchError = error.toString();
      });
    } finally {
      if (mounted && epoch == _searchEpoch) {
        setState(() {
          _isSearching = false;
        });
      }
    }
  }

  /// Imports one repository through the runtime service.
  Future<void> _doImport(String repository, [String? revision]) async {
    final cleanRepo = repository.trim();
    if (cleanRepo.isEmpty || _isImporting) {
      return;
    }
    setState(() {
      _isImporting = true;
      _importingRepo = cleanRepo;
    });
    try {
      await widget.clients.servicesLocalModelService.importModelFromHub(
        repository: cleanRepo,
        revision: revision?.trim().isNotEmpty == true ? revision!.trim() : null,
        sourceKind: _selectedSource,
      );
      if (!mounted) {
        return;
      }
      widget.onImportSuccess();
      final l10n = context.l10n;
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(l10n.localModelsHubImportSuccess)));
      Navigator.of(context).pop();
    } catch (error) {
      if (!mounted) {
        return;
      }
      final l10n = context.l10n;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.localModelsOperationFailed('$error'))),
      );
    } finally {
      if (mounted) {
        setState(() {
          _isImporting = false;
          _importingRepo = null;
        });
      }
    }
  }

  /// Arranges the dialog controls in a Satin modal.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final satin = SettingsSatinPalette.of(Theme.of(context));
    return _LocalModelDialog(
      width: 620,
      title: l10n.localModelsExploreHub,
      icon: Icons.travel_explore_outlined,
      showClose: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SatinSegmentedControl<int>(
            value: _activeTab,
            items: [
              (value: 0, icon: Icons.search, label: l10n.search),
              (
                value: 1,
                icon: Icons.link,
                label: l10n.localModelsHubRepositoryTab,
              ),
            ],
            onChanged: (tab) {
              if (!_isImporting) setState(() => _activeTab = tab);
            },
          ),
          const SizedBox(height: 14),
          DropdownButtonFormField<core_proxy.LocalModelSourceKind>(
            initialValue: _selectedSource,
            isExpanded: true,
            decoration: satinFieldDecoration(
              context,
              label: l10n.localModelsDownloadSource,
              satin: satin,
            ),
            items: [
              for (final kind in _hubSources)
                DropdownMenuItem(
                  value: kind,
                  child: Text(_sourceKindTitle(l10n, kind)),
                ),
            ],
            onChanged: _isImporting
                ? null
                : (source) {
                    if (source == null) return;
                    setState(() {
                      _selectedSource = source;
                      _searchEpoch++;
                      _isSearching = false;
                      _searchResults = null;
                      _searchError = null;
                    });
                  },
          ),
          const SizedBox(height: 12),
          if (_activeTab == 0) ...[
            Row(
              children: [
                Expanded(
                  child: TextField(
                    controller: _searchController,
                    textInputAction: TextInputAction.search,
                    decoration: satinFieldDecoration(
                      context,
                      label: l10n.localModelsHubSearchHint,
                      satin: satin,
                    ),
                    onSubmitted: (_) => _doSearch(),
                  ),
                ),
                const SizedBox(width: 8),
                SatinModalIconButton(
                  icon: Icons.search,
                  size: 38,
                  tooltip: l10n.search,
                  onPressed: _isSearching || _isImporting ? null : _doSearch,
                ),
              ],
            ),
            const SizedBox(height: 14),
            _buildResultsList(context),
          ] else ...[
            Text(
              l10n.localModelsHubDirectImportPrompt,
              style: Theme.of(context).textTheme.bodySmall,
            ),
            const SizedBox(height: 12),
            TextField(
              controller: _directRepoController,
              enabled: !_isImporting,
              decoration: satinFieldDecoration(
                context,
                label: l10n.localModelsHubRepositoryTab,
                satin: satin,
                hint: 'owner/repo',
              ),
            ),
            const SizedBox(height: 12),
            TextField(
              controller: _directRevController,
              enabled: !_isImporting,
              decoration: satinFieldDecoration(
                context,
                label: l10n.localModelsHubRevision,
                satin: satin,
                hint: 'main / master',
              ),
            ),
            const SizedBox(height: 12),
            Align(
              alignment: AlignmentDirectional.centerEnd,
              child: SatinModalActionButton(
                primary: true,
                icon: Icons.download_for_offline_outlined,
                onPressed: _isImporting
                    ? null
                    : () => _doImport(
                        _directRepoController.text,
                        _directRevController.text,
                      ),
                label: _isImporting
                    ? l10n.localModelsHubImporting
                    : l10n.localModelsHubImport,
              ),
            ),
          ],
        ],
      ),
    );
  }

  /// Shows the outcome of a search with import controls for each repository.
  Widget _buildResultsList(BuildContext context) {
    final l10n = context.l10n;
    final colors = Theme.of(context).colorScheme;
    if (_isSearching) {
      return const Center(child: M3LoadingIndicator());
    }
    if (_searchError != null) {
      return Center(
        child: Text(
          _searchError!,
          style: TextStyle(color: colors.error),
          textAlign: TextAlign.center,
        ),
      );
    }
    final results = _searchResults;
    if (results == null) {
      return Center(
        child: Text(
          l10n.localModelsHubDirectImportPrompt,
          style: Theme.of(
            context,
          ).textTheme.bodyMedium?.copyWith(color: colors.onSurfaceVariant),
          textAlign: TextAlign.center,
        ),
      );
    }
    if (results.isEmpty) {
      return Center(
        child: Text(
          l10n.localModelsHubNoResults,
          style: Theme.of(
            context,
          ).textTheme.bodyMedium?.copyWith(color: colors.onSurfaceVariant),
        ),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final item in results)
          SatinSectionCard(
            title: item.displayName.isNotEmpty
                ? item.displayName
                : item.repository,
            icon: Icons.folder_outlined,
            children: [
              Text(item.repository, style: TextStyle(color: colors.primary)),
              if (item.description.isNotEmpty) ...[
                const SizedBox(height: 4),
                Text(
                  item.description,
                  maxLines: 2,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.bodySmall,
                ),
              ],
              const SizedBox(height: 8),
              Wrap(
                spacing: 8,
                runSpacing: 6,
                crossAxisAlignment: WrapCrossAlignment.center,
                children: [
                  _buildTagChip(
                    context,
                    icon: Icons.download_outlined,
                    label: '${item.downloads}',
                  ),
                  _buildTagChip(
                    context,
                    icon: Icons.favorite_border,
                    label: '${item.likes}',
                  ),
                  SatinModalActionButton(
                    tonal: true,
                    label: _importingRepo == item.repository
                        ? l10n.localModelsHubImporting
                        : l10n.localModelsHubImport,
                    onPressed: _isImporting
                        ? null
                        : () => _doImport(item.repository, item.revision),
                  ),
                ],
              ),
            ],
          ),
      ],
    );
  }
}

class _LocalChatInferenceDialog extends StatefulWidget {
  /// Creates an inference session for one installed chat model.
  const _LocalChatInferenceDialog({
    required this.clients,
    required this.status,
  });
  final GeneratedCoreProxyClients clients;
  final core_proxy.LocalModelCatalogStatus status;

  /// Owns the prompt and runtime settings for this dialog.
  @override
  State<_LocalChatInferenceDialog> createState() =>
      _LocalChatInferenceDialogState();
}

enum _ChatOperation { loading, saving, generating, stopping, unloading }

class _LocalChatInferenceDialogState extends State<_LocalChatInferenceDialog> {
  final _prompt = TextEditingController();
  final _threads = TextEditingController(text: '4');
  final _context = TextEditingController(text: '2048');
  final _batch = TextEditingController(text: '512');
  _ChatOperation? _operation = _ChatOperation.loading;
  Object? _activeRun;
  String? _error;
  String? _output;
  core_proxy.LocalModelRuntimeSettings? _saved;

  /// Initializes the runtime-backed dialog state.
  @override
  void initState() {
    super.initState();
    _load();
  }

  /// Loads the saved profile before enabling the model controls.
  Future<void> _load() async {
    try {
      // Without a local-models provider nothing is saved yet: the fields keep
      // their initial values until the user first uses the model for chat.
      final providerId = await _localProviderId();
      if (providerId == null) return;
      final model = await widget.clients.preferencesModelConfigManager
          .getModelProfile(providerId: providerId, modelId: _binding);
      if (!mounted) return;
      _saved = model.localRuntime;
      _threads.text =
          '${_isMnn ? _saved!.mnnThreadCount : _saved!.llamaThreadCount}';
      _context.text = '${_saved!.llamaContextSize}';
      _batch.text = '${_saved!.llamaBatchSize}';
    } catch (error) {
      if (mounted) _error = '$error';
    } finally {
      if (mounted) setState(() => _operation = null);
    }
  }

  /// Identifies the model release in the provider settings.
  String get _binding =>
      '${widget.status.manifest.id}@${widget.status.manifest.version}';

  /// Returns the provider that lists installed local models, `null` when the
  /// user has not added one.
  Future<String?> _localProviderId() async {
    final providers = await widget.clients.preferencesModelConfigManager
        .getProviderProfiles();
    for (final provider in providers) {
      if (provider.providerTypeId == 'LOCAL_MODEL') {
        return provider.id;
      }
    }
    return null;
  }

  /// Identifies models that use the MNN runtime settings.
  bool get _isMnn =>
      widget.status.manifest.engine == core_proxy.LocalEngineKind.mnn;

  /// Validates the runtime inputs before starting inference or saving settings.
  core_proxy.LocalModelRuntimeSettings _settings() {
    final threads = int.tryParse(_threads.text);
    final contextSize = int.tryParse(_context.text);
    final batch = int.tryParse(_batch.text);
    if (threads == null ||
        threads < 1 ||
        threads > 256 ||
        contextSize == null ||
        contextSize < 128 ||
        contextSize > 1048576 ||
        batch == null ||
        batch < 1 ||
        batch > 65536) {
      throw FormatException(context.l10n.localModelsInvalidSettings);
    }
    return core_proxy.LocalModelRuntimeSettings.fromJson(<String, Object?>{
      ...?_saved?.toJson(),
      'inferenceBindingKey': widget.status.inferenceBindingKey ?? '',
      'mnnForwardType': 0,
      'mnnThreadCount': threads,
      'llamaThreadCount': threads,
      'llamaContextSize': contextSize,
      'llamaBatchSize': batch,
      'llamaUBatchSize': batch,
      'llamaGpuLayers': 0,
      'llamaUseMmap': true,
      'llamaFlashAttention': false,
      'llamaKvUnified': true,
      'llamaOffloadKqv': false,
    });
  }

  /// Keeps late results from a stopped request out of the next run.
  Future<void> _run() async {
    if (_prompt.text.trim().isEmpty) return;
    final run = Object();
    setState(() {
      _activeRun = run;
      _operation = _ChatOperation.generating;
      _error = null;
      _output = null;
    });
    try {
      final result = await widget.clients.servicesLocalModelService
          .runChatInference(
            modelId: widget.status.manifest.id,
            version: widget.status.manifest.version,
            prompt: _prompt.text,
            settings: _settings(),
          );
      if (_activeRun == run && _operation == _ChatOperation.generating) {
        _output = result.text;
      }
    } catch (error) {
      if (_activeRun == run && _operation == _ChatOperation.generating) {
        _error = '$error';
      }
    } finally {
      if (mounted && _activeRun == run) {
        setState(() {
          _activeRun = null;
          _operation = _operation == _ChatOperation.stopping
              ? _ChatOperation.unloading
              : null;
        });
      }
    }
  }

  /// Saves the model profile and selects it for chat.
  Future<void> _useForChat() async {
    setState(() {
      _operation = _ChatOperation.saving;
      _error = null;
    });
    try {
      final settings = _settings();
      final manager = widget.clients.preferencesModelConfigManager;
      final providerName = context.l10n.settingsModelProviderTypeLocalModel;
      // Using a local model for chat is the user asking for the provider that
      // lists them, so one is added when there is none yet.
      final providerId =
          await _localProviderId() ??
          await manager.createProvider(
            name: providerName,
            providerTypeId: 'LOCAL_MODEL',
            endpoint: '',
          );
      final profile = await manager.getModelProfile(
        providerId: providerId,
        modelId: _binding,
      );
      await manager.updateModelProfile(
        providerId: providerId,
        model: core_proxy.ModelProfile.fromJson(<String, Object?>{
          ...profile.toJson(),
          'localRuntime': settings.toJson(),
          'contextOverride': <String, Object?>{
            'maxContextTokens': settings.llamaContextSize,
          },
        }),
      );
      await widget.clients.preferencesFunctionalConfigManager
          .setModelForFunction(
            functionType: core_proxy.FunctionType.chat,
            providerId: providerId,
            modelId: _binding,
          );
      if (!mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(context.l10n.localModelsChatActivated)),
      );
    } catch (error) {
      if (mounted) setState(() => _error = '$error');
    } finally {
      if (mounted) setState(() => _operation = null);
    }
  }

  /// Allows release during generation and waits for the engine to free its cache.
  Future<void> _unload() async {
    setState(() {
      _operation = _activeRun == null
          ? _ChatOperation.unloading
          : _ChatOperation.stopping;
      _error = null;
    });
    try {
      await widget.clients.servicesLocalModelService.unloadChatModel();
      _activeRun = null;
    } catch (error) {
      _error = '$error';
    } finally {
      if (mounted) {
        setState(() {
          _operation = _activeRun == null ? null : _ChatOperation.generating;
        });
      }
    }
  }

  /// Releases the dialog input controllers.
  @override
  void dispose() {
    _prompt.dispose();
    _threads.dispose();
    _context.dispose();
    _batch.dispose();
    super.dispose();
  }

  /// Arranges the dialog controls in a Satin modal.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final progress = switch (_operation) {
      _ChatOperation.loading => l10n.loading,
      _ChatOperation.saving => l10n.localModelsSavingChat,
      _ChatOperation.generating => l10n.localModelsGenerating,
      _ChatOperation.stopping => l10n.localModelsStopping,
      _ChatOperation.unloading => l10n.localModelsUnloading,
      null => null,
    };
    final satin = SettingsSatinPalette.of(Theme.of(context));
    return _LocalModelDialog(
      width: 620,
      title: widget.status.manifest.displayName,
      icon: Icons.chat_bubble_outline,
      showClose: true,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(l10n.localModelsCpuBackend),
          const SizedBox(height: 16),
          TextField(
            controller: _threads,
            enabled: progress == null,
            keyboardType: TextInputType.number,
            decoration: satinFieldDecoration(
              context,
              label: l10n.localModelsThreads,
              satin: satin,
            ),
          ),
          if (!_isMnn) ...<Widget>[
            const SizedBox(height: 12),
            TextField(
              controller: _context,
              enabled: progress == null,
              keyboardType: TextInputType.number,
              decoration: satinFieldDecoration(
                context,
                label: l10n.localModelsContextSize,
                satin: satin,
              ),
            ),
            const SizedBox(height: 12),
            TextField(
              controller: _batch,
              enabled: progress == null,
              keyboardType: TextInputType.number,
              decoration: satinFieldDecoration(
                context,
                label: l10n.localModelsBatchSize,
                satin: satin,
              ),
            ),
          ],
          const SizedBox(height: 16),
          TextField(
            controller: _prompt,
            enabled: progress == null,
            minLines: 3,
            maxLines: 6,
            decoration: satinFieldDecoration(
              context,
              label: l10n.localModelsPrompt,
              satin: satin,
            ),
          ),
          if (progress != null) ...<Widget>[
            const SizedBox(height: 16),
            const LinearProgressIndicator(),
            const SizedBox(height: 8),
            Text(progress),
          ],
          if (_error != null) ...<Widget>[
            const SizedBox(height: 16),
            SelectableText(
              _error!,
              style: TextStyle(color: Theme.of(context).colorScheme.error),
            ),
          ],
          if (_output != null) ...<Widget>[
            const SizedBox(height: 16),
            SelectableText(_output!),
          ],
        ],
      ),
      actions: <Widget>[
        SatinModalActionButton(
          onPressed: progress == null || _operation == _ChatOperation.generating
              ? _unload
              : null,
          label: l10n.localModelsUnload,
        ),
        SatinModalActionButton(
          onPressed: progress == null ? _useForChat : null,
          label: l10n.localModelsUseForChat,
        ),
        SatinModalActionButton(
          onPressed: progress == null ? _run : null,
          icon: Icons.play_arrow,
          label: l10n.localModelsGenerate,
          primary: true,
        ),
      ],
    );
  }
}
