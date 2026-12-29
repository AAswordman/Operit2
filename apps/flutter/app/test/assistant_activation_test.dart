import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/notifications/NotificationActivationService.dart';

/// Checks assistant navigation through the shared startup and live activation queue.
void main() {
  testWidgets('assist keeps the current chat before and after startup', (
    tester,
  ) async {
    final service = NotificationActivationService.instance;
    addTearDown(service.clearChatHandler);
    const assist = {'type': 'system_assistant'};
    final targets = <String?>[];

    await service.receive(assist);
    service.installChatHandler((id) async => targets.add(id));
    await tester.pump();
    expect(targets, [null]);

    await service.receive({'type': 'open_chat', 'chatId': 'chat-1'});
    await service.receive(assist);
    await tester.pump();
    expect(targets, [null, 'chat-1', null]);
  });
}
