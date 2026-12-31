// ignore_for_file: file_names, constant_identifier_names

import 'dart:async';

import 'package:flutter/foundation.dart' show mapEquals;
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../core/proxy/generated/CoreProxyModels.g.dart'
    show SummaryPromptConfig, SummaryPromptSettings;
import 'AppLanguage.dart';

export 'package:operit_ui/operit_ui.dart' show ThemePreferenceSnapshot;
export 'AppLanguage.dart';

/// Orders the tool display slider from most detailed to most compact.
enum ToolDisplayMode { detailed, whileRunning, standard, minimal }

class LongPastedTextInputSettings {
  /// Creates the global settings for converting long pasted text to attachments.
  const LongPastedTextInputSettings({
    required this.enabled,
    required this.threshold,
  });

  final bool enabled;
  final int threshold;
}

class UserPreferencesManager {
  const UserPreferencesManager({
    GeneratedCoreProxyClients clients = const GeneratedCoreProxyClients(
      ProxyCoreRuntimeBridge(),
    ),
  }) : _clients = clients;

  final GeneratedCoreProxyClients _clients;

  static const String DEFAULT_PROFILE_ID = 'default';
  static const String MEDIA_TYPE_IMAGE = 'image';
  static const String MEDIA_TYPE_VIDEO = 'video';
  static const String CHAT_STYLE_CURSOR = 'cursor';
  static const String CHAT_STYLE_BUBBLE = 'bubble';
  static const String INPUT_STYLE_CLASSIC = 'classic';
  static const String INPUT_STYLE_AGENT = 'agent';

  /// Names the only built-in conversation tab, independent of old grouping values.
  static const String CHAT_SIDEBAR_WORKSPACE_TAB = 'workspace';
  static const String BUBBLE_IMAGE_RENDER_MODE_TILED_NINE_SLICE =
      'tiled_nine_slice';
  static const String BUBBLE_IMAGE_RENDER_MODE_NINE_PATCH = 'nine_patch';
  static const String AVATAR_SHAPE_CIRCLE = 'circle';
  static const String AVATAR_SHAPE_SQUARE = 'square';
  static const String ON_COLOR_MODE_AUTO = 'auto';
  static const String ON_COLOR_MODE_LIGHT = 'light';
  static const String ON_COLOR_MODE_DARK = 'dark';
  static const String FONT_TYPE_SYSTEM = 'system';
  static const String FONT_TYPE_FILE = 'file';
  static const String FONT_TYPE_DEVICE = 'device';
  static const String SYSTEM_FONT_DEFAULT = 'default';
  static const String SYSTEM_FONT_SERIF = 'serif';
  static const String SYSTEM_FONT_SANS_SERIF = 'sans-serif';
  static const String SYSTEM_FONT_MONOSPACE = 'monospace';
  static const String SYSTEM_FONT_CURSIVE = 'cursive';
  static const int longPastedTextInputMinimumThreshold = 1000;
  static const int longPastedTextInputMaximumThreshold = 20000;
  static const int longPastedTextInputThresholdStep = 500;
  static const int defaultLongPastedTextInputThreshold = 3000;

  /// Shares the committed language with all application and system surfaces.
  static final ValueNotifier<AppLanguage> appLanguage =
      ValueNotifier<AppLanguage>(AppLanguage.system);

  /// Resolves the application's language for surfaces outside the widget tree.
  static Locale get resolvedAppLocale => appLanguage.value.resolveLocale(
    WidgetsBinding.instance.platformDispatcher.locales,
  );

  /// An unset preference keeps the application's desktop/mobile layout default.
  static final ValueNotifier<bool?> enterSendsMessage = ValueNotifier<bool?>(
    null,
  );

  /// Reflects the committed screen preference in all settings views.
  static final keepScreenOnDuringWork = ValueNotifier<bool>(true);

  /// Shares the committed tool display mode across settings and chat views.
  static final toolDisplayMode = ValueNotifier(ToolDisplayMode.standard);

  /// Keeps message navigation on the right until the user enables the left side.
  static final ValueNotifier<bool> chatScrollNavigatorOnLeft =
      ValueNotifier<bool>(false);

  static final ValueNotifier<LongPastedTextInputSettings>
  longPastedTextInputSettings = ValueNotifier<LongPastedTextInputSettings>(
    const LongPastedTextInputSettings(
      enabled: true,
      threshold: defaultLongPastedTextInputThreshold,
    ),
  );

  static const String _fileName = 'user_preferences.preferences.json';
  static const String _languageFileName = 'app_language.preferences.json';
  static const String _KEY_CHAT_SIDEBAR_TAB = 'chat_sidebar_tab_v1';
  static const String _KEY_APP_LANGUAGE = 'app_language';

  /// Loads the current draft and the built-in summary fields from the core.
  Future<SummaryPromptSettings> loadSummaryPrompt() =>
      _clients.preferencesUserPreferencesManager.getSummaryPromptSettings();

  /// Composes the unsaved draft without persisting it or contacting a model.
  Future<String> previewSummaryPrompt(SummaryPromptConfig config) => _clients
      .preferencesUserPreferencesManager
      .previewSummaryPrompt(config: config);

  /// Commits the selected summary sections and rules for all conversations.
  Future<void> saveSummaryPrompt(SummaryPromptConfig config) => _clients
      .preferencesUserPreferencesManager
      .saveSummaryPrompt(config: config);

  /// Loads the language before mounting the configured application.
  Future<AppLanguage> loadAppLanguage() async {
    final values = await _clients.preferencesPreferenceStorageManager
        .getPreferences(
          fileName: _languageFileName,
          keys: <String>[_KEY_APP_LANGUAGE],
        );
    return AppLanguage.fromPreference(values[_KEY_APP_LANGUAGE]);
  }

  /// Observes committed language changes from other windows on this device.
  Stream<AppLanguage> appLanguageFlow() => _clients
      .preferencesPreferenceStorageManager
      .preferencesFlow(fileName: _languageFileName)
      .map((values) => AppLanguage.fromPreference(values[_KEY_APP_LANGUAGE]))
      .distinct();

  /// Persists a language choice before refreshing the running application.
  Future<void> saveAppLanguage(AppLanguage language) async {
    await _clients.preferencesPreferenceStorageManager.setPreferences(
      fileName: _languageFileName,
      values: <String, Object?>{_KEY_APP_LANGUAGE: language.code ?? 'system'},
    );
    appLanguage.value = language;
  }

  /// Maps the shared snapshot onto the existing Space preference keys.
  static const Map<String, String> _appearancePreferenceKeys = <String, String>{
    'themeMode': 'theme_mode',
    'themePaletteJson': 'theme_palette_json',
    'useCustomColors': 'use_custom_colors',
    'customPrimaryColor': 'custom_primary_color',
    'customSecondaryColor': 'custom_secondary_color',
    'useBackgroundImage': 'use_background_image',
    'backgroundImageUri': 'background_image_uri',
    'backgroundMediaType': 'background_media_type',
    'backgroundImageOpacity': 'background_image_opacity',
    'videoBackgroundMuted': 'video_background_muted',
    'videoBackgroundLoop': 'video_background_loop',
    'useBackgroundBlur': 'use_background_blur',
    'backgroundBlurRadius': 'background_blur_radius',
    'transparentSurfaceEnabled': 'transparent_surface_enabled',
    'sidebarBackgroundColor': 'sidebar_background_color',
    'useSidebarBackgroundImage': 'use_sidebar_background_image',
    'sidebarBackgroundImageUri': 'sidebar_background_image_uri',
    'sidebarBackgroundImageOpacity': 'sidebar_background_image_opacity',
    'sidebarSurfaceStyle': 'sidebar_surface_style',
    'sidebarButtonSurfaceStyle': 'sidebar_button_surface_style',
    'topBarSurfaceStyle': 'top_bar_surface_style',
    'inputSurfaceStyle': 'input_surface_style',
    'cursorUserBubbleSurfaceStyle': 'cursor_user_bubble_surface_style',
    'userBubbleSurfaceStyle': 'user_bubble_surface_style',
    'aiBubbleSurfaceStyle': 'ai_bubble_surface_style',
    'panelSurfaceStyle': 'panel_surface_style',
    'cardSurfaceStyle': 'card_surface_style',
    'controlSurfaceStyle': 'control_surface_style',
    'chatInputFloating': 'chat_input_floating',
    'inputStyle': 'input_style',
    'inputBackgroundColor': 'input_background_color',
    'inputRoundedCornersEnabled': 'input_rounded_corners_enabled',
    'inputUseImage': 'input_use_image',
    'inputImageUri': 'input_image_uri',
    'inputImageRenderMode': 'input_image_render_mode',
    'inputImageCropLeft': 'input_image_crop_left',
    'inputImageCropTop': 'input_image_crop_top',
    'inputImageCropRight': 'input_image_crop_right',
    'inputImageCropBottom': 'input_image_crop_bottom',
    'inputImageRepeatStart': 'input_image_repeat_start',
    'inputImageRepeatEnd': 'input_image_repeat_end',
    'inputImageRepeatYStart': 'input_image_repeat_y_start',
    'inputImageRepeatYEnd': 'input_image_repeat_y_end',
    'inputImageScale': 'input_image_scale',
    'inputSettingsAsset': 'input_settings_asset',
    'inputSettingsAssetSize': 'input_settings_asset_size',
    'inputAttachmentAsset': 'input_attachment_asset',
    'inputAttachmentAssetSize': 'input_attachment_asset_size',
    'inputMicAsset': 'input_mic_asset',
    'inputMicAssetSize': 'input_mic_asset_size',
    'inputSendAsset': 'input_send_asset',
    'inputSendAssetSize': 'input_send_asset_size',
    'inputStopAsset': 'input_stop_asset',
    'inputStopAssetSize': 'input_stop_asset_size',
    'userChatStyle': 'user_chat_style',
    'aiChatStyle': 'ai_chat_style',
    'bubbleShowAvatar': 'bubble_show_avatar',
    'bubbleWideLayoutEnabled': 'bubble_wide_layout_enabled',
    'cursorUserBubbleColor': 'cursor_user_bubble_color',
    'bubbleUserBubbleColor': 'bubble_user_bubble_color',
    'bubbleAiBubbleColor': 'bubble_ai_bubble_color',
    'bubbleUserTextColor': 'bubble_user_text_color',
    'bubbleAiTextColor': 'bubble_ai_text_color',
    'bubbleUserUseImage': 'bubble_user_use_image',
    'bubbleAiUseImage': 'bubble_ai_use_image',
    'bubbleUserImageUri': 'bubble_user_image_uri',
    'bubbleAiImageUri': 'bubble_ai_image_uri',
    'bubbleUserImageRenderMode': 'bubble_user_image_render_mode',
    'bubbleAiImageRenderMode': 'bubble_ai_image_render_mode',
    'bubbleUserImageCropLeft': 'bubble_user_image_crop_left',
    'bubbleUserImageCropTop': 'bubble_user_image_crop_top',
    'bubbleUserImageCropRight': 'bubble_user_image_crop_right',
    'bubbleUserImageCropBottom': 'bubble_user_image_crop_bottom',
    'bubbleUserImageRepeatStart': 'bubble_user_image_repeat_start',
    'bubbleUserImageRepeatEnd': 'bubble_user_image_repeat_end',
    'bubbleUserImageRepeatYStart': 'bubble_user_image_repeat_y_start',
    'bubbleUserImageRepeatYEnd': 'bubble_user_image_repeat_y_end',
    'bubbleUserImageScale': 'bubble_user_image_scale',
    'bubbleAiImageCropLeft': 'bubble_ai_image_crop_left',
    'bubbleAiImageCropTop': 'bubble_ai_image_crop_top',
    'bubbleAiImageCropRight': 'bubble_ai_image_crop_right',
    'bubbleAiImageCropBottom': 'bubble_ai_image_crop_bottom',
    'bubbleAiImageRepeatStart': 'bubble_ai_image_repeat_start',
    'bubbleAiImageRepeatEnd': 'bubble_ai_image_repeat_end',
    'bubbleAiImageRepeatYStart': 'bubble_ai_image_repeat_y_start',
    'bubbleAiImageRepeatYEnd': 'bubble_ai_image_repeat_y_end',
    'bubbleAiImageScale': 'bubble_ai_image_scale',
    'bubbleUserRoundedCornersEnabled': 'bubble_rounded_corners_enabled',
    'bubbleAiRoundedCornersEnabled': 'bubble_ai_rounded_corners_enabled',
    'bubbleUserContentPaddingLeft': 'bubble_content_padding_left',
    'bubbleUserContentPaddingRight': 'bubble_content_padding_right',
    'bubbleAiContentPaddingLeft': 'bubble_ai_content_padding_left',
    'bubbleAiContentPaddingRight': 'bubble_ai_content_padding_right',
    'chatContentHorizontalPadding': 'chat_content_horizontal_padding',
    'chatSettingsButtonRightMargin': 'chat_settings_button_right_margin',
    'aiMarkdownLineHeight': 'ai_markdown_line_height',
    'aiMarkdownLetterSpacing': 'ai_markdown_letter_spacing',
    'customUserAvatarUri': 'custom_user_avatar_uri',
    'userAvatarSize': 'user_avatar_size',
    'aiAvatarSize': 'ai_avatar_size',
    'avatarShape': 'avatar_shape',
    'avatarCornerRadius': 'avatar_corner_radius',
    'useCustomFont': 'use_custom_font',
    'fontType': 'font_type',
    'systemFontName': 'system_font_name',
    'customFontPath': 'custom_font_path',
    'fontScale': 'font_scale',
    'codeFontType': 'code_font_type',
    'codeFontSystemName': 'code_font_system_name',
    'codeFontPath': 'code_font_path',
    'bubbleUserUseCustomFont': 'bubble_user_use_custom_font',
    'bubbleUserFontType': 'bubble_user_font_type',
    'bubbleUserSystemFontName': 'bubble_user_system_font_name',
    'bubbleUserCustomFontPath': 'bubble_user_custom_font_path',
    'bubbleAiUseCustomFont': 'bubble_ai_use_custom_font',
    'bubbleAiFontType': 'bubble_ai_font_type',
    'bubbleAiSystemFontName': 'bubble_ai_system_font_name',
    'bubbleAiCustomFontPath': 'bubble_ai_custom_font_path',
    'showThinkingProcess': 'show_thinking_process',
    'showModelProvider': 'show_model_provider',
    'showModelName': 'show_model_name',
    'showRoleName': 'show_role_name',
    'showUserName': 'show_user_name',
    'showMessageTokenStats': 'show_message_token_stats',
    'showMessageTimingStats': 'show_message_timing_stats',
    'showMessageTimestamp': 'show_message_timestamp',
    'showInputProcessingStatus': 'show_input_processing_status',
    'uiEngine': 'ui_engine',
  };

  static const ThemePreferenceSnapshot defaultThemePreferenceSnapshot =
      ThemePreferenceDefaults.snapshot;

  static const String _KEY_LONG_PASTED_TEXT_INPUT_ENABLED =
      'long_pasted_text_input_enabled';
  static const String _KEY_ENTER_SENDS_MESSAGE = 'enter_sends_message';
  static const String _KEY_CHAT_SCROLL_NAVIGATOR_ON_LEFT =
      'chat_scroll_navigator_on_left';
  static const String _KEY_LONG_PASTED_TEXT_INPUT_THRESHOLD =
      'long_pasted_text_input_threshold';

  /// Observes committed user preferences, including changes synchronized from peers.
  Stream<Map<String, Object?>> preferencesFlow() {
    return _clients.preferencesPreferenceStorageManager
        .preferencesFlow(fileName: _fileName)
        .distinct(mapEquals);
  }

  static const _compressionKey = 'context_compression_mode';
  static const _dynamicCompressionKey = 'dynamic_context_compression';
  // Share pending saves between menus on the same Core connection only.
  static final _compressionWrites = Expando<Future<void>>();

  /// Reads the selected summary mode directly from persisted preferences.
  Future<String> loadCompressionMode() async {
    await _compressionWrites[_clients.bridge];
    final values = await _getValues([_compressionKey, _dynamicCompressionKey]);
    return switch (values[_compressionKey]) {
      'detailed' => 'detailed',
      'dynamic' => 'dynamic',
      'minimal' => 'minimal',
      _ => values[_dynamicCompressionKey] == true ? 'dynamic' : 'minimal',
    };
  }

  /// Persists a selected summary mode and verifies the committed value.
  Future<void> saveCompressionMode(String mode) async {
    if (!const {'minimal', 'dynamic', 'detailed'}.contains(mode)) {
      throw ArgumentError.value(mode, 'mode');
    }
    final bridge = _clients.bridge;
    final previous = _compressionWrites[bridge];
    final done = Completer<void>();
    _compressionWrites[bridge] = done.future;
    try {
      await previous;
      await _setValues({_compressionKey: mode});
      final savedValues = await _getValues([_compressionKey]);
      if (savedValues[_compressionKey] != mode) {
        throw StateError('Compression mode preference did not persist');
      }
    } finally {
      if (identical(_compressionWrites[bridge], done.future)) {
        _compressionWrites[bridge] = null;
      }
      done.complete();
    }
  }

  /// Observes the explicit Enter preference, preserving the unset default state.
  Stream<bool?> enterSendsMessageFlow() => preferencesFlow()
      .map(
        (values) => _decodeEnterSendsMessage(values[_KEY_ENTER_SENDS_MESSAGE]),
      )
      .distinct();

  /// Decodes the optional switch without accepting malformed persisted values.
  bool? _decodeEnterSendsMessage(Object? value) =>
      value == null ? null : _decodeBool(value);

  /// Loads the Enter preference before the application mounts its composers.
  Future<bool?> loadEnterSendsMessage() async {
    final values = await _getValues(<String>[_KEY_ENTER_SENDS_MESSAGE]);
    return _decodeEnterSendsMessage(values[_KEY_ENTER_SENDS_MESSAGE]);
  }

  /// Commits a manual choice and updates all active composer bindings.
  Future<void> saveEnterSendsMessage(bool enabled) async {
    await _setValues(<String, Object?>{_KEY_ENTER_SENDS_MESSAGE: enabled});
    enterSendsMessage.value = enabled;
  }

  static const _keepScreenOnKey = 'keep_screen_on_during_work';

  /// Enables screen protection by default for both new and existing profiles.
  Stream<bool> keepScreenOnDuringWorkFlow() => preferencesFlow().map((values) {
    final value = values[_keepScreenOnKey];
    return value == null ? true : _decodeBool(value);
  }).distinct();

  /// Commits the preference before updating the visible switch.
  Future<void> saveKeepScreenOnDuringWork(bool enabled) async {
    await _setValues({_keepScreenOnKey: enabled});
    keepScreenOnDuringWork.value = enabled;
  }

  static const _toolDisplayModeKey = 'tool_display_mode';

  /// Keeps the existing transcript layout for profiles without a saved choice.
  ToolDisplayMode _decodeToolDisplayMode(Map<String, Object?> values) {
    final name = values[_toolDisplayModeKey];
    if (name == null) return ToolDisplayMode.standard;
    for (final mode in ToolDisplayMode.values) {
      if (mode.name == name) return mode;
    }
    throw FormatException('Invalid tool display mode', name);
  }

  /// Reads the mode before the first conversation mounts.
  Future<ToolDisplayMode> loadToolDisplayMode() async =>
      _decodeToolDisplayMode(await _getValues([_toolDisplayModeKey]));

  /// Observes changes committed by other windows or devices.
  Stream<ToolDisplayMode> toolDisplayModeFlow() =>
      preferencesFlow().map(_decodeToolDisplayMode).distinct();

  /// Publishes the selected mode after the shared preference is saved.
  Future<void> saveToolDisplayMode(ToolDisplayMode mode) async {
    await _setValues({_toolDisplayModeKey: mode.name});
    toolDisplayMode.value = mode;
  }

  /// Observes the shared message navigator placement preference.
  Stream<bool> chatScrollNavigatorOnLeftFlow() => preferencesFlow()
      .map(
        (values) => _decodeChatScrollNavigatorOnLeft(
          values[_KEY_CHAT_SCROLL_NAVIGATOR_ON_LEFT],
        ),
      )
      .distinct();

  /// Defines right-side placement as the initial value and rejects invalid data.
  bool _decodeChatScrollNavigatorOnLeft(Object? value) =>
      value == null ? false : _decodeBool(value);

  /// Loads placement before the application mounts its chat views.
  Future<bool> loadChatScrollNavigatorOnLeft() async {
    final values = await _getValues(<String>[
      _KEY_CHAT_SCROLL_NAVIGATOR_ON_LEFT,
    ]);
    return _decodeChatScrollNavigatorOnLeft(
      values[_KEY_CHAT_SCROLL_NAVIGATOR_ON_LEFT],
    );
  }

  /// Persists placement and refreshes all mounted chat views.
  Future<void> saveChatScrollNavigatorOnLeft(bool enabled) async {
    await _setValues(<String, Object?>{
      _KEY_CHAT_SCROLL_NAVIGATOR_ON_LEFT: enabled,
    });
    chatScrollNavigatorOnLeft.value = enabled;
  }

  /// Observes and validates the global long-paste settings from the shared store.
  Stream<LongPastedTextInputSettings> longPastedTextInputSettingsFlow() {
    return preferencesFlow()
        .map(
          (values) => <String, Object?>{
            for (final key in <String>[
              _KEY_LONG_PASTED_TEXT_INPUT_ENABLED,
              _KEY_LONG_PASTED_TEXT_INPUT_THRESHOLD,
            ])
              if (values.containsKey(key)) key: values[key],
          },
        )
        .distinct(mapEquals)
        .map(_decodeLongPastedTextInputSettings);
  }

  /// Observes the new opaque tab selection without consulting legacy grouping keys.
  Stream<String> chatSidebarTabFlow() => preferencesFlow()
      .map((values) => _decodeChatSidebarTab(values[_KEY_CHAT_SIDEBAR_TAB]))
      .distinct();

  /// Defines workspace as the initial state of the new key and rejects corrupt values.
  String _decodeChatSidebarTab(Object? value) {
    if (value == null) {
      return CHAT_SIDEBAR_WORKSPACE_TAB;
    }
    if (value is! String) {
      throw const FormatException("chat sidebar tab must be a string");
    }
    if (value.trim().isEmpty) {
      throw const FormatException(
        'The persisted chat sidebar tab ID is blank.',
      );
    }
    return value;
  }

  /// Loads the opaque tab selection without translating legacy character preferences.
  Future<String> loadChatSidebarTab() async {
    final values = await _getValues(<String>[_KEY_CHAT_SIDEBAR_TAB]);
    return _decodeChatSidebarTab(values[_KEY_CHAT_SIDEBAR_TAB]);
  }

  /// Persists a caller-owned opaque tab ID without interpreting package input.
  Future<void> saveChatSidebarTab(String tabId) async {
    if (tabId.trim().isEmpty) {
      throw ArgumentError.value(tabId, 'tabId', 'must not be blank');
    }
    await _setValues(<String, Object?>{_KEY_CHAT_SIDEBAR_TAB: tabId});
  }

  /// Loads the global settings for converting long pasted text to attachments.
  Future<void> loadLongPastedTextInputSettings() async {
    final values = await _getValues(<String>[
      _KEY_LONG_PASTED_TEXT_INPUT_ENABLED,
      _KEY_LONG_PASTED_TEXT_INPUT_THRESHOLD,
    ]);
    longPastedTextInputSettings.value = _decodeLongPastedTextInputSettings(
      values,
    );
  }

  /// Decodes persisted long-paste settings without concealing malformed values.
  LongPastedTextInputSettings _decodeLongPastedTextInputSettings(
    Map<String, Object?> values,
  ) {
    final enabledValue = values[_KEY_LONG_PASTED_TEXT_INPUT_ENABLED];
    final thresholdValue = values[_KEY_LONG_PASTED_TEXT_INPUT_THRESHOLD];
    final settings = LongPastedTextInputSettings(
      enabled: enabledValue == null ? true : _decodeBool(enabledValue),
      threshold: thresholdValue == null
          ? defaultLongPastedTextInputThreshold
          : thresholdValue as int,
    );
    if (settings.threshold < longPastedTextInputMinimumThreshold ||
        settings.threshold > longPastedTextInputMaximumThreshold) {
      throw StateError(
        'long pasted text threshold is outside the supported range: '
        '${settings.threshold}',
      );
    }
    return settings;
  }

  /// Persists the global settings for converting long pasted text to attachments.
  Future<void> saveLongPastedTextInputSettings({
    required bool enabled,
    required int threshold,
  }) async {
    if (threshold < longPastedTextInputMinimumThreshold ||
        threshold > longPastedTextInputMaximumThreshold) {
      throw ArgumentError.value(
        threshold,
        'threshold',
        'must be within the supported long pasted text range',
      );
    }
    final settings = LongPastedTextInputSettings(
      enabled: enabled,
      threshold: threshold,
    );
    await _setValues(<String, Object?>{
      _KEY_LONG_PASTED_TEXT_INPUT_ENABLED: enabled,
      _KEY_LONG_PASTED_TEXT_INPUT_THRESHOLD: threshold,
    });
    longPastedTextInputSettings.value = settings;
  }

  /// Reads personal appearance from the original synchronized Space preferences.
  Future<ThemePreferenceSnapshot> resolveThemePreferenceSnapshot() async {
    final preferences = await _getValues(<String>[
      ..._appearancePreferenceKeys.values,
      'use_system_theme',
    ]);
    final resolved = _themeSnapshotFromPreferences(preferences);
    if (preferences['use_system_theme'] == null) return resolved;
    await _clients.application.themeConfigManager().patchAppearance(
      initialSnapshot: defaultThemePreferenceSnapshot.toJson(),
      values: <String, Object?>{'theme_mode': resolved.themeMode.name},
      removeKeys: const <String>[],
    );
    return resolved;
  }

  /// Projects committed watch payloads without rereading storage for every event.
  Stream<ThemePreferenceSnapshot> themePreferenceSnapshotFlow() =>
      preferencesFlow()
          .map(_appearancePreferences)
          .distinct(mapEquals)
          .map(_themeSnapshotFromPreferences);

  /// Combines Space appearance and device-local language for standalone windows.
  Stream<({ThemePreferenceSnapshot appearance, AppLanguage language})>
  windowPreferencesFlow() => Stream.multi((controller) {
    ThemePreferenceSnapshot? appearance;
    AppLanguage? language;
    var completed = 0;

    /// Publishes only after both stores have supplied their initial values.
    void emit() {
      if (appearance != null && language != null) {
        controller.add((appearance: appearance!, language: language!));
      }
    }

    /// Completes the combined stream once both preference watches finish.
    void complete() {
      if (++completed == 2) controller.close();
    }

    final appearanceSubscription = themePreferenceSnapshotFlow().listen(
      (value) {
        appearance = value;
        emit();
      },
      onError: controller.addError,
      onDone: complete,
    );
    final languageSubscription = appLanguageFlow().listen(
      (value) {
        language = value;
        emit();
      },
      onError: controller.addError,
      onDone: complete,
    );
    controller.onCancel = () async {
      await Future.wait(<Future<void>>[
        appearanceSubscription.cancel(),
        languageSubscription.cancel(),
      ]);
    };
  });

  /// Filters unrelated settings before appearance validation and change detection.
  static Map<String, Object?> _appearancePreferences(
    Map<String, Object?> preferences,
  ) => <String, Object?>{
    for (final key in <String>[
      ..._appearancePreferenceKeys.values,
      'use_system_theme',
    ])
      if (preferences.containsKey(key)) key: preferences[key],
  };

  /// Decodes only appearance keys, including the released system-theme flag.
  static ThemePreferenceSnapshot _themeSnapshotFromPreferences(
    Map<String, Object?> preferences,
  ) {
    final snapshot = defaultThemePreferenceSnapshot.toJson();
    for (final entry in _appearancePreferenceKeys.entries) {
      final value = preferences[entry.value];
      if (value != null) snapshot[entry.key] = value;
    }
    final resolved = ThemePreferenceSnapshot.fromJson(snapshot);
    final legacySystemTheme = preferences['use_system_theme'];
    if (legacySystemTheme == null) return resolved;
    if (_decodeBool(legacySystemTheme)) {
      snapshot['themeMode'] = ThemeMode.system.name;
    }
    return ThemePreferenceSnapshot.fromJson(snapshot);
  }

  /// Atomically patches shared appearance and its active saved configuration.
  Future<void> saveAppearanceFields(Map<String, Object?> updates) async {
    final values = <String, Object?>{};
    final removeKeys = <String>[];
    for (final entry in updates.entries) {
      final key = _appearancePreferenceKeys[entry.key];
      if (key == null)
        throw ArgumentError('Unknown appearance field: ${entry.key}');
      if (entry.value == null) {
        removeKeys.add(key);
      } else {
        values[key] = entry.value;
      }
    }
    await _clients.application.themeConfigManager().patchAppearance(
      initialSnapshot: defaultThemePreferenceSnapshot.toJson(),
      values: values,
      removeKeys: removeKeys,
    );
  }

  /// Atomically edits synchronized personal appearance using the released keys.
  Future<void> saveThemeSettings({
    ThemeMode? themeMode,
    bool? useCustomColors,
    int? customPrimaryColor,
    int? customSecondaryColor,
    bool? useBackgroundImage,
    String? backgroundImageUri,
    double? backgroundImageOpacity,
    String? backgroundMediaType,
    bool? videoBackgroundMuted,
    bool? videoBackgroundLoop,
    bool? useBackgroundBlur,
    double? backgroundBlurRadius,
    bool? transparentSurfaceEnabled,
    bool? chatInputFloating,
    String? inputStyle,
    String? userChatStyle,
    String? aiChatStyle,
    bool? bubbleShowAvatar,
    bool? bubbleWideLayoutEnabled,
    int? cursorUserBubbleColor,
    int? bubbleUserBubbleColor,
    int? bubbleAiBubbleColor,
    int? bubbleUserTextColor,
    int? bubbleAiTextColor,
    bool? bubbleUserUseImage,
    bool? bubbleAiUseImage,
    String? bubbleUserImageUri,
    String? bubbleAiImageUri,
    String? bubbleUserImageRenderMode,
    String? bubbleAiImageRenderMode,
    double? bubbleUserImageCropLeft,
    double? bubbleUserImageCropTop,
    double? bubbleUserImageCropRight,
    double? bubbleUserImageCropBottom,
    double? bubbleUserImageRepeatStart,
    double? bubbleUserImageRepeatEnd,
    double? bubbleUserImageRepeatYStart,
    double? bubbleUserImageRepeatYEnd,
    double? bubbleUserImageScale,
    double? bubbleAiImageCropLeft,
    double? bubbleAiImageCropTop,
    double? bubbleAiImageCropRight,
    double? bubbleAiImageCropBottom,
    double? bubbleAiImageRepeatStart,
    double? bubbleAiImageRepeatEnd,
    double? bubbleAiImageRepeatYStart,
    double? bubbleAiImageRepeatYEnd,
    double? bubbleAiImageScale,
    bool? bubbleUserRoundedCornersEnabled,
    bool? bubbleAiRoundedCornersEnabled,
    double? bubbleUserContentPaddingLeft,
    double? bubbleUserContentPaddingRight,
    double? bubbleAiContentPaddingLeft,
    double? bubbleAiContentPaddingRight,
    double? chatContentHorizontalPadding,
    double? chatSettingsButtonRightMargin,
    double? aiMarkdownLineHeight,
    double? aiMarkdownLetterSpacing,
    bool? showThinkingProcess,
    bool? showModelProvider,
    bool? showModelName,
    bool? showRoleName,
    bool? showUserName,
    bool? showMessageTokenStats,
    bool? showMessageTimingStats,
    bool? showMessageTimestamp,
    double? userAvatarSize,
    double? aiAvatarSize,
    String? avatarShape,
    double? avatarCornerRadius,
    bool? showInputProcessingStatus,
    bool? useCustomFont,
    String? fontType,
    String? systemFontName,
    String? customFontPath,
    double? fontScale,
    String? codeFontType,
    String? codeFontSystemName,
    String? codeFontPath,
    String? uiEngine,
    bool? bubbleUserUseCustomFont,
    String? bubbleUserFontType,
    String? bubbleUserSystemFontName,
    String? bubbleUserCustomFontPath,
    bool? bubbleAiUseCustomFont,
    String? bubbleAiFontType,
    String? bubbleAiSystemFontName,
    String? bubbleAiCustomFontPath,
  }) async {
    final changesGlobalFont =
        fontType != null || systemFontName != null || customFontPath != null;
    await saveAppearanceFields(<String, Object?>{
      if (useCustomColors != null ||
          customPrimaryColor != null ||
          customSecondaryColor != null)
        'themePaletteJson': null,
      if (themeMode != null) 'themeMode': themeMode.name,
      if (useCustomColors != null) 'useCustomColors': useCustomColors,
      if (customPrimaryColor != null) 'customPrimaryColor': customPrimaryColor,
      if (customSecondaryColor != null)
        'customSecondaryColor': customSecondaryColor,
      if (useBackgroundImage != null) 'useBackgroundImage': useBackgroundImage,
      if (backgroundImageUri != null) 'backgroundImageUri': backgroundImageUri,
      if (backgroundImageOpacity != null)
        'backgroundImageOpacity': backgroundImageOpacity,
      if (backgroundMediaType != null)
        'backgroundMediaType': backgroundMediaType,
      if (videoBackgroundMuted != null)
        'videoBackgroundMuted': videoBackgroundMuted,
      if (videoBackgroundLoop != null)
        'videoBackgroundLoop': videoBackgroundLoop,
      if (useBackgroundBlur != null) 'useBackgroundBlur': useBackgroundBlur,
      if (backgroundBlurRadius != null)
        'backgroundBlurRadius': backgroundBlurRadius,
      if (transparentSurfaceEnabled != null)
        'transparentSurfaceEnabled': transparentSurfaceEnabled,
      if (chatInputFloating != null) 'chatInputFloating': chatInputFloating,
      if (inputStyle != null) 'inputStyle': inputStyle,
      if (userChatStyle != null) 'userChatStyle': userChatStyle,
      if (aiChatStyle != null) 'aiChatStyle': aiChatStyle,
      if (bubbleShowAvatar != null) 'bubbleShowAvatar': bubbleShowAvatar,
      if (bubbleWideLayoutEnabled != null)
        'bubbleWideLayoutEnabled': bubbleWideLayoutEnabled,
      if (cursorUserBubbleColor != null)
        'cursorUserBubbleColor': cursorUserBubbleColor,
      if (bubbleUserBubbleColor != null)
        'bubbleUserBubbleColor': bubbleUserBubbleColor,
      if (bubbleAiBubbleColor != null)
        'bubbleAiBubbleColor': bubbleAiBubbleColor,
      if (bubbleUserTextColor != null)
        'bubbleUserTextColor': bubbleUserTextColor,
      if (bubbleAiTextColor != null) 'bubbleAiTextColor': bubbleAiTextColor,
      if (bubbleUserUseImage != null) 'bubbleUserUseImage': bubbleUserUseImage,
      if (bubbleAiUseImage != null) 'bubbleAiUseImage': bubbleAiUseImage,
      if (bubbleUserImageUri != null) 'bubbleUserImageUri': bubbleUserImageUri,
      if (bubbleAiImageUri != null) 'bubbleAiImageUri': bubbleAiImageUri,
      if (bubbleUserImageRenderMode != null)
        'bubbleUserImageRenderMode': bubbleUserImageRenderMode,
      if (bubbleAiImageRenderMode != null)
        'bubbleAiImageRenderMode': bubbleAiImageRenderMode,
      if (bubbleUserImageCropLeft != null)
        'bubbleUserImageCropLeft': bubbleUserImageCropLeft,
      if (bubbleUserImageCropTop != null)
        'bubbleUserImageCropTop': bubbleUserImageCropTop,
      if (bubbleUserImageCropRight != null)
        'bubbleUserImageCropRight': bubbleUserImageCropRight,
      if (bubbleUserImageCropBottom != null)
        'bubbleUserImageCropBottom': bubbleUserImageCropBottom,
      if (bubbleUserImageRepeatStart != null)
        'bubbleUserImageRepeatStart': bubbleUserImageRepeatStart,
      if (bubbleUserImageRepeatEnd != null)
        'bubbleUserImageRepeatEnd': bubbleUserImageRepeatEnd,
      if (bubbleUserImageRepeatYStart != null)
        'bubbleUserImageRepeatYStart': bubbleUserImageRepeatYStart,
      if (bubbleUserImageRepeatYEnd != null)
        'bubbleUserImageRepeatYEnd': bubbleUserImageRepeatYEnd,
      if (bubbleUserImageScale != null)
        'bubbleUserImageScale': bubbleUserImageScale,
      if (bubbleAiImageCropLeft != null)
        'bubbleAiImageCropLeft': bubbleAiImageCropLeft,
      if (bubbleAiImageCropTop != null)
        'bubbleAiImageCropTop': bubbleAiImageCropTop,
      if (bubbleAiImageCropRight != null)
        'bubbleAiImageCropRight': bubbleAiImageCropRight,
      if (bubbleAiImageCropBottom != null)
        'bubbleAiImageCropBottom': bubbleAiImageCropBottom,
      if (bubbleAiImageRepeatStart != null)
        'bubbleAiImageRepeatStart': bubbleAiImageRepeatStart,
      if (bubbleAiImageRepeatEnd != null)
        'bubbleAiImageRepeatEnd': bubbleAiImageRepeatEnd,
      if (bubbleAiImageRepeatYStart != null)
        'bubbleAiImageRepeatYStart': bubbleAiImageRepeatYStart,
      if (bubbleAiImageRepeatYEnd != null)
        'bubbleAiImageRepeatYEnd': bubbleAiImageRepeatYEnd,
      if (bubbleAiImageScale != null) 'bubbleAiImageScale': bubbleAiImageScale,
      if (bubbleUserRoundedCornersEnabled != null)
        'bubbleUserRoundedCornersEnabled': bubbleUserRoundedCornersEnabled,
      if (bubbleAiRoundedCornersEnabled != null)
        'bubbleAiRoundedCornersEnabled': bubbleAiRoundedCornersEnabled,
      if (bubbleUserContentPaddingLeft != null)
        'bubbleUserContentPaddingLeft': bubbleUserContentPaddingLeft,
      if (bubbleUserContentPaddingRight != null)
        'bubbleUserContentPaddingRight': bubbleUserContentPaddingRight,
      if (bubbleAiContentPaddingLeft != null)
        'bubbleAiContentPaddingLeft': bubbleAiContentPaddingLeft,
      if (bubbleAiContentPaddingRight != null)
        'bubbleAiContentPaddingRight': bubbleAiContentPaddingRight,
      if (chatContentHorizontalPadding != null)
        'chatContentHorizontalPadding': chatContentHorizontalPadding,
      if (chatSettingsButtonRightMargin != null)
        'chatSettingsButtonRightMargin': chatSettingsButtonRightMargin,
      if (aiMarkdownLineHeight != null)
        'aiMarkdownLineHeight': aiMarkdownLineHeight,
      if (aiMarkdownLetterSpacing != null)
        'aiMarkdownLetterSpacing': aiMarkdownLetterSpacing,
      if (showThinkingProcess != null)
        'showThinkingProcess': showThinkingProcess,
      if (showModelProvider != null) 'showModelProvider': showModelProvider,
      if (showModelName != null) 'showModelName': showModelName,
      if (showRoleName != null) 'showRoleName': showRoleName,
      if (showUserName != null) 'showUserName': showUserName,
      if (showMessageTokenStats != null)
        'showMessageTokenStats': showMessageTokenStats,
      if (showMessageTimingStats != null)
        'showMessageTimingStats': showMessageTimingStats,
      if (showMessageTimestamp != null)
        'showMessageTimestamp': showMessageTimestamp,
      if (userAvatarSize != null) 'userAvatarSize': userAvatarSize,
      if (aiAvatarSize != null) 'aiAvatarSize': aiAvatarSize,
      if (avatarShape != null) 'avatarShape': avatarShape,
      if (avatarCornerRadius != null) 'avatarCornerRadius': avatarCornerRadius,
      if (showInputProcessingStatus != null)
        'showInputProcessingStatus': showInputProcessingStatus,
      if (useCustomFont != null) 'useCustomFont': useCustomFont,
      if (fontType != null) 'fontType': fontType,
      if (systemFontName != null) 'systemFontName': systemFontName,
      if (customFontPath != null) 'customFontPath': customFontPath,
      if (fontScale != null) 'fontScale': fontScale,
      if (codeFontType != null) 'codeFontType': codeFontType,
      if (codeFontSystemName != null) 'codeFontSystemName': codeFontSystemName,
      if (codeFontPath != null) 'codeFontPath': codeFontPath,
      if (uiEngine != null) 'uiEngine': uiEngine,
      if (changesGlobalFont || bubbleUserUseCustomFont != null)
        'bubbleUserUseCustomFont': changesGlobalFont
            ? false
            : bubbleUserUseCustomFont,
      if (bubbleUserFontType != null) 'bubbleUserFontType': bubbleUserFontType,
      if (bubbleUserSystemFontName != null)
        'bubbleUserSystemFontName': bubbleUserSystemFontName,
      if (bubbleUserCustomFontPath != null)
        'bubbleUserCustomFontPath': bubbleUserCustomFontPath,
      if (changesGlobalFont || bubbleAiUseCustomFont != null)
        'bubbleAiUseCustomFont': changesGlobalFont
            ? false
            : bubbleAiUseCustomFont,
      if (bubbleAiFontType != null) 'bubbleAiFontType': bubbleAiFontType,
      if (bubbleAiSystemFontName != null)
        'bubbleAiSystemFontName': bubbleAiSystemFontName,
      if (bubbleAiCustomFontPath != null)
        'bubbleAiCustomFontPath': bubbleAiCustomFontPath,
    });
  }

  /// Resets shared appearance while preserving the independent user avatar.
  Future<void> resetThemeSettings() => _clients.application
      .themeConfigManager()
      .patchAppearance(
        initialSnapshot: defaultThemePreferenceSnapshot.toJson(),
        values: const <String, Object?>{},
        removeKeys: <String>[
          for (final entry in _appearancePreferenceKeys.entries)
            if (entry.key != 'customUserAvatarUri') entry.value,
        ],
      )
      .then((_) {});

  /// Explicitly replaces unreadable appearance while retaining the user avatar and saved configurations.
  Future<void> restoreDefaultAppearance() async {
    final values = await _getValues(const <String>['custom_user_avatar_uri']);
    final snapshot = defaultThemePreferenceSnapshot.toJson();
    if (values.containsKey('custom_user_avatar_uri')) {
      snapshot['customUserAvatarUri'] = values['custom_user_avatar_uri'];
    }
    await _clients.application.themeConfigManager().useCustomAppearance(
      snapshot: snapshot,
    );
  }

  /// Saves the independent user avatar through the ordinary preference owner.
  Future<void> saveGlobalUserAvatarSettings({
    required String customUserAvatarUri,
  }) => saveAppearanceFields(<String, Object?>{
    'customUserAvatarUri': customUserAvatarUri,
  });

  Future<Map<String, Object?>> _getValues(List<String> keys) {
    return _clients.preferencesPreferenceStorageManager.getPreferences(
      fileName: _fileName,
      keys: keys,
    );
  }

  Future<void> _setValues(Map<String, Object?> values) {
    return _clients.preferencesPreferenceStorageManager.setPreferences(
      fileName: _fileName,
      values: values,
    );
  }
}

/// Decodes one strict boolean preference value.
bool _decodeBool(Object value) {
  return switch (value) {
    true => true,
    false => false,
    _ => throw FormatException('invalid boolean preference: $value'),
  };
}
