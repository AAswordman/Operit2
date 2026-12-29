// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/gestures.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import 'package:operit2/l10n/AppLocalization.dart';
import '../viewmodel/ChatViewModel.dart';
import 'ChatScrollRailGeometry.dart';
import 'ChatMessageLocatorContent.dart';

export 'ChatMessageLocatorContent.dart';

typedef LoadMessageLocatorEntries =
    Future<List<ChatMessageLocatorPreview>> Function(
      String chatId,
      String query,
    );
typedef ToggleFavoriteMessage =
    Future<void> Function(int timestamp, bool isFavorite);
typedef RevealMessageForLocator = Future<bool> Function(int timestamp);

/// Routes lookup selections and keyboard requests for the mounted transcript.
class ChatMessageNavigationController extends ChangeNotifier {
  final openRequests = ValueNotifier<int>(0);
  String? chatId;
  int? timestamp;

  void open() => openRequests.value++;

  void jumpTo(String selectedChatId, int selectedTimestamp) {
    chatId = selectedChatId;
    timestamp = selectedTimestamp;
    notifyListeners();
  }

  @override
  void dispose() {
    openRequests.dispose();
    super.dispose();
  }
}

class ChatScrollMessageAnchor {
  const ChatScrollMessageAnchor({
    required this.timestamp,
    required this.index,
    required this.key,
    required this.absoluteTopPx,
    required this.heightPx,
  });

  final int timestamp;
  final int index;
  final GlobalKey key;
  final double absoluteTopPx;
  final double heightPx;
}

class ChatScrollNavigator extends StatefulWidget {
  const ChatScrollNavigator({
    super.key,
    this.messageNavigation,
    this.onLeft = false,
    this.showRail = true,
    required this.messages,
    required this.currentChatId,
    required this.scrollController,
    required this.messageAnchors,
    required this.viewportHeight,
    required this.autoScrollToBottom,
    required this.hasNewerDisplayHistory,
    required this.loadLocatorEntries,
    required this.onRequestLatestMessages,
    required this.onAutoScrollToBottomChanged,
    required this.onJumpToMessageTimestamp,
    required this.onJumpToMessage,
    required this.onToggleFavoriteMessage,
    required this.onRequestScrollToBottom,
    required this.showNavigatorChip,
    required this.onNavigatorChipHidden,
  });

  final ChatMessageNavigationController? messageNavigation;
  final bool onLeft;
  final bool showRail;
  final List<ChatUiMessage> messages;
  final String? currentChatId;
  final ScrollController scrollController;
  final ValueListenable<Map<int, ChatScrollMessageAnchor>> messageAnchors;
  final double viewportHeight;
  final bool autoScrollToBottom;
  final bool hasNewerDisplayHistory;
  final LoadMessageLocatorEntries loadLocatorEntries;
  final Future<void> Function() onRequestLatestMessages;
  final ValueChanged<bool> onAutoScrollToBottomChanged;
  final ValueChanged<int> onJumpToMessageTimestamp;
  final ValueChanged<int> onJumpToMessage;
  final ToggleFavoriteMessage onToggleFavoriteMessage;
  final VoidCallback onRequestScrollToBottom;
  final bool showNavigatorChip;
  final VoidCallback onNavigatorChipHidden;

  @override
  State<ChatScrollNavigator> createState() => _ChatScrollNavigatorState();
}

class _ChatScrollNavigatorState extends State<ChatScrollNavigator> {
  List<ChatMessageLocatorPreview> _locatorEntries =
      const <ChatMessageLocatorPreview>[];

  bool _locatorLoadFailed = false;
  int? _hoveredEntryIndex;
  double _hoveredEntryCenter = 0;
  int _locatorLoadGeneration = 0;
  int? _activeTimestamp;

  /// Loads global index metadata and bounded previews through the dedicated index API.
  @override
  void initState() {
    super.initState();
    widget.messageNavigation?.addListener(_onMessageNavigation);
    widget.scrollController.addListener(_updateActiveMessage);
    widget.messageAnchors.addListener(_updateActiveMessage);
    _activeTimestamp = _resolveActiveTimestamp();
    _scheduleActiveMessageUpdate();
    _loadLocatorEntries();
  }

  /// Refreshes history geometry without retaining a preview from another chat.
  @override
  void didUpdateWidget(ChatScrollNavigator oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.scrollController != widget.scrollController) {
      oldWidget.scrollController.removeListener(_updateActiveMessage);
      widget.scrollController.addListener(_updateActiveMessage);
    }
    if (oldWidget.messageAnchors != widget.messageAnchors) {
      oldWidget.messageAnchors.removeListener(_updateActiveMessage);
      widget.messageAnchors.addListener(_updateActiveMessage);
    }
    _activeTimestamp = _resolveActiveTimestamp();
    if (oldWidget.scrollController != widget.scrollController ||
        oldWidget.viewportHeight != widget.viewportHeight) {
      _scheduleActiveMessageUpdate();
    }
    if (oldWidget.messageNavigation != widget.messageNavigation) {
      oldWidget.messageNavigation?.removeListener(_onMessageNavigation);
      widget.messageNavigation?.addListener(_onMessageNavigation);
    }
    if (oldWidget.viewportHeight != widget.viewportHeight ||
        oldWidget.onLeft != widget.onLeft) {
      _hoveredEntryIndex = null;
    }
    if (!widget.showRail && !oldWidget.showRail) return;
    final favoritesChanged =
        !identical(oldWidget.messages, widget.messages) &&
        _favoritesChanged(oldWidget.messages, widget.messages);
    final messagesChanged =
        oldWidget.messages.length != widget.messages.length ||
        oldWidget.messages.firstOrNull?.timestamp !=
            widget.messages.firstOrNull?.timestamp ||
        oldWidget.messages.lastOrNull?.timestamp !=
            widget.messages.lastOrNull?.timestamp;
    if (oldWidget.showRail != widget.showRail ||
        messagesChanged ||
        favoritesChanged ||
        oldWidget.currentChatId != widget.currentChatId) {
      _hoveredEntryIndex = null;
      if (oldWidget.currentChatId != widget.currentChatId) {
        _locatorEntries = const <ChatMessageLocatorPreview>[];
      }
      _loadLocatorEntries();
    }
  }

  /// Builds an isolated paint-driven rail and a preview only for the selected row.
  @override
  Widget build(BuildContext context) {
    if (widget.viewportHeight <= 60.0 || !widget.viewportHeight.isFinite) {
      return const SizedBox.shrink();
    }

    final entries = _getEntries();
    final geometry = entries.isEmpty
        ? null
        : ChatScrollRailGeometry(
            entryCount: entries.length,
            viewportHeight: widget.viewportHeight,
          );
    final hoveredIndex = _hoveredEntryIndex;

    return LayoutBuilder(
      builder: (context, constraints) {
        final previewWidth = math.min(
          210.0,
          math.max(
            0.0,
            constraints.maxWidth - ChatScrollRailGeometry.interactionWidth - 24,
          ),
        );
        return Stack(
          children: <Widget>[
            if (_locatorLoadFailed)
              Positioned(
                left: widget.onLeft ? 0 : null,
                right: widget.onLeft ? null : 0,
                top: 16,
                child: IconButton(
                  key: const ValueKey('chat-message-index-retry'),
                  tooltip: context.l10n.messageLocatorLoadFailed,
                  onPressed: _loadLocatorEntries,
                  icon: const Icon(Icons.refresh_rounded),
                ),
              ),
            if (geometry != null)
              Positioned(
                left: widget.onLeft ? 0 : null,
                right: widget.onLeft ? null : 0,
                top: 0,
                bottom: 0,
                width: ChatScrollRailGeometry.interactionWidth,
                child: Transform.flip(
                  flipX: widget.onLeft,
                  child: _MessageTickRail(
                    key: ValueKey((widget.currentChatId, widget.onLeft)),
                    entries: entries,
                    activeTimestamp: _resolveActiveTimestamp(),
                    geometry: geometry,
                    onHoverEntry: (index, center) {
                      if (_hoveredEntryIndex == index &&
                          _hoveredEntryCenter == center) {
                        return;
                      }
                      setState(() {
                        _hoveredEntryIndex = index;
                        _hoveredEntryCenter = center;
                      });
                    },
                    onTapTick: _handleJumpToMessage,
                  ),
                ),
              ),
            if (hoveredIndex != null &&
                hoveredIndex < entries.length &&
                previewWidth > 0)
              Positioned(
                left: widget.onLeft
                    ? ChatScrollRailGeometry.interactionWidth + 8
                    : null,
                right: widget.onLeft
                    ? null
                    : ChatScrollRailGeometry.interactionWidth + 8,
                top: (_hoveredEntryCenter - 32).clamp(
                  8.0,
                  math.max(8.0, widget.viewportHeight - 112),
                ),
                child: IgnorePointer(
                  child: SizedBox(
                    width: previewWidth,
                    child: _CodexHoverTooltipCard(entry: entries[hoveredIndex]),
                  ),
                ),
              ),
            if (!widget.autoScrollToBottom)
              Positioned(
                left: 0,
                right: 0,
                bottom: 16,
                child: Center(
                  child: _ScrollToBottomCircleButton(
                    onTap: widget.onRequestScrollToBottom,
                  ),
                ),
              ),
          ],
        );
      },
    );
  }

  /// Pins boundary highlights to endpoint messages and tracks the center between them.
  int? _resolveActiveTimestamp() {
    final scroll = widget.scrollController;
    if (!scroll.hasClients ||
        scroll.positions.length != 1 ||
        !scroll.position.hasPixels ||
        widget.viewportHeight <= 0 ||
        !widget.viewportHeight.isFinite) {
      return widget.messages.lastOrNull?.timestamp;
    }
    final position = scroll.position;
    if (position.hasContentDimensions) {
      // A transcript that fits entirely in the viewport stays on its latest message.
      if (position.pixels >= position.maxScrollExtent) {
        return widget.messages.lastOrNull?.timestamp;
      }
      if (position.pixels <= position.minScrollExtent) {
        return widget.messages.firstOrNull?.timestamp;
      }
    }
    final viewportCenter = scroll.offset + widget.viewportHeight / 2;
    ChatScrollMessageAnchor? centeredAnchor;
    double? centeredDistance;
    for (final anchor in widget.messageAnchors.value.values) {
      final distance =
          ((anchor.absoluteTopPx + anchor.heightPx / 2) - viewportCenter).abs();
      if (centeredDistance == null || distance < centeredDistance) {
        centeredAnchor = anchor;
        centeredDistance = distance;
      }
    }
    return centeredAnchor?.timestamp ?? widget.messages.lastOrNull?.timestamp;
  }

  /// Rebuilds the index only when scrolling selects a different message.
  void _updateActiveMessage() {
    final timestamp = _resolveActiveTimestamp();
    if (_activeTimestamp == timestamp) return;
    setState(() => _activeTimestamp = timestamp);
  }

  /// Resolves boundary selection after a viewport first receives its dimensions.
  void _scheduleActiveMessageUpdate() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) _updateActiveMessage();
    });
  }

  /// Returns the current cached history preview collection.
  List<ChatMessageLocatorPreview> _getEntries() {
    return _locatorEntries;
  }

  /// Routes a confirmed tap to its visible row or its history timestamp.
  void _handleJumpToMessage(int timestamp) {
    final targetIndex = widget.messages.indexWhere(
      (m) => m.timestamp == timestamp,
    );
    if (targetIndex >= 0) {
      widget.onJumpToMessage(targetIndex);
    } else {
      widget.onJumpToMessageTimestamp(timestamp);
    }
  }

  /// Detects metadata updates without reloading history on streamed text chunks.
  bool _favoritesChanged(
    List<ChatUiMessage> before,
    List<ChatUiMessage> after,
  ) {
    final favorites = {
      for (final message in before) message.timestamp: message.isFavorite,
    };
    return after.any(
      (message) => favorites[message.timestamp] != message.isFavorite,
    );
  }

  void _onMessageNavigation() {
    final navigation = widget.messageNavigation;
    if (navigation?.chatId == widget.currentChatId &&
        navigation?.timestamp != null) {
      _handleJumpToMessage(navigation!.timestamp!);
    }
  }

  @override
  void dispose() {
    widget.messageNavigation?.removeListener(_onMessageNavigation);
    widget.scrollController.removeListener(_updateActiveMessage);
    widget.messageAnchors.removeListener(_updateActiveMessage);
    super.dispose();
  }

  /// Reads the complete lightweight index and rejects responses from superseded chats.
  Future<void> _loadLocatorEntries() async {
    final generation = ++_locatorLoadGeneration;
    final chatId = widget.currentChatId;
    if (!widget.showRail || chatId == null || chatId.trim().isEmpty) {
      setState(() {
        _locatorEntries = const <ChatMessageLocatorPreview>[];
        _locatorLoadFailed = false;
      });
      return;
    }
    setState(() => _locatorLoadFailed = false);
    try {
      final entries = await widget.loadLocatorEntries(chatId, '');
      if (!mounted || generation != _locatorLoadGeneration) return;
      setState(() {
        _locatorEntries = entries;
        _hoveredEntryIndex = null;
      });
    } catch (_) {
      if (!mounted || generation != _locatorLoadGeneration) return;
      setState(() {
        _locatorEntries = const <ChatMessageLocatorPreview>[];
        _hoveredEntryIndex = null;
        _locatorLoadFailed = true;
      });
    }
  }
}

class _MessageTickRail extends StatefulWidget {
  /// Creates one continuous interaction region for the painted message index.
  const _MessageTickRail({
    super.key,
    required this.entries,
    required this.activeTimestamp,
    required this.geometry,
    required this.onHoverEntry,
    required this.onTapTick,
  });

  final List<ChatMessageLocatorPreview> entries;
  final int? activeTimestamp;
  final ChatScrollRailGeometry geometry;
  final void Function(int? index, double center) onHoverEntry;
  final ValueChanged<int> onTapTick;

  /// Keeps pointer motion and animation outside the transcript widget tree.
  @override
  State<_MessageTickRail> createState() => _MessageTickRailState();
}

class _MessageTickRailState extends State<_MessageTickRail>
    with SingleTickerProviderStateMixin {
  final _pointer = ValueNotifier<Offset>(Offset.zero);
  final _scroll = ScrollController();
  bool _scrolling = false;
  Timer? _edgeScrollTimer;
  Offset? _lastPressPosition;

  double get _scrollOffset => _scroll.hasClients ? _scroll.offset : 0;
  late final AnimationController _proximity;
  late final Listenable _paintSignal;
  late List<_RailTick> _ticks;
  late Map<int, int> _entryIndices;
  int? _touchPointer;
  int? _previewIndex;
  // Layout may temporarily center a different row while a jump loads history.
  // Follow the requested message while the user is adjusting this control.
  int? _accessibleTimestamp;
  double _targetProximity = 0;
  bool _disableAnimations = false;

  /// Shares repaint signals for pointer movement, animation, and rail scrolling.
  @override
  void initState() {
    super.initState();
    _proximity = AnimationController(vsync: this);
    _paintSignal = Listenable.merge(<Listenable>[
      _pointer,
      _proximity,
      _scroll,
    ]);
    _rebuildTicks();
    _revealActiveAfterLayout();
  }

  /// Refreshes metadata and follows the current message when navigation changes.
  @override
  void didUpdateWidget(covariant _MessageTickRail oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!identical(oldWidget.entries, widget.entries) ||
        oldWidget.geometry.viewportHeight != widget.geometry.viewportHeight) {
      _rebuildTicks();
      _previewIndex = null;
    }
    if (oldWidget.activeTimestamp != widget.activeTimestamp ||
        oldWidget.entries.length != widget.entries.length ||
        oldWidget.geometry.viewportHeight != widget.geometry.viewportHeight) {
      _revealActiveAfterLayout();
    }
  }

  /// Follows transcript navigation while preserving manual browsing of the rail.
  void _revealActiveAfterLayout() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted ||
          !_scroll.hasClients ||
          _touchPointer != null ||
          _scrolling) {
        return;
      }
      final index =
          _entryIndices[_accessibleTimestamp ?? widget.activeTimestamp];
      if (index == null) return;
      final geometry = widget.geometry;
      final center = (index + 0.5) * ChatScrollRailGeometry.tickSpacing;
      final offset = _scroll.offset;
      if (center < offset || center > offset + geometry.height) {
        _scroll.jumpTo(
          (center - geometry.height / 2).clamp(0.0, geometry.maxScrollOffset),
        );
        _clearPointer();
      }
    });
  }

  /// Releases the single repaint animation and pointer notifier.
  @override
  void dispose() {
    _edgeScrollTimer?.cancel();
    _scroll.dispose();
    _proximity.dispose();
    _pointer.dispose();
    super.dispose();
  }

  /// Caches message metadata; painting visits only the visible slice.
  void _rebuildTicks() {
    _entryIndices = <int, int>{
      for (final entry in widget.entries.indexed) entry.$2.timestamp: entry.$1,
    };
    if (!_entryIndices.containsKey(_accessibleTimestamp)) {
      _accessibleTimestamp = null;
    }
    _ticks = List<_RailTick>.generate(widget.entries.length, (index) {
      final entry = widget.entries[index];
      return _RailTick(
        index: index,
        isUser: entry.sender == 'user',
        isFavorite: entry.isFavorite,
      );
    }, growable: false);
  }

  /// Animates only horizontal growth; vertical motion follows the pointer directly.
  void _animateProximity(double value) {
    if (_disableAnimations || value == 1) {
      _targetProximity = value;
      if (_proximity.value != value || _proximity.isAnimating) {
        _proximity.value = value;
      }
      return;
    }
    if ((_targetProximity - value).abs() < 0.005) return;
    _targetProximity = value;
    _proximity.animateTo(
      value,
      duration: Duration(milliseconds: value == 0 ? 160 : 70),
      curve: Curves.easeOutCubic,
    );
  }

  /// Repaints on every motion but rebuilds the preview only when its row changes.
  void _updatePointer(Offset position) {
    final geometry = widget.geometry;
    _pointer.value = Offset(
      position.dx,
      position.dy.clamp(geometry.top, geometry.top + geometry.height),
    );
    if (_scrolling && _touchPointer == null) return;
    final insideHeight =
        position.dy >= geometry.hitTop &&
        position.dy <= geometry.hitTop + geometry.hitHeight;
    final selecting = _touchPointer != null;
    _animateProximity(
      selecting
          ? 1
          : insideHeight
          ? geometry.proximityAt(position.dx)
          : 0,
    );
    final index =
        selecting ||
            (insideHeight &&
                position.dx >= 0 &&
                position.dx <= ChatScrollRailGeometry.interactionWidth)
        ? geometry.entryIndexAt(position.dy, scrollOffset: _scrollOffset)
        : null;
    if (index != _previewIndex) {
      _previewIndex = index;
      widget.onHoverEntry(
        index,
        index == null
            ? 0
            : geometry.entryCenter(index, scrollOffset: _scrollOffset),
      );
    }
  }

  /// Collapses the wave after leaving the rail without changing scroll position.
  void _clearPointer() {
    _animateProximity(0);
    if (_previewIndex != null) {
      _previewIndex = null;
      widget.onHoverEntry(null, 0);
    }
  }

  /// The narrow edge strip owns one continuous press/move/release gesture.
  void _handlePointerDown(PointerDownEvent event) {
    if (_touchPointer != null || event.buttons != kPrimaryButton) return;
    _releaseAccessibleSelection();
    _touchPointer = event.pointer;
    _lastPressPosition = event.localPosition;
    _scrolling = false;
    if (_scroll.hasClients) _scroll.jumpTo(_scrollOffset);
    _updatePointer(event.localPosition);
    _edgeScrollTimer = Timer.periodic(
      const Duration(milliseconds: 16),
      (_) => _scrollAtSelectionEdge(),
    );
  }

  /// Moving always updates selection, without a long-press or swipe threshold.
  void _handlePointerMove(PointerMoveEvent event) {
    if (event.pointer != _touchPointer) return;
    _lastPressPosition = event.localPosition;
    _updatePointer(event.localPosition);
  }

  /// Holding near either edge browses long histories while preserving selection.
  void _scrollAtSelectionEdge() {
    final position = _lastPressPosition;
    if (!mounted || position == null || !_scroll.hasClients) return;
    final direction = widget.geometry.edgeScrollFactorAt(position.dy);
    if (direction == 0) return;
    final offset = (_scrollOffset + direction * 12).clamp(
      0.0,
      widget.geometry.maxScrollOffset,
    );
    if (offset == _scrollOffset) return;
    _scroll.jumpTo(offset);
    _updatePointer(position);
  }

  /// Release always confirms the current selection, including horizontal drift.
  void _handlePointerUp(PointerUpEvent event) {
    if (event.pointer != _touchPointer) return;
    final index = widget.geometry.entryIndexAt(
      event.localPosition.dy,
      scrollOffset: _scrollOffset,
    );
    _endPress();
    widget.onTapTick(widget.entries[index].timestamp);
  }

  /// Stops a cancelled press without committing its current message.
  void _handlePointerCancel(PointerCancelEvent event) {
    if (event.pointer == _touchPointer) _endPress();
  }

  /// Stops edge scrolling and clears all state owned by the completed press.
  void _endPress() {
    _edgeScrollTimer?.cancel();
    _edgeScrollTimer = null;
    _touchPointer = null;
    _lastPressPosition = null;
    _scrolling = false;
    _clearPointer();
  }

  /// Captures the entire region; individual painted ticks have no hit targets.
  @override
  Widget build(BuildContext context) {
    _disableAnimations = MediaQuery.disableAnimationsOf(context);
    final geometry = widget.geometry;
    final colors = Theme.of(context).colorScheme;
    final rail = MouseRegion(
      opaque: true,
      hitTestBehavior: HitTestBehavior.translucent,
      onHover: (event) => _updatePointer(event.localPosition),
      onExit: (_) {
        if (_touchPointer == null) _clearPointer();
      },
      child: Listener(
        behavior: HitTestBehavior.translucent,
        child: Stack(
          fit: StackFit.expand,
          children: <Widget>[
            Positioned.fill(
              child: IgnorePointer(
                child: RepaintBoundary(
                  child: CustomPaint(
                    key: const ValueKey<String>('chat-scroll-rail-paint'),
                    painter: _MessageTickPainter(
                      ticks: _ticks,
                      activeIndex:
                          _entryIndices[_accessibleTimestamp ??
                              widget.activeTimestamp],
                      geometry: geometry,
                      scroll: _scroll,
                      pointer: _pointer,
                      proximity: _proximity,
                      primary: colors.primary,
                      foreground: colors.onSurfaceVariant,
                      repaint: _paintSignal,
                    ),
                  ),
                ),
              ),
            ),
            Positioned(
              right: 0,
              top: geometry.hitTop,
              width: ChatScrollRailGeometry.interactionWidth,
              height: geometry.hitHeight,
              child: MouseRegion(
                cursor: SystemMouseCursors.click,
                opaque: true,
                child: RawGestureDetector(
                  key: const ValueKey<String>('chat-scroll-rail-hit-target'),
                  behavior: HitTestBehavior.opaque,
                  gestures: <Type, GestureRecognizerFactory>{
                    EagerGestureRecognizer:
                        GestureRecognizerFactoryWithHandlers<
                          EagerGestureRecognizer
                        >(EagerGestureRecognizer.new, (_) {}),
                  },
                  child: Listener(
                    behavior: HitTestBehavior.opaque,
                    onPointerDown: _handlePointerDown,
                    onPointerMove: _handlePointerMove,
                    onPointerUp: _handlePointerUp,
                    onPointerCancel: _handlePointerCancel,
                    child: NotificationListener<ScrollNotification>(
                      onNotification: (notification) {
                        if (_touchPointer != null) return true;
                        if (notification is ScrollStartNotification) {
                          _scrolling = true;
                          _clearPointer();
                        } else if (notification is ScrollEndNotification) {
                          _scrolling = false;
                        }
                        return true;
                      },
                      child: ScrollConfiguration(
                        behavior: ScrollConfiguration.of(
                          context,
                        ).copyWith(scrollbars: false, overscroll: false),
                        child: SingleChildScrollView(
                          controller: _scroll,
                          primary: false,
                          physics: const ClampingScrollPhysics(),
                          child: SizedBox(
                            height:
                                geometry.hitHeight + geometry.maxScrollOffset,
                            width: ChatScrollRailGeometry.interactionWidth,
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ],
        ),
      ),
    );
    final index = _accessibleIndex;
    final position = index + 1;
    final hasPrevious = index > 0;
    final hasNext = index + 1 < widget.entries.length;
    // TalkBack increases a seek bar on swipe up. The earlier message is above.
    return Semantics(
      container: true,
      excludeSemantics: true,
      slider: widget.entries.length > 1,
      label: context.l10n.messageLocatorTitle,
      value: position.toString(),
      increasedValue: hasPrevious ? (position - 1).toString() : null,
      decreasedValue: hasNext ? (position + 1).toString() : null,
      onIncrease: hasPrevious ? () => _adjustAccessibleSelection(-1) : null,
      onDecrease: hasNext ? () => _adjustAccessibleSelection(1) : null,
      onDidLoseAccessibilityFocus: _releaseAccessibleSelection,
      child: rail,
    );
  }

  /// Resolves the requested timestamp while history navigation is still loading.
  int get _accessibleIndex =>
      _entryIndices[_accessibleTimestamp ?? widget.activeTimestamp] ??
      widget.entries.length - 1;

  /// Compute each step at dispatch time, even for two actions in one frame.
  void _adjustAccessibleSelection(int delta) {
    final index = _accessibleIndex + delta;
    if (index < 0 || index >= widget.entries.length) return;
    final timestamp = widget.entries[index].timestamp;
    setState(() => _accessibleTimestamp = timestamp);
    _revealActiveAfterLayout();
    widget.onTapTick(timestamp);
  }

  /// Returns the rail to the transcript position after accessibility focus leaves.
  void _releaseAccessibleSelection() {
    if (_accessibleTimestamp == null) return;
    setState(() => _accessibleTimestamp = null);
    _revealActiveAfterLayout();
  }
}

/// Describes a message tick without allocating a widget per message.
class _RailTick {
  /// Records one message's position and markers.
  const _RailTick({
    required this.index,
    required this.isUser,
    required this.isFavorite,
  });

  final int index;
  final bool isUser;
  final bool isFavorite;

  bool contains(int? other) => index == other;
}

/// Draws the entire proximity wave in one bounded, independently repainted layer.
class _MessageTickPainter extends CustomPainter {
  /// Connects pointer and animation notifiers directly to painting, not rebuilding.
  _MessageTickPainter({
    required this.ticks,
    required this.activeIndex,
    required this.geometry,
    required this.pointer,
    required this.scroll,
    required this.proximity,
    required this.primary,
    required this.foreground,
    required Listenable repaint,
  }) : super(repaint: repaint);

  final List<_RailTick> ticks;
  final int? activeIndex;
  final ChatScrollRailGeometry geometry;
  final ScrollController scroll;
  final ValueNotifier<Offset> pointer;
  final Animation<double> proximity;
  final Color primary;
  final Color foreground;

  /// Anchors tick ends while a capped bell-shaped wave extends them to the left.
  @override
  void paint(Canvas canvas, Size size) {
    final position = pointer.value;
    final scrollOffset = scroll.hasClients ? scroll.offset : 0.0;
    final strength = proximity.value;
    final hoveredIndex = strength > 0.01
        ? geometry.entryIndexAt(position.dy, scrollOffset: scrollOffset)
        : null;
    final right = size.width - ChatScrollRailGeometry.rightInset;
    final line = Paint();
    final favorite = Paint()..color = Colors.amber;
    canvas.save();
    canvas.clipRect(
      Rect.fromLTWH(0, geometry.top, size.width, geometry.height),
    );
    final first = (scrollOffset / ChatScrollRailGeometry.tickSpacing)
        .floor()
        .clamp(0, ticks.length);
    final end =
        ((scrollOffset + geometry.height) / ChatScrollRailGeometry.tickSpacing)
            .ceil()
            .clamp(0, ticks.length);
    for (var index = first; index < end; index++) {
      final tick = ticks[index];
      final current = tick.contains(activeIndex);
      final hovered = tick.contains(hoveredIndex);
      final y = geometry.entryCenter(index, scrollOffset: scrollOffset);
      final restingWidth = current ? 15.0 : (tick.isUser ? 10.0 : 6.5);
      final width = geometry.tickWidth(
        restingWidth: restingWidth,
        tickY: y,
        pointerY: position.dy,
        proximity: strength,
      );
      line.color = current || hovered
          ? primary
          : foreground.withValues(alpha: tick.isUser ? 0.55 : 0.28);
      final thickness = current || hovered ? 2.8 : 1.8;
      canvas.drawRRect(
        RRect.fromRectAndRadius(
          Rect.fromLTWH(right - width, y - thickness / 2, width, thickness),
          Radius.circular(thickness / 2),
        ),
        line,
      );
      if (tick.isFavorite) {
        canvas.drawCircle(Offset(right + 4, y), 1.2, favorite);
      }
    }
    canvas.restore();
  }

  /// Lets the proximity observation area pass gestures through to the transcript.
  @override
  bool hitTest(Offset position) => false;

  /// Repaints static state only when history, viewport, selection or theme changes.
  @override
  bool shouldRepaint(covariant _MessageTickPainter oldDelegate) =>
      oldDelegate.ticks != ticks ||
      oldDelegate.activeIndex != activeIndex ||
      oldDelegate.geometry.viewportHeight != geometry.viewportHeight ||
      oldDelegate.primary != primary ||
      oldDelegate.foreground != foreground;
}

class _CodexHoverTooltipCard extends StatelessWidget {
  /// Shows the selected message preview immediately on hover or touch.
  const _CodexHoverTooltipCard({required this.entry});

  final ChatMessageLocatorPreview entry;

  /// Renders message identity and content without an extra navigation hint.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final l10n = context.l10n;
    final isUser = entry.sender == 'user';
    final displayName = isUser ? '' : entry.displayName.trim();
    final title = displayName.isNotEmpty
        ? displayName
        : senderLabel(context, entry.sender);
    final previewText = buildMessagePreview(l10n, entry, '');

    return Material(
      color: Colors.transparent,
      child: Container(
        padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
        decoration: BoxDecoration(
          color: theme.colorScheme.surfaceContainerHigh.withValues(alpha: 0.95),
          borderRadius: BorderRadius.circular(10),
          border: Border.all(
            color: theme.colorScheme.outlineVariant.withValues(alpha: 0.25),
          ),
          boxShadow: [
            BoxShadow(
              color: Colors.black.withValues(alpha: 0.16),
              blurRadius: 10,
              offset: const Offset(0, 3),
            ),
          ],
        ),
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            Row(
              children: <Widget>[
                Icon(
                  isUser ? Icons.person_rounded : Icons.auto_awesome_rounded,
                  size: 11,
                  color: isUser
                      ? theme.colorScheme.primary
                      : theme.colorScheme.tertiary,
                ),
                const SizedBox(width: 4),
                Expanded(
                  child: Text(
                    isUser ? '$title #${(entry.messageIndex ?? 0) + 1}' : title,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.labelSmall?.copyWith(
                      fontWeight: OperitFontWeight.bold,
                      fontSize: 10,
                      color: isUser
                          ? theme.colorScheme.primary
                          : theme.colorScheme.onSurfaceVariant,
                    ),
                  ),
                ),
                if (entry.isFavorite) ...[
                  const SizedBox(width: 4),
                  const Icon(Icons.star, size: 11, color: Colors.amber),
                ],
              ],
            ),
            const SizedBox(height: 3),
            Text(
              previewText,
              maxLines: 2,
              overflow: TextOverflow.ellipsis,
              style: theme.textTheme.bodySmall?.copyWith(
                fontSize: 11,
                color: theme.colorScheme.onSurface,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _ScrollToBottomCircleButton extends StatelessWidget {
  const _ScrollToBottomCircleButton({required this.onTap});

  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Material(
      color: Colors.transparent,
      child: Tooltip(
        message: context.l10n.chatScrollToBottom,
        child: InkWell(
          borderRadius: BorderRadius.circular(14),
          onTap: onTap,
          child: Container(
            width: 28,
            height: 28,
            decoration: BoxDecoration(
              color: theme.colorScheme.surfaceContainerHighest.withValues(
                alpha: 0.75,
              ),
              shape: BoxShape.circle,
              border: Border.all(
                color: theme.colorScheme.outlineVariant.withValues(alpha: 0.22),
              ),
              boxShadow: [
                BoxShadow(
                  color: Colors.black.withValues(alpha: 0.12),
                  blurRadius: 6,
                  offset: const Offset(0, 2),
                ),
              ],
            ),
            child: Icon(
              Icons.keyboard_arrow_down_rounded,
              size: 16,
              color: theme.colorScheme.primary,
            ),
          ),
        ),
      ),
    );
  }
}
