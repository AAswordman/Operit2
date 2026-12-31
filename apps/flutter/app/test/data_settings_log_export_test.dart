import 'package:archive/archive.dart';
import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/material.dart';
import 'package:flutter/services.dart' show MethodChannel;
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/host/AppToastController.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/DiagnosticLogExporter.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/data/DataSettingsPanel.dart';
import 'package:operit2/ui/theme/OperitGlassSurface.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

/// Verifies data settings layout, typography, and explicit transfer actions.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(() {
    TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger
        .setMockMethodCallHandler(const MethodChannel('operit/runtime'), (
          call,
        ) async {
          expect(call.method, 'recentCrashFiles');
          return <String, Uint8List>{};
        });
  });
  final originalFileSelector = FileSelectorPlatform.instance;

  tearDown(() => FileSelectorPlatform.instance = originalFileSelector);

  for (final width in <double>[340, 1000, 1600]) {
    testWidgets('data settings fill the available width: $width', (
      tester,
    ) async {
      tester.view.physicalSize = Size(width, 1000);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final l10n = await _pumpPanel(tester, _LogBridge(), showLogs: false);
      final heading = find.text(l10n.settingsDataDatabaseBackup);
      final card = find.ancestor(
        of: heading,
        matching: find.byType(OperitGlassSurface),
      );
      final bounds = tester.getRect(card);
      expect(bounds.left, 16);
      expect(bounds.right, width - 16);

      final context = tester.element(heading);
      final textTheme = Theme.of(context).textTheme;
      expect(_renderedTextStyle(tester, heading).fontSize, 13.5);
      expect(
        _renderedTextStyle(
          tester,
          find.text(l10n.settingsDataDatabaseBackupDescription),
        ).fontSize,
        textTheme.bodySmall!.fontSize,
      );
      expect(
        _renderedTextStyle(tester, find.text(l10n.chatRestoreTitle)).fontSize,
        13,
      );
      expect(
        _renderedTextStyle(
          tester,
          find.text(l10n.settingsDataRestoreDatabaseDescription),
        ).fontSize,
        textTheme.bodySmall!.fontSize,
      );
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('full backups point device sync to Device Space', (tester) async {
    var visits = 0;
    final l = await _pumpPanel(
      tester,
      _LogBridge(),
      showLogs: false,
      onOpenDeviceSpace: () => visits++,
    );
    final link = find.text(l.settingsCategoryAccessLinksTitle);
    await _reveal(tester, link);
    expect(find.text(l.settingsDataSnapshotBackupTitle), findsOneWidget);
    expect(find.text(l.settingsDataExportRawSnapshot), findsOneWidget);
    expect(find.text(l.settingsDataImportRawSnapshot), findsOneWidget);
    await tester.tap(link);
    await tester.pumpAndSettle();
    expect(visits, 1);
  });

  testWidgets('advanced JSON expands inline and keeps picks across searches', (
    tester,
  ) async {
    final l = await _pumpPanel(tester, _JsonPickerBridge(), showLogs: false);
    final advanced = find.text(l.settingsDataAdvancedBackupOptions);
    await _reveal(tester, advanced);
    expect(find.text(l.settingsDataJsonScope), findsOneWidget);
    expect(find.text(l.settingsDataExportChatJson), findsNothing);
    expect(find.text(l.settingsDataJsonImport), findsNothing);
    await tester.tap(advanced);
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.byType(DataSettingsPanel),
        matching: find.text(l.settingsDataJsonImport),
      ),
      findsOneWidget,
    );
    expect(find.text(l.settingsDataExportModelJson), findsOneWidget);
    expect(
      find.text(l.settingsDataAdvancedBackupOptionsDescription),
      findsOneWidget,
    );
    await tester.ensureVisible(find.text(l.settingsDataJsonImport));
    await tester.pumpAndSettle();
    await tester.tap(find.text(l.settingsDataExportChatJson));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Notes'));
    await tester.enterText(find.byType(TextField), 'plan');
    await tester.pumpAndSettle();
    expect(find.text('Notes'), findsNothing);
    await tester.tap(find.text(l.settingsDataJsonSelectAll));
    await tester.pumpAndSettle();
    expect(find.text(l.settingsDataJsonExportSelected(3)), findsOneWidget);
    await tester.tap(find.text(l.settingsDataJsonClear));
    await tester.pumpAndSettle();
    expect(find.text(l.settingsDataJsonExportSelected(0)), findsOneWidget);
    await tester.tap(find.text(l.cancel));
    await tester.pumpAndSettle();
    await tester.tap(find.text(l.settingsDataExportModelJson));
    await tester.pumpAndSettle();
    expect(find.text('alpha'), findsOneWidget);
    expect(find.text('beta'), findsOneWidget);
    await tester.tap(find.text(l.settingsDataJsonSelectAll));
    await tester.pumpAndSettle();
    expect(find.text(l.settingsDataJsonExportSelected(2)), findsOneWidget);
    await tester.tap(find.text(l.cancel));
    await tester.pumpAndSettle();
    expect(find.byType(Dialog), findsNothing);
    await tester.tap(advanced);
    await tester.pumpAndSettle();
    expect(find.text(l.settingsDataExportChatJson), findsNothing);
    expect(find.text(l.settingsDataJsonImport), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Operit1 import opens the shared page before choosing a file', (
    tester,
  ) async {
    final l10n = await _pumpPanel(tester, _LogBridge(), showLogs: false);
    final action = find.text(l10n.settingsDataImportOperit1Snapshot);
    expect(action.hitTestable(), findsOneWidget);
    expect(
      tester.getTopLeft(action).dy,
      lessThan(
        tester.getTopLeft(find.text(l10n.settingsDataDatabaseBackup)).dy,
      ),
    );
    await tester.tap(action);
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text(l10n.onboardingPickSnapshotFile), findsOneWidget);
    expect(
      tester
          .widget<FilledButton>(
            find.widgetWithText(
              FilledButton,
              l10n.settingsDataOperit1SnapshotImportAction,
            ),
          )
          .onPressed,
      isNull,
    );
    await tester.tap(find.widgetWithText(TextButton, l10n.cancel));
    await tester.pumpAndSettle();
    expect(find.byType(Dialog), findsNothing);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'storage is scanned on demand and only clears after confirmation',
    (tester) async {
      final pending = Completer<void>();
      final bridge = _StorageBridge()..pendingScan = pending.future;
      final l = await _pumpPanel(tester, bridge, showLogs: false);
      expect(bridge.scans, 0);
      await _openMaintenance(tester, l);
      await _reveal(tester, find.text(l.storageUsageTitle));
      await tester.tap(find.text(l.storageUsageTitle));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 450));
      await tester.pump(const Duration(milliseconds: 120));
      expect(
        find.text(l.storageScanningKind(l.storageWorkspaces)),
        findsOneWidget,
      );
      expect(find.text(l.storageScannedFiles(1284)), findsOneWidget);
      expect(find.text('896 MiB'), findsOneWidget);
      pending.complete();
      await tester.pumpAndSettle();
      expect(bridge.scans, 1);
      expect(find.text('512 MiB'), findsOneWidget);
      expect(find.text('400 MiB'), findsWidgets);
      await tester.tap(find.text(l.storageCacheLimit));
      await tester.pumpAndSettle();
      await tester.tap(find.text('1 GiB'));
      await tester.pumpAndSettle();
      await tester.tap(find.text(l.save));
      await tester.pumpAndSettle();
      expect(bridge.limit, 1024);
      await tester.tap(find.text(l.storageCacheClear));
      await tester.pumpAndSettle();
      await tester.tap(find.text(l.cancel));
      await tester.pumpAndSettle();
      expect(bridge.clears, 0);
      await tester.tap(find.text(l.storageCacheClear));
      await tester.pumpAndSettle();
      await tester.tap(
        find.widgetWithText(FilledButton, l.storageCacheClear).last,
      );
      await tester.pumpAndSettle();
      expect(bridge.clears, 1);
      expect(find.text('400 MiB'), findsNothing);
      await _reveal(tester, find.text(l.storageStagingClear));
      await tester.tap(find.text(l.storageStagingClear));
      await tester.pumpAndSettle();
      expect(bridge.stagingClears, 0);
      await tester.tap(find.widgetWithText(FilledButton, l.storageStagingClear));
      await tester.pumpAndSettle();
      expect(bridge.stagingClears, 1);
      expect(bridge.clears, 1);
      await tester.ensureVisible(find.text(l.storageWorkspaces));
      await tester.tap(find.text(l.storageWorkspaces));
      await tester.pumpAndSettle();
      expect(find.text('app-release.apk'), findsOneWidget);
      await tester.pageBack();
      await tester.pumpAndSettle();
      await tester.tap(find.text(l.storageUsageTitle));
      await tester.pumpAndSettle();
      expect(bridge.scans, 2);
    },
  );

  testWidgets('exports both logs even when the overview cannot load', (
    tester,
  ) async {
    final saver = _LogSavePlatform();
    FileSelectorPlatform.instance = saver;
    final l10n = await _pumpPanel(tester, _LogBridge());
    expect(find.text(l10n.settingsDataLogsSection), findsOneWidget);
    await tester.tap(find.text(l10n.settingsDataExportLogs));
    await tester.pumpAndSettle();
    expect(saver.text, contains('[CORE] 10:00:00.000 I/Core: core log'));
    expect(saver.text, contains('[CLIENT] '));
    expect(saver.text, contains('客户端诊断测试 🚀'));
    expect(saver.name, startsWith('operit-diagnostics-'));
    expect(saver.name, endsWith('.zip'));
    expect(saver.mimeType, 'application/zip');
    expect(saver.extensions, <String>['zip']);
    expect(
      find.text(l10n.savedTo('/selected/diagnostics.zip')),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
    AppToastController.instance.clearSnackBars();
  });

  testWidgets('cancelled save restores the button without a success message', (
    tester,
  ) async {
    final saver = _LogSavePlatform(cancel: true);
    FileSelectorPlatform.instance = saver;
    final l10n = await _pumpPanel(tester, _LogBridge());
    await tester.tap(find.text(l10n.settingsDataExportLogs));
    await tester.pumpAndSettle();
    expect(saver.calls, 1);
    expect(find.byType(SnackBar), findsNothing);
    expect(_exportButton(tester, l10n).onPressed, isNotNull);
    expect(tester.takeException(), isNull);
    AppToastController.instance.clearSnackBars();
  });

  testWidgets('a partial export is saved and visibly marked as partial', (
    tester,
  ) async {
    final saver = _LogSavePlatform();
    FileSelectorPlatform.instance = saver;
    final l10n = await _pumpPanel(
      tester,
      _LogBridge(stderr: 'Core disconnected'),
    );
    await tester.tap(find.text(l10n.settingsDataExportLogs));
    await tester.pumpAndSettle();
    expect(saver.text, contains('[EXPORT WARNING] CORE:'));
    expect(saver.text, contains('Core disconnected'));
    expect(saver.text, contains('客户端诊断测试 🚀'));
    expect(
      find.text(
        l10n.settingsDataLogsExportPartial('/selected/diagnostics.zip'),
      ),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
    AppToastController.instance.clearSnackBars();
  });

  testWidgets('save errors show a localized failure and restore the button', (
    tester,
  ) async {
    FileSelectorPlatform.instance = _LogSavePlatform(failSave: true);
    final l10n = await _pumpPanel(tester, _LogBridge());
    await tester.tap(find.text(l10n.settingsDataExportLogs));
    await tester.pumpAndSettle();
    expect(
      find.text(l10n.settingsDataLogsExportError('Bad state: Save failed')),
      findsOneWidget,
    );
    expect(_exportButton(tester, l10n).onPressed, isNotNull);
    expect(tester.takeException(), isNull);
    AppToastController.instance.clearSnackBars();
  });

  testWidgets('the export button is disabled while collection is pending', (
    tester,
  ) async {
    final pending = Completer<Object?>();
    final saver = _LogSavePlatform();
    FileSelectorPlatform.instance = saver;
    final l10n = await _pumpPanel(tester, _LogBridge(pending: pending.future));
    await tester.tap(find.text(l10n.settingsDataExportLogs));
    await tester.pump();
    final button = tester.widget<FilledButton>(
      find.ancestor(
        of: find.text(l10n.settingsDataLogsExporting),
        matching: find.byType(FilledButton),
      ),
    );
    expect(button.onPressed, isNull);
    expect(saver.calls, 0);
    pending.complete(<String, Object?>{'stdout': 'core log', 'stderr': ''});
    await tester.pumpAndSettle();
    expect(saver.calls, 1);
    expect(_exportButton(tester, l10n).onPressed, isNotNull);
    expect(tester.takeException(), isNull);
    AppToastController.instance.clearSnackBars();
  });

  testWidgets('narrow settings keep the export action accessible', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(340, 700);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final l10n = await _pumpPanel(tester, _LogBridge());
    expect(_exportButton(tester, l10n).onPressed, isNotNull);
    expect(tester.takeException(), isNull);
    AppToastController.instance.clearSnackBars();
  });
}

/// Renders the data panel with an isolated diagnostic transport.
Future<AppLocalizations> _pumpPanel(
  WidgetTester tester,
  _LogBridge bridge, {
  bool showLogs = true,
  VoidCallback? onOpenDeviceSpace,
}) async {
  await tester.pumpWidget(
    OperitTheme(
      initialThemePreferenceSnapshot:
          UserPreferencesManager.defaultThemePreferenceSnapshot,
      initialThemeIsReady: false,
      unconfiguredChildEnabled: true,
      hostInteractionHostsEnabled: false,
      child: Scaffold(
        body: DataSettingsPanel(
          onOpenDeviceSpace: onOpenDeviceSpace,
          clients: GeneratedCoreProxyClients(bridge),
          diagnosticLogExporter: DiagnosticLogExporter(
            clients: GeneratedCoreProxyClients(bridge),
            readClientLog: () async => '10:00:00.001 I/Client: 客户端诊断测试 🚀',
          ),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
  final l10n = AppLocalizations.of(
    tester.element(find.byType(DataSettingsPanel)),
  )!;
  if (showLogs) {
    await _openMaintenance(tester, l10n);
    await _reveal(tester, find.text(l10n.settingsDataExportLogs));
  }
  return l10n;
}

/// Expands the storage and diagnostics section below the transfer actions.
Future<void> _openMaintenance(WidgetTester tester, AppLocalizations l) async {
  final section = find.text(l.settingsDataMaintenance);
  await _reveal(tester, section);
  await tester.tap(section);
  await tester.pumpAndSettle();
}

/// Reads the effective typography after inherited and list tile styles merge.
TextStyle _renderedTextStyle(WidgetTester tester, Finder text) => tester
    .widget<RichText>(
      find.descendant(of: text, matching: find.byType(RichText)),
    )
    .text
    .style!;

/// Reveals an action inside the settings list before tapping it.
Future<void> _reveal(WidgetTester tester, Finder action) async {
  await tester.scrollUntilVisible(
    action,
    240,
    scrollable: find.byType(Scrollable).first,
  );
  await tester.pumpAndSettle();
  await tester.ensureVisible(action);
  await tester.pumpAndSettle();
}

FilledButton _exportButton(WidgetTester tester, AppLocalizations l10n) =>
    tester.widget<FilledButton>(
      find.ancestor(
        of: find.text(l10n.settingsDataExportLogs),
        matching: find.byType(FilledButton),
      ),
    );

class _LogSavePlatform extends FileSelectorPlatform {
  _LogSavePlatform({this.cancel = false, this.failSave = false});

  final bool cancel;
  final bool failSave;
  int calls = 0;
  String? text;
  String? name;
  String? mimeType;
  List<String>? extensions;

  @override
  Future<FileSaveLocation?> saveFile({
    required XFile file,
    List<XTypeGroup>? acceptedTypeGroups,
    SaveDialogOptions options = const SaveDialogOptions(),
  }) async {
    calls++;
    name = options.suggestedName;
    mimeType = file.mimeType;
    extensions = acceptedTypeGroups?.single.extensions;
    if (failSave) {
      throw StateError('Save failed');
    }
    if (cancel) {
      return null;
    }
    final zip = ZipDecoder().decodeBytes(
      await file.readAsBytes(),
      verify: true,
    );
    text = utf8.decode(zip.findFile('diagnostics.log')!.content);
    return FileSaveLocation('/selected/diagnostics.zip');
  }
}

class _JsonPickerBridge extends _LogBridge {
  /// Returns only the model labels and identities used by the export picker.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName != 'listJsonModels') return super.callBytes(request);
    return encodeCoreLink({
      'Ok': [
        for (final id in ['alpha', 'beta'])
          {
            'providerName': 'Example',
            'selection': {'providerId': 'example', 'modelId': id},
          },
      ],
    });
  }

  /// Offers only summaries so the picker cannot load any message content.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    expect(request.propertyName, 'chatHistoryListItemsFlow');
    return Stream.value(
      CoreEvent.raw(
        requestId: request.requestId,
        target: request.target,
        propertyName: request.propertyName,
        kind: 'Snapshot',
        valueBytes: encodeCoreLink([
          for (final title in ['Notes', 'Plan A', 'Plan B', 'Journal'])
            {
              'id': title,
              'title': title,
              'updatedAt': '1750000000000',
              'displayOrder': 0,
              'messageCount': 12,
              'workspaceId': null,
              'workspaceName': null,
              'locked': false,
              'pinned': false,
            },
        ]),
        decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
      ),
    );
  }
}

class _StorageBridge extends _LogBridge {
  Future<void>? pendingScan;

  /// Exercises the generated watch with an actual progress snapshot.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    expect(request.propertyName, 'storageScanProgressFlow');
    return Stream.value(
      CoreEvent.raw(
        requestId: request.requestId,
        target: request.target,
        propertyName: request.propertyName,
        kind: 'Snapshot',
        valueBytes: encodeCoreLink({
          'count': 1284,
          'bytes': 896 * 1048576,
          'kind': 'workspaces',
        }),
        decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
      ),
    );
  }

  int scans = 0;
  int limit = 512;
  int cache = 400;
  int clears = 0;
  int stagingClears = 0;

  /// Models the result returned by each scan or confirmed mutation.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    switch (request.methodName) {
      case 'coreVersion':
        return encodeCoreLink({'Ok': 'test'});
      case 'storageUsage':
        scans++;
        await pendingScan;
      case 'setFileCacheLimit':
        limit = (request.args as Map)['limitMiB'] as int;
      case 'clearExpiredStaging':
        stagingClears++;
      case 'clearFileCache':
        clears++;
        cache = 0;
      default:
        throw StateError(request.methodName);
    }
    return encodeCoreLink({
      'Ok': {
        'limitMiB': limit,
        'categories': [
          for (final (kind, size, path) in [
            ('workspaces', 1856, 'workspaces/mobile/build/app-release.apk'),
            ('attachments', 724, 'runtime/attachments/demo.mp4'),
            if (cache > 0)
              ('cache', cache, 'runtime/temp/clean_on_exit/release.apk'),
            ('chats', 185, 'runtime/data/database/chat.db'),
            ('plugins', 98, 'runtime/extensions/docs.toolpkg'),
            ('logs', 12, 'runtime/logs/app.log'),
          ])
            {
              'kind': kind,
              'bytes': size * 1048576,
              'count': 1,
              'largest': [
                {'path': path, 'bytes': size * 1048576},
              ],
            },
        ],
      },
    });
  }
}

class _LogBridge extends OperitRuntimeBridge {
  _LogBridge({this.stderr = '', this.pending});

  final String stderr;
  final Future<Object?>? pending;

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    expect(request.methodName, 'runCoreCommand');
    final response = pending == null
        ? <String, Object?>{
            'stdout': '10:00:00.000 I/Core: core log\n',
            'stderr': stderr,
          }
        : await pending;
    return encodeCoreLink({'Ok': response});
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
