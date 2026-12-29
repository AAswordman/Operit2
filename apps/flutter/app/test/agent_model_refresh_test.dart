import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/features/chat/components/style/input/agent/AgentChatInputSection.dart';
import 'package:operit2/ui/features/chat/components/style/input/agent/AgentModelSelectorPopup.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';
import 'package:operit2/ui/features/moss/MossConversation.dart';
import 'package:operit2/ui/main/navigation/ToolPkgCatalogChangeBus.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

import 'support/chat_voice_input_session.dart';

/// Exercises overlapping catalog notifications and chat switches in the real composer.
void main() {
  setUp(ClientLogger.initialize);
  testWidgets('failed model prewarm stays handled and releases its request', (
    tester,
  ) async {
    final bridge = _ModelBridge();
    final clients = GeneratedCoreProxyClients(bridge);
    prewarmAgentModelSelectorData(clients, 'offline');
    prewarmAgentModelSelectorData(clients, 'offline');
    await tester.pump();
    expect(bridge.bindings, hasLength(1));
    bridge.bindings.single.completeError(
      const CoreLinkError(
        code: 'CORE_NODE_UNREACHABLE',
        message: 'The selected device is offline',
      ),
    );
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);

    prewarmAgentModelSelectorData(clients, 'offline');
    await tester.pump();
    expect(bridge.bindings, hasLength(2));
    bridge.bindings.last.complete(
      encodeCoreLink({
        'Ok': {
          'providerId': 'provider',
          'modelId': 'local-model',
          'followsChat': false,
        },
      }),
    );
    await tester.pumpAndSettle();
    expect(tester.takeException(), isNull);
  });

  testWidgets('model refreshes coalesce and never publish an obsolete chat', (
    tester,
  ) async {
    final language = UserPreferencesManager.appLanguage;
    final previousLanguage = language.value;
    language.value = AppLanguage.english;
    addTearDown(() => language.value = previousLanguage);
    final bridge = _ModelBridge();
    final viewModel = ChatViewModel(bridge: bridge);
    final controller = TextEditingController();
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);

    /// Retains the same composer state while changing its conversation.
    Future<void> mount(String? chatId) => tester.pumpWidget(
      OperitTheme(
        initialThemePreferenceSnapshot:
            UserPreferencesManager.defaultThemePreferenceSnapshot,
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: Scaffold(
          body: AgentChatInputSection(
            controller: controller,
            focusNode: focus,
            isLoading: false,
            inputState: AlwaysStoppedAnimation(InputProcessingState.idle()),
            viewModel: viewModel,
            currentChatId: chatId,
            onSendMessage: () {},
            onQueueMessage: () {},
            onCancelMessage: () {},
            voiceInput: createIdleVoiceInputSession(),
          ),
        ),
      ),
    );
    await mount('old');
    await tester.pump();
    expect(bridge.bindings.length, 1);
    expect(find.text('Loading...'), findsOneWidget);
    for (var index = 0; index < 20; index++) {
      ToolPkgCatalogChangeBus.notifyCatalogChanged();
    }
    await tester.pump();
    expect(
      bridge.bindings.length,
      1,
      reason: 'An in-flight request must not fan out',
    );
    await mount('current');
    await tester.pump();
    expect(bridge.chats, ['old', 'current']);
    bridge.complete(1, 'current-model');
    await tester.pumpAndSettle();
    expect(find.text('Current Model'), findsWidgets);
    bridge.complete(0, 'obsolete-model');
    await tester.pumpAndSettle();
    expect(find.text('Obsolete Model'), findsNothing);
    expect(find.text('Current Model'), findsWidgets);
    expect(bridge.bindings.length, 2);

    ToolPkgCatalogChangeBus.notifyCatalogChanged();
    await tester.pumpAndSettle();
    expect(bridge.bindings.length, 3);
    expect(find.text('Current Model'), findsWidgets);
    expect(find.text('Loading...'), findsNothing);
    bridge.complete(2, 'updated-model');
    await tester.pumpAndSettle();
    expect(find.text('Updated Model'), findsWidgets);
    expect(find.text('Current Model'), findsNothing);

    await mount(workspaceChatId('next'));
    await tester.pumpAndSettle();
    expect(bridge.bindings.length, 4);
    expect(find.text('Loading...'), findsOneWidget);
    expect(find.text('Updated Model'), findsNothing);
    bridge.complete(3, 'next-model');
    await tester.pumpAndSettle();
    expect(find.text('Next Model'), findsWidgets);
    expect(find.text('Loading...'), findsNothing);

    // A stale Moss selection must use the empty workspace's default model.
    await mount(workspaceChatId(mossConversationId));
    await tester.pumpAndSettle();
    expect(bridge.chats, isNot(contains(mossConversationId)));
    expect(find.text('Default Model'), findsWidgets);
    expect(find.text('Next Model'), findsNothing);
    expect(tester.takeException(), isNull);

    await mount('remote');
    await tester.pump();
    bridge.sync.add(SpaceSyncStatus.syncing);
    bridge.bindings.last.completeError(StateError('Chat does not exist: remote'));
    await tester.pumpAndSettle();
    expect(find.text('Model config unavailable'), findsOneWidget);
    bridge.sync.add(SpaceSyncStatus.completed);
    await tester.pumpAndSettle();
    expect(bridge.chats.skip(4), ['remote', 'remote']);
    bridge.complete(5, 'remote-model');
    await tester.pumpAndSettle();
    expect(find.text('Remote Model'), findsWidgets);
    bridge.sync.add(SpaceSyncStatus.syncing);
    bridge.sync.add(SpaceSyncStatus.completed);
    await tester.pumpAndSettle();
    expect(bridge.bindings, hasLength(6));
    await tester.pumpWidget(const SizedBox.shrink());
    await bridge.sync.close();
  });
}

/// Holds binding calls to expose accidental concurrent native work.
class _ModelBridge extends OperitRuntimeBridge {
  final bindings = <Completer<Uint8List>>[];
  final chats = <String>[];
  final sync = StreamController<SpaceSyncStatus>.broadcast();

  /// Returns a controllable binding and the valid empty configuration-owner catalog.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'getModelBindingForFunction') {
      return encodeCoreLink({
        'Ok': {
          'providerId': 'provider',
          'modelId': 'default-model',
          'followsChat': false,
        },
      });
    }
    if (request.methodName == 'chatModelBinding') {
      chats.add((request.args as Map)['chatId'] as String);
      final pending = Completer<Uint8List>();
      bindings.add(pending);
      return pending.future;
    }
    if (request.methodName == 'getToolPkgPublicApiOwners' ||
        request.methodName == 'createSlotDefinitions' ||
        request.methodName == 'getProviderProfiles' ||
        request.methodName == 'getAllModelSummaries') {
      return encodeCoreLink({'Ok': <Object?>[]});
    }
    throw StateError('Unexpected call: ${request.methodName}');
  }

  /// Completes the shared label and selector read for one refresh generation.
  void complete(int generation, String model) {
    bindings[generation].complete(
      encodeCoreLink({
        'Ok': {
          'providerId': 'provider',
          'modelId': model,
          'followsChat': false,
        },
      }),
    );
  }

  /// Keeps unrelated preference streams idle during this scheduling test.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    if (request.propertyName != 'spaceSyncProgressFlow') {
      return const Stream.empty();
    }
    return sync.stream.map((status) => CoreEvent.raw(
      requestId: request.requestId,
      target: request.target,
      propertyName: request.propertyName,
      kind: 'Changed',
      valueBytes: encodeCoreLink([
        {'spaceId': 'space', 'peerNodeId': 'windows', 'status': status.toJson()},
      ]),
      decodeValue: decodeCoreLink<Object?>,
    ));
  }

  /// Rejects unrelated snapshot requests.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  /// Rejects unrelated input streams.
  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();
}
