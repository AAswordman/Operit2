import 'dart:async';

import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/main/components/DrawerConversationState.dart';

/// Verifies that drawer activity follows each device independently.
void main() {
  test('drawer combines live turns and removes only disconnected sources', () {
    final pc = StreamController<List<String>>.broadcast(sync: true);
    final tablet = StreamController<List<String>>.broadcast(sync: true);
    var active = <String>{};
    final activity = DrawerChatActivity(
      (id) => id == 'pc' ? pc.stream : tablet.stream,
      (ids) => active = ids,
    );
    activity.updateLocal(['phone']);
    activity.updatePeers({'pc', 'tablet'});
    pc.add(['work', 'shared']);
    tablet.add(['shared']);
    expect(active, {'phone', 'work', 'shared'});
    activity.updateLocal([]);
    pc.add(['work']);
    expect(active, {'work', 'shared'});
    activity.updatePeers({'tablet'});
    expect(pc.hasListener, isFalse);
    expect(active, {'shared'});
    activity.updatePeers({'pc', 'tablet'});
    pc.add(['new']);
    tablet.add([]);
    expect(active, {'new'});
    pc.add([]);
    expect(active, isEmpty);
    activity.dispose();
    expect(pc.hasListener || tablet.hasListener, isFalse);
  });
}
