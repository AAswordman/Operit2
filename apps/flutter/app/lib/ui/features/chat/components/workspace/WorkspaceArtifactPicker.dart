import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'package:flutter/material.dart';

import 'WorkspaceArtifactOwner.dart';

/// Gives workspace artifact selectors the same header, row spacing and scroll limits.
class WorkspaceArtifactPicker extends StatelessWidget {
  /// Builds a content-sized dialog with an optional refresh action.
  const WorkspaceArtifactPicker({
    super.key,
    required this.title,
    required this.closeLabel,
    this.onRefresh,
    required this.child,
  });

  final String title;
  final String closeLabel;
  final VoidCallback? onRefresh;
  final Widget child;

  /// Keeps the title and controls visible while long lists scroll.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final headerAction = IconButton.styleFrom(
      minimumSize: const Size.square(kMinInteractiveDimension),
      visualDensity: VisualDensity.standard,
      iconSize: 20,
    );
    return Dialog(
      constraints: const BoxConstraints(maxWidth: 440, maxHeight: 480),
      insetPadding: const EdgeInsets.all(16),
      backgroundColor: theme.colorScheme.surfaceContainerLow,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(14)),
      child: SizedBox(
        width: 440,
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Padding(
              padding: const EdgeInsetsDirectional.fromSTEB(16, 4, 4, 4),
              child: Row(
                children: [
                  Expanded(
                    child: Semantics(
                      header: true,
                      child: Text(
                        title,
                        style: theme.textTheme.titleMedium,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                  ),
                  if (onRefresh != null)
                    IconButton(
                      onPressed: onRefresh,
                      tooltip: context.l10n.refresh,
                      style: headerAction,
                      icon: const Icon(Icons.refresh),
                    ),
                  IconButton(
                    onPressed: () => Navigator.pop(context),
                    tooltip: closeLabel,
                    style: headerAction,
                    icon: const Icon(Icons.close),
                  ),
                ],
              ),
            ),
            Flexible(
              child: SingleChildScrollView(
                padding: const EdgeInsets.fromLTRB(12, 0, 12, 12),
                child: IconTheme.merge(
                  data: const IconThemeData(size: 18),
                  child: ListTileTheme.merge(
                    dense: false,
                    minTileHeight: kMinInteractiveDimension,
                    minLeadingWidth: 20,
                    horizontalTitleGap: 12,
                    contentPadding: const EdgeInsets.symmetric(horizontal: 12),
                    titleTextStyle: theme.textTheme.bodyMedium,
                    subtitleTextStyle: theme.textTheme.bodySmall?.copyWith(
                      color: theme.colorScheme.onSurfaceVariant,
                    ),
                    visualDensity: VisualDensity.standard,
                    child: child,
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

/// Places a device name and all of its actions on the same columns.
class WorkspaceArtifactDeviceGroup extends StatelessWidget {
  /// Groups the available actions under their execution owner.
  const WorkspaceArtifactDeviceGroup({
    super.key,
    required this.owner,
    required this.children,
  });

  final WorkspaceArtifactOwner owner;
  final List<Widget> children;

  /// Separates device identity from the actionable rows.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    return Material(
      color: colors.surfaceContainerLow,
      shape: RoundedRectangleBorder(
        borderRadius: BorderRadius.circular(10),
        side: BorderSide(color: colors.outlineVariant),
      ),
      clipBehavior: Clip.antiAlias,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          ColoredBox(
            color: colors.surfaceContainerHigh,
            child: Semantics(
              header: true,
              child: ListTile(
                minTileHeight: 36,
                leading: Icon(
                  owner.isLocal ? Icons.devices_outlined : Icons.devices_other,
                ),
                title: Row(
                  children: [
                    Flexible(
                      child: Text(
                        owner.deviceName,
                        style: theme.textTheme.labelMedium,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                    const SizedBox(width: 8),
                    Flexible(
                      child: Text(
                        owner.isLocal
                            ? context.l10n.uiWorkspaceArtifactPickerChild(
                                (owner.platform).toString(),
                              )
                            : owner.platform,
                        style: theme.textTheme.labelSmall?.copyWith(
                          color: colors.onSurfaceVariant,
                        ),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
          ...children,
        ],
      ),
    );
  }
}

/// Highlights the first action for a device without adding a separate button.
class WorkspaceArtifactPrimaryAction extends StatelessWidget {
  /// Creates a full-width action for opening or creating an artifact.
  const WorkspaceArtifactPrimaryAction({
    super.key,
    required this.label,
    required this.icon,
    required this.onTap,
  });

  final String label;
  final IconData icon;
  final VoidCallback onTap;

  /// Uses the same row geometry as the other actions in the group.
  @override
  Widget build(BuildContext context) {
    final accent = Theme.of(context).colorScheme.primary;
    return ListTile(
      textColor: accent,
      iconColor: accent,
      leading: Icon(icon),
      trailing: const Icon(Icons.arrow_outward_rounded),
      title: Text(label, maxLines: 2, overflow: TextOverflow.ellipsis),
      onTap: onTap,
    );
  }
}

/// Uses a quiet, compact status row for picker loading, empty and error states.
class WorkspaceArtifactPickerStatus extends StatelessWidget {
  /// Places provider details below the readable summary when a query fails.
  const WorkspaceArtifactPickerStatus(this.message, {super.key, this.error});

  final String message;
  final Object? error;

  /// Announces status changes without showing an animated progress bar.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final failure = error;
    return Padding(
      padding: const EdgeInsetsDirectional.fromSTEB(12, 8, 12, 12),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Semantics(
            liveRegion: true,
            child: Text(
              message,
              style: theme.textTheme.bodySmall?.copyWith(
                color: failure == null
                    ? theme.colorScheme.onSurfaceVariant
                    : theme.colorScheme.error,
              ),
            ),
          ),
          if (failure != null)
            SelectableText('$failure', style: theme.textTheme.bodySmall),
        ],
      ),
    );
  }
}
