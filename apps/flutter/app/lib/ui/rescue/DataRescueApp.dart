// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit_ui/operit_ui.dart'
    show OperitFontWeight, ThemePreferenceDefaults, buildOperitThemeData;
import '../features/settings/components/SettingsControlStyles.dart';
import '../common/RawSnapshot.dart';
import '../../core/bridge/PlatformCoreProxy.dart';
import '../../core/host/FileSaveService.dart';
import '../../core/logging/DiagnosticArchive.dart';
import '../../core/runtime/RuntimeBootstrapModels.dart';

typedef DataRescueRequest =
    Future<Object?> Function(Map<String, Object?> request);

/// Matches explicit maintenance launch contracts before any business startup work.
bool isDataRescueLaunch({
  required List<String> arguments,
  required String route,
  required Uri uri,
  bool hostRequested = false,
}) {
  return hostRequested ||
      arguments.any((argument) => argument == '--data-rescue') ||
      route == '/data-rescue' ||
      uri.queryParameters['mode'] == 'data-rescue';
}

/// Uses the app's default colors and typography without reading any identity data.
ThemeData _rescueTheme(Brightness brightness) {
  final colors = ColorScheme.fromSeed(
    seedColor: const Color(0xff3b82f6),
    brightness: brightness,
  );
  return buildOperitThemeData(
    colors,
    ThemePreferenceDefaults.snapshot,
    fontFamily: 'HarmonyOS Sans SC',
    fontFamilyFallback: const [],
  ).copyWith(scaffoldBackgroundColor: colors.surface);
}

/// Runs a standalone Flutter interface without application services or plugin scripts.
class DataRescueApp extends StatelessWidget {
  /// Creates the standalone maintenance app with an injectable offline request boundary.
  const DataRescueApp({
    super.key,
    this.request,
    this.startupError,
    this.canStopNormalProcess = false,
    this.canManageFiles = false,
    this.canMoveSelectedFile = false,
  });
  final DataRescueRequest? request;
  final String? startupError;
  final bool canStopNormalProcess;
  final bool canManageFiles;
  final bool canMoveSelectedFile;

  /// Builds only framework widgets and a fixed theme independent of user preferences.
  @override
  Widget build(BuildContext context) => MaterialApp(
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    supportedLocales: AppLocalizations.supportedLocales,
    locale: UserPreferencesManager.resolvedAppLocale,
    title: AppLocalizationContext.current.uiDataRescueAppTitle,
    debugShowCheckedModeBanner: false,
    theme: _rescueTheme(Brightness.light),
    darkTheme: _rescueTheme(Brightness.dark),
    home: _DataRescueScreen(
      request: request ?? platformCoreProxy.dataRescue,
      startupError: startupError,
      canStopNormalProcess: canStopNormalProcess,
      canManageFiles: canManageFiles,
      canMoveSelectedFile: canMoveSelectedFile,
    ),
  );
}

class _DataRescueScreen extends StatefulWidget {
  /// Receives the independent Host request function without acquiring any business dependency.
  const _DataRescueScreen({
    required this.request,
    required this.startupError,
    required this.canStopNormalProcess,
    required this.canManageFiles,
    required this.canMoveSelectedFile,
  });
  final DataRescueRequest request;
  final String? startupError;
  final bool canStopNormalProcess;
  final bool canManageFiles;
  final bool canMoveSelectedFile;

  /// Creates the maintenance state owned by this standalone launch.
  @override
  State<_DataRescueScreen> createState() => _DataRescueScreenState();
}

class _DataRescueScreenState extends State<_DataRescueScreen> {
  Map<String, Object?>? _startup;
  final _identities = <String, String>{};
  String? _identityId;
  bool _startupChanged = false;
  Map<String, Object?>? _storage;
  String? _storageError;

  /// Identifies the selected owner even when two identities share a display name.
  String _identityLabel(String id) {
    final name = _identities[id]!;
    return name.isEmpty ? id : '$name\n$id';
  }

  String? _archiveId;
  String? _error;
  String _status = AppLocalizationContext.current.uiDataRescueAppMessage;
  List<Map>? _plugins;
  String _query = '';
  final _homeScroll = ScrollController();
  bool _busy = true;
  bool _configured = false;
  bool _closed = false;
  double? _progress;
  String? _progressDetail;

  /// Acquires exclusive storage access without initializing Core.
  @override
  void initState() {
    super.initState();
    unawaited(_open());
  }

  /// Releases the maintenance session when its owning screen leaves the widget tree.
  @override
  void dispose() {
    _homeScroll.dispose();
    unawaited(_releaseMaintenance());
    super.dispose();
  }

  /// Closes Host access after accepted work finishes and reports any resource-release failure.
  Future<void> _releaseMaintenance() async {
    if (_closed) return;
    _closed = true;
    try {
      await widget.request({'operation': 'close'});
    } catch (error, stackTrace) {
      FlutterError.reportError(
        FlutterErrorDetails(
          exception: error,
          stack: stackTrace,
          library: 'data rescue',
          context: ErrorDescription('while closing the maintenance session'),
        ),
      );
    }
  }

  /// Validates a structured response at the independent maintenance boundary.
  Future<Map<String, Object?>> _map(Map<String, Object?> request) async =>
      Map<String, Object?>.from((await widget.request(request))! as Map);

  /// Displays measured stage counters without inventing an overall percentage.
  void _showProgress(Map<String, Object?> progress) {
    final phases = <String, String>{
      'scan': AppLocalizationContext.current.uiDataRescueAppShowProgress,
      'export': AppLocalizationContext.current.uiDataRescueAppShowProgress2,
      'finalizeExport':
          AppLocalizationContext.current.uiDataRescueAppShowProgress3,
      'readManifest':
          AppLocalizationContext.current.uiDataRescueAppShowProgress4,
      'verifyArchive':
          AppLocalizationContext.current.uiDataRescueAppShowProgress5,
      'prepareRestore':
          AppLocalizationContext.current.uiDataRescueAppShowProgress6,
      'restore': AppLocalizationContext.current.uiDataRescueAppShowProgress7,
      'verifyRestored':
          AppLocalizationContext.current.uiDataRescueAppShowProgress8,
      'publish': AppLocalizationContext.current.uiDataRescueAppShowProgress9,
      'retain': AppLocalizationContext.current.uiDataRescueAppShowProgress10,
      'save': AppLocalizationContext.current.uiDataRescueAppShowProgress11,
      'readSource':
          AppLocalizationContext.current.uiDataRescueAppShowProgress12,
      'decodeRecord':
          AppLocalizationContext.current.uiDataRescueAppShowProgress13,
      'snapshotBytes':
          AppLocalizationContext.current.uiDataRescueAppShowProgress14,
      'snapshotRuntime':
          AppLocalizationContext.current.uiDataRescueAppShowProgress15,
      'snapshotDatabase':
          AppLocalizationContext.current.uiDataRescueAppShowProgress16,
      'validateBrowser':
          AppLocalizationContext.current.uiDataRescueAppShowProgress17,
      'publishDatabase':
          AppLocalizationContext.current.uiDataRescueAppShowProgress18,
      'publishSettings':
          AppLocalizationContext.current.uiDataRescueAppShowProgress19,
    };
    final phase = progress['phase']! as String;
    final label = phases[phase];
    if (label == null) {
      throw StateError('Unknown rescue progress phase: $phase');
    }
    final completed = (progress['completed']! as num).toInt();
    final total = (progress['total'] as num?)?.toInt();
    if (completed < 0 || (total != null && (total < completed || total < 0))) {
      throw StateError('Invalid rescue progress counter');
    }
    final unit = switch (progress['unit']) {
      'bytes' => AppLocalizationContext.current.uiDataRescueAppShowProgress20,
      'files' => AppLocalizationContext.current.uiDataRescueAppShowProgress21,
      'items' => AppLocalizationContext.current.uiDataRescueAppShowProgress22,
      _ => throw StateError('Unknown rescue progress unit'),
    };
    if (!mounted) return;
    setState(() {
      _status = label;
      _progress = total == null
          ? null
          : total == 0
          ? 1
          : completed / total;
      _progressDetail = total == null
          ? AppLocalizationContext.current.uiDataRescueAppShowProgress23(
              (completed).toString(),
              (unit).toString(),
            )
          : '$completed / $total $unit（${((_progress!) * 100).toStringAsFixed(1)}%）';
    });
  }

  /// Polls a Host-owned task while the platform executes its storage work independently.
  Future<Object?> _task(Map<String, Object?> request) async {
    final started = await _map({
      'operation': 'start',
      'request': {
        if (_identityId != null) 'identityId': _identityId,
        ...request,
      },
    });
    while (true) {
      final response = await _map({
        'operation': 'poll',
        'jobId': started['jobId'],
      });
      final progress = response['progress'];
      if (progress != null) {
        _showProgress(Map<String, Object?>.from(progress as Map));
      }
      if (response['done'] == true) return response['value'];
      await Future<void>.delayed(const Duration(milliseconds: 80));
    }
  }

  /// Requires an object result for operations that return an archive or storage description.
  Future<Map<String, Object?>> _taskMap(Map<String, Object?> request) async =>
      Map<String, Object?>.from((await _task(request))! as Map);

  /// Prepares Host-owned data locations without exposing storage paths to the user.
  Future<void> _open({bool stopNormalProcess = false}) async {
    await _run(AppLocalizationContext.current.uiDataRescueAppOpen, () async {
      if (_startup != null) {
        await widget.request({'operation': 'close'});
        _startup = null;
        _configured = false;
        _archiveId = null;
        _identities.clear();
        _identityId = null;
      }
      if (stopNormalProcess) {
        await widget.request({'operation': 'stopNormalProcess'});
      }
      final startup = await _map({'operation': 'open'});
      _startup = startup;
      final description = await _taskMap({
        'operation': 'configureAutomatic',
        'scope': 'identity',
      });
      _loadIdentities(description);
      final pending = description['commitPending'] == true;
      if (pending && _identityId == null)
        throw StateError(context.l10n.rescueNoIdentity);
      _startup = {...startup, ...description};
      _configured = true;
      await _readStorage();
      _status = _startup?['commitPending'] == true
          ? AppLocalizationContext.current.rescueImportPending
          : _identities.isEmpty
          ? AppLocalizationContext.current.rescueNoIdentity
          : _identityId == null
          ? AppLocalizationContext.current.rescueSelectIdentity
          : AppLocalizationContext.current.uiDataRescueAppOpen2;
    });
  }

  /// Requests the platform-owned normal process stop action before retrying the exclusive lease.
  Future<void> _stopNormalProcess() => _open(stopNormalProcess: true);

  /// Opens Host-provided file management even when automatic rescue configuration failed.
  Future<void> _manageFiles() async {
    await _run(
      AppLocalizationContext.current.uiDataRescueAppManageFiles,
      () async {
        await widget.request({'operation': 'manageFiles'});
        _status = AppLocalizationContext.current.uiDataRescueAppManageFiles2;
      },
    );
  }

  /// Runs a user-requested operation and displays its concrete diagnostic on failure.
  Future<void> _run(String status, Future<void> Function() action) async {
    if (!mounted) return;
    // Keep the status card visible when actions change the height of the tool list.
    if (_homeScroll.hasClients) _homeScroll.jumpTo(0);
    setState(() {
      _busy = true;
      _error = null;
      _status = status;
      _progress = null;
      _progressDetail = null;
    });
    try {
      await action();
    } catch (error) {
      var diagnostic = '$error';
      if (_configured && !_closed && _identityId != null) {
        try {
          final description = await _map({
            'operation': 'describe',
            'identityId': _identityId,
          });
          _startup = {
            ...?_startup,
            'commitPending': description['commitPending'] == true,
          };
        } catch (descriptionError) {
          diagnostic = AppLocalizationContext.current.uiDataRescueAppRun(
            (diagnostic).toString(),
            (descriptionError).toString(),
          );
        }
      }
      if (mounted) {
        setState(() {
          _status = AppLocalizationContext.current.uiDataRescueAppRun2;
          _error = diagnostic;
        });
      }
    } finally {
      if (mounted) {
        setState(() {
          _busy = false;
          _progress = null;
          _progressDetail = null;
        });
      }
    }
  }

  /// Collects offline logs and startup errors even if normal initialization failed.
  Future<void> _exportLogs() async {
    final l = AppLocalizationContext.current;
    final failure = _error;
    await _run(l.settingsDataLogsExporting, () async {
      final logs = <String, String>{
        if (widget.startupError != null) 'startup.log': widget.startupError!,
        if (failure != null) 'rescue.log': failure,
      };
      final errors = <String, String>{};
      if (_configured && _identityId != null) {
        try {
          final data = await _taskMap({'operation': 'diagnosticLogs'});
          for (final source in ['core', 'client']) {
            if (data[source] case final String text) logs['$source.log'] = text;
            if (data['${source}Error'] case final String error)
              errors[source] = error;
          }
        } catch (error) {
          errors['logs'] = '$error';
        }
      } else {
        errors['logs'] = 'No runtime identity selected';
      }
      if (!mounted) return;
      final saved = await saveDiagnosticArchive(logs: logs, errors: errors);
      _status = saved == null
          ? l.uiDataRescueAppExport2
          : saved.partial
          ? l.settingsDataLogsExportPartial(saved.path)
          : l.savedTo(saved.path);
      _error = failure;
    });
  }

  /// Saves a streamed, portable archive using the registered system file picker.
  Future<void> _export() async {
    await _run(AppLocalizationContext.current.uiDataRescueAppExport, () async {
      await _readStorage();
      if (_shortfall > 0) {
        _status =
            '${AppLocalizationContext.current.rescueStorageShort} ${_size(_shortfall)}';
        return;
      }
      Map<String, Object?>? archive;
      final name = rawSnapshotSuggestedName();
      try {
        final saved = await FileSaveService.saveGeneratedFileWithProgress(
          onChooseDestination: () {
            if (!mounted) return;
            setState(() {
              _status = AppLocalizationContext
                  .current
                  .uiDataRescueAppOnChooseDestination;
              _progress = null;
              _progressDetail = null;
            });
          },
          generate: () async {
            archive = await _taskMap({'operation': 'export'});
            return XFile(
              archive!['fileReference']! as String,
              name: name,
              mimeType: 'application/zip',
              length: archive!['byteLength']! as int,
            );
          },
          write: (file, destination) async {
            await _task({
              'operation': 'saveArchive',
              'archiveId': archive!['archiveId'],
              'destination': destination,
            });
          },
          onProgress: (completed, total) => _showProgress({
            'phase': 'save',
            'completed': completed,
            'total': total,
            'unit': 'bytes',
          }),
          name: name,
          acceptedTypeGroups: const [rawSnapshotFileTypeGroup],
        );
        _status = saved == null
            ? AppLocalizationContext.current.uiDataRescueAppExport2
            : AppLocalizationContext.current.uiDataRescueAppExport3(
                (saved).toString(),
              );
      } finally {
        final id = archive?['archiveId'];
        if (id != null) {
          await widget.request({
            'operation': 'discardArchive',
            'identityId': _identityId,
            'archiveId': id,
          });
          await _readStorage();
        }
      }
    });
  }

  /// Streams bounded ranges for hosts that receive file contents through the bridge.
  Future<void> _uploadChunks(XFile file, int length) async {
    var sent = 0;
    for (var start = 0; start < length; start += 1024 * 1024) {
      final end = (start + 1024 * 1024).clamp(0, length);
      var received = 0;
      await for (final chunk in file.openRead(start, end)) {
        if (received + chunk.length > end - start) {
          throw StateError('Selected backup exceeded its requested read range');
        }
        for (var offset = 0; offset < chunk.length; offset += 65536) {
          final limit = (offset + 65536).clamp(0, chunk.length);
          final bytes = Uint8List.sublistView(chunk, offset, limit);
          await widget.request({
            'operation': 'uploadChunk',
            'identityId': _identityId,
            'archiveId': _archiveId,
            'bytes': base64Encode(bytes),
          });
          received += bytes.length;
          sent += bytes.length;
          if (mounted) {
            setState(() {
              _status = AppLocalizationContext.current.uiDataRescueAppInspect3;
              _progress = sent / length;
              _progressDetail = AppLocalizationContext.current
                  .uiDataRescueAppInspect4(
                    (sent).toString(),
                    (length).toString(),
                    ((_progress! * 100).toStringAsFixed(1)).toString(),
                  );
            });
          }
        }
      }
      if (received != end - start) {
        throw StateError('Selected backup was truncated while reading');
      }
    }
  }

  /// Stages the selection and verifies every payload before enabling import.
  Future<void> _inspect() async {
    await _run(AppLocalizationContext.current.uiDataRescueAppInspect, () async {
      final picker = FileSelectorPlatform.instance;
      final file = await picker.openFileWithProgress(
        onProgress: (completed, total) => _showProgress({
          'phase': 'readSource',
          'completed': completed,
          'total': total,
          'unit': 'bytes',
        }),
        acceptedTypeGroups: const [rawSnapshotFileTypeGroup],
      );
      if (file == null) {
        _status = AppLocalizationContext.current.uiDataRescueAppInspect2;
        return;
      }
      final int length;
      try {
        length = await file.length();
        final upload = await _map({
          'operation': 'beginUpload',
          'identityId': _identityId,
          'byteLength': length,
        });
        _archiveId = upload['archiveId']! as String;
        if (widget.canMoveSelectedFile) {
          await widget.request({
            'operation': 'moveSelectedFile',
            'identityId': _identityId,
            'archiveId': _archiveId,
            'path': file.path,
          });
        } else {
          await _uploadChunks(file, length);
        }
        await widget.request({
          'operation': 'sealUpload',
          'identityId': _identityId,
          'archiveId': _archiveId,
        });
      } catch (_) {
        await _discardArchive();
        rethrow;
      } finally {
        await picker.releaseFile(file);
      }
      if (mounted) {
        setState(() {
          _status = AppLocalizationContext.current.uiDataRescueAppInspect5;
          _progress = null;
        });
      }
      try {
        final manifest = await _taskMap({
          'operation': 'inspect',
          'archiveId': _archiveId,
        });
        if (!mounted) return;
        final l = context.l10n;
        setState(() {
          _status = l.uiDataRescueAppInspect6;
          _progress = 1;
          _progressDetail = null;
        });
        final accepted = await confirmRawSnapshotRestore(
          context: context,
          identity: _identityLabel(_identityId!),
          version: manifest['version'] as int,
          fileCount: (manifest['files'] as List)
              .where((file) => file['path'] != 'system/host-secrets.json')
              .length,
          createdAt: (manifest['metadata'] as Map)['createdAt'] as int,
          byteCount: length,
        );
        if (accepted != true || !mounted) {
          _status = l.uiDataRescueAppInspect2;
          return;
        }
        setState(() {
          _status = l.uiDataRescueAppRestore;
          _progress = null;
        });
        await _changeImport({'operation': 'restore', 'archiveId': _archiveId});
        _status = l.rescueSnapshotRestored;
      } finally {
        await _discardArchive();
      }
    });
  }

  /// Selects a verified identity without copying or replacing the database.
  Future<void> _recoverIdentity(String id, String label) async {
    final l10n = context.l10n;
    final accepted = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(l10n.confirmRecoverIdentity),
        content: Text('$label\n\n${l10n.recoverIdentityDescription}'),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(l10n.recoverIdentity),
          ),
        ],
      ),
    );
    if (accepted != true || !mounted) return;
    await _run(l10n.recoverIdentity, () async {
      await _task({'operation': 'recoverIdentity', 'identityId': id});
      await widget.request({'operation': 'close'});
      _closed = true;
      _status = l10n.recoverIdentityDone;
    });
  }

  /// Keeps the offline selection distinct from the identity used at the next launch.
  void _loadIdentities(Map<String, Object?> description) {
    _identities.clear();
    for (final item in (description['identities'] as List).cast<Map>()) {
      _identities[item['id'] as String] = item['name'] as String;
    }
    final target =
        description[description['commitPending'] == true
                ? 'pendingIdentityId'
                : 'activeIdentityId']
            as String?;
    _identityId = _identities.containsKey(target) ? target : null;
  }

  /// Updates only the startup registry while the normal runtime is offline.
  Future<void> _changeIdentity(Map<String, Object?> request) async {
    final l = context.l10n;
    await _run(l.runtimeIdentityManage, () async {
      final catalog = await _taskMap(request);
      _loadIdentities(catalog);
      _startup = {...?_startup, ...catalog};
      if (request['operation'] != 'deleteIdentity') _startupChanged = true;
      _status = l.rescueIdentitySaved;
      await _readStorage();
    });
  }

  /// Creates a fresh startup identity even when no existing database can open.
  Future<void> _createIdentity() async {
    final l = context.l10n;
    var name = '';
    final accepted = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(l.runtimeIdentityCreateTitle),
        content: TextField(
          autofocus: true,
          maxLength: 80,
          decoration: InputDecoration(labelText: l.runtimeIdentityName),
          onChanged: (value) => name = value,
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(l.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(l.rescueCreateAndSwitch),
          ),
        ],
      ),
    );
    if (accepted != true || !mounted) return;
    await _changeIdentity({
      'operation': 'createIdentity',
      'identity': RuntimeIdentity.create(name).toJson(),
    });
  }

  /// Requires confirmation before changing startup ownership or removing a registration.
  Future<void> _confirmIdentity(String id, {required bool remove}) async {
    final l = context.l10n;
    final label = _identityLabel(id);
    final accepted = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(
          remove
              ? l.runtimeIdentityDeleteTitle(label)
              : l.runtimeIdentitySwitchTitle(label),
        ),
        content: Text(
          remove ? l.runtimeIdentityDeleteDescription : l.rescueSwitchOnRestart,
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(l.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(remove ? l.delete : l.runtimeIdentitySwitchConfirm),
          ),
        ],
      ),
    );
    if (accepted != true || !mounted) return;
    await _changeIdentity({
      'operation': remove ? 'deleteIdentity' : 'switchIdentity',
      'identityId': id,
    });
  }

  /// Selects a maintenance target without changing the application's active identity.
  Widget _identitySelector() {
    final l = context.l10n;
    final selected = _identityId;
    final active = _startup?['activeIdentityId'];
    return _section(
      children: [
        DropdownButtonHideUnderline(
          child: DropdownButton<String>(
            value: _identityId,
            isExpanded: true,
            itemHeight: null,
            hint: Text(l.rescueSelectIdentity),
            icon: const Icon(Icons.unfold_more_rounded),
            onChanged: _busy
                ? null
                : (id) => _run(l.uiDataRescueAppOpen2, () async {
                    _identityId = id;
                    await _readStorage();
                  }),
            items: [
              for (final id in _identities.keys)
                DropdownMenuItem(
                  value: id,
                  child: Row(
                    children: [
                      _toolIcon(
                        Icons.person_outline_rounded,
                        Theme.of(context).colorScheme.primary,
                      ),
                      const SizedBox(width: 12),
                      Expanded(
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          crossAxisAlignment: CrossAxisAlignment.start,
                          children: [
                            Text(
                              id == active
                                  ? '${l.rescueIdentity} · ${l.runtimeIdentityCurrent}'
                                  : l.rescueIdentity,
                              style: Theme.of(context).textTheme.labelSmall
                                  ?.copyWith(
                                    color: Theme.of(
                                      context,
                                    ).colorScheme.primary,
                                  ),
                            ),
                            Text(
                              _identityLabel(id),
                              maxLines: 2,
                              overflow: TextOverflow.ellipsis,
                              style: Theme.of(context).textTheme.titleSmall,
                            ),
                          ],
                        ),
                      ),
                    ],
                  ),
                ),
            ],
          ),
        ),
        Wrap(
          spacing: 8,
          children: [
            TextButton.icon(
              onPressed: _busy ? null : _createIdentity,
              icon: const Icon(Icons.person_add_alt_1_outlined),
              label: Text(l.runtimeIdentityCreate),
            ),
            if (selected != null && selected != active) ...[
              TextButton.icon(
                onPressed: _busy
                    ? null
                    : () => _confirmIdentity(selected, remove: false),
                icon: const Icon(Icons.switch_account_outlined),
                label: Text(l.runtimeIdentitySwitchConfirm),
              ),
              TextButton.icon(
                onPressed: _busy
                    ? null
                    : () => _confirmIdentity(selected, remove: true),
                style: TextButton.styleFrom(
                  foregroundColor: Theme.of(context).colorScheme.error,
                ),
                icon: const Icon(Icons.person_remove_outlined),
                label: Text(l.runtimeIdentityDelete),
              ),
            ],
          ],
        ),
      ],
    );
  }

  /// Shows the exact directory identity and read-only database statistics before selection.
  Widget _identityTile(Map identity) {
    final id = identity['id'] as String;
    final name = identity['name'] as String?;
    final label = name == null || name.isEmpty ? id : '$name\n$id';
    final error = identity['error'] as String?;
    final size = identity['databaseBytes'] as int?;
    final t = Theme.of(context);
    final named = name != null && name.isNotEmpty;
    return ListTile(
      contentPadding: EdgeInsets.zero,
      leading: _toolIcon(
        error == null
            ? Icons.person_outline_rounded
            : Icons.warning_amber_rounded,
        error == null ? t.colorScheme.primary : t.colorScheme.error,
      ),
      title: Text(
        named ? name : id,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: t.textTheme.titleSmall,
      ),
      subtitle: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          if (named)
            Text(
              id,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: t.textTheme.bodySmall?.copyWith(
                color: t.colorScheme.onSurfaceVariant,
              ),
            ),
          Text(
            error ??
                context.l10n.recoverIdentityStats(
                  identity['chatCount'] as int,
                  (size! / (1024 * 1024)).toStringAsFixed(2),
                ),
            style: t.textTheme.bodySmall?.copyWith(
              color: error == null
                  ? t.colorScheme.primary
                  : t.colorScheme.error,
            ),
          ),
        ],
      ),
      trailing: error == null ? const Icon(Icons.chevron_right) : null,
      enabled: !_busy && error == null,
      onTap: () => _recoverIdentity(id, label),
    );
  }

  /// Keeps storage failures separate from the result of an import or recovery.
  Future<void> _readStorage() async {
    _storage = null;
    _storageError = null;
    if (_startup?['rescueStorage'] != true || _identityId == null) return;
    try {
      _storage = await _taskMap({'operation': 'rescueStorage'});
    } catch (error) {
      _storageError = '$error';
    }
  }

  /// Refreshes the disk figures even after a partially completed operation.
  Future<void> _changeImport(Map<String, Object?> request) async {
    try {
      await _task(request);
    } finally {
      await _readStorage();
    }
  }

  /// Formats logical file sizes and volume capacity with binary units.
  String _size(int bytes) {
    const units = ['B', 'KiB', 'MiB', 'GiB', 'TiB'];
    var value = bytes.toDouble();
    var unit = 0;
    while (value >= 1024 && unit < units.length - 1) {
      value /= 1024;
      unit++;
    }
    return '${value.toStringAsFixed(unit == 0 ? 0 : 1)} ${units[unit]}';
  }

  /// Compares the uncompressed snapshot estimate with space on the staging volume.
  int get _shortfall {
    final estimate = _storage?['backupBytes'] as int?;
    if (estimate == null) return 0;
    return estimate - (_storage!['availableBytes'] as int);
  }

  /// Shows app usage separately from the selected identity's export estimate.
  Widget _storageCard(bool pending) {
    final l = context.l10n;
    final report = _storage;
    final estimate = report?['backupBytes'] as int?;
    final t = Theme.of(context);
    return _section(
      title: l.rescueStorageTitle,
      icon: Icons.storage_rounded,
      children: [
        if (report != null) ...[
          for (final (label, bytes) in [
            (l.rescueStorageUsed, report['usedBytes'] as int),
            (l.rescueStorageFree, report['availableBytes'] as int),
            if (!pending && estimate != null)
              (l.rescueStorageEstimate, estimate),
          ])
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 3),
              child: Row(
                children: [
                  Expanded(child: Text(label)),
                  const SizedBox(width: 8),
                  Text(_size(bytes)),
                ],
              ),
            ),
          if (!pending && estimate != null) ...[
            const SizedBox(height: 4),
            Text(
              '${l.rescueStorageSameDisk} ${_size(estimate * 2)}',
              style: t.textTheme.bodySmall,
            ),
            if (_shortfall > 0)
              Text(
                '${l.rescueStorageShort} ${_size(_shortfall)}',
                style: TextStyle(color: t.colorScheme.error),
              ),
          ],
        ] else
          Text('${l.rescueStorageFailed}\n$_storageError'),
        if (_shortfall > 0 || report == null)
          TextButton.icon(
            onPressed: _busy ? null : () => _run(_status, _readStorage),
            icon: const Icon(Icons.refresh),
            label: Text(
              MaterialLocalizations.of(context).refreshIndicatorSemanticLabel,
            ),
          ),
      ],
    );
  }

  /// Explicitly completes an interrupted Host publication while normal startup stays blocked.
  Future<void> _resume() async {
    await _run(AppLocalizationContext.current.uiDataRescueAppResume, () async {
      await _changeImport({'operation': 'resumeRestore'});
      _startup = {...?_startup, 'commitPending': false};
      _status = AppLocalizationContext.current.uiDataRescueAppResume2(
        _identityLabel(_identityId!),
      );
    });
  }

  /// Abandons the interrupted import after explicit confirmation and restores pre-import data.
  Future<void> _abort() async {
    final accepted = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(AppLocalizationContext.current.uiDataRescueAppAbortTitle),
        content: Text(
          AppLocalizationContext.current.uiDataRescueAppAbortContent,
        ),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(AppLocalizationContext.current.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(
              AppLocalizationContext.current.uiDataRescueAppAbortConfirm,
            ),
          ),
        ],
      ),
    );
    if (accepted != true || !mounted) return;
    await _run(AppLocalizationContext.current.uiDataRescueAppAbort, () async {
      await _changeImport({'operation': 'abortRestore'});
      _startup = {...?_startup, 'commitPending': false};
      _status = AppLocalizationContext.current.uiDataRescueAppAbort2;
    });
  }

  /// Releases a staged archive owned by this interface before replacing its selection.
  Future<void> _discardArchive() async {
    final id = _archiveId;
    if (id == null) return;
    await widget.request({
      'operation': 'discardArchive',
      'identityId': _identityId,
      'archiveId': id,
    });
    _archiveId = null;
  }

  /// Closes maintenance access without entering normal application initialization.
  Future<void> _close() async {
    await _run(AppLocalizationContext.current.uiDataRescueAppClose, () async {
      await _discardArchive();
      await widget.request({'operation': 'close'});
      _closed = true;
      _status = AppLocalizationContext.current.uiDataRescueAppClose2;
    });
  }

  /// Reads or edits activation records without starting the application package manager.
  Future<void> _managePlugins({String? id, bool? enabled}) async {
    final l = context.l10n;
    await _run(
      id == null ? l.rescuePluginReading : l.rescuePluginSaving,
      () async {
        final response = await _taskMap(
          id == null
              ? {'operation': 'listRescuePlugins'}
              : {'operation': 'setRescuePlugin', 'id': id, 'enabled': enabled},
        );
        _plugins = (response['plugins'] as List).cast<Map>();
        _status = id == null ? l.rescuePluginHint : l.rescuePluginSaved;
      },
    );
  }

  /// Leaves the offline plugin list and clears its filter.
  void _showHome() {
    setState(() {
      _plugins = null;
      _query = '';
      if (_error == null && _status == context.l10n.rescuePluginHint) {
        _status = context.l10n.uiDataRescueAppOpen2;
      }
    });
  }

  /// Keeps package ids readable and distinguishes inherited defaults from explicit settings.
  Widget _pluginRow(Map plugin) {
    final l = context.l10n;
    final id = plugin['id'] as String;
    final enabled = plugin['enabled'] as bool?;
    final details = [
      if (plugin['builtin'] == true) l.rescueBuiltin,
      plugin['scope'] == 'space' ? l.rescueSpace : l.rescueDevice,
      if (enabled == null) l.rescueDefault,
    ];
    return MergeSemantics(
      child: ListTile(
        enabled: !_busy,
        contentPadding: EdgeInsets.zero,
        title: Text(id, style: Theme.of(context).textTheme.titleSmall),
        subtitle: Text(
          details.join(' · '),
          style: Theme.of(context).textTheme.bodySmall,
        ),
        trailing: enabled == null
            ? OutlinedButton(
                onPressed: _busy
                    ? null
                    : () => _managePlugins(id: id, enabled: false),
                child: Text(l.rescueDisable),
              )
            : Switch(
                value: enabled,
                onChanged: _busy
                    ? null
                    : (value) => _managePlugins(id: id, enabled: value),
              ),
      ),
    );
  }

  /// Filters locally so typing cannot execute a Host operation.
  Widget _pluginList(List<Map> plugins) {
    final l = context.l10n;
    final filtered = plugins
        .where((p) => (p['id'] as String).toLowerCase().contains(_query))
        .toList();
    return ListView(
      key: const ValueKey('plugins'),
      padding: const EdgeInsets.fromLTRB(16, 8, 16, 32),
      children: [
        _statusCard(),
        Padding(
          padding: const EdgeInsets.only(bottom: 12),
          child: Text(
            _identityLabel(_identityId!),
            maxLines: 2,
            overflow: TextOverflow.ellipsis,
            style: Theme.of(context).textTheme.titleSmall,
          ),
        ),
        if (plugins.isNotEmpty) ...[
          TextField(
            decoration: InputDecoration(
              prefixIcon: const Icon(Icons.search_rounded),
              hintText: l.rescueSearch,
            ),
            onChanged: (value) =>
                setState(() => _query = value.trim().toLowerCase()),
          ),
          const SizedBox(height: 12),
        ],
        if (filtered.isEmpty)
          Center(
            child: Text(
              plugins.isEmpty ? l.rescuePluginEmpty : l.rescueNoMatch,
            ),
          ),
        if (filtered.isNotEmpty)
          _section(
            children: [for (final plugin in filtered) _pluginRow(plugin)],
          ),
      ],
    );
  }

  /// Groups related controls using the settings page surface, spacing and type scale.
  Widget _section({
    String? title,
    IconData? icon,
    Color? color,
    required List<Widget> children,
  }) {
    final c = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsets.only(bottom: 12),
      child: Material(
        color: color ?? c.surfaceContainerHighest.withValues(alpha: .36),
        shape: RoundedRectangleBorder(
          borderRadius: BorderRadius.circular(12),
          side: BorderSide(color: c.outlineVariant.withValues(alpha: .18)),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              if (title != null) ...[
                Row(
                  children: [
                    Icon(icon, color: c.primary, size: 21),
                    const SizedBox(width: 10),
                    Expanded(
                      child: Text(
                        title,
                        style: SettingsControlStyles.sectionTitleTextStyle(
                          context,
                        ),
                      ),
                    ),
                  ],
                ),
                const SizedBox(height: 10),
              ],
              ...children,
            ],
          ),
        ),
      ),
    );
  }

  /// Keeps diagnostic text, measured progress and recovery actions together.
  Widget _statusCard() {
    final l = context.l10n;
    final c = Theme.of(context).colorScheme;
    final pending = _startup?['commitPending'] == true;
    return _section(
      color: _error != null
          ? c.errorContainer.withValues(alpha: .55)
          : c.primaryContainer.withValues(alpha: .45),
      children: [
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Icon(
              _error != null
                  ? Icons.error_outline_rounded
                  : _busy
                  ? Icons.sync_rounded
                  : pending
                  ? Icons.pending_actions_rounded
                  : _status == l.uiDataRescueAppOpen2 ||
                        _status == l.rescuePluginSaved
                  ? Icons.check_circle_rounded
                  : Icons.info_outline_rounded,
              size: 20,
              color: _error != null ? c.error : c.primary,
            ),
            const SizedBox(width: 10),
            Expanded(
              child: SelectableText(
                _status,
                style: Theme.of(context).textTheme.bodyMedium,
              ),
            ),
          ],
        ),
        if (_busy) ...[
          const SizedBox(height: 12),
          LinearProgressIndicator(
            value: _progress,
            semanticsLabel: l.uiDataRescueAppSemanticsLabel,
          ),
          if (_progressDetail != null) ...[
            const SizedBox(height: 8),
            Text(
              _progressDetail!,
              semanticsLabel: l.uiDataRescueAppSemanticsLabel2,
            ),
          ],
        ],
        if (_error != null) ...[
          const SizedBox(height: 8),
          SelectableText(
            _error!,
            style: Theme.of(
              context,
            ).textTheme.bodySmall?.copyWith(color: c.error),
          ),
        ],
        if (!_configured && !_closed && !_busy) ...[
          const SizedBox(height: 12),
          Wrap(
            spacing: 8,
            runSpacing: 6,
            children: [
              FilledButton(
                onPressed: _open,
                child: Text(l.uiDataRescueAppChild2),
              ),
              if (widget.canStopNormalProcess)
                OutlinedButton(
                  onPressed: _stopNormalProcess,
                  child: Text(l.uiDataRescueAppChild3),
                ),
            ],
          ),
        ],
        if (_configured && !_closed && pending) ...[
          const SizedBox(height: 10),
          Text(
            _identityLabel(_identityId!),
            style: Theme.of(context).textTheme.titleSmall,
          ),
          FilledButton.icon(
            onPressed: _busy ? null : _resume,
            icon: const Icon(Icons.restore_rounded),
            label: Text(l.uiDataRescueAppChild),
          ),
          const SizedBox(height: 8),
          OutlinedButton.icon(
            onPressed: _busy ? null : _abort,
            icon: const Icon(Icons.settings_backup_restore),
            label: Text(l.uiDataRescueAppAbortLabel),
          ),
        ],
      ],
    );
  }

  /// Associates each backup precaution with its action and adapts to the available width.
  Widget _backup(bool ready) {
    final l = context.l10n;
    final t = Theme.of(context);
    final detail = t.textTheme.bodySmall?.copyWith(
      color: t.colorScheme.onSurfaceVariant,
      height: 1.5,
    );
    return _section(
      title: l.settingsDataSnapshotBackupTitle,
      icon: Icons.backup_outlined,
      children: [
        LayoutBuilder(
          builder: (context, constraints) {
            final width = constraints.maxWidth >= 540
                ? (constraints.maxWidth - 20) / 2
                : constraints.maxWidth;
            return Wrap(
              spacing: 20,
              runSpacing: 12,
              children: [
                SizedBox(
                  width: width,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      FilledButton.icon(
                        onPressed: ready && _shortfall <= 0 ? _export : null,
                        icon: const Icon(Icons.upload_file_outlined),
                        label: Text(l.settingsDataExportRawSnapshot),
                      ),
                      const SizedBox(height: 6),
                      Text(l.uiDataRescueAppChildren2, style: detail),
                    ],
                  ),
                ),
                SizedBox(
                  width: width,
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.stretch,
                    children: [
                      OutlinedButton.icon(
                        onPressed: ready ? _inspect : null,
                        icon: const Icon(Icons.folder_zip_outlined),
                        label: Text(l.settingsDataImportRawSnapshot),
                      ),
                      const SizedBox(height: 6),
                      Text(l.rescueSnapshotHint, style: detail),
                    ],
                  ),
                ),
              ],
            );
          },
        ),
      ],
    );
  }

  /// Uses tonal icons to align the offline tools with the settings list.
  Widget _toolIcon(IconData icon, Color color) => Container(
    width: 40,
    height: 40,
    alignment: Alignment.center,
    decoration: BoxDecoration(
      color: color.withValues(alpha: .10),
      borderRadius: BorderRadius.circular(12),
    ),
    child: Icon(icon, size: 22, color: color),
  );

  /// Gives each maintenance tool the same touch target and text hierarchy.
  Widget _tool({
    required IconData icon,
    required String title,
    required String summary,
    required VoidCallback? onTap,
    bool external = false,
  }) {
    final t = Theme.of(context);
    final color = onTap == null ? t.disabledColor : t.colorScheme.primary;
    return ListTile(
      contentPadding: EdgeInsets.zero,
      leading: _toolIcon(icon, color),
      title: Text(
        title,
        style: t.textTheme.titleSmall?.copyWith(
          fontWeight: OperitFontWeight.bold,
        ),
      ),
      subtitle: Text(
        summary,
        style: t.textTheme.bodySmall?.copyWith(
          color: t.colorScheme.onSurfaceVariant,
        ),
      ),
      trailing: Icon(
        external ? Icons.open_in_new_rounded : Icons.chevron_right_rounded,
        size: external ? 18 : 22,
      ),
      onTap: onTap,
      enabled: onTap != null,
    );
  }

  /// Presents recovery tools separately from session controls and startup diagnostics.
  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    final pending = _startup?['commitPending'] == true;
    final ready =
        _configured && !_busy && !_closed && !pending && _identityId != null;
    final candidates = _startup?['recoverableIdentities'] as List?;
    final plugins = _plugins;
    final t = Theme.of(context);
    return PopScope(
      canPop: !_busy && plugins == null,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop && !_busy && plugins != null) _showHome();
      },
      child: Scaffold(
        appBar: AppBar(
          title: Text(
            plugins == null ? l.uiDataRescueAppTitle : l.rescuePlugins,
            style: t.textTheme.titleLarge?.copyWith(
              fontWeight: OperitFontWeight.bold,
            ),
          ),
          automaticallyImplyLeading: false,
          leading: plugins == null
              ? null
              : IconButton(
                  onPressed: _busy ? null : _showHome,
                  tooltip: MaterialLocalizations.of(context).backButtonTooltip,
                  icon: const BackButtonIcon(),
                ),
        ),
        body: SafeArea(
          top: false,
          child: Center(
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 760),
              child: plugins != null
                  ? _pluginList(plugins)
                  : ListView(
                      controller: _homeScroll,
                      padding: const EdgeInsets.fromLTRB(16, 8, 16, 32),
                      children: [
                        _statusCard(),
                        if (!_closed) ...[
                          if (widget.startupError != null && !_startupChanged)
                            _section(
                              title: l.identityStartupPaused,
                              icon: Icons.warning_amber_rounded,
                              children: [SelectableText(widget.startupError!)],
                            ),
                          if (!pending && _identities.isNotEmpty)
                            _identitySelector(),
                          if (_storage != null || _storageError != null)
                            _storageCard(pending),
                          if (!pending &&
                              ((widget.startupError != null &&
                                      !_startupChanged) ||
                                  _identities.isEmpty) &&
                              candidates != null &&
                              candidates.isNotEmpty)
                            _section(
                              title: l.recoverIdentity,
                              icon: Icons.manage_accounts_outlined,
                              children: [
                                for (final entry in candidates)
                                  _identityTile(entry as Map),
                              ],
                            ),
                          _section(
                            children: [
                              _tool(
                                icon: Icons.extension_outlined,
                                title: l.rescuePlugins,
                                summary: l.rescuePluginSummary,
                                onTap: ready ? _managePlugins : null,
                              ),
                              if (widget.canManageFiles) ...[
                                Divider(
                                  height: 8,
                                  indent: 56,
                                  color: t.colorScheme.outlineVariant
                                      .withValues(alpha: .5),
                                ),
                                _tool(
                                  icon: Icons.folder_open_rounded,
                                  title: l.uiDataRescueAppLabel3,
                                  summary: l.rescueFilesSummary,
                                  external: true,
                                  onTap: _busy ? null : _manageFiles,
                                ),
                              ],
                            ],
                          ),
                          _section(
                            children: [
                              _tool(
                                icon: Icons.description_outlined,
                                title: l.settingsDataExportLogs,
                                summary: l.settingsDataLogsDescription,
                                onTap: _busy ? null : _exportLogs,
                              ),
                            ],
                          ),
                          _backup(ready),
                          if (_startup != null)
                            TextButton.icon(
                              onPressed: _busy ? null : _close,
                              icon: const Icon(Icons.logout_rounded),
                              label: Text(l.uiDataRescueAppChild4),
                            ),
                        ],
                      ],
                    ),
            ),
          ),
        ),
      ),
    );
  }
}
