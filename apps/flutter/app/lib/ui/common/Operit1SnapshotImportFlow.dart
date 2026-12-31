// ignore_for_file: file_names
import 'dart:async';
import 'package:flutter/material.dart';
import '../../core/host/SelectedFileInput.dart';
import '../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../core/snapshot/SnapshotImportUploader.dart';
import '../../core/logging/ClientLogger.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

const snapshotImportSections = [
  'model_config',
  'speech',
  'preferences',
  'files',
  'characters',
  'chats',
  'statistics',
];

/// Names the independently selectable migration sections for both entry points.
Map<String, String> snapshotImportLabels(AppLocalizations l10n) => {
  'model_config': l10n.onboardingModelSetup,
  'speech': l10n.speechTtsProviders,
  'preferences': l10n.snapshotImportPreferences,
  'files': l10n.onboardingResourceFiles,
  'characters': l10n.snapshotImportCharacters,
  'chats': l10n.onboardingChats,
  'statistics': l10n.settingsUsageReportTitle,
};

/// Owns staging, selection, progress and results for onboarding and settings.
class Operit1SnapshotImportFlow extends StatefulWidget {
  const Operit1SnapshotImportFlow({
    super.key,
    required this.clients,
    this.onStateChanged,
    this.onImported,
  });
  final GeneratedCoreProxyClients clients;
  final void Function(bool busy, bool ready)? onStateChanged;
  final Future<void> Function()? onImported;

  @override
  /// Creates the shared import session state.
  State<Operit1SnapshotImportFlow> createState() =>
      Operit1SnapshotImportFlowState();
}

class Operit1SnapshotImportFlowState extends State<Operit1SnapshotImportFlow> {
  SnapshotImportSession? _session;
  core_proxy.Operit1SnapshotPreview? _preview;
  core_proxy.Operit1SnapshotImportProgress? _progress;
  StreamSubscription<core_proxy.Operit1SnapshotImportProgress>? _subscription;
  Set<String> _sections = snapshotImportSections.toSet();
  String? _fileName, _error;
  bool _reading = false, _importing = false;

  @override
  /// Resets the parent action state when this page is created again after navigation.
  void initState() {
    super.initState();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _notify();
    });
  }

  /// Publishes readiness whenever staging, selection or execution changes.
  void _notify() => widget.onStateChanged?.call(
    _reading || _importing,
    _session != null && _sections.isNotEmpty,
  );

  @override
  /// Releases the watch and archive when the import page closes.
  void dispose() {
    _subscription?.cancel();
    final session = _session;
    if (session != null) unawaited(session.discard());
    super.dispose();
  }

  /// Publishes upload or inspection activity before native migration events exist.
  void _updateProgress(String stage, String title, double progress) {
    if (!mounted) return;
    setState(
      () => _progress = core_proxy.Operit1SnapshotImportProgress(
        stage: stage,
        title: title,
        detail: _fileName ?? '',
        progress: progress,
        active: true,
      ),
    );
  }

  /// Uploads the selected snapshot and displays a tolerant preview before writes begin.
  Future<void> _pick() async {
    final l10n = context.l10n;
    setState(() {
      _reading = true;
      _error = null;
      _progress = null;
    });
    _notify();
    SnapshotImportSession? pending;
    try {
      final file = await SelectedFileInput.pickSnapshot();
      if (file == null) return;
      if (!mounted) {
        await file.close();
        return;
      }
      final previous = _session;
      setState(() {
        _session = null;
        _preview = null;
        _fileName = file.name;
      });
      if (previous != null) await previous.discard();
      pending = await SnapshotImportUploader(widget.clients).stage(
        file,
        onProgress: (sent, total) => _updateProgress(
          'upload',
          l10n.onboardingUploadSnapshot,
          total == 0 ? 1 : sent / total,
        ),
      );
      _updateProgress('inspect', l10n.onboardingInspectSnapshot, 0);
      final preview = await pending.completeOperit1();
      if (!mounted) return;
      setState(() {
        _session = pending;
        _preview = preview;
      });
      pending = null;
    } catch (error, stack) {
      ClientLogger.e(
        'Snapshot inspection failed',
        tag: 'Operit1SnapshotImport',
        error: error,
        stackTrace: stack,
      );
      if (mounted) setState(() => _error = '$error');
    } finally {
      try {
        if (pending != null) await pending.discard();
      } finally {
        if (mounted) {
          setState(() => _reading = false);
          _notify();
        }
      }
    }
  }

  /// Imports selected sections and keeps the complete result visible until acknowledged.
  Future<void> importSnapshot() async {
    final session = _session;
    if (session == null || _sections.isEmpty || _reading || _importing) return;
    final l10n = context.l10n;
    setState(() {
      _importing = true;
      _error = null;
    });
    _updateProgress('prepare', l10n.onboardingPrepareImport, 0);
    _notify();
    try {
      await _subscription?.cancel();
      _subscription = widget.clients.servicesSnapshotImportManager
          .operit1SnapshotImportProgressFlow()
          .listen(
            (progress) {
              if (mounted && _importing && progress.active) {
                setState(() => _progress = progress);
              }
            },
            onError: (Object error, StackTrace stack) {
              ClientLogger.e(
                'Snapshot progress failed',
                tag: 'Operit1SnapshotImport',
                error: error,
                stackTrace: stack,
              );
            },
          );
      final result = await session.commitOperit1(sections: _sections.toList());
      final issues = [...result.issues];
      if (result.completedSections.contains('characters')) {
        try {
          await widget.clients.application
              .packageManager()
              .loadAvailablePackages();
        } catch (error) {
          issues.add('${l10n.snapshotImportCharacters}: $error');
        }
      }
      if (!mounted) return;
      final labels = snapshotImportLabels(l10n);
      await showOperitDialog<void>(
        context: context,
        barrierDismissible: false,
        builder: (context) => AlertDialog(
          title: Text(l10n.snapshotImportResult),
          scrollable: true,
          content: SizedBox(
            width: 560,
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Text(
                  '${l10n.onboardingChats}: ${result.importedChats} · ${l10n.onboardingMessages}: ${result.importedMessages}',
                ),
                Text(
                  '${l10n.onboardingResourceFiles}: ${result.importedFiles + result.importedExternalFiles + result.importedWorkspaceFiles}',
                ),
                for (final section in _sections)
                  Text(
                    '${labels[section]}: ${result.completedSections.contains(section) ? l10n.snapshotImportProcessed : l10n.failed}',
                  ),
                if (issues.isNotEmpty) ...[
                  const SizedBox(height: 12),
                  Text(l10n.snapshotImportIssues),
                  SelectableText(issues.join('\n')),
                ],
              ],
            ),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.pop(context),
              child: Text(l10n.onboardingContinue),
            ),
          ],
        ),
      );
      if (result.completedSections.isNotEmpty && mounted) {
        await session.discard();
        _session = null;
        await widget.onImported?.call();
      }
    } catch (error, stack) {
      ClientLogger.e(
        'Snapshot import failed',
        tag: 'Operit1SnapshotImport',
        error: error,
        stackTrace: stack,
      );
      if (mounted) setState(() => _error = '$error');
    } finally {
      await _subscription?.cancel();
      _subscription = null;
      if (mounted) {
        setState(() => _importing = false);
        _notify();
      }
    }
  }

  @override
  /// Renders the same migration page in the guide and the settings dialog.
  Widget build(BuildContext context) => OnboardingSnapshotImportPage(
    snapshot: _preview,
    fileName: _fileName,
    reading: _reading,
    importing: _importing,
    progress: _progress,
    onPickSnapshot: _pick,
    errorText: _error,
    sections: _sections,
    onSectionsChanged: (value) {
      setState(() => _sections = value);
      _notify();
    },
  );
}

/// Displays snapshot staging and migration progress in the onboarding flow.
class OnboardingSnapshotImportPage extends StatelessWidget {
  const OnboardingSnapshotImportPage({
    super.key,
    required this.snapshot,
    required this.fileName,
    required this.reading,
    required this.importing,
    required this.progress,
    required this.onPickSnapshot,
    required this.errorText,
    this.sections = const {},
    this.onSectionsChanged,
  });

  final core_proxy.Operit1SnapshotPreview? snapshot;
  final String? fileName;
  final bool reading;
  final bool importing;
  final core_proxy.Operit1SnapshotImportProgress? progress;
  final VoidCallback onPickSnapshot;
  final String? errorText;
  final Set<String> sections;
  final ValueChanged<Set<String>>? onSectionsChanged;

  @override
  /// Builds the current-format snapshot preview and import error details.
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    final preview = snapshot;
    final importProgress = reading || importing
        ? progress ??
              core_proxy.Operit1SnapshotImportProgress(
                stage: 'prepare',
                title: l10n.onboardingPrepareImport,
                detail: l10n.onboardingPrepareSnapshotHelp,
                progress: 0,
                active: true,
              )
        : null;
    return SingleChildScrollView(
      padding: const EdgeInsets.all(16),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(l10n.onboardingImportSnapshotHelp),
          const SizedBox(height: 16),
          Align(
            alignment: Alignment.centerLeft,
            child: FilledButton.tonalIcon(
              onPressed: reading || importing ? null : onPickSnapshot,
              icon: const Icon(Icons.folder_open_rounded),
              label: Text(
                reading
                    ? l10n.onboardingReadingSnapshot
                    : l10n.onboardingPickSnapshotFile,
              ),
            ),
          ),
          if (fileName != null)
            Padding(
              padding: const EdgeInsets.symmetric(vertical: 12),
              child: Text(fileName!),
            ),
          if (importProgress != null)
            Semantics(
              liveRegion: true,
              child: _Operit1ImportProgressPanel(progress: importProgress),
            ),
          if (preview != null) ...[
            const SizedBox(height: 16),
            Text(l10n.onboardingMigrationContents, style: textTheme.titleSmall),
            Text(
              '${l10n.onboardingChats}: ${preview.chatCount} · ${l10n.onboardingMessages}: ${preview.messageCount}',
            ),
            if (onSectionsChanged != null) ...[
              CheckboxListTile(
                contentPadding: EdgeInsets.zero,
                title: Text(l10n.snapshotImportSelectAll),
                value: sections.length == snapshotImportSections.length,
                onChanged: reading || importing
                    ? null
                    : (value) => onSectionsChanged!(
                        value == true
                            ? snapshotImportSections.toSet()
                            : <String>{},
                      ),
              ),
              for (final entry in snapshotImportLabels(l10n).entries)
                CheckboxListTile(
                  contentPadding: EdgeInsets.zero,
                  dense: true,
                  title: Text(entry.value),
                  value: sections.contains(entry.key),
                  onChanged: reading || importing
                      ? null
                      : (value) {
                          final selected = {...sections};
                          if (value == true) {
                            selected.add(entry.key);
                          } else {
                            selected.remove(entry.key);
                          }
                          onSectionsChanged!(selected);
                        },
                ),
              Text(l10n.snapshotImportSelectionHelp),
            ],
            if (preview.issues.isNotEmpty) ...[
              const SizedBox(height: 12),
              Text(l10n.snapshotImportIssues, style: textTheme.titleSmall),
              SelectableText(preview.issues.join('\n')),
            ],
          ],
          if (errorText != null)
            Padding(
              padding: const EdgeInsets.only(top: 12),
              child: Text(
                l10n.onboardingImportFailed(errorText!),
                style: TextStyle(color: colorScheme.error),
              ),
            ),
        ],
      ),
    );
  }
}

class _Operit1ImportProgressPanel extends StatelessWidget {
  const _Operit1ImportProgressPanel({required this.progress});
  final core_proxy.Operit1SnapshotImportProgress progress;

  @override
  /// Shows measured progress and keeps the current stage details readable.
  Widget build(BuildContext context) {
    final value = progress.progress.clamp(0.0, 1.0).toDouble();
    final indeterminate = const {
      'select',
      'prepare',
      'inspect',
    }.contains(progress.stage);
    final style = Theme.of(context).textTheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(child: Text(progress.title, style: style.labelLarge)),
            if (!indeterminate) Text('${(value * 100).round()}%'),
          ],
        ),
        const SizedBox(height: 8),
        LinearProgressIndicator(
          value: indeterminate ? null : value,
          minHeight: 6,
        ),
        const SizedBox(height: 8),
        Text(progress.detail, style: style.bodySmall),
      ],
    );
  }
}
