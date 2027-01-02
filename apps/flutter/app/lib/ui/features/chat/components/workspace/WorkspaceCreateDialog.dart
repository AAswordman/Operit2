// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit_folder_access/operit_folder_access.dart';

/// Displays the workspace creation form and owns its text controller.
class WorkspaceCreateDialog extends StatefulWidget {
  /// Creates a named workspace with both internal storage scopes, or binds a
  /// user-selected local folder through the same creation flow.
  const WorkspaceCreateDialog({super.key, required this.onCreateWorkspace});

  /// Receives the workspace name and an optional encoded folder mount source.
  /// A null source keeps the original internal workspace creation logic.
  final Future<void> Function(String name, String? folderSource)
  onCreateWorkspace;

  /// Creates the state that owns the workspace creation form.
  @override
  State<WorkspaceCreateDialog> createState() => _WorkspaceCreateDialogState();
}

/// Manages the workspace creation form lifecycle.
class _WorkspaceCreateDialogState extends State<WorkspaceCreateDialog> {
  final TextEditingController _nameController = TextEditingController();
  FolderMountSource? _selectedFolder;
  bool _dialogBusy = false;
  bool _pickingFolder = false;
  String? _dialogError;

  /// Submits the workspace name and optional folder source, then closes the dialog.
  Future<void> _submitCreateWorkspace() async {
    if (_dialogBusy) {
      return;
    }
    final l10n = context.l10n;
    final name = _nameController.text.trim();
    if (name.isEmpty) {
      setState(() => _dialogError = l10n.workspaceNameHint);
      return;
    }
    setState(() {
      _dialogBusy = true;
      _dialogError = null;
    });
    try {
      await widget.onCreateWorkspace(name, _selectedFolder?.encode());
      if (mounted) {
        Navigator.of(context).pop();
      }
    } catch (error, stackTrace) {
      debugPrint('Workspace creation failed: $error\n$stackTrace');
      if (mounted) {
        setState(() => _dialogError = error.toString());
      }
    } finally {
      if (mounted) {
        setState(() {
          _dialogBusy = false;
        });
      }
    }
  }

  /// Opens the system folder picker without leaving the creation dialog.
  Future<void> _pickFolder() async {
    if (_dialogBusy || _pickingFolder) {
      return;
    }
    setState(() {
      _pickingFolder = true;
      _dialogError = null;
    });
    try {
      final source = await OperitFolderAccess.pickWorkspaceDirectory();
      if (!mounted || source == null) return;
      setState(() {
        _selectedFolder = source;
        if (_nameController.text.trim().isEmpty ||
            _nameController.text == _selectedFolder?.name) {
          _nameController.text = source.name;
        }
      });
    } catch (error) {
      if (mounted) {
        setState(() => _dialogError = error.toString());
      }
    } finally {
      if (mounted) {
        setState(() => _pickingFolder = false);
      }
    }
  }

  /// Clears the selected folder and returns to internal workspace creation.
  void _clearFolder() {
    setState(() {
      _selectedFolder = null;
      _dialogError = null;
    });
  }

  /// Releases the controller owned by the dialog state.
  @override
  void dispose() {
    _nameController.dispose();
    super.dispose();
  }

  /// Builds the workspace creation form.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final folder = _selectedFolder;
    return AlertDialog(
      title: Text(l10n.workspaceCreateTitle),
      content: SizedBox(
        width: 420,
        child: SingleChildScrollView(
          child: Column(
            mainAxisSize: MainAxisSize.min,
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              TextField(
                controller: _nameController,
                autofocus: true,
                enabled: !_dialogBusy,
                decoration: InputDecoration(
                  labelText: l10n.workspaceNameLabel,
                  hintText: l10n.workspaceNameHint,
                ),
              ),
              const SizedBox(height: 12),
              Text(
                folder == null
                    ? l10n.workspaceCreateDualScopeHint
                    : '将使用所选本机文件夹作为工作区目录，并保留原有工作区创建配置。',
                style: theme.textTheme.bodySmall?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
              ),
              const SizedBox(height: 10),
              Row(
                children: <Widget>[
                  OutlinedButton.icon(
                    onPressed: _dialogBusy || _pickingFolder
                        ? null
                        : _pickFolder,
                    icon: const Icon(Icons.folder_open_outlined, size: 18),
                    label: Text(
                      _pickingFolder ? '选择中…' : l10n.workspacePickLocalFolder,
                    ),
                  ),
                  if (folder != null) ...<Widget>[
                    const SizedBox(width: 8),
                    TextButton.icon(
                      onPressed: _dialogBusy ? null : _clearFolder,
                      icon: const Icon(Icons.close_rounded, size: 16),
                      label: const Text('改用内部创建'),
                    ),
                  ],
                ],
              ),
              if (folder != null) ...<Widget>[
                const SizedBox(height: 8),
                Container(
                  width: double.infinity,
                  padding: const EdgeInsets.symmetric(
                    horizontal: 10,
                    vertical: 8,
                  ),
                  decoration: BoxDecoration(
                    color: scheme.surfaceContainerHighest,
                    borderRadius: BorderRadius.circular(8),
                  ),
                  child: Text(
                    folder.root,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.bodySmall,
                  ),
                ),
              ],
              if (_dialogError != null) ...<Widget>[
                const SizedBox(height: 10),
                Text(_dialogError!, style: TextStyle(color: scheme.error)),
              ],
              const SizedBox(height: 14),
            ],
          ),
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: _dialogBusy ? null : () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
        FilledButton(
          onPressed: _dialogBusy ? null : _submitCreateWorkspace,
          child: Text(l10n.create),
        ),
      ],
    );
  }
}
