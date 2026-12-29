import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceSession.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceSessionStore.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceTabModels.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceFileAccess.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceFileOpener.dart';

/// Covers local workspace switching, retained drafts, and asynchronous ownership.
void main() {
  test('plugin state projects only the latest window once on demand', () {
    final session = WorkspaceSession();
    addTearDown(session.dispose);
    var reads = 0;
    session.updatePluginState(() => throw StateError('stale'));
    session.updatePluginState(() => {'revision': ++reads});
    expect(reads, 0);
    expect(session.pluginHostState['revision'], 1);
    expect(session.pluginHostState['revision'], 1);
    session.updatePluginState(() => throw StateError('detached'));
    session.detachPluginState();
    expect(session.pluginHostState, isEmpty);
  });


  test(
    'large files offer details without decoding, while media stays seekable',
    () async {
      final session = WorkspaceSession();
      addTearDown(session.dispose);
      for (final ext in [
        'txt',
        'html',
        'md',
        'docx',
        'pdf',
        'pptx',
        'xlsx',
        'csv',
        'png',
        'mp4',
        'mp3',
        'apk',
      ]) {
        final name = 'large.$ext';
        await session.openFile(
          path: '/workspace/$name',
          relativePath: name,
          inspect: () async => WorkspaceFileAccess(400 * 1024 * 1024),
          readText: (_) async => throw StateError('Unexpected text read'),
        );
        final tab = session.tabs.last;
        final media = ext == 'mp4' || ext == 'mp3';
        expect(
          tab.fileOpener!.kind,
          media ? tab.previewKind : WorkspaceFilePreviewKind.binary,
        );
        expect(tab.fileOpener!.exceedsLimit, !media && ext != 'apk');
        expect(tab.textDocument, isNull);
      }
    },
  );
  test('source formats use the editor grammar registry', () {
    for (final path in [
      'index.php',
      'template.phtml',
      'main.swift',
      'app.vue',
      'script.rb',
      'query.sql',
      'config.jsonc',
      '.env.local',
      'Dockerfile',
      'Makefile',
      r'C:\project\INDEX.PHP',
    ]) {
      expect(
        workspacePreviewKindForPath(path),
        WorkspaceFilePreviewKind.text,
        reason: path,
      );
    }
    expect(
      workspacePreviewKindForPath('README.mdown'),
      WorkspaceFilePreviewKind.markdown,
    );
    expect(
      workspacePreviewKindForPath('image.png'),
      WorkspaceFilePreviewKind.image,
    );
    expect(
      workspacePreviewKindForPath('archive.zip'),
      WorkspaceFilePreviewKind.binary,
    );
  });

  test('official renderers are explicit built-in opening methods', () {
    expect(
      WorkspaceFileOpener.builtInsForPath(
        'index.html',
      ).map((opener) => opener.kind),
      [WorkspaceFilePreviewKind.html, WorkspaceFilePreviewKind.text],
    );
    expect(
      WorkspaceFileOpener.builtInsForPath(
        'README.md',
      ).map((opener) => opener.kind),
      [WorkspaceFilePreviewKind.markdown, WorkspaceFilePreviewKind.text],
    );
    for (final path in ['icon.svg', r'C:\project\ICON.SVG']) {
      expect(
        WorkspaceFileOpener.builtInsForPath(path).map((opener) => opener.kind),
        [WorkspaceFilePreviewKind.image, WorkspaceFilePreviewKind.text],
      );
    }
    for (final path in ['data.csv', 'data.tsv']) {
      expect(
        WorkspaceFileOpener.builtInsForPath(path).map((opener) => opener.kind),
        [WorkspaceFilePreviewKind.spreadsheet, WorkspaceFilePreviewKind.text],
      );
    }
    expect(
      WorkspaceFileOpener.builtInsForPath(
        'photo.png',
      ).map((opener) => opener.kind),
      [WorkspaceFilePreviewKind.image],
    );
    expect(
      WorkspaceFileOpener.builtInsForPath('report.pdf').single.kind,
      WorkspaceFilePreviewKind.pdf,
    );
    expect(WorkspaceFileOpener.builtInsForPath('archive.zip'), isEmpty);
  });

  test(
    'format-specific openers are selected first and keep editable drafts',
    () async {
      final session = WorkspaceSession();
      for (final path in ['index.php', 'index.html', 'README.md']) {
        await session.openFile(
          inspect: () async => WorkspaceFileAccess(32),
          path: '/workspace/$path',
          relativePath: path,
          readText: (_) async => 'original',
        );
        final tab = session.tabs.last;
        expect(tab.fileOpener!.kind, workspacePreviewKindForPath(path));
        final document = tab.textDocument!;
        document.updateText('unsaved draft');
        final preview = tab.withFileOpener(
          WorkspaceFileOpener.builtIn(tab.previewKind!),
          document,
        );
        final editor = preview.withFileOpener(
          const WorkspaceFileOpener.builtIn(WorkspaceFilePreviewKind.text),
          preview.textDocument,
        );
        expect(editor.textDocument, same(document));
        expect(editor.textDocument!.text, 'unsaved draft');
        expect(editor.textDocument!.isDirty, isTrue);
        expect(editor.showPreview, isFalse);
      }
      session.dispose();
    },
  );

  test(
    'SVG defaults to the image application without decoding it as text',
    () async {
      final session = WorkspaceSession();
      await session.openFile(
        inspect: () async => WorkspaceFileAccess(32),
        path: '/workspace/icon.svg',
        relativePath: 'icon.svg',
        readText: (_) async => throw StateError('Unexpected text read'),
      );
      expect(
        session.tabs.last.fileOpener!.kind,
        WorkspaceFilePreviewKind.image,
      );
      expect(session.tabs.last.textDocument, isNull);
      session.dispose();
    },
  );

  test(
    'different workspaces restore their own visibility and navigation',
    () async {
      final store = WorkspaceSessionStore();
      final first = store.select(
        workspacePath: '/workspaces/a',
        chatId: 'chat-a',
      );
      first.isOpen = true;
      await first.openFile(
        inspect: () async => WorkspaceFileAccess(32),
        path: '/workspaces/a/readme.txt',
        relativePath: 'readme.txt',
        readText: (_) async => 'saved text',
      );
      final document = first.tabs.last.textDocument!;
      document.updateText('unsaved draft');
      first.secondaryTabs.add(
        const WorkspaceTab(
          kind: WorkspaceTabKind.browser,
          title: 'Browser A',
          icon: Icons.public,
          browserSessionId: 'browser-a',
        ),
      );
      first.splitAxis = WorkspaceSplitAxis.vertical;
      first.splitRatio = 0.7;
      first.secondaryPaneFirst = true;

      final second = store.select(
        workspacePath: '/workspaces/b',
        chatId: 'chat-b',
      );
      expect(store.current, same(second));
      expect(second.isOpen, isFalse);
      expect(second.tabs.single.kind, WorkspaceTabKind.home);
      expect(second.secondaryTabs, isEmpty);
      expect(second.splitAxis, isNull);
      second.tabs.add(
        const WorkspaceTab(
          kind: WorkspaceTabKind.terminal,
          title: 'Terminal B',
          icon: Icons.terminal,
          terminalSessionId: 'terminal-b',
        ),
      );
      second.selectedIndex = 1;

      final restored = store.select(
        workspacePath: '/workspaces/a',
        chatId: 'chat-a',
      );
      expect(restored, same(first));
      expect(restored.isOpen, isTrue);
      expect(restored.selectedIndex, 1);
      expect(restored.tabs.last.textDocument, same(document));
      expect(document.text, 'unsaved draft');
      expect(document.isDirty, isTrue);
      expect(restored.secondaryTabs.single.browserSessionId, 'browser-a');
      expect(restored.splitAxis, WorkspaceSplitAxis.vertical);
      expect(restored.splitRatio, 0.7);
      expect(restored.secondaryPaneFirst, isTrue);
      restored.isOpen = false;

      expect(
        store.select(workspacePath: '/workspaces/b', chatId: 'chat-b'),
        same(second),
      );
      expect(store.current.isOpen, isFalse);
      expect(store.current.tabs.last.terminalSessionId, 'terminal-b');
      expect(store.current.selectedIndex, 1);
      expect(
        store.select(workspacePath: '/workspaces/a', chatId: 'chat-a').isOpen,
        isFalse,
      );
    },
  );

  test('conversations bound to the same workspace share the same session', () {
    final store = WorkspaceSessionStore();
    final first = store.select(
      workspacePath: '/workspaces/shared',
      chatId: 'one',
    );
    first.isOpen = true;
    first.selectedIndex = 0;
    expect(
      store.select(workspacePath: '/workspaces/shared', chatId: 'two'),
      same(first),
    );
    expect(store.current.isOpen, isTrue);
  });

  test(
    'unbound chats are isolated and rebinding restores the bound workspace',
    () {
      final store = WorkspaceSessionStore();
      final unbound = store.select(workspacePath: null, chatId: 'one');
      unbound.isOpen = true;
      final second = store.select(workspacePath: null, chatId: 'two');
      expect(second, isNot(same(unbound)));
      expect(second.isOpen, isFalse);
      final bound = store.select(workspacePath: '/workspaces/a', chatId: 'one');
      expect(bound, isNot(same(unbound)));
      expect(bound.isOpen, isFalse);
      expect(store.select(workspacePath: '', chatId: 'one'), same(unbound));
      expect(store.current.isOpen, isTrue);
      expect(
        store.select(workspacePath: '/workspaces/a', chatId: 'one'),
        same(bound),
      );
    },
  );

  test('another frontend store starts without the current frontend state', () {
    final first = WorkspaceSessionStore();
    first.select(workspacePath: '/workspaces/a', chatId: 'one').isOpen = true;
    final independent = WorkspaceSessionStore();
    final session = independent.select(
      workspacePath: '/workspaces/a',
      chatId: 'one',
    );
    expect(session.isOpen, isFalse);
    expect(session.tabs.single.kind, WorkspaceTabKind.home);
    expect(session, isNot(same(first.current)));
  });

  test(
    'a file read finishing after switching stays in its owning workspace',
    () async {
      final store = WorkspaceSessionStore();
      final first = store.select(workspacePath: '/workspaces/a', chatId: 'one');
      final read = Completer<String>();
      final opening = first.openFile(
        inspect: () async => WorkspaceFileAccess(32),
        path: '/workspaces/a/delayed.txt',
        relativePath: 'delayed.txt',
        readText: (_) => read.future,
      );
      final second = store.select(
        workspacePath: '/workspaces/b',
        chatId: 'two',
      );
      read.complete('workspace a contents');
      await opening;
      expect(store.current, same(second));
      expect(second.tabs.single.kind, WorkspaceTabKind.home);
      expect(first.tabs.last.textDocument!.text, 'workspace a contents');
    },
  );
}
