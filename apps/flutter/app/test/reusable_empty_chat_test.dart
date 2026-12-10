import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import 'package:operit2/ui/main/components/SidebarChatCreation.dart';
import 'package:operit2/ui/main/screens/OperitMainScreen.dart';

/// Creates persisted metadata for startup draft selection.
core_proxy.ChatHistoryListItem history(
  String id, {
  int messageCount = 0,
  String updatedAt = '100',
  String title = '',
}) => core_proxy.ChatHistoryListItem(
  id: id,
  title: title,
  group: null,
  parentChatId: null,
  updatedAt: updatedAt,
  displayOrder: 0,
  messageCount: messageCount,
  workspaceId: null,
  workspaceName: null,
  locked: false,
  pinned: false,
);

void main() {
  test('startup opens the latest empty draft with a blank or default title', () {
    final histories = [
      history('full', messageCount: 3, updatedAt: '500'),
      history('cleared', title: 'Old conversation', updatedAt: '400'),
      history('titled', title: 'Another conversation', updatedAt: '300'),
      history('older-draft', updatedAt: '100'),
      history('newer-draft', title: 'New Chat', updatedAt: '200'),
    ];
    expect(resolveStartupOpenTarget(histories).id, 'newer-draft');
  });

  test('named empty histories are not drafts', () {
    final histories = [
      history('cleared', title: 'Old conversation'),
      history('titled', title: 'Another conversation'),
      history('full', messageCount: 1),
    ];
    expect(pickReusableEmptyChat(histories: histories), isNull);
    expect(resolveStartupOpenTarget(histories).id, 'cleared');
  });

  test(
    'blank and default titles both qualify but content always excludes reuse',
    () {
      for (final title in ['', '  ', 'New Chat']) {
        expect(
          pickReusableEmptyChat(
            histories: [history('draft', title: title)],
          )?.id,
          'draft',
        );
        expect(
          pickReusableEmptyChat(
            histories: [history('full', title: title, messageCount: 1)],
          ),
          isNull,
        );
      }
    },
  );
}
