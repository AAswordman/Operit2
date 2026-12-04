import 'dart:convert';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/features/packages/components/MarketEntryAvatar.dart';
import 'package:operit2/ui/features/packages/components/StoreCards.dart';
import 'package:operit2/ui/features/packages/market/MarketInstallStateStore.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

/// Serves the HTTP image contract and rejects HTTP URLs sent to file operations.
class _LogoBridge extends OperitRuntimeBridge {
  final reads = <String>[];
  final fileReads = <String>[];
  bool fail = false;
  bool directDisplay = false;

  /// Mirrors the file resolver that rejected HTTPS logo URLs in the running app.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'readFileBytes') {
      fileReads.add((request.args as Map)['path'] as String);
      throw StateError('Relative file paths require a current file directory');
    }
    throw UnsupportedError('Unexpected Core call: ${request.methodName}');
  }

  /// Delivers one terminal image result over the real generated stream route.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) async* {
    expect(request.propertyName, 'imageBytes');
    final path = (request.args as Map)['url'] as String;
    reads.add(path);
    final bytes = path.endsWith('.svg')
        ? Uint8List.fromList(
            utf8.encode(
              '<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">'
              '<rect width="8" height="8" fill="currentColor"/></svg>',
            ),
          )
        : base64Decode(
            'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAAXNSR0IArs4c6QAAAARnQU1BAACxjwv8YQUAAAAJcEhZcwAADsMAAA7DAcdvqGQAAAANSURBVBhXY2Bg+P8fAAMCAf/Jsq3uAAAAAElFTkSuQmCC',
          );
    yield CoreEvent.raw(
      requestId: request.requestId,
      target: request.target,
      propertyName: request.propertyName,
      kind: 'Changed',
      valueBytes: encodeCoreLink({
        'bytes': directDisplay ? Uint8List(0) : bytes,
        'displayUrl': directDisplay ? path : null,
        'error': fail ? 'Logo host unavailable' : null,
      }),
      decodeValue: (data) => decodeCoreLink<Object?>(data),
    );
  }

  /// Rejects unused push and snapshot operations.
  @override
  dynamic noSuchMethod(Invocation invocation) => throw UnimplementedError();
}

/// Builds a server-shaped entry with an optional versioned logo URL.
MarketEntrySummary _entry([String? url]) => MarketEntrySummary.fromJson({
  'id': 'logo-package',
  'type': 'package',
  'title': 'Logo Package',
  'logoUrl': url,
  'latestVersion': {'apiVersion': '2.0.0'},
});

/// Gives market widgets a real theme and bounded layout.
Widget _surface(Widget child) => OperitTheme(
  initialThemePreferenceSnapshot:
      UserPreferencesManager.defaultThemePreferenceSnapshot,
  initialThemeIsReady: false,
  unconfiguredChildEnabled: true,
  hostInteractionHostsEnabled: false,
  child: MaterialApp(
    theme: ThemeData.dark(),
    home: Scaffold(body: Center(child: child)),
  ),
);

/// Verifies model decoding, shared downloads, source changes and explicit errors.
void main() {
  testWidgets(
    'market cards and rows share their SVG logo and retain API marks',
    (tester) async {
      final bridge = _LogoBridge();
      final store = MarketInstallStateStore.of(
        GeneratedCoreProxyClients(bridge),
      );
      final entry = _entry('https://market.test/plugin-v1.logo.svg');
      expect(entry.toJson()['logoUrl'], entry.logoUrl);
      await tester.pumpWidget(
        _surface(
          Column(
            children: [
              SizedBox(
                width: 260,
                height: 224,
                child: StoreMarketCard(entry: entry, installState: store),
              ),
              StoreMarketRow(entry: entry, installState: store),
            ],
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(bridge.reads, [entry.logoUrl]);
      expect(bridge.fileReads, isEmpty);
      expect(find.byType(SvgPicture), findsNWidgets(2));
      expect(
        find.byWidgetPredicate(
          (widget) =>
              widget is Semantics && widget.properties.label == 'API 2.0.0',
        ),
        findsNWidgets(2),
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('a changed logo URL replaces the SVG with the new PNG', (
    tester,
  ) async {
    final bridge = _LogoBridge();
    final clients = GeneratedCoreProxyClients(bridge);
    await tester.pumpWidget(
      _surface(
        MarketEntryAvatar(
          clients: clients,
          entry: _entry('https://market.test/v1.logo.svg'),
          size: 88,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(SvgPicture), findsOneWidget);
    await tester.pumpWidget(
      _surface(
        MarketEntryAvatar(
          clients: clients,
          entry: _entry('https://market.test/v2.logo.png'),
          size: 88,
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.byType(SvgPicture), findsNothing);
    expect(find.byType(Image), findsOneWidget);
    expect(find.byIcon(Icons.broken_image_outlined), findsNothing);
    expect(bridge.reads, hasLength(2));
    expect(tester.takeException(), isNull);
  });

  testWidgets('entries without logos make no download', (tester) async {
    final bridge = _LogoBridge();
    await tester.pumpWidget(
      _surface(
        MarketEntryAvatar(
          clients: GeneratedCoreProxyClients(bridge),
          entry: _entry(),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(bridge.reads, isEmpty);
    expect(find.text('LP'), findsOneWidget);
  });

  testWidgets('host display URLs use the selected browser image delivery', (
    tester,
  ) async {
    final bridge = _LogoBridge()..directDisplay = true;
    final entry = _entry('https://market.test/direct.logo.svg');
    await tester.pumpWidget(
      _surface(
        MarketEntryAvatar(
          clients: GeneratedCoreProxyClients(bridge),
          entry: entry,
        ),
      ),
    );
    await tester.pumpAndSettle();
    final image = tester.widget<Image>(find.byType(Image));
    expect((image.image as NetworkImage).url, entry.logoUrl);
    expect(
      (image.image as NetworkImage).webHtmlElementStrategy,
      WebHtmlElementStrategy.prefer,
    );
    expect(bridge.reads, [entry.logoUrl]);
    expect(bridge.fileReads, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('failed downloads display an error and can reload on reopening', (
    tester,
  ) async {
    final bridge = _LogoBridge()..fail = true;
    final clients = GeneratedCoreProxyClients(bridge);
    final entry = _entry('https://market.test/retry.logo.svg');
    await tester.pumpWidget(
      _surface(MarketEntryAvatar(clients: clients, entry: entry)),
    );
    await tester.pumpAndSettle();
    expect(find.byIcon(Icons.broken_image_outlined), findsOneWidget);
    expect(find.text('LP'), findsNothing);
    bridge.fail = false;
    await tester.pumpWidget(_surface(const SizedBox()));
    await tester.pumpWidget(
      _surface(MarketEntryAvatar(clients: clients, entry: entry)),
    );
    await tester.pumpAndSettle();
    expect(find.byType(SvgPicture), findsOneWidget);
    expect(bridge.reads, hasLength(2));
    expect(tester.takeException(), isNull);
  });
}
