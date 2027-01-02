part of 'ModelSettingsPanel.dart';

/// Numeric overrides from StandardModelParameters, in the order shown in the form.
class _RequestParameter {
  const _RequestParameter(
    this.id,
    this.label,
    this.description,
    this.initial,
    this.min,
    this.max,
    this.category,
  );

  final String id, label, description, category;
  final num initial, min;
  final num? max;

  /// Keep the original metadata and unrelated provider-specific entries intact.
  List<Object?> update(List<Object?> parameters, num? value) {
    final next = parameters.toList();
    final index = next.indexWhere(matches);
    if (index >= 0) {
      next[index] = <String, Object?>{
        ...Map<String, Object?>.from(next[index] as Map),
        'isEnabled': value != null,
        if (value != null) 'currentValue': value,
      };
    } else if (value != null) {
      next.add({
        'id': id,
        'apiName': id,
        'name': label,
        'description': description,
        'currentValue': value,
        'defaultValue': initial,
        'isEnabled': true,
        'minValue': min,
        'maxValue': max,
        'category': category,
        'valueType': initial is int ? 'INT' : 'FLOAT',
        'isCustom': false,
      });
    }
    return next;
  }

  /// Match the outgoing API field independently of the profile's display name.
  bool matches(Object? entry) => entry is Map && entry['apiName'] == id;
}

class _RequestParameters extends StatefulWidget {
  const _RequestParameters({
    super.key,
    required this.parameters,
    required this.onSave,
  });
  final List<Object?> parameters;
  final void Function(_RequestParameter, num?) onSave;

  @override
  State<_RequestParameters> createState() => _RequestParametersState();
}

class _RequestParametersState extends State<_RequestParameters> {
  bool _expanded = false;
  final _controllers = <String, TextEditingController>{};
  final _saved = <String, num>{};
  final _invalid = <String>{};
  late List<_RequestParameter> _specs;

  /// Use the current locale for labels without replacing in-progress edits.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final l = context.l10n;
    _specs = [
      _RequestParameter(
        'max_tokens',
        l.settingsModelMaxTokens,
        l.settingsModelMaxTokensDescription,
        4096,
        1,
        null,
        'GENERATION',
      ),
      _RequestParameter(
        'temperature',
        l.settingsModelTemperature,
        l.settingsModelTemperatureDescription,
        1.0,
        0,
        2,
        'CREATIVITY',
      ),
      _RequestParameter(
        'top_p',
        l.settingsModelTopP,
        l.settingsModelTopPDescription,
        1.0,
        0,
        1,
        'CREATIVITY',
      ),
      _RequestParameter(
        'top_k',
        l.settingsModelTopK,
        l.settingsModelTopKDescription,
        0,
        0,
        100,
        'CREATIVITY',
      ),
      _RequestParameter(
        'presence_penalty',
        l.settingsModelPresencePenalty,
        l.settingsModelPresencePenaltyDescription,
        0.0,
        -2,
        2,
        'REPETITION',
      ),
      _RequestParameter(
        'frequency_penalty',
        l.settingsModelFrequencyPenalty,
        l.settingsModelFrequencyPenaltyDescription,
        0.0,
        -2,
        2,
        'REPETITION',
      ),
      _RequestParameter(
        'repetition_penalty',
        l.settingsModelRepetitionPenalty,
        l.settingsModelRepetitionPenaltyDescription,
        1.0,
        0,
        2,
        'REPETITION',
      ),
    ];
    if (_controllers.isNotEmpty) return;
    for (final spec in _specs) {
      final entry = widget.parameters.where(spec.matches).firstOrNull;
      if (entry is Map &&
          entry['isEnabled'] == true &&
          entry['currentValue'] is num) {
        _saved[spec.id] = entry['currentValue'] as num;
      }
      _controllers[spec.id] = TextEditingController(
        text: _saved[spec.id]?.toString(),
      );
    }
  }

  /// Blank fields disable overrides. Invalid input never replaces the saved value.
  void _commit(_RequestParameter spec, {bool disposing = false}) {
    final id = spec.id;
    final text = _controllers[id]!.text.trim();
    final value = spec.initial is int
        ? int.tryParse(text, radix: 10)
        : double.tryParse(text);
    final invalid =
        text.isNotEmpty &&
        (value == null ||
            !value.isFinite ||
            value < spec.min ||
            (spec.max != null && value > spec.max!));
    if (!disposing && invalid != _invalid.contains(id)) {
      setState(() => invalid ? _invalid.add(id) : _invalid.remove(id));
    }
    if (invalid || value == _saved[id]) return;
    if (value == null) {
      _saved.remove(id);
    } else {
      _saved[id] = value;
    }
    widget.onSave(spec, value);
  }

  /// Commit an active editor when the model card closes.
  @override
  void dispose() {
    for (final spec in _specs) {
      _commit(spec, disposing: true);
      _controllers[spec.id]!.dispose();
    }
    super.dispose();
  }

  /// Keep the collapsed row compact alongside the pricing section.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final l = context.l10n;
    return Container(
      padding: const EdgeInsets.symmetric(horizontal: 11, vertical: 6),
      decoration: BoxDecoration(
        color: theme.brightness == Brightness.dark
            ? Colors.black.withValues(alpha: .18)
            : scheme.surfaceContainerLowest.withValues(alpha: .7),
        borderRadius: BorderRadius.circular(10),
        border: Border.all(
          color: SettingsSatinPalette.of(
            theme,
          ).trackBorder.withValues(alpha: .6),
          width: .85,
        ),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          InkWell(
            onTap: () => setState(() => _expanded = !_expanded),
            child: Padding(
              padding: const EdgeInsets.symmetric(vertical: 5),
              child: Row(
                children: [
                  Expanded(
                    child: Text(
                      l.settingsModelRequestParameters,
                      style: theme.textTheme.bodySmall?.copyWith(
                        fontWeight: FontWeight.w700,
                      ),
                    ),
                  ),
                  Text(
                    '${_saved.length} / ${_specs.length}',
                    style: theme.textTheme.labelSmall?.copyWith(
                      color: scheme.onSurfaceVariant,
                    ),
                  ),
                  const SizedBox(width: 6),
                  Icon(
                    _expanded ? Icons.expand_less : Icons.expand_more,
                    size: 18,
                    color: scheme.onSurfaceVariant,
                  ),
                ],
              ),
            ),
          ),
          if (_expanded) ...[
            Text(
              l.settingsModelRequestParametersHint,
              style: theme.textTheme.bodySmall?.copyWith(
                color: scheme.onSurfaceVariant,
              ),
            ),
            const SizedBox(height: 12),
            LayoutBuilder(
              builder: (context, constraints) {
                final columns = ((constraints.maxWidth + 12) / 164)
                    .floor()
                    .clamp(1, 4);
                return Wrap(
                  spacing: 12,
                  runSpacing: 12,
                  children: [
                    for (final spec in _specs)
                      SizedBox(
                        width:
                            (constraints.maxWidth - (columns - 1) * 12) /
                            columns,
                        child: _field(spec),
                      ),
                  ],
                );
              },
            ),
            const SizedBox(height: 6),
          ],
        ],
      ),
    );
  }

  /// Reuse the context window editor with the appropriate numeric keyboard.
  Widget _field(_RequestParameter spec) {
    final range = spec.max == null
        ? '≥ ${spec.min}'
        : '${spec.min} – ${spec.max}';
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Tooltip(
          message: '${spec.id}\n${spec.description}',
          child: _SettingsRowLabel(spec.label),
        ),
        const SizedBox(height: 5),
        Focus(
          onFocusChange: (focused) {
            if (!focused && mounted) _commit(spec);
          },
          child: Semantics(
            label: spec.label,
            child: _ModernNumberField(
              controller: _controllers[spec.id]!,
              suffix: '',
              hint: range,
              keyboardType: TextInputType.numberWithOptions(
                decimal: spec.initial is double,
                signed: spec.min < 0,
              ),
              invalid: _invalid.contains(spec.id),
              onSubmitted: (_) => _commit(spec),
            ),
          ),
        ),
        if (_invalid.contains(spec.id))
          Text(
            range,
            style: TextStyle(
              color: Theme.of(context).colorScheme.error,
              fontSize: 11,
            ),
          ),
      ],
    );
  }
}
