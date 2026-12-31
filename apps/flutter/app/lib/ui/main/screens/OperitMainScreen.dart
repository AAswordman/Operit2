import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/services.dart';
import 'package:flutter_miuix/miuix.dart';
import 'package:desktop_widgets/desktop_widgets.dart';
import 'package:operit_ui/operit_ui.dart' show ThemeUiEngineScope;

import '../../window/DesktopWindowChrome.dart';
import '../../common/device/DeviceSpaceState.dart';
import '../design/SoftwareDesignCatalog.dart';

import '../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../common/contributions/ChatSidebarTabHost.dart'
    show ChatSidebarPreparation, ChatSidebarPreparationScope;
import '../../../core/notifications/NotificationActivationService.dart';
import '../../../core/host/IncomingAttachmentService.dart';
import '../../../core/host/RuntimeFloatingWindowController.dart';
import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../features/chat/components/NewChatIntro.dart';
import '../../features/chat/viewmodel/ChatSelectionTransition.dart';
import '../components/AppContent.dart';
import '../components/DrawerConversationState.dart';
import '../components/SidebarChatCreation.dart';
import '../layout/NavigationLayoutMetrics.dart';
import '../layout/NavigationSidebarState.dart';
import '../layout/PhoneLayout.dart';
import '../MainLayoutController.dart';
import '../TopBarController.dart';
import '../layout/TabletLayout.dart';
import '../layout/SidebarDockController.dart';
import '../navigation/AppNavigationModels.dart';
import '../navigation/AppRouteCatalog.dart';
import '../navigation/ToolPkgCatalogChangeBus.dart';
import 'OperitScreens.dart';
import '../../features/packages/screens/ToolPkgUiLauncherScreen.dart';

/// Decides whether startup already has a conversation to show.
enum StartupConversationResolution { keep, create, openExisting }

/// Keeps a real selection, creates one when the list is empty, or opens one.
StartupConversationResolution resolveStartupConversation({
  required Iterable<String> historyIds,
  required String? currentChatId,
}) {
  final selected = currentChatId?.trim() ?? '';
  if (selected.isNotEmpty && historyIds.contains(selected)) {
    return StartupConversationResolution.keep;
  }
  if (historyIds.isEmpty) {
    return StartupConversationResolution.create;
  }
  return StartupConversationResolution.openExisting;
}

/// Chooses which conversation startup opens: an accumulated empty conversation
/// when one exists (newest first), otherwise the top of the sidebar order.
core_proxy.ChatHistoryListItem resolveStartupOpenTarget(
  List<core_proxy.ChatHistoryListItem> histories,
) => pickReusableEmptyChat(histories: histories) ?? histories.first;

class OperitMainScreen extends StatefulWidget {
  const OperitMainScreen({super.key});

  @override
  State<OperitMainScreen> createState() => _OperitMainScreenState();
}

class _OperitMainScreenState extends State<OperitMainScreen> {
  static const int _backPressedIntervalMs = 2000;
  static const GeneratedCoreProxyClients _clients = GeneratedCoreProxyClients(
    ProxyCoreRuntimeBridge(),
  );

  late AppNavigationModel _navigationModel;
  late final AppRouterState _routerState;
  late final SoftwareDesignCatalog _softwareDesignCatalog;
  late final TopBarController _topBarController;
  late final MainLayoutController _mainLayoutController;
  late final SidebarDockController _sidebarDockController;
  late final ChatSidebarPreparation _sidebarPreparation;
  List<core_proxy.ToolPkgUiRoute> _toolPkgUiRoutes =
      const <core_proxy.ToolPkgUiRoute>[];
  List<core_proxy.ToolPkgNavigationEntry> _toolPkgNavigationEntries =
      const <core_proxy.ToolPkgNavigationEntry>[];
  late final ValueNotifier<DrawerConversationState> _drawerConversationState;
  StreamSubscription<List<core_proxy.ChatHistoryListItem>>?
  _drawerHistoriesSubscription;
  StreamSubscription<String?>? _drawerCurrentChatSubscription;
  StreamSubscription<Map<String, String>>? _drawerActivitySubscription;
  late final _drawerSpace = DeviceSpaceState.of(_clients);
  late final _drawerActivity = DrawerChatActivity(
    (id) =>
        _clients.chatRuntimeHolderMain.nodeChatActivityFlow(targetNodeId: id),
    _publishDrawerActivity,
  );
  late final ValueNotifier<bool> _drawerOpenState;
  bool _isTabletSidebarExpanded = true;
  final NavigationSidebarState _navigationSidebarState =
      NavigationSidebarState();
  bool _isNavigatingBack = false;
  bool _requestedInitialToolPkgNavigationRefresh = false;
  StreamSubscription<void>? _toolPkgCatalogChangeSubscription;
  StreamSubscription<int>? _coreCatalogRevisionSubscription;
  int _backPressedTime = 0;

  /// Initializes navigation services and drawer data subscriptions.
  @override
  void initState() {
    super.initState();
    _topBarController = TopBarController();
    _mainLayoutController = MainLayoutController();
    _sidebarDockController = SidebarDockController();
    _sidebarPreparation = ChatSidebarPreparation(clients: _clients);
    _routerState = AppRouterState(AppRouteCatalog.initialEntry());
    _drawerConversationState = ValueNotifier<DrawerConversationState>(
      const DrawerConversationState(),
    );
    _drawerConversationState.addListener(_prepareSidebarData);
    _drawerOpenState = ValueNotifier<bool>(false);
    AppRouterGateway.install(handler: _navigateToRoute, reset: _resetToRoute);
    _softwareDesignCatalog = SoftwareDesignCatalog(
      router: _routerState,
      routes: () => _navigationModel.routes,
      navigate: _navigateToRoute,
    );
    NotificationActivationService.instance.installChatHandler(_activateChat);
    _toolPkgCatalogChangeSubscription = ToolPkgCatalogChangeBus.listen(() {
      if (mounted) {
        unawaited(_refreshToolPkgNavigationModel());
      }
    });
    _coreCatalogRevisionSubscription = _clients.application
        .extensionCatalogRevisionFlow()
        .distinct()
        .listen((_) {
          ToolPkgCatalogChangeBus.notifyCatalogChanged(reloadPluginCode: false);
        });
    unawaited(_loadSidebarDockPreferences());
    unawaited(_initializeDrawerData());
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (mounted) {
        IncomingAttachmentService.instance.installNavigation(
          _activateConversationRoute,
        );
        unawaited(_initializeDesktopWidgets());
      }
    });
  }

  /// Supplies application content and navigation callbacks to the unified widget plugin.
  Future<void> _initializeDesktopWidgets() async {
    try {
      await DesktopWidgets.setActionHandler(_handleDesktopWidgetAction);
      if (!mounted) return;
      await DesktopWidgets.setSnapshotRenderer((payload, size) async {
        final instanceId = payload['instanceId'] as String;
        final frame = await ToolPkgDesktopWidgetFrame.load(
          clients: _clients,
          definition: core_proxy.ToolPkgDesktopWidget.fromJson(
            (payload['definition'] as Map).cast<String, Object?>(),
          ),
          instanceId: instanceId,
          useEnglish: Localizations.localeOf(context).languageCode == 'en',
        );
        if (!mounted) throw StateError('The widget content owner is closed');
        final png = await DesktopWidgetRasterizer.render(
          context: context,
          size: size,
          child: frame.buildContent(
            clients: _clients,
            instanceId: instanceId,
            onOpenRoute: (package, route) async {
              await _handleDesktopWidgetAction(
                MethodCall('openDesktopWidgetRoute', {
                  'packageName': package,
                  'routeId': route,
                }),
              );
            },
          ),
        );
        return DesktopWidgetSnapshot(
          png: png,
          description: frame.definition.title,
          action: 'openDesktopWidgetRoute',
          actionArguments: {
            'packageName': frame.definition.containerPackageName,
            'routeId': frame.definition.routeId,
          },
        );
      });
    } catch (error) {
      if (!mounted) rethrow;
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(error.toString())));
    }
  }

  /// Resolves widget clicks through the existing route catalog and navigation gateway.
  Future<Object?> _handleDesktopWidgetAction(MethodCall call) async {
    try {
      if (call.method != 'openDesktopWidgetRoute') {
        throw UnsupportedError('Unknown widget action: ${call.method}');
      }
      if (!mounted) throw StateError('The widget navigation owner is closed');
      final args = (call.arguments as Map).cast<String, Object?>();
      final package = args['packageName'] as String;
      final route = args['routeId'] as String;
      await _refreshToolPkgNavigationModel();
      if (!mounted) throw StateError('The widget navigation owner is closed');
      final spec = _navigationModel.routesById[route];
      if (spec == null ||
          spec.ownerPackageName != package ||
          spec.runtime != RouteRuntime.toolPkgComposeDsl) {
        throw StateError('Widget route is not registered for $package: $route');
      }
      Navigator.of(context).popUntil((route) => route.isFirst);
      AppRouterGateway.navigate(routeId: route);
      return null;
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text(error.toString())));
      }
      rethrow;
    }
  }

  /// Prepares plugin-owned sidebar data even while the desktop drawer is closed.
  void _prepareSidebarData() {
    final state = _drawerConversationState.value;
    if (!state.loading && state.errorMessage == null) {
      unawaited(_sidebarPreparation.prepare(state.histories));
    }
  }

  /// Loads drawer data, opens a usable conversation, then subscribes to updates.
  Future<void> _initializeDrawerData() async {
    await _loadDrawerConversations();
    if (!mounted) {
      return;
    }
    await _ensureStartupConversation();
    if (!mounted) {
      return;
    }
    await _loadDrawerConversations();
    if (!mounted) {
      return;
    }
    _watchDrawerConversations();
  }

  /// Creates the default conversation when this identity has none.
  ///
  /// An empty selection leaves the composer in its initial loading state, so
  /// a fresh identity always opens one new chat before the first frame settles.
  Future<void> _ensureStartupConversation() async {
    final state = _drawerConversationState.value;
    if (state.errorMessage != null) {
      return;
    }
    final resolution = resolveStartupConversation(
      historyIds: state.histories.map((history) => history.id),
      currentChatId: state.currentChatId,
    );
    switch (resolution) {
      case StartupConversationResolution.keep:
        return;
      case StartupConversationResolution.create:
        newChatIntroArmed.value = true;
        try {
          await _clients.chatRuntimeHolderMain.createNewChat(
            setAsCurrentChat: true,
            sourceChatId: null,
            parentChatId: null,
            workspaceId: null,
            input: null,
          );
        } catch (error, stackTrace) {
          newChatIntroArmed.value = false;
          debugPrint(
            'Failed to create the startup conversation: $error\n$stackTrace',
          );
        }
        return;
      case StartupConversationResolution.openExisting:
        final target = resolveStartupOpenTarget(state.histories);
        try {
          await _clients.chatRuntimeHolderMain.switchChat(chatId: target.id);
        } catch (error, stackTrace) {
          debugPrint(
            'Failed to open the startup conversation: $error\n$stackTrace',
          );
        }
        return;
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _navigationModel = AppRouteCatalog.build(
      context,
      toolPkgUiRoutes: _toolPkgUiRoutes,
      toolPkgNavigationEntries: _toolPkgNavigationEntries,
    );
    AppRouteDiscoveryGateway.install(() => _navigationModel.routes);
    _softwareDesignCatalog.install();
    _synchronizeSidebarDock();
    if (!_requestedInitialToolPkgNavigationRefresh) {
      _requestedInitialToolPkgNavigationRefresh = true;
      _refreshToolPkgNavigationModel();
    }
  }

  @override
  void dispose() {
    _coreCatalogRevisionSubscription?.cancel();
    unawaited(DesktopWidgets.setActionHandler(null));
    unawaited(DesktopWidgets.setSnapshotRenderer(null));
    _softwareDesignCatalog.dispose();
    AppRouterGateway.clear();
    AppRouteDiscoveryGateway.clear();
    NotificationActivationService.instance.clearChatHandler();
    IncomingAttachmentService.instance.clearNavigation();
    _toolPkgCatalogChangeSubscription?.cancel();
    _drawerHistoriesSubscription?.cancel();
    _drawerCurrentChatSubscription?.cancel();
    _drawerActivitySubscription?.cancel();
    if (_drawerActivitySubscription != null) {
      _drawerSpace.removeListener(_updateDrawerPeers);
      _drawerSpace.detach();
      _drawerActivity.dispose();
    }
    _drawerConversationState.removeListener(_prepareSidebarData);
    _sidebarPreparation.dispose();
    _drawerConversationState.dispose();
    _drawerOpenState.dispose();
    _routerState.dispose();
    _topBarController.dispose();
    _mainLayoutController.dispose();
    _sidebarDockController.dispose();
    super.dispose();
  }

  void _navigateToRoute(
    String routeId,
    Map<String, Object?> args,
    RouteEntrySource source,
  ) {
    final routeSpec = _navigationModel.routesById[routeId];
    if (routeSpec == null) {
      throw StateError('Unknown routeId: $routeId');
    }
    // Rejects arguments the route cannot show before the router moves.
    AppRouteCatalog.resolveScreen(
      _navigationModel,
      RouteEntry(routeId: routeId, args: args, source: source),
    );
    _isNavigatingBack = false;
    _moveRouter(
      () => _routerState.navigate(
        routeId: routeId,
        args: args,
        source: source,
        routeSpec: routeSpec,
      ),
    );
  }

  void _resetToRoute(
    String routeId,
    Map<String, Object?> args,
    RouteEntrySource source,
  ) {
    if (!_navigationModel.routesById.containsKey(routeId)) {
      throw StateError('Unknown routeId: $routeId');
    }
    final entry = RouteEntry(routeId: routeId, args: args, source: source);
    // Rejects arguments the route cannot show before the router moves.
    AppRouteCatalog.resolveScreen(_navigationModel, entry);
    _isNavigatingBack = false;
    _moveRouter(() => _routerState.resetTo(entry));
  }

  /// Moves the router, then resets the chrome pages own (the top bar content
  /// and the layout attachment) only if another page is now on screen.
  ///
  /// A navigation can land on the page already shown: one cached page serves
  /// several routes and arguments, and the router reuses an identical current
  /// entry. That page stays mounted and current, so it never claims its chrome
  /// again; clearing it would leave the top bar empty.
  void _moveRouter(VoidCallback move) {
    final previousPage = _currentPageKey();
    move();
    if (_currentPageKey() != previousPage) {
      _topBarController.clear();
      _mainLayoutController.clear();
    }
  }

  String _currentPageKey() {
    final entry = _routerState.currentEntry;
    return AppRouteCatalog.resolveScreen(
      _navigationModel,
      entry,
    ).pageKey(entry);
  }

  Future<void> _refreshToolPkgNavigationModel() async {
    final useEnglish = _useEnglishForToolPkgText(context);
    final packageManager = _clients.application.packageManager();
    final results = await Future.wait<Object>(<Future<Object>>[
      packageManager.getToolPkgUiRoutes(
        runtime: 'compose_dsl',
        useEnglish: useEnglish,
      ),
      packageManager.getToolPkgNavigationEntries(useEnglish: useEnglish),
    ]);
    if (!mounted) {
      return;
    }
    setState(() {
      _toolPkgUiRoutes = results[0] as List<core_proxy.ToolPkgUiRoute>;
      _toolPkgNavigationEntries =
          results[1] as List<core_proxy.ToolPkgNavigationEntry>;
      final nextModel = AppRouteCatalog.build(
        context,
        toolPkgUiRoutes: _toolPkgUiRoutes,
        toolPkgNavigationEntries: _toolPkgNavigationEntries,
      );
      // Resolve the outgoing page against its catalog before retiring routes.
      _moveRouter(() {
        _navigationModel = nextModel;
        _routerState.reconcileRoutes(nextModel, AppRouteCatalog.initialEntry);
      });
      AppRouteDiscoveryGateway.install(() => _navigationModel.routes);
      _synchronizeSidebarDock();
    });
  }

  /// Synchronizes dock placement with the current navigation catalog.
  void _synchronizeSidebarDock() {
    _sidebarDockController.synchronize(
      pluginEntries: _navigationModel.navigationEntries
          .where(
            (entry) => entry.surface == NavigationSurface.mainSidebarPlugins,
          )
          .toList(growable: false),
      routesById: _navigationModel.routesById,
    );
  }

  /// Loads the persisted sidebar dock layout through the Flutter preference layer.
  Future<void> _loadSidebarDockPreferences() async {
    try {
      await _sidebarDockController.loadPreferences();
    } catch (error, stackTrace) {
      FlutterError.reportError(
        FlutterErrorDetails(
          exception: error,
          stack: stackTrace,
          library: 'sidebar dock persistence',
          context: ErrorDescription('while loading sidebar dock layout'),
        ),
      );
    }
  }

  /// Reconciles watches against the current device space membership.
  void _updateDrawerPeers() {
    _drawerActivity.updatePeers({
      for (final device in _drawerSpace.otherDevices)
        if (device.online) device.deviceId,
    });
  }

  /// Updates only the live markers, preserving history and selection.
  void _publishDrawerActivity(
    Set<String> ids,
    Map<String, DrawerAttention> attention,
  ) {
    final state = _drawerConversationState.value;
    if (setEquals(state.activeStreamingChatIds, ids) &&
        mapEquals(state.attention, attention))
      return;
    _drawerConversationState.value = DrawerConversationState(
      histories: state.histories,
      activeStreamingChatIds: ids,
      attention: attention,
      currentChatId: state.currentChatId,
      errorMessage: state.errorMessage,
      loading: state.loading,
    );
  }

  /// Loads only canonical conversations and generic runtime selection state.
  Future<void> _loadDrawerConversations() async {
    final currentState = _drawerConversationState.value;
    _drawerConversationState.value = DrawerConversationState(
      histories: currentState.histories,
      activeStreamingChatIds: currentState.activeStreamingChatIds,
      attention: currentState.attention,
      currentChatId: currentState.currentChatId,
      loading: true,
    );
    try {
      final results = await Future.wait<Object?>(<Future<Object?>>[
        _clients.chatRuntimeHolderMain.chatHistoryListItemsFlow().first,
        _clients.chatRuntimeHolderMain.currentChatIdFlow().first,
      ]);
      final histories = results[0] as List<core_proxy.ChatHistoryListItem>;
      final currentChatId = results[1] as String?;
      if (!mounted) {
        return;
      }
      _drawerConversationState.value = DrawerConversationState(
        histories: List<core_proxy.ChatHistoryListItem>.unmodifiable(histories),
        activeStreamingChatIds: currentState.activeStreamingChatIds,
        attention: currentState.attention,
        currentChatId: currentChatId,
        loading: false,
      );
    } catch (error, stackTrace) {
      debugPrint('Failed to load drawer conversations: $error\n$stackTrace');
      if (!mounted) {
        return;
      }
      final state = _drawerConversationState.value;
      _drawerConversationState.value = DrawerConversationState(
        histories: state.histories,
        activeStreamingChatIds: state.activeStreamingChatIds,
        attention: state.attention,
        currentChatId: state.currentChatId,
        errorMessage: error.toString(),
        loading: false,
      );
    }
  }

  void _watchDrawerConversations() {
    _drawerHistoriesSubscription?.cancel();
    _drawerHistoriesSubscription = _clients.chatRuntimeHolderMain
        .chatHistoryListItemsFlow()
        .listen(
          (histories) {
            if (!mounted) {
              return;
            }
            final state = _drawerConversationState.value;
            _drawerConversationState.value = DrawerConversationState(
              histories: List<core_proxy.ChatHistoryListItem>.unmodifiable(
                histories,
              ),
              activeStreamingChatIds: state.activeStreamingChatIds,
              attention: state.attention,
              currentChatId: state.currentChatId,
              loading: false,
            );
          },
          onError: (Object error, StackTrace stackTrace) {
            debugPrint(
              'Failed to watch drawer conversations: $error\n$stackTrace',
            );
            if (!mounted) {
              return;
            }
            final state = _drawerConversationState.value;
            _drawerConversationState.value = DrawerConversationState(
              histories: state.histories,
              activeStreamingChatIds: state.activeStreamingChatIds,
              attention: state.attention,
              currentChatId: state.currentChatId,
              errorMessage: error.toString(),
              loading: false,
            );
          },
        );

    _drawerCurrentChatSubscription?.cancel();
    _drawerCurrentChatSubscription = _clients.chatRuntimeHolderMain
        .currentChatIdFlow()
        .listen(
          (chatId) {
            if (!mounted) {
              return;
            }
            final state = _drawerConversationState.value;
            _drawerConversationState.value = DrawerConversationState(
              histories: state.histories,
              activeStreamingChatIds: state.activeStreamingChatIds,
              attention: state.attention,
              currentChatId: chatId,
              errorMessage: state.errorMessage,
              loading: state.loading,
            );
          },
          onError: (Object error, StackTrace stackTrace) {
            debugPrint(
              'Failed to watch drawer current chat id: $error\n$stackTrace',
            );
            if (!mounted) {
              return;
            }
            final state = _drawerConversationState.value;
            _drawerConversationState.value = DrawerConversationState(
              histories: state.histories,
              activeStreamingChatIds: state.activeStreamingChatIds,
              attention: state.attention,
              currentChatId: state.currentChatId,
              errorMessage: error.toString(),
              loading: state.loading,
            );
          },
        );

    _drawerSpace.addListener(_updateDrawerPeers);
    _drawerSpace.attach();
    _updateDrawerPeers();
    _drawerActivitySubscription = _clients.chatRuntimeHolderMain
        .nodeChatActivityFlow(targetNodeId: null)
        .listen(
          _drawerActivity.updateLocal,
          onError: (Object error, StackTrace stackTrace) {
            debugPrint(
              'Failed to watch drawer active chat ids: $error\n$stackTrace',
            );
            if (!mounted) {
              return;
            }
            final state = _drawerConversationState.value;
            _drawerConversationState.value = DrawerConversationState(
              histories: state.histories,
              activeStreamingChatIds: state.activeStreamingChatIds,
              attention: state.attention,
              currentChatId: state.currentChatId,
              errorMessage: error.toString(),
              loading: state.loading,
            );
          },
        );
  }

  /// Closes the drawer while retaining an already selected page and its session.
  void _navigateToNavigationEntry(NavigationEntrySpec entry) {
    final action = entry.action;
    if (action != null) {
      final ownerPackageName = entry.ownerPackageName;
      if (ownerPackageName == null) {
        return;
      }
      unawaited(
        _runToolPkgNavigationEntryAction(
          entry: entry,
          action: action,
          ownerPackageName: ownerPackageName,
        ),
      );
      return;
    }
    _drawerOpenState.value = false;
    final currentRouteEntry = _routerState.currentEntry;
    if (currentRouteEntry.routeId == entry.routeId &&
        mapEquals(currentRouteEntry.args, entry.routeArgs)) {
      return;
    }
    _isNavigatingBack = false;
    _resetToRoute(entry.routeId, entry.routeArgs, RouteEntrySource.drawer);
  }

  Future<void> _runToolPkgNavigationEntryAction({
    required NavigationEntrySpec entry,
    required NavigationEntryActionSpec action,
    required String ownerPackageName,
  }) async {
    try {
      await _clients.application
          .packageManager()
          .runToolPkgNavigationEntryAction(
            containerPackageName: ownerPackageName,
            entryId: entry.entryId,
            functionName: action.functionName,
            inlineFunctionSource: action.functionSource,
            eventPayload: <String, Object?>{
              'entryId': entry.entryId,
              'routeId': entry.routeId,
              'surface': _toolPkgNavigationSurfaceName(entry.surface),
              'title': entry.title,
              'description': entry.description,
            },
          );
      if (entry.surface == NavigationSurface.systemAssistant &&
          RuntimeFloatingWindowController.hasVisibleSystemWindow(
            ownerPackageName,
          )) {
        await NotificationActivationService.instance.assistantOverlayShown();
      }
    } catch (error, stackTrace) {
      debugPrint(
        'ToolPkg navigation action failed: entryId=${entry.entryId}, '
        'package=$ownerPackageName, error=$error\n$stackTrace',
      );
    }
  }

  void _activateConversationRoute() {
    final entry = _navigationModel.navigationEntriesById['main.ai_chat'];
    if (entry == null) {
      throw StateError('Unknown navigation entry: main.ai_chat');
    }
    _drawerOpenState.value = false;
    _isNavigatingBack = false;
    if (_routerState.currentEntry.routeId == entry.routeId) {
      return;
    }
    _resetToRoute(entry.routeId, <String, Object?>{
      'conversationActivatedAt': DateTime.now().microsecondsSinceEpoch,
    }, RouteEntrySource.drawer);
  }

  /// Reveals the current conversation for assist requests or selects the notified chat.
  Future<void> _activateChat(String? chatId) async {
    if (chatId == null) {
      _activateConversationRoute();
      // A cold start can deliver the gesture before the initial plugin catalog.
      await _refreshToolPkgNavigationModel();
      if (!mounted) return;
      final assistant = _navigationModel.navigationEntries
          .where((entry) => entry.surface == NavigationSurface.systemAssistant)
          .firstOrNull;
      if (assistant != null) _navigateToNavigationEntry(assistant);
      return;
    }
    ChatSelectionTransition.begin(chatId);
    _activateConversationRoute();
    if (!mounted) {
      return;
    }
    try {
      await _clients.chatRuntimeHolderMain.switchChat(chatId: chatId);
    } catch (_) {
      ChatSelectionTransition.complete(chatId);
      rethrow;
    }
  }

  void _goBack() {
    _isNavigatingBack = true;
    _moveRouter(_routerState.pop);
  }

  void _resetToConversationFromBack() {
    final entry = _navigationModel.navigationEntriesById['main.ai_chat'];
    if (entry == null) {
      throw StateError('Unknown navigation entry: main.ai_chat');
    }
    _isNavigatingBack = true;
    _moveRouter(
      () => _routerState.resetTo(
        RouteEntry(
          routeId: entry.routeId,
          args: <String, Object?>{
            'conversationActivatedAt': DateTime.now().microsecondsSinceEpoch,
          },
          source: RouteEntrySource.defaultSource,
        ),
      ),
    );
  }

  /// Terminates the Android process after the exit gesture is confirmed.
  void _handleExitBackPress() {
    final currentTime = DateTime.now().millisecondsSinceEpoch;
    if (currentTime - _backPressedTime > _backPressedIntervalMs) {
      _backPressedTime = currentTime;
      final messenger = ScaffoldMessenger.of(context);
      messenger.hideCurrentSnackBar();
      messenger.showSnackBar(
        SnackBar(
          content: Text(context.l10n.uiOperitMainScreenContent),
          duration: Duration(milliseconds: _backPressedIntervalMs),
          behavior: SnackBarBehavior.floating,
        ),
      );
    } else {
      const MethodChannel(
        'operit/runtime',
      ).invokeMethod<void>('terminateApplication');
    }
  }

  /// Dismisses visible shell surfaces before navigating or confirming exit.
  void _handleSystemBack(OperitScreen currentScreen) {
    if (_drawerOpenState.value) {
      _drawerOpenState.value = false;
      return;
    }
    if (_mainLayoutController.handleBack()) {
      return;
    }
    if (_routerState.canPop) {
      _goBack();
      return;
    }
    if (currentScreen is! AiChatScreenRoute) {
      _resetToConversationFromBack();
      return;
    }
    _handleExitBackPress();
  }

  @override
  Widget build(BuildContext context) {
    return AnimatedBuilder(
      animation: Listenable.merge(<Listenable>[
        _routerState,
        _sidebarDockController,
      ]),
      builder: (context, _) {
        final currentRouteEntry = _routerState.currentEntry;
        final currentScreen = AppRouteCatalog.resolveScreen(
          _navigationModel,
          currentRouteEntry,
        );
        final pluginSidebarEntries = _sidebarDockController.primaryEntries;
        final appBarEntries = _navigationModel.navigationEntries
            .where((entry) => entry.surface == NavigationSurface.appBar)
            .toList(growable: false);
        final currentRouteTitle =
            _navigationModel.routesById[currentRouteEntry.routeId]!.title ??
            currentScreen.title ??
            '';
        final screenSize = MediaQuery.sizeOf(context);
        final useTabletLayout = useTabletLayoutForWidth(screenSize.width);
        final content = Stack(
          children: <Widget>[
            AppContent(
              routerState: _routerState,
              currentScreen: currentScreen,
              currentRouteEntry: currentRouteEntry,
              currentRouteTitle: currentRouteTitle,
              useTabletLayout: useTabletLayout,
              isTabletSidebarExpanded: _isTabletSidebarExpanded,
              canGoBack: _routerState.canPop,
              enableNavigationAnimation: true,
              isNavigatingBack: _isNavigatingBack,
              topBarController: _topBarController,
              appBarEntries: appBarEntries,
              onGoBack: _goBack,
              onNavigationButtonPressed: () {
                if (useTabletLayout) {
                  setState(() {
                    _isTabletSidebarExpanded = !_isTabletSidebarExpanded;
                  });
                } else {
                  _drawerOpenState.value = true;
                }
              },
              onAppBarEntrySelected: _navigateToNavigationEntry,
            ),
          ],
        );

        return ChatSidebarPreparationScope(
          preparation: _sidebarPreparation,
          child: SidebarDockScope(
            controller: _sidebarDockController,
            child: MainLayoutScope(
              controller: _mainLayoutController,
              child: TopBarScope(
                controller: _topBarController,
                child: ListenableBuilder(
                  listenable: Listenable.merge(<Listenable>[
                    _drawerOpenState,
                    _mainLayoutController,
                  ]),
                  child: Builder(
                    builder: (shellContext) {
                      final layoutBody = useTabletLayout
                          ? TabletLayout(
                              sidebarState: _navigationSidebarState,
                              content: content,
                              navigationEntries:
                                  _navigationModel.navigationEntries,
                              pluginSidebarEntries: pluginSidebarEntries,
                              selectedRouteId: currentRouteEntry.routeId,
                              drawerConversationState: _drawerConversationState,
                              isTabletSidebarExpanded: _isTabletSidebarExpanded,
                              collapsedTabletSidebarWidth: 56,
                              onNavigationEntrySelected:
                                  _navigateToNavigationEntry,
                              onConversationActivated:
                                  _activateConversationRoute,
                              onExpandSidebar: () {
                                setState(() => _isTabletSidebarExpanded = true);
                              },
                              onCollapseSidebar: () {
                                setState(() {
                                  _isTabletSidebarExpanded = false;
                                });
                              },
                            )
                          : DesktopContentPanel(
                              child: PhoneLayout(
                                content: content,
                                navigationEntries:
                                    _navigationModel.navigationEntries,
                                pluginSidebarEntries: pluginSidebarEntries,
                                selectedRouteId: currentRouteEntry.routeId,
                                drawerConversationState:
                                    _drawerConversationState,
                                drawerWidth: screenSize.width * 0.75,
                                drawerOpenState: _drawerOpenState,
                                enableNavigationAnimation: true,
                                onOpenDrawer: () {
                                  _drawerOpenState.value = true;
                                },
                                onCloseDrawer: () {
                                  _drawerOpenState.value = false;
                                },
                                onNavigationEntrySelected:
                                    _navigateToNavigationEntry,
                                onConversationActivated:
                                    _activateConversationRoute,
                              ),
                            );
                      if (!ThemeUiEngineScope.isMiuixOf(shellContext)) {
                        // Chat keeps painting behind translucent keyboards and
                        // lifts only its composer. Other routes retain Scaffold
                        // resizing through the Material engine.
                        return Scaffold(
                          resizeToAvoidBottomInset:
                              !currentScreen.handlesBottomSafeArea,
                          body: layoutBody,
                        );
                      }
                      // Material Scaffold remains only as a transparent
                      // ScaffoldMessenger host for snackbars. The Miuix engine
                      // owns the complete shell, insets and background.
                      return Scaffold(
                        backgroundColor: Colors.transparent,
                        resizeToAvoidBottomInset: false,
                        body: MiuixScaffold(
                          containerColor: Colors.transparent,
                          contentWindowInsets: EdgeInsets.zero,
                          content: (_) => Builder(
                            builder: (context) {
                              final viewInsets = MediaQuery.viewInsetsOf(
                                context,
                              );
                              final handlesBottomSafeArea =
                                  currentScreen.handlesBottomSafeArea;
                              final bottomInset = handlesBottomSafeArea
                                  ? 0.0
                                  : viewInsets.bottom;
                              // Keep the retained page stack mounted when moving
                              // between chat and screens that consume the IME.
                              return MediaQuery.removeViewInsets(
                                context: context,
                                removeBottom: !handlesBottomSafeArea,
                                child: Padding(
                                  padding: EdgeInsets.only(bottom: bottomInset),
                                  child: layoutBody,
                                ),
                              );
                            },
                          ),
                        ),
                      );
                    },
                  ),
                  builder: (context, child) {
                    final phoneDrawerOpen =
                        !useTabletLayout && _drawerOpenState.value;
                    return PopScope(
                      canPop:
                          defaultTargetPlatform != TargetPlatform.android &&
                          !phoneDrawerOpen &&
                          !_mainLayoutController.hasBackAction &&
                          !_routerState.canPop,
                      onPopInvokedWithResult: (didPop, result) {
                        if (didPop) {
                          return;
                        }
                        _handleSystemBack(currentScreen);
                      },
                      child: child!,
                    );
                  },
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}

bool _useEnglishForToolPkgText(BuildContext context) {
  return Localizations.localeOf(context).languageCode.toLowerCase() != 'zh';
}

String _toolPkgNavigationSurfaceName(NavigationSurface surface) {
  return switch (surface) {
    NavigationSurface.mainSidebarAi => 'main_sidebar_ai',
    NavigationSurface.mainSidebarTools => 'main_sidebar_tools',
    NavigationSurface.mainSidebarPlugins => 'main_sidebar_plugins',
    NavigationSurface.mainSidebarSystem => 'main_sidebar_system',
    NavigationSurface.toolbox => 'toolbox',
    NavigationSurface.appBar => 'app_bar',
    NavigationSurface.systemAssistant => 'system_assistant',
  };
}
