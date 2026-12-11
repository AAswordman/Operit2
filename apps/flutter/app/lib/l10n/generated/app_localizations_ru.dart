// ignore: unused_import
import 'package:intl/intl.dart' as intl;
import 'app_localizations.dart';

// ignore_for_file: type=lint

/// The translations for Russian (`ru`).
class AppLocalizationsRu extends AppLocalizations {
  AppLocalizationsRu([String locale = 'ru']) : super(locale);

  @override
  String get terminalProfileSelect => 'Выберите профиль терминала';

  @override
  String get terminalProfilesUnavailable =>
      'На этом устройстве нет терминалов.';

  @override
  String get terminalImplementationNative => 'Встроенный терминал';

  @override
  String get terminalImplementationProot => 'Терминал PRoot Linux';

  @override
  String get terminalImplementationAndroidSystem => 'Терминал Android';

  @override
  String get terminalImplementationChroot => 'Chroot (root)';

  @override
  String get terminalImplementationTermux => 'Termux';

  @override
  String get terminalProfileDirectoryMode => 'Начальный каталог';

  @override
  String get terminalProfileDirectoryHome => 'Домашний каталог Termux';

  @override
  String get terminalProfileDirectoryWorkspace =>
      'Рабочая область (общее хранилище)';

  @override
  String get terminalProfileTermuxSetup =>
      'Откройте Termux и выполните pkg install --no-install-recommends python. Установите allow-external-apps = true в файле ~/.termux/termux.properties, затем выполните termux-reload-settings. В настройках Android разрешите Operit выполнять команды в Termux.';

  @override
  String get terminalImplementationQemu => 'Терминал Linux в эмуляторе QEMU';

  @override
  String get terminalImplementationArm64 => 'Эмулируемый терминал Linux ARM64';

  @override
  String get terminalImplementationSystem => 'Системный терминал';

  @override
  String get terminalImplementationBrowser =>
      'Виртуальная машина Linux в браузере';

  @override
  String get terminalInterpreterShell => 'Командная оболочка';

  @override
  String terminalBuiltinMacNative(String interpreter) {
    return 'Терминал macOS ($interpreter)';
  }

  @override
  String get settingsModelProviderAccounts => 'Аккаунты';

  @override
  String get settingsModelProviderAccountsHint =>
      'По одному ключу на аккаунт. Запросы по очереди распределяются между включёнными аккаунтами.';

  @override
  String get settingsModelPoolStopUsing => 'Не использовать этот ключ';

  @override
  String get settingsModelPoolUseToo => 'Использовать и этот ключ';

  @override
  String terminalBuiltinMacSandbox(String interpreter) {
    return 'Терминал macOS в изолированной среде ($interpreter)';
  }

  @override
  String get terminalBuiltinAndroidLinux =>
      'Терминал Bash в PRoot Linux для Android';

  @override
  String get terminalBuiltinAndroidSystem => 'Системная оболочка Android';

  @override
  String get terminalBuiltinLinux => 'Системный терминал Bash для Linux';

  @override
  String get terminalBuiltinPosix => 'Системный терминал Bash для POSIX';

  @override
  String get terminalBuiltinPrivileged =>
      'Системный терминал sh с повышенными правами';

  @override
  String get terminalBuiltinPowerShellDownload => 'Терминал PowerShell 7';

  @override
  String get terminalBuiltinPowerShell =>
      'Встроенный терминал PowerShell 7 для Windows';

  @override
  String get terminalBuiltinWindowsBash =>
      'Встроенный терминал Bash для Windows';

  @override
  String get terminalBuiltinArm64 => 'Эмулируемый терминал Linux ARM64';

  @override
  String get terminalBuiltinIosSystem => 'Системный терминал sh для iOS';

  @override
  String get terminalBuiltinOhosLinux =>
      'Эмулируемый терминал QEMU Linux для OpenHarmony';

  @override
  String get terminalBuiltinOhosSystem =>
      'Системный терминал sh для OpenHarmony';

  @override
  String get terminalBuiltinBrowser =>
      'Терминал виртуальной машины Linux в браузере';

  @override
  String get terminalProfilesTitle => 'Профили терминала';

  @override
  String get terminalProfilesDescription =>
      'Добавьте профили терминала для этого устройства и выберите профиль по умолчанию. Он используется для новых сеансов в рабочих областях и сеансов ИИ. Уже открытые сеансы сохранят свою среду.';

  @override
  String get terminalProfileAdd => 'Добавить профиль терминала';

  @override
  String get terminalProfileEdit => 'Редактировать профиль терминала';

  @override
  String get terminalProfileDelete => 'Удалить профиль терминала';

  @override
  String get terminalProfileDeleteDescription =>
      'После удаления профиля запуска система Linux и её файлы останутся на диске. Открытые сеансы продолжат работу. Если это профиль по умолчанию, сначала выберите другой.';

  @override
  String get terminalDistributionStorageTitle =>
      'Установленные дистрибутивы Linux';

  @override
  String get terminalDistributionStorageDescription =>
      'Управляйте системами Linux, загруженными на это устройство, включая системы, сохраненные после удаления их профилей терминала.';

  @override
  String get terminalDistributionStorageEmpty =>
      'Загруженных дистрибутивов Linux нет.';

  @override
  String get terminalDistributionOrphan =>
      'Система Linux без профиля терминала';

  @override
  String get terminalDistributionOpenDirectory => 'Открыть каталог системы';

  @override
  String get terminalDistributionUninstall => 'Удалить и освободить место';

  @override
  String get terminalDistributionUninstallDescription =>
      'Удалить систему Linux, её пользовательские файлы и связанные профили терминала. Перед удалением закройте все сеансы терминала.';

  @override
  String terminalDistributionLinkedProfiles(String names) {
    return 'Связанные терминальные профили: $names';
  }

  @override
  String get terminalDistributionChangeDefault =>
      'Эта система является терминалом по умолчанию. Выберите другой профиль по умолчанию перед удалением.';

  @override
  String get terminalDistributionDownloadCache => 'Кэш загрузок';

  @override
  String get terminalDistributionClearCache => 'Очистить кэш';

  @override
  String get terminalDistributionClearCacheDescription =>
      'Удалите файлы загрузки, сохраненные после неудавшейся или отмененной установки. Установленные системы сохранены. Новая установка загрузит их снова. Кэш не может быть очищен во время установки.';

  @override
  String get terminalProfileName => 'Имя профиля';

  @override
  String get terminalProfileNameRequired => 'Введите имя профиля';

  @override
  String get terminalProfileImplementation => 'Тип терминала и интерпретатор';

  @override
  String get terminalProfileRootfs => 'Каталог корневых файловых систем';

  @override
  String get terminalProfileChrootRootfsHelp =>
      'Требуется авторизация Root и абсолютный путь к доверенной корневой файловой системе Linux, содержащей /bin/bash.';

  @override
  String get terminalProfileRootfsRequired =>
      'Введите путь корневой файловой системы.';

  @override
  String get terminalProfileMounts => 'Подключённые каталоги';

  @override
  String get terminalProfileAddMount => 'Подключить каталог';

  @override
  String get terminalProfileMountSource => 'Каталог устройства';

  @override
  String get terminalProfileMountTarget => 'Каталог гостевой системы';

  @override
  String get terminalProfileMountPathRequired => 'Введите путь каталога.';

  @override
  String get terminalProfileRootfsHelp =>
      'Введите доступный абсолютный путь к извлеченной корневой файловой системе Linux, соответствующей архитектуре этого устройства, такой как Ubuntu. Android требует /bin/bash; OpenHarmony требует /bin/sh.';

  @override
  String get terminalProfileExecutable =>
      'Путь к исполняемому файлу интерпретатора';

  @override
  String get terminalProfileArguments => 'Аргументы запуска (JSON массив)';

  @override
  String get terminalProfileArgumentsHelp =>
      'Например [\"--login\"]. Аргументы предшествуют управляемым аргументам интерактивной оболочки. Введите исполняемый путь при указании вариантов запуска. PowerShell 5 и 7 могут быть добавлены в виде отдельных профилей.';

  @override
  String get terminalProfileArgumentsError =>
      'Введите массив строк в формате JSON, например [\"--login\"]';

  @override
  String get terminalProfileNoOptions =>
      'Этот терминал управляется платформой и может быть выбран по умолчанию.У хоста нет дополнительных вариантов запуска.';

  @override
  String get chatPromoteToRoot => 'Сделать основным чатом';

  @override
  String get workspaceUnsavedChangesTitle => 'Несохранённые изменения';

  @override
  String get workspaceUnsavedChangesMessage =>
      'Сохраните изменения перед закрытием этого файла?';

  @override
  String get workspaceDiscardChanges => 'Отменить изменения';

  @override
  String get askOperitHint => 'Спросить Operit';

  @override
  String get aiChat => 'Чат с ИИ';

  @override
  String get fullscreenInput => 'Открыть поле ввода на весь экран';

  @override
  String get noticeExpand => 'Развернуть';

  @override
  String get noticeCollapse => 'Свернуть';

  @override
  String get expandInput => 'Развернуть поле ввода';

  @override
  String get collapseInput => 'Свернуть поле ввода';

  @override
  String get settings => 'Настройки';

  @override
  String get packageManager => 'Управление пакетами';

  @override
  String get market => 'Каталог';

  @override
  String get addAttachment => 'Добавить вложение';

  @override
  String get attachmentPhoto => 'Фото';

  @override
  String get attachmentCamera => 'Камера';

  @override
  String get attachmentFile => 'Файл';

  @override
  String get attachmentScreenContent => 'Содержимое экрана';

  @override
  String get attachmentNotifications => 'Текущие уведомления';

  @override
  String get attachmentLocation => 'Текущее местоположение';

  @override
  String get attachmentPackage => 'Пакет';

  @override
  String get attachmentPackageSelectTitle => 'Выберите пакет';

  @override
  String get attachmentPackageEmpty => 'Нет доступных пакетов';

  @override
  String get attachmentPackageSearchPlaceholder =>
      'Название или описание пакета';

  @override
  String get attachmentPackageSearchEmpty => 'Совпадений нет';

  @override
  String get attachmentPackageKindPackage => 'Пакет';

  @override
  String get attachmentPackageKindSkill => 'Навык';

  @override
  String get attachmentPackageKindMcp => 'MCP';

  @override
  String get attachmentCameraUnavailable =>
      'Съёмка с камеры недоступна в клиенте Flutter';

  @override
  String get clearSearch => 'Очистить поиск';

  @override
  String chatPendingQueueTitle(int count) {
    return 'Сообщения в очереди ($count)';
  }

  @override
  String get chatQueueAddMessage => 'Добавить сообщение в очередь';

  @override
  String get chatQueueAdded => 'Добавлено в очередь';

  @override
  String get chatSendOptions => 'Выберите способ отправки';

  @override
  String get chatQueueAddMessageDescription =>
      'Отправить после окончания текущего ответа (по умолчанию)';

  @override
  String get chatGuideCurrentTurn => 'Уточнить текущую задачу';

  @override
  String get chatGuideCurrentTurnDescription =>
      'Учесть в следующем запросе к модели без прерывания текущего ответа';

  @override
  String get chatInterruptAndSend => 'Прервать и отправить';

  @override
  String get chatInterruptAndSendDescription =>
      'Остановить текущий ответ и отправить сообщение сразу';

  @override
  String get chatGuidanceAccepted =>
      'Уточнение будет учтено в следующем запросе к модели';

  @override
  String get chatGuidanceTextOnly =>
      'Уточнение должно содержать только текст. Уберите вложения и отмените ответ на сообщение.';

  @override
  String get chatQueueWithdrawToEditor => 'Вернуть в поле ввода';

  @override
  String get chatPleaseCreateNewChat => 'Создайте чат';

  @override
  String get cancel => 'Отмена';

  @override
  String get send => 'Отправить';

  @override
  String get model => 'Модель';

  @override
  String get processingInput => 'Обработка ввода…';

  @override
  String get processingMessage => 'Обработка сообщения…';

  @override
  String get connectingAiService => 'Подключение к сервису ИИ…';

  @override
  String get receivingAiResponse => 'Получение ответа от ИИ…';

  @override
  String get receivingToolResultAiResponse =>
      'Получение ответа ИИ после работы инструмента…';

  @override
  String get summarizingMemories => 'Сводка сохранённой памяти…';

  @override
  String get summaryGenerating => 'Подготовка сводки…';

  @override
  String get summaryStageCore => 'Подготовка сводки по основной задаче…';

  @override
  String get summaryStageConstraints =>
      'Уточнение запросов пользователя и ограничений…';

  @override
  String get summaryStageFiles => 'Обзор основных файлов и кода…';

  @override
  String get summaryStageErrors => 'Обзор ошибок и исправлений…';

  @override
  String get summaryStageInteraction => 'Краткое описание диалога и контекста…';

  @override
  String get summaryStageNext => 'Описание следующих шагов…';

  @override
  String get summaryStageFormatting => 'Оформление сводки…';

  @override
  String get chatCompressingHistory => 'Сжатие истории чата…';

  @override
  String get executingPlan => 'Выполнение плана…';

  @override
  String executingTool(String toolName) {
    return 'Запуск инструмента: $toolName';
  }

  @override
  String processingToolResult(String toolName) {
    return 'Обработка результата инструмента: $toolName';
  }

  @override
  String get statusWarningAiErrorSummary => 'ИИ допустил ошибку';

  @override
  String get statusWarningAiErrorDetailTitle => 'Причина ошибки';

  @override
  String get toolRunning => 'Инструмент выполняется…';

  @override
  String toolRunningWithName(String toolName) {
    return '$toolName: выполняется…';
  }

  @override
  String toolStatusWithName(String toolName, String message) {
    return '$toolName: $message';
  }

  @override
  String get close => 'Закрыть';

  @override
  String get windowMinimize => 'Свернуть';

  @override
  String get windowMaximizeRestore => 'Развернуть или восстановить';

  @override
  String get workspaceCloseOtherTabs => 'Закрыть другие вкладки';

  @override
  String get workspaceDockDropTarget => 'Перетащите в рабочую область';

  @override
  String get workspaceOpenWith => 'Открыть с помощью';

  @override
  String get workspaceBuiltInPreview => 'Встроенный предпросмотр';

  @override
  String get workspacePluginUnsavedChanges =>
      'Сначала сохраните в редакторе или отбросьте несохраненные изменения.';

  @override
  String get workspaceCloseTabsToRight => 'Закрыть вкладки справа';

  @override
  String get workspaceCloseAllTabs => 'Закрыть все вкладки';

  @override
  String get commonExpand => 'Развернуть';

  @override
  String get commonCollapse => 'Свернуть';

  @override
  String get create => 'Создать';

  @override
  String get save => 'Сохранить';

  @override
  String get delete => 'Удалить';

  @override
  String get search => 'Поиск';

  @override
  String get loading => 'Загрузка…';

  @override
  String get toolApprovalTitle => 'Запрос разрешения на вызов инструмента';

  @override
  String get toolApprovalToolLabel => 'Инструмент';

  @override
  String get toolApprovalActionLabel => 'Действие';

  @override
  String get toolApprovalDeny => 'Отклонить';

  @override
  String get toolApprovalAllowOnce => 'Разрешить один раз';

  @override
  String get toolApprovalAlwaysAllow => 'Разрешить до конца сеанса';

  @override
  String get renameConversationTitle => 'Изменить название';

  @override
  String get newTitleLabel => 'Новое название';

  @override
  String get deleteConversationTitle => 'Удалить чат?';

  @override
  String deleteConversationMessage(String title) {
    return 'Удалить «$title»?';
  }

  @override
  String get chatHistory => 'История чата';

  @override
  String get editTitle => 'Изменить название';

  @override
  String get moveUp => 'Переместить выше';

  @override
  String get moveDown => 'Переместить ниже';

  @override
  String get pin => 'Закрепить';

  @override
  String get unpin => 'Открепить';

  @override
  String get lock => 'Заблокировать';

  @override
  String get unlock => 'Разблокировать';

  @override
  String get chatLockedCannotDelete =>
      'Этот чат заблокирован. Сначала разблокируйте его, чтобы удалить.';

  @override
  String get messageLocatorTitle => 'Переход к сообщению';

  @override
  String messageLocatorCurrent(int current, int total) {
    return '$current из $total';
  }

  @override
  String get messageLocatorSearchHint => 'Поиск по тексту сообщений';

  @override
  String get messageLocatorInstruction =>
      'Прокрутите список или найдите сообщение, чтобы перейти к нему.';

  @override
  String messageLocatorResultCount(int count) {
    return 'Найдено: $count';
  }

  @override
  String get messageLocatorSearchMessages => 'Поиск сообщений';

  @override
  String get messageLocatorViewFavorites => 'Открыть избранное';

  @override
  String get messageLocatorAll => 'Все';

  @override
  String get messageLocatorFavorites => 'Избранное';

  @override
  String get messageLocatorNoFavorites => 'В избранном пока нет сообщений';

  @override
  String get messageLocatorLoadFailed =>
      'Не удалось загрузить сообщения. Повторите попытку.';

  @override
  String messageTransformFailed(String error) {
    return 'Не удалось отобразить сообщение: $error';
  }

  @override
  String get messageLocatorFavoriteFailed =>
      'Не удалось обновить избранное. Повторите попытку.';

  @override
  String get messageLocatorAddFavorite => 'Добавить в избранное';

  @override
  String get messageLocatorRemoveFavorite => 'Убрать из избранного';

  @override
  String get messageLocatorNoMatches => 'Подходящих сообщений нет';

  @override
  String get messageSenderUser => 'Пользователь';

  @override
  String get messageSenderSummary => 'Сводка';

  @override
  String get historyDialogSummary => 'Сводка истории чата';

  @override
  String get confirmDeleteSummary => 'Удалить сводку';

  @override
  String get confirmDeleteSummaryMessage => 'Удалить эту сводку?';

  @override
  String get messageSenderSystem => 'Система';

  @override
  String get messageSenderThinking => 'Размышление';

  @override
  String get thinkingProcess => 'Ход рассуждений';

  @override
  String thinkingToolsGroupTitleWithCount(int count) {
    return 'Рассуждения и вызовы инструментов ($count)';
  }

  @override
  String toolsGroupTitleWithCount(int count) {
    return 'Вызовы инструментов ($count)';
  }

  @override
  String get searchGroupTitle => 'Поиск';

  @override
  String get searchSources => 'Источники поиска';

  @override
  String get thinkingSearchGroupTitle => 'Рассуждения и поиск';

  @override
  String thinkingSearchToolsGroupTitleWithCount(int count) {
    return 'Рассуждения, поиск и вызовы инструментов ($count)';
  }

  @override
  String get messageSenderOther => 'Другое';

  @override
  String get hiddenUserMessage => 'Скрытое сообщение пользователя';

  @override
  String get autoTriggeredUserMessage => 'АВТО';

  @override
  String get workspaceSetupTitle => 'Настроить рабочую область';

  @override
  String get workspaceSetupSubtitle =>
      'Отдельное пространство для файлов ваших ИИ-проектов';

  @override
  String get workspaceCreateTitle => 'Создать рабочую область';

  @override
  String get workspaceCreateDescription => 'Создать рабочую область с именем';

  @override
  String get workspaceNameLabel => 'Название рабочей области';

  @override
  String get workspaceNameHint => 'Введите название рабочей области';

  @override
  String get workspaceBindExistingTitle => 'Выбрать рабочую область';

  @override
  String get workspacePickLocalFolder => 'Выбрать папку на этом устройстве';

  @override
  String get workspaceBindExistingDescription =>
      'Привязать существующую рабочую область';

  @override
  String get workspaceAddFolderTitle => 'Добавить папку';

  @override
  String get workspaceAddFolderDescription =>
      'Подключить к текущей рабочей области ещё одну папку';

  @override
  String get workspaceProjectTypeDialogTitle => 'Выберите тип проекта';

  @override
  String get workspaceProjectTypeDialogDescription =>
      'Выберите шаблон новой рабочей области';

  @override
  String get workspaceUnbindTitle => 'Отвязать проект от чата';

  @override
  String get workspaceUnbindDescription =>
      'Отвязать чат, не удаляя файлы проекта';

  @override
  String get workspaceUnbindConfirmation =>
      'Отвязать рабочую область от этого чата? Область и файлы сохранятся, остальные чаты не изменятся. Позже её можно привязать снова.';

  @override
  String get workspaceUnbindFailed =>
      'Не удалось отвязать рабочую область. Повторите попытку.';

  @override
  String get workspaceUnbindChanged =>
      'Чат или рабочая область изменились. Отмените действие и попробуйте ещё раз.';

  @override
  String get workspaceBindDialogTitle => 'Выбрать существующую область';

  @override
  String get workspacePathLabel => 'Выбранная рабочая область';

  @override
  String get workspaceEnvLabel => 'Среда рабочей области';

  @override
  String get optionalHint => 'Необязательно';

  @override
  String get workspacePathRequired => 'Выберите папку рабочей области';

  @override
  String get bind => 'Привязать';

  @override
  String get workspaceProjectBlankTitle => 'Пустая рабочая область';

  @override
  String get workspaceProjectBlankDescription =>
      'Создать пустую папку проекта без файлов шаблона';

  @override
  String get workspaceProjectOfficeTitle => 'Офисные документы';

  @override
  String get workspaceProjectOfficeDescription =>
      'Для редактирования документов, обработки файлов и общих офисных задач';

  @override
  String get workspaceProjectWebTitle => 'Веб-проект';

  @override
  String get workspaceProjectWebDescription =>
      'Для веб-разработки с HTML/CSS/JavaScript и автоматическим локальным сервером';

  @override
  String get workspaceProjectAndroidTitle => 'Android проект';

  @override
  String get workspaceProjectAndroidDescription =>
      'Для Android-инженерии с общими ярлыками задач Gradle';

  @override
  String get workspaceProjectFlutterTitle => 'Flutter Проект';

  @override
  String get workspaceProjectFlutterDescription =>
      'Для Flutter кроссплатформенной разработки со стабильным шаблоном приложения и общими командами';

  @override
  String get workspaceProjectNodeTitle => 'Проект Node.js';

  @override
  String get workspaceProjectNodeDescription =>
      'Для разработки бэкэнда Node.js с ярлыками команд npm';

  @override
  String get workspaceProjectTypeScriptTitle => 'Проект TypeScript';

  @override
  String get workspaceProjectTypeScriptDescription =>
      'TypeScript + pnpm с безопасной разработкой типа и часами tsc';

  @override
  String get workspaceProjectPythonTitle => 'Проект Python';

  @override
  String get workspaceProjectPythonDescription =>
      'Для разработки Python с pip и HTTP-сервером';

  @override
  String get workspaceProjectJavaTitle => 'Проект Java';

  @override
  String get workspaceProjectJavaDescription =>
      'Для разработки Java с помощью Gradle и Maven builds';

  @override
  String get workspaceProjectGoTitle => 'Проект Go';

  @override
  String get workspaceProjectGoDescription =>
      'Для разработки Go с помощью Go Mod и сборки команд';

  @override
  String get version => 'Версия';

  @override
  String get author => 'Автор';

  @override
  String get entry => 'Точка входа';

  @override
  String get source => 'Источник';

  @override
  String get category => 'Категория';

  @override
  String get defaultStatus => 'Состояние по умолчанию';

  @override
  String get builtIn => 'Встроенный';

  @override
  String get external => 'Внешний';

  @override
  String get enabledByDefault => 'Включено по умолчанию';

  @override
  String get disabledByDefault => 'Отключено по умолчанию';

  @override
  String get toolPkgResources => 'Ресурсы ToolPkg';

  @override
  String resourcesCount(int count) {
    return 'Ресурсов: $count';
  }

  @override
  String uiModulesCount(int count) {
    return 'Модулей интерфейса: $count';
  }

  @override
  String navigationEntriesCount(int count) {
    return 'Пунктов навигации: $count';
  }

  @override
  String desktopWidgetsCount(int count) {
    return 'Виджетов рабочего стола: $count';
  }

  @override
  String workflowTemplatesCount(int count) {
    return 'Шаблонов сценариев: $count';
  }

  @override
  String workspaceTemplatesCount(int count) {
    return 'Шаблонов рабочих областей: $count';
  }

  @override
  String get pluginConfiguration => 'Настройки плагина';

  @override
  String get subpackages => 'Подпакеты';

  @override
  String get toolPkgNoSubpackages => 'В этом ToolPkg нет подпакетов';

  @override
  String subpackageToolCount(String packageName, int count) {
    return '$packageName · Инструментов: $count';
  }

  @override
  String get workflowTemplates => 'Шаблоны сценариев';

  @override
  String get workspaceTemplates => 'Шаблоны рабочих областей';

  @override
  String get disable => 'Отключить';

  @override
  String get enable => 'Включить';

  @override
  String get environmentVariables => 'Переменные окружения';

  @override
  String get packageConfigureEnvironmentVariables =>
      'Настроить переменные окружения';

  @override
  String get packageNoEnvironmentVariables =>
      'Включённые наборы инструментов не используют переменные окружения.';

  @override
  String get packageEnvironmentOptional => 'Необязательно';

  @override
  String get packageEnvironmentInputRequired =>
      'Введите значение (обязательно)';

  @override
  String get packageEnvironmentInputOptional =>
      'Введите значение (необязательно)';

  @override
  String packageEnvironmentDefault(String value) {
    return 'По умолчанию: $value';
  }

  @override
  String get required => 'Обязательно';

  @override
  String get states => 'Состояния';

  @override
  String stateToolSummary(String condition, int toolCount, int excludeCount) {
    return '$condition · Инструментов: $toolCount · Исключено: $excludeCount';
  }

  @override
  String get inherit => 'Наследовать';

  @override
  String get tools => 'Инструменты';

  @override
  String get packageNoTools => 'В этом пакете не указано никаких инструментов';

  @override
  String get permissionsTitle => 'Разрешения';

  @override
  String get clear => 'Очистить';

  @override
  String get noPermissionRecords => 'Записей разрешений пока нет';

  @override
  String get allow => 'Разрешить';

  @override
  String get deny => 'Отклонить';

  @override
  String get camera => 'Камера';

  @override
  String get microphone => 'Микрофон';

  @override
  String get protectedMedia => 'Защищённый медиаконтент';

  @override
  String get midiDevice => 'MIDI-устройство';

  @override
  String get browserPermissionRequestTitle => 'Сайт запрашивает разрешение';

  @override
  String chatSpeechInputFailed(Object error) {
    return 'Ошибка голосового ввода: $error';
  }

  @override
  String get chatSpeechInputConfigurationRequired =>
      'Для голосового ввода выберите профиль распознавания речи в разделе «Настройки → Модели и ИИ».';

  @override
  String get chatSpeechNoTextRecognized => 'Речь не распознана.';

  @override
  String get chatVoiceListening => 'Слушаю…';

  @override
  String get chatVoiceStopListening => 'Остановить запись';

  @override
  String get chatVoiceThinking => 'размышляет';

  @override
  String get history => 'История';

  @override
  String get bookmarks => 'Закладки';

  @override
  String get downloads => 'Загрузки';

  @override
  String get browserDownloadsAll => 'Все';

  @override
  String get browserDownloadStorageHint =>
      'Файлы хранятся в папке загрузок на устройстве с браузером. При открытии файл сначала копируется в текущую рабочую область. Его также можно сохранить туда вручную.';

  @override
  String get browserDownloadWorkspaceTarget =>
      'Сохранить в этой рабочей области:';

  @override
  String get browserDownloadSaveToWorkspace => 'Сохранить в рабочую область';

  @override
  String get browserDownloadInterrupted => 'Загрузка прервана · Скачать снова';

  @override
  String get scripts => 'Скрипты';

  @override
  String get zoom => 'Масштаб';

  @override
  String get zoomIn => 'Увеличить';

  @override
  String get zoomOut => 'Уменьшить';

  @override
  String get desktopMode => 'Версия для компьютера';

  @override
  String get clearLocalStorage => 'Очистить локальное хранилище';

  @override
  String get searchHistory => 'Поиск по истории';

  @override
  String get noDownloadTasks => 'Загрузок пока нет';

  @override
  String get openFile => 'Открыть файл';

  @override
  String get openInOtherApp => 'Открыть в другом приложении';

  @override
  String get workspaceFileOpening => 'Открытие файла…';

  @override
  String get workspaceFileOpenTimedOut =>
      'Время открытия файла истекло. Повторите попытку.';

  @override
  String get openLocation => 'Открыть папку';

  @override
  String get retry => 'Повторить';

  @override
  String get removeRecord => 'Удалить запись';

  @override
  String get pending => 'В очереди';

  @override
  String get completed => 'Завершено';

  @override
  String get failed => 'Ошибка';

  @override
  String get back => 'Назад';

  @override
  String get forward => 'Вперёд';

  @override
  String get stop => 'Остановить';

  @override
  String get refresh => 'Обновить';

  @override
  String get home => 'На главную';

  @override
  String get newTab => 'Новая вкладка';

  @override
  String get openExternalApplication => 'Открыть стороннее приложение';

  @override
  String get browserExternalNavigationFailed =>
      'Невозможно открыть ссылку. Не установлено совместимое приложение, ссылка недействительна или система отклонила запрос.';

  @override
  String get open => 'Открыть';

  @override
  String get ok => 'ОК';

  @override
  String get webPage => 'Веб-страница';

  @override
  String get tabs => 'Вкладки';

  @override
  String get noBookmarks => 'Закладок пока нет';

  @override
  String get removeBookmark => 'Удалить закладку';

  @override
  String get addBookmark => 'Добавить закладку';

  @override
  String get menu => 'Меню';

  @override
  String get siteData => 'Данные сайта';

  @override
  String get clearAllWebViewCookies => 'Удалить все файлы cookie WebView';

  @override
  String get clearCookies => 'Очистить cookie';

  @override
  String get noData => 'Нет данных';

  @override
  String get local => 'Локально';

  @override
  String get pageLoadFailed => 'Не удалось загрузить страницу';

  @override
  String get pause => 'Приостановить';

  @override
  String get resume => 'Продолжить';

  @override
  String get paused => 'Приостановлено';

  @override
  String get cancelled => 'Отменено';

  @override
  String get downloading => 'Скачивание…';

  @override
  String savedTo(String path) {
    return 'Сохранено в $path';
  }

  @override
  String get sslCertificateError => 'Ошибка сертификата SSL';

  @override
  String get edit => 'Изменить';

  @override
  String get files => 'Файлы';

  @override
  String get terminal => 'Терминал';

  @override
  String get browser => 'Браузер';

  @override
  String get filePreview => 'Предпросмотр файла';

  @override
  String get workspaceBoundTitle => 'Привязанная рабочая область';

  @override
  String get selectFile => 'Выбрать файл';

  @override
  String get selectFileDescription =>
      'Выберите файл проекта, чтобы открыть его, отредактировать или отправить ИИ.';

  @override
  String get openTerminal => 'Открыть терминал';

  @override
  String get openTerminalDescription =>
      'Перейти в командную строку текущей рабочей области';

  @override
  String get openBrowser => 'Открыть браузер';

  @override
  String get openBrowserDescription =>
      'Открыть браузер для работы с веб-страницами и предпросмотра проекта';

  @override
  String get noWorkspaceBound => 'К этому чату не привязана рабочая область.';

  @override
  String get terminalSessionPlaceholder =>
      'Здесь появится терминал рабочей области.';

  @override
  String get emptyFolder => 'Папка пуста';

  @override
  String get imagePreview => 'Просмотр изображения';

  @override
  String get audioPreview => 'Прослушивание аудио';

  @override
  String get videoPreview => 'Просмотр видео';

  @override
  String get pdfPreview => 'Просмотр PDF';

  @override
  String get wordPreview => 'Просмотр документа Word';

  @override
  String get spreadsheetPreview => 'Просмотр таблицы';

  @override
  String get presentationPreview => 'Просмотр презентации';

  @override
  String get webPagePreview => 'Просмотр веб-страницы';

  @override
  String get markdownPreview => 'Просмотр Markdown';

  @override
  String get textPreview => 'Просмотр текста';

  @override
  String get file => 'Файл';

  @override
  String get unsupportedReadOnlyPreview =>
      'Этот файл не является встроенным типом предварительного просмотра только для чтения.';

  @override
  String get cannotPreview => 'Не может быть preview';

  @override
  String get openProjectInFullBrowser => 'Открытый проект в полном браузере';

  @override
  String get openInBrowser => 'Открыто в браузере';

  @override
  String get emptySpreadsheet => 'Электронная таблица пуста';

  @override
  String get settingsCategoryModelTitle => 'Модели и AI';

  @override
  String get settingsCategoryModelSubtitle => 'Модели, ключи, контекст';

  @override
  String get settingsCategoryModelDescription =>
      'Настройте модельные связи, выберите модель чата и управляйте мышлением, контекстом и мультимодальными способностями.';

  @override
  String get settingsCategoryLocalModelsTitle => 'Местные модели';

  @override
  String get settingsCategoryLocalModelsSubtitle =>
      'LLM, скачивание, STT / TTS';

  @override
  String get settingsCategoryLocalModelsDescription =>
      'Управление локальными моделями и выводными двигателями, установленными по требованию.';

  @override
  String get settingsCategoryToolsTitle => 'Инструменты и разрешения';

  @override
  String get settingsCategoryToolsSubtitle =>
      'Возможности ИИ, авторизация системы, расширения';

  @override
  String get settingsCategoryToolsDescription =>
      'Установите AI только для чтения, чтения-записи или полного доступа и просмотрите текущий статус авторизации системы устройства.';

  @override
  String get settingsCategoryWorkspaceTitle => 'Рабочее пространство и браузер';

  @override
  String get settingsCategoryWorkspaceSubtitle => 'Файлы, терминал, браузер';

  @override
  String get settingsCategoryWorkspaceDescription =>
      'Управляйте рабочими пространствами по умолчанию, терминальными сессиями, режимом браузера, скриптами и веб-автоматизацией.';

  @override
  String get settingsCategoryGlobalBehaviorTitle =>
      'Глобальные установки поведения';

  @override
  String get settingsCategoryGlobalBehaviorSubtitle =>
      'Язык приложений, макет чата и ввод';

  @override
  String get settingsCategoryGlobalBehaviorDescription =>
      'Выберите язык приложения и настройте макет чата в масштабе приложения, поведение ввода и взаимодействия.';

  @override
  String get settingsCategoryAppearanceTitle => 'Внешний вид и взаимодействие';

  @override
  String get settingsCategoryAppearanceSubtitle =>
      'Тема, пузыри и взаимодействие';

  @override
  String get settingsCategoryAppearanceDescription =>
      'Настройте глобальную тему, фоновые медиа, пузыри сообщений и взаимодействие в чате.';

  @override
  String get settingsCategoryDataTitle => 'Данные и резервное копирование';

  @override
  String get settingsCategoryDataSubtitle =>
      'Резервное копирование, восстановление, хранение';

  @override
  String get settingsCategoryDataDescription =>
      'Резервное копирование и восстановление чатов, данных плагинов и настроек модели, а также управление хранением.';

  @override
  String get settingsUsageReportTitle => 'Отчет об использовании Token';

  @override
  String get settingsUsageReportSubtitle =>
      'Использование модели, кэш и стоимость';

  @override
  String get settingsCategoryAccessLinksTitle => 'Пространство устройств';

  @override
  String get settingsCategoryAccessLinksSubtitle =>
      'Подключайтесь, синхронизируйтесь, сотрудничайте';

  @override
  String get settingsCategoryAccessLinksDescription =>
      'Управляйте пространством этого устройства, подключайте устройства и делитесь данными и маршрутами.';

  @override
  String get settingsCategoryGroupAssistant => 'ИИ и создание';

  @override
  String get settingsCategoryGroupWorkspace =>
      'Рабочее пространство и автоматизация';

  @override
  String get settingsCategoryGroupExperience => 'Дисплей и взаимодействие';

  @override
  String get settingsCategoryGroupSystem => 'Данные и система';

  @override
  String get settingsGlobalBehaviorChatInputSection => 'Ввод сообщений';

  @override
  String get settingsGlobalBehaviorChatLayoutSection =>
      'Расположение элементов чата';

  @override
  String get settingsGlobalBehaviorChatScrollNavigatorOnLeft =>
      'Навигатор сообщений слева';

  @override
  String get settingsGlobalBehaviorChatScrollNavigatorOnLeftDescription =>
      'Переместить навигатор сообщений с правой стороны чата на левую.';

  @override
  String get settingsGlobalBehaviorEnterSendsMessage => 'Отправлять по Enter';

  @override
  String get settingsGlobalBehaviorEnterSendsMessageDescription =>
      'Если отключено, Enter вставляет новую строку. Ctrl+Enter и Enter в расширенном редакторе всегда вставляют новую строку.';

  @override
  String get settingsGlobalBehaviorLongPastedTextAsAttachment =>
      'Вкладывать длинный текст как файл';

  @override
  String get settingsGlobalBehaviorLongPastedTextThreshold =>
      'Порог длины текста';

  @override
  String settingsGlobalBehaviorLongPastedTextThresholdValue(int count) {
    return '$count симв.';
  }

  @override
  String get settingsComingSoon =>
      'Эта область будет продолжать подключать существующие возможности выполнения. Сначала завершаются настройки модели и инструмента.';

  @override
  String get settingsAdvanced => 'Расширенные настройки';

  @override
  String get settingsActive => 'Активна';

  @override
  String get settingsActivate => 'Активировать';

  @override
  String get settingsModelCurrentSection => 'Текущая модель чата';

  @override
  String get settingsModelCurrentChatModel => 'В чате используется';

  @override
  String get settingsModelCurrentActive => 'Активна';

  @override
  String get settingsModelMultimodalBadge => 'Мультимодальная';

  @override
  String get settingsModelNoModels => 'Моделей пока нет';

  @override
  String settingsModelProviderModelCount(int count) {
    return 'Моделей: $count';
  }

  @override
  String get settingsModelSetCurrentActive => 'Сделать активной';

  @override
  String get settingsChatStreamOutput => 'Потоковый вывод';

  @override
  String get settingsChatStreamOutputDescription =>
      'Показывать ответ по мере генерации.';

  @override
  String get settingsModelProfilesSection => 'Профили моделей';

  @override
  String get settingsModelFunctionFollowChat => 'Как в чате';

  @override
  String get settingsModelFunctionFollowChatAll => 'Для всех как в чате';

  @override
  String get settingsModelFunctionFollowChatHint =>
      'Автоматически использовать текущую модель чата';

  @override
  String get settingsModelFunctionGroupBackground => 'Фоновые задачи';

  @override
  String get settingsModelFunctionGroupMain => 'Основная модель чата';

  @override
  String get settingsModelFunctionGroupMultimodal =>
      'Распознавание изображений, звука и видео';

  @override
  String get settingsModelFunctionMappingsSection =>
      'Модели для отдельных функций';

  @override
  String get settingsModelFunctionMappingsDescription =>
      'Выберите модели для чата, сводок, памяти и других задач.';

  @override
  String get settingsModelFunctionMappingsReset => 'Сбросить всё';

  @override
  String get settingsModelFunctionMappingsChange => 'Изменить';

  @override
  String settingsModelFunctionMappingsSelect(String name) {
    return 'Выберите модель: $name';
  }

  @override
  String settingsModelFunctionMappingsCurrent(
    String configName,
    String modelName,
  ) {
    return '$configName · $modelName';
  }

  @override
  String settingsModelFunctionMappingsMissing(
    String providerId,
    String modelId,
  ) {
    return 'Связанной модели не существует: $providerId · $modelId';
  }

  @override
  String settingsModelDeleteBlocked(String functions) {
    return 'Эта модель используется этими функциями. Сначала измените их модельные назначения: $functions';
  }

  @override
  String settingsModelDeleteProviderBlocked(String functions) {
    return 'Модели под этим провайдером используются этими функциями. Сначала измените их модельные назначения: $functions';
  }

  @override
  String settingsModelDeleteProviderConfirm(String name, int count) {
    return 'Удалить провайдера «$name»? Это также удалит его модели $count.';
  }

  @override
  String get settingsModelDeleteProviderConfirmAction => 'Удалить провайдера';

  @override
  String get settingsTtsDeleteProvider => 'Удалить провайдера TTS';

  @override
  String settingsTtsDeleteProviderConfirm(String name, int count) {
    return 'Удалить TTS-провайдера «$name» и его $count голосовые конфигурации?';
  }

  @override
  String settingsTtsDeleteProviderFailed(String error) {
    return 'Не удалось удалить провайдера TTS: $error';
  }

  @override
  String get settingsTtsCurrentConfigCannotDelete =>
      'Конфигурация TTS, используемая в настоящее время, не может быть удалена.';

  @override
  String get settingsModelChatAutoGlmWarning =>
      'AutoGLM не может использоваться в качестве основной модели чата. Чат и управление пользовательским интерфейсом используют отдельные назначения моделей; выберите другую большую модель.';

  @override
  String get settingsModelFunctionChat => 'Чат';

  @override
  String get settingsModelFunctionChatDescription =>
      'Модель для ответов в чате.';

  @override
  String get settingsModelFunctionSummary => 'Сводки';

  @override
  String get settingsModelFunctionSummaryDescription =>
      'Модель для автоматического сокращения длинного контекста.';

  @override
  String get settingsModelFunctionTitleGeneration => 'Название чата';

  @override
  String get settingsModelFunctionTitleGenerationDescription =>
      'Создаёт название чата по первому сообщению и вложениям.';

  @override
  String get settingsModelFunctionMemory => 'Память';

  @override
  String get settingsModelFunctionMemoryDescription =>
      'Извлекает, упорядочивает и обновляет воспоминания.';

  @override
  String get settingsModelFunctionUiController => 'Управление интерфейсом';

  @override
  String get settingsModelFunctionUiControllerDescription =>
      'Модель для управления интерфейсом и планирования простых действий.';

  @override
  String get settingsModelFunctionTranslation => 'Перевод';

  @override
  String get settingsModelFunctionTranslationDescription =>
      'Переводит текст и локализованное содержимое.';

  @override
  String get settingsModelFunctionGrep => 'Поиск по тексту';

  @override
  String get settingsModelFunctionGrepDescription =>
      'Фильтрует результаты поиска и определяет совпадения.';

  @override
  String get settingsModelFunctionRoleResponsePlanner =>
      'Порядок ответов в группе';

  @override
  String get settingsModelFunctionRoleResponsePlannerDescription =>
      'Определяет, кто и в какой последовательности отвечает в групповом чате.';

  @override
  String get settingsModelFunctionImageRecognition =>
      'Распознавание изображений';

  @override
  String get settingsModelFunctionImageRecognitionDescription =>
      'Анализирует изображения и извлекает их содержимое.';

  @override
  String get settingsModelFunctionAudioRecognition => 'Распознавание аудио';

  @override
  String get settingsModelFunctionAudioRecognitionDescription =>
      'Анализирует аудио и извлекает его содержимое.';

  @override
  String get settingsModelFunctionVideoRecognition => 'Распознавание видео';

  @override
  String get settingsModelFunctionVideoRecognitionDescription =>
      'Анализирует видео и извлекает его содержимое.';

  @override
  String get settingsModelFunctionImageUnsupported =>
      'В выбранном профиле отключена прямая передача изображений.';

  @override
  String get settingsModelFunctionAudioUnsupported =>
      'В выбранном профиле отключена прямая передача аудио.';

  @override
  String get settingsModelFunctionVideoUnsupported =>
      'В выбранном профиле отключена прямая передача видео.';

  @override
  String get settingsModelCreateProfile => 'Новый профиль модели';

  @override
  String get settingsModelEditProfile => 'Изменить профиль модели';

  @override
  String get settingsModelProfileName => 'Название профиля';

  @override
  String get settingsModelApiEndpoint => 'Адрес API';

  @override
  String get settingsModelModelNames => 'Названия моделей';

  @override
  String get settingsModelApiKey => 'Ключ API';

  @override
  String get settingsModelShowApiKey => 'Показать ключ API';

  @override
  String get settingsModelHideApiKey => 'Скрыть ключ API';

  @override
  String get settingsModelCodexLogin => 'Вход через ChatGPT';

  @override
  String get settingsModelCodexLoginTitle => 'Войти в ChatGPT для Codex';

  @override
  String get settingsModelCodexLoginDescription =>
      'OpenAI Codex использует вход через подписку ChatGPT вместо ключа API.';

  @override
  String settingsModelCodexSignedIn(String account) {
    return 'Вы вошли как $account';
  }

  @override
  String get settingsModelCodexSignedOut => 'Вход в ChatGPT не выполнен';

  @override
  String get settingsModelCodexBrowser => 'Войти через браузер';

  @override
  String get settingsModelCodexDevice => 'Код устройства';

  @override
  String get settingsModelCodexWaiting => 'Ожидание авторизации ChatGPT…';

  @override
  String get settingsModelCodexDeviceInstructions =>
      'Введите этот код на открывшейся странице и вернитесь в Operit.';

  @override
  String get settingsModelCodexOpenPage => 'Открыть страницу подтверждения';

  @override
  String get settingsModelCodexLogout => 'Выйти';

  @override
  String settingsModelCodexLoginFailed(String error) {
    return 'Не удалось войти в ChatGPT: $error';
  }

  @override
  String settingsModelApiKeyPoolCount(int count) {
    return 'Ключей: $count';
  }

  @override
  String get settingsModelAddApiKey => 'Добавить ключ';

  @override
  String get settingsModelEditApiKey => 'Изменить ключ';

  @override
  String get settingsModelApiKeyName => 'Название ключа';

  @override
  String get settingsModelApiKeyEnabled => 'Включить ключ';

  @override
  String get settingsModelPoolPaste => 'По одному ключу на строку';

  @override
  String get settingsModelPoolNoEligible =>
      'Добавьте или включите доступный ключ API.';

  @override
  String get settingsModelPoolUntested => 'Не проверен';

  @override
  String get settingsModelPoolAvailable => 'Доступен';

  @override
  String get settingsModelPoolUnavailable => 'Недоступен';

  @override
  String get settingsModelPoolClearMarks =>
      'Сбросить результаты проверки ключей';

  @override
  String get settingsModelPoolTest => 'Проверить непроверенные ключи';

  @override
  String get settingsModelPoolNeedsModel =>
      'Сохраните провайдера и добавьте модель, прежде чем проверять ключи.';

  @override
  String get settingsModelProviderId => 'ID провайдера';

  @override
  String get settingsModelProvidersSection => 'Провайдеры языковых моделей';

  @override
  String get settingsModelProviderType => 'Тип провайдера';

  @override
  String get settingsModelProviderCategorySubscription => 'Подписки';

  @override
  String get settingsModelProviderCategoryPlugin => 'Из плагинов';

  @override
  String get settingsModelProviderCategoryPluginEmpty =>
      'Установите и включите плагин, предоставляющий ИИ-провайдера.';

  @override
  String get settingsModelProviderCategoryVendor => 'Провайдеры';

  @override
  String get settingsModelProviderCategoryRelay => 'Прокси и агрегаторы';

  @override
  String get settingsModelProviderCategoryLocal => 'Локальные сервисы';

  @override
  String get settingsModelProviderCategoryCustom => 'Свои адреса API';

  @override
  String get settingsModelProviderSearch => 'Поиск провайдеров';

  @override
  String get settingsModelProviderSearchEmpty => 'Подходящих провайдеров нет';

  @override
  String get settingsModelProviderAlreadyAdded => 'Уже добавлен';

  @override
  String settingsModelProviderAlreadyAddedTitle(Object provider) {
    return 'Провайдер $provider уже добавлен';
  }

  @override
  String get settingsModelProviderAddAnotherAccount =>
      'Добавить ещё один аккаунт';

  @override
  String settingsModelProviderAddAnotherAccountHint(Object provider) {
    return 'Используйте ту же конечную точку API, чтобы добавить ключ в пул ключей $provider, или измените конечную точку, чтобы создать отдельный профиль.';
  }

  @override
  String get settingsModelProviderOpenExisting =>
      'Открыть настройки провайдера';

  @override
  String get settingsModelProviderAddAccountKey => 'Ключ API другого аккаунта';

  @override
  String settingsModelProviderUnavailable(Object provider) {
    return 'Провайдер $provider недоступен: его ToolPkg не включён.';
  }

  @override
  String get settingsModelProviderAuthMethodUnavailable =>
      'Сохранённый способ входа больше недоступен. Выберите другой.';

  @override
  String get settingsModelProviderInvalidNumber => 'Введите целое число.';

  @override
  String settingsModelProviderAuthTitle(Object provider) {
    return 'Войти в $provider';
  }

  @override
  String get settingsModelProviderAuthStarting => 'Подготовка входа…';

  @override
  String get settingsModelProviderAuthBrowserStep =>
      'Откройте страницу авторизации и вставьте код, который выдаст провайдер.';

  @override
  String get settingsModelProviderAuthDeviceStep =>
      'Откройте страницу подтверждения и введите код устройства. Operit дождётся подтверждения.';

  @override
  String get settingsModelProviderAuthPending => 'Ожидание подтверждения…';

  @override
  String get settingsModelProviderAuthPasteCode => 'Код авторизации';

  @override
  String get settingsModelProviderAuthConfirm => 'Завершить вход';

  @override
  String get settingsModelProviderAuthCopyCode => 'Скопировать код устройства';

  @override
  String get settingsModelProviderAuthCodeCopied => 'Код устройства скопирован';

  @override
  String get settingsModelProviderAuthExpired =>
      'Срок действия сеанса авторизации истёк.';

  @override
  String get settingsModelProviderAuthOpenFailed =>
      'Не удалось открыть страницу авторизации.';

  @override
  String get settingsModelProviderAuthMethod => 'Способ входа';

  @override
  String get settingsModelProviderAuthSignedIn => 'Вход выполнен';

  @override
  String settingsModelProviderAuthSignedInAs(Object account) {
    return 'Вы вошли как $account';
  }

  @override
  String get settingsModelProviderAuthSignedOut => 'Вход не выполнен';

  @override
  String get settingsModelProviderAuthSignIn => 'Войти';

  @override
  String get settingsModelProviderAuthSignInAgain => 'Войти повторно';

  @override
  String get settingsModelProviderAuthSignOut => 'Выйти';

  @override
  String get settingsModelProviderSaveAndSignIn => 'Сохранить и войти';

  @override
  String settingsModelProviderTypeOption(String name, String original) {
    return '$name ($original)';
  }

  @override
  String get settingsModelProviderTypeOpenai => 'OpenAI';

  @override
  String get settingsModelProviderTypeXai => 'xAI';

  @override
  String get settingsModelProviderTypeOpenaiResponses => 'OpenAI Responses';

  @override
  String get settingsModelProviderTypeOpenaiCodex => 'OpenAI Codex';

  @override
  String get settingsModelProviderTypeOpenaiResponsesGeneric =>
      'Совместимый с OpenAI Responses';

  @override
  String get settingsModelProviderTypeOpenaiGeneric => 'Совместимый с OpenAI';

  @override
  String get settingsModelProviderTypeAnthropic => 'Anthropic';

  @override
  String get settingsModelProviderTypeAnthropicGeneric =>
      'Совместимый с Anthropic';

  @override
  String get settingsModelProviderTypeGoogle => 'Google Gemini';

  @override
  String get settingsModelProviderTypeGeminiGeneric => 'Совместимый с Gemini';

  @override
  String get settingsModelProviderTypeBaidu => 'Baidu';

  @override
  String get settingsModelProviderTypeAliyun => 'Aliyun';

  @override
  String get settingsModelProviderTypeXunfei => 'Xunfei';

  @override
  String get settingsModelProviderTypeZhipu => 'Zhipu AI';

  @override
  String get settingsModelProviderTypeBaichuan => 'Baichuan';

  @override
  String get settingsModelProviderTypeMoonshot => 'Moonshot';

  @override
  String get settingsModelProviderTypeMimo => 'MiMo';

  @override
  String get settingsModelProviderTypeDeepseek => 'DeepSeek';

  @override
  String get settingsModelProviderTypeMistral => 'Mistral';

  @override
  String get settingsModelProviderTypeSiliconflow => 'SiliconFlow';

  @override
  String get settingsModelProviderTypeOpenrouter => 'OpenRouter';

  @override
  String get settingsModelProviderTypeOpencode => 'OpenCode';

  @override
  String get settingsModelProviderTypeFourRouter => '4Router';

  @override
  String get settingsModelProviderTypeNousPortal => 'Nous Portal';

  @override
  String get settingsModelProviderTypeInfiniai => 'InfiniAI';

  @override
  String get settingsModelProviderTypeAlipayBailing => 'Alipay Bailing';

  @override
  String get settingsModelProviderTypeDoubao => 'Doubao';

  @override
  String get settingsModelProviderTypeNvidia => 'NVIDIA';

  @override
  String get settingsModelProviderTypeLmstudio => 'LM Studio';

  @override
  String get settingsModelProviderTypeOllama => 'Ollama';

  @override
  String get settingsModelProviderTypeOpenaiLocal => 'Локальный API OpenAI';

  @override
  String get settingsModelProviderTypeLocalModel => 'Локальная модель';

  @override
  String get settingsModelProviderTypeLocalGateway => 'Локальный шлюз';

  @override
  String get settingsModelLocalGatewayHint =>
      'Создайте этого провайдера на устройстве под управлением Magpie, CC Switch или другого шлюза. Локальные адреса относятся к этому устройству; другие устройства достигают его по маршруту. Поддержка /v1/chat/completions, /v1/responses и /v1/messages. Держите шлюзовое устройство в сети и позволяйте удаленное выполнение.';

  @override
  String localModelsLoadFailed(Object error) {
    return 'Не удалось загрузить статус локальной модели: $error';
  }

  @override
  String localModelsOperationFailed(Object error) {
    return 'Не удалось выполнить операцию с локальной моделью: $error';
  }

  @override
  String get localModelsAddModel => 'Просмотреть онлайн';

  @override
  String get localModelsImportFromDevice => 'Импорт с устройства';

  @override
  String get localModelsImportGgufHint =>
      'Выберите одну полную GGUF модель чата для llama.cpp.';

  @override
  String get localModelsImportMnnHint =>
      'Выберите извлеченные файлы модели MNN вместе, включая config.json и веса.';

  @override
  String get localModelsImportInvalidGguf => 'Выберите один файл .gguf.';

  @override
  String get localModelsImportMissingConfig =>
      'В выбранных файлах отсутствует config.json.';

  @override
  String get localModelsImportFileSizeRequired =>
      'Каждый выбранный файл должен быть непустым и сообщать о его размере.';

  @override
  String get localModelsImportChangeFiles => 'Выберите снова';

  @override
  String localModelsImportFileCount(int count) {
    return '$count Выбранные файлы';
  }

  @override
  String get localModelsImportName => 'Имя модели';

  @override
  String get localModelsImportCopyNotice =>
      'Файлы копируются в хранилище приложений и остаются на этом устройстве.';

  @override
  String get localModelsImportCopying => 'Копирование файлов модели…';

  @override
  String get localModelsImportFinishing => 'Проверка и регистрация модели...';

  @override
  String get localModelsImportComplete =>
      'Модель импортная. Открытый запуск и настройка, чтобы попробовать.';

  @override
  String get localModelsImportedFile => 'Импорт с устройства';

  @override
  String get localModelsFilterDownloads => 'Загрузки';

  @override
  String get localModelsAllTypes => 'Все типы';

  @override
  String get localModelsNoMatches => 'Нет подходящих моделей';

  @override
  String get localModelsResetFilters => 'Сброс фильтров';

  @override
  String get localModelsDetails => 'Подробности модели';

  @override
  String get localModelsMoreActions => 'Другие действия';

  @override
  String localModelsResultCount(int count, int total) {
    return 'Показано моделей: $count из $total';
  }

  @override
  String get localModelsHubRepositoryTab => 'Репозиторий';

  @override
  String get localModelsDownloadFailed => 'Загрузка не удалась';

  @override
  String get localModelsDownloadPausedLabel => 'Приостановлено';

  @override
  String get localModelsCatalog => 'Каталог моделей';

  @override
  String get localModelsCategorySpeechToText => 'Модели распознавания речи';

  @override
  String get localModelsCategoryTextToSpeech => 'Модели синтеза речи';

  @override
  String get localModelsCategoryChat => 'Языковые модели';

  @override
  String get localModelsCategoryEmbedding => 'Модели эмбеддингов';

  @override
  String get localModelsInstalledEngines => 'Установленные движки';

  @override
  String get localModelsNoInstalledEngines =>
      'На этой платформе не установлен локальный движок для запуска моделей.';

  @override
  String get localModelsDeleteModelTitle => 'Удалить локальную модель';

  @override
  String localModelsDeleteModelMessage(Object modelName) {
    return 'Удалить файлы модели «$modelName»?';
  }

  @override
  String get localModelsDeleteEngineTitle => 'Удалить локальный движок';

  @override
  String localModelsDeleteEngineMessage(Object engineName, Object version) {
    return 'Удалить $engineName $version?';
  }

  @override
  String get localModelsCancelling => 'Приостановка…';

  @override
  String localModelsDownloadPaused(Object downloaded, Object total) {
    return 'Приостановлено: $downloaded / $total';
  }

  @override
  String get localModelsDownloadInstalling => 'Загрузка завершена. Установка…';

  @override
  String localModelsDownloading(Object downloaded, Object total) {
    return 'Скачивание: $downloaded / $total';
  }

  @override
  String localModelsLicense(Object license) {
    return 'Лицензия: $license';
  }

  @override
  String get localModelsPlatformCompatible => 'Платформа поддерживается';

  @override
  String get localModelsPlatformIncompatible => 'Платформа не поддерживается';

  @override
  String get localModelsModelInstalled => 'Модель установлена';

  @override
  String get localModelsModelNotInstalled => 'Модель не установлена';

  @override
  String get localModelsEngineInstalled => 'Движок установлен';

  @override
  String get localModelsEngineNotInstalled => 'Движок не установлен';

  @override
  String get localModelsVerifyModelAndEngine => 'Проверить модель и движок';

  @override
  String get localModelsDeleteModel => 'Удалить модель';

  @override
  String get localModelsPauseDownload => 'Приостановить загрузку';

  @override
  String get localModelsDeleteDownload => 'Удалить загрузку';

  @override
  String get localModelsResumeDownload => 'Продолжить';

  @override
  String get localModelsInstalling => 'Установка…';

  @override
  String get localModelsInstall => 'Установить';

  @override
  String get localModelsDeleteEngine => 'Удалить движок';

  @override
  String get localModelsDownloadSource => 'Источник загрузки';

  @override
  String get localModelsSourceHuggingFace => 'Hugging Face';

  @override
  String get localModelsSourceModelScope => 'ModelScope';

  @override
  String get localModelsSourceHfMirror => 'HF-Mirror';

  @override
  String get localModelsSourceDirectHttp => 'Напрямую по HTTP';

  @override
  String get localModelsExploreHub => 'Поиск и импорт моделей';

  @override
  String get localModelsHubSearchHint =>
      'Найдите модель или введите owner/repo…';

  @override
  String get localModelsHubImport => 'Импортировать';

  @override
  String get localModelsHubImporting => 'Проверка и импорт модели…';

  @override
  String get localModelsHubImportSuccess => 'Модель добавлена в каталог';

  @override
  String get localModelsRemoveFromCatalog => 'Убрать из каталога';

  @override
  String get localModelsCustomBadge => 'Пользовательская';

  @override
  String get localModelsHubSearching => 'Поиск…';

  @override
  String get localModelsHubNoResults => 'Подходящих репозиториев не найдено';

  @override
  String get localModelsHubDirectImportTitle => 'Импортировать из репозитория';

  @override
  String get localModelsHubDirectImportPrompt =>
      'Введите репозиторий Hugging Face или ModelScope (owner/repo) или URL:';

  @override
  String get localModelDescriptionSherpaOnnxStreamingStt =>
      'Потоковое двуязычное китайское и английское распознавание речи.';

  @override
  String get localModelDescriptionSherpaOnnxVitsAishell3 =>
      'Китайский многоязычный синтез речи.';

  @override
  String get localModelDescriptionSherpaOnnxVitsZhLl =>
      'Китайский пятиязычный синтез речи.';

  @override
  String get localModelDescriptionSherpaOnnxMatchaBaker =>
      'Китайский одноязычный синтез речи Matcha.';

  @override
  String get localModelDescriptionSherpaOnnxKittenNano =>
      'Местный английский восьмиязычный синтез речи KittenTTS.';

  @override
  String get localModelDescriptionSherpaOnnxWebParaformer =>
      'Браузер упакован с китайским и английским Paraformer для распознавания речи.';

  @override
  String get localModelDescriptionSherpaOnnxWebVitsPiper =>
      'Браузер упакован в английский многоязычный синтез речи VITS.';

  @override
  String get settingsModelProviderTypeMnn => 'MNN';

  @override
  String get settingsModelProviderTypeLlamaCpp => 'llama.cpp';

  @override
  String get settingsModelProviderTypePpinfra => 'PPInfra';

  @override
  String get settingsModelProviderTypeNovita => 'Novita AI';

  @override
  String get settingsModelProviderTypeMinimax => 'MiniMax';

  @override
  String get settingsModelProviderTypeOther => 'Другой';

  @override
  String get settingsModelEditModelSettings => 'Настройки модели';

  @override
  String get settingsModelCreateProvider => 'Создать провайдера';

  @override
  String get settingsModelEditProvider => 'Изменить провайдера';

  @override
  String get settingsModelAddModel => 'Добавить модель';

  @override
  String get settingsModelAddModelShort => 'Добавить';

  @override
  String get settingsModelAddFromList => 'Добавить из списка';

  @override
  String get settingsModelAddManual => 'Добавить вручную';

  @override
  String get settingsModelSyncModels => 'Синхронизация всех моделей';

  @override
  String get settingsModelSyncingModels => 'Синхронизация…';

  @override
  String get settingsModelSyncModelsTooltip =>
      'Приобретите последние модели провайдеров и удалите устаревшие нестандартные модели';

  @override
  String get settingsModelCustomBadge => 'Пользовательская';

  @override
  String get settingsModelFreeBadge => 'Бесплатно';

  @override
  String get settingsModelFreePlan => 'Бесплатно: не использует кредиты плана';

  @override
  String settingsModelCreditRate(String rate) {
    return 'За запрос списывается кредитов: ×$rate';
  }

  @override
  String settingsModelSyncUpToDate(int total) {
    return 'Список моделей актуален. Всего: $total';
  }

  @override
  String settingsModelSyncSummary(int added, int removed, int keptCustom) {
    return '$added, $removed, $keptCustom, [скрыто], [скрыто], [скрыто]';
  }

  @override
  String settingsModelSyncSwitchedBinding(
    int added,
    int removed,
    String target,
  ) {
    return 'Синхронизированный (+$added, -$removed); удаленное связывание переключено на $target';
  }

  @override
  String settingsModelSyncMissingBinding(int removed) {
    return 'Синхронизированная (-$removed); связанная модель удалена и никаких моделей не осталось';
  }

  @override
  String get settingsModelAvailableFetchedOnly => 'Только полученные';

  @override
  String get settingsModelAvailableIncludeHistory => 'Включить историю';

  @override
  String get settingsModelAvailableSourceFetched => 'Полученные';

  @override
  String get settingsModelAvailableSourceHistory => 'История';

  @override
  String get settingsModelAvailableEmptyFetched =>
      'Включите историю, чтобы увидеть каталоги.';

  @override
  String get settingsModelUnrecognized => 'Не распознано';

  @override
  String settingsModelCatalogUpdatedAt(String time) {
    return 'Возможности и контекст от models.dev, обновлено $time';
  }

  @override
  String settingsModelCatalogUpdateFailed(String error) {
    return 'Не удалось скачать детали модели: $error';
  }

  @override
  String settingsModelCatalogUpdateFailedUsing(String time, String error) {
    return 'Не удалось обновить детали модели, используя те из $time: $error';
  }

  @override
  String get settingsModelCatalogBundled =>
      'Использование деталей модели в комплекте; онлайн-обновления заменяют их автоматически';

  @override
  String get settingsModelCatalogRetry => 'Обновить';

  @override
  String get settingsModelCustomModel => 'Пользовательская модель';

  @override
  String get settingsModelModelId => 'ID модели';

  @override
  String get settingsModelDuplicateModelId =>
      'Данная модель уже добавлена к данному провайдеру.';

  @override
  String get settingsModelDuplicateProviderName =>
      'Провайдер с таким названием уже существует.';

  @override
  String get settingsModelMaxTokens => 'Максимум токенов';

  @override
  String get settingsModelMaxTokensDescription =>
      'Ограничьте количество токенов, которые может генерировать один ответ.';

  @override
  String get settingsModelTemperature => 'Температура';

  @override
  String get settingsModelTemperatureDescription =>
      'Контролирует случайность. Чем ниже, тем выше, тем разнообразнее.';

  @override
  String get settingsModelTopP => 'Top-p';

  @override
  String get settingsModelTopPDescription =>
      'Образец только из кумулятивного диапазона вероятностей Top-p.';

  @override
  String get settingsModelTopK => 'Top-k';

  @override
  String get settingsModelTopKDescription =>
      'Образец из K наиболее вероятных токенов-кандидатов. 0 отключает его.';

  @override
  String get settingsModelPresencePenalty => 'Штраф за присутствие';

  @override
  String get settingsModelPresencePenaltyDescription =>
      'Поощряет новые темы и сокращает повторное использование существующего контента.';

  @override
  String get settingsModelFrequencyPenalty => 'Частотный штраф';

  @override
  String get settingsModelFrequencyPenaltyDescription =>
      'Чем чаще токен повторялся, тем ниже вероятность его выбора.';

  @override
  String get settingsModelRepetitionPenalty => 'Штраф за повторение';

  @override
  String get settingsModelRepetitionPenaltyDescription =>
      'Далее уменьшается повторный выход. 1.0 означает отсутствие штрафа.';

  @override
  String get settingsModelRequestLimit => 'Запросы в минуту';

  @override
  String get settingsModelMaxConcurrent => 'Максимум одновременных запросов';

  @override
  String get settingsModelContextLength => 'Длина контекста';

  @override
  String get settingsModelMaxContextLength => 'Максимальная длина контекста';

  @override
  String get settingsModelMaxContextLengthInvalid =>
      'Введите максимальную длину контекста больше 0';

  @override
  String get settingsModelSummaryThreshold => 'Порог создания сводки';

  @override
  String get settingsModelCustomHeaders => 'Пользовательские заголовки';

  @override
  String get settingsModelCustomParameters => 'Дополнительные параметры JSON';

  @override
  String get settingsModelToolCall => 'Вызов инструментов';

  @override
  String get settingsModelToolCallDescription =>
      'Позволяет модели использовать структурированные вызовы инструментов.';

  @override
  String get settingsModelDirectImage => 'Прямой ввод изображений';

  @override
  String get settingsModelDirectImageDescription =>
      'Отправляйте изображения непосредственно на модели, которые поддерживают ввод изображений.';

  @override
  String get settingsModelDirectAudio => 'Прямой ввод аудио';

  @override
  String get settingsModelDirectAudioDescription =>
      'Отправляйте аудио непосредственно на модели, которые поддерживают ввод аудио.';

  @override
  String get settingsModelDirectVideo => 'Прямой ввод видео';

  @override
  String get settingsModelDirectVideoDescription =>
      'Отправляйте видео непосредственно на модели, которые поддерживают ввод видео.';

  @override
  String get settingsModelGoogleSearch => 'Поиск Google';

  @override
  String get settingsModelGoogleSearchDescription =>
      'Включите возможность поиска на стороне провайдера.';

  @override
  String get settingsModelContext => 'Контекст';

  @override
  String get settingsModelSummary => 'Автоматическая сводка';

  @override
  String get settingsModelThinking => 'Рассуждения';

  @override
  String get thinkingLevelLabel => 'Рассуждения';

  @override
  String get thinkingAlwaysOn => 'Всегда рассуждать';

  @override
  String get thinkingChip => 'Рассуждения';

  @override
  String get settingsModelThinkingSourceDeclared => 'Уровни из вашего описания';

  @override
  String get settingsModelThinkingSourceLocalRuntime =>
      'Работает локально: мышление включается или выключается, и переключатель ничего не делает для модели, которая не может думать';

  @override
  String get settingsModelThinkingUnknown =>
      'В каталоге нет продуманных деталей для этой модели';

  @override
  String get settingsModelThinkingNotAdjustable =>
      'Этот API не позволяет менять режим рассуждений модели';

  @override
  String get settingsModelThinkingNotSupported =>
      'Модель не поддерживает режим рассуждений';

  @override
  String get settingsModelThinkingCarried =>
      'Используется последний выбранный уровень';

  @override
  String get settingsModelThinkingDescribe => 'Задать описание';

  @override
  String get settingsModelThinkingUseCatalog => 'Использовать каталог';

  @override
  String get settingsModelThinkingDescribeTitle => 'Режим рассуждений модели';

  @override
  String get settingsModelThinkingKindNone => 'Без рассуждений';

  @override
  String get settingsModelThinkingKindAlways =>
      'Всегда включены, без настройки';

  @override
  String get settingsModelThinkingKindSwitch => 'Можно включать и выключать';

  @override
  String get settingsModelThinkingKindLevels => 'Уровни';

  @override
  String get settingsModelThinkingKindBudget => 'Бюджет токенов';

  @override
  String get settingsModelThinkingCanTurnOff => 'Можно отключить';

  @override
  String get settingsModelThinkingBudgetMin => 'Минимум токенов';

  @override
  String get settingsModelThinkingBudgetMax => 'Максимум токенов';

  @override
  String get settingsModelThinkingLevelsRequired =>
      'Выберите хотя бы один уровень';

  @override
  String get settingsModelMediaHistory => 'Медиафайлы в истории';

  @override
  String get settingsModelCapabilities => 'Возможности';

  @override
  String get settingsModelBuiltinTools => 'Встроенные инструменты';

  @override
  String get settingsModelBuiltinToolExclusive =>
      'При включении внешние вызовы инструментов отключаются';

  @override
  String get settingsModelRunConnectionTest => 'Тест текущей модели';

  @override
  String get settingsModelTestModel => 'Тест';

  @override
  String get settingsModelCapabilityToolCall => 'Инструменты';

  @override
  String get settingsModelCapabilityImage => 'Изображение';

  @override
  String get settingsModelCapabilityAudio => 'Аудио';

  @override
  String get settingsModelCapabilityVideo => 'Видео';

  @override
  String get settingsModelClaudeCache => 'Кэш Claude на 1 час';

  @override
  String get settingsModelClaudeCacheDescription =>
      'Устанавливает 1-часовой TTL на явные точки останова кэша; при выключении применяется TTL по умолчанию.';

  @override
  String get settingsModelSummaryThresholdDescription =>
      'Резюмируйте, когда контекст заполняет эту долю. 0 отключает резюме.';

  @override
  String get settingsModelMoreActions => 'Другие действия';

  @override
  String get settingsModelRestoreDefaults =>
      'Восстановить настройки по умолчанию';

  @override
  String get settingsModelDescribeThinking => 'Опишите уровни мышления';

  @override
  String get settingsModelDeleteModel => 'Удалить модель';

  @override
  String settingsModelSaveFailed(String error) {
    return 'Не удалось сохранить: $error';
  }

  @override
  String get settingsModelTestAll => 'Проверить все';

  @override
  String settingsModelTestProgress(int done, int total) {
    return 'Тестирование $done/$total';
  }

  @override
  String settingsModelTestSummary(int passed, int failed) {
    return 'Успешно: $passed · Ошибок: $failed';
  }

  @override
  String settingsModelTestSummaryWithRestricted(
    int passed,
    int failed,
    int restricted,
  ) {
    return 'Успешно: $passed · Ошибок: $failed · Ограничено: $restricted';
  }

  @override
  String settingsModelTestAllPassed(int count) {
    return 'Все проверки пройдены: $count';
  }

  @override
  String get settingsModelTestCouldNotRun => 'Не удалось запустить проверку';

  @override
  String get settingsModelCopyError => 'Скопировать ошибку';

  @override
  String get settingsModelSelect => 'Выбрать';

  @override
  String get settingsModelCheckAll => 'Выбрать всё';

  @override
  String settingsModelCheckedCount(int count) {
    return 'Выбрано: $count';
  }

  @override
  String settingsModelDeleteModelsTitle(int count) {
    return 'Удалить выбранные модели ($count)?';
  }

  @override
  String get settingsModelDeleteModelsMessage =>
      'Настройки этих моделей тоже будут удалены.';

  @override
  String settingsModelDeleteModelsKept(int count, String names) {
    return '$count в использовании функциями будет сохранено: $names';
  }

  @override
  String settingsModelDeleteModelsBlocked(String functions) {
    return 'Выбранные модели используются этими функциями. Изменить сначала назначения моделей функций: $functions';
  }

  @override
  String settingsModelDeletedCount(int count) {
    return 'Удалено моделей: $count';
  }

  @override
  String get settingsModelTestingConnection => 'Проверка соединения с моделью…';

  @override
  String get settingsModelTestedModel => 'Проверенная модель';

  @override
  String get settingsModelConnectionTestPassed => 'Все проверки пройдены';

  @override
  String get settingsModelConnectionTestFailed =>
      'Некоторые проверки не пройдены';

  @override
  String get settingsModelConnectionTestRestricted => 'Проверка ограничена';

  @override
  String get settingsModelTestCreditRestricted =>
      'Исчерпан лимит кредитов или выходных токенов';

  @override
  String get settingsModelTestRateRestricted =>
      'Ограничение частоты запросов или пауза у провайдера';

  @override
  String get settingsModelCapabilitiesApplied =>
      'Модели переключателей были обновлены по результатам испытаний.';

  @override
  String get settingsModelCapabilitiesNeedChat =>
      'Чат-тест не прошел, поэтому переключатели возможностей модели не обновлялись.';

  @override
  String settingsModelConnectionTestError(String error) {
    return 'Тест на соединение не удался: $error';
  }

  @override
  String get settingsModelTestItemChat => 'Чат';

  @override
  String get settingsModelTestItemToolCall => 'Вызов инструмента';

  @override
  String get settingsModelTestItemImage => 'Изображение';

  @override
  String get settingsModelTestItemAudio => 'Аудио';

  @override
  String get settingsModelTestItemVideo => 'Видео';

  @override
  String get settingsModelTestItemUnknown => 'Неизвестный элемент';

  @override
  String get settingsToolsPermissionMode => 'Права ИИ';

  @override
  String get settingsToolsAsk => 'Спрашивать';

  @override
  String get settingsToolsExtensions => 'Управление расширениями';

  @override
  String get settingsToolsPlugins => 'Плагины';

  @override
  String get settingsToolsPluginsDescription =>
      'Управление ToolPkg контейнерами плагинов и расширениями пользовательского интерфейса.';

  @override
  String get settingsToolsPackages => 'Пакеты инструментов';

  @override
  String get settingsToolsPackagesDescription =>
      'Включите, отключите и проверьте встроенные или внешние пакеты инструментов.';

  @override
  String get settingsToolsSkills => 'Навыки';

  @override
  String get settingsToolsSkillsDescription =>
      'Импорт навыков и настройка их видимости.';

  @override
  String get settingsToolsMcp => 'Серверы MCP';

  @override
  String settingsToolsMcpDescription(int seconds) {
    return 'Управляйте конфигурацией MCP. Ожидание запуска составляет $seconds секунд.';
  }

  @override
  String get settingsToolsOverrides => 'Записи об инструментах';

  @override
  String get settingsToolsToolGroups => 'Зарегистрированные инструменты';

  @override
  String get settingsToolsToolGroupsDescription =>
      'Инструменты, зарегистрированные текущим временем выполнения для использования ИИ.';

  @override
  String get settingsToolsAlwaysAllow => 'Разрешено на этой сессии';

  @override
  String get settingsToolsAlwaysAllowDescription =>
      'Эти инструменты были утверждены для нынешней сессии.';

  @override
  String get settingsToolsAlwaysForbid => 'Всегда запрещать';

  @override
  String get settingsToolsAlwaysForbidDescription =>
      'ИИ не будет вызывать эти инструменты.';

  @override
  String get settingsToolsAddTool => 'Добавить инструмент';

  @override
  String get settingsToolsAddAllowTool => 'Добавить разрешенный инструмент';

  @override
  String get settingsToolsAddForbidTool => 'Добавить запрещенный инструмент';

  @override
  String get settingsToolsSearchTools => 'Поиск инструментов';

  @override
  String get settingsToolsNoToolsInGroup =>
      'Никаких инструментов в этой группе.';

  @override
  String get settingsToolsMcpStartupTimeout => 'Тайм-аут запуска MCP';

  @override
  String get settingsToolsMcpStartupTimeoutSeconds => 'Время ожидания, с';

  @override
  String get settingsToolsToolPkgPreHookTimeout =>
      'Тайм-аут предварительного обработчика ToolPkg';

  @override
  String settingsToolsToolPkgPreHookDescription(int seconds) {
    return 'Один ToolPkg пре-крюк цепь имеет $seconds секунды в общей сложности.';
  }

  @override
  String get settingsToolsToolPkgPreHookTimeoutSeconds => 'Итого секунды';

  @override
  String get settingsWorkspaceCurrentDesign =>
      'Нынешняя структура рабочего пространства';

  @override
  String get settingsWorkspaceCurrentDesignDescription =>
      'Сеансы терминала и сессии браузера являются глобальными сессиями, показанными плоскими внутри рабочего пространства.';

  @override
  String get settingsWorkspaceOpenChat =>
      'Вернуться в Рабочее пространство чата';

  @override
  String get settingsWorkspaceOpenChatDescription =>
      'Открытые файлы, терминалы, браузер и веб-автоматизация на правой стороне чата.';

  @override
  String get settingsWorkspaceContains => 'Рабочее пространство содержит';

  @override
  String get settingsWorkspacePerChat => 'Связь за чат';

  @override
  String get settingsWorkspaceGlobalSessions =>
      'Глобальные терминальные сессии';

  @override
  String get settingsWorkspaceBrowserSessions => 'Сессии браузера и WebVisit';

  @override
  String get settingsWorkspaceBoundOverview =>
      'Обязательный обзор рабочего пространства';

  @override
  String get settingsWorkspaceBoundOverviewDescription =>
      'Пути рабочего пространства, записанные историями чатов, используются в качестве связующего источника.';

  @override
  String get settingsWorkspaceBoundChats => 'Связанные чаты';

  @override
  String get settingsWorkspaceInternalRoot =>
      'Внутренний корень рабочего пространства';

  @override
  String get settingsWorkspaceExternalRoot =>
      'Наследие внешнего корня рабочего пространства';

  @override
  String get settingsWorkspaceUnboundTitle =>
      'Несвязанные рабочие пространства';

  @override
  String get settingsWorkspaceUnboundSubtitle =>
      'Эти папки рабочего пространства не используются никаким чатом.';

  @override
  String get settingsWorkspaceNoUnbound => 'Нет несвязанных рабочих мест.';

  @override
  String settingsWorkspaceSelectedCount(int selected, int total) {
    return 'Избранное $selected / $total';
  }

  @override
  String get settingsWorkspaceSelectAllCurrentList => 'Выберите все';

  @override
  String get settingsWorkspaceClearAll => 'Очистить';

  @override
  String get settingsWorkspaceInternalStorage => 'Внутреннее хранение';

  @override
  String get settingsWorkspaceExternalStorage => 'Внешнее хранение';

  @override
  String get settingsWorkspaceNotUsedByAnyChat => 'Не используется в чате';

  @override
  String settingsWorkspaceDeleteSelected(int count) {
    return 'Удалить выбранные рабочие места ($count)';
  }

  @override
  String get settingsWorkspaceConfirmDeleteTitle => 'Подтвердить удаление';

  @override
  String settingsWorkspaceDeleteConfirmation(int count) {
    return 'Удалить $count выбранные папки рабочего пространства?';
  }

  @override
  String settingsWorkspaceDeleted(int count) {
    return 'Удалены $count несвязанные рабочие места.';
  }

  @override
  String settingsWorkspaceDeleteFailed(String error) {
    return 'Удалить не удалось: $error';
  }

  @override
  String settingsWorkspaceLoadFailed(String error) {
    return 'Не удалось загрузить рабочие места: $error';
  }

  @override
  String get settingsWorkspaceRefresh => 'Обновить';

  @override
  String get runtimeIdentity => 'Нынешняя идентичность';

  @override
  String get runtimeIdentityManage =>
      'Переключать или управлять идентификациями';

  @override
  String get runtimeIdentitySheetTitle => 'Идентичность';

  @override
  String get runtimeIdentityCreate => 'Новая идентичность';

  @override
  String get runtimeIdentityCreateTitle => 'Новая идентичность';

  @override
  String get runtimeIdentityRename => 'Переименовать личность';

  @override
  String get runtimeIdentityRenameTitle => 'Переименовать личность';

  @override
  String get runtimeIdentityName => 'Имя (факультативно)';

  @override
  String runtimeIdentitySwitchTitle(String identityName) {
    return 'Переключитесь на $identityName?';
  }

  @override
  String get runtimeIdentitySwitchDescription =>
      'Каждая идентификация имеет отдельные чаты, настройки, пространство устройства, парные устройства и рабочие пространства. Переключение завершает текущее время выполнения; выбранная идентификация используется при следующем запуске приложения.';

  @override
  String get runtimeIdentitySwitchConfirm => 'Идентификация коммутатора';

  @override
  String get runtimeIdentityActivate => 'Переключиться';

  @override
  String get runtimeIdentityActions => 'Действия по идентификации';

  @override
  String get runtimeIdentityDelete => 'Удалить удостоверение личности';

  @override
  String runtimeIdentityDeleteTitle(String identityName) {
    return 'Удалить $identityName?';
  }

  @override
  String get runtimeIdentityDeleteDescription =>
      'Эта личность будет удалена из коммутатора на этом устройстве. Его локальные файлы будут сохранены.';

  @override
  String get runtimeIdentityCurrent => 'текущий';

  @override
  String get settingsUserProfileTitle =>
      'Управление идентификационными данными';

  @override
  String get settingsUserProfileSubtitle => 'Аватар, имя, личность и GitHub';

  @override
  String get settingsUserProfileDescription =>
      'Управляйте этим профилем и переключайте отдельные личности.';

  @override
  String get settingsUserProfileUnnamed => 'Безымянный';

  @override
  String get settingsUserProfileNotLoggedIn => 'Не вошли в систему';

  @override
  String get settingsUserProfileGitHubLoading => 'Загрузка счета GitHub...';

  @override
  String settingsUserProfileGitHubAccount(String account) {
    return 'GitHub: @$account';
  }

  @override
  String settingsUserProfileGitHubStatusError(String error) {
    return 'GitHub Ошибка статуса: $error';
  }

  @override
  String get settingsUserProfileOverview => 'профиль';

  @override
  String get settingsUserProfileAvatar => 'Аватар';

  @override
  String get settingsUserProfileName => 'Имя';

  @override
  String get settingsUserProfileChooseAvatar => 'Выбираем аватар';

  @override
  String get settingsUserProfileClearAvatar => 'Чистый аватар';

  @override
  String get settingsUserProfileEditName => 'Редактировать имя';

  @override
  String get settingsUserProfileIdentities => 'Местные идентичности';

  @override
  String get settingsUserProfileGitHub => 'GitHub Счет';

  @override
  String get settingsUserProfileGitHubDescription => 'Не вошли в систему';

  @override
  String get settingsUserProfileLogin => 'Входите';

  @override
  String get settingsUserProfileLogout => 'Выходи';

  @override
  String get settingsAppearanceAvatarCustom => 'Свой аватар';

  @override
  String get settingsRuntimeConnection => 'Текущее пространство устройства';

  @override
  String get settingsRuntimeConnectionDescription =>
      'Статус подключения для этого устройства и его пространство устройства.';

  @override
  String get settingsRuntimeCurrentSpace => 'Текущее пространство устройства';

  @override
  String get settingsRuntimeOverviewDescription =>
      'Устройства в одном пространстве могут соединять и обмениваться данными и маршрутами.';

  @override
  String get settingsRuntimeRenameSpace =>
      'Переименовать пространство устройства';

  @override
  String get settingsRuntimeResetTransactions => 'Перезагрузка транзакций';

  @override
  String get settingsRuntimeResetTransactionsDone =>
      'Транзакции синхронизации, восстановленные из текущего контента этого устройства';

  @override
  String get settingsRuntimeLeaveSpace => 'Оставьте место для устройства';

  @override
  String get settingsRuntimeLeaveSpaceTitle =>
      'Оставить текущее пространство устройства?';

  @override
  String get settingsRuntimeLeaveSpaceDescription =>
      'Это устройство создаст новое одноустройство пространства. Бизнес-данные и парные устройства сохраняются.';

  @override
  String get settingsRuntimeLeaveSpaceConfirm => 'Оставить';

  @override
  String get settingsRuntimeSpaceName => 'Устройство Space Name';

  @override
  String settingsRuntimeSpaceId(String spaceId) {
    return 'Идентификатор пространства устройства: $spaceId';
  }

  @override
  String settingsRuntimeSpaceDeviceCount(int count) {
    return '$count устройства';
  }

  @override
  String get settingsRuntimeViewSpaceTopology =>
      'Посмотреть топологию устройства';

  @override
  String settingsRuntimeSpaceTopologyTitle(String spaceName) {
    return '$spaceName Топология устройств';
  }

  @override
  String settingsRuntimeSpaceTopologySummary(
    int deviceCount,
    int connectionCount,
  ) {
    return '$deviceCount устройства · $connectionCount ссылки на устройства';
  }

  @override
  String get settingsRuntimeDisconnectConnection => 'отключить';

  @override
  String get settingsRuntimeDisconnectConnectionTitle =>
      'Отключите локальную ссылку';

  @override
  String settingsRuntimeDisconnectConnectionMessage(String deviceName) {
    return 'Отключите локальную ссылку на $deviceName? Парные записи будут сохранены. Устройство может оставаться доступным через других участников.';
  }

  @override
  String get settingsRuntimeDisconnectConnectionFailed =>
      'Отключение не удалось';

  @override
  String get settingsRuntimeCurrentDevice => 'Текущее устройство';

  @override
  String get settingsRuntimeRemoteTitle => 'Подключенные устройства';

  @override
  String get settingsRuntimeRemoteDescription =>
      'Парирование устанавливает соединение; присоединение к пространству устройства позволяет совместно использовать данные и маршрутизацию.';

  @override
  String get settingsRuntimePairRemote => 'Подключить другое устройство';

  @override
  String get settingsRuntimeDiscoveredEdges => 'Устройство ESP32';

  @override
  String get settingsRuntimeEdgeEndpointRequired =>
      'Требуется конечная точка Edge';

  @override
  String get settingsRuntimePairingCodeRequired => 'Требуется парный код';

  @override
  String get settingsRuntimeNoPairedRemote =>
      'Пока нет подключенных устройств.';

  @override
  String get settingsRuntimeConnectionInitiatedByOtherDevice =>
      'Подключение, инициированное другим устройством';

  @override
  String get settingsRuntimePairCode => 'Парный код';

  @override
  String get settingsRuntimeStartPairing => 'Запуск соединения';

  @override
  String get settingsRuntimeFinishPairing => 'Окончательное соединение';

  @override
  String get settingsRuntimeBaseUrl => 'Адрес устройства';

  @override
  String get settingsRuntimeTcpAddressHint =>
      'хост:порт, например 192.168.1.10:37195';

  @override
  String get settingsRuntimeTransportAuto => 'Авто (рекомендуется)';

  @override
  String get settingsRuntimeTransportAutoHint =>
      'Вход в хост:порт; носитель (HTTP/WebSocket/TCP) обнаруживается автоматически';

  @override
  String settingsRuntimeConnectionFailed(String error) {
    return 'Подключение устройства вышло из строя: $error';
  }

  @override
  String get settingsRuntimePairingRejected =>
      'Подключение к устройству было отклонено';

  @override
  String get settingsRuntimePairedChecking => 'Проверка';

  @override
  String get settingsRuntimePairedOnline => 'Онлайн';

  @override
  String get settingsRuntimePairedOffline => 'Оффлайн';

  @override
  String get settingsRuntimePairedInvalid => 'Недействительны пары';

  @override
  String get settingsRuntimePairedError => 'Недоступный статус';

  @override
  String get settingsRuntimePairingRevokedTitle =>
      'Парирование, отозванное другим устройством';

  @override
  String get settingsRuntimePairingRevokedMessage =>
      'Другое устройство отменило спаривание с этим устройством. Локальная запись спаривания больше не действует.';

  @override
  String get settingsRuntimePairingRevokedConfirm => 'Понял';

  @override
  String get settingsRuntimePairedRemovedFromSpace =>
      'Удалено из пространства устройства';

  @override
  String get settingsRuntimeRemovedFromSpaceTitle =>
      'Удалено из пространства устройства';

  @override
  String get settingsRuntimeRemovedFromSpaceMessage =>
      'Удалённое устройство удалило это устройство из пространства. Оставьте текущее пространство и создайте автономное пространство устройства сейчас.';

  @override
  String get settingsRuntimeRemovedFromSpaceConfirm =>
      'Оставить и создать отдельное пространство';

  @override
  String get settingsRuntimeJoinSpace => 'Присоединяйтесь к устройству Space';

  @override
  String settingsRuntimeJoinSpaceTitle(String deviceName) {
    return 'Присоединяйтесь к устройству $deviceName?';
  }

  @override
  String get settingsRuntimeJoinSpaceDescription =>
      'Нынешнее пространство устройства будет сливаться с другим и использовать его название.';

  @override
  String get settingsRuntimePairingComplete => 'Устройство в паре';

  @override
  String get settingsRuntimeDeviceInCurrentSpace =>
      'В текущем пространстве устройства';

  @override
  String get settingsRuntimeDiscoverSpaces =>
      'Откройте для себя пространство устройств';

  @override
  String get settingsRuntimeDiscoverSpacesDescription =>
      'Ближайшие устройства группируются по пространству устройства. Расширить пространство устройства, чтобы подключиться непосредственно к одному из его устройств.';

  @override
  String get settingsRuntimeWebPairDescription =>
      'Введите адрес другого устройства и подтвердите код сопряжения, чтобы подключить этот браузер в качестве активного клиента сопряжения.';

  @override
  String settingsRuntimeDiscoveredSpaceSummary(
    int memberCount,
    int nearbyCount,
  ) {
    return '$memberCount устройства в целом · $nearbyCount поблизости';
  }

  @override
  String get settingsRuntimeScan => 'сканировать';

  @override
  String get settingsRuntimeScanning => 'Сканирование...';

  @override
  String get settingsRuntimeEnterManually => 'Введите вручную';

  @override
  String get settingsRuntimeConnect => 'Соединить';

  @override
  String get settingsRuntimeEnableDiscovery =>
      'Позволить близлежащим устройствам обнаружить пространство этого устройства';

  @override
  String get settingsRuntimeEnableDiscoveryDescription =>
      'Устройства в одной сети могут найти это пространство устройства и выбрать это устройство для прямого соединения.';

  @override
  String settingsRuntimeEnableDiscoveryFailed(String error) {
    return 'Не удалось включить обнаружение устройств пространства: $error';
  }

  @override
  String settingsRuntimeDisableDiscoveryFailed(String error) {
    return 'Не удалось отключить обнаружение устройств пространства: $error';
  }

  @override
  String get settingsRuntimeUsingLocal => 'Использование: это устройство';

  @override
  String settingsRuntimeUsingRemote(String device) {
    return 'Использование: $device';
  }

  @override
  String get settingsRuntimeRemoteInUseDescription =>
      'Чаты и инструменты работают на этом подключенном устройстве.';

  @override
  String get settingsWebAccessService => 'Разрешить доступ';

  @override
  String get settingsWebAccessServiceDescription =>
      'При включении браузеры могут получить доступ к этому устройству с адресом и токеном.';

  @override
  String get settingsWebAccessEnable => 'Разрешить внешний доступ';

  @override
  String get settingsWebAccessPortMode => 'Портовый режим';

  @override
  String get settingsWebAccessPortAutomatic => 'автоматический';

  @override
  String get settingsWebAccessPortFixed => 'фиксированный';

  @override
  String get settingsWebAccessPortAutomaticDescription =>
      'Приложение автоматически выбирает порт. Настройка вручную не требуется.';

  @override
  String get settingsWebAccessPortFixedDescription =>
      'Используется только порт в адресе прослушивания.';

  @override
  String get settingsWebAccessBindAddress => 'Слушайте, пожалуйста';

  @override
  String get settingsWebAccessToken => 'Доступ к токену';

  @override
  String get settingsWebAccessRotateToken => 'Сменить токен';

  @override
  String get settingsWebAccessCopyToken => 'Копировать токен';

  @override
  String get settingsWebAccessAccessUrl => 'Адрес доступа';

  @override
  String get settingsWebAccessLocalUrl => 'Это устройство';

  @override
  String get settingsWebAccessPairingUrl => 'Парный адрес';

  @override
  String get settingsWebAccessPairingUrlLocalOnly => 'Это устройство только';

  @override
  String get settingsWebAccessPairingUrlUnavailable => 'Адрес LAN не найден';

  @override
  String get settingsWebAccessCopyUrl => 'Копия URL';

  @override
  String get settingsWebAccessOpenUrl => 'Открытый адрес';

  @override
  String get settingsWebAccessRunning => 'Включено';

  @override
  String get settingsWebAccessStopped => 'Выключено';

  @override
  String get settingsWebAccessSaved => 'Сохранены настройки доступа.';

  @override
  String get settingsWebAccessTokenCopied => 'Токен доступа скопирован.';

  @override
  String get settingsWebAccessUrlCopied => 'Копирование URL.';

  @override
  String get settingsWebAccessPairedClients => 'Авторизованные устройства';

  @override
  String get settingsWebAccessNoPairedClients =>
      'Устройство пока не авторизовано.';

  @override
  String get settingsWebAccessPairedDeleted =>
      'Авторизованное устройство удалено.';

  @override
  String get settingsWebAccessPairingRequest => 'Совместная просьба';

  @override
  String settingsWebAccessPairingRequestMessage(String code, String client) {
    return 'Парный код: $code\nУстройство: $client';
  }

  @override
  String get settingsWebAccessInvalidBindAddress =>
      'Связанный адрес должен быть хостом:порт.';

  @override
  String settingsWebAccessStartFailed(String error) {
    return 'Невозможность доступа: $error';
  }

  @override
  String settingsWebAccessStopFailed(String error) {
    return 'Не удалось отключить доступ: $error';
  }

  @override
  String get settingsAppearanceThemeSection => 'Тема';

  @override
  String get settingsAppearanceThemeMode => 'Текущий режим';

  @override
  String get settingsAppearanceThemeSystem => 'Система';

  @override
  String get settingsAppearanceThemeLight => 'Светлая';

  @override
  String get settingsAppearanceThemeDark => 'Тёмная';

  @override
  String get settingsAppearanceInputSection => 'Ввод';

  @override
  String get settingsAppearanceInputStyle => 'Стиль ввода';

  @override
  String get settingsAppearanceInputStyleClassic => 'Классика';

  @override
  String get settingsAppearanceInputStyleAgent => 'Агент';

  @override
  String get settingsAppearanceInputFloating => 'Плавающее поле ввода';

  @override
  String get settingsAppearanceColorSection => 'Цвет темы';

  @override
  String get settingsAppearanceColorDescription =>
      'Выберите готовую цветовую схему. Системные панели и элементы приложения автоматически подстроятся под тему.';

  @override
  String get settingsAppearanceColorDefault => 'По умолчанию';

  @override
  String get settingsAppearanceColorSky => 'Небесный';

  @override
  String get settingsAppearanceColorMatcha => 'Матча';

  @override
  String get settingsAppearanceColorEmber => 'Тёплый оранжевый';

  @override
  String get settingsAppearanceColorRose => 'Роза';

  @override
  String get settingsAppearanceColorCustom => 'Настраиваемые цвета';

  @override
  String get settingsAppearanceCustomColorsTitle => 'Настраиваемые цвета темы';

  @override
  String get settingsAppearancePrimaryColor => 'Основной цвет';

  @override
  String get settingsAppearanceSecondaryColor => 'Дополнительный цвет';

  @override
  String get settingsAppearanceHexColorHint => '#RRGGBB';

  @override
  String get settingsAppearanceHexColorInvalid =>
      'Введите цвет в формате #RRGGBB';

  @override
  String get settingsAppearanceBackgroundSection => 'Фон';

  @override
  String get settingsAppearanceBackgroundDescription =>
      'Выберите изображение или видео с устройства в качестве фона. Поверхности приложения и системные панели подстроятся под тему.';

  @override
  String get settingsAppearanceBackgroundImage =>
      'Изображение или видео для фона';

  @override
  String get settingsAppearanceBackgroundNone => 'Фон не выбран';

  @override
  String get settingsAppearanceBackgroundChooseImage => 'Выберите изображение';

  @override
  String get settingsAppearanceBackgroundChooseVideo => 'Выберите видео';

  @override
  String get settingsAppearanceBackgroundDisable => 'Отключить фон';

  @override
  String get settingsAppearanceBackgroundEnabled => 'Включить фон';

  @override
  String get settingsAppearanceBackgroundOpacity => 'Непрозрачность фона';

  @override
  String get settingsAppearanceBackgroundBlur => 'Размыть фон';

  @override
  String get settingsAppearanceBackgroundBlurRadius => 'Степень размытия';

  @override
  String get settingsAppearanceBackgroundVideoMuted =>
      'Выключить звук фонового видео';

  @override
  String get settingsAppearanceBackgroundVideoLoop => 'Повторять фоновое видео';

  @override
  String get settingsAppearanceTextSection => 'Текст';

  @override
  String get settingsAppearanceFontFamily => 'Шрифт';

  @override
  String get settingsAppearanceFontDefault => 'По умолчанию';

  @override
  String get settingsAppearanceCustomFont => 'Настраиваемый шрифт';

  @override
  String get settingsAppearanceFontCustom => 'Пользовательский';

  @override
  String get settingsAppearanceChooseCustomFont =>
      'Выберите пользовательский шрифт';

  @override
  String get settingsAppearanceClearCustomFont =>
      'Сбросить пользовательский шрифт';

  @override
  String get settingsAppearanceFontSerif => 'С засечками';

  @override
  String get settingsAppearanceFontMonospace => 'Моноширинный';

  @override
  String get settingsAppearanceNormalFontSection => 'Основной шрифт';

  @override
  String get settingsAppearanceFontsSection => 'Шрифты';

  @override
  String get settingsAppearanceCodeFontSection => 'Шрифт кода';

  @override
  String get settingsAppearanceCodeFontDescription =>
      'Используется кодовыми блоками, встроенным кодом, диффами, предварительными просмотрами файлов и терминалом';

  @override
  String get settingsAppearanceCodeFontBuiltin => 'Встроенный моноширинный';

  @override
  String get settingsAppearanceChatBodyFontSection => 'Шрифт сообщений';

  @override
  String get settingsAppearanceChatBodyFontFollow =>
      'Использовать основной шрифт';

  @override
  String get settingsAppearanceChatBodySplitSides =>
      'Настроить отдельно для пользователя и ИИ';

  @override
  String get settingsAppearanceChatBodyAdjust => 'Настроить';

  @override
  String get settingsAppearanceInterfaceScale => 'Масштаб интерфейса';

  @override
  String get settingsAppearanceFontScale => 'Размер шрифта';

  @override
  String get settingsAppearanceAvatarSection => 'Аватары';

  @override
  String get settingsAppearanceUserAvatar => 'Пользовательский аватар';

  @override
  String get settingsAppearanceAiAvatar => 'ИИ-аватар';

  @override
  String get settingsAppearanceAvatarDefault => 'Аватар по умолчанию';

  @override
  String get settingsAppearanceAvatarShape => 'Форма аватара';

  @override
  String get settingsAppearanceAvatarShapeCircle => 'Круг';

  @override
  String get settingsAppearanceAvatarShapeSquare => 'Квадрат';

  @override
  String get settingsAppearanceChooseUserAvatar =>
      'Выберите пользовательский аватар';

  @override
  String get settingsAppearanceChooseAiAvatar => 'Выбрать аватар ИИ';

  @override
  String get settingsAppearanceClearUserAvatar =>
      'Сбросить аватар пользователя';

  @override
  String get settingsAppearanceClearAiAvatar => 'Сбросить аватар ИИ';

  @override
  String get settingsAppearanceChatDisplaySection => 'Оформление чата';

  @override
  String get settingsAppearanceUserMessageStyle =>
      'Стиль сообщения пользователя';

  @override
  String get settingsAppearanceAiMessageStyle => 'Стиль сообщений ИИ';

  @override
  String get settingsAppearanceMessageStyleClean => 'Командный';

  @override
  String get settingsAppearanceMessageStyleCard => 'Карточка';

  @override
  String get settingsAppearanceMessageColors => 'Цвета сообщений';

  @override
  String get settingsAppearanceMessageColorsTheme => 'По теме';

  @override
  String get settingsAppearanceMessageColorsSky => 'Чистый синий';

  @override
  String get settingsAppearanceMessageColorsMatcha => 'Матча';

  @override
  String get settingsAppearanceMessageColorsInk => 'Тёмная';

  @override
  String get settingsAppearanceMessageColorsCustom =>
      'Пользовательские цвета сообщений';

  @override
  String get settingsAppearanceCustomMessageColorsTitle =>
      'Пользовательские цвета сообщений';

  @override
  String get settingsAppearanceCursorUserBubbleColor =>
      'Карточка пользователя в командном стиле';

  @override
  String get settingsAppearanceUserBubbleColor => 'Карточка пользователя';

  @override
  String get settingsAppearanceAiBubbleColor => 'Карточка ИИ';

  @override
  String get settingsAppearanceUserTextColor => 'Пользовательский текст';

  @override
  String get settingsAppearanceAiTextColor => 'ИИ текст';

  @override
  String get settingsAppearanceMessageSurface => 'Мировая текстура';

  @override
  String get settingsAppearanceMessageSurfaceNormal => 'Нормальная норма';

  @override
  String get settingsAppearanceSidebarBackground => 'Сайдбарный фон';

  @override
  String get settingsAppearanceSidebarBackgroundDescription =>
      'Выберите отдельный цвет и изображение для боковой панели навигации. Фон чата устанавливается самостоятельно.';

  @override
  String get settingsAppearanceSidebarBackgroundColor => 'Цвет боковой панели';

  @override
  String get settingsAppearanceSidebarBackgroundResetColor =>
      'Используйте цвет темы';

  @override
  String get settingsAppearanceSidebarBackgroundImage =>
      'Фоновое изображение боковой панели';

  @override
  String get settingsAppearanceSidebarBackgroundImageEnabled =>
      'Показать боковую панель изображения';

  @override
  String get settingsAppearanceMessageSurfaceCustom => 'обычай';

  @override
  String get settingsAppearanceSurfaceCustomTitle =>
      'Пользовательские материалы';

  @override
  String get settingsAppearanceSurfaceCustomDescription =>
      'Выберите материал для каждого региона. Сохраните, чтобы применить; нормальный режим сохраняет эти варианты.';

  @override
  String get settingsAppearanceSurfaceLiquidGlass => 'Жидкое стекло';

  @override
  String get settingsAppearanceSurfaceFrosted => 'замороженный';

  @override
  String get settingsAppearanceSurfaceSidebar => 'Боковая панель навигации';

  @override
  String get settingsAppearanceSurfaceSidebarButton =>
      'Боковые кнопки и разговоры';

  @override
  String get settingsAppearanceSurfaceTopBar => 'Верхний бар';

  @override
  String get settingsAppearanceSurfaceInput => 'Ввод в чат';

  @override
  String get settingsAppearanceSurfaceCursorUser =>
      'Стиль курсора · пользовательские сообщения';

  @override
  String get settingsAppearanceSurfaceBubbleUser =>
      'Bubble style - пользовательские сообщения';

  @override
  String get settingsAppearanceSurfaceBubbleAi => 'Стиль пузыря · сообщения ИИ';

  @override
  String get settingsAppearanceSurfacePanel =>
      'Настройки и панели рабочего пространства';

  @override
  String get settingsAppearanceSurfaceCard => 'Карты';

  @override
  String get settingsAppearanceSurfaceControl =>
      'Элементы управления и панели инструментов';

  @override
  String get settingsAppearanceUserBubbleFont =>
      'Пользовательский пузырь шрифт';

  @override
  String get settingsAppearanceAiBubbleFont => 'Шрифт AI Bubble';

  @override
  String get settingsAppearanceAdjustUserBubbleFont =>
      'Адаптация пользовательского пузырька шрифта';

  @override
  String get settingsAppearanceAdjustAiBubbleFont =>
      'Настройка шрифта AI Bubble';

  @override
  String get settingsAppearanceEnableBubbleFont =>
      'Включите специфический для пузырьков шрифт';

  @override
  String get settingsAppearanceUserBubbleImage =>
      'Пользовательское изображение пузырька';

  @override
  String get settingsAppearanceAiBubbleImage => 'Изображение AI Bubble';

  @override
  String get settingsAppearanceChooseUserBubbleImage =>
      'Выберите пользовательский пузырь';

  @override
  String get settingsAppearanceChooseAiBubbleImage => 'Выберите AI Bubble';

  @override
  String get settingsAppearanceClearUserBubbleImage =>
      'Чистый пузырь пользователя';

  @override
  String get settingsAppearanceClearAiBubbleImage => 'Чистый пузырь AI';

  @override
  String get settingsAppearanceBubbleImageRenderMode =>
      'Режим изображения Bubble';

  @override
  String get settingsAppearanceBubbleImageTiledNineSlice => '9 кусочков';

  @override
  String get settingsAppearanceBubbleImageNinePatch => 'Растяжка 9-патч';

  @override
  String get settingsAppearanceBubbleImageAdjustUser =>
      'Настройка изображения пузыря пользователя';

  @override
  String get settingsAppearanceBubbleImageAdjustAi =>
      'Настройка AI Bubble Image';

  @override
  String get settingsAppearanceBubbleImagePreview => 'Live Preview';

  @override
  String get settingsAppearanceBubbleImagePreviewText =>
      'Это сообщение для предварительного просмотра пузыря.\nПроверьте углы, края и центр по их рендерингу.';

  @override
  String get settingsAppearanceBubbleImageSource => 'Оригинал';

  @override
  String get settingsAppearanceBubbleImageSourceHint =>
      'Оригинал · Белый: граница посевов. Синий: сетка из девяти срезов. Нажмите, чтобы увеличить и перетащить, чтобы проверить.';

  @override
  String get settingsAppearanceBubbleImageFitSource =>
      'Подойдет оригинальное изображение';

  @override
  String get settingsAppearanceBubbleImageGrid => '9 ломтик';

  @override
  String get settingsAppearanceBubbleImageGridHint =>
      'Два горизонтальных и два вертикальных разреза образуют девять областей. Углы остаются фиксированными; края плитки вдоль одной оси и центральные плитки вдоль обеих. Режим растяжения растягивает эти области. Границы относительно обрезанного изображения.';

  @override
  String settingsAppearanceBubbleImageImportFailed(String error) {
    return 'Изображение пузыря не было применено: $error';
  }

  @override
  String get settingsAppearanceBubbleImageCrop => 'сбор урожая';

  @override
  String get settingsAppearanceBubbleImageRepeat => 'Повторяющаяся область';

  @override
  String get settingsAppearanceBubbleImageScale => 'Шкала изображений';

  @override
  String get settingsAppearanceBubbleImageCropLeft => 'Сброс оставили';

  @override
  String get settingsAppearanceBubbleImageCropTop => 'Верхний капот';

  @override
  String get settingsAppearanceBubbleImageCropRight => 'Посадка справа';

  @override
  String get settingsAppearanceBubbleImageCropBottom => 'Нижняя часть обрезки';

  @override
  String get settingsAppearanceBubbleImageRepeatStart => 'Повторить X-начало';

  @override
  String get settingsAppearanceBubbleImageRepeatEnd => 'Повторить X конец';

  @override
  String get settingsAppearanceBubbleImageRepeatYStart => 'Повторить Y-начало';

  @override
  String get settingsAppearanceBubbleImageRepeatYEnd => 'Повторить Y конец';

  @override
  String get settingsAppearanceMessageDensity => 'Расстояние сообщений';

  @override
  String get settingsAppearanceMessageDensityComfortable => 'уютный';

  @override
  String get settingsAppearanceMessageDensityCompact => 'компактный';

  @override
  String get settingsAppearanceChatHorizontalPadding =>
      'Содержимое чата боковая обивка';

  @override
  String get settingsAppearanceChatHorizontalPaddingEdge => 'От края до края';

  @override
  String get settingsAppearanceChatHorizontalPaddingDetail =>
      'Меньшие значения расширяют стенограмму; пузырьки и композиторские вставки не затрагиваются.';

  @override
  String get settingsAppearanceWideLayout => 'Используйте более широкий чат';

  @override
  String get settingsAppearanceRoundedMessages => 'Округлые карточки сообщений';

  @override
  String get settingsAppearanceShowAvatars => 'Показать сообщения аватары';

  @override
  String get settingsAppearanceMessageDisplaySection => 'Отображение сообщений';

  @override
  String get settingsAppearanceShowThinkingProcess =>
      'Показать мыслительный процесс';

  @override
  String get settingsAppearanceShowRoleName =>
      'Показать имена пользовательских ответчиков';

  @override
  String get settingsAppearanceShowUserName => 'Показать имя пользователя';

  @override
  String get settingsAppearanceShowModelName => 'Имя модели Show';

  @override
  String get settingsAppearanceShowModelProvider =>
      'Показать модель провайдера';

  @override
  String get settingsAppearanceShowMessageTokenStats => 'Статистика Showken';

  @override
  String get settingsAppearanceShowMessageTimingStats =>
      'Показаны временные характеристики';

  @override
  String get settingsAppearanceShowMessageTimestamp =>
      'Время передачи сообщений';

  @override
  String get settingsAppearanceShowInputProcessingStatus =>
      'Показать состояние обработки ввода';

  @override
  String get settingsAppearanceResetTheme => 'Сброс настроек темы';

  @override
  String get settingsAppLanguageTitle => 'Язык приложения';

  @override
  String get settingsAppLanguageSystem => 'Как в системе';

  @override
  String get settingsAppLanguageDescription =>
      'Изменения вносятся немедленно, перезапуска не требуется.';

  @override
  String settingsAppLanguageSaveError(String error) {
    return 'Не удалось сохранить язык приложения: $error';
  }

  @override
  String get settingsAppearanceBubblesTab => 'Сообщения и пузыри';

  @override
  String get settingsAppearanceInteractionTab => 'Взаимодействие и питание';

  @override
  String get settingsAppearanceBubbleStyleSection => 'Локализация и стиль';

  @override
  String get settingsAppearanceBubbleFontSection =>
      'Шрифты в карточках сообщений';

  @override
  String get settingsAppearanceBubbleImageSection => 'Изображения Bubble';

  @override
  String get settingsAppearanceInteractionStatusSection => 'Процесс и статус';

  @override
  String get settingsAppearanceBackgroundEffectsSection => 'Визуальные эффекты';

  @override
  String get settingsAppearanceBackgroundVideoSection => 'Видео Playback';

  @override
  String get settingsAppearanceLivePreviewTitle => 'Предпросмотр';

  @override
  String get settingsAppearanceLivePreviewUserSample =>
      'Помогите мне организовать сегодняшний план работы.';

  @override
  String get settingsAppearanceLivePreviewAiSample =>
      'Я составила список основных задач, и мы готовы начать.';

  @override
  String get settingsAppearanceLivePreviewThinkingSample =>
      'Анализ контекста и приоритетов расписания.';

  @override
  String get settingsDataLogsSection => 'Диагностические журналы';

  @override
  String get settingsDataLogsDescription =>
      'Экспорт выбранного ядра и журналов этого клиента в качестве одного заказанного по времени .log файла, помеченного [CORE] / [CLIENT]. Журналы могут содержать конфиденциальные данные; обзор перед обменом.';

  @override
  String get settingsDataExportLogs => 'Экспорт диагностических журналов';

  @override
  String get settingsDataLogsExporting => 'Экспорт бревен...';

  @override
  String settingsDataLogsExportError(String error) {
    return 'Экспорт логарифма не удался: $error';
  }

  @override
  String settingsDataLogsExportPartial(String path) {
    return 'Спасенный для $pathОдин источник журнала не может быть прочитан; см. предупреждения в файле.';
  }

  @override
  String settingsDataOverviewLoadError(String error) {
    return 'Обзор данных загрузить не удалось: $error. Вы все равно можете экспортировать диагностические журналы.';
  }

  @override
  String get settingsDataRuntimeSection => 'Обзор данных';

  @override
  String get settingsDataCoreVersion => 'Текущая версия';

  @override
  String get settingsDataStorageSection => 'Место хранения';

  @override
  String get settingsDataStorageDescription =>
      'Переместите данные о времени выполнения и рабочем пространстве в независимо выбранные локальные папки.';

  @override
  String get settingsDataRuntimeRoot => 'Корень Runtime';

  @override
  String get settingsDataWorkspaceRoot => 'Корень рабочего пространства';

  @override
  String get settingsDataChooseStorageRoots => 'Редактировать места';

  @override
  String get settingsDataEditStorageRootsTitle =>
      'Редактировать места хранения';

  @override
  String get settingsDataStorageRootsRequired =>
      'Требуется корень времени выполнения и корень рабочего пространства.';

  @override
  String get storageDirectoriesMustDiffer =>
      'Выберите различные каталоги для хранения времени выполнения и рабочего пространства.';

  @override
  String get storageDirectoryTermuxUnsupported =>
      'Поставщик документов Termux не поддерживает локальные пути хранения.Выберите каталог в общем хранилище (например, Download или Documents) вместо частного каталога Termux.';

  @override
  String get storageDirectoryProviderUnsupported =>
      'Выбранный каталог не может быть решен на поддерживаемом локальном пути хранения.Выберите каталог в общем хранилище (например, Загрузка или Документы) или введите локальный путь, к которому может получить доступ это приложение.';

  @override
  String storageDirectorySelectionFailed(String error) {
    return 'Не удалось выбрать каталог: $error';
  }

  @override
  String get settingsDataStorageConfirmTitle => 'Изменить место хранения';

  @override
  String get settingsDataStorageConfirmMessage =>
      'Данные о времени выполнения и рабочем пространстве будут скопированы в выбранные каталоги, и приложение будет использовать их после перезагрузки.';

  @override
  String get settingsDataStorageConfirmAction => 'Изменить местоположение';

  @override
  String get settingsDataStorageChanged =>
      'Место хранения изменилось. Перезагрузите приложение, чтобы использовать его.';

  @override
  String settingsDataStorageChangeError(String error) {
    return 'Изменение места хранения не удалось: $error';
  }

  @override
  String get settingsDataInputTokens => 'Ввод';

  @override
  String get settingsDataOutputTokens => 'выход';

  @override
  String get settingsDataResetTokenStats => 'Статистика сброса';

  @override
  String get settingsUsageReportResetConfirmation =>
      'Это навсегда удаляет все сохраненные записи об использовании модели. Ваши разговоры сохраняются.';

  @override
  String get settingsDataDetailedStatsDescription =>
      'Статистика рассчитывается на основе выделенных записей запроса модели.';

  @override
  String get settingsDataDetailedStatsEmpty =>
      'Пока нет подробных записей об использовании';

  @override
  String settingsDataDetailedStatsDateRange(String start, String end) {
    return '$start до $end';
  }

  @override
  String get settingsDataDetailedStatsSourceLabel =>
      'Типовые запрашиваемые данные';

  @override
  String get settingsDataDetailedStatsHistoricalTotal => 'Исторический тотал';

  @override
  String get settingsDataDetailedStatsRangeAll => 'Все';

  @override
  String get settingsDataDetailedStatsRangeLast7Days => '7 дней';

  @override
  String get settingsDataDetailedStatsRangeLast30Days => '30 дней';

  @override
  String get settingsDataDetailedStatsRangeCustom => 'обычай';

  @override
  String get settingsDataDetailedStatsCustomRangePickerTitle =>
      'Выберите диапазон дат статистики';

  @override
  String get settingsDataDetailedStatsNoDataInRange =>
      'Никаких данных в этом диапазоне';

  @override
  String get settingsDataDetailedStatsNoRankRows =>
      'Нет данных ранжирования в этом диапазоне';

  @override
  String get settingsDataDetailedStatsFunctionModels => 'Функциональные модели';

  @override
  String get settingsDataDetailedStatsFunctionModelPieTitle =>
      'Функция распределения моделей';

  @override
  String get settingsDataDetailedStatsTopFunctionModelsTitle =>
      'Функциональная модель ранжирования';

  @override
  String get settingsDataDetailedStatsTopFunctionModelsSubtitle =>
      'Наибольшее общее потребление токенов по функциональной модели';

  @override
  String get settingsDataDetailedStatsSourceChat => 'Чат-ответ';

  @override
  String get settingsDataDetailedStatsSourceToolResult =>
      'Реакция на инструментальные результаты';

  @override
  String get settingsDataDetailedStatsSourceSummary => 'Резюме поколения';

  @override
  String get settingsDataDetailedStatsSourceTitleGeneration =>
      'Поколение Title';

  @override
  String get settingsDataDetailedStatsTotalRequests => 'Общие запросы';

  @override
  String get settingsDataDetailedStatsCachedInput => 'Кэшированный вход';

  @override
  String get settingsDataDetailedStatsActiveDays => 'Активные дни';

  @override
  String get settingsDataDetailedStatsChats => 'Беседы';

  @override
  String get settingsDataDetailedStatsProviders => 'Провайдеры';

  @override
  String get settingsDataDetailedStatsModels => 'Модели';

  @override
  String get settingsDataDetailedStatsUnknownTokenRecords =>
      'Записи с неизвестными токенами';

  @override
  String get settingsDataDetailedStatsHeatmapTitle =>
      'Использование тепловой карты';

  @override
  String get settingsDataDetailedStatsHeatmapSubtitle =>
      'Ежедневная интенсивность токенов в выбранном диапазоне';

  @override
  String get settingsDataDetailedStatsHeatmapTapHint =>
      'Нажмите на ячейку, чтобы просмотреть детали';

  @override
  String settingsDataDetailedStatsHeatmapDayDetail(
    String date,
    String tokens,
    String requests,
  ) {
    return '$date используется $tokens токены · $requests запросы';
  }

  @override
  String get settingsDataDetailedStatsHeatmapLow => 'меньше';

  @override
  String get settingsDataDetailedStatsHeatmapHigh => 'Больше';

  @override
  String get settingsDataDetailedStatsDailyUsageTitle =>
      'Ежедневные тенденции использования';

  @override
  String get settingsDataDetailedStatsDailyUsageSubtitle =>
      'Отсчет запросов по дням';

  @override
  String get settingsDataDetailedStatsRequestsSeries => 'Запросы';

  @override
  String get settingsDataDetailedStatsInputOutputTitle =>
      'Тенденция потребления вводимых/выходных ресурсов';

  @override
  String get settingsDataDetailedStatsInputOutputSubtitle =>
      'Ежедневные изменения токенов для ввода и вывода';

  @override
  String get settingsDataDetailedStatsProviderPieTitle =>
      'Распределение поставщиков';

  @override
  String get settingsDataDetailedStatsModelPieTitle => 'Модель распределения';

  @override
  String get settingsDataDetailedStatsChatPieTitle =>
      'Распределение разговоров';

  @override
  String get settingsDataDetailedStatsTotalTokens => 'Токены Total';

  @override
  String get settingsDataDetailedStatsTopRequestsTitle =>
      'Пик однократного запроса';

  @override
  String get settingsDataDetailedStatsTopRequestsSubtitle =>
      'Наибольшее потребление токенов от индивидуальных звонков';

  @override
  String get settingsDataDetailedStatsTopChatsTitle => 'Лучшие разговоры';

  @override
  String get settingsDataDetailedStatsTopChatsSubtitle =>
      'Самое высокое общее потребление токенов по разговору';

  @override
  String get settingsDataDetailedStatsOther => 'другой';

  @override
  String settingsDataDetailedStatsInputOutputSummary(
    String input,
    String output,
    String chatTitle,
    String time,
  ) {
    return 'Ввод $input · Выход $output · $chatTitle · $time';
  }

  @override
  String settingsDataDetailedStatsRequestModelSummary(
    int requests,
    int models,
  ) {
    return '$requests запросы · $models модели';
  }

  @override
  String settingsDataDetailedStatsRequestCountSummary(int requests) {
    return '$requests Просьбы';
  }

  @override
  String get settingsDataDetailedStatsUnlabeledProvider =>
      'Немаркированный поставщик';

  @override
  String get settingsDataDetailedStatsUnlabeledModel =>
      'Немаркированная модель';

  @override
  String get settingsDataDetailedStatsUntitledChat => 'Безымянный разговор';

  @override
  String get settingsDataBackupSection =>
      'Резервное копирование и восстановление';

  @override
  String get settingsDataChatHistoriesBackup => 'Чатовые данные';

  @override
  String get settingsDataChatHistoriesBackupDescription =>
      'Резервное копирование всех чатов и сообщений. Восстановление обновлений или создание чатов по идентификатору чата.';

  @override
  String get settingsDataModelConfigsBackup => 'Типовые параметры';

  @override
  String get settingsDataModelConfigsBackupDescription =>
      'Резервное копирование всех настроек модели, включая параметры модели и API ключевые пулы.';

  @override
  String settingsDataBackupCount(int count) {
    return '$count Предметы';
  }

  @override
  String get settingsDataExportBackupJson => 'Резервное копирование экспорта';

  @override
  String get settingsDataImportBackupJson => 'Восстановление данных';

  @override
  String settingsDataBackupImportResult(
    int newCount,
    int updatedCount,
    int skippedCount,
  ) {
    return 'Восстановление завершено: $newCount новый, $updatedCount обновленный, $skippedCount пропущенный.';
  }

  @override
  String settingsDataBackupImportError(String error) {
    return 'Восстановление провалилось: $error';
  }

  @override
  String settingsDataBackupExportError(String error) {
    return 'Экспорт провалился: $error';
  }

  @override
  String get settingsDataSnapshotBackupTitle => 'Полный снимок';

  @override
  String get settingsDataExportRawSnapshot => 'Экспортировать полный снимок';

  @override
  String get settingsDataImportRawSnapshot => 'Восстановить полный снимок';

  @override
  String get settingsDataExportRawSnapshotDescription =>
      'Сохранить чаты, данные плагинов, настройки моделей и локальные файлы в файл .opsnapshot.';

  @override
  String get settingsDataDatabaseBackup => 'Резервное копирование базы данных';

  @override
  String get settingsDataDatabaseBackupDescription =>
      'Сохраните копию базы данных автоматически каждый день или вручную в любое время, сохраняя 10 последних резервных копий. Прикрепления и файлы рабочего пространства хранятся отдельно.';

  @override
  String get settingsDataBackupScheduled => 'Ежедневное подкрепление включено';

  @override
  String get settingsDataBackupUnavailable =>
      'Выберите доступную папку для включения ежедневных резервных копий';

  @override
  String get settingsDataBackupNow => 'Назад сейчас';

  @override
  String get settingsDataBackupSaved =>
      'Резервное копирование базы данных сохранено.';

  @override
  String get settingsDataRecoverySection => 'Восстановление данных';

  @override
  String get settingsDataRestoreDatabaseDescription =>
      'Выберите датированную резервную копию базы данных. Восстановленные данные становятся источником истины для синхронизации с другими устройствами.';

  @override
  String get settingsDataRestoreArchiveDescription =>
      'Замените текущие данные времени выполнения полным снимком Operit2 и перезапустите приложение.';

  @override
  String get settingsDataImportSection => 'Импортные данные';

  @override
  String get settingsDataImportOperit1Description =>
      'Просмотрите снимок Operit1 перед миграцией чатов, настроек модели и файлов.';

  @override
  String get settingsDataImportChatJson => 'Импортный чат JSON';

  @override
  String get settingsDataImportChatJsonDescription =>
      'Добавьте чаты и обновите существующие чаты с соответствующими идентификаторами.';

  @override
  String get settingsDataImportModelJson => 'Настройки импортной модели JSON';

  @override
  String get settingsDataImportModelJsonDescription =>
      'Добавьте настройки поставщика моделей и обновите существующие поставщики с соответствующими идентификаторами.';

  @override
  String get settingsDataImportAction => 'Импортировать';

  @override
  String get settingsDataReadingSnapshot => 'Скриншоты Reading snapshot';

  @override
  String get settingsDataPreparingPreview =>
      'Подготовка предварительного просмотра';

  @override
  String settingsDataOperit1ImportResult(int chatCount, int messageCount) {
    return '$chatCount чаты и $messageCount сообщения.';
  }

  @override
  String get settingsDataExportSection => 'Экспортные файлы';

  @override
  String get settingsDataExportChatJson => 'Экспортный чат JSON';

  @override
  String get settingsDataExportModelJson => 'Параметры экспортной модели JSON';

  @override
  String settingsDataSnapshotBytes(int bytes) {
    return 'Размер изображения: $bytes байт';
  }

  @override
  String get settingsDataSnapshotImported => 'Снимок восстановлен.';

  @override
  String settingsDataSnapshotExportError(String error) {
    return 'Экспорт снимка не удался: $error';
  }

  @override
  String settingsDataSnapshotImportError(String error) {
    return 'Восстановление снимка провалилось: $error';
  }

  @override
  String get settingsDataSnapshotRestoreConfirmTitle =>
      'Восстановить полный снимок';

  @override
  String settingsDataSnapshotRestoreConfirmMessage(
    int formatVersion,
    int fileCount,
    String createdAt,
    int bytes,
  ) {
    return 'Восстановление заменит текущие данные времени выполнения.\nФормат версии: $formatVersion\nФайлы: $fileCount\nСоздано: $createdAt\nРазмер изображения: $bytes байт';
  }

  @override
  String get settingsDataSnapshotRestoreConfirmAction => 'Восстановить';

  @override
  String get settingsDataImportOperit1Snapshot => 'Импорт из Operit1';

  @override
  String get settingsDataOperit1SnapshotImported =>
      'Снимок Operit1 импортируется.';

  @override
  String settingsDataOperit1SnapshotImportError(String error) {
    return 'Импорт снимков Operit1 не удался: $error';
  }

  @override
  String settingsDataOperit1SnapshotImportConfirmMessage(
    String fileName,
    int formatVersion,
    String chatModelId,
    int chatCount,
    int messageCount,
    int fileCount,
    int byteCount,
  ) {
    return 'Импортируйте этот снимок Operit1 в текущее время выполнения.\nФайл: $fileName\nФормат версии: $formatVersion\nМодель чата: $chatModelId\nЧаты: $chatCount; сообщения: $messageCount\nРесурсные файлы: $fileCount\nРазмер изображения: $byteCount байт';
  }

  @override
  String get settingsDataOperit1SnapshotImportAction => 'Импортировать';

  @override
  String get settingsDataAdvancedBackupOptions => 'Расширенные варианты';

  @override
  String get settingsDataAdvancedBackupOptionsDescription =>
      'Единый пункт JSON Экспорт и восстановление';

  @override
  String get settingsRuntimeNetworkControl => 'Контроль сети';

  @override
  String get settingsRuntimeNetworkControlDescription =>
      'Управление идентификаторами и разрешениями устройств и деятельность по обзору';

  @override
  String get settingsRuntimeIdentitiesAndPermissions =>
      'Идентификационные данные и разрешения';

  @override
  String get settingsRuntimeControlInitialize => 'Инициировать контроль';

  @override
  String get settingsRuntimeControlRoles => 'Роли';

  @override
  String get settingsRuntimeControlIdentities => 'Идентичность';

  @override
  String get settingsRuntimeControlAuditAccepted => 'прикладной';

  @override
  String get settingsRuntimeControlAuditRejected => 'отвергнутый';

  @override
  String get settingsRuntimeControlAuditIssuer => 'Запрошенный';

  @override
  String get settingsRuntimeControlAuditDetails => 'Технические детали';

  @override
  String get settingsRuntimeControlAuditBootstrap =>
      'Настроить начальные разрешения пространства';

  @override
  String get settingsRuntimeControlAuditAdmit => 'Признать устройство';

  @override
  String get settingsRuntimeControlAuditMerge =>
      'Объединить пространства устройств';

  @override
  String get settingsRuntimeControlAuditPolicy =>
      'Обновление политики разрешений';

  @override
  String get settingsRuntimeControlAudit => 'Деятельность';

  @override
  String get settingsRuntimeControlAddRole => 'Новая идентичность';

  @override
  String get settingsRuntimeControlGrantRole => 'Грантовая роль';

  @override
  String get settingsRuntimeControlAddIdentity => 'Добавить идентичность';

  @override
  String get settingsRuntimeControlBindDevice => 'Связанное устройство';

  @override
  String get settingsRuntimeControlRoleName => 'Имя личности';

  @override
  String get settingsRuntimeControlCapabilities =>
      'Действия, которые может выполнять эта личность';

  @override
  String get settingsRuntimeControlManagedDevices =>
      'Устройства, которыми может управлять эта роль (пустые = все)';

  @override
  String get settingsRuntimeControlIdentityName => 'Имя личности';

  @override
  String get settingsRuntimeControlDeviceId => 'ID устройства';

  @override
  String get settingsRuntimeControlNoAudit =>
      'Пока нет активности. Здесь появятся изменения в идентификации и устройстве.';

  @override
  String settingsRuntimeControlAuditCount(int count) {
    return '$count Записи';
  }

  @override
  String get settingsRuntimeControlNoBindings =>
      'Никаких связываний с устройством';

  @override
  String get settingsRuntimeControlGranted => 'Предоставленный';

  @override
  String get settingsRuntimeControlRevoked => 'отозванный';

  @override
  String get settingsRuntimeControlRemoveDevice => 'Удалить устройство';

  @override
  String get settingsRuntimeControlDisconnectDevice => 'Изолирующее устройство';

  @override
  String get settingsRuntimeControlRemoved => 'Удаленный';

  @override
  String get settingsRuntimeControlDisconnected => 'изолированный';

  @override
  String get settingsRuntimeControlAdmitDevice => 'Изоляция лифта';

  @override
  String get settingsRuntimeControlAllDevices => 'Все устройства';

  @override
  String get settingsRuntimeControlManages => 'управляющий';

  @override
  String get settingsRuntimeControlLocalIdentity => 'Это устройство';

  @override
  String get settingsRuntimeControlCurrentIdentity => 'Нынешняя идентичность';

  @override
  String get settingsRuntimeControlCurrentCapabilities => 'Разрешения';

  @override
  String get settingsRuntimeControlManageIdentities =>
      'Управление идентичностями';

  @override
  String get settingsRuntimeControlAssignIdentity =>
      'Настройка идентификатора устройства';

  @override
  String get settingsRuntimeControlClearIdentity =>
      'Перезагрузить идентификатор по умолчанию';

  @override
  String get settingsRuntimeControlDeviceAdmitted =>
      'Изоляция поднята, ожидая, когда устройство восстановится';

  @override
  String get settingsRuntimeControlIdentityResetDone =>
      'Идентификационный сброс для пользователя по умолчанию';

  @override
  String get settingsRuntimeControlIdentityDefinitions =>
      'Разрешения на идентификацию';

  @override
  String settingsRuntimeControlIdentityCount(int count) {
    return '$count Идентичность';
  }

  @override
  String get settingsRuntimeControlIdentityAssignment => 'Идентичное задание';

  @override
  String get settingsRuntimeControlNoIdentity =>
      'Никаких удостоверений личности';

  @override
  String get settingsRuntimeControlOnline => 'Онлайн';

  @override
  String get settingsRuntimeControlOffline => 'Оффлайн';

  @override
  String get settingsRuntimeControlCapabilityAll => 'Все остальное';

  @override
  String get settingsRuntimeControlCapabilityAuditRead =>
      'Просмотр истории аудита';

  @override
  String get settingsRuntimeControlCapabilityNetworkRelay =>
      'Ретрансляция сетевого трафика';

  @override
  String get settingsRuntimeControlCapabilityStorageProvide =>
      'Хранить общие реплики данных';

  @override
  String get settingsRuntimeControlCapabilityRuntimeExecute =>
      'Исполнитель: Host Core';

  @override
  String get settingsRuntimeControlCapabilityViewDevices =>
      'Просмотр устройств и текущие идентификаторы';

  @override
  String get settingsRuntimeControlCapabilityApproval => 'Утвердить разрешения';

  @override
  String chatRoutePermissionDenied(Object targetNodeId, Object capability) {
    return 'Отказ в разрешении: целевое устройство $targetNodeId не имеет возможности $capability.';
  }

  @override
  String get settingsRuntimeControlRoleAdministrator => 'Администратор';

  @override
  String get settingsRuntimeControlRoleRelay => 'Узел-ретранслятор';

  @override
  String get settingsRuntimeControlRoleEdge => 'Краевой узел';

  @override
  String get settingsRuntimeControlRoleUser => 'Пользователь';

  @override
  String get pluginLoadingTitle => 'загрузка';

  @override
  String get pluginLoadingSkip => 'Пропустить';

  @override
  String get pluginLoadingCollapse => 'Крах';

  @override
  String pluginLoadingStatus(int started, int total) {
    return 'Начало: $started / $total';
  }

  @override
  String pluginLoadingCurrentTask(String task) {
    return 'Загрузка $task';
  }

  @override
  String get pluginLoadingSuccess => 'загруженный';

  @override
  String get pluginLoadingFailed => 'неудачник';

  @override
  String get pluginLoadingWaiting => 'Ждать';

  @override
  String get pluginLoadingKindPackage => 'Пакет';

  @override
  String get pluginLoadingKindPlugin => 'Плагин';

  @override
  String get pluginLoadingKindMcp => 'MCP';

  @override
  String get pluginLoadingCompleteSuccess => 'Все пакеты и плагины загружены';

  @override
  String get pluginLoadingCompleteWithFailures =>
      'Некоторые пакеты или плагины не загружаются';

  @override
  String get pluginLoadingNoLogs => 'Никаких журналов';

  @override
  String get chatRouteLocal => 'местный';

  @override
  String chatRouteRemote(String platform) {
    return 'Удаленное $platform';
  }

  @override
  String chatRouteRemoteOffline(String platform) {
    return 'Удаленное $platform офлайн';
  }

  @override
  String get chatRouteLoading => 'Загрузка исполнительного устройства';

  @override
  String get chatRouteUnknown => 'Статус устройства исполнения неизвестен';

  @override
  String get chatRouteClaimHostPrompt =>
      'Хост устройства для этого чата не найден. Переключите его на это устройство?';

  @override
  String get chatRouteClaimHostYes => 'Да';

  @override
  String get chatRouteClaimHostNo => 'Нет';

  @override
  String edgePairingCodeTitle(String deviceName) {
    return 'Введите парный код для $deviceName';
  }

  @override
  String get edgePairingCodeHint =>
      'Прочитайте шестизначный код, показанный устройством.';

  @override
  String get chatMessageResponse => 'Ответ';

  @override
  String get chatMessagePrompt => 'быстро';

  @override
  String chatMessagePromptBy(String sender) {
    return 'Быстрый $sender';
  }

  @override
  String chatMessageTokensTooltip(String input, String output) {
    return 'Токены: ↑$input · ↓$output';
  }

  @override
  String chatMessageTokensCachedTooltip(
    String input,
    String cached,
    String output,
  ) {
    return 'Токены: ↑$input (кэшируется: $cached) · ↓$output';
  }

  @override
  String chatMessageTimingTooltip(String wait, String output) {
    return 'Время: $wait ждать · $output выход';
  }

  @override
  String chatMessageTimeTooltip(String time) {
    return 'Время: $time';
  }

  @override
  String get chatMessageInfoDialogTitle => 'Подробности сообщения';

  @override
  String get chatMessageDeleteConfirmTitle => 'Подтвердить удаление';

  @override
  String get chatMessageDeleteConfirmMessage => 'Удалить это сообщение?';

  @override
  String chatMessageSender(String sender) {
    return 'Отправитель: $sender';
  }

  @override
  String chatMessageTimestamp(String timestamp) {
    return 'Таймстэмп: $timestamp';
  }

  @override
  String chatMessageRole(String roleName) {
    return 'Ответчик: $roleName';
  }

  @override
  String chatMessageModel(String modelName) {
    return 'Модель: $modelName';
  }

  @override
  String chatMessageProvider(String provider) {
    return 'Поставщик: $provider';
  }

  @override
  String chatMessageTokensInput(String count) {
    return 'Токены ввода: $count';
  }

  @override
  String chatMessageTokensCached(String count) {
    return 'Кэшированные входные токены: $count';
  }

  @override
  String chatMessageTokensOutput(String count) {
    return 'Выходные токены: $count';
  }

  @override
  String chatMessageWaitDuration(String duration) {
    return 'Продолжительность ожидания: $duration';
  }

  @override
  String chatMessageOutputDuration(String duration) {
    return 'Продолжительность выхода: $duration';
  }

  @override
  String chatMessageTokenSpeed(String speed) {
    return 'Скорость токена: $speed';
  }

  @override
  String chatMessageCacheShort(String count) {
    return 'кэш $count';
  }

  @override
  String chatMessageCacheHitRate(String rate) {
    return 'Скорость попадания кэша: $rate';
  }

  @override
  String get settingsPeerPortModeHelp =>
      'По умолчанию система назначает доступный порт, и обнаружение локальной сети рекламирует его. фиксированный режим использует введенный адрес прослушивания и порт и сообщает об ошибке, если порт занят.';

  @override
  String get settingsPeerPortMode => 'Распределение портов';

  @override
  String get settingsPeerPortModeFixed =>
      'Адрес фиксированного прослушивания и порт';

  @override
  String get settingsPeerPortModeAutomatic => 'Автоматический порт';

  @override
  String get settingsPeerAdvanced => 'Расширенные варианты';

  @override
  String get settingsPeerDiscoveryUnavailable =>
      'Этот хост не может рекламировать слушателей в локальной сети. Прямые соединения остаются доступными для поддерживаемых транспортов.';

  @override
  String settingsPeerTransportUnavailable(String transport) {
    return '$transport Слушание не поддерживается этим Ведущим.';
  }

  @override
  String get settingsPeerTransportHelp =>
      'Прослушивающий транспортирует (несколько вариантов выбора). HTTP, WebSocket и TCP совместно используют один порт прослушивания и могут свободно комбинироваться. Bluetooth требует поддержки платформы. Очистить все варианты и отключить обнаружение, чтобы прекратить прослушивание. Изменение настроек прерывает существующие соединения. Отключение обнаружения само по себе не останавливает прямые соединения.';

  @override
  String get settingsPeerBindAddress => 'Слушайте IP-адрес';

  @override
  String get settingsPeerBindAddressHelp =>
      'Пример: 0.0.0.0 для доступа к локальной сети; также поддерживаются адреса IPv6.';

  @override
  String get settingsPeerBindPort => 'Слушайте порт';

  @override
  String get settingsPeerBindPortHelp =>
      'Порт, используемый в режиме фиксированного прослушивания.';

  @override
  String get settingsPeerBindPortAutomaticHelp =>
      'Система назначает доступный порт. Настоящий порт появляется после запуска.';

  @override
  String get settingsPeerDiscoveryNeedsTransport =>
      'Выберите, по крайней мере, один транспорт перед открытием.';

  @override
  String get settingsPeerAddressRequired => 'Введите IP-адрес прослушивания.';

  @override
  String get settingsPeerPortRequired => 'Вход в порт с 1 по 65535.';

  @override
  String get settingsPeerApplied => 'Применяются настройки слушателя.';

  @override
  String settingsPeerRestoreFailed(String error) {
    return 'Не удалось восстановить предыдущих слушателей: $error';
  }

  @override
  String get settingsPeerCodeInstructions =>
      'Введите этот код на другом устройстве, чтобы закончить спаривание. Он истекает через пять минут. Не делитесь им с незнакомцами.';

  @override
  String get settingsPeerSixDigitCode =>
      'Введите шестизначный код сопряжения, показанный на приемном устройстве.';

  @override
  String get spaceJoinRequests => 'Space присоединяется к запросам';

  @override
  String spaceJoinReviewer(String name) {
    return 'Рецензент: $name';
  }

  @override
  String get spaceJoinWaitingReviewer =>
      'Ждать, когда авторизованный рецензент выйдет в интернет';

  @override
  String get spaceJoinPending => 'В ожидании одобрения';

  @override
  String get spaceJoinApproving => 'Решение обрабатывается';

  @override
  String get spaceJoinApproved => 'Утверждено · Завершение присоединения';

  @override
  String get spaceJoinJoined => 'Присоединился';

  @override
  String get spaceJoinRejected => 'отвергнутый';

  @override
  String get spaceJoinCancelled => 'отменено';

  @override
  String get spaceJoinExpired => 'просроченный';

  @override
  String get spaceJoinSubmit => 'Отправить запрос';

  @override
  String get spaceJoinApprovalTitle => 'Запрос на вступление в пространство';

  @override
  String spaceJoinApprovalDescription(String name, String space) {
    return '$name запрашивает доступ к пространству «$space». До подтверждения данные пространства не передаются.';
  }

  @override
  String get spaceJoinApprove => 'Разрешить';

  @override
  String get spaceJoinReject => 'Отклонить';

  @override
  String get spaceJoinRetry => 'Отправить ещё раз';

  @override
  String get spaceJoinKeepWaiting => 'Ждать в фоне';

  @override
  String get spaceJoinCancel => 'Отменить запрос';

  @override
  String get spaceJoinCancelFailed =>
      'Не удалось подтвердить отмену. Проверьте соединение или повторите попытку позже.';

  @override
  String get spaceJoinRefreshingFailed =>
      'Устройство пока недоступно. Запрос сохранён и будет отправлен повторно.';

  @override
  String get spaceJoinAssignmentChanged =>
      'Запрос передан другому устройству или уже обработан.';

  @override
  String get spaceJoinProgressTitle => 'Запрос на вступление в пространство';

  @override
  String get spaceJoinSending => 'Отправка запроса…';

  @override
  String get spaceJoinSubmitFailed =>
      'Не удалось отправить запрос. Проверьте соединение и попробуйте ещё раз.';

  @override
  String get spaceJoinNoDataYet =>
      'До подтверждения текущее пространство не изменится. Можно закрыть это окно и продолжить ждать в фоне.';

  @override
  String get deviceSpaceAddDevice => 'Добавить устройство';

  @override
  String get deviceSpaceDevices => 'Устройства';

  @override
  String get deviceSpaceMemberNotPaired => 'В пространстве · без сопряжения';

  @override
  String get deviceSpaceMemberPaired => 'В пространстве · сопряжено';

  @override
  String get deviceSpaceNotPaired => 'Без сопряжения';

  @override
  String get deviceSpaceMember => 'Участник пространства';

  @override
  String get deviceSpaceNonMember => 'Вне этого пространства';

  @override
  String get deviceSpaceReachable => 'Доступно';

  @override
  String get deviceSpaceUnreachable => 'Сейчас недоступно';

  @override
  String get deviceSpacePairedOnly => 'Сопряжено';

  @override
  String get deviceSpaceDirectLink => 'Прямое соединение';

  @override
  String deviceSpaceRelayHops(int hops) {
    return 'Переходов: $hops';
  }

  @override
  String get deviceSpaceRelayPath => 'Маршрут';

  @override
  String get deviceSpaceLocalDevice => 'Это устройство';

  @override
  String get deviceSpaceManageDevice => 'Управление устройством';

  @override
  String get deviceSpaceConnectDirect => 'Выполнить сопряжение';

  @override
  String get deviceSpaceConnectDirectHint =>
      'Устройство уже в этом пространстве. Сопряжение устанавливает доверенную связь, повторно вступать в пространство не нужно. Без сопряжения связь возможна автоматически или через другие устройства. Введите шестизначный код с другого устройства.';

  @override
  String get deviceSpaceUpdateEndpoint => 'Изменить адрес сопряжения';

  @override
  String get deviceSpaceUpdateEndpointLabel => 'Адрес сопряжения';

  @override
  String get deviceSpaceUpdateEndpointHint =>
      'Например, ws://host:port/link или host:port. Укажите текущий порт другого устройства.';

  @override
  String get deviceSpaceUpdateEndpointSaved => 'Адрес сопряжения обновлён';

  @override
  String deviceSpaceDirectLinkEstablished(String device) {
    return 'Сопряжено с устройством: $device';
  }

  @override
  String get deviceSpaceUnpair => 'Разорвать сопряжение';

  @override
  String get deviceSpaceMore => 'Другие действия';

  @override
  String get deviceSpaceConnectionSettings => 'Настройки подключения';

  @override
  String get deviceSpaceViewRequest => 'Посмотреть запрос';

  @override
  String get devicePickerNearby => 'Устройства поблизости';

  @override
  String devicePickerDiscoveryFailed(String error) {
    return 'Не удалось найти устройства поблизости: $error';
  }

  @override
  String get devicePickerEmpty => 'Нет устройств для подключения';

  @override
  String get devicePickerHint =>
      'Выберите устройство в локальной сети или через ретранслятор и введите отображаемый на нём код сопряжения.';

  @override
  String get devicePickerManual => 'Подключиться по адресу';

  @override
  String get deviceSpaceMyRequests => 'Мои запросы';

  @override
  String get deviceSpaceMyReviews => 'Ожидают моего решения';

  @override
  String get deviceSpaceNoRequests => 'Запросов нет';

  @override
  String get workspaceUndo => 'Отменить';

  @override
  String get workspaceRedo => 'Повторить';

  @override
  String workspaceInsertSymbol(String symbol) {
    return 'Вставить $symbol';
  }

  @override
  String get settingsAppearanceThemeConfig => 'Конфигурация темы';

  @override
  String get settingsAppearanceThemeConfigCustom => 'Несвязанный внешний вид';

  @override
  String get settingsAppearanceThemeConfigCreate => 'Новая конфигурация темы';

  @override
  String get settingsAppearanceThemeConfigRename => 'Конфигурация темы Name';

  @override
  String get settingsAppearanceThemeConfigDelete =>
      'Удалить неактивную конфигурацию темы';

  @override
  String get settingsAppearanceThemeConfigName => 'Название темы';

  @override
  String get settingsAppearanceThemeConfigNameRequired => 'Введите имя темы';

  @override
  String get settingsAppearanceThemeConfigCustomHint =>
      'Создайте тему, чтобы сохранить свой внешний вид. Нажмите на карту, чтобы переключиться; выберите Edit для настройки.';

  @override
  String get settingsAppearanceThemeConfigEditingHint =>
      'Нажмите на карту, чтобы поменять темы. Ярлыки режима изменяют только текущую тему. Редактирование сохраняется автоматически.';

  @override
  String settingsAppearanceThemeConfigFailed(String detail) {
    return 'Тематическая операция провалилась: $detail';
  }

  @override
  String get settingsRuntimeControlEditRole => 'Редактировать роль';

  @override
  String get settingsRuntimeControlDeleteRole => 'Исключить роль';

  @override
  String settingsRuntimeControlDeleteRoleTitle(String roleName) {
    return 'Удалить роль $roleName?';
  }

  @override
  String get settingsRuntimeControlDeleteRoleMessage =>
      'Устройства, выполняющие эту роль, возвращаются к идентификатору пользователя по умолчанию.';

  @override
  String get settingsAppearanceThemeConfigSource => 'Создавать из';

  @override
  String get settingsAppearanceThemeConfigFromDefaults => 'Внешний вид Default';

  @override
  String get settingsAppearanceThemeConfigFromCurrent => 'Нынешнее появление';

  @override
  String settingsAppearanceThemeConfigInherit(String name) {
    return 'Наследство: $name';
  }

  @override
  String settingsAppearanceThemeConfigFromTemplate(String name) {
    return 'Шаблон: $name';
  }

  @override
  String get settingsAppearanceThemeConfigDefaultsHint =>
      'Начать со стандартных настроек приложения';

  @override
  String get settingsAppearanceThemeConfigCurrentHint =>
      'Копируйте свою текущую внешность';

  @override
  String get settingsAppearanceThemeConfigSavedSources =>
      'Наследовать сохраненную конфигурацию';

  @override
  String get settingsAppearanceThemeConfigPluginSources =>
      'Используйте шаблон плагина';

  @override
  String get settingsAppearanceThemeConfigSourceHint =>
      'Шаблоны поставляются из установленных плагинов.Новые конфигурации можно редактировать самостоятельно и использовать существующую синхронизацию внешнего вида.';

  @override
  String get settingsAppearanceLoadFailed =>
      'Невозможность загрузить внешний вид';

  @override
  String get settingsAppearanceRepairHint =>
      'Ваш сохраненный внешний вид не был заменен. Повторите после ремонта его ресурсов или явно сбросьте внешний вид. Сброс сохраняет ваш аватар и сохраненные конфигурации и выбирает пользовательский внешний вид.';

  @override
  String settingsAppearanceAssetBackgroundFailed(String reference) {
    return 'Фоновое изображение не могло быть загружено. Используя фон по умолчанию ($reference).';
  }

  @override
  String settingsAppearanceAssetVideoFailed(String reference) {
    return 'Фоновое видео не воспроизводилось. Используя фон по умолчанию ($reference).';
  }

  @override
  String settingsAppearanceAssetBubbleFailed(String reference) {
    return 'Изображение пузыря не может быть загружено с использованием цвета пузыря по умолчанию ($reference).';
  }

  @override
  String settingsAppearanceAssetPreviousRetained(String reference) {
    return 'Этот тематический ресурс не может быть загружен. Сохранение предыдущего изображения или мультимедиа ($reference); другие настройки темы по-прежнему применяются.';
  }

  @override
  String get settingsAppearanceAssetRetry => 'Повторить';

  @override
  String get settingsAppearanceAssetReimportHint =>
      'Если повторное использование не помогает, выберите и импортируйте читаемое изображение или воспроизводимое видео снова.';

  @override
  String settingsAppearanceAssetImportFailed(String reason) {
    return 'Ресурс фона не применялся: $reason Пожалуйста, выберите читаемое изображение или воспроизводимое видео.';
  }

  @override
  String get settingsAppearanceRetry => 'Повторить';

  @override
  String get settingsAppearanceResetAfterError => 'Обнулить внешний вид';

  @override
  String get backgroundWorkIdle => 'Работа не выполняется';

  @override
  String get backgroundWorkRunningCount => 'задач выполняется';

  @override
  String get backgroundWorkWaiting => 'В ожидании вашего подтверждения';

  @override
  String get backgroundWorkWaitingCount => 'в ожидании подтверждения';

  @override
  String get backgroundWorkCompleted => 'Завершено';

  @override
  String get backgroundWorkFailed =>
      'Неудачные — открыты для просмотра деталей';

  @override
  String get backgroundWorkCancelled => 'Остановлено';

  @override
  String get backgroundWorkProcessing => 'Подготовка';

  @override
  String get backgroundWorkConnecting => 'Подключение';

  @override
  String get backgroundWorkReceiving => 'Написать ответ';

  @override
  String get backgroundWorkTool => 'Запуск инструмента';

  @override
  String get backgroundWorkToolResult => 'Результаты обработки инструмента';

  @override
  String get backgroundWorkSummarizing => 'Организационный контекст';

  @override
  String get backgroundWorkPlan => 'Выполнение плана';

  @override
  String get backgroundWorkOpen => 'Посмотреть разговор';

  @override
  String get backgroundWorkReview => 'Обзор';

  @override
  String get backgroundWorkStop => 'Остановить';

  @override
  String get localModelsDeviceOnly => 'Хранится на этом устройстве';

  @override
  String get localModelsDeviceOnlyDescription =>
      'Весы, прогресс загрузки и записи установки остаются на этом устройстве и исключаются из синхронизации Space. Чаты могут направлять вывод на устройство с моделью.';

  @override
  String get localModelsRunChat => 'Запуск и настройка';

  @override
  String get localModelsUseForChat => 'Используйте для чата';

  @override
  String get localModelsChatActivated => 'Выбрано в качестве модели чата';

  @override
  String get localModelsPrompt => 'Введите скорую';

  @override
  String get localModelsGenerate => 'генерировать';

  @override
  String get localModelsGenerating => 'Генерировать...';

  @override
  String get localModelsThreads => 'CPU потоки';

  @override
  String get localModelsContextSize => 'Размер контекста (токены)';

  @override
  String get localModelsBatchSize => 'Размер партии';

  @override
  String get localModelsUnload => 'Модель разгрузки';

  @override
  String get localModelsCpuBackend => 'Вывод CPU on-device';

  @override
  String get localModelsLlmDescription =>
      'Загрузите GGUF модель для llama.cpp или пакет модели MNN. После установки попробуйте его здесь или выберите его для чата.';

  @override
  String get localModelsInvalidSettings =>
      'Проверьте количество потоков, размер контекста и размер партии.';

  @override
  String get localModelsFilterAll => 'Все модели';

  @override
  String get localModelsFilterInstalled => 'Устанавливается только';

  @override
  String get localModelsSearchCatalog => 'Модели поиска, теги или двигатели';

  @override
  String get deviceSpaceSyncPeer => 'устройство пространства';

  @override
  String deviceSpaceSyncActive(String device) {
    return 'Синхронизация с $device';
  }

  @override
  String deviceSpaceSyncCompleted(String device) {
    return 'Синхронизировано с $device';
  }

  @override
  String get deviceSpaceSyncOtherLinks => 'Синхронизация других устройств';

  @override
  String get deviceSpaceSyncFailed => 'Синхронизация провалилась';

  @override
  String get deviceSpaceSyncRawError => 'Оригинальная ошибка';

  @override
  String get deviceSpaceSyncChecking => 'Проверка изменений';

  @override
  String get deviceSpaceSyncRecords => 'Обмен записями';

  @override
  String deviceSpaceSyncRecordProgress(int completed, int total, int percent) {
    return '$completed / $total записи · $percent%';
  }

  @override
  String deviceSpaceSyncPendingCount(int count) {
    return '$count записи в ожидании подачи заявки';
  }

  @override
  String deviceSpaceSyncCounting(int count) {
    return 'Подсчет общего количества * $count обработанных записей';
  }

  @override
  String get deviceSpaceSyncFiles => 'Передача и проверка файлов';

  @override
  String get deviceSpaceSyncRetrying => 'Синхронизация прервана.';

  @override
  String get deviceSpaceSyncPending =>
      'Некоторые данные все еще находятся на рассмотрении.';

  @override
  String deviceSpaceSyncCurrentFile(String done, String total) {
    return 'Текущий файл: $done / $total';
  }

  @override
  String deviceSpaceSyncTransferred(int count, String bytes) {
    return '$count Записи обменены · $bytes передано';
  }

  @override
  String get deviceSpaceSyncBackground =>
      'Вы можете продолжать использовать приложение, пока синхронизация продолжается.';

  @override
  String get chatFileDownloadTitle => 'Скачать чат файлы';

  @override
  String get chatFileDownloadSubtitle =>
      'Выберите, что оставить на этом устройстве';

  @override
  String get chatFileDownloadConfirm => 'Скачать и синхронизировать';

  @override
  String get chatFileDownloadLater => 'Не сейчас';

  @override
  String get chatFileDownloadEstimate => 'Предполагаемая загрузка';

  @override
  String chatFileDownloadCount(int count) {
    return '$count файлы · Прикрепления и синхронизированные выходы';
  }

  @override
  String get chatFileDownloadAutoTitle =>
      'Будущие изменения синхронизируются автоматически';

  @override
  String get chatFileDownloadAutoBody =>
      'Чаты для совместного использования рабочего пространства используют одну локальную копию.';

  @override
  String get chatFileDownloadMountTitle =>
      'Масштабные проекты остаются на исходном устройстве';

  @override
  String get chatFileDownloadMountBody =>
      'Внешние папки проектов, зависимости и выходы сборки не копируются в чате.';

  @override
  String get chatFileDownloadEstimateHint =>
      'Основываясь на метаданных файла, полученных до сих пор; фактический размер может измениться. Вы можете прочитать чат сейчас и снова открыть его для загрузки позже.';

  @override
  String get workspaceUnboundProjectHint =>
      'Создавайте документы, изображения и небольшие скрипты сразу. Для разработки проекта создайте или выберите рабочее пространство, затем установите локальную папку проекта.';

  @override
  String get workspaceMountFolder => 'Горная папка';

  @override
  String get workspaceUnmountFolder => 'Отключить папку';

  @override
  String get workspaceKeepOneFolder => 'Оставьте хотя бы одну папку';

  @override
  String workspaceUnmountFolderConfirmation(String folderName) {
    return 'Убрать «$folderName» из рабочей области? Папка и её файлы останутся на месте. Изменение затронет все чаты этой рабочей области.';
  }

  @override
  String get workspaceMountStorageHint =>
      'Эта синхронизированная папка подходит для нескольких документов и вложений. Храните большие файлы и проекты в смонтированной папке.';

  @override
  String peerProtocolVersion(int version) {
    return 'Протокол v$version';
  }

  @override
  String get deviceSpaceVersionIncompatible =>
      'Версия несовместима · Подключение недоступно';

  @override
  String get peerUnreachable =>
      'Не могу дозвониться до другого устройства. Проверить, что оно онлайн, его адрес правильный, а сеть и реле доступны.';

  @override
  String get peerDisconnected =>
      'Подключение к другому устройству было прервано. Подключитесь и попробуйте еще раз.';

  @override
  String get peerAuthorizationRequired =>
      'Авторизация соединения отсутствует. Полное сопряжение и подтверждение того, что оба устройства принадлежат к одному и тому же пространству.';

  @override
  String get peerAccessRevoked =>
      'Космическая политика отменяет или отключает доступ. Попросите администратора восстановить доступ.';

  @override
  String get peerPermissionDenied =>
      'Ваша личность не имеет разрешения на эту операцию. Попросите администратора пространства проверить личность устройства и необходимые разрешения.';

  @override
  String get peerPairingChanged =>
      'Парирование изменилось при подключении. Обновить список устройств и снова соединить.';

  @override
  String get peerAlreadyPaired =>
      'Это устройство уже спарено. Подключайтесь из списка устройств.';

  @override
  String get peerPairingExpired =>
      'Это спаривание истекло или было отменено. Начните спаривание снова и используйте новый код подтверждения.';

  @override
  String get peerPairingCodeInvalid =>
      'Введите текущий шестизначный код подтверждения, показанный на другом устройстве.';

  @override
  String get peerPairingRateLimited =>
      'Слишком много попыток спаривания. Подождите, затем начните снова спариваться с новым кодом подтверждения.';

  @override
  String get peerPairingVerificationFailed =>
      'Проверка парирования не удалась. Проверьте текущий код подтверждения на другом устройстве или начните спаривание снова.';

  @override
  String get peerInvalidConnectionCode =>
      'Код соединения является недействительным или неполным. Получите новый полный код с другого устройства.';

  @override
  String get peerConnectionCodeVersion =>
      'Этот код соединения использует несовместимый формат. Обновите устройства и сгенерируйте новый код.';

  @override
  String get peerConnectionCodeSelf =>
      'Этот код соединения принадлежит этому устройству. Используйте код с другого устройства.';

  @override
  String get peerReceiverUnavailable =>
      'Адрес приема недоступен. Включите входящие соединения на другом устройстве или проверьте настроенное реле.';

  @override
  String get peerRelayUnavailable =>
      'Ретранслятор недоступен. Проверьте его адрес, статус обслуживания и учетные данные доступа.';

  @override
  String get peerSecurityFailed =>
      'Проверка защищенного соединения не удалась. Проверьте адрес устройства и состояние сопряжения, и снова соедините, если это необходимо.';

  @override
  String get peerServiceUnavailable =>
      'Служба подключения к устройству не готова или закрылась. Откройте приложение и попробуйте снова.';

  @override
  String get peerStreamLimit =>
      'Слишком много заданий используют это соединение. Подождите, пока кто-то закончит, затем повторите.';

  @override
  String get peerMessageLimit =>
      'Данные синхронизации превышают лимит размера сообщения другого устройства.Проверьте, используют ли оба устройства совместимые версии и повторите.';

  @override
  String get peerInvalidSyncData =>
      'Полученные синхронизирующие данные не соответствуют текущему протоколу.Обновите оба устройства; если оно сохраняется, предоставьте журналы для диагностики.';

  @override
  String get peerSyncRepairFailed =>
      'Проверка синхронизации или ремонт не удались. Сохраните исходные файлы и проверьте хранилище устройств и журналы синхронизации.';

  @override
  String get peerSnapshotChanged =>
      'Перечень данных изменился во время синхронизации.';

  @override
  String get peerSyncMigrationRequired =>
      'Формат синхронизированных данных другого устройства нуждается в обновлении, обновлении и повторном открытии приложения, а затем повторном использовании.';

  @override
  String get peerSpaceChanged =>
      'Изменилось пространство или точка входа устройства.Обновите список устройств и подключитесь к правильному пространству.';

  @override
  String get peerRouteUnavailable =>
      'Маршрут устройства недоступен. Проверьте целевое устройство и реле онлайн, затем повторите.';

  @override
  String get peerInvalidTarget =>
      'Идентификатор целевого устройства отсутствует или недействителен. Обновите список устройств и выберите устройство снова.';

  @override
  String get peerTargetIsLocal =>
      'Выбранная цель - это это устройство. Выберите другое устройство для подключения.';

  @override
  String get peerOperationFailed =>
      'Связь или операция синхронизации неожиданно прекратились. Попробуйте еще раз; если проблема сохраняется, предоставьте журналы для диагностики.';

  @override
  String get peerProtocolUnavailable => 'Не предоставлено';

  @override
  String peerErrorUnknown(String code) {
    return 'Операция подключения устройства не удалась ($code). Повторите; если она сохраняется, предоставьте журналы для диагностики.';
  }

  @override
  String peerProtocolEndpointVersions(
    String firstDevice,
    String firstVersion,
    String secondDevice,
    String secondVersion,
  ) {
    return '$firstDevice: $firstVersion · $secondDevice: $secondVersion';
  }

  @override
  String get peerPairingProtocolIncompatible =>
      'Протоколы сопряжения несовместимы. Обновляйте оба приложения и снова соединяйтесь.';

  @override
  String get peerProtocolMismatch =>
      'Устройства используют различные версии протокола синхронизации. Обновляйте их до совместимых версий перед синхронизацией или переключением Core.';

  @override
  String get peerProtocolIdentityMissing =>
      'Другое устройство не предоставило идентификатор протокола синхронизации. Проверьте его версию и переподключитесь.';

  @override
  String peerProtocolVersions(String localVersion, String remoteVersion) {
    return 'Локальный протокол: $localVersion · Удаленный протокол: $remoteVersion';
  }

  @override
  String get deviceSpaceLinkHealthy => 'Соединение работает нормально.';

  @override
  String get deviceSpaceLinkOffline =>
      'Эта ссылка недоступна. Устройство все еще может быть доступно через другие ссылки.';

  @override
  String get deviceSpaceLinkAnnounced =>
      'Сообщено устройством-владельцем; это устройство не может непосредственно наблюдать соединение.';

  @override
  String get runtimeActivityTitle => 'Справочные задачи';

  @override
  String get runtimeActivitySyncing => 'Синхронизация';

  @override
  String get runtimeActivitySyncCompleted => 'Синхронизация завершена';

  @override
  String get runtimeActivityWaiting => 'В ожидании повторного';

  @override
  String get runtimeActivityExpand => 'Показать фоновые задачи';

  @override
  String get runtimeActivityLoadingPackages => 'Расширения загрузки';

  @override
  String get peerQrTitle => 'QR соединение';

  @override
  String get peerQrScan => 'Сканировать код';

  @override
  String get peerQrShow => 'Мой код';

  @override
  String get peerQrShowHint =>
      'Сканируйте этот код на другом устройстве для подключения к этому устройству.';

  @override
  String get peerQrScanHint =>
      'Сканировать Operit код соединения на другом устройстве.';

  @override
  String get peerQrTrustHint =>
      'Этот QR-код действителен в течение 5 минут. Поделитесь им только с доверенными устройствами. Подтверждение подключается напрямую; это устройство автоматически одобряется, когда у него есть разрешения администратора.';

  @override
  String get peerIceGenerate => 'Создание кросс-сетевого кода';

  @override
  String get peerIceScanAnswer => 'Сканировать код ответа';

  @override
  String get peerIceShowAnswer => 'Показать код ответа';

  @override
  String get peerIceOfferRequired =>
      'Создайте межсетевой код на этом устройстве, прежде чем сканировать его ответ.';

  @override
  String get peerIceOfferHint =>
      'Сканируйте этот код на другом устройстве, а затем сканируйте ответ, который он отображает.';

  @override
  String get peerIceAnswerHint =>
      'Держите этот экран открытым, пока другое устройство сканирует этот ответ.';

  @override
  String get peerIceTrustHint =>
      'Этот код истекает через 3 минуты. Поделитесь им только с доверенным устройством. Публичные службы STUN обнаруживают адреса для прямого соединения.';

  @override
  String get peerIceOfferConfirmHint =>
      'Покажите ответ для другого устройства, чтобы сканировать и начать подключение.';

  @override
  String get peerIceAnswerConfirmHint =>
      'Подключайтесь непосредственно к этому устройству с помощью отсканированного ответа.';

  @override
  String get peerQrConfirmJoin => 'Подтвердить присоединение';

  @override
  String get peerQrConfirmJoinHint =>
      'Присоединяйтесь к пространству этого устройства? Подтвердите подключение и отправьте запрос на присоединение без ввода кода сопряжения.';

  @override
  String get peerQrListenerRequired =>
      'Включите прием соединений в настройках соединения и сначала подключитесь к сети.';

  @override
  String get peerQrCopy => 'Скопировать Connection Info';

  @override
  String get peerQrCopied => 'Копирован';

  @override
  String get peerQrImport => 'Импорт QR изображения';

  @override
  String get peerQrPaste => 'Или вставить контактную информацию';

  @override
  String get peerQrRead => 'Считать данные подключения';

  @override
  String get peerQrWrongDevice =>
      'Этот код принадлежит другому устройству. Сканируйте код для выбранного устройства.';

  @override
  String get peerPairTimeoutHint =>
      'Время подключения: не может достичь другого устройства. Общей причиной является брандмауэр другого устройства, блокирующий входящие соединения. Попробуйте инициировать соединение с другого устройства или разрешить Operit через брандмауэр другого устройства (особенно в общедоступных сетях).';

  @override
  String get peerQrImageInvalid =>
      'Невозможно прочитать QR-код. Выберите четкое QR-изображение размером менее 16 МБ.';

  @override
  String get peerQrCameraUnavailable =>
      'Сканирование камеры недоступно. Импортируйте QR-изображение или вставьте информацию о подключении.';

  @override
  String get peerQrCameraPermission =>
      'Требуется доступ к камере. Разрешите его в системных настройках или импортируйте QR-изображение.';

  @override
  String get peerQrDevice => 'Устройство подключения';

  @override
  String get peerQrScanAgain => 'Сканирование другого кода';

  @override
  String get peerQrMethodsHint =>
      'Вы также можете сканировать QR-код, чтобы подключиться и присоединиться к Пространству другого устройства.';

  @override
  String get toolParametersLabel => 'Параметры';

  @override
  String get toolResultLabel => 'Результат';

  @override
  String toolGroupThinkingCount(int count) {
    return '$count Размышления';
  }

  @override
  String toolGroupCallCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count вызова',
      many: '$count вызовов',
      few: '$count вызова',
      one: '$count вызов',
    );
    return '$_temp0';
  }

  @override
  String toolGroupSearchCount(int count) {
    return '$count Поиск';
  }

  @override
  String toolEditedFileCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Изменено $count файла',
      many: 'Изменено $count файлов',
      few: 'Изменено $count файла',
      one: 'Изменён $count файл',
    );
    return '$_temp0';
  }

  @override
  String get toolViewChanges => 'Посмотреть изменения';

  @override
  String toolViewFileDiff(String fileName) {
    return 'Посмотреть Дифф для $fileName';
  }

  @override
  String get toolGroupCompleted => 'Завершено';

  @override
  String get toolGroupExecuting => 'Исполнение';

  @override
  String get settingsDataTimelineTitle => 'Использование модели во времени';

  @override
  String get settingsDataTimelineHint =>
      'Каждая линия соответствует модели. Чтобы изменить масштаб, воспользуйтесь жестом масштабирования или колёсиком. Перетащите график для прокрутки и нажмите на интервал для просмотра данных.';

  @override
  String settingsDataTimelineHours(int hours) {
    return '$hours ч';
  }

  @override
  String settingsDataTimelineBucket(int minutes) {
    return '$minutes Мин ведра';
  }

  @override
  String settingsDataTimelineSecondsBucket(int seconds) {
    return '$seconds Сек ведра';
  }

  @override
  String get settingsDataTimelineEarlier => 'Ранее';

  @override
  String get settingsDataTimelineLater => 'Позже';

  @override
  String get settingsDataTimelineRecent => 'Последние 3 часа';

  @override
  String get settingsDataTimelineRange => 'Видимый временной диапазон';

  @override
  String get settingsDataTimelineSelectModel =>
      'Выберите модель ниже, чтобы показать ее использование';

  @override
  String get settingsDataTimelineSpend => 'Расходы (оценка)';

  @override
  String get settingsDataTimelineCacheRate => 'Показатель попадания кэша';

  @override
  String get settingsDataTimelineSpendHint =>
      'Оценка по текущим ценам моделей. Диапазон дат совпадает с указанным выше.';

  @override
  String get settingsDataTimelineCacheRateHint =>
      'Доля входных токенов из кэша за интервал. Периоды без запросов остаются пустыми.';

  @override
  String get settingsDataTimelineNoPrices =>
      'Никаких сопоставимых цен на модели';

  @override
  String get settingsDataTimelinePricesFailed =>
      'Не смог загрузить цены на модели. Перезагрузить.';

  @override
  String settingsDataTimelineUnpriced(int count) {
    return '$count запросы с неизвестной стоимостью';
  }

  @override
  String get settingsDataTimelineKnownSpend => 'Известные расходы (оценка)';

  @override
  String get settingsDataDetailedStatsRangeLastDay => 'Последние 24 часа';

  @override
  String get settingsDataTimelineAverageInput => 'Средний вход по запросу';

  @override
  String get settingsDataTimelineAverageInputHint =>
      'Среднее число входных токенов на запрос за интервал. Периоды без запросов остаются пустыми.';

  @override
  String get settingsDataTimelineCacheSavings => 'Экономия кэша (оценка)';

  @override
  String get settingsDataTimelineCacheSavingsHint =>
      'Разница между стоимостью входных токенов из кэша и без кэша по текущим ценам. При оплате за запрос экономия равна нулю. Отрицательная сумма означает доплату за кэш.';

  @override
  String settingsDataTimelineTokensPerRequest(String tokens) {
    return '$tokens токены / запрос';
  }

  @override
  String settingsDataTimelineUnknownSavings(int count) {
    return 'Экономия неизвестна для $count запросов';
  }

  @override
  String get contextStatsSummaryLoadFailed =>
      'Невозможность загрузки контекстной статистики';

  @override
  String get contextStatsDevicesLoadFailed =>
      'Невозможно загрузить информацию об устройстве';

  @override
  String get settingsAppearanceThemeLibrary => 'Ваши темы';

  @override
  String get settingsAppearanceThemeLibraryHint =>
      'Выбери взгляд, сделай его своим.';

  @override
  String get settingsAppearanceThemeActive => 'Используется';

  @override
  String get settingsAppearanceThemeApply => 'Используйте эту тему';

  @override
  String get settingsAppearanceThemeMore => 'Больше тематических действий';

  @override
  String get settingsAppearanceThemeDuplicate => 'Создайте копию';

  @override
  String get settingsAppearanceThemeUnboundHint =>
      'Сохраняйте текущий вид и редактируйте без привязки сохраненной темы.';

  @override
  String get settingsAppearanceThemeDeleteTitle => 'Удалить тему';

  @override
  String settingsAppearanceThemeDeleteConfirm(String name) {
    return 'Исключить \"$name\"? Это не может быть отменено.';
  }

  @override
  String get settingsAppearancePreviewCollapse => 'Крах';

  @override
  String get settingsAppearancePreviewExpand => 'расширять';

  @override
  String get settingsAppearanceThemeNew => 'Новая тема';

  @override
  String get settingsAppearanceDeviceFonts => 'Шрифты устройств';

  @override
  String get settingsAppearanceChooseDeviceFont => 'Выберите шрифт устройства';

  @override
  String get settingsAppearanceNoDeviceFonts =>
      'Никаких шрифтов совпадающих устройств';

  @override
  String get settingsAppearanceDeviceFontPreview =>
      'Быстрая коричневая лиса · 0123456789\nОбразец шрифта: Привет, мир!';

  @override
  String get workspaceFileRename => 'Переименовать';

  @override
  String get workspaceFileCopy => 'Копировать';

  @override
  String get workspaceFileCut => 'Сокращение';

  @override
  String get workspaceFilePaste => 'Вставить';

  @override
  String get workspaceFileName => 'Имя';

  @override
  String get workspaceFileInvalidName =>
      'Введите действительное имя без разделителей пути.';

  @override
  String get workspaceDeleteFolderTitle => 'Удалить папку?';

  @override
  String workspaceDeleteFolderMessage(String name) {
    return 'Исключить \"$name\" и все его содержимое? Это не может быть отменено.';
  }

  @override
  String workspaceFileOperationFailed(String error) {
    return 'Операция файла не удалась: $error';
  }

  @override
  String workspaceFileCopyName(String name, int index) {
    return '$name (копия $index)';
  }

  @override
  String get workspaceFileSaving =>
      'Этот файл сохраняется. Пожалуйста, попробуйте еще раз, когда закончите сохранение.';

  @override
  String get chatBackupChooseTitle => 'Выберите свой резервный каталог';

  @override
  String get chatBackupTitle => 'Ежедневный чат резервное копирование';

  @override
  String get chatBackupDescription =>
      'Ежедневно копируйте полный SQLite файл базы данных во время работы приложения и сохраняйте последние 10 автоматических резервных копий. Включает все данные, хранящиеся в этой базе данных. Внешние вложения, рабочие пространства и отдельные файлы конфигурации не копируются.';

  @override
  String get chatRestoreTitle =>
      'Восстановление из резервной копии базы данных';

  @override
  String get chatRestoreDescription =>
      'Откройте папку, содержащую ваши резервные копии, и выберите дату, с которой вы хотите восстановить.';

  @override
  String get chatRestoreChooseFolder =>
      'Выберите источник резервного копирования';

  @override
  String get chatRestoreRefresh => 'Перечень обновлений';

  @override
  String get chatRestoreSelected => 'Восстановление выбранной резервной копии';

  @override
  String get chatRestoreAction => 'Восстановить';

  @override
  String get chatRestoreCancel => 'Отмена';

  @override
  String get chatRestoreEmpty =>
      'Эта папка не содержит резервных копий базы данных.';

  @override
  String get chatRestoreConfirmTitle =>
      'Восстановить резервную копию базы данных?';

  @override
  String chatRestoreConfirmDescription(String name) {
    return 'Заменить текущий файл базы данных на $name. Это заменяет все данные, хранящиеся в этой базе данных. Прекратить сначала разговоры. Восстановление устанавливает новую базовую линию синхронизации, которая заменяет старые данные на других устройствах.';
  }

  @override
  String get chatRestoreSuccess =>
      'Следующая синхронизация будет использовать эту копию в качестве источника истины.';

  @override
  String get chatRestoreOnboardingTitle =>
      'Восстановление из предыдущей резервной копии';

  @override
  String get chatRestoreOnboardingDescription =>
      'Восстановление чатов, сохраненных во внешней папке, перед переустановкой или удалением';

  @override
  String get chatBackupExternalDescription =>
      'Выберите папку вне приложения, чтобы резервные копии оставались после удаления. На iPhone и iPad выберите iCloud Drive или другого внешнего поставщика файлов.';

  @override
  String get chatBackupChoose => 'Выберите каталог резервного копирования';

  @override
  String get chatBackupLater => 'Настройка позже';

  @override
  String get chatBackupChange => 'Изменить каталог резервного копирования';

  @override
  String get chatBackupMissing =>
      'Каталог резервного копирования не настроен, больше не существует или не может быть доступен.Выберите каталог для включения ежедневных резервных копий чата.';

  @override
  String get chatBackupDirectoryUnavailable =>
      'Выбранная папка не может быть использована. Создайте новый каталог внутри доступной папки, такой как Документы или Загрузки, и выберите этот каталог.';

  @override
  String get chatBackupReady =>
      'Резервный каталог готов. Ежедневные резервные копии проверяются при запуске, в резюме и во время работы приложения.';

  @override
  String get chatBackupNow => 'Обновление чатов сейчас';

  @override
  String get chatBackupNever => 'Успешного подкрепления пока нет';

  @override
  String chatBackupLastSuccess(String time) {
    return 'Последний успешный бэкап: $time';
  }

  @override
  String get terminalDistributionsTitle => 'Скачать дистрибутивы Linux';

  @override
  String get terminalDistributionDownload => 'Скачать и установить';

  @override
  String get terminalDistributionInstallAnother => 'Установить другой';

  @override
  String get terminalInstallQueued => 'В ожидании установки';

  @override
  String get terminalInstallConnecting => 'Тестирование скачивания зеркал...';

  @override
  String get terminalInstallCancelling => 'Отмена...';

  @override
  String get terminalInstallErrorDetails => 'Ошибка детали';

  @override
  String get terminalInstallDownloading => 'Скачать root filesystem';

  @override
  String get terminalInstallVerifying => 'Проверка SHA-256';

  @override
  String get terminalInstallExtracting => 'Установка root файловой системы';

  @override
  String get terminalInstallCompleted =>
      'Установлено · доступно в терминальных профилях';

  @override
  String get terminalInstallCancelled => 'Установка отменена';

  @override
  String get terminalInstallFailed => 'Установка провалилась';

  @override
  String get terminalProfileWslDistribution => 'Распределение WSL';

  @override
  String get terminalProfileWslDistributionRequired =>
      'Выберите дистрибутив WSL.';

  @override
  String get terminalProfileWslHelp =>
      'Установите дистрибутив WSL на устройстве Windows под управлением Core, а затем снова откройте этот диалог.';

  @override
  String get appUpdateUnavailableTitle => 'Временно недоступное обновление';

  @override
  String get appUpdatePlanning =>
      'Проверка обновлений и выбор источника загрузки...';

  @override
  String get appUpdateSelectingSource => 'Выберите источник загрузки...';

  @override
  String get appUpdateAwaitingBase => 'Требуется оригинальный инсталлятор';

  @override
  String get appUpdateValidatingBase => 'Проверка выбранного установщика...';

  @override
  String get appUpdateDownloadingPatch => 'Скачать инкрементальный патч...';

  @override
  String get appUpdateDownloadingFull => 'Скачать полный инсталлятор...';

  @override
  String get appUpdateVerifyingBase => 'Проверка оригинального установщика...';

  @override
  String get appUpdateVerifyingPatch => 'Проверка нарастающего пластыря...';

  @override
  String get appUpdateExpandingBase =>
      'Подготовка оригинального инсталлятора...';

  @override
  String get appUpdateVerifyingExpandedBase => 'Проверка обновлений файлов...';

  @override
  String get appUpdateApplyingPatch => 'Применяя патч...';

  @override
  String get appUpdateRestoringPackage => 'Создание нового инсталлятора...';

  @override
  String get appUpdateVerifyingPackage => 'Проверка нового установщика...';

  @override
  String get appUpdateSavingPackage => 'Спасти установщика...';

  @override
  String get appUpdatePreparingFiles => 'Подготовка обновлений файлов...';

  @override
  String get appUpdateReady =>
      'Обновление загружено и проверено. Подтвердите установку.';

  @override
  String get appUpdatePreparingInstall => 'Готовимся к установке...';

  @override
  String get appUpdateInstalling =>
      'Запуск установки. Приложение скоро перезапустится...';

  @override
  String get appUpdateRestartRequired =>
      'Скачать полностью. Перезагрузить для установки новой версии.';

  @override
  String get appUpdateInstallSubmitted =>
      'Запрошенная установка. Подтвердите в системном диалоге.';

  @override
  String get appUpdatePermissionRequired =>
      'Требуется разрешение на установку приложения';

  @override
  String get appUpdateUpdateIncomplete => 'Обновление неполное';

  @override
  String get appUpdateInstallIncomplete => 'Установка неполная';

  @override
  String get appUpdatePreparingDownload => 'Готовимся к загрузке обновления...';

  @override
  String get appUpdateTitle => 'Обновление Operit';

  @override
  String get appUpdateNoOriginalInstaller => 'У меня больше нет инсталлятора';

  @override
  String get appUpdateChooseInstaller => 'Выбрать';

  @override
  String get appUpdateBackground => 'Обновление в фоновом режиме';

  @override
  String get appUpdateCancel => 'Отменить обновление';

  @override
  String get appUpdateOpenRelease => 'Открытая страница выпуска';

  @override
  String get appUpdateContinueInstall => 'Продолжить установку';

  @override
  String get appUpdateRetry => 'Обновление Retry';

  @override
  String get appUpdateReinstall => 'реинсталлировать';

  @override
  String get appUpdateRestartInstall => 'Перезагрузить и установить';

  @override
  String get appUpdateReopenInstaller => 'Восстановить установщик';

  @override
  String get appUpdateRestartUpdate => 'Перезагрузить и обновить';

  @override
  String get appUpdateSelectOriginalInstaller =>
      'Выберите оригинальный установщик, используемый для установки этого приложения. После проверки, дополнительный патч будет загружен и применен для создания нового установщика.';

  @override
  String get appUpdateProcessingHelp =>
      'Обновление файлов обрабатывается на этом устройстве. Создание установщика может занять некоторое время. Вы можете продолжить в фоновом режиме и выбрать логотип Operit позже, чтобы проверить прогресс.';

  @override
  String get appUpdateDownloadHelp =>
      'После загрузки установщик проверяется и сохраняется до тех пор, пока вы не подтвердите обновление. Вы можете закрыть это окно и выбрать логотип Operit позже, чтобы проверить прогресс.';

  @override
  String get appUpdatePermissionHelp =>
      'Предоставьте системное разрешение, затем выберите «Продолжить установку». Установщик сохранен.';

  @override
  String get appUpdateReadyHelp =>
      'Выберите «Перезагрузить и обновить», чтобы начать установку.Ваша система может запросить разрешение на установку.';

  @override
  String get appUpdateRestartHelp =>
      'Выберите «Перезагрузить и установить», чтобы закрыть приложение, установить новую версию и снова открыть его.';

  @override
  String get appUpdateSystemInstallHelp =>
      'Подтвердите в установщике системы и снова откройте Operit при завершении установки. Вы можете снова открыть установщик, если вы его закрыли.';

  @override
  String get appUpdateInstallerKept =>
      'Установщик сохранен. Вы можете повторить, не скачивая его снова.';

  @override
  String get appUpdateReleaseNotes => 'Что нового';

  @override
  String get appUpdateAvailableTitle => 'Обновление доступно';

  @override
  String get appUpdateNow => 'Обновление сейчас';

  @override
  String get appUpdateAvailable => 'Доступна новая версия Operit';

  @override
  String get appUpdatePromptReady =>
      'Обновление готово. Подтвердите перезагрузку и установите его.';

  @override
  String get appUpdatePromptAvailable =>
      'Обновление, чтобы получить последние функции и улучшения.';

  @override
  String get appUpdateCurrentVersion => 'Текущая версия';

  @override
  String get appUpdateLatestVersion => 'Последняя версия';

  @override
  String get appUpdatePromptLater =>
      'Вы можете продолжить обновление позже, выбрав логотип Operit на боковой панели.';

  @override
  String get appUpdateOpenReleaseFailed => 'Не удалось открыть страницу релиза';

  @override
  String get appUpdateViewProgress => 'Просмотр обновлений';

  @override
  String get appUpdateFailedRetry =>
      'Обновление провалилось. Выберите повторную попытку.';

  @override
  String appUpdateUnavailableHelp(String version, String baseVersion) {
    return 'Установщик, необходимый для этого обновления, не может быть восстановлен, и полный установщик не доступен.Скачайте установщик для $version или найдите оригинальный установщик для $baseVersion и повторите.';
  }

  @override
  String appUpdateAvailableVersion(String version) {
    return 'Версия $version доступна';
  }

  @override
  String appUpdateInstalledVersion(String version) {
    return 'Текущая версия: $version';
  }

  @override
  String appUpdateOriginalVersionPrompt(String version) {
    return 'Есть ли у вас оригинальная версия $version?';
  }

  @override
  String appUpdatePatchSize(String size) {
    return 'Дополнительный скачивание: около $size';
  }

  @override
  String appUpdateStepProgress(int percent) {
    return 'Текущий шаг: $percent%';
  }

  @override
  String appUpdateElapsed(String duration) {
    return 'Исчез: $duration';
  }

  @override
  String appUpdateDownloadSizePending(String size) {
    return '$size Проверка размера файла';
  }

  @override
  String appUpdateBadgeAvailable(String version) {
    return 'Версия $version доступна. Выберите обновление.';
  }

  @override
  String get apiErrorInvalidParametersTitle =>
      'Недействительные параметры запроса';

  @override
  String get apiErrorReasoningContentTitle =>
      'Используйте провайдера, который поддерживает воспроизведение рассуждений';

  @override
  String get apiErrorReasoningContentMessage =>
      'В настройках модели выберите тип провайдера, который поддерживает отправку аргументирующего контента обратно, например DeepSeek или OpenAI Совместим, и убедитесь, что он соответствует вашей API конечной точке.';

  @override
  String get apiErrorInvalidParametersMessage =>
      'API не смог обработать параметры запроса. Проверить название модели, возможности и параметры и просмотреть первоначальную ошибку.';

  @override
  String get apiErrorInvalidKeyTitle => 'Недействительный API ключ';

  @override
  String get apiErrorInvalidKeyMessage =>
      'Сервер отклонил ключ API. Проверьте, что он правильный, полный и активный.';

  @override
  String get apiErrorBillingTitle => 'Недостаточный API баланс';

  @override
  String get apiErrorBillingMessage =>
      'Твой API баланс слишком низок или ваша квота исчерпана. Проверьте свой баланс и выставление счетов API поставщик.';

  @override
  String get apiErrorBlockedTitle => 'Запрос заблокирован сервером';

  @override
  String get apiErrorBlockedMessage =>
      'Сервер API отклонил запрос. Свяжитесь с провайдером, чтобы проверить безопасность или ограничения доступа.';

  @override
  String get apiErrorNotFoundTitle => 'Конечная точка или модель не найдена';

  @override
  String get apiErrorNotFoundMessage =>
      'Сервер API не смог найти ресурс. Проверьте адрес сервера, путь конечной точки и имя модели.';

  @override
  String get apiErrorUnsupportedMethodTitle =>
      'Метод запроса не поддерживается';

  @override
  String get apiErrorUnsupportedMethodMessage =>
      'Сервер не поддерживает этот метод или операцию запроса. Проверьте тип провайдера и протокол API.';

  @override
  String get apiErrorUnsupportedContentTitle =>
      'Неподдерживаемый контент запросов';

  @override
  String get apiErrorUnsupportedContentMessage =>
      'Сервер не принимает этот тип контента. Проверьте протокол провайдера, формат мультимедиа и пользовательские заголовки.';

  @override
  String get apiErrorProxyAuthTitle => 'Прокси-аутентификация не удалась';

  @override
  String get apiErrorProxyAuthMessage =>
      'Сетевой прокси требует аутентификации. Проверьте прокси-удостоверения и настройки аутентификации.';

  @override
  String get apiErrorTimeoutTitle => 'API Запрос отсрочен';

  @override
  String get apiErrorTimeoutMessage =>
      'Запрос или соединение с сервером отсрочены. Проверьте ваше сетевое соединение и статус провайдера, а затем повторите попытку.';

  @override
  String get apiErrorConflictTitle => 'Конфликты с ресурсным государством';

  @override
  String get apiErrorConflictMessage =>
      'Сервер API сообщил о конфликте. Просмотрите первоначальную ошибку для деталей.';

  @override
  String get apiErrorLengthRequiredTitle => 'Требуемая длина контента';

  @override
  String get apiErrorLengthRequiredMessage =>
      'API требует заявленной длины контента. Свяжитесь с поставщиком, чтобы подтвердить его требования.';

  @override
  String get apiErrorTooLargeTitle => 'Запрос слишком большой';

  @override
  String get apiErrorTooLargeMessage =>
      'Сообщение, вложения, адрес или заголовки превышают предел сервера.См. первоначальную ошибку, чтобы найти, что уменьшить.';

  @override
  String get apiErrorLockedTitle => 'Ресурс заблокирован';

  @override
  String get apiErrorLockedMessage =>
      'Сервер API временно заблокировал ресурс. Повторите позже или свяжитесь с провайдером.';

  @override
  String get apiErrorTooEarlyTitle => 'Сервер не готов к этому запросу';

  @override
  String get apiErrorTooEarlyMessage =>
      'Сервер посчитал запрос преждевременным. Повторите позже.';

  @override
  String get apiErrorUpgradeRequiredTitle =>
      'API Требуется обновление протокола';

  @override
  String get apiErrorUpgradeRequiredMessage =>
      'Серверу требуется другая версия протокола. Проверьте адрес сервера и настройки протокола провайдера.';

  @override
  String get apiErrorRateLimitedTitle =>
      'Ставка запроса ограничена или заблокирована';

  @override
  String get apiErrorRateLimitedMessage =>
      'API затормозил или заблокировал запрос. Повторите позже или свяжитесь с поставщиком.';

  @override
  String get apiErrorLegalRestrictionTitle =>
      'Услуга недоступна из-за региональных или юридических ограничений';

  @override
  String get apiErrorLegalRestrictionMessage =>
      'Сервер отказал в доступе из-за региональных или юридических ограничений.Спросите у провайдера, где доступна услуга.';

  @override
  String get apiErrorInterruptedTitle => 'Запрос прерван или заблокирован';

  @override
  String get apiErrorInterruptedMessage =>
      'Запрос был прерван. Поделитесь первоначальной ошибкой с провайдером, чтобы проверить наличие блока безопасности, проблемы шлюза или закрытого соединения.';

  @override
  String get apiErrorInternalTitle => 'Внутренняя ошибка сервера API';

  @override
  String get apiErrorInternalMessage =>
      'Сервер API столкнулся с внутренней ошибкой. Повторить позже или поделиться первоначальной ошибкой с провайдером.';

  @override
  String get apiErrorGatewayTitle => 'Недействительный API ответ шлюза';

  @override
  String get apiErrorGatewayMessage =>
      'Шлюз не получил действительный ответ вверх по течению. Повторите позже или свяжитесь с провайдером.';

  @override
  String get apiErrorUnavailableTitle => 'API Услуга временно недоступна';

  @override
  String get apiErrorUnavailableMessage =>
      'Услуга может находиться на техническом обслуживании, перегружаться или выходить из строя. Повторите позже или свяжитесь с поставщиком.';

  @override
  String get apiErrorOriginTitle => 'API Сервер происхождения недоступен';

  @override
  String get apiErrorOriginMessage =>
      'Шлюз не мог подключиться к исходному серверу. Свяжитесь с поставщиком API, чтобы проверить наличие сбоев или проблем с маршрутизацией.';

  @override
  String get apiErrorTlsTitle => 'API Сервер TLS или ошибка сертификата';

  @override
  String get apiErrorTlsMessage =>
      'Переговоры по TLS или проверка сертификата провалились между шлюзом и исходным сервером. Свяжитесь с поставщиком API.';

  @override
  String get apiErrorStorageTitle => 'API Хранение сервера исчерпано';

  @override
  String get apiErrorStorageMessage =>
      'Сервер API имеет недостаточное хранилище для выполнения запроса.';

  @override
  String get apiErrorClientTitle => 'API Сервер отклонил запрос';

  @override
  String get apiErrorClientMessage =>
      'Сервер API вернул ошибку запроса. Просмотрите первоначальную ошибку и проверьте конфигурацию API.';

  @override
  String get apiErrorServerTitle => 'API Серверная ошибка';

  @override
  String get apiErrorServerMessage =>
      'Сервер не смог выполнить запрос. Отправьте поставщику код состояния и первоначальную ошибку.';

  @override
  String apiErrorHttpTitle(int status, String title) {
    return 'HTTP $status: $title';
  }

  @override
  String apiErrorOriginal(String error) {
    return 'Оригинальная ошибка:\n$error';
  }

  @override
  String get apiErrorModelExistsTitle => 'Модель уже существует';

  @override
  String get apiErrorModelListTitle => 'Не удалось подобрать модели';

  @override
  String get apiErrorModelListMessage =>
      'Список моделей не был получен. Проверьте адрес провайдера, ключ доступа и сетевое соединение.';

  @override
  String get apiErrorNetworkTitle => 'Сетевое подключение провалилось';

  @override
  String get apiErrorNetworkMessage =>
      'Не смог связаться с модельным провайдером. Проверьте сетевое соединение и адрес сервера.';

  @override
  String get apiErrorModelConfigTitle => 'Неудачная конфигурация модели';

  @override
  String get apiErrorModelConfigMessage =>
      'Операция по настройке модели не удалась. Просмотрите первоначальную ошибку для деталей.';

  @override
  String apiErrorModelExistsMessage(String modelId, String providerName) {
    return 'Модель «$modelId» уже добавлена к провайдеру «$providerName».';
  }

  @override
  String get chatCopyMessage => 'Копированное сообщение';

  @override
  String get chatEditResend => 'Редактировать и пересылать';

  @override
  String get chatRollbackHere => 'Возвращайся сюда';

  @override
  String get chatRegenerate => 'восстанавливать';

  @override
  String get chatEditMemory => 'Редактировать память';

  @override
  String get chatPlaySpeech => 'Генерировать или играть речь';

  @override
  String get chatDeleteVariant => 'Исключить существующий вариант';

  @override
  String get chatReply => 'Ответить';

  @override
  String get chatInsertSummary => 'Включить резюме';

  @override
  String get chatCreateBranch => 'Создать ветку';

  @override
  String get chatMultiSelect => 'Выберите сообщения';

  @override
  String get chatMultiSelectExit => 'Выбор выхода';

  @override
  String get chatSelectionClear => 'Ясный выбор';

  @override
  String get chatSelectionAll => 'Выберите все';

  @override
  String get chatSelectionCopy => 'Копии выбранных сообщений';

  @override
  String get chatGenerateShareImage => 'Создать общий образ';

  @override
  String get chatSelectionDelete => 'Удалить выбранные сообщения';

  @override
  String get chatEditMessage => 'Редактировать сообщение';

  @override
  String get chatEditorVisual => 'визуальный';

  @override
  String get chatPlainText => 'Простой текст';

  @override
  String get chatMarkdownSource => 'Markdown Источник';

  @override
  String get chatCopyPlainText => 'Копировать простой текст';

  @override
  String get chatCopyMarkdown => 'Копия Markdown Источник';

  @override
  String get chatMessageCopied => 'Сообщение скопировано в буфер обмена';

  @override
  String get chatSaveResend => 'Сохранить и отправить';

  @override
  String get chatUpdateMemory => 'Обновление памяти';

  @override
  String get chatEditorPlainTextContent => 'Простой текстовый контент';

  @override
  String get chatEditorParts => 'Контент блокирует';

  @override
  String get chatEditorAddText => 'Добавить текст';

  @override
  String get chatEditorAddTag => 'Добавить тег';

  @override
  String get chatEditorText => 'Текст';

  @override
  String get chatEditorTextHint => 'Введите текст';

  @override
  String get chatEditorEditTag => 'Редактировать тег';

  @override
  String get chatEditorTagName => 'Имя при рождении';

  @override
  String get chatEditorTagHint => 'Например, custom_tag';

  @override
  String get chatEditorAttributes => 'Атрибуты (факультативно)';

  @override
  String get chatEditorAttributesHint => 'Например, type=\"note\"';

  @override
  String get chatEditorContent => 'Контент';

  @override
  String get chatRollbackConfirmTitle => 'Откатить рабочее пространство?';

  @override
  String get chatResendConfirmTitle => 'Редактировать и пересылать сообщение?';

  @override
  String get chatRollbackConfirmMessage =>
      'Это восстанавливает рабочее пространство в его состоянии до этого сообщения и удаляет это и все последующие сообщения.';

  @override
  String get chatResendConfirmMessage =>
      'Это восстанавливает рабочее пространство в его состоянии до этого сообщения и отправляет отредактированное сообщение снова.';

  @override
  String get chatRollbackConfirm => 'Откатываться назад';

  @override
  String get chatNoWorkspaceChanges =>
      'Никаких изменений в файле рабочего пространства обнаружено не было.';

  @override
  String get chatShareImageGenerating => 'Создание общего имиджа...';

  @override
  String chatSelectionCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Выбрано $count сообщения',
      many: 'Выбрано $count сообщений',
      few: 'Выбрано $count сообщения',
      one: 'Выбрано $count сообщение',
    );
    return '$_temp0';
  }

  @override
  String chatSelectionDeleteConfirm(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Удалить $count выбранных сообщения?',
      many: 'Удалить $count выбранных сообщений?',
      few: 'Удалить $count выбранных сообщения?',
      one: 'Удалить $count выбранное сообщение?',
    );
    return '$_temp0';
  }

  @override
  String chatCopyFailed(String error) {
    return 'Копия не удалась: $error';
  }

  @override
  String chatPlainTextConversionFailed(String error) {
    return 'Не удалось перевести в простой текст: $error';
  }

  @override
  String chatPlaySpeechFailed(String error) {
    return 'Не может воспроизводить или воспроизводить речь: $error';
  }

  @override
  String chatShareImageFailed(String error) {
    return 'Не удалось создать общий образ: $error';
  }

  @override
  String chatWorkspaceChangeLines(String change, int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count строки',
      many: '$count строк',
      few: '$count строки',
      one: '$count строка',
    );
    return '$change · $_temp0';
  }

  @override
  String get speechTitle => 'Читать вслух';

  @override
  String get speechIdle => 'безделье';

  @override
  String get speechPreparing => 'Генерация речи';

  @override
  String get speechPlaying => 'Играть';

  @override
  String get speechStopped => 'Остановлено';

  @override
  String get speechError => 'Ошибка';

  @override
  String speechQueue(int count) {
    return 'Очередь: $count';
  }

  @override
  String get speechTestText => 'Здравствуйте! Operit голосовой превью.';

  @override
  String get speechTtsMissingId =>
      'Невозможно предварительный просмотр без идентификатора конфигурации TTS';

  @override
  String get speechTtsPreviewPlaying => 'TTS Preview стартовал';

  @override
  String get speechTtsProviders => 'TTS провайдеры';

  @override
  String get speechAddTtsProvider => 'Добавить TTS провайдера';

  @override
  String get speechSttCurrentCannotDelete =>
      'Невозможно удалить активную конфигурацию STT';

  @override
  String get speechDeleteSttProvider => 'Удалить провайдера STT';

  @override
  String get speechSttProviders => 'STT провайдеры';

  @override
  String get speechAddSttProvider => 'Добавить STT провайдера';

  @override
  String get speechEditProvider => 'Поставщик Edit';

  @override
  String get speechPreview => 'Предпросмотр';

  @override
  String get speechGlobalActive => 'По умолчанию для приложения';

  @override
  String get speechSetGlobal => 'Использовать по умолчанию для приложения';

  @override
  String get speechNoSttProviders =>
      'Поставщики распознавания речи не настроены';

  @override
  String get speechCurrentCannotDelete => 'Активная конфигурация не удаляется';

  @override
  String get speechEditTtsProvider => 'Редактировать TTS провайдер';

  @override
  String get speechProviderType => 'Тип поставщика';

  @override
  String get speechProviderName => 'Имя поставщика';

  @override
  String get speechHttpMethod => 'HTTP метод';

  @override
  String get speechBodyTemplate => 'Запросить шаблон тела';

  @override
  String get speechPipelineJson => 'Реагирующий трубопровод JSON';

  @override
  String get speechAddTtsVoice => 'Добавить TTS Voice';

  @override
  String get speechCustomVoice => 'Пользовательский голос';

  @override
  String get speechEnterVoice => 'Введите модель и голос вручную';

  @override
  String get speechModelVoiceRequired => 'Введите модель или голос';

  @override
  String get speechCustomTtsVoice => 'Пользовательский голос TTS';

  @override
  String get speechModelRequired => 'Требуется модель';

  @override
  String get speechVoice => 'Голос';

  @override
  String get speechVoiceRequired => 'Голос необходим';

  @override
  String get speechLanguageTag =>
      'Языковой тег (необязательно, например, en-US)';

  @override
  String get speechModelLocale => 'Модель/локальность';

  @override
  String get speechSystemVoiceName => 'Системное голосовое имя (факультативно)';

  @override
  String get speechEditTtsVoice => 'Редактировать TTS Voice';

  @override
  String get speechTestVoice => 'Голосовой тест';

  @override
  String get speechAudioFormat => 'Формат аудио';

  @override
  String get speechSpeed => 'Скорость';

  @override
  String get speechNewTtsProvider => 'Новый поставщик TTS';

  @override
  String get speechModelVersion => 'Модель ID@version';

  @override
  String get speechNewSttProvider => 'Новый поставщик STT';

  @override
  String get speechEditSttProvider => 'Редактировать STT провайдера';

  @override
  String get speechMultipart => 'Многокомпонентные настройки запроса';

  @override
  String get speechMultimodalStt => 'Мультимодальное распознавание речи';

  @override
  String get speechJsonRequest => 'JSON Запросные настройки';

  @override
  String get speechAudioField => 'Аудио название поля';

  @override
  String get speechModelField => 'Название наименования модели поля';

  @override
  String get speechModelFieldHelp =>
      'Оставьте пустым, если конечная точка не принимает параметр модели';

  @override
  String get speechLanguageField => 'Название языкового поля';

  @override
  String get speechTranscriptJsonPath => 'Транскрипт JSONPath';

  @override
  String get speechModelNotNeeded => 'Эта конечная точка не требует модели';

  @override
  String get speechReloadModels => 'Перезагрузить модели';

  @override
  String get speechModelIdHelp =>
      'Введите поддерживаемый идентификатор модели или выберите предустановленный';

  @override
  String get speechPresetModel => 'Выбрать предустановленную модель';

  @override
  String get speechNoLocalSttModels => 'Не установлены локальные модели STT';

  @override
  String get speechChooseModel => 'Выберите модель';

  @override
  String get speechChooseSttModel => 'Выберите модель STT';

  @override
  String speechPreviewTitle(String voice) {
    return 'Превью: $voice';
  }

  @override
  String speechPreviewFailed(String error) {
    return 'Превью TTS провалилось: $error';
  }

  @override
  String speechDeleteTtsConfigFailed(String error) {
    return 'Не удалось удалить конфигурацию TTS: $error';
  }

  @override
  String speechLoadConfigFailed(String error) {
    return 'Не удалось загрузить настройки речи: $error';
  }

  @override
  String speechDeleteSttConfirm(String name) {
    return 'Удалить «$name» и его настройки распознавания?';
  }

  @override
  String speechSttFailed(String error) {
    return 'Операция STT не удалась: $error';
  }

  @override
  String speechModelsFailed(String error) {
    return 'Не удалось загрузить модели: $error';
  }

  @override
  String speechFieldRequired(String label) {
    return '$label Требуется';
  }

  @override
  String speechFieldPositive(String label) {
    return '$label должно быть положительным';
  }

  @override
  String get onboardingStorageRequired =>
      'Требуются как каталоги времени выполнения, так и рабочие места';

  @override
  String get onboardingFetchModelsFirst => 'Первые доступные модели';

  @override
  String get onboardingChooseDefaultModel => 'Выберите модель по умолчанию';

  @override
  String get onboardingPickSnapshot => 'Выберите snapshot';

  @override
  String get onboardingPickSnapshotHelp =>
      'Выберите снимок Operit1 в файлообменнике.';

  @override
  String get onboardingUploadSnapshot => 'Скачать snapshot';

  @override
  String get onboardingInspectSnapshot => 'Проверить моментальный снимок';

  @override
  String get onboardingInspectSnapshotHelp =>
      'Проверка содержимого снимка Operit1';

  @override
  String get onboardingSnapshotRequired => 'Выберите файл Operit1 snapshot';

  @override
  String get onboardingPrepareImport => 'Подготовить импорт';

  @override
  String get onboardingPrepareMigration =>
      'Подготовка к миграции содержимого снимка Operit1...';

  @override
  String get onboardingWait => 'Пожалуйста, подождите';

  @override
  String get onboardingAgree => 'Согласен';

  @override
  String get onboardingSaving => 'Спасти...';

  @override
  String get onboardingConfirm => 'Подтвердить';

  @override
  String get onboardingPreparing => 'Подготовить...';

  @override
  String get onboardingContinue => 'Продолжить';

  @override
  String get onboardingFetching => 'Вытаскивать...';

  @override
  String get onboardingReading => 'Чтение...';

  @override
  String get onboardingImporting => 'Импортировать...';

  @override
  String get onboardingWorking => 'Работать...';

  @override
  String get onboardingDone => 'Готово';

  @override
  String get onboardingAgreement => 'Пользовательское соглашение';

  @override
  String get onboardingStorage => 'Места хранения';

  @override
  String get onboardingMode => 'Способ установки';

  @override
  String get onboardingModelSetup => 'Настройка модели';

  @override
  String get onboardingImportSetup => 'Параметры импорта';

  @override
  String get onboardingDeviceSpace => 'Пространство устройств';

  @override
  String get onboardingPermissions => 'Системные разрешения';

  @override
  String get onboardingWelcome => 'Добро пожаловать';

  @override
  String get onboardingPreparingRuntime =>
      'Подготовить местное время выполнения';

  @override
  String get onboardingSkip => 'Пропустить';

  @override
  String get onboardingPreviousPage => 'Предыдущая страница';

  @override
  String get onboardingStart => 'Начинать';

  @override
  String get onboardingTagline => 'Упростите повседневные задачи';

  @override
  String get onboardingChooseMode => 'Выберите, как начать';

  @override
  String get onboardingChooseModeHelp =>
      'Настройте новую среду, импортируйте данные Operit1, присоединяйтесь к существующему пространству устройства или восстанавливайте чаты из резервной копии.';

  @override
  String get onboardingQuickStart => 'Быстрый старт';

  @override
  String get onboardingQuickStartHelp =>
      'Настройка поставщика моделей для завершения базовой настройки';

  @override
  String get onboardingImportLegacyHelp =>
      'Настройки импорта и данные из предыдущей версии';

  @override
  String get onboardingJoinExisting =>
      'Присоединяйтесь к существующему пространству устройств';

  @override
  String get onboardingJoinExistingHelp =>
      'Найдите ближайшее пространство устройства и синхронизируйте модели и данные после присоединения';

  @override
  String get onboardingJoinSpace => 'Присоединяйтесь к пространству устройства';

  @override
  String get onboardingJoinSpaceHelp =>
      'Выберите «Добавить устройство», выберите соседнее устройство и соедините его.Настройки и синхронизация данных после того, как администратор одобрит запрос.';

  @override
  String get onboardingConfirmStorage => 'Подтвердить локальные места хранения';

  @override
  String get onboardingConfirmStorageHelp =>
      'Данные времени выполнения и данные рабочего пространства хранятся отдельно. Введите пути или выберите каждый каталог.';

  @override
  String get onboardingRuntimeDirectory => 'Каталог Runtime';

  @override
  String get onboardingWorkspaceDirectory => 'Каталог рабочих пространств';

  @override
  String get onboardingReadingPaths => 'Пути чтения хранилищ';

  @override
  String get onboardingStorageMountHelp =>
      'Эти каталоги хранят состояние времени выполнения и рабочие пространства пользователя отдельно. Местный хост монтирует их после подтверждения.';

  @override
  String get onboardingPrepareSnapshotHelp => 'Скриншоты из Operit1...';

  @override
  String get onboardingImportSnapshotHelp =>
      'Используйте снимок, экспортированный последней версией Operit1, чтобы перенести настройки, чаты, карты персонажей и ресурсы на Operit2.';

  @override
  String get onboardingReadingSnapshot => 'Скриншоты Reading snapshot';

  @override
  String get onboardingPickSnapshotFile => 'Выберите файл snapshot';

  @override
  String get onboardingMigrationContents => 'Доступные данные для миграции';

  @override
  String get onboardingChats => 'Чаты';

  @override
  String get onboardingMessages => 'Сообщения';

  @override
  String get onboardingPreferenceFiles => 'Файлы предпочтений';

  @override
  String get onboardingResourceFiles => 'Файлы ресурсов';

  @override
  String get onboardingExternalResources => 'Внешние ресурсы';

  @override
  String get onboardingImportInProgress => 'Импортировать снимок...';

  @override
  String get onboardingImportContinueHelp =>
      'Выберите Продолжить мигрировать весь снимок.';

  @override
  String get onboardingEndpoint => 'Адрес сервера';

  @override
  String get onboardingCompleteModel => 'Полная настройка модели';

  @override
  String get onboardingCompleteModelHelp =>
      'Выберите поставщика моделей, введите ключ API и выберите модель по умолчанию.';

  @override
  String get onboardingModelProvider => 'Поставщик моделей';

  @override
  String get onboardingModelProviderRequired => 'Выберите модель провайдера';

  @override
  String get onboardingContinueModel => 'Продолжить установку';

  @override
  String get onboardingFetchingModels => 'Подбор моделей';

  @override
  String get onboardingFetchModels => 'Принесите доступные модели';

  @override
  String get onboardingDefaultModel => 'Модель по умолчанию';

  @override
  String get onboardingGrantPermissions =>
      'Предоставление системных разрешений по мере необходимости';

  @override
  String get onboardingGrantPermissionsHelp =>
      'Разрешения на функции, которые вы хотите использовать. Вы можете продолжать без предоставления каких-либо разрешений. Функции, которые требуют их, будут недоступны.';

  @override
  String get onboardingNoPermissions =>
      'Нет разрешений на просмотр на этом устройстве';

  @override
  String get onboardingNoPermissionsHelp =>
      'Эта среда не имеет системных разрешений для настройки во время установки.';

  @override
  String get onboardingRefreshPermissions => 'Обновление разрешений';

  @override
  String get onboardingOptional => 'необязательный';

  @override
  String get onboardingRequired => 'Требуемый';

  @override
  String get onboardingPermissionGranted => 'Предоставленный';

  @override
  String get onboardingGrantPermission => 'Разрешение на грант';

  @override
  String get onboardingNoAction => 'Никаких действий не требуется';

  @override
  String onboardingUploadProgress(int percent) {
    return 'Чтение и загрузка снимка ($percent%).';
  }

  @override
  String onboardingChooseDirectory(String label) {
    return 'Выберите $label';
  }

  @override
  String onboardingDefaultChatModel(String model) {
    return 'Модель чата по умолчанию: $model';
  }

  @override
  String onboardingImportFailed(String error) {
    return 'Импорт снимка провалился\n$error';
  }

  @override
  String get onboardingAgreementTitle =>
      'Пользовательское соглашение и политика конфиденциальности';

  @override
  String get onboardingAgreementHelp =>
      'Прочитайте и примите это соглашение, чтобы продолжить работу.';

  @override
  String onboardingAgreementVersion(String version) {
    return 'Версия: $version';
  }

  @override
  String onboardingAgreementWait(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Согласие можно дать через $count секунды.',
      many: 'Согласие можно дать через $count секунд.',
      few: 'Согласие можно дать через $count секунды.',
      one: 'Согласие можно дать через $count секунду.',
    );
    return '$_temp0';
  }

  @override
  String get extensionsView => 'Взгляд';

  @override
  String get extensionsCloseSearch => 'Близкий поиск';

  @override
  String get extensionsSearchShortcut => 'Поиск (Ctrl+F)';

  @override
  String get extensionsAdd => 'Добавить расширение';

  @override
  String get extensionsMore => 'Больше';

  @override
  String get extensionsCheckUpdates => 'Проверка обновлений';

  @override
  String get extensionsEnvironment => 'Переменные окружающей среды';

  @override
  String get extensionsReload => 'Перезагрузить каталог';

  @override
  String get extensionsSearchInstalled => 'Поиск установленных расширений';

  @override
  String get extensionsSearchMarket =>
      'Поиск на рынке и официальные расширения';

  @override
  String get extensionsTab => 'Расширения';

  @override
  String get extensionsDrop => 'Откажитесь от расширения импорта';

  @override
  String get extensionsDropTypes => 'Поддерживает .toolpkg, .js, .ts и .hjson';

  @override
  String get extensionsImportPlugin => 'Импортный плагин';

  @override
  String get extensionsSelectToolPkg => 'Выберите файл .toolpkg';

  @override
  String get extensionsImportScript => 'Импорт скриптового пакета';

  @override
  String get extensionsScriptTypes => '.js, .ts, .hjson или .toolpkg';

  @override
  String get extensionsAddSkill => 'Добавить мастерство';

  @override
  String get extensionsSkillSources =>
      'GitHub репозиторий, ZIP или ручной ввод';

  @override
  String get extensionsAddMcp => 'Добавить MCP сервер';

  @override
  String get extensionsMcpSources => 'GitHub, ZIP, конфигурация или форма';

  @override
  String get extensionsAddA2a => 'Добавить A2A';

  @override
  String get extensionsA2aSources =>
      'Адрес сервера, карта агента или файл конфигурации';

  @override
  String get extensionsAiCreate => 'Создать плагин с AI';

  @override
  String get extensionsAiCreateHelp =>
      'Опишите, что вам нужно, затем сгенерируйте и установите его в чате';

  @override
  String get extensionsAddHelp =>
      'На этом устройстве по умолчанию устанавливаются новые расширения. А ToolPkg может объявить фиксированную область установки. Обновление локального ToolPkg с тем же идентификатором сохраняет его текущее местоположение и конфигурацию. Также можно перетаскивать файлы на рабочий стол.';

  @override
  String extensionsSyncChanged(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Устройства синхронизированы. Изменилось $count расширения.',
      many: 'Устройства синхронизированы. Изменилось $count расширений.',
      few: 'Устройства синхронизированы. Изменилось $count расширения.',
      one: 'Устройства синхронизированы. Изменилось $count расширение.',
    );
    return '$_temp0';
  }

  @override
  String extensionsDropRejected(String files) {
    return 'Невозможно импортировать эти файлы напрямую: $files. Используйте расширение Add для импорта навыков или MCP серверов.';
  }

  @override
  String get marketRangeWeek => 'Прошлая неделя';

  @override
  String get marketRangeMonth => 'Прошедший месяц';

  @override
  String get marketRangeAll => 'Все время';

  @override
  String get marketSortUpdated => 'Недавно обновленный';

  @override
  String get marketSortDownloads => 'Большинство скачанных';

  @override
  String get marketSortLikes => 'Самый популярный';

  @override
  String marketFilterSummary(String sort, String range) {
    return 'Фильтр: $sort, $range';
  }

  @override
  String get marketFilterTitle => 'Рынок фильтров';

  @override
  String get marketFilterSort => 'Сортировать по';

  @override
  String get marketFilterPeriod => 'Временной диапазон';

  @override
  String get marketFilterUpdatedHelp =>
      'Фильтр по дате контента был в последний раз обновлен.';

  @override
  String get marketFilterCategory => 'Категория';

  @override
  String get marketFilterAllCategories => 'Все категории';

  @override
  String get marketFilterCategoryRetry => 'Категории груза не загружаются.';

  @override
  String get marketFilterReset => 'Сбросить';

  @override
  String get marketFilterApply => 'Применять фильтры';

  @override
  String marketFilterRankingHelp(String metric) {
    return 'Рейтинги по умолчанию по пунктам, впервые опубликованным за последние 30 дней, заказанные по общему $metric. Обновления не сбрасывают дату публикации.';
  }

  @override
  String get marketFilterLikes => 'любитель';

  @override
  String get marketFilterDownloads => 'скачивать';

  @override
  String get attachmentContext => 'Дополнительный контекст';

  @override
  String get attachmentExtraInfo => 'Дополнительная информация';

  @override
  String get attachmentPastedText => 'Вставленный текст';

  @override
  String get attachmentResetZoom => 'Сбросить зум';

  @override
  String get attachmentCloseShortcut => 'Закрыть (Esc)';

  @override
  String get attachmentCopyContent => 'Копировать контент';

  @override
  String get attachmentCopied => 'Копирован в буфер обмена';

  @override
  String get attachmentCopyLocation => 'Местонахождение файла Copy';

  @override
  String get attachmentClipboardImage => 'Изображение с трамплина';

  @override
  String get chatSharePreview =>
      'Показать предварительный просмотр изображения';

  @override
  String get chatShareSaveFile => 'Сохранить файл';

  @override
  String get chatShareImage => 'Поделиться изображением';

  @override
  String get chatShareSaveFailed => 'Не мог спасти';

  @override
  String get chatSharePng => 'Изображение PNG';

  @override
  String get chatShareSaved => 'Изображение сохранено';

  @override
  String get chatShareFailed => 'Не могу поделиться';

  @override
  String attachmentExpandCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: 'Показать $count вложения',
      many: 'Показать $count вложений',
      few: 'Показать $count вложения',
      one: 'Показать $count вложение',
    );
    return '$_temp0';
  }

  @override
  String attachmentCollapseCount(int count) {
    return 'Коллапс ($count)';
  }

  @override
  String attachmentContextCount(int count) {
    return 'Дополнительный контекст$count';
  }

  @override
  String attachmentCopyLocationPath(String path) {
    return 'Местонахождение файла Copy\n$path';
  }

  @override
  String attachmentLocationPath(String path) {
    return 'Спасено в: $path';
  }

  @override
  String get marketCategorySearch => 'Поиск и исследования';

  @override
  String get marketCategorySearchDescription =>
      'Поисковые системы, исследовательские инструменты и поиск знаний';

  @override
  String get marketCategoryDevelopment => 'Инструменты развития';

  @override
  String get marketCategoryDevelopmentDescription =>
      'Редактирование кода, отладка и инструменты разработки';

  @override
  String get marketCategoryAutomation => 'автоматизация';

  @override
  String get marketCategoryAutomationDescription =>
      'Автоматизация задач и рабочие процессы';

  @override
  String get marketCategoryDocuments => 'Документы и знания';

  @override
  String get marketCategoryDocumentsDescription =>
      'Обработка документов и управление знаниями';

  @override
  String get marketCategoryMedia => 'Медиа и контент';

  @override
  String get marketCategoryMediaDescription =>
      'Изображение, видео и обработка аудио и создание контента';

  @override
  String get marketCategoryCommunication => 'Чат и коммуникация';

  @override
  String get marketCategoryCommunicationDescription =>
      'Инструменты чата, обмен сообщениями и коммуникационная интеграция';

  @override
  String get marketCategoryIntegration => 'Услуги и API';

  @override
  String get marketCategoryIntegrationDescription =>
      'Интеграция сторонних сервисов и API инструменты';

  @override
  String get marketCategorySystem => 'Система и данные';

  @override
  String get marketCategorySystemDescription =>
      'Файловые системы, управление данными и системные инструменты';

  @override
  String get marketCategoryProductivity => 'Бизнес и производительность';

  @override
  String get marketCategoryProductivityDescription =>
      'Бизнес-процессы и инструменты производительности';

  @override
  String get marketCategoryEntertainment => 'Стиль жизни и развлечения';

  @override
  String get marketCategoryEntertainmentDescription =>
      'Ежедневные утилиты и развлекательные приложения';

  @override
  String get marketCategoryOther => 'другой';

  @override
  String get marketCategoryOtherDescription =>
      'Некатегоризированные расширения и другие типы';

  @override
  String get settingsCategorySpeechTitle => 'Речь и признание';

  @override
  String get settingsCategorySpeechSubtitle => 'TTS и STT провайдеры';

  @override
  String get settingsCategorySpeechDescription =>
      'Управляйте поставщиками синтеза и распознавания речи и выберите активную конфигурацию для каждого из них.';

  @override
  String get settingsCategoryAboutTitle => 'Примерно Operit2';

  @override
  String get settingsCategoryAboutSubtitle => 'Версия, проект и лицензия';

  @override
  String get settingsCategoryAboutDescription =>
      'Просмотр версии Operit2, ссылок на проекты и лицензий с открытым исходным кодом.';

  @override
  String get aboutUpdateSection => 'Обновления';

  @override
  String get aboutAppDescription =>
      'Рабочая панель ИИ для терминала и рабочего стола, с разговорами, рабочими пространствами, инструментами, плагинами, MCP, удаленными подключениями и веб-доступом.';

  @override
  String get aboutWebsite => 'Официальный сайт';

  @override
  String get aboutWiki => 'Вики';

  @override
  String get aboutContributorsWallTitle => 'Без вас Operit не стал бы таким';

  @override
  String get aboutRoleCoreMaintainer => 'Основной разработчик';

  @override
  String get aboutRoleContributor => 'Участник проекта';

  @override
  String get aboutQqChannel => 'Канал QQ';

  @override
  String get aboutCopyChannelId => 'Скопировать ID канала';

  @override
  String aboutChannelIdCopied(String id) {
    return 'ID канала скопирован: $id';
  }

  @override
  String get aboutReadingVersion => 'Чтение информации по версии...';

  @override
  String get aboutUpToDate => 'Вы находитесь в последней версии';

  @override
  String get aboutCheckingUpdates => 'Проверка обновлений...';

  @override
  String get aboutRetryCheck => 'Проверка обновлений не удалась.';

  @override
  String get aboutCheckHint => 'Выберите для проверки обновлений';

  @override
  String get aboutProject => 'Проект';

  @override
  String get aboutSource => 'Источник проекта';

  @override
  String get aboutDocs => 'Документация';

  @override
  String get aboutDocsSubtitle =>
      'Readme and Command-line Guide (англ.) (недоступная ссылка)';

  @override
  String get aboutLicenses => 'Лицензии Open Source';

  @override
  String get aboutLicenseSubtitle => 'Operit2 лицензируется по AGPL-3.0';

  @override
  String get aboutContact => 'Контакт';

  @override
  String get aboutDeveloper => 'Разработчик AAswordman';

  @override
  String get aboutCopyright => '© 2025-2026 Operit. Все права защищены.';

  @override
  String aboutReadVersionFailed(String error) {
    return 'Не могу прочитать информацию по версии: $error';
  }

  @override
  String aboutVersion(String version) {
    return 'Версия $version';
  }

  @override
  String aboutUpdatingTo(String version) {
    return 'Обновление до $version. Выберите для просмотра прогресс.';
  }

  @override
  String aboutLinkCopied(String url) {
    return 'Ни одно приложение не может открыть эту ссылку. Скопировано в буфер обмена: $url';
  }

  @override
  String get settingsToolsAdvanced => 'Расширенные настройки';

  @override
  String get settingsToolsReadOnly => 'Читать только';

  @override
  String get settingsToolsReadWrite => 'Читать и писать';

  @override
  String get settingsToolsFullAccess => 'Полный доступ';

  @override
  String get settingsToolsSandboxed =>
      'Sandboxed (с поддержкой MacOS App Sandbox)';

  @override
  String get settingsToolsUnsandboxed =>
      'Не песочница (отключение MacOS App Sandbox)';

  @override
  String get settingsToolsIsolation => 'Изоляция приложений';

  @override
  String get settingsToolsRestrictions => 'Ограничения возможностей ИИ';

  @override
  String get settingsToolsConfirmCalls => 'Инструмент для подтверждения звонка';

  @override
  String get settingsToolsConfirmDirectCalls =>
      'Одобрение относится к инструментам, которые ИИ вызывает напрямую.';

  @override
  String get settingsToolsRuntimeEnvironment => 'Текущая среда Runtime';

  @override
  String get settingsToolsPlatform => 'Платформа';

  @override
  String get settingsToolsOuterIsolation => 'Изоляция хоста';

  @override
  String get settingsToolsFileCapability => 'Файловые возможности';

  @override
  String get settingsToolsTerminalCapability => 'Возможности терминала';

  @override
  String get settingsToolsRegistered => 'Зарегистрированный';

  @override
  String get settingsToolsUnregistered => 'незарегистрированный';

  @override
  String get settingsToolsAuthorizations => 'Разрешения';

  @override
  String get settingsToolsStructuredCapabilities =>
      'Структурированные возможности';

  @override
  String get settingsToolsNotGranted => 'Не предоставлено';

  @override
  String get settingsToolsSystemRequired => 'Требуется системное действие';

  @override
  String get settingsToolsOpenSettings => 'Открытые настройки';

  @override
  String get settingsToolsUnavailable => 'Недоступный';

  @override
  String get settingsToolsHandle => 'Обзор';

  @override
  String get settingsToolsReadOnlyDescription =>
      'ИИ может читать текущее рабочее пространство и не может запускать инструменты, которые пишут на него.';

  @override
  String get settingsToolsReadWriteDescription =>
      'ИИ может читать и писать в текущее рабочее пространство. Песочница в приложении остается включенной.';

  @override
  String get settingsToolsFullAccessDescription =>
      'ИИ может читать и писать в текущее рабочее пространство. Этот режим отключает песочницу в приложении.';

  @override
  String settingsToolsAuthorizationFailed(String error) {
    return 'Разрешение не удалось: $error';
  }

  @override
  String settingsToolsItemCount(int count) {
    String _temp0 = intl.Intl.pluralLogic(
      count,
      locale: localeName,
      other: '$count элемента',
      many: '$count элементов',
      few: '$count элемента',
      one: '$count элемент',
    );
    return '$_temp0';
  }

  @override
  String get settingsUsageTabAnalytics => 'Использование токенов и скорость';

  @override
  String get settingsUsageTabQuotas => 'Балансы и квоты';

  @override
  String get settingsUsageDeviceScopeAll => 'Все космические устройства';

  @override
  String get settingsUsageDeviceScopeLocal => 'Это устройство';

  @override
  String get settingsUsageExportJson => 'Копировать JSON отчет';

  @override
  String get settingsUsageExportCsv => 'Скопировать таблицу CSV';

  @override
  String get settingsUsageExportCopied => 'Отчет скопирован в буфер обмена';

  @override
  String get settingsUsageResetScopeTitle => 'Статистика использования Reset';

  @override
  String get settingsUsageResetLocalOnly => 'Это устройство только';

  @override
  String get settingsUsageResetAllSpace => 'Все устройства пространства';

  @override
  String get settingsUsageResetScopeWarning =>
      'Локальный сброс сохраняет синхронизированные записи на других устройствах; Космический сброс очищает историю всех подключенных устройств.';

  @override
  String get settingsUsageKpiThroughput => 'Скорость генерации Avg';

  @override
  String settingsUsageKpiTtftMedian(String ttft) {
    return 'Средний TTFT: $ttft';
  }

  @override
  String settingsUsageKpiSpeedSamples(int count) {
    return '$count Потоковый';
  }

  @override
  String get settingsUsageKpiReasoning => 'Рассуждения';

  @override
  String get settingsUsageKpiCacheWrite => 'Запись в кэш';

  @override
  String settingsUsageKpiSuccessRate(int ok, int err) {
    return 'Успешно: $ok · Ошибок и отмен: $err';
  }

  @override
  String get settingsUsageTimelineSpeedTitle =>
      'Скорость генерации (токенов/с)';

  @override
  String settingsUsageTimelineSpeedDetail(String speed, String ttft) {
    return 'Поток: $speed токенов/с · До первого токена: $ttft';
  }

  @override
  String get settingsUsageTimelineNoSpeedData =>
      'За этот период нет потоковых запросов длительностью от 100 мс';

  @override
  String get settingsUsageAttrModels => 'Модели';

  @override
  String get settingsUsageAttrSources => 'Функция и источник';

  @override
  String get settingsUsageAttrDevices => 'Устройства пространства';

  @override
  String get settingsUsageAttrLogs => 'Журнал запросов';

  @override
  String get settingsUsageColSpeed => 'Скорость';

  @override
  String get settingsUsageColTtft => 'До первого токена';

  @override
  String get settingsUsageColSpend => 'Примерная стоимость';

  @override
  String get settingsUsageColShare => 'Доля';

  @override
  String get settingsUsageDeviceUnknown => 'Локальный или устаревший узел';

  @override
  String get settingsUsageLogFilterRecent => 'Недавние';

  @override
  String get settingsUsageLogFilterTopTokens => 'Больше всего токенов';

  @override
  String get settingsUsageLogFilterIssues => 'Ошибки и отмены';

  @override
  String get settingsUsageLogFilterReasoning => 'Рассуждения';

  @override
  String get settingsUsageStatusCompleted => 'Завершён';

  @override
  String get settingsUsageStatusCancelled => 'Отменён';

  @override
  String get settingsUsageStatusFailed => 'Ошибка';

  @override
  String get settingsUsageRequestDetailTitle => 'Показатели запроса';

  @override
  String settingsUsageLatencyBreakdown(String wait, String stream) {
    return 'Ожидание: $wait · Передача: $stream';
  }

  @override
  String get settingsQuotaProbeAll => 'Обновить всё';

  @override
  String get settingsQuotaCheckinAll => 'Отметиться у всех';

  @override
  String settingsQuotaCheckinAllDone(Object count) {
    return 'Запрошена ежедневная отметка у провайдеров: $count';
  }

  @override
  String settingsQuotaRunsOut(String amount, String when) {
    return '$amount · Срок действия: $when';
  }

  @override
  String settingsQuotaLeftAmount(String amount) {
    return 'Осталось: $amount';
  }

  @override
  String get settingsQuotaAside =>
      'Этот остаток учитывается отдельно от тарифа. Когда он исчерпается, аккаунт продолжит работать.';

  @override
  String get settingsQuotaCheckin => 'Отметиться';

  @override
  String get settingsQuotaCheckinAuto => 'Автоматическая отметка';

  @override
  String get settingsQuotaCheckinNever => 'Ещё не отмечались';

  @override
  String get settingsQuotaCheckinClaimed => 'Отметка получена';

  @override
  String get settingsQuotaCheckinDone => 'Вы уже отметились сегодня';

  @override
  String get settingsQuotaCheckinIneligible =>
      'Для этого аккаунта ежедневная отметка недоступна';

  @override
  String get settingsQuotaCheckinInactive =>
      'Сейчас нет акции с ежедневной отметкой';

  @override
  String get settingsQuotaCheckinCaptcha =>
      'Провайдер требует пройти капчу. Отметьтесь в его приложении.';

  @override
  String get settingsQuotaCheckinOwnApp =>
      'Отметиться можно только в приложении провайдера.';

  @override
  String get settingsQuotaCheckinFailed =>
      'Провайдер не ответил. Повторите попытку позже.';

  @override
  String settingsQuotaCheckinCredit(Object credit) {
    return 'Начислено кредитов: +$credit';
  }

  @override
  String settingsQuotaCheckinStreak(Object count) {
    return 'Дней подряд: $count';
  }

  @override
  String get settingsQuotaProbeSingle => 'Обновить';

  @override
  String get settingsQuotaProbeViaNode => 'Запросить через узел пространства';

  @override
  String get settingsQuotaFilterAll => 'Все';

  @override
  String get settingsQuotaFilterBalance => 'Балансы';

  @override
  String get settingsQuotaFilterSubscription => 'Тарифы';

  @override
  String get settingsQuotaFilterLocal => 'Локальные';

  @override
  String get settingsQuotaFilterBudget => 'Бюджеты и консоль';

  @override
  String get settingsQuotaRemainingLabel => 'Остаток';

  @override
  String get settingsQuotaCashLabel => 'Средства';

  @override
  String get settingsQuotaGrantedLabel => 'Начислено';

  @override
  String get settingsQuotaUsedLabel => 'Использовано';

  @override
  String get settingsQuotaDailyUsedLabel => 'Сегодня';

  @override
  String get settingsQuotaMonthlyUsedLabel => 'За месяц';

  @override
  String settingsQuotaKeyPoolCount(int count) {
    return '$count ключи от пула';
  }

  @override
  String get settingsQuotaStatusOk => 'Активный';

  @override
  String get settingsQuotaStatusUnauthorized => 'несанкционированный';

  @override
  String get settingsQuotaStatusError => 'Ошибка';

  @override
  String get settingsQuotaStatusStale => 'Не запрашивал';

  @override
  String get settingsQuotaStatusUnsupported => 'Общественность API';

  @override
  String settingsQuotaProbedBy(String device, String time) {
    return 'Проверено $device $time';
  }

  @override
  String get settingsQuotaOpenConsole => 'Консоль';

  @override
  String get settingsQuotaProtocolConfig => 'Протокол';

  @override
  String get settingsQuotaSetBudget => 'Бюджетная квота';

  @override
  String get settingsQuotaEditBudget => 'Редактировать бюджет';

  @override
  String settingsQuotaBudgetProgress(String spent, String limit) {
    return '$spent / $limit Этот цикл';
  }

  @override
  String get settingsQuotaBudgetExceeded => 'Бюджетный порог оповещения';

  @override
  String get settingsQuotaDialogBudgetLimit => 'Ежемесячный лимит расходов';

  @override
  String get settingsQuotaDialogResetDay => 'День сброса циклов (1-28)';

  @override
  String get settingsQuotaDialogAlertPct => 'Порог оповещения (%)';

  @override
  String get settingsQuotaDialogProtocolLabel =>
      'Протокол сбалансированного запроса';

  @override
  String get settingsQuotaDialogCustomPath => 'Обычай URL / относительный путь';

  @override
  String get settingsQuotaDialogAmountJsonPath => 'Путь к вершине JSON';

  @override
  String get settingsQuotaDialogCurrencyJsonPath =>
      'Валюта JSON точка пути (факультативно)';

  @override
  String get settingsQuotaDialogClear => 'Удалить';

  @override
  String get settingsQuotaEmptyProviders =>
      'Поставщики моделей пока не настроены';

  @override
  String get settingsQuotaLocalZeroCost =>
      'Вывод на устройстве · нулевая API плата';

  @override
  String get settingsUsageColStatus => 'статус';

  @override
  String get settingsUsageColTime => 'Время';

  @override
  String get settingsUsageModeStream => 'Поток';

  @override
  String get settingsUsageModeNonStream => 'Стандарт';

  @override
  String get settingsUsageTopModelsTitle => 'Модельный дистрибутив и Token Mix';

  @override
  String get settingsUsageTokenMixLabel => 'Токеновая композиция';

  @override
  String get settingsUsageDirectInputLabel => 'Прямой ввод';

  @override
  String get settingsUsageNoModelsInRange => 'Никакого трафика в этом окне';

  @override
  String get settingsUsageKpiNoPriceHint =>
      'Ни одна модель ценообразования не соответствует';

  @override
  String get settingsUsageKpiStreamHint =>
      'Потребности в потоковом ответе ≥ 100 мс';

  @override
  String settingsUsageHeatmapWeeks(int weeks) {
    return '$weeks Недельная активность';
  }

  @override
  String get settingsQuotaSummaryTotalRemaining => 'Отслеженный баланс';

  @override
  String settingsQuotaSummaryProviders(int ready, int total) {
    return '$ready активный · $total сконфигурированный';
  }

  @override
  String settingsQuotaSummaryAlertCount(int count) {
    return '$count Предупреждения';
  }

  @override
  String settingsUsageHeatmapSubtitle(int weeks) {
    return 'Ежедневное использование в течение последних $weeks недель';
  }

  @override
  String get settingsUsageHeatmapMetricTokens => 'токен';

  @override
  String get settingsUsageHeatmapMetricRequests => 'Запросы';

  @override
  String get settingsUsageHeatmapMetricCost => 'Стоимость';

  @override
  String get settingsUsageWeekdayMon => 'Мон Мон';

  @override
  String get settingsUsageWeekdayWed => 'Свадьба';

  @override
  String get settingsUsageWeekdayFri => 'Фри';

  @override
  String get settingsUsageWeekdaySun => 'Солнце';

  @override
  String get peerRelayReceiving => 'Эстафета';

  @override
  String get peerRelayReceivingHint =>
      'Откройте друг друга через сети, используя реле. Очистите адрес реле, чтобы отключить его.';

  @override
  String get peerRelayServer => 'Адрес ретрансляции';

  @override
  String get peerRelayRegistrationToken => 'Сервер Access Token';

  @override
  String get peerRelayRegistrationTokenHint =>
      'Предоставлено оператором ретрансляции для авторизации использования сервиса. Оставьте пустой, чтобы сохранить сохраненный токен доступа для этого ретранслятора.';

  @override
  String get peerRelayDevice => 'Обнаружено через реле';

  @override
  String get peerRelayDiscoveryToken => 'Ключ группы Discovery';

  @override
  String get peerRelayDiscoveryTokenHint =>
      'Выберите ключ. Онлайн-устройства с одним и тем же ключом на этом реле могут находить друг друга в Add-устройстве.';

  @override
  String get peerRelayDiscoveryTokenInvalid =>
      'Введите ключ группы обнаружения (1-256 байт).';

  @override
  String get appUpdateDownloadOptions => 'Скачать опции';

  @override
  String get appUpdateDownloadSource => 'Скачать Source';

  @override
  String get appUpdateSourceAutomatic => 'Автоматический (рекомендуется)';

  @override
  String get appUpdateSourceDirect => 'GitHub Прямой';

  @override
  String get appUpdateSourceHelp =>
      'В ручном выборе используется только этот источник. Переключение во время загрузки запускает его снова.';

  @override
  String get appUpdateBrowserDownload =>
      'Скачать полный инсталлятор в браузере';

  @override
  String get appUpdateBrowserDirectHelp =>
      'Скачайте прямо из GitHub в вашем браузере, а затем установите вручную.';

  @override
  String get appUpdateBrowserSourceHelp =>
      'Скачайте из выбранного источника в браузере, затем установите вручную.';

  @override
  String get appUpdateBrowserOpened => 'Браузерная загрузка открыта';

  @override
  String get appUpdateBrowserOpenedHelp =>
      'Завершите загрузку в браузере, затем откройте установщик. Загрузка в приложении остановлена; прогресс браузера здесь не показан.';

  @override
  String get appUpdateDownloadInApp => 'Скачать в App';

  @override
  String get extensionQuickOpen => 'Открытые подробности';

  @override
  String get extensionQuickHideFromAi => 'Скрыться от AI';

  @override
  String get extensionQuickShowToAi => 'Показать ИИ';

  @override
  String get extensionQuickUpdate => 'Обновить';

  @override
  String get extensionQuickCopyId => 'Идентификатор';

  @override
  String get extensionQuickIdCopied => 'ID копировался';

  @override
  String get creatorSignOutDescription =>
      'Вы не сможете публиковать или управлять рыночным контентом после подписания.Установленные расширения не затронуты, и вы можете войти снова в любое время.';

  @override
  String get creatorGithubConnected => 'GitHub Подключено';

  @override
  String get creatorSignInHeading => 'Войдите в GitHub и начните создавать';

  @override
  String get creatorSignInDescription =>
      'Публикуйте плагины, навыки и MCP, отслеживайте отзывы и получайте уведомления о комментариях и обзорах.';

  @override
  String get creatorSignInGithub => 'Войти в GitHub';

  @override
  String get settingsSectionAdd => 'Добавить';

  @override
  String get settingsAppearanceHue => 'Хюэ';

  @override
  String get settingsAppearanceSaturation => 'насыщение';

  @override
  String get settingsAppearanceBrightness => 'Яркость';

  @override
  String get settingsAppearancePresets => 'Предустановки';

  @override
  String get settingsModelAddProvider => 'Добавить модель провайдера';

  @override
  String get settingsModelCurrentMain => 'Текущая основная модель';

  @override
  String settingsModelContextLengthValue(String value) {
    return 'Длина контекста: $value';
  }

  @override
  String settingsModelFollowingMainCount(int following, int total) {
    return '$following/$total Следуйте основной модели';
  }

  @override
  String settingsModelAdvancedConfigurations(int count) {
    return 'Более продвинутые и мультимодальные конфигурации ($count)';
  }

  @override
  String settingsModelIndependentConfigurations(int count) {
    return '$count Независимые конфигурации';
  }

  @override
  String get a2aTaskTitle => 'Задание A2A';

  @override
  String get a2aTaskMessage => 'Задание или последующее сообщение';

  @override
  String get a2aTaskIdOptional =>
      'Идентификатор задачи (оставьте пустой для новой задачи)';

  @override
  String get a2aContextIdOptional => 'Context ID (необязательно)';

  @override
  String get a2aQueryTask => 'Получить задание';

  @override
  String get a2aRequestCancel => 'Отмена запроса';

  @override
  String get a2aHeadersInvalid => 'Заголовки должны быть JSON строковой картой';

  @override
  String get a2aAdd => 'Добавить A2A';

  @override
  String get a2aEdit => 'Редактировать A2A';

  @override
  String get a2aImportDescription =>
      'Подключите других агентов для совместной работы над задачами. Подключения управляются как расширения.';

  @override
  String get a2aServiceAddress => 'Адрес службы';

  @override
  String get a2aJsonConfig => 'JSON Конфигурация';

  @override
  String get a2aConfig => 'Конфигурация A2A';

  @override
  String get a2aIdHelp =>
      'Буквы, цифры, точки, подчеркивания или дефисы; имя пакета a2a.ID';

  @override
  String get a2aAddressLabel => 'Адрес карты агента или службы';

  @override
  String get a2aHeadersLabel => 'Заголовки (JSON)';

  @override
  String get a2aHeadersHelp =>
      'Добавить заголовки аутентификации, такие как авторизация';

  @override
  String get a2aReadCard => 'Прочитайте агентскую карточку';

  @override
  String get a2aImportFile => 'Импорт из файла конфигурации';

  @override
  String get a2aProcessing => 'Обработка...';

  @override
  String get skillImportTitle => 'Добавить мастерство';

  @override
  String get skillImportDirect => 'Пишите вручную';

  @override
  String get skillImportRepository => 'Репозиторий URL';

  @override
  String get skillImportId => 'Идентификатор квалификации';

  @override
  String get skillImportDescription => 'Описание';

  @override
  String get skillImportContent => 'Контент';

  @override
  String get skillImportContentHint =>
      'Напишите инструкцию по использованию этого навыка';

  @override
  String get skillImportChooseZip => 'Выберите ZIP файл';

  @override
  String get skillImportImportedNotLoaded =>
      'Файлы навыков были импортированы, но не могли быть загружены. Обновите список расширений и проверьте ошибки сканирования навыков.';

  @override
  String skillImportAttachmentCount(int count) {
    return 'Прикрепления $count';
  }

  @override
  String skillImportLoadFailed(String errors) {
    return 'Недостаточные навыки загрузки:\n$errors';
  }

  @override
  String skillImportNoneAdded(String result) {
    return 'Никаких новых навыков: $result';
  }

  @override
  String get chatIntroGreeting => 'Чем могу помочь?';

  @override
  String get chatIntroSubtitle => 'Ваш новый чат готов';

  @override
  String get chatPreviousVariant => 'Предыдущий вариант ответа';

  @override
  String get chatNextVariant => 'Следующий вариант ответа';

  @override
  String get chatScrollToBottom => 'Прокрутить до дна';

  @override
  String get chatContextCheckpoint => 'Контрольно-пропускной пункт';

  @override
  String chatSummaryTimingAndTokens(
    String summary,
    int duration,
    String input,
    String output,
  ) {
    return '$summary · ${duration}s · Ввод $input Выход $output';
  }

  @override
  String chatSummaryTiming(String summary, int duration) {
    return '$summary · $duration с';
  }

  @override
  String chatSummaryTokens(String summary, String input, String output) {
    return '$summary · Вход $input Выход $output';
  }

  @override
  String get spaceGraphRelationships => 'Отношения между устройствами';

  @override
  String get spaceGraphTopology => 'Топология соединений';

  @override
  String get spaceGraphShowTopology => 'Исследуйте связи';

  @override
  String get spaceGraphShowRelationships => 'Вернуться к отношениям';

  @override
  String get spaceGraphDeviceDetails => 'Просмотр устройства и соединений';

  @override
  String get spaceGraphRelationshipsHint =>
      'Наведите курсор или выберите устройство · Выберите центр для изучения соединений';

  @override
  String get spaceGraphTopologyHint =>
      'Синий: спаренный · Тил: автоматический · См. детали статуса пунктирной ссылки';

  @override
  String get spaceGraphPairedConnection => 'Сопряжение';

  @override
  String get spaceGraphAutomaticConnection =>
      'Автоматическая связь в пространстве';

  @override
  String spaceGraphActiveConnections(int count) {
    return 'Локальных соединений: $count';
  }

  @override
  String get spaceGraphEmpty =>
      'Пространство готово. Подключите другое устройство.';

  @override
  String spaceGraphDeviceCount(int count) {
    return 'Устройств: $count';
  }

  @override
  String get spaceGraphCompactRelationshipsHint =>
      'Нажмите на устройство, чтобы узнать подробности, или на центр, чтобы увидеть соединения.';

  @override
  String get spaceGraphCompactTopologyHint =>
      'Синий: сопряжение; бирюзовый: автоматическая связь; пунктир: подробности по нажатию.';

  @override
  String get spaceGraphNoConnections => 'Соединений пока нет';

  @override
  String spaceGraphProtocolVersion(int version) {
    return 'Протокол версии $version';
  }

  @override
  String get spaceGraphOnline => 'Подключено';

  @override
  String get spaceGraphConnecting => 'Устанавливается локальное соединение';

  @override
  String get spaceGraphOffline => 'Не подключено';

  @override
  String get spaceGraphVersionMismatch =>
      'Версия несовместима · Подключение недоступно';

  @override
  String get spaceGraphAnnounced => 'Об этом сообщает Peer';

  @override
  String get spaceGraphUnknown => 'неизвестный';

  @override
  String get extensionScopeChoose => 'Выберите, где хранить';

  @override
  String get extensionScopeDevice => 'Это устройство только';

  @override
  String get extensionScopeDeviceDescription =>
      'Содержание и конфигурация остаются на этом устройстве и не синхронизируются.';

  @override
  String get extensionScopeSpace => 'Пространство устройств';

  @override
  String get extensionScopeSpaceDescription =>
      'Содержание, конфигурация и включенная синхронизация состояния с другими устройствами в пространстве.Секреты в конфигурации также совместно используются.';

  @override
  String chatAttachmentHostError(String error) {
    return 'Невозможность чтения вложений хостов: $error';
  }

  @override
  String chatAttachmentAddError(String error) {
    return 'Не удалось добавить вложение: $error';
  }

  @override
  String chatAttachmentFileError(String name, String error) {
    return 'Недостаток добавления $name: $error';
  }

  @override
  String get chatCannotRollback => 'Не может откатиться назад';

  @override
  String get chatCannotEditAndResend => 'Не может редактировать и пересылать';

  @override
  String get chatWorkspaceSnapshotOverwritten =>
      'Восстановить можно только последние изменения рабочего пространства. Этот снимок сообщения был перезаписан более поздними изменениями; используйте Git для управления файлами.';

  @override
  String get chatRegenerateBusy =>
      'Этот разговор занят. Подождите, пока он закончится, прежде чем регенерировать.';

  @override
  String chatInsertSummaryError(String error) {
    return 'Не удалось вставить резюме: $error';
  }

  @override
  String get creatorPending => 'Предстоящий обзор';

  @override
  String get creatorApproved => 'Утвержденный';

  @override
  String get creatorChangesRequested => 'Запрошенные изменения';

  @override
  String get creatorRejected => 'отвергнутый';

  @override
  String get creatorWithdrawn => 'Удаленный';

  @override
  String get creatorReasonMetadataIncomplete => 'Неполные метаданные';

  @override
  String get creatorReasonInstallInvalid =>
      'Недействительная конфигурация установки';

  @override
  String get creatorReasonRepositoryUnreachable => 'Репозиторий недоступен';

  @override
  String get creatorReasonRepositoryInvalid =>
      'Содержание репозитория нарушает требования';

  @override
  String get creatorReasonEntryUnusable => 'Вход неиспользуемый';

  @override
  String get creatorReasonLowQuality => 'Качество слишком низкое';

  @override
  String get creatorReasonAiHallucination => 'Проблемы галлюцинаций ИИ';

  @override
  String get creatorReasonSecurityRisk => 'Риск безопасности';

  @override
  String get creatorReasonDuplicate => 'Дублирование представления';

  @override
  String get creatorReasonPolicyViolation => 'Нарушение политики платформы';

  @override
  String get creatorNotListed => 'Не перечислено';

  @override
  String get creatorPendingListing => 'Ожидание листинга';

  @override
  String get creatorPublished => 'Опубликовано';

  @override
  String get creatorSubmitted => 'Представленный';

  @override
  String get creatorReviewDetails => 'Подробности обзора';

  @override
  String get creatorRemove => 'Удалить';

  @override
  String get creatorPublishVersion => 'Опубликовать новую версию';

  @override
  String get creatorSubmitRevision => 'Представление пересмотренного варианта';

  @override
  String get creatorConfirmRemove => 'Подтвердить удаление';

  @override
  String creatorCooldownHoursMinutes(int hours, int minutes) {
    return '$hours ч $minutes мин';
  }

  @override
  String creatorCooldownHours(int hours) {
    return '$hours ч';
  }

  @override
  String creatorCooldownMinutes(int minutes) {
    return '$minutesм';
  }

  @override
  String creatorUpdatedAt(String kind, String date) {
    return '$kind · Обновлено $date';
  }

  @override
  String creatorRevisionCooldown(String duration) {
    return 'Пересмотренные материалы все еще на охлаждении $duration.';
  }

  @override
  String creatorWithdrawMessage(String title) {
    return '«$title» будет удален с рынка и другие больше не смогут его найти или установить.Ваш издательский репозиторий останется, и вы можете опубликовать новую версию, чтобы перечислить его снова.';
  }

  @override
  String get skillImportZipButton => 'Выберите ZIP файл';

  @override
  String get extensionDependencyIssues => 'Проблемы плагин-зависимости';

  @override
  String extensionDependencyIssueTitle(String pluginName, String status) {
    return '$pluginName · $status';
  }

  @override
  String get extensionDependencyMissing => 'Не установлен';

  @override
  String get extensionDependencyDisabled => 'Не допускается';

  @override
  String get extensionDependencyIncompatible => 'Несовместимая версия';

  @override
  String get extensionDependencyUnresolved => 'Неразрешенная зависимость';

  @override
  String get extensionDependencySuspended => 'Зависимость приостановилась';

  @override
  String get extensionDependencySuspendedBy => 'Задержка с другим плагином';

  @override
  String get extensionDependencyMissingDescription =>
      'Этот необходимый плагин не установлен.';

  @override
  String get extensionDependencyDisabledDescription =>
      'Требуемый плагин установлен, но не включен.';

  @override
  String get extensionDependencyIncompatibleDescription =>
      'Требуемая версия плагина не соответствует диапазону, заявленному в манифесте.';

  @override
  String get extensionDependencyUnresolvedDescription =>
      'Требуемый плагин имеет круговую или нереализованную зависимость. Текущий плагин прекратил загрузку.';

  @override
  String get extensionDependencySuspendedDescription =>
      'Требуемый плагин приостанавливается активным рабочим пространством. Отключение этого рабочего пространства восстанавливает его прежнее включенное состояние.';

  @override
  String extensionDependencySuspendedByDescription(String pluginName) {
    return 'Приостановлено рабочее пространство «$pluginName». Данные плагина и предшествующее включенное состояние сохраняются.';
  }

  @override
  String extensionDependencyMinVersion(String version) {
    return 'Требуется ≥ $version';
  }

  @override
  String extensionDependencyMaxVersion(String version) {
    return 'Требуется ≤ $version';
  }

  @override
  String extensionDependencyInstalledVersion(String version) {
    return 'Установка v$version';
  }

  @override
  String extensionDependencyDescriptionWithVersions(
    String description,
    String versions,
  ) {
    return '$description $versions';
  }

  @override
  String get snapshotImportSelectAll => 'Импортировать всё';

  @override
  String get snapshotImportPreferences => 'Настройки и темы';

  @override
  String get snapshotImportCharacters => 'Персонажи, инструкции и память';

  @override
  String get snapshotImportSelectionHelp =>
      'Выберите разделы для переноса. Ошибочные записи будут пропущены и появятся в отчёте. Старые вложения могут быть недоступны без файлов ресурсов. Если настройки моделей не импортируются, настройте модели отдельно.';

  @override
  String get snapshotImportResult => 'Результаты импорта';

  @override
  String get snapshotImportProcessed => 'Обработано';

  @override
  String get snapshotImportIssues =>
      'Ошибки и пропущенные записи (см. подробности)';

  @override
  String get speechVoiceInputPauseTitle =>
      'Допустимая пауза при голосовом вводе';

  @override
  String get speechVoiceInputPauseDescription =>
      'Запись закончится, если пауза превысит это время. Крайнее левое положение отключает автоматическую остановку.';

  @override
  String get speechVoiceInputManual => 'Вручную';

  @override
  String speechVoiceInputSeconds(int seconds) {
    return '$seconds с';
  }
}
