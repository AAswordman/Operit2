// ignore_for_file: file_names

import 'package:operit2/l10n/legacy_ru_ui.dart';
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../../../../l10n/generated/app_localizations.dart';
import '../userscripts/WorkspaceUserscriptModels.dart';

class WorkspaceBrowserMenuSheet extends StatefulWidget {
  const WorkspaceBrowserMenuSheet({
    super.key,
    required this.onHistory,
    required this.onBookmarks,
    required this.onDownloads,
    required this.onUserscripts,
    required this.onPermissions,
    required this.onClearStorage,
    required this.zoomLabel,
    required this.onZoomOut,
    required this.zoomButtonKey,
    required this.onZoomMenuRequested,
    required this.onZoomIn,
    required this.desktopMode,
    required this.onDesktopModeChanged,
    required this.onLoadMenuCommands,
    required this.onRunMenuCommand,
    required this.activeDownloadCount,
    this.onOpenExternal,
  });

  final VoidCallback onHistory;
  final VoidCallback onBookmarks;
  final VoidCallback onDownloads;
  final VoidCallback onUserscripts;
  final VoidCallback onPermissions;
  final VoidCallback onClearStorage;
  final String zoomLabel;
  final VoidCallback onZoomOut;
  final GlobalKey zoomButtonKey;
  final VoidCallback onZoomMenuRequested;
  final VoidCallback onZoomIn;
  final bool desktopMode;
  final ValueChanged<bool> onDesktopModeChanged;
  final Future<List<WorkspaceUserscriptMenuCommand>> Function()
  onLoadMenuCommands;
  final ValueChanged<int> onRunMenuCommand;
  final int activeDownloadCount;
  final VoidCallback? onOpenExternal;

  @override
  State<WorkspaceBrowserMenuSheet> createState() =>
      _WorkspaceBrowserMenuSheetState();
}

class _WorkspaceBrowserMenuSheetState extends State<WorkspaceBrowserMenuSheet> {
  late final Future<List<WorkspaceUserscriptMenuCommand>> _menuCommandsFuture;

  @override
  void initState() {
    super.initState();
    _menuCommandsFuture = widget.onLoadMenuCommands();
  }

  /// Builds browser actions and explicitly renders userscript menu errors.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return SingleChildScrollView(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          if (widget.onOpenExternal != null)
            _MenuTile(
              icon: Icons.open_in_new,
              title: l10n.openExternalApplication,
              onTap: widget.onOpenExternal!,
            ),
          _MenuTile(
            icon: Icons.history,
            title: l10n.history,
            onTap: widget.onHistory,
          ),
          _MenuTile(
            icon: Icons.star_border,
            title: l10n.bookmarks,
            onTap: widget.onBookmarks,
          ),
          _MenuTile(
            icon: Icons.download_outlined,
            title: l10n.downloads,
            value: widget.activeDownloadCount > 0
                ? widget.activeDownloadCount.toString()
                : '',
            onTap: widget.onDownloads,
          ),
          _MenuTile(
            icon: Icons.javascript_outlined,
            title: l10n.scripts,
            onTap: widget.onUserscripts,
          ),
          FutureBuilder<List<WorkspaceUserscriptMenuCommand>>(
            future: _menuCommandsFuture,
            builder: (context, snapshot) {
              if (snapshot.connectionState != ConnectionState.done) {
                return const LinearProgressIndicator();
              }
              if (snapshot.hasError) {
                return ListTile(
                  leading: const Icon(Icons.error_outline),
                  title:  Text(ruUiText('加载脚本菜单失败')),
                  subtitle: Text('${snapshot.error}'),
                  textColor: Theme.of(context).colorScheme.error,
                  iconColor: Theme.of(context).colorScheme.error,
                );
              }
              final commands = snapshot.requireData;
              if (commands.isEmpty) {
                return const SizedBox.shrink();
              }
              return Column(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  for (final command in commands)
                    _MenuTile(
                      icon: Icons.extension,
                      title: command.caption,
                      value: command.scriptName,
                      onTap: () => widget.onRunMenuCommand(command.index),
                    ),
                ],
              );
            },
          ),
          _MenuTile(
            icon: Icons.lock_outline,
            title: l10n.permissionsTitle,
            onTap: widget.onPermissions,
          ),
          _MenuActionRow(
            icon: Icons.zoom_out_map_outlined,
            title: l10n.zoom,
            value: widget.zoomLabel,
            onZoomOut: widget.onZoomOut,
            zoomButtonKey: widget.zoomButtonKey,
            onZoomMenuRequested: widget.onZoomMenuRequested,
            onZoomIn: widget.onZoomIn,
          ),
          _MenuTile(
            icon: Icons.desktop_windows_outlined,
            title: l10n.desktopMode,
            value: widget.desktopMode ? l10n.enable : l10n.disable,
            selected: widget.desktopMode,
            onTap: () => widget.onDesktopModeChanged(!widget.desktopMode),
          ),
          _MenuTile(
            icon: Icons.cleaning_services_outlined,
            title: l10n.clearLocalStorage,
            onTap: widget.onClearStorage,
          ),
        ],
      ),
    );
  }
}

class _MenuActionRow extends StatelessWidget {
  const _MenuActionRow({
    required this.icon,
    required this.title,
    required this.value,
    required this.onZoomOut,
    required this.zoomButtonKey,
    required this.onZoomMenuRequested,
    required this.onZoomIn,
  });

  final IconData icon;
  final String title;
  final String value;
  final VoidCallback onZoomOut;
  final GlobalKey zoomButtonKey;
  final VoidCallback onZoomMenuRequested;
  final VoidCallback onZoomIn;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    return ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 40),
      child: Padding(
        padding: const EdgeInsets.symmetric(horizontal: 12),
        child: Row(
          children: <Widget>[
            Icon(icon, size: 17, color: colorScheme.onSurfaceVariant),
            const SizedBox(width: 12),
            Expanded(
              child: Text(
                title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: textTheme.bodySmall!.copyWith(
                  color: colorScheme.onSurface,
                ),
              ),
            ),
            IconButton(
              tooltip: AppLocalizations.of(context)!.zoomOut,
              onPressed: onZoomOut,
              icon: const Icon(Icons.remove, size: 18),
              visualDensity: VisualDensity.compact,
              style: const ButtonStyle(
                tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              ),
              constraints: const BoxConstraints.tightFor(width: 28, height: 28),
              padding: EdgeInsets.zero,
            ),
            const SizedBox(width: 4),
            GestureDetector(
              key: zoomButtonKey,
              behavior: HitTestBehavior.opaque,
              onTap: onZoomMenuRequested,
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 4),
                child: Text(
                  value,
                  style: textTheme.bodySmall!.copyWith(
                    color: colorScheme.onSurfaceVariant,
                    fontWeight: OperitFontWeight.bold,
                  ),
                ),
              ),
            ),
            const SizedBox(width: 4),
            IconButton(
              tooltip: AppLocalizations.of(context)!.zoomIn,
              onPressed: onZoomIn,
              icon: const Icon(Icons.add, size: 18),
              visualDensity: VisualDensity.compact,
              style: const ButtonStyle(
                tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              ),
              constraints: const BoxConstraints.tightFor(width: 28, height: 28),
              padding: EdgeInsets.zero,
            ),
          ],
        ),
      ),
    );
  }
}

class _MenuTile extends StatelessWidget {
  const _MenuTile({
    required this.icon,
    required this.title,
    required this.onTap,
    this.value = '',
    this.selected = false,
  });

  final IconData icon;
  final String title;
  final VoidCallback onTap;
  final String value;
  final bool selected;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final textTheme = Theme.of(context).textTheme;
    return InkWell(
      onTap: onTap,
      child: ColoredBox(
        color: selected
            ? colorScheme.primaryContainer.withValues(alpha: 0.18)
            : Colors.transparent,
        child: ConstrainedBox(
          constraints: const BoxConstraints(minHeight: 40),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 12),
            child: Row(
              children: <Widget>[
                Icon(
                  icon,
                  size: 17,
                  color: selected
                      ? colorScheme.primary
                      : colorScheme.onSurfaceVariant,
                ),
                const SizedBox(width: 12),
                Expanded(
                  child: Text(
                    title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: textTheme.bodySmall!.copyWith(
                      color: selected
                          ? colorScheme.primary
                          : colorScheme.onSurface,
                      fontWeight: selected
                          ? OperitFontWeight.bold
                          : OperitFontWeight.regular,
                    ),
                  ),
                ),
                if (value.trim().isNotEmpty) ...<Widget>[
                  const SizedBox(width: 8),
                  Flexible(
                    child: Text(
                      value,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      textAlign: TextAlign.end,
                      style: textTheme.bodySmall!.copyWith(
                        color: selected
                            ? colorScheme.primary
                            : colorScheme.onSurfaceVariant,
                        fontWeight: OperitFontWeight.bold,
                      ),
                    ),
                  ),
                ],
              ],
            ),
          ),
        ),
      ),
    );
  }
}
