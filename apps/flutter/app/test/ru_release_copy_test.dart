import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/l10n/legacy_ru_ui.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  tearDown(() => UserPreferencesManager.appLanguage.value = AppLanguage.system);
  test('Russian copy uses editor actions, not unrelated dictionary senses', () async {
    final ru = await AppLocalizations.delegate.load(const Locale('ru'));
    expect(ru.workspaceUndo, 'Отменить');
    expect(ru.workspaceRedo, 'Повторить');
    expect(ru.settingsUsageColShare, 'Доля');
    expect(ru.deviceSpaceRelayHops(3), 'Переходов: 3');
  });
  test('composer tabs follow the selected locale without touching arbitrary content', () {
    UserPreferencesManager.appLanguage.value = AppLanguage.russian;
    expect(ruUiText('控制'), 'Управление');
    expect(ruUiText('插件'), 'Плагины');
    expect(ruUiText('我的个人笔记'), '我的个人笔记');
    UserPreferencesManager.appLanguage.value = AppLanguage.chinese;
    expect(ruUiText('控制'), '控制');
  });
}
