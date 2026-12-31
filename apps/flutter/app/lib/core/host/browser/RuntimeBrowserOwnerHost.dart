// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:operit2/core/browser/BrowserAutomationBridge.dart';
import 'package:operit2/core/browser/BrowserAutomationModels.dart';
import 'package:operit2/core/host/browser/RuntimeBrowserOwnerSurfaceHost.dart';
import 'package:webview_all/webview_all.dart';
import 'package:operit2/l10n/AppLocalization.dart';

import 'package:operit2/ui/features/chat/components/workspace/browser/chrome/WorkspaceBrowserExternalNavigationDialog.dart';
import 'package:operit2/ui/features/chat/components/workspace/browser/chrome/WorkspaceBrowserJavaScriptDialogs.dart';
import 'package:operit2/ui/features/chat/components/workspace/browser/permissions/WorkspaceBrowserPermissionDialog.dart';
import 'package:operit2/ui/features/chat/components/workspace/browser/tabs/WorkspaceBrowserTabModels.dart';

import 'RuntimeBrowserAutomationController.dart';
import 'RuntimeBrowserOwner.dart';
import 'RuntimeBrowserExternalNavigation.dart';
import 'RuntimeBrowserSessionRegistry.dart';
import '../../web_visit/RuntimeWebVisitRegistry.dart';
import '../../web_visit/WebVisitBridge.dart';
import '../../web_visit/WebVisitModels.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

class RuntimeBrowserOwnerHost extends StatefulWidget {
  const RuntimeBrowserOwnerHost({
    super.key,
    required this.child,
    this.bridge = const BrowserAutomationBridge(),
    this.enabled = true,
  });

  final Widget child;
  final BrowserAutomationBridge bridge;
  final bool enabled;

  /// Creates the browser automation host state.
  @override
  State<RuntimeBrowserOwnerHost> createState() =>
      _RuntimeBrowserOwnerHostState();
}

class _RuntimeBrowserOwnerHostState extends State<RuntimeBrowserOwnerHost> {
  final RuntimeBrowserSessionRegistry _registry =
      RuntimeBrowserSessionRegistry.instance;
  final RuntimeBrowserOwner _browserSessionStore = RuntimeBrowserOwner.instance;
  void Function()? _disposeBridgeHandler;
  void Function()? _disposeWebVisitHandler;
  late final _externalNavigation = RuntimeBrowserExternalNavigation(
    confirm: (url) async =>
        mounted &&
        await showWorkspaceBrowserExternalNavigationDialog(context, url),
    failed: (url, error) async {
      if (!mounted) return;
      final l10n = context.l10n;
      await showOperitDialog<void>(
        context: context,
        builder: (context) => AlertDialog(
          title: Text(l10n.openExternalApplication),
          content: SingleChildScrollView(
            child: Text(l10n.browserExternalNavigationFailed),
          ),
          actions: [
            TextButton(
              onPressed: () => Navigator.of(context).pop(),
              child: Text(l10n.close),
            ),
          ],
        ),
      );
    },
  );

  /// Enables browser automation only when runtime services are ready.
  @override
  void initState() {
    super.initState();
    if (widget.enabled) {
      _enable();
    }
  }

  /// Synchronizes browser automation when runtime readiness changes.
  @override
  void didUpdateWidget(covariant RuntimeBrowserOwnerHost oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.enabled == widget.enabled &&
        oldWidget.bridge == widget.bridge) {
      return;
    }
    _disable();
    if (widget.enabled) {
      _enable();
    }
  }

  /// Attaches owner WebView prompts after inherited widgets are available.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _attachOwnerUi();
  }

  /// Releases the browser automation bridge handler.
  @override
  void dispose() {
    _browserSessionStore.detachOwnerUi(this);
    _disable();
    super.dispose();
  }

  /// Registers automation handlers. Browser operations await their own store load.
  void _enable() {
    if (_disposeBridgeHandler != null) {
      return;
    }
    RuntimeWebVisitRegistry.instance.attachHost(
      WebViewPlatform.instance?.webVisitHost,
    );
    _attachOwnerUi();
    _disposeBridgeHandler = widget.bridge.registerHandler(_handleRequest);
    _disposeWebVisitHandler = const WebVisitBridge().registerHandler((
      request,
    ) async {
      try {
        return await RuntimeWebVisitRegistry.instance.visitWeb(request);
      } catch (error) {
        return WebVisitResponse(
          requestId: request.requestId,
          success: false,
          error: error.toString(),
        );
      }
    });
  }

  /// Connects runtime-owner WebView prompts to this application host.
  void _attachOwnerUi() {
    _browserSessionStore.attachOwnerUi(
      owner: this,
      delegate: RuntimeBrowserOwnerUiDelegate(
        showAlertDialog: (request, dismissed) {
          return showWorkspaceBrowserAlertDialog(context, request, dismissed);
        },
        showConfirmDialog: (request, dismissed) {
          return showWorkspaceBrowserConfirmDialog(context, request, dismissed);
        },
        showPromptDialog: (request, dismissed) {
          return showWorkspaceBrowserPromptDialog(context, request, dismissed);
        },
        openExternalNavigation: _openExternalNavigation,
        handlePermissionRequest: _handlePermissionRequest,
      ),
    );
  }

  /// Confirms and opens a non-WebView navigation in the owner application.
  Future<void> _openExternalNavigation(
    WorkspaceBrowserTabState tab,
    String url,
  ) => _externalNavigation.open(url, () async {
    if (!mounted || tab.isDisposed) {
      throw StateError('The originating browser session closed');
    }
    return tab.controller.platform.openExternalApplication(url);
  });

  // Share both pending prompts and explicit decisions for this tab only.
  final _mediaDecisions = Expando<Map<String, Future<bool?>>>();

  String? _webOrigin(String? value) {
    final uri = value == null ? null : Uri.tryParse(value);
    if (uri == null ||
        uri.host.isEmpty ||
        (uri.scheme != 'https' && uri.scheme != 'http')) {
      return null;
    }
    return uri.origin;
  }

  Future<void> _handlePermissionRequest(
    WorkspaceBrowserTabState tab,
    WebViewPermissionRequest request,
  ) async {
    if (!mounted || tab.isDisposed) {
      await request.deny();
      return;
    }
    final page = _webOrigin(tab.url);
    final source = request.platform.requestingOrigin;
    final origin = _webOrigin(source);
    final label = origin ?? source ?? page ?? tab.url;
    Future<bool?> prompt() => showOperitDialog<bool>(
      context: context,
      builder: (_) =>
          WorkspaceBrowserPermissionDialog(origin: label, types: request.types),
    );

    bool? decision;
    if (origin != null &&
        origin == page &&
        origin.startsWith('https://') &&
        request.types.length == 1 &&
        request.types.single.name == 'protectedMediaId') {
      final decisions = _mediaDecisions[tab] ??= <String, Future<bool?>>{};
      final pending = decisions.putIfAbsent(origin, prompt);
      try {
        decision = await pending;
      } finally {
        if (decision == null && identical(decisions[origin], pending)) {
          decisions.remove(origin);
        }
      }
    } else {
      decision = await prompt();
    }

    if (!mounted || tab.isDisposed || page != _webOrigin(tab.url)) {
      await request.deny();
      return;
    }
    _browserSessionStore.permissions.record(
      origin: label,
      types: request.types.toList(growable: false),
      allowed: decision == true,
    );
    if (decision == true) {
      await request.grant();
    } else {
      await request.deny();
    }
  }

  /// Unregisters the browser automation bridge handler.
  void _disable() {
    _disposeBridgeHandler?.call();
    _disposeBridgeHandler = null;
    _disposeWebVisitHandler?.call();
    _disposeWebVisitHandler = null;
  }

  /// Returns browser action results, reporting unexpected failures to Flutter.
  Future<BrowserAutomationResponse> _handleRequest(
    BrowserAutomationRequest request,
  ) async {
    try {
      final controller = _registry.activeController;
      final result =
          controller != null && _dialogOpeningTools.contains(request.toolName)
          ? await controller.dialogs.observe(() => _execute(request))
          : controller == null && request.toolName == 'browser_navigate'
          ? await _observeNewBrowser(() => _execute(request))
          : await _execute(request);
      return BrowserAutomationResponse(
        requestId: request.requestId,
        success: true,
        result: result,
      );
    } catch (error, stackTrace) {
      if (error is! UnsupportedError) {
        FlutterError.reportError(
          FlutterErrorDetails(
            exception: error,
            stack: stackTrace,
            library: 'workspace browser automation host',
            context: ErrorDescription('executing ${request.toolName}'),
          ),
        );
      }
      return BrowserAutomationResponse(
        requestId: request.requestId,
        success: false,
        result: '',
        error: error.toString(),
      );
    }
  }

  static const Set<String> _dialogOpeningTools = <String>{
    'browser_navigate',
    'browser_navigate_back',
    'browser_click',
    'browser_type',
    'browser_hover',
    'browser_drag',
    'browser_fill_form',
    'browser_press_key',
    'browser_select_option',
    'browser_evaluate',
    'browser_run_code',
  };

  /// Observes the newly registered session while its initial page is loading.
  Future<String> _observeNewBrowser(Future<String> Function() start) async {
    final action = Completer<String>();
    final observed = Completer<String>();
    var attached = false;
    void attach() {
      final controller = _registry.activeController;
      if (controller == null || attached) return;
      attached = true;
      controller.dialogs
          .observe(() => action.future)
          .then(observed.complete, onError: observed.completeError);
    }

    _registry.addListener(attach);
    Future.sync(start).then(action.complete, onError: action.completeError);
    attach();
    try {
      return await Future.any(<Future<String>>[action.future, observed.future]);
    } finally {
      _registry.removeListener(attach);
    }
  }

  Future<String> _execute(BrowserAutomationRequest request) async {
    final params = request.parameters;
    switch (request.toolName) {
      case 'browser_navigate':
        final url = _required(params, 'url');
        if (_registry.activeController == null) {
          await _registry.openBrowserTab(url: url);
          await _registry.waitForSession(timeout: const Duration(seconds: 30));
          return jsonEncode(<String, Object?>{'url': url});
        }
        await _registry.navigate(url);
        return jsonEncode(<String, Object?>{'url': url});
      case 'browser_navigate_back':
        await _registry.navigateBack();
        return 'OK';
      case 'browser_close':
        _registry.closeActiveTab();
        return 'OK';
      case 'browser_close_all':
        _registry.closeAllTabs();
        return 'OK';
      case 'browser_tabs':
        return _handleTabs(request);
      case 'browser_snapshot':
        final controller = _controller(request);
        return _stringify(await controller.snapshot());
      case 'browser_console_messages':
        final controller = _controller(request);
        return controller.consoleMessages(level: _optional(params, 'level'));
      case 'browser_network_requests':
        final controller = _controller(request);
        return controller.networkRequests();
      case 'browser_click':
        final controller = _controller(request);
        await controller.click(_target(params));
        return 'OK';
      case 'browser_type':
        final controller = _controller(request);
        await controller.type(_target(params), _required(params, 'text'));
        if (_boolParam(params, 'submit')) {
          await controller.pressKey('Enter');
        }
        return 'OK';
      case 'browser_hover':
        final controller = _controller(request);
        await controller.hover(_target(params));
        return 'OK';
      case 'browser_drag':
        final controller = _controller(request);
        await controller.drag(
          _required(params, 'startRef'),
          _required(params, 'endRef'),
        );
        return 'OK';
      case 'browser_fill_form':
        final controller = _controller(request);
        await controller.fillForm(_formFields(_required(params, 'fields')));
        return 'OK';
      case 'browser_press_key':
        final controller = _controller(request);
        await controller.pressKey(_required(params, 'key'));
        return 'OK';
      case 'browser_select_option':
        final controller = _controller(request);
        await controller.selectOption(
          _required(params, 'ref'),
          _stringList(_required(params, 'values')),
        );
        return 'OK';
      case 'browser_evaluate':
        final controller = _controller(request);
        return _stringify(
          await controller.evaluateFunction(
            _required(params, 'function'),
            selector: _optional(params, 'ref'),
          ),
        );
      case 'browser_run_code':
        final controller = _controller(request);
        return _stringify(await controller.runCode(_required(params, 'code')));
      case 'browser_wait_for':
        return _handleWaitFor(request);
      case 'browser_file_upload':
        await _controller(request).fileUpload(_required(params, 'files'));
        return 'OK';
      case 'browser_resize':
        final width = double.parse(_required(params, 'width'));
        final height = double.parse(_required(params, 'height'));
        if (width <= 0 || height <= 0) {
          throw StateError('browser_resize width and height must be positive');
        }
        await _controller(request).resizeViewport(Size(width, height));
        return 'OK';
      case 'browser_dialog':
        final controller = _controller(request);
        if (!controller
            .controller
            .platform
            .supportsAsynchronousJavaScriptDialogs) {
          throw UnsupportedError(
            'This browser host cannot control page dialogs asynchronously',
          );
        }
        return controller.dialogs.dialog(
          action: _required(params, 'action'),
          promptText: params['promptText'],
        );
      case 'browser_take_screenshot':
        return _takeScreenshot(request);
    }
    throw StateError('Unknown browser automation tool: ${request.toolName}');
  }

  /// Captures the owner WebView viewport through its platform interface.
  Future<String> _takeScreenshot(BrowserAutomationRequest request) async {
    final params = request.parameters;
    final type = _optional(params, 'type') ?? 'png';
    if (type != 'png' ||
        _optional(params, 'ref') != null ||
        _boolParam(params, 'fullPage')) {
      throw UnsupportedError(
        'Workspace browser supports PNG viewport screenshots only',
      );
    }
    final bytes = await _controller(
      request,
    ).controller.platform.captureScreenshot();
    return 'data:image/png;base64,${base64Encode(bytes)}';
  }

  Future<String> _handleTabs(BrowserAutomationRequest request) async {
    final params = request.parameters;
    final action = _required(params, 'action');
    switch (action) {
      case 'list':
        return jsonEncode(_registry.listTabs());
      case 'create':
        final url = _optional(params, 'url');
        await _registry.openBrowserTab(url: url);
        await _registry.waitForSession(timeout: const Duration(seconds: 30));
        return jsonEncode(_registry.listTabs());
      case 'select':
        final index = _intParam(params, 'index');
        final tabs = _registry.listTabs();
        final tab = tabs[index];
        _registry.selectTab(tab['sessionId'] as String);
        return jsonEncode(tab);
      case 'close':
        final indexText = _optional(params, 'index');
        if (indexText == null) {
          _registry.closeActiveTab();
          return 'OK';
        }
        final index = int.parse(indexText);
        final tabs = _registry.listTabs();
        final tab = tabs[index];
        _registry.closeTab(tab['sessionId'] as String);
        return 'OK';
    }
    throw StateError('Unsupported browser tab action: $action');
  }

  Future<String> _handleWaitFor(BrowserAutomationRequest request) async {
    final params = request.parameters;
    final timeText = _optional(params, 'time');
    if (timeText != null) {
      final milliseconds = (double.parse(timeText) * 1000).round();
      await Future<void>.delayed(Duration(milliseconds: milliseconds));
      return 'OK';
    }
    final controller = _controller(request);
    final text = _optional(params, 'text');
    if (text != null) {
      return _stringify(await controller.waitForText(text));
    }
    final textGone = _optional(params, 'textGone');
    if (textGone != null) {
      return _stringify(await controller.waitForTextGone(textGone));
    }
    throw StateError('time, text, or textGone is required');
  }

  RuntimeBrowserAutomationController _controller(
    BrowserAutomationRequest request,
  ) {
    final controller = _registry.activeController;
    if (controller == null) {
      throw StateError('No active browser session');
    }
    return controller;
  }

  String _required(Map<String, String> params, String name) {
    final value = params[name]?.trim();
    if (value == null || value.isEmpty) {
      throw StateError('Missing parameter: $name');
    }
    return value;
  }

  String? _optional(Map<String, String> params, String name) {
    final value = params[name]?.trim();
    if (value == null || value.isEmpty) {
      return null;
    }
    return value;
  }

  String _target(Map<String, String> params) {
    final ref = _optional(params, 'ref');
    if (ref != null) {
      return ref;
    }
    final selector = _optional(params, 'selector');
    if (selector != null) {
      return selector;
    }
    throw StateError('ref or selector is required');
  }

  int _intParam(Map<String, String> params, String name) {
    return int.parse(_required(params, name));
  }

  bool _boolParam(Map<String, String> params, String name) {
    final value = _optional(params, name);
    return value == 'true' || value == '1';
  }

  List<String> _stringList(String raw) {
    final value = jsonDecode(raw) as List<Object?>;
    return value.map((item) => item as String).toList(growable: false);
  }

  Map<String, String> _formFields(String raw) {
    final value = jsonDecode(raw) as List<Object?>;
    return <String, String>{
      for (final item in value.cast<Map<String, Object?>>())
        _fieldTarget(item): _fieldValue(item),
    };
  }

  String _fieldTarget(Map<String, Object?> field) {
    final ref = field['ref'];
    if (ref is String && ref.trim().isNotEmpty) {
      return ref.trim();
    }
    final selector = field['selector'];
    if (selector is String && selector.trim().isNotEmpty) {
      return selector.trim();
    }
    throw StateError('Form field is missing ref or selector');
  }

  String _fieldValue(Map<String, Object?> field) {
    final value = field['value'];
    if (value is String) {
      return value;
    }
    return jsonEncode(value);
  }

  String _stringify(Object? value) {
    if (value is String) {
      return value;
    }
    return jsonEncode(value);
  }

  @override
  Widget build(BuildContext context) {
    return RuntimeBrowserOwnerSurfaceHost(child: widget.child);
  }
}
