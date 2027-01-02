// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart';

import 'package:operit2/l10n/AppLocalization.dart';
import '../../../core/bridge/OperitRuntimeBridge.dart';
import '../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../common/OperitLogoMark.dart';
import '../../features/update/AppUpdateBadge.dart';
import '../../features/chat/components/NewChatIntro.dart';
import '../../theme/OperitTheme.dart';
import '../navigation/AppNavigationModels.dart';
import '../layout/SidebarDockController.dart';
import '../screens/ScreenRouteRegistry.dart';
import '../../common/components/SwipeActions.dart';
import 'DrawerConversationState.dart';
import 'ChatHistoryTree.dart';
import 'ConversationDrag.dart';
import 'NavigationDrawerAppearance.dart';
import 'SidebarMoreMenu.dart';
import 'SidebarChatCreation.dart';

class CollapsedDrawerContent extends StatelessWidget {
  /// Receives the real nullable chat source without decoding plugin configuration.
  const CollapsedDrawerContent({
    super.key,
    required this.navigationEntries,
    required this.pluginEntries,
    required this.selectedRouteId,
    required this.appearance,
    required this.onNavigationEntrySelected,
    required this.onConversationNavigationPressed,
    required this.onConversationActivated,
    required this.currentChatId,
    required this.histories,
    this.bridge = const ProxyCoreRuntimeBridge(),
  });

  final List<NavigationEntrySpec> navigationEntries;
  final List<NavigationEntrySpec> pluginEntries;
  final String selectedRouteId;
  final NavigationDrawerAppearance appearance;
  final ValueChanged<NavigationEntrySpec> onNavigationEntrySelected;
  final VoidCallback onConversationNavigationPressed;
  final VoidCallback onConversationActivated;
  final String? currentChatId;
  final List<core_proxy.ChatHistoryListItem> histories;
  final OperitRuntimeBridge bridge;
  static const EdgeInsets _collapsedItemPadding = EdgeInsets.symmetric(
    vertical: 2,
  );

  /// Inherits the selected workspace and group while the native tab is active.
  Future<void> _createConversation(BuildContext context) async {
    newChatIntroArmed.value = true;
    try {
      final clients = GeneratedCoreProxyClients(bridge);
      final location = await sidebarNewChatLocation(
        clients: clients,
        histories: histories,
        currentChatId: currentChatId,
      );
      await createSidebarConversation(
        clients: clients,
        workspaceId: location.workspaceId,
        groupName: location.groupName,
      );
      onConversationActivated();
    } catch (error) {
      newChatIntroArmed.value = false;
      if (context.mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text(error.toString())));
      }
    }
  }

  void _openPackageManager() {
    for (final entry in navigationEntries) {
      if (entry.entryId == 'main.package_manager') {
        onNavigationEntrySelected(entry);
        return;
      }
    }
    throw StateError('Unknown navigation entry: main.package_manager');
  }

  void _openSettings() {
    for (final entry in navigationEntries) {
      if (entry.entryId == 'main.settings') {
        onNavigationEntrySelected(entry);
        return;
      }
    }
    throw StateError('Unknown navigation entry: main.settings');
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = OperitTheme.of(context);
    final darkThemeActive = theme.isDark(context);
    final topPadding = MediaQuery.paddingOf(context).top;
    final bottomPadding = MediaQuery.paddingOf(context).bottom;
    return Column(
      children: <Widget>[
        Expanded(
          child: ListView(
            padding: EdgeInsets.zero,
            children: <Widget>[
              SizedBox(
                height: topPadding + ThemeTopBarChrome.toolbarHeight,
                child: Padding(
                  padding: EdgeInsets.only(top: topPadding),
                  child: Center(
                    child: AppUpdateBadge(
                      showIndicator: false,
                      child: OperitLogoMark(
                        size: 34,
                        color: appearance.statusAvailableColor,
                      ),
                    ),
                  ),
                ),
              ),
              const SizedBox(height: 8),
              Padding(
                padding: _collapsedItemPadding,
                child: Center(
                  child: _RoundDrawerButton(
                    selected:
                        selectedRouteId ==
                        ScreenRouteRegistry.routeIdOf(
                          ScreenRouteRegistry.aiChat,
                        ),
                    appearance: appearance,
                    icon: Icons.chat_bubble_outline,
                    tooltip: l10n.aiChat,
                    onClick: onConversationNavigationPressed,
                  ),
                ),
              ),
              Padding(
                padding: _collapsedItemPadding,
                child: Center(
                  child: _RoundDrawerButton(
                    selected: false,
                    appearance: appearance,
                    icon: Icons.add_comment_outlined,
                    tooltip: context.l10n.uiCollapsedDrawerContentTooltip,
                    onClick: () => unawaited(_createConversation(context)),
                  ),
                ),
              ),
              if (pluginEntries.isNotEmpty) ...<Widget>[
                Divider(
                  height: 12,
                  indent: 14,
                  endIndent: 14,
                  color: appearance.dividerColor,
                ),
                for (var index = 0; index < pluginEntries.length; index++)
                  Padding(
                    padding: _collapsedItemPadding,
                    child: Center(
                      child: _DockedPluginRoundButton(
                        entry: pluginEntries[index],
                        insertionIndex: index,
                        selected:
                            selectedRouteId == pluginEntries[index].routeId,
                        appearance: appearance,
                        onClick: () =>
                            onNavigationEntrySelected(pluginEntries[index]),
                      ),
                    ),
                  ),
                if (pluginEntries.isNotEmpty)
                  SidebarDockEndDropTarget(
                    controller: SidebarDockScope.maybeOf(context),
                    location: SidebarDockLocation.primary,
                    height: 18,
                  ),
              ],
            ],
          ),
        ),
        Padding(
          padding: EdgeInsets.only(bottom: bottomPadding + 12),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Padding(
                padding: _collapsedItemPadding,
                child: Center(
                  child: _RoundDrawerButton(
                    selected: selectedRouteId == _packageManagerRouteId,
                    appearance: appearance,
                    icon: Icons.inventory_2_outlined,
                    tooltip: l10n.packageManager,
                    onClick: _openPackageManager,
                  ),
                ),
              ),
              Padding(
                padding: _collapsedItemPadding,
                child: Center(
                  child: Builder(
                    key: const ValueKey('desktop-theme-toggle'),
                    builder: (buttonContext) => _RoundDrawerButton(
                      selected: false,
                      appearance: appearance,
                      icon: darkThemeActive
                          ? Icons.light_mode_outlined
                          : Icons.dark_mode_outlined,
                      tooltip: darkThemeActive
                          ? context.l10n.uiCollapsedDrawerContentTooltip2
                          : context.l10n.uiCollapsedDrawerContentTooltip3,
                      onClick: () => theme.toggle(buttonContext),
                    ),
                  ),
                ),
              ),
              Padding(
                padding: _collapsedItemPadding,
                child: Center(
                  child: _RoundDrawerButton(
                    selected: selectedRouteId == _settingsRouteId,
                    appearance: appearance,
                    icon: Icons.settings_outlined,
                    tooltip: l10n.settings,
                    onClick: _openSettings,
                  ),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }

  String get _packageManagerRouteId {
    for (final entry in navigationEntries) {
      if (entry.entryId == 'main.package_manager') {
        return entry.routeId;
      }
    }
    throw StateError('Unknown navigation entry: main.package_manager');
  }

  String get _settingsRouteId {
    return ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.settings);
  }
}

class SidebarInfoCard extends StatelessWidget {
  const SidebarInfoCard({
    super.key,
    required this.brandName,
    required this.appearance,
    this.trailing,
  });

  final String brandName;
  final NavigationDrawerAppearance appearance;
  final Widget? trailing;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsetsDirectional.fromSTEB(20, 4, 14, 4),
      child: LayoutBuilder(
        builder: (context, constraints) => Row(
          children: [
            Expanded(
              child: Align(
                alignment: AlignmentDirectional.centerStart,
                child: AppUpdateBadge(
                  child: Text(
                    brandName,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.titleLarge?.copyWith(
                      color: appearance.titleColor,
                      fontWeight: OperitFontWeight.bold,
                      letterSpacing: 0,
                    ),
                  ),
                ),
              ),
            ),
            if (trailing != null)
              ConstrainedBox(
                // Reserve brand space even with several plugin tabs.
                constraints: BoxConstraints(
                  maxWidth: constraints.maxWidth * 2 / 3,
                ),
                child: trailing!,
              ),
          ],
        ),
      ),
    );
  }
}

class ConversationSearchField extends StatelessWidget {
  const ConversationSearchField({
    super.key,
    required this.controller,
    required this.appearance,
    this.hintText,
  });

  final TextEditingController controller;
  final NavigationDrawerAppearance appearance;
  final String? hintText;

  @override
  Widget build(BuildContext context) {
    final shape = BorderRadius.circular(14);
    return ThemeSidebarButtonSurface(
      appearance: appearance,
      color: appearance.buttonContainerColor,
      borderRadius: shape,
      child: TextField(
        controller: controller,
        minLines: 1,
        maxLines: 1,
        style: Theme.of(
          context,
        ).textTheme.bodyMedium?.copyWith(color: appearance.titleColor),
        decoration: InputDecoration(
          isDense: true,
          hintText: (hintText ?? context.l10n.uiCollapsedDrawerContentHintText),
          hintStyle: Theme.of(context).textTheme.bodyMedium?.copyWith(
            color: appearance.itemColor.withValues(alpha: 0.62),
          ),
          prefixIcon: Icon(
            Icons.search,
            size: 20,
            color: appearance.itemColor.withValues(alpha: 0.72),
          ),
          filled: false,
          border: OutlineInputBorder(
            borderRadius: shape,
            borderSide: BorderSide.none,
          ),
          enabledBorder: OutlineInputBorder(
            borderRadius: shape,
            borderSide: BorderSide.none,
          ),
          focusedBorder: OutlineInputBorder(
            borderRadius: shape,
            borderSide: BorderSide(color: appearance.statusAvailableColor),
          ),
          contentPadding: const EdgeInsets.symmetric(
            horizontal: 12,
            vertical: 10,
          ),
        ),
      ),
    );
  }
}

class HistoryRail extends StatelessWidget {
  /// Creates the nested history rail.
  const HistoryRail({
    super.key,
    required this.height,
    required this.appearance,
    this.width = 20,
    this.thickness = 1,
    this.selected = false,
    this.hovered = false,
  });

  final double height;
  final NavigationDrawerAppearance appearance;
  final double width;
  final double thickness;
  final bool selected;
  final bool hovered;

  /// Builds the vertical rail for nested history rows.
  @override
  Widget build(BuildContext context) {
    return ThemeHistoryRail(
      height: height,
      appearance: appearance,
      width: width,
      thickness: thickness,
      selected: selected,
      hovered: hovered,
    );
  }
}

enum _ConversationQuickAction {
  searchMessages,
  viewFavorites,
  rename,
  bindWorkspace,
  togglePinned,
  toggleLocked,
  delete,
}

class ConversationDrawerItem extends StatefulWidget {
  /// Creates a conversation row with separate menu and confirmed swipe deletions.
  const ConversationDrawerItem({
    super.key,
    required this.history,
    required this.title,
    required this.selected,
    required this.isRunning,
    this.unread = false,
    this.attention,
    required this.appearance,
    required this.onClick,
    required this.onRename,
    required this.onBindWorkspace,
    required this.onTogglePinned,
    required this.onToggleLocked,
    required this.onDelete,
    required this.onSwipeDelete,
    required this.onLongPress,
    required this.onMoveTo,
    required this.canAcceptDrop,
    this.drag,
    this.blocksPlacement,
    required this.canDetach,
    required this.onDetach,
    this.onSearchMessages,
    this.onViewFavorites,
    this.childToggle,
    this.nested = false,
    this.workspaceStyle = false,
  });

  final core_proxy.ChatHistoryListItem history;
  final String title;
  final bool selected;
  final bool isRunning;
  final bool unread;
  final DrawerAttention? attention;
  final NavigationDrawerAppearance appearance;
  final VoidCallback onClick;
  final VoidCallback? onSearchMessages;
  final VoidCallback? onViewFavorites;
  final VoidCallback onRename;
  final VoidCallback onBindWorkspace;
  final VoidCallback onTogglePinned;
  final VoidCallback onToggleLocked;
  final VoidCallback onDelete;

  /// Requests confirmation for a conversation deletion initiated by a swipe.
  final VoidCallback onSwipeDelete;
  final VoidCallback onLongPress;
  final void Function(
    core_proxy.ChatHistoryListItem moved,
    ChatHistoryPlacement placement,
  )
  onMoveTo;
  final bool Function(core_proxy.ChatHistoryListItem) canAcceptDrop;
  final ConversationDragController? drag;
  final bool Function(core_proxy.ChatHistoryListItem, ChatHistoryPlacement)?
  blocksPlacement;
  final bool canDetach;
  final VoidCallback onDetach;
  final Widget? childToggle;
  final bool nested;
  final bool workspaceStyle;

  @override
  State<ConversationDrawerItem> createState() => _ConversationDrawerItemState();
}

class _ConversationDrawerItemState extends State<ConversationDrawerItem>
    with SingleTickerProviderStateMixin, AutomaticKeepAliveClientMixin {
  final _dragPoint = ValueNotifier(Offset.zero);
  bool _dragging = false;
  ChatHistoryPlacement? _placement;
  bool _blocked = false;

  /// Retains the source until pointer release even when edge scrolling recycles rows.
  @override
  bool get wantKeepAlive => _dragging;

  /// Resolves the current pointer on both hover and release, including after scrolling.
  ChatHistoryPlacement? _placementAt(Offset position) {
    final box = context.findRenderObject()! as RenderBox;
    final point = box.globalToLocal(position);
    if (!box.size.contains(point)) return null;
    return resolveChatHistoryDrop(point, box.size);
  }

  /// Checks the same placement rules for preview and release.
  bool _blocksDrop(
    core_proxy.ChatHistoryListItem moved,
    ChatHistoryPlacement placement,
  ) =>
      !widget.canAcceptDrop(moved) ||
      widget.blocksPlacement?.call(moved, placement) == true;

  /// Tracks the active subregion without rebuilding for every pointer pixel.
  void _previewDrop(DragTargetDetails<core_proxy.ChatHistoryListItem> details) {
    if (details.data.id == widget.history.id) return;
    final placement = _placementAt(details.offset);
    if (placement == null || placement == _placement) return;
    setState(() {
      _placement = placement;
      _blocked = _blocksDrop(details.data, placement);
    });
  }

  /// Clears the target marker on leave or release.
  void _clearPreview() {
    if (_placement == null) return;
    setState(() {
      _placement = null;
    });
  }

  late final AnimationController _marqueeController;

  @override
  void initState() {
    super.initState();
    _marqueeController = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 900),
    );
    if (widget.isRunning) {
      _marqueeController.repeat();
    }
  }

  @override
  void didUpdateWidget(covariant ConversationDrawerItem oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.isRunning != oldWidget.isRunning) {
      if (widget.isRunning) {
        _marqueeController.repeat();
      } else {
        _marqueeController.stop();
        _marqueeController.reset();
      }
    }
  }

  @override
  void dispose() {
    _dragPoint.dispose();
    _marqueeController.dispose();
    super.dispose();
  }

  bool _hovered = false;
  bool _menuOpen = false;

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final workspaceStyle = widget.workspaceStyle;
    final selected = widget.selected;
    final appearance = widget.appearance;
    final history = widget.history;
    final active = _hovered || _menuOpen;
    final windowSize = MediaQuery.sizeOf(context);
    final platform = Theme.of(context).platform;
    final touchPlatform =
        platform == TargetPlatform.android || platform == TargetPlatform.iOS;
    final showActions = active || selected || touchPlatform;

    return DragTarget<core_proxy.ChatHistoryListItem>(
      onWillAcceptWithDetails: (details) =>
          details.data.id != history.id && widget.canAcceptDrop(details.data),
      onMove: _previewDrop,
      onLeave: (_) => _clearPreview(),
      onAcceptWithDetails: (details) {
        final placement = _placementAt(details.offset);
        _clearPreview();
        if (placement == null || _blocksDrop(details.data, placement)) {
          return;
        }
        widget.onMoveTo(details.data, placement);
      },
      builder: (context, candidateData, rejectedData) {
        final row = MouseRegion(
          onEnter: (_) => setState(() => _hovered = true),
          onExit: (_) => setState(() => _hovered = false),
          child: ThemeConversationRow(
            title: widget.title,
            selected: selected,
            active: active,
            appearance: appearance,
            workspaceStyle: workspaceStyle,
            nested: widget.nested,
            metadata: widget.childToggle,
            pinned: history.pinned,
            locked: history.locked,
            dragHovering: false,
            showActions: showActions,
            onTap: widget.onClick,
            onLongPress: widget.onLongPress,
            surfaceWrapper: (surface) => SwipeActions(
              key: ValueKey<String>('conversation-${history.id}'),
              onStartAction: widget.onRename,
              onEndAction: widget.onSwipeDelete,
              background: _SwipeActionBackground(
                alignment: AlignmentDirectional.centerStart,
                color: Theme.of(context).colorScheme.primary,
                icon: Icons.edit,
                label: context.l10n.workspaceFileRename,
              ),
              secondaryBackground: _SwipeActionBackground(
                alignment: AlignmentDirectional.centerEnd,
                color: Theme.of(context).colorScheme.error,
                icon: Icons.delete,
                label: context.l10n.delete,
              ),
              child: surface,
            ),
            leading: Draggable<core_proxy.ChatHistoryListItem>(
              data: history,
              dragAnchorStrategy: (_, _, position) {
                _dragPoint.value = position;
                return Offset.zero;
              },
              maxSimultaneousDrags: 1,
              onDragStarted: () {
                _dragging = true;
                updateKeepAlive();
                widget.drag?.start(context);
              },
              onDragUpdate: (details) {
                _dragPoint.value = details.globalPosition;
                widget.drag?.update(details);
              },
              onDragEnd: (details) {
                _dragging = false;
                updateKeepAlive();
                widget.drag?.stop();
                if (details.wasAccepted) return;
                final offset = details.offset;
                final outsideWindow =
                    offset.dx < 0 ||
                    offset.dy < 0 ||
                    offset.dx > windowSize.width ||
                    offset.dy > windowSize.height;
                if (widget.canDetach && outsideWindow) widget.onDetach();
              },
              feedback: ValueListenableBuilder<Offset>(
                valueListenable: _dragPoint,
                builder: (context, point, child) {
                  final above = point.dy >= 75;
                  return FractionalTranslation(
                    translation: Offset(
                      -(point.dx / windowSize.width).clamp(0.0, 1.0),
                      above ? -1 : 0,
                    ),
                    child: Transform.translate(
                      offset: Offset(0, above ? -24 : 24),
                      child: child,
                    ),
                  );
                },
                child: Material(
                  color: Colors.transparent,
                  child: ConstrainedBox(
                    constraints: const BoxConstraints(maxWidth: 210),
                    child: _DraggingConversationItem(
                      history: history,
                      title: widget.title,
                      appearance: appearance,
                    ),
                  ),
                ),
              ),
              childWhenDragging: SizedBox(
                width: 18,
                height: 28,
                child: ColoredBox(
                  color: Colors.transparent,
                  child: Align(
                    alignment: AlignmentDirectional.centerStart,
                    child: Opacity(
                      opacity: 0.35,
                      child: _ConversationStatusHandle(
                        isRunning: widget.isRunning,
                        unread: widget.unread,
                        attention: widget.attention,
                        animation: _marqueeController,
                        selected: selected,
                        hovered: active,
                        appearance: appearance,
                        compact: workspaceStyle,
                      ),
                    ),
                  ),
                ),
              ),
              child: MouseRegion(
                cursor: SystemMouseCursors.grab,
                child: SizedBox(
                  width: 18,
                  height: 28,
                  child: ColoredBox(
                    color: Colors.transparent,
                    child: Align(
                      alignment: AlignmentDirectional.centerStart,
                      child: AnimatedOpacity(
                        duration: const Duration(milliseconds: 140),
                        opacity:
                            active ||
                                selected ||
                                widget.isRunning ||
                                widget.unread ||
                                widget.attention != null
                            ? 1.0
                            : 0.92,
                        child: _ConversationStatusHandle(
                          isRunning: widget.isRunning,
                          unread: widget.unread,
                          attention: widget.attention,
                          animation: _marqueeController,
                          selected: selected,
                          hovered: active,
                          appearance: appearance,
                          compact: workspaceStyle,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
            action: _ConversationMoreMenuButton(
              history: history,
              selected: selected,
              appearance: appearance,
              compact: workspaceStyle,
              onSearchMessages: widget.onSearchMessages,
              onViewFavorites: widget.onViewFavorites,
              onRename: widget.onRename,
              onBindWorkspace: widget.onBindWorkspace,
              onTogglePinned: widget.onTogglePinned,
              onToggleLocked: widget.onToggleLocked,
              onDelete: widget.onDelete,
              onMenuOpenChanged: (open) {
                if (mounted) setState(() => _menuOpen = open);
              },
            ),
          ),
        );
        return Stack(
          children: [
            row,
            if (_placement != null &&
                (candidateData.isNotEmpty || rejectedData.isNotEmpty))
              Positioned.fill(
                child: ConversationDropMarker(
                  placement: _placement!,
                  blocked: _blocked,
                ),
              ),
          ],
        );
      },
    );
  }
}

class PluginNavigationDrawerItem extends StatelessWidget {
  /// Creates a plugin navigation item and its optional phone drag lifecycle.
  const PluginNavigationDrawerItem({
    super.key,
    required this.entry,
    required this.selected,
    required this.appearance,
    required this.onClick,
    this.onDockDragChanged,
  });

  final NavigationEntrySpec entry;
  final bool selected;
  final NavigationDrawerAppearance appearance;
  final VoidCallback onClick;
  final ValueChanged<bool>? onDockDragChanged;

  static const double _endPadding = 12;

  /// Builds the navigation row inside its sidebar drag source.
  @override
  Widget build(BuildContext context) {
    final shape = BorderRadius.circular(9);
    final contentColor = selected
        ? appearance.selectedContentColor
        : appearance.itemColor;
    final item = Padding(
      padding: const EdgeInsetsDirectional.only(
        start: 12,
        end: _endPadding,
        bottom: 2,
      ),
      child: ThemeSidebarButtonSurface(
        appearance: appearance,
        color: selected
            ? appearance.selectedContainerColor
            : Colors.transparent,
        borderRadius: shape,
        child: InkWell(
          borderRadius: shape,
          onTap: onClick,
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 11),
            child: Row(
              children: <Widget>[
                Icon(entry.icon, size: 18, color: contentColor),
                const SizedBox(width: 10),
                Expanded(
                  child: Text(
                    entry.title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: Theme.of(context).textTheme.bodySmall?.copyWith(
                      color: contentColor,
                      fontWeight: OperitFontWeight.medium,
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
    return _PrimarySidebarDragSource(
      entry: entry,
      onDockDragChanged: onDockDragChanged,
      child: item,
    );
  }
}

class _PrimarySidebarDragSource extends StatelessWidget {
  /// Creates a primary dock item that can accept incoming plugin drops.
  const _PrimarySidebarDragSource({
    required this.entry,
    required this.onDockDragChanged,
    required this.child,
  });

  final NavigationEntrySpec entry;
  final ValueChanged<bool>? onDockDragChanged;
  final Widget child;

  /// Builds a primary sidebar drag source and reorder drop target.
  @override
  Widget build(BuildContext context) {
    final controller = SidebarDockScope.maybeOf(context);
    if (controller == null) {
      return child;
    }
    return DragTarget<SidebarDockDragPayload>(
      onWillAcceptWithDetails: (details) {
        return details.data.entryId != entry.entryId &&
            controller.canMove(
              details.data.entryId,
              SidebarDockLocation.primary,
            );
      },
      onAcceptWithDetails: (details) {
        final entries = controller.primaryEntries;
        final index = entries.indexWhere(
          (candidate) => candidate.entryId == entry.entryId,
        );
        controller.move(
          details.data.entryId,
          location: SidebarDockLocation.primary,
          insertionIndex: index < 0 ? entries.length : index,
        );
      },
      builder: (context, candidateData, rejectedData) {
        final decoratedChild = DecoratedBox(
          decoration: candidateData.isEmpty
              ? const BoxDecoration()
              : BoxDecoration(
                  border: BorderDirectional(
                    start: BorderSide(
                      width: 3,
                      color: Theme.of(context).colorScheme.primary,
                    ),
                  ),
                ),
          child: child,
        );
        if (!controller.canMove(entry.entryId, SidebarDockLocation.secondary)) {
          return decoratedChild;
        }
        final data = SidebarDockDragPayload(entryId: entry.entryId);
        final feedback = Material(
          elevation: 8,
          color: Colors.transparent,
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 260),
            child: Opacity(opacity: 0.92, child: child),
          ),
        );
        final placeholder = Opacity(opacity: 0.32, child: child);
        final onDragChanged = onDockDragChanged;
        if (onDragChanged != null) {
          return LongPressDraggable<SidebarDockDragPayload>(
            maxSimultaneousDrags: 1,
            data: data,
            feedback: feedback,
            childWhenDragging: placeholder,
            onDragStarted: () => onDragChanged(true),
            onDragCompleted: () => onDragChanged(false),
            onDraggableCanceled: (_, _) => onDragChanged(false),
            child: decoratedChild,
          );
        }
        return Draggable<SidebarDockDragPayload>(
          data: data,
          feedback: feedback,
          childWhenDragging: placeholder,
          child: decoratedChild,
        );
      },
    );
  }
}

class SidebarStatusText extends StatelessWidget {
  const SidebarStatusText({
    super.key,
    required this.text,
    required this.appearance,
  });

  final String text;
  final NavigationDrawerAppearance appearance;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: const EdgeInsetsDirectional.fromSTEB(28, 6, 16, 10),
      child: Text(
        text,
        maxLines: 3,
        overflow: TextOverflow.ellipsis,
        style: Theme.of(context).textTheme.bodySmall?.copyWith(
          color: appearance.itemColor.withValues(alpha: 0.72),
        ),
      ),
    );
  }
}

class BottomSidebarAction extends StatelessWidget {
  const BottomSidebarAction({
    super.key,
    required this.icon,
    required this.label,
    required this.appearance,
    required this.onClick,
    this.selected = false,
  });

  final IconData icon;
  final String label;
  final NavigationDrawerAppearance appearance;
  final VoidCallback onClick;
  final bool selected;

  @override
  Widget build(BuildContext context) {
    return ThemeBottomSidebarAction(
      icon: icon,
      label: label,
      appearance: appearance,
      onClick: onClick,
      selected: selected,
    );
  }
}

class _ConversationMoreMenuButton extends StatelessWidget {
  const _ConversationMoreMenuButton({
    required this.history,
    required this.selected,
    required this.appearance,
    required this.onRename,
    required this.onBindWorkspace,
    required this.onTogglePinned,
    required this.onToggleLocked,
    required this.onDelete,
    this.onMenuOpenChanged,
    this.onSearchMessages,
    this.onViewFavorites,
    this.compact = false,
  });

  final core_proxy.ChatHistoryListItem history;
  final bool selected;
  final NavigationDrawerAppearance appearance;
  final VoidCallback? onSearchMessages;
  final VoidCallback? onViewFavorites;
  final VoidCallback onRename;
  final VoidCallback onBindWorkspace;
  final VoidCallback onTogglePinned;
  final VoidCallback onToggleLocked;
  final VoidCallback onDelete;
  final ValueChanged<bool>? onMenuOpenChanged;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    final color =
        (selected ? appearance.selectedContentColor : appearance.itemColor)
            .withValues(alpha: 0.78);
    return SidebarMoreMenuButton<_ConversationQuickAction>(
      compact: compact,
      color: color,
      onMenuOpenChanged: onMenuOpenChanged,
      onSelected: (action) {
        switch (action) {
          case _ConversationQuickAction.searchMessages:
            onSearchMessages?.call();
          case _ConversationQuickAction.viewFavorites:
            onViewFavorites?.call();
          case _ConversationQuickAction.rename:
            onRename();
          case _ConversationQuickAction.bindWorkspace:
            onBindWorkspace();
          case _ConversationQuickAction.togglePinned:
            onTogglePinned();
          case _ConversationQuickAction.toggleLocked:
            onToggleLocked();
          case _ConversationQuickAction.delete:
            onDelete();
        }
      },
      actions: <SidebarMenuAction<_ConversationQuickAction>>[
        if (onSearchMessages != null)
          SidebarMenuAction(
            value: _ConversationQuickAction.searchMessages,
            icon: Icons.search_rounded,
            label: context.l10n.messageLocatorSearchMessages,
          ),
        if (onViewFavorites != null)
          SidebarMenuAction(
            value: _ConversationQuickAction.viewFavorites,
            icon: Icons.star_outline_rounded,
            label: context.l10n.messageLocatorViewFavorites,
          ),
        SidebarMenuAction(
          value: _ConversationQuickAction.rename,
          icon: Icons.edit_outlined,
          label: context.l10n.renameConversationTitle,
        ),
        SidebarMenuAction(
          value: _ConversationQuickAction.bindWorkspace,
          icon: Icons.folder_open_outlined,
          label: context.l10n.uiCollapsedDrawerContentLabel,
        ),
        SidebarMenuAction(
          value: _ConversationQuickAction.togglePinned,
          icon: history.pinned
              ? Icons.push_pin_outlined
              : Icons.push_pin_rounded,
          label: history.pinned ? context.l10n.unpin : context.l10n.pin,
        ),
        SidebarMenuAction(
          value: _ConversationQuickAction.toggleLocked,
          icon: history.locked ? Icons.lock_open_rounded : Icons.lock_rounded,
          label: history.locked ? context.l10n.unlock : context.l10n.lock,
        ),
        SidebarMenuAction(
          value: _ConversationQuickAction.delete,
          icon: Icons.delete_outline_rounded,
          label: context.l10n.delete,
          dividerBefore: true,
          danger: true,
        ),
      ],
    );
  }
}

class _ConversationStatusHandle extends StatelessWidget {
  /// Creates the existing generic activity handle without an unused widget key.
  const _ConversationStatusHandle({
    required this.isRunning,
    this.unread = false,
    this.attention,
    required this.selected,
    required this.hovered,
    required this.appearance,
    this.animation,
    this.compact = false,
  });

  final bool isRunning;
  final bool unread;
  final DrawerAttention? attention;
  final bool selected;
  final bool hovered;
  final NavigationDrawerAppearance appearance;
  final Animation<double>? animation;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    return ThemeConversationStatusHandle(
      isRunning: isRunning,
      unread: unread && attention == null,
      attentionColor: switch (attention) {
        DrawerAttention.failed => Theme.of(context).colorScheme.error,
        DrawerAttention.approval => Colors.orange.shade700,
        null => null,
      },
      tooltip: switch (attention) {
        DrawerAttention.failed => context.l10n.failed,
        DrawerAttention.approval => context.l10n.toolApprovalTitle,
        null when isRunning =>
          context.l10n.uiTopBarCapsuleModelsExecutionActivityLabel5,
        null when unread => context.l10n.drawerUnreadReply,
        null => context.l10n.drawerDragConversation,
      },
      selected: selected,
      hovered: hovered,
      appearance: appearance,
      animation: animation,
      compact: compact,
    );
  }
}

class _StaticDotsPainter extends CustomPainter {
  const _StaticDotsPainter({required this.color});

  final Color color;

  static const List<Offset> _positions = <Offset>[
    Offset(0.22, 0.16), // Top-Left
    Offset(0.22, 0.50), // Mid-Left
    Offset(0.22, 0.84), // Bottom-Left
    Offset(0.78, 0.84), // Bottom-Right
    Offset(0.78, 0.50), // Mid-Right
    Offset(0.78, 0.16), // Top-Right
  ];

  @override
  void paint(Canvas canvas, Size size) {
    final paint = Paint()
      ..color = color
      ..style = PaintingStyle.fill;
    final dotRadius = size.width * 0.11;

    for (final pos in _positions) {
      canvas.drawCircle(
        Offset(size.width * pos.dx, size.height * pos.dy),
        dotRadius,
        paint,
      );
    }
  }

  @override
  bool shouldRepaint(covariant _StaticDotsPainter oldDelegate) {
    return oldDelegate.color != color;
  }
}

class _DraggingConversationItem extends StatelessWidget {
  const _DraggingConversationItem({
    required this.history,
    required this.title,
    required this.appearance,
  });

  final core_proxy.ChatHistoryListItem history;
  final String title;
  final NavigationDrawerAppearance appearance;

  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: BoxDecoration(
        color: appearance.selectedContainerColor,
        borderRadius: BorderRadius.circular(12),
        boxShadow: <BoxShadow>[
          BoxShadow(
            blurRadius: 18,
            color: Colors.black.withValues(alpha: 0.18),
          ),
        ],
      ),
      child: Padding(
        padding: const EdgeInsetsDirectional.fromSTEB(10, 7, 12, 7),
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            CustomPaint(
              size: const Size(14, 18),
              painter: _StaticDotsPainter(
                color: appearance.selectedContentColor.withValues(alpha: 0.72),
              ),
            ),
            const SizedBox(width: 8),
            Flexible(
              child: Text(
                title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: Theme.of(context).textTheme.bodySmall?.copyWith(
                  color: appearance.selectedContentColor,
                  fontWeight: OperitFontWeight.medium,
                ),
              ),
            ),
            if (history.pinned) ...<Widget>[
              const SizedBox(width: 6),
              Icon(
                Icons.push_pin,
                size: 13,
                color: appearance.selectedContentColor.withValues(alpha: 0.65),
              ),
            ],
            if (history.locked) ...<Widget>[
              const SizedBox(width: 6),
              Icon(
                Icons.lock,
                size: 13,
                color: appearance.selectedContentColor.withValues(alpha: 0.65),
              ),
            ],
          ],
        ),
      ),
    );
  }
}

class _SwipeActionBackground extends StatelessWidget {
  const _SwipeActionBackground({
    required this.alignment,
    required this.color,
    required this.icon,
    required this.label,
  });

  final AlignmentGeometry alignment;
  final Color color;
  final IconData icon;
  final String label;

  @override
  Widget build(BuildContext context) {
    return DecoratedBox(
      decoration: BoxDecoration(
        color: color,
        borderRadius: BorderRadius.circular(12),
      ),
      child: Align(
        alignment: alignment,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 14),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Icon(icon, color: Colors.white, size: 18),
              const SizedBox(width: 6),
              Text(
                label,
                style: Theme.of(context).textTheme.labelMedium?.copyWith(
                  color: Colors.white,
                  fontWeight: OperitFontWeight.medium,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _RoundDrawerButton extends StatelessWidget {
  /// Creates a compact action that also supports the existing inactive drag preview.
  const _RoundDrawerButton({
    required this.selected,
    required this.appearance,
    required this.icon,
    required this.onClick,
    this.tooltip,
  });

  final bool selected;
  final NavigationDrawerAppearance appearance;
  final IconData icon;
  final VoidCallback? onClick;
  final String? tooltip;

  /// Builds the compact plugin drag source and reorder drop target.
  @override
  Widget build(BuildContext context) {
    return SizedBox(
      width: 40,
      height: 40,
      child: ThemeSidebarButtonSurface(
        appearance: appearance,
        color: selected
            ? appearance.selectedContainerColor
            : Colors.transparent,
        borderRadius: BorderRadius.circular(20),
        child: IconButton(
          onPressed: onClick,
          tooltip: tooltip,
          padding: EdgeInsets.zero,
          constraints: const BoxConstraints.tightFor(width: 40, height: 40),
          iconSize: 20,
          icon: Icon(
            icon,
            color: selected
                ? appearance.selectedContentColor
                : appearance.itemColor,
          ),
        ),
      ),
    );
  }
}

class _DockedPluginRoundButton extends StatelessWidget {
  const _DockedPluginRoundButton({
    required this.entry,
    required this.insertionIndex,
    required this.selected,
    required this.appearance,
    required this.onClick,
  });

  final NavigationEntrySpec entry;
  final int insertionIndex;
  final bool selected;
  final NavigationDrawerAppearance appearance;
  final VoidCallback? onClick;

  @override
  Widget build(BuildContext context) {
    final controller = SidebarDockScope.maybeOf(context);
    final button = _RoundDrawerButton(
      selected: selected,
      appearance: appearance,
      icon: entry.icon,
      tooltip: entry.title,
      onClick: onClick,
    );
    if (controller == null ||
        !controller.canMove(entry.entryId, SidebarDockLocation.secondary)) {
      return button;
    }
    return DragTarget<SidebarDockDragPayload>(
      onWillAcceptWithDetails: (details) {
        return details.data.entryId != entry.entryId &&
            controller.canMove(
              details.data.entryId,
              SidebarDockLocation.primary,
            );
      },
      onAcceptWithDetails: (details) {
        controller.move(
          details.data.entryId,
          location: SidebarDockLocation.primary,
          insertionIndex: insertionIndex,
        );
      },
      builder: (context, candidateData, rejectedData) {
        final target = DecoratedBox(
          decoration: candidateData.isEmpty
              ? const BoxDecoration()
              : BoxDecoration(
                  border: Border.all(
                    color: Theme.of(context).colorScheme.primary,
                  ),
                  shape: BoxShape.circle,
                ),
          child: button,
        );
        return Draggable<SidebarDockDragPayload>(
          data: SidebarDockDragPayload(entryId: entry.entryId),
          feedback: Material(
            color: Colors.transparent,
            child: Opacity(opacity: 0.92, child: button),
          ),
          childWhenDragging: Opacity(opacity: 0.32, child: button),
          child: target,
        );
      },
    );
  }
}

class SidebarDockEndDropTarget extends StatelessWidget {
  const SidebarDockEndDropTarget({
    super.key,
    required this.controller,
    required this.location,
    this.height = 24,
    this.onAccepted,
  });

  final SidebarDockController? controller;
  final SidebarDockLocation location;
  final double height;
  final VoidCallback? onAccepted;

  /// Builds the trailing drop zone for one sidebar list.
  @override
  Widget build(BuildContext context) {
    final dockController = controller;
    if (dockController == null) {
      return SizedBox(height: height);
    }
    return DragTarget<SidebarDockDragPayload>(
      onWillAcceptWithDetails: (details) =>
          dockController.canMove(details.data.entryId, location),
      onAcceptWithDetails: (details) {
        final insertionIndex = location == SidebarDockLocation.primary
            ? dockController.primaryEntries.length
            : dockController.secondaryViews.length;
        dockController.move(
          details.data.entryId,
          location: location,
          insertionIndex: insertionIndex,
        );
        onAccepted?.call();
      },
      builder: (context, candidateData, rejectedData) {
        return SizedBox(
          height: height,
          child: candidateData.isEmpty
              ? null
              : DecoratedBox(
                  decoration: BoxDecoration(
                    border: Border(
                      bottom: BorderSide(
                        color: Theme.of(context).colorScheme.primary,
                        width: 2,
                      ),
                    ),
                  ),
                ),
        );
      },
    );
  }
}
