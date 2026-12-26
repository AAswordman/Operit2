// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit2/ui/common/OperitPopupAnimation.dart';
import 'package:operit_ui/operit_ui.dart';

import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../theme/OperitGlassSurface.dart';
import '../../../../theme/OperitTheme.dart';
import '../../../../main/layout/SidebarDockController.dart';
import 'WorkspaceLayoutMetrics.dart';
import 'WorkspaceTabModels.dart';

class WorkspaceTabStrip extends StatelessWidget {
  const WorkspaceTabStrip({
    super.key,
    required this.tabs,
    required this.selectedIndex,
    required this.onSelected,
    required this.onClosed,
    required this.onCloseTabs,
    this.onOpenWith,
  });

  final List<WorkspaceTab> tabs;
  final int selectedIndex;
  final ValueChanged<int> onSelected;
  final ValueChanged<int> onClosed;
  final Future<void> Function(List<WorkspaceTab>) onCloseTabs;
  final Future<void> Function(WorkspaceTab, Offset)? onOpenWith;

  /// Builds a horizontally scrollable strip sized for the available width.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final l10n = context.l10n;
    final useTermuxTabs =
        MediaQuery.sizeOf(context).width < workspaceTabletBreakpoint;
    if (useTermuxTabs) {
      return _TermuxWorkspaceTabStrip(
        tabs: tabs,
        selectedIndex: selectedIndex,
        onSelected: onSelected,
        onClosed: onClosed,
        tabTitle: (tab) => _tabTitle(l10n, tab),
        openWithAction: _openWithAction,
        wrapTab: _wrapTab,
      );
    }
    final isDark = theme.brightness == Brightness.dark;
    final dividerColor = isDark
        ? const Color(0xFF262626)
        : theme.colorScheme.outlineVariant.withValues(alpha: 0.35);

    return SizedBox(
      height: 38,
      child: Stack(
        children: <Widget>[
          PositionedDirectional(
            start: 0,
            end: 0,
            bottom: 0,
            child: Divider(height: 1, thickness: 1, color: dividerColor),
          ),
          Align(
            alignment: AlignmentDirectional.centerStart,
            child: SizedBox(
              width: double.infinity,
              height: 28,
              child: _WorkspaceTabScroller(
                tabs: tabs,
                selectedIndex: selectedIndex,
                padding: const EdgeInsetsDirectional.symmetric(horizontal: 10),
                spacing: 4,
                itemBuilder: (context, index) {
                  final tab = tabs[index];
                  final selected = index == selectedIndex;
                  final button = _WorkspaceTabButton(
                    tab: tab,
                    title: _tabTitle(l10n, tab),
                    selected: selected,
                    onTap: () {
                      onSelected(index);
                    },
                    onClose: tab.closable
                        ? () {
                            onClosed(index);
                          }
                        : null,
                    onOpenWith: _openWithAction(tab),
                  );
                  return _wrapTab(context, tab, button);
                },
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _wrapTab(BuildContext context, WorkspaceTab tab, Widget child) {
    return Tooltip(
      message:
          '${_tabTitle(context.l10n, tab)}${tab.owner == null ? '' : '\n${tab.owner!.label}'}',
      triggerMode: _openWithAction(tab) != null
          ? TooltipTriggerMode.manual
          : null,
      child: GestureDetector(
        onSecondaryTapUp: (details) =>
            _showTabMenu(context, tab, details.globalPosition),
        child: _buildTabDragSource(context, tab, child),
      ),
    );
  }

  /// Passes the trigger position to the compact file opener menu.
  ValueChanged<Offset>? _openWithAction(WorkspaceTab tab) {
    final callback = onOpenWith;
    if (tab.kind != WorkspaceTabKind.filePreview || callback == null) {
      return null;
    }
    return (position) => callback(tab, position);
  }

  Future<void> _showTabMenu(
    BuildContext context,
    WorkspaceTab tab,
    Offset position,
  ) async {
    final index = tabs.indexOf(tab);
    if (index < 0) return;
    final l10n = context.l10n;
    // Capture objects before opening the menu: tab indices can change meanwhile.
    final targets = <List<WorkspaceTab>>[
      if (tab.closable) [tab] else [],
      tabs.where((other) => other != tab && other.closable).toList(),
      tabs.skip(index + 1).where((other) => other.closable).toList(),
      tabs.where((other) => other.closable).toList(),
    ];
    final labels = [
      l10n.close,
      l10n.workspaceCloseOtherTabs,
      l10n.workspaceCloseTabsToRight,
      l10n.workspaceCloseAllTabs,
    ];
    // Use the overlay that owns the menu route; a pane may have its own overlay.
    final overlay =
        Navigator.of(context).overlay!.context.findRenderObject()! as RenderBox;
    final localPosition = overlay.globalToLocal(position);
    final action = await showOperitPopupMenu<int>(
      context,
      anchor: Rect.fromLTWH(localPosition.dx, localPosition.dy, 24, 24),
      items: [
        if (tab.kind == WorkspaceTabKind.filePreview && onOpenWith != null)
          PopupMenuItem<int>(value: -1, child: Text(l10n.workspaceOpenWith)),
        for (var action = 0; action < targets.length; action++)
          PopupMenuItem<int>(
            value: action,
            enabled: targets[action].isNotEmpty,
            child: Text(labels[action]),
          ),
      ],
    );
    if (action != null && context.mounted) {
      if (action == -1) {
        await onOpenWith?.call(tab, position);
      } else {
        await onCloseTabs(targets[action]);
      }
    }
  }
}

/// Keeps the active tab reachable when navigation selects an offscreen tab.
class _WorkspaceTabScroller extends StatefulWidget {
  const _WorkspaceTabScroller({
    required this.tabs,
    required this.selectedIndex,
    required this.padding,
    required this.spacing,
    required this.itemBuilder,
  });

  final List<WorkspaceTab> tabs;
  final int selectedIndex;
  final EdgeInsetsGeometry padding;
  final double spacing;
  final IndexedWidgetBuilder itemBuilder;

  @override
  State<_WorkspaceTabScroller> createState() => _WorkspaceTabScrollerState();
}

class _WorkspaceTabScrollerState extends State<_WorkspaceTabScroller> {
  final _controller = ScrollController();
  final _tabKeys = <WorkspaceTab, GlobalKey>{};
  WorkspaceTab? _selectedTab;

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    _tabKeys.removeWhere((tab, _) => !widget.tabs.contains(tab));
    final selected = widget.tabs.elementAtOrNull(widget.selectedIndex);
    if (selected != _selectedTab) {
      _selectedTab = selected;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted || !_controller.hasClients) return;
        final target = _tabKeys[_selectedTab]?.currentContext
            ?.findRenderObject();
        if (target != null) {
          _controller.position.ensureVisible(target, alignment: 0.5);
        }
      });
    }
    return SingleChildScrollView(
      controller: _controller,
      scrollDirection: Axis.horizontal,
      padding: widget.padding,
      child: Row(
        children: [
          for (var index = 0; index < widget.tabs.length; index++) ...[
            if (index > 0) SizedBox(width: widget.spacing),
            KeyedSubtree(
              key: _tabKeys.putIfAbsent(widget.tabs[index], () => GlobalKey()),
              child: widget.itemBuilder(context, index),
            ),
          ],
        ],
      ),
    );
  }
}

class _TermuxWorkspaceTabStrip extends StatelessWidget {
  const _TermuxWorkspaceTabStrip({
    required this.tabs,
    required this.selectedIndex,
    required this.onSelected,
    required this.onClosed,
    required this.tabTitle,
    required this.openWithAction,
    required this.wrapTab,
  });

  final List<WorkspaceTab> tabs;
  final int selectedIndex;
  final ValueChanged<int> onSelected;
  final ValueChanged<int> onClosed;
  final String Function(WorkspaceTab tab) tabTitle;
  final ValueChanged<Offset>? Function(WorkspaceTab tab) openWithAction;
  final Widget Function(BuildContext, WorkspaceTab, Widget) wrapTab;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final transparentSurface =
        OperitTheme.of(
          context,
        ).themePreferenceSnapshot.surfaceStyleFor(ThemeSurfaceRegion.panel) !=
        ThemeSurfaceStyle.normal;
    final backgroundColor = transparentSurface
        ? colorScheme.surface.withValues(alpha: 0.04)
        : colorScheme.surface;
    final selectedBackgroundColor = transparentSurface
        ? colorScheme.surfaceContainerHighest.withValues(alpha: 0.62)
        : colorScheme.surfaceContainerHighest;
    final tabBorderColor = transparentSurface
        ? colorScheme.outlineVariant.withValues(alpha: 0.34)
        : colorScheme.outlineVariant.withValues(alpha: 0.72);
    return OperitGlassSurface(
      color: backgroundColor,
      layer: OperitGlassSurfaceLayer.panel,
      transparentAlpha: 0.03,
      borderRadius: BorderRadius.zero,
      clip: false,
      child: SizedBox(
        width: double.infinity,
        height: 44,
        child: DecoratedBox(
          decoration: BoxDecoration(
            border: Border(
              bottom: BorderSide(
                color: colorScheme.outlineVariant.withValues(alpha: 0.45),
              ),
            ),
          ),
          child: _WorkspaceTabScroller(
            tabs: tabs,
            selectedIndex: selectedIndex,
            padding: const EdgeInsetsDirectional.fromSTEB(8, 5, 8, 5),
            spacing: 6,
            itemBuilder: (context, index) {
              final tab = tabs[index];
              final selected = index == selectedIndex;
              final button = _TermuxWorkspaceTabButton(
                title: tabTitle(tab),
                selected: selected,
                closable: tab.closable || tab.pluginEntryId != null,
                backgroundColor: Colors.transparent,
                selectedBackgroundColor: selectedBackgroundColor,
                borderColor: tabBorderColor,
                primaryTextColor: colorScheme.onSurface,
                secondaryTextColor: colorScheme.onSurfaceVariant,
                onTap: () {
                  onSelected(index);
                },
                onClose: () {
                  onClosed(index);
                },
                onOpenWith: openWithAction(tab),
              );
              return wrapTab(context, tab, button);
            },
          ),
        ),
      ),
    );
  }
}

/// Starts tab docking after a long press so swipes remain scroll gestures.
Widget _buildTabDragSource(
  BuildContext context,
  WorkspaceTab tab,
  Widget child,
) {
  if (tab.kind == WorkspaceTabKind.home) {
    return child;
  }
  if (tab.kind == WorkspaceTabKind.plugin && tab.pluginEntryId != null) {
    return LongPressDraggable<SidebarDockDragPayload>(
      maxSimultaneousDrags: 1,
      data: SidebarDockDragPayload(entryId: tab.pluginEntryId!),
      feedback: Material(
        elevation: 8,
        child: Opacity(opacity: 0.92, child: child),
      ),
      childWhenDragging: Opacity(opacity: 0.32, child: child),
      child: child,
    );
  }
  return LongPressDraggable<WorkspaceTabDragPayload>(
    maxSimultaneousDrags: 1,
    data: WorkspaceTabDragPayload(tab: tab),
    feedback: Material(
      elevation: 8,
      child: Opacity(opacity: 0.92, child: child),
    ),
    childWhenDragging: Opacity(opacity: 0.32, child: child),
    child: child,
  );
}

class _TermuxWorkspaceTabButton extends StatelessWidget {
  const _TermuxWorkspaceTabButton({
    required this.title,
    required this.selected,
    required this.closable,
    required this.backgroundColor,
    required this.selectedBackgroundColor,
    required this.borderColor,
    required this.primaryTextColor,
    required this.secondaryTextColor,
    required this.onTap,
    required this.onClose,
    required this.onOpenWith,
  });

  final String title;
  final bool selected;
  final bool closable;
  final Color backgroundColor;
  final Color selectedBackgroundColor;
  final Color borderColor;
  final Color primaryTextColor;
  final Color secondaryTextColor;
  final VoidCallback onTap;
  final VoidCallback onClose;
  final ValueChanged<Offset>? onOpenWith;

  @override
  Widget build(BuildContext context) {
    final textColor = selected ? primaryTextColor : secondaryTextColor;
    return Material(
      color: selected ? selectedBackgroundColor : backgroundColor,
      borderRadius: BorderRadius.circular(12),
      child: InkWell(
        borderRadius: BorderRadius.circular(12),
        onTap: onTap,
        child: ConstrainedBox(
          constraints: const BoxConstraints(
            minWidth: 74,
            maxWidth: 156,
            minHeight: 34,
          ),
          child: DecoratedBox(
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(12),
              border: Border.all(color: borderColor),
            ),
            child: Padding(
              padding: EdgeInsetsDirectional.only(
                start: 12,
                end: closable || onOpenWith != null ? 4 : 12,
              ),
              child: Row(
                mainAxisSize: MainAxisSize.min,
                children: <Widget>[
                  Flexible(
                    child: Text(
                      title,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: Theme.of(context).textTheme.bodyMedium!.copyWith(
                        height: 1.0,
                        letterSpacing: 0,
                        fontWeight: OperitFontWeight.bold,
                        color: textColor,
                      ),
                    ),
                  ),
                  if (closable) ...<Widget>[
                    const SizedBox(width: 4),
                    SizedBox.square(
                      dimension: 28,
                      child: IconButton(
                        padding: EdgeInsets.zero,
                        iconSize: 17,
                        tooltip: MaterialLocalizations.of(
                          context,
                        ).closeButtonTooltip,
                        onPressed: onClose,
                        icon: Icon(Icons.close, color: textColor),
                      ),
                    ),
                  ],
                  if (onOpenWith != null)
                    _OpenWithButton(
                      size: 18,
                      iconSize: 13,
                      color: textColor,
                      onPressed: onOpenWith!,
                    ),
                ],
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _WorkspaceTabButton extends StatelessWidget {
  const _WorkspaceTabButton({
    required this.tab,
    required this.title,
    required this.selected,
    required this.onTap,
    required this.onClose,
    required this.onOpenWith,
  });

  final WorkspaceTab tab;
  final String title;
  final bool selected;
  final VoidCallback onTap;
  final VoidCallback? onClose;
  final ValueChanged<Offset>? onOpenWith;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final isDark = theme.brightness == Brightness.dark;
    final backgroundColor = selected
        ? (isDark ? const Color(0xFF282828) : const Color(0xFFE8E8E8))
        : Colors.transparent;
    final contentColor = selected
        ? theme.colorScheme.onSurface
        : theme.colorScheme.onSurfaceVariant.withValues(alpha: 0.75);
    final borderColor = selected
        ? (isDark ? const Color(0xFF383838) : theme.colorScheme.outlineVariant)
        : Colors.transparent;

    return Material(
      color: backgroundColor,
      borderRadius: BorderRadius.circular(5),
      child: InkWell(
        borderRadius: BorderRadius.circular(5),
        onTap: onTap,
        child: Container(
          height: 26,
          constraints: const BoxConstraints(maxWidth: 180),
          padding: EdgeInsetsDirectional.only(
            start: 8,
            end: onClose == null && onOpenWith == null ? 8 : 4,
          ),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(5),
            border: Border.all(color: borderColor, width: 0.8),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Icon(tab.icon, size: 14, color: contentColor),
              const SizedBox(width: 5),
              Flexible(
                child: Text(
                  title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.labelMedium?.copyWith(
                    color: contentColor,
                    fontWeight: selected
                        ? OperitFontWeight.bold
                        : OperitFontWeight.medium,
                    fontSize: 11.5,
                  ),
                ),
              ),
              if (onClose == null)
                const SizedBox(width: 2)
              else ...<Widget>[
                const SizedBox(width: 3),
                SizedBox.square(
                  dimension: 18,
                  child: IconButton(
                    padding: EdgeInsets.zero,
                    iconSize: 12,
                    tooltip: MaterialLocalizations.of(
                      context,
                    ).closeButtonTooltip,
                    onPressed: onClose,
                    icon: Icon(Icons.close, color: contentColor),
                  ),
                ),
              ],
              if (onOpenWith != null)
                _OpenWithButton(
                  size: 18,
                  iconSize: 13,
                  color: contentColor,
                  onPressed: onOpenWith!,
                ),
            ],
          ),
        ),
      ),
    );
  }
}

class _OpenWithButton extends StatelessWidget {
  const _OpenWithButton({
    required this.size,
    required this.iconSize,
    required this.color,
    required this.onPressed,
  });

  final double size;
  final double iconSize;
  final Color color;
  final ValueChanged<Offset> onPressed;

  /// Anchors the opener dropdown immediately below the compact trigger.
  @override
  Widget build(BuildContext context) => SizedBox.square(
    dimension: size,
    child: IconButton(
      padding: EdgeInsets.zero,
      constraints: BoxConstraints.tightFor(width: size, height: size),
      style: IconButton.styleFrom(
        minimumSize: Size.square(size),
        tapTargetSize: MaterialTapTargetSize.shrinkWrap,
      ),
      tooltip: context.l10n.workspaceOpenWith,
      iconSize: iconSize,
      icon: Icon(Icons.more_vert, color: color),
      onPressed: () {
        final box = context.findRenderObject()! as RenderBox;
        onPressed(box.localToGlobal(Offset(0, box.size.height + 4)));
      },
    ),
  );
}

String _tabTitle(AppLocalizations l10n, WorkspaceTab tab) {
  if (tab.title.isNotEmpty) {
    return tab.owner == null
        ? tab.title
        : '${tab.title} · ${tab.owner!.deviceName}';
  }
  switch (tab.kind) {
    case WorkspaceTabKind.home:
      return l10n.home;
    case WorkspaceTabKind.workspacePicker:
      return l10n.workspaceBindExistingTitle;
    case WorkspaceTabKind.files:
      return l10n.files;
    case WorkspaceTabKind.terminal:
      return l10n.terminal;
    case WorkspaceTabKind.browser:
      return l10n.browser;
    case WorkspaceTabKind.deviceSurface:
      return l10n.uiWorkspaceTabStripMessage;
    case WorkspaceTabKind.webVisit:
      return 'visit_web';
    case WorkspaceTabKind.filePreview:
      return l10n.filePreview;
    case WorkspaceTabKind.plugin:
      return l10n.settingsToolsPlugins;
  }
}
