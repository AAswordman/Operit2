import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/main/components/DrawerConversationState.dart';

/// Verifies that drawer activity follows each device independently.
void main() {
  test('drawer combines live turns and removes only disconnected sources', () {
    final pc = StreamController<Map<String, String>>.broadcast(sync: true);
    final tablet = StreamController<Map<String, String>>.broadcast(sync: true);
    var active = <String>{};
    var attention = <String, DrawerAttention>{};
    final activity = DrawerChatActivity(
      (id) => id == 'pc' ? pc.stream : tablet.stream,
      (ids, states) {
        active = ids;
        attention = states;
      },
    );
    activity.updateLocal({'phone': 'running'});
    activity.updatePeers({'pc', 'tablet'});
    pc.add({'work': 'running', 'shared': 'approval'});
    tablet.add({'shared': 'running'});
    expect(active, {'phone', 'work', 'shared'});
    expect(attention, {'shared': DrawerAttention.approval});
    activity.updateLocal({});
    pc.add({'work': 'failed'});
    expect(active, {'shared'});
    expect(attention, {'work': DrawerAttention.failed});
    activity.updateLocal({'work': 'running'});
    expect(attention, isEmpty);
    activity.updateLocal({});
    activity.updatePeers({'tablet'});
    expect(pc.hasListener, isFalse);
    expect(attention, isEmpty);
    expect(active, {'shared'});
    activity.updatePeers({'pc', 'tablet'});
    pc.add({'new': 'running'});
    tablet.add({});
    expect(active, {'new'});
    pc.add({});
    expect(active, isEmpty);
    activity.dispose();
    expect(pc.hasListener || tablet.hasListener, isFalse);
  });
}
