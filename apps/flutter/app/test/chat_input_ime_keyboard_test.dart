import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/host/HostInteractionProfile.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' hide PendingQueueMessageItem;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/features/chat/components/style/input/agent/AgentChatInputSection.dart';
import 'package:operit2/ui/features/chat/components/style/input/classic/ClassicChatInputSection.dart';
import 'package:operit2/ui/features/chat/components/style/input/common/PendingQueueMessageItem.dart';
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';
import 'package:operit2/ui/main/layout/NavigationLayoutMetrics.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'support/chat_voice_input_session.dart';

/// Verifies composer keyboard behavior across display layouts and input methods.
void main() {
  setUp(ClientLogger.initialize);
  setUp(() {
    UserPreferencesManager.enterSendsMessage.value = null;
    HostInteraction.debugProfile = HostInteractionProfile.desktop;
  });
  tearDown(() => HostInteraction.debugProfile = null);
  final platforms = TargetPlatformVariant(TargetPlatform.values.toSet());
  for (final classic in <bool>[false, true]) {
    final style = classic ? 'Classic' : 'Agent';
    testWidgets('$style empty desktop Enter interrupts with the queue head', (
      tester,
    ) async {
      final sent = <int>[];
      var drafts = 0;
      await _pumpComposer(
        tester,
        classic,
        TextEditingController(),
        () => drafts++,
        queue: const [
          PendingQueueMessageItem(id: 9, text: 'first'),
          PendingQueueMessageItem(id: 3, text: 'second'),
        ],
        onSendQueued: sent.add,
      );
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      expect(sent, [9]);
      expect(drafts, 0);
      await tester.enterText(find.byKey(const ValueKey('chat.input')), 'draft');
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      expect(sent, [9]);
      expect(drafts, 1);
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump(const Duration(milliseconds: 600));
    });
    for (final expanded in <bool>[false, true]) {
      testWidgets(
        '$style saved Enter switch overrides layout and updates the active editor expanded=$expanded',
        (tester) async {
          final controller = TextEditingController();
          var sends = 0;
          await _pumpComposer(tester, classic, controller, () => sends++);
          await tester.enterText(
            find.byKey(const ValueKey('chat.input')),
            'draft',
          );
          if (expanded) {
            await tester.tap(find.byIcon(Icons.fullscreen));
            await tester.pumpAndSettle();
            await tester.tap(find.byKey(const ValueKey('chat.input')));
            await tester.pump();
          }
          final editor = tester.state(find.byType(EditableText));
          for (final enabled in <bool>[false, true, false]) {
            final previousValue = controller.value;
            UserPreferencesManager.enterSendsMessage.value = enabled;
            await tester.pump();
            expect(tester.state(find.byType(EditableText)), same(editor));
            expect(controller.value, previousValue);
            expect(
              tester
                  .widget<TextField>(find.byKey(const ValueKey('chat.input')))
                  .focusNode!
                  .hasFocus,
              isTrue,
            );
            for (final width in <double>[
              navigationTabletBreakpoint - 1,
              navigationTabletBreakpoint,
            ]) {
              tester.view.physicalSize = Size(width, 800);
              await tester.pumpAndSettle();
              for (final key in <LogicalKeyboardKey>[
                LogicalKeyboardKey.enter,
                LogicalKeyboardKey.numpadEnter,
              ]) {
                final previousText = controller.text;
                final previousSends = sends;
                await tester.sendKeyEvent(key, platform: 'macos');
                final shouldSend = enabled && !expanded;
                expect(sends, previousSends + (shouldSend ? 1 : 0));
                expect(
                  controller.text,
                  shouldSend ? previousText : '$previousText\n',
                );
              }
            }
          }
          await tester.pumpWidget(const SizedBox.shrink());
          await tester.pump(const Duration(milliseconds: 600));
        },
        variant: platforms,
      );
    }
    for (final key in <LogicalKeyboardKey>[
      LogicalKeyboardKey.enter,
      LogicalKeyboardKey.numpadEnter,
    ]) {
      for (final expanded in <bool>[false, true]) {
        for (final width in <double>[
          navigationTabletBreakpoint - 1,
          navigationTabletBreakpoint,
        ]) {
          const desktop = true;
          testWidgets(
            '$style ${key.keyLabel} expanded=$expanded desktop=$desktop width=$width follows device interaction',
            (tester) async {
              final controller = TextEditingController();
              var sends = 0;
              await _pumpComposer(
                tester,
                classic,
                controller,
                () => sends++,
                width: width,
              );
              await tester.enterText(
                find.byKey(const ValueKey('chat.input')),
                'draft',
              );
              if (expanded) {
                await tester.tap(find.byIcon(Icons.fullscreen));
                await tester.pumpAndSettle();
                await tester.tap(find.byKey(const ValueKey('chat.input')));
                await tester.pump();
              }
              final field = tester.widget<TextField>(
                find.byKey(const ValueKey('chat.input')),
              );
              expect(field.minLines, expanded ? 10 : 1);

              const composing = TextEditingValue(
                text: 'draft',
                selection: TextSelection.collapsed(offset: 5),
                composing: TextRange(start: 0, end: 5),
              );
              tester.testTextInput.updateEditingValue(composing);
              await tester.pump();
              await tester.sendKeyEvent(key, platform: 'macos');
              await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
              await tester.sendKeyEvent(key, platform: 'macos');
              await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
              expect(controller.text, composing.text);
              expect(controller.value.composing, composing.composing);
              expect(controller.selection.baseOffset, 5);
              expect(controller.selection.extentOffset, 5);
              expect(sends, 0);

              tester.testTextInput.updateEditingValue(
                composing.copyWith(composing: TextRange.empty),
              );
              await tester.pump();
              await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
              await tester.sendKeyEvent(key, platform: 'macos');
              await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
              expect(controller.text, 'draft\n');
              expect(sends, 0, reason: 'Ctrl+Enter always inserts a newline');

              await tester.sendKeyEvent(key, platform: 'macos');
              final shouldSend = desktop && !expanded;
              expect(sends, shouldSend ? 1 : 0);
              expect(controller.text, shouldSend ? 'draft\n' : 'draft\n\n');
              await tester.testTextInput.receiveAction(TextInputAction.done);
              expect(sends, shouldSend ? 1 : 0);
              await tester.pumpWidget(const SizedBox.shrink());
              await tester.pump(const Duration(milliseconds: 600));
            },
            variant: platforms,
          );
        }
      }
      testWidgets(
        '$style ${key.keyLabel} confirms IME text before sending',
        (tester) async {
          final controller = TextEditingController();
          var sends = 0;
          await _pumpComposer(tester, classic, controller, () => sends++);
          const composing = TextEditingValue(
            text: 'shell',
            selection: TextSelection.collapsed(offset: 5),
            composing: TextRange(start: 0, end: 5),
          );
          tester.testTextInput.updateEditingValue(composing);
          await tester.pump();
          // A common raw event format avoids Flutter's missing Windows
          // numpad Enter mapping; the target platform still varies above.
          await tester.sendKeyEvent(key, platform: 'macos');
          expect(sends, 0, reason: 'Enter belongs to the input method');
          expect(controller.value, composing);
          await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
          await tester.sendKeyEvent(key, platform: 'macos');
          await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
          expect(controller.value, composing);
          expect(sends, 0);

          // The IME commits the original Latin text on this confirmation.
          tester.testTextInput.updateEditingValue(
            composing.copyWith(composing: TextRange.empty),
          );
          await tester.pump();
          await tester.testTextInput.receiveAction(TextInputAction.unspecified);
          expect(sends, 0, reason: 'An IME action is not a new Enter press');

          await tester.sendKeyEvent(key, platform: 'macos');
          expect(sends, 1);
          await tester.testTextInput.receiveAction(TextInputAction.done);
          expect(sends, 1, reason: 'A platform callback must not send twice');
          await tester.pumpWidget(const SizedBox.shrink());
          await tester.pump(const Duration(milliseconds: 600));
        },
        variant: platforms,
      );
    }
    testWidgets(
      '$style software keyboard edits and the send button sends',
      (tester) async {
        final controller = TextEditingController();
        var sends = 0;
        await _pumpComposer(tester, classic, controller, () => sends++);
        await tester.enterText(
          find.byKey(const ValueKey('chat.input')),
          'shell',
        );
        await tester.pump();
        await tester.testTextInput.receiveAction(TextInputAction.newline);
        expect(sends, 0);
        tester.testTextInput.updateEditingValue(
          const TextEditingValue(
            text: 'shell\n',
            selection: TextSelection.collapsed(offset: 6),
          ),
        );
        await tester.pump();
        expect(controller.text, 'shell\n');
        expect(sends, 0);
        await tester.tap(find.byKey(const ValueKey('chat.send')));
        expect(sends, 1);
        await tester.pumpWidget(const SizedBox.shrink());
        await tester.pump(const Duration(milliseconds: 600));
      },
      variant: platforms,
    );
    testWidgets('$style space, Ctrl+Enter, and held Enter stay safe', (
      tester,
    ) async {
      final controller = TextEditingController();
      var sends = 0;
      await _pumpComposer(tester, classic, controller, () => sends++);
      await tester.enterText(find.byKey(const ValueKey('chat.input')), 'shell');
      await tester.pump();
      await tester.sendKeyEvent(LogicalKeyboardKey.space);
      tester.testTextInput.updateEditingValue(
        const TextEditingValue(
          text: 'shell ',
          selection: TextSelection.collapsed(offset: 6),
        ),
      );
      await tester.pump();
      expect(sends, 0);
      expect(controller.text, 'shell ');

      await tester.sendKeyDownEvent(LogicalKeyboardKey.controlLeft);
      await tester.sendKeyEvent(LogicalKeyboardKey.enter);
      await tester.sendKeyUpEvent(LogicalKeyboardKey.controlLeft);
      expect(controller.text, 'shell \n');
      expect(sends, 0);

      await tester.sendKeyDownEvent(LogicalKeyboardKey.enter);
      expect(sends, 1);
      await tester.sendKeyRepeatEvent(LogicalKeyboardKey.enter);
      expect(sends, 1, reason: 'Holding Enter must not send again');
      await tester.sendKeyUpEvent(LogicalKeyboardKey.enter);
      await tester.pumpWidget(const SizedBox.shrink());
      await tester.pump(const Duration(milliseconds: 600));
    }, variant: platforms);
    testWidgets(
      '$style desktop keeps Enter sending across window sizes without losing draft',
      (tester) async {
        final controller = TextEditingController();
        var sends = 0;
        await _pumpComposer(tester, classic, controller, () => sends++);
        await tester.enterText(
          find.byKey(const ValueKey('chat.input')),
          'draft',
        );

        tester.view.physicalSize = Size(navigationTabletBreakpoint - 1, 800);
        await tester.pumpAndSettle();
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        expect(controller.text, 'draft');
        expect(sends, 1);

        tester.view.physicalSize = Size(navigationTabletBreakpoint, 800);
        await tester.pumpAndSettle();
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        expect(controller.text, 'draft');
        expect(sends, 2);
        await tester.pumpWidget(const SizedBox.shrink());
        await tester.pump(const Duration(milliseconds: 600));
      },
      variant: platforms,
    );
    testWidgets(
      '$style touch device keeps Enter multiline across window sizes',
      (tester) async {
        HostInteraction.debugProfile = HostInteractionProfile.touch;
        final controller = TextEditingController();
        var sends = 0;
        await _pumpComposer(tester, classic, controller, () => sends++);
        await tester.enterText(
          find.byKey(const ValueKey('chat.input')),
          'draft',
        );
        for (final width in <double>[402, 1280]) {
          tester.view.physicalSize = Size(width, 800);
          await tester.pumpAndSettle();
          await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        }
        expect(controller.text, 'draft\n\n');
        expect(sends, 0);
        UserPreferencesManager.enterSendsMessage.value = true;
        await tester.pump();
        await tester.sendKeyEvent(LogicalKeyboardKey.enter);
        expect(sends, 1);
        await tester.pumpWidget(const SizedBox.shrink());
        await tester.pump(const Duration(milliseconds: 600));
      },
      variant: platforms,
    );
  }
}

/// Mounts a real composer in the application theme at a chosen display width.
Future<void> _pumpComposer(
  WidgetTester tester,
  bool classic,
  TextEditingController controller,
  VoidCallback onSend, {
  double width = 1280,
  List<PendingQueueMessageItem> queue = const [],
  ValueChanged<int>? onSendQueued,
}) async {
  // Resizing must not change the host's keyboard interaction defaults.
  tester.view.physicalSize = Size(width, 800);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  final focus = FocusNode();
  final viewModel = ChatViewModel(bridge: _KeyboardModelBridge());
  addTearDown(controller.dispose);
  addTearDown(focus.dispose);
  await tester.pumpWidget(
    OperitTheme(
      initialThemePreferenceSnapshot:
          UserPreferencesManager.defaultThemePreferenceSnapshot,
      initialThemeIsReady: false,
      unconfiguredChildEnabled: true,
      hostInteractionHostsEnabled: false,
      child: Scaffold(
        body: classic
            ? ClassicChatInputSection(
                controller: controller,
                focusNode: focus,
                isLoading: false,
                inputState: AlwaysStoppedAnimation(InputProcessingState.idle()),
                viewModel: viewModel,
                currentChatId: null,
                onSendMessage: onSend,
                pendingQueueMessages: queue,
                onSendPendingQueueMessage: onSendQueued,
                onQueueMessage: () {},
                onCancelMessage: () {},
                voiceInput: createIdleVoiceInputSession(),
              )
            : AgentChatInputSection(
                controller: controller,
                focusNode: focus,
                isLoading: false,
                inputState: AlwaysStoppedAnimation(InputProcessingState.idle()),
                viewModel: viewModel,
                currentChatId: null,
                onSendMessage: onSend,
                pendingQueueMessages: queue,
                onSendPendingQueueMessage: onSendQueued,
                onQueueMessage: () {},
                onCancelMessage: () {},
                voiceInput: createIdleVoiceInputSession(),
              ),
      ),
    ),
  );
  await tester.tap(find.byKey(const ValueKey('chat.input')));
  await tester.pumpAndSettle();
}

class _KeyboardModelBridge extends OperitRuntimeBridge {
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'getModelBindingForFunction') {
      return encodeCoreLink({
        'Ok': {
          'providerId': 'provider',
          'modelId': 'keyboard-test',
          'followsChat': false,
        },
      });
    }
    if (request.methodName == 'getToolPkgPublicApiOwners' ||
        request.methodName == 'createSlotDefinitions' ||
        request.methodName == 'getProviderProfiles' ||
        request.methodName == 'getAllModelSummaries') {
      return encodeCoreLink({'Ok': <Object?>[]});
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
      const Stream<CoreEvent>.empty();
}
