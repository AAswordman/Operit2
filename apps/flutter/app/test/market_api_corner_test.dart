import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/features/packages/components/ExtensionAvatar.dart';
import 'package:operit2/ui/features/packages/components/StoreCards.dart';
import 'package:operit2/ui/features/packages/components/StoreOfficialExtensionRow.dart';
import 'package:operit2/ui/features/packages/market/MarketFilters.dart';
import 'package:operit2/ui/features/packages/model/ExtensionCatalogController.dart';
import 'package:operit2/ui/features/packages/market/MarketInstallStateStore.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

class _BadgeBridge extends OperitRuntimeBridge {
  /// Supplies the installation state observed by each live market row.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async => encodeCoreLink({
    'Ok': switch (request.methodName) {
      'getInstalledMarketVersions' => <String, String>{},
      'getPublishablePackageSources' => <Object?>[],
      _ => throw StateError(request.methodName),
    },
  });

  /// No installs occur during the badge layout checks.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      const Stream.empty();

  @override
  dynamic noSuchMethod(Invocation invocation) => throw UnimplementedError();
}

void main() {
  testWidgets(
    'official scripts and ToolPkg use the declared API for corners and search',
    (tester) async {
      final clients = GeneratedCoreProxyClients(_BadgeBridge());
      const filters = MarketFilters(v2Only: true, platform: 'web');
      for (final (kind, api, marked) in [
        ('script', '2.0.0', true),
        ('toolpkg', '2.0.1', true),
        ('toolpkg', '1.0.0', false),
      ]) {
        final candidate = ExtensionCatalogCandidate.fromJson({
          'id': 'demo',
          'kind': kind,
          'displayName': 'Demo',
          'description': '',
          'authors': [],
          'version': '1.0.0',
          'apiVersion': api,
          'category': '',
          'requiredScope': null,
          'toolCount': 1,
          'subpackageCount': 0,
          'supportedPlatforms': ['web'],
        });
        await tester.pumpWidget(
          OperitTheme(
            initialThemePreferenceSnapshot:
                UserPreferencesManager.defaultThemePreferenceSnapshot,
            initialThemeIsReady: false,
            unconfiguredChildEnabled: true,
            hostInteractionHostsEnabled: false,
            child: Scaffold(
              body: StoreOfficialExtensionRow(
                candidate: candidate,
                controller: ExtensionCatalogController.of(clients),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(_corners, marked ? findsOneWidget : findsNothing);
        expect(filters.matchesCandidate(candidate), marked);
        expect(
          const MarketFilters(platform: 'ios').matchesCandidate(candidate),
          isFalse,
        );
      }
    },
  );

  for (final (brightness, apiVersion) in [
    (Brightness.light, '2.0.0'),
    (Brightness.dark, '2.0.1'),
    (Brightness.light, '2.10.0'),
  ]) {
    testWidgets(
      'API $apiVersion corners stay on banner and avatars in ${brightness.name}',
      (tester) async {
        final installState = MarketInstallStateStore.of(
          GeneratedCoreProxyClients(_BadgeBridge()),
        );
        final entry = MarketEntrySummary.fromJson({
          'id': 'modern',
          'type': 'package',
          'title': 'Music Studio',
          'description': 'Music tools',
          'latestVersion': {'apiVersion': apiVersion},
        });
        await tester.pumpWidget(_testApp(entry, installState, brightness));
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);

        final banner = find.byType(StoreFeaturedBanner);
        final bannerMark = _cornerIn(banner, apiVersion);
        expect(bannerMark, findsOneWidget);
        expect(tester.getSize(bannerMark), const Size.square(32));
        expect(tester.getTopLeft(bannerMark), tester.getTopLeft(banner));

        for (final host in [
          find.byType(StoreMarketCard),
          find.byType(StoreMarketRow),
        ]) {
          final mark = _cornerIn(host, apiVersion);
          final avatar = find.descendant(
            of: host,
            matching: find.byType(ExtensionAvatar),
          );
          expect(mark, findsOneWidget);
          expect(tester.getSize(mark), const Size.square(20));
          expect(tester.getTopLeft(mark), tester.getTopLeft(avatar));
          expect(
            tester.getRect(avatar).contains(tester.getBottomRight(mark)),
            isTrue,
          );
        }
      },
    );
  }

  for (final input in [
    (type: 'package', api: '1.0.0'),
    (type: 'package', api: null),
    (type: 'skill', api: '2.0.0'),
  ]) {
    testWidgets('${input.type} API ${input.api} has no v2 corners', (
      tester,
    ) async {
      final entry = MarketEntrySummary.fromJson({
        'id': 'legacy',
        'type': input.type,
        'title': 'Legacy',
        'latestVersion': {'apiVersion': input.api},
      });
      await tester.pumpWidget(
        _testApp(
          entry,
          MarketInstallStateStore.of(GeneratedCoreProxyClients(_BadgeBridge())),
          Brightness.light,
        ),
      );
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      expect(_corners, findsNothing);
    });
  }
}

final _corners = find.byWidgetPredicate(
  (widget) =>
      widget is Semantics &&
      const {
        'ToolPkg API 2.0.0',
        'ToolPkg API 2.0.1',
      }.contains(widget.properties.label),
);
Finder _cornerIn(Finder host, String apiVersion) => find.descendant(
  of: host,
  matching: find.byWidgetPredicate(
    (widget) =>
        widget is Semantics &&
        widget.properties.label == 'ToolPkg API $apiVersion',
  ),
);

Widget _testApp(
  MarketEntrySummary entry,
  MarketInstallStateStore installState,
  Brightness brightness,
) => OperitTheme(
  initialThemePreferenceSnapshot:
      UserPreferencesManager.defaultThemePreferenceSnapshot,
  initialThemeIsReady: false,
  unconfiguredChildEnabled: true,
  hostInteractionHostsEnabled: false,
  child: MaterialApp(
    theme: ThemeData(
      colorScheme: ColorScheme.fromSeed(
        seedColor: Colors.blue,
        brightness: brightness,
      ),
    ),
    home: Scaffold(
      body: Column(
        children: [
          SizedBox(
            height: 200,
            child: StoreFeaturedBanner(
              entry: entry,
              installState: installState,
            ),
          ),
          SizedBox(
            width: 260,
            height: 224,
            child: StoreMarketCard(entry: entry, installState: installState),
          ),
          StoreMarketRow(entry: entry, installState: installState),
        ],
      ),
    ),
  ),
);
