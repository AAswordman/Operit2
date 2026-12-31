// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../../../core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../../common/PeerErrorText.dart';
import '../../../../settings/components/SettingsSatinControls.dart';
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

  /// Derives the display from the latest inventory and receiver offsets on every snapshot.
  int get percent {
    if (item.status == SpaceSyncStatus.completed) return 100;
    if (item.stage == SpaceSyncStage.preferences) return 98;
    if (item.stage == SpaceSyncStage.verifying) return 92;

    final records = item.totalRecords;
    final applied = records != null && records > 0
        ? (item.completedRecords / records).clamp(0.0, 1.0)
        : 0.0;
    final bytes = item.verifiedFileBytes + item.fileSize;
    if (bytes > 0) {
      final available = item.verifiedFileBytes + item.fileBytes;
      return 20 + 50 * available ~/ bytes + (20 * applied).floor();
    }
    if (item.completedRecords > 0 || item.stage == SpaceSyncStage.records) {
      return 20 + (70 * applied).floor();
    }
    return 1 + 3 * item.completedChecks.length;
  }

  /// Use the same estimate for the marker and its expanded bar.
  double get fraction => percent / 100;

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
      l10n.deviceSpaceSyncReconnect,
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
    final l10n = context.l10n;
    final color = progress.color(colors);
    final percent = '${progress.percent}%';
    final icon = switch (progress.item.status) {
      SpaceSyncStatus.completed => Icons.check_rounded,
      SpaceSyncStatus.waiting when progress.failed =>
        Icons.error_outline_rounded,
      SpaceSyncStatus.waiting => Icons.pause_rounded,
      SpaceSyncStatus.syncing => null,
    };
    final description = '$label · ${progress.status(l10n)} · $percent';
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
                      percent,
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
                value: progress.fraction,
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
    this.fileActivity,
  });

  final Widget? fileActivity;
  final SyncRouteProgress progress;
  final String label;

  /// Keeps the raw error disclosure local to the selected synchronization.
  @override
  State<SpaceSyncRouteDetails> createState() => _SpaceSyncRouteDetailsState();
}

class _SpaceSyncRouteDetailsState extends State<SpaceSyncRouteDetails> {
  bool _showRawError = false;

  /// Keep disclosures local to one link and session.
  @override
  void didUpdateWidget(covariant SpaceSyncRouteDetails oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.label != widget.label ||
        oldWidget.progress.item.startedAt != widget.progress.item.startedAt) {
      _showRawError = false;
    }
  }

  /// Lead with the task and keep diagnostic counters out of the live summary.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final l10n = context.l10n;
    final progress = widget.progress;
    final item = progress.item;
    final color = progress.color(colors);
    final live = item.status == SpaceSyncStatus.syncing;
    final waiting = item.status == SpaceSyncStatus.waiting;
    final files =
        item.stage == SpaceSyncStage.files ||
        item.stage == SpaceSyncStage.baselineFiles;
    final remaining = item.fileSize - item.fileBytes;
    final speed = item.bytesPerSecond;
    final raw = item.error?.trim();
    final explanation = raw == null
        ? null
        : peerErrorText(raw, l10n, details: item.errorDetails);
    final muted = theme.textTheme.labelSmall?.copyWith(
      color: colors.onSurfaceVariant,
    );
    final number = theme.textTheme.labelSmall?.copyWith(
      color: colors.onSurface,
      fontWeight: OperitFontWeight.bold,
      fontFeatures: const [FontFeature.tabularFigures()],
    );
    final stage = switch (item.stage) {
      SpaceSyncStage.checking => l10n.deviceSpaceSyncChecking,
      SpaceSyncStage.receipts => l10n.deviceSpaceSyncReceipts,
      SpaceSyncStage.inventory => l10n.deviceSpaceSyncInventory,
      SpaceSyncStage.fileList => l10n.deviceSpaceSyncFileList,
      SpaceSyncStage.chatHistory => l10n.deviceSpaceSyncChatHistory,
      SpaceSyncStage.preparingBaseline => l10n.deviceSpaceSyncPreparingBaseline,
      SpaceSyncStage.installing => l10n.deviceSpaceSyncInstalling,
      SpaceSyncStage.verifying => l10n.deviceSpaceSyncVerifying,
      SpaceSyncStage.preferences => l10n.deviceSpaceSyncPreferences,
      SpaceSyncStage.records => l10n.deviceSpaceSyncRecords,
      SpaceSyncStage.files when item.status == SpaceSyncStatus.waiting =>
        l10n.deviceSpaceSyncPausedFile,
      SpaceSyncStage.files => l10n.deviceSpaceSyncFiles,
      SpaceSyncStage.baselineFiles
          when item.status == SpaceSyncStatus.waiting =>
        l10n.deviceSpaceSyncPausedBaseline,
      SpaceSyncStage.baselineFiles => l10n.deviceSpaceSyncBaselineFiles,
    };
    final showEta = live && files && speed > 0 && remaining > 0;
    final icon = switch (item.status) {
      SpaceSyncStatus.completed => Icons.check_rounded,
      SpaceSyncStatus.waiting when progress.failed =>
        Icons.error_outline_rounded,
      SpaceSyncStatus.waiting => Icons.pause_rounded,
      SpaceSyncStatus.syncing => switch (item.stage) {
        SpaceSyncStage.baselineFiles ||
        SpaceSyncStage.chatHistory ||
        SpaceSyncStage.installing ||
        SpaceSyncStage.preparingBaseline => Icons.forum_outlined,
        SpaceSyncStage.files => Icons.folder_outlined,
        SpaceSyncStage.records => Icons.storage_rounded,
        SpaceSyncStage.preferences => Icons.tune_rounded,
        _ => Icons.manage_search_rounded,
      },
    };

    return SatinSectionCard(
      margin: const EdgeInsets.only(top: 8),
      title: live ? stage : progress.status(l10n),
      icon: icon,
      action: Text(
        '${progress.percent}%',
        style: theme.textTheme.titleSmall?.copyWith(
          fontSize: 13.5,
          color: color,
          fontWeight: OperitFontWeight.bold,
          fontFeatures: const [FontFeature.tabularFigures()],
        ),
      ),
      children: [
        Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            if (item.status != SpaceSyncStatus.completed) ...[
              LinearProgressIndicator(
                trackGap: 0,
                stopIndicatorRadius: 0,
                value: progress.fraction,
                color: color,
                minHeight: 4,
                backgroundColor: color.withValues(alpha: 0.12),
                borderRadius: BorderRadius.circular(6),
              ),
              if (live && widget.fileActivity != null) widget.fileActivity!,
              if (waiting) ...[
                const SizedBox(height: 8),
                Text('${l10n.deviceSpaceSyncLastStep} · $stage', style: muted),
              ],
            ],
            if (raw != null && raw.isNotEmpty) ...[
              const SizedBox(height: 8),
              Text(
                explanation != raw ? explanation! : raw.split('\n').first,
                style: theme.textTheme.bodySmall?.copyWith(color: colors.error),
              ),
              const SizedBox(height: 6),
              TopologyDisclosureRow(
                label: l10n.deviceSpaceSyncRawError,
                expanded: _showRawError,
                onTap: () => setState(() => _showRawError = !_showRawError),
              ),
              if (_showRawError)
                SelectableText(raw, style: theme.textTheme.bodySmall),
            ],
            const SizedBox(height: 8),
            Wrap(
              alignment: WrapAlignment.spaceBetween,
              spacing: 8,
              runSpacing: 4,
              children: [
                Text(
                  widget.label,
                  style: muted,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                ),
                if (showEta)
                  Text.rich(
                    TextSpan(
                      style: muted,
                      children: [
                        TextSpan(text: '${l10n.deviceSpaceSyncEta} '),
                        TextSpan(
                          text: _duration((remaining / speed).ceil()),
                          style: number,
                        ),
                      ],
                    ),
                  ),
              ],
            ),
          ],
        ),
      ],
    );
  }
}

/// Format an estimated batch duration as minutes and seconds, with hours when needed.
String _duration(int seconds) {
  final time = Duration(seconds: seconds);
  final hours = time.inHours > 0 ? '${time.inHours}:' : '';
  return '$hours${time.inMinutes.remainder(60).toString().padLeft(2, '0')}:${time.inSeconds.remainder(60).toString().padLeft(2, '0')}';
}
