// ignore_for_file: file_names

part of 'DataSettingsPanel.dart';

const XTypeGroup _jsonFileTypeGroup = XTypeGroup(
  label: 'JSON',
  extensions: <String>['json'],
  mimeTypes: <String>['application/json'],
  uniformTypeIdentifiers: <String>['public.json'],
);

/// Keeps selective transfers in the data panel and uses its existing transfer state.
extension _AdvancedDataTransferSection on _DataSettingsPanelState {
  /// Shows the file format and the effect of each action when the section is open.
  Widget _advancedTransfers(AppLocalizations l) {
    final theme = Theme.of(context);
    return SatinCollapsibleSectionCard(
      initiallyExpanded: false,
      icon: Icons.import_export_rounded,
      title: l.settingsDataAdvancedBackupOptions,
      summaryChip: l.settingsDataJsonScope,
      children: [
        Text(
          l.settingsDataAdvancedBackupOptionsDescription,
          style: theme.textTheme.bodySmall?.copyWith(
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
        const SizedBox(height: 10),
        _action(
          icon: Icons.forum_outlined,
          title: l.settingsDataExportChatJson,
          description: l.settingsDataJsonChatExportHint,
          onTap: _exportChatJson,
        ),
        const SizedBox(height: 8),
        _action(
          icon: Icons.smart_toy_outlined,
          title: l.settingsDataExportModelJson,
          description: l.settingsDataJsonModelExportHint,
          onTap: _exportModelJson,
        ),
        const SizedBox(height: 8),
        _action(
          icon: Icons.file_download_outlined,
          title: l.settingsDataJsonImport,
          description: l.settingsDataJsonFileHint,
          onTap: _importJson,
        ),
      ],
    );
  }

  /// Fetches only conversation summaries until the export selection is confirmed.
  Future<void> _exportChatJson() {
    final l = context.l10n;
    final manager = widget.clients.servicesSnapshotImportManager;
    return _exportJson<ChatHistoryListItem>(
      title: l.settingsDataExportChatJson,
      emptyMessage: l.settingsDataJsonNoChats,
      fileName: 'operit-chat.json',
      load: () =>
          widget.clients.chatRuntimeHolderMain.chatHistoryListItemsFlow().first,
      pick: _pickJsonChats,
      export: (chats) => chats.length == 1
          ? manager.exportChatJson(chatId: chats.single.id)
          : manager.exportChatsJson(
              chatIds: [for (final chat in chats) chat.id],
            ),
    );
  }

  /// Keeps account data out of the picker and the export request.
  Future<void> _exportModelJson() {
    final l = context.l10n;
    final manager = widget.clients.servicesSnapshotImportManager;
    return _exportJson<JsonModelOption>(
      title: l.settingsDataExportModelJson,
      emptyMessage: l.settingsDataJsonNoModels,
      fileName: 'operit-model.json',
      load: manager.listJsonModels,
      pick: _pickJsonModels,
      export: (models) => models.length == 1
          ? manager.exportModelJson(
              providerId: models.single.selection.providerId,
              modelId: models.single.selection.modelId,
            )
          : manager.exportModelsJson(
              models: [for (final model in models) model.selection],
            ),
    );
  }

  /// Generates one host-backed file for a single item or a batch and releases it after saving.
  Future<void> _exportJson<T>({
    required String title,
    required String emptyMessage,
    required String fileName,
    required Future<List<T>> Function() load,
    required Future<List<T>?> Function(BuildContext, List<T>) pick,
    required Future<StagedArchiveFile> Function(List<T>) export,
  }) {
    final l = context.l10n;
    return _runTransfer(title, l.settingsDataJsonTransferError, () async {
      final items = await load();
      if (!mounted) return;
      if (items.isEmpty) {
        _showMessage(emptyMessage);
        return;
      }
      final selected = await _reviewTransfer(() => pick(context, items));
      if (selected == null) return;
      StagedArchiveFile? exported;
      try {
        await _saveJson(fileName, () async {
          final file = await export(selected);
          exported = file;
          return file;
        });
      } finally {
        final file = exported;
        if (file != null) {
          await widget.clients.servicesArchiveTransferManager
              .discardArchiveUpload(archiveId: file.archive.archiveId);
        }
      }
    });
  }

  /// Saves a host-backed JSON file using the platform file selector.
  Future<void> _saveJson(
    String name,
    Future<StagedArchiveFile> Function() generate,
  ) async {
    final l10n = context.l10n;
    final path = await FileSaveService.saveGeneratedFile(
      name: name,
      acceptedTypeGroups: const [_jsonFileTypeGroup],
      generate: () async {
        final file = await generate();
        return XFile(
          file.fileReference,
          name: name,
          mimeType: 'application/json',
          length: file.archive.byteLength,
        );
      },
    );
    if (path != null && mounted) _showMessage(l10n.savedTo(path));
  }

  /// Stages the selected JSON in bounded chunks and releases both resources.
  Future<void> _withJsonUpload(
    Future<void> Function(StagedArchive archive) action,
  ) async {
    final picker = FileSelectorPlatform.instance;
    final file = await picker.openFileWithProgress(
      acceptedTypeGroups: const [_jsonFileTypeGroup],
      onProgress: (_, _) {},
    );
    if (file == null) return;
    SnapshotImportSession? session;
    try {
      try {
        if (!mounted) return;
        final input = await SelectedFileInput.fromXFile(file);
        session = await SnapshotImportUploader(widget.clients).stage(input);
      } finally {
        await picker.releaseFile(file);
      }
      if (mounted) await action(session.archive);
    } finally {
      await session?.discard();
    }
  }

  /// Requires confirmation of the validated type and totals before writing any items.
  Future<void> _importJson() {
    final l = context.l10n;
    final manager = widget.clients.servicesSnapshotImportManager;
    return _runTransfer(
      l.settingsDataJsonImport,
      l.settingsDataJsonTransferError,
      () => _withJsonUpload((archive) async {
        final preview = await manager.inspectJson(archive: archive);
        if (!mounted) return;
        final summary = switch (preview.kind) {
          'chat' => l.settingsDataJsonChatPreview(
            preview.name,
            preview.messageCount,
          ),
          'model' => l.settingsDataJsonModelPreview(preview.name),
          'chats' => l.settingsDataJsonChatsPreview(
            preview.itemCount,
            preview.messageCount,
          ),
          'models' => l.settingsDataJsonModelsPreview(preview.itemCount),
          _ => throw StateError('Unexpected Operit JSON kind: ${preview.kind}'),
        };
        final confirmed = await _reviewTransfer(
          () => showOperitDialog<bool>(
            context: context,
            builder: (dialogContext) => AlertDialog(
              scrollable: true,
              title: Text(l.settingsDataJsonPreviewTitle),
              content: Text('$summary\n\n${l.settingsDataJsonImportHint}'),
              actions: [
                TextButton(
                  onPressed: () => Navigator.of(dialogContext).pop(),
                  child: Text(l.cancel),
                ),
                FilledButton(
                  onPressed: () => Navigator.of(dialogContext).pop(true),
                  child: Text(l.settingsDataImportAction),
                ),
              ],
            ),
          ),
        );
        if (confirmed != true) return;
        final ids = await manager.importJson(archive: archive);
        if (mounted) _showMessage(l.settingsDataJsonImportCount(ids.length));
      }),
    );
  }
}
