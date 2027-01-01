import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' show SemanticsAction, SemanticsActionEvent;

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/chat/components/style/input/agent/AgentChatInputSection.dart';
import 'package:operit2/ui/features/chat/components/style/input/agent/AgentModelSelectorPopup.dart';
import 'package:operit2/ui/features/chat/components/style/input/classic/ClassicChatInputSection.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart'
    hide AttachmentInfo;
import 'package:operit2/ui/features/chat/voice_input/ChatVoiceInputSession.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'support/chat_voice_input_session.dart';

Widget _themed(Widget child) => OperitTheme(
  initialThemePreferenceSnapshot:
      UserPreferencesManager.defaultThemePreferenceSnapshot,
  initialThemeIsReady: false,
  unconfiguredChildEnabled: true,
  hostInteractionHostsEnabled: false,
  child: Scaffold(body: child),
);

void _perform(WidgetTester tester, Finder finder, SemanticsAction action) {
  tester.binding.performSemanticsAction(
    SemanticsActionEvent(
      type: action,
      viewId: tester.view.viewId,
      nodeId: tester.getSemantics(finder).id,
    ),
  );
}

void main() {
  setUp(ClientLogger.initialize);
  for (final classic in [false, true]) {
    testWidgets(
      '${classic ? 'Classic' : 'Agent'} main action name follows its real branch',
      (tester) async {
        final semantics = tester.ensureSemantics();
        final controller = TextEditingController();
        final focus = FocusNode();
        final inputState = ValueNotifier<InputProcessingState>(
          InputProcessingState.idle(),
        );
        addTearDown(controller.dispose);
        addTearDown(focus.dispose);
        addTearDown(inputState.dispose);
        final viewModel = ChatViewModel(bridge: _PendingModelBridge());
        var voiceStarts = 0;
        var sends = 0;
        var cancels = 0;
        var queues = 0;
        var loading = false;
        var hostMissing = false;
        var attachments = <AttachmentInfo>[];
        String? currentChatId = 'semantic-test';
        final core = FakeChatVoiceInputCore();
        addTearDown(core.partials.close);
        final voice = ChatVoiceInputSession(
          core: core,
          selectedConfigId: () async {
            voiceStarts++;
            return null;
          },
          commit: (_) {},
        );
        addTearDown(voice.dispose);
        late StateSetter refresh;
        await tester.pumpWidget(
          _themed(
            StatefulBuilder(
              builder: (context, setState) {
                refresh = setState;
                if (classic) {
                  return ClassicChatInputSection(
                    controller: controller,
                    focusNode: focus,
                    isLoading: loading,
                    hostMissing: hostMissing,
                    attachments: attachments,
                    inputState: inputState,
                    viewModel: viewModel,
                    currentChatId: currentChatId,
                    onSendMessage: () => sends++,
                    onCancelMessage: () => cancels++,
                    onQueueMessage: () => queues++,
                    voiceInput: voice,
                  );
                }
                return AgentChatInputSection(
                  controller: controller,
                  focusNode: focus,
                  isLoading: loading,
                  hostMissing: hostMissing,
                  attachments: attachments,
                  inputState: inputState,
                  viewModel: viewModel,
                  currentChatId: currentChatId,
                  onSendMessage: () => sends++,
                  onCancelMessage: () => cancels++,
                  onQueueMessage: () => queues++,
                  voiceInput: voice,
                );
              },
            ),
          ),
        );
        await tester.pump();
        final action = find.byKey(const ValueKey<String>('chat.send'));
        final l10n = AppLocalizations.of(tester.element(action))!;
        Finder expectAction(String label) {
          final target = find.bySemanticsLabel(label);
          expect(target, findsOneWidget);
          expect(
            tester.getSemantics(target),
            isSemantics(
              label: label,
              isButton: true,
              hasEnabledState: true,
              isEnabled: true,
              hasTapAction: true,
            ),
          );
          expect(tester.getSemantics(target).childrenCount, 0);
          return target;
        }

        expectAction(l10n.chatVoiceInput);
        controller.text = '   ';
        await tester.pump();
        expectAction(l10n.chatVoiceInput);
        controller.text = 'Draft';
        await tester.pump();
        expectAction(l10n.send);
        _perform(tester, expectAction(l10n.send), SemanticsAction.tap);
        expect(sends, 1);
        controller.clear();
        refresh(
          () => attachments = const [
            AttachmentInfo(
              filePath: 'note.txt',
              fileName: 'note.txt',
              mimeType: 'text/plain',
              fileSize: 4,
              content: 'note',
            ),
          ],
        );
        await tester.pump();
        expectAction(l10n.send);
        _perform(tester, expectAction(l10n.send), SemanticsAction.tap);
        expect(sends, 2);
        refresh(() => loading = true);
        await tester.pump();
        expectAction(l10n.cancel);
        _perform(tester, expectAction(l10n.cancel), SemanticsAction.tap);
        expect(cancels, 1);
        controller.text = 'Next message';
        await tester.pump();
        expectAction(l10n.chatQueueAddMessage);
        _perform(
          tester,
          expectAction(l10n.chatQueueAddMessage),
          SemanticsAction.tap,
        );
        expect(queues, 1);
        refresh(() => hostMissing = true);
        await tester.pump();
        expectAction(l10n.chatQueueAddMessage);
        refresh(() => loading = false);
        await tester.pump();
        expectAction(l10n.chatRouteClaimHostPrompt);
        _perform(
          tester,
          expectAction(l10n.chatRouteClaimHostPrompt),
          SemanticsAction.tap,
        );
        expect(sends, 3);
        controller.clear();
        refresh(() {
          hostMissing = false;
          attachments = [];
        });
        await tester.pump();
        expectAction(l10n.chatVoiceInput);
        _perform(
          tester,
          expectAction(l10n.chatVoiceInput),
          SemanticsAction.tap,
        );
        await tester.pump();
        expect(voiceStarts, 1);
        expect(sends, 3);

        controller.text = 'Draft without a chat';
        refresh(() => currentChatId = null);
        await tester.pump();
        final disabledAction = find.bySemanticsLabel(
          l10n.chatPleaseCreateNewChat,
        );
        expect(disabledAction, findsOneWidget);
        expect(
          tester.getSemantics(disabledAction),
          matchesSemantics(
            label: l10n.chatPleaseCreateNewChat,
            isButton: true,
            hasEnabledState: true,
            isEnabled: false,
            hasTapAction: false,
          ),
        );
        expect(tester.getSemantics(disabledAction).childrenCount, 0);
        await tester.pumpWidget(const SizedBox.shrink());
        semantics.dispose();
      },
    );
  }

  testWidgets('disabled composer action keeps one named button node', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: ThemeComposerActionButton(
            processing: true,
            progress: 0.5,
            background: Colors.blue,
            foreground: Colors.white,
            icon: Icons.send,
            tooltip: 'Send',
            onPressed: null,
          ),
        ),
      ),
    );
    final target = find.bySemanticsLabel('Send');
    expect(target, findsOneWidget);
    expect(
      tester.getSemantics(target),
      matchesSemantics(
        label: 'Send',
        isButton: true,
        hasEnabledState: true,
        isEnabled: false,
      ),
    );
    expect(tester.getSemantics(target).childrenCount, 0);
    await tester.pumpWidget(const SizedBox.shrink());
    semantics.dispose();
  });

  for (final offStop in [false, true]) {
    testWidgets('thinking adjusts one level at a time with offStop=$offStop', (
      tester,
    ) async {
      final semantics = tester.ensureSemantics();
      final stops = [offStop ? 'Off' : 'Low', 'Medium', 'High'];
      var stop = 0;
      final writes = <int>[];
      await tester.pumpWidget(
        _themed(
          StatefulBuilder(
            builder: (context, setState) {
              return AgentThinkingSliderRow(
                stops: stops,
                stop: stop,
                offStop: offStop,
                onChanged: (value) => setState(() {
                  stop = value;
                  writes.add(value);
                }),
              );
            },
          ),
        ),
      );
      final row = find.byType(AgentThinkingSliderRow);
      final l10n = AppLocalizations.of(tester.element(row))!;
      final target = find.bySemanticsLabel(l10n.thinkingLevelLabel);
      expect(target, findsOneWidget);
      final originalId = tester.getSemantics(target).id;
      expect(
        tester.getSemantics(target),
        matchesSemantics(
          label: l10n.thinkingLevelLabel,
          value: stops[0],
          increasedValue: 'Medium',
          isSlider: true,
          hasEnabledState: true,
          isEnabled: true,
          hasIncreaseAction: true,
        ),
      );
      _perform(tester, target, SemanticsAction.increase);
      await tester.pumpAndSettle();
      expect(stop, 1);
      expect(
        tester.getSemantics(target),
        isSemantics(
          value: 'Medium',
          decreasedValue: stops[0],
          increasedValue: 'High',
          hasDecreaseAction: true,
        ),
      );
      _perform(tester, target, SemanticsAction.increase);
      await tester.pumpAndSettle();
      expect(stop, 2);
      expect(
        tester.getSemantics(target),
        isSemantics(value: 'High', hasIncreaseAction: false),
      );
      _perform(tester, target, SemanticsAction.decrease);
      await tester.pumpAndSettle();
      _perform(tester, target, SemanticsAction.decrease);
      await tester.pumpAndSettle();
      expect(stop, 0);
      expect(writes, [1, 2, 1, 0]);
      expect(tester.getSemantics(target).id, originalId);
      expect(tester.getSemantics(target).childrenCount, 0);
      await tester.pumpWidget(const SizedBox.shrink());
      semantics.dispose();
    });
  }
}

class _PendingModelBridge extends OperitRuntimeBridge {
  final _binding = Completer<Uint8List>();

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) {
    if (request.methodName == 'createSlotDefinitions') {
      return Future.value(encodeCoreLink({'Ok': <Object?>[]}));
    }
    if (request.methodName == 'getModelBindingForFunction' ||
        request.methodName == 'chatModelBinding') {
      return _binding.future;
    }
    throw StateError('Unexpected call: ${request.methodName}');
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      const Stream.empty();
}
