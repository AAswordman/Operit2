// ignore_for_file: file_names

import 'package:flutter/material.dart';

import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import 'package:operit2/l10n/AppLocalization.dart';
import '../../common/components/OperitDialog.dart';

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
