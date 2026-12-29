import 'package:operit2/core/compose/compose_program_buffer.dart'
    as compose_buffer;
import 'dart:async';
import 'dart:convert';
import 'package:html/parser.dart' as html_parser;

import 'package:flutter/material.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:webview_all/webview_all.dart';
import 'package:webview_all_linux/webview_all_linux.dart';
import 'package:webview_flutter_platform_interface/webview_flutter_platform_interface.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgComposeDslWebView.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgComposeDslWebViewBridgeRuntime.dart'
    show composeDslWebViewBridgeChannelName;
import 'package:operit2/ui/features/packages/screens/ToolPkgUiLauncherScreen.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;

import 'support/compose_program_fixture.dart';

/// Verifies native preference, theme, and platform-view visibility behavior.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(ClientLogger.initialize);

  test('Linux registers into the shared browser interface', () {
    LinuxWebViewPlatform.registerWith();
    expect(WebViewPlatform.instance, isA<LinuxWebViewPlatform>());
  });

  testWidgets(
    'document identity survives callback, sizing and header order updates',
    (tester) async {
      final platform = _ThemeTestPlatform();
      WebViewPlatform.instance = platform;
      const channel = MethodChannel('operit/webview_theme');
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        channel,
        (_) async => null,
      );
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          channel,
          null,
        ),
      );
      final html = '<p>${List.filled(10000, 'long document').join()}</p>';

      /// Updates unrelated node inputs while preserving the page occurrence.
      Widget screen(int revision, {String? document}) => MaterialApp(
        home: SizedBox(
          height: 200 + revision.toDouble(),
          child: ComposeDslWebView(
            key: const ValueKey('stable-page'),
            props: {
              'html': document ?? html,
              'height': 200 + revision,
              'useWideViewPort': revision < 10,
              'onProgressChanged': 'callback-$revision',
              'headers': revision.isEven
                  ? {'a': '1', 'b': '2'}
                  : {'b': '2', 'a': '1'},
            },
            onAction: (id, [payload]) async => null,
            hostContext: null,
          ),
        ),
      );
      await tester.pumpWidget(screen(0));
      await tester.pumpAndSettle();
      final state = tester.state(find.byType(ComposeDslWebView));
      final nativeView = tester.widget(find.byType(WebViewWidget));
      for (var revision = 1; revision <= 20; revision++) {
        await tester.pumpWidget(screen(revision));
        await tester.pumpAndSettle();
        expect(tester.state(find.byType(ComposeDslWebView)), same(state));
        expect(tester.widget(find.byType(WebViewWidget)), same(nativeView));
      }
      expect(platform.controllerCreations, 1);
      expect(platform.controller.viewportChanges, [(true, 0), (false, 1)]);
      expect(platform.controller.htmlLoads, 1);
      await tester.pumpWidget(screen(21, document: '<p>changed document</p>'));
      await tester.pumpAndSettle();
      expect(platform.controller.htmlLoads, 2);
      expect(platform.controllerCreations, 1);
      expect(tester.state(find.byType(ComposeDslWebView)), same(state));
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
    },
  );

  for (final reverse in [false, true]) {
    testWidgets(
      'page boundary input scrolls the retained outer list reverse=$reverse',
      (tester) async {
        final platform = _ThemeTestPlatform();
        WebViewPlatform.instance = platform;
        const channel = MethodChannel('operit/webview_theme');
        tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          channel,
          (_) async => null,
        );
        addTearDown(
          () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
            channel,
            null,
          ),
        );
        final controller = ScrollController(initialScrollOffset: 300);
        addTearDown(controller.dispose);

        /// Toggles boundary handoff on the existing browser instance.
        Widget page(bool interop) => MaterialApp(
          home: SingleChildScrollView(
            controller: controller,
            reverse: reverse,
            child: Column(
              children: [
                const SizedBox(height: 500),
                SizedBox(
                  height: 200,
                  child: ComposeDslWebView(
                    props: {
                      'html': '<p>stable</p>',
                      'height': 200,
                      'nestedScrollInterop': interop,
                    },
                    onAction: (id, [payload]) async => null,
                    hostContext: null,
                  ),
                ),
                const SizedBox(height: 1000),
              ],
            ),
          ),
        );
        await tester.pumpWidget(page(false));
        await tester.pumpAndSettle();
        final bridge =
            platform.controller.channels[composeDslWebViewBridgeChannelName]!;

        /// Delivers the browser's one-way input message without issuing an action RPC.
        void send(String phase, double delta, [int? timeMs]) =>
            bridge.onMessageReceived(
              JavaScriptMessage(
                message: jsonEncode({
                  'type': 'scrollBoundary',
                  'payload': {
                    'phase': phase,
                    'timeMs': timeMs,
                    'delta': delta,
                    'viewportHeight': 200,
                  },
                }),
              ),
            );
        send('wheel', 70);
        await tester.pump();
        expect(controller.offset, 300);
        await tester.pumpWidget(page(true));
        await tester.pumpAndSettle();
        final direction = reverse ? -1 : 1;
        send('wheel', 70);
        await tester.pump();
        expect(controller.offset, 300 + 70 * direction);
        send('wheel', -40);
        await tester.pump();
        expect(controller.offset, 300 + 30 * direction);
        send('start', 0);
        send('move', 30);
        await tester.pump();
        send('end', 0);
        await tester.pumpAndSettle();
        expect(controller.offset, 300 + 60 * direction);
        for (final finish in ['cancel', 'pause', 'fling']) {
          send('start', 0, 0);
          send('move', 18, 16);
          send('move', 18, 32);
          send('move', 18, 48);
          final release = controller.offset;
          send(
            finish == 'cancel' ? 'cancel' : 'end',
            0,
            finish == 'pause' ? 180 : 50,
          );
          await tester.pumpAndSettle();
          final travel = (controller.offset - release) * direction;
          expect(travel, finish == 'fling' ? greaterThan(10) : equals(0));
        }
        expect(platform.controllerCreations, 1);
        expect(platform.controller.htmlLoads, 1);
        await tester.pumpWidget(const SizedBox());
        await tester.pumpAndSettle();
      },
    );
  }

  /// Exercises the native prompt callback with a pending Compose action.
  testWidgets('V1 interface returns the action in the prompt reply', (
    tester,
  ) async {
    final platform = _ThemeTestPlatform();
    WebViewPlatform.instance = platform;
    const channel = MethodChannel('operit/webview_theme');
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (_) async => null);
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    final action = Completer<String>();
    final delivered = <Object?>[];
    final host = ComposeDslWebViewHostContext(
      packageName: 'v1',
      routeInstanceId: 'page',
      executionContextKey: 'v1-prompt',
      runtimeOptionsProvider: () => {},
      onActionResultDelivered: delivered.add,
      dispatchAction: (id, [args]) {
        expect(id, 'read');
        expect(args, ['手记']);
        return action.future;
      },
    );
    ComposeDslWebViewHostRegistry.registerJavascriptInterface(
      executionContextKey: host.executionContextKey,
      controllerKey: 'page',
      interfaceName: 'Host',
      methodActionIds: {'load': 'read'},
    );
    addTearDown(
      () => ComposeDslWebViewHostRegistry.clearExecutionContext(
        host.executionContextKey,
      ),
    );
    await tester.pumpWidget(
      MaterialApp(
        home: ComposeDslWebView(
          props: const {
            'html': '<html><body></body></html>',
            'controller': {
              '__composeWebViewController': true,
              'key': 'page',
              'synchronousInterfaces': true,
            },
          },
          hostContext: host,
          onAction: host.dispatchAction,
        ),
      ),
    );
    await tester.pumpAndSettle();
    final prompt = platform.controller.prompt;
    expect(
      await prompt(
        const JavaScriptTextInputDialogRequest(
          message: 'ordinary',
          url: 'about:blank',
          defaultText: 'untouched',
        ),
      ),
      'untouched',
    );
    final reply = prompt(
      JavaScriptTextInputDialogRequest(
        message: composeDslWebViewInternalBridgeName,
        url: 'about:blank',
        defaultText: jsonEncode({
          'interfaceName': 'Host',
          'methodName': 'load',
          'args': '["手记"]',
        }),
      ),
    );
    const result = '{"success":true}';
    action.complete(result);
    expect(jsonDecode((await reply)!), {'success': true, 'data': result});
    expect(delivered, isEmpty);
    await tester.pump(Duration.zero);
    expect(delivered, [result]);
  });

  testWidgets('one Office quote adds exactly one draft attachment', (
    tester,
  ) async {
    final previousPlatform = WebViewPlatform.instance;
    final platform = _ThemeTestPlatform();
    WebViewPlatform.instance = platform;
    if (previousPlatform != null) {
      addTearDown(() => WebViewPlatform.instance = previousPlatform);
    }
    const themeChannel = MethodChannel('operit/webview_theme');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      themeChannel,
      (_) async => null,
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        themeChannel,
        null,
      ),
    );
    final drafts = <String>[];
    final calls = <String>[];
    void attach(Object? result) {
      if (result case {
        'workspaceFileAction': 'quote',
        'text': final String text,
      }) {
        drafts.add(text);
      }
    }

    Future<Object?> execute(String id, [Object? payload]) async {
      calls.add(id);
      return {'workspaceFileAction': 'quote', 'text': (payload as List).first};
    }

    final host = ComposeDslWebViewHostContext(
      packageName: 'com.operit.office',
      routeInstanceId: 'office',
      executionContextKey: 'office-quote-test',
      dispatchAction: execute,
      runtimeOptionsProvider: () => {},
      onActionResultDelivered: attach,
    );
    late VoidCallback dispose;
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: buildComposeProgramLayoutForTest(
            update: composeTestTransaction(
              reset: true,
              revision: 1,
              rootInstanceId: 'office',
              instances: [
                composeTestInstance(
                  id: 'office',
                  nodeType: 'WebView',
                  props: {
                    'html': '<html><body>Office</body></html>',
                    'controller': {
                      '__composeWebViewController': true,
                      'key': 'office',
                    },
                  },
                ),
              ],
            ),
            hostContext: host,
            // Native controls notify directly; WebView RPC notifies after its response.
            onAction: (id, [payload]) async {
              final result = await execute(id, payload);
              attach(result);
              return result;
            },
            registerDispose: (callback) => dispose = callback,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    ComposeDslWebViewHostRegistry.registerJavascriptInterface(
      executionContextKey: host.executionContextKey,
      controllerKey: 'office',
      interfaceName: 'OfficeHost',
      methodActionIds: {'quote': 'office:quote'},
    );
    final bridge =
        platform.controller.channels[composeDslWebViewBridgeChannelName]!;
    for (var click = 1; click <= 2; click++) {
      bridge.onMessageReceived(
        JavaScriptMessage(
          message: jsonEncode({
            'id': 'quote-$click',
            'type': 'invoke',
            'payload': {
              'interfaceName': 'OfficeHost',
              'methodName': 'quote',
              'args': ['Selected Word text', 'quote-$click'],
            },
          }),
        ),
      );
      await tester.pumpAndSettle();
      expect(calls, List.filled(click, 'office:quote'));
      expect(
        drafts,
        List.filled(click, 'Selected Word text'),
        reason: 'each explicit click must append only one draft attachment',
      );
    }
    await tester.pumpWidget(const SizedBox());
    await tester.pumpAndSettle();
    dispose();
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'voice bubble inline and controller HTML use owner VFS audio resources',
    (tester) async {
      final platform = _ThemeTestPlatform();
      WebViewPlatform.instance = platform;
      const themeChannel = MethodChannel('operit/webview_theme');
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        themeChannel,
        (_) async => null,
      );
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          themeChannel,
          null,
        ),
      );
      final reads = <String>[];
      final host = ComposeDslWebViewHostContext(
        packageName: 'com.operit.voice_bar',
        routeInstanceId: 'voice',
        executionContextKey: 'voice-session',
        dispatchAction: (id, [payload]) async => null,
        runtimeOptionsProvider: () => {},
        readFileBytes: (path) async {
          reads.add(path);
          return Uint8List.fromList([82, 73, 70, 70]);
        },
      );
      const audioPath =
          '/storage/emulated/0/Download/voice_bar_voices/测试%20.wav';
      final html = '<audio id="a" src="${Uri.file(audioPath)}"></audio>';
      await tester.pumpWidget(
        MaterialApp(
          home: ComposeDslWebView(
            props: {
              'html': html,
              'baseUrl': 'file:///android_asset/',
              'controller': {
                '__composeWebViewController': true,
                'key': 'voice-player',
              },
            },
            onAction: (id, [payload]) async => null,
            hostContext: host,
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(platform.controller.resourceHandler, isNotNull);
      Future<void> checkAudio() async {
        final source = html_parser
            .parse(platform.controller.html!)
            .querySelector('audio')!
            .attributes['src']!;
        expect(source, startsWith('https://'));
        expect(platform.controller.htmlBaseUrl, endsWith('/android_asset/'));
        final response = await platform.controller.resourceHandler!(
          WebViewLocalResourceRequest(
            url: source,
            headers: {'Range': 'bytes=0-1'},
          ),
        );
        expect(response.statusCode, 206);
        expect(response.mimeType, 'audio/x-wav');
        expect(response.body, [82, 73]);
        expect(reads.last, audioPath);
      }

      await checkAudio();
      final result = jsonDecode(
        await ComposeDslWebViewHostRegistry.handleControllerCommand(
          jsonEncode({
            'executionContextKey': 'voice-session',
            'key': 'voice-player',
            'command': 'loadHtml',
            'payload': {
              'html': html,
              'options': {'baseUrl': 'file:///android_asset/'},
            },
          }),
        ),
      );
      expect(result['success'], true);
      await checkAudio();
      expect(reads.length, 2);
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
    },
  );

  testWidgets(
    'applies theme before navigation and changes it without reloading',
    (tester) async {
      final platform = _ThemeTestPlatform();
      WebViewPlatform.instance = platform;
      final events = <String>[];
      final ready = Completer<void>();
      platform.controller.events = events;
      const channel = MethodChannel('operit/webview_theme');
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(channel, (
        call,
      ) async {
        expect(call.method, 'setPreferredColorScheme');
        events.add('theme:${call.arguments}');
        await ready.future;
        return null;
      });
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          channel,
          null,
        ),
      );

      /// Rebuilds the inherited app theme while retaining the same browser element.
      Widget screen(Brightness brightness) => MaterialApp(
        theme: ThemeData(brightness: brightness),
        home: ComposeDslWebView(
          props: const {'url': 'https://example.com'},
          onAction: (id, [payload]) async => null,
          hostContext: null,
        ),
      );

      await tester.pumpWidget(screen(Brightness.dark));
      await tester.pump();
      expect(events, ['theme:dark']);
      ready.complete();
      await tester.pumpAndSettle();
      expect(events, [
        'theme:dark',
        'document-start',
        'load:https://example.com',
      ]);
      await tester.pumpWidget(screen(Brightness.light));
      await tester.pumpAndSettle();
      expect(events, [
        'theme:dark',
        'document-start',
        'load:https://example.com',
        'theme:light',
      ]);
      await tester.pumpWidget(screen(Brightness.light));
      await tester.pumpAndSettle();
      expect(events.length, 4);
      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
      expect(events.sublist(events.length - 2), [
        'remove-document-start',
        'dispose',
      ]);
    },
  );
  testWidgets('browser settings apply before navigation and reset in place', (
    tester,
  ) async {
    final platform = _ThemeTestPlatform();
    WebViewPlatform.instance = platform;
    const channel = MethodChannel('operit/webview_theme');
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (_) async => null);
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    final messages = <Object?>[];

    /// Retains the same page while a plugin updates its browser policies.
    Future<void> showPage(Map<String, Object?> settings) async {
      await tester.pumpWidget(
        MaterialApp(
          home: ComposeDslWebView(
            props: {
              'url': 'https://example.com',
              'onConsoleMessage': 'console',
              ...settings,
            },
            onAction: (id, [payload]) async {
              if (id == 'console') messages.add(payload);
              return null;
            },
            hostContext: null,
          ),
        ),
      );
      await tester.pumpAndSettle();
    }

    final controller = platform.controller;
    final ready = Completer<void>();
    controller.settingsReady = ready.future;
    const initial = {'domStorageEnabled': false, 'cacheMode': 'noCache'};
    await showPage({...initial, 'textZoom': 130});
    expect(controller.browserChanges, [
      {'allowFileAccess': true, ...initial},
    ]);
    expect(controller.events, isNot(contains('load:https://example.com')));
    ready.complete();
    await tester.pumpAndSettle();
    platform.navigation.onPageFinished('https://example.com');
    await tester.pumpAndSettle();
    await showPage({
      'textZoom': 115,
      'domStorageEnabled': false,
      'databaseEnabled': true,
      'allowFileAccess': false,
    });
    expect(controller.browserChanges.last, {
      'allowFileAccess': false,
      'cacheMode': null,
      'databaseEnabled': true,
    });
    await showPage({'domStorageEnabled': false, 'databaseEnabled': true});
    expect(controller.browserChanges.last, {'allowFileAccess': true});
    expect(controller.textZoom, [130, 115, 100]);
    expect((messages.single as Map)['message'], contains('databaseEnabled'));
    expect(
      controller.events.where((event) => event.startsWith('load:')),
      hasLength(1),
    );
  });

  testWidgets('navigation awaits channel and native script registration', (
    tester,
  ) async {
    final platform = _ThemeTestPlatform();
    WebViewPlatform.instance = platform;
    final channelReady = Completer<void>();
    final scriptReady = Completer<void>();
    platform.controller.channelRegistration = channelReady.future;
    platform.controller.scriptRegistration = scriptReady.future;
    const themeChannel = MethodChannel('operit/webview_theme');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      themeChannel,
      (_) async => null,
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        themeChannel,
        null,
      ),
    );
    await tester.pumpWidget(
      MaterialApp(
        home: ComposeDslWebView(
          props: const {'url': 'https://example.com'},
          onAction: (id, [payload]) async => null,
          hostContext: null,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(platform.controller.events, isEmpty);
    channelReady.complete();
    await tester.pumpAndSettle();
    expect(platform.controller.events, ['document-start']);
    scriptReady.complete();
    await tester.pumpAndSettle();
    expect(platform.controller.events, [
      'document-start',
      'load:https://example.com',
    ]);
    await tester.pumpWidget(const SizedBox());
    await tester.pumpAndSettle();
    expect(platform.controller.events, [
      'document-start',
      'load:https://example.com',
      'remove-document-start',
      'dispose',
    ]);
  });
  testWidgets('sliver WebView pages fill and resize without reloading', (
    tester,
  ) async {
    final previousPlatform = WebViewPlatform.instance;
    final platform = _ThemeTestPlatform();
    WebViewPlatform.instance = platform;
    if (previousPlatform != null) {
      addTearDown(() => WebViewPlatform.instance = previousPlatform);
    }
    const channel = MethodChannel('operit/webview_theme');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      channel,
      (_) async => null,
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        channel,
        null,
      ),
    );
    final height = ValueNotifier(400.0);
    addTearDown(height.dispose);
    final content = buildComposeDslHostForTest(
      node: {
        'type': 'Box',
        'props': {'fillMaxSize': true},
        'children': [
          {
            'type': 'WebView',
            'props': {'fillMaxSize': true, 'url': 'https://example.com'},
          },
        ],
      },
      contentBuilder: (context, content) => content.sliver,
      hostContext: ComposeDslWebViewHostContext(
        packageName: 'regression',
        routeInstanceId: 'sidebar-page',
        executionContextKey: 'sidebar-webview',
        dispatchAction: (id, [payload]) async => null,
        runtimeOptionsProvider: () => {},
      ),
    );
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Center(
            child: ValueListenableBuilder<double>(
              valueListenable: height,
              child: content,
              builder: (context, extent, child) => SizedBox(
                width: 320,
                height: extent,
                child: CustomScrollView(
                  slivers: [
                    const SliverToBoxAdapter(child: SizedBox(height: 48)),
                    child!,
                    const SliverToBoxAdapter(child: Text('Plugin footer')),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final browser = find.byType(ComposeDslWebView);
    final element = tester.element(browser);
    expect(tester.getSize(browser), const Size(320, 352));
    height.value = 250;
    await tester.pumpAndSettle();
    expect(tester.getSize(browser), const Size(320, 202));
    expect(tester.element(browser), same(element));
    expect(find.byType(Scrollable), findsOneWidget);
    expect(
      platform.controller.events.where(
        (event) => event == 'load:https://example.com',
      ),
      hasLength(1),
    );
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox());
    await tester.pumpAndSettle();
  });

  testWidgets('DSL action errors do not dispose or reload the mounted WebView', (
    tester,
  ) async {
    final platform = _ThemeTestPlatform();
    WebViewPlatform.instance = platform;
    final actions = <Object?>[];
    const channel = MethodChannel('operit/webview_theme');
    tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
      channel,
      (_) async => null,
    );
    addTearDown(
      () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        channel,
        null,
      ),
    );
    final host = ComposeDslWebViewHostContext(
      packageName: 'regression',
      routeInstanceId: 'page',
      executionContextKey: 'webview-error',
      dispatchAction: (id, [payload]) async {
        actions.add(payload);
        return null;
      },
      runtimeOptionsProvider: () => {},
    );
    const tree = <String, Object?>{
      'type': 'WebView',
      'props': {
        'url': 'https://example.com',
        'onLifecycleEvent': {'__actionId': 'lifecycle'},
      },
      'children': [],
    };

    /// Drives actual error presentation without replacing the production WebView widget.
    Future<void> show(String? error) async {
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: buildComposeDslHostForTest(
              node: tree,
              hostContext: host,
              error: error,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
    }

    await show(null);
    final browser = tester.element(find.byType(ComposeDslWebView));
    actions.clear();
    for (var index = 0; index < 3; index++) {
      await show('compose action not found: __action_3');
      expect(find.text('compose action not found: __action_3'), findsOneWidget);
      expect(tester.element(find.byType(ComposeDslWebView)), same(browser));
      await show(null);
      expect(tester.element(find.byType(ComposeDslWebView)), same(browser));
    }
    expect(actions, isEmpty);
    expect(
      platform.controller.events
          .where((event) => event == 'load:https://example.com')
          .length,
      1,
    );
    expect(
      platform.controller.events,
      allOf(
        isNot(contains('remove-document-start')),
        isNot(contains('dispose')),
      ),
    );
    await tester.pumpWidget(const SizedBox());
    await tester.pumpAndSettle();
    expect(platform.controller.events.last, 'dispose');
    expect(actions, isNotEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'program WebView resolves navigation and interception callbacks after parameter updates',
    (tester) async {
      final platform = _ThemeTestPlatform();
      WebViewPlatform.instance = platform;
      const themeChannel = MethodChannel('operit/webview_theme');
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        themeChannel,
        (_) async => null,
      );
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          themeChannel,
          null,
        ),
      );
      final calls = <(String, Object?)>[];
      final delivered = <Object?>[];
      final options = <String, Object?>{'scope': 'workflow'};
      final host = ComposeDslWebViewHostContext(
        packageName: 'com.operit.workflow',
        routeInstanceId: 'workflow',
        executionContextKey: 'workflow-session',
        runtimeOptionsProvider: () => options,
        onActionResultDelivered: delivered.add,
        dispatchAction: (id, [payload]) async {
          calls.add((id, payload));
          switch (id) {
            case 'navigation:first':
            case 'navigation:second':
              return {'action': 'cancel'};
            case 'resource:first':
            case 'resource:second':
              return {
                'action': 'respond',
                'response': {
                  'statusCode': 200,
                  'mimeType': 'text/html',
                  'base64': base64Encode(utf8.encode('<html>$id</html>')),
                },
              };
            case 'controller:method':
              return {'value': 7};
            default:
              throw StateError('Unexpected source callback: $id');
          }
        },
      );

      /// Replaces source callbacks while retaining the same Flutter WebView occurrence.
      compose_buffer.ToolPkgComposeDslInstance source(String generation) =>
          composeTestInstance(
            id: 'web',
            nodeType: 'WebView',
            props: {
              'key': 'workflow-web',
              'url': 'https://workflow.operit.local/',
              'onShouldOverrideUrlLoading': {
                '__actionId': 'navigation:$generation',
              },
              'onInterceptRequest': {'__actionId': 'resource:$generation'},
            },
          );
      late void Function(core.ToolPkgComposeDslTransaction) apply;
      late VoidCallback dispose;
      final body = buildComposeProgramLayoutForTest(
        update: composeTestTransaction(
          reset: true,
          revision: 1,
          rootInstanceId: 'web',
          instances: [source('first')],
        ),
        hostContext: host,
        registerApply: (callback) => apply = callback,
        registerDispose: (callback) => dispose = callback,
      );
      await tester.pumpWidget(MaterialApp(home: Scaffold(body: body)));
      await tester.pumpAndSettle();
      final view = tester.widget<ComposeDslWebView>(
        find.byType(ComposeDslWebView),
      );
      final occurrence = tester.element(find.byType(ComposeDslWebView));
      final browserWidget = tester.widget(find.byType(WebViewWidget));
      final navigationId =
          (view.props['onShouldOverrideUrlLoading'] as Map)['__actionId']
              as String;
      final interceptionId =
          (view.props['onInterceptRequest'] as Map)['__actionId'] as String;
      expect(navigationId, startsWith('@program:'));
      expect(interceptionId, startsWith('@program:'));
      final mappedUrl = platform.controller.events
          .singleWhere((value) => value.startsWith('load:'))
          .substring(5);
      final navigation = platform.navigation.onNavigationRequest;
      final resource = platform.controller.resourceHandler!;
      for (final generation in ['first', 'second']) {
        if (generation == 'second') {
          apply(
            composeTestTransaction(
              reset: false,
              revision: 2,
              rootInstanceId: 'web',
              instances: [source(generation)],
            ),
          );
          await tester.pumpAndSettle();
          expect(
            tester.element(find.byType(ComposeDslWebView)),
            same(occurrence),
          );
          expect(
            tester.widget(find.byType(WebViewWidget)),
            same(browserWidget),
          );
          expect(platform.controllerCreations, 1);
        }
        expect(
          await navigation(
            NavigationRequest(url: mappedUrl, isMainFrame: true),
          ),
          NavigationDecision.prevent,
        );
        expect(calls.last.$1, 'navigation:$generation');
        expect((calls.last.$2 as Map)['url'], 'https://workflow.operit.local/');
        final response = await resource(
          WebViewLocalResourceRequest(url: mappedUrl, isMainFrame: true),
        );
        expect(response.statusCode, 200);
        expect(response.mimeType, 'text/html');
        expect(utf8.decode(response.body), '<html>resource:$generation</html>');
        expect(calls.last.$1, 'resource:$generation');
        expect((calls.last.$2 as Map)['url'], 'https://workflow.operit.local/');
      }
      final boundHost = tester
          .widget<ComposeDslWebView>(find.byType(ComposeDslWebView))
          .hostContext!;
      final queuedNavigation = await view.hostContext!.executeAction(
        actionId: navigationId,
      );
      expect(queuedNavigation.message, isNull);
      expect(queuedNavigation.actionResult, {'action': 'cancel'});
      expect(calls.last.$1, 'navigation:second');
      final queuedInterception = await view.hostContext!.executeAction(
        actionId: interceptionId,
      );
      expect(queuedInterception.message, isNull);
      expect(calls.last.$1, 'resource:second');
      expect(boundHost.packageName, host.packageName);
      expect(boundHost.routeInstanceId, host.routeInstanceId);
      expect(boundHost.executionContextKey, host.executionContextKey);
      expect(boundHost.clients, same(host.clients));
      expect(boundHost.runtimeOptionsProvider(), same(options));
      expect(
        boundHost.onActionResultDelivered,
        same(host.onActionResultDelivered),
      );
      expect(
        (await boundHost.executeAction(
          actionId: 'controller:method',
        )).actionResult,
        {'value': 7},
      );
      expect(calls.every((call) => !call.$1.startsWith('@program:')), isTrue);
      expect(
        platform.controller.events.where((value) => value.startsWith('load:')),
        hasLength(1),
      );
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pumpAndSettle();
      dispose();
    },
  );

  // Dialog routes must preserve the platform view and its loaded page on every host.
  testWidgets(
    'keeps the WebView mounted and visible beneath dialog routes',
    (tester) async {
      final platform = _ThemeTestPlatform();
      WebViewPlatform.instance = platform;
      const channel = MethodChannel('operit/webview_theme');
      tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
        channel,
        (_) async => null,
      );
      addTearDown(
        () => tester.binding.defaultBinaryMessenger.setMockMethodCallHandler(
          channel,
          null,
        ),
      );

      await tester.pumpWidget(
        MaterialApp(
          home: ComposeDslWebView(
            props: const {'url': 'https://example.com'},
            onAction: (id, [payload]) async => null,
            hostContext: null,
          ),
        ),
      );
      await tester.pumpAndSettle();

      final webView = find.byType(WebViewWidget);
      expect(webView, findsOneWidget);
      final element = tester.element(webView);
      final events = List<String>.of(platform.controller.events);
      final context = tester.element(find.byType(ComposeDslWebView));
      unawaited(
        showDialog<void>(
          context: context,
          builder: (_) => const AlertDialog(title: Text('dialog')),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('dialog'), findsOneWidget);
      expect(webView, findsOneWidget);
      expect(tester.element(webView), same(element));
      expect(platform.controller.events, events);

      Navigator.of(context).pop();
      await tester.pumpAndSettle();
      expect(webView, findsOneWidget);
      expect(tester.element(webView), same(element));
      expect(platform.controller.events, events);

      await tester.pumpWidget(const SizedBox());
      await tester.pumpAndSettle();
    },
    variant: TargetPlatformVariant(TargetPlatform.values.toSet()),
  );
}

class _ThemeTestPlatform extends WebViewPlatform {
  int controllerCreations = 0;
  final controller = _ThemeTestController();
  late _ThemeTestDelegate navigation;

  /// Returns one stable browser for the lifecycle test.
  @override
  PlatformWebViewController createPlatformWebViewController(
    PlatformWebViewControllerCreationParams params,
  ) {
    controllerCreations++;
    return controller;
  }

  /// Creates a no-op delegate because this test does not emulate page events.
  @override
  PlatformNavigationDelegate createPlatformNavigationDelegate(
    PlatformNavigationDelegateCreationParams params,
  ) => navigation = _ThemeTestDelegate(params);

  /// Renders an inert view while exercising the production browser controller.
  @override
  PlatformWebViewWidget createPlatformWebViewWidget(
    PlatformWebViewWidgetCreationParams params,
  ) => _ThemeTestWidget(params);
}

class _ThemeTestWidget extends PlatformWebViewWidget {
  /// Creates a native-view placeholder.
  _ThemeTestWidget(super.params) : super.implementation();

  /// Avoids native view composition during widget tests.
  @override
  Widget build(BuildContext context) => const SizedBox.expand();
}

class _ThemeTestController extends PlatformWebViewController {
  /// Creates a controller that uses the real native theme channel contract.
  _ThemeTestController()
    : super.implementation(const PlatformWebViewControllerCreationParams());
  List<String> events = [];
  Future<void> channelRegistration = Future<void>.value();
  Future<void> scriptRegistration = Future<void>.value();
  WebViewLocalResourceHandler? resourceHandler;
  String? html;
  String? htmlBaseUrl;
  int htmlLoads = 0;
  final channels = <String, JavaScriptChannelParams>{};

  /// Exposes the current test navigation to the page-finished handler.
  @override
  Future<String?> currentUrl() async => 'https://example.com';

  /// The test page has no title.
  @override
  Future<String?> getTitle() async => null;

  /// No previous navigation exists in the test view.
  @override
  Future<bool> canGoBack() async => false;

  /// No subsequent navigation exists in the test view.
  @override
  Future<bool> canGoForward() async => false;

  final textZoom = <int>[];

  /// Records the independent text zoom across navigation and property updates.
  @override
  Future<void> setTextZoom(int value) async => textZoom.add(value);

  final browserChanges = <Map<String, Object?>>[];
  Future<void> settingsReady = Future.value();

  /// Records native changes and reports a setting unavailable on the test host.
  @override
  Future<Set<String>> applyBrowserSettings(Map<String, Object?> changes) async {
    browserChanges.add(changes);
    await settingsReady;
    return {if (changes.containsKey('databaseEnabled')) 'databaseEnabled'};
  }

  /// Exposes the shared resource-handler contract without creating a native browser.
  @override
  String get localResourceScheme => 'https';

  /// Retains the production resource callback for request interception tests.
  @override
  Future<void> setLocalResourceHandler(
    WebViewLocalResourceHandler? handler,
  ) async {
    resourceHandler = handler;
  }

  /// Records navigation for detecting unexpected page reloads.
  @override
  Future<void> loadRequest(LoadRequestParams params) async {
    events.add('load:${params.uri}');
  }

  /// Records inline documents and rejects blank navigation during teardown.
  @override
  Future<void> loadHtmlString(String html, {String? baseUrl}) async {
    htmlLoads++;
    expect(html, isNot('<html></html>'));
    this.html = html;
    htmlBaseUrl = baseUrl;
  }

  /// Records controller teardown after the page's registrations are removed.
  @override
  Future<void> dispose() async {
    expect(resourceHandler, isNull);
    events.add('dispose');
  }

  /// Emulates native registration before the first page is permitted to load.
  @override
  Future<String> addUserScript(WebViewUserScript userScript) async {
    expect(
      userScript.injectionTime,
      WebViewUserScriptInjectionTime.documentStart,
    );
    expect(userScript.forMainFrameOnly, false);
    expect(userScript.source, contains('var initialInterfaces'));
    events.add('document-start');
    await scriptRegistration;
    return 'test-document-start-script';
  }

  /// Verifies ownership-based cleanup of the native document-start handle.
  @override
  Future<void> removeUserScript(String identifier) async {
    expect(identifier, 'test-document-start-script');
    events.add('remove-document-start');
  }

  /// Accepts page bridge injection.
  @override
  Future<void> runJavaScript(String javaScript) async {}

  /// Accepts the page's JavaScript policy.
  @override
  Future<void> setJavaScriptMode(JavaScriptMode mode) async {}

  /// Accepts the page's background color.
  @override
  Future<void> setBackgroundColor(Color color) async {}

  /// Accepts the page's navigation delegate.
  @override
  Future<void> setPlatformNavigationDelegate(
    PlatformNavigationDelegate handler,
  ) async {}

  /// Accepts the page bridge channel.
  @override
  Future<void> addJavaScriptChannel(JavaScriptChannelParams params) {
    channels[params.name] = params;
    return channelRegistration;
  }

  /// Accepts console observation.
  @override
  Future<void> setOnConsoleMessage(
    void Function(JavaScriptConsoleMessage) callback,
  ) async {}

  /// Accepts permission observation.
  @override
  Future<void> setOnPlatformPermissionRequest(
    void Function(PlatformWebViewPermissionRequest) callback,
  ) async {}

  /// Accepts native alert handling.
  @override
  Future<void> setOnJavaScriptAlertDialog(
    Future<void> Function(JavaScriptAlertDialogRequest) callback,
  ) async {}

  /// Accepts native confirmation handling.
  @override
  Future<void> setOnJavaScriptConfirmDialog(
    Future<bool> Function(JavaScriptConfirmDialogRequest) callback,
  ) async {}

  late Future<String?> Function(JavaScriptTextInputDialogRequest) prompt;

  /// Retains the prompt callback for interface invocation tests.
  @override
  Future<void> setOnJavaScriptTextInputDialog(
    Future<String?> Function(JavaScriptTextInputDialogRequest) callback,
  ) async {
    prompt = callback;
  }

  final viewportChanges = <(bool, int)>[];

  /// Records viewport requests alongside the number of documents already loaded.
  @override
  Future<void> setUseWideViewPort(bool use) async {
    viewportChanges.add((use, htmlLoads));
  }

  /// Accepts zoom configuration.
  @override
  Future<void> enableZoom(bool enabled) async {}

  /// Accepts vertical scrollbar configuration.
  @override
  Future<void> setVerticalScrollBarEnabled(bool enabled) async {}

  /// Accepts horizontal scrollbar configuration.
  @override
  Future<void> setHorizontalScrollBarEnabled(bool enabled) async {}
}

class _ThemeTestDelegate extends PlatformNavigationDelegate {
  /// Creates a delegate with inert callbacks.
  _ThemeTestDelegate(super.params) : super.implementation();
  late NavigationRequestCallback onNavigationRequest;
  late PageEventCallback onPageFinished;

  /// Accepts navigation request callbacks.
  @override
  Future<void> setOnNavigationRequest(
    NavigationRequestCallback callback,
  ) async {
    onNavigationRequest = callback;
  }

  /// Accepts page start callbacks.
  @override
  Future<void> setOnPageStarted(PageEventCallback callback) async {}

  /// Accepts page completion callbacks.
  @override
  Future<void> setOnPageFinished(PageEventCallback callback) async {
    onPageFinished = callback;
  }

  /// Accepts loading progress callbacks.
  @override
  Future<void> setOnProgress(ProgressCallback callback) async {}

  /// Accepts resource failure callbacks.
  @override
  Future<void> setOnWebResourceError(WebResourceErrorCallback callback) async {}

  /// Accepts URL change callbacks.
  @override
  Future<void> setOnUrlChange(UrlChangeCallback callback) async {}

  /// Accepts HTTP authentication callbacks.
  @override
  Future<void> setOnHttpAuthRequest(HttpAuthRequestCallback callback) async {}

  /// Accepts HTTP error callbacks.
  @override
  Future<void> setOnHttpError(HttpResponseErrorCallback callback) async {}

  /// Accepts certificate error callbacks.
  @override
  Future<void> setOnSSlAuthError(SslAuthErrorCallback callback) async {}
}
