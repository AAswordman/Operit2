// ignore_for_file: file_names

import 'package:flutter/foundation.dart' show AsyncCallback;
import 'package:flutter/material.dart';

import '../../../../../../core/host/AppToastController.dart';
import '../../../../../../core/link/CoreLinkProtocol.dart';
import '../../../../../../core/logging/ClientLogger.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../WorkspaceTabModels.dart';
import '../WorkspaceFileAccess.dart';

/// Formats the stored byte count independently of the decoded preview.
String workspaceFileSize(int bytes) {
  var value = bytes.toDouble();
  for (final unit in ['B', 'KiB', 'MiB', 'GiB', 'TiB']) {
    if (value < 1024 || unit == 'TiB') {
      return '${value.toStringAsFixed(value % 1 == 0 ? 0 : 1)} $unit';
    }
    value /= 1024;
  }
  throw StateError('Invalid file size');
}

/// Shares the download/open lifecycle between file details and preview toolbars.
class WorkspaceLocalFileAction extends StatelessWidget {
  const WorkspaceLocalFileAction({
    super.key,
    required this.tab,
    required this.identity,
    required this.open,
    this.compact = false,
  });

  final WorkspaceTab? tab;
  final Object identity;
  final AsyncCallback? open;
  final bool compact;

  /// Reflects the tab's transfer even when this control was mounted mid-download.
  @override
  Widget build(BuildContext context) {
    final access = tab?.fileAccess;
    return AnimatedBuilder(
      animation: Listenable.merge([access]),
      builder: (context, _) => WorkspaceExternalOpenAction(
        identity: identity,
        builder: (context, opening, run) {
          final l10n = context.l10n;
          final download = access?.needsDownload == true;
          if (access != null &&
              download &&
              (access.downloading || access.downloadedBytes > 0)) {
            return _transfer(context, access, run);
          }
          final label = download
              ? l10n.workspaceFileDownload
              : (opening ? l10n.workspaceFileOpening : l10n.openFile);
          final openFile = open;
          final action = download
              ? () => access!.downloadToDevice(tab!.absolutePath!)
              : access?.localPath != null && openFile != null
              ? () => access!.openCopy(openFile)
              : openFile;
          final onPressed = opening || action == null
              ? null
              : () => run(action);
          final icon = opening
              ? const SizedBox.square(
                  dimension: 18,
                  child: CircularProgressIndicator(strokeWidth: 2),
                )
              : Icon(
                  download ? Icons.download_outlined : Icons.open_in_new,
                  size: compact ? 18 : null,
                );
          if (!compact) {
            return FilledButton.icon(
              onPressed: onPressed,
              icon: icon,
              label: Text(label),
            );
          }
          return IconButton(
            tooltip: label,
            onPressed: onPressed,
            icon: icon,
            visualDensity: VisualDensity.compact,
            style: const ButtonStyle(
              tapTargetSize: MaterialTapTargetSize.shrinkWrap,
            ),
            padding: EdgeInsets.zero,
            constraints: const BoxConstraints.tightFor(width: 32, height: 32),
          );
        },
      ),
    );
  }

  /// Shows the same transfer controls in the details view and narrow toolbar.
  Widget _transfer(
    BuildContext context,
    WorkspaceFileAccess access,
    WorkspaceExternalOpenRunner run,
  ) {
    final l10n = context.l10n;
    final active = access.downloading;
    final status = access.pausing
        ? l10n.localModelsCancelling
        : active
        ? l10n.downloading
        : l10n.localModelsDownloadPausedLabel;
    final fraction = access.size == 0
        ? 0.0
        : access.downloadedBytes / access.size;
    final percent = '${(fraction * 100).floor()}%';
    final amounts =
        '${workspaceFileSize(access.downloadedBytes)} / ${workspaceFileSize(access.size)}';
    final bar = LinearProgressIndicator(
      value: fraction,
      semanticsLabel: '$status · $amounts',
    );
    final enabled = !access.pausing && !access.deleting;
    final primary = active
        ? access.pause
        : () => run(() => access.downloadToDevice(tab!.absolutePath!));
    final label = active ? l10n.localModelsPauseDownload : l10n.resume;
    final icon = Icon(active ? Icons.pause : Icons.play_arrow, size: 18);
    final remove = () => run(access.deletePartial);
    if (compact) {
      return Row(
        children: [
          const SizedBox(width: 8),
          Expanded(
            child: Tooltip(message: '$status · $amounts', child: bar),
          ),
          const SizedBox(width: 6),
          Text(percent, style: Theme.of(context).textTheme.labelSmall),
          IconButton(
            tooltip: label,
            icon: icon,
            onPressed: enabled ? primary : null,
            visualDensity: VisualDensity.compact,
          ),
          if (!active)
            IconButton(
              tooltip: l10n.localModelsDeleteDownload,
              icon: const Icon(Icons.delete_outline, size: 18),
              onPressed: enabled ? remove : null,
              visualDensity: VisualDensity.compact,
            ),
        ],
      );
    }
    return ConstrainedBox(
      constraints: const BoxConstraints(maxWidth: 360),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: [
          Text(status),
          const SizedBox(height: 8),
          bar,
          const SizedBox(height: 6),
          Text(
            '$percent · $amounts',
            textAlign: TextAlign.center,
            style: Theme.of(context).textTheme.bodySmall,
          ),
          const SizedBox(height: 8),
          Wrap(
            alignment: WrapAlignment.center,
            spacing: 8,
            children: [
              FilledButton.tonalIcon(
                onPressed: enabled ? primary : null,
                icon: icon,
                label: Text(label),
              ),
              if (!active)
                TextButton.icon(
                  onPressed: enabled ? remove : null,
                  icon: const Icon(Icons.delete_outline, size: 18),
                  label: Text(l10n.localModelsDeleteDownload),
                ),
            ],
          ),
        ],
      ),
    );
  }
}

typedef WorkspaceExternalOpenRunner =
    Future<void> Function(AsyncCallback action);

typedef WorkspaceExternalOpenBuilder =
    Widget Function(
      BuildContext context,
      bool opening,
      WorkspaceExternalOpenRunner run,
    );

/// Retains error structure/correlation while keeping file capabilities out of diagnostics.
String _redactFileCapabilities(String text) => text
    .replaceAll(RegExp(r'''(?:content|file)://[^\s"'<>]+'''), '[file URI]')
    .replaceAllMapped(
      RegExp(
        r'''(^|[\s"'=(\[{])(?:[A-Za-z]:[\\/]|/)[^\s"'<>]+''',
        multiLine: true,
      ),
      (match) => '${match[1]}[path]',
    );

/// Awaits one file-open action and presents failures beside its initiating UI.
class WorkspaceExternalOpenAction extends StatefulWidget {
  const WorkspaceExternalOpenAction({
    super.key,
    required this.identity,
    required this.builder,
  });

  /// Changes when this control starts referring to a different file or owner.
  final Object identity;
  final WorkspaceExternalOpenBuilder builder;

  @override
  State<WorkspaceExternalOpenAction> createState() =>
      _WorkspaceExternalOpenActionState();
}

class _WorkspaceExternalOpenActionState
    extends State<WorkspaceExternalOpenAction> {
  bool _opening = false;
  int _generation = 0;

  @override
  void didUpdateWidget(covariant WorkspaceExternalOpenAction oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.identity != widget.identity) {
      _generation++;
      _opening = false;
    }
  }

  @override
  void dispose() {
    // Invalidates presentation only; an Android task already dispatched keeps
    // running until its host result arrives. This does not cancel that task.
    _generation++;
    super.dispose();
  }

  Future<void> _run(AsyncCallback action, int generation) async {
    if (!mounted || generation != _generation || _opening) {
      return;
    }
    setState(() => _opening = true);
    try {
      await action();
    } on Object catch (error, stackTrace) {
      final diagnostic = _redactFileCapabilities(
        error is CoreLinkError ? error.toDiagnosticString() : error.toString(),
      );
      final safeStackTrace = StackTrace.fromString(
        _redactFileCapabilities(stackTrace.toString()),
      );
      ClientLogger.e(
        'External workspace file open failed',
        tag: 'WorkspaceFileOpen',
        error: diagnostic,
        stackTrace: safeStackTrace,
      );
      if (mounted && generation == _generation) {
        final l10n = context.l10n;
        final timedOut =
            error is CoreLinkError &&
            error.code == 'COMMAND_ERROR' &&
            (error.message == 'host interaction timed out' ||
                (error.message.startsWith('host interaction timed out: ') &&
                    error.message
                        .substring('host interaction timed out: '.length)
                        .trim()
                        .isNotEmpty));
        AppToastController.instance.show(
          timedOut
              ? l10n.workspaceFileOpenTimedOut
              : l10n.workspaceFileOperationFailed(
                  _redactFileCapabilities(
                    error is CoreLinkError ? error.message : error.toString(),
                  ),
                ),
        );
      }
    } finally {
      if (mounted && generation == _generation) {
        setState(() => _opening = false);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final generation = _generation;
    return widget.builder(
      context,
      _opening,
      (action) => _run(action, generation),
    );
  }
}
