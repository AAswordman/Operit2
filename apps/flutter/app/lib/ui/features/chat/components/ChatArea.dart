// ignore_for_file: file_names

import 'package:operit2/l10n/AppLocalization.dart';

import 'dart:async';
import 'dart:convert';
import 'dart:math' as math;

import 'package:collection/collection.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/scheduler.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../common/ApiErrorText.dart';
import '../../../common/markdown/StreamMarkdownRenderer.dart';
import '../../../common/markdown/MarkdownFileScope.dart';
import '../../../common/interactions/ChainedScrollController.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../data/preferences/UserPreferencesManager.dart';
import '../../../theme/OperitTheme.dart';
import '../viewmodel/ChatViewModel.dart';
import '../../moss/MossChrome.dart';
import '../../moss/MossConversation.dart';
import '../../moss/MossReceiptLink.dart';
import '../../moss/MossAskPanel.dart';
import '../../moss/MossReplyActivity.dart';
import '../../moss/MossResultCards.dart';
import '../../moss/MossTaskReceipt.dart';
import 'ChatLayoutMetrics.dart';
import 'ChatMessageExtent.dart';
import 'MessageContextMenu.dart';
import 'MessageCopyPreview.dart';
import 'ChatScrollNavigator.dart';
import 'NewChatIntro.dart';
import 'part/StructuredMessagePartRenderer.dart' show ChatReplyStreamScope;
import 'SwitchMessageDetails.dart';
import 'style/ThemedChatMessage.dart';
import '../../../common/contributions/EmbeddedPluginSurfaceCatalog.dart';
import 'ChatMessageSlotHost.dart';
import 'TransformedChatMessage.dart';

const Duration _navigatorHideDelay = Duration(milliseconds: 1200);
const Duration _viewportResizeSettleDelay = Duration(milliseconds: 120);
const Duration _bottomFollowDuration = Duration(milliseconds: 240);
const double _bottomFollowPositionTolerance = 1;

class ChatArea extends StatefulWidget {
  const ChatArea({
    super.key,
    required this.messages,
    required this.isLoading,
    required this.errorMessage,
    this.replyStatus,
    required this.scrollController,
    required this.currentChatId,
    this.fileDirectory,
    required this.identityAvatarUri,
    this.onIdentityTap,
    required this.clients,
    required this.packageManager,
    required this.autoScrollToBottomListenable,
    required this.hasOlderDisplayHistory,
    required this.hasNewerDisplayHistory,
    required this.isLoadingDisplayWindow,
    this.messageNavigation,
    required this.loadLocatorEntries,
    required this.onRevealMessageForLocator,
    required this.onAutoScrollToBottomChanged,
    required this.onLoadOlderDisplayWindow,
    required this.onLoadNewerDisplayWindow,
    required this.onShowLatestDisplayWindow,
    required this.onToggleFavoriteMessage,
    required this.onDeleteMessage,
    required this.onDeleteMessagesFrom,
    required this.onDeleteMessageVariant,
    required this.onSelectMessageVariant,
    required this.onRollbackToMessage,
    required this.onSelectMessageToEdit,
    required this.onRegenerateMessage,
    required this.onInsertSummary,
    required this.onCreateBranch,
    required this.onReplyToMessage,
    required this.onPlayVoice,
    required this.onToggleMultiSelectMode,
    required this.onToggleMessageSelection,
    required this.onRefreshRequested,
    required this.bottomContentInset,
    this.splitMarkdownContent,
    this.isMultiSelectMode = false,
    this.selectedMessageTimestamps = const <int>{},
    this.hasCustomBackground = false,
  });

  final List<ChatUiMessage> messages;
  final bool isLoading;
  final String? errorMessage;
  final Widget? replyStatus;
  final ScrollController scrollController;
  final String? currentChatId;
  final String? fileDirectory;
  final String? identityAvatarUri;
  final VoidCallback? onIdentityTap;
  final GeneratedCoreProxyClients clients;
  final GeneratedApplicationPackageManagerCoreProxy packageManager;
  final ValueListenable<bool> autoScrollToBottomListenable;
  final bool hasOlderDisplayHistory;
  final bool hasNewerDisplayHistory;
  final bool isLoadingDisplayWindow;
  final ChatMessageNavigationController? messageNavigation;
  final LoadMessageLocatorEntries loadLocatorEntries;
  final RevealMessageForLocator onRevealMessageForLocator;
  final ValueChanged<bool> onAutoScrollToBottomChanged;
  final Future<void> Function() onLoadOlderDisplayWindow;
  final Future<void> Function() onLoadNewerDisplayWindow;
  final Future<void> Function() onShowLatestDisplayWindow;
  final ToggleFavoriteMessage onToggleFavoriteMessage;
  final MessageTimestampAction onDeleteMessage;
  final MessageTimestampBoolAction onDeleteMessagesFrom;
  final MessageVariantAction onDeleteMessageVariant;
  final MessageVariantAction onSelectMessageVariant;
  final MessageTimestampSelectionAction onRollbackToMessage;
  final MessageSelectionAction onSelectMessageToEdit;
  final MessageTimestampAction onRegenerateMessage;
  final ValueChanged<ChatUiMessage> onInsertSummary;
  final MessageTimestampAction? onCreateBranch;
  final ValueChanged<ChatUiMessage> onReplyToMessage;
  final MessageVoiceAction onPlayVoice;
  final MessageTimestampSelectionAction onToggleMultiSelectMode;
  final MessageTimestampSelectionAction onToggleMessageSelection;
  final Future<void> Function() onRefreshRequested;
  final double bottomContentInset;
  final MarkdownCopySplitter? splitMarkdownContent;
  final bool isMultiSelectMode;
  final Set<int> selectedMessageTimestamps;
  final bool hasCustomBackground;

  @override
  State<ChatArea> createState() => _ChatAreaState();
}

class _ChatAreaState extends State<ChatArea>
    with SingleTickerProviderStateMixin {
  final GlobalKey _viewportKey = GlobalKey();
  final Map<int, GlobalKey> _messageKeys = <int, GlobalKey>{};
  final Map<Key, ChatMessageExtent> _rowExtents = <Key, ChatMessageExtent>{};
  final ValueNotifier<Map<int, ChatScrollMessageAnchor>>
  _messageAnchorsNotifier = ValueNotifier<Map<int, ChatScrollMessageAnchor>>(
    const <int, ChatScrollMessageAnchor>{},
  );
  final ValueNotifier<bool> _showNavigatorChipNotifier = ValueNotifier<bool>(
    false,
  );
  final Map<int, _CachedMessageRow> _messageRowCache =
      <int, _CachedMessageRow>{};
  late final ValueNotifier<bool> _chatBusyNotifier;
  late EmbeddedPluginSurfaceCatalog _messageContributions;
  late MessageTransformCache _messageTransforms;
  Timer? _navigatorHideTimer;
  Timer? _viewportResizeTimer;
  bool _userScrollSessionActive = false;
  ScrollDirection _userScrollDirection = ScrollDirection.idle;
  final Set<int> _activeUserScrollPointers = <int>{};
  bool _messageAnchorCollectionScheduled = false;
  double _viewportHeight = 0;
  final ValueNotifier<double> _viewportHeightNotifier = ValueNotifier<double>(
    0,
  );
  double _scrollViewportDimension = 0;

  /// Uses the scheduler timeline shared by layout, animation and test frames.
  int get _bottomFollowNowMicroseconds =>
      SchedulerBinding.instance.currentSystemFrameTimeStamp.inMicroseconds;
  int? _bottomFollowDeadlineMicroseconds;
  late final Ticker _bottomFollowTicker;
  int? _bottomFollowLastFrameMicroseconds;
  bool _bottomFollowCompleting = false;
  bool _awaitingTailDescriptor = false;
  bool _restoringBottomSnapshot = false;
  double? _lastScrollMaxExtent;
  int? _pendingJumpToMessageTimestamp;
  bool _pendingScrollToBottom = false;
  int _messageNavigationGeneration = 0;
  int? _layoutAnchorTimestamp;
  bool _layoutAnchorAtBottom = false;
  double _leadingScrollExtent = 0;
  double _layoutOriginTopPadding = 16;
  double _headerInset = 0;
  bool _initialLayoutOriginChosen = false;
  ScrollDirection _historyLoadDirection = ScrollDirection.idle;
  bool _historyLoadScheduled = false;
  Object? _historyLoadRequest;
  int? _requestedOlderBoundary;
  int? _requestedNewerBoundary;
  Key _scrollLayoutKey = UniqueKey();
  Key? _rowLayoutKey;
  static const _centerSliverKey = ValueKey<String>('chat-message-center');
  late final _ChatLayoutScrollController _layoutScrollController;

  /// Initializes the frame-driven live-output follower.
  @override
  void initState() {
    super.initState();
    _messageTransforms = MessageTransformCache(widget.clients);
    _messageTransforms.bindChat(widget.currentChatId);
    _messageContributions = EmbeddedPluginSurfaceCatalog(
      clients: widget.clients,
      surfaces: const {'chat_message_after'},
    );
    _chatBusyNotifier = ValueNotifier<bool>(widget.isLoading);
    _layoutScrollController = _ChatLayoutScrollController(
      delegate: widget.scrollController,
      shouldAlignBottom: _shouldAlignBottomDuringLayout,
      shouldInitiallyAlignBottom: _ownsBottomScroll,
      hasBottomLayoutOrigin: () => _layoutAnchorAtBottom,
      leadingScrollExtent: () => _leadingScrollExtent +
          (_layoutOriginTopPadding == 0 ? _headerInset : 0),
      revealInset: () => !_layoutAnchorAtBottom && _layoutOriginTopPadding == 0
          ? _headerInset
          : 0,
      layoutOriginTopPadding: () => _layoutOriginTopPadding,
    );
    _bottomFollowTicker = createTicker(_tickBottomFollow);
  }

  /// Updates localized declarations without opening a catalog per transcript row.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _messageContributions.setLanguage(
      Localizations.localeOf(context).languageCode,
    );
  }

  /// Binds message actions to the mounted chat and exact answer revision, not plugin-supplied ids.
  Future<void> _handleMessageContribution(
    String chatId,
    ChatUiMessage message,
    EmbeddedPluginSurfaceEntry entry,
    Object? value,
  ) async {
    if (!mounted || widget.currentChatId != chatId) return;
    final current = widget.messages.firstWhereOrNull(
      (item) => item.timestamp == message.timestamp,
    );
    if (current == null ||
        current.selectedVariantIndex != message.selectedVariantIndex) {
      return;
    }
    if (!_messageContributions.entries.any(
      (item) => item.mountIdentity == entry.mountIdentity,
    )) {
      return;
    }
    if (value is Map && value['type'] == 'toolpkg.message.rollback') {
      widget.onRollbackToMessage(message.timestamp);
    }
  }

  /// Builds the scrollable message area and its navigation overlay.
  @override
  Widget build(BuildContext context) {
    return _buildTranscript(context);
  }

  /// Prepares nearby rows while keeping distant history unmounted.
  Widget _buildTranscript(BuildContext context) {
    // 消息列表两侧留白来自主题设置（默认 16dp），两段 sliver 用同一个值，
    // 保证向上滚动时左右边界不跳变。
    final themeSnapshot = OperitTheme.of(context).themePreferenceSnapshot;
    final moss = widget.currentChatId == mossConversationId;
    _headerInset = moss ? MossReplica.headerHeightOf(context) : 0;
    final horizontalInset = moss
        ? 0.0
        : themeSnapshot.chatContentHorizontalPadding;
    final hasThemeBackground =
        themeSnapshot.useBackgroundImage &&
        (themeSnapshot.backgroundImageUri?.trim().isNotEmpty ?? false);
    final showEmptyWordmark =
        !widget.hasCustomBackground && !hasThemeBackground;
    final showTail = widget.errorMessage != null ||
        widget.replyStatus != null ||
        _shouldShowLoadingIndicator();
    final itemCount = widget.messages.length + (showTail ? 1 : 0);

    if (itemCount == 0) {
      _disposeRowExtents();
      if (widget.currentChatId == mossConversationId) {
        final greeting = MossReplica.greetingOf(context);
        if (greeting == null || widget.isLoading || widget.isLoadingDisplayWindow ||
            widget.hasOlderDisplayHistory || widget.hasNewerDisplayHistory) {
          return const SizedBox.shrink();
        }
        return Center(
          child: SingleChildScrollView(
            primary: false,
            padding: EdgeInsets.fromLTRB(28, 32 + _headerInset, 28, 32),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 410),
              child: Text(
                greeting,
                key: const ValueKey('moss-empty-greeting'),
                textAlign: TextAlign.center,
                style: Theme.of(context).textTheme.titleLarge?.copyWith(height: 1.55),
              ),
            ),
          ),
        );
      }
      return ValueListenableBuilder<bool>(
        valueListenable: newChatIntroActive,
        builder: (context, introActive, _) =>
            _EmptyChatArea(showMark: showEmptyWordmark && !introActive),
      );
    }

    final rowExtents = List<ChatMessageExtent>.generate(itemCount, (index) {
      final key = _extentKeyForIndex(index);
      final extent = _rowExtents.putIfAbsent(key, ChatMessageExtent.new);
      extent.updateTrailingSpacing(index == itemCount - 1 ? 0 : _rowGap);
      return extent;
    }, growable: false);
    // Start at the tail instead of laying out from the oldest row and then
    // chasing an estimated maxScrollExtent. Those intermediate layouts mount
    // offscreen rows and start their Markdown requests before discarding them.
    // Initial origin also applies to live conversations: the follower owns
    // subsequent growth, but opening a stream must not walk older rows first.
    // Keep this origin stable as messages arrive or older history is loaded.
    if (!_initialLayoutOriginChosen && widget.messages.isNotEmpty) {
      _initialLayoutOriginChosen = true;
      if (_layoutAnchorTimestamp == null &&
          _ownsBottomScroll() &&
          widget.messages.length > 1) {
        _layoutAnchorTimestamp = widget.messages.last.timestamp;
        _layoutAnchorAtBottom = true;
      }
      _layoutAnchorTimestamp ??= widget.messages.first.timestamp;
    }
    final anchorIndex = widget.messages.indexWhere(
      (message) => message.timestamp == _layoutAnchorTimestamp,
    );
    final centerIndex = anchorIndex < 0 ? 0 : anchorIndex;
    _layoutOriginTopPadding = centerIndex == 0 ? 16 + _headerInset : 0;
    if (centerIndex == 0) _leadingScrollExtent = 0;
    // Reset sliver indices when the origin moves, keeping the active drag and fling.
    final listKey = ValueKey((_layoutAnchorTimestamp, _rowLayoutKey));
    // A sidebar width animation changes constraints, not message data. Reuse
    // this viewport so LayoutBuilder does not recreate the scroll view's delegate and
    // rebuild all visible rows on every animation frame.
    final viewport = Stack(
      key: _viewportKey,
      children: <Widget>[
        NotificationListener<SizeChangedLayoutNotification>(
          onNotification: _handleSizeChangedLayoutNotification,
          child: NotificationListener<ScrollMetricsNotification>(
            onNotification: _handleScrollMetricsNotification,
            child: NotificationListener<ScrollNotification>(
              onNotification: _handleScrollNotification,
              child: Listener(
                onPointerDown: _handleUserPointerStart,
                onPointerUp: _handleUserPointerEnd,
                onPointerCancel: _handleUserPointerEnd,
                onPointerSignal: _handleHistoryPointerSignal,
                onPointerPanZoomStart: _handleUserPointerStart,
                onPointerPanZoomEnd: _handleUserPointerEnd,
                child: CustomScrollView(
                  key: _scrollLayoutKey,
                  controller: _layoutScrollController,
                  // Projection and Markdown parsing both cross the async bridge.
                  // Prepare one screen on either side before bubbles become visible,
                  // with a cap so tall desktop windows do not mount whole histories.
                  cacheExtent: math.min(
                    MediaQuery.sizeOf(context).height,
                    1200,
                  ),
                  // Chat history should stop hard at its boundaries. The
                  // platform default can use bouncing physics, which lets the
                  // transcript move past the bottom and snap back on release.
                  physics: const ClampingScrollPhysics(
                    parent: AlwaysScrollableScrollPhysics(),
                  ),
                  center: _centerSliverKey,
                  // A tail origin must allow the preceding history to fill the
                  // viewport even when the final message is shorter than it.
                  anchor: _layoutAnchorAtBottom ? 1 : 0,
                  slivers: [
                    if (centerIndex > 0)
                      SliverPadding(
                        padding: EdgeInsets.fromLTRB(
                          horizontalInset,
                          16 + _headerInset,
                          horizontalInset,
                          0,
                        ),
                        sliver: ChatMessageSliverList(
                          key: listKey,
                          extents: rowExtents
                              .take(centerIndex)
                              .toList()
                              .reversed
                              .toList(),
                          preserveViewport: _shouldPreserveManualViewport,
                          onScrollExtentChanged: _recordLeadingScrollExtent,
                          itemBuilder: (context, index) =>
                              _buildListRow(centerIndex - index - 1, itemCount),
                        ),
                      ),
                    SliverPadding(
                      key: _centerSliverKey,
                      padding: EdgeInsets.fromLTRB(
                        horizontalInset,
                        _layoutOriginTopPadding,
                        horizontalInset,
                        16 + widget.bottomContentInset,
                      ),
                      sliver: ChatMessageSliverList(
                        key: listKey,
                        extents: rowExtents.skip(centerIndex).toList(),
                        preserveViewport: _shouldPreserveManualViewport,
                        itemBuilder: (context, index) =>
                            _buildListRow(centerIndex + index, itemCount),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        ),
        ValueListenableBuilder<double>(
          valueListenable: _viewportHeightNotifier,
          builder: (context, viewportHeight, _) {
            return ValueListenableBuilder<bool>(
              valueListenable: widget.autoScrollToBottomListenable,
              builder: (context, autoScrollToBottom, _) {
                return ValueListenableBuilder<bool>(
                  valueListenable: _showNavigatorChipNotifier,
                  builder: (context, showNavigatorChip, _) {
                    return ValueListenableBuilder<bool>(
                      valueListenable:
                          UserPreferencesManager.chatScrollNavigatorOnLeft,
                      builder: (context, onLeft, _) => ChatScrollNavigator(
                        onLeft: onLeft,
                        showRail: !moss,
                        messages: widget.messages,
                        currentChatId: widget.currentChatId,
                        scrollController: widget.scrollController,
                        messageAnchors: _messageAnchorsNotifier,
                        viewportHeight: viewportHeight,
                        autoScrollToBottom: autoScrollToBottom,
                        hasNewerDisplayHistory: widget.hasNewerDisplayHistory,
                        messageNavigation: widget.messageNavigation,
                        loadLocatorEntries: widget.loadLocatorEntries,
                        onRequestLatestMessages:
                            widget.onShowLatestDisplayWindow,
                        onAutoScrollToBottomChanged:
                            widget.onAutoScrollToBottomChanged,
                        onJumpToMessageTimestamp: _jumpToMessageTimestamp,
                        onJumpToMessage: _jumpToMessageIndex,
                        onToggleFavoriteMessage: widget.onToggleFavoriteMessage,
                        onRequestScrollToBottom: _scrollToBottomFromNavigator,
                        showNavigatorChip: showNavigatorChip,
                        onNavigatorChipHidden: () {
                          _showNavigatorChipNotifier.value = false;
                          _userScrollSessionActive = false;
                        },
                      ),
                    );
                  },
                );
              },
            );
          },
        ),
      ],
    );

    return ChainedScrollScope(
      child: LayoutBuilder(
        builder: (context, constraints) {
          final viewportHeight = constraints.maxHeight;
          if (_viewportHeight != viewportHeight) {
            _viewportHeight = viewportHeight;
            _scheduleViewportResizeUpdate();
          }
          return viewport;
        },
      ),
    );
  }

  /// Floating chrome is counted by the controller, even if only its height changes.
  void _recordLeadingScrollExtent(double extent) {
    _leadingScrollExtent = extent + 16;
  }

  double get _rowGap => widget.currentChatId == mossConversationId ? 18 : 8;

  /// Builds one chronological row shared by both growth directions.
  Widget _buildListRow(int index, int itemCount) {
    late final Widget child;
    var observesLiveBottomGrowth = false;
    if (index < widget.messages.length) {
      final message = widget.messages[index];
      child = _messageRowFor(index, message);
      if (index == widget.messages.length - 1 && _isStreamingMessage(index)) {
        observesLiveBottomGrowth = true;
      }
    } else if (widget.errorMessage != null) {
      child = _StatusMessage(text: widget.errorMessage!, isError: true);
    } else if (widget.replyStatus case final status?) {
      child = status;
    } else {
      child = const Padding(
        padding: EdgeInsets.only(left: 16, top: 2, bottom: 2),
        child: StreamingCursor(),
      );
    }
    final rowKey = _rowKeyForIndex(index);
    final moss = widget.currentChatId == mossConversationId;
    return observeChatMessageExtent(
      key: ValueKey<Key>(rowKey),
      extent: _rowExtents[_extentKeyForIndex(index)]!,
      child: Padding(
        padding: EdgeInsets.only(bottom: index == itemCount - 1 ? 0 : _rowGap),
        child: SizeChangedLayoutNotifier(
          key: rowKey,
          child: NotificationListener<MarkdownSnapshotLayoutNotification>(
            onNotification: observesLiveBottomGrowth
                ? _handleBottomSnapshot
                : null,
            child: _LiveBottomStreamSizeObserver(
              observesGrowth: observesLiveBottomGrowth,
              onSizeGrown: _scheduleBottomFollow,
              child: _ChatAreaContentColumn(
                moss: moss,
                child: moss && index < widget.messages.length
                    ? _mossTimedRow(index, child)
                    : child,
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _mossTimedRow(int index, Widget child) {
    final at = widget.messages[index].timestamp;
    if (at <= 0 || at > 8640000000000000) return child;
    final previous = index == 0 ? null : widget.messages[index - 1].timestamp;
    final show =
        previous == null ||
        previous <= 0 ||
        previous > 8640000000000000 ||
        at - previous >= const Duration(minutes: 30).inMilliseconds ||
        !DateUtils.isSameDay(
          DateTime.fromMillisecondsSinceEpoch(at),
          DateTime.fromMillisecondsSinceEpoch(previous),
        );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (show) MossTimeMarker(timestamp: at),
        KeyedSubtree(key: ValueKey(at), child: child),
      ],
    );
  }

  /// Keeps the chat bottom aligned while the viewport changes size.
  bool _handleScrollMetricsNotification(
    ScrollMetricsNotification notification,
  ) {
    if (notification.depth != 0) {
      return false;
    }
    final maxScrollExtentDelta = _updateLastScrollMaxExtent(
      notification.metrics.maxScrollExtent,
    );
    final viewportDimension = notification.metrics.viewportDimension;
    _handleBottomStreamExtentChange(maxScrollExtentDelta);
    _scheduleHistoryLoad(_historyLoadDirection);
    if (_scrollViewportDimension != viewportDimension) {
      _scrollViewportDimension = viewportDimension;
      _scheduleViewportResizeUpdate();
      return false;
    }
    _scheduleMessageAnchorCollection();
    return false;
  }

  /// Updates the remembered bottom extent and returns the measured delta.
  double _updateLastScrollMaxExtent(double maxScrollExtent) {
    final previousMaxScrollExtent = _lastScrollMaxExtent;
    _lastScrollMaxExtent = maxScrollExtent;
    return previousMaxScrollExtent == null
        ? 0
        : maxScrollExtent - previousMaxScrollExtent;
  }

  /// Follows async transcript growth even before the live tail emits any text.
  void _handleBottomStreamExtentChange(double maxScrollExtentDelta) {
    if (_isCompletingBottomFollow() ||
        (_hasLiveBottomStream() &&
            maxScrollExtentDelta > _bottomFollowPositionTolerance)) {
      _scheduleBottomFollow(maxScrollExtentDelta);
    }
  }

  /// Refreshes navigation geometry after asynchronously rendered content changes.
  bool _handleSizeChangedLayoutNotification(
    SizeChangedLayoutNotification notification,
  ) {
    _scheduleMessageAnchorCollection();
    return false;
  }

  /// Updates navigator anchors for active user scroll sessions only.
  bool _handleScrollNotification(ScrollNotification notification) {
    if (notification.depth != 0) {
      return false;
    }
    if (notification is UserScrollNotification) {
      if (notification.direction != ScrollDirection.idle) {
        _scheduleHistoryLoad(notification.direction);
        _clearPendingMessageJump();
        _userScrollSessionActive = true;
        _userScrollDirection = notification.direction;
        if (!_showNavigatorChipNotifier.value) {
          _showNavigatorChipNotifier.value = true;
        }
        if (widget.autoScrollToBottomListenable.value) {
          _stopBottomFollow();
          widget.onAutoScrollToBottomChanged(false);
        }
      } else {
        if (_userScrollSessionActive &&
            _userScrollDirection == ScrollDirection.reverse &&
            _isAtBottom(notification.metrics) &&
            !widget.autoScrollToBottomListenable.value) {
          widget.onAutoScrollToBottomChanged(true);
        }
        _userScrollDirection = ScrollDirection.idle;
        if (_userScrollSessionActive) {
          _scheduleNavigatorHide();
        }
      }
    }

    if (notification is ScrollUpdateNotification) {
      final delta = notification.scrollDelta;
      if (_userScrollSessionActive && delta != null && delta != 0) {
        _scheduleHistoryLoad(
          delta < 0 ? ScrollDirection.forward : ScrollDirection.reverse,
        );
      }
      if (notification.dragDetails != null) {
        if (!_showNavigatorChipNotifier.value) {
          _userScrollSessionActive = true;
          _showNavigatorChipNotifier.value = true;
        }
        _scheduleNavigatorHide();
      }
      if (_userScrollSessionActive) {
        _scheduleMessageAnchorCollection();
      }
      if (_userScrollDirection == ScrollDirection.reverse &&
          _isAtBottom(notification.metrics) &&
          !widget.autoScrollToBottomListenable.value) {
        widget.onAutoScrollToBottomChanged(true);
      }
    }
    if (notification is OverscrollNotification &&
        _userScrollSessionActive &&
        notification.overscroll != 0) {
      _scheduleHistoryLoad(
        notification.overscroll < 0
            ? ScrollDirection.forward
            : ScrollDirection.reverse,
      );
    }
    return false;
  }

  /// Lets mouse-wheel input request history even when the current window fits the viewport.
  void _handleHistoryPointerSignal(PointerSignalEvent event) {
    if (event is PointerScrollEvent && event.scrollDelta.dy != 0) {
      _scheduleHistoryLoad(
        event.scrollDelta.dy < 0
            ? ScrollDirection.forward
            : ScrollDirection.reverse,
      );
    }
  }

  /// Coalesces user-directed boundary checks after the current layout finishes.
  void _scheduleHistoryLoad(ScrollDirection direction) {
    _historyLoadDirection = direction;
    if (direction == ScrollDirection.idle || _historyLoadScheduled) return;
    _historyLoadScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _historyLoadScheduled = false;
      if (mounted) unawaited(_loadHistoryNearEdge());
    });
    WidgetsBinding.instance.ensureVisualUpdate();
  }

  /// Prefetches one small body batch in the user's scroll direction without adding transcript UI.
  Future<void> _loadHistoryNearEdge() async {
    final scroll = widget.scrollController;
    if (_historyLoadDirection == ScrollDirection.idle ||
        _historyLoadRequest != null ||
        widget.isLoadingDisplayWindow ||
        _pendingJumpToMessageTimestamp != null ||
        _pendingScrollToBottom ||
        widget.messages.isEmpty ||
        !scroll.hasClients ||
        scroll.positions.length != 1) {
      return;
    }
    final older = _historyLoadDirection == ScrollDirection.forward;
    if (older
        ? !widget.hasOlderDisplayHistory
        : !widget.hasNewerDisplayHistory) {
      return;
    }
    final position = scroll.position;
    final distance = older ? position.extentBefore : position.extentAfter;
    final prefetchDistance = math.min(position.viewportDimension * 0.75, 400.0);
    if (distance > prefetchDistance) return;
    final boundary = older
        ? widget.messages.first.timestamp
        : widget.messages.last.timestamp;
    if (boundary ==
        (older ? _requestedOlderBoundary : _requestedNewerBoundary)) {
      return;
    }
    if (older) {
      _requestedOlderBoundary = boundary;
    } else {
      _requestedNewerBoundary = boundary;
    }
    final request = Object();
    _historyLoadRequest = request;
    _stopBottomFollow();
    widget.onAutoScrollToBottomChanged(false);
    try {
      await (older
          ? widget.onLoadOlderDisplayWindow()
          : widget.onLoadNewerDisplayWindow());
    } catch (error, stack) {
      if (mounted && identical(_historyLoadRequest, request)) {
        _historyLoadDirection = ScrollDirection.idle;
        if (older) {
          _requestedOlderBoundary = null;
        } else {
          _requestedNewerBoundary = null;
        }
      }
      FlutterError.reportError(
        FlutterErrorDetails(
          exception: error,
          stack: stack,
          library: 'chat history',
          context: ErrorDescription('while loading history during scrolling'),
        ),
      );
    } finally {
      if (mounted && identical(_historyLoadRequest, request)) {
        _historyLoadRequest = null;
        _scheduleHistoryLoad(_historyLoadDirection);
      }
    }
  }

  /// Coalesces a burst of viewport-size changes into one anchor refresh.
  void _scheduleViewportResizeUpdate() {
    _viewportResizeTimer?.cancel();
    _viewportResizeTimer = Timer(_viewportResizeSettleDelay, () {
      _viewportResizeTimer = null;
      if (!mounted) {
        return;
      }
      _viewportHeightNotifier.value = _viewportHeight;
      _scheduleMessageAnchorCollection();
    });
  }

  /// Pauses automatic jumps before a touch or trackpad drag takes ownership.
  /// Trackpads send pan/zoom events rather than pointer-down/up events; a
  /// follower jumpTo between pan start and drag acceptance cancels their hold.
  void _handleUserPointerStart(PointerEvent event) {
    _clearPendingMessageJump();
    _activeUserScrollPointers.add(event.pointer);
    if (_bottomFollowTicker.isActive) {
      _bottomFollowLastFrameMicroseconds = _bottomFollowNowMicroseconds;
    }
  }

  /// Resumes follow scheduling only after all touch/trackpad gestures end.
  void _handleUserPointerEnd(PointerEvent event) {
    _activeUserScrollPointers.remove(event.pointer);
    if (_activeUserScrollPointers.isNotEmpty) {
      if (_bottomFollowTicker.isActive) {
        _bottomFollowLastFrameMicroseconds = _bottomFollowNowMicroseconds;
      }
      return;
    }
    if (_bottomFollowTicker.isActive) {
      _bottomFollowLastFrameMicroseconds = _bottomFollowNowMicroseconds;
      return;
    }
    if (!widget.autoScrollToBottomListenable.value) {
      return;
    }
    _scheduleBottomFollow(0);
  }

  /// Schedules one post-layout collection of message navigation anchors.
  void _scheduleMessageAnchorCollection() {
    if (_messageAnchorCollectionScheduled) {
      return;
    }
    _messageAnchorCollectionScheduled = true;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _messageAnchorCollectionScheduled = false;
      if (mounted) {
        _collectMessageAnchors();
      }
    });
  }

  /// Hides the scroll navigator after the active user scroll session settles.
  void _scheduleNavigatorHide() {
    _navigatorHideTimer?.cancel();
    _navigatorHideTimer = Timer(_navigatorHideDelay, () {
      _navigatorHideTimer = null;
      if (!mounted) {
        return;
      }
      final scrollController = widget.scrollController;
      if (scrollController.hasClients &&
          scrollController.positions.length == 1 &&
          scrollController.position.isScrollingNotifier.value) {
        _scheduleNavigatorHide();
        return;
      }
      _showNavigatorChipNotifier.value = false;
      _userScrollSessionActive = false;
    });
  }

  /// Reports whether the settled display window has reached the latest bottom.
  bool _isAtBottom(ScrollMetrics metrics) {
    return !widget.hasNewerDisplayHistory &&
        !widget.isLoadingDisplayWindow &&
        metrics.pixels >= metrics.maxScrollExtent - 2;
  }

  /// Reports whether the viewport currently belongs to automatic bottom following.
  bool _ownsBottomScroll() {
    return mounted &&
        _activeUserScrollPointers.isEmpty &&
        widget.autoScrollToBottomListenable.value &&
        !widget.hasNewerDisplayHistory &&
        !widget.isLoadingDisplayWindow;
  }

  /// Preserves visible message geometry while the user owns transcript scrolling.
  bool _shouldPreserveManualViewport() {
    return !widget.autoScrollToBottomListenable.value ||
        _activeUserScrollPointers.isNotEmpty;
  }

  /// The restored parts and their buffered Markdown can lay out in separate frames.
  bool _handleBottomSnapshot(MarkdownSnapshotLayoutNotification notification) {
    if (!_restoringBottomSnapshot) {
      _restoringBottomSnapshot = true;
      WidgetsBinding.instance.addPostFrameCallback((_) {
        _restoringBottomSnapshot = false;
      });
    }
    return true;
  }

  /// Aligns restored content before paint and animates only subsequent output.
  bool _shouldAlignBottomDuringLayout() {
    return _ownsBottomScroll() &&
        (!_hasLiveBottomStream() || _restoringBottomSnapshot) &&
        !_isCompletingBottomFollow();
  }

  /// Records measured live growth and starts the frame-driven bottom follower.
  void _scheduleBottomFollow(double heightDelta) {
    final nowMicroseconds = _bottomFollowNowMicroseconds;
    if (!mounted ||
        !_shouldRunBottomFollow() ||
        !widget.autoScrollToBottomListenable.value ||
        widget.hasNewerDisplayHistory ||
        widget.isLoadingDisplayWindow ||
        !widget.scrollController.hasClients) {
      return;
    }
    if (heightDelta > _bottomFollowPositionTolerance ||
        !_bottomFollowTicker.isActive) {
      _bottomFollowDeadlineMicroseconds =
          nowMicroseconds + _bottomFollowDuration.inMicroseconds;
    }
    if (!_bottomFollowTicker.isActive) {
      _bottomFollowLastFrameMicroseconds = nowMicroseconds;
      _bottomFollowTicker.start();
    }
  }

  /// Follows measured growth and settles within a bounded animation window.
  void _tickBottomFollow(Duration elapsed) {
    final nowMicroseconds = _bottomFollowNowMicroseconds;
    if (!mounted ||
        !_shouldRunBottomFollow() ||
        !widget.autoScrollToBottomListenable.value ||
        widget.hasNewerDisplayHistory ||
        widget.isLoadingDisplayWindow ||
        !widget.scrollController.hasClients ||
        widget.scrollController.positions.length != 1 ||
        !widget.scrollController.position.hasPixels) {
      _stopBottomFollow();
      return;
    }
    if (_activeUserScrollPointers.isNotEmpty) {
      _stopBottomFollow();
      return;
    }
    final previousMicroseconds = _bottomFollowLastFrameMicroseconds!;
    _bottomFollowLastFrameMicroseconds = nowMicroseconds;

    final position = widget.scrollController.position;
    final gap = position.maxScrollExtent - position.pixels;
    if (gap <= _bottomFollowPositionTolerance) {
      _stopBottomFollow();
      return;
    }
    final deadline = _bottomFollowDeadlineMicroseconds ?? nowMicroseconds;
    final remaining = deadline - previousMicroseconds;
    final elapsed = nowMicroseconds - previousMicroseconds;
    final fraction = remaining <= 0
        ? 1.0
        : (elapsed / remaining).clamp(0.0, 1.0);
    final target = (position.pixels + gap * fraction).clamp(
      position.pixels,
      position.maxScrollExtent,
    );
    if (target != position.pixels) widget.scrollController.jumpTo(target);
    if (nowMicroseconds >= deadline) _stopBottomFollow();
  }

  /// Stops live following and releases its frame callback.
  void _stopBottomFollow() {
    _bottomFollowTicker.stop();
    _bottomFollowLastFrameMicroseconds = null;
    _bottomFollowCompleting = false;
    _bottomFollowDeadlineMicroseconds = null;
  }

  /// Reports whether bottom following should continue for live or completing rows.
  bool _shouldRunBottomFollow() {
    return _hasLiveBottomStream() || _isCompletingBottomFollow();
  }

  /// Reports whether a finished bottom stream is still settling its final layout.
  bool _isCompletingBottomFollow() {
    return _bottomFollowCompleting;
  }

  /// Starts the final smooth-follow window for a completed bottom stream.
  void _beginBottomFollowCompletion() {
    if (!mounted ||
        !widget.autoScrollToBottomListenable.value ||
        widget.hasNewerDisplayHistory ||
        widget.isLoadingDisplayWindow ||
        !widget.scrollController.hasClients) {
      return;
    }
    final nowMicroseconds = _bottomFollowNowMicroseconds;
    _bottomFollowCompleting = true;
    _bottomFollowDeadlineMicroseconds =
        nowMicroseconds + _bottomFollowDuration.inMicroseconds;
    if (!_bottomFollowTicker.isActive) {
      _bottomFollowLastFrameMicroseconds = nowMicroseconds;
      _bottomFollowTicker.start();
    }
  }

  /// Reports whether the visible bottom message is receiving live AI output.
  bool _hasLiveBottomStream() {
    return _isStreamingMessage(widget.messages.length - 1);
  }

  /// Requests the latest window before resolving its bottom.
  Future<void> _scrollToBottomFromNavigator() async {
    _historyLoadDirection = ScrollDirection.idle;
    _clearPendingMessageJump();
    _stopBottomFollow();
    final generation = _messageNavigationGeneration;
    _pendingScrollToBottom = true;
    widget.onAutoScrollToBottomChanged(true);
    if (widget.hasNewerDisplayHistory) {
      await widget.onShowLatestDisplayWindow();
    }
    if (!mounted || generation != _messageNavigationGeneration) return;
    if (_pendingScrollToBottom) setState(_applyPendingNavigation);
  }

  /// Reveals a timestamp and ignores completions superseded by user navigation.
  Future<void> _jumpToMessageTimestamp(int timestamp) async {
    if (!widget.hasNewerDisplayHistory &&
        widget.messages.lastOrNull?.timestamp == timestamp) {
      await _scrollToBottomFromNavigator();
      return;
    }
    _historyLoadDirection = ScrollDirection.idle;
    _clearPendingMessageJump();
    final generation = _messageNavigationGeneration;
    _pendingJumpToMessageTimestamp = timestamp;
    _stopBottomFollow();
    widget.onAutoScrollToBottomChanged(false);
    if (widget.messages.any((message) => message.timestamp == timestamp)) {
      setState(_applyPendingNavigation);
      return;
    }

    final didReveal = await widget.onRevealMessageForLocator(timestamp);
    if (!mounted || generation != _messageNavigationGeneration) {
      return;
    }
    if (!didReveal) {
      _clearPendingMessageJump();
      return;
    }
    setState(_applyPendingNavigation);
  }

  /// Resolves navigator indices to stable message identities.
  void _jumpToMessageIndex(int targetIndex) {
    if (targetIndex < 0 || targetIndex >= widget.messages.length) {
      return;
    }
    unawaited(_jumpToMessageTimestamp(widget.messages[targetIndex].timestamp));
  }

  /// Aligns the current bottom or establishes an origin for a history target.
  void _applyPendingNavigation() {
    final timestamp = _pendingJumpToMessageTimestamp;
    final targetsLatest =
        timestamp != null &&
        timestamp == widget.messages.lastOrNull?.timestamp &&
        !widget.hasNewerDisplayHistory;
    if (_pendingScrollToBottom || targetsLatest) {
      if (widget.hasNewerDisplayHistory ||
          widget.isLoadingDisplayWindow ||
          widget.messages.isEmpty) {
        return;
      }
      _pendingScrollToBottom = false;
      _pendingJumpToMessageTimestamp = null;
      widget.onAutoScrollToBottomChanged(true);
      final tail = widget.messages.last.timestamp;
      final rebase = widget.messages.length > 1 &&
          _messageKeys[tail]?.currentContext == null;
      if (rebase) {
        // A pixel jump through an unbuilt SliverList constructs every skipped
        // row. Start both lists at the tail, keeping the viewport and position.
        _layoutAnchorTimestamp = tail;
        _layoutAnchorAtBottom = true;
        _rowLayoutKey = UniqueKey();
        _lastScrollMaxExtent = null;
      }
      _layoutScrollController.alignBottom(rebase: rebase);
      _scheduleMessageAnchorCollection();
      return;
    }
    if (timestamp == null) {
      return;
    }
    if (!widget.messages.any((message) => message.timestamp == timestamp)) {
      return;
    }
    _pendingJumpToMessageTimestamp = null;
    _layoutAnchorTimestamp = timestamp;
    _requestedOlderBoundary = null;
    _requestedNewerBoundary = null;
    _scrollLayoutKey = UniqueKey();
    _lastScrollMaxExtent = null;
    _messageAnchorsNotifier.value = const <int, ChatScrollMessageAnchor>{};
    _layoutAnchorAtBottom = false;
    widget.onAutoScrollToBottomChanged(false);
    _scheduleMessageAnchorCollection();
  }

  /// Cancels pending reveals without changing the established layout origin.
  void _clearPendingMessageJump() {
    _messageNavigationGeneration++;
    _pendingJumpToMessageTimestamp = null;
    _pendingScrollToBottom = false;
  }

  /// Collects render anchors for currently visible chat message rows.
  void _collectMessageAnchors() {
    final scroll = widget.scrollController;
    if (!scroll.hasClients ||
        scroll.positions.length != 1 ||
        !scroll.position.hasPixels) {
      return;
    }
    final viewportContext = _viewportKey.currentContext;
    final viewportBox = viewportContext?.findRenderObject() as RenderBox?;
    if (viewportBox == null || !viewportBox.attached) {
      return;
    }
    final anchors = <int, ChatScrollMessageAnchor>{};
    for (var index = 0; index < widget.messages.length; index++) {
      final message = widget.messages[index];
      final key = _keyForMessage(message.timestamp);
      final rowContext = key.currentContext;
      final rowBox = rowContext?.findRenderObject() as RenderBox?;
      if (rowBox == null || !rowBox.attached || !rowBox.hasSize) {
        continue;
      }
      try {
        final localTop = rowBox
            .localToGlobal(Offset.zero, ancestor: viewportBox)
            .dy;
        anchors[message.timestamp] = ChatScrollMessageAnchor(
          timestamp: message.timestamp,
          index: index,
          key: key,
          absoluteTopPx: scroll.offset + localTop,
          heightPx: rowBox.size.height,
        );
      } catch (_) {
        // Skip rows that are being unmounted or detached from viewportBox during resize
        continue;
      }
    }
    _messageAnchorsNotifier.value = anchors;
  }

  /// Returns the persistent render key for one message identity.
  GlobalKey _keyForMessage(int timestamp) {
    return _messageKeys.putIfAbsent(timestamp, GlobalKey.new);
  }

  /// Keeps measurements keyed by timestamps across display-window changes.
  Key _extentKeyForIndex(int index) {
    if (index < widget.messages.length) {
      return ValueKey<int>(widget.messages[index].timestamp);
    }
    return _rowKeyForIndex(index);
  }

  /// Identifies message and status rows independently of their list index.
  Key _rowKeyForIndex(int index) {
    if (index < widget.messages.length) {
      return _keyForMessage(widget.messages[index].timestamp);
    }
    return const ValueKey<String>('row-status');
  }

  /// Transfers the layout origin to a surviving visible row when its page retires.
  void _rebaseWindow(Set<int> timestamps) {
    _layoutAnchorTimestamp = null;
    _layoutAnchorAtBottom = false;
    _initialLayoutOriginChosen = false;
    _lastScrollMaxExtent = null;
    final viewport = _viewportKey.currentContext?.findRenderObject() as RenderBox?;
    if (!_ownsBottomScroll() &&
        _layoutScrollController.hasClients &&
        viewport != null &&
        viewport.hasSize) {
      for (final timestamp in timestamps) {
        final row = _messageKeys[timestamp]?.currentContext?.findRenderObject()
            as RenderBox?;
        if (row == null || !row.attached || !row.hasSize) continue;
        final top = row.localToGlobal(Offset.zero, ancestor: viewport).dy;
        if (top + row.size.height <= 0 || top >= viewport.size.height) continue;
        _layoutAnchorTimestamp = timestamp;
        final padding = timestamp == widget.messages.first.timestamp ? 16.0 : 0.0;
        _layoutScrollController.position.nextOriginOffset = padding - top;
        return;
      }
    }
    _scrollLayoutKey = UniqueKey();
  }

  /// Refreshes cached rows and anchors after the message window changes.
  @override
  void didUpdateWidget(ChatArea oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.clients.bridge != widget.clients.bridge) {
      _messageTransforms.dispose();
      _messageTransforms = MessageTransformCache(widget.clients);
      _messageRowCache.clear();
    }
    _messageTransforms.bindChat(widget.currentChatId);
    _messageContributions.bindClients(widget.clients);
    _chatBusyNotifier.value = widget.isLoading;
    _layoutScrollController.delegate = widget.scrollController;
    final chatChanged = oldWidget.currentChatId != widget.currentChatId;
    if (oldWidget.fileDirectory != widget.fileDirectory) {
      _messageRowCache.clear();
    }
    if (chatChanged) {
      _historyLoadDirection = ScrollDirection.idle;
      _historyLoadRequest = null;
      _requestedOlderBoundary = null;
      _requestedNewerBoundary = null;
      _stopBottomFollow();
      _lastScrollMaxExtent = null;
      _messageKeys.clear();
      _messageRowCache.clear();
      _disposeRowExtents();
      _messageAnchorsNotifier.value = const <int, ChatScrollMessageAnchor>{};
      _showNavigatorChipNotifier.value = false;
      _userScrollSessionActive = false;
      _userScrollDirection = ScrollDirection.idle;
      _clearPendingMessageJump();
      _layoutAnchorTimestamp = null;
      _layoutAnchorAtBottom = false;
      _initialLayoutOriginChosen = false;
      _scrollLayoutKey = UniqueKey();
    }
    final wasAwaitingDescriptor = _awaitingTailDescriptor;
    _awaitingTailDescriptor = _isLiveTailSnapshotGap(oldWidget);
    if (!_awaitingTailDescriptor &&
        _bottomStreamCompleted(oldWidget, wasAwaitingDescriptor)) {
      _beginBottomFollowCompletion();
    }
    final firstChanged = oldWidget.messages.firstOrNull?.timestamp !=
        widget.messages.firstOrNull?.timestamp;
    final lastChanged = oldWidget.messages.lastOrNull?.timestamp !=
        widget.messages.lastOrNull?.timestamp;
    final messagesChanged = chatChanged || firstChanged || lastChanged ||
        oldWidget.messages.length != widget.messages.length;
    final timestamps = widget.messages.map((message) => message.timestamp).toSet();
    if (_layoutAnchorTimestamp != null && !timestamps.contains(_layoutAnchorTimestamp)) {
      _rebaseWindow(timestamps);
    }
    if (firstChanged) _requestedOlderBoundary = null;
    if (lastChanged) _requestedNewerBoundary = null;
    _applyPendingNavigation();
    final bottomInsetChanged =
        oldWidget.bottomContentInset != widget.bottomContentInset;
    if (messagesChanged || bottomInsetChanged) {
      _scheduleHistoryLoad(_historyLoadDirection);
      _scheduleMessageAnchorCollection();
    } else if (oldWidget.isLoading != widget.isLoading ||
        oldWidget.errorMessage != widget.errorMessage ||
        (oldWidget.replyStatus == null) != (widget.replyStatus == null) ||
        oldWidget.hasNewerDisplayHistory != widget.hasNewerDisplayHistory ||
        oldWidget.isLoadingDisplayWindow != widget.isLoadingDisplayWindow) {
      _scheduleHistoryLoad(_historyLoadDirection);
      _scheduleMessageAnchorCollection();
    }
    if (messagesChanged && widget.messages.isNotEmpty) {
      // Keep only measurements from this window and the immediately previous one.
      final previous = oldWidget.messages.map((message) => message.timestamp).toSet();
      final retired = <ChatMessageExtent>[];
      _rowExtents.removeWhere((key, extent) {
        if (key is! ValueKey<int> || timestamps.contains(key.value)) return false;
        if (previous.contains(key.value)) return false;
        retired.add(extent);
        return true;
      });
      _releaseRowExtents(retired);
    }
    _messageKeys.removeWhere(
      (timestamp, key) => !timestamps.contains(timestamp),
    );
    _messageRowCache.removeWhere(
      (timestamp, row) => !timestamps.contains(timestamp),
    );
  }

  /// Releases measurements after their old row render trees have detached.
  void _releaseRowExtents(List<ChatMessageExtent> extents) {
    if (extents.isEmpty) {
      return;
    }
    scheduleMicrotask(() {
      for (final extent in extents) {
        extent.dispose();
      }
    });
  }

  /// Retires all measurements when their chat identity leaves the transcript.
  void _disposeRowExtents() {
    _releaseRowExtents(_rowExtents.values.toList());
    _rowExtents.clear();
  }

  /// Releases timers, cached rows, and navigation state.
  @override
  void dispose() {
    _messageTransforms.dispose();
    _messageContributions.dispose();
    _navigatorHideTimer?.cancel();
    _viewportResizeTimer?.cancel();
    _layoutScrollController.dispose();
    _bottomFollowTicker.dispose();
    _bottomFollowDeadlineMicroseconds = null;
    _messageAnchorsNotifier.dispose();
    _viewportHeightNotifier.dispose();
    _showNavigatorChipNotifier.dispose();
    _chatBusyNotifier.dispose();
    _messageKeys.clear();
    _messageRowCache.clear();
    _disposeRowExtents();
    super.dispose();
  }

  /// Reuses transcript content while each menu observes current chat activity.
  Widget _messageRowFor(int messageIndex, ChatUiMessage message) {
    final selected = widget.selectedMessageTimestamps.contains(
      message.timestamp,
    );
    final selectionMode = widget.isMultiSelectMode;
    final isStreaming = _isStreamingMessage(messageIndex);
    final liveBrowser = widget.currentChatId == mossConversationId &&
        message.pluginExtensions.containsKey('host.moss.browser') &&
        !widget.hasNewerDisplayHistory &&
        messageIndex == widget.messages.lastIndexWhere(
          (item) => item.pluginExtensions.containsKey('host.moss.browser'),
        );
    final themePreferenceSnapshot = OperitTheme.of(
      context,
    ).themePreferenceSnapshot;
    final colorScheme = Theme.of(context).colorScheme;
    final messageThemeColors = resolveChatMessageThemeColors(
      themePreferenceSnapshot,
      colorScheme,
    );
    final window = widget.messages;
    final receipt =
        widget.currentChatId == mossConversationId &&
            window is MossReceiptWindow
        ? window.receiptAt(messageIndex)
        : null;
    final ask = !selectionMode && !isStreaming &&
            widget.currentChatId == mossConversationId && window is MossReceiptWindow
        ? window.askAt(messageIndex)
        : null;
    final cached = _messageRowCache[message.timestamp];
    final cachedMessageMatches =
        cached != null &&
        cached.index == messageIndex &&
        (!chatMessageProjectionEnabled ||
            cached.depthAnchor == widget.messages.lastOrNull?.timestamp) &&
        cached.selected == selected &&
        cached.selectionMode == selectionMode &&
        cached.isStreaming == isStreaming &&
        cached.liveBrowser == liveBrowser &&
        (receipt?.sameAs(cached.receipt) ?? cached.receipt == null) &&
        ask == cached.ask &&
        cached.onIdentityTap == widget.onIdentityTap &&
        cached.chatId == widget.currentChatId &&
        cached.identityAvatarUri == widget.identityAvatarUri &&
        cached.themePreferenceSnapshot == themePreferenceSnapshot &&
        cached.messageThemeColors == messageThemeColors &&
        _sameMessageForRender(cached.message, message);
    if (cachedMessageMatches) {
      return cached.widget;
    }

    final currentChatId = widget.currentChatId;
    final isSummaryPreview =
        message.sender == 'summary' && message.contentStream != null;

    /// Builds a visual copy while actions retain the original canonical message.
    Widget themedMessage(ChatUiMessage displayMessage) =>
        buildThemedChatMessage(
          snapshot: themePreferenceSnapshot,
          colorScheme: colorScheme,
          key: ValueKey<String>(_messageWidgetKey(message)),
          moss: widget.currentChatId == mossConversationId,
          message: widget.currentChatId == mossConversationId
              ? mossDisplayResult(displayMessage)
              : displayMessage,
          chatAvatarUri: widget.identityAvatarUri,
          onIdentityTap: widget.onIdentityTap,
          splitMarkdownContent: widget.splitMarkdownContent,
          onDeleteMessage: widget.onDeleteMessage,
          onEditSummary: widget.onSelectMessageToEdit,
          switchDetails: message.sender == 'switch' && currentChatId != null
              ? _switchDetails(currentChatId, message)
              : null,
          enableDialogs: !selectionMode,
          inlineContent: ask == null ? null : MossInlineAsk(
            key: ValueKey(ask),
            clients: widget.clients,
            anchor: ask,
          ),
        );
    Widget renderMessage(ChatUiMessage display) {
      if (receipt == null || isStreaming) return themedMessage(display);
      return MossTaskReceipt(
        clients: widget.clients,
        message: message,
        displayMessage: display,
        link: receipt,
        showActions: !selectionMode,
        messageBuilder: themedMessage,
        onViewResult: (timestamp) {
          final latest = widget.messages;
          if (latest is MossReceiptWindow &&
              receipt.sameAs(latest.receiptAt(messageIndex))) {
            unawaited(_jumpToMessageTimestamp(timestamp));
          }
        },
      );
    }

    final chatMessage = !chatMessageProjectionEnabled || currentChatId == null
        ? renderMessage(message)
        : TransformedChatMessage(
            cache: _messageTransforms,
            message: message,
            chatId: currentChatId,
            clients: widget.clients,
            depthAnchor: widget.messages.lastOrNull?.timestamp,
            builder: renderMessage,
          );
    final messageContent = _SelectableMessageFrame(
      selected: selected,
      selectionMode: selectionMode,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: <Widget>[
          MarkdownFileScope.forParts(
            parts: message.parts,
            fallbackBasePath: widget.fileDirectory,
            liveChatId: isStreaming ? currentChatId : null,
            clients: widget.clients,
            child: message.sender == 'ai' && currentChatId != mossConversationId
                ? ChatReplyStreamScope(
                    awaitingDescriptor: _awaitingTailDescriptor &&
                        messageIndex == widget.messages.length - 1,
                    child: chatMessage,
                  )
                : chatMessage,
          ),
          if (!selectionMode &&
              !isStreaming &&
              currentChatId == mossConversationId &&
              message.sender == 'ai') ...[
            MossResultCards(
              key: ValueKey((message.timestamp, message.selectedVariantIndex)),
              compact: true,
              message: message,
              clients: widget.clients,
              split: widget.splitMarkdownContent,
              liveBrowser: liveBrowser,
            ),
          ],
          if (!selectionMode && !isSummaryPreview)
            if (widget.currentChatId case final chatId?)
              ChatMessageSlotHost(
                catalog: _messageContributions,
                chatId: chatId,
                message: message,
                isStreaming: isStreaming,
                onActionResult: (entry, value) => unawaited(
                  _handleMessageContribution(chatId, message, entry, value),
                ),
              ),
          if (message.sender == 'ai' && message.variantCount > 1)
            _MessageVariantSwitcher(
              message: message,
              onSelect: widget.onSelectMessageVariant,
            ),
        ],
      ),
    );
    final row = selectionMode
        ? GestureDetector(
            behavior: HitTestBehavior.translucent,
            onTap: isSummaryPreview
                ? null
                : () => widget.onToggleMessageSelection(message.timestamp),
            child: messageContent,
          )
        : widget.currentChatId == null
        ? messageContent
        : ValueListenableBuilder<bool>(
            valueListenable: _chatBusyNotifier,
            child: messageContent,
            builder: (context, isChatBusy, child) => MessageContextMenu(
              key: ValueKey<String>('menu-${_messageWidgetKey(message)}'),
              message: message,
              chatId: widget.currentChatId!,
              messageIndex: messageIndex,
              clients: widget.clients,
              packageManager: widget.packageManager,
              onToggleFavoriteMessage: widget.onToggleFavoriteMessage,
              onDeleteMessage: widget.onDeleteMessage,
              onDeleteMessagesFrom: widget.onDeleteMessagesFrom,
              onDeleteMessageVariant: widget.onDeleteMessageVariant,
              onRollbackToMessage: widget.onRollbackToMessage,
              onSelectMessageToEdit: widget.onSelectMessageToEdit,
              onRegenerateMessage: widget.onRegenerateMessage,
              isChatBusy: isChatBusy,
              onInsertSummary: widget.onInsertSummary,
              onCreateBranch: widget.onCreateBranch,
              onReplyToMessage: widget.onReplyToMessage,
              onPlayVoice: widget.onPlayVoice,
              onToggleMultiSelectMode: widget.onToggleMultiSelectMode,
              onRefresh: widget.onRefreshRequested,
              splitMarkdownContent: widget.splitMarkdownContent,
              child: child!,
            ),
          );
    _messageRowCache[message.timestamp] = _CachedMessageRow(
      index: messageIndex,
      depthAnchor: widget.messages.lastOrNull?.timestamp,
      message: message,
      selected: selected,
      selectionMode: selectionMode,
      isStreaming: isStreaming,
      liveBrowser: liveBrowser,
      receipt: receipt,
      ask: ask,
      identityAvatarUri: widget.identityAvatarUri,
      onIdentityTap: widget.onIdentityTap,
      themePreferenceSnapshot: themePreferenceSnapshot,
      messageThemeColors: messageThemeColors,
      chatId: widget.currentChatId,
      widget: row,
    );
    return row;
  }

  /// Keeps inline edits bound to the original chat and canonical message.
  Widget _switchDetails(String chatId, ChatUiMessage message) {
    final chat = widget.clients.chatRuntimeHolderMain;
    final timestamp = message.timestamp;
    final extensions = message.pluginExtensions;
    return SwitchMessageDetails(
      sourcePrompt:
          (extensions['host.chat.switch'] as Map?)?['prompt'] as String?,
      targetPrompt:
          (extensions['host.chat.environment'] as Map?)?['prompt'] as String?,
      from: message.parts.singleWhere((part) => part.partId == 'from').content,
      to: message.parts.singleWhere((part) => part.partId == 'to').content,
      load: () => chat.chatSwitchInstruction(message: message),
      save: (edit) => chat.updateMessage(
        chatId: chatId,
        messageTimestamp: timestamp,
        editedContent: jsonEncode(edit),
      ),
      delete: () =>
          chat.deleteMessage(chatId: chatId, messageTimestamp: timestamp),
    );
  }

  /// Builds an element identity that cannot be shared by different chats.
  String _messageWidgetKey(ChatUiMessage message) {
    return '${widget.currentChatId ?? '__NO_CHAT__'}-${message.stableKey}';
  }

  /// Shows the standalone cursor only before an AI response stream is attached.
  bool _shouldShowLoadingIndicator() {
    if (!widget.isLoading || widget.messages.isEmpty) {
      return widget.isLoading && widget.messages.isEmpty;
    }
    final lastMessage = widget.messages.last;
    return lastMessage.sender == 'user' ||
        (lastMessage.sender == 'ai' &&
            lastMessage.parts.isEmpty &&
            !_hasLiveBottomStream());
  }

  /// Only the mounted reply of an active ordinary turn can bridge a snapshot
  /// without a descriptor. Never carry the stream object into a new row.
  bool _isLiveTailSnapshotGap(ChatArea oldWidget) {
    final previous = oldWidget.messages.lastOrNull;
    final tail = widget.messages.lastOrNull;
    return oldWidget.isLoading &&
        widget.isLoading &&
        widget.errorMessage == null &&
        !widget.hasNewerDisplayHistory &&
        widget.currentChatId?.isNotEmpty == true &&
        widget.currentChatId != mossConversationId &&
        oldWidget.currentChatId == widget.currentChatId &&
        identical(oldWidget.clients.bridge, widget.clients.bridge) &&
        previous != null &&
        tail != null &&
        previous.sender == 'ai' &&
        tail.sender == 'ai' &&
        previous.timestamp == tail.timestamp &&
        previous.selectedVariantIndex == tail.selectedVariantIndex &&
        previous.completedAt == 0 &&
        tail.completedAt == 0 &&
        tail.contentStream == null &&
        (previous.contentStream != null || _awaitingTailDescriptor) &&
        _messageKeys[tail.timestamp]?.currentContext != null;
  }

  /// Reports whether this AI row currently owns a live response stream.
  bool _isStreamingMessage(int index) {
    if (index < 0 || index >= widget.messages.length) {
      return false;
    }
    final message = widget.messages[index];
    return message.sender == 'ai' &&
        (message.contentStream != null ||
            (_awaitingTailDescriptor && index == widget.messages.length - 1));
  }

  /// Reports whether the same bottom AI message just finished streaming.
  bool _bottomStreamCompleted(ChatArea oldWidget, bool wasAwaitingDescriptor) {
    final oldMessage = oldWidget.messages.lastOrNull;
    final message = widget.messages.lastOrNull;
    return oldWidget.currentChatId == widget.currentChatId &&
        oldMessage != null &&
        message != null &&
        oldMessage.timestamp == message.timestamp &&
        oldMessage.sender == 'ai' &&
        message.sender == 'ai' &&
        (oldMessage.contentStream != null || wasAwaitingDescriptor) &&
        message.contentStream == null;
  }
}

/// Creates layout-aware positions while keeping the public controller attached.
class _ChatLayoutScrollController extends ScrollController {
  /// Retains the external navigation controller and the current ownership policy.
  _ChatLayoutScrollController({
    required ScrollController delegate,
    required this.shouldAlignBottom,
    required this.shouldInitiallyAlignBottom,
    required this.hasBottomLayoutOrigin,
    required this.leadingScrollExtent,
    required this.layoutOriginTopPadding,
    required this.revealInset,
  }) : _delegate = delegate,
       super(keepScrollOffset: false);

  ScrollController _delegate;
  final ValueGetter<bool> shouldAlignBottom;
  final ValueGetter<bool> shouldInitiallyAlignBottom;
  final ValueGetter<bool> hasBottomLayoutOrigin;
  final ValueGetter<double> leadingScrollExtent;
  final ValueGetter<double> layoutOriginTopPadding;
  final ValueGetter<double> revealInset;
  ScrollPosition? _origin;

  /// Requests bottom alignment in the current position's next layout pass.
  void alignBottom({required bool rebase}) {
    final origin = _origin;
    if (origin is _ChatLayoutScrollPosition) origin.alignBottom(rebase: rebase);
  }

  /// Moves the active layout origin when the owner replaces its controller.
  set delegate(ScrollController value) {
    if (identical(value, _delegate)) {
      return;
    }
    final origin = _origin;
    final previous = _delegate;
    _delegate = value;
    if (origin == null) {
      return;
    }
    previous.detach(origin);
    value.attach(origin);
  }

  /// The active layout origin. A replaced viewport stays registered until it
  /// unmounts, so [positions] can briefly contain that deactivated origin.
  @override
  _ChatLayoutScrollPosition get position {
    final origin = _origin;
    if (origin is! _ChatLayoutScrollPosition) {
      throw StateError('ScrollController not attached to any scroll views.');
    }
    return origin;
  }

  /// Registers a new layout origin and publishes only that origin to the owner.
  @override
  void attach(ScrollPosition position) {
    super.attach(position);
    final previous = _origin;
    _origin = position;
    if (previous != null) {
      _delegate.detach(previous);
    }
    _delegate.attach(position);
  }

  /// Releases a viewport position. Only the active origin is on the owner.
  @override
  void detach(ScrollPosition position) {
    if (identical(position, _origin)) {
      _delegate.detach(position);
      _origin = null;
    }
    super.detach(position);
  }

  /// Starts a new layout origin without restoring offsets from another origin.
  @override
  ScrollPosition createScrollPosition(
    ScrollPhysics physics,
    ScrollContext context,
    ScrollPosition? oldPosition,
  ) {
    return _ChatLayoutScrollPosition(
      physics: physics,
      context: context,
      // A locator jump centers the target sliver at zero. Leave the floating
      // controls above it without adding a gap between the two slivers.
      initialPixels: _delegate.initialScrollOffset - revealInset(),
      oldPosition: oldPosition,
      shouldAlignBottom: shouldAlignBottom,
      shouldInitiallyAlignBottom: shouldInitiallyAlignBottom,
      hasBottomLayoutOrigin: hasBottomLayoutOrigin,
      leadingScrollExtent: leadingScrollExtent,
      layoutOriginTopPadding: layoutOriginTopPadding,
    );
  }
}

/// Resolves static bottom ownership in layout instead of moving a painted frame.
class _ChatLayoutScrollPosition extends ScrollPositionWithSingleContext {
  /// Creates a position scoped to the current chat and locator layout origin.
  _ChatLayoutScrollPosition({
    required super.physics,
    required super.context,
    required super.initialPixels,
    required super.oldPosition,
    required this.shouldAlignBottom,
    required this.shouldInitiallyAlignBottom,
    required this.hasBottomLayoutOrigin,
    required this.leadingScrollExtent,
    required this.layoutOriginTopPadding,
  }) : super(keepScrollOffset: false);

  final ValueGetter<bool> shouldAlignBottom;
  final ValueGetter<bool> shouldInitiallyAlignBottom;
  final ValueGetter<bool> hasBottomLayoutOrigin;
  final ValueGetter<double> leadingScrollExtent;
  final ValueGetter<double> layoutOriginTopPadding;
  double? _previousOriginTopPadding;
  bool _bottomAlignmentRequested = false;
  double? nextOriginOffset;

  /// Transfers window geometry along with the drag when Flutter renews the position.
  @override
  void absorb(ScrollPosition other) {
    super.absorb(other);
    if (other is _ChatLayoutScrollPosition) {
      _previousOriginTopPadding = other._previousOriginTopPadding;
      nextOriginOffset = other.nextOriginOffset;
    }
  }

  /// Places the surviving row at its old screen position before laying out the new window.
  @override
  bool applyViewportDimension(double viewportDimension) {
    final offset = nextOriginOffset;
    if (offset != null) {
      nextOriginOffset = null;
      _previousOriginTopPadding = null;
      correctBy(offset - pixels);
    }
    return super.applyViewportDimension(viewportDimension);
  }

  /// A newly centered tail starts at zero. Layout resolves its measured end.
  void alignBottom({required bool rebase}) {
    _bottomAlignmentRequested = true;
    goIdle();
    forcePixels(rebase ? 0 : maxScrollExtent);
  }

  /// Requests a new layout pass with the measured bottom before any painting.
  @override
  bool applyContentDimensions(double minScrollExtent, double maxScrollExtent) {
    if (hasBottomLayoutOrigin()) {
      // Viewport clamps the leading bound to zero. With a bottom origin and
      // short history, its true top is positive; retain that bound so users
      // cannot scroll into the empty space above a transcript that fits.
      minScrollExtent = viewportDimension - leadingScrollExtent();
      maxScrollExtent = math.max(minScrollExtent, maxScrollExtent);
    }
    final alignsBottom =
        _bottomAlignmentRequested ||
        shouldAlignBottom() ||
        (!haveDimensions && shouldInitiallyAlignBottom());
    final padding = layoutOriginTopPadding();
    final paddingDelta = padding - (_previousOriginTopPadding ?? padding);
    _previousOriginTopPadding = padding;
    // Prepending moves transcript-top padding away from the stable layout origin.
    // Correct that coordinate change before paint while retaining the active drag.
    if (!alignsBottom && paddingDelta != 0) {
      correctPixels(pixels + paddingDelta);
      return false;
    }
    if (alignsBottom && pixels != maxScrollExtent) {
      correctPixels(maxScrollExtent);
      return false;
    }
    final accepted = super.applyContentDimensions(
      minScrollExtent,
      maxScrollExtent,
    );
    if (accepted) _bottomAlignmentRequested = false;
    return accepted;
  }
}

/// Displays controls for selecting the active response variant of one AI message.
class _MessageVariantSwitcher extends StatelessWidget {
  const _MessageVariantSwitcher({
    required this.message,
    required this.onSelect,
  });

  final ChatUiMessage message;
  final MessageVariantAction onSelect;

  @override
  /// Builds the compact variant selection controls.
  Widget build(BuildContext context) {
    final hasPrevious = message.selectedVariantIndex > 0;
    final hasNext = message.selectedVariantIndex < message.variantCount - 1;
    final colorScheme = Theme.of(context).colorScheme;
    return Padding(
      padding: const EdgeInsetsDirectional.only(start: 16, top: 4),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          IconButton(
            tooltip: context.l10n.chatPreviousVariant,
            visualDensity: VisualDensity.compact,
            onPressed: hasPrevious
                ? () async {
                    await onSelect(
                      message.timestamp,
                      message.selectedVariantIndex - 1,
                    );
                  }
                : null,
            icon: const Icon(Icons.arrow_back, size: 18),
          ),
          Text(
            '${message.selectedVariantIndex + 1} / ${message.variantCount}',
            style: Theme.of(context).textTheme.labelSmall?.copyWith(
              color: colorScheme.onSurfaceVariant,
            ),
          ),
          IconButton(
            tooltip: context.l10n.chatNextVariant,
            visualDensity: VisualDensity.compact,
            onPressed: hasNext
                ? () async {
                    await onSelect(
                      message.timestamp,
                      message.selectedVariantIndex + 1,
                    );
                  }
                : null,
            icon: const Icon(Icons.arrow_forward, size: 18),
          ),
        ],
      ),
    );
  }
}

class _ChatAreaContentColumn extends StatelessWidget {
  const _ChatAreaContentColumn({required this.child, required this.moss});

  final Widget child;
  final bool moss;

  @override
  Widget build(BuildContext context) {
    if (moss) {
      return LayoutBuilder(
        builder: (context, box) => Padding(
          padding: EdgeInsets.symmetric(
            horizontal: box.maxWidth < 570 ? 15 : 18,
          ),
          child: Align(
            alignment: Alignment.topCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: MossChrome.maxWidth),
              child: SizedBox(width: double.infinity, child: child),
            ),
          ),
        ),
      );
    }
    final themePreferenceSnapshot = OperitTheme.of(
      context,
    ).themePreferenceSnapshot;
    final maxWidth = themePreferenceSnapshot.bubbleWideLayoutEnabled
        ? chatWideContentMaxWidth
        : chatContentMaxWidth;
    return Align(
      alignment: Alignment.topCenter,
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: maxWidth),
        child: SizedBox(width: double.infinity, child: child),
      ),
    );
  }
}

class _StatusMessage extends StatelessWidget {
  /// Creates a selectable transcript status or API error message.
  const _StatusMessage({required this.text, this.isError = false});

  final String text;
  final bool isError;

  /// Builds the status with an API explanation and its original error text.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 4),
      child: SelectableText(
        isError ? apiErrorText(text, context.l10n) : text,
        style: theme.textTheme.bodySmall?.copyWith(
          color: isError
              ? theme.colorScheme.error
              : theme.colorScheme.onSurfaceVariant,
        ),
      ),
    );
  }
}

class _SelectableMessageFrame extends StatelessWidget {
  const _SelectableMessageFrame({
    required this.selected,
    required this.selectionMode,
    required this.child,
  });

  final bool selected;
  final bool selectionMode;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    if (!selectionMode && !selected) {
      return child;
    }
    final colorScheme = Theme.of(context).colorScheme;
    return AnimatedContainer(
      duration: const Duration(milliseconds: 120),
      decoration: BoxDecoration(
        color: selected
            ? colorScheme.primary.withValues(alpha: 0.08)
            : Colors.transparent,
        border: Border.all(
          color: selected
              ? colorScheme.primary
              : colorScheme.outlineVariant.withValues(alpha: 0.45),
          width: selected ? 1.5 : 1,
        ),
        borderRadius: BorderRadius.circular(12),
      ),
      child: child,
    );
  }
}

class _CachedMessageRow {
  /// Records the message and rendering state represented by one retained row.
  const _CachedMessageRow({
    required this.index,
    required this.depthAnchor,
    required this.message,
    required this.selected,
    required this.selectionMode,
    required this.isStreaming,
    required this.liveBrowser,
    required this.receipt,
    required this.ask,
    required this.identityAvatarUri,
    this.onIdentityTap,
    required this.themePreferenceSnapshot,
    required this.messageThemeColors,
    required this.chatId,
    required this.widget,
  });

  final int index;
  final int? depthAnchor;
  final ChatUiMessage message;
  final bool selected;
  final bool selectionMode;
  final bool isStreaming;
  final bool liveBrowser;
  final MossReceiptLink? receipt;
  final MossAskAnchor? ask;
  final String? identityAvatarUri;
  final VoidCallback? onIdentityTap;
  final ThemePreferenceSnapshot themePreferenceSnapshot;
  final ChatMessageThemeColors messageThemeColors;
  final String? chatId;
  final Widget widget;
}

/// Reports whether one cached message row can be reused unchanged.
bool _sameMessageForRender(ChatUiMessage left, ChatUiMessage right) {
  final contentStreamSame = identical(left.contentStream, right.contentStream);
  return const DeepCollectionEquality().equals(
        left.pluginExtensions,
        right.pluginExtensions,
      ) &&
      left.sender == right.sender &&
      markdownFileContextForParts(left.parts) ==
          markdownFileContextForParts(right.parts) &&
      (_sameMessagePartsForRender(left, right) ||
          _sameLiveAiStreamForRender(left, right, contentStreamSame)) &&
      left.timestamp == right.timestamp &&
      left.roleName == right.roleName &&
      left.selectedVariantIndex == right.selectedVariantIndex &&
      left.variantCount == right.variantCount &&
      left.provider == right.provider &&
      left.modelName == right.modelName &&
      left.inputTokens == right.inputTokens &&
      left.outputTokens == right.outputTokens &&
      left.cachedInputTokens == right.cachedInputTokens &&
      left.sentAt == right.sentAt &&
      left.outputDurationMs == right.outputDurationMs &&
      left.waitDurationMs == right.waitDurationMs &&
      left.displayMode == right.displayMode &&
      left.isFavorite == right.isFavorite &&
      left.isVariantPreview == right.isVariantPreview &&
      left.completedAt == right.completedAt &&
      contentStreamSame;
}

/// Reports whether one live AI stream should keep its mounted row.
bool _sameLiveAiStreamForRender(
  ChatUiMessage left,
  ChatUiMessage right,
  bool contentStreamSame,
) {
  return left.sender == 'ai' &&
      right.sender == 'ai' &&
      contentStreamSame &&
      left.contentStream != null;
}

/// Compares canonical message parts by value for message-row cache reuse.
bool _sameMessagePartsForRender(ChatUiMessage left, ChatUiMessage right) {
  if (left.parts.length != right.parts.length) {
    return false;
  }
  for (var index = 0; index < left.parts.length; index++) {
    final leftPart = left.parts[index];
    final rightPart = right.parts[index];
    if (leftPart.partId != rightPart.partId ||
        leftPart.sequence != rightPart.sequence ||
        leftPart.kind != rightPart.kind ||
        leftPart.content != rightPart.content ||
        leftPart.toolCallId != rightPart.toolCallId ||
        leftPart.toolName != rightPart.toolName ||
        !mapEquals(leftPart.attributes, rightPart.attributes)) {
      return false;
    }
  }
  return true;
}

/// Observes live bottom row growth after its first layout.
class _LiveBottomStreamSizeObserver extends SingleChildRenderObjectWidget {
  const _LiveBottomStreamSizeObserver({
    required this.observesGrowth,
    required this.onSizeGrown,
    required super.child,
  });

  final bool observesGrowth;
  final ValueChanged<double> onSizeGrown;

  /// Creates the render object that records row dimensions.
  @override
  RenderObject createRenderObject(BuildContext context) {
    return _LiveBottomStreamSizeRenderObject(
      observesGrowth: observesGrowth,
      onSizeGrown: onSizeGrown,
    );
  }

  /// Updates the callback used by the retained render object.
  @override
  void updateRenderObject(
    BuildContext context,
    _LiveBottomStreamSizeRenderObject renderObject,
  ) {
    renderObject
      ..observesGrowth = observesGrowth
      ..onSizeGrown = onSizeGrown;
  }
}

/// Reports height increases for the live bottom row.
class _LiveBottomStreamSizeRenderObject extends RenderProxyBox {
  _LiveBottomStreamSizeRenderObject({
    required bool observesGrowth,
    required ValueChanged<double> onSizeGrown,
  }) : _observesGrowth = observesGrowth,
       _onSizeGrown = onSizeGrown;

  bool _observesGrowth;
  ValueChanged<double> _onSizeGrown;
  Size? _lastSize;

  set observesGrowth(bool value) {
    if (_observesGrowth == value) {
      return;
    }
    _observesGrowth = value;
    if (!value) {
      _lastSize = null;
    }
  }

  set onSizeGrown(ValueChanged<double> value) {
    _onSizeGrown = value;
  }

  /// Reports the first layout and every later live-row height increase.
  @override
  void performLayout() {
    final previousSize = _lastSize;
    super.performLayout();
    final currentSize = size;
    if (!_observesGrowth) {
      _lastSize = null;
      return;
    }
    _lastSize = currentSize;
    if (previousSize == null) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        _onSizeGrown(0);
      });
      return;
    }
    final heightDelta = currentSize.height - previousSize.height;
    if (heightDelta <= _bottomFollowPositionTolerance) {
      return;
    }
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _onSizeGrown(heightDelta);
    });
  }
}

class _EmptyChatArea extends StatelessWidget {
  const _EmptyChatArea({this.showMark = true});

  /// False while the new-chat intro owns the stage, so the static wordmark
  /// and the intro animation never draw on top of each other. Swapped
  /// without a fade: a fade-out still overlaps the incoming particles.
  final bool showMark;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    if (!showMark) {
      return const SizedBox.shrink();
    }
    return Center(
      child: Text(
        'Operit',
        style: theme.textTheme.displaySmall?.copyWith(
          color: theme.colorScheme.primary.withValues(alpha: 0.38),
          fontWeight: OperitFontWeight.bold,
        ),
      ),
    );
  }
}
