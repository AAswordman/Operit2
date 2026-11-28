import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/features/chat/components/style/input/agent/AgentChatInputSection.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';
import 'package:operit2/ui/main/navigation/ToolPkgCatalogChangeBus.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

import 'support/chat_voice_input_session.dart';

/// Exercises overlapping catalog notifications and chat switches in the real composer.
void main() {
  setUp(ClientLogger.initialize);
  testWidgets('model refreshes coalesce and never publish an obsolete chat', (
    tester,
  ) async {
    final bridge = _ModelBridge();
    final viewModel = ChatViewModel(bridge: bridge);
    final controller = TextEditingController();
    final focus = FocusNode();
    addTearDown(controller.dispose);
    addTearDown(focus.dispose);

    /// Retains the same composer state while changing its conversation.
    Future<void> mount(String chatId) => tester.pumpWidget(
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
            inputState: InputProcessingState.idle(),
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
    expect(bridge.bindings.length, 2);
    expect(bridge.chats, ['old', 'current']);
    bridge.complete(1, 'current-model');
    await tester.pumpAndSettle();
    expect(find.text('Current Model'), findsWidgets);
    bridge.complete(0, 'obsolete-model');
    await tester.pumpAndSettle();
    expect(find.text('Obsolete Model'), findsNothing);
    expect(find.text('Current Model'), findsWidgets);
    expect(bridge.bindings.length, 2);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}

/// Holds binding calls to expose accidental concurrent native work.
class _ModelBridge extends OperitRuntimeBridge {
  final bindings = <Completer<Uint8List>>[];
  final chats = <String>[];

  /// Returns a controllable binding and the valid empty configuration-owner catalog.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'chatModelBinding') {
      chats.add((request.args as Map)['chatId'] as String);
      final pending = Completer<Uint8List>();
      bindings.add(pending);
      return pending.future;
    }
    if (request.methodName == 'getToolPkgPublicApiOwners' ||
        request.methodName == 'createSlotDefinitions') {
      return encodeCoreLink([0, <Object?>[]]);
    }
    throw StateError('Unexpected call: ${request.methodName}');
  }

  /// Completes one authoritative binding using the production wire schema.
  void complete(int index, String model) => bindings[index].complete(
    encodeCoreLink([
      0,
      {'providerId': 'provider', 'modelId': model, 'followsChat': false},
    ]),
  );

  /// Keeps unrelated preference streams idle during this scheduling test.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      const Stream.empty();

  /// Rejects unrelated snapshot requests.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  /// Rejects unrelated input streams.
  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();
}
