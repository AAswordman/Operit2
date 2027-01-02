// ignore_for_file: file_names

import 'dart:async';
import '../../../../core/compose/compose_program_buffer.dart' as compose_buffer;
import 'package:operit2/core/runtime/RuntimeFileBytes.dart';
import 'package:operit2/ui/common/ImageSource.dart';
import '../../../window/FloatingWindowScope.dart';
import '../../../window/MediaStage.dart';
import '../../../../core/application/PluginHotReload.dart';
import '../../../../l10n/AppLocalization.dart';
import '../../../main/navigation/ToolPkgCodeUpdateRegistry.dart';
import 'dart:math' as math;

import 'package:flutter/foundation.dart'
    show listEquals, debugPrintSynchronously;
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart'
    show
        OperitFontWeight,
        operitDesignBridgeEnabled,
        OperitDesignSource,
        ThemeSidebarButtonSurface;
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_svg/flutter_svg.dart';
import '../../../common/components/PageActivityMixin.dart';
import '../../../../core/link/CoreLinkProtocol.dart';
import '../../../../core/logging/ClientLogger.dart';
import '../../../../core/theme/PluginThemeSnapshot.dart';

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../../common/components/AdaptiveSidePanel.dart';
import '../../../common/contributions/PluginWorkspacePresentation.dart';
import '../../chat/components/WorkspaceShell.dart';
import '../../../theme/OperitGlassSurface.dart';
import '../../../main/components/NavigationDrawerAppearance.dart';
import '../../../common/components/M3LoadingIndicator.dart';
import '../../../common/icons/MaterialIconNameResolver.dart';
import '../../../common/markdown/StreamMarkdownRenderer.dart';
import '../../../main/navigation/AppNavigationModels.dart';
import '../../chat/screens/AIChatScreen.dart';
import '../utils/PackageDisplayUtils.dart';
import 'ToolPkgComposeDslWebView.dart';
import 'compose_dsl/fill_layout.dart';
import 'compose_dsl/automation_cursor.dart';
import 'compose_dsl/glow_border.dart';
import 'package:operit2/ui/common/code_editor/CodeEditor.dart';
import 'package:operit2/ui/common/code_editor/CodeEditorText.dart';
import 'compose_dsl/lazy_viewport.dart';
import 'compose_dsl/action_scheduler.dart';
import 'compose_dsl/execution_owner.dart';
import '../../../common/components/SwipeActions.dart';

part 'compose_dsl/compose_host.dart';
part 'compose_dsl/dialog_host.dart';
part 'compose_dsl/dropdown_menu.dart';
part 'compose_dsl/lazy_list.dart';
part 'compose_dsl/gesture_region.dart';
part 'compose_dsl/text_field.dart';
part 'compose_dsl/canvas_painter.dart';
part 'compose_dsl/size_reporting.dart';
part 'compose_dsl/render_models.dart';
part 'compose_dsl/program_store.dart';
part 'compose_dsl/program_executor.dart';
part 'compose_dsl/program_host.dart';
part 'compose_dsl/modifiers.dart';
part 'compose_dsl/value_parsers.dart';
part 'compose_dsl/renderer.dart';
part 'compose_dsl/sliver_content.dart';
part 'compose_dsl/toolpkg_ui_content.dart';
part 'compose_dsl/hover_region.dart';
part 'compose_dsl/drag_drop.dart';
part 'compose_dsl/box_layout.dart';
part 'compose_dsl/flex_layout.dart';
part 'compose_dsl/desktop_widget.dart';
part 'compose_dsl/material_controls.dart';
part 'compose_dsl/selection_controls.dart';
part 'compose_dsl/navigation_nodes.dart';
part 'compose_dsl/interactive_nodes.dart';
part 'compose_dsl/renderer_slots.dart';
part 'compose_dsl/image.dart';
part 'compose_dsl/pager.dart';
part 'compose_dsl/presentation_nodes.dart';

/// Allows a secondary surface to drain its session before destroying its engine.
class ToolPkgUiSessionController {
  Future<void> Function()? _close;
  Future<void> close() async {
    await _close?.call();
  }
}

class ToolPkgUiLauncherScreen extends StatefulWidget {
  /// Creates a routable or embedded screen using the existing Compose host.
  const ToolPkgUiLauncherScreen({
    super.key,
    required this.clients,
    required this.plugin,
    this.initialRouteId,
    this.sessionController,
    this.embeddedScreenPath,
    this.showLauncherChrome = true,
    this.showLoadingIndicator = true,
    this.contentBuilder = _buildToolPkgUiBody,
    this.dialogTitle,
    this.initialState = const <String, Object?>{},
    this.initialMemo = const <String, Object?>{},
    this.initialModuleSpec,
    this.onActionResult,
    this.dismissOnExternalNavigation = false,
  });

  final GeneratedCoreProxyClients clients;
  final core_proxy.ToolPkgContainerRuntime plugin;
  final String? initialRouteId;

  /// Identifies an embedded script independently of plugin-provided module metadata.
  final String? embeddedScreenPath;
  final bool showLauncherChrome;
  final bool showLoadingIndicator;
  final ToolPkgUiSessionController? sessionController;

  /// Places session-owned content into the embedding surface.
  final ToolPkgUiContentBuilder contentBuilder;

  /// Embeds the screen in the modal route owned by its caller.
  final String? dialogTitle;
  final Map<String, Object?> initialState;
  final Map<String, Object?> initialMemo;
  final Map<String, Object?>? initialModuleSpec;

  /// Delivers completed plugin actions to the owner of an embedded surface.
  final ValueChanged<Object?>? onActionResult;

  /// Closes a package manager overlay after a destination opens in the shell.
  final bool dismissOnExternalNavigation;

  /// Creates the state that owns the plugin execution and render lifecycle.
  @override
  State<ToolPkgUiLauncherScreen> createState() =>
      _ToolPkgUiLauncherScreenState();
}

/// Logs loading stages only when plugin UI profiling is explicitly enabled.
/// Frame completion is a Flutter tree measurement, not a GPU presentation timestamp.
class _ToolPkgUiLoadTiming {
  /// Starts the optional profiling clock for one UI load.
  _ToolPkgUiLoadTiming(
    this.label, {
    bool firstLoad = false,
    int? queueWaitMicros,
    int? startedAfterMicros,
  }) : _watch = const bool.fromEnvironment('OPERIT_PROFILE_PLUGIN_UI')
           ? (Stopwatch()..start())
           : null {
    if (_watch != null && queueWaitMicros != null) {
      ClientLogger.v(
        'event=compose_load_begin $label firstLoad=$firstLoad '
        'queueMs=${(queueWaitMicros / 1000).toStringAsFixed(3)} '
        'startedAfterMs=${(startedAfterMicros! / 1000).toStringAsFixed(3)}',
        tag: 'ToolPkgUiLauncher',
        verboseLevel: VerboseLevel.level4,
      );
    }
  }

  final String label;
  final Stopwatch? _watch;
  int _previousMicros = 0;

  /// Measures each operation independently when loading stages overlap.
  Future<T> measure<T>(String stage, Future<T> Function() operation) async {
    final startedMicros = _watch?.elapsedMicroseconds;
    final result = await operation();
    mark(stage, startedMicros: startedMicros);
    return result;
  }

  /// Records a loading stage while plugin UI profiling is enabled.
  void mark(String stage, {int? startedMicros}) {
    final watch = _watch;
    if (watch == null) return;
    final elapsed = watch.elapsedMicroseconds;
    ClientLogger.v(
      'event=compose_load_stage $label stage=$stage '
      'stepMs=${((elapsed - (startedMicros ?? _previousMicros)) / 1000).toStringAsFixed(1)} '
      'totalMs=${(elapsed / 1000).toStringAsFixed(1)}',
      tag: 'ToolPkgUiLauncher',
      verboseLevel: VerboseLevel.level4,
    );
    _previousMicros = elapsed;
  }
}

class _ToolPkgUiLauncherScreenState extends State<ToolPkgUiLauncherScreen> {
  static const String _logTag = 'ToolPkgUiLauncher';

  late final String _executionOwnerId = ComposeDslExecutionOwner.allocate();
  late final String _selectedRouteId = _initialRouteId();
  _ComposeDslRenderResult? _renderResult;
  String? _scriptScreenPath;
  ({
    String uiModuleId,
    String? embeddedScreenPath,
    String script,
    String? screenPath,
  })?
  _composeScript;
  ({String contextKey, String containerPackageName})? _activeExecutionContext;
  bool _loading = true;
  bool _loadedInitialRoute = false;
  int _routeLoadGeneration = 0;
  int _actionOwnerGeneration = 0;
  String _currentLanguageTag = 'en';
  ColorScheme? _themeScheme;
  String? _error;
  bool _runtimeEngineInvalidated = false;
  bool _bannerReloading = false;
  ToolPkgCodeUpdateRegistry? _codeUpdateRegistry;
  VoidCallback? _codeReloadHandlerDisposer;
  String? _bannerReloadError;
  final _actionScheduler = ComposeDslActionScheduler();
  Future<void>? _renderTail;
  Future<void> _reloadTail = Future<void>.value();
  Future<void> _navigationTail = Future<void>.value();
  int _reloadGeneration = 0;
  bool _reloading = false;
  final _ComposeProgramStore _programStore = _ComposeProgramStore();
  final Map<String, _ComposeDslPendingCommand> _composePending = {};
  String? _composeSessionId;
  Object? _composeSessionError;
  StackTrace? _composeSessionErrorStack;
  bool _composeHasRendered = false;
  final _firstTreeWatch = Stopwatch();
  bool _firstTreeFrameReported = false;
  bool _firstTreeFrameScheduled = false;
  StreamController<core_proxy.ToolPkgComposeDslCommand>? _composeCommands;
  StreamSubscription<core_proxy.ToolPkgComposeDslEvent>? _composeUpdates;
  Future<void>? _composeSubmission;
  int _nextComposeRequestId = 0;

  GeneratedApplicationPackageManagerCoreProxy get _packageManager =>
      widget.clients.application.packageManager();

  /// Registers the screen lifecycle and starts explicitly requested UI profiling.
  @override
  void initState() {
    super.initState();
    if (const bool.fromEnvironment('OPERIT_PROFILE_PLUGIN_UI')) {
      _firstTreeWatch.start();
    }
    widget.sessionController?._close = _closeSession;
    ComposeDslWebViewHostRegistry.ensureHostInteractionRegistered();
    PluginHotReload.revision.addListener(_onPluginHotReload);
  }

  /// Updates an embedded XML screen without destroying its tree or JS context.
  @override
  void didUpdateWidget(covariant ToolPkgUiLauncherScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (!_reloading &&
        (!_composeInputEquals(oldWidget.initialState, widget.initialState) ||
            !_composeInputEquals(oldWidget.initialMemo, widget.initialMemo) ||
            (widget.embeddedScreenPath == null &&
                !_composeInputEquals(
                  oldWidget.initialModuleSpec,
                  widget.initialModuleSpec,
                )))) {
      unawaited(_loadRoute(updateInputs: true));
    }
  }

  /// Recreates the page-owned Compose session after Flutter hot reload.
  @override
  void reassemble() {
    super.reassemble();
    unawaited(_reloadDevelopmentPackage().catchError((Object _) {}));
  }

  /// Listener adapter for notifications that surface errors via [_error].
  void _onPluginHotReload() {
    unawaited(_reloadDevelopmentPackage().catchError((Object _) {}));
  }

  /// Retires old request ownership before either stream closes during a reload.
  Future<void> _reloadDevelopmentPackage() {
    if (!mounted) return Future<void>.value();
    final generation = ++_reloadGeneration;
    _routeLoadGeneration++;
    _actionOwnerGeneration++;
    _reloading = true;
    _failComposeCommands(StateError('Compose session reloading'));
    setState(() {
      _renderResult = null;
      _loading = true;
      _error = null;
    });
    // Attach synchronously to _reloadTail so callers awaiting the returned
    // Future always await THIS reload, never a previously completed tail.
    // Coalesce notifications in the same frame via a post-frame gate, and never
    // overlap an old engine's release with acquiring its replacement.
    final completer = Completer<void>();
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _reloadTail = _reloadTail
          .then((_) async {
            if (!mounted || generation != _reloadGeneration) {
              throw const _ReloadSupersededException();
            }
            await _renderTail;
            if (!mounted || generation != _reloadGeneration) {
              throw const _ReloadSupersededException();
            }
            final executionContext = _activeExecutionContext;
            _activeExecutionContext = null;
            if (executionContext != null) {
              await _releaseExecutionContext(executionContext);
            }
            if (!mounted || generation != _reloadGeneration) {
              throw const _ReloadSupersededException();
            }
            _reloading = false;
            await _loadRoute();
            if (!mounted || generation != _reloadGeneration) {
              throw const _ReloadSupersededException();
            }
            // _loadRoute catches render/acquire errors into _error; surface
            // them to Future callers (registry handlers) as real failures.
            if (_error != null) {
              throw StateError(_error!);
            }
          })
          .then<void>(
            (_) {
              if (!completer.isCompleted) completer.complete();
            },
            onError: (Object error, StackTrace stackTrace) {
              if (error is! _ReloadSupersededException &&
                  mounted &&
                  generation == _reloadGeneration) {
                _reloading = false;
                _printComposeError('reload', error, stackTrace);
                setState(() {
                  _noteRuntimeInvalidatedIfNeeded(error);
                  _error = error.toString();
                  _loading = false;
                });
              }
              if (!completer.isCompleted) {
                completer.completeError(error, stackTrace);
              }
            },
          )
          .catchError((_) {});
    });
    return completer.future;
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final registry = ToolPkgCodeUpdateScope.of(context);
    if (!identical(registry, _codeUpdateRegistry)) {
      _codeReloadHandlerDisposer?.call();
      _codeUpdateRegistry = registry;
      _codeReloadHandlerDisposer = registry.registerReloadHandler(
        widget.plugin.packageName,
        _reloadDevelopmentPackage,
      );
    }
    final scheme = Theme.of(context).colorScheme;
    final themeChanged = _themeScheme != scheme;
    _themeScheme = scheme;
    final languageTag = _resolveCurrentLanguage();
    final shouldLoadRoute =
        !_loadedInitialRoute || languageTag != _currentLanguageTag;
    _currentLanguageTag = languageTag;
    if (shouldLoadRoute) {
      _loadedInitialRoute = true;
      // Start the first resource requests while this page is being mounted.
      // Only renders already in flight need to wait on the render tail.
      if (!_reloading) unawaited(_loadRoute());
    } else if (themeChanged) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (mounted && !_loading) unawaited(_notifyThemeChanged());
      });
    }
  }

  /// Sends the current UI theme through the normal serialized plugin action lifecycle.
  Future<void> _notifyThemeChanged() async {
    final scheme = _themeScheme!;
    final uiModuleId = _selectedUiModuleId();
    final routeInstanceId = _selectedRouteInstanceId();
    final executionContextKey = _executionContextKey(
      uiModuleId: uiModuleId,
      routeInstanceId: routeInstanceId,
    );
    ClientLogger.v(
      'event=theme_dispatch_start package=${widget.plugin.packageName} '
      'context=$executionContextKey brightness=${scheme.brightness.name} '
      'primary=${scheme.primary.toARGB32().toRadixString(16)}',
      tag: _logTag,
      verboseLevel: VerboseLevel.level4,
    );
    try {
      await _dispatchAction(
        _actionOwnerGeneration,
        '__operit_theme_changed',
        pluginThemeSnapshot(scheme),
      );
      ClientLogger.v(
        'event=theme_dispatch_done package=${widget.plugin.packageName} '
        'context=$executionContextKey',
        tag: _logTag,
        verboseLevel: VerboseLevel.level4,
      );
    } catch (error, stackTrace) {
      ClientLogger.e(
        'event=theme_dispatch_failed package=${widget.plugin.packageName} '
        'context=$executionContextKey',
        tag: _logTag,
        error: error,
        stackTrace: stackTrace,
      );
      rethrow;
    }
  }

  String _initialRouteId() {
    final requested = widget.initialRouteId?.trim();
    if (requested != null && requested.isNotEmpty) {
      if (_embeddedScreenPath() != null) {
        return requested;
      }
      final matched = widget.plugin.uiRoutes.any(
        (route) => route.routeId == requested || route.id == requested,
      );
      final moduleMatched = widget.plugin.uiModules.any(
        (module) => module.id == requested,
      );
      if (matched || moduleMatched) {
        return requested;
      }
    }
    if (widget.plugin.uiRoutes.isNotEmpty) {
      return widget.plugin.uiRoutes.first.routeId;
    }
    if (widget.plugin.uiModules.isNotEmpty) {
      return widget.plugin.uiModules.first.id;
    }
    return '';
  }

  /// Serializes renders and invalidates superseded XML updates.
  Future<void> _loadRoute({bool updateInputs = false}) async {
    if (!updateInputs) _actionOwnerGeneration++;
    final generation = ++_routeLoadGeneration;
    final queued = Stopwatch()..start();
    Future<void> render() async {
      queued.stop();
      await _loadRouteCore(
        generation,
        updateInputs: updateInputs,
        queueWaitMicros: queued.elapsedMicroseconds,
      );
    }

    final previous = _renderTail;
    final pending = previous == null
        ? render()
        : previous.then((_) => render());
    _renderTail = pending;
    try {
      await pending;
    } finally {
      if (identical(_renderTail, pending)) _renderTail = null;
    }
  }

  /// Renders the latest input while preserving an already visible DSL tree.
  Future<void> _loadRouteCore(
    int routeLoadGeneration, {
    required bool updateInputs,
    required int queueWaitMicros,
  }) async {
    if (!_isCurrentRouteLoad(routeLoadGeneration)) {
      return;
    }
    final uiModuleId = _selectedUiModuleId();
    final routeInstanceId = _selectedRouteInstanceId();
    final executionContextKey = _executionContextKey(
      uiModuleId: uiModuleId,
      routeInstanceId: routeInstanceId,
    );
    final executionContext = (
      contextKey: executionContextKey,
      containerPackageName: widget.plugin.packageName,
    );
    final timing = _ToolPkgUiLoadTiming(
      'package=${widget.plugin.packageName} route=$uiModuleId '
      'context=$executionContextKey load=$routeLoadGeneration updateInputs=$updateInputs',
      firstLoad: !_composeHasRendered,
      queueWaitMicros: queueWaitMicros,
      startedAfterMicros: _firstTreeWatch.elapsedMicroseconds,
    );
    // Initial mounting already has loading=true; avoid dirtying an element
    // during dependency resolution just to assign the same values.
    final loading = !updateInputs || _renderResult == null;
    if (_loading != loading || _error != null) {
      setState(() {
        _loading = loading;
        _error = null;
      });
    }
    try {
      final previousExecutionContext = _activeExecutionContext;
      if (previousExecutionContext != null &&
          previousExecutionContext != executionContext) {
        _activeExecutionContext = null;
        await _releaseExecutionContext(previousExecutionContext);
        if (!_isCurrentRouteLoad(routeLoadGeneration)) {
          return;
        }
      }
      final acquireContext = _activeExecutionContext != executionContext;
      if (acquireContext) _activeExecutionContext = executionContext;
      final scriptFuture = timing.measure(
        'read-script',
        () => _readComposeScript(uiModuleId),
      );
      // Script resources do not depend on the page engine or session. Await
      // both tasks together so either failure is handled by this route load.
      await Future.wait<void>([
        if (acquireContext) _acquireExecutionContext(executionContext, timing),
        scriptFuture.then<void>((_) {}),
      ]);
      if (!_isCurrentRouteLoad(routeLoadGeneration)) {
        if (acquireContext && _activeExecutionContext != executionContext) {
          await _releaseExecutionContext(executionContext);
        }
        return;
      }
      final entry = await scriptFuture;
      _composeScript = entry;
      _scriptScreenPath = entry.screenPath;
      final renderedTheme = _themeScheme;
      final command = await _submitComposeCommand(
        operation: 'render',
        script: entry.script,
        runtimeOptions: _runtimeOptions(
          uiModuleId: uiModuleId,
          routeInstanceId: routeInstanceId,
          executionContextKey: executionContextKey,
          updateInputs: updateInputs,
          initializeState: !_composeHasRendered,
        ),
      );
      if (!_isCurrentRouteLoad(routeLoadGeneration)) return;
      timing.mark('render-command');
      _composeHasRendered = true;
      if (_renderResult == null) {
        throw StateError('Compose render completed without a root node');
      }
      setState(() {
        _loading = false;
      });
      _reportFirstTreeFrame();
      if (_themeScheme != renderedTheme) {
        _scheduleThemeDispatchAfterRouteRender(routeLoadGeneration);
      }
      _navigateCommands(command.navigationCommands);
    } catch (error, stackTrace) {
      if (!_isCurrentRouteLoad(routeLoadGeneration)) {
        return;
      }
      _printComposeError('render', error, stackTrace);
      setState(() {
        _noteRuntimeInvalidatedIfNeeded(error);
        _error = error.toString();
        _loading = false;
      });
    }
  }

  /// Reuses immutable script text within one page session; release clears it.
  Future<
    ({
      String uiModuleId,
      String? embeddedScreenPath,
      String script,
      String? screenPath,
    })
  >
  _readComposeScript(String uiModuleId) async {
    final embeddedScreenPath = _embeddedScreenPath();
    final cached = _composeScript;
    if (cached != null &&
        cached.uiModuleId == uiModuleId &&
        cached.embeddedScreenPath == embeddedScreenPath) {
      return cached;
    }
    final String? script;
    final String? screenPath;
    if (embeddedScreenPath != null) {
      script = await _packageManager.readToolPkgTextResource(
        packageNameOrSubpackageId: widget.plugin.packageName,
        resourcePath: embeddedScreenPath,
        preferEnabledContainer: true,
      );
      screenPath = embeddedScreenPath;
    } else {
      final entry = await Future.wait<String?>([
        _packageManager.getToolPkgComposeDslScript(
          containerPackageName: widget.plugin.packageName,
          uiModuleId: uiModuleId,
        ),
        _packageManager.getToolPkgComposeDslScreenPath(
          containerPackageName: widget.plugin.packageName,
          uiModuleId: uiModuleId,
        ),
      ]);
      script = entry[0];
      screenPath = entry[1];
    }
    if (script == null || script.trim().isEmpty) {
      if (embeddedScreenPath != null) {
        throw StateError(
          'compose_dsl screen not found: '
          'package=${widget.plugin.packageName}, screen=$embeddedScreenPath',
        );
      }
      throw StateError(
        'compose_dsl script not found: '
        'package=${widget.plugin.packageName}, module=$uiModuleId',
      );
    }
    return (
      uiModuleId: uiModuleId,
      embeddedScreenPath: embeddedScreenPath,
      script: script,
      screenPath: screenPath,
    );
  }

  /// Measures first committed DSL-tree frame, including any initial render queue.
  /// A prewarmed sidebar can complete this while its presentation is hidden.
  void _reportFirstTreeFrame() {
    if (!const bool.fromEnvironment('OPERIT_PROFILE_PLUGIN_UI')) return;
    if (_firstTreeFrameReported || _firstTreeFrameScheduled) return;
    _firstTreeFrameScheduled = true;
    final treeReadyMicros = _firstTreeWatch.elapsedMicroseconds;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      _firstTreeFrameScheduled = false;
      if (!mounted ||
          _loading ||
          _renderResult == null ||
          _firstTreeFrameReported) {
        return;
      }
      _firstTreeFrameReported = true;
      _firstTreeWatch.stop();
      ClientLogger.v(
        'event=compose_first_tree_frame package=${widget.plugin.packageName} '
        'route=$_selectedRouteId context=${_activeExecutionContext?.contextKey} '
        'load=$_routeLoadGeneration elapsedMs=${_firstTreeWatch.elapsedMilliseconds} '
        'wallMicros=${DateTime.now().microsecondsSinceEpoch} '
        'frameWaitMs=${((_firstTreeWatch.elapsedMicroseconds - treeReadyMicros) / 1000).toStringAsFixed(3)} '
        'prepared=${widget.initialState['chatSidebarPrepared'] != null} '
        'tickerEnabled=${TickerMode.valuesOf(context).enabled}',
        tag: _logTag,
        verboseLevel: VerboseLevel.level4,
      );
    });
  }

  bool _isCurrentRouteLoad(int routeLoadGeneration) {
    return mounted && routeLoadGeneration == _routeLoadGeneration;
  }

  /// Dispatches a theme change after Flutter has bound controllers from the new tree.
  void _scheduleThemeDispatchAfterRouteRender(int routeLoadGeneration) {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (_isCurrentRouteLoad(routeLoadGeneration) && !_loading) {
        unawaited(_notifyThemeChanged());
      }
    });
  }

  /// Acquires one page-owned ToolPkg execution context.
  Future<void> _acquireExecutionContext(
    ({String contextKey, String containerPackageName}) executionContext,
    _ToolPkgUiLoadTiming timing,
  ) async {
    await timing.measure(
      'acquire-engine',
      () => _packageManager.acquireToolPkgExecutionEngine(
        contextKey: executionContext.contextKey,
        containerPackageName: executionContext.containerPackageName,
      ),
    );
    final sessionId = await timing.measure(
      'open-session',
      () => _packageManager.openComposeDslSession(
        contextKey: executionContext.contextKey,
        containerPackageName: executionContext.containerPackageName,
      ),
    );
    _composeSessionId = sessionId;
    _composeSessionError = null;
    _composeSessionErrorStack = null;
    _composeHasRendered = false;
    _composeScript = null;
    final session = widget.clients.servicesComposeDslSessionService;
    _composeUpdates = session
        .updates(sessionId: sessionId)
        .listen(
          // The subscription owns the session lease, including callbacks from completed actions.
          (event) {
            if (mounted && !_reloading && _composeSessionId == sessionId) {
              _receiveComposeEvent(event);
            }
          },
          onError: (Object error, StackTrace stackTrace) {
            if (mounted && !_reloading && _composeSessionId == sessionId) {
              _failComposeCommands(error, stackTrace);
            }
          },
          onDone: () {
            if (mounted && !_reloading && _composeSessionId == sessionId) {
              _failComposeCommands(
                StateError('Compose session update stream closed'),
              );
            }
          },
        );
    final commands = StreamController<core_proxy.ToolPkgComposeDslCommand>();
    _composeCommands = commands;
    _composeSubmission = session
        .submit(sessionId: sessionId, commands: commands.stream)
        .catchError((Object error, StackTrace stackTrace) {
          if (mounted && !_reloading && _composeSessionId == sessionId) {
            _failComposeCommands(error, stackTrace);
          }
        });
  }

  /// Releases the engine before waiting for streams that its session owns.
  Future<void> _releaseExecutionContext(
    ({String contextKey, String containerPackageName}) executionContext,
  ) async {
    final commands = _composeCommands;
    final updates = _composeUpdates;
    final submission = _composeSubmission;
    _composeCommands = null;
    _composeUpdates = null;
    _composeSubmission = null;
    _composeSessionId = null;
    _composeScript = null;
    _scriptScreenPath = null;
    _failComposeCommands(StateError('Compose execution context released'));
    _composePending.clear();
    final closingCommands = commands?.close();
    await _packageManager.releaseToolPkgExecutionEngine(
      contextKey: executionContext.contextKey,
      containerPackageName: executionContext.containerPackageName,
    );
    if (closingCommands != null) await closingCommands;
    if (submission != null) await submission;
    if (updates != null) await updates.cancel();
  }

  /// Applies every live session commit independently of its initiating action's completion.
  void _applyComposeEventUpdate(core_proxy.ToolPkgComposeDslEvent event) {
    final oldRoot = _renderResult?.tree;
    final update = event.update;
    if (update != null) {
      final watch = const bool.fromEnvironment('OPERIT_PROFILE_COMPOSE_STAGES')
          ? (Stopwatch()..start())
          : null;
      _programStore.apply(update);
      if (watch != null) {
        debugPrintSynchronously(
          'event=compose_pipeline_stage stage=dart-node-apply '
          'durationMs=${(watch.elapsedMicroseconds / 1000).toStringAsFixed(3)} '
          'wallMicros=${DateTime.now().microsecondsSinceEpoch} request=${event.requestId} '
          'bytes=${update.buffer.length}',
        );
      }
    }
    if (oldRoot == null && update == null) return;
    final root = _programStore.root;
    _renderResult = _ComposeDslRenderResult(
      tree: root,
      actionResult: event.actionResult,
    );
    if (!identical(oldRoot, root) || _error != null) {
      setState(() {
        _error = null;
      });
    }
  }

  /// Consumes session updates while correlating only unfinished command completions.
  void _receiveComposeEvent(core_proxy.ToolPkgComposeDslEvent event) {
    if (event.phase == 'sessionError') {
      _failComposeCommands(StateError(event.error!));
      return;
    }
    final pending = _composePending[event.requestId];
    try {
      if (event.phase == 'intermediate' || event.phase == 'final') {
        _applyComposeEventUpdate(event);
      }
      if (pending == null) {
        if (event.phase == 'intermediate' || event.phase == 'final') {
          _navigateCommands(
            event.navigationCommands.map(_composeNavigateCommand).toList(),
          );
        } else if (event.phase == 'error') {
          final error = event.error;
          if (error == null) {
            throw StateError('Compose error event requires an error');
          }
          setState(() {
            _error = error;
          });
        }
        return;
      }
      if (!_isCurrentActionOwner(pending.generation)) {
        if (event.phase == 'error' && !pending.completion.isCompleted) {
          pending.completion.completeError(StateError(event.error!));
        }
        if (event.phase == 'complete') {
          if (!pending.completion.isCompleted) pending.completion.complete();
          _composePending.remove(event.requestId);
        }
        return;
      }
      switch (event.phase) {
        case 'intermediate':
        case 'final':
          pending.actionResult = event.actionResult;
          pending.navigationCommands.addAll(
            event.navigationCommands.map(_composeNavigateCommand),
          );
          break;
        case 'error':
          final error = event.error;
          if (error == null) {
            throw StateError('Compose error event requires an error');
          }
          setState(() {
            _error = error;
          });
          if (!pending.completion.isCompleted) {
            pending.completion.completeError(StateError(error));
          }
          break;
        case 'complete':
          if (!pending.completion.isCompleted) pending.completion.complete();
          _composePending.remove(event.requestId);
          break;
        default:
          throw StateError('Unsupported Compose event phase: ${event.phase}');
      }
    } catch (error, stackTrace) {
      if (pending != null && !pending.completion.isCompleted) {
        pending.completion.completeError(error, stackTrace);
      }
      _printComposeError('event:${event.phase}', error, stackTrace);
    }
  }

  /// Settles pending requests when either session stream reports a terminal error.
  void _failComposeCommands(Object error, [StackTrace? stackTrace]) {
    _composeSessionError ??= error;
    _composeSessionErrorStack ??= stackTrace;
    for (final pending in _composePending.values) {
      if (!pending.completion.isCompleted) {
        pending.completion.completeError(
          _composeSessionError!,
          _composeSessionErrorStack,
        );
      }
    }
  }

  /// Sends an application command through the generated ReverseStream object proxy.
  Future<_ComposeDslPendingCommand> _submitComposeCommand({
    required String operation,
    required Map<String, Object?> runtimeOptions,
    String? script,
    String? actionId,
    Object? payload,
  }) async {
    final terminalError = _composeSessionError;
    if (terminalError != null) {
      Error.throwWithStackTrace(
        terminalError,
        _composeSessionErrorStack ?? StackTrace.current,
      );
    }
    final commands = _composeCommands;
    if (commands == null) {
      throw StateError('Compose session has not been acquired');
    }
    final requestId = 'compose:$_executionOwnerId:${_nextComposeRequestId++}';
    final pending = _ComposeDslPendingCommand(_actionOwnerGeneration);
    _composePending[requestId] = pending;
    commands.add(
      core_proxy.ToolPkgComposeDslCommand(
        requestId: requestId,
        operation: operation,
        script: script,
        actionId: actionId,
        payload: payload,
        runtimeOptions: runtimeOptions,
        envOverrides: const {},
      ),
    );
    try {
      await pending.completion.future;
      return pending;
    } catch (_) {
      _composePending.remove(requestId);
      rethrow;
    }
  }

  /// Stops new render ownership and awaits stream/engine release before host teardown.
  Future<void> _closeSession() async {
    _reloading = true;
    _routeLoadGeneration++;
    _actionOwnerGeneration++;
    _failComposeCommands(StateError('Compose window is closing'));
    await _renderTail;
    final executionContext = _activeExecutionContext;
    _activeExecutionContext = null;
    if (executionContext != null) {
      await _releaseExecutionContext(executionContext);
    }
  }

  /// Releases the active ToolPkg context when this page leaves the widget tree.
  @override
  void dispose() {
    widget.sessionController?._close = null;
    _codeReloadHandlerDisposer?.call();
    _codeReloadHandlerDisposer = null;
    PluginHotReload.revision.removeListener(_onPluginHotReload);
    _programStore.dispose();
    _routeLoadGeneration += 1;
    final executionContext = _activeExecutionContext;
    _activeExecutionContext = null;
    if (executionContext != null) {
      unawaited(
        _releaseExecutionContext(executionContext).catchError((
          Object error,
          StackTrace stackTrace,
        ) {
          _printComposeError('release', error, stackTrace);
        }),
      );
    }
    super.dispose();
  }

  /// Dispatches only actions owned by the renderer that created the callback.
  Future<Object?> _dispatchAction(
    int routeGeneration,
    String actionId, [
    Object? payload,
  ]) {
    return _actionScheduler.dispatchAction(() {
      if (!_isCurrentActionOwner(routeGeneration)) return Future.value(null);
      return _dispatchActionCore(
        actionId,
        payload,
        reportAndSuppressErrors: true,
        notifyActionResult: true,
      );
    });
  }

  /// Preserves keystroke order for text fields belonging to the current renderer.
  Future<Object?> _dispatchTextInput(
    int routeGeneration,
    String actionId,
    String text,
  ) {
    return _actionScheduler.dispatchTextInput(() {
      if (!_isCurrentActionOwner(routeGeneration)) return Future.value(null);
      return _dispatchActionCore(
        actionId,
        text,
        reportAndSuppressErrors: true,
        notifyActionResult: true,
      );
    });
  }

  /// Keeps WebView requests bound to their renderer across the text barrier.
  Future<Object?> _dispatchWebViewAction(
    int routeGeneration,
    String actionId, [
    Object? payload,
  ]) {
    return _actionScheduler.dispatchAction(() {
      if (!_isCurrentActionOwner(routeGeneration)) return Future.value(null);
      return _dispatchActionCore(
        actionId,
        payload,
        reportAndSuppressErrors: false,
        notifyActionResult: false,
      );
    });
  }

  /// Streams render updates and settles the individual action on completion.
  Future<Object?> _dispatchActionCore(
    String actionId,
    Object? payload, {
    required bool reportAndSuppressErrors,
    required bool notifyActionResult,
  }) async {
    final routeGeneration = _actionOwnerGeneration;
    final uiModuleId = _selectedUiModuleId();
    final routeInstanceId = _selectedRouteInstanceId();
    final executionContextKey = _executionContextKey(
      uiModuleId: uiModuleId,
      routeInstanceId: routeInstanceId,
    );
    final timing = _ToolPkgUiLoadTiming(
      'package=${widget.plugin.packageName} action=$actionId',
    );
    Object? latestActionResult;
    final navigationCommands =
        <({String routeId, Map<String, Object?> args})>[];
    try {
      final runtimeOptions = _runtimeOptions(
        uiModuleId: uiModuleId,
        routeInstanceId: routeInstanceId,
        executionContextKey: executionContextKey,
      );
      final command = await _submitComposeCommand(
        operation: 'action',
        actionId: actionId,
        payload: payload,
        runtimeOptions: runtimeOptions,
      );
      timing.mark('action-command');
      latestActionResult = command.actionResult;
      if (!_isCurrentActionOwner(routeGeneration)) return latestActionResult;
      navigationCommands.addAll(command.navigationCommands);
      _navigateCommands(navigationCommands);
      if (notifyActionResult) {
        _notifyActionResult(
          latestActionResult,
          routeGeneration: routeGeneration,
        );
      }
      return latestActionResult;
    } catch (error, stackTrace) {
      if (!_isCurrentActionOwner(routeGeneration)) {
        return latestActionResult;
      }
      _printComposeError('action:$actionId', error, stackTrace);
      setState(() {
        _noteRuntimeInvalidatedIfNeeded(error);
        _error = error.toString();
      });
      if (!reportAndSuppressErrors) {
        rethrow;
      }
      return null;
    }
  }

  /// Host input refreshes do not change the owner of actions already running.
  bool _isCurrentActionOwner(int generation) =>
      mounted && !_reloading && generation == _actionOwnerGeneration;

  /// Delivers results only to the presentation that still owns this route load.
  void _notifyActionResult(Object? result, {required int routeGeneration}) {
    if (_isCurrentActionOwner(routeGeneration)) {
      widget.onActionResult?.call(result);
    }
  }

  /// Seeds a new JS session once; live renders and actions never echo state or memo snapshots.
  Map<String, Object?> _runtimeOptions({
    required String uiModuleId,
    required String routeInstanceId,
    required String executionContextKey,
    bool updateInputs = false,
    bool initializeState = false,
  }) {
    return <String, Object?>{
      if (updateInputs) '__operit_update_inputs': true,
      if (updateInputs) '__operit_input_state': widget.initialState,
      if (const bool.fromEnvironment('OPERIT_PROFILE_COMPOSE_STAGES'))
        '__operit_profile_compose_stages': true,
      'packageName': widget.plugin.packageName,
      'theme': pluginThemeSnapshot(_themeScheme!),
      'containerPackageName': widget.plugin.packageName,
      'toolPkgId': widget.plugin.packageName,
      '__operit_ui_package_name': widget.plugin.packageName,
      '__operit_ui_toolpkg_id': widget.plugin.packageName,
      'uiModuleId': uiModuleId,
      '__operit_ui_module_id': uiModuleId,
      '__operit_toolpkg_runtime_kind': 'ui',
      if (initializeState) 'state': widget.initialState,
      if (initializeState) 'memo': widget.initialMemo,
      'routeInstanceId': routeInstanceId,
      '__operit_route_instance_id': routeInstanceId,
      'executionContextKey': executionContextKey,
      '__operit_compose_execution_context_key': executionContextKey,
      '__operit_package_lang': _currentLanguage(),
      '__operit_script_screen': _scriptScreenPath ?? '',
      'moduleSpec': _moduleSpec(uiModuleId),
    };
  }

  String _selectedUiModuleId() {
    for (final route in widget.plugin.uiRoutes) {
      if (route.routeId == _selectedRouteId || route.id == _selectedRouteId) {
        return route.id;
      }
    }
    for (final module in widget.plugin.uiModules) {
      if (module.id == _selectedRouteId) {
        return module.id;
      }
    }
    return _selectedRouteId;
  }

  String _selectedRouteInstanceId() {
    final uiModuleId = _selectedUiModuleId();
    for (final route in widget.plugin.uiRoutes) {
      if (route.routeId == _selectedRouteId || route.id == _selectedRouteId) {
        return 'screen:${widget.plugin.packageName}:$uiModuleId';
      }
    }
    return 'legacy:${widget.plugin.packageName}:$uiModuleId';
  }

  String _executionContextKey({
    required String uiModuleId,
    required String routeInstanceId,
  }) {
    final container = widget.plugin.packageName.trim().isEmpty
        ? 'default'
        : widget.plugin.packageName.trim();
    final module = uiModuleId.trim().isEmpty ? 'default' : uiModuleId.trim();
    final route = routeInstanceId.trim().isEmpty
        ? 'default'
        : routeInstanceId.trim();
    final embeddedScreenPath = _embeddedScreenPath();
    if (embeddedScreenPath != null) {
      return 'toolpkg_xml_render:$container:$embeddedScreenPath:$_executionOwnerId';
    }
    return 'toolpkg_compose_dsl:$container:$module:$route:$_executionOwnerId';
  }

  /// Reads the embedded screen path without consulting optional module metadata.
  String? _embeddedScreenPath() {
    final path = widget.embeddedScreenPath;
    if (path == null) return null;
    final normalized = path.trim();
    if (normalized.isEmpty) {
      throw ArgumentError.value(
        path,
        'embeddedScreenPath',
        'must not be blank',
      );
    }
    return normalized;
  }

  String _currentLanguage() {
    return _currentLanguageTag;
  }

  String _resolveCurrentLanguage() {
    final tag = Localizations.localeOf(context).toLanguageTag().trim();
    return tag.isEmpty ? 'en' : tag;
  }

  /// Applies navigation side effects after their render or action completes.
  void _navigateCommands(
    List<({String routeId, Map<String, Object?> args})> commands,
  ) {
    if (commands.isEmpty) return;
    final generation = _actionOwnerGeneration;
    _navigationTail = _navigationTail.then(
      (_) => _applyNavigationCommands(commands, generation),
    );
  }

  /// Routes through the declared surface without requiring a special action return value.
  Future<void> _applyNavigationCommands(
    List<({String routeId, Map<String, Object?> args})> commands,
    int generation,
  ) async {
    try {
      for (final command in commands) {
        if (!_isCurrentActionOwner(generation)) return;
        final hostState = Map<String, Object?>.of(widget.initialState)
          ..remove('input');
        final presentation = await PluginWorkspacePresentation.fromNavigation(
          clients: widget.clients,
          sourceOwnerPackageName: widget.plugin.packageName,
          routeId: command.routeId,
          args: command.args,
          language: Localizations.localeOf(context).languageCode,
          hostState: hostState,
        );
        if (!_isCurrentActionOwner(generation)) return;
        if (presentation != null) {
          WorkspaceShell.session.openPluginPage(presentation);
        } else {
          AppRouterGateway.navigate(
            routeId: command.routeId,
            args: command.args,
            source: RouteEntrySource.script,
          );
        }
        final openedTabFromDialog =
            presentation != null && widget.dialogTitle != null;
        if (mounted &&
            (widget.dismissOnExternalNavigation || openedTabFromDialog) &&
            ModalRoute.of(context)?.isCurrent == true) {
          Navigator.of(context).pop();
          return;
        }
      }
    } catch (error, stackTrace) {
      if (_isCurrentActionOwner(generation)) {
        _printComposeError('navigate', error, stackTrace);
        setState(() {
          _error = error.toString();
        });
      }
    }
  }

  void _printComposeError(String phase, Object error, StackTrace stackTrace) {
    final diagnostic = error is CoreLinkError
        ? error.toDiagnosticString()
        : error.toString();
    debugPrint(
      'ToolPkg compose_dsl $phase error: '
      'package=${widget.plugin.packageName}, '
      'route=$_selectedRouteId, '
      'error=$diagnostic',
    );
    debugPrintStack(stackTrace: stackTrace);
    ClientLogger.e(
      'event=compose_dispatch_failed phase=$phase '
      'package=${widget.plugin.packageName} route=$_selectedRouteId',
      tag: _logTag,
      error: error,
      stackTrace: stackTrace,
    );
  }

  Map<String, Object?> _moduleSpec(String routeId) {
    final initialModuleSpec = widget.initialModuleSpec;
    if (initialModuleSpec != null) {
      return initialModuleSpec;
    }
    for (final route in widget.plugin.uiRoutes) {
      if (route.routeId == routeId || route.id == routeId) {
        return <String, Object?>{
          'id': route.id,
          'routeId': route.routeId,
          'runtime': route.runtime,
          'screen': route.screen,
          'title': localizedText(route.title),
          'toolPkgId': widget.plugin.packageName,
          'keepAlive': route.keepAlive,
        };
      }
    }
    for (final module in widget.plugin.uiModules) {
      if (module.id == routeId) {
        return <String, Object?>{
          'id': module.id,
          'routeId': module.id,
          'runtime': module.runtime,
          'screen': module.screen,
          'title': localizedText(module.title),
          'toolPkgId': widget.plugin.packageName,
          'keepAlive': module.keepAlive,
        };
      }
    }
    return <String, Object?>{
      'routeId': routeId,
      'toolPkgId': widget.plugin.packageName,
    };
  }

  /// Marks a dead engine error as recoverable from the native banner as well.
  void _noteRuntimeInvalidatedIfNeeded(Object error) {
    final text = error.toString();
    if (text.contains('runtime was destroyed') ||
        text.contains('Compose session update stream closed')) {
      _runtimeEngineInvalidated = true;
    }
  }

  /// Reloads this page's execution context without passing through plugin JS.
  Future<void> _reloadFromNativeBanner() async {
    if (!mounted || _bannerReloading) return;
    final packageName = widget.plugin.packageName;
    final registry =
        _codeUpdateRegistry ?? ToolPkgCodeUpdateScope.debugDefaultRegistry;
    setState(() {
      _bannerReloading = true;
      _bannerReloadError = null;
    });
    var succeeded = false;
    Object? failure;
    try {
      if (registry.isPending(packageName)) {
        // Reload via registry so every mounted page for this package reloads,
        // and only this batch's revision watermark is cleared.
        await registry
            .reload(<String>[packageName])
            .timeout(const Duration(seconds: 30));
        succeeded = mounted && _error == null;
      } else {
        final watermark = registry.revisionWatermark(<String>[packageName]);
        await _reloadDevelopmentPackage().timeout(const Duration(seconds: 30));
        succeeded = mounted && _error == null;
        if (succeeded) {
          registry.markReloaded(<String>[packageName], watermark: watermark);
        }
      }
    } catch (error) {
      failure = error;
      succeeded = false;
    }
    if (!mounted) return;
    setState(() {
      _bannerReloading = false;
      if (succeeded && _error == null) {
        _runtimeEngineInvalidated = false;
      } else if (failure != null && failure is! _ReloadSupersededException) {
        _bannerReloadError = failure.toString();
      }
    });
  }

  /// Builds the native plugin-code update banner above plugin content.
  Widget _wrapWithCodeReloadBanner(Widget content) {
    return ListenableBuilder(
      listenable:
          _codeUpdateRegistry ?? ToolPkgCodeUpdateScope.debugDefaultRegistry,
      builder: (context, _) {
        final registry =
            _codeUpdateRegistry ?? ToolPkgCodeUpdateScope.debugDefaultRegistry;
        final show =
            _bannerReloading ||
            registry.isPending(widget.plugin.packageName) ||
            _runtimeEngineInvalidated;
        final theme = Theme.of(context);
        // Keep a stable root and keyed content slot so toggling the banner
        // never unmounts content (also works with unbounded bubble heights).
        return Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            if (show)
              Material(
                key: const ValueKey<String>('toolpkg-code-reload-banner'),
                color: theme.colorScheme.secondaryContainer,
                child: Padding(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 12,
                    vertical: 4,
                  ),
                  child: Row(
                    children: <Widget>[
                      Icon(
                        Icons.extension_rounded,
                        size: 18,
                        color: theme.colorScheme.onSecondaryContainer,
                      ),
                      const SizedBox(width: 8),
                      Expanded(
                        child: Column(
                          crossAxisAlignment: CrossAxisAlignment.start,
                          mainAxisSize: MainAxisSize.min,
                          children: <Widget>[
                            Text(
                              context.l10n.toolPkgCodeReloadBannerTitle,
                              style: theme.textTheme.bodyMedium?.copyWith(
                                color: theme.colorScheme.onSecondaryContainer,
                              ),
                            ),
                            if (_bannerReloadError != null)
                              Text(
                                _bannerReloadError!,
                                maxLines: 2,
                                overflow: TextOverflow.ellipsis,
                                style: theme.textTheme.bodySmall?.copyWith(
                                  color: theme.colorScheme.error,
                                ),
                              ),
                          ],
                        ),
                      ),
                      TextButton(
                        onPressed: _bannerReloading
                            ? null
                            : _reloadFromNativeBanner,
                        child: _bannerReloading
                            ? const SizedBox(
                                width: 16,
                                height: 16,
                                child: CircularProgressIndicator(
                                  strokeWidth: 2,
                                ),
                              )
                            : Text(context.l10n.toolPkgCodeReloadAction),
                      ),
                    ],
                  ),
                ),
              ),
            Flexible(
              key: const ValueKey<String>('toolpkg-code-content'),
              fit: FlexFit.loose,
              child: content,
            ),
          ],
        );
      },
    );
  }

  /// Builds the selected session through its configured content presentation.
  @override
  Widget build(BuildContext context) {
    final hasSelectedUi = _hasSelectedUi();
    final uiModuleId = _selectedUiModuleId();
    final routeInstanceId = _selectedRouteInstanceId();
    final executionContextKey = _executionContextKey(
      uiModuleId: uiModuleId,
      routeInstanceId: routeInstanceId,
    );
    final routeGeneration = _actionOwnerGeneration;
    final webViewHostContext = ComposeDslWebViewHostContext(
      clients: widget.clients,
      packageName: widget.plugin.packageName,
      routeInstanceId: routeInstanceId,
      executionContextKey: executionContextKey,
      dispatchAction: (actionId, [payload]) =>
          _dispatchWebViewAction(routeGeneration, actionId, payload),
      readFileBytes: (path) => readRuntimeFileBytes(widget.clients, path),
      onActionResultDelivered: (result) =>
          _notifyActionResult(result, routeGeneration: routeGeneration),
      runtimeOptionsProvider: () => _runtimeOptions(
        uiModuleId: uiModuleId,
        routeInstanceId: routeInstanceId,
        executionContextKey: executionContextKey,
      ),
    );
    final content = hasSelectedUi
        ? _ComposeHost(
            key: ValueKey((_selectedRouteId, _reloadGeneration)),
            loading: _loading,
            error: _error,
            renderResult: _renderResult,
            showLoadingIndicator: widget.showLoadingIndicator,
            contentBuilder: widget.contentBuilder,
            dialogTitle: widget.dialogTitle,
            onAction: (actionId, [payload]) =>
                _dispatchAction(routeGeneration, actionId, payload),
            onTextInput: (actionId, text) =>
                _dispatchTextInput(routeGeneration, actionId, text),
            webViewHostContext: webViewHostContext,
            splitMarkdownContent: (content) => widget
                .clients
                .chatRuntimeHolderMain
                .splitMarkdownContent(content: content),
          )
        : widget.contentBuilder(
            context,
            ToolPkgUiContent._box(const _NoUiView()),
          );
    final bannerWrapped = _wrapWithCodeReloadBanner(content);
    if (!widget.showLauncherChrome) {
      return bannerWrapped;
    }
    return Scaffold(
      appBar: AppBar(title: Text(toolPkgContainerDisplayName(widget.plugin))),
      body: SafeArea(child: bannerWrapped),
    );
  }

  bool _hasSelectedUi() {
    if (_embeddedScreenPath() != null) {
      return true;
    }
    for (final route in widget.plugin.uiRoutes) {
      if (route.routeId == _selectedRouteId || route.id == _selectedRouteId) {
        return true;
      }
    }
    for (final module in widget.plugin.uiModules) {
      if (module.id == _selectedRouteId) {
        return true;
      }
    }
    return false;
  }
}

/// Thrown when a newer reload replaced this one before it could finish.
class _ReloadSupersededException {
  const _ReloadSupersededException();

  @override
  String toString() => 'Plugin reload superseded by a newer request';
}
