import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/ui/features/chat/voice_input/ChatVoiceInputSession.dart';
import 'package:record/record.dart';

import 'support/chat_voice_input_session.dart';
import 'support/record_platform_fake.dart';

/// Polls until [condition] holds, so timing never decides whether a test passes.
Future<void> _waitFor(bool Function() condition) async {
  final deadline = DateTime.now().add(const Duration(seconds: 10));
  while (!condition()) {
    if (DateTime.now().isAfter(deadline)) {
      fail('the voice session never reached the expected state');
    }
    await Future<void>.delayed(const Duration(milliseconds: 20));
  }
}

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(ClientLogger.initialize);

  test('a revised transcript cannot replay an earlier instruction', () async {
    final sent = <String>[];
    final phrases = ChatVoicePhrases((id: 'tool', send: (phrase) async {
      sent.add(phrase);
      return true;
    }));
    await phrases.consume('Open calculator');
    await phrases.consume('Open browser');
    await phrases.consume('Open browser now');
    expect(sent, ['Open calculator']);
  });

  test('a rejected phrase cancels pending delivery in the same recording', () async {
    final sent = <String>[];
    final gate = Completer<bool>();
    final phrases = ChatVoicePhrases((id: 'tool', send: (phrase) async {
      sent.add(phrase);
      return gate.future;
    }));
    unawaited(phrases.consume('first'));
    final pending = phrases.consume('first second');
    gate.complete(false);
    await pending;
    expect(sent, ['first']);
  });

  group('chatVoiceTokensOf', () {
    for (final (text, words, spaced) in [
      (
        '  remind me to water the ferns ',
        ['remind', 'me', 'to', 'water', 'the', 'ferns'],
        [false, true, true, true, true, true],
      ),
      ('帮我打开浏览器', ['帮我', '打开', '浏览', '器'], [false, false, false, false]),
      (
        '好的，打开GitHub页面。',
        ['好的，', '打开', 'GitHub', '页面。'],
        [false, false, false, false],
      ),
      ('well, done', ['well,', 'done'], [false, true]),
    ]) {
      test('tokenizes $text', () {
        final tokens = chatVoiceTokensOf(text);
        expect(tokens.map((token) => token.text), words);
        expect(tokens.map((token) => token.spaced), spaced);
      });
    }
    for (final (known, revised, words) in [
      ('嗯', '嗯好的谢谢', ['嗯', '好的', '谢谢']),
      ('remind me', 'remind me to water', ['remind', 'me', 'to', 'water']),
      ('hello', 'hello, world', ['hello,', 'world']),
      ('to water', 'two waters', ['two', 'waters']),
    ]) {
      test('updates $known to $revised', () {
        final tokens = chatVoiceTokensAfter(
          revised,
          known: known,
          tokens: chatVoiceTokensOf(known),
        );
        expect(tokens.map((token) => token.text), words);
      });
    }
  });

  group('ChatVoiceInputSession', () {
    late RecordPlatform originalPlatform;
    late FakeRecordPlatform microphone;
    late FakeChatVoiceInputCore core;
    late ChatVoiceInputSession session;
    late List<String> committed;
    late List<String> commands;
    late Future<int> Function() loadSettings;
    String? configId;
    var disposed = false;

    setUp(() {
      originalPlatform = RecordPlatform.instance;
      microphone = FakeRecordPlatform();
      RecordPlatform.instance = microphone;
      debugDefaultTargetPlatformOverride = TargetPlatform.android;
      core = FakeChatVoiceInputCore();
      committed = [];
      commands = [];
      configId = 'local-stt';
      disposed = false;
      loadSettings = () async => 0;
      session = ChatVoiceInputSession(
        core: core,
        selectedConfigId: () async => configId,
        commit: committed.add,
        loadSettings: () => loadSettings(),
      );
    });
    tearDown(() {
      if (!disposed) session.dispose();
      RecordPlatform.instance = originalPlatform;
      debugDefaultTargetPlatformOverride = null;
    });

    /// Opens the fake microphone and allows the capture callbacks to attach.
    Future<void> start({bool guide = false}) async {
      if (guide) {
        session.setTarget((id: 'tool-1', send: (phrase) async {
          commands.add(phrase);
          return true;
        }));
      }
      await session.start(receiver: guide ? session.target.value : null);
      await microphone.started.future;
      await Future<void>.delayed(Duration.zero);
    }

    test('committed phrases reach the selected tool before recording stops', () async {
      core.finalTranscript = '打开计算器 点击七 点击八';
      await start(guide: true);
      microphone.emit(10, 1200);
      core.partials.add('打开计算器');
      core.partials.add('打开计算器');
      core.partials.add('打开计算器 点击七');
      await _waitFor(() => commands.length == 2);
      expect(session.phase, ChatVoiceInputPhase.listening);
      expect(core.finished, isEmpty);
      await session.stop();
      await _waitFor(() => session.phase == ChatVoiceInputPhase.idle);
      expect(commands, ['打开计算器', '点击七', '点击八']);
      expect(committed, isEmpty);
    });

    test('changing tools revokes the recording before the final tail', () async {
      core.finalTranscript = '打开计算器 点击七';
      await start(guide: true);
      microphone.emit(10, 1200);
      core.partials.add('打开计算器');
      await _waitFor(() => commands.isNotEmpty);
      session.setTarget(null);
      await _waitFor(() => session.phase == ChatVoiceInputPhase.idle);
      expect(commands, ['打开计算器']);
      expect(committed, isEmpty);
    });

    test('receiver failure releases the microphone and cancels STT', () async {
      session.setTarget((id: 'tool', send: (_) async => throw StateError('gone')));
      await session.start(receiver: session.target.value);
      await microphone.started.future;
      core.partials.add('继续');
      await _waitFor(() => session.phase == ChatVoiceInputPhase.error);
      await _waitFor(() => microphone.samples.isClosed);
      expect(core.cancelled, ['session-local-stt']);
      expect(committed, isEmpty);
    });

    test('only the selected tool receives a final-only transcript', () async {
      core.finalTranscript = '切换到另一个标签';
      await start(guide: true);
      microphone.emit(10, 1200);
      await session.stop();
      await _waitFor(() => session.phase == ChatVoiceInputPhase.idle);
      expect(commands, [core.finalTranscript]);
      expect(committed, isEmpty);
    });

    test('ordinary dictation never activates a tool through spoken words', () async {
      core.finalTranscript = '边说边做，打开计算器';
      await start();
      microphone.emit(10, 1200);
      core.partials.add(core.finalTranscript);
      await _waitFor(() => session.tokens.isNotEmpty);
      await session.stop();
      await _waitFor(() => committed.isNotEmpty);
      expect(commands, isEmpty);
      expect(committed, [core.finalTranscript]);
    });

    test('streams words and commits the transcript', () async {
      core.finalTranscript = 'remind me to water the ferns';
      await start();
      microphone.emit(10, 1200);
      core.partials.add('remind me to');
      await _waitFor(() => session.tokens.length == 3);
      expect(session.tokens.map((token) => token.text), ['remind', 'me', 'to']);
      expect(session.phase, ChatVoiceInputPhase.listening);
      await _waitFor(() => core.pushedBytes.isNotEmpty);
      expect(core.pushedBytes.reduce((a, b) => a + b), 10 * 20 * 2 * 16);
      await session.stop();
      await _waitFor(() => session.phase == ChatVoiceInputPhase.idle);
      expect(core.finished, ['session-local-stt']);
      expect(committed, [core.finalTranscript]);
      expect(commands, isEmpty);
    });

    for (final seconds in [0, 1, 3, 10]) {
      test(
        'pause allowance $seconds respects its exact PCM boundary',
        () async {
          core.finalTranscript = 'finished';
          loadSettings = () async => seconds;
          await start();
          microphone.emit(10, 1200);
          microphone.emit(seconds == 0 ? 600 : seconds * 50 - 1, 0);
          await _waitFor(() => core.pushedBytes.length >= 2);
          expect(session.phase, ChatVoiceInputPhase.listening);
          expect(core.finished, isEmpty);
          if (seconds == 0) {
            await session.stop();
          } else {
            microphone.emit(1, 0);
          }
          await _waitFor(() => committed.isNotEmpty);
          expect(committed, ['finished']);
          expect(core.finished, ['session-local-stt']);
        },
      );
    }

    test(
      'speech resets the pause and automatic mode permits manual stop',
      () async {
        core.finalTranscript = 'finished';
        loadSettings = () async => 3;
        await start();
        for (var i = 0; i < 2; i++) {
          microphone.emit(10, 1200);
          microphone.emit(100, 0);
        }
        await _waitFor(() => core.pushedBytes.length >= 4);
        expect(session.phase, ChatVoiceInputPhase.listening);
        await session.stop();
        await _waitFor(() => committed.isNotEmpty);
        expect(core.finished, ['session-local-stt']);
      },
    );

    test(
      'edits apply on the next capture, not during the current one',
      () async {
        var seconds = 0;
        var loads = 0;
        core.finalTranscript = 'finished';
        loadSettings = () async {
          loads++;
          return seconds;
        };
        await start();
        seconds = 1;
        microphone.emit(10, 1200);
        microphone.emit(100, 0);
        await _waitFor(() => core.pushedBytes.length >= 2);
        expect(session.phase, ChatVoiceInputPhase.listening);
        expect(loads, 1);
        await session.stop();
        await _waitFor(() => session.phase == ChatVoiceInputPhase.idle);
        microphone = FakeRecordPlatform();
        RecordPlatform.instance = microphone;
        await start();
        microphone.emit(10, 1200);
        microphone.emit(50, 0);
        await _waitFor(() => committed.length == 2);
        expect(loads, 2);
      },
    );

    test('preference errors prevent capture and remain visible', () async {
      final error = StateError('preference storage unavailable');
      loadSettings = () async => throw error;
      await session.start();
      expect(session.phase, ChatVoiceInputPhase.error);
      expect(session.problem!.error, same(error));
      expect(core.started, isEmpty);
      expect(microphone.started.isCompleted, isFalse);
    });

    for (final dispose in [false, true]) {
      test(
        '${dispose ? "dispose" : "stop"} during settings read prevents late capture',
        () async {
          final pending = Completer<int>();
          loadSettings = () => pending.future;
          final starting = session.start();
          if (dispose) {
            session.dispose();
            disposed = true;
          } else {
            await session.stop();
          }
          pending.complete(0);
          await starting;
          expect(core.started, isEmpty);
          expect(microphone.started.isCompleted, isFalse);
        },
      );
    }

    test(
      'missing speech configuration shows an error then returns to idle',
      () async {
        configId = null;
        final phases = <ChatVoiceInputPhase>[];
        session.addListener(() => phases.add(session.phase));
        await session.start();
        expect(session.problem!.isMissingConfiguration, isTrue);
        expect(core.started, isEmpty);
        session.advance();
        expect(phases, [
          ChatVoiceInputPhase.listening,
          ChatVoiceInputPhase.error,
          ChatVoiceInputPhase.idle,
        ]);
      },
    );

    test('empty speech briefly shows a notice without committing', () async {
      await start();
      await session.stop();
      await _waitFor(() => session.phase == ChatVoiceInputPhase.empty);
      await _waitFor(() => session.phase == ChatVoiceInputPhase.idle);
      expect(core.finished, ['session-local-stt']);
      expect(committed, isEmpty);
    });
  });
}
