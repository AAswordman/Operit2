// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';

import '../../../../core/host/HostInteractionProfile.dart';
import '../../../../data/preferences/UserPreferencesManager.dart';
import '../../../../data/preferences/VoiceInputPreferences.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../components/SettingsSatinControls.dart';
import 'AppLanguageControl.dart';
import 'SummaryPromptControl.dart';

class GlobalBehaviorSettingsPanel extends StatelessWidget {
  const GlobalBehaviorSettingsPanel({
    super.key,
    this.preferences = const UserPreferencesManager(),
    this.voiceInputPreferences = const VoiceInputPreferences(),
  });

  final UserPreferencesManager preferences;
  final VoiceInputPreferences voiceInputPreferences;

  Future<void> _saveMinimalActivity(BuildContext context, bool enabled) async {
    try {
      await preferences.saveMinimalChatActivity(enabled);
    } catch (error) {
      if (!context.mounted) return;
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(context.l10n.settingsModelSaveFailed('$error'))),
      );
    }
  }

  /// Builds application language and global chat behavior settings.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final dividerColor = Theme.of(
      context,
    ).colorScheme.outlineVariant.withValues(alpha: 0.16);

    return LayoutBuilder(
      builder: (context, constraints) {
        final isWide = constraints.maxWidth >= 700;
        final rowMinHeight = isWide ? 62.0 : null;

        final navigatorSide = ValueListenableBuilder<bool>(
          valueListenable: UserPreferencesManager.chatScrollNavigatorOnLeft,
          builder: (context, enabled, _) => SatinSwitchTile(
            tileKey: const ValueKey('settings.chatScrollNavigatorOnLeft'),
            icon: Icons.view_sidebar_outlined,
            title: l10n.settingsGlobalBehaviorChatScrollNavigatorOnLeft,
            subtitle:
                l10n.settingsGlobalBehaviorChatScrollNavigatorOnLeftDescription,
            value: enabled,
            minHeight: rowMinHeight,
            onChanged: (value) => unawaited(
              const UserPreferencesManager().saveChatScrollNavigatorOnLeft(
                value,
              ),
            ),
          ),
        );
        final enterSends = ValueListenableBuilder<bool?>(
          valueListenable: UserPreferencesManager.enterSendsMessage,
          builder: (context, enabled, _) {
            return SatinSwitchTile(
              tileKey: const ValueKey('settings.enterSendsMessage'),
              icon: Icons.keyboard_return_rounded,
              title: l10n.settingsGlobalBehaviorEnterSendsMessage,
              subtitle: l10n.settingsGlobalBehaviorEnterSendsMessageDescription,
              value: enabled ?? HostInteraction.usesDesktopInteraction,
              minHeight: isWide ? 78 : null,
              onChanged: (value) => unawaited(
                const UserPreferencesManager().saveEnterSendsMessage(value),
              ),
            );
          },
        );

        final languageCard = SatinSectionCard(
          icon: Icons.translate_rounded,
          title: l10n.settingsAppLanguageTitle,
          margin: isWide ? EdgeInsets.zero : const EdgeInsets.only(bottom: 10),
          children: <Widget>[AppLanguageControl(minHeight: rowMinHeight)],
        );

        final chatLayoutCard = SatinSectionCard(
          icon: Icons.view_sidebar_outlined,
          title: l10n.settingsGlobalBehaviorChatLayoutSection,
          margin: isWide ? EdgeInsets.zero : const EdgeInsets.only(bottom: 10),
          children: <Widget>[
            navigatorSide,
            const Divider(height: 16),
            ValueListenableBuilder<bool>(
              valueListenable: UserPreferencesManager.minimalChatActivity,
              builder: (context, enabled, _) => SatinSwitchTile(
                tileKey: const ValueKey('settings.minimalChatActivity'),
                icon: Icons.unfold_less_rounded,
                title: l10n.settingsMinimalChatActivity,
                subtitle: l10n.settingsMinimalChatActivityDescription,
                value: enabled,
                minHeight: rowMinHeight,
                onChanged: (value) =>
                    unawaited(_saveMinimalActivity(context, value)),
              ),
            ),
          ],
        );

        final screenCard = SatinSectionCard(
          icon: Icons.brightness_6_outlined,
          title: l10n.settingsGlobalBehaviorScreen,
          margin: const EdgeInsets.only(bottom: 10),
          children: [
            ValueListenableBuilder<bool>(
              valueListenable: UserPreferencesManager.keepScreenOnDuringWork,
              builder: (context, enabled, _) => SatinSwitchTile(
                tileKey: const ValueKey('settings.keepScreenOnDuringWork'),
                icon: Icons.light_mode_outlined,
                title: l10n.settingsGlobalBehaviorKeepScreenOn,
                subtitle: l10n.settingsGlobalBehaviorKeepScreenOnDescription,
                value: enabled,
                minHeight: rowMinHeight,
                onChanged: (value) => unawaited(
                  const UserPreferencesManager().saveKeepScreenOnDuringWork(
                    value,
                  ),
                ),
              ),
            ),
          ],
        );

        final chatInputCard = SatinSectionCard(
          icon: Icons.keyboard_outlined,
          title: l10n.settingsGlobalBehaviorChatInputSection,
          cardKey: const ValueKey('settings.globalBehavior.chatInput'),
          margin: EdgeInsets.zero,
          children: <Widget>[
            if (isWide)
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Expanded(child: enterSends),
                  SizedBox(
                    height: 86,
                    child: VerticalDivider(
                      width: 20,
                      thickness: 0.8,
                      color: dividerColor,
                    ),
                  ),
                  const Expanded(child: _LongPastedTextBehaviorControl()),
                ],
              )
            else ...<Widget>[
              enterSends,
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                child: Container(height: 0.8, color: dividerColor),
              ),
              const _LongPastedTextBehaviorControl(),
            ],
            const Divider(height: 20),
            VoiceInputBehaviorControl(
              key: ValueKey(voiceInputPreferences),
              preferences: voiceInputPreferences,
            ),
          ],
        );

        return ListView(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
          children: <Widget>[
            if (isWide) ...<Widget>[
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Expanded(child: languageCard),
                  const SizedBox(width: 10),
                  Expanded(child: chatLayoutCard),
                ],
              ),
              const SizedBox(height: 10),
            ] else ...<Widget>[languageCard, chatLayoutCard],
            screenCard,
            SatinSectionCard(
              icon: Icons.build_outlined,
              title: l10n.settingsToolDisplaySection,
              margin: const EdgeInsets.only(bottom: 10),
              children: const [_ToolDisplayControl()],
            ),
            chatInputCard,
            const SizedBox(height: 10),
            SatinSectionCard(
              icon: Icons.summarize_outlined,
              title: l10n.settingsSummarySection,
              margin: EdgeInsets.zero,
              children: const [SummaryPromptControl()],
            ),
          ],
        );
      },
    );
  }
}

/// Previews the four display modes without rebuilding chats during a drag.
class _ToolDisplayControl extends StatefulWidget {
  const _ToolDisplayControl();

  /// Creates the local slider preview.
  @override
  State<_ToolDisplayControl> createState() => _ToolDisplayControlState();
}

class _ToolDisplayControlState extends State<_ToolDisplayControl> {
  ToolDisplayMode? _draft;
  bool _saving = false;

  /// Commits one choice per gesture and reports storage errors to the user.
  Future<void> _save(double value) async {
    final mode = ToolDisplayMode.values[value.round()];
    setState(() => _saving = true);
    try {
      await const UserPreferencesManager().saveToolDisplayMode(mode);
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(context.l10n.settingsModelSaveFailed('$error')),
          ),
        );
      }
    } finally {
      if (mounted) {
        setState(() {
          _saving = false;
          _draft = null;
        });
      }
    }
  }

  /// Shows the snapped mode and explains what stays visible in the chat.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final satin = SettingsSatinPalette.of(theme);
    final divisions = ToolDisplayMode.values.length - 1;
    return ValueListenableBuilder<ToolDisplayMode>(
      valueListenable: UserPreferencesManager.toolDisplayMode,
      builder: (context, committed, _) {
        final mode = _draft ?? committed;
        final (label, description) = switch (mode) {
          ToolDisplayMode.detailed => (
            l10n.toolDisplayDetailed,
            l10n.toolDisplayDetailedDescription,
          ),
          ToolDisplayMode.whileRunning => (
            l10n.toolDisplayWhileRunning,
            l10n.toolDisplayWhileRunningDescription,
          ),
          ToolDisplayMode.standard => (
            l10n.toolDisplayStandard,
            l10n.toolDisplayStandardDescription,
          ),
          ToolDisplayMode.minimal => (
            l10n.toolDisplayMinimal,
            l10n.toolDisplayMinimalDescription,
          ),
        };
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Container(
              height: 36,
              clipBehavior: Clip.antiAlias,
              decoration: BoxDecoration(
                color: satin.trackFill,
                borderRadius: BorderRadius.circular(9),
                border: Border.all(color: satin.trackBorder, width: 0.8),
              ),
              child: SatinScrubCapsule(
                key: const ValueKey('settings.toolDisplayMode'),
                icon: Icons.tune_rounded,
                label: l10n.settingsToolDisplayMode,
                valueText: label,
                value: mode.index.toDouble(),
                min: 0,
                max: divisions.toDouble(),
                tickCount: divisions,
                isActiveValue: true,
                enabled: !_saving,
                onChanged: (value) => setState(
                  () => _draft = ToolDisplayMode.values[value.round()],
                ),
                onChangeEnd: (value) => unawaited(_save(value)),
              ),
            ),
            const SizedBox(height: 4),
            Text(
              description,
              style: theme.textTheme.bodySmall?.copyWith(
                fontSize: 11,
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          ],
        );
      },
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

  /// Loads the persisted value before editing it in the shared controls.
  @override
  void initState() {
    super.initState();
    unawaited(
      _preferences.loadLongPastedTextInputSettings().catchError(_reportError),
    );
  }

  /// Reports preference failures with their original cause.
  void _reportError(Object error, StackTrace stack) => debugPrint(
    'Unable to update long pasted text preferences: $error\n$stack',
  );

  /// Previews a complete value and optionally persists it when the gesture ends.
  void _update({bool? enabled, int? threshold, bool persist = false}) {
    final current = UserPreferencesManager.longPastedTextInputSettings.value;
    final next = LongPastedTextInputSettings(
      enabled: enabled ?? current.enabled,
      threshold: threshold ?? current.threshold,
    );
    UserPreferencesManager.longPastedTextInputSettings.value = next;
    if (persist) {
      unawaited(
        _preferences
            .saveLongPastedTextInputSettings(
              enabled: next.enabled,
              threshold: next.threshold,
            )
            .catchError(_reportError),
      );
    }
  }

  /// Snaps the continuous scrub position to the stored character-count step.
  int _snapThreshold(double raw) {
    const min = UserPreferencesManager.longPastedTextInputMinimumThreshold;
    const max = UserPreferencesManager.longPastedTextInputMaximumThreshold;
    const step = UserPreferencesManager.longPastedTextInputThresholdStep;
    final snapped = min + ((raw - min) / step).round() * step;
    return snapped.clamp(min, max);
  }

  /// Builds the toggle row and recessed scrub capsule for long pasted text.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final satin = SettingsSatinPalette.of(Theme.of(context));

    return ValueListenableBuilder<LongPastedTextInputSettings>(
      valueListenable: UserPreferencesManager.longPastedTextInputSettings,
      builder: (context, settings, _) {
        const minThreshold =
            UserPreferencesManager.longPastedTextInputMinimumThreshold;
        const maxThreshold =
            UserPreferencesManager.longPastedTextInputMaximumThreshold;

        return Column(
          mainAxisSize: MainAxisSize.min,
          children: <Widget>[
            SatinSwitchTile(
              icon: Icons.content_paste_go_rounded,
              title: l10n.settingsGlobalBehaviorLongPastedTextAsAttachment,
              value: settings.enabled,
              onChanged: (enabled) => _update(enabled: enabled, persist: true),
            ),
            Padding(
              padding: const EdgeInsets.fromLTRB(52, 2, 8, 4),
              child: Container(
                height: 34,
                clipBehavior: Clip.antiAlias,
                decoration: BoxDecoration(
                  color: satin.trackFill,
                  borderRadius: BorderRadius.circular(9),
                  border: Border.all(color: satin.trackBorder, width: 0.8),
                ),
                child: SatinScrubCapsule(
                  icon: Icons.straighten_outlined,
                  label: l10n.settingsGlobalBehaviorLongPastedTextThreshold,
                  valueText: l10n
                      .settingsGlobalBehaviorLongPastedTextThresholdValue(
                        settings.threshold,
                      ),
                  value: settings.threshold.toDouble(),
                  min: minThreshold.toDouble(),
                  max: maxThreshold.toDouble(),
                  tickCount: 10,
                  isActiveValue: settings.enabled,
                  enabled: settings.enabled,
                  onChanged: (value) =>
                      _update(threshold: _snapThreshold(value)),
                  onChangeEnd: (value) =>
                      _update(threshold: _snapThreshold(value), persist: true),
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

/// Uses the shared Satin scrub control for both manual and timed recording.
class VoiceInputBehaviorControl extends StatefulWidget {
  /// Allows the ordinary Core preferences to be supplied by settings and tests.
  const VoiceInputBehaviorControl({
    super.key,
    this.preferences = const VoiceInputPreferences(),
  });
  final VoiceInputPreferences preferences;

  /// Creates the committed-value observer and transient drag preview.
  @override
  State<VoiceInputBehaviorControl> createState() =>
      _VoiceInputBehaviorControlState();
}

class _VoiceInputBehaviorControlState extends State<VoiceInputBehaviorControl> {
  late Stream<int> _settings = widget.preferences.watch();
  int? _draft;
  bool _saving = false;

  /// Saves only on release and displays storage errors without hiding them.
  Future<void> _save(int seconds) async {
    if (_saving) return;
    setState(() => _saving = true);
    try {
      await widget.preferences.save(seconds);
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(context).showSnackBar(
          SnackBar(
            content: Text(context.l10n.settingsModelSaveFailed('$error')),
          ),
        );
      }
    } finally {
      if (mounted) {
        setState(() {
          _saving = false;
          _draft = null;
        });
      }
    }
  }

  /// Renders compact text and the same capsule used by the neighboring preference.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final satin = SettingsSatinPalette.of(theme);
    return StreamBuilder<int>(
      stream: _settings,
      builder: (context, snapshot) {
        if (snapshot.hasError) {
          return TextButton(
            onPressed: () =>
                setState(() => _settings = widget.preferences.watch()),
            child: Text('${l10n.retry}: ${snapshot.error}'),
          );
        }
        final committed = snapshot.data;
        if (committed == null) return const LinearProgressIndicator();
        final value = _draft ?? committed;
        return Column(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            Container(
              height: 36,
              clipBehavior: Clip.antiAlias,
              decoration: BoxDecoration(
                color: satin.trackFill,
                borderRadius: BorderRadius.circular(9),
                border: Border.all(color: satin.trackBorder, width: 0.8),
              ),
              child: SatinScrubCapsule(
                key: const ValueKey('settings.voiceInputSilenceSeconds'),
                icon: Icons.mic_none_rounded,
                label: l10n.speechVoiceInputPauseTitle,
                valueText: value == 0
                    ? l10n.speechVoiceInputManual
                    : l10n.speechVoiceInputSeconds(value),
                value: value.toDouble(),
                min: 0,
                max: 10,
                tickCount: 11,
                isActiveValue: value > 0,
                enabled: !_saving,
                onChanged: (value) => setState(() => _draft = value.round()),
                onChangeEnd: (value) => unawaited(_save(value.round())),
              ),
            ),
            const SizedBox(height: 4),
            Text(
              l10n.speechVoiceInputPauseDescription,
              style: theme.textTheme.bodySmall?.copyWith(
                fontSize: 11,
                color: theme.colorScheme.onSurfaceVariant,
              ),
            ),
          ],
        );
      },
    );
  }
}
