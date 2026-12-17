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
      const error = CoreLinkError(code: 'FAILED', message: 'chat.context.limit:1048576');
      final limit = chatCompactionMessage(l10n, error)!;
      expect(limit, contains('1048576'));
      expect(limit, contains(l10n.chatContextLimitHelp));
      expect(chatCompactionMessage(l10n, 'chat.context.limit:'), isNot(contains('1048576')));
      final empty = chatCompactionMessage(l10n, 'chat.summary.empty:OPENCODE:deepseek')!;
      expect(empty, contains('OPENCODE:deepseek'));
      expect(empty, isNot(contains('chat.summary')));
      expect(chatCompactionMessage(l10n, 'unrelated'), isNull);
      if (locale == 'zh') {
        expect(limit, contains('长按'));
        expect(limit, contains('插入总结'));
        expect(empty, contains('功能模型分配'));
      }
    });
  }
}
