// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../l10n/generated/app_localizations.dart';

/// Explains the first local download before enabling automatic file syncing.
class ChatFileDownloadDialog extends StatelessWidget {
  const ChatFileDownloadDialog({
    super.key,
    required this.downloadBytes,
    required this.fileCount,
  });

  final int downloadBytes;
  final int fileCount;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    final megabytes = (downloadBytes / 1000000).toStringAsFixed(2);
    final narrow = MediaQuery.sizeOf(context).width < 480;
    final download = FilledButton.icon(
      onPressed: () => Navigator.of(context).pop(true),
      icon: const Icon(Icons.download_rounded, size: 18),
      label: Text(l10n.chatFileDownloadConfirm),
      style: FilledButton.styleFrom(minimumSize: const Size(0, 44)),
    );
    final later = TextButton(
      onPressed: () => Navigator.of(context).pop(false),
      child: Text(l10n.chatFileDownloadLater),
    );
    return Dialog(
      insetPadding: EdgeInsets.symmetric(
        horizontal: narrow ? 20 : 40,
        vertical: 24,
      ),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 440),
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(24),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Row(
                children: [
                  DecoratedBox(
                    decoration: BoxDecoration(
                      color: colors.primaryContainer,
                      borderRadius: BorderRadius.circular(12),
                    ),
                    child: Padding(
                      padding: const EdgeInsets.all(10),
                      child: Icon(
                        Icons.cloud_download_outlined,
                        color: colors.onPrimaryContainer,
                        size: 24,
                      ),
                    ),
                  ),
                  const SizedBox(width: 12),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          l10n.chatFileDownloadTitle,
                          style: theme.textTheme.titleMedium?.copyWith(
                            fontWeight: OperitFontWeight.bold,
                          ),
                        ),
                        const SizedBox(height: 3),
                        Text(
                          l10n.chatFileDownloadSubtitle,
                          style: theme.textTheme.bodySmall?.copyWith(
                            color: colors.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                ],
              ),
              const SizedBox(height: 24),
              Container(
                width: double.infinity,
                padding: const EdgeInsets.all(20),
                decoration: BoxDecoration(
                  color: colors.surfaceContainerLow,
                  borderRadius: BorderRadius.circular(16),
                ),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Text(
                      l10n.chatFileDownloadEstimate,
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                    const SizedBox(height: 6),
                    Text(
                      '$megabytes MB',
                      style: theme.textTheme.headlineMedium?.copyWith(
                        fontWeight: OperitFontWeight.bold,
                      ),
                    ),
                    const SizedBox(height: 4),
                    Text(
                      l10n.chatFileDownloadCount(fileCount),
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: colors.onSurfaceVariant,
                      ),
                    ),
                  ],
                ),
              ),
              const SizedBox(height: 20),
              _Detail(
                icon: Icons.sync_rounded,
                title: l10n.chatFileDownloadAutoTitle,
                body: l10n.chatFileDownloadAutoBody,
              ),
              const SizedBox(height: 16),
              _Detail(
                icon: Icons.folder_outlined,
                title: l10n.chatFileDownloadMountTitle,
                body: l10n.chatFileDownloadMountBody,
              ),
              const SizedBox(height: 20),
              Text(
                l10n.chatFileDownloadEstimateHint,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: colors.onSurfaceVariant,
                  height: 1.5,
                ),
              ),
              const SizedBox(height: 24),
              if (narrow) ...[
                SizedBox(width: double.infinity, child: download),
                const SizedBox(height: 4),
                Center(child: later),
              ] else
                Row(
                  mainAxisAlignment: MainAxisAlignment.end,
                  children: [later, const SizedBox(width: 8), download],
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _Detail extends StatelessWidget {
  const _Detail({required this.icon, required this.title, required this.body});
  final IconData icon;
  final String title;
  final String body;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Padding(
          padding: const EdgeInsets.only(top: 2),
          child: Icon(
            icon,
            size: 19,
            color: theme.colorScheme.onSurfaceVariant,
          ),
        ),
        const SizedBox(width: 12),
        Expanded(
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              Text(
                title,
                style: theme.textTheme.bodyMedium?.copyWith(
                  fontWeight: OperitFontWeight.medium,
                ),
              ),
              const SizedBox(height: 3),
              Text(
                body,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: theme.colorScheme.onSurfaceVariant,
                  height: 1.5,
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}
