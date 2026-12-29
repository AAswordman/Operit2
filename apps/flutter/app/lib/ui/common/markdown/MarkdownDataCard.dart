// ignore_for_file: file_names
import 'dart:convert';
import 'dart:math' as math;
import 'package:flutter/material.dart';

typedef _Row = (String, double, String);
typedef _Slider = (String, double, double, double, String);
typedef _Term = (double, List<int>);

/// Only declarative data is accepted. No scripts or expression evaluation.
Widget? markdownDataCard(String source) {
  if (source.length > 16384) return null;
  try {
    final data = jsonDecode(source) as Map<String, dynamic>;
    String label(dynamic v) {
      if (v is! String || v.trim().isEmpty || v.length > 200)
        throw const FormatException();
      return v.trim();
    }

    double number(dynamic v) {
      if (v is! num || !v.isFinite || v.abs() > 1e12)
        throw const FormatException();
      return v.toDouble();
    }

    List list(dynamic v, int limit) {
      if (v is! List || v.isEmpty || v.length > limit)
        throw const FormatException();
      return v;
    }

    final rows = <_Row>[];
    final inputs = <_Slider>[];
    final plans = <String, List<_Term>>{};
    if (data.containsKey('bars')) {
      for (final r in list(data['bars'], 24)) {
        final n = number(r[1]);
        if (n < 0) return null;
        rows.add((
          label(r[0]),
          n,
          r.length > 2 ? label(r[2]) : r[1].toString(),
        ));
      }
    } else {
      for (final r in list(data['inputs'], 6)) {
        final min = number(r[1]), max = number(r[2]), initial = number(r[3]);
        if (min >= max || initial < min || initial > max) return null;
        inputs.add((
          label(r[0]),
          min,
          max,
          initial,
          r.length > 4 ? label(r[4]) : '',
        ));
      }
      final formulas = data['plans'] as Map<String, dynamic>;
      if (formulas.isEmpty || formulas.length > 6) return null;
      for (final plan in formulas.entries) {
        final terms = <_Term>[];
        for (final t in list(plan.value, 20)) {
          final term = list(t, 4);
          final indices = term.skip(1).cast<int>().toList();
          if (indices.any((i) => i < 0 || i >= inputs.length)) return null;
          terms.add((number(term.first), indices));
        }
        plans[label(plan.key)] = terms;
      }
    }
    return _DataCard(
      key: ValueKey(source),
      title: label(data['title']),
      rows: rows,
      inputs: inputs,
      plans: plans,
      result: label(data['result'] ?? 'Total'),
      prefix: data['prefix'] as String? ?? '',
      note: data['note'] as String?,
      reference: data['reference'] == null
          ? null
          : (label(data['reference'][0]), number(data['reference'][1])),
    );
  } on Exception {
    return null;
  } on TypeError {
    return null;
  } on RangeError {
    return null;
  } on NoSuchMethodError {
    return null;
  }
}

class _DataCard extends StatefulWidget {
  const _DataCard({
    super.key,
    required this.title,
    required this.rows,
    required this.inputs,
    required this.plans,
    required this.result,
    required this.prefix,
    required this.note,
    required this.reference,
  });
  final String title, result, prefix;
  final String? note;
  final (String, double)? reference;
  final List<_Row> rows;
  final List<_Slider> inputs;
  final Map<String, List<_Term>> plans;
  @override
  State<_DataCard> createState() => _DataCardState();
}

class _DataCardState extends State<_DataCard> {
  late final values = widget.inputs.map((i) => i.$4).toList();
  late String plan = widget.plans.keys.first;
  double get total => widget.plans[plan]!.fold<double>(
    0,
    (sum, t) => sum + t.$2.fold<double>(t.$1, (a, i) => a * values[i]),
  );
  Widget pair(String name, String value) => Row(
    children: [
      Expanded(child: Text(name)),
      const SizedBox(width: 8),
      Flexible(
        child: Text(
          value,
          textAlign: TextAlign.end,
          style: const TextStyle(fontWeight: FontWeight.w600),
        ),
      ),
    ],
  );
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context), colors = theme.colorScheme;
    final peak = widget.rows.fold<double>(0, (m, r) => math.max(m, r.$2));
    final ref = widget.reference;
    Widget metric(String name, double amount, {bool over = false}) => Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text(
          name,
          style: theme.textTheme.bodySmall?.copyWith(
            color: colors.onSurfaceVariant,
          ),
        ),
        const SizedBox(height: 6),
        FittedBox(
          fit: BoxFit.scaleDown,
          child: Text(
            widget.prefix + amount.toStringAsFixed(2),
            style: theme.textTheme.headlineSmall?.copyWith(
              fontWeight: FontWeight.bold,
              color: over ? colors.error : colors.onSurface,
            ),
          ),
        ),
      ],
    );
    return Container(
      width: double.infinity,
      margin: const EdgeInsets.symmetric(vertical: 10),
      padding: const EdgeInsets.all(16),
      decoration: BoxDecoration(
        color: colors.surface,
        border: Border.all(color: colors.outlineVariant),
        borderRadius: BorderRadius.circular(16),
      ),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Text(
            widget.title,
            style: theme.textTheme.titleMedium?.copyWith(
              fontWeight: FontWeight.bold,
            ),
          ),
          for (final r in widget.rows) ...[
            const SizedBox(height: 14),
            pair(r.$1, r.$3),
            const SizedBox(height: 6),
            LinearProgressIndicator(
              value: peak == 0 ? 0 : r.$2 / peak,
              semanticsLabel: r.$1,
              semanticsValue: r.$3,
              minHeight: 7,
              borderRadius: BorderRadius.circular(7),
              backgroundColor: colors.surfaceContainerHigh,
            ),
          ],
          if (widget.inputs.isNotEmpty) ...[
            if (widget.plans.length > 1)
              Padding(
                padding: const EdgeInsets.only(top: 10),
                child: Wrap(
                  spacing: 6,
                  children: [
                    for (final name in widget.plans.keys)
                      ChoiceChip(
                        label: Text(name),
                        showCheckmark: false,
                        selected: plan == name,
                        onSelected: (_) => setState(() => plan = name),
                      ),
                  ],
                ),
              ),
            for (final (i, input) in widget.inputs.indexed) ...[
              const SizedBox(height: 12),
              pair(
                input.$1,
                values[i]
                        .toStringAsFixed(2)
                        .replaceFirst(RegExp(r'\.?0+$'), '') +
                    input.$5,
              ),
              Semantics(
                label: input.$1,
                child: Slider(
                  min: input.$2,
                  max: input.$3,
                  value: values[i],
                  activeColor: colors.onSurface,
                  inactiveColor: colors.surfaceContainerHigh,
                  onChanged: (v) => setState(() => values[i] = v),
                ),
              ),
            ],
            const Divider(height: 28),
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: metric(
                    widget.result,
                    total,
                    over: ref != null && total > ref.$2,
                  ),
                ),
                if (ref != null) ...[
                  const SizedBox(width: 12),
                  Expanded(child: metric(ref.$1, ref.$2)),
                ],
              ],
            ),
          ],
          if (widget.note case final note?)
            Padding(
              padding: const EdgeInsets.only(top: 12),
              child: Text(
                note,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: colors.onSurfaceVariant,
                  height: 1.5,
                ),
              ),
            ),
        ],
      ),
    );
  }
}
