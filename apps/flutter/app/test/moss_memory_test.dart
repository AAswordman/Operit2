import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart'
    show CachingAssetBundle, LogicalKeyboardKey, rootBundle;
import 'package:flutter_test/flutter_test.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/moss/MossMemoryPage.dart';
import 'package:operit2/ui/features/moss/MossMemoryCard.dart';
import 'package:operit2/ui/features/moss/MossMemoryControls.dart';
import 'package:operit2/ui/features/moss/MossPress.dart';
import 'package:operit2/ui/features/moss/MossSetup.dart';

void main() {
  setUpAll(ClientLogger.initialize);

  Future<void> openSetup(WidgetTester tester, _MemoryBridge bridge) async {
    final clients = GeneratedCoreProxyClients(bridge);
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('en'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => unawaited(showMossSetup(context, clients)),
              child: const Text('Open setup'),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.text('Open setup'));
    await tester.pumpAndSettle();
    expect(bridge.commands, [
      {'kind': 'setup_status'},
    ]);
    expect(find.byType(MemoryDialog), findsOneWidget);
  }

  Future<void> tapVisible(WidgetTester tester, String text) async {
    final button = find.text(text);
    await tester.ensureVisible(button);
    await tester.pumpAndSettle();
    expect(button.hitTestable(), findsOneWidget);
    await tester.tap(button);
    await tester.pumpAndSettle();
  }

  Finder control(String name) => find.byKey(ValueKey('memory-$name'));

  Future<void> press(WidgetTester tester, String name) async {
    final button = control(name);
    await tester.ensureVisible(button);
    await tester.pumpAndSettle();
    expect(button.hitTestable(), findsOneWidget);
    await tester.tap(button);
    await tester.pumpAndSettle();
  }

  Future<void> openReport(WidgetTester tester, _MemoryBridge bridge) async {
    await tester.pumpWidget(
      MaterialApp(
        home: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
      ),
    );
    await tester.pumpAndSettle();
    await tapVisible(tester, 'reports');
    expect(control('content'), findsOneWidget);
    expect(control('text'), findsNothing);
  }

  testWidgets('quick setup and free editing preserve one handwritten persona', (
    tester,
  ) async {
    final bridge = _MemoryBridge();
    await openSetup(tester, bridge);
    final body = find.byKey(const ValueKey('moss-persona-body'));
    await tester.enterText(body, 'Curiosity matters.\nAsk why.');
    await tapVisible(tester, 'Concise');
    await tapVisible(tester, 'Rigorous');
    await tapVisible(tester, 'Ask before sending');
    await tapVisible(tester, 'Free editing');
    final text = tester.widget<TextField>(body).controller!.text;
    expect(text, startsWith('Curiosity matters.\nAsk why.\n'));
    expect(text, isNot(contains('Be concise')));
    expect(text, contains('Explain evidence'));
    expect(text, contains('Ask me before sending'));
    await tester.enterText(body, '$text\nKeep imagining.');
    await tapVisible(tester, 'Quick setup');
    await tapVisible(tester, 'Save');
    expect(bridge.commands.last, {
      'kind': 'setup',
      'persona': '$text\nKeep imagining.',
      'versions': {'persona': 7},
    });
    expect(tester.takeException(), isNull);
  });

  testWidgets('proposed text stays inactive until reviewed and edited', (
    tester,
  ) async {
    final bridge = _MemoryBridge()
      ..draft = {
        'text': 'Warm and curious',
        'baseVersion': 5,
        'version': 12,
        'source': 'moss',
      };
    await openSetup(tester, bridge);
    expect(find.textContaining('not active'), findsOneWidget);
    expect(find.textContaining('Your persona changed'), findsOneWidget);
    await tapVisible(tester, 'Edit proposal');
    expect(bridge.commands, [
      {'kind': 'setup_status'},
    ]);
    final body = find.byKey(const ValueKey('moss-persona-body'));
    expect(tester.widget<TextField>(body).controller!.text, 'Warm and curious');
    await tester.enterText(body, 'Warm, curious and precise');
    await tapVisible(tester, 'Confirm and save');
    expect(bridge.commands.last, {
      'kind': 'setup',
      'persona': 'Warm, curious and precise',
      'draftVersion': 12,
      'versions': {'persona': 7},
    });
  });

  testWidgets('dismissing a proposal sends no replacement text', (
    tester,
  ) async {
    final bridge = _MemoryBridge()
      ..draft = {'text': 'Proposed style', 'baseVersion': 7, 'version': 18};
    await openSetup(tester, bridge);
    await tapVisible(tester, 'Dismiss draft');
    expect(bridge.commands.last, {
      'kind': 'setup',
      'draftVersion': 18,
      'versions': {},
    });
  });

  testWidgets('a conflict requires comparing the two scopes before saving', (
    tester,
  ) async {
    final bridge = _MemoryBridge();
    bridge.entry!.addAll({
      'confirmed': true,
      'conflict': true,
      'alternatives': [
        {
          'version': 11,
          'text': 'Short private report',
          'source': 'user',
          'updatedAt': 1100,
          'shared': false,
          'confirmed': true,
        },
      ],
    });
    await tester.pumpWidget(
      MaterialApp(
        home: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('Conflict · paused'), findsOneWidget);
    await tapVisible(tester, 'reports');
    expect(find.textContaining('Conflicting edits are paused'), findsOneWidget);
    expect(control('adopt'), findsNothing);
    await press(tester, 'edit');
    final alternate = find.text('Use this text and scope').last;
    await tester.ensureVisible(alternate);
    await tester.pumpAndSettle();
    await tester.tap(alternate);
    await tester.pumpAndSettle();
    await tapVisible(tester, 'Resolve');
    expect(bridge.commands.singleWhere((item) => item['kind'] == 'save'), {
      'kind': 'save',
      'path': 'experiences/reports',
      'version': 4,
      'resolveVersions': [11],
      'text': 'Short private report',
      'shared': false,
      'expiresAt': null,
    });
    expect(control('content'), findsOneWidget);
    await press(tester, 'close');
  });

  testWidgets('learning keeps the review deadline separate from expiry', (
    tester,
  ) async {
    final bridge = _MemoryBridge();
    bridge.entry!['expiresAt'] = DateTime.now()
        .add(const Duration(days: 30))
        .millisecondsSinceEpoch;
    await openReport(tester, bridge);
    expect(find.text('Inactive'), findsOneWidget);
    expect(find.text('Review by'), findsOneWidget);
    await press(tester, 'edit');
    expect(find.text('Expires'), findsOneWidget);
    expect(find.text('No expiry'), findsOneWidget);
    await press(tester, 'cancel');
    await press(tester, 'close');
    expect(bridge.commands.map((r) => r['kind']), ['list', 'read']);
  });

  testWidgets('time-only evidence groups by second without implying success', (
    tester,
  ) async {
    final bridge = _MemoryBridge();
    bridge.entry!['evidence'] = [1000, 1120, 2100];
    await openReport(tester, bridge);
    await tapVisible(tester, 'Evidence');
    expect(find.text('Evidence · 2'), findsOneWidget);
    expect(find.text('Evidence · 1'), findsOneWidget);
    expect(find.textContaining('Successful'), findsNothing);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    await press(tester, 'close');
    expect(bridge.commands.map((r) => r['kind']), ['list', 'read']);
  });

  testWidgets('negative feedback is scoped to the displayed version', (
    tester,
  ) async {
    final bridge = _MemoryBridge();
    bridge.entry!.addAll({
      'confirmed': true,
      'observations': [
        {'id': 'a', 'messageAt': 1000, 'at': 900, 'success': true},
        {'id': 'b', 'messageAt': 1100, 'at': 950, 'success': false},
      ],
    });
    await tester.pumpWidget(
      MaterialApp(
        home: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
      ),
    );
    await tester.pumpAndSettle();
    await tapVisible(tester, 'reports');
    await tapVisible(tester, 'Run evidence');
    expect(find.textContaining('Failed 1'), findsOneWidget);
    await tester.binding.handlePopRoute();
    await tester.pumpAndSettle();
    await tapVisible(tester, 'Unhelpful and pause');
    expect(bridge.commands.where((r) => r['kind'] == 'feedback'), isEmpty);
    await press(tester, 'accept');
    expect(bridge.commands.singleWhere((item) => item['kind'] == 'feedback'), {
      'kind': 'feedback',
      'path': 'experiences/reports',
      'version': 4,
      'helpful': false,
    });
    expect(find.text('Paused'), findsOneWidget);
    expect(
      find.text('Paused until you confirm this memory again.'),
      findsOneWidget,
    );
    await press(tester, 'adopt');
    expect(
      bridge.commands.singleWhere((r) => r['kind'] == 'save')['version'],
      8,
    );
    await press(tester, 'close');
  });

  testWidgets(
    'cancel preserves existing preferences and editing sends only changed fields',
    (tester) async {
      final bridge = _MemoryBridge();
      await openSetup(tester, bridge);
      expect(find.text('Alex'), findsOneWidget);
      await tapVisible(tester, 'Cancel');
      expect(find.byType(MemoryDialog), findsNothing);
      expect(bridge.commands, [
        {'kind': 'setup_status'},
      ]);
      await tapVisible(tester, 'Open setup');
      expect(find.byType(MemoryDialog), findsOneWidget);
      await tester.enterText(find.byType(TextField).first, 'Jay');
      await tapVisible(tester, 'Save');
      expect(find.byType(MemoryDialog), findsNothing);
      expect(bridge.commands.last, {
        'kind': 'setup',
        'name': 'Jay',
        'versions': {'human/name': 6},
      });
    },
  );

  testWidgets('new skills require an explicit choice to share and enter Git', (
    tester,
  ) async {
    final bridge = _MemoryBridge();
    await tester.pumpWidget(
      MaterialApp(
        home: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
      ),
    );
    await tester.pumpAndSettle();
    await tapVisible(tester, 'Skills');
    await tester.tap(find.text('Add memory'));
    await tester.pumpAndSettle();
    await tester.enterText(control('name'), 'notes');
    await tester.enterText(control('text'), 'Personal checklist');
    await tester.pumpAndSettle();
    final sharing = control('sharing');
    await tester.ensureVisible(sharing);
    await tester.pumpAndSettle();
    expect(
      find.textContaining('Private skills stay outside Git'),
      findsOneWidget,
    );
    await press(tester, 'save');
    expect(find.text('Enter a name and text'), findsNothing);
    expect(bridge.commands.singleWhere((cmd) => cmd['kind'] == 'save'), {
      'kind': 'save',
      'path': 'skills/notes',
      'text': 'Personal checklist',
      'shared': false,
      'version': 0,
      'expiresAt': null,
    });
    await press(tester, 'close');
  });

  testWidgets('memory commands use the local replica and preserve versions', (
    tester,
  ) async {
    final bridge = _MemoryBridge();
    await tester.pumpWidget(
      MaterialApp(
        home: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('Learning'), findsOneWidget);
    await tester.tap(find.byTooltip('Memory settings'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Use Moss experience in chats'));
    await tester.pumpAndSettle();
    expect(bridge.commands.firstWhere((item) => item['kind'] == 'settings'), {
      'kind': 'settings',
      'revision': 7,
      'sharing': false,
      'learning': true,
    });
    await tester.tap(find.byKey(const ValueKey('moss-memory-back')));
    await tester.pumpAndSettle();

    await tapVisible(tester, 'reports');
    await press(tester, 'edit');
    await tester.enterText(control('text'), 'Use short summaries');
    await press(tester, 'save');
    expect(bridge.commands.firstWhere((item) => item['kind'] == 'save'), {
      'kind': 'save',
      'path': 'experiences/reports',
      'version': 4,
      'text': 'Use short summaries',
      'shared': true,
      'expiresAt': null,
    });
    expect(
      tester.widget<SelectableText>(control('content')).data,
      'Use short summaries',
    );
    await press(tester, 'close');

    await tapVisible(tester, 'reports');
    await tapVisible(tester, 'Forget this memory');
    expect(control('prompt'), findsOneWidget);
    await tapVisible(tester, 'Forget');
    expect(
      bridge.commands.firstWhere((item) => item['kind'] == 'forget')['version'],
      9,
    );
    expect(find.text('No memories here yet'), findsOneWidget);
  });

  testWidgets(
    'a mobile draft survives back and is discarded only on confirmation',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(390, 844));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final bridge = _MemoryBridge();
      await openReport(tester, bridge);
      expect(control('stack'), findsOneWidget);
      expect(control('grip'), findsOneWidget);
      await press(tester, 'edit');
      await tester.enterText(control('text'), 'Unsaved note');
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      await tapVisible(tester, 'Keep editing');
      expect(
        tester.widget<TextField>(control('text')).controller!.text,
        'Unsaved note',
      );
      await press(tester, 'cancel');
      await press(tester, 'accept');
      expect(
        tester.widget<SelectableText>(control('content')).data,
        'Draft report',
      );
      await tester.drag(control('grip'), const Offset(0, 145));
      await tester.pumpAndSettle();
      expect(control('stack'), findsNothing);
      expect(bridge.commands.map((r) => r['kind']), ['list', 'read']);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('small screen keeps Save above the keyboard with long content', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 568);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetViewInsets);
    final bridge = _MemoryBridge();
    await openReport(tester, bridge);
    await press(tester, 'edit');
    await tester.enterText(
      control('text'),
      List.filled(60, 'A long line').join('\n'),
    );
    tester.view.viewInsets = const FakeViewPadding(bottom: 265);
    await tester.pumpAndSettle();
    expect(tester.getBottomRight(control('footer')).dy, lessThanOrEqualTo(303));
    expect(control('save').hitTestable(), findsOneWidget);
    expect(tester.takeException(), isNull);
    tester.view.resetViewInsets();
    await tester.pumpAndSettle();
    await press(tester, 'cancel');
    await press(tester, 'accept');
    await press(tester, 'close');
    expect(bridge.commands.where((r) => r['kind'] == 'save'), isEmpty);
  });

  testWidgets(
    'desktop shortcuts save one revision then escape returns to the tree',
    (tester) async {
      final bridge = _MemoryBridge();
      await openReport(tester, bridge);
      await press(tester, 'edit');
      await tester.enterText(control('text'), 'Edited by keyboard');
      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      await tester.pumpAndSettle();
      expect(
        bridge.commands.singleWhere((r) => r['kind'] == 'save')['text'],
        'Edited by keyboard',
      );
      expect(control('content'), findsOneWidget);
      await tester.sendKeyEvent(LogicalKeyboardKey.escape);
      await tester.pumpAndSettle();
      expect(control('sheet'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('revision loads text only and a shortcut clears the expiry', (
    tester,
  ) async {
    final bridge = _MemoryBridge();
    bridge.entry!.addAll({
      'confirmed': true,
      'expiresAt': DateTime.now()
          .add(const Duration(days: 8))
          .millisecondsSinceEpoch,
      'history': [
        {'text': 'Earlier text', 'source': 'user', 'updatedAt': 800},
      ],
    });
    await openReport(tester, bridge);
    await tapVisible(tester, 'Revision history');
    await press(tester, 'revision-0');
    expect(
      tester.widget<TextField>(control('text')).controller!.text,
      'Earlier text',
    );
    expect(bridge.commands.last['kind'], 'read');
    await press(tester, 'expiry');
    await press(tester, 'expiry-none');
    await press(tester, 'save');
    final saved = bridge.commands.singleWhere((r) => r['kind'] == 'save');
    expect(saved['expiresAt'], isNull);
    expect(saved['shared'], isTrue);
    expect(saved['text'], 'Earlier text');
    await press(tester, 'close');
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'changing a folder keeps the draft, and private skills start unshared',
    (tester) async {
      final bridge = _MemoryBridge();
      await tester.pumpWidget(
        MaterialApp(
          home: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
        ),
      );
      await tester.pumpAndSettle();
      await tapVisible(tester, 'Add memory');
      await tester.enterText(control('name'), 'checklist');
      await tester.enterText(control('text'), 'Before launch');
      await press(tester, 'folder-picker');
      await press(tester, 'category-skills');
      expect(control('art-skills'), findsOneWidget);
      await press(tester, 'expiry');
      await press(tester, 'expiry-week');
      await press(tester, 'save');
      final cmd = bridge.commands.singleWhere((r) => r['kind'] == 'save');
      expect(cmd['path'], 'skills/checklist');
      expect(cmd['text'], 'Before launch');
      expect(cmd['shared'], false);
      expect(cmd['expiresAt'], isA<int>());
      await press(tester, 'close');
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('a read failure after save never retries the write', (
    tester,
  ) async {
    final bridge = _MemoryBridge();
    await openReport(tester, bridge);
    bridge.failRead = true;
    await press(tester, 'adopt');
    expect(find.textContaining('Saved, but unable'), findsOneWidget);
    expect(control('save'), findsNothing);
    bridge.failRead = false;
    await tapVisible(tester, 'Reload');
    expect(control('content'), findsOneWidget);
    expect(bridge.commands.where((r) => r['kind'] == 'save'), hasLength(1));
    await press(tester, 'close');
  });

  testWidgets(
    'automatic device measurements offer no mutation except forgetting',
    (tester) async {
      final bridge = _MemoryBridge();
      bridge.entry!.addAll({
        'path': 'routes/observed/reports',
        'confirmed': true,
        'shared': false,
      });
      await tester.pumpWidget(
        MaterialApp(
          home: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
        ),
      );
      await tester.pumpAndSettle();
      await press(tester, 'routes/observed/reports');
      expect(control('art-routes'), findsOneWidget);
      expect(find.byTooltip('routes/observed/reports'), findsOneWidget);
      expect(find.text('Browser timings · reports'), findsWidgets);
      expect(control('edit'), findsNothing);
      expect(control('adopt'), findsNothing);
      expect(control('forget'), findsOneWidget);
      await press(tester, 'close');
      expect(bridge.commands.map((r) => r['kind']), ['list', 'read']);
    },
  );

  test('each memory category has its own bundled illustration', () async {
    final assets = MemoryArtwork.values.map((art) => art.asset).toSet();
    expect(assets, hasLength(14));
    final drawings = <String>{};
    for (final asset in assets) {
      final svg = await rootBundle.loadString(asset);
      expect(svg, contains('viewBox="0 0 240 188"'), reason: asset);
      expect(drawings.add(svg), isTrue, reason: asset);
    }
  });

  testWidgets(
    'illustrated memory cards keep labels readable and one tap target',
    (tester) async {
      var opens = 0;
      for (final (index, artwork) in MemoryArtwork.values.indexed) {
        final (width, scale) = const [
          (296.0, 1.0),
          (600.0, 1.0),
          (258.0, 1.6),
          (358.0, 1.0),
        ][index % 4];
        await tester.pumpWidget(
          MaterialApp(
            home: Scaffold(
              body: MediaQuery(
                data: MediaQueryData(
                  textScaler: TextScaler.linear(scale),
                  disableAnimations: true,
                ),
                child: Center(
                  child: SizedBox(
                    width: width,
                    child: MossMemoryCard(
                      artwork: artwork,
                      title: 'Reports and notifications',
                      collection: artwork.name,
                      status: 'Ready to review',
                      icon: Icons.menu_book_outlined,
                      note:
                          'Check the original sources before delivering the report.',
                      timestamp: 'December 18, 09:24',
                      evidence: '5 observations',
                      scenic: true,
                      onTap: () => opens++,
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
        await tester.pumpAndSettle();
        expect(find.byType(SvgPicture), findsOneWidget);
        final loader = tester
            .widget<SvgPicture>(find.byType(SvgPicture))
            .bytesLoader;
        expect((loader as SvgAssetLoader).assetName, artwork.asset);
        expect(
          tester
              .widget<SvgPicture>(find.byType(SvgPicture))
              .excludeFromSemantics,
          isTrue,
        );
        expect(
          tester.getBottomRight(find.text('5 observations')).dy,
          lessThan(tester.getBottomRight(find.byType(MossMemoryCard)).dy),
        );
        await tester.tap(find.byType(MossMemoryCard));
        await tester.pumpAndSettle();
        expect(opens, index + 1);
        expect(tester.takeException(), isNull);
      }
    },
  );

  testWidgets(
    'desktop keeps the query across directories and clears it on exit',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1280, 720));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final bridge = _MemoryBridge();
      await tester.pumpWidget(
        MaterialApp(
          home: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
        ),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('moss-folder-experiences')));
      await tester.pumpAndSettle();
      expect(bridge.commands.last['prefix'], 'experiences');
      expect(find.byType(MemoryDeck), findsOneWidget);
      final reads = bridge.commands.length;
      await tapVisible(tester, 'reports');
      expect(control('columns'), findsOneWidget);
      expect(control('art-experiences'), findsOneWidget);
      await press(tester, 'close');
      await tester.pumpAndSettle();
      expect(bridge.commands.length, reads + 1);
      expect(bridge.commands.last['kind'], 'read');
      expect(find.byKey(const ValueKey('memory-picker')), findsNothing);
      expect(
        find.byKey(const ValueKey('memory-experiences/reports')),
        findsOneWidget,
      );
      final search = find.byKey(const ValueKey('memory-search'));
      await tester.enterText(search, '  report ');
      await tester.testTextInput.receiveAction(TextInputAction.search);
      await tester.pumpAndSettle();
      expect(bridge.commands.last['query'], 'report');
      await tester.tap(find.byKey(const ValueKey('memory-directory-skills')));
      await tester.pumpAndSettle();
      expect(bridge.commands.last, {
        'kind': 'list',
        'prefix': 'skills',
        'query': 'report',
        'offset': 0,
      });
      expect(find.text('No matching memories'), findsOneWidget);
      await tapVisible(tester, 'Clear search');
      expect(bridge.commands.last['prefix'], 'skills');
      expect(bridge.commands.last['query'], '');
      expect(find.text('Write the first entry'), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('moss-memory-back')));
      await tester.pumpAndSettle();
      expect(bridge.commands.last, {
        'kind': 'list',
        'prefix': '',
        'query': '',
        'offset': 0,
      });
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'compact directory shares the same selection and remains scrollable',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(360, 640));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final bridge = _MemoryBridge();
      await tester.pumpWidget(
        MaterialApp(
          home: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
        ),
      );
      await tester.pumpAndSettle();
      await tapVisible(tester, 'View all');
      final picker = find.byKey(const ValueKey('memory-picker'));
      await tester.tap(picker);
      await tester.pumpAndSettle();
      final route = find.byKey(const ValueKey('memory-directory-routes'));
      await tester.ensureVisible(route);
      await tester.pumpAndSettle();
      await tester.tap(route);
      await tester.pumpAndSettle();
      expect(bridge.commands.last['prefix'], 'routes');
      expect(route, findsNothing);
      expect(picker, findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('tree slider announces the values its actions select', (
    tester,
  ) async {
    for (final (current, up, down) in [
      (0, 1, 0),
      (63, 64, 62),
      (100, 100, 99),
    ]) {
      final changes = <double>[];
      await tester.pumpWidget(
        MaterialApp(
          home: Center(
            child: MemoryRange(
              label: 'Tree growth',
              value: current / 100,
              onChanged: changes.add,
            ),
          ),
        ),
      );
      final slider = find.semantics.byLabel('Tree growth');
      final node = slider.evaluate().single;
      expect(node.value, '$current%');
      expect(node.increasedValue, '$up%');
      expect(node.decreasedValue, '$down%');
      final data = node.getSemanticsData();
      expect(data.hasAction(ui.SemanticsAction.tap), isFalse);
      expect(data.hasAction(ui.SemanticsAction.scrollLeft), isFalse);
      expect(data.hasAction(ui.SemanticsAction.scrollRight), isFalse);
      tester.semantics.increase(slider);
      tester.semantics.decrease(slider);
      expect(changes, [closeTo(up / 100, 1e-9), closeTo(down / 100, 1e-9)]);
      expect(tester.takeException(), isNull);
    }
  });

  testWidgets(
    'scrolling past the slider preserves growth and keyboard control',
    (tester) async {
      var value = .63;
      await tester.pumpWidget(
        MaterialApp(
          home: SingleChildScrollView(
            child: Column(
              children: [
                const SizedBox(height: 220),
                StatefulBuilder(
                  builder: (context, update) => MemoryRange(
                    label: 'Tree growth',
                    value: value,
                    onChanged: (v) => update(() => value = v),
                  ),
                ),
                const SizedBox(height: 800),
              ],
            ),
          ),
        ),
      );
      final range = find.byType(MemoryRange);
      final scroll = await tester.startGesture(tester.getCenter(range));
      await tester.pump(const Duration(milliseconds: 200));
      await scroll.moveBy(const Offset(0, -70));
      await scroll.up();
      await tester.pumpAndSettle();
      expect(value, .63);
      await tester.tap(range);
      await tester.pump();
      expect(value, .5);
      await tester.sendKeyEvent(LogicalKeyboardKey.arrowRight);
      await tester.pump();
      expect(
        find.semantics.byLabel('Tree growth').evaluate().single.value,
        '51%',
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.end);
      await tester.pump();
      expect(value, 1);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('hot reload picks up an evicted tree rig without resetting age', (
    tester,
  ) async {
    final bundle = _TreeAssets();
    final bridge = _MemoryBridge();
    await tester.pumpWidget(
      MaterialApp(
        home: DefaultAssetBundle(
          bundle: bundle,
          child: MediaQuery(
            data: MediaQueryData.fromView(
              tester.view,
            ).copyWith(disableAnimations: true),
            child: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey('moss-tree-debug')));
    await tester.pumpAndSettle();
    final slider = find.byKey(const ValueKey('moss-tree-age'));
    tester.widget<MemoryRange>(slider).onChanged(.47);
    await tester.pumpAndSettle();
    expect(bundle.rigLoads, 1);
    bundle.evict(_TreeAssets.rig);
    final reload = tester.binding.reassembleApplication();
    await tester.pump();
    await reload;
    await tester.pumpAndSettle();
    expect(bundle.rigLoads, 2);
    expect(tester.widget<MemoryRange>(slider).value, .47);
    expect(tester.takeException(), isNull);
  });

  testWidgets('memory view switching preserves the native notes and mounts one visual', (tester) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 760);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final bridge = _MemoryBridge()..visual = 'constellation';
    await tester.pumpWidget(MaterialApp(home: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge))));
    await tester.pumpAndSettle();
    expect(find.byKey(const ValueKey('moss-constellation')), findsOneWidget);
    expect(find.byKey(const ValueKey('moss-tree')), findsNothing);
    await tester.tap(find.byKey(const ValueKey('moss-star-experiences')));
    await tester.pumpAndSettle();
    expect(bridge.commands.last['prefix'], 'experiences');
    await tester.tap(find.byKey(const ValueKey('moss-memory-back')));
    await tester.pumpAndSettle();
    for (final name in ['plain', 'golden_tree', 'constellation']) {
      await tester.tap(find.byKey(const ValueKey('moss-memory-views')));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(ValueKey('moss-view-$name')));
      await tester.pumpAndSettle();
      expect(bridge.visual, name);
      expect(find.byKey(ValueKey(name == 'golden_tree' ? 'moss-tree' : 'moss-$name')), findsOneWidget);
    }
    expect(bridge.commands.every((row) => row['kind'] == 'list'), isTrue);
    expect(tester.takeException(), isNull);
  });

  testWidgets('reduced motion permits explicit tree playback and pause', (
    tester,
  ) async {
    tester.binding.handleAppLifecycleStateChanged(AppLifecycleState.resumed);
    final bridge = _MemoryBridge()..treeExtent = 0;
    await tester.pumpWidget(
      MaterialApp(
        home: MediaQuery(
          data: MediaQueryData.fromView(
            tester.view,
          ).copyWith(disableAnimations: true),
          child: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
        ),
      ),
    );
    await tester.pumpAndSettle();
    final reads = bridge.commands.length;
    final toggle = find.byKey(const ValueKey('moss-tree-debug'));
    final play = find.byKey(const ValueKey('moss-tree-play'));
    final slider = find.byKey(const ValueKey('moss-tree-age'));
    double age() => tester.widget<MemoryRange>(slider).value;
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    await tester.ensureVisible(play);
    await tester.pump(const Duration(seconds: 1));
    expect(age(), 0);
    await tester.tap(play);
    await tester.pump();
    await tester.pump(const Duration(seconds: 2));
    expect(age(), closeTo(.1, .001));
    await tester.tap(play);
    await tester.pump();
    final paused = age();
    await tester.pump(const Duration(seconds: 1));
    expect(age(), paused);
    await tester.tap(play);
    await tester.pump();
    await tester.pump(const Duration(seconds: 20));
    await tester.pumpAndSettle();
    expect(age(), 1);
    expect(bridge.commands.length, reads);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'the first leaves paint on entry and across the canopy transition',
    (tester) async {
      final bridge = _MemoryBridge()..treeExtent = 0;
      await tester.pumpWidget(
        MaterialApp(
          home: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
        ),
      );
      await tester.pumpAndSettle();
      // This control only appears once the tree geometry is available to paint.
      expect(find.byKey(const ValueKey('moss-tree-history')), findsOneWidget);
      expect(tester.takeException(), isNull);

      final toggle = find.byKey(const ValueKey('moss-tree-debug'));
      final slider = find.byKey(const ValueKey('moss-tree-age'));
      await tester.tap(toggle);
      await tester.pump();
      for (final p in [
        0.12,
        0.22,
        0.32,
        0.41,
        0.5,
        0.58,
        0.72,
        0.9,
        1.0,
        0.0,
      ]) {
        tester.widget<MemoryRange>(slider).onChanged(p);
        await tester.pump();
        expect(tester.widget<MemoryRange>(slider).value, p);
        expect(tester.takeException(), isNull, reason: 'Tree growth $p');
      }
      await tester.tap(toggle);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'the desktop memory columns flank the tree and leave its controls visible',
    (tester) async {
      await tester.binding.setSurfaceSize(const Size(1272, 719));
      addTearDown(() => tester.binding.setSurfaceSize(null));
      final bridge = _MemoryBridge()..treeExtent = 500;
      await tester.pumpWidget(
        MaterialApp(
          home: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
        ),
      );
      await tester.pumpAndSettle();
      final categories = find.byKey(const ValueKey('moss-folder-human'));
      final summary = find.byKey(const ValueKey('memory-experiences/reports'));
      final tree = find.byKey(const ValueKey('moss-tree-history'));
      expect(tester.widget<MossPress>(tree).sceneGlow, isNotNull);
      expect(tree.hitTestable(), findsOneWidget);
      expect(
        tester.getRect(categories).right,
        lessThan(tester.getRect(tree).left),
      );
      expect(
        tester.getRect(summary).left,
        greaterThan(tester.getRect(tree).right),
      );
      await tester.tap(find.byKey(const ValueKey('moss-tree-debug')));
      await tester.pump();
      expect(
        find.byKey(const ValueKey('moss-tree-age')).hitTestable(),
        findsOneWidget,
      );
      expect(categories.hitTestable(), findsOneWidget);
      expect(summary.hitTestable(), findsOneWidget);
      await tester.tap(find.byKey(const ValueKey('moss-tree-debug')));
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('scrubbing the tree never edits the replica or the cards', (
    tester,
  ) async {
    final bridge = _MemoryBridge();
    await tester.pumpWidget(
      MaterialApp(
        home: MossMemoryPage(clients: GeneratedCoreProxyClients(bridge)),
      ),
    );
    await tester.pumpAndSettle();
    final toggle = find.byKey(const ValueKey('moss-tree-debug'));
    final age = find.byKey(const ValueKey('moss-tree-age'));
    final reads = bridge.commands.length;
    expect(age, findsNothing);
    expect(find.byType(MossMemoryCard), findsWidgets);
    await tester.tap(toggle);
    await tester.pump();
    await tester.ensureVisible(age);
    await tester.pump();
    expect(tester.widget<MemoryRange>(age).value, .63);
    await tester.tap(age);
    await tester.pump(const Duration(milliseconds: 100));
    expect(tester.widget<MemoryRange>(age).value, closeTo(.5, .02));
    await tester.ensureVisible(toggle);
    await tester.pumpAndSettle();
    expect(toggle.hitTestable(), findsOneWidget);
    await tester.tap(toggle);
    await tester.pumpAndSettle();
    expect(age, findsNothing);
    expect(bridge.commands.length, reads);
    expect(tester.takeException(), isNull);
  });
}

class _TreeAssets extends CachingAssetBundle {
  static const rig = 'assets/images/moss_tree/branches.json';
  int rigLoads = 0;

  @override
  Future<ByteData> load(String key) {
    if (key == rig) rigLoads++;
    return rootBundle.load(key);
  }
}

class _MemoryBridge extends Fake implements OperitRuntimeBridge {
  int treeExtent = 630;
  String visual = 'golden_tree';
  final commands = <Map<String, Object?>>[];
  Map<String, Object?>? draft;
  int revision = 7;
  bool failRead = false;
  bool sharing = true;
  Map<String, Object?>? entry = {
    'path': 'experiences/reports',
    'text': 'Draft report',
    'source': 'learned',
    'version': 4,
    'updatedAt': 1000,
    'confirmed': false,
    'shared': true,
    'history': [],
    'evidence': [1000],
  };

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'localNodeId') {
      return encodeCoreLink({'Ok': 'phone'});
    }
    if (request.methodName == 'manageMossNodeSettings') {
      final input = (request.args as Map)['command'] as Map;
      expectSync(input['action'], 'set_visual');
      expectSync(input['previous'], visual);
      visual = input['visual'] as String;
      return encodeCoreLink({'Ok': {'visual': visual}});
    }
    if (request.methodName == 'getToolPkgNavigationEntries' ||
        request.methodName == 'getToolPkgUiRoutes') {
      return encodeCoreLink({'Ok': []});
    }
    // The bridge callback can run while pumpAndSettle owns the widget guard.
    final args = request.args as Map;
    expectSync(request.methodName, 'manageMossMemory');
    expectSync(request.target, 'core/chatRuntimeHolderMain');
    expectSync(args['targetNodeId'], 'phone');
    final command = Map<String, Object?>.from(args['command'] as Map);
    commands.add(command);
    switch (command['kind']) {
      case 'setup_status':
        return encodeCoreLink({
          'Ok': {
            'done': false,
            'draft': draft,
            'fields': {
              'human/name': {'text': 'Alex', 'version': 6},
              'persona': {'text': 'Warm', 'version': 7},
            },
          },
        });
      case 'setup':
        return encodeCoreLink({
          'Ok': {'done': true},
        });
      case 'list':
        final prefix = command['prefix'] as String;
        final query = command['query'] as String;
        final visible =
            entry != null &&
            (prefix.isEmpty ||
                (entry!['path'] as String).startsWith('$prefix/')) &&
            '${entry!['path']} ${entry!['text']}'.toLowerCase().contains(
              query.toLowerCase(),
            );
        return encodeCoreLink({
          'Ok': {
            'settings': {
              'visual': visual,
              'landscape': {
                'experiences': {'count': 3, 'last': 1000},
              },
              'treeExtent': treeExtent,
              'revision': revision,
              'sharing': sharing,
              'learning': true,
              'lastReview': 0,
              'reviewRequested': false,
            },
            'entries': [if (visible) entry],
            'total': visible ? 1 : 0,
            'now': 2000,
          },
        });
      case 'read':
        if (failRead) return encodeCoreLink({'Err': 'Read failed'});
        return encodeCoreLink({'Ok': entry});
      case 'settings':
        revision++;
        sharing = command['sharing'] as bool;
      case 'save':
        entry = {
          ...entry!,
          'path': command['path'],
          'text': command['text'],
          'confirmed': true,
          'conflict': false,
          'paused': false,
          'expiresAt': command['expiresAt'],
          'alternatives': [],
          'shared': command['shared'],
          'version': ++revision,
        };
      case 'feedback':
        entry = {
          ...entry!,
          'confirmed': command['helpful'],
          'paused': command['helpful'] == false,
          'version': ++revision,
        };
      case 'forget':
        entry = null;
      default:
        throw StateError('Unexpected memory request');
    }
    return encodeCoreLink({'Ok': <String, Object?>{}});
  }
}
