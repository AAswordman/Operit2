// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import 'package:operit2/l10n/AppLocalization.dart';
import '../WorkspaceTabModels.dart';
import 'WorkspaceExternalOpenAction.dart';

/// Formats the stored byte count independently of the decoded preview.
String _fileSize(int bytes) {
  var value = bytes.toDouble();
  for (final unit in ['B', 'KiB', 'MiB', 'GiB', 'TiB']) {
    if (value < 1024 || unit == 'TiB') {
      return '${value.toStringAsFixed(value % 1 == 0 ? 0 : 1)} $unit';
    }
    value /= 1024;
  }
  throw StateError('Invalid file size');
}

class WorkspaceOpenOnlyPreview extends StatelessWidget {
  const WorkspaceOpenOnlyPreview({
    super.key,
    required this.tab,
    required this.icon,
    required this.title,
    required this.detail,
    required this.onOpenWorkspaceFile,
  });

  final WorkspaceTab tab;
  final IconData icon;
  final String title;
  final String detail;
  final Future<void> Function(String path) onOpenWorkspaceFile;

  @override
  Widget build(BuildContext context) {
    return WorkspaceOpenOnlyPreviewBody(
      tab: tab,
      icon: icon,
      title: title,
      detail: detail,
      onOpenWorkspaceFile: onOpenWorkspaceFile,
    );
  }
}

class WorkspaceOpenOnlyPreviewBody extends StatelessWidget {
  const WorkspaceOpenOnlyPreviewBody({
    super.key,
    required this.tab,
    required this.icon,
    required this.title,
    required this.detail,
    required this.onOpenWorkspaceFile,
  });

  final WorkspaceTab tab;
  final IconData icon;
  final String title;
  final String detail;
  final Future<void> Function(String path) onOpenWorkspaceFile;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final l10n = context.l10n;
    final filePath = tab.filePath;
    return Center(
      child: SingleChildScrollView(
        padding: const EdgeInsets.all(24),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Icon(icon, size: 44, color: theme.colorScheme.primary),
            const SizedBox(height: 12),
            SingleChildScrollView(
              scrollDirection: Axis.horizontal,
              child: Text(
                title,
                softWrap: false,
                style: theme.textTheme.titleMedium?.copyWith(
                  color: theme.colorScheme.onSurface,
                  fontWeight: OperitFontWeight.bold,
                ),
              ),
            ),
            const SizedBox(height: 6),
            Text(
              tab.fileAccess == null
                  ? detail
                  : '${_fileSize(tab.fileAccess!.size)} · $detail',
              textAlign: TextAlign.center,
              style: theme.textTheme.bodySmall?.copyWith(
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
            if (filePath != null) ...<Widget>[
              const SizedBox(height: 16),
              WorkspaceLocalFileAction(
                tab: tab,
                identity: (tab.identityToken, filePath, tab.absolutePath),
                open: () =>
                    onOpenWorkspaceFile(tab.fileAccess?.localPath ?? filePath),
              ),
              if (tab.fileAccess?.download != null) ...[
                const SizedBox(height: 8),
                Text(
                  l10n.workspaceTemporaryCopy,
                  textAlign: TextAlign.center,
                  style: theme.textTheme.bodySmall,
                ),
              ],
            ],
          ],
        ),
      ),
    );
  }
}
