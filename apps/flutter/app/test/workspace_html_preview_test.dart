import 'support/native_sidebar_bridge.dart';

import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:html/parser.dart' as html_parser;
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/code_editor/CodeEditorInput.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceFilePreviewContent.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceFileOpener.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceTabModels.dart';
import 'package:operit2/ui/features/chat/components/workspace/file_preview/WorkspaceTextDocument.dart';
import 'package:operit2/ui/common/components/AdaptiveSidePanel.dart';
import 'package:operit2/ui/features/chat/components/workspace/html_preview/WorkspaceHtmlPreviewServer.dart';
import 'package:operit2/ui/features/chat/components/workspace/html_preview/WorkspaceHtmlPreviewTheme.dart';
import 'package:operit2/ui/features/chat/components/workspace/html_preview/WorkspaceHtmlPreviewWidget.dart';
import 'package:operit2/ui/main/components/DrawerConversationState.dart';
import 'package:operit2/ui/main/layout/PhoneLayout.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:webview_all/webview_all.dart';
import 'package:webview_flutter_platform_interface/webview_flutter_platform_interface.dart';

Future<Uint8List> _readFile(String path) async => Uint8List(0);

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(ClientLogger.initialize);

  test(
    'preview embeds the local theme engine without changing the report',
    () async {
      const html =
          '<!doctype html><style>body{color:#19324b}</style><h1>Report</h1>';
      final document = html_parser.parse(
        await applyWorkspaceHtmlPreviewTheme(html),
      );
      expect(document.querySelector('style')!.text, 'body{color:#19324b}');
      expect(document.querySelector('h1')!.text, 'Report');
      expect(
        document.querySelector('script')!.text,
        contains('DarkReader.auto({});'),
      );
    },
  );

  testWidgets(
    'HTML preview reads its draft and returns to the same editor history',
    (tester) async {
      final originalPlatform = WebViewPlatform.instance;
      final platform = _PreviewPlatform();
      WebViewPlatform.instance = platform;
      if (originalPlatform != null) {
        addTearDown(() => WebViewPlatform.instance = originalPlatform);
      }
      final document = WorkspaceTextDocument('<h1>original</h1>');
      var tab = WorkspaceTab(
        kind: WorkspaceTabKind.filePreview,
        title: 'index.html',
        icon: Icons.description,
        filePath: '/site/index.html',
        previewKind: WorkspaceFilePreviewKind.html,
        fileOpener: const WorkspaceFileOpener.builtIn(
          WorkspaceFilePreviewKind.html,
        ),
        textDocument: document,
      );
      late StateSetter update;
      final resources = <String>[];
      await tester.pumpWidget(
        OperitTheme(
          initialThemePreferenceSnapshot:
              UserPreferencesManager.defaultThemePreferenceSnapshot,
          initialThemeIsReady: false,
          unconfiguredChildEnabled: true,
          hostInteractionHostsEnabled: false,
          child: MaterialApp(
            theme: ThemeData.dark(),
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            supportedLocales: AppLocalizations.supportedLocales,
            home: Scaffold(
              body: StatefulBuilder(
                builder: (context, setState) {
                  update = setState;
                  return WorkspaceFilePreviewContent(
                    tab: tab,
                    htmlPreviewServer: _PreviewServer(),
                    onReadWorkspaceFileBytes: (path) async {
                      resources.add(path);
                      return Uint8List.fromList([1, 2]);
                    },
                    onWriteWorkspaceFileBytes: (_, _) async {},
                    onOpenWorkspaceFile: (_) async =>
                        throw StateError('External open'),
                    onOpenBrowser: ({url, localFilePath, workspaceHtmlPath}) {},
                    splitMarkdownContent: (_) async => [],
                  );
                },
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.byType(WorkspaceHtmlPreviewWidget), findsOneWidget);
      expect(platform.controller.colorSchemes, [Brightness.dark]);
      expect(platform.controller.backgroundColor, const Color(0xff181a1b));
      expect(find.byType(CodeEditorInput), findsNothing);
      update(
        () => tab = tab.withFileOpener(
          const WorkspaceFileOpener.builtIn(WorkspaceFilePreviewKind.text),
          document,
        ),
      );
      await tester.pumpAndSettle();
      final input = tester.state<CodeEditorInputState>(
        find.byType(CodeEditorInput),
      );
      final controller = tester
          .widget<CodeEditorInput>(find.byType(CodeEditorInput))
          .controller;
      input.requestKeyboard();
      await tester.pump(const Duration(milliseconds: 600));
      tester.testTextInput.enterText('<h1>draft</h1>');
      await tester.pump(const Duration(milliseconds: 600));
      await tester.pump();
      update(
        () => tab = tab.withFileOpener(
          const WorkspaceFileOpener.builtIn(WorkspaceFilePreviewKind.html),
          document,
        ),
      );
      await tester.pumpAndSettle();
      final preview = tester.widget<WorkspaceHtmlPreviewWidget>(
        find.byType(WorkspaceHtmlPreviewWidget),
      );
      expect(
        utf8.decode(await preview.onReadWorkspaceFileBytes('site/index.html')),
        '<h1>draft</h1>',
      );
      expect(await preview.onReadWorkspaceFileBytes('site/style.css'), [1, 2]);
      expect(resources, ['/site/style.css']);
      update(
        () => tab = tab.withFileOpener(
          const WorkspaceFileOpener.builtIn(WorkspaceFilePreviewKind.text),
          document,
        ),
      );
      await tester.pumpAndSettle();
      final editor = tester.widget<CodeEditorInput>(
        find.byType(CodeEditorInput),
      );
      expect(editor.controller, same(controller));
      expect(editor.controller.text, '<h1>draft</h1>');
      editor.undoController.undo();
      await tester.pumpAndSettle();
      expect(document.text, '<h1>original</h1>');
      expect(tester.takeException(), isNull);
    },
    variant: TargetPlatformVariant.only(TargetPlatform.android),
  );

  for (final target in [TargetPlatform.android, TargetPlatform.iOS]) {
    for (final animate in [false, true]) {
      testWidgets(
        'phone preview owns touch gestures and retains its view (effects: $animate)',
        (tester) async {
          tester.view.devicePixelRatio = 1;
          tester.view.physicalSize = const Size(390, 844);
          addTearDown(tester.view.resetDevicePixelRatio);
          addTearDown(tester.view.resetPhysicalSize);
          final originalPlatform = WebViewPlatform.instance;
          final platform = _PreviewPlatform();
          WebViewPlatform.instance = platform;
          if (originalPlatform != null) {
            addTearDown(() => WebViewPlatform.instance = originalPlatform);
          }
          final drawerOpen = ValueNotifier(false);
          final conversations = ValueNotifier(
            const DrawerConversationState(loading: false),
          );
          addTearDown(drawerOpen.dispose);
          addTearDown(conversations.dispose);
          var ancestorDrags = 0;
          final server = _PreviewServer();

          Widget screen(
            String path, {
            Brightness brightness = Brightness.light,
          }) => OperitTheme(
            initialThemePreferenceSnapshot:
                UserPreferencesManager.defaultThemePreferenceSnapshot,
            initialThemeIsReady: false,
            unconfiguredChildEnabled: true,
            hostInteractionHostsEnabled: false,
            child: PhoneLayout(
              bridge: NativeSidebarBridge(),
              drawerWidth: 280,
              drawerOpenState: drawerOpen,
              drawerConversationState: conversations,
              enableNavigationAnimation: animate,
              navigationEntries: const [],
              pluginSidebarEntries: const [],
              selectedRouteId: 'chat',
              onOpenDrawer: () => drawerOpen.value = true,
              onCloseDrawer: () => drawerOpen.value = false,
              onNavigationEntrySelected: (_) {},
              onConversationActivated: () {},
              content: AdaptiveSidePanel(
                open: true,
                animate: false,
                onOpenChanged: (_) {},
                panel: GestureDetector(
                  onVerticalDragUpdate: (_) => ancestorDrags++,
                  child: Theme(
                    data: ThemeData(brightness: brightness),
                    child: WorkspaceHtmlPreviewWidget(
                      relativePath: path,
                      previewServer: server,
                      onReadWorkspaceFileBytes: _readFile,
                    ),
                  ),
                ),
                child: const SizedBox.expand(),
              ),
            ),
          );

          await tester.pumpWidget(screen('index.html'));
          await tester.pumpAndSettle();
          expect(platform.controller.loads.single.path, '/index.html');
          expect(platform.widgetCreations, 1);
          final view = tester.widget<WebViewWidget>(find.byType(WebViewWidget));
          expect(view.gestureRecognizers.single.type, EagerGestureRecognizer);
          final element = tester.element(find.byType(WebViewWidget));
          final initialBuilds = platform.widgetBuilds;

          expect(platform.controller.backgroundColor, Colors.white);
          await tester.pumpWidget(
            screen('index.html', brightness: Brightness.dark),
          );
          await tester.pumpAndSettle();
          expect(platform.controller.colorSchemes, [
            Brightness.light,
            Brightness.dark,
          ]);
          expect(platform.controller.backgroundColor, const Color(0xff181a1b));
          expect(platform.controller.loads, hasLength(1));
          expect(tester.element(find.byType(WebViewWidget)), same(element));
          await tester.pumpWidget(screen('index.html'));
          await tester.pumpAndSettle();
          expect(platform.controller.colorSchemes.last, Brightness.light);
          expect(platform.controller.backgroundColor, Colors.white);
          expect(platform.controller.loads, hasLength(1));
          expect(platform.widgetBuilds, initialBuilds);

          // The fake platform surface uses the production recognizer factories.
          // These drags must not reach the parent or open the phone drawer.
          await tester.drag(find.byType(WebViewWidget), const Offset(0, -180));
          await tester.drag(find.byType(WebViewWidget), const Offset(130, 20));
          await tester.pumpAndSettle();
          expect(ancestorDrags, 0);
          expect(drawerOpen.value, isFalse);

          platform.delegate.started!('http://127.0.0.1:8093/index.html');
          await tester.pump();
          expect(find.byType(CircularProgressIndicator), findsOneWidget);
          platform.controller.backAvailable = true;
          platform.delegate.finished!('http://127.0.0.1:8093/index.html');
          await tester.pumpAndSettle();
          expect(find.byType(CircularProgressIndicator), findsNothing);
          expect(platform.widgetCreations, 1);
          expect(platform.widgetBuilds, initialBuilds);
          expect(tester.element(find.byType(WebViewWidget)), same(element));

          // Keep the native view mounted even while navigation is pending.
          final pendingLoad = Completer<void>();
          platform.controller.pendingLoad = pendingLoad.future;
          await tester.pumpWidget(screen('other.html'));
          await tester.pump();
          expect(platform.controller.loads.last.path, '/other.html');
          expect(find.byType(CircularProgressIndicator), findsOneWidget);
          expect(tester.element(find.byType(WebViewWidget)), same(element));
          expect(platform.widgetCreations, 1);
          pendingLoad.complete();
          await tester.pumpAndSettle();
          expect(platform.widgetBuilds, initialBuilds);

          // A slow resource lookup must not overwrite a more recent file.
          platform.controller.pendingLoad = null;
          final slowStart = Completer<void>();
          server.pendingStarts['slow.html'] = slowStart.future;
          await tester.pumpWidget(screen('slow.html'));
          await tester.pumpWidget(screen('latest.html'));
          await tester.pumpAndSettle();
          slowStart.complete();
          await tester.pumpAndSettle();
          expect(platform.controller.loads.last.path, '/latest.html');
          expect(
            platform.controller.loads.map((uri) => uri.path),
            isNot(contains('/slow.html')),
          );
          expect(tester.element(find.byType(WebViewWidget)), same(element));
          expect(platform.controller.disposeCount, 0);

          // Disposing during lookup must not navigate a detached native view.
          final disposedStart = Completer<void>();
          server.pendingStarts['disposed.html'] = disposedStart.future;
          await tester.pumpWidget(screen('disposed.html'));
          await tester.pumpWidget(const SizedBox.shrink());
          disposedStart.complete();
          await tester.pumpAndSettle();
          expect(platform.controller.loads.last.path, '/latest.html');
          expect(platform.controller.disposeCount, 1);
          expect(tester.takeException(), isNull);
        },
        variant: TargetPlatformVariant.only(target),
      );
    }
  }
}

class _PreviewPlatform extends WebViewPlatform {
  late _PreviewController controller;
  late _PreviewDelegate delegate;
  int widgetCreations = 0;
  int widgetBuilds = 0;

  @override
  PlatformWebViewController createPlatformWebViewController(
    PlatformWebViewControllerCreationParams params,
  ) => controller = _PreviewController();

  @override
  PlatformNavigationDelegate createPlatformNavigationDelegate(
    PlatformNavigationDelegateCreationParams params,
  ) => delegate = _PreviewDelegate(params);

  @override
  PlatformWebViewWidget createPlatformWebViewWidget(
    PlatformWebViewWidgetCreationParams params,
  ) {
    widgetCreations++;
    return _PreviewView(params, this);
  }
}

class _PreviewView extends PlatformWebViewWidget {
  _PreviewView(super.params, this.owner) : super.implementation();
  final _PreviewPlatform owner;

  @override
  Widget build(BuildContext context) {
    owner.widgetBuilds++;
    return RawGestureDetector(
      behavior: HitTestBehavior.opaque,
      gestures: {
        for (final factory in params.gestureRecognizers)
          factory.type:
              GestureRecognizerFactoryWithHandlers<EagerGestureRecognizer>(
                () => factory.constructor() as EagerGestureRecognizer,
                (_) {},
              ),
      },
      child: const SizedBox.expand(),
    );
  }
}

class _PreviewController extends PlatformWebViewController {
  _PreviewController()
    : super.implementation(const PlatformWebViewControllerCreationParams());
  final loads = <Uri>[];
  final colorSchemes = <Brightness>[];
  Color? backgroundColor;
  Future<void>? pendingLoad;
  bool backAvailable = false;
  int disposeCount = 0;

  /// Records preview browser disposal without running a native host.
  @override
  Future<void> dispose() async {
    disposeCount++;
  }

  @override
  Future<void> loadRequest(LoadRequestParams params) async {
    loads.add(params.uri);
    await pendingLoad;
  }

  @override
  Future<void> setJavaScriptMode(JavaScriptMode mode) async {}

  /// Records the preferred color scheme sent to the native browser.
  @override
  Future<void> setPreferredColorScheme(Brightness brightness) async {
    colorSchemes.add(brightness);
  }

  /// Records the browser canvas color independently of the page styles.
  @override
  Future<void> setBackgroundColor(Color color) async {
    backgroundColor = color;
  }

  @override
  Future<void> setPlatformNavigationDelegate(
    PlatformNavigationDelegate handler,
  ) async {}
  @override
  Future<bool> canGoBack() async => backAvailable;
  @override
  Future<bool> canGoForward() async => false;
}

class _PreviewDelegate extends PlatformNavigationDelegate {
  _PreviewDelegate(super.params) : super.implementation();
  PageEventCallback? started;
  PageEventCallback? finished;

  @override
  Future<void> setOnPageStarted(PageEventCallback callback) async {
    started = callback;
  }

  @override
  Future<void> setOnPageFinished(PageEventCallback callback) async {
    finished = callback;
  }
}

class _PreviewServer implements WorkspaceHtmlPreviewServer {
  final pendingStarts = <String, Future<void>>{};

  @override
  Future<Uri> start(String entryPath) async {
    await pendingStarts[entryPath];
    return Uri.parse('http://127.0.0.1:8093/$entryPath');
  }

  @override
  Future<void> stop() async {}
}
