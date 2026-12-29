import 'dart:async';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';

void main() {
  test(
    'Moss submits on this device without consulting a remote worker',
    () async {
      final admitted = Completer<Uint8List>();
      final bridge = _GuidanceBridge(encodeCoreLink({'Ok': null}));
      bridge.respond = (request) => switch (request.methodName) {
        'submitMossMessage' => admitted.future,
        'steerMessage' ||
        'enqueuePendingQueueMessage' ||
        'deletePendingQueueMessage' ||
        'cancelMessage' => Future.value(encodeCoreLink({'Ok': null})),
        _ => throw StateError('Unexpected method ${request.methodName}'),
      };
      final clients = GeneratedCoreProxyClients(bridge);
      final viewModel = ChatViewModel.withChatObservation(
        bridge: bridge,
        chat: clients.chatRuntimeHolderMainForSlot('moss-embed'),
        observationChat: clients.chatRuntimeHolderMain,
        fixedConversation: true,
      );

      final send = viewModel.sendUserMessage(
        'Hello',
        chatIdOverride: 'moss-main',
        submissionId: 'moss-123',
        attachmentsOverride: const [],
      );
      await Future<void>.delayed(Duration.zero);
      final request = bridge.requests.last;
      expect(request.methodName, 'submitMossMessage');
      expect(request.args, {
        'submissionId': 'moss-123',
        'messageText': 'Hello',
        'attachments': [],
        'replyToMessage': null,
      });

      admitted.complete(encodeCoreLink({'Ok': null}));
      await send;
      expect(bridge.requests.map((request) => request.methodName), [
        'submitMossMessage',
      ]);
      await viewModel.enqueuePendingQueueMessage(
        chatId: 'moss-main',
        messageText: 'For later',
      );
      await viewModel.deletePendingQueueMessage(chatId: 'moss-main', messageId: 1);
      await viewModel.steerMessage(
        chatId: 'moss-main',
        messageText: 'Shorter',
        attachments: const [],
        fromQueue: false,
      );
      await viewModel.cancelMessage('moss-main');
      for (final control in bridge.requests.skip(1)) {
        expect(control.args, isNot(contains('__core_instance_id')));
        expect((control.args as Map)['chatId'], 'moss-main');
      }
    },
  );

  test(
    'guidance uses the dedicated active-turn route without cancellation',
    () async {
      final bridge = _GuidanceBridge(encodeCoreLink({'Ok': null}));

      await ChatViewModel(bridge: bridge).steerMessage(
        chatId: 'chat-a',
        messageText: 'Use a narrower plan',
        attachments: const [],
        fromQueue: false,
      );

      expect(bridge.requests, hasLength(1));
      final request = bridge.requests.single;
      expect(request.target, 'core/chatRuntimeHolderMain');
      expect(request.methodName, 'steerMessage');
      expect(request.methodName, isNot('cancelMessage'));
      expect(request.args, <String, Object?>{
        'chatId': 'chat-a',
        'messageText': 'Use a narrower plan',
        'attachments': <Object?>[],
        'fromQueue': false,
      });
    },
  );

  test('a pasted attachment can guide the turn without typed text', () async {
    final bridge = _GuidanceBridge(encodeCoreLink({'Ok': null}));
    final paste = core_proxy.AttachmentInfo(
      filePath: 'pasted_text_1',
      vfsPath: null,
      nodeId: null,
      fileName: 'paste.txt',
      mimeType: 'text/plain',
      fileSize: 5,
      content: 'a < b',
    );
    await ChatViewModel(bridge: bridge).steerMessage(
      chatId: 'chat-a',
      messageText: '',
      attachments: [paste],
      fromQueue: false,
    );
    final request = bridge.requests.single;
    expect(request.methodName, 'steerMessage');
    expect(request.args, <String, Object?>{
      'chatId': 'chat-a',
      'messageText': '',
      'attachments': [paste.toJson()],
      'fromQueue': false,
    });
  });

  test(
    'guidance propagates a closed-turn error without another send',
    () async {
      final bridge = _GuidanceBridge(
        encodeCoreLink({
          'Err': {
            'code': 'TURN_CLOSED',
            'message': 'The current chat turn is no longer accepting guidance',
            'details': null,
            'location': null,
            'backtrace': null,
          },
        }),
      );

      await expectLater(
        ChatViewModel(bridge: bridge).steerMessage(
          chatId: 'chat-a',
          messageText: 'Too late',
          attachments: const [],
          fromQueue: false,
        ),
        throwsA(
          isA<CoreLinkError>()
              .having((error) => error.code, 'code', 'TURN_CLOSED')
              .having(
                (error) => error.message,
                'message',
                'The current chat turn is no longer accepting guidance',
              ),
        ),
      );
      expect(bridge.requests, hasLength(1));
      expect(bridge.requests.single.methodName, 'steerMessage');
    },
  );
}

class _GuidanceBridge extends OperitRuntimeBridge {
  _GuidanceBridge(this.response);

  final Uint8List response;
  final List<CoreCallRequest> requests = <CoreCallRequest>[];
  Future<Uint8List> Function(CoreCallRequest)? respond;

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    requests.add(request);
    final handler = respond;
    return handler == null ? response : await handler(request);
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) {
    throw UnsupportedError('Push streams are not used by this test');
  }

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) {
    throw UnsupportedError('Watch snapshots are not used by this test');
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    throw UnsupportedError('Watch streams are not used by this test');
  }
}
