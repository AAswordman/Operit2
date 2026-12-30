import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/runtime/DeviceSpaceGraph.dart';
import 'package:operit2/ui/features/settings/runtime/NetworkControlPanel.dart';
import 'package:operit2/ui/features/settings/runtime/RuntimeSettingsPanel.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

const List<String> _userCapabilities = <String>[
  'network.devices.view',
  'network.relay',
  'runtime.execute',
  'storage.provide',
];

const List<String> _administratorCapabilities = <String>['*'];

/// Builds one projected Space member.
Map<String, Object?> _member({
  required String deviceId,
  required String deviceName,
  bool online = true,
  int? relayHops,
  List<String>? relayPath,
  String identityName = 'User',
  List<String> capabilities = _userCapabilities,
}) {
  return <String, Object?>{
    'deviceId': deviceId,
    'userName': '',
    'deviceName': deviceName,
    'platform': 'linux',
    'model': 'x86_64',
    'coreVersion': '2.0.0',
    'online': online,
    'relayHops': relayHops,
    'relayPath': relayPath,
    'currentIdentity': <String, Object?>{
      'displayName': identityName,
      'capabilities': capabilities,
    },
  };
}

/// Builds one topology with the current device in front.
Map<String, Object?> _topology({
  List<String> selfCapabilities = _userCapabilities,
  String selfIdentityName = 'User',
}) {
  return <String, Object?>{
    'currentDeviceId': 'self',
    'devices': <Map<String, Object?>>[
      _member(
        deviceId: 'self',
        deviceName: 'this-linux',
        identityName: selfIdentityName,
        capabilities: selfCapabilities,
      ),
      _member(
        deviceId: 'tablet',
        deviceName: 'android-tablet',
        relayHops: 2,
        relayPath: <String>['relay', 'tablet'],
        identityName: 'Relay',
        capabilities: <String>[
          'network.devices.view',
          'network.relay',
          'storage.provide',
        ],
      ),
      _member(deviceId: 'relay', deviceName: 'relay-linux'),
    ],
    'connections': <Object?>[],
  };
}

/// Builds one synchronized control state with all four built-in identities.
Map<String, Object?> _control({List<String> disconnectedNodeIds = const []}) {
  return <String, Object?>{
    'spaceId': 'space',
    'initialized': true,
    'memberNodeIds': <String>['self', 'tablet', 'relay'],
    'roles': <String, Object?>{
      'admin': <String, Object?>{
        'roleId': 'admin',
        'displayName': 'Administrator',
        'capabilities': _administratorCapabilities,
      },
      'user': <String, Object?>{
        'roleId': 'user',
        'displayName': 'User',
        'capabilities': _userCapabilities,
      },
      'relay': <String, Object?>{
        'roleId': 'relay',
        'displayName': 'Relay',
        'capabilities': <String>[
          'network.devices.view',
          'network.relay',
          'storage.provide',
        ],
      },
      'edge': <String, Object?>{
        'roleId': 'edge',
        'displayName': 'Edge',
        'capabilities': <String>['network.devices.view', 'runtime.execute'],
      },
    },
    'deviceIdentityIds': <String, String>{
      'self': 'user',
      'tablet': 'relay',
      'relay': 'user',
    },
    'disconnectedNodeIds': <Object?>[...disconnectedNodeIds],
    'policies': <String, String>{},
  };
}

/// Serves device-space projections and pairing streams to the settings panels.
class DeviceSpacePanelBridge extends OperitRuntimeBridge {
  DeviceSpacePanelBridge({required this.topology, required this.control});

  Map<String, Object?> topology;
  Map<String, Object?> control;
  List<Map<String, Object?>> audit = <Map<String, Object?>>[];
  List<Map<String, Object?>> paired = <Map<String, Object?>>[];
  Map<String, String> statuses = <String, String>{};
  final List<String> calls = <String>[];
  final failures = <String>{};
  bool left = false;
  final StreamController<CoreEvent> prompts =
      StreamController<CoreEvent>.broadcast();

  /// Serves the read calls the panels issue.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request.methodName);
    if (failures.contains(request.methodName)) {
      throw StateError('injected failure: ${request.methodName}');
    }
    switch (request.methodName) {
      case 'deviceSpace':
        return encodeCoreLink({
          'Ok': <String, Object?>{
            'spaceId': left ? 'new-space' : 'space',
            'spaceName': left ? '恢复后的空间' : '测试空间',
            'spaceRevision': 3,
            'members': left
                ? <String>['self']
                : <String>['self', 'tablet', 'relay'],
          },
        });
      case 'renameCurrentDevice':
        final name = (request.args as Map)['name'] as String;
        ((topology['devices'] as List).first as Map)['deviceName'] = name;
        return encodeCoreLink({'Ok': name});
      case 'syncResetTransactions':
        return encodeCoreLink({
          'Ok': <String, Object?>{'owners': 3, 'files': 1},
        });
      case 'prepareNodeIdentityReplacement':
        return encodeCoreLink({'Ok': 'replacement-node'});
      case 'leaveDeviceSpace':
        left = true;
        failures.clear();
        topology = <String, Object?>{
          ...topology,
          'devices': <Object?>[(topology['devices']! as List).first],
          'connections': <Object?>[],
        };
        return encodeCoreLink({
          'Ok': <String, Object?>{
            'spaceId': 'new-space',
            'spaceName': '恢复后的空间',
            'spaceRevision': 1,
            'members': <String>['self'],
          },
        });
      case 'deviceSpaceTopology':
        return encodeCoreLink({'Ok': topology});
      case 'deviceSpaceControl':
        return encodeCoreLink({'Ok': control});
      case 'updateDeviceSpacePolicy':
        final args = request.args as Map;
        final policies = control['policies']! as Map<String, String>;
        policies[args['policyId'] as String] = args['value'] as String;
        return encodeCoreLink({'Ok': null});
      case 'deviceSpaceControlAudit':
        return encodeCoreLink({'Ok': audit});
      case 'outgoingDeviceSpaceJoins':
      case 'incomingDeviceSpaceJoins':
        return encodeCoreLink({'Ok': <Object?>[]});
      case 'discoverPeers':
        return encodeCoreLink({'Ok': <Object?>[]});
      case 'updatePairedDeviceEndpoint':
        return encodeCoreLink({'Ok': null});
      default:
        throw StateError('Unexpected ${request.methodName}');
    }
  }

  /// Keeps each watched property on its own stream, as the platform proxies do.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    return prompts.stream.where(
      (event) => event.propertyName == request.propertyName,
    );
  }

  /// Rejects snapshots the panels do not request.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) {
    throw UnimplementedError();
  }

  /// Rejects pushes the panels do not open.
  @override
  Future<CorePushSink> push(CorePushRequest request) {
    throw UnimplementedError();
  }

  /// Publishes the paired-device snapshot the page subscribes to.
  void emitPairedDevices() {
    prompts.add(
      CoreEvent.raw(
        requestId: 'paired-devices-watch',
        target: 'core/server.runtimeRemoteLinkService',
        propertyName: 'pairedDevicesFlow',
        kind: 'Snapshot',
        valueBytes: encodeCoreLink(<String, Object?>{
          for (final device in paired) device['deviceId'] as String: device,
        }),
        decodeValue: decodeCoreLink<Object?>,
      ),
    );
  }

  /// Publishes the direct-link statuses the page subscribes to.
  void emitPairedStatuses() {
    prompts.add(
      CoreEvent.raw(
        requestId: 'paired-statuses-watch',
        target: 'core/server.runtimeRemoteLinkService',
        propertyName: 'pairedDeviceStatusesFlow',
        kind: 'Snapshot',
        valueBytes: encodeCoreLink(statuses),
        decodeValue: decodeCoreLink<Object?>,
      ),
    );
  }

  /// Publishes the synchronized space-plus-topology snapshot the page
  /// subscribes to.
  void emitDeviceSpaceSnapshot() {
    final devices = topology['devices']! as List<Map<String, Object?>>;
    prompts.add(
      CoreEvent.raw(
        requestId: 'device-space-snapshot-watch',
        target: 'core/server.runtimeRemoteLinkService',
        propertyName: 'deviceSpaceSnapshotFlow',
        kind: 'Snapshot',
        valueBytes: encodeCoreLink(<String, Object?>{
          'space': <String, Object?>{
            'spaceId': 'space',
            'spaceName': '测试空间',
            'spaceRevision': 3,
            'members': <String>[
              for (final device in devices) device['deviceId'] as String,
            ],
          },
          'topology': topology,
        }),
        decodeValue: decodeCoreLink<Object?>,
      ),
    );
  }
}

void main() {
  /// Mounts the device-space page with injected Core clients.
  Future<void> mountPanel(
    WidgetTester tester,
    DeviceSpacePanelBridge bridge,
  ) async {
    tester.view.physicalSize = const Size(900, 1600);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    tester.binding.platformDispatcher.localesTestValue = const <Locale>[
      Locale('zh'),
    ];
    addTearDown(tester.binding.platformDispatcher.clearLocalesTestValue);
    await tester.pumpWidget(
      OperitTheme(
        initialThemePreferenceSnapshot:
            UserPreferencesManager.defaultThemePreferenceSnapshot,
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: Scaffold(
          body: RuntimeSettingsPanel(
            clients: GeneratedCoreProxyClients(bridge),
            onOpenProfile: () {},
          ),
        ),
      ),
    );
    await tester.pump();
    bridge.emitPairedDevices();
    bridge.emitPairedStatuses();
    await tester.pump();
    await tester.pump();
  }

  /// Mounts only the identity and permission panel.
  Future<void> mountNetworkPanel(
    WidgetTester tester,
    DeviceSpacePanelBridge bridge, {
    double width = 800,
    double textScale = 1,
    Brightness brightness = Brightness.light,
    TargetPlatform platform = TargetPlatform.android,
  }) async {
    tester.view.physicalSize = Size(width, 1200);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(
          platform: platform,
          colorScheme: ColorScheme.fromSeed(
            seedColor: Colors.blue,
            brightness: brightness,
          ),
        ),
        builder: (context, child) => MediaQuery(
          data: MediaQuery.of(
            context,
          ).copyWith(textScaler: TextScaler.linear(textScale)),
          child: child!,
        ),
        locale: const Locale('zh'),
        supportedLocales: AppLocalizations.supportedLocales,
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        home: Scaffold(
          body: SingleChildScrollView(
            padding: const EdgeInsets.all(14),
            child: NetworkControlPanel(
              clients: GeneratedCoreProxyClients(bridge),
              onChanged: () async {},
            ),
          ),
        ),
      ),
    );
    await tester.pump();
    await tester.pump();
  }

  /// Unmounts the panels and closes their event stream.
  Future<void> unmount(
    WidgetTester tester,
    DeviceSpacePanelBridge bridge,
  ) async {
    await tester.pumpWidget(const SizedBox.shrink());
    await tester.pump();
    await bridge.prompts.close();
  }

  for (final paired in [false, true]) {
    for (final hops in <int?>[null, 2]) {
      testWidgets(
        'pairing and selected route stay independent (paired: $paired, hops: $hops)',
        (tester) async {
          final bridge = DeviceSpacePanelBridge(
            topology: _topology(),
            control: _control(),
          );
          final devices =
              bridge.topology['devices']! as List<Map<String, Object?>>;
          final target = devices[1];
          target['relayHops'] = hops;
          target['relayPath'] = hops == null ? null : ['relay', 'tablet'];
          final edge = <String, Object?>{
            'firstDeviceId': 'self',
            'secondDeviceId': 'tablet',
            'paired': paired,
            'automatic': !paired,
            'status': hops == null ? 'Online' : 'Offline',
            'reason': '',
            'roundTripMs': null,
          };
          // A retained pairing edge can be down while the selected route is up.
          bridge.topology['connections'] = <Map<String, Object?>>[
            if (paired || hops == null) edge,
          ];
          if (paired) {
            bridge.paired = [
              {
                'deviceId': 'tablet',
                'deviceInfo': {'platform': 'android', 'model': 'tablet'},
                'inbound': true,
                'outbound': true,
              },
            ];
            bridge.statuses = {'tablet': hops == null ? 'Online' : 'Offline'};
          }
          await mountPanel(tester, bridge);
          bridge.emitDeviceSpaceSnapshot();
          await tester.pump();
          final pairing = paired ? '已配对' : '未配对';
          final route = hops == null ? '直链' : '2 跳';
          final targetRow = find
              .ancestor(
                of: find.text('android-tablet'),
                matching: find.byType(InkWell),
              )
              .first;
          expect(
            find.descendant(
              of: targetRow,
              matching: find.text('$pairing · $route · 空间成员'),
            ),
            findsOneWidget,
          );
          expect(find.textContaining('未直连'), findsNothing);

          // The topology's target summary uses the same local relationship.
          await tester.tap(
            find.byWidgetPredicate(
              (widget) =>
                  widget is Semantics &&
                  (widget.properties.label?.startsWith('android-tablet,') ??
                      false),
            ),
          );
          await tester.pump();
          void expectConnection(String label) {
            expect(
              find.descendant(
                of: targetRow,
                matching: find.textContaining(label),
              ),
              findsOneWidget,
            );
            expect(
              find.descendant(
                of: find.byType(DeviceSpaceGraph),
                matching: find.textContaining(label),
              ),
              findsOneWidget,
            );
          }

          expectConnection('$pairing · $route');

          target['online'] = false;
          edge['status'] = 'Offline';
          bridge.statuses = paired ? {'tablet': 'Offline'} : {};
          bridge.emitPairedStatuses();
          bridge.emitDeviceSpaceSnapshot();
          await tester.pump();
          expectConnection('$pairing · 暂不可达');

          // Trying a new one-hop connection does not hide an existing route.
          target['online'] = true;
          target['relayHops'] = 2;
          target['relayPath'] = ['relay', 'tablet'];
          edge['status'] = 'Connecting';
          bridge.topology['connections'] = <Map<String, Object?>>[edge];
          bridge.emitDeviceSpaceSnapshot();
          await tester.pump();
          expectConnection('$pairing · 2 跳 · 正在建立本机连接');
          expect(tester.takeException(), isNull);
          await unmount(tester, bridge);
        },
      );
    }
  }

  testWidgets('rename this device leaves the Space name alone', (tester) async {
    final bridge = DeviceSpacePanelBridge(
      topology: _topology(),
      control: _control(),
    );
    await mountPanel(tester, bridge);
    final l10n = AppLocalizations.of(
      tester.element(find.byType(RuntimeSettingsPanel)),
    )!;
    await tester.tap(find.byIcon(Icons.more_horiz_rounded).first);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(find.text(l10n.settingsRuntimeRenameSpace), findsOneWidget);
    await tester.tap(find.text(l10n.settingsRuntimeRenameDevice));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    final input = find.descendant(
      of: find.byType(AlertDialog),
      matching: find.byType(TextField),
    );
    expect(tester.widget<TextField>(input).controller!.text, 'this-linux');
    await tester.enterText(input, '  工作手机  ');
    await tester.tap(find.text(l10n.save));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(bridge.calls, isNot(contains('renameDeviceSpace')));
    expect((bridge.topology['devices'] as List).first['deviceName'], '工作手机');
    await unmount(tester, bridge);
  });

  /// Opens the space menu and locates the current retention policy.
  Future<Finder> openRetention(
    WidgetTester tester,
    AppLocalizations l10n,
    int days,
  ) async {
    await tester.tap(find.byIcon(Icons.more_horiz_rounded).first);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    final item = find.text(
      '${l10n.settingsRuntimeTransactionRetention} · ${l10n.settingsRuntimeTransactionRetentionDays(days)}',
    );
    expect(item, findsOneWidget);
    return item;
  }

  testWidgets('transaction retention defaults to seven days and saves a u32', (
    tester,
  ) async {
    final bridge = DeviceSpacePanelBridge(
      topology: _topology(selfCapabilities: ['network.policy.update']),
      control: _control(),
    );
    await mountPanel(tester, bridge);
    final l10n = AppLocalizations.of(
      tester.element(find.byType(RuntimeSettingsPanel)),
    )!;
    expect(
      find.textContaining(l10n.settingsRuntimeTransactionRetention),
      findsNothing,
    );
    await tester.tap(await openRetention(tester, l10n, 7));
    await tester.pump();
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    final input = find.descendant(
      of: find.byType(AlertDialog),
      matching: find.byType(TextField),
    );
    expect(tester.widget<TextField>(input).controller!.text, '7');
    for (final invalid in ['0', '4294967296']) {
      await tester.enterText(input, invalid);
      await tester.tap(find.text(l10n.save));
      await tester.pump();
      expect(
        find.text(l10n.settingsRuntimeTransactionRetentionInvalid),
        findsOne,
      );
      expect(bridge.calls, isNot(contains('updateDeviceSpacePolicy')));
    }
    await tester.enterText(input, '4294967295');
    await tester.tap(find.text(l10n.save));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 300));
    expect(bridge.control['policies'], {
      'sync.transactionRetentionDays': '4294967295',
    });
    await openRetention(tester, l10n, 4294967295);
    await unmount(tester, bridge);
  });

  testWidgets(
    'transaction retention follows the projection in read-only mode',
    (tester) async {
      final bridge = DeviceSpacePanelBridge(
        topology: _topology(),
        control: _control(),
      );
      final policies = bridge.control['policies']! as Map<String, String>;
      policies['sync.transactionRetentionDays'] = '14';
      await mountPanel(tester, bridge);
      final l10n = AppLocalizations.of(
        tester.element(find.byType(RuntimeSettingsPanel)),
      )!;
      final item = await openRetention(tester, l10n, 14);
      await tester.tap(item, warnIfMissed: false);
      await tester.pump();
      expect(find.byType(AlertDialog), findsNothing);
      await tester.tapAt(const Offset(8, 8));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      policies['sync.transactionRetentionDays'] = '28';
      bridge.emitDeviceSpaceSnapshot();
      await tester.pump();
      await openRetention(tester, l10n, 28);
      await unmount(tester, bridge);
    },
  );

  testWidgets(
    'reset transactions appears above leave and rebuilds without leaving',
    (tester) async {
      final bridge = DeviceSpacePanelBridge(
        topology: _topology(),
        control: _control(),
      );
      await mountPanel(tester, bridge);
      final l10n = AppLocalizations.of(
        tester.element(find.byType(RuntimeSettingsPanel)),
      )!;
      await tester.tap(find.byIcon(Icons.more_horiz_rounded).first);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      final reset = find.text(l10n.settingsRuntimeResetTransactions);
      expect(
        tester.getTopLeft(reset).dy,
        lessThan(
          tester.getTopLeft(find.text(l10n.settingsRuntimeLeaveSpace)).dy,
        ),
      );
      await tester.tap(reset);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(
        bridge.calls.where((call) => call == 'syncResetTransactions'),
        hasLength(1),
      );
      expect(bridge.left, isFalse);
      expect(
        find.text(l10n.settingsRuntimeResetTransactionsDone),
        findsOneWidget,
      );
      await tester.pump(const Duration(seconds: 4));
      await unmount(tester, bridge);
    },
  );

  for (final result in ['cancel', 'failure', 'success']) {
    testWidgets('node identity replacement handles $result before restart', (
      tester,
    ) async {
      final bridge = DeviceSpacePanelBridge(
        topology: _topology(),
        control: _control(),
      );
      if (result == 'failure') {
        bridge.failures.add('prepareNodeIdentityReplacement');
      }
      var restarts = 0;
      const channel = MethodChannel('operit/runtime');
      final messenger =
          TestDefaultBinaryMessengerBinding.instance.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(channel, (call) async {
        expect(call.method, 'restartApplication');
        expect(bridge.calls, contains('prepareNodeIdentityReplacement'));
        restarts += 1;
        return null;
      });
      addTearDown(() => messenger.setMockMethodCallHandler(channel, null));
      await mountPanel(tester, bridge);
      final l10n = AppLocalizations.of(
        tester.element(find.byType(RuntimeSettingsPanel)),
      )!;
      await tester.tap(find.byIcon(Icons.more_horiz_rounded).first);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      await tester.tap(find.text(l10n.settingsRuntimeReplaceNodeIdentity));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(
        find.text(l10n.settingsRuntimeReplaceNodeIdentityDescription),
        findsOneWidget,
      );
      expect(bridge.calls, isNot(contains('prepareNodeIdentityReplacement')));
      await tester.tap(
        find.widgetWithText(
          result == 'cancel' ? TextButton : FilledButton,
          result == 'cancel'
              ? l10n.cancel
              : l10n.settingsRuntimeReplaceNodeIdentityConfirm,
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 300));
      expect(
        bridge.calls.where(
          (method) => method == 'prepareNodeIdentityReplacement',
        ),
        hasLength(result == 'cancel' ? 0 : 1),
      );
      expect(restarts, result == 'success' ? 1 : 0);
      expect(bridge.left, isFalse);
      await tester.pump(const Duration(seconds: 7));
      await unmount(tester, bridge);
    });
  }

  for (final failed in ['deviceSpace', 'deviceSpaceTopology']) {
    testWidgets('$failed failure keeps local leave accessible', (tester) async {
      final bridge = DeviceSpacePanelBridge(
        topology: _topology(),
        control: _control(),
      )..failures.add(failed);
      await mountPanel(tester, bridge);
      expect(find.textContaining('injected failure: $failed'), findsWidgets);
      final l10n = AppLocalizations.of(
        tester.element(find.byType(RuntimeSettingsPanel)),
      )!;
      final leave = find.widgetWithText(
        TextButton,
        l10n.settingsRuntimeLeaveSpace,
      );
      expect(leave, findsOneWidget);
      expect(tester.widget<TextButton>(leave).onPressed, isNotNull);
      await tester.tap(leave);
      await tester.pump();
      await tester.tap(
        find.widgetWithText(
          FilledButton,
          l10n.settingsRuntimeLeaveSpaceConfirm,
        ),
      );
      await tester.pump();
      await tester.pump();
      expect(
        bridge.calls.where((call) => call == 'leaveDeviceSpace'),
        hasLength(1),
      );
      expect(find.textContaining('injected failure: $failed'), findsNothing);
      expect(find.byIcon(Icons.more_horiz_rounded), findsWidgets);
      expect(find.text('android-tablet'), findsNothing);
      expect(tester.takeException(), isNull);
      await unmount(tester, bridge);
    });
  }

  testWidgets('control failure preserves healthy device rows', (tester) async {
    final bridge = DeviceSpacePanelBridge(
      topology: _topology(),
      control: _control(),
    )..failures.add('deviceSpaceControl');
    await mountPanel(tester, bridge);
    expect(find.text('android-tablet'), findsOneWidget);
    expect(
      find.textContaining('injected failure: deviceSpaceControl'),
      findsWidgets,
    );
    expect(tester.takeException(), isNull);
    await unmount(tester, bridge);
  });

  testWidgets('offline incompatible members show amber until upgraded', (
    tester,
  ) async {
    final bridge = DeviceSpacePanelBridge(
      topology: _topology(),
      control: _control(),
    );
    final devices = bridge.topology['devices']! as List<Map<String, Object?>>;
    devices[0]['protocolVersion'] = 26;
    devices[1]['protocolVersion'] = 25;
    devices[1]['online'] = false;
    await mountPanel(tester, bridge);
    expect(find.textContaining('版本不兼容 · 连接不可用'), findsWidgets);
    expect(
      tester.widget<Icon>(find.byIcon(Icons.link_off_outlined).first).color,
      Colors.orange.shade800,
    );
    devices[1]['protocolVersion'] = 26;
    devices[1]['online'] = true;
    bridge.emitDeviceSpaceSnapshot();
    await tester.pump();
    await tester.pump();
    expect(find.textContaining('版本不兼容 · 连接不可用'), findsNothing);
    expect(tester.takeException(), isNull);
    await unmount(tester, bridge);
  });

  testWidgets(
    'negotiation rejection stays amber with stale matching profiles',
    (tester) async {
      final bridge = DeviceSpacePanelBridge(
        topology: _topology(),
        control: _control(),
      );
      final devices = bridge.topology['devices']! as List<Map<String, Object?>>;
      devices[0]['protocolVersion'] = 26;
      devices[1]['protocolVersion'] = 26;
      devices[1]['online'] = false;
      bridge.topology['connections'] = <Map<String, Object?>>[
        <String, Object?>{
          'firstDeviceId': 'self',
          'secondDeviceId': 'tablet',
          'status': 'VersionMismatch',
          'reason': 'Peer protocol mismatch',
          'paired': false,
          'automatic': true,
          'roundTripMs': null,
        },
      ];
      await mountPanel(tester, bridge);
      expect(find.textContaining('版本不兼容 · 连接不可用'), findsWidgets);
      expect(
        tester.widget<Icon>(find.byIcon(Icons.link_off_outlined).first).color,
        Colors.orange.shade800,
      );
      bridge.topology['connections'] = <Object?>[];
      devices[1]['online'] = true;
      bridge.emitDeviceSpaceSnapshot();
      await tester.pump();
      await tester.pump();
      expect(find.textContaining('版本不兼容 · 连接不可用'), findsNothing);
      expect(tester.takeException(), isNull);
      await unmount(tester, bridge);
    },
  );

  testWidgets(
    'member rows stay readable without device-management capabilities',
    (tester) async {
      final bridge = DeviceSpacePanelBridge(
        topology: _topology(),
        control: _control(),
      );
      await mountPanel(tester, bridge);
      expect(find.text('android-tablet'), findsOneWidget);
      expect(find.text('中继节点'), findsOneWidget);
      expect(find.textContaining('未配对 · 2 跳'), findsWidgets);
      expect(find.textContaining('未配对 · 2 跳 · 空间成员'), findsWidgets);
      expect(
        find.textContaining('路径: 本机 → relay-linux → android-tablet'),
        findsNothing,
      );
      // Link-layer pairing is not a Space capability: a relayed member offers
      // the direct-link entry even without any management capability, and
      // nothing else.
      final menus = find.byIcon(Icons.more_vert_outlined);
      expect(menus, findsWidgets);
      await tester.tap(menus.first);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.widgetWithText(MenuItemButton, '与本机配对'), findsOneWidget);
      expect(find.widgetWithText(MenuItemButton, '移除设备'), findsNothing);
      expect(find.widgetWithText(MenuItemButton, '隔离设备'), findsNothing);
      expect(tester.takeException(), isNull);
      await unmount(tester, bridge);
    },
  );

  testWidgets('tapping a member row opens the read-only device details', (
    tester,
  ) async {
    final bridge = DeviceSpacePanelBridge(
      topology: _topology(),
      control: _control(),
    );
    await mountPanel(tester, bridge);
    await tester.tap(find.text('android-tablet'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('当前身份: 中继节点'), findsOneWidget);
    expect(find.text('可用权限: 查看设备与当前身份、中继网络流量、保存共享数据副本'), findsOneWidget);
    expect(find.text('设备 ID: tablet'), findsOneWidget);
    expect(find.textContaining('未配对 · 2 跳'), findsWidgets);
    expect(
      find.textContaining('路径: 本机 → relay-linux → android-tablet'),
      findsWidgets,
    );
    expect(tester.takeException(), isNull);
    await unmount(tester, bridge);
  });

  testWidgets('administrator member rows offer every device command', (
    tester,
  ) async {
    final bridge = DeviceSpacePanelBridge(
      topology: _topology(
        selfCapabilities: _administratorCapabilities,
        selfIdentityName: 'Administrator',
      ),
      control: _control(),
    );
    await mountPanel(tester, bridge);
    expect(find.text('中继节点'), findsOneWidget);
    final menus = find.byIcon(Icons.more_vert_outlined);
    expect(menus, findsWidgets);
    await tester.tap(menus.first);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    // Isolation is one slot: an unrestricted device offers the isolate
    // command only, never the lift action alongside it.
    expect(find.widgetWithText(MenuItemButton, '隔离设备'), findsOneWidget);
    expect(find.widgetWithText(MenuItemButton, '重置为默认身份'), findsOneWidget);
    expect(find.widgetWithText(MenuItemButton, '设置设备身份'), findsOneWidget);
    expect(find.widgetWithText(MenuItemButton, '解除隔离设备'), findsNothing);
    expect(find.widgetWithText(MenuItemButton, '移除设备'), findsOneWidget);
    expect(find.widgetWithText(MenuItemButton, '与本机配对'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await unmount(tester, bridge);
  });

  testWidgets('tapping the pairing entry opens the focused pairing dialog', (
    tester,
  ) async {
    final bridge = DeviceSpacePanelBridge(
      topology: _topology(),
      control: _control(),
    );
    await mountPanel(tester, bridge);
    final menus = find.byIcon(Icons.more_vert_outlined);
    await tester.tap(menus.first);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    await tester.tap(find.widgetWithText(MenuItemButton, '与本机配对'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(
      find.text(
        '该设备已是本空间成员。配对用于建立它与本机的信任关系，无需重新加入空间；未配对时也可能通过自动连接或其他成员通信。请输入对方显示的六位确认码完成配对。',
      ),
      findsOneWidget,
    );
    expect(find.text('暂未发现可连接的设备'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await unmount(tester, bridge);
  });

  testWidgets('paired Space members keep the managed device commands', (
    tester,
  ) async {
    final bridge =
        DeviceSpacePanelBridge(
            topology: _topology(
              selfCapabilities: _administratorCapabilities,
              selfIdentityName: 'Administrator',
            ),
            control: _control(),
          )
          ..paired = <Map<String, Object?>>[
            <String, Object?>{
              'deviceId': 'tablet',
              'deviceInfo': <String, Object?>{
                'platform': 'android',
                'model': 'elish',
              },
              'inbound': true,
              'outbound': true,
            },
          ]
          ..statuses = <String, String>{'tablet': 'Online'};
    await mountPanel(tester, bridge);
    // The synchronized Space profile name wins over the pairing-time record.
    expect(find.text('android-tablet'), findsOneWidget);
    expect(find.text('android-elish'), findsNothing);
    expect(find.textContaining('已配对 · 2 跳 · 空间成员'), findsOneWidget);
    final menus = find.byIcon(Icons.more_vert_outlined);
    expect(menus, findsWidgets);
    await tester.tap(menus.first);
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.widgetWithText(MenuItemButton, '隔离设备'), findsOneWidget);
    expect(find.widgetWithText(MenuItemButton, '移除设备'), findsOneWidget);
    expect(find.widgetWithText(MenuItemButton, '重置为默认身份'), findsOneWidget);
    expect(find.widgetWithText(MenuItemButton, '解除配对'), findsOneWidget);
    // A paired member already has local trust; the pairing entry is redundant.
    expect(find.widgetWithText(MenuItemButton, '与本机配对'), findsNothing);
    // A working direct link never offers rewriting its endpoint by hand.
    expect(find.widgetWithText(MenuItemButton, '更新配对地址'), findsNothing);
    expect(tester.takeException(), isNull);
    await unmount(tester, bridge);
  });

  testWidgets(
    'a relayed paired member reads online despite a dead direct link',
    (tester) async {
      // The direct Peer Link died with the peer's old LAN address while the
      // routed topology still reaches the member through a relay. The row
      // must follow the route (as list_core_nodes does) and the renamed
      // synchronized profile, not the direct probe or the pairing record.
      final bridge =
          DeviceSpacePanelBridge(
              topology: <String, Object?>{
                'currentDeviceId': 'self',
                'devices': <Map<String, Object?>>[
                  _member(
                    deviceId: 'self',
                    deviceName: 'this-linux',
                    identityName: 'Administrator',
                    capabilities: _administratorCapabilities,
                  ),
                  _member(
                    deviceId: 'tablet',
                    deviceName: 'tablet-renamed',
                    online: true,
                    relayHops: 2,
                    relayPath: <String>['relay', 'tablet'],
                    identityName: 'Relay',
                    capabilities: <String>[
                      'network.devices.view',
                      'network.relay',
                      'storage.provide',
                    ],
                  ),
                  _member(deviceId: 'relay', deviceName: 'relay-linux'),
                ],
                'connections': <Object?>[],
              },
              control: _control(),
            )
            ..paired = <Map<String, Object?>>[
              <String, Object?>{
                'deviceId': 'tablet',
                'deviceInfo': <String, Object?>{
                  'platform': 'android',
                  'model': 'elish',
                },
                'inbound': true,
                'outbound': true,
              },
            ]
            ..statuses = <String, String>{'tablet': 'Offline'};
      await mountPanel(tester, bridge);
      // The synchronized profile name wins over the pairing-time record.
      expect(find.text('tablet-renamed'), findsOneWidget);
      expect(find.text('android-elish'), findsNothing);
      // The route-based state wins over the offline direct-link probe.
      expect(find.textContaining('已配对 · 2 跳'), findsWidgets);
      expect(find.byIcon(Icons.cloud_off_outlined), findsNothing);
      expect(tester.takeException(), isNull);
      await unmount(tester, bridge);
    },
  );

  for (final inbound in <bool>[false, true]) {
    testWidgets(
      'a failed outbound link offers updating the stored address (inbound: $inbound)',
      (tester) async {
        // The direct link died with the peer's old address. The entry is
        // offered regardless of relay reachability, feeds the operator address
        // to the runtime, and reports the save without waiting for the dial.
        final bridge =
            DeviceSpacePanelBridge(
                topology: <String, Object?>{
                  'currentDeviceId': 'self',
                  'devices': <Map<String, Object?>>[
                    _member(
                      deviceId: 'self',
                      deviceName: 'this-linux',
                      identityName: 'Administrator',
                      capabilities: _administratorCapabilities,
                    ),
                    _member(
                      deviceId: 'tablet',
                      deviceName: 'tablet-renamed',
                      online: false,
                      identityName: 'Relay',
                      capabilities: <String>[
                        'network.devices.view',
                        'network.relay',
                        'storage.provide',
                      ],
                    ),
                  ],
                  'connections': <Object?>[],
                },
                control: _control(),
              )
              ..paired = <Map<String, Object?>>[
                <String, Object?>{
                  'deviceId': 'tablet',
                  'deviceInfo': <String, Object?>{
                    'platform': 'android',
                    'model': 'elish',
                  },
                  'inbound': inbound,
                  'outbound': true,
                },
              ]
              ..statuses = <String, String>{'tablet': 'Offline'};
        await mountPanel(tester, bridge);
        final menus = find.byIcon(Icons.more_vert_outlined);
        expect(menus, findsWidgets);
        await tester.tap(menus.first);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        expect(find.widgetWithText(MenuItemButton, '更新配对地址'), findsOneWidget);
        await tester.tap(find.widgetWithText(MenuItemButton, '更新配对地址'));
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        await tester.enterText(
          find.byType(TextField).last,
          'ws://10.0.0.9:37195/link',
        );
        await tester.tap(find.byType(TextButton).last);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        expect(bridge.calls.contains('updatePairedDeviceEndpoint'), isTrue);
        expect(find.text('配对地址已更新'), findsOneWidget);
        // Let the feedback SnackBar's auto-dismiss timer run out before unmount.
        await tester.pump(const Duration(seconds: 5));
        expect(tester.takeException(), isNull);
        await unmount(tester, bridge);
      },
    );
  }

  for (final online in <bool>[false, true]) {
    testWidgets(
      'an inbound-only pairing has no endpoint editor (routed online: $online)',
      (tester) async {
        final bridge =
            DeviceSpacePanelBridge(
                topology: <String, Object?>{
                  'currentDeviceId': 'self',
                  'devices': <Map<String, Object?>>[
                    _member(deviceId: 'self', deviceName: 'this-linux'),
                    _member(
                      deviceId: 'tablet',
                      deviceName: 'android-tablet',
                      online: online,
                    ),
                  ],
                  'connections': <Object?>[],
                },
                control: _control(),
              )
              ..paired = <Map<String, Object?>>[
                <String, Object?>{
                  'deviceId': 'tablet',
                  'deviceInfo': <String, Object?>{
                    'platform': 'android',
                    'model': 'elish',
                  },
                  'inbound': true,
                  'outbound': false,
                },
              ]
              ..statuses = <String, String>{'tablet': 'Offline'};
        await mountPanel(tester, bridge);
        await tester.tap(find.byIcon(Icons.more_vert_outlined).first);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 400));
        expect(find.widgetWithText(MenuItemButton, '更新配对地址'), findsNothing);
        expect(find.widgetWithText(MenuItemButton, '解除配对'), findsOneWidget);
        expect(bridge.calls, isNot(contains('updatePairedDeviceEndpoint')));
        expect(tester.takeException(), isNull);
        await unmount(tester, bridge);
      },
    );
  }

  testWidgets('snapshot events refresh the open page without re-entering it', (
    tester,
  ) async {
    // 直连在中途建立：状态流翻转 + 同步快照推送，页面必须实时跟上，
    // 而不是停留在旧投影上等待重新进入。
    final bridge =
        DeviceSpacePanelBridge(
            topology: <String, Object?>{
              'currentDeviceId': 'self',
              'devices': <Map<String, Object?>>[
                _member(
                  deviceId: 'self',
                  deviceName: 'this-linux',
                  identityName: 'Administrator',
                  capabilities: _administratorCapabilities,
                ),
                _member(
                  deviceId: 'tablet',
                  deviceName: 'tablet-renamed',
                  online: false,
                  identityName: 'Relay',
                  capabilities: <String>[
                    'network.devices.view',
                    'network.relay',
                    'storage.provide',
                  ],
                ),
              ],
              'connections': <Object?>[],
            },
            control: _control(),
          )
          ..paired = <Map<String, Object?>>[
            <String, Object?>{
              'deviceId': 'tablet',
              'deviceInfo': <String, Object?>{
                'platform': 'android',
                'model': 'elish',
              },
              'inbound': true,
              'outbound': true,
            },
          ]
          ..statuses = <String, String>{'tablet': 'Offline'};
    await mountPanel(tester, bridge);
    expect(find.text('tablet-renamed'), findsOneWidget);
    expect(find.textContaining('已配对 · 暂不可达'), findsWidgets);
    // 对端直连建立：可用性翻转，同步快照携带新拓扑。
    bridge.statuses = <String, String>{'tablet': 'Online'};
    bridge.topology = <String, Object?>{
      'currentDeviceId': 'self',
      'devices': <Map<String, Object?>>[
        _member(
          deviceId: 'self',
          deviceName: 'this-linux',
          identityName: 'Administrator',
          capabilities: _administratorCapabilities,
        ),
        _member(
          deviceId: 'tablet',
          deviceName: 'tablet-renamed',
          online: true,
          identityName: 'Relay',
          capabilities: <String>[
            'network.devices.view',
            'network.relay',
            'storage.provide',
          ],
        ),
      ],
      'connections': <Object?>[],
    };
    bridge.emitPairedStatuses();
    bridge.emitDeviceSpaceSnapshot();
    await tester.pump();
    await tester.pump();
    expect(find.textContaining('已配对 · 直链'), findsWidgets);
    expect(tester.takeException(), isNull);
    await unmount(tester, bridge);
  });

  testWidgets(
    'paired devices outside the Space keep local pairing actions only',
    (tester) async {
      final bridge =
          DeviceSpacePanelBridge(
              topology: _topology(
                selfCapabilities: _administratorCapabilities,
                selfIdentityName: 'Administrator',
              ),
              control: _control(),
            )
            ..paired = <Map<String, Object?>>[
              <String, Object?>{
                'deviceId': 'stranger',
                'deviceInfo': <String, Object?>{
                  'platform': 'android',
                  'model': 'stranger',
                },
                'inbound': true,
                'outbound': true,
              },
            ]
            ..statuses = <String, String>{'stranger': 'Online'};
      await mountPanel(tester, bridge);
      expect(find.text('android-stranger'), findsOneWidget);
      expect(find.textContaining('已配对'), findsWidgets);
      final menus = find.byIcon(Icons.more_vert_outlined);
      await tester.tap(menus.first);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.widgetWithText(MenuItemButton, '解除配对'), findsOneWidget);
      expect(find.widgetWithText(MenuItemButton, '加入设备空间'), findsOneWidget);
      expect(find.widgetWithText(MenuItemButton, '断开设备'), findsNothing);
      expect(find.widgetWithText(MenuItemButton, '移除设备'), findsNothing);
      expect(tester.takeException(), isNull);
      await unmount(tester, bridge);
    },
  );

  testWidgets(
    'an inbound-only paired device outside the Space still offers joining',
    (tester) async {
      // The pairing direction is transport history: this device answered the
      // pairing, so only the inbound credential exists, and the join entry
      // must not depend on holding the outbound side.
      final bridge =
          DeviceSpacePanelBridge(
              topology: _topology(
                selfCapabilities: _administratorCapabilities,
                selfIdentityName: 'Administrator',
              ),
              control: _control(),
            )
            ..paired = <Map<String, Object?>>[
              <String, Object?>{
                'deviceId': 'stranger',
                'deviceInfo': <String, Object?>{
                  'platform': 'android',
                  'model': 'stranger',
                },
                'inbound': true,
                'outbound': false,
              },
            ]
            ..statuses = <String, String>{'stranger': 'Online'};
      await mountPanel(tester, bridge);
      expect(find.text('android-stranger'), findsOneWidget);
      expect(find.textContaining('已配对'), findsWidgets);
      final menus = find.byIcon(Icons.more_vert_outlined);
      await tester.tap(menus.first);
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 400));
      expect(find.widgetWithText(MenuItemButton, '加入设备空间'), findsOneWidget);
      expect(find.widgetWithText(MenuItemButton, '解除配对'), findsOneWidget);
      expect(find.widgetWithText(MenuItemButton, '断开设备'), findsNothing);
      expect(find.widgetWithText(MenuItemButton, '移除设备'), findsNothing);
      expect(tester.takeException(), isNull);
      await unmount(tester, bridge);
    },
  );

  testWidgets('the identity panel never repeats the device list', (
    tester,
  ) async {
    final bridge = DeviceSpacePanelBridge(
      topology: _topology(),
      control: _control(),
    );
    await mountNetworkPanel(tester, bridge);
    expect(find.text('3 设备'), findsNothing);
    expect(find.text('android-tablet'), findsNothing);
    expect(find.byIcon(Icons.more_vert_outlined), findsNothing);
    expect(tester.takeException(), isNull);
    await unmount(tester, bridge);
  });

  testWidgets('administrators see collapsed identity and audit sections', (
    tester,
  ) async {
    final bridge = DeviceSpacePanelBridge(
      topology: _topology(
        selfCapabilities: _administratorCapabilities,
        selfIdentityName: 'Administrator',
      ),
      control: _control(),
    );
    await mountNetworkPanel(tester, bridge);
    expect(find.text('本机身份'), findsOneWidget);
    expect(find.text('管理员'), findsOneWidget);
    expect(find.text('全部权限'), findsOneWidget);
    expect(find.text('设置设备身份'), findsNothing);
    // Both long lists start collapsed and only advertise their size.
    expect(find.text('身份权限'), findsOneWidget);
    expect(find.text('4 个身份'), findsOneWidget);
    expect(find.text('新建身份'), findsOneWidget);
    expect(find.byKey(const ValueKey('space-role-admin')), findsNothing);
    expect(find.text('操作记录'), findsOneWidget);
    expect(find.text('0 条记录'), findsOneWidget);
    expect(find.text('暂无操作记录，身份和设备的变更会显示在这里'), findsNothing);
    await tester.tap(find.text('身份权限'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('管理员'), findsNWidgets(2));
    expect(find.byType(Card), findsNothing);
    for (final role in <String>['admin', 'user', 'relay', 'edge']) {
      final row = find.byKey(ValueKey('space-role-$role'));
      expect(row, findsOneWidget);
      expect(
        find.descendant(of: row, matching: find.byType(IconButton)),
        findsNothing,
      );
    }
    expect(
      tester.getSize(find.byKey(const ValueKey('space-role-admin'))).height,
      lessThan(64),
    );
    await tester.tap(find.text('操作记录'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 400));
    expect(find.text('暂无操作记录，身份和设备的变更会显示在这里'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await unmount(tester, bridge);
  });

  for (final platform in <TargetPlatform>[
    TargetPlatform.android,
    TargetPlatform.windows,
  ]) {
    testWidgets('custom identity actions stay compact on ${platform.name}', (
      tester,
    ) async {
      final bridge = DeviceSpacePanelBridge(
        topology: _topology(
          selfCapabilities: _administratorCapabilities,
          selfIdentityName: 'Administrator',
        ),
        control: _control(),
      );
      final roles = bridge.control['roles']! as Map<String, Object?>;
      roles['custom'] = <String, Object?>{
        'roleId': 'custom',
        'displayName': 'Custom identity',
        'capabilities': _userCapabilities,
      };
      await mountNetworkPanel(tester, bridge, width: 360, platform: platform);
      await tester.tap(find.text('身份权限'));
      await tester.pumpAndSettle();
      final actions = find.descendant(
        of: find.byKey(const ValueKey('space-role-custom')),
        matching: find.byType(IconButton),
      );
      expect(actions, findsNWidgets(2));
      for (var index = 0; index < 2; index++) {
        expect(tester.getSize(actions.at(index)), const Size(32, 32));
      }
      expect(tester.takeException(), isNull);
      await unmount(tester, bridge);
    });
  }

  testWidgets('members without capabilities only see their own identity', (
    tester,
  ) async {
    final bridge = DeviceSpacePanelBridge(
      topology: _topology(),
      control: _control(),
    );
    await mountNetworkPanel(tester, bridge);
    expect(find.text('本机身份'), findsOneWidget);
    expect(find.text('普通用户'), findsOneWidget);
    for (final label in <String>['查看设备与当前身份', '中继网络流量', '承载 Core 执行']) {
      expect(find.text(label), findsOneWidget);
    }
    expect(find.text('身份权限'), findsNothing);
    expect(find.text('新建身份'), findsNothing);
    expect(find.text('设置设备身份'), findsNothing);
    expect(find.text('操作记录'), findsNothing);
    expect(tester.takeException(), isNull);
    await unmount(tester, bridge);
  });

  testWidgets(
    'audit shows readable results newest-first with details on demand',
    (tester) async {
      final bridge =
          DeviceSpacePanelBridge(
              topology: _topology(
                selfCapabilities: _administratorCapabilities,
                selfIdentityName: 'Administrator',
              ),
              control: _control(),
            )
            ..audit = <Map<String, Object?>>[
              _auditRecord(
                'older',
                'Define role Reader',
                accepted: true,
                time: 1000,
              ),
              _auditRecord(
                'newer',
                'Set identity Edge on android-tablet',
                accepted: false,
                time: 2000,
              ),
            ];
      await mountNetworkPanel(tester, bridge);
      expect(find.text('已执行'), findsNothing);
      await tester.tap(find.text('操作记录'));
      await tester.pumpAndSettle();
      expect(find.text('已执行'), findsOneWidget);
      expect(find.text('已拒绝'), findsOneWidget);
      expect(find.text('android-tablet · 边缘节点'), findsOneWidget);
      expect(find.text('Set identity Edge on android-tablet'), findsNothing);
      expect(
        find.textContaining('issuer lacks required capability'),
        findsNothing,
      );
      expect(find.textContaining('已撤销'), findsNothing);
      expect(find.byType(Card), findsNothing);
      expect(
        tester.getTopLeft(find.byKey(const ValueKey('space-audit-newer'))).dy,
        lessThan(
          tester.getTopLeft(find.byKey(const ValueKey('space-audit-older'))).dy,
        ),
      );
      await tester.tap(find.byKey(const ValueKey('space-audit-newer')));
      await tester.pumpAndSettle();
      expect(find.byType(AlertDialog), findsOneWidget);
      expect(find.text('操作设备: this-linux'), findsOneWidget);
      expect(
        find.textContaining('issuer lacks required capability'),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
      await unmount(tester, bridge);
    },
  );

  testWidgets('long audit history has its own bounded scroll area', (
    tester,
  ) async {
    final bridge =
        DeviceSpacePanelBridge(
            topology: _topology(
              selfCapabilities: _administratorCapabilities,
              selfIdentityName: 'Administrator',
            ),
            control: _control(),
          )
          ..audit = List.generate(
            30,
            (index) => _auditRecord(
              '$index',
              'Disconnect device tablet-$index',
              time: index * 1000,
            ),
          );
    await mountNetworkPanel(tester, bridge);
    await tester.tap(find.text('操作记录'));
    await tester.pumpAndSettle();
    final history = find.descendant(
      of: find.byType(NetworkControlPanel),
      matching: find.byType(ListView),
    );
    expect(history, findsOneWidget);
    expect(tester.getSize(history).height, lessThanOrEqualTo(320));
    expect(find.text('tablet-29'), findsOneWidget);
    await tester.drag(history, const Offset(0, -4000));
    await tester.pumpAndSettle();
    expect(find.text('tablet-0'), findsOneWidget);
    expect(tester.takeException(), isNull);
    await unmount(tester, bridge);
  });

  for (final brightness in Brightness.values) {
    testWidgets(
      'expanded sections fit narrow screens and large text in ${brightness.name} mode',
      (tester) async {
        final bridge =
            DeviceSpacePanelBridge(
                topology: _topology(
                  selfCapabilities: _administratorCapabilities,
                  selfIdentityName: 'Administrator',
                ),
                control: _control(),
              )
              ..audit = <Map<String, Object?>>[
                _auditRecord(
                  'one',
                  'Set identity Edge on tablet-with-a-long-name',
                ),
              ];
        await mountNetworkPanel(
          tester,
          bridge,
          width: 360,
          textScale: 1.5,
          brightness: brightness,
        );
        final refresh = find.byKey(const ValueKey('space-identity-refresh'));
        final heading = find.text('本机身份');
        expect(tester.getSize(refresh), const Size(32, 32));
        expect(
          tester.getTopLeft(refresh).dx,
          greaterThan(tester.getTopRight(heading).dx),
        );
        expect(
          (tester.getTopLeft(refresh).dy - tester.getTopLeft(heading).dy).abs(),
          lessThan(12),
        );
        await tester.tap(find.text('身份权限'));
        await tester.pumpAndSettle();
        await tester.ensureVisible(find.text('操作记录'));
        await tester.tap(find.text('操作记录'));
        await tester.pumpAndSettle();
        expect(find.text('已执行'), findsOneWidget);
        expect(tester.takeException(), isNull);
        await unmount(tester, bridge);
      },
    );
  }

  testWidgets('new identity action does not toggle the identity list', (
    tester,
  ) async {
    final bridge = DeviceSpacePanelBridge(
      topology: _topology(
        selfCapabilities: _administratorCapabilities,
        selfIdentityName: 'Administrator',
      ),
      control: _control(),
    );
    await mountNetworkPanel(tester, bridge);
    await tester.tap(find.text('新建身份'));
    await tester.pumpAndSettle();
    expect(find.byType(AlertDialog), findsOneWidget);
    expect(find.byKey(const ValueKey('space-role-admin')), findsNothing);
    expect(tester.takeException(), isNull);
    await unmount(tester, bridge);
  });
}

/// Builds one wire-format history record with a meaningful rejection reason.
Map<String, Object?> _auditRecord(
  String id,
  String summary, {
  bool accepted = true,
  int time = 1791676800000,
}) => <String, Object?>{
  'commandId': id,
  'spaceId': 'space',
  'issuerNodeId': 'self',
  'originNodeId': 'self',
  'accepted': accepted,
  'reason': accepted
      ? 'accepted'
      : 'issuer lacks required capability network.identity.assign',
  'summary': summary,
  'recordedAt': time,
};
