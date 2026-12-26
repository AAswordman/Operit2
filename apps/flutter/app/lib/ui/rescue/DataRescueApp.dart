import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight, applyOperitMaterial3;
import '../../core/bridge/PlatformCoreProxy.dart';
import '../../core/host/FileSaveService.dart';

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

/// Runs a fixed, standalone Flutter interface with no application services or plugin UI.
class DataRescueApp extends StatelessWidget {
  /// Creates the standalone maintenance app with an injectable offline request boundary.
  const DataRescueApp({
    super.key,
    this.request,
    this.canStopNormalProcess = false,
    this.canManageFiles = false,
    this.canMoveSelectedFile = false,
  });
  final DataRescueRequest? request;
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
    theme: applyOperitMaterial3(
      ThemeData(
        colorScheme: ColorScheme.fromSeed(seedColor: const Color(0xff245f9e)),
        useMaterial3: true,
      ),
    ),
    home: _DataRescueScreen(
      request: request ?? platformCoreProxy.dataRescue,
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
    required this.canStopNormalProcess,
    required this.canManageFiles,
    required this.canMoveSelectedFile,
  });
  final DataRescueRequest request;
  final bool canStopNormalProcess;
  final bool canManageFiles;
  final bool canMoveSelectedFile;

  /// Creates the maintenance state owned by this standalone launch.
  @override
  State<_DataRescueScreen> createState() => _DataRescueScreenState();
}

class _DataRescueScreenState extends State<_DataRescueScreen> {
  Map<String, Object?>? _startup;
  Map<String, Object?>? _manifest;
  String? _archiveId;
  String? _error;
  String _status = AppLocalizationContext.current.uiDataRescueAppMessage;
  bool _busy = true;
  bool _configured = false;
  bool _closed = false;
  double? _progress;
  String? _progressDetail;

  /// Acquires exclusive storage access without initializing Core or reading a database.
  @override
  void initState() {
    super.initState();
    unawaited(_open());
  }

  /// Releases the maintenance session when its owning screen leaves the widget tree.
  @override
  void dispose() {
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
    final started = await _map({'operation': 'start', 'request': request});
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
        _manifest = null;
      }
      if (stopNormalProcess) {
        await widget.request({'operation': 'stopNormalProcess'});
      }
      final startup = await _map({'operation': 'open'});
      _startup = startup;
      final description = await _taskMap({'operation': 'configureAutomatic'});
      _startup = {...startup, ...description};
      _configured = true;
      _status = AppLocalizationContext.current.uiDataRescueAppOpen2;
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
      if (_configured && !_closed) {
        try {
          final description = await _map({'operation': 'describe'});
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

  /// Saves a streamed, portable archive using the registered system file picker.
  Future<void> _export() async {
    await _run(AppLocalizationContext.current.uiDataRescueAppExport, () async {
      Map<String, Object?>? archive;
      final name =
          'operit-data-rescue-${DateTime.now().toUtc().toIso8601String().replaceAll(':', '-')}.zip';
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
          acceptedTypeGroups: const [
            XTypeGroup(
              label: 'Operit data rescue',
              extensions: ['zip'],
              mimeTypes: ['application/zip'],
            ),
          ],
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
            'archiveId': id,
          });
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
        acceptedTypeGroups: const [
          XTypeGroup(
            label: 'Operit data rescue',
            extensions: ['zip'],
            mimeTypes: ['application/zip'],
          ),
        ],
      );
      if (file == null) {
        _status = AppLocalizationContext.current.uiDataRescueAppInspect2;
        return;
      }
      try {
        await _discardArchive();
        final length = await file.length();
        final upload = await _map({
          'operation': 'beginUpload',
          'byteLength': length,
        });
        _archiveId = upload['archiveId']! as String;
        if (widget.canMoveSelectedFile) {
          await widget.request({
            'operation': 'moveSelectedFile',
            'archiveId': _archiveId,
            'path': file.path,
          });
        } else {
          await _uploadChunks(file, length);
        }
        await widget.request({
          'operation': 'sealUpload',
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
        _manifest = await _taskMap({
          'operation': 'inspect',
          'archiveId': _archiveId,
        });
      } catch (_) {
        await _discardArchive();
        rethrow;
      }
      _status = AppLocalizationContext.current.uiDataRescueAppInspect6;
    });
  }

  /// Requires an explicit destructive-action confirmation before publishing a verified archive.
  Future<void> _restore() async {
    final accepted = await showDialog<bool>(
      context: context,
      builder: (context) => AlertDialog(
        title: Text(AppLocalizationContext.current.uiDataRescueAppTitle2),
        content: Text(AppLocalizationContext.current.uiDataRescueAppContent),
        actions: [
          TextButton(
            onPressed: () => Navigator.pop(context, false),
            child: Text(AppLocalizationContext.current.cancel),
          ),
          FilledButton(
            onPressed: () => Navigator.pop(context, true),
            child: Text(
              AppLocalizationContext.current.settingsDataImportAction,
            ),
          ),
        ],
      ),
    );
    if (accepted != true) return;
    await _run(AppLocalizationContext.current.uiDataRescueAppRestore, () async {
      final result = await _taskMap({
        'operation': 'restore',
        'archiveId': _archiveId,
      });
      await _discardArchive();
      _manifest = null;
      _status = AppLocalizationContext.current.uiDataRescueAppRestore2(
        (jsonEncode(result)).toString(),
      );
    });
  }

  /// Explicitly completes an interrupted Host publication while normal startup stays blocked.
  Future<void> _resume() async {
    await _run(AppLocalizationContext.current.uiDataRescueAppResume, () async {
      final result = await _task({'operation': 'resumeRestore'});
      _startup = {...?_startup, 'commitPending': false};
      _status = AppLocalizationContext.current.uiDataRescueAppResume2(
        (jsonEncode(result)).toString(),
      );
    });
  }

  /// Releases a staged archive owned by this interface before replacing its selection.
  Future<void> _discardArchive() async {
    final id = _archiveId;
    if (id == null) return;
    await widget.request({'operation': 'discardArchive', 'archiveId': id});
    _archiveId = null;
    _manifest = null;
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

  /// Builds an accessible, scrollable maintenance screen independent of custom user themes.
  @override
  Widget build(BuildContext context) {
    final ready = _configured && !_busy && !_closed;
    final pending = _startup?['commitPending'] == true;
    final files = _manifest?['files'] as List<Object?>?;
    return PopScope(
      canPop: !_busy,
      child: Scaffold(
        appBar: AppBar(
          title: Text(context.l10n.uiDataRescueAppTitle),
          automaticallyImplyLeading: false,
        ),
        body: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 800),
            child: ListView(
              padding: const EdgeInsets.all(24),
              children: [
                Text(
                  context.l10n.settingsDataBackupSection,
                  style: const TextStyle(
                    fontSize: 26,
                    fontWeight: OperitFontWeight.bold,
                  ),
                ),
                const SizedBox(height: 12),
                Text(context.l10n.uiDataRescueAppChildren),
                const SizedBox(height: 16),
                Text(context.l10n.uiDataRescueAppChildren2),
                const SizedBox(height: 12),
                Text(context.l10n.dataRescueZipOnly),
                const SizedBox(height: 20),
                Wrap(
                  spacing: 12,
                  runSpacing: 12,
                  children: [
                    FilledButton.icon(
                      onPressed: ready && !pending ? _export : null,
                      icon: const Icon(Icons.save_alt),
                      label: Text(context.l10n.uiDataRescueAppLabel),
                    ),
                    OutlinedButton.icon(
                      onPressed: ready && !pending ? _inspect : null,
                      icon: const Icon(Icons.fact_check_outlined),
                      label: Text(context.l10n.uiDataRescueAppLabel2),
                    ),
                    if (widget.canManageFiles)
                      OutlinedButton.icon(
                        onPressed: _busy ? null : _manageFiles,
                        icon: const Icon(Icons.folder_open),
                        label: Text(context.l10n.uiDataRescueAppLabel3),
                      ),
                    if (files != null)
                      FilledButton.icon(
                        onPressed: ready ? _restore : null,
                        icon: const Icon(Icons.restore),
                        label: Text(
                          context.l10n.uiDataRescueAppLabel4(
                            (files.length).toString(),
                          ),
                        ),
                      ),
                    if (pending)
                      FilledButton(
                        onPressed: ready ? _resume : null,
                        child: Text(context.l10n.uiDataRescueAppChild),
                      ),
                  ],
                ),
                const SizedBox(height: 20),
                if (_busy) ...[
                  LinearProgressIndicator(
                    value: _progress,
                    semanticsLabel: context.l10n.uiDataRescueAppSemanticsLabel,
                  ),
                  const SizedBox(height: 12),
                ],
                SelectableText(_status),
                if (_busy && _progressDetail != null) ...[
                  const SizedBox(height: 8),
                  Text(
                    _progressDetail!,
                    semanticsLabel: context.l10n.uiDataRescueAppSemanticsLabel2,
                  ),
                ],
                if (_error != null) ...[
                  const SizedBox(height: 16),
                  SelectableText(
                    _error!,
                    style: TextStyle(
                      color: Theme.of(context).colorScheme.error,
                    ),
                  ),
                ],
                const SizedBox(height: 20),
                if (!_configured && !_closed && !_busy)
                  Wrap(
                    spacing: 12,
                    runSpacing: 12,
                    children: [
                      OutlinedButton(
                        onPressed: _open,
                        child: Text(context.l10n.uiDataRescueAppChild2),
                      ),
                      if (widget.canStopNormalProcess)
                        OutlinedButton(
                          onPressed: _stopNormalProcess,
                          child: Text(context.l10n.uiDataRescueAppChild3),
                        ),
                    ],
                  ),
                if (!_closed && _startup != null)
                  TextButton(
                    onPressed: _busy ? null : _close,
                    child: Text(context.l10n.uiDataRescueAppChild4),
                  ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}
