// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_folder_access/operit_folder_access.dart';

import '../../../core/proxy/generated/CoreProxyClients.g.dart'
    show GeneratedChatRuntimeHolderMainCoreProxy;
import '../../features/chat/components/WorkspaceShell.dart';
import '../../features/chat/components/workspace/WorkspaceUnbindDialog.dart';

import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import 'package:operit2/l10n/AppLocalization.dart';
import '../../common/components/OperitDialog.dart';
import '../../features/settings/components/SettingsSatinControls.dart';
import '../../features/chat/components/workspace/WorkspaceOverviewModels.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

enum ConversationAction {
  searchMessages,
  viewFavorites,
  openInWindow,
  rename,
  moveUp,
  moveDown,
  bindWorkspace,
  moveToWorkspace,
  togglePinned,
  toggleLocked,
  promoteToRoot,
  unbindWorkspace,
  delete,
}

class RenameConversationDialog extends StatefulWidget {
  const RenameConversationDialog({super.key, required this.history});

  final core_proxy.ChatHistoryListItem history;

  @override
  State<RenameConversationDialog> createState() =>
      _RenameConversationDialogState();
}

class _RenameConversationDialogState extends State<RenameConversationDialog> {
  late final TextEditingController _controller = TextEditingController(
    text: widget.history.title,
  );

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return AlertDialog(
      title: Text(l10n.renameConversationTitle),
      content: TextField(
        controller: _controller,
        autofocus: true,
        decoration: InputDecoration(labelText: l10n.newTitleLabel),
        textInputAction: TextInputAction.done,
        onSubmitted: (value) => Navigator.of(context).pop(value),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
        FilledButton(
          onPressed: () => Navigator.of(context).pop(_controller.text),
          child: Text(l10n.save),
        ),
      ],
    );
  }
}

class DeleteConversationDialog extends StatelessWidget {
  const DeleteConversationDialog({super.key, required this.history});

  final core_proxy.ChatHistoryListItem history;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return AlertDialog(
      title: Text(l10n.deleteConversationTitle),
      content: Text(l10n.deleteConversationMessage(history.title)),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: Text(l10n.cancel),
        ),
        TextButton(
          onPressed: () => Navigator.of(context).pop(true),
          style: TextButton.styleFrom(
            foregroundColor: Theme.of(context).colorScheme.error,
          ),
          child: Text(l10n.delete),
        ),
      ],
    );
  }
}

class WorkspaceSettingsDialog extends StatefulWidget {
  /// Edits the selected workspace independently of the active conversation.
  const WorkspaceSettingsDialog({
    super.key,
    required this.workspace,
    required this.core,
  });

  final core_proxy.Workspace workspace;
  final GeneratedChatRuntimeHolderMainCoreProxy core;

  /// Opens the settings modal without changing the selected conversation.
  static Future<void> show(
    BuildContext context,
    core_proxy.Workspace workspace,
    GeneratedChatRuntimeHolderMainCoreProxy core,
  ) => showSatinModalDialog<void>(
    context: context,
    builder: (_) => WorkspaceSettingsDialog(workspace: workspace, core: core),
  );

  /// Keeps the latest committed folder list while the dialog is open.
  @override
  State<WorkspaceSettingsDialog> createState() =>
      _WorkspaceSettingsDialogState();
}

class _WorkspaceSettingsDialogState extends State<WorkspaceSettingsDialog> {
  late core_proxy.Workspace workspace = widget.workspace;
  bool _adding = false;
  String? _error;

  /// Passes the authorized selection to the core for persistent VFS registration.
  Future<void> _addFolder() async {
    setState(() {
      _adding = true;
      _error = null;
    });
    try {
      final source = await OperitFolderAccess.pickWorkspaceDirectory();
      if (!mounted || source == null) return;
      final updated = await widget.core.mountWorkspaceFolder(
        workspaceId: workspace.id,
        source: source.encode(),
      );
      if (mounted) setState(() => workspace = updated);
    } catch (error) {
      if (mounted) setState(() => _error = error.toString());
    } finally {
      if (mounted) setState(() => _adding = false);
    }
  }

  /// Confirms detachment and protects unsaved edits in the selected workspace.
  Future<void> _removeFolder(core_proxy.WorkspaceFolder folder) async {
    await showOperitDialog<void>(
      context: context,
      barrierDismissible: false,
      builder: (context) => WorkspaceUnbindDialog(
        folderName: folder.name,
        onUnbindWorkspace: () async {
          final session = WorkspaceShell.sessions.forWorkspace(
            workspace.folders.first.path,
          );
          if (session != null && session.hasUnsavedFolderEdits(folder.name)) {
            throw StateError(context.l10n.workspacePluginUnsavedChanges);
          }
          final updated = await widget.core.unmountWorkspaceFolder(
            workspaceId: workspace.id,
            folderName: folder.name,
            folderPath: folder.path,
          );
          if (mounted)
            setState(() {
              workspace = updated;
              _error = null;
            });
        },
      ),
    );
  }

  /// Keeps the workspace identity and close button above the scrolling folders.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final folders = workspace.folders;
    return SatinModalShell(
      width: 520,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(20, 16, 16, 14),
            child: Row(
              children: [
                Icon(
                  Icons.folder_open_rounded,
                  color: theme.colorScheme.primary,
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        l10n.workspaceSetupTitle,
                        style: theme.textTheme.titleMedium,
                      ),
                      Text(
                        workspace.name,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: theme.colorScheme.onSurfaceVariant,
                        ),
                      ),
                    ],
                  ),
                ),
                SatinModalIconButton(
                  icon: Icons.add_rounded,
                  iconSize: 20,
                  tooltip: l10n.workspaceAddFolderTitle,
                  onPressed: _adding ? null : _addFolder,
                ),
                const SizedBox(width: 8),
                SatinModalIconButton(
                  icon: Icons.close_rounded,
                  tooltip: l10n.close,
                  onPressed: () => Navigator.of(context).pop(),
                ),
              ],
            ),
          ),
          Flexible(
            child: SingleChildScrollView(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 16),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: [
                  if (_error case final message?)
                    Text(
                      message,
                      style: TextStyle(color: theme.colorScheme.error),
                    ),
                  if (folders.isEmpty)
                    Text(l10n.uiWorkspaceHomeContentChildren3),
                  for (final (index, folder) in folders.indexed) ...[
                    if (index > 0) const SizedBox(height: 10),
                    _folderDetails(context, folder),
                  ],
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  /// Pairs each folder with its scope, selectable path and detach control.
  Widget _folderDetails(
    BuildContext context,
    core_proxy.WorkspaceFolder folder,
  ) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final (icon, scope) = switch (WorkspaceMountedFolder.sharedForPath(
      folder.path,
    )) {
      true => (Icons.cloud_sync_outlined, l10n.workspaceScopeSharedShort),
      false => (Icons.computer_rounded, l10n.workspaceScopeNonSharedShort),
      null => (Icons.folder_shared_outlined, l10n.workspaceScopeExternalShort),
    };
    final last = workspace.folders.length == 1;
    return SatinSectionCard(
      key: ValueKey(folder.path),
      margin: EdgeInsets.zero,
      icon: icon,
      title: folder.name,
      action: Flexible(
        child: Row(
          mainAxisAlignment: MainAxisAlignment.end,
          children: [
            Flexible(
              child: Container(
                decoration: ShapeDecoration(
                  color: scheme.primary.withValues(alpha: 0.11),
                  shape: const StadiumBorder(),
                ),
                padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 3),
                child: Text(
                  scope,
                  style: theme.textTheme.labelSmall?.copyWith(
                    color: scheme.primary,
                  ),
                ),
              ),
            ),
            const SizedBox(width: 10),
            SatinModalIconButton(
              icon: Icons.remove_rounded,
              iconSize: 18,
              tooltip: last
                  ? l10n.workspaceKeepOneFolder
                  : l10n.workspaceUnmountFolder,
              onPressed: last || _adding ? null : () => _removeFolder(folder),
            ),
          ],
        ),
      ),
      children: [
        SelectableText(
          folder.path,
          style: theme.textTheme.bodySmall?.copyWith(
            color: scheme.onSurfaceVariant,
          ),
        ),
      ],
    );
  }
}

class DeleteWorkspaceDialog extends StatelessWidget {
  const DeleteWorkspaceDialog({
    super.key,
    required this.name,
    this.recordMissing = false,
  });

  final String name;
  final bool recordMissing;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return AlertDialog(
      title: Text(context.l10n.uiDrawerContentLabel2),
      content: Text(
        recordMissing
            ? l10n.drawerDeleteWorkspaceMissingRecordConfirm
            : l10n.drawerDeleteWorkspaceConfirm(name),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(false),
          child: Text(l10n.cancel),
        ),
        TextButton(
          onPressed: () => Navigator.of(context).pop(true),
          style: TextButton.styleFrom(
            foregroundColor: Theme.of(context).colorScheme.error,
          ),
          child: Text(l10n.delete),
        ),
      ],
    );
  }
}

class ConversationActionDialog extends StatelessWidget {
  const ConversationActionDialog({
    super.key,
    required this.history,
    required this.canOpenInWindow,
    required this.canMoveUp,
    required this.canMoveDown,
    this.canMoveToWorkspace = false,
  });

  final core_proxy.ChatHistoryListItem history;
  final bool canOpenInWindow;
  final bool canMoveUp;
  final bool canMoveDown;
  final bool canMoveToWorkspace;

  /// Offers chat actions and explicit detachment for existing workspace bindings.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    return OperitDialogScaffold(
      title: l10n.chatHistory,
      maxWidth: 420,
      // A finite height puts the action list in a loose [Flexible]. The list
      // then scrolls on a short window instead of pushing Cancel past the
      // dialog's max height.
      maxHeight: MediaQuery.sizeOf(context).height,
      expandContent: false,
      contentPadding: const EdgeInsets.fromLTRB(8, 12, 8, 8),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(l10n.cancel),
        ),
      ],
      child: SingleChildScrollView(
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 0, 16, 8),
              child: Text(
                history.title,
                maxLines: 2,
                overflow: TextOverflow.ellipsis,
                textAlign: TextAlign.center,
                style: Theme.of(context).textTheme.titleMedium?.copyWith(
                  color: Theme.of(context).colorScheme.onSurfaceVariant,
                ),
              ),
            ),
            _ConversationActionTile(
              icon: Icons.search_rounded,
              label: l10n.messageLocatorSearchMessages,
              onTap: () =>
                  Navigator.of(context).pop(ConversationAction.searchMessages),
            ),
            _ConversationActionTile(
              icon: Icons.star_outline_rounded,
              label: l10n.messageLocatorViewFavorites,
              onTap: () =>
                  Navigator.of(context).pop(ConversationAction.viewFavorites),
            ),
            const Divider(height: 16),
            if (canOpenInWindow)
              _ConversationActionTile(
                icon: Icons.open_in_new,
                label: context.l10n.uiDrawerContentDialogsLabel,
                onTap: () =>
                    Navigator.of(context).pop(ConversationAction.openInWindow),
              ),
            _ConversationActionTile(
              icon: Icons.edit,
              label: l10n.editTitle,
              onTap: () => Navigator.of(context).pop(ConversationAction.rename),
            ),
            _ConversationActionTile(
              icon: Icons.keyboard_arrow_up,
              label: l10n.moveUp,
              onTap: canMoveUp
                  ? () => Navigator.of(context).pop(ConversationAction.moveUp)
                  : null,
            ),
            _ConversationActionTile(
              icon: Icons.keyboard_arrow_down,
              label: l10n.moveDown,
              onTap: canMoveDown
                  ? () => Navigator.of(context).pop(ConversationAction.moveDown)
                  : null,
            ),
            _ConversationActionTile(
              icon: Icons.folder_open_outlined,
              label: context.l10n.uiCollapsedDrawerContentLabel,
              onTap: () =>
                  Navigator.of(context).pop(ConversationAction.bindWorkspace),
            ),
            if (canMoveToWorkspace)
              _ConversationActionTile(
                icon: Icons.drive_file_move_outlined,
                label: context.l10n.uiDrawerContentDialogsLabel2,
                onTap: () => Navigator.of(
                  context,
                ).pop(ConversationAction.moveToWorkspace),
              ),
            _ConversationActionTile(
              icon: Icons.push_pin,
              label: history.pinned ? l10n.unpin : l10n.pin,
              onTap: () =>
                  Navigator.of(context).pop(ConversationAction.togglePinned),
            ),
            _ConversationActionTile(
              icon: history.locked ? Icons.lock_open : Icons.lock,
              label: history.locked ? l10n.unlock : l10n.lock,
              onTap: () =>
                  Navigator.of(context).pop(ConversationAction.toggleLocked),
            ),
            if (history.workspaceId?.trim().isNotEmpty == true)
              _ConversationActionTile(
                icon: Icons.link_off,
                label: l10n.workspaceUnbindTitle,
                onTap: () => Navigator.of(
                  context,
                ).pop(ConversationAction.unbindWorkspace),
              ),
            if (history.parentChatId != null)
              _ConversationActionTile(
                icon: Icons.vertical_align_top,
                label: l10n.chatPromoteToRoot,
                onTap: () =>
                    Navigator.of(context).pop(ConversationAction.promoteToRoot),
              ),
            _ConversationActionTile(
              icon: Icons.delete_outline,
              label: l10n.delete,
              danger: true,
              onTap: () => Navigator.of(context).pop(ConversationAction.delete),
            ),
          ],
        ),
      ),
    );
  }
}

class _ConversationActionTile extends StatelessWidget {
  const _ConversationActionTile({
    required this.icon,
    required this.label,
    required this.onTap,
    this.danger = false,
  });

  final IconData icon;
  final String label;
  final VoidCallback? onTap;
  final bool danger;

  @override
  Widget build(BuildContext context) {
    final color = danger
        ? Theme.of(context).colorScheme.error
        : Theme.of(context).colorScheme.primary;
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
      child: Material(
        color: danger
            ? Theme.of(
                context,
              ).colorScheme.errorContainer.withValues(alpha: 0.5)
            : Theme.of(
                context,
              ).colorScheme.surfaceContainerHighest.withValues(alpha: 0.5),
        borderRadius: BorderRadius.circular(12),
        child: ListTile(
          enabled: onTap != null,
          dense: true,
          leading: Icon(icon, color: color),
          title: Text(label),
          onTap: onTap,
          shape: RoundedRectangleBorder(
            borderRadius: BorderRadius.circular(12),
          ),
        ),
      ),
    );
  }
}

class WorkspacePickerDialog extends StatelessWidget {
  /// Creates a compact picker for registered workspaces.
  const WorkspacePickerDialog({
    super.key,
    required this.workspaces,
    this.currentWorkspaceId,
    this.title,
  });

  final List<core_proxy.Workspace> workspaces;
  final String? currentWorkspaceId;
  final String? title;

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final choices = workspaces
        .where((workspace) => workspace.id != currentWorkspaceId)
        .toList(growable: false);
    return AlertDialog(
      title: Text(title ?? l10n.uiDrawerContentDialogsLabel2),
      titleTextStyle: Theme.of(context).textTheme.titleMedium,
      titlePadding: const EdgeInsets.fromLTRB(20, 16, 20, 8),
      contentPadding: const EdgeInsets.fromLTRB(12, 4, 12, 8),
      actionsPadding: const EdgeInsets.fromLTRB(12, 0, 12, 8),
      content: SizedBox(
        width: 320,
        child: ConstrainedBox(
          constraints: const BoxConstraints(maxHeight: 320),
          child: choices.isEmpty
              ? Padding(
                  padding: const EdgeInsets.all(8),
                  child: Text(l10n.drawerNoAvailableWorkspaces),
                )
              : ListView.separated(
                  shrinkWrap: true,
                  padding: EdgeInsets.zero,
                  itemCount: choices.length,
                  separatorBuilder: (_, _) => const Divider(height: 1),
                  itemBuilder: (context, index) {
                    final workspace = choices[index];
                    final folderSummary = workspace.folders
                        .map((folder) => folder.path)
                        .join(' · ');
                    return ListTile(
                      dense: true,
                      contentPadding: const EdgeInsets.symmetric(horizontal: 8),
                      minLeadingWidth: 20,
                      horizontalTitleGap: 10,
                      leading: const Icon(
                        Icons.folder_special_outlined,
                        size: 20,
                      ),
                      title: Text(
                        workspace.name,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                      subtitle: Text(
                        folderSummary,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                      onTap: () => Navigator.of(context).pop(workspace.id),
                    );
                  },
                ),
        ),
      ),
      actions: <Widget>[
        TextButton(
          onPressed: () => Navigator.of(context).pop(),
          child: Text(context.l10n.cancel),
        ),
      ],
    );
  }
}
