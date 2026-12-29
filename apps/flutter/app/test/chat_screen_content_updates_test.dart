import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart' show ThemeComposerActionButton;
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/features/chat/components/ChatArea.dart';
import 'package:operit2/ui/features/chat/components/ChatMultiSelectBar.dart';
import 'package:operit2/ui/features/chat/components/ChatScreenContent.dart';
import 'package:operit2/ui/features/chat/components/NewChatIntro.dart';
import 'package:operit2/ui/features/chat/components/part/StructuredMessagePartRenderer.dart';
import 'package:operit2/ui/features/chat/screens/AIChatScreen.dart';
import 'package:operit2/ui/features/chat/components/style/input/agent/AgentChatInputSection.dart';
import 'package:operit2/ui/features/chat/components/style/input/classic/ClassicChatInputSection.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

import 'support/chat_voice_input_session.dart';
import 'support/composer_metadata_bridge.dart';

/// Checks transcript updates against the production composer and selection UI.
void main() {
  setUp(ClientLogger.initialize);
  testWidgets(
    'switching releases hidden pages and reads the latest snapshot on return',
    (tester) async {
      final model = _SwitchingModel();
      var opens = 0;
      final output = StreamController<MarkdownStreamEvent>.broadcast(
        onListen: () => opens++,
      );
      await tester.pumpWidget(
        OperitTheme(
          initialThemePreferenceSnapshot:
              UserPreferencesManager.defaultThemePreferenceSnapshot,
          initialThemeIsReady: false,
          unconfiguredChildEnabled: true,
          hostInteractionHostsEnabled: false,
          child: Scaffold(
            body: AIChatEmbed(viewModel: model, showInput: false),
          ),
        ),
      );
      Future<void> select(String id) async {
        model.selection.add(id);
        await tester.pump();
        await tester.pump();
      }

      ChatArea area() => tester.widget<ChatArea>(find.byType(ChatArea));
      await select('b');
      final historyScroll = area().scrollController;
      area().onAutoScrollToBottomChanged(false);
      model.windows['b']!.add((
        messages: null,
        state: model.stateFor('b', hasNewer: true),
      ));
      await tester.pump();
      await select('a');
      expect(area().autoScrollToBottomListenable.value, isTrue);
      final live = _message(1, stream: output.stream);
      model.windows['a']!.add((messages: [live], state: null));
      await tester.pump();
      final renderer = find.byType(StreamingStructuredMessageRenderer);
      final first = tester.state(renderer);
      expect(opens, 1);
      await select('b');
      expect(renderer, findsNothing);
      expect(area().currentChatId, 'b');
      expect(area().scrollController, isNot(same(historyScroll)));
      expect(first.mounted, isFalse);
      expect(output.hasListener, isFalse);
      expect(model.windows['a']!.hasListener, isFalse);
      model.latest['a'] = [_message(0), live];
      await tester.pump();
      expect(area().messages, isEmpty);
      await select('a');
      expect(area().messages, hasLength(2));
      expect(opens, 2);
      await select('c');
      await select('d');
      expect(model.windows.values.where((w) => w.hasListener), hasLength(1));
      model.latest['a'] = [_message(2)];
      await select('a');
      expect(area().messages.single.timestamp, 2);
      expect(output.hasListener, isFalse);
      expect(model.opens, ['b', 'a', 'b', 'a', 'c', 'd', 'a']);
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump();
      expect(model.windows.values.any((w) => w.hasListener), isFalse);
      unawaited(model.selection.close());
      for (final stream in model.windows.values) {
        unawaited(stream.close());
      }
      unawaited(output.close());
    },
  );

  for (final style in ['agent', 'classic']) {
    testWidgets('$style transcript snapshots retain the composer and draft', (
      tester,
    ) async {
      final fixture = _ContentFixture();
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
      final fixture = _ContentFixture();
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

  testWidgets('selection actions observe messages arriving independently', (
    tester,
  ) async {
    final fixture = _ContentFixture();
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

class _SwitchingModel extends ChatViewModel {
  _SwitchingModel() : super(bridge: ComposerMetadataBridge());

  final selection = StreamController<String?>();
  final windows = <String, StreamController<ChatWindowUpdate>>{};
  final opens = <String>[];
  final latest = <String, List<ChatMessage>>{};

  @override
  Stream<String?> watchCurrentChatId() => selection.stream;

  @override
  Stream<ChatWindowUpdate> watchChatWindow(String chatId, {
    Stopwatch? timer,
    void Function(List<ChatMessage>)? onFirstMessages,
  }) {
    opens.add(chatId);
    unawaited(windows[chatId]?.close());
    final stream = windows[chatId] = StreamController<ChatWindowUpdate>();
    stream.add((messages: latest[chatId] ?? [], state: stateFor(chatId)));
    return stream.stream;
  }

  ChatState stateFor(String chatId, {bool hasNewer = false}) => ChatState(
    currentChatId: chatId,
    currentChatTitle: chatId,
    currentWorkspacePath: null,
    isLoading: chatId == 'a',
    inputProcessingState: InputProcessingState.idle(),
    hasOlderDisplayHistory: false,
    hasNewerDisplayHistory: hasNewer,
    isLoadingDisplayWindow: false,
    pendingQueueMessages: const [],
    isPendingQueueExpanded: false,
    toolPermissionRequests: const [],
  );
}

class _ContentFixture {
  final messages = ValueNotifier<List<ChatMessage>>([]);
  final inputState = ValueNotifier(InputProcessingState.idle());
  final controller = TextEditingController();
  final focus = FocusNode();
  final scroll = ScrollController();
  final autoScroll = ValueNotifier(false);
  final toast = ValueNotifier<String?>(null);
  final voice = createIdleVoiceInputSession();
  final viewModel = ChatViewModel(bridge: ComposerMetadataBridge());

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
            currentChatId: null,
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
            showChatSwitchLoading: false,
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
ChatMessage _message(int timestamp, {Stream<MarkdownStreamEvent>? stream}) =>
    ChatMessage(
      pluginExtensions: const {},
      sender: stream == null ? 'user' : 'ai',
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
      contentStream: stream,
    );
