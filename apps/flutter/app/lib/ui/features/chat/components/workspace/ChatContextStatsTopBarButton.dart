// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';

import '../../../../../core/application/AppVisibilityService.dart';
import '../../../../../core/logging/ClientLogger.dart';
import '../../../../../core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import '../../../../../data/preferences/UserPreferencesManager.dart'
    show UserPreferencesManager;
import '../ChatCompactionMessage.dart';
import '../style/input/agent/AgentInputMenuPopup.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../common/device/DeviceSpaceState.dart';
import '../../../../common/components/OperitModalOverlay.dart';
import '../../../../common/layout/OverlayGeometry.dart';
import '../../../../main/navigation/AppNavigationModels.dart';
import '../../../../main/screens/OperitScreens.dart';
import '../../../../main/screens/ScreenRouteRegistry.dart';
import '../../../settings/models/SettingsModels.dart';
import '../../viewmodel/ChatViewModel.dart';
import 'context_stats/ContextUsagePanel.dart';
import 'context_stats/DecentralizedFiberTopologyPanel.dart';
import 'context_stats/TopBarCapsuleModels.dart';
import 'context_stats/TopBarDynamicCapsule.dart';

/// Shows live context and routing activity in an elongated top-bar capsule
/// paired with a modular context-usage and decentralized fiber-topology menu.
class ChatContextStatsTopBarButton extends StatefulWidget {
  /// Creates the context and node-routing menu for the current conversation.
  const ChatContextStatsTopBarButton({
    super.key,
    required this.viewModel,
    required this.currentChatId,
    this.processingStateListenable,
  });

  final ChatViewModel viewModel;
  final String? currentChatId;
  final ValueListenable<core_proxy.InputProcessingState>?
  processingStateListenable;

  /// Creates the statistics polling, live status, and menu state.
  @override
  State<ChatContextStatsTopBarButton> createState() =>
      _ChatContextStatsTopBarButtonState();
}

class _ChatContextStatsTopBarButtonState
    extends State<ChatContextStatsTopBarButton> {
  final GlobalKey _menuAnchorKey = GlobalKey();
  final _menuTransitionKey = GlobalKey<InputMenuPopupTransitionState>();
  bool _closingMenu = false;
  OverlayEntry? _menuEntry;
  StreamSubscription<int>? _contextSubscription;
  int _summaryRequest = 0;
  Timer? _compactBannerTimer;
  Timer? _routeBannerTimer;
  StreamSubscription<core_proxy.BindingRouteStatus?>? _routeSubscription;
  core_proxy.ChatInputMenuSummary? _summary;
  core_proxy.RuntimeDeviceSpaceTopology? _topology;
  core_proxy.BindingRouteStatus? _bindingStatus;
  bool _refreshingSummary = false;
  bool _pollingTopology = false;
  bool _topologyFailed = false;
  bool _loading = true;
  bool _loadFailed = false;
  bool _routeFailed = false;
  bool _isOpen = false;
  late DeviceSpaceState _space;
  String? _spaceId;
  List<core_proxy.SpaceSyncObservation> _observedSync = const [];
  Stream<core_proxy.WorkspaceSyncActivity?>? _fileActivity;
  bool _pollingObservedSync = false;
  int _observationEpoch = 0;
  bool _compacting = false;
  bool _recentCompactCompleted = false;
  int? _recentCompactedSavedTokens;
  String? _compactError;
  String? _switchingDeviceId;
  String? _recentSwitchedDeviceName;
  String? _switchError;
  int _requestEpoch = 0;
  int _compressionModeReadGeneration = 0;
  ContextCompressionMode? _compressionMode;
  bool _compressionModeLoading = false;
  bool _compressionModeSaving = false;
  bool get _compressionModeBusy =>
      _compressionModeLoading || _compressionModeSaving;
  UserPreferencesManager get _preferences =>
      UserPreferencesManager(clients: widget.viewModel.clients);

  ContextVisualMode _contextVisualMode = ContextVisualMode.segmented;
  NodeLabelDisplayMode _nodeDisplayMode = NodeLabelDisplayMode.auto;

  core_proxy.InputProcessingState get _processingState =>
      widget.processingStateListenable?.value ??
      core_proxy.InputProcessingState.idle();

  @override
  void initState() {
    super.initState();
    _attachSpace();
    widget.processingStateListenable?.addListener(_onProcessingStateChanged);
    _bindRouteStatus();
    _bindContext();
    AppVisibilityService.instance.addListener(_onVisibilityChanged);
  }

  @override
  void didUpdateWidget(covariant ChatContextStatsTopBarButton oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.viewModel.clients.bridge != widget.viewModel.clients.bridge) {
      _detachSpace();
      _attachSpace();
    }
    if (oldWidget.processingStateListenable !=
        widget.processingStateListenable) {
      oldWidget.processingStateListenable?.removeListener(
        _onProcessingStateChanged,
      );
      widget.processingStateListenable?.addListener(_onProcessingStateChanged);
    }
    if (oldWidget.currentChatId != widget.currentChatId ||
        oldWidget.viewModel != widget.viewModel) {
      _requestEpoch++;
      _compactBannerTimer?.cancel();
      _routeBannerTimer?.cancel();
      _refreshingSummary = false;
      _pollingTopology = false;
      _topologyFailed = false;
      _summary = null;
      _topology = null;
      _bindingStatus = null;
      _loading = true;
      _loadFailed = false;
      _routeFailed = false;
      _compacting = false;
      _recentCompactCompleted = false;
      _recentCompactedSavedTokens = null;
      _compactError = null;
      _switchingDeviceId = null;
      _recentSwitchedDeviceName = null;
      _switchError = null;
      _bindRouteStatus();
      _bindContext();
    }
  }

  @override
  void dispose() {
    _menuEntry?.remove();
    _menuEntry?.dispose();
    _menuEntry = null;
    _requestEpoch++;
    _detachSpace();
    widget.processingStateListenable?.removeListener(_onProcessingStateChanged);
    AppVisibilityService.instance.removeListener(_onVisibilityChanged);
    _contextSubscription?.cancel();
    _compactBannerTimer?.cancel();
    _routeBannerTimer?.cancel();
    _routeSubscription?.cancel();
    super.dispose();
  }

  /// Shares the local progress watch with other Space surfaces.
  void _attachSpace() {
    _fileActivity = null;
    _space = DeviceSpaceState.of(widget.viewModel.clients);
    _spaceId = _space.snapshot?.space.spaceId;
    _space.addListener(_onSpaceChanged);
    _space.attach();
  }

  /// Drops old observations and releases the shared watch.
  void _detachSpace() {
    _space.removeListener(_onSpaceChanged);
    _space.detach();
    _clearObservations();
  }

  /// Invalidates results from an earlier menu or Space.
  void _clearObservations() {
    _observationEpoch++;
    _pollingObservedSync = false;
    _observedSync = const [];
  }

  /// Updates participant status and refreshes observations after a Space change.
  void _onSpaceChanged() {
    final spaceId = _space.snapshot?.space.spaceId;
    final changed = spaceId != _spaceId;
    setState(() {
      if (changed) {
        _spaceId = spaceId;
        _clearObservations();
      }
    });
    if (changed) unawaited(_loadObservedSync());
  }

  /// Reads progress between other devices only while the user is viewing it.
  Future<void> _loadObservedSync() async {
    final space = _space.snapshot?.space;
    if (!_isOpen ||
        _pollingObservedSync ||
        space == null ||
        space.members.length < 3) {
      return;
    }
    final epoch = _observationEpoch;
    _pollingObservedSync = true;
    try {
      final results = await widget
          .viewModel
          .clients
          .server
          .runtimeRemoteLinkService
          .observeSpaceSyncProgress();
      if (!mounted || epoch != _observationEpoch) return;
      setState(
        () => _observedSync = results
            .where((item) => item.progress.spaceId == space.spaceId)
            .toList(),
      );
    } catch (error, stackTrace) {
      if (!mounted || epoch != _observationEpoch) return;
      setState(() => _observedSync = const []);
      ClientLogger.e(
        'Could not read observed Space sync',
        tag: 'SpaceSync',
        error: error,
        stackTrace: stackTrace,
      );
    } finally {
      if (epoch == _observationEpoch) _pollingObservedSync = false;
    }
  }

  void _onProcessingStateChanged() {
    if (!mounted) return;
    setState(() {});
    final tag = _processingState.tag;
    if (tag == 'Completed' || tag == 'Idle') {
      unawaited(_loadSummary());
    }
  }

  void _onVisibilityChanged() {
    if (!mounted) return;
    if (AppVisibilityService.instance.value == AppVisibility.hidden) {
      return;
    }
    unawaited(_loadAllData());
  }

  void _bindRouteStatus() {
    _routeSubscription?.cancel();
    final chatId = widget.currentChatId;
    if (chatId == null || chatId.trim().isEmpty) return;
    final epoch = _requestEpoch;
    _routeSubscription = widget.viewModel
        .watchRouteStatus(chatId)
        .listen(
          (status) {
            if (!mounted || epoch != _requestEpoch) return;
            setState(() {
              _bindingStatus = status;
              _routeFailed = false;
            });
          },
          onError: (Object error) {
            if (!mounted || epoch != _requestEpoch) return;
            setState(() {
              _bindingStatus = null;
              _routeFailed = true;
            });
          },
        );
  }

  Future<void> _loadAllData() async {
    await Future.wait<void>(<Future<void>>[
      _loadSummary(),
      _loadTopology(),
      _loadObservedSync(),
    ]);
  }

  /// Replaces the subscription when the chat or its runtime changes.
  void _bindContext() {
    _contextSubscription?.cancel();
    final epoch = _requestEpoch;
    _contextSubscription = widget.viewModel
        .watchContextRevision(widget.currentChatId)
        .listen(
          (_) {
            if (mounted && epoch == _requestEpoch) unawaited(_loadSummary());
          },
          onError: (Object error, StackTrace stack) {
            if (!mounted || epoch != _requestEpoch) return;
            ClientLogger.e(
              'Context subscription failed',
              tag: 'ChatContextStats',
              error: error,
              stackTrace: stack,
            );
            setState(() {
              _loading = false;
              _loadFailed = true;
            });
          },
        );
    unawaited(_loadTopology());
    unawaited(_loadObservedSync());
  }

  /// Only the newest read may update the displayed snapshot.
  Future<void> _loadSummary() async {
    final request = ++_summaryRequest;
    final epoch = _requestEpoch;
    setState(() => _refreshingSummary = true);
    try {
      final summary = await widget.viewModel.chatCore
          .chatInputMenuSummary(chatId: widget.currentChatId)
          .timeout(const Duration(seconds: 15));
      if (!mounted || epoch != _requestEpoch || request != _summaryRequest)
        return;
      setState(() {
        _summary = summary;
        _loading = false;
        _loadFailed = false;
      });
    } catch (error, stackTrace) {
      if (!mounted || epoch != _requestEpoch || request != _summaryRequest)
        return;
      if (_compacting || _processingState.tag == 'Summarizing') return;
      ClientLogger.e(
        'Failed to load chat context summary chatId=${widget.currentChatId}',
        tag: 'ChatContextStats',
        error: error,
        stackTrace: stackTrace,
      );
      setState(() {
        _loading = false;
        _loadFailed = true;
      });
    } finally {
      if (mounted && epoch == _requestEpoch && request == _summaryRequest) {
        setState(() => _refreshingSummary = false);
      }
    }
  }

  Future<void> _loadTopology() async {
    if (_pollingTopology) return;
    _pollingTopology = true;
    final epoch = _requestEpoch;
    try {
      final topology = await widget
          .viewModel
          .clients
          .server
          .runtimeRemoteLinkService
          .deviceSpaceTopology();
      if (!mounted || epoch != _requestEpoch) return;
      setState(() {
        _topology = topology;
        _topologyFailed = false;
      });
    } catch (_) {
      if (!mounted || epoch != _requestEpoch) return;
      setState(() {
        _topology = null;
        _topologyFailed = true;
      });
    } finally {
      if (epoch == _requestEpoch) _pollingTopology = false;
    }
  }

  Future<void> _changeCompressionMode(ContextCompressionMode mode) async {
    if (_compressionModeBusy) return;
    if (_compressionMode == mode) return;
    final previousMode = _compressionMode;
    final generation = _compressionModeReadGeneration;
    setState(() {
      _compressionMode = mode;
      _compressionModeSaving = true;
      _compactError = null;
    });
    try {
      await _preferences.saveCompressionMode(mode.key);
      if (!mounted || generation != _compressionModeReadGeneration) return;
      setState(() => _compressionModeSaving = false);
    } catch (error, stack) {
      ClientLogger.e(
        'Failed to save compression mode',
        tag: 'ChatContextStats',
        error: error,
        stackTrace: stack,
      );
      if (mounted && generation == _compressionModeReadGeneration) {
        setState(() {
          _compressionMode = previousMode;
          _compressionModeSaving = false;
          _compactError = context.l10n.chatShareSaveFailed;
        });
      }
    }
  }

  /// Reads the selected mode whenever the context menu is opened.
  Future<void> _loadCompressionMode(int generation) async {
    try {
      final key = await _preferences.loadCompressionMode();
      if (!mounted ||
          generation != _compressionModeReadGeneration ||
          !_isOpen) {
        return;
      }
      setState(() {
        _compressionMode = ContextCompressionMode.values.firstWhere(
          (mode) => mode.key == key,
        );
        _compressionModeLoading = false;
      });
    } catch (error, stack) {
      if (!mounted || generation != _compressionModeReadGeneration) return;
      ClientLogger.e(
        'Failed to read compression mode',
        tag: 'ChatContextStats',
        error: error,
        stackTrace: stack,
      );
      setState(() => _compressionModeLoading = false);
    }
  }

  Future<void> _triggerCompaction() async {
    if (_compressionModeBusy) return;
    final chatId = widget.currentChatId;
    if (chatId == null || chatId.trim().isEmpty || _compacting) return;
    final epoch = _requestEpoch;
    final beforeTokens = _summary?.currentWindowSize;
    _compactBannerTimer?.cancel();
    setState(() {
      _compacting = true;
      _recentCompactCompleted = false;
      _recentCompactedSavedTokens = null;
      _compactError = null;
    });
    try {
      final compacted = await widget.viewModel.compactChat(chatId);
      if (!mounted || epoch != _requestEpoch) return;
      if (!compacted) {
        setState(() {
          _compactError =
              context.l10n.uiChatContextStatsTopBarButtonTriggerCompaction;
        });
        return;
      }
      await _loadSummary();
      if (!mounted || epoch != _requestEpoch) return;
      final afterTokens = _summary?.currentWindowSize;
      final saved =
          beforeTokens != null &&
              afterTokens != null &&
              beforeTokens > afterTokens
          ? beforeTokens - afterTokens
          : null;
      setState(() {
        _recentCompactCompleted = true;
        _recentCompactedSavedTokens = saved;
      });
      _compactBannerTimer = Timer(const Duration(milliseconds: 3200), () {
        if (!mounted || epoch != _requestEpoch) return;
        setState(() {
          _recentCompactCompleted = false;
          _recentCompactedSavedTokens = null;
        });
      });
    } catch (error) {
      if (!mounted || epoch != _requestEpoch) return;
      setState(
        () => _compactError = chatCompactionFailure(context.l10n, error),
      );
    } finally {
      if (mounted && epoch == _requestEpoch) {
        setState(() => _compacting = false);
      }
    }
  }

  Future<void> _switchExecutionDevice(
    core_proxy.RuntimeDeviceSpaceDevice device,
  ) async {
    final chatId = widget.currentChatId;
    if (chatId == null || chatId.trim().isEmpty || _switchingDeviceId != null) {
      return;
    }
    final epoch = _requestEpoch;
    _routeBannerTimer?.cancel();
    setState(() {
      _switchingDeviceId = device.deviceId;
      _recentSwitchedDeviceName = null;
      _switchError = null;
    });
    _menuEntry?.markNeedsBuild();
    try {
      final service = widget.viewModel.clients.server.runtimeRemoteLinkService;
      final status = await service.changeChatExecutionDevice(
        chatId: chatId,
        targetNodeId: device.deviceId,
      );
      if (!mounted || epoch != _requestEpoch) return;
      final targetLabel = shortDeviceLabel(
        device,
        l10n: context.l10n,
        isLocal: device.deviceId == _topology?.currentDeviceId,
      );
      setState(() {
        _bindingStatus = status;
        _routeFailed = false;
        _recentSwitchedDeviceName = targetLabel;
      });
      _routeBannerTimer = Timer(const Duration(milliseconds: 2800), () {
        if (!mounted || epoch != _requestEpoch) return;
        setState(() => _recentSwitchedDeviceName = null);
      });
      _bindContext();
    } catch (error) {
      if (!mounted || epoch != _requestEpoch) return;
      setState(
        () => _switchError = context.l10n
            .uiChatContextStatsTopBarButtonSwitchExecutionDevice(
              (error).toString(),
            ),
      );
    } finally {
      if (mounted && epoch == _requestEpoch) {
        setState(() => _switchingDeviceId = null);
      }
    }
  }

  String? get _ownerDeviceId => _bindingStatus?.ownerIsLocal == true
      ? _topology?.currentDeviceId
      : _bindingStatus?.ownerNodeId;

  bool _canSelectDevice(core_proxy.RuntimeDeviceSpaceDevice device) {
    final chatId = widget.currentChatId;
    if (chatId == null || chatId.trim().isEmpty) return false;
    if (_switchingDeviceId != null) return false;
    if (device.deviceId == _ownerDeviceId) return false;
    if (!device.online) return false;
    return device.deviceId == _topology?.currentDeviceId ||
        device.coreVersion != null;
  }

  void _openDeviceSpaceSettings() {
    _closeMenu();
    final entry = ScreenRouteRegistry.toEntry(
      screen: const SettingsScreenRoute(category: SettingsCategory.accessLinks),
    );
    AppRouterGateway.navigate(
      routeId: entry.routeId,
      args: entry.args,
      source: entry.source,
    );
  }

  void _cycleNodeDisplayMode() {
    setState(() {
      _nodeDisplayMode = switch (_nodeDisplayMode) {
        NodeLabelDisplayMode.auto => NodeLabelDisplayMode.taskOnly,
        NodeLabelDisplayMode.taskOnly => NodeLabelDisplayMode.nameOnly,
        NodeLabelDisplayMode.nameOnly => NodeLabelDisplayMode.auto,
      };
    });
  }

  /// Removes the modal layer and restores the underlying chat's semantics.
  void _closeMenu() {
    _compressionModeReadGeneration++;
    _menuEntry?.remove();
    _menuEntry?.dispose();
    _menuEntry = null;
    _closingMenu = false;
    setState(() {
      _isOpen = false;
      _compressionMode = null;
      _compressionModeLoading = false;
      _compressionModeSaving = false;
      _fileActivity = null;
      _clearObservations();
    });
  }

  Future<void> _dismissMenu() async {
    final entry = _menuEntry;
    if (entry == null || _closingMenu) return;
    _closingMenu = true;
    _compressionModeReadGeneration++;
    setState(() => _isOpen = false);
    entry.markNeedsBuild();
    await _menuTransitionKey.currentState?.dismiss();
    if (mounted && identical(_menuEntry, entry)) _closeMenu();
  }

  /// Attaches the menu independently of the anchor's covered semantics subtree.
  void _toggleMenu() {
    if (_closingMenu) return;
    if (_isOpen) {
      unawaited(_dismissMenu());
      return;
    }
    _compressionMode = null;
    _compressionModeLoading = true;
    final readGeneration = ++_compressionModeReadGeneration;
    _menuEntry = OverlayEntry(builder: _buildMenu);
    Overlay.of(context).insert(_menuEntry!);
    setState(() => _isOpen = true);
    if (!_refreshingSummary) unawaited(_loadSummary());
    unawaited(_loadCompressionMode(readGeneration));
    unawaited(_loadTopology());
    unawaited(_loadObservedSync());
  }

  /// Builds the live menu in its owning pane's overlay coordinate space.
  Widget _buildMenu(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final mediaQuery = MediaQuery.of(context);
    final anchorBox = _menuAnchorKey.currentContext?.findRenderObject();
    if (anchorBox is! RenderBox || !anchorBox.hasSize) {
      return const SizedBox.shrink();
    }
    final anchor = overlayTargetRectOf(context, anchorBox);
    final canCompact =
        !_compressionModeBusy &&
        widget.currentChatId?.trim().isNotEmpty == true &&
        (_summary?.currentWindowSize ?? 0) > 0 &&
        _processingState.tag != 'Summarizing';
    final direction = Directionality.of(context);
    final layout = _ContextStatsPopupLayout(
      anchor: anchor,
      direction: direction,
    );
    final hasSync = _space.syncProgress.isNotEmpty || _observedSync.isNotEmpty;
    return OperitModalOverlay(
      onDismiss: () => unawaited(_dismissMenu()),
      children: <Widget>[
        LayoutBuilder(
          builder: (context, constraints) {
            final width = math.min(
              hasSync ? 312.0 : 276.0,
              math.max(0.0, constraints.maxWidth - 24),
            );
            final left = layout
                .getPositionForChild(constraints.biggest, Size(width, 0))
                .dx;
            return CustomSingleChildLayout(
              delegate: layout,
              child: IgnorePointer(
                ignoring: _closingMenu,
                child: InputMenuPopupTransition(
                  key: _menuTransitionKey,
                  alignment: direction == TextDirection.ltr
                      ? Alignment.topRight
                      : Alignment.topLeft,
                  targetRect: anchor,
                  popupLeft: left,
                  popupWidth: width,
                  opensBelowAnchor: true,
                  child: Material(
                    color: colorScheme.surfaceContainer,
                    elevation: 3,
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(14),
                      side: BorderSide(
                        color: colorScheme.outlineVariant.withValues(
                          alpha: 0.65,
                        ),
                      ),
                    ),
                    clipBehavior: Clip.antiAlias,
                    child: SizedBox(
                      width: width,
                      child: ConstrainedBox(
                        constraints: BoxConstraints(
                          maxHeight: math.min(
                            hasSync ? 660.0 : 480.0,
                            mediaQuery.size.height - 24,
                          ),
                        ),
                        child: SingleChildScrollView(
                          primary: false,
                          padding: const EdgeInsets.all(10),
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: <Widget>[
                              ContextUsagePanel(
                                summary: _summary,
                                loading: _loading,
                                loadFailed: _loadFailed,
                                visualMode: _contextVisualMode,
                                compressionMode: _compressionMode,
                                compressionModeLoading: _compressionModeLoading,
                                compacting: _compacting,
                                canCompact: canCompact,
                                compactError: _compactError,
                                onVisualModeChanged: (mode) =>
                                    setState(() => _contextVisualMode = mode),
                                onCompressionModeChanged:
                                    _changeCompressionMode,
                                onCompactPressed: _triggerCompaction,
                                onRefreshPressed: _loadAllData,
                                pollingSummary: _refreshingSummary,
                              ),
                              const Divider(height: 12),
                              DecentralizedFiberTopologyPanel(
                                topology: _topology,
                                topologyFailed: _topologyFailed,
                                bindingStatus: _bindingStatus,
                                routeFailed: _routeFailed,
                                processingState: _processingState,
                                switchingDeviceId: _switchingDeviceId,
                                switchError: _switchError,
                                ownerDeviceId: _ownerDeviceId,
                                fileActivity: _fileActivity ??= widget
                                    .viewModel
                                    .clients
                                    .server
                                    .runtimeRemoteLinkService
                                    .workspaceSyncActivityFlow(),
                                localSync: _space.syncProgress.toList(),
                                observedSync: _observedSync,
                                displayMode: _nodeDisplayMode,
                                onDisplayModeCycle: _cycleNodeDisplayMode,
                                canSelectDevice: _canSelectDevice,
                                onSelectDevice: _switchExecutionDevice,
                                onAddDevice: _openDeviceSpaceSettings,
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            );
          },
        ),
      ],
    );
  }

  /// Updates the independent overlay after its anchor and live data rebuild.
  @override
  Widget build(BuildContext context) {
    if (_menuEntry != null) {
      WidgetsBinding.instance.addPostFrameCallback(
        (_) => _menuEntry?.markNeedsBuild(),
      );
    }
    final l10n = context.l10n;
    final processingState = _processingState;
    final localSync = _space.syncProgress.toList();
    final localSyncActive = localSync.any(
      (item) => item.status == core_proxy.SpaceSyncStatus.syncing,
    );
    final capsulePresentation = TopBarCapsuleResolver.resolve(
      TopBarActivitySnapshot(
        summary: _summary,
        loadingSummary: _loading,
        summaryFailed: _loadFailed,
        processingState: processingState,
        routeStatus: _bindingStatus,
        routeFailed: _routeFailed,
        topology: _topology,
        compacting: _compacting,
        recentCompactedSavedTokens: _recentCompactedSavedTokens,
        recentCompactCompleted: _recentCompactCompleted,
        switchingDeviceId: _switchingDeviceId,
        recentSwitchedDeviceName: _recentSwitchedDeviceName,
      ),
      l10n,
    );

    return Padding(
      padding: const EdgeInsetsDirectional.only(end: 2),
      child: Center(
        child: TopBarDynamicCapsule(
          key: _menuAnchorKey,
          presentation: capsulePresentation,
          isOpen: _isOpen,
          syncing: localSyncActive,
          onPressed: _toggleMenu,
        ),
      ),
    );
  }
}

/// Keeps the context popup within the same overlay as its primary chat pane.
class _ContextStatsPopupLayout extends SingleChildLayoutDelegate {
  /// Captures the anchor in overlay coordinates and its reading direction.
  _ContextStatsPopupLayout({required this.anchor, required this.direction});

  final Rect anchor;
  final TextDirection direction;

  /// Reserves the existing menu margin on every side of the owning overlay.
  @override
  BoxConstraints getConstraintsForChild(BoxConstraints constraints) =>
      BoxConstraints.loose(
        Size(
          math.max(0, constraints.maxWidth - 16),
          math.max(0, constraints.maxHeight - 16),
        ),
      );

  /// Aligns to the trailing edge and keeps the popup inside the visible pane.
  @override
  Offset getPositionForChild(Size size, Size childSize) {
    final left = direction == TextDirection.ltr
        ? anchor.right - childSize.width
        : anchor.left;
    return Offset(
      left.clamp(8.0, math.max(8.0, size.width - childSize.width - 8)),
      (anchor.bottom + 4).clamp(
        8.0,
        math.max(8.0, size.height - childSize.height - 8),
      ),
    );
  }

  /// Repositions after the anchor moves or the reading direction changes.
  @override
  bool shouldRelayout(covariant _ContextStatsPopupLayout oldDelegate) =>
      anchor != oldDelegate.anchor || direction != oldDelegate.direction;
}
