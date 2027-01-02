import 'package:archive/archive.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'dart:async';
import 'dart:convert';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:file_selector_android/file_selector_android.dart';
import 'package:flutter/services.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/rescue/DataRescueApp.dart';

/// Verifies the independent launch contract and maintenance-only request sequence.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() => UserPreferencesManager.appLanguage.value = AppLanguage.chinese);
  tearDown(() => UserPreferencesManager.appLanguage.value = AppLanguage.system);
  test('matches only explicit maintenance entry contracts', () {
    expect(
      isDataRescueLaunch(
        arguments: const [],
        route: '/',
        uri: Uri.parse('https://operit.test/'),
      ),
      isFalse,
    );
    expect(
      isDataRescueLaunch(
        arguments: const ['--data-rescue'],
        route: '/',
        uri: Uri(),
      ),
      isTrue,
    );
    expect(
      isDataRescueLaunch(
        arguments: const [],
        route: '/data-rescue',
        uri: Uri(),
      ),
      isTrue,
    );
    expect(
      isDataRescueLaunch(
        arguments: const [],
        route: '/',
        uri: Uri.parse('https://operit.test/?mode=data-rescue'),
      ),
      isTrue,
    );
    expect(
      isDataRescueLaunch(
        arguments: const [],
        route: '/',
        uri: Uri(),
        hostRequested: true,
      ),
      isTrue,
    );
  });

  testWidgets('exports offline logs and bounded local crash files together', (
    tester,
  ) async {
    final previous = FileSelectorPlatform.instance;
    final picker = _BackupPicker(XFile('unused'));
    FileSelectorPlatform.instance = picker;
    const channel = MethodChannel('operit/runtime');
    final messenger = tester.binding.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (call) async {
      expect(call.method, 'recentCrashFiles');
      return {
        'native-1.dmp': Uint8List.fromList([1, 2, 3]),
        '../other.txt': Uint8List(1),
        'large.dmp': Uint8List(7 * 1024 * 1024),
        'over-budget.dmp': Uint8List(19 * 1024 * 1024),
      };
    });
    addTearDown(() {
      FileSelectorPlatform.instance = previous;
      messenger.setMockMethodCallHandler(channel, null);
    });
    final host = _MaintenanceHost();
    await tester.pumpWidget(DataRescueApp(request: host.request));
    await tester.pumpAndSettle();
    final button = find.text('导出诊断日志');
    await tester.ensureVisible(button);
    await tester.tap(button);
    await tester.pumpAndSettle();
    expect(host.operations, ['open', 'configureAutomatic', 'diagnosticLogs']);
    final zip = ZipDecoder().decodeBytes(
      await picker.saved!.readAsBytes(),
      verify: true,
    );
    expect(
      zip.files.map((e) => e.name),
      unorderedEquals([
        'core.log',
        'client.log',
        'crashes/native-1.dmp',
        'crashes/large.dmp',
        'README.txt',
      ]),
    );
    expect(utf8.decode(zip.findFile('core.log')!.content), 'offline');
    expect(zip.findFile('crashes/large.dmp')!.size, 7 * 1024 * 1024);
    expect(zip.findFile('crashes/native-1.dmp')!.content, [1, 2, 3]);
  });

  testWidgets('prepares host data without showing path or password inputs', (
    tester,
  ) async {
    final host = _MaintenanceHost();
    await tester.pumpWidget(DataRescueApp(request: host.request));
    await tester.pumpAndSettle();
    expect(host.operations, ['open', 'configureAutomatic']);
    expect(find.byType(TextField), findsNothing);
    expect(find.textContaining('备份密码'), findsNothing);
    expect(find.text('确认数据目录'), findsNothing);
    expect(find.text('完整备份与恢复'), findsOneWidget);
    expect(find.textContaining('.opsnapshot'), findsOneWidget);
    expect(find.textContaining('identity-a'), findsOneWidget);
    final export = tester.widget<FilledButton>(
      find.widgetWithText(FilledButton, '导出完整快照'),
    );
    expect(export.onPressed, isNotNull);
    expect(find.text('已准备就绪'), findsOneWidget);
  });

  /// Exercises named native controls and keeps filtering local to the standalone list.
  testWidgets('manages plugins without running the application', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    addTearDown(semantics.dispose);
    await tester.binding.setSurfaceSize(const Size(360, 740));
    addTearDown(() => tester.binding.setSurfaceSize(null));
    final host = _MaintenanceHost();
    final saving = Completer<void>();
    addTearDown(() {
      if (!saving.isCompleted) saving.complete();
    });
    await tester.pumpWidget(
      DataRescueApp(
        request: (request) async {
          final task = request['request'];
          if (task is Map &&
              task['operation'] == 'setRescuePlugin' &&
              task['id'] == 'broken') {
            await saving.future;
          }
          return host.request(request);
        },
        canManageFiles: true,
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('插件管理'));
    await tester.pumpAndSettle();
    expect(find.text('built_in'), findsOneWidget);
    final disable = find.semantics.byLabel(
      'built_in\n内置 · 空间共享 · 默认\n停用',
    );
    expect(disable, findsOne);
    final disableNode = disable.evaluate().single;
    expect(
      disableNode,
      isSemantics(
        isButton: true,
        hasEnabledState: true,
        isEnabled: true,
        hasTapAction: true,
      ),
    );
    expect(disableNode.childrenCount, 0);
    tester.semantics.tap(disable);
    await tester.pumpAndSettle();
    expect(host.pluginChanges, hasLength(1));
    expect(
      find.semantics.byLabel('built_in\n内置 · 空间共享').evaluate().single,
      isSemantics(hasToggledState: true, isToggled: false),
    );
    await tester.enterText(find.byType(TextField), 'BROKEN');
    await tester.pumpAndSettle();
    expect(find.text('built_in'), findsNothing);
    expect(host.operations, [
      'open',
      'configureAutomatic',
      'listRescuePlugins',
      'setRescuePlugin',
    ]);
    final toggle = find.semantics.byLabel('broken\n本机');
    expect(toggle, findsOne);
    final toggleNode = toggle.evaluate().single;
    expect(
      toggleNode,
      isSemantics(
        hasToggledState: true,
        isToggled: true,
        hasEnabledState: true,
        isEnabled: true,
        hasTapAction: true,
      ),
    );
    expect(toggleNode.childrenCount, 0);
    tester.semantics.tap(toggle);
    await tester.pump();
    expect(
      toggle.evaluate().single,
      isSemantics(
        hasToggledState: true,
        isToggled: true,
        hasEnabledState: true,
        isEnabled: false,
        hasTapAction: false,
      ),
    );
    saving.complete();
    await tester.pumpAndSettle();
    expect(host.pluginChanges, [
      {
        'operation': 'setRescuePlugin',
        'identityId': 'identity-a',
        'id': 'built_in',
        'enabled': false,
      },
      {
        'operation': 'setRescuePlugin',
        'identityId': 'identity-a',
        'id': 'broken',
        'enabled': false,
      },
    ]);
    expect(host.pluginIdentity, 'identity-a');
    expect(
      toggle.evaluate().single,
      isSemantics(isToggled: false, isEnabled: true, hasTapAction: true),
    );
    expect(tester.widget<Switch>(find.byType(Switch)).value, isFalse);
    expect(find.text('已保存，重新启动后生效。'), findsOneWidget);
    await tester.tap(find.byType(BackButtonIcon));
    await tester.pumpAndSettle();
    expect(find.text('完整备份与恢复'), findsOneWidget);
  });

  /// Requires a separate confirmation and re-registers only the selected identity.
  testWidgets('recovers a verified identity after startup is paused', (
    tester,
  ) async {
    final host = _MaintenanceHost()
      ..candidates = [
        {
          'id': 'identity-old',
          'name': 'Original',
          'chatCount': 7,
          'databaseBytes': 1048576,
        },
        {'id': 'identity-broken', 'error': 'unreadable database'},
      ];
    await tester.pumpWidget(
      DataRescueApp(request: host.request, startupError: 'missing registry'),
    );
    await tester.pumpAndSettle();
    expect(find.text('missing registry'), findsOneWidget);
    expect(find.textContaining('1.00 MiB'), findsOneWidget);
    await tester.tap(find.text('unreadable database'));
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsNothing);
    await tester.tap(find.textContaining('identity-old'));
    await tester.pumpAndSettle();
    expect(host.operations, ['open', 'configureAutomatic']);
    await tester.tap(find.widgetWithText(FilledButton, '找回本地身份'));
    await tester.pumpAndSettle();
    expect(host.operations, [
      'open',
      'configureAutomatic',
      'recoverIdentity',
      'close',
    ]);
    expect(host.recovered, 'identity-old');
    expect(find.textContaining('已登记所选身份'), findsOneWidget);
  });

  /// Keeps raw file rescue available when damaged startup data prevents automatic configuration.
  testWidgets('file management works when rescue configuration fails', (
    tester,
  ) async {
    final operations = <String>[];
    final host = _MaintenanceHost(prepareFailures: 1);
    await tester.pumpWidget(
      DataRescueApp(
        canManageFiles: true,
        request: (request) async {
          operations.add(request['operation']! as String);
          if (request['operation'] == 'manageFiles') return null;
          return host.request(request);
        },
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('无法自动定位数据'), findsOneWidget);
    await tester.ensureVisible(find.text('管理应用文件'));
    await tester.tap(find.text('管理应用文件'));
    await tester.pumpAndSettle();
    expect(operations.last, 'manageFiles');
    expect(find.textContaining('已打开系统文件管理器'), findsOneWidget);
  });

  /// Uses Host capabilities to keep platform-specific file management out of other clients.
  testWidgets('hides file management without a host capability', (
    tester,
  ) async {
    final host = _MaintenanceHost();
    await tester.pumpWidget(DataRescueApp(request: host.request));
    await tester.pumpAndSettle();
    expect(find.text('管理应用文件'), findsNothing);
  });

  /// Allows manual rescue without acquiring the native maintenance session.
  testWidgets('file management works when opening maintenance fails', (
    tester,
  ) async {
    final operations = <String>[];
    await tester.pumpWidget(
      DataRescueApp(
        canManageFiles: true,
        request: (request) async {
          final operation = request['operation']! as String;
          operations.add(operation);
          if (operation == 'open') throw StateError('Data is in use');
          return null;
        },
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('Data is in use'), findsOneWidget);
    await tester.ensureVisible(find.text('管理应用文件'));
    await tester.tap(find.text('管理应用文件'));
    await tester.pumpAndSettle();
    expect(operations, ['open', 'manageFiles']);
  });

  /// Returns the maintenance lease when the owning screen is removed without pressing its close button.
  testWidgets('disposal closes the maintenance session', (tester) async {
    final host = _MaintenanceHost();
    await tester.pumpWidget(DataRescueApp(request: host.request));
    await tester.pumpAndSettle();
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pumpAndSettle();
    expect(host.operations, ['open', 'configureAutomatic', 'close']);
  });

  testWidgets('pending import is ready to resume without path confirmation', (
    tester,
  ) async {
    final host = _MaintenanceHost(pending: true);
    await tester.pumpWidget(DataRescueApp(request: host.request));
    await tester.pumpAndSettle();
    expect(host.operations, ['open', 'configureAutomatic']);
    expect(find.byType(TextField), findsNothing);
    final export = tester.widget<FilledButton>(
      find.widgetWithText(FilledButton, '导出完整快照'),
    );
    expect(export.onPressed, isNull);
    await tester.ensureVisible(find.text('完成中断的导入'));
    await tester.tap(find.text('完成中断的导入'));
    await tester.pumpAndSettle();
    expect(host.operations, ['open', 'configureAutomatic', 'resumeRestore']);
    expect(find.textContaining('中断的导入已完成'), findsOneWidget);
  });

  /// Changes the startup registry separately from browsing a damaged identity.
  testWidgets('manages startup identities without entering Core', (
    tester,
  ) async {
    final host = _MaintenanceHost();
    await tester.pumpWidget(
      DataRescueApp(request: host.request, startupError: 'broken database'),
    );
    await tester.pumpAndSettle();
    expect(find.text('删除身份'), findsNothing);
    await tester.tap(find.text('新建身份'));
    await tester.pumpAndSettle();
    await tester.enterText(find.byType(TextField), '新身份');
    await tester.tap(find.text('新建并切换'));
    await tester.pumpAndSettle();
    expect(host.operations.last, 'createIdentity');
    expect(find.text('broken database'), findsNothing);
    await tester.tap(find.byType(DropdownButton<String>));
    await tester.pumpAndSettle();
    await tester.tap(find.textContaining('identity-b').last);
    await tester.pumpAndSettle();
    expect(host.operations.last, 'createIdentity');
    await tester.tap(find.text('切换身份'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(FilledButton, '切换身份'));
    await tester.pumpAndSettle();
    expect(host.operations.last, 'switchIdentity');
    await tester.tap(find.byType(DropdownButton<String>));
    await tester.pumpAndSettle();
    await tester.tap(find.textContaining('identity-a').last);
    await tester.pumpAndSettle();
    await tester.tap(find.text('删除身份'));
    await tester.pumpAndSettle();
    expect(find.textContaining('本地文件会保留'), findsOneWidget);
    await tester.tap(find.text('删除'));
    await tester.pumpAndSettle();
    expect(host.operations.last, 'deleteIdentity');
    expect(find.textContaining('identity-b'), findsOneWidget);
  });

  /// A two GiB backup must not start with one GiB of staging space.
  testWidgets('rescue storage warns before an oversized export', (
    tester,
  ) async {
    final host = _MaintenanceHost()..storage = true;
    await tester.pumpWidget(DataRescueApp(request: host.request));
    await tester.pumpAndSettle();
    expect(find.text('5.0 GiB'), findsOneWidget);
    expect(find.text('1.0 GiB'), findsOneWidget);
    expect(find.text('2.0 GiB'), findsOneWidget);
    expect(find.textContaining('预计还需 1.0 GiB'), findsOneWidget);
    final export = find.widgetWithText(FilledButton, '导出完整快照');
    await tester.drag(find.byType(ListView).first, const Offset(0, -650));
    await tester.pumpAndSettle();
    expect(tester.widget<FilledButton>(export).onPressed, isNull);
    expect(host.operations, isNot(contains('export')));
  });

  /// Abandoning a pending import requires confirmation and restores pre-import data.
  testWidgets('pending import can be abandoned after explicit confirmation', (
    tester,
  ) async {
    final host = _MaintenanceHost(pending: true);
    await tester.pumpWidget(DataRescueApp(request: host.request));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('放弃导入并恢复旧数据'));
    await tester.tap(find.text('放弃导入并恢复旧数据'));
    await tester.pumpAndSettle();
    // Cancel first: no operation may run without confirmation.
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();
    expect(host.operations, ['open', 'configureAutomatic']);
    await tester.tap(find.text('放弃导入并恢复旧数据'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('放弃并恢复'));
    await tester.pumpAndSettle();
    expect(host.operations, ['open', 'configureAutomatic', 'abortRestore']);
    expect(find.textContaining('已放弃导入'), findsOneWidget);
    // The abandon button disappears once no import is pending.
    expect(find.text('放弃导入并恢复旧数据'), findsNothing);
  });

  /// A failed resume keeps the abandon escape hatch available.
  testWidgets('failed resume leaves the abandon option available', (
    tester,
  ) async {
    final host = _MaintenanceHost(pending: true);
    host.failResume = true;
    await tester.pumpWidget(DataRescueApp(request: host.request));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('完成中断的导入'));
    await tester.tap(find.text('完成中断的导入'));
    await tester.pumpAndSettle();
    expect(find.textContaining('备份完整性检查失败'), findsOneWidget);
    expect(find.text('放弃导入并恢复旧数据'), findsOneWidget);
  });

  testWidgets(
    'shows location errors and retries Host preparation without requesting paths',
    (tester) async {
      final host = _MaintenanceHost(prepareFailures: 1);
      await tester.pumpWidget(DataRescueApp(request: host.request));
      await tester.pumpAndSettle();
      expect(find.textContaining('无法自动定位数据'), findsOneWidget);
      expect(find.byType(TextField), findsNothing);
      final export = tester.widget<FilledButton>(
        find.widgetWithText(FilledButton, '导出完整快照'),
      );
      expect(export.onPressed, isNull);
      await tester.ensureVisible(find.text('重新打开维护会话'));
      await tester.tap(find.text('重新打开维护会话'));
      await tester.pumpAndSettle();
      expect(host.operations, [
        'open',
        'configureAutomatic',
        'close',
        'open',
        'configureAutomatic',
      ]);
      expect(find.textContaining('无法自动定位数据'), findsNothing);
      final readyExport = tester.widget<FilledButton>(
        find.widgetWithText(FilledButton, '导出完整快照'),
      );
      expect(readyExport.onPressed, isNotNull);
    },
  );

  /// Reopens a failed session before configuring roots after the explicit process-stop action.
  testWidgets('process stop retry replaces the failed maintenance session', (
    tester,
  ) async {
    final host = _MaintenanceHost(prepareFailures: 1);
    await tester.pumpWidget(
      DataRescueApp(request: host.request, canStopNormalProcess: true),
    );
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('停止正常运行进程后重试'));
    await tester.tap(find.text('停止正常运行进程后重试'));
    await tester.pumpAndSettle();
    expect(host.operations, [
      'open',
      'configureAutomatic',
      'close',
      'stopNormalProcess',
      'open',
      'configureAutomatic',
    ]);
    expect(find.textContaining('已准备就绪'), findsOneWidget);
    expect(find.textContaining('Close the maintenance session'), findsNothing);
  });

  /// Preserves a failed close diagnostic without reopening access over the old session.
  testWidgets('retry stops when the previous session cannot close', (
    tester,
  ) async {
    final host = _MaintenanceHost(prepareFailures: 1);
    var rejectClose = true;
    await tester.pumpWidget(
      DataRescueApp(
        request: (request) async {
          if (request['operation'] == 'close' && rejectClose) {
            throw StateError('Cannot release maintenance access');
          }
          return host.request(request);
        },
      ),
    );
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('重新打开维护会话'));
    await tester.tap(find.text('重新打开维护会话'));
    await tester.pumpAndSettle();
    expect(host.operations, ['open', 'configureAutomatic']);
    expect(
      find.textContaining('Cannot release maintenance access'),
      findsOneWidget,
    );
    rejectClose = false;
  });

  testWidgets('shows measured restore progress while the task remains active', (
    tester,
  ) async {
    final host = _MaintenanceHost(pending: true)..measureResume = true;
    await tester.pumpWidget(DataRescueApp(request: host.request));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('完成中断的导入'));
    await tester.tap(find.text('完成中断的导入'));
    await tester.pump();
    expect(find.text('正在复核恢复数据'), findsOneWidget);
    expect(find.text('64 / 256 字节（25.0%）'), findsOneWidget);
    expect(
      tester
          .widget<LinearProgressIndicator>(find.byType(LinearProgressIndicator))
          .value,
      .25,
    );
    await tester.pump(const Duration(milliseconds: 80));
    expect(find.text('128 / 256 字节（50.0%）'), findsOneWidget);
    await tester.pumpAndSettle();
    expect(find.textContaining('中断的导入已完成'), findsOneWidget);
    expect(find.byType(LinearProgressIndicator), findsNothing);
  });

  testWidgets(
    'reports a task failure after progress without showing completion',
    (tester) async {
      final host = _MaintenanceHost(pending: true)
        ..measureResume = true
        ..failResume = true;
      await tester.pumpWidget(DataRescueApp(request: host.request));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('完成中断的导入'));
      await tester.tap(find.text('完成中断的导入'));
      await tester.pumpAndSettle();
      expect(find.textContaining('备份完整性检查失败'), findsOneWidget);
      expect(find.textContaining('中断的导入已完成'), findsNothing);
      expect(find.byType(LinearProgressIndicator), findsNothing);
    },
  );
  testWidgets(
    'reads a selected backup in bounded ranges before integrity inspection',
    (tester) async {
      final original = FileSelectorPlatform.instance;
      final file = _PickedBackup();
      final picker = _BackupPicker(file);
      FileSelectorPlatform.instance = picker;
      addTearDown(() => FileSelectorPlatform.instance = original);
      final host = _MaintenanceHost();
      await tester.pumpWidget(DataRescueApp(request: host.request));
      await tester.pumpAndSettle();
      await tester.tap(find.byType(DropdownButton<String>));
      await tester.pumpAndSettle();
      await tester.tap(find.textContaining('identity-b').last);
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('恢复完整快照'));
      await tester.tap(find.text('恢复完整快照'));
      await tester.pumpAndSettle();
      expect(file.ranges, [1048576, 1048576, 402848]);
      expect(
        host.operations.where((operation) => operation == 'uploadChunk').length,
        39,
      );
      expect(picker.released, [file]);
      expect(host.operations.last, 'inspect');
      expect(host.uploaded, 2500000);
      expect(host.inspectedIdentity, 'identity-b');
      expect(
        find.descendant(
          of: find.byType(AlertDialog),
          matching: find.textContaining('identity-b'),
        ),
        findsOneWidget,
      );
      expect(find.textContaining('2500000'), findsOneWidget);
      expect(host.restoredIdentity, isNull);
      await tester.tap(find.text('确认恢复'));
      await tester.pumpAndSettle();
      expect(host.restoredIdentity, 'identity-b');
      expect(host.operations.last, 'discardArchive');
    },
  );

  /// Moves a multi-gigabyte cache file without reading any of its bytes in Dart.
  for (final fail in [false, true]) {
    testWidgets('host file transfer with failure=$fail', (tester) async {
      final original = FileSelectorPlatform.instance;
      final file = _PickedBackup(size: 2230000000);
      final picker = _BackupPicker(file);
      FileSelectorPlatform.instance = picker;
      addTearDown(() => FileSelectorPlatform.instance = original);
      final host = _MaintenanceHost();
      final calls = <String>[];
      await tester.pumpWidget(
        DataRescueApp(
          canMoveSelectedFile: true,
          request: (request) async {
            final op = request['operation']! as String;
            calls.add(op);
            if (op == 'beginUpload') expect(request['byteLength'], file.size);
            if (op == 'moveSelectedFile') {
              expect(request['identityId'], 'identity-a');
              expect(request['path'], file.path);
              expect(request['archiveId'], 'selected-archive');
              if (fail) throw StateError('Transfer rejected');
              return null;
            }
            if (op == 'sealUpload') return {'byteLength': file.size};
            return host.request(request);
          },
        ),
      );
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.text('恢复完整快照'));
      await tester.tap(find.text('恢复完整快照'));
      await tester.pumpAndSettle();
      expect(file.ranges, isEmpty);
      expect(picker.released, [file]);
      expect(calls, isNot(contains('uploadChunk')));
      expect(
        calls,
        containsAllInOrder([
          'beginUpload',
          'moveSelectedFile',
          fail ? 'discardArchive' : 'sealUpload',
        ]),
      );
      expect(host.operations.contains('inspect'), !fail);
      expect(host.operations, isNot(contains('restore')));
      expect(
        find.textContaining(fail ? 'Transfer rejected' : '确认恢复'),
        findsOneWidget,
      );
    });
  }

  /// Releases the selected source even when the Host rejects its first upload chunk.
  testWidgets('releases picker staging after upload failure', (tester) async {
    final original = FileSelectorPlatform.instance;
    final file = _PickedBackup();
    final picker = _BackupPicker(file);
    FileSelectorPlatform.instance = picker;
    addTearDown(() => FileSelectorPlatform.instance = original);
    final host = _MaintenanceHost()..failUpload = true;
    await tester.pumpWidget(DataRescueApp(request: host.request));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('恢复完整快照'));
    await tester.tap(find.text('恢复完整快照'));
    await tester.pumpAndSettle();
    expect(picker.released, [file]);
    expect(host.operations, isNot(contains('inspect')));
    expect(find.textContaining('Upload storage is full'), findsOneWidget);
  });

  /// Releases picker staging when the source fails before the upload is created.
  testWidgets('releases picker staging after source metadata failure', (
    tester,
  ) async {
    final original = FileSelectorPlatform.instance;
    final file = _PickedBackup(failLength: true);
    final picker = _BackupPicker(file);
    FileSelectorPlatform.instance = picker;
    addTearDown(() => FileSelectorPlatform.instance = original);
    final host = _MaintenanceHost();
    await tester.pumpWidget(DataRescueApp(request: host.request));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('恢复完整快照'));
    await tester.tap(find.text('恢复完整快照'));
    await tester.pumpAndSettle();
    expect(picker.released, [file]);
    expect(host.operations, isNot(contains('beginUpload')));
    expect(
      find.textContaining('Source metadata is unavailable'),
      findsOneWidget,
    );
  });

  /// Sends Android staging ownership back to the picker channel exactly once.
  test(
    'Android releases its selected source through the owning channel',
    () async {
      const channel = MethodChannel(
        'dev.flutter.packages.file_selector_android/save',
      );
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      final calls = <MethodCall>[];
      messenger.setMockMethodCallHandler(channel, (call) async {
        calls.add(call);
        return null;
      });
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
      await FileSelectorAndroid().releaseFile(
        XFile('/cache/operit-selected-owned.backup'),
      );
      expect(calls.single.method, 'releaseSelectedFile');
      expect(calls.single.arguments, {
        'path': '/cache/operit-selected-owned.backup',
      });
    },
  );

  /// Preserves a native release failure instead of declaring its resources released.
  test('Android propagates selected source release errors', () async {
    const channel = MethodChannel(
      'dev.flutter.packages.file_selector_android/save',
    );
    final messenger =
        TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
    messenger.setMockMethodCallHandler(channel, (call) async {
      throw PlatformException(
        code: 'SOURCE_RELEASE_FAILED',
        message: 'Cannot remove staging',
      );
    });
    addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
    await expectLater(
      FileSelectorAndroid().releaseFile(
        XFile('/cache/operit-selected-owned.backup'),
      ),
      throwsA(
        isA<PlatformException>().having(
          (error) => error.code,
          'code',
          'SOURCE_RELEASE_FAILED',
        ),
      ),
    );
  });
}

class _MaintenanceHost {
  /// Creates an offline Host with explicit pending-import and preparation-error states.
  _MaintenanceHost({this.pending = false, this.prepareFailures = 0});
  final bool pending;
  int prepareFailures;
  final operations = <String>[];
  Map<String, Object?>? task;
  int jobId = 0;
  int resumePoll = 0;
  bool measureResume = false;
  bool failResume = false;
  bool storage = false;
  int uploaded = 0;
  bool failUpload = false;
  bool configured = false;
  List<Map<String, Object?>> candidates = [];
  String? recovered;
  String? restoredIdentity;
  String? inspectedIdentity;
  String? pluginIdentity;
  final pluginChanges = <Map<String, Object?>>[];
  final pluginStates = <String, bool?>{'broken': true, 'built_in': null};

  /// Accepts only automatic preparation and the maintenance operations exercised by these tests.
  Future<Object?> request(Map<String, Object?> request) async {
    final operation = request['operation']! as String;
    if (operation == 'start') {
      expect(task, isNull);
      task = Map<String, Object?>.from(request['request']! as Map);
      return <String, Object?>{'jobId': ++jobId};
    }
    if (operation == 'poll') {
      expect(request['jobId'], jobId);
      final active = task!;
      if (measureResume &&
          active['operation'] == 'resumeRestore' &&
          resumePoll++ < 3) {
        return <String, Object?>{
          'done': false,
          'progress': <String, Object?>{
            'phase': 'verifyRestored',
            'completed': resumePoll * 64,
            'total': 256,
            'unit': 'bytes',
          },
        };
      }
      task = null;
      return <String, Object?>{
        'done': true,
        'value': await this.request(active),
      };
    }
    operations.add(operation);
    switch (operation) {
      case 'close':
        configured = false;
        return null;
      case 'open':
        return <String, Object?>{'commitPending': pending};
      case 'discardArchive':
      case 'stopNormalProcess':
        return null;
      case 'configureAutomatic':
        expect(request, {
          'operation': 'configureAutomatic',
          'scope': 'identity',
        });
        if (configured) {
          throw StateError(
            'Close the maintenance session before changing selected roots',
          );
        }
        configured = true;
        if (prepareFailures > 0) {
          prepareFailures -= 1;
          throw StateError('应用的数据位置记录损坏，无法自动定位数据。');
        }
        return <String, Object?>{
          'commitPending': pending,
          'rescueStorage': storage,
          'identities': [
            {'id': 'identity-a', 'name': '个人'},
            {'id': 'identity-b', 'name': '工作'},
          ],
          'activeIdentityId': 'identity-a',
          if (pending) 'pendingIdentityId': 'identity-b',
          'recoverableIdentities': candidates,
        };
      case 'diagnosticLogs':
        expect(request['identityId'], 'identity-a');
        return {'core': 'offline', 'client': 'client'};
      case 'listRescuePlugins':
      case 'setRescuePlugin':
        pluginIdentity = request['identityId'] as String;
        if (operation == 'setRescuePlugin') {
          pluginChanges.add(Map<String, Object?>.from(request));
          pluginStates[request['id']! as String] = request['enabled']! as bool;
        }
        return {
          'plugins': [
            {
              'id': 'broken',
              'enabled': pluginStates['broken'],
              'scope': 'device',
              'builtin': false,
            },
            {
              'id': 'built_in',
              'enabled': pluginStates['built_in'],
              'scope': 'space',
              'builtin': true,
            },
          ],
        };
      case 'recoverIdentity':
        recovered = request['identityId'] as String;
        return {'activeIdentityId': recovered};
      case 'beginUpload':
        return <String, Object?>{'archiveId': 'selected-archive'};
      case 'uploadChunk':
        if (failUpload) throw StateError('Upload storage is full');
        final bytes = base64Decode(request['bytes']! as String);
        expect(bytes.length, lessThanOrEqualTo(65536));
        uploaded += bytes.length;
        return null;
      case 'sealUpload':
        return <String, Object?>{'byteLength': 2500000};
      case 'restore':
        restoredIdentity = request['identityId'] as String;
        return {'restored': true};
      case 'inspect':
        inspectedIdentity = request['identityId'] as String;
        return <String, Object?>{
          'version': 1,
          'metadata': {'createdAt': 1715000000000},
          'files': <Object?>[
            <String, Object?>{'path': 'runtime/data.bin'},
          ],
        };
      case 'describe':
        return <String, Object?>{'commitPending': pending};
      case 'resumeRestore':
        expect(request['identityId'], 'identity-b');
        if (failResume) throw StateError('备份完整性检查失败');
        return <String, Object?>{'restored': true};
      case 'createIdentity':
      case 'switchIdentity':
      case 'deleteIdentity':
        if (operation == 'createIdentity') {
          expect((request['identity'] as Map)['name'], '新身份');
        } else {
          expect(
            request['identityId'],
            operation == 'switchIdentity' ? 'identity-b' : 'identity-a',
          );
        }
        return {
          'activeIdentityId': operation == 'createIdentity'
              ? 'identity-new'
              : 'identity-b',
          'identities': [
            if (operation != 'deleteIdentity')
              {'id': 'identity-a', 'name': '个人'},
            {'id': 'identity-b', 'name': '工作'},
            {'id': 'identity-new', 'name': '新身份'},
          ],
        };
      case 'rescueStorage':
        return {
          'usedBytes': 5 << 30,
          'backupBytes': 2 << 30,
          'availableBytes': 1 << 30,
        };
      case 'abortRestore':
        return <String, Object?>{'aborted': true};
      default:
        throw StateError(
          'Unexpected operation in standalone maintenance UI: $operation',
        );
    }
  }
}

/// Supplies an already selected backup through the portable picker contract.
class _BackupPicker extends FileSelectorPlatform {
  /// Retains a bounded-read test source.
  _BackupPicker(this.file);
  final XFile file;
  final released = <XFile>[];
  XFile? saved;

  /// Captures a diagnostic ZIP without touching the filesystem.
  @override
  Future<FileSaveLocation?> saveFile({
    required XFile file,
    List<XTypeGroup>? acceptedTypeGroups,
    SaveDialogOptions options = const SaveDialogOptions(),
  }) async {
    saved = file;
    return FileSaveLocation('diagnostics.zip');
  }

  /// Records the release of picker-owned staging after source upload completes.
  @override
  Future<void> releaseFile(XFile file) async {
    expect(identical(file, this.file), isTrue);
    released.add(file);
  }

  /// Models a provider whose length becomes known after staging.
  @override
  Future<XFile?> openFileWithProgress({
    required void Function(int completed, int? total) onProgress,
    List<XTypeGroup>? acceptedTypeGroups,
  }) async {
    final group = acceptedTypeGroups!.single;
    expect(group.extensions, ['opsnapshot', 'zip']);
    expect(
      group.mimeTypes,
      unorderedEquals(['application/zip', 'application/octet-stream']),
    );
    onProgress(65536, null);
    return file;
  }
}

/// Rejects unbounded archive reads so browser imports cannot allocate the whole backup.
class _PickedBackup extends XFile {
  /// Creates a sized source without disk storage.
  _PickedBackup({this.failLength = false, this.size = 2500000})
    : super('/selected/backup.opsnapshot');
  final int size;
  final bool failLength;
  final ranges = <int>[];

  /// Supplies the selected source size independently of any read.
  @override
  Future<int> length() async {
    if (failLength) throw StateError('Source metadata is unavailable');
    return size;
  }

  /// Allows only the bounded ranges used by the rescue upload loop.
  @override
  Stream<Uint8List> openRead([int? start, int? end]) async* {
    expect(start, isNotNull);
    expect(end, isNotNull);
    expect(end! - start!, lessThanOrEqualTo(1024 * 1024));
    ranges.add(end - start);
    yield Uint8List(end - start);
  }
}
