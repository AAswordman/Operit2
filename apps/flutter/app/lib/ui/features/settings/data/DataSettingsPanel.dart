// ignore_for_file: file_names

import 'dart:async';
import 'dart:ui' as ui;

import 'package:file_selector/file_selector.dart';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart'
    show FileSelectorPlatform;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../core/backup/ChatBackupService.dart';
import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/bridge/PlatformCoreProxy.dart';
import '../../../../core/logging/ClientLogger.dart';
import '../../../../core/logging/DiagnosticArchive.dart';
import '../../../../core/logging/DiagnosticLogExporter.dart';
import '../../../../core/host/FileSaveService.dart';
import '../../../../core/host/SelectedFileInput.dart' show SelectedFileInput;
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart';
import '../../../../core/runtime/RuntimeBootstrapManager.dart';
import '../../../../core/snapshot/SnapshotImportUploader.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../common/StorageDirectorySelectionError.dart';
import '../../../common/RawSnapshot.dart';
import '../../../common/Operit1SnapshotImportFlow.dart';
import '../../../common/ChatBackupRestorePanel.dart';
import '../../../common/components/M3LoadingIndicator.dart';
import '../components/SettingsControlStyles.dart';
import '../components/SettingsSatinControls.dart';
import 'StorageUsagePage.dart';

part 'AdvancedDataTransferSection.dart';
part 'JsonExportPicker.dart';

class DataSettingsPanel extends StatefulWidget {
  const DataSettingsPanel({
    super.key,
    GeneratedCoreProxyClients? clients,
    this.diagnosticLogExporter,
    this.onOpenDeviceSpace,
    this.backupService,
  }) : clients =
           clients ?? const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());

  final GeneratedCoreProxyClients clients;
  final DiagnosticLogExporter? diagnosticLogExporter;
  final VoidCallback? onOpenDeviceSpace;
  final ChatBackupService? backupService;

  @override
  State<DataSettingsPanel> createState() => _DataSettingsPanelState();
}

/// Keeps file transfers, backups and migration mutually exclusive within the panel.
class _DataSettingsPanelState extends State<DataSettingsPanel> {
  late Future<_DataSettingsData> _future;
  bool _exportingLogs = false;
  bool _busy = false;
  String? _activeTransfer;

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

  /// Pauses progress while the user makes a choice about the transfer.
  Future<T?> _reviewTransfer<T>(Future<T?> Function() showReview) async {
    final title = _activeTransfer;
    setState(() {
      _activeTransfer = null;
    });
    final choice = await showReview();
    if (!mounted || choice == null) return null;
    setState(() => _activeTransfer = title);
    return choice;
  }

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
    bool primary = false,
  }) {
    final working = _activeTransfer == title;
    return _SatinDataActionTile(
      icon: icon,
      title: title,
      description: description,
      working: working,
      primary: primary,
      enabled: !_busy,
      onTap: onTap,
    );
  }

  /// Loads the runtime details used by the storage and diagnostics section.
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
    final l10n = context.l10n;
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

  /// Saves a streamed raw snapshot and releases its host-owned staging file.
  Future<void> _exportRawSnapshot() {
    final l10n = context.l10n;
    final suggestedName = rawSnapshotSuggestedName();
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
            acceptedTypeGroups: const <XTypeGroup>[rawSnapshotFileTypeGroup],
          );
          if (savedPath != null && mounted) {
            _showMessage(l10n.savedTo(savedPath));
          }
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

  /// Older snapshots need an explicit choice because several devices can own restored records.
  Future<void> _repairSnapshotOwner() {
    final l10n = context.l10n;
    return _runTransfer(
      l10n.settingsDataRepairOwner,
      l10n.settingsDataSnapshotImportError,
      () async {
        final manager = widget.clients.servicesSnapshotImportManager;
        final owners = await manager.detachedSnapshotOwners();
        if (!mounted) return;
        if (owners.isEmpty) {
          _showMessage(l10n.settingsDataNoDetachedOwners);
          return;
        }
        final choice = await _reviewTransfer<String>(
          () => showDialog<String>(
            context: context,
            builder: (context) => SimpleDialog(
              title: Text(l10n.settingsDataRepairOwner),
              children: [
                Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 24,
                    vertical: 8,
                  ),
                  child: Text(l10n.settingsDataRepairOwnerHint),
                ),
                for (final owner in owners)
                  SimpleDialogOption(
                    onPressed: () => Navigator.pop(context, owner),
                    child: Text(owner),
                  ),
                SimpleDialogOption(
                  onPressed: () => Navigator.pop(context),
                  child: Text(l10n.cancel),
                ),
              ],
            ),
          ),
        );
        if (!mounted || choice == null) return;
        await manager.repairSnapshotOwner(sourceNodeId: choice);
        await platformCoreProxy.restartApplication();
      },
    );
  }

  /// Reviews a portable archive and restarts the application after replacing runtime data.
  Future<void> _importRawSnapshot() {
    final l10n = context.l10n;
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
        _SnapshotIdentityChoice? identityChoice;
        try {
          final manifest = await session.completeRaw();
          if (!mounted) return;
          final confirmed = await _reviewTransfer(
            () => confirmRawSnapshotRestore(
              context: context,
              version: manifest.formatVersion,
              fileCount: manifest.includes.length,
              createdAt: manifest.createdAt,
              byteCount: session.byteLength,
            ),
          );
          if (confirmed != true) return;

          final sourceNodeId = manifest.sourceNodeId;
          if (sourceNodeId != null && sourceNodeId.isNotEmpty) {
            final topology = await widget
                .clients
                .server
                .runtimeRemoteLinkService
                .deviceSpaceTopology();
            if (!mounted) return;
            final currentNodeId = topology.currentDeviceId;
            if (sourceNodeId != currentNodeId) {
              identityChoice = await _reviewTransfer<_SnapshotIdentityChoice>(
                () => _SnapshotDeviceMismatchDialog.show(
                  context: context,
                  sourceNodeId: sourceNodeId,
                  currentNodeId: currentNodeId,
                ),
              );
              if (identityChoice == null || !mounted) return;
            }
          }

          if (identityChoice == _SnapshotIdentityChoice.joinSpace) {
            widget.onOpenDeviceSpace?.call();
            return;
          }
          if (identityChoice == _SnapshotIdentityChoice.rebind) {
            await session.commitRawWithRebind();
          } else {
            await session.commitRaw();
          }
          restored = true;
        } finally {
          try {
            await session.discard();
          } finally {
            if (restored) await platformCoreProxy.restartApplication();
          }
        }
        if (mounted) {
          if (identityChoice == _SnapshotIdentityChoice.rebind) {
            _showMessage(l10n.settingsDataSnapshotDeviceMismatchRebindDone);
          } else {
            _showMessage(l10n.settingsDataSnapshotImported);
          }
        }
      },
    );
  }

  /// Opens the shared migration page with selection, live progress and a persistent result.
  Future<void> _importOperit1Snapshot() {
    final l10n = context.l10n;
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
    final l10n = context.l10n;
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
      final saved = await saveDiagnosticArchive(
        logs: {'diagnostics.log': exported.text},
        errors: exported.sourceErrors,
      );
      if (saved == null || !mounted) return;
      final savedPath = saved.path;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(
            saved.partial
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

  /// Edits the number of recent backups to keep, with zero disabling the schedule.
  Future<void> _editBackupRetention(AppLocalizations l10n) async {
    final service = _backupService;
    int? count = service.retentionCount;
    final result = await showSatinModalDialog<int>(
      context: context,
      builder: (context) => StatefulBuilder(
        builder: (context, setDialogState) => SatinModalShell(
          width: 420,
          child: SingleChildScrollView(
            padding: const EdgeInsets.all(18),
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: [
                Text(
                  l10n.settingsDataBackupRetention,
                  style: Theme.of(context).textTheme.titleMedium,
                ),
                const SizedBox(height: 8),
                Text(l10n.settingsDataBackupRetentionHelp),
                const SizedBox(height: 12),
                TextFormField(
                  initialValue: '${service.retentionCount}',
                  decoration: InputDecoration(
                    labelText: l10n.settingsDataBackupRetentionCount,
                    border: const OutlineInputBorder(),
                  ),
                  keyboardType: TextInputType.number,
                  inputFormatters: [FilteringTextInputFormatter.digitsOnly],
                  onChanged: (value) => setDialogState(() {
                    count = int.tryParse(value);
                  }),
                ),
                const SizedBox(height: 12),
                Wrap(
                  alignment: WrapAlignment.end,
                  spacing: 8,
                  children: [
                    TextButton(
                      style: SettingsControlStyles.sectionTextButton(),
                      onPressed: () => Navigator.pop(context),
                      child: Text(l10n.cancel),
                    ),
                    FilledButton(
                      style: SettingsControlStyles.sectionFilledButton(),
                      onPressed: count == null
                          ? null
                          : () => Navigator.pop(context, count),
                      child: Text(l10n.save),
                    ),
                  ],
                ),
              ],
            ),
          ),
        ),
      ),
    );
    if (!mounted || result == null) return;
    try {
      await service.setRetentionCount(result);
    } catch (error) {
      if (mounted) _showMessage('$error');
    }
  }

  /// Shows the saved destination and the latest successful database copy.
  Widget _buildBackupCard(
    AppLocalizations l10n, {
    required bool isWide,
  }) => ListenableBuilder(
    listenable: _backupService,
    builder: (context, _) {
      final service = _backupService;
      final automatic = service.automaticBackupEnabled;
      final directory = service.directory ??
          (automatic ? null : service.configuredDirectory);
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
                  color: ready && automatic
                      ? scheme.primary
                      : scheme.onSurfaceVariant.withValues(alpha: 0.45),
                  boxShadow: ready && automatic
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
                  !automatic
                      ? l10n.settingsDataBackupDisabled
                      : ready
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
          if (lastSuccess != null || (ready && automatic)) ...<Widget>[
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
                padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 6),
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
            label: Text(ready ? l10n.chatBackupChange : l10n.chatBackupChoose),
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
              color: satin.trackFill.withValues(alpha: isDark ? 0.58 : 0.74),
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
          const SizedBox(height: 8),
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
            icon: Icons.tune_rounded,
            title: l10n.settingsDataBackupRetention,
            description: automatic
                ? l10n.settingsDataBackupKeepRecent(service.retentionCount)
                : null,
            onTap: () => _runBackupAction(() => _editBackupRetention(l10n)),
          ),
        ],
      );
    },
  );

  /// Keeps full application backup separate from ongoing device synchronization.
  Widget _snapshots(AppLocalizations l10n) {
    final theme = Theme.of(context);
    return SatinSectionCard(
      icon: Icons.inventory_2_outlined,
      title: l10n.settingsDataSnapshotBackupTitle,
      children: [
        Wrap(
          spacing: 4,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: [
            Text(
              l10n.settingsDataExportRawSnapshotDescription,
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
            InkWell(
              onTap: _busy ? null : widget.onOpenDeviceSpace,
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Flexible(
                    child: Text(
                      l10n.settingsCategoryAccessLinksTitle,
                      style: theme.textTheme.labelMedium?.copyWith(
                        color: theme.colorScheme.primary,
                      ),
                    ),
                  ),
                  if (widget.onOpenDeviceSpace != null)
                    Icon(
                      Icons.arrow_forward_rounded,
                      size: 15,
                      color: theme.colorScheme.primary,
                    ),
                ],
              ),
            ),
          ],
        ),
        const SizedBox(height: 10),
        _action(
          icon: Icons.upload_file_outlined,
          title: l10n.settingsDataExportRawSnapshot,
          onTap: _exportRawSnapshot,
        ),
        const SizedBox(height: 8),
        _action(
          icon: Icons.folder_zip_outlined,
          title: l10n.settingsDataImportRawSnapshot,
          onTap: _importRawSnapshot,
        ),
        const SizedBox(height: 8),
        _action(
          icon: Icons.link_outlined,
          title: l10n.settingsDataRepairOwner,
          onTap: _repairSnapshotOwner,
        ),
      ],
    );
  }

  /// Keeps diagnostics, backups and storage usable while runtime details load.
  @override
  Widget build(BuildContext context) => PopScope(
    canPop: _activeTransfer == null,
    child: FutureBuilder<_DataSettingsData>(
      future: _future,
      builder: _buildPage,
    ),
  );

  /// Subscribes to the runtime before the list lazily mounts offscreen rows.
  Widget _buildPage(
    BuildContext context,
    AsyncSnapshot<_DataSettingsData> runtime,
  ) {
    final l10n = context.l10n;
    return LayoutBuilder(
      builder: (context, constraints) {
        final wide = constraints.maxWidth >= 780;
        return ListView(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
          children: [
            _action(
              icon: Icons.move_to_inbox_rounded,
              title: l10n.settingsDataImportOperit1Snapshot,
              description: l10n.settingsDataImportOperit1Description,
              primary: true,
              onTap: _importOperit1Snapshot,
            ),
            const SizedBox(height: 12),
            _buildBackupCard(l10n, isWide: wide),
            _snapshots(l10n),
            _advancedTransfers(l10n),
            _maintenance(l10n, runtime),
          ],
        );
      },
    );
  }

  /// Keeps storage management and diagnostics together below the transfer actions.
  Widget _maintenance(
    AppLocalizations l10n,
    AsyncSnapshot<_DataSettingsData> runtime,
  ) {
    final data = runtime.data;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return SatinCollapsibleSectionCard(
      initiallyExpanded: false,
      icon: Icons.tune_rounded,
      title: l10n.settingsDataMaintenance,
      margin: EdgeInsets.zero,
      children: <Widget>[
        _action(
          icon: Icons.pie_chart_outline_rounded,
          title: l10n.storageUsageTitle,
          description: l10n.storageUsageHint,
          onTap: () => Navigator.of(context).push(
            MaterialPageRoute<void>(
              builder: (_) => StorageUsagePage(clients: widget.clients),
            ),
          ),
        ),
        const SizedBox(height: 14),
        Text(
          l10n.settingsDataLogsSection,
          style: SettingsControlStyles.sectionTitleTextStyle(context),
        ),
        const SizedBox(height: 4),
        Text(
          l10n.settingsDataLogsDescription,
          style: theme.textTheme.bodySmall?.copyWith(
            color: scheme.onSurfaceVariant,
          ),
        ),
        const SizedBox(height: 8),
        FilledButton.tonalIcon(
          onPressed: _busy ? null : _exportDiagnosticLogs,
          style: SettingsControlStyles.sectionFilledButton(),
          icon: _exportingLogs
              ? const M3LoadingIndicator(size: 18)
              : const Icon(Icons.download_outlined, size: 18),
          label: Text(
            _exportingLogs
                ? l10n.settingsDataLogsExporting
                : l10n.settingsDataExportLogs,
          ),
        ),
        const SizedBox(height: 14),
        Text(
          l10n.settingsDataRuntimeSection,
          style: SettingsControlStyles.sectionTitleTextStyle(context),
        ),
        const SizedBox(height: 8),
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
    required this.primary,
    required this.enabled,
    required this.onTap,
  });

  final IconData icon;
  final String title;
  final String? description;
  final bool working;
  final bool primary;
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
    final radius = BorderRadius.circular(widget.primary ? 14 : 11);

    final baseFill = widget.primary
        ? satin.primaryFill
        : satin.trackFill.withValues(alpha: isDark ? 0.58 : 0.74);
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
                    : widget.primary
                    ? satin.primaryBorder
                    : satin.trackBorder.withValues(alpha: 0.46),
                width: 0.85,
              ),
            ),
            padding: widget.primary
                ? const EdgeInsets.all(15)
                : const EdgeInsets.fromLTRB(11, 10, 10, 10),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                Row(
                  children: <Widget>[
                    AnimatedContainer(
                      duration: const Duration(milliseconds: 160),
                      width: widget.primary ? 40 : 30,
                      height: widget.primary ? 40 : 30,
                      decoration: BoxDecoration(
                        color: widget.primary
                            ? scheme.primary
                            : scheme.primary.withValues(
                                alpha: active
                                    ? (isDark ? 0.20 : 0.14)
                                    : (isDark ? 0.12 : 0.09),
                              ),
                        borderRadius: BorderRadius.circular(
                          widget.primary ? 12 : 8.5,
                        ),
                        border: Border.all(
                          color: widget.primary
                              ? scheme.primary
                              : scheme.primary.withValues(
                                  alpha: active ? 0.32 : 0.16,
                                ),
                          width: 0.75,
                        ),
                      ),
                      child: Icon(
                        widget.icon,
                        size: widget.primary ? 22 : 16,
                        color: widget.primary
                            ? scheme.onPrimary
                            : scheme.primary,
                      ),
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
                              fontSize: widget.primary ? 15 : 13,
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
                        offset: _hovered ? const Offset(0.10, 0) : Offset.zero,
                        duration: const Duration(milliseconds: 160),
                        curve: Curves.easeOutCubic,
                        child: Icon(
                          widget.primary
                              ? Icons.arrow_forward_rounded
                              : Icons.chevron_right_rounded,
                          size: 18,
                          color: widget.primary || _hovered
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
    final l10n = context.l10n;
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
    final l10n = context.l10n;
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
    final l10n = context.l10n;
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
      setState(
        () => _errorText = storageDirectorySelectionErrorMessage(l10n, error),
      );
    }
  }

  /// Builds the editable runtime and workspace root dialog.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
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

enum _SnapshotIdentityChoice { rebind, joinSpace, skip }

/// Warns that a snapshot's source device no longer matches this device and lets
/// the user rebind, join the source device space, or restore without changes.
class _SnapshotDeviceMismatchDialog extends StatelessWidget {
  const _SnapshotDeviceMismatchDialog({
    required this.sourceNodeId,
    required this.currentNodeId,
  });

  final String sourceNodeId;
  final String currentNodeId;

  static Future<_SnapshotIdentityChoice?> show({
    required BuildContext context,
    required String sourceNodeId,
    required String currentNodeId,
  }) {
    return showDialog<_SnapshotIdentityChoice>(
      context: context,
      builder: (context) => _SnapshotDeviceMismatchDialog(
        sourceNodeId: sourceNodeId,
        currentNodeId: currentNodeId,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return AlertDialog(
      title: Text(l10n.settingsDataSnapshotDeviceMismatchTitle),
      scrollable: true,
      content: Text(
        l10n.settingsDataSnapshotDeviceMismatchMessage(
          sourceNodeId,
          currentNodeId,
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () =>
              Navigator.of(context).pop(_SnapshotIdentityChoice.skip),
          child: Text(l10n.settingsDataSnapshotDeviceMismatchSkip),
        ),
        TextButton(
          onPressed: () =>
              Navigator.of(context).pop(_SnapshotIdentityChoice.joinSpace),
          child: Text(l10n.settingsDataSnapshotDeviceMismatchJoinSpace),
        ),
        FilledButton(
          onPressed: () =>
              Navigator.of(context).pop(_SnapshotIdentityChoice.rebind),
          child: Text(l10n.settingsDataSnapshotDeviceMismatchRebind),
        ),
      ],
    );
  }
}
