import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/ui/features/chat/components/ChatCompactionMessage.dart';

/// Checks both the manual Core error and automatic notification paths.
void main() {
  for (final locale in ['zh', 'en', 'fr', 'ru']) {
    test('compaction guidance in $locale', () {
      final l10n = lookupAppLocalizations(Locale(locale));
      const error = CoreLinkError(
        code: 'FAILED',
        message: 'chat.context.limit:1048576',
      );
      final limit = chatCompactionMessage(l10n, error)!;
      expect(limit, contains('1048576'));
      expect(limit, contains(l10n.chatContextLimitHelp));
      expect(
        chatCompactionMessage(l10n, 'chat.context.limit:'),
        isNot(contains('1048576')),
      );
      final empty = chatCompactionMessage(
        l10n,
        'chat.summary.empty:OPENCODE:deepseek',
      )!;
      expect(empty, contains('OPENCODE:deepseek'));
      expect(empty, isNot(contains('chat.summary')));
      expect(chatCompactionMessage(l10n, 'unrelated'), isNull);
      const failure = CoreLinkError(
        code: 'FAILED',
        message:
            'chat.summary.failed:request failed: 429 Too Many Requests: '
            '{"error":{"code":"rate_limit_exceeded","message":"Retry in 30s"},'
            '"request":"private"}',
      );
      final manual = chatCompactionFailure(l10n, failure);
      expect(chatCompactionMessage(l10n, failure.message), manual);
      expect(
        manual,
        contains(l10n.apiErrorHttpTitle(429, l10n.apiErrorRateLimitedTitle)),
      );
      expect(manual, contains('[rate_limit_exceeded] Retry in 30s'));
      expect(manual, isNot(contains('private')));
      expect(manual, isNot(contains('chat.summary')));
      if (locale == 'zh') {
        expect(limit, contains('长按'));
        expect(limit, contains('插入总结'));
        expect(empty, contains('功能模型分配'));
        expect(manual, contains('功能模型分配 → 总结'));
      }
    });
  }

  test('manual and automatic compaction identify a failed prompt plugin', () {
    final l10n = lookupAppLocalizations(const Locale('zh'));
    const error = CoreLinkError(
      code: 'COMMAND_ERROR',
      message:
          'chat.summary.failed:TOOLPKG_HOOK_FAILED: '
          '{"package":"com.operit.waifu","names":{"zh":"Waifu 模式"},'
          '"hook":"waifu_prompt","stage":"after_compose_system_prompt",'
          '"cause":"Chat binding is unavailable: <chat-15>"}',
    );
    final text = chatCompactionFailure(l10n, error);
    expect(chatCompactionMessage(l10n, error.message), text);
    expect(text, startsWith('压缩失败'));
    expect(text, contains('Waifu 模式'));
    expect(text, contains('com.operit.waifu'));
    expect(text, contains('系统提示词'));
    expect(text, contains('角色卡绑定'));
    expect(text, contains('waifu_prompt'));
    expect(text, contains('TOOLPKG_HOOK_FAILED'));
    expect(text, isNot(contains('功能模型分配')));
    expect(text, isNot(contains('<chat-15>')));
  });

  test('a submit hook exposes its own cause without Rust diagnostics', () {
    final l10n = lookupAppLocalizations(const Locale('zh'));
    const error = CoreLinkError(
      code: 'COMMAND_ERROR',
      message:
          'TOOLPKG_HOOK_FAILED: '
          '{"package":"example.plugin","names":null,"hook":"merge",'
          '"stage":"submit_requested","cause":"Storage failed: E42"}',
      location: CoreLinkErrorLocation(file: 'internal.rs', line: 1, column: 2),
    );
    final text = chatCompactionMessage(l10n, error.toString())!;
    expect(text, contains('example.plugin'));
    expect(text, contains('发送'));
    expect(text, contains('Storage failed: E42'));
    expect(text, isNot(contains('压缩')));
    expect(text, isNot(contains('internal.rs')));
  });

  test('connection and Core failures retain their specific cause', () {
    final l10n = lookupAppLocalizations(const Locale('zh'));
    final network = chatCompactionMessage(
      l10n,
      'chat.summary.connection:DNS lookup failed: example.invalid',
    );
    expect(network, contains('DNS lookup failed: example.invalid'));
    expect(network, contains(l10n.chatCompactionConnection));
    const error = CoreLinkError(
      code: 'MODEL_UNAVAILABLE',
      message: 'No summary model configured',
      location: CoreLinkErrorLocation(file: 'internal.rs', line: 1, column: 2),
    );
    final failure = chatCompactionFailure(l10n, error);
    expect(
      failure,
      contains('[MODEL_UNAVAILABLE] No summary model configured'),
    );
    expect(failure, isNot(contains('internal.rs')));
  });
}
