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
    Future<void> start() async {
      await session.start();
      await microphone.started.future;
      await Future<void>.delayed(Duration.zero);
    }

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
