import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/packages/components/ExtensionAvatar.dart';
import 'package:operit2/ui/features/settings/model/ProviderTypePicker.dart';

void main() {
  testWidgets('groups provider types in order and hides legacy OTHER', (
    tester,
  ) async {
    final l10n = await AppLocalizations.delegate.load(const Locale('en'));
    await _showPicker(tester, [
      _entry('OPENAI', 'OpenAI', 'vendor'),
      _entry('OPENAI_GENERIC', 'OpenAI compatible', 'custom'),
      _entry('OTHER', 'Other', 'custom'),
      _entry('OPENAI_CODEX', 'OpenAI Codex', 'subscription'),
      _entry(
        'toolpkg:fixture:provider',
        'Fixture Provider',
        'plugin',
        pluginPackageName: 'fixture',
      ),
      _entry('OPENROUTER', 'OpenRouter', 'relay'),
      _entry('OLLAMA', 'Ollama', 'local'),
    ]);

    final headingOffsets = [
      l10n.settingsModelProviderCategorySubscription,
      l10n.settingsModelProviderCategoryPlugin,
      l10n.settingsModelProviderCategoryVendor,
      l10n.settingsModelProviderCategoryRelay,
      l10n.settingsModelProviderCategoryLocal,
      l10n.settingsModelProviderCategoryCustom,
    ].map((title) => tester.getTopLeft(find.text(title)).dy).toList();
    expect(headingOffsets, orderedEquals([...headingOffsets]..sort()));
    expect(find.text('Fixture Provider'), findsOneWidget);
    expect(find.text('Other'), findsNothing);
  });

  testWidgets(
    'a plugin entry shows its package logo once the clients are given',
    (tester) async {
      final entries = <ProviderCatalogEntry>[
        _entry('OPENAI', 'OpenAI', 'vendor'),
        _entry(
          'toolpkg:fixture:provider',
          'Fixture Provider',
          'plugin',
          pluginPackageName: 'fixture',
        ),
      ];
      await _showPicker(tester, entries);
      expect(find.byType(ExtensionLogoImage), findsNothing);

      final bridge = _LogoBridge();
      await _showPicker(
        tester,
        entries,
        clients: GeneratedCoreProxyClients(bridge),
      );
      await tester.pumpAndSettle();
      expect(find.byType(ExtensionLogoImage), findsOneWidget);
      expect(bridge.reads, 1);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('explains the empty plugin group until a search is entered', (
    tester,
  ) async {
    final l10n = await AppLocalizations.delegate.load(const Locale('en'));
    await _showPicker(tester, [_entry('OPENAI', 'OpenAI', 'vendor')]);

    final hint = find.text(l10n.settingsModelProviderCategoryPluginEmpty);
    expect(hint, findsOneWidget);
    await tester.enterText(find.byType(TextField), 'absent');
    await tester.pump();
    expect(hint, findsNothing);
    expect(find.text(l10n.settingsModelProviderSearchEmpty), findsOneWidget);
  });
}

Future<void> _showPicker(
  WidgetTester tester,
  List<ProviderCatalogEntry> entries, {
  GeneratedCoreProxyClients? clients,
}) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = const Size(1000, 800);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(tester.view.resetPhysicalSize);
  await tester.pumpWidget(
    MaterialApp(
      locale: const Locale('en'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(
        body: ProviderTypePicker(
          entries: entries,
          configuredProviderTypeIds: const <String>{},
          selectedProviderTypeId: null,
          onSelected: (_) {},
          clients: clients,
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();
}

ProviderCatalogEntry _entry(
  String id,
  String name,
  String category, {
  String? pluginPackageName,
}) => ProviderCatalogEntry(
  providerTypeId: id,
  displayName: name,
  category: category,
  displayNames: {'en': name},
  logoAsset: null,
  logoColored: false,
  pluginPackageName: pluginPackageName,
  authMethods: const [],
  defaultEndpoint: '',
  endpointOptions: const [],
  operations: const [],
  models: const [],
);

/// Answers the package logo reads; any other Core call fails the test.
class _LogoBridge extends OperitRuntimeBridge {
  int reads = 0;

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    expect(request.methodName, 'readToolPkgLogoBytes');
    reads += 1;
    return encodeCoreLink(<Object?>[
      0,
      {
        'resourceKey': 'package_logo',
        'mimeType': 'image/svg+xml',
        'fileName': 'logo.svg',
        'bytes': Uint8List.fromList(
          '<svg xmlns="http://www.w3.org/2000/svg" width="24" height="24">'
                  '<circle cx="12" cy="12" r="12" fill="#6E56CF"/></svg>'
              .codeUnits,
        ),
      },
    ]);
  }

  @override
  dynamic noSuchMethod(Invocation invocation) => throw UnimplementedError();
}
