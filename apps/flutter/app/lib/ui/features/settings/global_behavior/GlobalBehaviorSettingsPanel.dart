// ignore_for_file: file_names

import 'dart:async';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../data/preferences/UserPreferencesManager.dart';
import '../../../../data/preferences/VoiceInputPreferences.dart';
import '../../../../l10n/generated/app_localizations.dart';
import '../../../main/layout/NavigationLayoutMetrics.dart';
import '../components/SettingsSatinControls.dart';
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
    final dividerColor = Theme.of(
      context,
    ).colorScheme.outlineVariant.withValues(alpha: 0.16);

    return LayoutBuilder(
      builder: (context, constraints) {
        final isWide = constraints.maxWidth >= 700;
        final rowMinHeight = isWide ? 62.0 : null;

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
            _ChatScrollNavigatorSideControl(minHeight: rowMinHeight),
          ],
        );

        final chatInputCard = SatinSectionCard(
          icon: Icons.keyboard_outlined,
          title: l10n.settingsGlobalBehaviorChatInputSection,
          margin: EdgeInsets.zero,
          children: <Widget>[
            if (isWide)
              Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  const Expanded(
                    child: _EnterSendsMessageControl(minHeight: 78),
                  ),
                  Padding(
                    padding: const EdgeInsets.symmetric(
                      horizontal: 10,
                      vertical: 4,
                    ),
                    child: Container(
                      width: 0.8,
                      height: 82,
                      color: dividerColor,
                    ),
                  ),
                  const Expanded(child: _LongPastedTextBehaviorControl()),
                ],
              )
            else ...<Widget>[
              const _EnterSendsMessageControl(),
              Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                child: Container(height: 0.8, color: dividerColor),
              ),
              const _LongPastedTextBehaviorControl(),
            ],
            const Divider(height: 20),
            VoiceInputBehaviorControl(preferences: voiceInputPreferences),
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
            chatInputCard,
          ],
        );
      },
    );
  }
}

class _ChatScrollNavigatorSideControl extends StatelessWidget {
  const _ChatScrollNavigatorSideControl({this.minHeight});

  final double? minHeight;

  /// Changes the physical side of the message rail independently of the theme.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return ValueListenableBuilder<bool>(
      valueListenable: UserPreferencesManager.chatScrollNavigatorOnLeft,
      builder: (context, enabled, _) => _BehaviorSwitchRow(
        tileKey: const ValueKey('settings.chatScrollNavigatorOnLeft'),
        leading: _NavigatorSideGlyph(onLeft: enabled),
        title: l10n.settingsGlobalBehaviorChatScrollNavigatorOnLeft,
        subtitle:
            l10n.settingsGlobalBehaviorChatScrollNavigatorOnLeftDescription,
        value: enabled,
        minHeight: minHeight,
        onChanged: (value) => unawaited(
          const UserPreferencesManager().saveChatScrollNavigatorOnLeft(value),
        ),
      ),
    );
  }
}

class _EnterSendsMessageControl extends StatelessWidget {
  const _EnterSendsMessageControl({this.minHeight});

  final double? minHeight;

  /// Builds the shared Enter switch using the existing layout default if unset.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return ValueListenableBuilder<bool?>(
      valueListenable: UserPreferencesManager.enterSendsMessage,
      builder: (context, enabled, _) {
        final effective = enabled ?? useTabletLayoutForContext(context);
        return _BehaviorSwitchRow(
          tileKey: const ValueKey('settings.enterSendsMessage'),
          leading: _EnterKeycapGlyph(active: effective),
          title: l10n.settingsGlobalBehaviorEnterSendsMessage,
          subtitle: l10n.settingsGlobalBehaviorEnterSendsMessageDescription,
          value: effective,
          minHeight: minHeight,
          onChanged: (value) => unawaited(
            const UserPreferencesManager().saveEnterSendsMessage(value),
          ),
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
    final l10n = AppLocalizations.of(context)!;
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
            _BehaviorSwitchRow(
              leading: _PasteToFileGlyph(active: settings.enabled),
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
            Padding(
              padding: const EdgeInsets.fromLTRB(52, 2, 8, 4),
              child: ClipRRect(
                borderRadius: BorderRadius.circular(9),
                child: DecoratedBox(
                  decoration: BoxDecoration(
                    color: satin.trackFill,
                    borderRadius: BorderRadius.circular(9),
                    border: Border.all(color: satin.trackBorder, width: 0.8),
                  ),
                  child: SizedBox(
                    height: 34,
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
                      onChanged: (value) {
                        final threshold = _snapThreshold(value);
                        UserPreferencesManager
                            .longPastedTextInputSettings
                            .value = LongPastedTextInputSettings(
                          enabled: settings.enabled,
                          threshold: threshold,
                        );
                      },
                      onChangeEnd: (value) {
                        final threshold = _snapThreshold(value);
                        unawaited(
                          _saveSettings(
                            enabled: settings.enabled,
                            threshold: threshold,
                          ),
                        );
                      },
                    ),
                  ),
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

class _BehaviorSwitchRow extends StatefulWidget {
  const _BehaviorSwitchRow({
    this.tileKey,
    required this.leading,
    required this.title,
    this.subtitle,
    required this.value,
    required this.onChanged,
    this.minHeight,
  });

  final Key? tileKey;
  final Widget leading;
  final String title;
  final String? subtitle;
  final bool value;
  final ValueChanged<bool> onChanged;
  final double? minHeight;

  @override
  State<_BehaviorSwitchRow> createState() => _BehaviorSwitchRowState();
}

class _BehaviorSwitchRowState extends State<_BehaviorSwitchRow> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;

    Widget row = Padding(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 7),
      child: Row(
        children: <Widget>[
          widget.leading,
          const SizedBox(width: 12),
          Expanded(
            child: Column(
              mainAxisSize: MainAxisSize.min,
              crossAxisAlignment: CrossAxisAlignment.start,
              children: <Widget>[
                Text(
                  widget.title,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: theme.textTheme.labelMedium?.copyWith(
                    fontSize: 12.6,
                    fontWeight: OperitFontWeight.medium,
                    color: scheme.onSurface,
                  ),
                ),
                if (widget.subtitle != null) ...<Widget>[
                  const SizedBox(height: 2),
                  Text(
                    widget.subtitle!,
                    maxLines: 2,
                    overflow: TextOverflow.ellipsis,
                    style: theme.textTheme.bodySmall?.copyWith(
                      fontSize: 11.2,
                      height: 1.32,
                      color: scheme.onSurfaceVariant.withValues(alpha: 0.84),
                    ),
                  ),
                ],
              ],
            ),
          ),
          const SizedBox(width: 10),
          SatinMiniSwitch(value: widget.value, onChanged: widget.onChanged),
        ],
      ),
    );

    if (widget.minHeight != null) {
      row = ConstrainedBox(
        constraints: BoxConstraints(minHeight: widget.minHeight!),
        child: Align(alignment: Alignment.centerLeft, child: row),
      );
    }

    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: AnimatedContainer(
        duration: const Duration(milliseconds: 160),
        curve: Curves.easeOutCubic,
        decoration: BoxDecoration(
          color: _hovered
              ? scheme.onSurface.withValues(alpha: 0.045)
              : Colors.transparent,
          borderRadius: BorderRadius.circular(10),
        ),
        child: Material(
          color: Colors.transparent,
          borderRadius: BorderRadius.circular(10),
          clipBehavior: Clip.antiAlias,
          child: InkWell(
            key: widget.tileKey,
            onTap: () => widget.onChanged(!widget.value),
            child: row,
          ),
        ),
      ),
    );
  }
}

class _NavigatorSideGlyph extends StatelessWidget {
  const _NavigatorSideGlyph({required this.onLeft});

  final bool onLeft;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;

    return AnimatedContainer(
      duration: const Duration(milliseconds: 200),
      curve: Curves.easeOutCubic,
      width: 32,
      height: 32,
      decoration: BoxDecoration(
        color: onLeft
            ? scheme.primary.withValues(alpha: 0.14)
            : scheme.onSurface.withValues(alpha: 0.055),
        borderRadius: BorderRadius.circular(8),
      ),
      child: TweenAnimationBuilder<double>(
        tween: Tween<double>(end: onLeft ? 0.0 : 1.0),
        duration: const Duration(milliseconds: 240),
        curve: Curves.easeOutCubic,
        builder: (context, railPosition, _) => CustomPaint(
          painter: _NavigatorSideGlyphPainter(
            railPosition: railPosition,
            accentColor: scheme.primary,
            mutedColor: scheme.onSurfaceVariant.withValues(alpha: 0.36),
          ),
        ),
      ),
    );
  }
}

class _NavigatorSideGlyphPainter extends CustomPainter {
  const _NavigatorSideGlyphPainter({
    required this.railPosition,
    required this.accentColor,
    required this.mutedColor,
  });

  /// 0.0 = left edge, 1.0 = right edge.
  final double railPosition;
  final Color accentColor;
  final Color mutedColor;

  @override
  void paint(Canvas canvas, Size size) {
    final railX = ui.lerpDouble(6.5, size.width - 6.5, railPosition)!;
    final trackPaint = Paint()
      ..color = mutedColor
      ..strokeWidth = 1.4
      ..strokeCap = StrokeCap.round;
    canvas.drawLine(
      Offset(railX, 7.5),
      Offset(railX, size.height - 7.5),
      trackPaint,
    );

    final thumbPaint = Paint()
      ..color = accentColor
      ..strokeWidth = 2.4
      ..strokeCap = StrokeCap.round;
    canvas.drawLine(
      Offset(railX, size.height * 0.34),
      Offset(railX, size.height * 0.62),
      thumbPaint,
    );

    final contentLeft = ui.lerpDouble(11.0, 6.5, railPosition)!;
    final contentRight = ui.lerpDouble(
      size.width - 6.5,
      size.width - 11.0,
      railPosition,
    )!;
    final span = contentRight - contentLeft;
    final linePaint = Paint()
      ..color = mutedColor
      ..strokeWidth = 1.8
      ..strokeCap = StrokeCap.round;

    canvas.drawLine(
      Offset(contentLeft, 10.0),
      Offset(contentLeft + span * 0.72, 10.0),
      linePaint,
    );
    canvas.drawLine(
      Offset(contentRight - span * 0.60, 16.0),
      Offset(contentRight, 16.0),
      linePaint,
    );
    canvas.drawLine(
      Offset(contentLeft, 22.0),
      Offset(contentLeft + span * 0.84, 22.0),
      linePaint,
    );
  }

  @override
  bool shouldRepaint(covariant _NavigatorSideGlyphPainter oldDelegate) {
    return oldDelegate.railPosition != railPosition ||
        oldDelegate.accentColor != accentColor ||
        oldDelegate.mutedColor != mutedColor;
  }
}

class _EnterKeycapGlyph extends StatelessWidget {
  const _EnterKeycapGlyph({required this.active});

  final bool active;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;

    return AnimatedContainer(
      duration: const Duration(milliseconds: 200),
      curve: Curves.easeOutCubic,
      width: 32,
      height: 32,
      decoration: BoxDecoration(
        color: active
            ? scheme.primary.withValues(alpha: 0.14)
            : scheme.onSurface.withValues(alpha: 0.055),
        borderRadius: BorderRadius.circular(8),
      ),
      child: CustomPaint(
        painter: _EnterKeycapGlyphPainter(
          active: active,
          accentColor: scheme.primary,
          mutedColor: scheme.onSurfaceVariant.withValues(alpha: 0.68),
        ),
      ),
    );
  }
}

class _EnterKeycapGlyphPainter extends CustomPainter {
  const _EnterKeycapGlyphPainter({
    required this.active,
    required this.accentColor,
    required this.mutedColor,
  });

  final bool active;
  final Color accentColor;
  final Color mutedColor;

  @override
  void paint(Canvas canvas, Size size) {
    final arrowColor = active ? accentColor : mutedColor;
    final arrowPaint = Paint()
      ..color = arrowColor
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.65
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;

    final path = Path()
      ..moveTo(size.width * 0.67, size.height * 0.34)
      ..lineTo(size.width * 0.67, size.height * 0.56)
      ..lineTo(size.width * 0.33, size.height * 0.56);
    canvas.drawPath(path, arrowPaint);

    final tip = Path()
      ..moveTo(size.width * 0.43, size.height * 0.44)
      ..lineTo(size.width * 0.33, size.height * 0.56)
      ..lineTo(size.width * 0.43, size.height * 0.68);
    canvas.drawPath(tip, arrowPaint);
  }

  @override
  bool shouldRepaint(covariant _EnterKeycapGlyphPainter oldDelegate) {
    return oldDelegate.active != active ||
        oldDelegate.accentColor != accentColor ||
        oldDelegate.mutedColor != mutedColor;
  }
}

class _PasteToFileGlyph extends StatelessWidget {
  const _PasteToFileGlyph({required this.active});

  final bool active;

  @override
  Widget build(BuildContext context) {
    final scheme = Theme.of(context).colorScheme;

    return AnimatedContainer(
      duration: const Duration(milliseconds: 200),
      curve: Curves.easeOutCubic,
      width: 32,
      height: 32,
      decoration: BoxDecoration(
        color: active
            ? scheme.primary.withValues(alpha: 0.14)
            : scheme.onSurface.withValues(alpha: 0.055),
        borderRadius: BorderRadius.circular(8),
      ),
      child: CustomPaint(
        painter: _PasteToFileGlyphPainter(
          color: active ? scheme.primary : scheme.onSurfaceVariant,
        ),
      ),
    );
  }
}

class _PasteToFileGlyphPainter extends CustomPainter {
  const _PasteToFileGlyphPainter({required this.color});

  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final stroke = Paint()
      ..color = color.withValues(alpha: 0.90)
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.3
      ..strokeCap = StrokeCap.round
      ..strokeJoin = StrokeJoin.round;

    final left = size.width * 0.28;
    final right = size.width * 0.72;
    final top = size.height * 0.23;
    final bottom = size.height * 0.77;
    final fold = size.width * 0.14;

    final doc = Path()
      ..moveTo(left, top)
      ..lineTo(right - fold, top)
      ..lineTo(right, top + fold)
      ..lineTo(right, bottom)
      ..lineTo(left, bottom)
      ..close();
    canvas.drawPath(doc, stroke);

    final corner = Path()
      ..moveTo(right - fold, top)
      ..lineTo(right - fold, top + fold)
      ..lineTo(right, top + fold);
    canvas.drawPath(corner, stroke);

    final linePaint = Paint()
      ..color = color.withValues(alpha: 0.56)
      ..strokeWidth = 1.25
      ..strokeCap = StrokeCap.round;
    canvas.drawLine(
      Offset(left + 3, size.height * 0.49),
      Offset(right - 3, size.height * 0.49),
      linePaint,
    );
    canvas.drawLine(
      Offset(left + 3, size.height * 0.63),
      Offset(right - 5, size.height * 0.63),
      linePaint,
    );
  }

  @override
  bool shouldRepaint(covariant _PasteToFileGlyphPainter oldDelegate) {
    return oldDelegate.color != color;
  }
}
