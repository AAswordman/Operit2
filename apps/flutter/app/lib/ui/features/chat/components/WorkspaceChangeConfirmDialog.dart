// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/core/logging/ClientLogger.dart';

import '../viewmodel/ChatViewModel.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

enum WorkspaceChangeConfirmMode { rollback, editAndResend }

class WorkspaceChangeConfirmDialog extends StatefulWidget {
  const WorkspaceChangeConfirmDialog({
    super.key,
    required this.mode,
    required this.changes,
    required this.onConfirm,
  });

  final WorkspaceChangeConfirmMode mode;
  final List<WorkspaceFileChange> changes;
  final Future<void> Function() onConfirm;

  /// Runs the chat action directly when its file snapshot is no longer available.
  static Future<void> confirmIfAvailable({
    required BuildContext context,
    required WorkspaceChangeConfirmMode mode,
    required List<WorkspaceFileChange>? changes,
    required Future<void> Function() onConfirm,
  }) async {
    if (changes == null) {
      await onConfirm();
      return;
    }
    await showOperitDialog<void>(
      context: context,
      builder: (_) => WorkspaceChangeConfirmDialog(
        mode: mode,
        changes: changes,
        onConfirm: onConfirm,
      ),
    );
  }

  /// Creates the state that owns the pending mutation and its visible failure.
  @override
  State<WorkspaceChangeConfirmDialog> createState() =>
      _WorkspaceChangeConfirmDialogState();
}

class _WorkspaceChangeConfirmDialogState
    extends State<WorkspaceChangeConfirmDialog> {
  bool _submitting = false;
  String? _error;

  /// Awaits one mutation and keeps its actual error visible without closing the dialog.
  Future<void> _confirm() async {
    if (_submitting) return;
    setState(() {
      _submitting = true;
      _error = null;
    });
    try {
      await widget.onConfirm();
      if (mounted) Navigator.of(context).pop();
    } catch (error, stackTrace) {
      ClientLogger.e(
        'Failed to rewind chat history',
        tag: 'WorkspaceChangeConfirmDialog',
        error: error,
        stackTrace: stackTrace,
      );
      if (mounted) {
        setState(() {
          _submitting = false;
          _error = error.toString();
        });
      }
    }
  }

  /// Builds a bounded confirmation dialog with a scrollable file change list.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final title = switch (widget.mode) {
      WorkspaceChangeConfirmMode.rollback => l10n.chatRollbackConfirmTitle,
      WorkspaceChangeConfirmMode.editAndResend => l10n.chatResendConfirmTitle,
    };
    final message = switch (widget.mode) {
      WorkspaceChangeConfirmMode.rollback => l10n.chatRollbackConfirmMessage,
      WorkspaceChangeConfirmMode.editAndResend => l10n.chatResendConfirmMessage,
    };
    final confirmText = switch (widget.mode) {
      WorkspaceChangeConfirmMode.rollback => l10n.chatRollbackConfirm,
      WorkspaceChangeConfirmMode.editAndResend => l10n.chatSaveResend,
    };

    return PopScope(
      canPop: !_submitting,
      child: AlertDialog(
        title: Text(title),
        content: ConstrainedBox(
          // A tight width keeps AlertDialog's intrinsic sizing out of the lazy list.
          constraints: const BoxConstraints(
            minWidth: 520,
            maxWidth: 520,
            maxHeight: 420,
          ),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text(message),
              if (_error != null) ...<Widget>[
                const SizedBox(height: 12),
                Text(_error!, style: TextStyle(color: colorScheme.error)),
              ],
              const SizedBox(height: 12),
              if (widget.changes.isEmpty)
                Text(
                  l10n.chatNoWorkspaceChanges,
                  style: theme.textTheme.bodyMedium?.copyWith(
                    color: colorScheme.onSurfaceVariant,
                  ),
                )
              else
                Flexible(
                  child: ListView.separated(
                    shrinkWrap: true,
                    itemCount: widget.changes.length,
                    separatorBuilder: (context, index) =>
                        const Divider(height: 1),
                    itemBuilder: (context, index) {
                      final change = widget.changes[index];
                      return ListTile(
                        dense: true,
                        contentPadding: EdgeInsets.zero,
                        leading: Icon(
                          _iconForChange(change.changeType),
                          size: 18,
                          color: colorScheme.primary,
                        ),
                        title: Text(
                          change.path,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                        ),
                        subtitle: Text(
                          l10n.chatWorkspaceChangeLines(
                            change.changeType.toString(),
                            change.changedLines,
                          ),
                        ),
                      );
                    },
                  ),
                ),
            ],
          ),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: _submitting ? null : () => Navigator.of(context).pop(),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: _submitting ? null : _confirm,
            child: Text(confirmText),
          ),
        ],
      ),
    );
  }
}

IconData _iconForChange(Object? changeType) {
  final type = changeType.toString().toLowerCase();
  if (type.contains('delete')) {
    return Icons.delete_outline;
  }
  if (type.contains('create') || type.contains('add')) {
    return Icons.add_circle_outline;
  }
  return Icons.edit_outlined;
}
