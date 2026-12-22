import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspaceFileBrowserContent.dart';
import 'package:operit2/ui/features/chat/components/workspace/WorkspacePathBar.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';
import 'package:operit2/ui/features/chat/viewmodel/WorkspaceFileModels.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:operit2/ui/main/components/DrawerContentDialogs.dart';

/// Builds a localized picker host with an explicit accessibility text scale.
Widget _app(Widget child, {double textScale = 1}) => OperitTheme(
  initialThemePreferenceSnapshot:
      UserPreferencesManager.defaultThemePreferenceSnapshot,
  initialThemeIsReady: false,
  unconfiguredChildEnabled: true,
  hostInteractionHostsEnabled: false,
  child: MaterialApp(
    builder: (context, child) => MediaQuery(
      data: MediaQuery.of(
        context,
      ).copyWith(textScaler: TextScaler.linear(textScale)),
      child: child!,
    ),
    locale: const Locale('zh'),
    supportedLocales: AppLocalizations.supportedLocales,
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    home: Scaffold(body: child),
  ),
);

/// Verifies workspace binding, selection errors, and responsive picker layout.
void main() {
  for (final count in [3, 20]) {
    testWidgets(
      'registered workspace picker fits $count choices and selects by ID',
      (tester) async {
        await tester.binding.setSurfaceSize(const Size(400, 800));
        addTearDown(() => tester.binding.setSurfaceSize(null));
        String? selected;
        await tester.pumpWidget(
          _app(
            Builder(
              builder: (context) => TextButton(
                onPressed: () async {
                  selected = await showDialog<String>(
                    context: context,
                    builder: (_) => WorkspacePickerDialog(
                      title: '选择现有工作区',
                      workspaces: [
                        for (var index = 0; index < count; index++)
                          core.Workspace(
                            id: 'registered-$index',
                            name: '项目 $index',
                            createdAt: 0,
                            updatedAt: 0,
                            folders: [
                              core.WorkspaceFolder(
                                name: '项目 $index',
                                path:
                                    'owner://operitapp/workspaces/很长的项目目录/$index',
                              ),
                            ],
                          ),
                      ],
                    ),
                  );
                },
                child: const Text('选择'),
              ),
            ),
          ),
        );
        await tester.tap(find.text('选择'));
        await tester.pumpAndSettle();
        if (count == 3) {
          final surface = find
              .descendant(
                of: find.byType(AlertDialog),
                matching: find.byType(Material),
              )
              .first;
          expect(tester.getSize(surface).height, lessThan(360));
        } else {
          await tester.scrollUntilVisible(find.text('项目 ${count - 1}'), 160);
        }
        await tester.tap(find.text('项目 ${count - 1}'));
        await tester.pumpAndSettle();
        expect(selected, 'registered-${count - 1}');
        expect(tester.takeException(), isNull);
      },
    );
  }

  /// Mounts the real picker with controlled storage and selection callbacks.
  Future<void> mountPicker(
    WidgetTester tester, {
    required Future<void> Function(String) bind,
    List<String>? listings,
    double textScale = 1,
  }) async {
    await tester.pumpWidget(
      _app(
        WorkspaceFileBrowserContent(
          rootLabel: '/',
          rootRelativePath: '/',
          onListWorkspaceFiles: (path) async {
            listings?.add(path);
            return const <WorkspaceFileEntry>[
              WorkspaceFileEntry(
                name: 'project',
                path: '/project',
                relativePath: '/project',
                isDirectory: true,
                size: 0,
                lastModified: '',
                syncPolicyValid: null,
              ),
            ];
          },
          onOpenFile: (_) async {},
          onSelectCurrentDirectory: bind,
        ),
        textScale: textScale,
      ),
    );
    await tester.pumpAndSettle();
  }

  final bindButton = find.widgetWithText(FilledButton, '挂载文件夹');

  for (final (size, textScale) in const [
    (Size(360, 622), 1.0),
    (Size(320, 480), 1.6),
    (Size(360, 240), 1.0),
  ]) {
    testWidgets(
      'long binding errors stay scrollable at $size and scale $textScale',
      (tester) async {
        await tester.binding.setSurfaceSize(size);
        addTearDown(() => tester.binding.setSurfaceSize(null));
        final message = [
          for (var index = 0; index < 45; index++)
            'Workspace binding failed at line $index: /project/details',
          'END_OF_BINDING_ERROR',
        ].join('\n');
        var attempts = 0;
        await mountPicker(
          tester,
          bind: (_) async {
            attempts++;
            if (attempts == 1) throw StateError(message);
          },
          textScale: textScale,
        );
        await tester.tap(bindButton);
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        expect(
          tester.getRect(bindButton).bottom,
          lessThanOrEqualTo(size.height),
        );
        final error = find.textContaining('END_OF_BINDING_ERROR');
        expect(error, findsOneWidget);
        final scroll = find.ancestor(
          of: error,
          matching: find.byType(SingleChildScrollView),
        );
        expect(scroll, findsOneWidget);
        await tester.drag(scroll, const Offset(0, -100));
        await tester.pumpAndSettle();
        expect(
          Scrollable.of(tester.element(error)).position.pixels,
          greaterThan(0),
        );
        expect(tester.widget<Text>(error).data, contains(message));
        await tester.tap(bindButton);
        await tester.pumpAndSettle();
        expect(attempts, 2);
        expect(error, findsNothing);
        expect(find.text('project'), findsOneWidget);
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets('reconfirming a folder uses the shared runtime binding route', (
    tester,
  ) async {
    final bridge = _BindingBridge();
    final viewModel = ChatViewModel(bridge: bridge);
    await mountPicker(
      tester,
      bind: (path) => viewModel.bindChatToWorkspace('bound-chat', path),
    );
    await tester.tap(find.text('project'));
    await tester.pumpAndSettle();
    for (var attempt = 0; attempt < 2; attempt++) {
      await tester.tap(bindButton);
      await tester.pumpAndSettle();
    }
    expect(bridge.calls, hasLength(2));
    for (final call in bridge.calls) {
      expect(call.methodName, 'bindChatToWorkspace');
      expect((call.args as Map)['chatId'], 'bound-chat');
      expect((call.args as Map)['workspace'], '/project');
    }
    expect(tester.takeException(), isNull);
  });

  testWidgets('runtime binding failure retains the selected folder for retry', (
    tester,
  ) async {
    final bridge = _BindingBridge(failFirst: true);
    final viewModel = ChatViewModel(bridge: bridge);
    await mountPicker(
      tester,
      bind: (path) => viewModel.bindChatToWorkspace('bound-chat', path),
    );
    await tester.tap(find.text('project'));
    await tester.pumpAndSettle();
    await tester.tap(bindButton);
    await tester.pumpAndSettle();
    expect(find.byType(WorkspaceFileBrowserContent), findsOneWidget);
    expect(
      find.textContaining('duplicate workspace folder name'),
      findsOneWidget,
    );
    expect(
      tester.widget<WorkspacePathBar>(find.byType(WorkspacePathBar)).path,
      '/project',
    );
    expect(tester.widget<FilledButton>(bindButton).onPressed, isNotNull);
    expect(tester.takeException(), isNull);
    await tester.tap(bindButton);
    await tester.pumpAndSettle();
    expect(
      bridge.calls.map((call) => (call.args as Map)['workspace']),
      <String>['/project', '/project'],
    );
    expect(
      find.textContaining('duplicate workspace folder name'),
      findsNothing,
    );
  });

  testWidgets('pending binding blocks resubmission and directory navigation', (
    tester,
  ) async {
    final pending = Completer<void>();
    final listings = <String>[];
    var binds = 0;
    await mountPicker(
      tester,
      listings: listings,
      bind: (_) {
        binds++;
        return pending.future;
      },
    );
    await tester.tap(bindButton);
    await tester.pump();
    expect(tester.widget<FilledButton>(bindButton).onPressed, isNull);
    await tester.tap(bindButton);
    await tester.tap(find.text('project'));
    await tester.pump();
    expect(
      tester.widget<WorkspacePathBar>(find.byType(WorkspacePathBar)).path,
      '/',
    );
    expect(listings, <String>['/']);
    expect(binds, 1);
    pending.completeError(StateError('bind failed'));
    await tester.pumpAndSettle();
    expect(find.textContaining('bind failed'), findsOneWidget);
    await tester.tap(find.text('project'));
    await tester.pumpAndSettle();
    expect(listings, <String>['/', '/project']);
    expect(find.textContaining('bind failed'), findsNothing);
  });

  testWidgets('pending binding blocks back, path editing and refresh', (
    tester,
  ) async {
    final pending = Completer<void>();
    final listings = <String>[];
    await mountPicker(tester, listings: listings, bind: (_) => pending.future);
    await tester.tap(find.text('project'));
    await tester.pumpAndSettle();
    await tester.tap(bindButton);
    await tester.pump();
    final pathBar = tester.widget<WorkspacePathBar>(
      find.byType(WorkspacePathBar),
    );
    expect(pathBar.onEditToggle, isNull);
    expect(pathBar.onSubmitted, isNull);
    expect(pathBar.onRefresh, isNull);
    await tester.tap(find.byIcon(Icons.arrow_back));
    await tester.pump();
    expect(
      tester.widget<WorkspacePathBar>(find.byType(WorkspacePathBar)).path,
      '/project',
    );
    expect(listings, <String>['/', '/project']);
    pending.complete();
    await tester.pumpAndSettle();
    await tester.tap(find.byIcon(Icons.arrow_back));
    await tester.pumpAndSettle();
    expect(listings, <String>['/', '/project', '/']);
  });

  testWidgets('a stale path editor callback cannot change an in-flight bind', (
    tester,
  ) async {
    final pending = Completer<void>();
    final listings = <String>[];
    await mountPicker(tester, listings: listings, bind: (_) => pending.future);
    await tester.tap(find.byIcon(Icons.edit_outlined));
    await tester.pump();
    await tester.enterText(find.byType(TextField), '/draft');
    final submit = tester
        .widget<WorkspacePathBar>(find.byType(WorkspacePathBar))
        .onSubmitted!;
    await tester.tap(bindButton);
    await tester.pump();
    submit('/different');
    await tester.pump();
    expect(
      tester.widget<WorkspacePathBar>(find.byType(WorkspacePathBar)).path,
      '/',
    );
    expect(listings, <String>['/']);
    pending.completeError(StateError('bind failed'));
    await tester.pumpAndSettle();
    expect(find.textContaining('bind failed'), findsOneWidget);
    expect(
      tester.widget<TextField>(find.byType(TextField)).controller!.text,
      '/draft',
    );
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pumpAndSettle();
    expect(listings, <String>['/', '/draft']);
  });

  testWidgets('completion after picker disposal does not update dead state', (
    tester,
  ) async {
    final pending = Completer<void>();
    await mountPicker(tester, bind: (_) => pending.future);
    await tester.tap(bindButton);
    await tester.pump();
    await tester.pumpWidget(_app(const SizedBox()));
    pending.completeError(StateError('late binding failure'));
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });
}

class _BindingBridge extends OperitRuntimeBridge {
  _BindingBridge({this.failFirst = false});

  final bool failFirst;
  final List<CoreCallRequest> calls = [];

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request);
    if (request.methodName != 'bindChatToWorkspace') {
      throw StateError('Unexpected runtime call: ${request.methodName}');
    }
    if (failFirst && calls.length == 1) {
      return encodeCoreLink({
        'Err': {
          'code': 'COMMAND_ERROR',
          'message': 'duplicate workspace folder name: project',
          'details': null,
          'location': null,
          'backtrace': null,
        },
      });
    }
    return encodeCoreLink({'Ok': null});
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      throw UnimplementedError();
}
