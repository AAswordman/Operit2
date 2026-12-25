// ignore_for_file: file_names

import 'package:flutter/foundation.dart' show AsyncCallback;
import 'package:flutter/material.dart';

import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../../theme/OperitGlassSurface.dart';
import 'WorkspaceExternalOpenAction.dart';
import '../WorkspaceTabModels.dart';

class WorkspaceFilePreviewActionBar extends StatelessWidget {
  const WorkspaceFilePreviewActionBar({
    super.key,
    required this.canOpenInBrowser,
    required this.onOpenInBrowser,
    this.openInBrowserTooltip,
    this.canOpenWorkspaceFile = false,
    this.onOpenWorkspaceFile,
    this.workspaceFileIdentity,
    this.tab,
  });

  final bool canOpenInBrowser;
  final VoidCallback onOpenInBrowser;
  final String? openInBrowserTooltip;
  final bool canOpenWorkspaceFile;
  final AsyncCallback? onOpenWorkspaceFile;
  final Object? workspaceFileIdentity;
  final WorkspaceTab? tab;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final l10n = context.l10n;
    return OperitGlassSurface(
      color: theme.colorScheme.surfaceContainerLowest.withValues(alpha: 0.58),
      layer: OperitGlassSurfaceLayer.control,
      border: Border(
        bottom: BorderSide(
          color: theme.colorScheme.outlineVariant.withValues(alpha: 0.36),
        ),
      ),
      child: SizedBox(
        height: 34,
        child: Row(
          mainAxisAlignment: MainAxisAlignment.end,
          children: <Widget>[
            if (canOpenWorkspaceFile)
              Flexible(
                child: WorkspaceLocalFileAction(
                  tab: tab,
                  identity: workspaceFileIdentity ?? 'workspace-open',
                  open: onOpenWorkspaceFile,
                  compact: true,
                ),
              ),
            IconButton(
              tooltip: openInBrowserTooltip ?? l10n.openInBrowser,
              onPressed: canOpenInBrowser ? onOpenInBrowser : null,
              icon: const Icon(Icons.open_in_browser, size: 18),
              visualDensity: VisualDensity.compact,
              style: const ButtonStyle(
                tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              ),
              padding: EdgeInsets.zero,
              constraints: const BoxConstraints.tightFor(width: 32, height: 32),
            ),
            const SizedBox(width: 6),
          ],
        ),
      ),
    );
  }
}
