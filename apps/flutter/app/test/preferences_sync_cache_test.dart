import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/data/preferences/VoiceInputPreferences.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/ui/common/layout/ApplicationZoomPreferences.dart';
import 'package:operit2/ui/features/settings/global_behavior/GlobalBehaviorSettingsPanel.dart';
import 'package:operit2/ui/main/layout/SidebarDockController.dart';
import 'package:operit2/ui/main/layout/SidebarDockPreferences.dart';
import 'package:operit2/ui/main/navigation/AppNavigationModels.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

import 'support/preferences_bridge.dart';

const _userFile = 'user_preferences.preferences.json';
const _languageFile = 'app_language.preferences.json';
const _zoomFile = 'application_zoom.preferences.json';
const _dockFile = 'sidebar_dock.preferences.json';

/// Verifies committed peer changes reach existing application-level caches.
void main() {
  TestWidgetsFlutterBinding.ensureInitialized();
  setUp(ClientLogger.initialize);

  test(
    'pause allowance defaults to manual, validates values and observes peers',
    () async {
      final bridge = PreferenceBridge()
        ..valuesByFile[_userFile]!['unrelated'] = true;
      final preferences = VoiceInputPreferences(
        clients: GeneratedCoreProxyClients(bridge),
      );
      expect(await preferences.load(), 0);
      final observed = <int>[];
      final subscription = preferences.watch().listen(observed.add);
      for (final seconds in [0, 1, 7, 10]) {
        await preferences.save(seconds);
        expect(await preferences.load(), seconds);
      }
      await Future<void>.delayed(Duration.zero);
      expect(observed.last, 10);
      expect(bridge.valuesByFile[_userFile]!['unrelated'], isTrue);
      await subscription.cancel();
      expect(bridge.activeWatches, 0);
      for (final invalid in [-1, 11, '3', 3.5]) {
        bridge.applyPeerPreferences(_userFile, {
          'voice_input_silence_seconds': invalid,
        });
        await expectLater(preferences.load(), throwsFormatException);
      }
      bridge.readError = StateError('offline');
      await expectLater(preferences.load(), throwsStateError);
      bridge.writeError = StateError('disk full');
      await expectLater(preferences.save(5), throwsStateError);
    },
  );

  test(
    'app language persists locally and ignores synchronized language choices',
    () async {
      final bridge = PreferenceBridge();
      final preferences = UserPreferencesManager(
        clients: GeneratedCoreProxyClients(bridge),
      );
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'app_language': 'fr',
      });
      addTearDown(
        () => UserPreferencesManager.appLanguage.value = AppLanguage.system,
      );
      expect(await preferences.loadAppLanguage(), AppLanguage.system);
      expect(bridge.preferenceWrites, 0);
      for (final language in AppLanguage.values) {
        await preferences.saveAppLanguage(language);
        expect(await preferences.loadAppLanguage(), language);
        expect(UserPreferencesManager.appLanguage.value, language);
      }
      expect(bridge.valuesByFile[_languageFile]!['app_language'], 'fr');
      await preferences.saveAppLanguage(AppLanguage.system);
      expect(bridge.valuesByFile[_languageFile]!['app_language'], 'system');
      expect(bridge.valuesByFile[_userFile]!['app_language'], 'fr');
      expect(await preferences.loadAppLanguage(), AppLanguage.system);

      final values = <AppLanguage>[];
      final errors = <Object>[];
      final subscription = preferences.appLanguageFlow().listen(
        values.add,
        onError: errors.add,
      );
      await _drainEvents();
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'app_language': 'invalid',
      });
      await _drainEvents();
      expect(values, <AppLanguage>[AppLanguage.system]);
      expect(await preferences.loadAppLanguage(), AppLanguage.system);
      bridge.applyPeerPreferences(_languageFile, <String, Object?>{
        'app_language': 'en',
      });
      bridge.applyPeerPreferences(_languageFile, <String, Object?>{
        'app_language': 'en',
        'theme_mode': 'dark',
      });
      bridge.applyPeerPreferences(_languageFile, <String, Object?>{});
      bridge.applyPeerPreferences(_languageFile, <String, Object?>{
        'app_language': 'zh-CN',
      });
      bridge.applyPeerPreferences(_languageFile, <String, Object?>{
        'app_language': 'invalid',
      });
      await _drainEvents();
      expect(values, <AppLanguage>[
        AppLanguage.system,
        AppLanguage.english,
        AppLanguage.system,
        AppLanguage.chinese,
        AppLanguage.system,
      ]);
      expect(errors, isEmpty);
      expect(await preferences.loadAppLanguage(), AppLanguage.system);
      await subscription.cancel();
      expect(bridge.activeWatches, 0);
    },
  );

  test(
    'window preferences combine shared themes with local language',
    () async {
      final bridge = PreferenceBridge();
      final preferences = UserPreferencesManager(
        clients: GeneratedCoreProxyClients(bridge),
      );
      final values =
          <({ThemePreferenceSnapshot appearance, AppLanguage language})>[];
      final subscription = preferences.windowPreferencesFlow().listen(
        values.add,
      );
      await _drainEvents();
      expect(values.single.language, AppLanguage.system);
      expect(bridge.activeWatches, 2);

      bridge.applyPeerPreferences(_languageFile, {'app_language': 'fr'});
      await _drainEvents();
      expect(values.last.language, AppLanguage.french);
      bridge.applyPeerPreferences(_userFile, {
        'theme_mode': 'dark',
        'app_language': 'en',
      });
      await _drainEvents();
      expect(values.last.appearance.themeMode, ThemeMode.dark);
      expect(values.last.language, AppLanguage.french);
      final emissions = values.length;
      bridge.applyPeerPreferences(_userFile, {
        'theme_mode': 'dark',
        'app_language': 'invalid',
      });
      await _drainEvents();
      expect(values, hasLength(emissions));

      await subscription.cancel();
      expect(bridge.activeWatches, 0);
    },
  );

  testWidgets(
    'chat layout switch saves minimal mode and reports write errors',
    (tester) async {
      final bridge = PreferenceBridge();
      final clients = GeneratedCoreProxyClients(bridge);
      final setting = UserPreferencesManager.minimalChatActivity;
      final previous = setting.value;
      addTearDown(() => setting.value = previous);
      setting.value = false;
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          supportedLocales: AppLocalizations.supportedLocales,
          home: OperitTheme(
            initialThemePreferenceSnapshot:
                UserPreferencesManager.defaultThemePreferenceSnapshot,
            initialThemeIsReady: false,
            unconfiguredChildEnabled: true,
            hostInteractionHostsEnabled: false,
            child: Scaffold(
              body: GlobalBehaviorSettingsPanel(
                preferences: UserPreferencesManager(clients: clients),
                voiceInputPreferences: VoiceInputPreferences(clients: clients),
              ),
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      final tile = find.byKey(const ValueKey('settings.minimalChatActivity'));
      await tester.ensureVisible(tile);
      await tester.pumpAndSettle();
      expect(find.text('极简模式'), findsOneWidget);
      await tester.tap(tile);
      await tester.pumpAndSettle();
      expect(setting.value, isTrue);
      expect(bridge.valuesByFile[_userFile]!['minimal_chat_activity'], isTrue);
      bridge.writeError = StateError('disk full');
      await tester.tap(tile);
      await tester.pumpAndSettle();
      expect(setting.value, isTrue);
      expect(find.textContaining('disk full'), findsWidgets);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  test('minimal activity is opt-in and observes committed changes', () async {
    final bridge = PreferenceBridge();
    final preferences = UserPreferencesManager(
      clients: GeneratedCoreProxyClients(bridge),
    );
    final setting = UserPreferencesManager.minimalChatActivity;
    final previous = setting.value;
    addTearDown(() => setting.value = previous);
    expect(await preferences.loadMinimalChatActivity(), isFalse);
    expect(bridge.preferenceWrites, 0);
    await preferences.saveMinimalChatActivity(true);
    expect(setting.value, isTrue);
    expect(await preferences.loadMinimalChatActivity(), isTrue);
    final observed = <bool>[];
    final errors = <Object>[];
    final subscription = preferences.minimalChatActivityFlow().listen(
      observed.add,
      onError: errors.add,
    );
    await _drainEvents();
    bridge.applyPeerPreferences(_userFile, <String, Object?>{
      'minimal_chat_activity': true,
      'theme_mode': 'dark',
    });
    bridge.applyPeerPreferences(_userFile, <String, Object?>{});
    bridge.applyPeerPreferences(_userFile, <String, Object?>{
      'minimal_chat_activity': 'invalid',
    });
    await _drainEvents();
    expect(observed, [true, false]);
    expect(errors.single, isA<FormatException>());
    await subscription.cancel();
    expect(bridge.activeWatches, 0);
    await preferences.saveMinimalChatActivity(false);
    expect(setting.value, isFalse);
    expect(await preferences.loadMinimalChatActivity(), isFalse);
  });

  test(
    'tool display starts in standard and persists each slider mode',
    () async {
      final bridge = PreferenceBridge();
      final preferences = UserPreferencesManager(
        clients: GeneratedCoreProxyClients(bridge),
      );
      final mode = UserPreferencesManager.toolDisplayMode;
      addTearDown(() => mode.value = ToolDisplayMode.standard);
      expect(await preferences.loadToolDisplayMode(), ToolDisplayMode.standard);
      final observed = <ToolDisplayMode>[];
      final subscription = preferences.toolDisplayModeFlow().listen(
        observed.add,
      );
      addTearDown(subscription.cancel);
      await _drainEvents();
      for (final choice in ToolDisplayMode.values) {
        await preferences.saveToolDisplayMode(choice);
        expect(mode.value, choice);
        expect(await preferences.loadToolDisplayMode(), choice);
      }
      await _drainEvents();
      expect(observed, [ToolDisplayMode.standard, ...ToolDisplayMode.values]);
    },
  );

  test(
    'navigator placement defaults right and persists and observes changes',
    () async {
      final bridge = PreferenceBridge();
      final preferences = UserPreferencesManager(
        clients: GeneratedCoreProxyClients(bridge),
      );
      addTearDown(
        () => UserPreferencesManager.chatScrollNavigatorOnLeft.value = false,
      );
      expect(await preferences.loadChatScrollNavigatorOnLeft(), isFalse);
      expect(bridge.preferenceWrites, 0);
      await preferences.saveChatScrollNavigatorOnLeft(true);
      expect(
        bridge.valuesByFile[_userFile]!['chat_scroll_navigator_on_left'],
        isTrue,
      );
      expect(UserPreferencesManager.chatScrollNavigatorOnLeft.value, isTrue);
      expect(await preferences.loadChatScrollNavigatorOnLeft(), isTrue);
      await preferences.saveChatScrollNavigatorOnLeft(false);
      expect(await preferences.loadChatScrollNavigatorOnLeft(), isFalse);
      expect(UserPreferencesManager.chatScrollNavigatorOnLeft.value, isFalse);

      final values = <bool>[];
      final errors = <Object>[];
      final subscription = preferences.chatScrollNavigatorOnLeftFlow().listen(
        values.add,
        onError: errors.add,
      );
      await _drainEvents();
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'chat_scroll_navigator_on_left': true,
      });
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'chat_scroll_navigator_on_left': true,
        'theme_mode': 'dark',
      });
      bridge.applyPeerPreferences(_userFile, <String, Object?>{});
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'chat_scroll_navigator_on_left': 'invalid',
      });
      await _drainEvents();
      expect(values, [false, true, false]);
      expect(errors.single, isA<FormatException>());
      expect(bridge.preferenceWrites, 2);
      await subscription.cancel();
      expect(bridge.activeWatches, 0);
    },
  );

  test(
    'Enter preference persists choices and rejects invalid values',
    () async {
      final bridge = PreferenceBridge();
      final preferences = UserPreferencesManager(
        clients: GeneratedCoreProxyClients(bridge),
      );
      addTearDown(() => UserPreferencesManager.enterSendsMessage.value = null);
      expect(await preferences.loadEnterSendsMessage(), isNull);
      expect(bridge.preferenceWrites, 0);
      await preferences.saveEnterSendsMessage(false);
      expect(bridge.valuesByFile[_userFile]!['enter_sends_message'], isFalse);
      expect(UserPreferencesManager.enterSendsMessage.value, isFalse);
      UserPreferencesManager.enterSendsMessage.value = null;
      expect(await preferences.loadEnterSendsMessage(), isFalse);

      final values = <bool?>[];
      final errors = <Object>[];
      final subscription = preferences.enterSendsMessageFlow().listen(
        values.add,
        onError: errors.add,
      );
      await _drainEvents();
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'enter_sends_message': true,
      });
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'enter_sends_message': true,
        'theme_mode': 'dark',
      });
      bridge.applyPeerPreferences(_userFile, <String, Object?>{});
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'enter_sends_message': 'invalid',
      });
      await _drainEvents();
      expect(values, <bool?>[false, true, null]);
      expect(errors.single, isA<FormatException>());
      expect(bridge.preferenceWrites, 1);
      await subscription.cancel();
      expect(bridge.activeWatches, 0);
    },
  );

  test(
    'peer preferences refresh the live theme without restarting it',
    () async {
      final bridge = PreferenceBridge();
      final clients = GeneratedCoreProxyClients(bridge);
      final savedModes = <ThemeMode>[];
      var changes = 0;
      final controller = OperitThemeController(
        preferencesManager: UserPreferencesManager(clients: clients),
        onChanged: () => changes++,
        saveStartupThemeMode: (mode) async => savedModes.add(mode),
      );
      addTearDown(controller.dispose);
      await controller.start();
      await _drainEvents();
      final beforeSync = changes;

      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'theme_mode': 'dark',
        'font_scale': 1.3,
        'input_style': 'classic',
      });
      await _drainEvents();

      expect(controller.themeMode, ThemeMode.dark);
      expect(controller.themePreferenceSnapshot.fontScale, 1.3);
      expect(controller.themePreferenceSnapshot.inputStyle, 'classic');
      expect(changes, greaterThan(beforeSync));
      expect(savedModes.last, ThemeMode.dark);
      expect(bridge.preferenceWrites, 0);

      bridge.applyPeerPreferences(_userFile, <String, Object?>{});
      await _drainEvents();
      expect(controller.themeMode, ThemeMode.system);
      expect(controller.themePreferenceSnapshot.fontScale, 1);

      controller.dispose();
      await _drainEvents();
      final afterDispose = changes;
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'theme_mode': 'light',
      });
      await _drainEvents();
      expect(changes, afterDispose);
      expect(bridge.activeWatches, 0);
    },
  );

  test(
    'an older asynchronous reload cannot overwrite the latest theme',
    () async {
      final bridge = PreferenceBridge();
      final clients = GeneratedCoreProxyClients(bridge);
      final controller = OperitThemeController(
        preferencesManager: UserPreferencesManager(clients: clients),
        onChanged: () {},
        saveStartupThemeMode: (_) async {},
      );
      addTearDown(controller.dispose);
      await controller.start();
      await _drainEvents();

      final releaseOldRead = Completer<void>();
      bridge.nextPreferenceRead = releaseOldRead.future;
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'font_scale': 1.2,
      });
      await _drainEvents();
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'font_scale': 1.5,
      });
      await _drainEvents();
      expect(controller.themePreferenceSnapshot.fontScale, 1.5);

      releaseOldRead.complete();
      await _drainEvents();
      expect(controller.themePreferenceSnapshot.fontScale, 1.5);
    },
  );

  test(
    'disposing during startup does not attach a late preference watch',
    () async {
      final bridge = PreferenceBridge();
      final clients = GeneratedCoreProxyClients(bridge);
      final releasePreferenceRead = Completer<void>();
      bridge.nextPreferenceRead = releasePreferenceRead.future;
      final controller = OperitThemeController(
        preferencesManager: UserPreferencesManager(clients: clients),
        onChanged: () {},
        saveStartupThemeMode: (_) async {},
      );
      final starting = controller.start();
      await _drainEvents();
      controller.dispose();
      releasePreferenceRead.complete();
      await starting;
      await _drainEvents();
      expect(bridge.activeWatches, 0);
    },
  );

  test(
    'released appearance keys and added input fields remain synchronized',
    () async {
      final bridge = PreferenceBridge();
      final original = <String, Object?>{
        'theme_mode': 'dark',
        'use_custom_colors': true,
        'custom_primary_color': 0xff123456,
        'background_image_uri': 'host:///backgrounds/custom.png',
        'use_background_image': true,
        'custom_font_path': 'host:///fonts/user.ttf',
        'input_background_color': 0xff223344,
        'input_send_asset': 'host:///icons/send.svg',
        'input_send_asset_size': 30.0,
      };
      bridge.applyPeerPreferences(_userFile, original);
      final preferences = UserPreferencesManager(
        clients: GeneratedCoreProxyClients(bridge),
      );
      final snapshot = await preferences.resolveThemePreferenceSnapshot();
      expect(snapshot.themeMode, ThemeMode.dark);
      expect(snapshot.customPrimaryColor, 0xff123456);
      expect(snapshot.backgroundImageUri, 'host:///backgrounds/custom.png');
      expect(snapshot.customFontPath, 'host:///fonts/user.ttf');
      expect(snapshot.inputBackgroundColor, 0xff223344);
      expect(snapshot.inputSendAsset, 'host:///icons/send.svg');
      expect(snapshot.inputSendAssetSize, 30);
      expect(bridge.valuesByFile[_userFile], original);
      expect(bridge.preferenceWrites, 0);
      await preferences.saveAppearanceFields(<String, Object?>{
        'inputSendAssetSize': 32.0,
      });
      expect(bridge.valuesByFile[_userFile]!['input_send_asset_size'], 32);
      expect(
        bridge.valuesByFile[_userFile]!['custom_primary_color'],
        0xff123456,
      );
    },
  );

  test(
    'retired template bindings do not block shared independent appearance',
    () async {
      final bridge = PreferenceBridge();
      final clients = GeneratedCoreProxyClients(bridge);
      final controller = OperitThemeController(
        preferencesManager: UserPreferencesManager(clients: clients),
        onChanged: () {},
        saveStartupThemeMode: (_) async {},
      );
      addTearDown(controller.dispose);
      await controller.start();
      await _drainEvents();
      final selected = <String, Object?>{
        'schemaVersion': 1,
        'themeId': 'dev.example.synced:night',
        'version': '1.0.0',
        'archiveSha256': List<String>.filled(64, 'a').join(),
      };
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'theme_mode': 'dark',
        'active_toolpkg_theme': selected,
      });
      await _drainEvents();
      expect(controller.themeLoadError, isNull);
      expect(controller.themeMode, ThemeMode.dark);
      expect(bridge.valuesByFile[_userFile]!['active_toolpkg_theme'], selected);
      expect(bridge.preferenceWrites, 0);
    },
  );

  test('peer zoom preferences do not change client-local zoom', () async {
    final bridge = PreferenceBridge();
    final preferences = ApplicationZoomPreferences(
      clients: GeneratedCoreProxyClients(bridge),
    );
    expect(await preferences.load(), 1);
    await preferences.save(1.1);
    bridge.applyPeerPreferences(_zoomFile, <String, Object?>{'zoom': '1.3'});
    bridge.applyPeerPreferences(_zoomFile, <String, Object?>{'zoom': 'broken'});
    await _drainEvents();
    expect(await preferences.load(), 1.1);
    expect(bridge.preferenceWrites, 0);
    expect(bridge.activeWatches, 0);
  });

  test(
    'ordinary appearance never queries a plugin-owned prompt or card',
    () async {
      final bridge = PreferenceBridge();
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'theme_mode': 'light',
        'character_theme_retired_theme_mode': 'dark',
        'character_group_theme_retired_font_scale': '2.0',
      });
      final controller = OperitThemeController(
        preferencesManager: UserPreferencesManager(
          clients: GeneratedCoreProxyClients(bridge),
        ),
        onChanged: () {},
        saveStartupThemeMode: (_) async {},
      );
      addTearDown(controller.dispose);
      await controller.start();
      await _drainEvents();

      expect(controller.themeMode, ThemeMode.light);
      expect(controller.themePreferenceSnapshot.fontScale, 1);
      expect(bridge.calls.map((call) => call.methodName).toSet(), {
        'getPreferences',
      });
      expect(
        bridge.watchRequests.map((request) => request.propertyName).toSet(),
        {'preferencesFlow'},
      );
      expect(bridge.preferenceWrites, 0);
      expect(bridge.preferenceRemovals, 0);
    },
  );

  test(
    'malformed ordinary theme fails startup without committing a substitute',
    () async {
      final bridge = PreferenceBridge();
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'theme_mode': 'invalid-mode',
      });
      final savedModes = <ThemeMode>[];
      var changes = 0;
      final controller = OperitThemeController(
        preferencesManager: UserPreferencesManager(
          clients: GeneratedCoreProxyClients(bridge),
        ),
        onChanged: () => changes++,
        saveStartupThemeMode: (mode) async => savedModes.add(mode),
      );
      addTearDown(controller.dispose);

      await controller.start();
      await _drainEvents();
      expect(controller.themeLoadError, isA<ArgumentError>());
      expect(changes, greaterThan(0));
      expect(savedModes, isEmpty);
      expect(bridge.valuesByFile[_userFile]!['theme_mode'], 'invalid-mode');
      expect(bridge.preferenceWrites, 0);
    },
  );

  test(
    'ordinary appearance writes and resets preserve independent avatar and retired data',
    () async {
      final bridge = PreferenceBridge();
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'custom_user_avatar_uri': 'host:///avatars/user.png',
        'app_language': 'fr',
        'character_theme_retired_theme_mode': 'dark',
      });
      final preferences = UserPreferencesManager(
        clients: GeneratedCoreProxyClients(bridge),
      );

      await preferences.saveThemeSettings(
        themeMode: ThemeMode.light,
        fontScale: 1.2,
        bubbleUserRoundedCornersEnabled: false,
      );
      expect(bridge.calls.last.methodName, 'patchAppearance');
      expect(bridge.calls.last.args, <String, Object?>{
        'initialSnapshot': UserPreferencesManager.defaultThemePreferenceSnapshot
            .toJson(),
        'removeKeys': <String>[],
        'values': <String, Object?>{
          'theme_mode': 'light',
          'font_scale': 1.2,
          'bubble_rounded_corners_enabled': false,
        },
      });
      await preferences.resetThemeSettings();

      final snapshot = await preferences.resolveThemePreferenceSnapshot();
      expect(snapshot.themeMode, ThemeMode.system);
      expect(snapshot.fontScale, 1);
      expect(snapshot.customUserAvatarUri, 'host:///avatars/user.png');
      expect(bridge.valuesByFile[_userFile], <String, Object?>{
        'custom_user_avatar_uri': 'host:///avatars/user.png',
        'app_language': 'fr',
        'character_theme_retired_theme_mode': 'dark',
      });
      expect(bridge.preferenceWrites, 2);
      expect(bridge.preferenceRemovals, 0);
    },
  );

  test(
    'long-paste cache receives sync updates without unrelated notifications',
    () async {
      final bridge = PreferenceBridge();
      final preferences = UserPreferencesManager(
        clients: GeneratedCoreProxyClients(bridge),
      );
      final values = <LongPastedTextInputSettings>[];
      final errors = <Object>[];
      final subscription = preferences.longPastedTextInputSettingsFlow().listen(
        values.add,
        onError: errors.add,
      );
      await _drainEvents();
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'long_pasted_text_input_enabled': false,
        'long_pasted_text_input_threshold': 5000,
      });
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'long_pasted_text_input_enabled': false,
        'long_pasted_text_input_threshold': 5000,
        'theme_mode': 'dark',
      });
      bridge.applyPeerPreferences(_userFile, <String, Object?>{
        'long_pasted_text_input_threshold': 'broken',
      });
      await _drainEvents();
      expect(values.length, 2);
      expect(values.last.enabled, isFalse);
      expect(values.last.threshold, 5000);
      expect(errors.single, isA<TypeError>());
      await subscription.cancel();
      expect(bridge.activeWatches, 0);
    },
  );

  test(
    'sidebar cache applies synced layout and deletion without writing back',
    () async {
      final bridge = PreferenceBridge();
      final controller = SidebarDockController(
        preferences: SidebarDockPreferences(
          clients: GeneratedCoreProxyClients(bridge),
        ),
      );
      controller.synchronize(
        pluginEntries: const <NavigationEntrySpec>[
          NavigationEntrySpec(
            entryId: 'plugin.entry',
            routeId: 'plugin.route',
            surface: NavigationSurface.mainSidebarPlugins,
            title: 'Plugin',
            icon: Icons.extension_outlined,
            kind: NavigationEntryKind.plugin,
          ),
        ],
        routesById: const <String, RouteSpec>{
          'plugin.route': RouteSpec(
            routeId: 'plugin.route',
            runtime: RouteRuntime.toolPkgComposeDsl,
            ownerPackageName: 'plugin',
            toolPkgUiModuleId: 'module',
          ),
        },
      );
      await controller.loadPreferences();
      bridge.applyPeerPreferences(_dockFile, <String, Object?>{
        'layout': const SidebarDockLayout(
          primaryEntryIds: <String>[],
          secondaryEntryIds: <String>['plugin.entry'],
          selectedSecondaryViewId: 'plugin.entry',
        ).toJson(),
      });
      await _drainEvents();
      expect(controller.primaryEntries, isEmpty);
      expect(controller.secondaryViews.single.entry.entryId, 'plugin.entry');
      expect(controller.selectedSecondaryViewId, 'plugin.entry');

      bridge.applyPeerPreferences(_dockFile, <String, Object?>{});
      await _drainEvents();
      expect(controller.primaryEntries.single.entryId, 'plugin.entry');
      expect(controller.secondaryViews, isEmpty);
      expect(
        controller.selectedSecondaryViewId,
        SidebarDockController.workspaceViewId,
      );
      expect(bridge.preferenceWrites, 0);
      controller.dispose();
      await _drainEvents();
      expect(bridge.activeWatches, 0);
    },
  );

  test(
    'sidebar directory pins apply synced changes without writing back',
    () async {
      final bridge = PreferenceBridge();
      final preferences = SidebarDockPreferences(
        clients: GeneratedCoreProxyClients(bridge),
      );
      final values = <Set<SidebarDirectory>>[];
      final subscription = preferences.watchDirectoryPins().listen(values.add);
      addTearDown(subscription.cancel);
      await _drainEvents();
      expect(values.single, isEmpty);

      const unbound = SidebarDirectory.workspace(null);
      const projectGroup = SidebarDirectory.group(
        workspaceId: 'project:A',
        groupName: 'Research',
      );
      const otherProjectGroup = SidebarDirectory.group(
        workspaceId: 'project:B',
        groupName: 'Research',
      );
      bridge.applyPeerPreferences(_dockFile, <String, Object?>{
        unbound.preferenceKey: true,
        projectGroup.preferenceKey: true,
        otherProjectGroup.preferenceKey: true,
      });
      await _drainEvents();
      expect(values.last, <SidebarDirectory>{
        unbound,
        projectGroup,
        otherProjectGroup,
      });
      expect(bridge.preferenceWrites, 0);

      bridge.applyPeerPreferences(_dockFile, <String, Object?>{
        projectGroup.preferenceKey: true,
      });
      await _drainEvents();
      expect(values.last, <SidebarDirectory>{projectGroup});
      expect(bridge.preferenceWrites, 0);
    },
  );

  test('initial watch errors retain their original cause', () async {
    final bridge = PreferenceBridge()
      ..watchError = StateError('peer watch failed');
    final controller = SidebarDockController(
      preferences: SidebarDockPreferences(
        clients: GeneratedCoreProxyClients(bridge),
      ),
    );
    addTearDown(controller.dispose);
    await expectLater(
      controller.loadPreferences(),
      throwsA(same(bridge.watchError)),
    );
  });
}

/// Drains queued watch delivery and asynchronous cache reloads deterministically.
Future<void> _drainEvents() async {
  for (var turn = 0; turn < 8; turn++) {
    await Future<void>.delayed(Duration.zero);
  }
}
