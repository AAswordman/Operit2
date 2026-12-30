import 'dart:async';
import 'dart:typed_data';

import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';

import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/host/AppToastController.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    show MessagePart, MessagePartKind;
import 'package:operit2/ui/common/markdown/StreamMarkdownRenderer.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/markdown/MarkdownFileScope.dart';
import 'package:operit2/ui/common/markdown/MarkdownInlineSpannable.dart';
import 'package:operit2/ui/common/markdown/MarkdownLink.dart';
import 'package:operit2/ui/common/markdown/MarkdownNodeGrouper.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceSession.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceTabModels.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceFileAccess.dart';
import 'package:operit2/ui/features/chat/components/workspace/file_preview/WorkspaceOpenOnlyPreview.dart';

void main() {
  test('file destinations support relative paths and virtual file URIs', () {
    for (final (source, expected) in [
      ('xxx.txt', 'xxx.txt'),
      ('../src/main.dart#L12', '../src/main.dart'),
      ('./中文%20文件.txt', '中文 文件.txt'),
      ('file:///mnt/project/中文%20文件.txt', '/mnt/project/中文 文件.txt'),
      ('vfs:///mnt/project/report.pdf', '/mnt/project/report.pdf'),
      ('operit-vfs://mnt/project/archive.zip', '/mnt/project/archive.zip'),
      (
        'origin:/operitapp/outputs/report.txt',
        'origin:/operitapp/outputs/report.txt',
      ),
      (
        '12345678-abcd:/operitapp/outputs/archive.zip',
        '12345678-abcd:/operitapp/outputs/archive.zip',
      ),
    ]) {
      expect(markdownFileLinkPath(source), expected, reason: source);
    }
    for (final source in [
      '',
      '#section',
      '?query=only',
      'https://example.org/a.txt',
      'http://example.org/a.pdf',
      '//example.org/file.txt',
      'mailto:test@example.org',
      'javascript:alert(1)',
      'data:text/plain,test',
      'file://remote-host/file.txt',
    ]) {
      expect(markdownFileLinkPath(source), isNull, reason: source);
    }
  });

  testWidgets('file menu takes precedence only on file links', (tester) async {
    final gestures = MarkdownLinkGestureOwner();
    addTearDown(gestures.dispose);
    final bridge = _FileMenuBridge();
    var messageMenus = 0;
    var previews = 0;

    /// Rebuilds the same span to exercise recognizer reuse.
    Future<void> rightClick(String url) async {
      gestures.beginFrame();
      await tester.pumpWidget(
        MaterialApp(
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          supportedLocales: AppLocalizations.supportedLocales,
          locale: const Locale('en'),
          home: Scaffold(
            body: GestureDetector(
              onSecondaryTap: () => messageMenus++,
              child: MarkdownFileScope(
                basePath: '/outputs',
                nodeId: 'origin',
                clients: GeneratedCoreProxyClients(bridge),
                child: Builder(
                  builder: (context) => Text.rich(
                    buildMarkdownInlineSpannableFromMarkdownNodes(
                      context: context,
                      gestures: gestures,
                      textColor: Colors.black,
                      onLinkClick: (_) => previews++,
                      children: [
                        MarkdownNodeStable(
                          type: MarkdownNodeType.link,
                          content: '',
                          isStreaming: false,
                          linkUrl: url,
                          children: const [
                            MarkdownNodeStable(
                              type: MarkdownNodeType.bold,
                              content: 'ZIP',
                              isStreaming: false,
                            ),
                          ],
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
      gestures.endFrame();
      await tester.tap(
        find.text('ZIP', findRichText: true),
        buttons: kSecondaryMouseButton,
        kind: PointerDeviceKind.mouse,
      );
      await tester.pumpAndSettle();
    }

    await rightClick('my%20file.zip');
    for (final label in ['Show in file manager', 'Open with default app']) {
      final text = find.text(label);
      final item = find.ancestor(
        of: text,
        matching: find.byWidgetPredicate((widget) => widget is PopupMenuItem),
      );
      expect(tester.getSize(item).height, 32);
      expect(tester.getSize(item).width, lessThanOrEqualTo(260));
      expect(tester.widget<Text>(text).style?.fontSize, 12.5);
    }
    expect(find.byIcon(Icons.folder_open_outlined), findsOneWidget);
    expect(find.byIcon(Icons.open_in_new), findsOneWidget);
    await tester.tap(find.text('Show in file manager'));
    await tester.pumpAndSettle();
    expect(bridge.command, [
      'workspace',
      'open-path',
      '/outputs/my file.zip',
      'reveal',
    ]);
    await rightClick('my%20file.zip');
    await tester.tap(find.text('Open with default app'));
    await tester.pumpAndSettle();
    expect(bridge.opened, containsPair('path', 'my file.zip'));
    expect(bridge.opened, containsPair('directory', '/outputs'));
    expect(bridge.opened, containsPair('sourceNode', 'origin'));
    expect(messageMenus, 0);
    expect(previews, 0);
    await rightClick('https://example.org/file.zip');
    expect(messageMenus, 1);
    expect(find.text('Show in file manager'), findsNothing);
  });

  for (final (source, expected, kind) in [
    (
      'xxx.txt',
      '/operitapp/outputs/old/xxx.txt',
      WorkspaceFilePreviewKind.text,
    ),
    (
      '../src/main.dart',
      '/operitapp/outputs/src/main.dart',
      WorkspaceFilePreviewKind.text,
    ),
    (
      './中文%20文件.txt',
      '/operitapp/outputs/old/中文 文件.txt',
      WorkspaceFilePreviewKind.text,
    ),
    (
      './literal%2520%23%3F.txt',
      '/operitapp/outputs/old/literal%20#?.txt',
      WorkspaceFilePreviewKind.text,
    ),
    (
      '%23notes.txt',
      '/operitapp/outputs/old/#notes.txt',
      WorkspaceFilePreviewKind.text,
    ),
    (
      '/mnt/project/README.md',
      '/mnt/project/README.md',
      WorkspaceFilePreviewKind.markdown,
    ),
    (
      'file:///mnt/project/report.pdf',
      '/mnt/project/report.pdf',
      WorkspaceFilePreviewKind.pdf,
    ),
    (
      'vfs:///mnt/project/archive.zip',
      '/mnt/project/archive.zip',
      WorkspaceFilePreviewKind.binary,
    ),
    (
      'other-node:/operitapp/outputs/archive.zip',
      'other-node://operitapp/outputs/archive.zip',
      WorkspaceFilePreviewKind.binary,
    ),
    (
      '12345678-abcd://operitapp/outputs/archive.zip',
      '12345678-abcd://operitapp/outputs/archive.zip',
      WorkspaceFilePreviewKind.binary,
    ),
  ]) {
    testWidgets('clicking $source opens its workspace preview', (tester) async {
      final session = WorkspaceSession();
      addTearDown(session.dispose);
      final gestures = MarkdownLinkGestureOwner();
      addTearDown(gestures.dispose);
      final reads = <String>[];
      final opened = <String>[];
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: MarkdownLinkScope(
              onOpenFile: (path) async {
                opened.add(path);
                await session.openFile(
                  inspect: () async => WorkspaceFileAccess(32),
                  path: path,
                  relativePath: path,
                  readText: (path) async {
                    reads.add(path);
                    return 'original contents';
                  },
                );
              },
              child: MarkdownFileScope(
                basePath: '/operitapp/outputs/old',
                nodeId: 'origin',
                clients: GeneratedCoreProxyClients(_AddressBridge(expected)),
                child: Builder(
                  builder: (context) => Text.rich(
                    buildMarkdownInlineSpannableFromMarkdownNodes(
                      context: context,
                      children: [
                        MarkdownNodeStable(
                          type: MarkdownNodeType.link,
                          content: '',
                          isStreaming: false,
                          linkUrl: source,
                          children: const [
                            MarkdownNodeStable(
                              type: MarkdownNodeType.bold,
                              content: '打开文件',
                              isStreaming: false,
                            ),
                          ],
                        ),
                      ],
                      textColor: Colors.black,
                      gestures: gestures,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('打开文件', findRichText: true));
      await tester.pumpAndSettle();
      expect(opened, [expected]);
      expect(session.tabs, hasLength(2));
      final tab = session.tabs.last;
      expect(tab.absolutePath, expected);
      expect(tab.filePath, expected);
      expect(tab.previewKind, kind);
      if (tab.textDocument != null) {
        expect(reads, [expected]);
        tab.textDocument!.updateText('unsaved draft');
      } else {
        expect(reads, isEmpty);
      }
      // Reopening a preview must keep its unsaved draft and avoid another read.
      session.selectedIndex = 0;
      await tester.tap(find.text('打开文件', findRichText: true));
      await tester.pumpAndSettle();
      expect(session.tabs, hasLength(2));
      expect(session.selectedIndex, 1);
      expect(session.tabs.last, same(tab));
      expect(
        tab.textDocument?.text,
        tab.textDocument == null ? null : 'unsaved draft',
      );
      expect(reads.length, tab.textDocument == null ? 0 : 1);
      expect(tester.takeException(), isNull);
      if (kind == WorkspaceFilePreviewKind.binary) {
        final externalOpens = <String>[];
        await tester.pumpWidget(
          MaterialApp(
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            supportedLocales: AppLocalizations.supportedLocales,
            locale: const Locale('en'),
            home: Scaffold(
              body: WorkspaceOpenOnlyPreview(
                tab: tab,
                icon: Icons.insert_drive_file_outlined,
                title: 'File preview',
                detail: 'Open with an external application',
                onOpenWorkspaceFile: (path) async => externalOpens.add(path),
              ),
            ),
          ),
        );
        await tester.tap(find.text('Open file'));
        await tester.pumpAndSettle();
        expect(externalOpens, [expected]);
        expect(tester.takeException(), isNull);
      }
    });
  }

  testWidgets('a cached APK link uses the live chat and then its saved node', (
    tester,
  ) async {
    const base = '/operitapp/workspaces/project';
    const file = 'virtual/local/folders/build/tools/release/dist/app.apk';
    const link = '../../../$file';
    final bridge = _AddressBridge('windows://$file');
    final clients = GeneratedCoreProxyClients(bridge);
    final opened = <String>[];
    final renderer = CanvasMarkdownNodeRenderer(
      nodeKey: 'output',
      node: const MarkdownNodeStable(
        type: MarkdownNodeType.plainText,
        content: '',
        isStreaming: false,
        children: [
          MarkdownNodeStable(
            type: MarkdownNodeType.link,
            content: 'Android APK',
            linkUrl: link,
            isStreaming: false,
          ),
        ],
      ),
      textColor: Colors.black,
      backgroundColor: Colors.white,
      isLastNode: true,
      splitMarkdownContent: (_) async => [],
    );
    for (final saved in [false, true]) {
      await tester.pumpWidget(
        MaterialApp(
          home: Scaffold(
            body: MarkdownLinkScope(
              onOpenFile: (path) async => opened.add(path),
              child: MarkdownFileScope.forParts(
                clients: clients,
                fallbackBasePath: base,
                liveChatId: 'chat',
                parts: [
                  if (saved)
                    const MessagePart(
                      partId: 'output',
                      sequence: 0,
                      kind: MessagePartKind.markdown,
                      content: '[Android APK]($link)',
                      toolCallId: null,
                      toolName: null,
                      attributes: {
                        'file_base_path': base,
                        'file_node_id': 'windows',
                      },
                    ),
                ],
                child: renderer,
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Android APK', findRichText: true));
      await tester.pumpAndSettle();
      expect(bridge.resolution?['path'], link);
      expect(bridge.resolution?['directory'], base);
      expect(bridge.resolution?['sourceNode'], saved ? 'windows' : null);
      expect(bridge.resolution?['liveChatId'], saved ? null : 'chat');
    }
    expect(opened, ['windows://$file', 'windows://$file']);
  });

  testWidgets('a failed file preview reports the error to the user', (
    tester,
  ) async {
    await tester.runAsync(ClientLogger.initialize);
    final toasts = AppToastController.instance;
    openMarkdownFileLink(
      'windows://virtual/local/folders/build/app.apk',
      null,
      onOpenFile: (_) async => throw StateError('Device unreachable'),
    );
    await tester.pump();
    final notice = toasts.notices.value.single;
    toasts.dismiss(notice.id);
    expect(notice.text, contains('Device unreachable'));
  });

  test(
    'links retain a qualified directory owner without a preview host',
    () async {
      final opened = <String>[];
      openMarkdownFileLink(
        '../archive.zip',
        GeneratedCoreProxyClients(
          _AddressBridge(
            'folder-owner://operitapp/workspaces/project/archive.zip',
          ),
        ),
        basePath: 'folder-owner://operitapp/workspaces/project/reports',
        nodeId: 'message-writer',
        onOpenFile: (path) async => opened.add(path),
      );
      await Future<void>.delayed(Duration.zero);
      expect(opened, [
        'folder-owner://operitapp/workspaces/project/archive.zip',
      ]);
    },
  );

  test('legacy links without a saved node retain their directory', () async {
    final opened = <String>[];
    openMarkdownFileLink(
      'archive.zip',
      GeneratedCoreProxyClients(
        _AddressBridge('/operitapp/outputs/old/archive.zip'),
      ),
      basePath: '/operitapp/outputs/old',
      onOpenFile: (path) async => opened.add(path),
    );
    await Future<void>.delayed(Duration.zero);
    expect(opened, ['/operitapp/outputs/old/archive.zip']);
  });

  test(
    'reopening a file in the secondary pane retains that pane and draft',
    () async {
      final session = WorkspaceSession();
      addTearDown(session.dispose);
      await session.openFile(
        inspect: () async => WorkspaceFileAccess(32),
        path: '/mnt/project/file.txt',
        relativePath: 'project/file.txt',
        readText: (_) async => 'draft',
      );
      final tab = session.tabs.removeLast();
      session.selectedIndex = 0;
      session.secondaryTabs.add(tab);
      session.secondarySelectedIndex = -1;
      await session.openFile(
        inspect: () async =>
            throw StateError('must reuse the open tab offline'),
        path: tab.absolutePath!,
        relativePath: tab.absolutePath!,
        readText: (_) async => throw StateError('must reuse the draft'),
      );
      expect(session.tabs, hasLength(1));
      expect(session.secondarySelectedIndex, 0);
      expect(session.secondaryTabs.single, same(tab));
    },
  );

  test('concurrent file reads create only one preview tab', () async {
    final session = WorkspaceSession();
    addTearDown(session.dispose);
    final contents = Completer<String>();
    final opens = List.generate(
      2,
      (_) => session.openFile(
        inspect: () async => WorkspaceFileAccess(32),
        path: '/mnt/project/file.txt',
        relativePath: 'project/file.txt',
        readText: (_) => contents.future,
      ),
    );
    contents.complete('contents');
    await Future.wait(opens);
    expect(session.tabs, hasLength(2));
    expect(session.tabs.last.textDocument!.text, 'contents');
  });
}

/// Workspace preview only asks Core to resolve the saved directory; it does not open an external app.
class _AddressBridge extends OperitRuntimeBridge {
  _AddressBridge(this.address);
  final String address;
  Map? resolution;

  /// Records the message context forwarded by a tap before returning the resolved address.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    expect(request.methodName, 'resolveFileAddress');
    resolution = request.args as Map;
    expect(resolution!['directory'], isNotNull);
    return encodeCoreLink({'Ok': address});
  }

  @override
  dynamic noSuchMethod(Invocation invocation) =>
      throw StateError('Unexpected Core call: ${invocation.memberName}');
}

/// Records external destinations without launching desktop applications.
class _FileMenuBridge extends _AddressBridge {
  _FileMenuBridge() : super('/outputs/my file.zip');
  Object? opened;
  Object? command;

  /// Handles local file routing and captures the default application request.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    switch (request.methodName) {
      case 'openFile':
        opened = request.args;
        return encodeCoreLink({'Ok': null});
      case 'downloadWorkspaceFile':
        expect((request.args as Map)['path'], address);
        return encodeCoreLink({'Ok': address});
      default:
        return super.callBytes(request);
    }
  }

  /// Captures the argument vector sent to the host.
  @override
  Future<Object?> callApplication(
    String methodName, {
    Map<String, Object?> args = const {},
  }) async {
    expect(methodName, 'runCoreCommand');
    command = args['args'];
    return {'stderr': ''};
  }
}
