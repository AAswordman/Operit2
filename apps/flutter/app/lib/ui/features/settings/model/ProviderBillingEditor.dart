// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit2/ui/common/OperitPopupAnimation.dart';

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/l10n/AppLocalization.dart';
import '../components/SettingsSatinControls.dart';

/// Parses a `HH:MM` clock string (`00:00`..`24:00`) into minutes since midnight.
int? parseRateWindowClockMinutes(String clock) {
  final match = RegExp(r'^(\d{1,2}):(\d{2})$').firstMatch(clock.trim());
  if (match == null) {
    return null;
  }
  final hours = int.tryParse(match.group(1)!);
  final minutes = int.tryParse(match.group(2)!);
  if (hours == null || minutes == null) {
    return null;
  }
  if (hours == 24) {
    return minutes == 0 ? 24 * 60 : null;
  }
  if (hours < 0 || hours > 23 || minutes < 0 || minutes > 59) {
    return null;
  }
  return hours * 60 + minutes;
}

/// Validates and parses an optional nonnegative provider price multiplier.
double? parseProviderPriceRate(String text) {
  final trimmed = text.trim();
  if (trimmed.isEmpty) {
    return null;
  }
  final value = double.tryParse(trimmed);
  if (value == null || !value.isFinite || value < 0 || value > 1000) {
    return null;
  }
  return value;
}

/// Formats a finite positive multiplier compactly (`1.0` -> `1`, `0.50` -> `0.5`).
String formatCompactMultiplier(double value) {
  final fixed = value.toStringAsFixed(4);
  return fixed.replaceFirst(RegExp(r'\.?0+$'), '');
}

/// Formats a decimal rate/price cleanly without trailing zeroes.
String formatCompactPrice(double value) {
  if (value == 0) {
    return '0';
  }
  final fixed = value.abs() >= 1
      ? value.toStringAsFixed(4)
      : value.toStringAsFixed(6);
  return fixed.replaceFirst(RegExp(r'\.?0+$'), '');
}

/// Validates a provider billing rate field, returning `null` when valid or empty.
String? validateProviderPriceRate(AppLocalizations l10n, String? text) {
  final trimmed = (text ?? '').trim();
  if (trimmed.isEmpty) {
    return null;
  }
  final value = double.tryParse(trimmed);
  if (value == null || !value.isFinite || value < 0 || value > 1000) {
    return l10n.settingsModelProviderInvalidNumber;
  }
  return null;
}

/// Builds a Satin-consistent box decoration used across billing & header panels.
InputDecoration satinCompactInputDecoration(
  BuildContext context, {
  String? label,
  String? hintText,
  String? prefixText,
  String? suffixText,
  String? helperText,
  String? errorText,
  Widget? suffixIcon,
  bool isDense = true,
  FloatingLabelBehavior floatingLabelBehavior = FloatingLabelBehavior.auto,
}) {
  final theme = Theme.of(context);
  final scheme = theme.colorScheme;
  final isDark = theme.brightness == Brightness.dark;
  final satin = SettingsSatinPalette.of(theme);
  final borderColor = satin.trackBorder;
  final radius = BorderRadius.circular(10);
  OutlineInputBorder border(Color color, {double width = 0.9}) =>
      OutlineInputBorder(
        borderRadius: radius,
        borderSide: BorderSide(color: color, width: width),
      );
  return InputDecoration(
    labelText: label,
    floatingLabelBehavior: floatingLabelBehavior,
    hintText: hintText,
    prefixText: prefixText,
    suffixText: suffixText,
    helperText: helperText,
    helperMaxLines: 3,
    errorText: errorText,
    errorMaxLines: 2,
    suffixIcon: suffixIcon,
    isDense: isDense,
    constraints: const BoxConstraints(minHeight: 34),
    filled: true,
    fillColor: isDark
        ? Colors.black.withValues(alpha: 0.24)
        : scheme.surfaceContainerLow.withValues(alpha: 0.72),
    contentPadding: const EdgeInsets.symmetric(horizontal: 10, vertical: 7),
    labelStyle: theme.textTheme.bodySmall?.copyWith(
      fontSize: 11.5,
      color: scheme.onSurfaceVariant,
    ),
    hintStyle: theme.textTheme.bodySmall?.copyWith(
      fontSize: 12.5,
      color: scheme.onSurfaceVariant.withValues(alpha: 0.55),
    ),
    border: border(borderColor),
    enabledBorder: border(borderColor),
    focusedBorder: border(scheme.primary, width: 1.35),
    errorBorder: border(scheme.error),
    focusedErrorBorder: border(scheme.error, width: 1.35),
  );
}

/// Returns localized weekday labels in the catalog's Sunday-first order.
List<String> _rateWindowDayLabels(AppLocalizations l10n) => <String>[
  l10n.settingsModelWeekdaySun,
  l10n.settingsModelWeekdayMon,
  l10n.settingsModelWeekdayTue,
  l10n.settingsModelWeekdayWed,
  l10n.settingsModelWeekdayThu,
  l10n.settingsModelWeekdayFri,
  l10n.settingsModelWeekdaySat,
];

/// Formats a catalog timezone offset including fractional hours.
String _pricingTimezone(int minutes) {
  final hours = (minutes.abs() ~/ 60).toString().padLeft(2, '0');
  final remainder = (minutes.abs() % 60).toString().padLeft(2, '0');
  return 'UTC${minutes >= 0 ? '+' : '−'}$hours:$remainder';
}

/// Magpie-style Billing section for provider profiles:
/// Base multiplier (`priceRate`)
/// and time-of-day multiplier windows (`rateWindows`).
class ProviderBillingEditor extends StatelessWidget {
  const ProviderBillingEditor({
    super.key,
    required this.priceRateController,
    required this.rateWindows,
    required this.onRateWindowsChanged,
    this.showHeader = true,
    this.officialSchedule,
  });

  final TextEditingController priceRateController;
  final List<core.ProviderRateWindow> rateWindows;
  final ValueChanged<List<core.ProviderRateWindow>> onRateWindowsChanged;
  final bool showHeader;
  final core.OfficialPricingSchedule? officialSchedule;

  static const List<double> _quickMultipliers = <double>[
    0.5,
    0.8,
    1.0,
    1.2,
    1.5,
    2.0,
  ];

  void _addRateWindow() {
    onRateWindowsChanged(<core.ProviderRateWindow>[
      ...rateWindows,
      const core.ProviderRateWindow(
        days: <int>[],
        start: '00:00',
        end: '08:00',
        rate: 0.5,
        models: <String>[],
      ),
    ]);
  }

  void _updateWindow(int index, core.ProviderRateWindow next) {
    final copy = List<core.ProviderRateWindow>.of(rateWindows);
    copy[index] = next;
    onRateWindowsChanged(copy);
  }

  void _removeWindow(int index) {
    final copy = List<core.ProviderRateWindow>.of(rateWindows);
    copy.removeAt(index);
    onRateWindowsChanged(copy);
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);

    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        if (showHeader) ...<Widget>[
          Row(
            children: <Widget>[
              Icon(
                Icons.payments_outlined,
                size: 14.5,
                color: scheme.primary.withValues(alpha: 0.85),
              ),
              const SizedBox(width: 6),
              Text(
                l10n.settingsModelBillingSection,
                style: theme.textTheme.labelLarge?.copyWith(
                  fontSize: 12.5,
                  fontWeight: FontWeight.w700,
                  color: scheme.onSurface.withValues(alpha: 0.92),
                ),
              ),
            ],
          ),
          const SizedBox(height: 10),
        ],
        // Price rate multiplier
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Padding(
              padding: const EdgeInsets.only(top: 7),
              child: SizedBox(
                width: 84,
                child: Text(
                  l10n.settingsModelPriceRate,
                  style: theme.textTheme.bodySmall?.copyWith(
                    fontSize: 12,
                    fontWeight: FontWeight.w600,
                    color: scheme.onSurfaceVariant,
                  ),
                ),
              ),
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  Wrap(
                    spacing: 8,
                    runSpacing: 8,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: <Widget>[
                      SizedBox(
                        width: 118,
                        child: TextFormField(
                          controller: priceRateController,
                          keyboardType: const TextInputType.numberWithOptions(
                            decimal: true,
                          ),
                          inputFormatters: <TextInputFormatter>[
                            FilteringTextInputFormatter.allow(
                              RegExp(r'[0-9.]'),
                            ),
                          ],
                          validator: (v) => validateProviderPriceRate(l10n, v),
                          decoration: satinCompactInputDecoration(
                            context,
                            hintText: '1',
                            suffixText: '×',
                          ),
                          style: theme.textTheme.bodyMedium?.copyWith(
                            fontSize: 13,
                            fontFamily: 'monospace',
                          ),
                        ),
                      ),
                      ValueListenableBuilder<TextEditingValue>(
                        valueListenable: priceRateController,
                        builder: (context, value, _) {
                          final active =
                              parseProviderPriceRate(value.text) ?? 1.0;
                          return Wrap(
                            spacing: 5,
                            runSpacing: 5,
                            children: <Widget>[
                              for (final mult in _quickMultipliers)
                                ProviderChoiceChip(
                                  label: '${formatCompactMultiplier(mult)}×',
                                  selected: (active - mult).abs() < 0.0001,
                                  onTap: () {
                                    priceRateController.text = mult == 1.0
                                        ? ''
                                        : formatCompactMultiplier(mult);
                                  },
                                ),
                            ],
                          );
                        },
                      ),
                    ],
                  ),
                  const SizedBox(height: 5),
                  Text(
                    l10n.settingsModelPriceRateHint,
                    style: theme.textTheme.bodySmall?.copyWith(
                      fontSize: 11.2,
                      height: 1.38,
                      color: scheme.onSurfaceVariant.withValues(alpha: 0.82),
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
        const SizedBox(height: 12),
        // Rate windows
        Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: <Widget>[
            Padding(
              padding: const EdgeInsets.only(top: 6),
              child: SizedBox(
                width: 84,
                child: Text(
                  l10n.settingsModelRateWindows,
                  style: theme.textTheme.bodySmall?.copyWith(
                    fontSize: 12,
                    fontWeight: FontWeight.w600,
                    color: scheme.onSurfaceVariant,
                  ),
                ),
              ),
            ),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  if (officialSchedule case final schedule?)
                    Padding(
                      padding: const EdgeInsets.only(bottom: 8),
                      child: Text(
                        l10n.settingsModelOfficialRateWindows(
                          schedule.rateWindows
                              .map(
                                (window) =>
                                    '${window.days.map((day) => _rateWindowDayLabels(l10n)[day]).join(' / ')} ${window.start}–${window.end} · ${formatCompactMultiplier(window.rate)}×',
                              )
                              .join(' / '),
                          _pricingTimezone(schedule.utcOffsetMinutes),
                        ),
                        style: theme.textTheme.bodySmall,
                      ),
                    ),
                  Align(
                    alignment: AlignmentDirectional.centerStart,
                    child: _SmallGhostActionButton(
                      icon: Icons.add_rounded,
                      label: l10n.settingsModelRateWindowAdd,
                      onPressed: _addRateWindow,
                    ),
                  ),
                  if (rateWindows.isNotEmpty) ...<Widget>[
                    const SizedBox(height: 8),
                    for (var i = 0; i < rateWindows.length; i++) ...<Widget>[
                      if (i > 0) const SizedBox(height: 8),
                      _RateWindowCard(
                        key: ValueKey<int>(i),
                        index: i,
                        window: rateWindows[i],
                        satin: satin,
                        isDark: isDark,
                        onChanged: (next) => _updateWindow(i, next),
                        onRemove: () => _removeWindow(i),
                      ),
                    ],
                  ],
                  const SizedBox(height: 6),
                  Text(
                    l10n.settingsModelRateWindowHint,
                    style: theme.textTheme.bodySmall?.copyWith(
                      fontSize: 11.2,
                      height: 1.4,
                      color: scheme.onSurfaceVariant.withValues(alpha: 0.78),
                    ),
                  ),
                ],
              ),
            ),
          ],
        ),
      ],
    );
  }
}

class _RateWindowCard extends StatefulWidget {
  const _RateWindowCard({
    super.key,
    required this.index,
    required this.window,
    required this.satin,
    required this.isDark,
    required this.onChanged,
    required this.onRemove,
  });

  final int index;
  final core.ProviderRateWindow window;
  final SettingsSatinPalette satin;
  final bool isDark;
  final ValueChanged<core.ProviderRateWindow> onChanged;
  final VoidCallback onRemove;

  @override
  State<_RateWindowCard> createState() => _RateWindowCardState();
}

class _RateWindowCardState extends State<_RateWindowCard> {
  late final TextEditingController _startController;
  late final TextEditingController _endController;
  late final TextEditingController _rateController;
  late final TextEditingController _modelsController;
  late List<int> _days;

  void _syncControllersFromWidget() {
    _days = List<int>.of(widget.window.days);
    if (_startController.text.trim() != widget.window.start) {
      _startController.text = widget.window.start;
    }
    if (_endController.text.trim() != widget.window.end) {
      _endController.text = widget.window.end;
    }
    final formattedRate = formatCompactMultiplier(widget.window.rate);
    final currentRate = double.tryParse(_rateController.text.trim());
    if (currentRate == null ||
        (currentRate - widget.window.rate).abs() > 0.0001) {
      _rateController.text = formattedRate;
    }
    final joinedModels = widget.window.models.join(', ');
    final currentModels = _modelsController.text
        .split(RegExp(r'[,;\n]+'))
        .map((s) => s.trim())
        .where((s) => s.isNotEmpty)
        .join(', ');
    if (currentModels != joinedModels) {
      _modelsController.text = joinedModels;
    }
  }

  @override
  void initState() {
    super.initState();
    _days = List<int>.of(widget.window.days);
    _startController = TextEditingController(text: widget.window.start);
    _endController = TextEditingController(text: widget.window.end);
    _rateController = TextEditingController(
      text: formatCompactMultiplier(widget.window.rate),
    );
    _modelsController = TextEditingController(
      text: widget.window.models.join(', '),
    );
  }

  @override
  void didUpdateWidget(covariant _RateWindowCard oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.window != widget.window) {
      _syncControllersFromWidget();
    }
  }

  @override
  void dispose() {
    _startController.dispose();
    _endController.dispose();
    _rateController.dispose();
    _modelsController.dispose();
    super.dispose();
  }

  void _emit() {
    final parsedRate = double.tryParse(_rateController.text.trim());
    final rate = (parsedRate != null && parsedRate.isFinite && parsedRate > 0)
        ? parsedRate
        : widget.window.rate;
    final models = _modelsController.text
        .split(RegExp(r'[,;\n]+'))
        .map((s) => s.trim())
        .where((s) => s.isNotEmpty)
        .toList(growable: false);
    widget.onChanged(
      core.ProviderRateWindow(
        days: _days,
        start: _startController.text.trim(),
        end: _endController.text.trim(),
        rate: rate,
        models: models,
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final dayLabels = _rateWindowDayLabels(l10n);

    String? clockValidator(String? v, {required bool isEnd}) {
      final mins = parseRateWindowClockMinutes(v ?? '');
      if (mins == null) {
        return 'HH:MM';
      }
      if (isEnd) {
        final startMins = parseRateWindowClockMinutes(_startController.text);
        if (startMins != null && startMins == mins) {
          return '≠';
        }
      }
      return null;
    }

    return Container(
      padding: const EdgeInsets.fromLTRB(11, 9, 9, 10),
      decoration: BoxDecoration(
        color: widget.isDark
            ? Colors.black.withValues(alpha: 0.22)
            : scheme.surfaceContainerLow.withValues(alpha: 0.8),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(
          color: widget.satin.trackBorder.withValues(alpha: 0.72),
          width: 0.85,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Row(
            children: <Widget>[
              Expanded(
                child: Wrap(
                  spacing: 4,
                  runSpacing: 4,
                  children: <Widget>[
                    for (var d = 0; d < 7; d++)
                      ProviderChoiceChip(
                        label: dayLabels[d],
                        selected: _days.contains(d),
                        compact: true,
                        onTap: () {
                          setState(() {
                            if (_days.contains(d)) {
                              _days.remove(d);
                            } else {
                              _days.add(d);
                              _days.sort();
                            }
                          });
                          _emit();
                        },
                      ),
                  ],
                ),
              ),
              IconButton(
                tooltip: l10n.delete,
                icon: Icon(
                  Icons.delete_outline_rounded,
                  size: 16,
                  color: scheme.error.withValues(alpha: 0.85),
                ),
                visualDensity: VisualDensity.compact,
                constraints: const BoxConstraints(minWidth: 28, minHeight: 28),
                padding: EdgeInsets.zero,
                onPressed: widget.onRemove,
              ),
            ],
          ),
          const SizedBox(height: 8),
          Wrap(
            spacing: 8,
            runSpacing: 8,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: <Widget>[
              SizedBox(
                width: 84,
                child: TextFormField(
                  controller: _startController,
                  onChanged: (_) => _emit(),
                  validator: (v) => clockValidator(v, isEnd: false),
                  decoration: satinCompactInputDecoration(
                    context,
                    hintText: '00:00',
                  ),
                  style: theme.textTheme.bodySmall?.copyWith(
                    fontSize: 12.5,
                    fontFamily: 'monospace',
                  ),
                ),
              ),
              Text('–', style: TextStyle(color: scheme.onSurfaceVariant)),
              SizedBox(
                width: 84,
                child: TextFormField(
                  controller: _endController,
                  onChanged: (_) => _emit(),
                  validator: (v) => clockValidator(v, isEnd: true),
                  decoration: satinCompactInputDecoration(
                    context,
                    hintText: '08:00',
                  ),
                  style: theme.textTheme.bodySmall?.copyWith(
                    fontSize: 12.5,
                    fontFamily: 'monospace',
                  ),
                ),
              ),
              SizedBox(
                width: 82,
                child: TextFormField(
                  controller: _rateController,
                  onChanged: (_) => _emit(),
                  keyboardType: const TextInputType.numberWithOptions(
                    decimal: true,
                  ),
                  inputFormatters: <TextInputFormatter>[
                    FilteringTextInputFormatter.allow(RegExp(r'[0-9.]')),
                  ],
                  validator: (v) {
                    final parsed = double.tryParse((v ?? '').trim());
                    if (parsed == null || !parsed.isFinite || parsed <= 0) {
                      return '!';
                    }
                    return null;
                  },
                  decoration: satinCompactInputDecoration(
                    context,
                    hintText: '0.5',
                    suffixText: '×',
                  ),
                  style: theme.textTheme.bodySmall?.copyWith(
                    fontSize: 12.5,
                    fontFamily: 'monospace',
                  ),
                ),
              ),
            ],
          ),
          const SizedBox(height: 7),
          TextFormField(
            controller: _modelsController,
            onChanged: (_) => _emit(),
            decoration: satinCompactInputDecoration(
              context,
              hintText: l10n.settingsModelRateWindowModelsPlaceholder,
            ),
            style: theme.textTheme.bodySmall?.copyWith(fontSize: 12),
          ),
        ],
      ),
    );
  }
}

/// Magpie-style structured custom request headers editor synced with a JSON
/// object [TextEditingController].
class ProviderCustomHeadersEditor extends StatefulWidget {
  const ProviderCustomHeadersEditor({super.key, required this.controller});

  final TextEditingController controller;

  @override
  State<ProviderCustomHeadersEditor> createState() =>
      _ProviderCustomHeadersEditorState();
}

class _HeaderPairRow {
  _HeaderPairRow(String key, String value)
    : keyController = TextEditingController(text: key),
      valueController = TextEditingController(text: value);

  final TextEditingController keyController;
  final TextEditingController valueController;

  void dispose() {
    keyController.dispose();
    valueController.dispose();
  }
}

class _ProviderCustomHeadersEditorState
    extends State<ProviderCustomHeadersEditor> {
  final List<_HeaderPairRow> _rows = <_HeaderPairRow>[];
  String _lastSyncedJson = '';

  static const List<(String label, String key, String value)> _presets =
      <(String, String, String)>[
        ('User-Agent (Chrome)', 'User-Agent', 'Mozilla/5.0'),
        ('OpenRouter App Title', 'X-Title', 'Operit2'),
        ('OpenRouter Referer', 'HTTP-Referer', 'https://operit.app'),
        (
          'Anthropic 1M Context Beta',
          'anthropic-beta',
          'context-1m-2025-08-07',
        ),
      ];

  @override
  void initState() {
    super.initState();
    _loadFromController();
    widget.controller.addListener(_onExternalControllerChanged);
  }

  @override
  void didUpdateWidget(covariant ProviderCustomHeadersEditor oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.controller != widget.controller) {
      oldWidget.controller.removeListener(_onExternalControllerChanged);
      widget.controller.addListener(_onExternalControllerChanged);
      _loadFromController();
    }
  }

  @override
  void dispose() {
    widget.controller.removeListener(_onExternalControllerChanged);
    for (final row in _rows) {
      row.dispose();
    }
    super.dispose();
  }

  void _onExternalControllerChanged() {
    if (widget.controller.text != _lastSyncedJson) {
      _loadFromController();
    }
  }

  void _loadFromController() {
    final text = widget.controller.text.trim();
    final parsed = <String, String>{};
    if (text.isNotEmpty) {
      try {
        final decoded = jsonDecode(text);
        if (decoded is Map) {
          for (final entry in decoded.entries) {
            final key = '${entry.key}'.trim();
            if (key.isNotEmpty) {
              parsed[key] = '${entry.value ?? ''}';
            }
          }
        }
      } catch (_) {}
    }
    for (final row in _rows) {
      row.dispose();
    }
    _rows.clear();
    for (final entry in parsed.entries) {
      _rows.add(_HeaderPairRow(entry.key, entry.value));
    }
    _lastSyncedJson = widget.controller.text;
    if (mounted) {
      setState(() {});
    }
  }

  void _syncToController() {
    final map = <String, String>{};
    for (final row in _rows) {
      final k = row.keyController.text.trim();
      if (k.isNotEmpty) {
        map[k] = row.valueController.text;
      }
    }
    final encoded = jsonEncode(map);
    _lastSyncedJson = encoded;
    widget.controller.text = encoded;
  }

  void _addRow([String key = '', String value = '']) {
    setState(() {
      _rows.add(_HeaderPairRow(key, value));
    });
    if (key.isNotEmpty) {
      _syncToController();
    }
  }

  void _removeRow(int index) {
    final removed = _rows.removeAt(index);
    removed.dispose();
    setState(() {});
    _syncToController();
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        Row(
          crossAxisAlignment: CrossAxisAlignment.center,
          children: <Widget>[
            Expanded(
              child: Text(
                l10n.settingsModelCustomHeaders,
                style: theme.textTheme.bodySmall?.copyWith(
                  fontSize: 12,
                  fontWeight: FontWeight.w600,
                  color: scheme.onSurfaceVariant,
                ),
              ),
            ),
            _SmallGhostActionButton(
              icon: Icons.add_rounded,
              label: l10n.settingsModelCustomHeadersAdd,
              onPressed: () => _addRow(),
            ),
            const SizedBox(width: 6),
            OperitPopupMenuButton<(String, String)>(
              tooltip: l10n.settingsModelCustomHeadersPresets,
              onSelected: (pair) => _addRow(pair.$1, pair.$2),
              itemBuilder: (_) => <PopupMenuEntry<(String, String)>>[
                for (final preset in _presets)
                  PopupMenuItem<(String, String)>(
                    value: (preset.$2, preset.$3),
                    child: Text(preset.$1, style: theme.textTheme.bodySmall),
                  ),
              ],
              child: _SmallGhostActionChipLabel(
                label: l10n.settingsModelCustomHeadersPresets,
                trailing: Icons.keyboard_arrow_down_rounded,
              ),
            ),
          ],
        ),
        if (_rows.isNotEmpty) ...<Widget>[
          const SizedBox(height: 8),
          for (var i = 0; i < _rows.length; i++) ...<Widget>[
            if (i > 0) const SizedBox(height: 6),
            Row(
              children: <Widget>[
                Expanded(
                  flex: 4,
                  child: TextFormField(
                    controller: _rows[i].keyController,
                    onChanged: (_) => _syncToController(),
                    decoration: satinCompactInputDecoration(
                      context,
                      hintText: 'Header',
                    ),
                    style: theme.textTheme.bodySmall?.copyWith(
                      fontSize: 12,
                      fontFamily: 'monospace',
                    ),
                  ),
                ),
                const SizedBox(width: 6),
                Expanded(
                  flex: 6,
                  child: TextFormField(
                    controller: _rows[i].valueController,
                    onChanged: (_) => _syncToController(),
                    decoration: satinCompactInputDecoration(
                      context,
                      hintText: 'Value',
                    ),
                    style: theme.textTheme.bodySmall?.copyWith(
                      fontSize: 12,
                      fontFamily: 'monospace',
                    ),
                  ),
                ),
                const SizedBox(width: 4),
                IconButton(
                  tooltip: l10n.delete,
                  icon: Icon(
                    Icons.close_rounded,
                    size: 16,
                    color: scheme.onSurfaceVariant,
                  ),
                  visualDensity: VisualDensity.compact,
                  constraints: const BoxConstraints(
                    minWidth: 28,
                    minHeight: 28,
                  ),
                  padding: EdgeInsets.zero,
                  onPressed: () => _removeRow(i),
                ),
              ],
            ),
          ],
        ],
      ],
    );
  }
}

/// Inline per-model custom pricing editor shown inside `_ModelInlineSettingsForm`.
class ModelCustomPricingSection extends StatefulWidget {
  const ModelCustomPricingSection({
    super.key,
    required this.provider,
    required this.model,
    required this.summary,
    required this.clients,
    required this.pricingFromOverride,
    required this.onSaved,
    required this.onFailed,
    this.initialPricing,
  });

  final core.ProviderProfile provider;
  final core.ModelProfile model;
  final core.ProviderModelSummary? summary;
  final GeneratedCoreProxyClients clients;
  final core.ModelPricing? initialPricing;
  final bool pricingFromOverride;
  final VoidCallback onSaved;
  final ValueChanged<Object> onFailed;

  @override
  State<ModelCustomPricingSection> createState() =>
      _ModelCustomPricingSectionState();
}

class _ModelCustomPricingSectionState extends State<ModelCustomPricingSection> {
  late String _billingMode; // 'TOKEN' or 'COUNT'
  late core.PricingCurrency _currency;
  late bool _hasOverride;
  late final TextEditingController _inputController;
  late final TextEditingController _cacheReadController;
  late final TextEditingController _cacheWriteController;
  late final TextEditingController _outputController;
  late final TextEditingController _perRequestController;

  final FocusNode _inputFocus = FocusNode();
  final FocusNode _cacheReadFocus = FocusNode();
  final FocusNode _cacheWriteFocus = FocusNode();
  final FocusNode _outputFocus = FocusNode();
  final FocusNode _perRequestFocus = FocusNode();

  bool _saving = false;
  String? _error;

  String _normBillingMode(Object? raw) {
    final text = raw?.toString().trim().toUpperCase() ?? 'TOKEN';
    return text == 'COUNT' ? 'COUNT' : 'TOKEN';
  }

  @override
  void initState() {
    super.initState();
    _hasOverride =
        widget.pricingFromOverride || widget.model.pricingOverride != null;
    final activeOverride = widget.model.pricingOverride;
    final reference = activeOverride ?? widget.initialPricing;
    _billingMode = _normBillingMode(reference?.billingMode);
    _currency = reference?.currency ?? core.PricingCurrency.usd;
    _inputController = TextEditingController(
      text: activeOverride == null
          ? ''
          : formatCompactPrice(activeOverride.inputPricePerMillion),
    );
    _cacheReadController = TextEditingController(
      text: activeOverride?.cachedInputPricePerMillion == null
          ? ''
          : formatCompactPrice(activeOverride!.cachedInputPricePerMillion!),
    );
    _cacheWriteController = TextEditingController(
      text: activeOverride?.cacheWritePricePerMillion == null
          ? ''
          : formatCompactPrice(activeOverride!.cacheWritePricePerMillion!),
    );
    _outputController = TextEditingController(
      text: activeOverride == null
          ? ''
          : formatCompactPrice(activeOverride.outputPricePerMillion),
    );
    _perRequestController = TextEditingController(
      text: activeOverride == null
          ? ''
          : formatCompactPrice(activeOverride.pricePerRequest),
    );
    for (final node in <FocusNode>[
      _inputFocus,
      _cacheReadFocus,
      _cacheWriteFocus,
      _outputFocus,
      _perRequestFocus,
    ]) {
      node.addListener(() {
        if (!node.hasFocus) {
          _commit();
        }
      });
    }
  }

  @override
  void dispose() {
    _inputFocus.dispose();
    _cacheReadFocus.dispose();
    _cacheWriteFocus.dispose();
    _outputFocus.dispose();
    _perRequestFocus.dispose();
    _inputController.dispose();
    _cacheReadController.dispose();
    _cacheWriteController.dispose();
    _outputController.dispose();
    _perRequestController.dispose();
    super.dispose();
  }

  /// Returns the underlying price, including a genuinely missing catalog price.
  core.ModelPricing? get _inherited => widget.summary?.inheritedPricing;

  /// Uses catalog values only when their unit and currency match the editor.
  core.ModelPricing? get _matchingDefault {
    final inherited = _inherited;
    return inherited != null &&
            inherited.currency == _currency &&
            inherited.billingMode == _billingMode
        ? inherited
        : null;
  }

  /// Shows missing prices as unknown rather than as free usage.
  String _hintFor(double? value) =>
      value == null ? '—' : formatCompactPrice(value);

  double? _parseOptionalNonNeg(String text) {
    final trimmed = text.trim();
    if (trimmed.isEmpty) {
      return null;
    }
    final v = double.tryParse(trimmed);
    if (v == null || !v.isFinite || v < 0) {
      return double.nan;
    }
    return v;
  }

  Future<void> _restoreDefault() async {
    setState(() {
      _saving = true;
      _error = null;
    });
    try {
      await widget.clients.preferencesModelConfigManager.updatePricingForModel(
        providerId: widget.provider.id,
        modelId: widget.model.id,
        pricing: null,
      );
      if (!mounted) {
        return;
      }
      final inherited = _inherited;
      setState(() {
        _hasOverride = false;
        _billingMode = _normBillingMode(inherited?.billingMode);
        _currency = inherited?.currency ?? core.PricingCurrency.usd;
        _inputController.clear();
        _cacheReadController.clear();
        _cacheWriteController.clear();
        _outputController.clear();
        _perRequestController.clear();
      });
      widget.onSaved();
    } catch (error) {
      if (mounted) {
        widget.onFailed(error);
      }
    } finally {
      if (mounted) {
        setState(() => _saving = false);
      }
    }
  }

  Future<void> _commit({bool forceWhenEmpty = false}) async {
    final allEmpty =
        _inputController.text.trim().isEmpty &&
        _cacheReadController.text.trim().isEmpty &&
        _cacheWriteController.text.trim().isEmpty &&
        _outputController.text.trim().isEmpty &&
        _perRequestController.text.trim().isEmpty;

    if (allEmpty && !forceWhenEmpty) {
      if (_hasOverride) {
        await _restoreDefault();
      }
      return;
    }

    final input = _parseOptionalNonNeg(_inputController.text);
    final cacheRead = _parseOptionalNonNeg(_cacheReadController.text);
    final cacheWrite = _parseOptionalNonNeg(_cacheWriteController.text);
    final output = _parseOptionalNonNeg(_outputController.text);
    final perReq = _parseOptionalNonNeg(_perRequestController.text);

    final inherited = _matchingDefault;
    if ([
          input,
          cacheRead,
          cacheWrite,
          output,
          perReq,
        ].any((v) => v != null && v.isNaN) ||
        (inherited == null &&
            (_billingMode == 'TOKEN'
                ? input == null || output == null
                : perReq == null))) {
      setState(() {
        _error = context.l10n.settingsModelProviderInvalidNumber;
      });
      return;
    }
    setState(() {
      _error = null;
      _saving = true;
    });

    final nextPricing = core.ModelPricing(
      billingMode: _billingMode,
      inputPricePerMillion: _billingMode == 'TOKEN'
          ? (input ?? inherited?.inputPricePerMillion ?? 0.0)
          : 0.0,
      cachedInputPricePerMillion: _billingMode == 'TOKEN'
          ? (cacheRead ?? inherited?.cachedInputPricePerMillion)
          : null,
      cacheWritePricePerMillion: _billingMode == 'TOKEN'
          ? (cacheWrite ?? inherited?.cacheWritePricePerMillion)
          : null,
      outputPricePerMillion: _billingMode == 'TOKEN'
          ? (output ?? inherited?.outputPricePerMillion ?? 0.0)
          : 0.0,
      pricePerRequest: _billingMode == 'COUNT'
          ? (perReq ?? inherited?.pricePerRequest ?? 0.0)
          : 0.0,
      currency: _currency,
    );

    try {
      await widget.clients.preferencesModelConfigManager.updatePricingForModel(
        providerId: widget.provider.id,
        modelId: widget.model.id,
        pricing: nextPricing,
      );
      if (mounted) {
        setState(() => _hasOverride = true);
        widget.onSaved();
      }
    } catch (error) {
      if (mounted) {
        widget.onFailed(error);
      }
    } finally {
      if (mounted) {
        setState(() => _saving = false);
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final inherited = _matchingDefault;
    final rate = widget.provider.priceRate ?? widget.summary?.providerPriceRate;
    final currencySymbol = _currency == core.PricingCurrency.cny ? '¥' : '\$';

    return Container(
      padding: const EdgeInsets.fromLTRB(11, 10, 11, 10),
      decoration: BoxDecoration(
        color: isDark
            ? Colors.black.withValues(alpha: 0.18)
            : scheme.surfaceContainerLowest.withValues(alpha: 0.7),
        borderRadius: BorderRadius.circular(10),
        border: Border.all(
          color: satin.trackBorder.withValues(alpha: 0.6),
          width: 0.85,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Wrap(
            spacing: 8,
            runSpacing: 6,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: <Widget>[
              Text(
                l10n.settingsModelCustomPricing,
                style: theme.textTheme.bodySmall?.copyWith(
                  fontSize: 12,
                  fontWeight: FontWeight.w700,
                  color: scheme.onSurface,
                ),
              ),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2),
                decoration: BoxDecoration(
                  color:
                      (_hasOverride
                              ? scheme.primary
                              : scheme.surfaceContainerHighest)
                          .withValues(
                            alpha: _hasOverride ? (isDark ? 0.2 : 0.12) : 0.6,
                          ),
                  borderRadius: BorderRadius.circular(999),
                ),
                child: Text(
                  _hasOverride
                      ? l10n.settingsModelPricingCustomActive
                      : l10n.settingsModelPricingDefaultSource,
                  style: theme.textTheme.labelSmall?.copyWith(
                    fontSize: 10.5,
                    fontWeight: FontWeight.w600,
                    color: _hasOverride
                        ? scheme.primary
                        : scheme.onSurfaceVariant,
                  ),
                ),
              ),
              if (!_hasOverride && rate != null && (rate - 1.0).abs() > 0.0001)
                Container(
                  padding: const EdgeInsets.symmetric(
                    horizontal: 7,
                    vertical: 2,
                  ),
                  decoration: BoxDecoration(
                    color: scheme.tertiaryContainer.withValues(alpha: 0.5),
                    borderRadius: BorderRadius.circular(999),
                  ),
                  child: Text(
                    l10n.settingsModelPricingEffectiveRate(
                      formatCompactMultiplier(rate),
                    ),
                    style: theme.textTheme.labelSmall?.copyWith(
                      fontSize: 10.5,
                      fontWeight: FontWeight.w600,
                      color: scheme.onTertiaryContainer,
                    ),
                  ),
                ),
              if (_hasOverride)
                _SmallGhostActionButton(
                  icon: Icons.restart_alt_rounded,
                  label: l10n.settingsModelPricingRestoreDefault,
                  onPressed: _saving
                      ? null
                      : () => unawaited(_restoreDefault()),
                ),
            ],
          ),
          const SizedBox(height: 8),
          Wrap(
            spacing: 8,
            runSpacing: 8,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: <Widget>[
              _SatinSegmentedPills<String>(
                selected: _billingMode,
                onSelected: (next) {
                  setState(() => _billingMode = next);
                  if (_hasOverride) {
                    unawaited(_commit(forceWhenEmpty: true));
                  }
                },
                options: <(String, String)>[
                  ('TOKEN', l10n.settingsModelPricingModeToken),
                  ('COUNT', l10n.settingsModelPricingModeCount),
                ],
              ),
              _SatinSegmentedPills<core.PricingCurrency>(
                selected: _currency,
                onSelected: (next) {
                  setState(() => _currency = next);
                  if (_hasOverride) {
                    unawaited(_commit(forceWhenEmpty: true));
                  }
                },
                options: const <(core.PricingCurrency, String)>[
                  (core.PricingCurrency.usd, 'USD \$'),
                  (core.PricingCurrency.cny, 'CNY ¥'),
                ],
              ),
            ],
          ),
          const SizedBox(height: 8),
          if (_billingMode == 'TOKEN')
            Wrap(
              spacing: 8,
              runSpacing: 8,
              children: <Widget>[
                _pricingField(
                  context,
                  label: l10n.settingsModelPricingInput,
                  controller: _inputController,
                  focusNode: _inputFocus,
                  prefix: currencySymbol,
                  hint: _hintFor(inherited?.inputPricePerMillion),
                ),
                _pricingField(
                  context,
                  label: l10n.settingsModelPricingOutput,
                  controller: _outputController,
                  focusNode: _outputFocus,
                  prefix: currencySymbol,
                  hint: _hintFor(inherited?.outputPricePerMillion),
                ),
                _pricingField(
                  context,
                  label: l10n.settingsModelPricingCacheRead,
                  controller: _cacheReadController,
                  focusNode: _cacheReadFocus,
                  prefix: currencySymbol,
                  hint: _hintFor(inherited?.cachedInputPricePerMillion),
                ),
                _pricingField(
                  context,
                  label: l10n.settingsModelPricingCacheWrite,
                  controller: _cacheWriteController,
                  focusNode: _cacheWriteFocus,
                  prefix: currencySymbol,
                  hint: _hintFor(inherited?.cacheWritePricePerMillion),
                ),
              ],
            )
          else
            SizedBox(
              width: 170,
              child: TextField(
                controller: _perRequestController,
                focusNode: _perRequestFocus,
                keyboardType: const TextInputType.numberWithOptions(
                  decimal: true,
                ),
                inputFormatters: <TextInputFormatter>[
                  FilteringTextInputFormatter.allow(RegExp(r'[0-9.]')),
                ],
                onSubmitted: (_) => unawaited(_commit()),
                decoration: satinCompactInputDecoration(
                  context,
                  label: l10n.settingsModelPricingPerRequest,
                  floatingLabelBehavior: FloatingLabelBehavior.always,
                  prefixText: currencySymbol,
                  hintText: _hintFor(inherited?.pricePerRequest),
                ),
                style: theme.textTheme.bodySmall?.copyWith(
                  fontSize: 12.5,
                  fontFamily: 'monospace',
                ),
              ),
            ),
          if (_error != null) ...<Widget>[
            const SizedBox(height: 6),
            Text(
              _error!,
              style: theme.textTheme.bodySmall?.copyWith(
                fontSize: 11.5,
                color: scheme.error,
              ),
            ),
          ],
        ],
      ),
    );
  }

  Widget _pricingField(
    BuildContext context, {
    required String label,
    required TextEditingController controller,
    required FocusNode focusNode,
    required String prefix,
    required String hint,
  }) {
    return SizedBox(
      width: 132,
      child: TextField(
        controller: controller,
        focusNode: focusNode,
        keyboardType: const TextInputType.numberWithOptions(decimal: true),
        inputFormatters: <TextInputFormatter>[
          FilteringTextInputFormatter.allow(RegExp(r'[0-9.]')),
        ],
        onSubmitted: (_) => unawaited(_commit()),
        decoration: satinCompactInputDecoration(
          context,
          label: label,
          floatingLabelBehavior: FloatingLabelBehavior.always,
          prefixText: prefix,
          suffixText: '/1M',
          hintText: hint,
        ),
        style: Theme.of(
          context,
        ).textTheme.bodySmall?.copyWith(fontSize: 12, fontFamily: 'monospace'),
      ),
    );
  }
}

class _SatinSegmentedPills<T> extends StatelessWidget {
  const _SatinSegmentedPills({
    required this.selected,
    required this.options,
    required this.onSelected,
  });

  final T selected;
  final List<(T value, String label)> options;
  final ValueChanged<T> onSelected;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    return Container(
      padding: const EdgeInsets.all(2.5),
      decoration: BoxDecoration(
        color: isDark
            ? Colors.black.withValues(alpha: 0.25)
            : scheme.surfaceContainerHighest.withValues(alpha: 0.55),
        borderRadius: BorderRadius.circular(9),
        border: Border.all(
          color: satin.trackBorder.withValues(alpha: 0.65),
          width: 0.8,
        ),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          for (final (value, label) in options)
            GestureDetector(
              onTap: () => onSelected(value),
              child: AnimatedContainer(
                duration: const Duration(milliseconds: 160),
                curve: Curves.easeOutCubic,
                padding: const EdgeInsets.symmetric(
                  horizontal: 10,
                  vertical: 4.5,
                ),
                decoration: BoxDecoration(
                  color: value == selected
                      ? (isDark
                            ? Colors.white.withValues(alpha: 0.14)
                            : scheme.surface)
                      : Colors.transparent,
                  borderRadius: BorderRadius.circular(7),
                  boxShadow: value == selected && !isDark
                      ? <BoxShadow>[
                          BoxShadow(
                            color: Colors.black.withValues(alpha: 0.06),
                            blurRadius: 4,
                            offset: const Offset(0, 1),
                          ),
                        ]
                      : null,
                ),
                child: Text(
                  label,
                  style: theme.textTheme.labelMedium?.copyWith(
                    fontSize: 12,
                    fontWeight: value == selected
                        ? FontWeight.w700
                        : FontWeight.w500,
                    color: value == selected
                        ? scheme.onSurface
                        : scheme.onSurfaceVariant,
                  ),
                ),
              ),
            ),
        ],
      ),
    );
  }
}

class ProviderChoiceChip extends StatelessWidget {
  const ProviderChoiceChip({
    required this.label,
    required this.selected,
    required this.onTap,
    this.compact = false,
  });

  final String label;
  final bool selected;
  final VoidCallback onTap;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    return Material(
      color: selected
          ? scheme.primary.withValues(alpha: isDark ? 0.22 : 0.14)
          : satin.trackFill.withValues(alpha: isDark ? 0.45 : 0.65),
      borderRadius: BorderRadius.circular(7),
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(7),
        child: Container(
          padding: EdgeInsets.symmetric(
            horizontal: compact ? 7 : 8,
            vertical: compact ? 3.5 : 4.5,
          ),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(7),
            border: Border.all(
              color: selected
                  ? scheme.primary.withValues(alpha: 0.55)
                  : satin.trackBorder.withValues(alpha: 0.6),
              width: 0.8,
            ),
          ),
          child: Text(
            label,
            style: theme.textTheme.labelSmall?.copyWith(
              fontSize: compact ? 11 : 11.5,
              fontWeight: selected ? FontWeight.w700 : FontWeight.w500,
              color: selected ? scheme.primary : scheme.onSurfaceVariant,
            ),
          ),
        ),
      ),
    );
  }
}

class _SmallGhostActionButton extends StatelessWidget {
  const _SmallGhostActionButton({
    required this.icon,
    required this.label,
    this.onPressed,
  });

  final IconData icon;
  final String label;
  final VoidCallback? onPressed;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    return Material(
      color: satin.trackFill.withValues(alpha: isDark ? 0.55 : 0.72),
      borderRadius: BorderRadius.circular(8),
      child: InkWell(
        onTap: onPressed,
        borderRadius: BorderRadius.circular(8),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
          decoration: BoxDecoration(
            borderRadius: BorderRadius.circular(8),
            border: Border.all(
              color: satin.trackBorder.withValues(alpha: 0.7),
              width: 0.8,
            ),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Icon(icon, size: 14, color: scheme.primary),
              const SizedBox(width: 4),
              Text(
                label,
                style: theme.textTheme.labelSmall?.copyWith(
                  fontSize: 11.5,
                  fontWeight: FontWeight.w600,
                  color: scheme.onSurface,
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _SmallGhostActionChipLabel extends StatelessWidget {
  const _SmallGhostActionChipLabel({
    required this.label,
    required this.trailing,
  });

  final String label;
  final IconData trailing;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 5),
      decoration: BoxDecoration(
        color: satin.trackFill.withValues(alpha: isDark ? 0.55 : 0.72),
        borderRadius: BorderRadius.circular(8),
        border: Border.all(
          color: satin.trackBorder.withValues(alpha: 0.7),
          width: 0.8,
        ),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          Text(
            label,
            style: theme.textTheme.labelSmall?.copyWith(
              fontSize: 11.5,
              fontWeight: FontWeight.w600,
              color: scheme.onSurfaceVariant,
            ),
          ),
          const SizedBox(width: 2),
          Icon(trailing, size: 15, color: scheme.onSurfaceVariant),
        ],
      ),
    );
  }
}
