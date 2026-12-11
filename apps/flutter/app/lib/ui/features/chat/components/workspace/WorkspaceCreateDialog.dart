// ignore_for_file: file_names

import 'package:flutter/material.dart';
import '../../../../../l10n/generated/app_localizations.dart';

/// Displays the workspace creation form and owns its text controller.
class WorkspaceCreateDialog extends StatefulWidget {
  /// Creates the shared form for workspace creation and internal folder mounting.
  const WorkspaceCreateDialog({
    super.key,
    required this.onCreateWorkspace,
    this.mountFolder = false,
  });

  final Future<void> Function(String name, bool shared) onCreateWorkspace;
  final bool mountFolder;

  /// Creates the state that owns the workspace creation form.
  @override
  State<WorkspaceCreateDialog> createState() => _WorkspaceCreateDialogState();
}

/// Manages the workspace creation form lifecycle.
class _WorkspaceCreateDialogState extends State<WorkspaceCreateDialog> {
  final TextEditingController _nameController = TextEditingController();
  bool _dialogBusy = false;
  bool _shared = false;
  String? _dialogError;

  /// Submits the workspace name and closes the dialog after creation.
  Future<void> _submitCreateWorkspace() async {
    if (_dialogBusy) {
      return;
    }
    final l10n = AppLocalizations.of(context)!;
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
      await widget.onCreateWorkspace(name, _shared);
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
        setState(() => _dialogBusy = false);
      }
    }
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
    final l10n = AppLocalizations.of(context)!;
    return AlertDialog(
      title: Text(widget.mountFolder ? '新建内部文件夹' : l10n.workspaceCreateTitle),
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
                  labelText: widget.mountFolder
                      ? '文件夹名称'
                      : l10n.workspaceNameLabel,
                  hintText: l10n.workspaceNameHint,
                ),
              ),
              SwitchListTile(
                contentPadding: EdgeInsets.zero,
                title: const Text('共享文件'),
                subtitle: Text(
                  _shared ? '在同一 Space 的设备之间同步文件' : '文件保存在本设备，可用于 Git、依赖安装和构建',
                ),
                value: _shared,
                onChanged: _dialogBusy
                    ? null
                    : (value) => setState(() => _shared = value),
              ),
              if (_dialogError != null) ...<Widget>[
                const SizedBox(height: 10),
                Text(
                  _dialogError!,
                  style: TextStyle(color: Theme.of(context).colorScheme.error),
                ),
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
