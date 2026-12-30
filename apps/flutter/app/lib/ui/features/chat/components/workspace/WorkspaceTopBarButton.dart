// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart';
import 'package:operit2/l10n/AppLocalization.dart';

class WorkspaceTopBarButton extends StatelessWidget {
  const WorkspaceTopBarButton({
    super.key,
    required this.open,
    required this.hasBoundWorkspace,
    required this.onPressed,
    this.iconPadding = EdgeInsets.zero,
  });

  final EdgeInsetsGeometry iconPadding;
  final bool open;
  final bool hasBoundWorkspace;
  final VoidCallback onPressed;

  /// Keeps the outer icon inset when plugins precede the workspace toggle.
  WorkspaceTopBarButton asTrailingAction() => WorkspaceTopBarButton(
    key: key,
    open: open,
    hasBoundWorkspace: hasBoundWorkspace,
    onPressed: onPressed,
    iconPadding: ThemeTopBarChrome.trailingIconPadding,
  );

  @override
  Widget build(BuildContext context) {
    return ThemeWorkspaceTopBarButton(
      iconPadding: iconPadding,
      open: open,
      hasBoundWorkspace: hasBoundWorkspace,
      onPressed: onPressed,
      tooltip: open
          ? context.l10n.workspaceClosePanel
          : context.l10n.workspaceOpenPanel,
    );
  }
}
