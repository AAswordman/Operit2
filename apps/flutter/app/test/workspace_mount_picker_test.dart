import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceOverviewModels.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceTabContent.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceTabModels.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

/// Verifies direct storage selection stays separate from system folder authorization.
void main() {
  testWidgets(
    'storage selection mounts its current directory without a system picker',
    (tester) async {
      final bindings = <String>[];
      await _mountWorkspacePicker(tester, bindings);
      expect(find.text('选择本机文件夹'), findsNothing);
      expect(find.text('选择工作区'), findsNothing);
      await tester.tap(find.text('挂载文件夹'));
      await tester.pumpAndSettle();
      expect(bindings, ['/']);
    },
  );

  testWidgets('only the synced folder tab shows the storage notice', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(340, 600);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    const synced = WorkspaceMountedFolder(
      name: 'notes',
      path: '/operitapp/workspaces/notes',
      relativePath: 'notes',
    );
    const external = WorkspaceMountedFolder(
      name: 'default',
      path: 'desktop:/mnt/d/default',
      relativePath: 'default',
    );
    final notice = find.text('此文件夹为同步目录，适合放入少量文档以及附件。对于大文件以及项目工程，请放在挂载文件夹内。');
    await _mountWorkspacePicker(tester, [], openedFolder: synced);
    expect(notice, findsOneWidget);
    expect(find.text('挂载文件夹'), findsNothing);
    expect(tester.takeException(), isNull);

    await _mountWorkspacePicker(tester, [], openedFolder: external);
    expect(notice, findsNothing);
    expect(tester.takeException(), isNull);
  });
}

/// Mounts the production workspace picker or folder tab with inert services.
Future<void> _mountWorkspacePicker(
  WidgetTester tester,
  List<String> bindings, {
  WorkspaceMountedFolder? openedFolder,
}) async {
  final sessions = ValueNotifier<int>(0);
  addTearDown(sessions.dispose);
  await tester.pumpWidget(
    OperitTheme(
      initialThemePreferenceSnapshot:
          UserPreferencesManager.defaultThemePreferenceSnapshot,
      initialThemeIsReady: false,
      unconfiguredChildEnabled: true,
      hostInteractionHostsEnabled: false,
      child: MaterialApp(
        locale: const Locale('zh'),
        supportedLocales: AppLocalizations.supportedLocales,
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        home: Scaffold(
          body: WorkspaceTabContent(
            tab: WorkspaceTab(
              kind: openedFolder == null
                  ? WorkspaceTabKind.workspacePicker
                  : WorkspaceTabKind.files,
              title: openedFolder?.name ?? '工作区',
              icon: Icons.folder_outlined,
              filePath: openedFolder?.relativePath,
            ),
            workspacePath: openedFolder?.path,
            workspaceUsage: openedFolder == null
                ? WorkspaceOverviewUsage.empty
                : WorkspaceOverviewUsage(
                    workspaceName: '测试工作区',
                    conversationCount: 0,
                    contributions: const WorkspaceContributionsReady([]),
                    mountedFolders: [openedFolder],
                    mountedFoldersLoading: false,
                    mountedFoldersError: null,
                  ),
            terminalSessionCountListenable: sessions,
            browserSessionCountListenable: sessions,
            onListWorkspaceFiles: (_) async => const [],
            onListWorkspaceBindingDirectories: (_) async => const [],
            onReadWorkspaceTextFile: (_) async => '',
            onReadWorkspaceFileBytes: (_) async => Uint8List(0),
            onWriteWorkspaceFileBytes: (_, _) async {},
            onOpenWorkspaceFile: (_) async {},
            onOpenFile: (_) async {},
            onOpenFolder: (_) {},
            onAddFolder: (_) {},
            filesListingRevision: 0,
            onOpenTerminal: () {},
            onOpenTerminalSessions: () {},
            onOpenBrowserSessions: () {},
            onOpenBrowser: ({owner, url, localFilePath, workspaceHtmlPath}) {},
            onCloseCurrentTab: () {},
            onOpenWorkspaceCreator: () {},
            onBindWorkspace: (workspace) async => bindings.add(workspace),
            onChooseExistingWorkspace: () {},
            onUnbindWorkspace: () {},
            splitMarkdownContent: (_) async => const [],
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}
