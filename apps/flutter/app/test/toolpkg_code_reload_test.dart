import 'dart:async';
import 'dart:convert';
import 'package:flutter/foundation.dart' show Uint8List;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/features/packages/model/ExtensionCatalogController.dart';
import 'package:operit2/ui/features/packages/screens/ExtensionsPane.dart';
import 'package:operit2/ui/main/navigation/ToolPkgCodeUpdateRegistry.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUpAll(ClientLogger.initialize);

  group('ToolPkgCodeUpdateRegistry', () {
    test(
      'merges changed packages, resolves names and reloads selectively',
      () async {
        final controller = StreamController<String>();
        final reloads = <List<String>>[];
        final registry = ToolPkgCodeUpdateRegistry(
          updatesStream: () => controller.stream,
          displayNameResolver: (name) => name == 'pkg.a' ? 'Alpha 插件' : null,
        );
        registry.start();

        controller.add(
          jsonEncode({
            'seq': 1,
            'packages': ['pkg.a', 'pkg.b'],
          }),
        );
        await Future<void>.delayed(Duration.zero);
        expect(registry.pending.map((e) => e.packageName).toList(), [
          'pkg.a',
          'pkg.b',
        ]);
        expect(registry.pending.first.displayName, 'Alpha 插件');
        expect(registry.isPending('pkg.b'), isTrue);

        // Same batch or repeated package does not duplicate.
        controller.add(
          jsonEncode({
            'seq': 2,
            'packages': ['pkg.a'],
          }),
        );
        controller.add('not-json');
        await Future<void>.delayed(Duration.zero);
        expect(registry.pending.length, 2);

        registry.onReload = (names) async {
          reloads.add(List<String>.from(names));
          registry.markReloaded(names);
        };
        await registry.reload(['pkg.a']);
        expect(reloads, [
          ['pkg.a'],
        ]);
        expect(registry.pending.map((e) => e.packageName).toList(), ['pkg.b']);

        await registry.reloadAll();
        expect(reloads.last, ['pkg.b']);
        expect(registry.pending, isEmpty);
        await controller.close();
        registry.dispose();
      },
    );

    test(
      'ignores initial empty state and resolves handler results per package',
      () async {
        final source = StreamController<String>.broadcast();
        final registry = ToolPkgCodeUpdateRegistry(
          updatesStream: () => source.stream,
        )..start();
        addTearDown(() async {
          await source.close();
          registry.dispose();
        });

        // StateFlow replays its initial "{}" value on subscribe: must be ignored.
        source.add('{}');
        source.add('{"seq":1,"packages":["pkg.a","pkg.b"]}');
        await Future<void>.delayed(Duration.zero);
        expect(registry.pending.length, 2);

        var bRuns = 0;
        final disposeA = registry.registerReloadHandler('pkg.a', () async {});
        registry.registerReloadHandler('pkg.b', () async {
          bRuns++;
          throw StateError('boom-$bRuns');
        });

        // pkg.a succeeds (cleared), pkg.b fails (kept + error thrown).
        Object? err;
        await registry.reloadAll().catchError((Object e) => err = e);
        expect(err, isNotNull);
        expect(registry.isPending('pkg.a'), isFalse);
        expect(registry.isPending('pkg.b'), isTrue);
        expect(bRuns, 1);

        disposeA();

        // Dispose is idempotent and only removes that registration.
        disposeA();
      },
    );
    test(
      'in-flight reload does not clear a newer code event for the same package',
      () async {
        final source = StreamController<String>.broadcast();
        final registry = ToolPkgCodeUpdateRegistry(
          updatesStream: () => source.stream,
        )..start();
        addTearDown(() async {
          await source.close();
          registry.dispose();
        });

        final gate = Completer<void>();
        registry.registerReloadHandler('pkg.a', () => gate.future);

        source.add('{"seq":1,"packages":["pkg.a"]}');
        await Future<void>.delayed(Duration.zero);
        expect(registry.isPending('pkg.a'), isTrue);

        final r1 = registry.reloadAll();
        await Future<void>.delayed(Duration.zero);
        // v3 source edit arrives while v2 reload is still running.
        source.add('{"seq":2,"packages":["pkg.a"]}');
        await Future<void>.delayed(Duration.zero);

        gate.complete();
        await r1;
        // v3 must remain pending; user still sees the banner/sheet to reload v3.
        expect(registry.isPending('pkg.a'), isTrue);

        // Subsequent reload with no intervening event clears it.
        await registry.reloadAll();
        expect(registry.isPending('pkg.a'), isFalse);
      },
    );
  });

  group('ExtensionsPane code-change attention', () {
    Future<void> pumpPane(
      WidgetTester tester,
      ToolPkgCodeUpdateRegistry registry,
    ) async {
      final entries = [
        _catalogEntry('pkg.a', 'Alpha 插件', '1.1.0'),
        _catalogEntry('pkg.b', 'Beta 插件', '0.3.15'),
      ];
      final bridge = _ExtensionBridge(entries);
      final clients = GeneratedCoreProxyClients(bridge);
      final controller = ExtensionCatalogController.of(clients);
      addTearDown(controller.detach);
      await tester.pumpWidget(
        OperitTheme(
          initialThemePreferenceSnapshot:
              UserPreferencesManager.defaultThemePreferenceSnapshot,
          initialThemeIsReady: false,
          unconfiguredChildEnabled: true,
          hostInteractionHostsEnabled: false,
          child: MaterialApp(
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            supportedLocales: AppLocalizations.supportedLocales,
            locale: const Locale('zh'),
            home: Scaffold(
              body: ToolPkgCodeUpdateScope(
                registry: registry,
                child: ExtensionsPane(
                  controller: controller,
                  query: '',
                  onAdd: () {},
                ),
              ),
            ),
          ),
        ),
      );
      controller.attach();
      await pumpFrames(tester);
    }

    testWidgets(
      'shows one aggregate card, bottom sheet per-row and reload-all, no later button',
      (tester) async {
        final source = StreamController<String>.broadcast();
        final reloads = <List<String>>[];
        final registry = ToolPkgCodeUpdateRegistry(
          updatesStream: () => source.stream,
        );
        registry.onReload = (names) async {
          reloads.add(List<String>.from(names));
          registry.markReloaded(names);
        };
        registry.start();

        // Before any code change, attention block is absent.
        await pumpPane(tester, registry);
        expect(find.textContaining('代码已变更'), findsNothing);

        source.add(
          jsonEncode({
            'seq': 1,
            'packages': ['pkg.a', 'pkg.b'],
          }),
        );
        await pumpFrames(tester);

        final cardFinder = find.textContaining('plugins have code changes');
        expect(find.text('2 个插件代码已变更'), findsOneWidget);
        await tester.tap(find.text('2 个插件代码已变更'));
        await pumpFrames(tester);

        // Bottom sheet lists both plugins and per-row reload buttons, plus reload-all, no later.
        expect(find.text('代码已变更的插件'), findsOneWidget);
        expect(find.text('Alpha 插件'), findsWidgets);
        expect(find.text('Beta 插件'), findsWidgets);
        expect(find.text('立即重载'), findsNWidgets(2));
        expect(find.text('全部重载'), findsOneWidget);
        expect(find.textContaining('稍后'), findsNothing);

        // Reload one row removes only it from the sheet.
        await tester.tap(find.text('立即重载').first);
        await pumpFrames(tester);
        expect(reloads, [
          ['pkg.a'],
        ]);
        expect(registry.pending.single.packageName, 'pkg.b');
        expect(find.text('立即重载'), findsOneWidget);
        expect(find.text('全部重载'), findsNothing);

        // Close sheet, reopen with two packages, reload all closes sheet.
        Navigator.of(tester.element(find.text('代码已变更的插件'))).pop();
        await pumpFrames(tester);
        source.add(
          jsonEncode({
            'seq': 2,
            'packages': ['pkg.a'],
          }),
        );
        await pumpFrames(tester);
        await tester.tap(find.text('2 个插件代码已变更'));
        await pumpFrames(tester);
        await tester.tap(find.text('全部重载'));
        await pumpFrames(tester);
        expect(reloads.last, unorderedEquals(['pkg.a', 'pkg.b']));
        expect(registry.pending, isEmpty);
        expect(find.text('代码已变更的插件'), findsNothing);

        await source.close();
        registry.dispose();
      },
    );
  });

  group('ExtensionsPane without scope uses injected singleton safely', () {
    test('ToolPkgCodeUpdateScope.of falls back to instance when absent', () {
      expect(ToolPkgCodeUpdateScope.debugDefaultRegistry, isNotNull);
    });
  });
}

Future<void> pumpFrames(WidgetTester tester) async {
  for (var i = 0; i < 10; i++) {
    await tester.pump(const Duration(milliseconds: 100));
  }
}

core_proxy.ExtensionCatalogEntry _catalogEntry(
  String id,
  String name,
  String version,
) => core_proxy.ExtensionCatalogEntry(
  id: id,
  kind: 'toolpkg',
  source: 'external',
  displayName: name,
  description: '',
  version: version,
  authors: const [],
  category: '',
  scope: 'device',
  activationState: 'enabled',
  runtimeState: 'ready',
  updateState: 'none',
  isCustomized: false,
  marketEntryId: null,
  installedMarketVersionId: null,
  logoResourceKey: null,
  logoMimeType: null,
  toolCount: 1,
  subpackageCount: 0,
  uiModuleCount: 1,
  hasUi: true,
  chatSidebarEntryIds: const [],
  dependencyIssueCount: 0,
);

class _ExtensionBridge extends OperitRuntimeBridge {
  _ExtensionBridge(this.entries);
  final List<core_proxy.ExtensionCatalogEntry> entries;

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async =>
      encodeCoreLink({'Ok': await call(request)});

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      const Stream.empty();

  @override
  Future<Object?> call(CoreCallRequest request) async {
    switch (request.methodName) {
      case 'getExtensionCatalogSnapshot':
        return core_proxy.ExtensionCatalogSnapshot(
          revision: 1,
          installed: entries,
          bundledAvailable: const [],
          diagnostics: const [],
        ).toJson();
      case 'checkExtensionCatalogUpdates':
        return const <Object?>[];
      case 'getToolPkgContainerRuntimes':
        return const <Object?>[];
    }
    return null;
  }
}
