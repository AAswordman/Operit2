import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import 'package:operit2/ui/main/components/DrawerConversationState.dart';

core_proxy.RuntimeDeviceSpaceDevice member(
  String id,
  List<String>? capabilities, {
  bool online = true,
}) => core_proxy.RuntimeDeviceSpaceDevice(
  deviceId: id,
  userName: '',
  deviceName: id,
  platform: 'linux',
  model: 'x86_64',
  coreVersion: '2.0.0',
  protocolVersion: 59,
  relayHops: null,
  relayPath: null,
  online: online,
  currentIdentity: capabilities == null
      ? null
      : core_proxy.RuntimeDeviceSpaceIdentity(
          displayName: id,
          capabilities: capabilities,
        ),
);

void main() {
  test('drawer only watches reachable execution-capable members', () async {
    final pc = StreamController<Map<String, String>>.broadcast(sync: true);
    final admin = StreamController<Map<String, String>>.broadcast(sync: true);
    final attempts = <String>[];
    var active = <String>{};
    final activity = DrawerChatActivity((id) {
      attempts.add(id);
      return switch (id) {
        'pc' => pc.stream,
        'admin' => admin.stream,
        _ => Stream<Map<String, String>>.error(
          StateError('ROUTE_PERMISSION_DENIED: runtime.execute'),
        ),
      };
    }, (ids, attention) => active = ids);
    addTearDown(() async {
      activity.dispose();
      await pc.close();
      await admin.close();
    });

    final members = [
      member('pc', ['runtime.execute']),
      member('admin', ['*']),
      member('relay', ['network.relay', 'storage.provide']),
      member('unknown', null),
      member('offline', ['runtime.execute'], online: false),
    ];
    for (var i = 0; i < 4; i++) {
      activity.updatePeerDevices(members);
      await Future<void>.delayed(Duration.zero);
    }
    expect(attempts, ['pc', 'admin']);
    pc.add({'work': 'running'});
    admin.add({'admin-work': 'running'});
    expect(active, {'work', 'admin-work'});
    activity.updatePeerDevices([
      member('pc', ['network.relay']),
      member('admin', ['*']),
    ]);
    expect(pc.hasListener, isFalse);
    expect(admin.hasListener, isTrue);
    expect(active, {'admin-work'});
    activity.updatePeerDevices([
      member('pc', ['runtime.execute']),
      member('admin', ['*']),
    ]);
    expect(attempts, ['pc', 'admin', 'pc']);
    pc.add({'new-work': 'running'});
    expect(active, {'admin-work', 'new-work'});
  });
}
