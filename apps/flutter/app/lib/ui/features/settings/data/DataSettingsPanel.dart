// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:file_selector/file_selector.dart';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../core/backup/ChatBackupService.dart';
import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/bridge/PlatformCoreProxy.dart';
import '../../../../core/logging/ClientLogger.dart';
import '../../../../core/logging/DiagnosticLogExporter.dart';
import '../../../../core/host/FileSaveService.dart';
import '../../../../core/host/SelectedFileInput.dart' show SelectedFileInput;
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart';
import '../../../../core/runtime/RuntimeBootstrapManager.dart';
import '../../../../core/snapshot/SnapshotImportUploader.dart';
import '../../../../l10n/generated/app_localizations.dart';
import '../../../common/StorageDirectorySelectionError.dart';
import '../../../common/Operit1SnapshotImportFlow.dart';
import '../../../common/ChatBackupRestorePanel.dart';
import '../../../common/components/M3LoadingIndicator.dart';
import '../components/SettingsControlStyles.dart';
import '../components/SettingsSatinControls.dart';

const XTypeGroup _rawSnapshotFileTypeGroup = XTypeGroup(
  label: 'Operit snapshot',
  extensions: <String>['opsnapshot', 'zip'],
);

const XTypeGroup _backupJsonFileTypeGroup = XTypeGroup(
  label: 'Operit JSON backup',
  extensions: <String>['json'],
);

const XTypeGroup _diagnosticLogFileTypeGroup = XTypeGroup(
  label: 'Diagnostic log',
  extensions: <String>['log', 'txt'],
);

class DataSettingsPanel extends StatefulWidget {
  const DataSettingsPanel({
    super.key,
    GeneratedCoreProxyClients? clients,
    this.diagnosticLogExporter,
    this.backupService,
  }) : clients =
           clients ?? const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  final GeneratedCoreProxyClients clients;
  final DiagnosticLogExporter? diagnosticLogExporter;
  final ChatBackupService? backupService;

  @override
  State<DataSettingsPanel> createState() => _DataSettingsPanelState();
}

class _DataSettingsPanelState extends State<DataSettingsPanel> {
  late Future<_DataSettingsData> _future;
  bool _busy = false;
  bool _exportingLogs = false;
  String? _activeTransfer;

  @override
  void initState() {
    super.initState();
    _future = _load();
  }

  /// Loads runtime details independently of backup and file transfer actions.
  Future<_DataSettingsData> _load() async {
    final storagePaths = await RuntimeBootstrapManager.instance
        .localRuntimeStorageBasePaths();
    return _DataSettingsData(
      coreVersion: await widget.clients.application.coreVersion(),
      storagePaths: storagePaths,
    );
  }

  void _reload() {
    setState(() {
      _future = _load();
    });
  }

  /// Lets the user select and migrate the local storage location.
  Future<void> _changeStorageLocation() async {
    final l10n = AppLocalizations.of(context)!;
    final currentPaths = await RuntimeBootstrapManager.instance
        .localRuntimeStorageBasePaths();
    if (!mounted) {
      return;
    }
    final basePaths = await _StorageLocationEditDialog.show(
      context: context,
      initialPaths: currentPaths,
    );
    if (basePaths == null) {
      return;
    }
    final identityPaths = await RuntimeBootstrapManager.instance
        .localRuntimeStoragePathsForIdentityRoots(
          basePaths.runtimeRoot,
          basePaths.workspaceRoot,
        );
    if (!mounted) {
      return;
    }
    final confirmed = await _StorageLocationConfirmDialog.show(
      context: context,
      paths: identityPaths,
    );
    if (confirmed != true) {
      return;
    }
    setState(() => _busy = true);
    try {
      await _runStorageMigrate(identityPaths);
      await RuntimeBootstrapManager.instance.persistMigratedLocalRuntimeStorage(
        basePaths.runtimeRoot,
        basePaths.workspaceRoot,
      );
      if (!mounted) {
        return;
      }
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(l10n.settingsDataStorageChanged)));
      _reload();
    } catch (error) {
      if (!mounted) {
        return;
      }
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.settingsDataStorageChangeError('$error'))),
      );
    } finally {
      if (mounted) {
        setState(() => _busy = false);
      }
    }
  }

  /// Runs the core storage migration command for the selected roots.
  Future<void> _runStorageMigrate(RuntimeStoragePaths paths) async {
    final value = await widget.clients.application.runCoreCommand(
      args: <String>[
        'storage',
        'migrate',
        '--runtime',
        paths.runtimeRoot,
        '--workspace',
        paths.workspaceRoot,
      ],
    );
    if (value is! Map<Object?, Object?>) {
      throw StateError('Invalid core command output');
    }
    final stderr = value['stderr']?.toString().trim() ?? '';
    if (stderr.isNotEmpty) {
      throw StateError(stderr);
    }
  }

  /// Builds the suggested file name for one JSON backup.
  String _backupJsonSuggestedName(String slug) {
    return 'operit-$slug-${DateTime.now().millisecondsSinceEpoch}.json';
  }

  /// Writes one JSON backup to a user-selected file.
  Future<String?> _saveBackupJson({
    required String jsonText,
    required String suggestedName,
  }) {
    return FileSaveService.saveBytes(
      bytes: Uint8List.fromList(utf8.encode(jsonText)),
      name: suggestedName,
      mimeType: 'application/json',
      acceptedTypeGroups: const <XTypeGroup>[_backupJsonFileTypeGroup],
    );
  }

  /// Saves a streamed raw snapshot and releases its host-owned staging file.
  Future<void> _exportRawSnapshot() {
    final l10n = AppLocalizations.of(context)!;
    final suggestedName = _rawSnapshotSuggestedName();
    return _runTransfer(
      l10n.settingsDataExportRawSnapshot,
      l10n.settingsDataSnapshotExportError,
      () async {
        StagedArchiveFile? exported;
        try {
          final savedPath = await FileSaveService.saveGeneratedFile(
            generate: () async {
              final file = await widget.clients.servicesSnapshotImportManager
                  .exportRawSnapshot();
              exported = file;
              return XFile(
                file.fileReference,
                name: suggestedName,
                mimeType: 'application/zip',
                length: file.archive.byteLength,
              );
            },
            name: suggestedName,
            acceptedTypeGroups: const <XTypeGroup>[_rawSnapshotFileTypeGroup],
          );
          if (savedPath != null && mounted)
            _showMessage(l10n.savedTo(savedPath));
        } finally {
          final file = exported;
          if (file != null) {
            await widget.clients.servicesArchiveTransferManager
                .discardArchiveUpload(archiveId: file.archive.archiveId);
          }
        }
      },
    );
  }

  /// Locks data actions for the picker, review, and execution of one transfer.
  Future<void> _runTransfer(
    String title,
    String Function(String) errorMessage,
    Future<void> Function() action,
  ) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _activeTransfer = title;
    });
    try {
      await action();
    } catch (error, stackTrace) {
      if (ClientLogger.isInitialized) {
        ClientLogger.e(
          'Data transfer failed',
          tag: 'DataSettings',
          error: error,
          stackTrace: stackTrace,
        );
      }
      if (mounted) _showMessage(errorMessage('$error'));
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _activeTransfer = null;
        });
      }
    }
  }

  /// Pauses progress while waiting for the user to approve the transfer.
  Future<bool> _confirmTransfer(Future<bool?> Function() showReview) async {
    final title = _activeTransfer;
    setState(() {
      _activeTransfer = null;
    });
    final confirmed = await showReview();
    if (confirmed != true || !mounted) return false;
    setState(() => _activeTransfer = title);
    return true;
  }

  /// Reviews a portable archive and restarts the application after replacing runtime data.
  Future<void> _importRawSnapshot() {
    final l10n = AppLocalizations.of(context)!;
    return _runTransfer(
      l10n.settingsDataImportRawSnapshot,
      l10n.settingsDataSnapshotImportError,
      () async {
        final file = await SelectedFileInput.pickSnapshot();
        if (file == null) return;
        if (!mounted) {
          await file.close();
          return;
        }
        final session = await SnapshotImportUploader(
          widget.clients,
        ).stage(file);
        var restored = false;
        try {
          final manifest = await session.completeRaw();
          if (!mounted) return;
          final confirmed = await _confirmTransfer(
            () => _RawSnapshotRestoreDialog.show(
              context: context,
              manifest: manifest,
              byteCount: session.byteLength,
            ),
          );
          if (!confirmed) return;
          await session.commitRaw();
          restored = true;
        } finally {
          try {
            await session.discard();
          } finally {
            if (restored) await platformCoreProxy.restartApplication();
          }
        }
        if (mounted) _showMessage(l10n.settingsDataSnapshotImported);
      },
    );
  }

  /// Opens the shared migration page with selection, live progress and a persistent result.
  Future<void> _importOperit1Snapshot() {
    final l10n = AppLocalizations.of(context)!;
    return _runTransfer(
      l10n.settingsDataImportOperit1Snapshot,
      l10n.settingsDataOperit1SnapshotImportError,
      () async {
        final key = GlobalKey<Operit1SnapshotImportFlowState>();
        var busy = false;
        var ready = false;
        await showDialog<void>(
          context: context,
          barrierDismissible: false,
          builder: (dialogContext) => StatefulBuilder(
            builder: (context, update) => PopScope(
              canPop: !busy,
              child: Dialog(
                child: SizedBox(
                  width: 640,
                  height: MediaQuery.sizeOf(context).height * 0.85,
                  child: Column(
                    children: [
                      Padding(
                        padding: const EdgeInsets.all(16),
                        child: Text(
                          l10n.settingsDataImportOperit1Snapshot,
                          style: Theme.of(context).textTheme.titleLarge,
                        ),
                      ),
                      Expanded(
                        child: Operit1SnapshotImportFlow(
                          key: key,
                          clients: widget.clients,
                          onStateChanged: (working, available) => update(() {
                            busy = working;
                            ready = available;
                          }),
                          onImported: () async {
                            Navigator.of(dialogContext).pop();
                          },
                        ),
                      ),
                      Padding(
                        padding: const EdgeInsets.all(16),
                        child: Row(
                          mainAxisAlignment: MainAxisAlignment.end,
                          children: [
                            TextButton(
                              onPressed: busy
                                  ? null
                                  : () => Navigator.of(dialogContext).pop(),
                              child: Text(l10n.cancel),
                            ),
                            const SizedBox(width: 12),
                            FilledButton(
                              onPressed: busy || !ready
                                  ? null
                                  : () => key.currentState?.importSnapshot(),
                              child: Text(
                                l10n.settingsDataOperit1SnapshotImportAction,
                              ),
                            ),
                          ],
                        ),
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }

  /// Exports merged Core/client diagnostics through the platform save dialog.
  Future<void> _exportDiagnosticLogs() async {
    final l10n = AppLocalizations.of(context)!;
    setState(() {
      _busy = true;
      _exportingLogs = true;
    });
    try {
      final exporter =
          widget.diagnosticLogExporter ??
          DiagnosticLogExporter(clients: widget.clients);
      final exported = await exporter.collect();
      if (!mounted) {
        return;
      }
      final savedPath = await FileSaveService.saveBytes(
        bytes: Uint8List.fromList(utf8.encode(exported.text)),
        name: 'operit-diagnostics-${DateTime.now().millisecondsSinceEpoch}.log',
        mimeType: 'text/plain',
        acceptedTypeGroups: const <XTypeGroup>[_diagnosticLogFileTypeGroup],
      );
      if (savedPath == null || !mounted) {
        return;
      }
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(
            exported.isPartial
                ? l10n.settingsDataLogsExportPartial(savedPath)
                : l10n.savedTo(savedPath),
          ),
        ),
      );
    } catch (error, stackTrace) {
      if (ClientLogger.isInitialized) {
        ClientLogger.e(
          'Diagnostic log export failed',
          tag: 'DiagnosticLogExport',
          error: error,
          stackTrace: stackTrace,
        );
      }
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(content: Text(l10n.settingsDataLogsExportError('$error'))),
        );
      }
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _exportingLogs = false;
        });
      }
    }
  }

  /// Exports only the selected data type in its portable JSON format.
  Future<void> _exportJson({required bool chat}) {
    final l10n = AppLocalizations.of(context)!;
    final title = chat
        ? l10n.settingsDataExportChatJson
        : l10n.settingsDataExportModelJson;
    return _runTransfer(title, l10n.settingsDataBackupExportError, () async {
      final jsonText = chat
          ? await widget.clients.chatRuntimeHolderMain
                .exportChatHistoriesToJson()
          : await widget.clients.preferencesModelConfigManager
                .exportAllProviders();
      if (!mounted) return;
      final savedPath = await _saveBackupJson(
        jsonText: jsonText,
        suggestedName: _backupJsonSuggestedName(
          chat ? 'chat-histories' : 'model-configs',
        ),
      );
      if (savedPath != null && mounted) _showMessage(l10n.savedTo(savedPath));
    });
  }

  /// Confirms which JSON file will update matching records before applying it.
  Future<void> _importJson({required bool chat}) {
    final l10n = AppLocalizations.of(context)!;
    final title = chat
        ? l10n.settingsDataImportChatJson
        : l10n.settingsDataImportModelJson;
    final description = chat
        ? l10n.settingsDataImportChatJsonDescription
        : l10n.settingsDataImportModelJsonDescription;
    return _runTransfer(title, l10n.settingsDataBackupImportError, () async {
      final file = await openFile(
        acceptedTypeGroups: const [_backupJsonFileTypeGroup],
      );
      if (file == null || !mounted) return;
      final confirmed = await _confirmTransfer(
        () => showDialog<bool>(
          context: context,
          builder: (context) => AlertDialog(
            title: Text(title),
            scrollable: true,
            content: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(file.name, style: Theme.of(context).textTheme.titleSmall),
                const SizedBox(height: 8),
                Text(description),
              ],
            ),
            actions: [
              TextButton(
                onPressed: () => Navigator.pop(context, false),
                child: Text(l10n.cancel),
              ),
              FilledButton(
                onPressed: () => Navigator.pop(context, true),
                child: Text(l10n.settingsDataImportAction),
              ),
            ],
          ),
        ),
      );
      if (!confirmed) return;
      final jsonText = await file.readAsString();
      if (!mounted) return;
      final (added, updated, skipped) = chat
          ? await _importChatJson(jsonText)
          : await _importModelJson(jsonText);
      if (mounted)
        _showMessage(
          l10n.settingsDataBackupImportResult(added, updated, skipped),
        );
    });
  }

  /// Applies a chat archive and returns its change counts.
  Future<(int, int, int)> _importChatJson(String jsonText) async {
    final result = await widget.clients.chatRuntimeHolderMain
        .importChatHistoriesFromJson(jsonString: jsonText);
    return (result.newValue, result.updated, result.skipped);
  }

  /// Applies a model configuration archive and returns its change counts.
  Future<(int, int, int)> _importModelJson(String jsonText) async {
    final result = await widget.clients.preferencesModelConfigManager
        .importAllProvidersFromBackupContent(jsonContent: jsonText);
    return (result.newValue, result.updated, result.skipped);
  }

  /// Keeps diagnostics usable even if the overview cannot connect to Core.
  Widget _buildDiagnosticLogsCard(
    AppLocalizations l10n,
    ColorScheme colorScheme, {
    required EdgeInsetsGeometry margin,
  }) {
    final textTheme = Theme.of(context).textTheme;
    return SatinSectionCard(
      icon: Icons.monitor_heart_outlined,
      title: l10n.settingsDataLogsSection,
      margin: margin,
      children: <Widget>[
        Text(
          l10n.settingsDataLogsDescription,
          style: textTheme.bodySmall?.copyWith(
            color: colorScheme.onSurfaceVariant,
            height: 1.42,
          ),
        ),
        const SizedBox(height: 10),
        const _LogStreamPreviewBar(),
        const SizedBox(height: 12),
        SizedBox(
          width: double.infinity,
          child: FilledButton.tonalIcon(
            onPressed: _busy ? null : _exportDiagnosticLogs,
            style: SettingsControlStyles.sectionFilledButton().copyWith(
              shape: WidgetStatePropertyAll<OutlinedBorder>(
                RoundedRectangleBorder(
                  borderRadius: BorderRadius.circular(10),
                ),
              ),
            ),
            icon: _exportingLogs
                ? const M3LoadingIndicator(size: 18)
                : const Icon(Icons.download_outlined, size: 18),
            label: Text(
              _exportingLogs
                  ? l10n.settingsDataLogsExporting
                  : l10n.settingsDataExportLogs,
            ),
          ),
        ),
      ],
    );
  }

  /// Resolves the service that owns the scheduled backup destination.
  ChatBackupService get _backupService =>
      widget.backupService ?? ChatBackupService.instance;

  /// Runs one explicit database action at a time from the settings panel.
  Future<void> _runBackupAction(Future<void> Function() action) async {
    if (_busy) return;
    setState(() => _busy = true);
    try {
      await action();
    } finally {
      if (mounted) setState(() => _busy = false);
    }
  }

  /// Shows the saved destination and the latest successful database copy.
  Widget _buildBackupCard(AppLocalizations l10n, {required bool isWide}) =>
      ListenableBuilder(
        listenable: _backupService,
        builder: (context, _) {
          final service = _backupService;
          final directory = service.directory;
          final ready = directory != null && !service.needsDirectory;
          final lastSuccess = service.lastSuccess?.toLocal();
          final material = MaterialLocalizations.of(context);
          final theme = Theme.of(context);
          final scheme = theme.colorScheme;
          final isDark = theme.brightness == Brightness.dark;
          final satin = SettingsSatinPalette.of(theme);

          final metadata = Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Container(
                    width: 7,
                    height: 7,
                    decoration: BoxDecoration(
                      shape: BoxShape.circle,
                      color: ready
                          ? scheme.primary
                          : scheme.onSurfaceVariant.withValues(alpha: 0.45),
                      boxShadow: ready
                          ? <BoxShadow>[
                              BoxShadow(
                                color: scheme.primary.withValues(alpha: 0.45),
                                blurRadius: 6,
                              ),
                            ]
                          : const <BoxShadow>[],
                    ),
                  ),
                  const SizedBox(width: 7),
                  Flexible(
                    child: Text(
                      ready
                          ? l10n.settingsDataBackupScheduled
                          : l10n.settingsDataBackupUnavailable,
                      style: TextStyle(
                        fontSize: 13,
                        fontWeight: OperitFontWeight.bold,
                        color: scheme.onSurface,
                      ),
                    ),
                  ),
                ],
              ),
              if (directory != null) ...<Widget>[
                const SizedBox(height: 6),
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    Icon(
                      Icons.folder_outlined,
                      size: 13.5,
                      color: scheme.onSurfaceVariant.withValues(alpha: 0.8),
                    ),
                    const SizedBox(width: 5),
                    Flexible(
                      child: SelectableText(
                        directory.label,
                        style: TextStyle(
                          fontSize: 12,
                          fontFamily: 'monospace',
                          color: scheme.onSurface.withValues(alpha: 0.88),
                        ),
                      ),
                    ),
                  ],
                ),
              ],
              if (lastSuccess != null || ready) ...<Widget>[
                const SizedBox(height: 4),
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: <Widget>[
                    Icon(
                      Icons.schedule_rounded,
                      size: 13,
                      color: scheme.onSurfaceVariant.withValues(alpha: 0.75),
                    ),
                    const SizedBox(width: 5),
                    Flexible(
                      child: Text(
                        lastSuccess != null
                            ? l10n.chatBackupLastSuccess(
                                '${material.formatMediumDate(lastSuccess)} · '
                                '${material.formatTimeOfDay(TimeOfDay.fromDateTime(lastSuccess))}',
                              )
                            : l10n.chatBackupNever,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: scheme.onSurfaceVariant,
                        ),
                      ),
                    ),
                  ],
                ),
              ],
              if (service.error != null) ...<Widget>[
                const SizedBox(height: 8),
                DecoratedBox(
                  decoration: BoxDecoration(
                    color: scheme.errorContainer.withValues(
                      alpha: isDark ? 0.30 : 0.45,
                    ),
                    borderRadius: BorderRadius.circular(8),
                    border: Border.all(
                      color: scheme.error.withValues(alpha: 0.35),
                      width: 0.75,
                    ),
                  ),
                  child: Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 9,
                      vertical: 6,
                    ),
                    child: SelectableText(
                      service.directorySelectionFailed || service.needsDirectory
                          ? l10n.chatBackupDirectoryUnavailable
                          : service.error!,
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: scheme.error,
                      ),
                    ),
                  ),
                ),
              ],
            ],
          );

          final buttonShape = RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(9.5),
          );
          final buttons = Wrap(
            spacing: 8,
            runSpacing: 8,
            children: <Widget>[
              if (ready)
                FilledButton.icon(
                  style: SettingsControlStyles.sectionFilledButton().copyWith(
                    shape: WidgetStatePropertyAll<OutlinedBorder>(buttonShape),
                  ),
                  onPressed: _busy || service.backingUp
                      ? null
                      : () => _runBackupAction(() async {
                          await service.backupNow();
                          if (mounted && service.error == null) {
                            _showMessage(l10n.settingsDataBackupSaved);
                          }
                        }),
                  icon: const Icon(Icons.backup_outlined, size: 17),
                  label: Text(l10n.settingsDataBackupNow),
                ),
              OutlinedButton.icon(
                style: SettingsControlStyles.sectionFilledButton().copyWith(
                  shape: WidgetStatePropertyAll<OutlinedBorder>(buttonShape),
                  side: WidgetStatePropertyAll<BorderSide>(
                    BorderSide(
                      color: satin.trackBorder.withValues(alpha: 0.65),
                      width: 0.9,
                    ),
                  ),
                ),
                onPressed: _busy || service.backingUp
                    ? null
                    : () => _runBackupAction(() async {
                        await service.selectDirectory();
                      }),
                icon: const Icon(Icons.folder_open_outlined, size: 17),
                label: Text(
                  ready ? l10n.chatBackupChange : l10n.chatBackupChoose,
                ),
              ),
            ],
          );

          return SatinSectionCard(
            icon: Icons.backup_outlined,
            title: l10n.settingsDataDatabaseBackup,
            margin: const EdgeInsets.only(bottom: 10),
            children: <Widget>[
              Text(
                l10n.settingsDataDatabaseBackupDescription,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: scheme.onSurfaceVariant,
                  height: 1.42,
                ),
              ),
              const SizedBox(height: 10),
              DecoratedBox(
                decoration: BoxDecoration(
                  color: satin.trackFill.withValues(
                    alpha: isDark ? 0.58 : 0.74,
                  ),
                  borderRadius: BorderRadius.circular(11),
                  border: Border.all(
                    color: satin.trackBorder.withValues(alpha: 0.46),
                    width: 0.8,
                  ),
                ),
                child: Padding(
                  padding: const EdgeInsets.fromLTRB(12, 11, 12, 11),
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      if (isWide)
                        Row(
                          crossAxisAlignment: CrossAxisAlignment.center,
                          children: <Widget>[
                            Expanded(child: metadata),
                            const SizedBox(width: 14),
                            buttons,
                          ],
                        )
                      else ...<Widget>[
                        metadata,
                        const SizedBox(height: 12),
                        buttons,
                      ],
                      if (service.backingUp) ...<Widget>[
                        const SizedBox(height: 11),
                        ClipRRect(
                          borderRadius: BorderRadius.circular(999),
                          child: const LinearProgressIndicator(minHeight: 5),
                        ),
                      ],
                    ],
                  ),
                ),
              ),
            ],
          );
        },
      );

  /// Shows application feedback for completed or failed operations.
  void _showMessage(String message) {
    ScaffoldMessenger.of(
      context,
    ).showSnackBar(SnackBar(content: Text(message)));
  }

  /// Shows a tactile satin action tile with feedback next to the action.
  Widget _action({
    required IconData icon,
    required String title,
    String? description,
    required VoidCallback onTap,
  }) {
    final working = _activeTransfer == title;
    return _SatinDataActionTile(
      icon: icon,
      title: title,
      description: description,
      working: working,
      enabled: !_busy,
      onTap: onTap,
    );
  }

  Widget _buildRecoveryCard(
    AppLocalizations l10n, {
    required EdgeInsetsGeometry margin,
  }) {
    return SatinSectionCard(
      icon: Icons.history_rounded,
      title: l10n.settingsDataRecoverySection,
      margin: margin,
      children: <Widget>[
        _action(
          icon: Icons.restore_outlined,
          title: l10n.chatRestoreTitle,
          description: l10n.settingsDataRestoreDatabaseDescription,
          onTap: () => _runBackupAction(() async {
            await ChatBackupRestorePanel.show(context, _backupService);
          }),
        ),
        const SizedBox(height: 8),
        _action(
          icon: Icons.folder_zip_outlined,
          title: l10n.settingsDataImportRawSnapshot,
          description: l10n.settingsDataRestoreArchiveDescription,
          onTap: _importRawSnapshot,
        ),
      ],
    );
  }

  Widget _buildImportCard(
    AppLocalizations l10n, {
    required EdgeInsetsGeometry margin,
  }) {
    return SatinSectionCard(
      icon: Icons.move_to_inbox_outlined,
      title: l10n.settingsDataImportSection,
      margin: margin,
      children: <Widget>[
        _action(
          icon: Icons.system_update_alt_rounded,
          title: l10n.settingsDataImportOperit1Snapshot,
          description: l10n.settingsDataImportOperit1Description,
          onTap: _importOperit1Snapshot,
        ),
        const SizedBox(height: 8),
        _action(
          icon: Icons.chat_bubble_outline_rounded,
          title: l10n.settingsDataImportChatJson,
          description: l10n.settingsDataImportChatJsonDescription,
          onTap: () => _importJson(chat: true),
        ),
        const SizedBox(height: 8),
        _action(
          icon: Icons.tune_outlined,
          title: l10n.settingsDataImportModelJson,
          description: l10n.settingsDataImportModelJsonDescription,
          onTap: () => _importJson(chat: false),
        ),
      ],
    );
  }

  Widget _buildExportCard(AppLocalizations l10n, {required bool isWide}) {
    final snapshotTile = _action(
      icon: Icons.folder_zip_outlined,
      title: l10n.settingsDataExportRawSnapshot,
      description: l10n.settingsDataExportRawSnapshotDescription,
      onTap: _exportRawSnapshot,
    );
    final chatTile = _action(
      icon: Icons.chat_bubble_outline_rounded,
      title: l10n.settingsDataExportChatJson,
      onTap: () => _exportJson(chat: true),
    );
    final modelTile = _action(
      icon: Icons.tune_outlined,
      title: l10n.settingsDataExportModelJson,
      onTap: () => _exportJson(chat: false),
    );

    return SatinCollapsibleSectionCard(
      icon: Icons.ios_share_rounded,
      title: l10n.settingsDataExportSection,
      initiallyExpanded: false,
      summaryChip: 'OPSNAPSHOT · JSON',
      margin: const EdgeInsets.only(bottom: 10),
      children: isWide
          ? <Widget>[
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Expanded(child: snapshotTile),
                  const SizedBox(width: 8),
                  Expanded(
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        chatTile,
                        const SizedBox(height: 8),
                        modelTile,
                      ],
                    ),
                  ),
                ],
              ),
            ]
          : <Widget>[
              snapshotTile,
              const SizedBox(height: 8),
              chatTile,
              const SizedBox(height: 8),
              modelTile,
            ],
    );
  }

  /// Places backup, recovery, and data import before storage and support tools.
  @override
  Widget build(BuildContext context) {
    return FutureBuilder<_DataSettingsData>(
      future: _future,
      builder: _buildPage,
    );
  }

  /// Keeps backup and transfer controls available while the runtime details load.
  Widget _buildPage(
    BuildContext context,
    AsyncSnapshot<_DataSettingsData> runtime,
  ) {
    final l10n = AppLocalizations.of(context)!;
    final colorScheme = Theme.of(context).colorScheme;
    return LayoutBuilder(
      builder: (context, constraints) {
        final isWide = constraints.maxWidth >= 780;
        final recoveryCard = _buildRecoveryCard(
          l10n,
          margin: isWide ? EdgeInsets.zero : const EdgeInsets.only(bottom: 10),
        );
        final importCard = _buildImportCard(
          l10n,
          margin: isWide ? EdgeInsets.zero : const EdgeInsets.only(bottom: 10),
        );
        final runtimeCard = _buildRuntimeCard(
          l10n,
          runtime,
          margin: isWide ? EdgeInsets.zero : const EdgeInsets.only(bottom: 10),
        );
        final logsCard = _buildDiagnosticLogsCard(
          l10n,
          colorScheme,
          margin: EdgeInsets.zero,
        );

        return ListView(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
          children: <Widget>[
            _buildBackupCard(l10n, isWide: isWide),
            if (isWide) ...<Widget>[
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Expanded(child: recoveryCard),
                  const SizedBox(width: 10),
                  Expanded(child: importCard),
                ],
              ),
              const SizedBox(height: 10),
            ] else ...<Widget>[
              recoveryCard,
              importCard,
            ],
            _buildExportCard(l10n, isWide: isWide),
            if (isWide)
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Expanded(flex: 7, child: runtimeCard),
                  const SizedBox(width: 10),
                  Expanded(flex: 4, child: logsCard),
                ],
              )
            else ...<Widget>[
              runtimeCard,
              logsCard,
            ],
          ],
        );
      },
    );
  }

  /// Displays runtime details without delaying display of backup and recovery.
  Widget _buildRuntimeCard(
    AppLocalizations l10n,
    AsyncSnapshot<_DataSettingsData> runtime, {
    required EdgeInsetsGeometry margin,
  }) {
    final data = runtime.data;
    final scheme = Theme.of(context).colorScheme;
    return SatinSectionCard(
      icon: Icons.storage_rounded,
      title: l10n.settingsDataRuntimeSection,
      margin: margin,
      children: <Widget>[
        if (data != null) ...<Widget>[
          _CoreVersionTile(
            label: l10n.settingsDataCoreVersion,
            version: data.coreVersion,
          ),
          const SizedBox(height: 8),
          _StorageLocationPanel(
            paths: data.storagePaths,
            onChange: _busy ? null : _changeStorageLocation,
          ),
        ] else if (runtime.hasError)
          DecoratedBox(
            decoration: BoxDecoration(
              color: scheme.errorContainer.withValues(alpha: 0.28),
              borderRadius: BorderRadius.circular(10),
            ),
            child: Padding(
              padding: const EdgeInsets.all(10),
              child: Text(
                l10n.settingsDataOverviewLoadError('${runtime.error}'),
                style: Theme.of(
                  context,
                ).textTheme.bodySmall?.copyWith(color: scheme.error),
              ),
            ),
          )
        else
          ClipRRect(
            borderRadius: BorderRadius.circular(999),
            child: const LinearProgressIndicator(minHeight: 4),
          ),
      ],
    );
  }
}

class _DataSettingsData {
  /// Holds the current runtime version and local storage paths.
  const _DataSettingsData({
    required this.coreVersion,
    required this.storagePaths,
  });

  final String coreVersion;
  final RuntimeStoragePaths storagePaths;
}

class _SatinDataActionTile extends StatefulWidget {
  const _SatinDataActionTile({
    required this.icon,
    required this.title,
    this.description,
    required this.working,
    required this.enabled,
    required this.onTap,
  });

  final IconData icon;
  final String title;
  final String? description;
  final bool working;
  final bool enabled;
  final VoidCallback onTap;

  @override
  State<_SatinDataActionTile> createState() => _SatinDataActionTileState();
}

class _SatinDataActionTileState extends State<_SatinDataActionTile> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final active = widget.working || _hovered;
    final radius = BorderRadius.circular(11);

    final baseFill = satin.trackFill.withValues(alpha: isDark ? 0.58 : 0.74);
    final hoverFill = Color.alphaBlend(
      scheme.primary.withValues(alpha: isDark ? 0.10 : 0.06),
      baseFill,
    );

    return MouseRegion(
      cursor: widget.enabled
          ? SystemMouseCursors.click
          : SystemMouseCursors.basic,
      onEnter: (_) {
        if (!_hovered) setState(() => _hovered = true);
      },
      onExit: (_) {
        if (_hovered) setState(() => _hovered = false);
      },
      child: Material(
        color: Colors.transparent,
        child: InkWell(
          borderRadius: radius,
          onTap: widget.enabled ? widget.onTap : null,
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 160),
            curve: Curves.easeOutCubic,
            decoration: BoxDecoration(
              color: active ? hoverFill : baseFill,
              borderRadius: radius,
              border: Border.all(
                color: active
                    ? scheme.primary.withValues(alpha: isDark ? 0.34 : 0.28)
                    : satin.trackBorder.withValues(alpha: 0.46),
                width: 0.85,
              ),
            ),
            padding: const EdgeInsets.fromLTRB(11, 10, 10, 10),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                Row(
                  children: <Widget>[
                    AnimatedContainer(
                      duration: const Duration(milliseconds: 160),
                      width: 30,
                      height: 30,
                      decoration: BoxDecoration(
                        color: scheme.primary.withValues(
                          alpha: active
                              ? (isDark ? 0.20 : 0.14)
                              : (isDark ? 0.12 : 0.09),
                        ),
                        borderRadius: BorderRadius.circular(8.5),
                        border: Border.all(
                          color: scheme.primary.withValues(
                            alpha: active ? 0.32 : 0.16,
                          ),
                          width: 0.75,
                        ),
                      ),
                      child: Icon(widget.icon, size: 16, color: scheme.primary),
                    ),
                    const SizedBox(width: 11),
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: <Widget>[
                          Text(
                            widget.title,
                            style: TextStyle(
                              fontSize: 13,
                              fontWeight: OperitFontWeight.bold,
                              color: widget.enabled
                                  ? scheme.onSurface
                                  : scheme.onSurface.withValues(alpha: 0.50),
                            ),
                          ),
                          if (widget.description != null) ...<Widget>[
                            const SizedBox(height: 2),
                            Text(
                              widget.description!,
                              style: theme.textTheme.bodySmall?.copyWith(
                                color: scheme.onSurfaceVariant,
                                height: 1.38,
                              ),
                            ),
                          ],
                        ],
                      ),
                    ),
                    const SizedBox(width: 8),
                    if (widget.working)
                      const M3LoadingIndicator(size: 18)
                    else
                      AnimatedSlide(
                        offset: _hovered
                            ? const Offset(0.10, 0)
                            : Offset.zero,
                        duration: const Duration(milliseconds: 160),
                        curve: Curves.easeOutCubic,
                        child: Icon(
                          Icons.chevron_right_rounded,
                          size: 18,
                          color: _hovered
                              ? scheme.primary
                              : scheme.onSurfaceVariant.withValues(alpha: 0.72),
                        ),
                      ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _CoreVersionTile extends StatelessWidget {
  const _CoreVersionTile({required this.label, required this.version});

  final String label;
  final String version;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);

    return DecoratedBox(
      decoration: BoxDecoration(
        color: satin.trackFill.withValues(alpha: isDark ? 0.58 : 0.74),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: satin.trackBorder.withValues(alpha: 0.46),
          width: 0.8,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 9, 10, 9),
        child: Row(
          children: <Widget>[
            Container(
              width: 26,
              height: 26,
              decoration: BoxDecoration(
                color: scheme.primary.withValues(alpha: isDark ? 0.14 : 0.10),
                borderRadius: BorderRadius.circular(7.5),
              ),
              child: Icon(
                Icons.memory_rounded,
                size: 15,
                color: scheme.primary,
              ),
            ),
            const SizedBox(width: 10),
            Expanded(
              child: Text(
                label,
                style: TextStyle(
                  fontSize: 13,
                  fontWeight: FontWeight.w500,
                  color: scheme.onSurface,
                ),
              ),
            ),
            const SizedBox(width: 10),
            DecoratedBox(
              decoration: BoxDecoration(
                color: scheme.surface.withValues(alpha: isDark ? 0.50 : 0.80),
                borderRadius: BorderRadius.circular(8),
                border: Border.all(
                  color: satin.trackBorder.withValues(alpha: 0.45),
                  width: 0.75,
                ),
              ),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4),
                child: Text(
                  version,
                  style: TextStyle(
                    fontSize: 12,
                    fontFamily: 'monospace',
                    fontWeight: FontWeight.w600,
                    fontFeatures: const <ui.FontFeature>[
                      ui.FontFeature.tabularFigures(),
                    ],
                    color: scheme.primary,
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _StorageLocationPanel extends StatelessWidget {
  const _StorageLocationPanel({required this.paths, required this.onChange});

  final RuntimeStoragePaths paths;
  final VoidCallback? onChange;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);

    return DecoratedBox(
      decoration: BoxDecoration(
        color: satin.trackFill.withValues(alpha: isDark ? 0.58 : 0.74),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: satin.trackBorder.withValues(alpha: 0.46),
          width: 0.8,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 11, 12, 11),
        child: LayoutBuilder(
          builder: (context, constraints) {
            final compactHeader = constraints.maxWidth < 430;
            final titleBlock = Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Container(
                  width: 26,
                  height: 26,
                  margin: const EdgeInsets.only(top: 1),
                  decoration: BoxDecoration(
                    color: scheme.primary.withValues(
                      alpha: isDark ? 0.14 : 0.10,
                    ),
                    borderRadius: BorderRadius.circular(7.5),
                  ),
                  child: Icon(
                    Icons.folder_copy_outlined,
                    size: 14.5,
                    color: scheme.primary,
                  ),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Text(
                        l10n.settingsDataStorageSection,
                        style: TextStyle(
                          fontSize: 13,
                          fontWeight: OperitFontWeight.bold,
                          color: scheme.onSurface,
                        ),
                      ),
                      const SizedBox(height: 2),
                      Text(
                        l10n.settingsDataStorageDescription,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: scheme.onSurfaceVariant,
                          height: 1.38,
                        ),
                      ),
                    ],
                  ),
                ),
              ],
            );

            final editButton = OutlinedButton.icon(
              onPressed: onChange,
              style: SettingsControlStyles.sectionFilledButton().copyWith(
                shape: WidgetStatePropertyAll<OutlinedBorder>(
                  RoundedRectangleBorder(
                    borderRadius: BorderRadius.circular(9),
                  ),
                ),
                side: WidgetStatePropertyAll<BorderSide>(
                  BorderSide(
                    color: satin.trackBorder.withValues(alpha: 0.60),
                    width: 0.85,
                  ),
                ),
              ),
              icon: const Icon(Icons.drive_folder_upload_outlined, size: 17),
              label: Text(l10n.settingsDataChooseStorageRoots),
            );

            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                if (compactHeader) ...<Widget>[
                  titleBlock,
                  const SizedBox(height: 10),
                  Align(
                    alignment: AlignmentDirectional.centerStart,
                    child: editButton,
                  ),
                ] else
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.center,
                    children: <Widget>[
                      Expanded(child: titleBlock),
                      const SizedBox(width: 12),
                      editButton,
                    ],
                  ),
                const SizedBox(height: 10),
                _SatinStoragePathTile(
                  label: l10n.settingsDataRuntimeRoot,
                  path: paths.runtimeRoot,
                  copyTooltip: l10n.workspaceFileCopy,
                ),
                const SizedBox(height: 6),
                _SatinStoragePathTile(
                  label: l10n.settingsDataWorkspaceRoot,
                  path: paths.workspaceRoot,
                  copyTooltip: l10n.workspaceFileCopy,
                ),
              ],
            );
          },
        ),
      ),
    );
  }
}

class _SatinStoragePathTile extends StatelessWidget {
  const _SatinStoragePathTile({
    required this.label,
    required this.path,
    required this.copyTooltip,
  });

  final String label;
  final String path;
  final String copyTooltip;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);

    return DecoratedBox(
      decoration: BoxDecoration(
        color: scheme.surface.withValues(alpha: isDark ? 0.36 : 0.65),
        borderRadius: BorderRadius.circular(9.5),
        border: Border.all(
          color: satin.trackBorder.withValues(alpha: 0.36),
          width: 0.75,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(10, 8, 6, 8),
        child: Row(
          children: <Widget>[
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Text(
                    label,
                    style: TextStyle(
                      fontSize: 11.5,
                      fontWeight: FontWeight.w500,
                      color: scheme.onSurfaceVariant.withValues(alpha: 0.85),
                    ),
                  ),
                  const SizedBox(height: 2),
                  SelectableText(
                    path,
                    style: TextStyle(
                      fontSize: 12,
                      fontFamily: 'monospace',
                      color: scheme.onSurface.withValues(alpha: 0.90),
                    ),
                  ),
                ],
              ),
            ),
            const SizedBox(width: 6),
            _CopyPathButton(text: path, tooltip: copyTooltip),
          ],
        ),
      ),
    );
  }
}

class _CopyPathButton extends StatefulWidget {
  const _CopyPathButton({required this.text, required this.tooltip});

  final String text;
  final String tooltip;

  @override
  State<_CopyPathButton> createState() => _CopyPathButtonState();
}

class _CopyPathButtonState extends State<_CopyPathButton> {
  bool _copied = false;
  Timer? _resetTimer;

  @override
  void dispose() {
    _resetTimer?.cancel();
    super.dispose();
  }

  Future<void> _copy() async {
    await Clipboard.setData(ClipboardData(text: widget.text));
    if (!mounted) {
      return;
    }
    _resetTimer?.cancel();
    setState(() => _copied = true);
    _resetTimer = Timer(const Duration(milliseconds: 1500), () {
      if (mounted) {
        setState(() => _copied = false);
      }
    });
  }

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;
    return IconButton(
      style: IconButton.styleFrom(
        minimumSize: const Size(28, 28),
        fixedSize: const Size(28, 28),
        padding: EdgeInsets.zero,
        iconSize: 15,
        foregroundColor: _copied
            ? scheme.primary
            : scheme.onSurfaceVariant.withValues(alpha: 0.78),
      ),
      tooltip: widget.tooltip,
      onPressed: _copy,
      icon: AnimatedSwitcher(
        duration: const Duration(milliseconds: 160),
        child: Icon(
          _copied ? Icons.check_rounded : Icons.content_copy_rounded,
          key: ValueKey<bool>(_copied),
        ),
      ),
    );
  }
}

class _LogStreamPreviewBar extends StatelessWidget {
  const _LogStreamPreviewBar();

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);

    Widget tag(String text, {bool accented = false}) {
      return DecoratedBox(
        decoration: BoxDecoration(
          color: accented
              ? scheme.primary.withValues(alpha: isDark ? 0.16 : 0.11)
              : scheme.surface.withValues(alpha: isDark ? 0.45 : 0.72),
          borderRadius: BorderRadius.circular(6.5),
          border: Border.all(
            color: accented
                ? scheme.primary.withValues(alpha: 0.34)
                : satin.trackBorder.withValues(alpha: 0.42),
            width: 0.75,
          ),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 3),
          child: Text(
            text,
            style: TextStyle(
              fontSize: 11,
              fontFamily: 'monospace',
              fontWeight: FontWeight.w600,
              color: accented ? scheme.primary : scheme.onSurfaceVariant,
            ),
          ),
        ),
      );
    }

    return DecoratedBox(
      decoration: BoxDecoration(
        color: satin.trackFill.withValues(alpha: isDark ? 0.56 : 0.72),
        borderRadius: BorderRadius.circular(10),
        border: Border.all(
          color: satin.trackBorder.withValues(alpha: 0.44),
          width: 0.8,
        ),
      ),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
        child: Wrap(
          spacing: 6,
          runSpacing: 6,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: <Widget>[
            tag('[CORE]', accented: true),
            Icon(
              Icons.add_rounded,
              size: 13,
              color: scheme.onSurfaceVariant.withValues(alpha: 0.70),
            ),
            tag('[CLIENT]', accented: true),
            Icon(
              Icons.arrow_forward_rounded,
              size: 13,
              color: scheme.onSurfaceVariant.withValues(alpha: 0.70),
            ),
            tag('.log'),
          ],
        ),
      ),
    );
  }
}

class _InfoLine extends StatelessWidget {
  const _InfoLine({required this.label, required this.value});

  final String label;
  final String value;

  /// Separates setting labels from supporting runtime values.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 9),
      child: Row(
        children: <Widget>[
          Expanded(
            child: Text(
              label,
              style: theme.textTheme.bodyMedium?.copyWith(
                color: colorScheme.onSurface,
              ),
            ),
          ),
          const SizedBox(width: 12),
          Flexible(
            child: Text(
              value,
              textAlign: TextAlign.end,
              style: theme.textTheme.bodySmall?.copyWith(
                color: colorScheme.onSurfaceVariant,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _StorageLocationConfirmDialog extends StatelessWidget {
  const _StorageLocationConfirmDialog({required this.paths});

  final RuntimeStoragePaths paths;

  /// Shows a confirmation dialog for the storage migration targets.
  static Future<bool?> show({
    required BuildContext context,
    required RuntimeStoragePaths paths,
  }) {
    return showDialog<bool>(
      context: context,
      builder: (context) => _StorageLocationConfirmDialog(paths: paths),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return AlertDialog(
      title: Text(l10n.settingsDataStorageConfirmTitle),
      content: SizedBox(
        width: 560,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Text(l10n.settingsDataStorageConfirmMessage),
            const SizedBox(height: 16),
            _InfoLine(
              label: l10n.settingsDataRuntimeRoot,
              value: paths.runtimeRoot,
            ),
            _InfoLine(
              label: l10n.settingsDataWorkspaceRoot,
              value: paths.workspaceRoot,
            ),
          ],
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: Text(l10n.cancel),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(true),
          child: Text(l10n.settingsDataStorageConfirmAction),
        ),
      ],
    );
  }
}

class _StorageLocationEditDialog extends StatefulWidget {
  const _StorageLocationEditDialog({required this.initialPaths});

  final RuntimeStoragePaths initialPaths;

  /// Shows the editable runtime and workspace root dialog.
  static Future<RuntimeStoragePaths?> show({
    required BuildContext context,
    required RuntimeStoragePaths initialPaths,
  }) {
    return showDialog<RuntimeStoragePaths>(
      context: context,
      builder: (context) =>
          _StorageLocationEditDialog(initialPaths: initialPaths),
    );
  }

  /// Creates the state for the editable storage root dialog.
  @override
  State<_StorageLocationEditDialog> createState() =>
      _StorageLocationEditDialogState();
}

class _StorageLocationEditDialogState
    extends State<_StorageLocationEditDialog> {
  late final TextEditingController _runtimeRootController;
  late final TextEditingController _workspaceRootController;
  String? _errorText;

  /// Initializes the editable roots from the active configuration.
  @override
  void initState() {
    super.initState();
    _runtimeRootController = TextEditingController(
      text: widget.initialPaths.runtimeRoot,
    );
    _workspaceRootController = TextEditingController(
      text: widget.initialPaths.workspaceRoot,
    );
  }

  /// Releases the storage path text controllers.
  @override
  void dispose() {
    _runtimeRootController.dispose();
    _workspaceRootController.dispose();
    super.dispose();
  }

  /// Selects a new runtime root directory.
  Future<void> _selectRuntimeRoot() => _selectStorageRoot(true);

  /// Selects a new workspace root directory.
  Future<void> _selectWorkspaceRoot() => _selectStorageRoot(false);

  /// Validates a picked root before updating the storage form.
  Future<void> _selectStorageRoot(bool selectingRuntime) => pickStorageRoot(
    context: context,
    runtime: _runtimeRootController,
    workspace: _workspaceRootController,
    selectingRuntime: selectingRuntime,
    showError: (error) => setState(() => _errorText = error),
  );

  /// Validates manually entered roots before confirming migration.
  Future<void> _submit() async {
    final l10n = AppLocalizations.of(context)!;
    final runtimeRoot = _runtimeRootController.text.trim();
    final workspaceRoot = _workspaceRootController.text.trim();
    if (runtimeRoot.isEmpty || workspaceRoot.isEmpty) {
      setState(() {
        _errorText = l10n.settingsDataStorageRootsRequired;
      });
      return;
    }
    try {
      final roots = await RuntimeBootstrapManager.instance
          .localRuntimeStoragePathsForRoots(runtimeRoot, workspaceRoot);
      if (!mounted || ModalRoute.of(context)?.isCurrent != true) return;
      if (runtimeRoot != _runtimeRootController.text.trim() ||
          workspaceRoot != _workspaceRootController.text.trim()) {
        return;
      }
      Navigator.of(context).pop(roots);
    } catch (error) {
      if (!mounted) return;
      setState(() => _errorText = storageDirectorySelectionErrorMessage(l10n, error));
    }
  }

  /// Builds the editable runtime and workspace root dialog.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return AlertDialog(
      title: Text(l10n.settingsDataEditStorageRootsTitle),
      content: SizedBox(
        width: 620,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            _StorageRootEditField(
              controller: _runtimeRootController,
              label: l10n.settingsDataRuntimeRoot,
              onBrowse: _selectRuntimeRoot,
            ),
            const SizedBox(height: 14),
            _StorageRootEditField(
              controller: _workspaceRootController,
              label: l10n.settingsDataWorkspaceRoot,
              onBrowse: _selectWorkspaceRoot,
            ),
            if (_errorText != null) ...<Widget>[
              const SizedBox(height: 12),
              Text(
                _errorText!,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ],
          ],
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
        FilledButton(onPressed: _submit, child: Text(l10n.ok)),
      ],
    );
  }
}

class _StorageRootEditField extends StatelessWidget {
  const _StorageRootEditField({
    required this.controller,
    required this.label,
    required this.onBrowse,
  });

  final TextEditingController controller;
  final String label;
  final VoidCallback onBrowse;

  /// Builds one editable storage root with a directory picker.
  @override
  Widget build(BuildContext context) {
    return TextField(
      controller: controller,
      decoration: InputDecoration(
        labelText: label,
        border: const OutlineInputBorder(),
        suffixIcon: IconButton(
          onPressed: onBrowse,
          tooltip: label,
          icon: const Icon(Icons.folder_open_outlined),
        ),
      ),
      autocorrect: false,
      enableSuggestions: false,
      style: const TextStyle(
        fontFamily: 'monospace',
        fontSize: 13,
        letterSpacing: 0,
      ),
    );
  }
}

class _RawSnapshotRestoreDialog extends StatelessWidget {
  const _RawSnapshotRestoreDialog({
    required this.manifest,
    required this.byteCount,
  });

  final RawSnapshotManifest manifest;
  final int byteCount;

  static Future<bool?> show({
    required BuildContext context,
    required RawSnapshotManifest manifest,
    required int byteCount,
  }) {
    return showDialog<bool>(
      context: context,
      builder: (context) =>
          _RawSnapshotRestoreDialog(manifest: manifest, byteCount: byteCount),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return AlertDialog(
      title: Text(l10n.settingsDataSnapshotRestoreConfirmTitle),
      scrollable: true,
      content: Text(
        l10n.settingsDataSnapshotRestoreConfirmMessage(
          manifest.formatVersion,
          manifest.includes.length,
          _formatSnapshotCreatedAt(manifest.createdAt),
          byteCount,
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: Text(l10n.cancel),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(true),
          child: Text(l10n.settingsDataSnapshotRestoreConfirmAction),
        ),
      ],
    );
  }
}

String _rawSnapshotSuggestedName() {
  final now = DateTime.now();
  return 'operit-snapshot-${now.year}${_twoDigits(now.month)}'
      '${_twoDigits(now.day)}-${_twoDigits(now.hour)}'
      '${_twoDigits(now.minute)}${_twoDigits(now.second)}.opsnapshot';
}

String _formatSnapshotCreatedAt(int millisecondsSinceEpoch) {
  final createdAt = DateTime.fromMillisecondsSinceEpoch(
    millisecondsSinceEpoch,
  ).toLocal();
  return '${createdAt.year}-${_twoDigits(createdAt.month)}'
      '-${_twoDigits(createdAt.day)} ${_twoDigits(createdAt.hour)}'
      ':${_twoDigits(createdAt.minute)}';
}

String _twoDigits(int value) => value.toString().padLeft(2, '0');
