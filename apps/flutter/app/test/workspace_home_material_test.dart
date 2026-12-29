import 'dart:convert';
import 'dart:io';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceHomeContent.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceOverviewModels.dart';
import 'package:operit2/ui/features/chat/components/workspace/terminal/WorkspaceTerminalSessions.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgUiLauncherScreen.dart';
import 'package:operit2/ui/features/packages/screens/ToolPkgComposeDslWebView.dart';

final _reviewFixture =
    jsonDecode(File('test/fixtures/change_review_home.json').readAsStringSync())
        as Map<String, dynamic>;

/// Exercises the native overview layout and its existing workspace callbacks.
void main() {
  testWidgets(
    'paired named directories show storage tags and prevent a third internal area',
    (tester) async {
      final fixture = _HomeFixture();
      addTearDown(fixture.dispose);
      const shared = WorkspaceMountedFolder(
        name: '仓库',
        path: '/operitapp/workspaces/仓库',
        relativePath: '仓库',
      );
      const local = WorkspaceMountedFolder(
        name: '仓库（非共享）',
        path: 'owner://operitapp/data/data/local_workspaces/仓库',
        relativePath: '仓库（非共享）',
      );
      await tester.pumpWidget(fixture.app(folders: [shared, local]));
      await tester.pumpAndSettle();
      expect(find.text('仓库'), findsNWidgets(2));
      expect(find.text('共享'), findsOneWidget);
      expect(find.text('非共享'), findsOneWidget);
      await tester.ensureVisible(find.byTooltip('挂载文件夹'));
      await tester.tap(find.byTooltip('挂载文件夹'));
      await tester.pumpAndSettle();
      final item = find.widgetWithText(
        PopupMenuItem<WorkspaceFolderAction>,
        '创建内部工作区',
      );
      expect(
        tester.widget<PopupMenuItem<WorkspaceFolderAction>>(item).enabled,
        isFalse,
      );
      expect(tester.takeException(), isNull);
    },
  );

  for (final width in <double>[280, 400]) {
    testWidgets('device surface actions fit a narrow home at $width', (
      tester,
    ) async {
      final fixture = _HomeFixture();
      addTearDown(fixture.dispose);
      tester.view.physicalSize = Size(width, 1000);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      await tester.pumpWidget(fixture.app(deviceSurface: true, scale: 1.5));
      await tester.pumpAndSettle();
      await tester.scrollUntilVisible(find.byTooltip('打开本设备'), 100);
      await tester.tap(find.byTooltip('打开本设备'));
      expect(fixture.calls.last, 'device');
      await tester.tap(find.byTooltip('设备空间界面'));
      expect(fixture.calls.last, 'choose-device');
      expect(tester.takeException(), isNull);
    });
  }
  testWidgets(
    'terminal plus creates locally and the arrow opens device sessions',
    (tester) async {
      final fixture = _HomeFixture();
      addTearDown(fixture.dispose);
      await tester.pumpWidget(fixture.app());
      await tester.pumpAndSettle();
      await tester.scrollUntilVisible(find.byTooltip('新建终端'), 80);
      await tester.tap(find.byTooltip('新建终端'));
      expect(fixture.calls.last, 'terminal');
      await tester.tap(find.byTooltip('设备空间终端'));
      expect(fixture.calls.last, 'choose-terminal');
      expect(tester.takeException(), isNull);
    },
  );
  for (final brightness in Brightness.values) {
    for (final width in <double>[280, 400, 900]) {
      for (final scale in <double>[1, 1.5]) {
        testWidgets('overview fits $width / $brightness / text scale $scale', (
          tester,
        ) async {
          final fixture = _HomeFixture();
          addTearDown(fixture.dispose);
          tester.view.physicalSize = Size(width, 1000);
          tester.view.devicePixelRatio = 1;
          addTearDown(tester.view.resetPhysicalSize);
          addTearDown(tester.view.resetDevicePixelRatio);
          await tester.pumpWidget(
            fixture.app(brightness: brightness, scale: scale),
          );
          await tester.pumpAndSettle();

          expect(find.text('查看文件改动与对比'), findsOneWidget);
          expect(find.byType(Card), findsNWidgets(4));
          expect(
            tester
                .widgetList<Card>(find.byType(Card))
                .every((card) => card.color == Colors.transparent),
            isTrue,
          );
          expect(find.text('代码变更'), findsOneWidget);
          expect(find.text('就绪'), findsNothing);
          expect(find.text('0 个终端'), findsNothing);
          expect(find.text('0 个浏览器'), findsNothing);
          expect(find.text('挂载新目录'), findsNothing);
          expect(find.text('新建终端会话'), findsNothing);
          expect(find.text('新建浏览器页面'), findsNothing);
          expect(find.byTooltip('新建终端'), findsOneWidget);
          expect(find.byTooltip('新建浏览器页面'), findsOneWidget);
          expect(find.byIcon(Icons.add_rounded), findsNWidgets(3));
          expect(find.text('项目目录'), findsOneWidget);
          expect(find.byTooltip('挂载文件夹'), findsOneWidget);
          expect(find.text('终端工件'), findsOneWidget);
          expect(find.text('浏览器工件'), findsOneWidget);
          expect(find.text('终端工件 (PTY)'), findsNothing);
          expect(find.text('浏览器工件 (WebView)'), findsNothing);
          final terminalIcon = tester.widget<Icon>(
            find.byIcon(Icons.terminal_rounded).first,
          );
          final context = tester.element(find.byType(WorkspaceHomeContent));
          expect(
            terminalIcon.color,
            Theme.of(context).colorScheme.onSurfaceVariant,
          );
          expect(tester.takeException(), isNull);
        });
      }
    }
  }

  for (final brightness in Brightness.values) {
    for (final size in <Size>[
      Size(280, 640),
      Size(400, 800),
      Size(900, 700),
      Size(640, 240),
    ]) {
      for (final scale in <double>[1, 1.5, 2]) {
        testWidgets('unbound home fits $size / $brightness / scale $scale', (
          tester,
        ) async {
          final fixture = _HomeFixture();
          addTearDown(fixture.dispose);
          tester.view.physicalSize = size;
          tester.view.devicePixelRatio = 1;
          addTearDown(tester.view.resetPhysicalSize);
          addTearDown(tester.view.resetDevicePixelRatio);
          await tester.pumpWidget(
            fixture.app(
              brightness: brightness,
              scale: scale,
              bound: false,
              fileDirectory: '/operitapp/outputs/2026-11-04_20-19-26-115',
            ),
          );
          await tester.pumpAndSettle();

          expect(find.text('工作区（可选）'), findsOneWidget);
          expect(find.byType(MenuAnchor), findsNothing);
          expect(find.text('代码变更'), findsNothing);
          expect(find.byTooltip('挂载文件夹'), findsNothing);
          expect(find.text('当前对话未绑定工作区'), findsNothing);
          for (final (action, call) in <(Finder, String)>[
            (find.widgetWithText(FilledButton, '创建工作区'), 'create'),
            (find.widgetWithText(TextButton, '选择现有工作区'), 'choose'),
            (find.byTooltip('新建终端'), 'terminal'),
            (find.byTooltip('新建浏览器页面'), 'browser'),
          ]) {
            await tester.scrollUntilVisible(action, 80);
            await tester.pumpAndSettle();
            if (tester.widget(action) is ButtonStyleButton) {
              expect(tester.getSize(action).height, greaterThanOrEqualTo(40));
            }
            await tester.tap(action);
            expect(fixture.calls.last, call);
          }
          expect(find.byType(Card), findsNWidgets(2));
          expect(find.text('终端工件'), findsOneWidget);
          expect(find.text('浏览器工件'), findsOneWidget);
          expect(tester.takeException(), isNull);
        });
      }
    }
  }

  testWidgets('binding keeps live tools available across workspace changes', (
    tester,
  ) async {
    final fixture = _HomeFixture();
    addTearDown(fixture.dispose);
    fixture.terminals.value = 1;
    fixture.browsers.value = 1;
    fixture.sessions.value = const <WorkspaceTerminalSessionInfo>[
      WorkspaceTerminalSessionInfo(
        sessionId: 'standalone',
        sessionName: 'Standalone terminal',
        platform: 'host',
        terminal: 'shell',
        terminalType: 'shell',
        sessionKind: 'pty',
        workingDir: '/operitapp/data',
        commandRunning: false,
      ),
    ];
    for (final bound in <bool>[false, true, false]) {
      await tester.pumpWidget(fixture.app(bound: bound));
      await tester.pumpAndSettle();
      expect(find.text('创建工作区'), bound ? findsNothing : findsOneWidget);
      expect(
        find.text(_HomeFixture.name),
        bound ? findsOneWidget : findsNothing,
      );
      expect(find.text('Standalone terminal'), findsOneWidget);
      expect(find.text('终端工件'), findsOneWidget);
      expect(find.text('浏览器工件'), findsOneWidget);
      await tester.tap(find.text('Standalone terminal'));
      await tester.tap(find.text('管理全部'));
      await tester.tap(find.byTooltip('新建终端'));
      await tester.tap(find.byTooltip('新建浏览器页面'));
      expect(fixture.calls.sublist(fixture.calls.length - 4), <String>[
        'select:standalone',
        'browsers',
        'terminal',
        'browser',
      ]);
      expect(tester.takeException(), isNull);
    }
  });

  testWidgets('compact review and session creation preserve their callbacks', (
    tester,
  ) async {
    final fixture = _HomeFixture();
    addTearDown(fixture.dispose);
    await tester.pumpWidget(fixture.app());
    await tester.tap(find.text('代码变更'));
    await tester.tap(find.byTooltip('新建终端'));
    await tester.tap(find.byTooltip('新建浏览器页面'));
    expect(fixture.calls, <String>['review', 'terminal', 'browser']);
  });

  testWidgets('folders and their add action live only in the lower card', (
    tester,
  ) async {
    final fixture = _HomeFixture();
    addTearDown(fixture.dispose);
    await tester.pumpWidget(fixture.app());
    final folder = find.text('项目目录');
    final addFolder = find.byTooltip('挂载文件夹');
    expect(folder, findsOneWidget);
    expect(find.text('/operitapp/workspaces/project'), findsOneWidget);
    expect(find.text('切换工作区'), findsNothing);
    expect(find.text('挂载新文件夹'), findsNothing);
    expect(
      tester.getCenter(addFolder).dx,
      greaterThan(tester.getCenter(find.text('文件夹')).dx),
    );
    expect(
      tester.getCenter(addFolder).dy,
      greaterThan(tester.getCenter(find.text('浏览器工件')).dy),
    );
    await tester.ensureVisible(folder);
    await tester.tap(folder);
    await tester.ensureVisible(addFolder);
    await tester.tap(addFolder);
    await tester.pumpAndSettle();
    await tester.tap(find.text('挂载存储目录'));
    await tester.pumpAndSettle();
    expect(fixture.calls, <String>['folder', 'mount']);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'unbound output directory opens through the existing file browser callback',
    (tester) async {
      final fixture = _HomeFixture();
      addTearDown(fixture.dispose);
      const output = '/operitapp/outputs/2026-11-04_01-52-04-000';
      await tester.pumpWidget(fixture.app(bound: false, fileDirectory: output));
      await tester.pumpAndSettle();
      expect(find.textContaining(output), findsOneWidget);
      expect(find.text('工作区（可选）'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('chat-output-directory')));
      expect(fixture.openedFolder!.path, output);
      expect(fixture.openedFolder!.relativePath, '');
      expect(fixture.calls, ['folder']);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('workspace menu contains only a native unbind item', (
    tester,
  ) async {
    final fixture = _HomeFixture();
    addTearDown(fixture.dispose);
    await tester.pumpWidget(fixture.app());
    await tester.tap(find.text(_HomeFixture.name));
    await tester.pumpAndSettle();
    expect(find.byType(MenuItemButton), findsOneWidget);
    expect(find.text('切换工作区'), findsNothing);
    expect(find.text('挂载新文件夹'), findsNothing);
    expect(find.text('项目目录'), findsOneWidget);
    final unbind = find.widgetWithText(MenuItemButton, '解除绑定');
    expect(unbind, findsOneWidget);
    expect(
      tester.getCenter(find.byIcon(Icons.link_off_rounded)).dx,
      lessThan(tester.getCenter(find.text('解除绑定')).dx),
    );
    await tester.tap(unbind);
    await tester.pumpAndSettle();
    expect(fixture.calls, <String>['unbind']);
    expect(find.byType(MenuItemButton), findsNothing);
    expect(tester.takeException(), isNull);
  });

  for (final state in <String>['loading', 'error', 'empty']) {
    testWidgets('folder $state state keeps mounting available', (tester) async {
      final fixture = _HomeFixture();
      addTearDown(fixture.dispose);
      await tester.pumpWidget(
        fixture.app(
          folders: const <WorkspaceMountedFolder>[],
          foldersLoading: state == 'loading',
          foldersError: state == 'error' ? 'Folder request failed' : null,
        ),
      );
      expect(
        find.text(switch (state) {
          'loading' => '正在加载文件夹…',
          'error' => 'Folder request failed',
          'empty' => '暂无挂载的文件夹',
          _ => throw StateError('Unknown folder test state'),
        }),
        findsOneWidget,
      );
      final addFolder = find.byTooltip('挂载文件夹');
      await tester.ensureVisible(addFolder);
      await tester.tap(addFolder);
      await tester.pumpAndSettle();
      await tester.tap(find.text('挂载存储目录'));
      await tester.pumpAndSettle();
      expect(fixture.calls, <String>['mount']);
      expect(tester.takeException(), isNull);
    });
  }

  for (final bound in <bool>[false, true]) {
    testWidgets('live terminal rows retain actions / bound $bound', (
      tester,
    ) async {
      final fixture = _HomeFixture();
      addTearDown(fixture.dispose);
      await tester.pumpWidget(fixture.app(bound: bound));
      fixture.terminals.value = 4;
      fixture.sessions.value = <WorkspaceTerminalSessionInfo>[
        for (var index = 0; index < 4; index++)
          WorkspaceTerminalSessionInfo(
            sessionId: '$index',
            sessionName: 'session-$index',
            platform: 'host',
            terminal: 'shell',
            terminalType: 'shell',
            sessionKind: 'pty',
            workingDir: '/operitapp/workspaces/project',
            commandRunning: false,
          ),
      ];
      await tester.pumpAndSettle();
      expect(find.text('4 个运行中'), findsNothing);
      expect(find.byTooltip('新建终端'), findsOneWidget);
      expect(find.text('session-2'), findsOneWidget);
      expect(find.text('session-3'), findsNothing);
      expect(find.text('切换'), findsNothing);
      await tester.tap(find.text('session-0'));
      final close = find.semantics.byLabel('关闭终端会话 session-0');
      expect(
        close.evaluate().single.getSemanticsData().flagsCollection.isButton,
        isTrue,
      );
      tester.semantics.tap(close);
      await tester.pump();
      expect(find.text('4 个终端'), findsNothing);
      expect(find.text('管理全部'), findsOneWidget);
      await tester.tap(find.text('管理全部'));
      expect(fixture.calls, <String>['select:0', 'close:0', 'terminals']);

      fixture.terminals.value = 0;
      fixture.sessions.value = const <WorkspaceTerminalSessionInfo>[];
      await tester.pumpAndSettle();
      expect(find.text('暂无运行中的终端会话'), findsOneWidget);
      expect(find.text('管理全部'), findsNothing);
      expect(tester.takeException(), isNull);
    });

    testWidgets('session management before row details / bound $bound', (
      tester,
    ) async {
      final fixture = _HomeFixture();
      addTearDown(fixture.dispose);
      await tester.pumpWidget(fixture.app(bound: bound));
      fixture.terminals.value = 2;
      fixture.browsers.value = 1;
      await tester.pumpAndSettle();
      expect(find.text('2 个运行中'), findsNothing);
      expect(find.text('1 个打开'), findsNothing);
      expect(find.byIcon(Icons.add_rounded), findsNWidgets(3));
      expect(find.text('暂无运行中的终端会话'), findsNothing);
      expect(find.text('暂无打开的浏览器页面'), findsNothing);
      expect(find.text('管理全部'), findsNWidgets(2));
      await tester.tap(find.text('管理全部').first);
      await tester.tap(find.text('管理全部').last);
      expect(fixture.calls, <String>['terminals', 'browsers']);
      expect(tester.takeException(), isNull);
    });
  }
}

class _HomeFixture {
  static const name = 'Operit2Bug / a deliberately long workspace title';
  static const folder = WorkspaceMountedFolder(
    name: '项目目录',
    path: '/operitapp/workspaces/project',
    relativePath: '.',
  );
  final terminals = ValueNotifier<int>(0);
  final browsers = ValueNotifier<int>(0);
  final sessions = ValueNotifier<List<WorkspaceTerminalSessionInfo>>(
    const <WorkspaceTerminalSessionInfo>[],
  );
  final calls = <String>[];
  WorkspaceMountedFolder? openedFolder;

  /// Mounts the actual overview with a Material theme and no runtime requests.
  Widget app({
    Brightness brightness = Brightness.light,
    double scale = 1,
    bool bound = true,
    bool deviceSurface = false,
    List<WorkspaceMountedFolder> folders = const <WorkspaceMountedFolder>[
      folder,
    ],
    bool foldersLoading = false,
    String? foldersError,
    String? fileDirectory,
  }) {
    return MaterialApp(
      locale: const Locale('zh'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      theme: ThemeData(
        useMaterial3: true,
        colorScheme: ColorScheme.fromSeed(
          seedColor: const Color(0xff386a54),
          brightness: brightness,
        ),
      ),
      builder: (context, child) => MediaQuery(
        data: MediaQuery.of(
          context,
        ).copyWith(textScaler: TextScaler.linear(scale)),
        child: child!,
      ),
      home: Scaffold(
        body: WorkspaceHomeContent(
          workspacePath: bound
              ? '/operitapp/workspaces/project/with/a/long/directory/path'
              : null,
          fileDirectory: fileDirectory,
          workspaceUsage: bound
              ? WorkspaceOverviewUsage(
                  workspaceName: name,
                  conversationCount: 2,
                  contributions: const WorkspaceContributionsReady([]),
                  mountedFolders: folders,
                  mountedFoldersLoading: foldersLoading,
                  mountedFoldersError: foldersError,
                )
              : WorkspaceOverviewUsage.empty,
          terminalSessionCountListenable: terminals,
          browserSessionCountListenable: browsers,
          terminalSessionsListenable: sessions,
          onOpenFolder: (folder) {
            openedFolder = folder;
            calls.add('folder');
          },
          onAddFolder: (_) => calls.add('mount'),
          onCreateWorkspace: () => calls.add('create'),
          onChooseExistingWorkspace: () => calls.add('choose'),
          onUnbindWorkspace: () => calls.add('unbind'),
          onOpenTerminal: () => calls.add('terminal'),
          onChooseTerminal: () => calls.add('choose-terminal'),
          onOpenDeviceSurface: deviceSurface ? () => calls.add('device') : null,
          onChooseDeviceSurface: deviceSurface
              ? () => calls.add('choose-device')
              : null,
          onOpenTerminalSessions: () => calls.add('terminals'),
          onOpenBrowserSessions: () => calls.add('browsers'),
          onOpenBrowser: () => calls.add('browser'),
          onSelectTerminalSession: (session) =>
              calls.add('select:${session.sessionId}'),
          onCloseTerminalSession: (session) =>
              calls.add('close:${session.sessionId}'),
          pluginContent: Padding(
            padding: const EdgeInsets.only(bottom: 12),
            child: buildComposeDslLayoutForTest(
              node: _reviewFixture,
              hostContext: ComposeDslWebViewHostContext(
                packageName: 'com.operit.change_review',
                routeInstanceId: 'home-test',
                executionContextKey: 'home-test',
                dispatchAction: (_, [payload]) async {
                  calls.add('review');
                  return null;
                },
                runtimeOptionsProvider: () => {},
              ),
              splitMarkdownContent: (_) async => [],
              onTextInput: (_, _) async => null,
            ),
          ),
        ),
      ),
    );
  }

  /// Releases only the listenables owned by this fixture.
  void dispose() {
    terminals.dispose();
    browsers.dispose();
    sessions.dispose();
  }
}
