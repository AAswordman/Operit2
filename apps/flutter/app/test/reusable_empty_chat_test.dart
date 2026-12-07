import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import 'package:operit2/ui/main/components/SidebarChatCreation.dart';
import 'package:operit2/ui/main/screens/OperitMainScreen.dart';

/// Creates persisted chat metadata for workspace-aware reuse tests.
core_proxy.ChatHistoryListItem history(
  String id, {
  int messageCount = 0,
  String updatedAt = '100',
  String? workspaceId,
}) {
  return core_proxy.ChatHistoryListItem(
    id: id,
    title: id,
    group: null,
    parentChatId: null,
    updatedAt: updatedAt,
    displayOrder: 0,
    messageCount: messageCount,
    workspaceId: workspaceId,
    workspaceName: null,
    locked: false,
    pinned: false,
  );
}

void main() {
  test('startup opens the newest empty conversation when one exists', () {
    final target = resolveStartupOpenTarget([
      history('full-newest', messageCount: 3, updatedAt: '300'),
      history('older-empty', updatedAt: '100', workspaceId: 'ws-a'),
      history('newer-empty', updatedAt: '200', workspaceId: 'ws-b'),
    ]);
    expect(target.id, 'newer-empty');
  });

  test(
    'startup falls back to the sidebar head without empty conversations',
    () {
      final histories = [
        history('top', messageCount: 2, updatedAt: '100'),
        history('second', messageCount: 1, updatedAt: '200'),
      ];
      expect(resolveStartupOpenTarget(histories).id, 'top');
    },
  );

  test('the current empty conversation is always reused', () {
    final histories = [
      history('current-empty', updatedAt: '100'),
      history('newer-empty', updatedAt: '200'),
    ];
    expect(
      pickReusableEmptyChatId(
        histories: histories,
        currentChatId: 'current-empty',
      ),
      'current-empty',
    );
  });

  test(
    'a non-empty current conversation falls back to the newest empty one',
    () {
      final histories = [
        history('full', messageCount: 4, updatedAt: '300'),
        history('older-empty', updatedAt: '100'),
        history('newer-empty', updatedAt: '200'),
      ];
      expect(
        pickReusableEmptyChatId(histories: histories, currentChatId: 'full'),
        'newer-empty',
      );
    },
  );

  test(
    'workspace-bound requests only reuse empty conversations in the same workspace',
    () {
      final histories = [
        history('other-workspace', updatedAt: '300', workspaceId: 'ws-b'),
        history('matching-empty', updatedAt: '100', workspaceId: 'ws-a'),
      ];
      expect(
        pickReusableEmptyChatId(
          histories: histories,
          currentChatId: null,
          workspaceId: 'ws-a',
        ),
        'matching-empty',
      );
      expect(
        pickReusableEmptyChatId(
          histories: histories,
          currentChatId: null,
          workspaceId: 'ws-b',
        ),
        'other-workspace',
      );
      expect(
        pickReusableEmptyChatId(
          histories: [history('bound', workspaceId: 'ws-a')],
          currentChatId: null,
          workspaceId: null,
        ),
        isNull,
      );
    },
  );

  test(
    'a request without empty conversations returns null so a new one is created',
    () {
      expect(
        pickReusableEmptyChatId(
          histories: [history('full', messageCount: 1, updatedAt: '50')],
          currentChatId: null,
        ),
        isNull,
      );
    },
  );

  test(
    'an empty current chat cannot override a different requested workspace',
    () {
      final histories = [
        history('current-empty', workspaceId: 'ws-a', updatedAt: '300'),
        history('matching-empty', workspaceId: 'ws-b', updatedAt: '100'),
      ];
      expect(
        pickReusableEmptyChatId(
          histories: histories,
          currentChatId: 'current-empty',
          workspaceId: 'ws-b',
        ),
        'matching-empty',
      );
      expect(
        pickReusableEmptyChatId(
          histories: histories,
          currentChatId: 'current-empty',
          workspaceId: 'ws-c',
        ),
        isNull,
      );
    },
  );

  test('unbound creation never inherits the current empty chat workspace', () {
    final histories = [
      history('current-empty', workspaceId: 'ws-a', updatedAt: '300'),
      history('unbound-empty', updatedAt: '100'),
    ];
    expect(
      pickReusableEmptyChatId(
        histories: histories,
        currentChatId: 'current-empty',
      ),
      'unbound-empty',
    );
    expect(
      pickReusableEmptyChatId(
        histories: [histories.first],
        currentChatId: 'current-empty',
      ),
      isNull,
    );
  });

  test(
    'the current empty chat retains priority within the requested workspace',
    () {
      expect(
        pickReusableEmptyChatId(
          histories: [
            history('newer-empty', workspaceId: 'ws-a', updatedAt: '200'),
            history('current-empty', workspaceId: 'ws-a', updatedAt: '100'),
          ],
          currentChatId: 'current-empty',
          workspaceId: 'ws-a',
        ),
        'current-empty',
      );
    },
  );
}
