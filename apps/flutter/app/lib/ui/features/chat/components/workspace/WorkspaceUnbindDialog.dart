// ignore_for_file: file_names

import 'package:flutter/material.dart';

import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../common/components/M3LoadingIndicator.dart';

/// Confirms a workspace or folder detachment and keeps failures available for retry.
class WorkspaceUnbindDialog extends StatefulWidget {
  /// Uses the selected folder name when detaching a folder from the workspace.
  const WorkspaceUnbindDialog({
    super.key,
    required this.onUnbindWorkspace,
    this.folderName,
  });

  final Future<void> Function() onUnbindWorkspace;
  final String? folderName;

  @override
  State<WorkspaceUnbindDialog> createState() => _WorkspaceUnbindDialogState();
}

class _WorkspaceUnbindDialogState extends State<WorkspaceUnbindDialog> {
  bool _unbinding = false;
  String? _error;

  Future<void> _unbind() async {
    if (_unbinding) {
      return;
    }
    setState(() {
      _unbinding = true;
      _error = null;
    });
    try {
      await widget.onUnbindWorkspace();
      if (mounted) {
        Navigator.of(context).pop();
      }
    } catch (error) {
      if (mounted) {
        setState(() {
          _unbinding = false;
          _error = error.toString();
        });
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final folderName = widget.folderName;
    final title = folderName == null
        ? l10n.workspaceUnbindTitle
        : l10n.workspaceUnmountFolder;
    return PopScope(
      canPop: !_unbinding,
      child: AlertDialog(
        title: Text(title),
        content: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Text(
              folderName == null
                  ? l10n.workspaceUnbindConfirmation
                  : l10n.workspaceUnmountFolderConfirmation(folderName),
            ),
            if (_error != null) ...[
              const SizedBox(height: 12),
              Text(
                folderName == null
                    ? '${l10n.workspaceUnbindFailed}\n$_error'
                    : _error!,
                style: TextStyle(color: Theme.of(context).colorScheme.error),
              ),
            ],
          ],
        ),
        actions: <Widget>[
          TextButton(
            onPressed: _unbinding ? null : () => Navigator.of(context).pop(),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: _unbinding ? null : _unbind,
            child: _unbinding
                ? const SizedBox.square(
                    dimension: 18,
                    child: M3LoadingIndicator(strokeWidth: 2),
                  )
                : Text(title),
          ),
        ],
      ),
    );
  }
}
