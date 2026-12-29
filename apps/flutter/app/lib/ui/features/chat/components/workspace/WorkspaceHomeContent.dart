// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../../core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../common/ChatAvatarImage.dart';
import '../../../../common/contributions/EmbeddedContributionDialog.dart';
import '../../../../main/components/SidebarMoreMenu.dart';
import 'browser/WorkspaceBrowserViewStore.dart';
import 'terminal/WorkspaceTerminalSessions.dart';
import 'WorkspaceOverviewModels.dart';
import 'WorkspaceTabModels.dart';
import '../../../../common/components/M3LoadingIndicator.dart';

class WorkspaceHomeContent extends StatefulWidget {
  /// Creates the workspace home content surface.
  const WorkspaceHomeContent({
    super.key,
    required this.workspacePath,
    this.fileDirectory,
    required this.workspaceUsage,
    required this.terminalSessionCountListenable,
    required this.browserSessionCountListenable,
    this.terminalSessionsListenable,
    required this.onOpenFolder,
    this.onUnmountFolder,
    required this.onAddFolder,
    required this.onCreateWorkspace,
    required this.onChooseExistingWorkspace,
    required this.onUnbindWorkspace,
    required this.onOpenTerminal,
    this.onChooseTerminal,
    this.onOpenDeviceSurface,
    this.onChooseDeviceSurface,
    this.deviceSurfaces = const [],
    this.onSelectDeviceSurface,
    this.onCloseDeviceSurface,
    required this.onOpenTerminalSessions,
    required this.onOpenBrowserSessions,
    required this.onOpenBrowser,
    this.onSelectTerminalSession,
    this.onCloseTerminalSession,
    this.onSelectBrowserTab,
    this.onCloseBrowserSession,
    this.pluginContent = const SizedBox.shrink(),
  });

  final String? workspacePath;
  final String? fileDirectory;
  final WorkspaceOverviewUsage workspaceUsage;
  final ValueListenable<int> terminalSessionCountListenable;
  final ValueListenable<int> browserSessionCountListenable;
  final ValueListenable<List<WorkspaceTerminalSessionInfo>>?
  terminalSessionsListenable;
  final ValueChanged<WorkspaceMountedFolder> onOpenFolder;
  final ValueChanged<WorkspaceMountedFolder>? onUnmountFolder;
  final ValueChanged<WorkspaceFolderAction> onAddFolder;
  final VoidCallback onCreateWorkspace;
  final VoidCallback onChooseExistingWorkspace;
  final VoidCallback onUnbindWorkspace;
  final VoidCallback onOpenTerminal;
  final VoidCallback? onChooseTerminal;
  final VoidCallback? onOpenDeviceSurface;
  final VoidCallback? onChooseDeviceSurface;
  final List<WorkspaceTab> deviceSurfaces;
  final ValueChanged<WorkspaceTab>? onSelectDeviceSurface;
  final ValueChanged<WorkspaceTab>? onCloseDeviceSurface;
  final VoidCallback onOpenTerminalSessions;
  final VoidCallback onOpenBrowserSessions;
  final VoidCallback onOpenBrowser;
  final ValueChanged<WorkspaceTerminalSessionInfo>? onSelectTerminalSession;
  final ValueChanged<WorkspaceTerminalSessionInfo>? onCloseTerminalSession;
  final ValueChanged<WorkspaceBrowserTabState>? onSelectBrowserTab;
  final ValueChanged<WorkspaceBrowserTabState>? onCloseBrowserSession;
  final Widget pluginContent;

  @override
  State<WorkspaceHomeContent> createState() => _WorkspaceHomeContentState();
}

class _WorkspaceHomeContentState extends State<WorkspaceHomeContent> {
  /// Builds the compact overview with one owner for each workspace action.
  @override
  Widget build(BuildContext context) {
    final boundWorkspacePath = widget.workspacePath?.trim();
    final boundWorkspaceName = widget.workspaceUsage.workspaceName?.trim();
    final hasBoundWorkspace =
        (boundWorkspacePath != null && boundWorkspacePath.isNotEmpty) ||
        (boundWorkspaceName != null && boundWorkspaceName.isNotEmpty);
    final title = boundWorkspaceName != null && boundWorkspaceName.isNotEmpty
        ? boundWorkspaceName
        : context.l10n.uiWorkspaceHomeContentBuild;
    final outputDirectory = widget.fileDirectory?.trim();
    return ListView(
      padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
      children: <Widget>[
        if (hasBoundWorkspace)
          Card.filled(
            margin: EdgeInsets.zero,
            color: Colors.transparent,
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(10),
            ),
            child: Padding(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 8),
              child: _WorkspaceHeaderCard(
                title: title,
                workspaceUsage: widget.workspaceUsage,
                onUnbindWorkspace: widget.onUnbindWorkspace,
              ),
            ),
          )
        else
          _WorkspaceUnboundContent(
            onCreateWorkspace: widget.onCreateWorkspace,
            onChooseExistingWorkspace: widget.onChooseExistingWorkspace,
          ),
        if (!hasBoundWorkspace &&
            outputDirectory != null &&
            outputDirectory.isNotEmpty) ...<Widget>[
          const SizedBox(height: 8),
          _WorkspaceFolderTile(
            key: const ValueKey('chat-output-directory'),
            folder: WorkspaceMountedFolder(
              name: context.l10n.uiWorkspaceHomeContentName,
              path: outputDirectory,
              relativePath: '',
            ),
            onTap: () => widget.onOpenFolder(
              WorkspaceMountedFolder(
                name: context.l10n.uiWorkspaceHomeContentName,
                path: outputDirectory,
                relativePath: '',
              ),
            ),
          ),
        ],
        const SizedBox(height: 12),
        if (hasBoundWorkspace) widget.pluginContent,
        _WorkspaceWorkstationGrid(
          key: const ValueKey('workspace-workstations'),
          terminalSessionCountListenable: widget.terminalSessionCountListenable,
          browserSessionCountListenable: widget.browserSessionCountListenable,
          terminalSessionsListenable: widget.terminalSessionsListenable,
          onOpenTerminal: widget.onOpenTerminal,
          onChooseTerminal: widget.onChooseTerminal,
          onOpenTerminalSessions: widget.onOpenTerminalSessions,
          onOpenBrowser: widget.onOpenBrowser,
          onOpenBrowserSessions: widget.onOpenBrowserSessions,
          onSelectTerminalSession: widget.onSelectTerminalSession,
          onCloseTerminalSession: widget.onCloseTerminalSession,
          onSelectBrowserTab: widget.onSelectBrowserTab,
          onCloseBrowserSession: widget.onCloseBrowserSession,
          onOpenDeviceSurface: widget.onOpenDeviceSurface,
          onChooseDeviceSurface: widget.onChooseDeviceSurface,
          deviceSurfaces: widget.deviceSurfaces,
          onSelectDeviceSurface: widget.onSelectDeviceSurface,
          onCloseDeviceSurface: widget.onCloseDeviceSurface,
        ),
        if (hasBoundWorkspace) ...<Widget>[
          const SizedBox(height: 20),
          _WorkspaceFoldersCard(
            workspaceUsage: widget.workspaceUsage,
            onOpenFolder: widget.onOpenFolder,
            onUnmountFolder: widget.onUnmountFolder,
            onAddFolder: widget.onAddFolder,
          ),
        ],
      ],
    );
  }
}

class _WorkspaceUnboundContent extends StatelessWidget {
  /// Offers optional project binding alongside the always available tools.
  const _WorkspaceUnboundContent({
    required this.onCreateWorkspace,
    required this.onChooseExistingWorkspace,
  });

  final VoidCallback onCreateWorkspace;
  final VoidCallback onChooseExistingWorkspace;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;

    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 2, vertical: 8),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          Text(
            context.l10n.uiWorkspaceHomeContentChildren,
            style: theme.textTheme.titleSmall?.copyWith(
              fontWeight: OperitFontWeight.medium,
            ),
          ),
          const SizedBox(height: 6),
          Text(
            context.l10n.workspaceUnboundProjectHint,
            style: theme.textTheme.bodySmall?.copyWith(
              color: colors.onSurfaceVariant,
              height: 1.6,
            ),
          ),
          const SizedBox(height: 12),
          Wrap(
            spacing: 8,
            runSpacing: 4,
            children: <Widget>[
              FilledButton.tonalIcon(
                onPressed: onCreateWorkspace,
                style: FilledButton.styleFrom(
                  minimumSize: const Size(0, 40),
                  padding: const EdgeInsets.symmetric(
                    horizontal: 16,
                    vertical: 8,
                  ),
                ),
                icon: const Icon(Icons.add_rounded, size: 18),
                label: Text(context.l10n.workspaceCreateTitle),
              ),
              TextButton.icon(
                onPressed: onChooseExistingWorkspace,
                style: TextButton.styleFrom(
                  foregroundColor: colors.onSurfaceVariant,
                  minimumSize: const Size(0, 40),
                  padding: const EdgeInsets.symmetric(
                    horizontal: 16,
                    vertical: 8,
                  ),
                ),
                icon: const Icon(Icons.folder_open_outlined, size: 18),
                label: Text(context.l10n.workspaceSelectExisting),
              ),
            ],
          ),
        ],
      ),
    );
  }
}

class _WorkspaceWorkstationGrid extends StatelessWidget {
  /// Keeps every built-in artifact in the same compact responsive grid.
  const _WorkspaceWorkstationGrid({
    super.key,
    required this.terminalSessionCountListenable,
    required this.browserSessionCountListenable,
    required this.terminalSessionsListenable,
    required this.onOpenTerminal,
    this.onChooseTerminal,
    required this.onOpenTerminalSessions,
    required this.onOpenBrowser,
    required this.onOpenBrowserSessions,
    required this.onSelectTerminalSession,
    required this.onCloseTerminalSession,
    required this.onSelectBrowserTab,
    required this.onCloseBrowserSession,
    this.onOpenDeviceSurface,
    this.onChooseDeviceSurface,
    this.deviceSurfaces = const [],
    this.onSelectDeviceSurface,
    this.onCloseDeviceSurface,
  });

  final ValueListenable<int> terminalSessionCountListenable;
  final ValueListenable<int> browserSessionCountListenable;
  final ValueListenable<List<WorkspaceTerminalSessionInfo>>?
  terminalSessionsListenable;
  final VoidCallback onOpenTerminal;
  final VoidCallback? onChooseTerminal;
  final VoidCallback onOpenTerminalSessions;
  final VoidCallback onOpenBrowser;
  final VoidCallback onOpenBrowserSessions;
  final ValueChanged<WorkspaceTerminalSessionInfo>? onSelectTerminalSession;
  final ValueChanged<WorkspaceTerminalSessionInfo>? onCloseTerminalSession;
  final ValueChanged<WorkspaceBrowserTabState>? onSelectBrowserTab;
  final ValueChanged<WorkspaceBrowserTabState>? onCloseBrowserSession;
  final VoidCallback? onOpenDeviceSurface;
  final VoidCallback? onChooseDeviceSurface;
  final List<WorkspaceTab> deviceSurfaces;
  final ValueChanged<WorkspaceTab>? onSelectDeviceSurface;
  final ValueChanged<WorkspaceTab>? onCloseDeviceSurface;

  /// Stacks the original cards only when the available width requires it.
  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final isNarrow = constraints.maxWidth < 520;
        final terminalCard = _TerminalWorkstationCard(
          terminalCountListenable: terminalSessionCountListenable,
          sessionsListenable: terminalSessionsListenable,
          onOpenTerminal: onOpenTerminal,
          onChooseTerminal: onChooseTerminal,
          onOpenTerminalSessions: onOpenTerminalSessions,
          onSelectSession: onSelectTerminalSession,
          onCloseSession: onCloseTerminalSession,
        );
        final browserCard = _BrowserWorkstationCard(
          browserCountListenable: browserSessionCountListenable,
          onOpenBrowser: onOpenBrowser,
          onOpenBrowserSessions: onOpenBrowserSessions,
          onSelectBrowserTab: onSelectBrowserTab,
          onCloseBrowserSession: onCloseBrowserSession,
        );

        final width = isNarrow
            ? constraints.maxWidth
            : (constraints.maxWidth - 10) / 2;
        return Wrap(
          spacing: 10,
          runSpacing: 10,
          children: [
            SizedBox(width: width, child: terminalCard),
            SizedBox(width: width, child: browserCard),
            if (onOpenDeviceSurface != null)
              SizedBox(
                width: width,
                child: _DeviceSurfaceWorkstationCard(
                  onOpen: onOpenDeviceSurface!,
                  onChoose: onChooseDeviceSurface,
                  surfaces: deviceSurfaces,
                  onSelect: onSelectDeviceSurface,
                  onClose: onCloseDeviceSurface,
                ),
              ),
          ],
        );
      },
    );
  }
}

class _WorkspaceCloseButton extends StatelessWidget {
  /// Keeps the close action separate from the row's selection action.
  const _WorkspaceCloseButton({required this.label, required this.onPressed});

  final String label;
  final VoidCallback onPressed;

  /// Announces the action and its target even when the row is also tappable.
  @override
  Widget build(BuildContext context) {
    return Semantics(
      container: true,
      button: true,
      label: label.trimRight(),
      child: InkWell(
        onTap: onPressed,
        borderRadius: BorderRadius.circular(4),
        child: const Padding(
          padding: EdgeInsets.all(2),
          child: Icon(Icons.close_rounded, size: 13),
        ),
      ),
    );
  }
}

class _DeviceSurfaceWorkstationCard extends StatelessWidget {
  /// Uses the same title, controls and session density as terminal/browser artifacts.
  const _DeviceSurfaceWorkstationCard({
    required this.onOpen,
    this.onChoose,
    required this.surfaces,
    this.onSelect,
    this.onClose,
  });

  final VoidCallback onOpen;
  final VoidCallback? onChoose;
  final List<WorkspaceTab> surfaces;
  final ValueChanged<WorkspaceTab>? onSelect;
  final ValueChanged<WorkspaceTab>? onClose;

  /// Lists open targets with their owning device below the common add/picker header.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colors = theme.colorScheme;
    return Card.filled(
      margin: EdgeInsets.zero,
      color: Colors.transparent,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Row(
              children: [
                Icon(
                  Icons.desktop_windows_outlined,
                  size: 16,
                  color: colors.onSurfaceVariant,
                ),
                const SizedBox(width: 6),
                Expanded(
                  child: Text(
                    context.l10n.uiWorkspaceHomeContentChild,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.bodyMedium?.copyWith(
                      fontWeight: OperitFontWeight.medium,
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                IconButton(
                  onPressed: onOpen,
                  tooltip: context.l10n.uiWorkspaceHomeContentTooltip,
                  visualDensity: VisualDensity.compact,
                  color: colors.onSurfaceVariant,
                  icon: const Icon(Icons.add_rounded, size: 18),
                ),
                IconButton(
                  onPressed: onChoose,
                  tooltip: context.l10n.uiWorkspaceHomeContentTooltip2,
                  visualDensity: VisualDensity.compact,
                  color: colors.onSurfaceVariant,
                  icon: const Icon(Icons.arrow_drop_down_rounded, size: 18),
                ),
              ],
            ),
            const SizedBox(height: 10),
            if (surfaces.isEmpty)
              Padding(
                padding: const EdgeInsets.symmetric(vertical: 8),
                child: Text(
                  context.l10n.uiWorkspaceHomeContentChild2,
                  style: theme.textTheme.bodySmall?.copyWith(
                    color: colors.onSurfaceVariant.withValues(alpha: .65),
                    fontSize: 11.5,
                  ),
                ),
              )
            else
              for (final surface in surfaces)
                Padding(
                  padding: const EdgeInsets.only(bottom: 6),
                  child: Container(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 8,
                      vertical: 5,
                    ),
                    decoration: BoxDecoration(
                      color: colors.surface.withValues(alpha: .5),
                      borderRadius: BorderRadius.circular(6),
                      border: Border.all(
                        color: colors.outlineVariant.withValues(alpha: .15),
                      ),
                    ),
                    child: Row(
                      children: [
                        Expanded(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Text(
                                surface.title,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: theme.textTheme.bodySmall?.copyWith(
                                  color: colors.onSurface,
                                  fontWeight: OperitFontWeight.medium,
                                  fontSize: 11,
                                ),
                              ),
                              if (surface.owner != null)
                                Text(
                                  surface.owner!.label,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: theme.textTheme.labelSmall?.copyWith(
                                    color: colors.onSurfaceVariant,
                                    fontSize: 9.5,
                                  ),
                                ),
                            ],
                          ),
                        ),
                        const SizedBox(width: 6),
                        InkWell(
                          onTap: () => onSelect?.call(surface),
                          borderRadius: BorderRadius.circular(4),
                          child: Padding(
                            padding: const EdgeInsets.symmetric(
                              horizontal: 6,
                              vertical: 3,
                            ),
                            child: Text(
                              context.l10n.runtimeIdentityActivate,
                              style: TextStyle(
                                color: colors.onSurfaceVariant,
                                fontSize: 11,
                                fontWeight: OperitFontWeight.medium,
                              ),
                            ),
                          ),
                        ),
                        if (onClose != null)
                          _WorkspaceCloseButton(
                            label: context.l10n.workspaceCloseDeviceSurface(
                              surface.title,
                            ),
                            onPressed: () => onClose!.call(surface),
                          ),
                      ],
                    ),
                  ),
                ),
          ],
        ),
      ),
    );
  }
}

class _TerminalWorkstationCard extends StatelessWidget {
  /// Creates the sole terminal status and session action surface.
  const _TerminalWorkstationCard({
    required this.terminalCountListenable,
    required this.sessionsListenable,
    required this.onOpenTerminal,
    this.onChooseTerminal,
    required this.onOpenTerminalSessions,
    required this.onSelectSession,
    required this.onCloseSession,
  });

  final ValueListenable<int> terminalCountListenable;
  final ValueListenable<List<WorkspaceTerminalSessionInfo>>? sessionsListenable;
  final VoidCallback onOpenTerminal;
  final VoidCallback? onChooseTerminal;
  final VoidCallback onOpenTerminalSessions;
  final ValueChanged<WorkspaceTerminalSessionInfo>? onSelectSession;
  final ValueChanged<WorkspaceTerminalSessionInfo>? onCloseSession;

  /// Shows live sessions without a duplicate toolbar menu or idle badge.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;

    return Card.filled(
      margin: EdgeInsets.zero,
      color: Colors.transparent,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Row(
              children: <Widget>[
                Icon(
                  Icons.terminal_rounded,
                  size: 16,
                  color: colorScheme.onSurfaceVariant,
                ),
                const SizedBox(width: 6),
                Expanded(
                  child: Text(
                    context.l10n.uiWorkspaceHomeContentChild3,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.bodyMedium?.copyWith(
                      fontWeight: OperitFontWeight.medium,
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                IconButton(
                  onPressed: onOpenTerminal,
                  tooltip: context.l10n.uiWorkspaceDeviceSessionPickerLabel,
                  visualDensity: VisualDensity.compact,
                  color: colorScheme.onSurfaceVariant,
                  icon: const Icon(Icons.add_rounded, size: 18),
                ),
                IconButton(
                  onPressed: onChooseTerminal,
                  tooltip: context.l10n.uiWorkspaceHomeContentTooltip3,
                  visualDensity: VisualDensity.compact,
                  color: colorScheme.onSurfaceVariant,
                  icon: const Icon(Icons.arrow_drop_down_rounded, size: 18),
                ),
              ],
            ),
            const SizedBox(height: 10),
            ListenableBuilder(
              listenable: Listenable.merge(<Listenable>[
                terminalCountListenable,
                ?sessionsListenable,
              ]),
              builder: (context, _) {
                final sessions =
                    sessionsListenable?.value ??
                    const <WorkspaceTerminalSessionInfo>[];
                if (sessions.isEmpty && terminalCountListenable.value == 0) {
                  return Padding(
                    padding: const EdgeInsets.symmetric(vertical: 8),
                    child: Text(
                      context.l10n.uiWorkspaceHomeContentChild4,
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: colorScheme.onSurfaceVariant.withValues(
                          alpha: 0.65,
                        ),
                        fontSize: 11.5,
                      ),
                    ),
                  );
                }
                return Column(
                  children: <Widget>[
                    for (final session in sessions.take(3))
                      Padding(
                        padding: const EdgeInsets.only(bottom: 6),
                        child: Ink(
                          decoration: BoxDecoration(
                            color: colorScheme.surface.withValues(alpha: 0.5),
                            borderRadius: BorderRadius.circular(6),
                            border: Border.all(
                              color: colorScheme.outlineVariant.withValues(
                                alpha: 0.15,
                              ),
                            ),
                          ),
                          child: InkWell(
                            onTap: () => onSelectSession?.call(session),
                            borderRadius: BorderRadius.circular(6),
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 8,
                                vertical: 5,
                              ),
                              child: Row(
                                children: <Widget>[
                                  Expanded(
                                    child: Column(
                                      crossAxisAlignment:
                                          CrossAxisAlignment.start,
                                      children: <Widget>[
                                        Text(
                                          session.title.isNotEmpty
                                              ? session.title
                                              : context
                                                    .l10n
                                                    .workspaceTerminalSessionDefaultTitle,
                                          maxLines: 1,
                                          overflow: TextOverflow.ellipsis,
                                          style: theme.textTheme.bodySmall
                                              ?.copyWith(
                                                color: colorScheme.onSurface,
                                                fontWeight:
                                                    OperitFontWeight.medium,
                                                fontSize: 11,
                                              ),
                                        ),
                                        if (session.workingDir.isNotEmpty)
                                          Text(
                                            '${session.owner?.label ?? context.l10n.workspaceThisDevicePlatform(session.platform)}\n${session.workingDir}',
                                            maxLines: 1,
                                            overflow: TextOverflow.ellipsis,
                                            style: theme.textTheme.labelSmall
                                                ?.copyWith(
                                                  color: colorScheme
                                                      .onSurfaceVariant,
                                                  fontSize: 9.5,
                                                ),
                                          ),
                                      ],
                                    ),
                                  ),
                                  const SizedBox(width: 6),
                                  if (onCloseSession != null)
                                    _WorkspaceCloseButton(
                                      label: context.l10n
                                          .workspaceCloseTerminalSession(
                                            session.title,
                                          ),
                                      onPressed: () =>
                                          onCloseSession!.call(session),
                                    ),
                                ],
                              ),
                            ),
                          ),
                        ),
                      ),
                    if (sessions.length > 3 ||
                        terminalCountListenable.value > sessions.length)
                      Align(
                        alignment: AlignmentDirectional.centerEnd,
                        child: TextButton(
                          onPressed: onOpenTerminalSessions,
                          style: TextButton.styleFrom(
                            minimumSize: const Size(0, 28),
                            padding: const EdgeInsets.symmetric(horizontal: 6),
                            visualDensity: VisualDensity.compact,
                            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                          ),
                          child: Text(
                            context.l10n.uiWorkspaceHomeContentChild5,
                            style: TextStyle(fontSize: 11.5),
                          ),
                        ),
                      ),
                  ],
                );
              },
            ),
          ],
        ),
      ),
    );
  }
}

class _BrowserWorkstationCard extends StatelessWidget {
  /// Creates the sole browser status and page action surface.
  const _BrowserWorkstationCard({
    required this.browserCountListenable,
    required this.onOpenBrowser,
    required this.onOpenBrowserSessions,
    required this.onSelectBrowserTab,
    required this.onCloseBrowserSession,
  });

  final ValueListenable<int> browserCountListenable;
  final VoidCallback onOpenBrowser;
  final VoidCallback onOpenBrowserSessions;
  final ValueChanged<WorkspaceBrowserTabState>? onSelectBrowserTab;
  final ValueChanged<WorkspaceBrowserTabState>? onCloseBrowserSession;

  /// Shows live pages and exposes management when the preview is incomplete.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final browserStore = WorkspaceBrowserViewStore.instance;

    return Card.filled(
      margin: EdgeInsets.zero,
      color: Colors.transparent,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Row(
              children: <Widget>[
                Icon(
                  Icons.public_rounded,
                  size: 16,
                  color: colorScheme.onSurfaceVariant,
                ),
                const SizedBox(width: 6),
                Expanded(
                  child: Text(
                    context.l10n.uiWorkspaceHomeContentChild6,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.bodyMedium?.copyWith(
                      fontWeight: OperitFontWeight.medium,
                    ),
                  ),
                ),
                const SizedBox(width: 8),
                IconButton(
                  onPressed: onOpenBrowser,
                  tooltip: context.l10n.uiWorkspaceHomeContentTooltip4,
                  visualDensity: VisualDensity.compact,
                  color: colorScheme.onSurfaceVariant,
                  icon: const Icon(Icons.add_rounded, size: 18),
                ),
                IconButton(
                  onPressed: onOpenBrowserSessions,
                  tooltip: context.l10n.uiWorkspaceHomeContentTooltip5,
                  visualDensity: VisualDensity.compact,
                  color: colorScheme.onSurfaceVariant,
                  icon: const Icon(Icons.arrow_drop_down_rounded, size: 18),
                ),
              ],
            ),
            const SizedBox(height: 10),
            ListenableBuilder(
              listenable: Listenable.merge(<Listenable>[
                browserStore,
                WorkspaceBrowserViewStore.sessionChanges,
                browserCountListenable,
              ]),
              builder: (context, _) {
                final tabs = WorkspaceBrowserViewStore.allTabs;
                if (tabs.isEmpty && browserCountListenable.value == 0) {
                  return Padding(
                    padding: const EdgeInsets.symmetric(vertical: 8),
                    child: Text(
                      context.l10n.uiWorkspaceHomeContentChild7,
                      style: theme.textTheme.bodySmall?.copyWith(
                        color: colorScheme.onSurfaceVariant.withValues(
                          alpha: 0.65,
                        ),
                        fontSize: 11.5,
                      ),
                    ),
                  );
                }
                return Column(
                  children: <Widget>[
                    for (final tab in tabs.take(3))
                      Padding(
                        padding: const EdgeInsets.only(bottom: 6),
                        child: Ink(
                          decoration: BoxDecoration(
                            color: colorScheme.surface.withValues(alpha: 0.5),
                            borderRadius: BorderRadius.circular(6),
                            border: Border.all(
                              color: colorScheme.outlineVariant.withValues(
                                alpha: 0.15,
                              ),
                            ),
                          ),
                          child: InkWell(
                            onTap: () => onSelectBrowserTab?.call(tab),
                            borderRadius: BorderRadius.circular(6),
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 8,
                                vertical: 5,
                              ),
                              child: Row(
                                children: <Widget>[
                                  Expanded(
                                    child: Column(
                                      crossAxisAlignment:
                                          CrossAxisAlignment.start,
                                      children: <Widget>[
                                        Text(
                                          tab.title.isNotEmpty
                                              ? tab.title
                                              : context
                                                    .l10n
                                                    .workspaceBrowserPageDefaultTitle,
                                          maxLines: 1,
                                          overflow: TextOverflow.ellipsis,
                                          style: theme.textTheme.bodySmall
                                              ?.copyWith(
                                                color: colorScheme.onSurface,
                                                fontWeight:
                                                    OperitFontWeight.medium,
                                                fontSize: 11,
                                              ),
                                        ),
                                        if (tab.url.isNotEmpty)
                                          Text(
                                            '${tab.owner?.label ?? ''}\n${tab.url}',
                                            maxLines: 1,
                                            overflow: TextOverflow.ellipsis,
                                            style: theme.textTheme.labelSmall
                                                ?.copyWith(
                                                  color: colorScheme
                                                      .onSurfaceVariant,
                                                  fontSize: 9.5,
                                                ),
                                          ),
                                      ],
                                    ),
                                  ),
                                  const SizedBox(width: 6),
                                  if (onCloseBrowserSession != null)
                                    _WorkspaceCloseButton(
                                      label: context.l10n
                                          .workspaceCloseBrowserTab(tab.title),
                                      onPressed: () =>
                                          onCloseBrowserSession!.call(tab),
                                    ),
                                ],
                              ),
                            ),
                          ),
                        ),
                      ),
                    if (tabs.length > 3 ||
                        browserCountListenable.value > tabs.length)
                      Align(
                        alignment: AlignmentDirectional.centerEnd,
                        child: TextButton(
                          onPressed: onOpenBrowserSessions,
                          style: TextButton.styleFrom(
                            minimumSize: const Size(0, 28),
                            padding: const EdgeInsets.symmetric(horizontal: 6),
                            visualDensity: VisualDensity.compact,
                            tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                          ),
                          child: Text(
                            context.l10n.uiWorkspaceHomeContentChild5,
                            style: TextStyle(fontSize: 11.5),
                          ),
                        ),
                      ),
                  ],
                );
              },
            ),
          ],
        ),
      ),
    );
  }
}

class _WorkspaceFoldersCard extends StatelessWidget {
  /// Owns the only folder list and mount action in the overview.
  const _WorkspaceFoldersCard({
    required this.workspaceUsage,
    required this.onOpenFolder,
    required this.onUnmountFolder,
    required this.onAddFolder,
  });

  final WorkspaceOverviewUsage workspaceUsage;
  final ValueChanged<WorkspaceMountedFolder> onOpenFolder;
  final ValueChanged<WorkspaceMountedFolder>? onUnmountFolder;
  final ValueChanged<WorkspaceFolderAction> onAddFolder;

  /// Lists mounted folders below the workstations with one trailing add action.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final l10n = context.l10n;

    return Card.filled(
      margin: EdgeInsets.zero,
      color: Colors.transparent,
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
      child: Padding(
        padding: const EdgeInsets.all(12),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Row(
              children: <Widget>[
                Icon(
                  Icons.folder_outlined,
                  size: 16,
                  color: colorScheme.onSurfaceVariant,
                ),
                const SizedBox(width: 6),
                Expanded(
                  child: Text(
                    context.l10n.uiWorkspaceHomeContentChild8,
                    style: theme.textTheme.bodyMedium?.copyWith(
                      fontWeight: OperitFontWeight.medium,
                    ),
                  ),
                ),
                SidebarMoreMenuButton<WorkspaceFolderAction>(
                  onSelected: onAddFolder,
                  color: colorScheme.onSurfaceVariant,
                  tooltip: l10n.workspaceMountFolder,
                  compact: true,
                  actions: [
                    SidebarMenuAction(
                      value: WorkspaceFolderAction.external,
                      icon: Icons.drive_folder_upload_outlined,
                      label: l10n.workspaceMountExternalFolder,
                    ),
                    SidebarMenuAction(
                      value: WorkspaceFolderAction.storage,
                      icon: Icons.storage_rounded,
                      label: l10n.workspaceMountStorageDirectory,
                    ),
                    SidebarMenuAction(
                      value: WorkspaceFolderAction.internal,
                      icon: Icons.create_new_folder_outlined,
                      label: l10n.workspaceCreateInternal,
                      enabled:
                          !(workspaceUsage.mountedFolders.any(
                                (folder) => folder.shared == true,
                              ) &&
                              workspaceUsage.mountedFolders.any(
                                (folder) => folder.shared == false,
                              )),
                    ),
                  ],
                  child: Icon(
                    Icons.add_rounded,
                    size: 18,
                    color: colorScheme.onSurfaceVariant,
                  ),
                ),
              ],
            ),
            const SizedBox(height: 6),
            if (workspaceUsage.mountedFoldersLoading)
              Text(context.l10n.uiWorkspaceHomeContentChildren2)
            else if (workspaceUsage.mountedFoldersError != null)
              Text(
                workspaceUsage.mountedFoldersError!,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: colorScheme.error,
                ),
              )
            else if (workspaceUsage.mountedFolders.isEmpty)
              Text(
                context.l10n.uiWorkspaceHomeContentChildren3,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: colorScheme.onSurfaceVariant,
                ),
              )
            else
              for (final folder in workspaceUsage.mountedFolders)
                _WorkspaceFolderTile(
                  folder: folder,
                  onTap: () => onOpenFolder(folder),
                  actions: onUnmountFolder == null
                      ? null
                      : SidebarMoreMenuButton<bool>(
                          onSelected: (_) => onUnmountFolder!(folder),
                          color: colorScheme.onSurfaceVariant,
                          compact: true,
                          actions: [
                            SidebarMenuAction<bool>(
                              value: true,
                              icon: Icons.folder_off_outlined,
                              enabled: workspaceUsage.mountedFolders.length > 1,
                              label: workspaceUsage.mountedFolders.length > 1
                                  ? l10n.workspaceUnmountFolder
                                  : l10n.workspaceKeepOneFolder,
                            ),
                          ],
                        ),
                ),
          ],
        ),
      ),
    );
  }
}

class _WorkspaceHeaderCard extends StatelessWidget {
  /// Creates workspace identity and contribution controls without folder actions.
  const _WorkspaceHeaderCard({
    required this.title,
    required this.workspaceUsage,
    required this.onUnbindWorkspace,
  });

  final String title;
  final WorkspaceOverviewUsage workspaceUsage;
  final VoidCallback onUnbindWorkspace;

  /// Keeps workspace actions and contribution previews in the compact header.
  @override
  Widget build(BuildContext context) {
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        Wrap(
          spacing: 6,
          runSpacing: 6,
          crossAxisAlignment: WrapCrossAlignment.center,
          children: <Widget>[
            _WorkspaceMenuAnchor(
              title: title,
              onUnbindWorkspace: onUnbindWorkspace,
            ),
            _WorkspaceContributionAvatarStrip(
              contributions: workspaceUsage.contributions,
            ),
          ],
        ),
        _WorkspaceContributionStateNotice(
          contributions: workspaceUsage.contributions,
        ),
      ],
    );
  }
}

class _WorkspaceFolderTile extends StatelessWidget {
  /// Creates an inline navigation row for one mounted folder.
  const _WorkspaceFolderTile({
    super.key,
    required this.folder,
    required this.onTap,
    this.actions,
  });

  final WorkspaceMountedFolder folder;
  final VoidCallback onTap;
  final Widget? actions;

  /// Shows each folder name and path with a compact optional action.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final path = folder.path.trim();

    return InkWell(
      borderRadius: BorderRadius.circular(6),
      onTap: onTap,
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
        child: Row(
          children: <Widget>[
            Icon(
              Icons.folder_outlined,
              size: 14,
              color: colorScheme.onSurfaceVariant,
            ),
            const SizedBox(width: 8),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Row(
                    children: [
                      Expanded(
                        child: Text(
                          folder.displayName,
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.bodySmall?.copyWith(
                            color: colorScheme.onSurface,
                            fontWeight: OperitFontWeight.medium,
                            fontSize: 12,
                          ),
                        ),
                      ),
                      if (folder.shared != null)
                        Padding(
                          padding: const EdgeInsetsDirectional.only(start: 6),
                          child: DecoratedBox(
                            decoration: BoxDecoration(
                              color: colorScheme.surfaceContainerHighest,
                              borderRadius: BorderRadius.circular(4),
                            ),
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 6,
                                vertical: 2,
                              ),
                              child: Text(
                                folder.shared!
                                    ? context.l10n.workspaceScopeSharedShort
                                    : context.l10n.workspaceScopeNonSharedShort,
                                style: theme.textTheme.labelSmall,
                              ),
                            ),
                          ),
                        ),
                    ],
                  ),
                  if (path.isNotEmpty)
                    Tooltip(
                      message: path,
                      waitDuration: const Duration(milliseconds: 400),
                      child: Text(
                        path,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.labelSmall?.copyWith(
                          color: colorScheme.onSurfaceVariant.withValues(
                            alpha: 0.7,
                          ),
                          fontSize: 10.5,
                        ),
                      ),
                    ),
                ],
              ),
            ),
            ?actions,
          ],
        ),
      ),
    );
  }
}

class _WorkspaceMenuAnchor extends StatefulWidget {
  /// Creates the workspace identity menu without duplicating folder controls.
  const _WorkspaceMenuAnchor({
    required this.title,
    required this.onUnbindWorkspace,
  });

  final String title;
  final VoidCallback onUnbindWorkspace;

  /// Owns the workspace menu's expanded appearance.
  @override
  State<_WorkspaceMenuAnchor> createState() => _WorkspaceMenuAnchorState();
}

class _WorkspaceMenuAnchorState extends State<_WorkspaceMenuAnchor> {
  bool _isOpen = false;

  /// Presents unbinding as a left-aligned native menu item, not a centered button.
  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    return MenuAnchor(
      alignmentOffset: const Offset(0, 4),
      onOpen: () => setState(() => _isOpen = true),
      onClose: () => setState(() => _isOpen = false),
      style: MenuStyle(
        backgroundColor: WidgetStatePropertyAll(
          colorScheme.surfaceContainerHigh,
        ),
        padding: const WidgetStatePropertyAll(EdgeInsets.all(4)),
        shape: WidgetStatePropertyAll(
          RoundedRectangleBorder(borderRadius: BorderRadius.circular(10)),
        ),
      ),
      builder: (context, controller, _) => _WorkspaceToolCapsule(
        icon: Icons.work_outline_rounded,
        accentColor: colorScheme.onSurfaceVariant,
        label: widget.title,
        isExpanded: _isOpen,
        onTap: () {
          if (controller.isOpen) {
            controller.close();
          } else {
            controller.open();
          }
        },
      ),
      menuChildren: <Widget>[
        MenuItemButton(
          onPressed: widget.onUnbindWorkspace,
          leadingIcon: const Icon(Icons.link_off_rounded, size: 18),
          style: MenuItemButton.styleFrom(
            foregroundColor: colorScheme.error,
            minimumSize: const Size(180, 44),
            padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 8),
            shape: RoundedRectangleBorder(
              borderRadius: BorderRadius.circular(6),
            ),
          ),
          child: Text(context.l10n.uiWorkspaceHomeContentChild9),
        ),
      ],
    );
  }
}

class _WorkspaceToolCapsule extends StatelessWidget {
  const _WorkspaceToolCapsule({
    required this.icon,
    required this.accentColor,
    required this.label,
    required this.isExpanded,
    required this.onTap,
  });

  final IconData icon;
  final Color accentColor;
  final String label;
  final bool isExpanded;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    return TextButton(
      style: TextButton.styleFrom(
        foregroundColor: colorScheme.onSurface,
        backgroundColor: isExpanded
            ? colorScheme.surfaceContainerHigh
            : Colors.transparent,
        minimumSize: const Size(0, 28),
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 5),
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
        visualDensity: VisualDensity.compact,
        shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
        textStyle: theme.textTheme.labelMedium?.copyWith(fontSize: 11.5),
      ),
      onPressed: onTap,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Icon(icon, size: 14, color: accentColor),
          const SizedBox(width: 5),
          ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 150),
            child: Text(label, maxLines: 1, overflow: TextOverflow.ellipsis),
          ),
          const SizedBox(width: 3),
          Icon(
            isExpanded
                ? Icons.keyboard_arrow_up_rounded
                : Icons.keyboard_arrow_down_rounded,
            size: 14,
            color: colorScheme.onSurfaceVariant,
          ),
        ],
      ),
    );
  }
}

class _WorkspaceContributionAvatarStrip extends StatelessWidget {
  /// Creates the compact avatar strip for successfully loaded contribution usage.
  const _WorkspaceContributionAvatarStrip({required this.contributions});

  final WorkspaceContributionsState contributions;

  /// Preserves catalog order for equal counts without assigning unused sections.
  @override
  Widget build(BuildContext context) {
    final state = contributions;
    if (state is! WorkspaceContributionsReady || state.usages.isEmpty) {
      return const SizedBox.shrink();
    }
    return Wrap(
      spacing: 4,
      runSpacing: 4,
      children: <Widget>[
        for (final usage in state.usages)
          _WorkspaceContributionAvatar(
            key: ValueKey(usage.identity),
            usage: usage,
          ),
      ],
    );
  }
}

class _WorkspaceContributionStateNotice extends StatelessWidget {
  /// Creates a visible status for pending or failed contribution requests.
  const _WorkspaceContributionStateNotice({required this.contributions});

  final WorkspaceContributionsState contributions;

  /// Displays the real failure instead of presenting an empty successful catalog.
  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final Widget status;
    switch (contributions) {
      case WorkspaceContributionsReady():
        return const SizedBox.shrink();
      case WorkspaceContributionsLoading():
        status = _WorkspaceInlineState(
          icon: Icons.sync,
          text: context.l10n.uiWorkspaceHomeContentText,
          progress: true,
          color: colors.onSurfaceVariant,
        );
      case WorkspaceContributionsFailed(:final error):
        status = _WorkspaceInlineState(
          icon: Icons.error_outline,
          text: context.l10n.uiWorkspaceHomeContentText2((error).toString()),
          color: colors.error,
        );
    }
    return Padding(padding: const EdgeInsets.only(top: 8), child: status);
  }
}

class _WorkspaceContributionAvatar extends StatefulWidget {
  /// Creates one plugin-owned preview affordance in the workspace title area.
  const _WorkspaceContributionAvatar({super.key, required this.usage});

  final WorkspaceContributionUsage usage;

  /// Owns the preview request so repeated taps cannot start overlapping dialogs.
  @override
  State<_WorkspaceContributionAvatar> createState() =>
      _WorkspaceContributionAvatarState();
}

class _WorkspaceContributionAvatarState
    extends State<_WorkspaceContributionAvatar> {
  static const _clients = GeneratedCoreProxyClients(ProxyCoreRuntimeBridge());
  bool _presenting = false;

  /// Delegates the untouched preview action to its registered owning route.
  Future<void> _presentPreview() async {
    if (_presenting) {
      return;
    }
    setState(() => _presenting = true);
    try {
      await showEmbeddedContributionDialog(
        route: widget.usage.previewRoute,
        input: widget.usage.previewInput,
        context: context,
        clients: _clients,
      );
    } catch (error) {
      if (!mounted) {
        return;
      }
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(
            context.l10n.uiWorkspaceHomeContentContent((error).toString()),
          ),
        ),
      );
    } finally {
      if (mounted) {
        setState(() => _presenting = false);
      }
    }
  }

  /// Keeps the original circular avatar dimensions and exposes a labeled action.
  @override
  Widget build(BuildContext context) {
    final colors = Theme.of(context).colorScheme;
    final usage = widget.usage;
    final label = context.l10n.uiWorkspaceHomeContentBuild2(
      (usage.title).toString(),
      (usage.conversationCount).toString(),
    );
    return Tooltip(
      message: label,
      waitDuration: const Duration(milliseconds: 450),
      child: Semantics(
        button: true,
        label: label,
        enabled: !_presenting,
        child: Material(
          shape: CircleBorder(
            side: BorderSide(
              color: colors.surface.withValues(alpha: 0.90),
              width: 1.4,
            ),
          ),
          color: colors.primaryContainer,
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            customBorder: const CircleBorder(),
            onTap: _presenting ? null : () => unawaited(_presentPreview()),
            child: SizedBox.square(
              dimension: 22,
              child: ChatAvatarImage(
                avatarUri: usage.avatarUri,
                fit: BoxFit.cover,
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _WorkspaceInlineState extends StatelessWidget {
  /// Creates a compact inline state row for overview subsections.
  const _WorkspaceInlineState({
    required this.icon,
    required this.text,
    required this.color,
    this.progress = false,
  });

  final IconData icon;
  final String text;
  final Color color;
  final bool progress;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Row(
      children: <Widget>[
        if (progress)
          SizedBox.square(
            dimension: 14,
            child: M3LoadingIndicator(strokeWidth: 1.8, color: color),
          )
        else
          Icon(icon, size: 15, color: color),
        const SizedBox(width: 7),
        Expanded(
          child: Text(
            text,
            maxLines: 3,
            overflow: TextOverflow.ellipsis,
            style: theme.textTheme.bodySmall?.copyWith(color: color),
          ),
        ),
      ],
    );
  }
}
