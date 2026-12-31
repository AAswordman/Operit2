import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart' show ThemeComposerActionButton;
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/features/chat/components/ChatArea.dart';
import 'package:operit2/ui/features/chat/components/ChatMultiSelectBar.dart';
import 'package:operit2/ui/features/chat/components/ChatReplyStatus.dart';
import 'package:operit2/ui/features/chat/components/ChatScreenContent.dart';
import 'package:operit2/ui/features/chat/components/NewChatIntro.dart';
import 'package:operit2/ui/features/chat/components/style/input/agent/AgentChatInputSection.dart';
import 'package:operit2/ui/features/chat/components/style/input/classic/ClassicChatInputSection.dart';
import 'package:operit2/ui/features/chat/screens/AIChatScreen.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart'
    hide AttachmentInfo;
import 'package:operit2/ui/theme/OperitTheme.dart';

import 'support/chat_voice_input_session.dart';

/// Checks transcript updates against the production composer and selection UI.
void main() {
  setUp(ClientLogger.initialize);
  testWidgets('a draft waits for its routed chat and sends only once', (
    tester,
  ) async {
    final dispatcher = tester.binding.platformDispatcher;
    dispatcher.localesTestValue = const [Locale('zh')];
    addTearDown(dispatcher.clearLocalesTestValue);
    final bridge = _PendingMetadataBridge();
    final model = _SyncChatModel(bridge: bridge);
    addTearDown(model.states.close);
    await tester.pumpWidget(
      OperitTheme(
        initialThemePreferenceSnapshot:
            UserPreferencesManager.defaultThemePreferenceSnapshot,
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: Scaffold(body: AIChatEmbed(viewModel: model)),
      ),
    );
    await tester.pump();
    model.states.add(false);
    await tester.pump();
    final content = tester.widget<ChatScreenContent>(
      find.byType(ChatScreenContent),
    );
    content.messageController.text = '同步测试';
    content.onSendMessage();
    await tester.pump();
    expect(find.text('同步后自动发送'), findsOneWidget);
    await tester.tap(find.text('取消'));
    await tester.pump();
    expect(find.text('同步后自动发送'), findsNothing);
    expect(content.messageController.text, '同步测试');
    content.onSendMessage();
    content.onSendMessage();
    model.states.add(false);
    await tester.pump();
    expect(bridge.submissions, isEmpty);
    expect(find.text('同步后自动发送'), findsOneWidget);
    model.states.add(true);
    await tester.pump();
    model.states.add(true);
    await tester.pump();
    expect(find.text('同步后自动发送'), findsNothing);
    final args = bridge.submissions.single.args as Map<String, Object?>;
    expect(args['chatIdOverride'], 'sync-chat');
    expect(args['messageText'], '同步测试');
    expect(content.messageController.text, isEmpty);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  test('only send RPC rejection is classified as an uncommitted draft', () async {
    final bridge = _PendingMetadataBridge();
    final model = ChatViewModel(bridge: bridge);
    final rejection = encodeCoreLink({
      'Err': {
        'code': 'INTERNAL_ERROR',
        'message':
            'request failed: chat.input.not_committed: pre-process failure',
      },
    });
    bridge.sendResult = Completer<Uint8List>()..complete(rejection);
    await expectLater(
      model.sendUserMessage('test', chatIdOverride: 'chat-a'),
      throwsA(isA<ChatDraftRejected>()),
    );
    // Once accepted, attachment cleanup errors must not permit resending the text.
    bridge.sendResult = null;
    bridge.draftAttachment = AttachmentInfo(
      filePath: '/draft.txt',
      vfsPath: null,
      nodeId: null,
      fileName: 'draft.txt',
      mimeType: 'text/plain',
      fileSize: 4,
      content: 'data',
    );
    bridge.clearAttachmentError = rejection;
    await expectLater(
      model.sendUserMessage('test', chatIdOverride: 'chat-a'),
      throwsA(isA<CoreLinkError>()),
    );
    expect(bridge.clearAttachmentCalls, 1);
  });

  for (final scenario in [
    (name: 'confirmed pre-commit failure', preCommit: true, newer: false),
    (name: 'unknown delivery failure', preCommit: false, newer: false),
    (
      name: 'confirmed failure with a newer draft',
      preCommit: true,
      newer: true,
    ),
  ]) {
    testWidgets('composer handles ${scenario.name}', (tester) async {
      final dispatcher = tester.binding.platformDispatcher;
      dispatcher.localesTestValue = const [Locale('zh')];
      addTearDown(dispatcher.clearLocalesTestValue);
      final bridge = _PendingMetadataBridge();
      bridge.sendResult = Completer<Uint8List>();
      bridge.draftAttachment = AttachmentInfo(
        filePath: '/draft.txt',
        vfsPath: null,
        nodeId: null,
        fileName: 'draft.txt',
        mimeType: 'text/plain',
        fileSize: 4,
        content: 'data',
      );
      final model = _SyncChatModel(bridge: bridge);
      addTearDown(model.states.close);
      await tester.pumpWidget(
        OperitTheme(
          initialThemePreferenceSnapshot:
              UserPreferencesManager.defaultThemePreferenceSnapshot,
          initialThemeIsReady: false,
          unconfiguredChildEnabled: true,
          hostInteractionHostsEnabled: false,
          child: Scaffold(body: AIChatEmbed(viewModel: model)),
        ),
      );
      await tester.pump();
      model.states.add(true);
      await tester.pump();
      final content = tester.widget<ChatScreenContent>(
        find.byType(ChatScreenContent),
      );
      const draft = '保留用户的原始内容';
      content.messageController.value = const TextEditingValue(
        text: draft,
        selection: TextSelection.collapsed(offset: 4),
      );
      content.onSendMessage();
      await tester.pump();
      await tester.pump();
      expect(bridge.submissions, hasLength(1));
      expect(content.messageController.text, isEmpty);
      if (scenario.newer) {
        content.messageController.text = '正在编辑的下一条消息';
        await tester.pump();
      }
      final message = scenario.preCommit
          ? 'request failed: chat.input.not_committed: TOOLPKG_BEFORE_HOOK_TIMEOUT: before_process'
          : 'request failed: transport connection lost';
      bridge.sendResult!.complete(
        encodeCoreLink({
          'Err': {
            'code': 'INTERNAL_ERROR',
            'message': message,
            'details': null,
            'location': null,
            'backtrace': null,
          },
        }),
      );
      await tester.pump();
      await tester.pump();
      expect(bridge.submissions, hasLength(1));
      expect(bridge.clearAttachmentCalls, 0);
      expect((bridge.submissions.single.args as Map)['attachments'], [
        bridge.draftAttachment!.toJson(),
      ]);
      final expected = scenario.newer
          ? '正在编辑的下一条消息'
          : scenario.preCommit
          ? draft
          : '';
      expect(content.messageController.text, expected);
      if (scenario.preCommit && !scenario.newer) {
        expect(
          content.messageController.selection,
          const TextSelection.collapsed(offset: 4),
        );
      }
      if (scenario.newer) {
        String? copied;
        final messenger = tester.binding.defaultBinaryMessenger;
        messenger.setMockMethodCallHandler(SystemChannels.platform, (
          call,
        ) async {
          if (call.method == 'Clipboard.setData') {
            copied = (call.arguments as Map)['text'] as String;
          }
          return null;
        });
        addTearDown(
          () =>
              messenger.setMockMethodCallHandler(SystemChannels.platform, null),
        );
        expect(find.text('已保留未发送的消息。'), findsOneWidget);
        await tester.tap(find.text('复制消息'));
        await tester.pump();
        expect(copied, draft);
        expect(content.messageController.text, '正在编辑的下一条消息');
        await tester.tap(find.text('丢弃未发送草稿'));
        await tester.pump();
        expect(find.text('已保留未发送的消息。'), findsNothing);
        expect(bridge.submissions, hasLength(1));
      } else {
        expect(find.text('已保留未发送的消息。'), findsNothing);
      }
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }

  testWidgets('rejected draft stays with its originating chat when switching', (
    tester,
  ) async {
    final bridge = _PendingMetadataBridge();
    bridge.sendResult = Completer<Uint8List>();
    final selection = StreamController<String?>();
    final model = _SyncChatModel(bridge: bridge, selection: selection.stream);
    addTearDown(selection.close);
    addTearDown(model.states.close);
    await tester.pumpWidget(
      OperitTheme(
        initialThemePreferenceSnapshot:
            UserPreferencesManager.defaultThemePreferenceSnapshot,
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: Scaffold(body: AIChatEmbed(viewModel: model)),
      ),
    );
    await tester.pump();
    selection.add('draft-origin');
    await tester.pump();
    model.states.add(true);
    await tester.pump();
    ChatScreenContent content() =>
        tester.widget<ChatScreenContent>(find.byType(ChatScreenContent));
    expect(content().currentChatId, 'draft-origin');
    content().messageController.text = 'origin message';
    content().onSendMessage();
    await tester.pump();
    await tester.pump();
    expect(bridge.submissions, hasLength(1));
    selection.add('draft-other');
    await tester.pump();
    model.states.add(true);
    await tester.pump();
    expect(content().currentChatId, 'draft-other');
    content().messageController.text = 'other draft';
    bridge.sendResult!.complete(
      encodeCoreLink({
        'Err': {
          'code': 'INTERNAL_ERROR',
          'message':
              'request failed: chat.input.not_committed: TOOLPKG_BEFORE_HOOK_TIMEOUT: before_process',
        },
      }),
    );
    await tester.pump();
    expect(content().messageController.text, 'other draft');
    selection.add('draft-origin');
    await tester.pump();
    model.states.add(true);
    await tester.pump();
    expect(content().currentChatId, 'draft-origin');
    expect(content().messageController.text, 'origin message');
    expect(bridge.submissions, hasLength(1));
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  for (final style in ['agent', 'classic']) {
    testWidgets('$style disables send without a selected chat', (tester) async {
      final fixture = _ContentFixture();
      addTearDown(fixture.dispose);
      await tester.pumpWidget(fixture.screen(style));
      await tester.pump();
      final send = find.byKey(const ValueKey('chat.send'));
      expect(tester.widget<FilledButton>(send).enabled, isFalse);
      expect(find.byType(TextField), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    });

    testWidgets('$style transcript snapshots retain the composer and draft', (
      tester,
    ) async {
      final fixture = _ContentFixture(chatId: 'chat-a');
      addTearDown(fixture.dispose);
      await tester.pumpWidget(fixture.screen(style));
      await tester.pump();
      fixture.focus.requestFocus();
      await tester.pump();
      final finder = find.byType(
        style == 'agent' ? AgentChatInputSection : ClassicChatInputSection,
      );
      final composer = tester.widget(finder);
      fixture.controller.text = 'unfinished draft';
      for (var i = 0; i < 12; i++) {
        fixture.messages.value = [_message(i)];
        await tester.pump(const Duration(milliseconds: 16));
        expect(tester.widget(finder), same(composer));
        expect(
          tester
              .widget<ChatArea>(find.byType(ChatArea))
              .messages
              .single
              .timestamp,
          i,
        );
        expect(fixture.controller.text, 'unfinished draft');
        expect(fixture.focus.hasFocus, isTrue);
        expect(
          tester
              .widget<NewChatIntroOverlay>(find.byType(NewChatIntroOverlay))
              .isChatEmpty,
          isFalse,
        );
      }
      fixture.messages.value = [];
      await tester.pump();
      expect(
        tester
            .widget<NewChatIntroOverlay>(find.byType(NewChatIntroOverlay))
            .isChatEmpty,
        isTrue,
      );
      await tester.pumpWidget(fixture.screen(style, loading: true));
      await tester.pump();
      final busy = tester.widget(finder);
      expect(busy, isNot(same(composer)));
      expect(
        busy is AgentChatInputSection
            ? busy.isLoading
            : (busy as ClassicChatInputSection).isLoading,
        isTrue,
      );
      expect(fixture.controller.text, 'unfinished draft');
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }

  for (final style in ['agent', 'classic']) {
    testWidgets('$style tool progress updates only its action button', (
      tester,
    ) async {
      final fixture = _ContentFixture(chatId: 'chat-a');
      addTearDown(fixture.dispose);
      await tester.pumpWidget(fixture.screen(style, loading: true));
      await tester.pump();
      final composerFinder = find.byType(
        style == 'agent' ? AgentChatInputSection : ClassicChatInputSection,
      );
      final composer = tester.widget(composerFinder);
      final editor = tester.widget(find.byType(TextField).first);
      final area = tester.widget<ChatArea>(find.byType(ChatArea));
      fixture.controller.text = 'keep this draft';
      await tester.pump();
      final stableEditor = tester.widget(find.byType(TextField).first);
      for (var i = 1; i <= 10; i++) {
        fixture.inputState.value = InputProcessingState.toolProgress(
          toolName: 'terminal',
          progress: i / 10,
          message: 'line $i',
        );
        await tester.pump(const Duration(milliseconds: 16));
        expect(tester.widget(composerFinder), same(composer));
        expect(tester.widget(find.byType(TextField).first), same(stableEditor));
        expect(tester.widget<ChatArea>(find.byType(ChatArea)), same(area));
        expect(
          tester
              .widget<ThemeComposerActionButton>(
                find.byType(ThemeComposerActionButton),
              )
              .progress,
          i / 10,
        );
      }
      expect(fixture.controller.text, 'keep this draft');
      expect(editor.runtimeType, stableEditor.runtimeType);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    });
  }

  testWidgets('chat retry follows the turn and continues without the draft', (
    tester,
  ) async {
    final dispatcher = tester.binding.platformDispatcher;
    dispatcher.localesTestValue = const [Locale('zh')];
    addTearDown(dispatcher.clearLocalesTestValue);
    final fixture = _ContentFixture(chatId: 'chat-a');
    addTearDown(fixture.dispose);
    fixture.messages.value = [_message(1)];
    fixture.controller.text = '未发送的草稿';
    const error = 'HTTP 503: unavailable';
    fixture.inputState.value = InputProcessingState.retrying(
      attempt: 2,
      message: error,
    );
    await tester.pumpWidget(fixture.screen('agent', loading: true));
    await tester.pump();
    final reason = find.text('API 服务暂时不可用');
    expect(reason, findsOneWidget);
    expect(find.text('第 2 次重试中'), findsOneWidget);
    expect(find.text('继续'), findsNothing);
    expect(fixture.toast.value, isNull);
    fixture.inputState.value = InputProcessingState.receiving(message: '');
    await tester.pump();
    expect(find.byType(ChatReplyStatus), findsNothing);

    fixture.inputState.value = InputProcessingState.error(message: error);
    await tester.pumpWidget(fixture.screen('agent'));
    await tester.pump();
    expect(find.textContaining('HTTP 503'), findsNothing);
    expect(
      find.descendant(
        of: find.byType(ChatReplyStatus),
        matching: find.byType(Icon),
      ),
      findsNothing,
    );
    expect(
      tester.getCenter(reason).dy,
      closeTo(tester.getCenter(find.text('继续')).dy, 1),
    );
    final height = tester.getSize(find.byType(ChatReplyStatus)).height;
    await tester.tap(reason);
    await tester.pumpAndSettle();
    expect(
      find.descendant(
        of: find.byType(Dialog),
        matching: find.textContaining(error),
      ),
      findsOneWidget,
    );
    expect(tester.getSize(find.byType(ChatReplyStatus)).height, height);
    await tester.tap(
      find.descendant(
        of: find.byType(Dialog),
        matching: find.byIcon(Icons.close),
      ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining(error), findsNothing);
    await tester.tap(find.text('继续'));
    await tester.pump();
    final args = fixture.bridge.submissions.single.args as Map;
    expect(args['chatIdOverride'], 'chat-a');
    expect(args['messageText'], '继续');
    expect(args['attachments'], isEmpty);
    expect(args['replyToMessage'], isNull);
    expect(args['turnOptions']['hideUserMessage'], isTrue);
    expect(args['turnOptions']['persistTurn'], isTrue);
    expect(fixture.controller.text, '未发送的草稿');
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('selection actions observe messages arriving independently', (
    tester,
  ) async {
    final fixture = _ContentFixture(chatId: 'chat-a');
    addTearDown(fixture.dispose);
    fixture.messages.value = [_message(0)];
    await tester.pumpWidget(fixture.screen('agent', selecting: true));
    await tester.pump();
    expect(
      tester
          .widget<ChatMultiSelectBar>(find.byType(ChatMultiSelectBar))
          .allSelected,
      isTrue,
    );
    fixture.messages.value = [_message(0), _message(1)];
    await tester.pump();
    expect(
      tester
          .widget<ChatMultiSelectBar>(find.byType(ChatMultiSelectBar))
          .allSelected,
      isFalse,
    );
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });
}

class _ContentFixture {
  /// Pins the fixture to a routed conversation when exercising reply actions.
  _ContentFixture({this.chatId});

  final String? chatId;
  final messages = ValueNotifier<List<ChatMessage>>([]);
  final inputState = ValueNotifier(InputProcessingState.idle());
  final controller = TextEditingController();
  final focus = FocusNode();
  final scroll = ScrollController();
  final autoScroll = ValueNotifier(false);
  final toast = ValueNotifier<String?>(null);
  final voice = createIdleVoiceInputSession();
  final bridge = _PendingMetadataBridge();
  late final viewModel = ChatViewModel(bridge: bridge);

  /// Uses the real layout and both composer styles while metadata is pending.
  Widget screen(String style, {bool loading = false, bool selecting = false}) =>
      OperitTheme(
        initialThemePreferenceSnapshot: ThemePreferenceSnapshot.fromJson({
          ...UserPreferencesManager.defaultThemePreferenceSnapshot.toJson(),
          'inputStyle': style,
        }),
        initialThemeIsReady: false,
        unconfiguredChildEnabled: true,
        hostInteractionHostsEnabled: false,
        child: Scaffold(
          body: ChatScreenContent(
            messagesListenable: messages,
            loading: loading,
            errorMessage: null,
            messageController: controller,
            inputFocusNode: focus,
            scrollController: scroll,
            inputProcessingStateListenable: inputState,
            viewModel: viewModel,
            currentChatId: chatId,
            chatIdentity: null,
            backgroundUri: null,
            onIdentityTap: null,
            autoScrollToBottomListenable: autoScroll,
            hasOlderDisplayHistory: false,
            hasNewerDisplayHistory: false,
            isLoadingDisplayWindow: false,
            loadLocatorEntries: (_, _) async => [],
            onRevealMessageForLocator: (_) async => true,
            onAutoScrollToBottomChanged: (_) {},
            onLoadOlderDisplayWindow: () async {},
            onLoadNewerDisplayWindow: () async {},
            onShowLatestDisplayWindow: () async {},
            onToggleFavoriteMessage: (_, _) async {},
            onDeleteMessage: (_) async {},
            onDeleteMessagesFrom: (_) async => true,
            onDeleteMessageVariant: (_, _) async {},
            onSelectMessageVariant: (_, _) async {},
            onRollbackToMessage: (_) {},
            onSelectMessageToEdit: (_) {},
            onRegenerateMessage: (_) async {},
            onInsertSummary: (_) {},
            onCreateBranch: (_) async {},
            onReplyToMessage: (_) {},
            onToggleMultiSelectMode: (_) {},
            onToggleMessageSelection: (_) {},
            onExitMultiSelectMode: () {},
            onSelectAllMessages: () {},
            onClearMessageSelection: () {},
            onDeleteSelectedMessages: () async {},
            onRefreshRequested: () async {},
            onSendMessage: () {},
            onQueueMessage: () {},
            onCancelMessage: () {},
            pendingQueueMessages: const [],
            isPendingQueueExpanded: true,
            toolPermissionRequests: const [],
            onToolPermissionDecision: (_, _, _) async {},
            onPendingQueueExpandedChange: (_) {},
            onDeletePendingQueueMessage: (_) {},
            onEditPendingQueueMessage: (_) {},
            onSendPendingQueueMessage: (_) {},
            attachments: const [],
            onAttachImage: () {},
            onTakePhoto: null,
            onPluginAttachment: (_, _) async {},
            onAttachFile: () {},
            onAttachFiles: (_) {},
            onPasteImages: (_) {},
            onAttachScreenContent: null,
            onAttachNotifications: null,
            onAttachLocation: null,
            onAttachPackage: (_) {},
            onRemoveAttachment: (_) {},
            onPreviewAttachment: (_) {},
            toastMessageListenable: toast,
            onDismissToast: () {},
            isMultiSelectMode: selecting,
            selectedMessageTimestamps: selecting ? {0} : {},
            isPreparingChatSwitch: false,
            voiceInput: voice,
          ),
        ),
      );

  /// Releases the fixture after its widget tree has been removed.
  void dispose() {
    inputState.dispose();
    messages.dispose();
    controller.dispose();
    focus.dispose();
    scroll.dispose();
    autoScroll.dispose();
    toast.dispose();
    voice.dispose();
  }
}

/// Creates a user row without invoking streaming or presentation plugins.
ChatMessage _message(int timestamp) => ChatMessage(
  pluginExtensions: const {},
  sender: 'user',
  parts: const [],
  timestamp: timestamp,
  roleName: '',
  selectedVariantIndex: 0,
  variantCount: 1,
  provider: '',
  modelName: '',
  inputTokens: 0,
  outputTokens: 0,
  cachedInputTokens: 0,
  sentAt: 0,
  waitDurationMs: 0,
  outputDurationMs: 0,
  completedAt: 0,
  displayMode: ChatMessageDisplayMode.normal,
  isFavorite: false,
  contentStream: null,
);

/// Keeps the selected id constant while the executor receives its metadata.
class _SyncChatModel extends ChatViewModel {
  /// Uses the same captured Core calls as the other chat surface tests.
  _SyncChatModel({required super.bridge, this.selection});

  final Stream<String?>? selection;
  final states = StreamController<bool>.broadcast();

  /// Selects the new conversation before its remote copy exists.
  @override
  Stream<String?> watchCurrentChatId() =>
      selection ?? Stream.value('sync-chat');

  /// Publishes the routed state without requiring a transport in this test.
  @override
  Stream<ChatWindowUpdate> watchChatWindow(String chatId, {Stopwatch? timer}) =>
      states.stream.map(
        (exists) => (
          messages: const <ChatMessage>[],
          state: ChatState(
            currentChatId: chatId,
            chatExists: exists,
            currentChatTitle: '',
            currentWorkspacePath: null,
            isLoading: false,
            inputProcessingState: InputProcessingState.idle(),
            hasOlderDisplayHistory: false,
            hasNewerDisplayHistory: false,
            isLoadingDisplayWindow: false,
            pendingQueueMessages: const [],
            isPendingQueueExpanded: false,
            toolPermissionRequests: const [],
          ),
        ),
      );
}

class _PendingMetadataBridge extends OperitRuntimeBridge {
  final pending = Completer<Uint8List>();

  final submissions = <CoreCallRequest>[];
  Completer<Uint8List>? sendResult;
  AttachmentInfo? draftAttachment;
  int clearAttachmentCalls = 0;
  Uint8List? clearAttachmentError;

  /// Resolves timed model reads and captures sends while other metadata is pending.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'dispatchChatInputSubmitRequested') {
      return encodeCoreLink({'Ok': null});
    }
    if (request.methodName == 'sendUserMessage') {
      submissions.add(request);
      final response = sendResult;
      if (response != null) return response.future;
      return encodeCoreLink({'Ok': null});
    }
    if (request.methodName == 'getModelBindingForFunction' ||
        request.methodName == 'chatModelBinding') {
      return encodeCoreLink({
        'Ok': {
          'providerId': 'provider',
          'modelId': 'model',
          'followsChat': false,
        },
      });
    }
    if (request.methodName == 'attachments') {
      return encodeCoreLink({
        'Ok': draftAttachment == null
            ? <Object?>[]
            : [draftAttachment!.toJson()],
      });
    }
    if (request.methodName == 'clearAttachments') {
      clearAttachmentCalls++;
      return clearAttachmentError ?? encodeCoreLink({'Ok': null});
    }
    if (request.methodName == 'getProviderProfiles' ||
        request.methodName == 'getAllModelSummaries' ||
        request.methodName == 'getToolPkgPublicApiOwners') {
      return encodeCoreLink({'Ok': <Object?>[]});
    }
    return pending.future;
  }

  /// Rejects writes outside the refresh test's metadata boundary.
  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  /// Rejects snapshots outside the refresh test's metadata boundary.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  /// Provides no metadata updates during the layout-only test.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      const Stream.empty();
}
