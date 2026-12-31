// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import '../../theme/OperitTheme.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../../core/bridge/OperitRuntimeBridge.dart';
import '../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../window/DesktopWindowChrome.dart';
import '../components/CollapsedDrawerContent.dart';
import '../components/DrawerConversationState.dart';
import '../components/DrawerContent.dart';
import '../components/NavigationDrawerAppearance.dart';
import '../navigation/AppNavigationModels.dart';
import '../screens/ScreenRouteRegistry.dart';
import 'NavigationLayoutMetrics.dart';
import 'NavigationSidebarState.dart';

class TabletLayout extends StatefulWidget {
  const TabletLayout({
    super.key,
    this.bridge = const ProxyCoreRuntimeBridge(),
    required this.content,
    required this.navigationEntries,
    required this.pluginSidebarEntries,
    required this.selectedRouteId,
    required this.drawerConversationState,
    required this.isTabletSidebarExpanded,
    required this.sidebarState,
    required this.collapsedTabletSidebarWidth,
    required this.onNavigationEntrySelected,
    required this.onConversationActivated,
    this.onExpandSidebar,
    this.onCollapseSidebar,
  });

  final OperitRuntimeBridge bridge;
  final Widget content;
  final List<NavigationEntrySpec> navigationEntries;
  final List<NavigationEntrySpec> pluginSidebarEntries;
  final String selectedRouteId;
  final ValueListenable<DrawerConversationState> drawerConversationState;
  final bool isTabletSidebarExpanded;

  /// Keeps the chosen width alive when the host replaces this layout.
  final NavigationSidebarState sidebarState;
  final double collapsedTabletSidebarWidth;
  final ValueChanged<NavigationEntrySpec> onNavigationEntrySelected;
  final VoidCallback onConversationActivated;
  final VoidCallback? onExpandSidebar;
  final VoidCallback? onCollapseSidebar;

  @override
  State<TabletLayout> createState() => _TabletLayoutState();
}

class _TabletLayoutState extends State<TabletLayout> {
  // Reparent the live sidebar when theme materials change its ancestor tree.
  final _conversationSidebarKey = GlobalKey();
  late bool _isSidebarWidthExpanded;
  late bool _isSidebarContentExpanded;
  Timer? _contentSwitchTimer;
  Timer? _widthSwitchTimer;
  bool _resizing = false;

  @override
  void initState() {
    super.initState();
    _isSidebarWidthExpanded = widget.isTabletSidebarExpanded;
    _isSidebarContentExpanded = widget.isTabletSidebarExpanded;
  }

  @override
  void didUpdateWidget(covariant TabletLayout oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.selectedRouteId != widget.selectedRouteId) {
      _resizing = false;
    }
    if (oldWidget.isTabletSidebarExpanded == widget.isTabletSidebarExpanded) {
      return;
    }

    _contentSwitchTimer?.cancel();
    _widthSwitchTimer?.cancel();
    _resizing = false;

    final motion = ThemeUiEngineScope.motionOf(context);
    if (widget.isTabletSidebarExpanded) {
      setState(() {
        _isSidebarWidthExpanded = true;
      });
      _contentSwitchTimer = Timer(motion.tabletSidebarWidthDuration, () {
        if (!mounted) {
          return;
        }
        setState(() {
          _isSidebarContentExpanded = true;
        });
      });
    } else {
      setState(() {
        _isSidebarContentExpanded = false;
      });
      _widthSwitchTimer = Timer(motion.tabletSidebarContentDuration, () {
        if (!mounted) {
          return;
        }
        setState(() {
          _isSidebarWidthExpanded = false;
        });
      });
    }
  }

  @override
  void dispose() {
    _contentSwitchTimer?.cancel();
    _widthSwitchTimer?.cancel();
    super.dispose();
  }

  /// Toggles the conversation list independently from chat activation and creation.
  void _handleConversationNavigationPressed() {
    final isChatRoute =
        widget.selectedRouteId ==
        ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.aiChat);
    if (isChatRoute && widget.isTabletSidebarExpanded) {
      widget.onCollapseSidebar?.call();
      return;
    }
    widget.onExpandSidebar?.call();
    widget.onConversationActivated();
  }

  @override
  Widget build(BuildContext context) {
    final appearance = navigationDrawerAppearanceOf(context);
    final motion = ThemeUiEngineScope.motionOf(context);
    final isChatRoute =
        widget.selectedRouteId ==
        ScreenRouteRegistry.routeIdOf(ScreenRouteRegistry.aiChat);
    final contentInsets = DesktopContentPanel.contentInsets;
    final content = RepaintBoundary(child: widget.content);

    return Row(
      children: <Widget>[
        SizedBox(
          key: const ValueKey('desktop-primary-navigation'),
          width: widget.collapsedTabletSidebarWidth,
          height: double.infinity,
          child: RepaintBoundary(
            child: _sidebarSurface(
              appearance: appearance,
              primaryNavigation: true,
              child: Padding(
                padding: EdgeInsets.only(
                  top: contentInsets.top,
                  bottom: contentInsets.bottom,
                ),
                child: ValueListenableBuilder<DrawerConversationState>(
                  valueListenable: widget.drawerConversationState,
                  builder: (context, drawerState, _) => CollapsedDrawerContent(
                    bridge: widget.bridge,
                    navigationEntries: widget.navigationEntries,
                    pluginEntries: widget.pluginSidebarEntries,
                    selectedRouteId: widget.selectedRouteId,
                    appearance: appearance,
                    currentChatId: drawerState.currentChatId,
                    histories: drawerState.histories,
                    onNavigationEntrySelected: widget.onNavigationEntrySelected,
                    onConversationNavigationPressed:
                        _handleConversationNavigationPressed,
                    onConversationActivated: widget.onConversationActivated,
                  ),
                ),
              ),
            ),
          ),
        ),
        Expanded(
          child: DesktopContentPanel(
            child: LayoutBuilder(
              builder: (context, constraints) {
                final maximumWidth = math.min(
                  navigationSidebarMaxWidth,
                  math.max(
                    0.0,
                    constraints.maxWidth - navigationMinContentWidth,
                  ),
                );
                final hasRoom = maximumWidth >= navigationSidebarMinWidth;
                final sidebarWidth = widget.sidebarState.width
                    .clamp(
                      navigationSidebarMinWidth,
                      math.max(navigationSidebarMinWidth, maximumWidth),
                    )
                    .toDouble();
                final showConversationPanel =
                    isChatRoute && _isSidebarWidthExpanded && hasRoom;
                final targetWidth = showConversationPanel ? sidebarWidth : 0.0;
                return TweenAnimationBuilder<double>(
                  tween: Tween<double>(begin: targetWidth, end: targetWidth),
                  duration: _resizing
                      ? Duration.zero
                      : motion.tabletSidebarWidthDuration,
                  curve: motion.tabletSidebarCurve,
                  child: _conversationSidebar(
                    context: context,
                    appearance: appearance,
                    width: sidebarWidth,
                    isChatRoute: isChatRoute,
                  ),
                  builder: (context, animatedWidth, sidebar) {
                    // Window resizing can tighten constraints mid-transition.
                    final visibleWidth = animatedWidth
                        .clamp(0.0, maximumWidth)
                        .toDouble();
                    return Stack(
                      children: <Widget>[
                        Row(
                          children: <Widget>[
                            SizedBox(
                              key: const ValueKey('desktop-conversation-panel'),
                              width: visibleWidth,
                              height: double.infinity,
                              child: sidebar,
                            ),
                            Expanded(child: content),
                          ],
                        ),
                        if (showConversationPanel &&
                            widget.isTabletSidebarExpanded &&
                            _isSidebarContentExpanded &&
                            visibleWidth >= navigationSidebarMinWidth)
                          Positioned(
                            left:
                                visibleWidth -
                                navigationSidebarResizeHitWidth / 2,
                            top: 0,
                            bottom: 0,
                            width: navigationSidebarResizeHitWidth,
                            child: _ConversationSidebarResizeHandle(
                              key: const ValueKey(
                                'desktop-conversation-resize-handle',
                              ),
                              resizing: _resizing,
                              onDragStart: (_) {
                                setState(() {
                                  widget.sidebarState.width = visibleWidth;
                                  _resizing = true;
                                });
                              },
                              onDragUpdate: (details) {
                                setState(() {
                                  widget.sidebarState.width =
                                      (widget.sidebarState.width +
                                              details.delta.dx)
                                          .clamp(
                                            navigationSidebarMinWidth,
                                            maximumWidth,
                                          )
                                          .toDouble();
                                });
                              },
                              onDragEnd: () =>
                                  setState(() => _resizing = false),
                            ),
                          ),
                      ],
                    );
                  },
                );
              },
            ),
          ),
        ),
      ],
    );
  }

  /// Clips the reveal animation while laying out the list at its usable width.
  Widget _conversationSidebar({
    required BuildContext context,
    required NavigationDrawerAppearance appearance,
    required double width,
    required bool isChatRoute,
  }) {
    final motion = ThemeUiEngineScope.motionOf(context);
    return ClipRect(
      child: OverflowBox(
        alignment: Alignment.topLeft,
        minWidth: width,
        maxWidth: width,
        child: _sidebarSurface(
          appearance: appearance,
          child: DecoratedBox(
            decoration: BoxDecoration(
              border: Border(right: BorderSide(color: appearance.dividerColor)),
            ),
            child: isChatRoute
                ? AnimatedSwitcher(
                    key: _conversationSidebarKey,
                    duration: motion.tabletSidebarContentDuration,
                    switchInCurve: ThemeUiEngineScope.isMiuixOf(context)
                        ? motion.tabletSidebarCurve
                        : Curves.linear,
                    switchOutCurve: ThemeUiEngineScope.isMiuixOf(context)
                        ? motion.pageExitCurve
                        : Curves.linear,
                    transitionBuilder: !ThemeUiEngineScope.isMiuixOf(context)
                        ? AnimatedSwitcher.defaultTransitionBuilder
                        : (child, animation) => FadeTransition(
                            opacity: animation,
                            child: ScaleTransition(
                              scale: Tween<double>(
                                begin: 0.985,
                                end: 1.0,
                              ).animate(animation),
                              alignment: Alignment.topLeft,
                              child: child,
                            ),
                          ),
                    child: _isSidebarContentExpanded
                        ? ValueListenableBuilder<DrawerConversationState>(
                            key: const ValueKey('conversationSidebarContent'),
                            valueListenable: widget.drawerConversationState,
                            builder: (context, drawerState, _) => DrawerContent(
                              bridge: widget.bridge,
                              navigationEntries: widget.navigationEntries,
                              pluginEntries: const [],
                              selectedRouteId: widget.selectedRouteId,
                              appearance: appearance,
                              histories: drawerState.histories,
                              activeStreamingChatIds:
                                  drawerState.activeStreamingChatIds,
                              attention: drawerState.attention,
                              currentChatId: drawerState.currentChatId,
                              errorMessage: drawerState.errorMessage,
                              loading: drawerState.loading,
                              onNavigationEntrySelected:
                                  widget.onNavigationEntrySelected,
                              onConversationActivated:
                                  widget.onConversationActivated,
                              onCollapseSidebar: widget.onCollapseSidebar,
                              conversationsOnly: true,
                            ),
                          )
                        : const SizedBox.shrink(),
                  )
                : const SizedBox.shrink(),
          ),
        ),
      ),
    );
  }

  /// Bounds the independent sidebar background to the actual navigation pane.
  Widget _sidebarSurface({
    required NavigationDrawerAppearance appearance,
    required Widget child,
    bool primaryNavigation = false,
  }) {
    final snapshot = OperitTheme.of(context).themePreferenceSnapshot;
    final privateBackground =
        snapshot.sidebarBackgroundColor != null ||
        snapshot.useSidebarBackgroundImage;
    // The desktop surround already owns the primary rail's material.
    if (usesDesktopWindowChrome && primaryNavigation && !privateBackground) {
      return child;
    }
    return ThemeDesktopSidebarSurface(
      color: appearance.containerColor,
      snapshot: snapshot,
      showGlobalBackground: usesDesktopWindowChrome,
      child: child,
    );
  }
}

/// Places a forgiving hit target over the divider without taking layout space.
class _ConversationSidebarResizeHandle extends StatefulWidget {
  const _ConversationSidebarResizeHandle({
    super.key,
    required this.resizing,
    required this.onDragStart,
    required this.onDragUpdate,
    required this.onDragEnd,
  });

  final bool resizing;
  final GestureDragStartCallback onDragStart;
  final GestureDragUpdateCallback onDragUpdate;
  final VoidCallback onDragEnd;

  @override
  State<_ConversationSidebarResizeHandle> createState() =>
      _ConversationSidebarResizeHandleState();
}

class _ConversationSidebarResizeHandleState
    extends State<_ConversationSidebarResizeHandle> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) => MouseRegion(
    cursor: SystemMouseCursors.resizeColumn,
    onEnter: (_) => setState(() => _hovered = true),
    onExit: (_) => setState(() => _hovered = false),
    child: GestureDetector(
      behavior: HitTestBehavior.opaque,
      dragStartBehavior: DragStartBehavior.down,
      onHorizontalDragStart: widget.onDragStart,
      onHorizontalDragUpdate: widget.onDragUpdate,
      onHorizontalDragEnd: (_) => widget.onDragEnd(),
      onHorizontalDragCancel: widget.onDragEnd,
      child: Center(
        child: AnimatedContainer(
          duration: ThemeUiEngineScope.motionOf(context).resizeHandleDuration,
          width: 2,
          height: double.infinity,
          color: _hovered || widget.resizing
              ? Theme.of(context).colorScheme.primary.withValues(alpha: 0.75)
              : Colors.transparent,
        ),
      ),
    ),
  );
}
