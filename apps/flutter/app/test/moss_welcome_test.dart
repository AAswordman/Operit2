import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/moss/MossDeployment.dart';
import 'package:operit2/ui/features/moss/MossOnboardingData.dart';
import 'package:operit2/ui/features/moss/MossWelcome.dart';

class _Bridge extends Fake implements OperitRuntimeBridge {
  final writes = <Map>[];
  final ids = ['desk', 'worker', 'disabled'];
  String revision = 'initial';
  bool wrongNode = false;
  List selected = [];

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    expectSync(request.methodName, 'manageMossNodeSettings');
    final command = (request.args as Map)['command'] as Map;
    expectSync(command['nodeId'], 'phone');
    expectSync(command['kind'], 'deployment');
    if (command['action'] == 'save') {
      expectSync(command['expectedRevision'], revision);
      writes.add(command);
      revision = 'saved';
      selected = command['peers'] as List;
    }
    return encodeCoreLink({
      'Ok': {
        'kind': 'deployment',
        'nodeId': wrongNode ? 'foreign' : 'phone',
        'configured': revision != 'initial',
        'revision': revision,
        'devices': [
          for (final id in ids)
            {
              'nodeId': id,
              'name': 'Computer',
              'platform': 'desktop',
              'online': id != 'worker',
              'canExecute': id != 'disabled',
              'selected': selected.contains(id),
            },
        ],
      },
    });
  }
}

class _WizardBridge extends _Bridge {
  bool complete = false;
  bool missing = false;
  String owner = 'phone';
  int generation = 1;
  final profileWrites = <Map>[];
  final fields = <String, Object?>{};
  Map settings = {'revision': 7, 'learning': true, 'sharing': true};
  Map get status => {'done': complete, 'fields': fields, 'settings': settings};
  final changes = <String>[];

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    final args = request.args as Map;
    Uint8List ok(Object? value) => encodeCoreLink({'Ok': value});
    switch (request.methodName) {
      case 'getAiPermissionMode':
        return ok('ReadOnly');
      case 'bindingRouteStatus':
      case 'changeChatExecutionDevice':
        if (request.methodName == 'changeChatExecutionDevice') {
          owner = args['targetNodeId'] as String;
          changes.add(owner);
          generation++;
        }
        return ok({
          'ownerNodeId': owner,
          'ownerPlatform': 'desktop',
          'ownerIsLocal': owner == 'phone',
          'ownerReachable': owner != 'worker',
          'activeNodeId': 'phone',
          'activeIsLocal': true,
          'generation': generation,
        });
      case 'manageMossMemory':
        expectSync(args['targetNodeId'], 'phone');
        final cmd = args['command'] as Map;
        if (cmd['kind'] == 'setup_status') return ok(status);
        expectSync(cmd['kind'], 'setup');
        if (cmd['validateOnly'] == true) return ok({'valid': true});
        profileWrites.add(cmd);
        for (final entry in mossSetupFields.entries) {
          if (cmd.containsKey(entry.value)) {
            fields[entry.key] = {
              'text': cmd[entry.value],
              'version': 12,
              'active': true,
            };
          }
        }
        if (cmd['settings'] != null) settings = cmd['settings'] as Map;
        complete = true;
        return ok({'done': true});
      case 'manageMossNodeSettings':
        final cmd = args['command'] as Map;
        if (cmd['kind'] == 'deployment') return super.callBytes(request);
        expectSync(cmd, {'kind': 'onboarding_models', 'nodeId': 'phone'});
        const id = {'providerId': 'test', 'modelId': 'sample'};
        return ok({
          'nodeId': 'phone',
          'default': id,
          'override': null,
          'models': [
            {
              ...id,
              'providerName': 'Fixture',
              'listedName': 'Sample',
              'local': false,
              'missingKey': missing,
            },
          ],
        });
      default:
        fail('Unexpected request ${request.methodName}');
    }
  }
}

void main() {
  Future<void> wizard(
    WidgetTester tester,
    _WizardBridge bridge,
    ValueChanged<MossSetupProfile> done,
  ) async {
    final clients = GeneratedCoreProxyClients(bridge);
    final initial = await MossDeployment.inspect(clients, 'phone');
    final profile = await MossSetupProfile.load(clients, 'phone');
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(390, 850);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: MossOnboarding(
          clients: clients,
          initial: initial,
          profile: profile,
          onFinished: done,
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  test(
    'names in the greeting are replaced once and never interpreted as tokens',
    () {
      expect(mossGreeting('我是{助手名}，你好{昵称}', '{昵称}', 'A', '你'), '我是{昵称}，你好A');
      expect(mossGreeting('Hello {name}', 'MOSS', '', 'you'), 'Hello you');
    },
  );

  Future<void> open(
    WidgetTester tester,
    _Bridge bridge,
    ValueChanged<MossDeployment> done, {
    double width = 370,
    double scale = 1,
  }) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = Size(width, 720);
    addTearDown(tester.view.resetDevicePixelRatio);
    addTearDown(tester.view.resetPhysicalSize);
    final clients = GeneratedCoreProxyClients(bridge);
    final data = await MossDeployment.inspect(clients, 'phone');
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: MediaQuery(
          data: MediaQueryData(
            size: Size(width, 720),
            textScaler: TextScaler.linear(scale),
          ),
          child: MossWelcome(initial: data, clients: clients, onContinue: done),
        ),
      ),
    );
    await tester.pumpAndSettle();
  }

  Future<void> press<T extends Object>(WidgetTester tester, T key) async {
    final target = find.byKey(ValueKey<T>(key));
    await tester.ensureVisible(target);
    await tester.pumpAndSettle();
    await tester.tap(target);
    await tester.pumpAndSettle();
  }

  testWidgets(
    'blank slot, device artwork, feature details and explicit local choice',
    (tester) async {
      final bridge = _Bridge()..ids.clear();
      MossDeployment? saved;
      await open(
        tester,
        bridge,
        (data) => saved = data,
        width: 320,
        scale: 1.5,
      );
      expect(find.textContaining('扩展服务可单独选设备'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('moss-device-backdrop')),
        findsOneWidget,
      );
      expect(find.byKey(const ValueKey('moss-avatar-slot')), findsOneWidget);
      expect(find.byType(ChoiceChip), findsNothing);
      expect(find.byType(Checkbox), findsNothing);
      await press(tester, 'moss-feature-1');
      expect(find.textContaining('告诉我你的偏好'), findsOneWidget);
      expect(bridge.writes, isEmpty);
      await press(tester, 'moss-welcome-next');
      expect(bridge.writes.single['peers'], isEmpty);
      expect(saved!.configured, isTrue);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'multi-select needs consent and verified identities, including offline peers',
    (tester) async {
      final bridge = _Bridge();
      MossDeployment? saved;
      await open(tester, bridge, (data) => saved = data, width: 1120);
      await press(tester, 'moss-multiple');
      await press(tester, ('moss-peer', 'disabled'));
      await press(tester, 'moss-welcome-next');
      expect(bridge.writes, isEmpty);
      await press(tester, ('moss-peer', 'worker'));
      await press(tester, ('moss-peer', 'desk'));
      expect(bridge.writes, isEmpty);
      await press(tester, 'moss-welcome-next');
      expect(bridge.writes.single['peers'], ['desk', 'worker']);
      expect(saved!.selected, {'worker', 'desk'});
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'refresh removes departed peers and switching back clears the draft',
    (tester) async {
      final bridge = _Bridge();
      await open(tester, bridge, (_) {});
      await press(tester, 'moss-multiple');
      await press(tester, ('moss-peer', 'desk'));
      bridge.ids.remove('desk');
      await press(tester, 'moss-refresh');
      expect(find.byKey(const ValueKey(('moss-peer', 'desk'))), findsNothing);
      expect(find.textContaining('请重新确认'), findsOneWidget);
      await press(tester, ('moss-peer', 'worker'));
      await press(tester, 'moss-only-local');
      await press(tester, 'moss-welcome-next');
      expect(bridge.writes.single['peers'], isEmpty);
    },
  );

  testWidgets('a mismatched save receipt cannot open chat', (tester) async {
    final bridge = _Bridge();
    var proceeded = false;
    await open(tester, bridge, (_) => proceeded = true);
    bridge.wrongNode = true;
    await press(tester, 'moss-welcome-next');
    expect(proceeded, isFalse);
    expect(find.textContaining('未能核实'), findsOneWidget);
  });

  testWidgets('preview is local, and back keeps per-tone edits and toggles', (
    tester,
  ) async {
    final bridge = _WizardBridge();
    MossSetupProfile? saved;
    await wizard(tester, bridge, (p) => saved = p);
    await press(tester, 'moss-welcome-next');
    await tester.enterText(find.byKey(const ValueKey('moss-assistant')), '小墨');
    await tester.enterText(find.byKey(const ValueKey('moss-human')), '小林');
    await tester.pumpAndSettle();
    await press(tester, 'moss-customize');
    await tester.enterText(
      find.byKey(const ValueKey('moss-custom-relationship/greeting')),
      '{昵称}，我是{助手名}',
    );
    await press(tester, 'moss-custom-done');
    expect(find.text('小林，我是小墨'), findsOneWidget);
    await press(tester, 'moss-tone-1');
    expect(find.text('小林，我是小墨'), findsNothing);
    await press(tester, 'moss-tone-0');
    await press(tester, 'moss-persona-next');
    expect(find.text('后台设备'), findsNothing);
    expect(find.text('只读'), findsOneWidget);
    await press(tester, 'moss-setting-spark');
    await press(tester, 'moss-step-back');
    expect(find.text('小林，我是小墨'), findsOneWidget);
    expect(bridge.writes, isEmpty);
    expect(bridge.profileWrites, isEmpty);
    await press(tester, 'moss-persona-next');
    await press(tester, 'moss-start');
    expect(saved?.assistant, '小墨');
    expect(saved?.learning, isFalse);
    expect(saved?.sharing, isTrue);
    expect(bridge.profileWrites.single['greeting'], '{昵称}，我是{助手名}');
    expect(bridge.changes, isEmpty);
    expect(bridge.writes.single['peers'], isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('skip leaves the profile and an offline schedule owner alone', (
    tester,
  ) async {
    final bridge = _WizardBridge()..owner = 'worker';
    bridge.fields['persona'] = {'version': 8, 'text': 'Personal style'};
    await wizard(tester, bridge, (_) {});
    await press(tester, 'moss-welcome-next');
    await press(tester, 'moss-tone-2');
    await press(tester, 'moss-skip');
    await press(tester, 'moss-start');
    expect(bridge.changes, isEmpty);
    expect(bridge.profileWrites.single, {'kind': 'setup', 'versions': {}});
    expect(bridge.writes.single['peers'], isEmpty);
  });

  testWidgets('missing provider key opens configuration without committing', (
    tester,
  ) async {
    final bridge = _WizardBridge()..missing = true;
    await wizard(tester, bridge, (_) => fail('Invalid model'));
    await press(tester, 'moss-welcome-next');
    await press(tester, 'moss-skip');
    await press(tester, 'moss-start');
    expect(find.text('管理模型配置'), findsOneWidget);
    expect(bridge.writes, isEmpty);
    expect(bridge.profileWrites, isEmpty);
  });

  testWidgets('only a selected online worker can take the schedule binding', (
    tester,
  ) async {
    final bridge = _WizardBridge();
    MossSetupProfile? result;
    await wizard(tester, bridge, (profile) => result = profile);
    await press(tester, 'moss-multiple');
    await press(tester, ('moss-peer', 'desk'));
    await press(tester, ('moss-peer', 'worker'));
    await press(tester, 'moss-welcome-next');
    await press(tester, 'moss-skip');
    await press(tester, 'moss-setting-clock');
    expect(find.text('Computer · abled'), findsNothing);
    await tester.tap(find.text('Computer · orker'));
    await tester.pumpAndSettle();
    expect(find.text('Computer · desk'), findsOneWidget);
    await tester.tap(find.text('Computer · desk'));
    await tester.pumpAndSettle();
    expect(bridge.changes, isEmpty);
    await press(tester, 'moss-start');
    expect(bridge.changes, ['desk']);
    expect(bridge.writes.single['peers'], ['desk', 'worker']);
    expect(result?.done, isTrue);
  });

  testWidgets('a new owner generation stops a stale draft before writes', (
    tester,
  ) async {
    final bridge = _WizardBridge();
    await wizard(tester, bridge, (_) => fail('Stale draft'));
    await press(tester, 'moss-multiple');
    await press(tester, ('moss-peer', 'desk'));
    await press(tester, 'moss-welcome-next');
    await press(tester, 'moss-skip');
    expect(find.text('后台设备'), findsOneWidget);
    bridge.generation++;
    await press(tester, 'moss-start');
    expect(find.text('重新载入'), findsOneWidget);
    expect(bridge.profileWrites, isEmpty);
    expect(bridge.writes, isEmpty);
    expect(bridge.changes, isEmpty);
  });
}
