import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/foundation.dart';
import 'package:flutter/gestures.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceTabModels.dart';
import 'package:operit2/ui/features/chat/components/workspace/file_preview/WorkspaceTextDocument.dart';
import 'package:flutter/services.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/common/components/M3LoadingIndicator.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceFileBrowserContent.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceFileIcon.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspacePathBar.dart';
import 'package:operit2/ui/features/chat/viewmodel/WorkspaceFileModels.dart';

class _SyncBridge extends Fake implements OperitRuntimeBridge {
  /// Returns usage only for the synced folder, never the selected mount.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    expectSync(request.methodName, 'workspaceSyncUsage');
    expectSync(
      (request.args as Map)['path'],
      '/operitapp/workspaces/shared-folder',
    );
    return encodeCoreLink({
      'Ok': {
        'usedBytes': 1048576,
        'blockedFiles': 0,
        'policy': {
          'version': 1,
          'maxFileBytes': 16777216,
          'maxTotalBytes': 268435456,
          'exclude': <String>[],
          'ignoreFiles': <String>[],
        },
      },
    });
  }
}

WorkspaceFileEntry _entry(String path, {bool folder = false}) =>
    WorkspaceFileEntry(
      name: path.split('/').last,
      path: '/workspace/demo/$path',
      relativePath: path,
      isDirectory: folder,
      size: 0,
      lastModified: '',
      syncPolicyValid: null,
    );

Widget _app(Widget child, {double textScale = 1}) => OperitTheme(
  initialThemePreferenceSnapshot:
      UserPreferencesManager.defaultThemePreferenceSnapshot,
  initialThemeIsReady: false,
  unconfiguredChildEnabled: true,
  hostInteractionHostsEnabled: false,
  child: MaterialApp(
    locale: const Locale('zh'),
    supportedLocales: AppLocalizations.supportedLocales,
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(
        context,
      ).copyWith(textScaler: TextScaler.linear(textScale)),
      child: child!,
    ),
    home: Scaffold(body: child),
  ),
);

void main() {
  final fixtures = <String, List<WorkspaceFileEntry>>{
    '': [
      _entry('README.md'),
      _entry('src', folder: true),
      _entry('assets', folder: true),
      _entry('package.json'),
    ],
    'src': [_entry('src/main.dart'), _entry('src/lib', folder: true)],
    'src/lib': [_entry('src/lib/tree.ts')],
    'assets': [_entry('assets/logo.png'), _entry('assets/guide.pdf')],
  };

  Future<void> mount(
    WidgetTester tester, {
    Future<List<WorkspaceFileEntry>> Function(String)? list,
    Future<void> Function(WorkspaceFileEntry)? open,
    Future<void> Function(String)? openExternally,
    double textScale = 1,
    WorkspaceFileMutation? mutate,
    WorkspaceFileClipboard? clipboard,
    bool protectWorkspaceRoots = false,
    String expandedPath = '',
    ValueListenable<int>? fileChanges,
  }) async {
    await tester.pumpWidget(
      _app(
        WorkspaceFileBrowserContent(
          clients: GeneratedCoreProxyClients(_SyncBridge()),
          initiallyExpandedPath: expandedPath,
          rootLabel: '/workspace/demo',
          rootRelativePath: '',
          onListWorkspaceFiles: list ?? (path) async => fixtures[path] ?? [],
          onOpenFile: open ?? (_) async {},
          onOpenWorkspaceFile: openExternally,
          onMutateWorkspaceFile: mutate,
          fileClipboard: clipboard,
          protectWorkspaceRoots: protectWorkspaceRoots,
          fileChanges: fileChanges,
        ),
        textScale: textScale,
      ),
    );
    await tester.pumpAndSettle();
  }

  testWidgets('workspace sync usage follows the shared root from every mount', (
    tester,
  ) async {
    final changes = ValueNotifier(0);
    addTearDown(changes.dispose);

    /// Lists one shared root alongside local and external mounts.
    Future<List<WorkspaceFileEntry>> list(String path) async => path.isNotEmpty
        ? []
        : [
            _entry('external', folder: true),
            _entry('local', folder: true),
            WorkspaceFileEntry(
              name: 'shared-folder',
              path: '/operitapp/workspaces/shared-folder',
              relativePath: 'shared-folder',
              isDirectory: true,
              size: 0,
              lastModified: '',
              syncPolicyValid: changes.value > 0,
            ),
          ];
    await mount(
      tester,
      protectWorkspaceRoots: true,
      fileChanges: changes,
      list: list,
    );
    expect(find.textContaining('.operit/sync.json'), findsOneWidget);
    expect(find.text('shared-folder'), findsOneWidget);
    changes.value++;
    await tester.pumpAndSettle();
    expect(find.textContaining('.operit/sync.json'), findsNothing);
    expect(find.text('1 MiB / 256 MiB'), findsOneWidget);
    for (final path in ['external', 'local', 'shared-folder']) {
      await mount(
        tester,
        protectWorkspaceRoots: true,
        list: list,
        expandedPath: path,
      );
      expect(find.text('1 MiB / 256 MiB'), findsOneWidget);
      expect(find.byTooltip('同步设置'), findsOneWidget);
    }
    final browser = tester.getRect(find.byType(WorkspaceFileBrowserContent));
    final toolbar = tester.getRect(find.byType(WorkspacePathBar));
    final footer = tester.getRect(find.byTooltip('同步设置'));
    expect(toolbar.top, browser.top);
    expect(footer.bottom, browser.bottom);
    expect(footer.height, lessThanOrEqualTo(40));
    await tester.tap(find.text('1 MiB / 256 MiB'));
    await tester.pumpAndSettle();
    expect(find.text('同步设置'), findsOneWidget);
  });
  testWidgets('an unavailable preview displays the file operation error', (
    tester,
  ) async {
    await mount(tester, open: (_) async => throw StateError('device offline'));
    await tester.tap(find.text('README.md'));
    await tester.pumpAndSettle();
    expect(find.textContaining('device offline'), findsOneWidget);
    expect(tester.takeException(), isNull);
  });

  testWidgets('long press opens compact actions without opening the file', (
    tester,
  ) async {
    var opened = false;
    await mount(
      tester,
      open: (_) async => opened = true,
      mutate: (_, _, _) async {},
    );
    await tester.longPress(find.text('README.md'));
    await tester.pumpAndSettle();
    for (final label in ['重命名', '复制', '剪切', '粘贴', '删除']) {
      expect(find.text(label), findsOneWidget);
    }
    expect(opened, isFalse);
    final material = find
        .ancestor(of: find.text('复制'), matching: find.byType(Material))
        .first;
    expect(tester.getSize(material).width, lessThanOrEqualTo(156));
    expect(tester.takeException(), isNull);
  });

  for (final secondaryClick in [false, true]) {
    testWidgets(
      '${secondaryClick ? 'secondary click' : 'long press'} opens the listed file in another app without mutation access',
      (tester) async {
        const path = 'source-node:/operitapp/workspaces/demo/archive.zip';
        final opened = <String>[];
        var previewOpened = false;
        await mount(
          tester,
          list: (_) async => [
            const WorkspaceFileEntry(
              name: 'archive.zip',
              path: path,
              relativePath: 'demo/archive.zip',
              isDirectory: false,
              size: 0,
              lastModified: '',
              syncPolicyValid: null,
            ),
          ],
          open: (_) async => previewOpened = true,
          openExternally: (path) async => opened.add(path),
        );
        if (secondaryClick) {
          await tester.tap(
            find.text('archive.zip'),
            buttons: kSecondaryMouseButton,
          );
        } else {
          await tester.longPress(find.text('archive.zip'));
        }
        await tester.pumpAndSettle();
        expect(find.text('用其他应用打开'), findsOneWidget);
        expect(find.text('删除'), findsNothing);
        expect(opened, isEmpty);
        expect(previewOpened, isFalse);
        await tester.tap(find.text('用其他应用打开'));
        await tester.pumpAndSettle();
        expect(opened, [path]);
        expect(previewOpened, isFalse);
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets('folder actions do not offer external file opening', (
    tester,
  ) async {
    await mount(
      tester,
      openExternally: (_) async => fail('A directory must not open as a file'),
      mutate: (_, _, _) async {},
    );
    await tester.longPress(find.text('src'));
    await tester.pumpAndSettle();
    expect(find.text('用其他应用打开'), findsNothing);
    expect(find.text('重命名'), findsOneWidget);
  });

  testWidgets('external file opening awaits the host and reports failures', (
    tester,
  ) async {
    final pending = Completer<void>();
    var calls = 0;
    await mount(
      tester,
      openExternally: (_) {
        calls++;
        return pending.future;
      },
    );
    await tester.longPress(find.text('README.md'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('用其他应用打开'));
    await tester.pumpAndSettle();
    await tester.longPress(find.text('README.md'));
    await tester.pumpAndSettle();
    final action = find
        .ancestor(
          of: find.text('正在打开文件…'),
          matching: find.byWidgetPredicate((widget) => widget is PopupMenuItem),
        )
        .first;
    expect(tester.widget<PopupMenuItem<dynamic>>(action).enabled, isFalse);
    expect(calls, 1);
    await tester.tapAt(const Offset(780, 580));
    await tester.pumpAndSettle();
    pending.completeError(StateError('External application is unavailable'));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('External application is unavailable'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
    await tester.longPress(find.text('README.md'));
    await tester.pumpAndSettle();
    expect(find.text('用其他应用打开'), findsOneWidget);
  });

  testWidgets(
    'secondary click deletes files immediately and refreshes the tree',
    (tester) async {
      final entries = [_entry('README.md')];
      final calls = <String>[];
      await mount(
        tester,
        list: (_) async => List.of(entries),
        mutate: (operation, path, destination) async {
          calls.add('${operation.name}:$path');
          entries.clear();
        },
      );
      await tester.tap(find.text('README.md'), buttons: kSecondaryMouseButton);
      await tester.pumpAndSettle();
      await tester.tap(find.text('删除'));
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsNothing);
      expect(calls, ['delete:README.md']);
      expect(find.text('README.md'), findsNothing);
    },
  );

  testWidgets('folder deletion requires confirmation and cancel preserves it', (
    tester,
  ) async {
    var deleted = false;
    await mount(tester, mutate: (_, _, _) async => deleted = true);
    Future<void> requestDelete() async {
      await tester.longPress(find.text('src'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('删除'));
      await tester.pumpAndSettle();
    }

    await requestDelete();
    expect(find.text('删除文件夹？'), findsOneWidget);
    expect(deleted, isFalse);
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();
    expect(deleted, isFalse);
    await requestDelete();
    await tester.tap(find.widgetWithText(FilledButton, '删除'));
    await tester.pumpAndSettle();
    expect(deleted, isTrue);
  });

  testWidgets('rename validates leaf names and submits the new sibling path', (
    tester,
  ) async {
    final calls = <String>[];
    await mount(
      tester,
      mutate: (operation, path, destination) async {
        calls.add('${operation.name}:$path:$destination');
      },
    );
    await tester.longPress(find.text('README.md'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('重命名'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), '../oops');
    await tester.tap(find.widgetWithText(FilledButton, '重命名'));
    await tester.pumpAndSettle();
    expect(calls, isEmpty);
    expect(find.text('请输入有效名称，不能包含路径分隔符。'), findsOneWidget);
    await tester.enterText(find.byType(TextField), 'guide.md');
    await tester.tap(find.widgetWithText(FilledButton, '重命名'));
    await tester.pumpAndSettle();
    expect(calls, ['move:README.md:guide.md']);
    expect(tester.takeException(), isNull);
  });

  testWidgets('copy beside original chooses a free name and preserves suffix', (
    tester,
  ) async {
    final calls = <String>[];
    await mount(
      tester,
      list: (_) async => [_entry('README.md'), _entry('README（副本 1）.md')],
      mutate: (operation, path, destination) async =>
          calls.add('${operation.name}:$path:$destination'),
    );
    await tester.longPress(find.text('README.md'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('复制'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('demo'), buttons: kSecondaryMouseButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('粘贴'));
    await tester.pumpAndSettle();
    expect(calls, ['copy:README.md:README（副本 2）.md']);
  });

  testWidgets(
    'desktop clipboard follows keyboard selection and Explorer changes',
    (tester) async {
      const channel = MethodChannel('operit/runtime');
      final messenger = tester.binding.defaultBinaryMessenger;
      var revision = 1;
      var cut = false;
      var paths = <String>[];
      final events = <String>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        if (call.method == 'readWorkspaceClipboard') {
          return {'revision': revision, 'paths': paths, 'cut': cut};
        }
        expect(call.method, 'clearClipboardCut');
        expect(call.arguments, {'revision': revision});
        events.add('clear');
        return null;
      });
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
      final clipboard = WorkspaceFileClipboard(
        publishFile: (path, move) async {
          events.add('publish:$path:$move');
          paths = ['/project/$path'];
          cut = move;
          return ++revision;
        },
        importFiles: (directory, files, move) async {
          events.add('import:$directory:${files.join(',')}:$move');
        },
      );
      addTearDown(clipboard.dispose);
      await mount(
        tester,
        clipboard: clipboard,
        mutate: (operation, path, destination) async {
          events.add('${operation.name}:$path:$destination');
        },
      );

      /// Sends a single desktop shortcut to the focused tree.
      Future<void> shortcut(LogicalKeyboardKey key) async {
        await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
        await tester.sendKeyEvent(key);
        await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
        await tester.pumpAndSettle();
      }

      await tester.tap(find.text('README.md'));
      await tester.pumpAndSettle();
      await shortcut(LogicalKeyboardKey.keyC);
      await shortcut(LogicalKeyboardKey.keyX);
      await tester.tap(find.text('src'));
      await tester.pumpAndSettle();
      await shortcut(LogicalKeyboardKey.keyV);
      expect(events, [
        'publish:README.md:false',
        'publish:README.md:true',
        'move:README.md:src/README.md',
        'clear',
      ]);
      await tester.tap(find.text('README.md'));
      await tester.pumpAndSettle();
      await shortcut(LogicalKeyboardKey.keyC);
      revision++;
      paths = ['/external/a', '/external/b'];
      cut = true;
      await tester.tap(find.text('assets'), buttons: kSecondaryMouseButton);
      await tester.pumpAndSettle();
      await tester.tap(find.text('粘贴'));
      await tester.pumpAndSettle();
      expect(events.sublist(5), [
        'import:assets:/external/a,/external/b:true',
        'clear',
      ]);
      expect(clipboard.value, isNull);
    },
  );

  testWidgets('cut pastes into folder and clears shared clipboard', (
    tester,
  ) async {
    final clipboard = WorkspaceFileClipboard();
    addTearDown(clipboard.dispose);
    final calls = <String>[];
    await mount(
      tester,
      clipboard: clipboard,
      mutate: (operation, path, destination) async {
        calls.add('${operation.name}:$path:$destination');
      },
    );
    await tester.longPress(find.text('README.md'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('剪切'));
    await tester.pumpAndSettle();
    expect(clipboard.value?.cut, isTrue);
    await tester.tap(find.text('src'), buttons: kSecondaryMouseButton);
    await tester.pumpAndSettle();
    await tester.tap(find.text('粘贴'));
    await tester.pumpAndSettle();
    expect(calls, ['move:README.md:src/README.md']);
    expect(clipboard.value, isNull);
  });

  testWidgets('failed paste keeps cut data and displays failure', (
    tester,
  ) async {
    final clipboard = WorkspaceFileClipboard()
      ..value = WorkspaceFileClipboardEntry(_entry('README.md'), cut: true);
    addTearDown(clipboard.dispose);
    await mount(
      tester,
      clipboard: clipboard,
      mutate: (_, _, _) async {
        throw StateError('Name already exists');
      },
    );
    await tester.longPress(find.text('src'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('粘贴'));
    await tester.pumpAndSettle();
    expect(clipboard.value, isNotNull);
    expect(find.textContaining('Name already exists'), findsOneWidget);
  });

  testWidgets('folders cannot be pasted into their own descendants', (
    tester,
  ) async {
    final clipboard = WorkspaceFileClipboard()
      ..value = WorkspaceFileClipboardEntry(
        _entry('src', folder: true),
        cut: true,
      );
    addTearDown(clipboard.dispose);
    await mount(tester, clipboard: clipboard, mutate: (_, _, _) async {});
    await tester.tap(find.text('src'));
    await tester.pumpAndSettle();
    await tester.longPress(find.text('lib'));
    await tester.pumpAndSettle();
    final paste = tester.widget<PopupMenuItem<dynamic>>(
      find.ancestor(
        of: find.text('粘贴'),
        matching: find.byWidgetPredicate((widget) => widget is PopupMenuItem),
      ),
    );
    expect(paste.enabled, isFalse);
  });

  test(
    'moving an open preview preserves unsaved text and zoom on the new path',
    () {
      final document = WorkspaceTextDocument('original')
        ..updateText('unsaved edit')
        ..updateScale(1.5);
      addTearDown(document.dispose);
      final original = WorkspaceTab(
        kind: WorkspaceTabKind.filePreview,
        title: 'old.md',
        icon: Icons.description,
        filePath: 'src/old.md',
        absolutePath: '/workspace/src/old.md',
        textDocument: document,
        previewKind: WorkspaceFilePreviewKind.markdown,
      );
      final moved = original.withFileLocation(
        'docs/new.md',
        '/workspace/docs/new.md',
      );
      expect(moved.filePath, 'docs/new.md');
      expect(moved.absolutePath, '/workspace/docs/new.md');
      expect(moved.title, 'new.md');
      expect(moved.textDocument, same(document));
      expect(moved.textDocument!.text, 'unsaved edit');
      expect(moved.textDocument!.isDirty, isTrue);
      expect(moved.textDocument!.scale, 1.5);
      expect(moved.previewKind, WorkspaceFilePreviewKind.markdown);
    },
  );

  testWidgets('mounted roots allow copying but disable destructive actions', (
    tester,
  ) async {
    await mount(
      tester,
      protectWorkspaceRoots: true,
      list: (_) async => [_entry('project', folder: true)],
      mutate: (_, _, _) async {},
    );
    expect(find.byTooltip('同步设置'), findsNothing);
    await tester.longPress(find.text('project'));
    await tester.pumpAndSettle();
    for (final label in ['重命名', '剪切', '删除', '粘贴']) {
      final item = tester.widget<PopupMenuItem<dynamic>>(
        find.ancestor(
          of: find.text(label),
          matching: find.byWidgetPredicate((widget) => widget is PopupMenuItem),
        ),
      );
      expect(item.enabled, isFalse);
    }
    final copy = tester.widget<PopupMenuItem<dynamic>>(
      find.ancestor(
        of: find.text('复制'),
        matching: find.byWidgetPredicate((widget) => widget is PopupMenuItem),
      ),
    );
    expect(copy.enabled, isTrue);
  });

  for (final scale in [1.0, 2.0]) {
    testWidgets('selected row centers its text and icons at scale $scale', (
      tester,
    ) async {
      await mount(tester, textScale: scale);
      Future<void> checkRow(String name, Finder icon) async {
        await tester.tap(find.text(name));
        await tester.pumpAndSettle();
        final row = find
            .ancestor(of: find.text(name), matching: find.byType(InkWell))
            .first;
        final center = tester.getRect(row).center.dy;
        expect(
          tester.getRect(find.text(name)).center.dy,
          closeTo(center, 0.01),
        );
        expect(
          tester.getRect(find.descendant(of: row, matching: icon)).center.dy,
          closeTo(center, 0.01),
        );
      }

      await checkRow('src', find.byIcon(Icons.folder_open));
      await checkRow('main.dart', find.byType(SvgPicture));
      await checkRow('assets', find.byIcon(Icons.folder_open));
      await checkRow('logo.png', find.byIcon(Icons.image_outlined));
    });
  }

  testWidgets(
    'expands in place, sorts folders first, caches and opens relative files',
    (tester) async {
      final listed = <String>[];
      final opened = <WorkspaceFileEntry>[];
      await mount(
        tester,
        list: (path) async {
          listed.add(path);
          return fixtures[path] ?? [];
        },
        open: (entry) async => opened.add(entry),
      );
      expect(listed, ['']);
      expect(
        tester.getTopLeft(find.text('assets')).dy,
        lessThan(tester.getTopLeft(find.text('src')).dy),
      );
      expect(
        tester.getTopLeft(find.text('src')).dy,
        lessThan(tester.getTopLeft(find.text('package.json')).dy),
      );
      await tester.tap(find.text('src'));
      await tester.pumpAndSettle();
      expect(find.text('assets'), findsOneWidget);
      expect(find.text('main.dart'), findsOneWidget);
      expect(
        tester.widget<WorkspacePathBar>(find.byType(WorkspacePathBar)).path,
        '/workspace/demo',
      );
      await tester.tap(find.text('lib'));
      await tester.pumpAndSettle();
      expect(
        tester.getTopLeft(find.text('tree.ts')).dx,
        greaterThan(tester.getTopLeft(find.text('main.dart')).dx),
      );
      await tester.tap(find.text('tree.ts'));
      await tester.pumpAndSettle();
      expect(opened.single.relativePath, 'src/lib/tree.ts');
      await tester.tap(find.text('src'));
      await tester.pumpAndSettle();
      expect(find.text('tree.ts'), findsNothing);
      await tester.tap(find.text('src'));
      await tester.pumpAndSettle();
      expect(find.text('tree.ts'), findsOneWidget);
      expect(listed, ['', 'src', 'src/lib']);
    },
  );

  testWidgets('refresh keeps expanded branches and replaces cached children', (
    tester,
  ) async {
    var refreshed = false;
    final listed = <String>[];
    await mount(
      tester,
      list: (path) async {
        listed.add(path);
        if (refreshed && path == 'src') return [_entry('src/updated.dart')];
        return fixtures[path] ?? [];
      },
    );
    await tester.tap(find.text('src'));
    await tester.pumpAndSettle();
    refreshed = true;
    await tester.tap(find.byTooltip('刷新'));
    await tester.pumpAndSettle();
    expect(find.text('updated.dart'), findsOneWidget);
    expect(find.text('main.dart'), findsNothing);
    expect(listed, ['', 'src', '', 'src']);
  });

  testWidgets(
    'refresh discards stale child results even when they finish last',
    (tester) async {
      final old = Completer<List<WorkspaceFileEntry>>();
      var requests = 0;
      await mount(
        tester,
        list: (path) async {
          if (path != 'src') return fixtures[path] ?? [];
          requests++;
          return requests == 1 ? old.future : [_entry('src/new.dart')];
        },
      );
      await tester.tap(find.text('src'));
      await tester.pump();
      expect(find.byType(M3LoadingIndicator), findsOneWidget);
      expect(find.text('加载中'), findsOneWidget);
      await tester.tap(find.byTooltip('刷新'));
      await tester.pumpAndSettle();
      expect(find.text('new.dart'), findsOneWidget);
      expect(find.byType(M3LoadingIndicator), findsNothing);
      expect(find.text('加载中'), findsNothing);
      old.complete([_entry('src/stale.dart')]);
      await tester.pumpAndSettle();
      expect(find.text('stale.dart'), findsNothing);
      expect(find.text('new.dart'), findsOneWidget);
    },
  );

  testWidgets(
    'branch failures can be retried and empty folders stay in their branch',
    (tester) async {
      var attempts = 0;
      await mount(
        tester,
        list: (path) async {
          if (path == 'src') {
            if (++attempts == 1) throw StateError('Permission denied');
            return [];
          }
          return fixtures[path] ?? [];
        },
      );
      await tester.tap(find.text('src'));
      await tester.pumpAndSettle();
      expect(find.text('Bad state: Permission denied'), findsOneWidget);
      await tester.tap(find.text('重试'));
      await tester.pumpAndSettle();
      expect(
        find.text(
          AppLocalizations.of(
            tester.element(find.byType(WorkspaceFileBrowserContent)),
          )!.emptyFolder,
        ),
        findsOneWidget,
      );
      expect(find.text('README.md'), findsOneWidget);
      expect(attempts, 2);
    },
  );

  testWidgets(
    'arrow keys traverse the tree, collapse parents and Enter opens files',
    (tester) async {
      final opened = <String>[];
      await mount(
        tester,
        open: (entry) async => opened.add(entry.relativePath),
      );
      await tester.tap(find.text('src'));
      await tester.pumpAndSettle();
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.pumpAndSettle();
      expect(find.text('tree.ts'), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowDown);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.pumpAndSettle();
      expect(opened, ['src/lib/tree.ts']);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowLeft);
      await tester.pumpAndSettle();
      expect(find.text('tree.ts'), findsNothing);
      expect(find.text('main.dart'), findsOneWidget);
    },
  );

  testWidgets('a long filename scrolls to its extension without opening', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(240, 480));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    const name =
        'release-android-arm64-v8a-production-with-debug-symbols-2026-12-23-signed.apk';
    await mount(
      tester,
      list: (_) async => [_entry(name)],
      open: (_) async => fail('unexpected open'),
    );
    final label = find.text(name);
    final viewport = find
        .ancestor(of: label, matching: find.byType(SingleChildScrollView))
        .first;
    expect(
      tester.getTopRight(label).dx,
      greaterThan(tester.getTopRight(viewport).dx),
    );
    await tester.drag(viewport, const Offset(-750, 0));
    await tester.pumpAndSettle();
    expect(
      tester.getTopRight(label).dx,
      closeTo(tester.getTopRight(viewport).dx, 0.1),
    );
  });

  testWidgets('narrow panels support deep paths at large text scales', (
    tester,
  ) async {
    await tester.binding.setSurfaceSize(const Size(240, 650));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    await mount(
      tester,
      textScale: 2,
      list: (path) async {
        final next = path.isEmpty ? 'nested' : '$path/nested';
        return [_entry(next, folder: true)];
      },
    );
    for (var i = 0; i < 7; i++) {
      await tester.tap(find.text('nested').last);
      await tester.pumpAndSettle();
    }
    expect(find.text('nested'), findsNWidgets(8));
    expect(tester.takeException(), isNull);
  });

  testWidgets('refresh errors stay in the file tree and can be retried', (
    tester,
  ) async {
    var missing = false;
    await mount(
      tester,
      list: (_) async {
        if (missing) {
          throw StateError('Directory does not exist: /iCloud/APP查岗');
        }
        return [_entry('README.md')];
      },
    );
    missing = true;
    await tester.tap(find.byTooltip('刷新'));
    // The request can fail before the next frame attaches the tree listener.
    await tester.idle();
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(
      find.byTooltip('Bad state: Directory does not exist: /iCloud/APP查岗'),
      findsOneWidget,
    );
    expect(find.text('重试'), findsOneWidget);
    missing = false;
    await tester.tap(find.text('重试'));
    await tester.pumpAndSettle();
    expect(find.text('README.md'), findsOneWidget);
  });

  testWidgets('synchronous directory failures also stay in the file tree', (
    tester,
  ) async {
    var missing = false;
    await mount(
      tester,
      list: (_) {
        if (missing) throw StateError('Directory unavailable');
        return Future.value([_entry('README.md')]);
      },
    );
    missing = true;
    await tester.tap(find.byTooltip('刷新'));
    await tester.idle();
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.text('重试'), findsOneWidget);
    missing = false;
    await tester.tap(find.text('重试'));
    await tester.pumpAndSettle();
    expect(find.text('README.md'), findsOneWidget);
  });

  testWidgets('directory picker refresh errors stay local and recover', (
    tester,
  ) async {
    var missing = false;
    await tester.pumpWidget(
      _app(
        WorkspaceFileBrowserContent(
          rootLabel: '/',
          rootRelativePath: '/',
          onListWorkspaceFiles: (_) async {
            if (missing) throw StateError('Directory unavailable');
            return [_entry('project', folder: true)];
          },
          onSelectCurrentDirectory: (_) async {},
          onOpenFile: (_) async {},
        ),
      ),
    );
    await tester.pumpAndSettle();
    missing = true;
    await tester.tap(find.byTooltip('刷新'));
    await tester.idle();
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
    expect(find.textContaining('Directory unavailable'), findsOneWidget);
    missing = false;
    await tester.tap(find.byTooltip('刷新'));
    await tester.pumpAndSettle();
    expect(find.text('project'), findsOneWidget);
  });

  testWidgets(
    'root errors allow retry and late loads are safe after disposal',
    (tester) async {
      final pending = Completer<List<WorkspaceFileEntry>>();
      var requests = 0;
      await mount(
        tester,
        list: (path) async {
          if (++requests == 1) throw StateError('Offline');
          return pending.future;
        },
      );
      expect(find.text('重试'), findsOneWidget);
      await tester.tap(find.text('重试'));
      await tester.pump();
      await tester.pumpWidget(_app(const SizedBox()));
      pending.completeError(StateError('Late error'));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('code and non-code files use distinct type icons', (
    tester,
  ) async {
    await tester.pumpWidget(
      _app(
        Row(
          children: [
            buildWorkspaceFileIcon('main.dart'),
            buildWorkspaceFileIcon('index.TS'),
            buildWorkspaceFileIcon('photo.png'),
            buildWorkspaceFileIcon('manual.pdf'),
            buildWorkspaceFileIcon('data.csv'),
            buildWorkspaceFileIcon('backup.zip'),
            buildWorkspaceFileIcon('.env.production'),
          ],
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(SvgPicture), findsNWidgets(2));
    expect(find.byIcon(Icons.image_outlined), findsOneWidget);
    expect(find.byIcon(Icons.picture_as_pdf_outlined), findsOneWidget);
    expect(find.byIcon(Icons.table_chart_outlined), findsOneWidget);
    expect(find.byIcon(Icons.folder_zip_outlined), findsOneWidget);
    expect(find.byIcon(Icons.tune), findsOneWidget);
  });
  testWidgets('expanded directories refresh without losing expansion', (
    tester,
  ) async {
    var changed = false;
    var reads = 0;
    final changes = ValueNotifier<int>(0);
    await mount(
      tester,
      fileChanges: changes,
      list: (path) async {
        reads++;
        if (path == '') return [_entry('src', folder: true)];
        return [_entry(changed ? 'src/new.dart' : 'src/old.dart')];
      },
    );
    await tester.tap(find.text('src'));
    await tester.pumpAndSettle();
    expect(find.text('old.dart'), findsOneWidget);
    final idleReads = reads;
    await tester.pump(const Duration(seconds: 30));
    expect(reads, idleReads);
    changed = true;
    changes.value++;
    await tester.pump();
    await tester.pumpAndSettle();
    expect(find.text('new.dart'), findsOneWidget);
    expect(find.text('old.dart'), findsNothing);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('new file toolbar creates inside the selected folder', (
    tester,
  ) async {
    final operations = <(WorkspaceFileOperation, String)>[];
    await mount(
      tester,
      mutate: (operation, path, destination) async {
        operations.add((operation, path));
      },
    );
    await tester.tap(find.text('src'));
    await tester.pumpAndSettle();
    await tester.tap(find.byIcon(Icons.note_add_outlined));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'created.txt');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(operations, [
      (WorkspaceFileOperation.createFile, 'src/created.txt'),
    ]);
    await tester.pumpWidget(const SizedBox());
  });

  testWidgets('storage picker creates and renames folders before mounting', (
    tester,
  ) async {
    final operations = <(WorkspaceFileOperation, String, String?)>[];
    await tester.pumpWidget(
      _app(
        WorkspaceFileBrowserContent(
          rootLabel: '/',
          rootRelativePath: '/',
          onListWorkspaceFiles: (_) async => [_entry('/storage', folder: true)],
          onOpenFile: (_) async {},
          onSelectCurrentDirectory: (_) async {},
          onMutateWorkspaceFile: (operation, path, destination) async {
            operations.add((operation, path, destination));
          },
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byIcon(Icons.create_new_folder_outlined));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'project');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(operations.last, (
      WorkspaceFileOperation.createDirectory,
      '/project',
      null,
    ));
    await tester.tap(find.byIcon(Icons.edit_outlined).last);
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), 'renamed');
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(operations.last, (
      WorkspaceFileOperation.move,
      '/storage',
      '/renamed',
    ));
    await tester.pumpWidget(const SizedBox());
  });
  testWidgets(
    'all mounts remain available with the requested folder expanded',
    (tester) async {
      await tester.pumpWidget(
        _app(
          WorkspaceFileBrowserContent(
            rootLabel: 'workspace',
            rootRelativePath: '',
            initiallyExpandedPath: 'internal',
            onListWorkspaceFiles: (path) async => switch (path) {
              '' => [
                _entry('internal', folder: true),
                _entry('external', folder: true),
                _entry('mounted', folder: true),
              ],
              'internal' => [_entry('internal/inside.txt')],
              'external' => [_entry('external/outside.txt')],
              _ => [],
            },
            onOpenFile: (_) async {},
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('inside.txt'), findsOneWidget);
      expect(find.text('mounted'), findsOneWidget);
      await tester.tap(find.text('external'));
      await tester.pumpAndSettle();
      expect(find.text('inside.txt'), findsOneWidget);
      expect(find.text('outside.txt'), findsOneWidget);
      await tester.pumpWidget(const SizedBox());
    },
  );
  testWidgets(
    'storage navigation replaces watches and refreshes only on events',
    (tester) async {
      final rootEvents = StreamController<int>.broadcast();
      final childEvents = StreamController<int>.broadcast();
      final reads = <String>[];
      await tester.pumpWidget(
        _app(
          WorkspaceFileBrowserContent(
            rootLabel: '/',
            rootRelativePath: '/',
            onListWorkspaceFiles: (path) async {
              reads.add(path);
              return path == '/' ? [_entry('/storage', folder: true)] : [];
            },
            onWatchDirectory: (path) =>
                path == '/' ? rootEvents.stream : childEvents.stream,
            onOpenFile: (_) async {},
            onSelectCurrentDirectory: (_) async {},
          ),
        ),
      );
      rootEvents.add(0);
      await tester.pumpAndSettle();
      final initialReads = reads.length;
      await tester.pump(const Duration(minutes: 1));
      expect(reads.length, initialReads);
      rootEvents.add(1);
      await tester.pumpAndSettle();
      expect(reads.length, initialReads + 1);
      await tester.tap(find.text('storage'));
      await tester.pumpAndSettle();
      childEvents.add(0);
      await tester.pumpAndSettle();
      expect(rootEvents.hasListener, isFalse);
      final beforeChange = reads.length;
      rootEvents.add(2);
      await tester.pumpAndSettle();
      expect(reads.length, beforeChange);
      childEvents.add(1);
      await tester.pumpAndSettle();
      expect(reads.last, '/storage');
      expect(reads.length, beforeChange + 1);
      await tester.pumpWidget(const SizedBox());
      expect(childEvents.hasListener, isFalse);
      await rootEvents.close();
      await childEvents.close();
    },
  );
}
