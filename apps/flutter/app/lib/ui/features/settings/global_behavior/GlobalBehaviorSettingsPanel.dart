// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';

import '../../../../data/preferences/UserPreferencesManager.dart';
import '../../../../data/preferences/VoiceInputPreferences.dart';
import '../../../../l10n/generated/app_localizations.dart';
import '../../../main/layout/NavigationLayoutMetrics.dart';
import '../../../theme/OperitGlassSurface.dart';
import '../components/SettingsControlStyles.dart';
import 'AppLanguageControl.dart';

part 'VoiceInputBehaviorControl.dart';

class GlobalBehaviorSettingsPanel extends StatelessWidget {
  const GlobalBehaviorSettingsPanel({
    super.key,
    this.voiceInputPreferences = const VoiceInputPreferences(),
  });

  final VoiceInputPreferences voiceInputPreferences;

  /// Builds application language and global chat behavior settings.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return ListView(
      padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
      children: <Widget>[
        _GlobalBehaviorSectionCard(
          title: l10n.settingsAppLanguageTitle,
          children: const <Widget>[AppLanguageControl()],
        ),
        _GlobalBehaviorSectionCard(
          title: l10n.settingsGlobalBehaviorChatLayoutSection,
          children: const <Widget>[_ChatScrollNavigatorSideControl()],
        ),
        _GlobalBehaviorSectionCard(
          key: const ValueKey('settings.globalBehavior.chatInput'),
          title: l10n.settingsGlobalBehaviorChatInputSection,
          children: <Widget>[
            const _EnterSendsMessageControl(),
            const _LongPastedTextBehaviorControl(),
            const SizedBox(height: 8),
            VoiceInputBehaviorControl(preferences: voiceInputPreferences),
          ],
        ),
      ],
    );
  }
}

class _ChatScrollNavigatorSideControl extends StatelessWidget {
  const _ChatScrollNavigatorSideControl();

  /// Changes the physical side of the message rail independently of the theme.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return ValueListenableBuilder<bool>(
      valueListenable: UserPreferencesManager.chatScrollNavigatorOnLeft,
      builder: (context, enabled, _) => SwitchListTile(
        key: const ValueKey('settings.chatScrollNavigatorOnLeft'),
        contentPadding: EdgeInsets.zero,
        dense: true,
        visualDensity: VisualDensity.compact,
        title: Text(l10n.settingsGlobalBehaviorChatScrollNavigatorOnLeft),
        subtitle: Text(
          l10n.settingsGlobalBehaviorChatScrollNavigatorOnLeftDescription,
        ),
        value: enabled,
        onChanged: (value) => unawaited(
          const UserPreferencesManager().saveChatScrollNavigatorOnLeft(value),
        ),
      ),
    );
  }
}

class _GlobalBehaviorSectionCard extends StatelessWidget {
  const _GlobalBehaviorSectionCard({
    super.key,
    required this.title,
    required this.children,
  });

  final String title;
  final List<Widget> children;

  /// Builds a grouped settings card for this page.
  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final radius = BorderRadius.circular(12);
    return Padding(
      padding: const EdgeInsets.only(bottom: 10),
      child: OperitGlassSurface(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.36),
        borderRadius: radius,
        border: Border.all(
          color: colorScheme.outlineVariant.withValues(alpha: 0.18),
        ),
        material: true,
        child: Padding(
          padding: const EdgeInsets.fromLTRB(14, 12, 14, 10),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: <Widget>[
              Text(
                title,
                style: SettingsControlStyles.sectionTitleTextStyle(context),
              ),
              const SizedBox(height: 6),
              ...children,
            ],
          ),
        ),
      ),
    );
  }
}

class _GlobalBehaviorSettingSwitch extends StatelessWidget {
  const _GlobalBehaviorSettingSwitch({
    required this.title,
    required this.value,
    required this.onChanged,
  });

  final String title;
  final bool value;
  final ValueChanged<bool> onChanged;

  /// Builds a compact switch row for one global behavior preference.
  @override
  Widget build(BuildContext context) {
    return SwitchListTile(
      contentPadding: EdgeInsets.zero,
      dense: true,
      visualDensity: VisualDensity.compact,
      title: Text(title),
      value: value,
      onChanged: onChanged,
    );
  }
}

class _EnterSendsMessageControl extends StatelessWidget {
  const _EnterSendsMessageControl();

  /// Builds the shared Enter switch using the existing layout default if unset.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return ValueListenableBuilder<bool?>(
      valueListenable: UserPreferencesManager.enterSendsMessage,
      builder: (context, enabled, _) => SwitchListTile(
        key: const ValueKey('settings.enterSendsMessage'),
        contentPadding: EdgeInsets.zero,
        dense: true,
        visualDensity: VisualDensity.compact,
        title: Text(l10n.settingsGlobalBehaviorEnterSendsMessage),
        subtitle: Text(l10n.settingsGlobalBehaviorEnterSendsMessageDescription),
        value: enabled ?? useTabletLayoutForContext(context),
        onChanged: (value) => unawaited(
          const UserPreferencesManager().saveEnterSendsMessage(value),
        ),
      ),
    );
  }
}

class _LongPastedTextBehaviorControl extends StatefulWidget {
  const _LongPastedTextBehaviorControl();

  /// Creates the mutable state for the long-paste preference controls.
  @override
  State<_LongPastedTextBehaviorControl> createState() =>
      _LongPastedTextBehaviorControlState();
}

class _LongPastedTextBehaviorControlState
    extends State<_LongPastedTextBehaviorControl> {
  final UserPreferencesManager _preferences = const UserPreferencesManager();

  /// Starts loading persisted long-paste preferences for the settings controls.
  @override
  void initState() {
    super.initState();
    unawaited(_loadSettings());
  }

  /// Loads the persisted long-paste preferences into the shared settings value.
  Future<void> _loadSettings() async {
    try {
      await _preferences.loadLongPastedTextInputSettings();
    } catch (error, stackTrace) {
      debugPrint(
        'Unable to load long pasted text preferences: $error\n$stackTrace',
      );
    }
  }

  /// Persists one complete long-paste preference value.
  Future<void> _saveSettings({
    required bool enabled,
    required int threshold,
  }) async {
    try {
      await _preferences.saveLongPastedTextInputSettings(
        enabled: enabled,
        threshold: threshold,
      );
    } catch (error, stackTrace) {
      debugPrint(
        'Unable to save long pasted text preferences: $error\n$stackTrace',
      );
    }
  }

  /// Builds the switch and threshold slider for long pasted text conversion.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return ValueListenableBuilder<LongPastedTextInputSettings>(
      valueListenable: UserPreferencesManager.longPastedTextInputSettings,
      builder: (context, settings, _) {
        return Column(
          children: <Widget>[
            _GlobalBehaviorSettingSwitch(
              title: l10n.settingsGlobalBehaviorLongPastedTextAsAttachment,
              value: settings.enabled,
              onChanged: (enabled) {
                UserPreferencesManager.longPastedTextInputSettings.value =
                    LongPastedTextInputSettings(
                      enabled: enabled,
                      threshold: settings.threshold,
                    );
                unawaited(
                  _saveSettings(
                    enabled: enabled,
                    threshold: settings.threshold,
                  ),
                );
              },
            ),
            _GlobalBehaviorValueSlider(
              label: l10n.settingsGlobalBehaviorLongPastedTextThreshold,
              value: settings.threshold.toDouble(),
              min: UserPreferencesManager.longPastedTextInputMinimumThreshold
                  .toDouble(),
              max: UserPreferencesManager.longPastedTextInputMaximumThreshold
                  .toDouble(),
              divisions:
                  (UserPreferencesManager.longPastedTextInputMaximumThreshold -
                      UserPreferencesManager
                          .longPastedTextInputMinimumThreshold) ~/
                  UserPreferencesManager.longPastedTextInputThresholdStep,
              valueText: l10n
                  .settingsGlobalBehaviorLongPastedTextThresholdValue(
                    settings.threshold,
                  ),
              onChanged: (value) {
                final threshold = value.round();
                UserPreferencesManager.longPastedTextInputSettings.value =
                    LongPastedTextInputSettings(
                      enabled: settings.enabled,
                      threshold: threshold,
                    );
              },
              onChangeEnd: (value) {
                final threshold = value.round();
                unawaited(
                  _saveSettings(
                    enabled: settings.enabled,
                    threshold: threshold,
                  ),
                );
              },
            ),
          ],
        );
      },
    );
  }
}

class _GlobalBehaviorValueSlider extends StatelessWidget {
  const _GlobalBehaviorValueSlider({
    super.key,
    required this.label,
    required this.value,
    required this.min,
    required this.max,
    required this.divisions,
    required this.valueText,
    required this.onChanged,
    required this.onChangeEnd,
    this.enabled = true,
    this.combineLabelAndValue = false,
  });

  final String label;
  final double value;
  final double min;
  final double max;
  final int divisions;
  final String valueText;
  final ValueChanged<double>? onChanged;
  final ValueChanged<double>? onChangeEnd;
  final bool enabled;
  final bool combineLabelAndValue;

  /// Builds a labeled slider with its selected value.
  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final disabledColor = colorScheme.onSurface.withValues(alpha: 0.38);
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Column(
        children: <Widget>[
          Row(
            children: <Widget>[
              Expanded(
                child: Text(
                  combineLabelAndValue ? '$label · $valueText' : label,
                ),
              ),
              if (!combineLabelAndValue)
                Text(
                  valueText,
                  style: TextStyle(
                    color: enabled
                        ? colorScheme.onSurfaceVariant
                        : disabledColor,
                  ),
                ),
            ],
          ),
          Slider(
            value: value.clamp(min, max).toDouble(),
            min: min,
            max: max,
            divisions: divisions,
            label: valueText,
            onChanged: enabled ? onChanged : null,
            onChangeEnd: enabled ? onChangeEnd : null,
          ),
        ],
      ),
    );
  }
}
