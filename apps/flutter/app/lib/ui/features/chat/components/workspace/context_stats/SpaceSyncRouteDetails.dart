// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../../../core/proxy/generated/CoreProxyModels.g.dart';
import '../../../../../../l10n/generated/app_localizations.dart';
import '../../../../../common/PeerErrorText.dart';
import 'TopologyDisclosureRow.dart';

/// Describes the current stage of a synchronization link.
class SyncRouteProgress {
  /// Wraps a Core snapshot and its observer-safe error flag.
  const SyncRouteProgress(this.item, {this.remoteError = false});

  final SpaceSyncProgress item;
  final bool remoteError;

  /// Indicates that the current attempt reported an error.
  bool get hasError => item.error != null || remoteError;

  /// Indicates that Core has not scheduled another attempt.
  bool get failed =>
      item.status == SpaceSyncStatus.waiting &&
      hasError &&
      item.retryAt == null;

  /// Represents confirmed work in the current stage.
  double? get fraction {
    if (item.status == SpaceSyncStatus.completed) return 1;
    if (item.stage == SpaceSyncStage.files && item.fileSize > 0) {
      return (item.fileBytes / item.fileSize).clamp(0.0, 1.0);
    }
    final total = item.totalRecords;
    if (item.stage == SpaceSyncStage.records && total != null && total > 0) {
      return (item.completedRecords / total).clamp(0.0, 1.0);
    }
    return null;
  }

  /// Resolves a theme color for the route's status.
  Color color(ColorScheme colors) => switch (item.status) {
    SpaceSyncStatus.syncing => colors.tertiary,
    SpaceSyncStatus.completed => colors.primary,
    SpaceSyncStatus.waiting when failed => colors.error,
    SpaceSyncStatus.waiting =>
      colors.brightness == Brightness.dark
          ? Colors.amber.shade300
          : Colors.orange.shade900,
  };

  /// Names the state announced by the route's marker and details.
  String status(AppLocalizations l10n) => switch (item.status) {
    SpaceSyncStatus.completed => l10n.runtimeActivitySyncCompleted,
    SpaceSyncStatus.syncing => l10n.runtimeActivitySyncing,
    SpaceSyncStatus.waiting when failed => l10n.deviceSpaceSyncFailed,
    SpaceSyncStatus.waiting when item.retryAt != null =>
      l10n.runtimeActivityWaiting,
    SpaceSyncStatus.waiting => l10n.deviceSpaceSyncPending,
  };
}

/// Opens the details for a synchronization link.
class SyncRouteMarker extends StatelessWidget {
  /// Creates the midpoint control without changing the device selection.
  const SyncRouteMarker({
    super.key,
    required this.progress,
    required this.label,
    required this.expanded,
    required this.onPressed,
  });

  final SyncRouteProgress progress;
  final String label;
  final bool expanded;
  final VoidCallback onPressed;

  /// Shows a percentage where the current stage has a known total.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final l10n = AppLocalizations.of(context)!;
    final color = progress.color(colors);
    final percent = progress.fraction == null
        ? null
        : '${(progress.fraction! * 100).floor()}%';
    final icon = switch (progress.item.status) {
      SpaceSyncStatus.completed => Icons.check_rounded,
      SpaceSyncStatus.waiting when progress.failed =>
        Icons.error_outline_rounded,
      SpaceSyncStatus.waiting => Icons.pause_rounded,
      SpaceSyncStatus.syncing when percent == null => Icons.sync_rounded,
      SpaceSyncStatus.syncing => null,
    };
    final description =
        '$label · ${progress.status(l10n)}${percent == null ? '' : ' · $percent'}';
    return Tooltip(
      message: description,
      child: Semantics(
        label: description,
        button: true,
        expanded: expanded,
        onTap: onPressed,
        excludeSemantics: true,
        child: Material(
          color: colors.surfaceContainer,
          shape: StadiumBorder(
            side: BorderSide(color: color.withValues(alpha: 0.5)),
          ),
          child: InkWell(
            customBorder: const StadiumBorder(),
            onTap: onPressed,
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
              child: icon == null
                  ? Text(
                      percent!,
                      style: theme.textTheme.labelSmall?.copyWith(
                        color: color,
                        fontSize: 10,
                        fontWeight: OperitFontWeight.bold,
                        fontFeatures: const [FontFeature.tabularFigures()],
                      ),
                    )
                  : Icon(icon, size: 13, color: color),
            ),
          ),
        ),
      ),
    );
  }
}

/// A compact connection between two other Space members.
class SyncRouteObservationRow extends StatelessWidget {
  /// Shows both endpoints beside their shared link progress.
  const SyncRouteObservationRow({
    super.key,
    required this.first,
    required this.second,
    required this.progress,
    required this.marker,
  });

  final String first;
  final String second;
  final SyncRouteProgress progress;
  final Widget marker;

  /// Draws a separate link without attributing its work to the current device.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final color = progress.color(theme.colorScheme);
    return Row(
      children: [
        Expanded(
          child: Tooltip(
            message: first,
            child: Text(
              first,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.labelSmall,
            ),
          ),
        ),
        SizedBox(
          width: 62,
          child: Stack(
            alignment: Alignment.center,
            children: [
              LinearProgressIndicator(
                value: progress.fraction ?? 0,
                minHeight: 2,
                color: color,
                backgroundColor: color.withValues(alpha: 0.25),
              ),
              marker,
            ],
          ),
        ),
        Expanded(
          child: Tooltip(
            message: second,
            child: Text(
              second,
              maxLines: 1,
              textAlign: TextAlign.end,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.labelSmall,
            ),
          ),
        ),
      ],
    );
  }
}

/// Shows the current stage and diagnostics for a selected link.
class SpaceSyncRouteDetails extends StatefulWidget {
  /// Creates the inline details below the topology.
  const SpaceSyncRouteDetails({
    super.key,
    required this.progress,
    required this.label,
  });

  final SyncRouteProgress progress;
  final String label;

  /// Keeps the raw error disclosure local to the selected synchronization.
  @override
  State<SpaceSyncRouteDetails> createState() => _SpaceSyncRouteDetailsState();
}

class _SpaceSyncRouteDetailsState extends State<SpaceSyncRouteDetails> {
  bool _showRawError = false;

  /// Keeps the disclosure collapsed when the selected synchronization changes.
  @override
  void didUpdateWidget(covariant SpaceSyncRouteDetails oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.label != widget.label ||
        oldWidget.progress.item.startedAt != widget.progress.item.startedAt) {
      _showRawError = false;
    }
  }

  /// Renders only the current stage and the error reported by the local Core.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final l10n = AppLocalizations.of(context)!;
    final progress = widget.progress;
    final item = progress.item;
    final color = progress.color(colors);
    final raw = item.error?.trim();
    final explanation = raw == null
        ? null
        : peerErrorText(raw, l10n, details: item.errorDetails);
    return Container(
      margin: const EdgeInsets.only(top: 6),
      padding: const EdgeInsets.all(8),
      decoration: BoxDecoration(
        color: color.withValues(alpha: 0.04),
        borderRadius: BorderRadius.circular(9),
        border: Border.all(color: color.withValues(alpha: 0.22)),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Text(widget.label, style: theme.textTheme.labelMedium),
          Text(
            progress.status(l10n),
            style: theme.textTheme.labelSmall?.copyWith(color: color),
          ),
          if (item.status != SpaceSyncStatus.completed) ...[
            const Divider(height: 8),
            _currentStage(context),
          ],
          if (raw != null && raw.isNotEmpty) ...[
            const Divider(height: 8),
            Text(
              explanation != raw ? explanation! : raw.split('\n').first,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall?.copyWith(color: colors.error),
            ),
            const SizedBox(height: 5),
            TopologyDisclosureRow(
              label: l10n.deviceSpaceSyncRawError,
              expanded: _showRawError,
              onTap: () => setState(() => _showRawError = !_showRawError),
            ),
            if (_showRawError)
              Padding(
                padding: const EdgeInsetsDirectional.fromSTEB(8, 5, 8, 0),
                child: SelectableText(raw, style: theme.textTheme.bodySmall),
              ),
          ],
        ],
      ),
    );
  }

  /// Labels the current stage and shows its confirmed progress when available.
  Widget _currentStage(BuildContext context) {
    final style = Theme.of(context).textTheme.labelSmall;
    final l10n = AppLocalizations.of(context)!;
    final progress = widget.progress;
    final item = progress.item;
    final totalRecords = item.totalRecords;
    final (stage, value) = switch (item.stage) {
      SpaceSyncStage.checking => (l10n.deviceSpaceSyncChecking, null),
      SpaceSyncStage.records => (
        l10n.deviceSpaceSyncRecords,
        totalRecords == null
            ? l10n.deviceSpaceSyncCounting(item.completedRecords)
            : l10n.deviceSpaceSyncRecordProgress(
                item.completedRecords,
                totalRecords,
                ((progress.fraction ?? 0) * 100).floor(),
              ),
      ),
      SpaceSyncStage.files => (
        l10n.deviceSpaceSyncFiles,
        item.fileSize > 0
            ? '${_bytes(item.fileBytes)} / ${_bytes(item.fileSize)}'
            : null,
      ),
    };
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Expanded(child: Text(stage, style: style)),
        if (value != null) ...[
          const SizedBox(width: 8),
          Flexible(
            child: Text(value, textAlign: TextAlign.end, style: style),
          ),
        ],
      ],
    );
  }
}

/// Formats a confirmed byte count for the current file transfer.
String _bytes(int bytes) {
  const units = ['B', 'KB', 'MB', 'GB'];
  var value = bytes.toDouble();
  var unit = 0;
  while (value >= 1024 && unit < units.length - 1) {
    value /= 1024;
    unit++;
  }
  return '${value.toStringAsFixed(unit == 0 ? 0 : 1)} ${units[unit]}';
}
