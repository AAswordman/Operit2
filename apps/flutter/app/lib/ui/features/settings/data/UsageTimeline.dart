// ignore_for_file: file_names

import 'dart:math' as math;

import 'package:flutter/foundation.dart' show listEquals;
import 'package:flutter/gestures.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import 'package:operit2/l10n/AppLocalization.dart';
import '../../../common/ModelDisplayName.dart';
import 'UsageBentoComponents.dart';
import 'UsageFormatters.dart';
import 'UsagePricing.dart';
import 'UsageTimelineCurve.dart';

/// A time bucket with additive request counts and eligible speed samples.
class UsageTimelineRecord {
  const UsageTimelineRecord({
    required this.occurredAt,
    required this.provider,
    required this.model,
    required this.inputTokens,
    required this.outputTokens,
    required this.cachedInputTokens,
    this.requestCount = 1,
    this.speedOutput,
    this.cacheWriteTokens = 0,
    this.cacheWriteSeparateBilling = false,
    this.reasoningTokens = 0,
    this.waitDurationMs = 0,
    this.outputDurationMs = 0,
    this.stream = false,
    this.estimatedCostOverride,
    this.currencyOverride,
    this.pricing,
  });

  final DateTime occurredAt;
  final String provider;
  final String model;
  final int inputTokens;
  final int outputTokens;
  final int cachedInputTokens;
  final int requestCount;
  final int? speedOutput;
  int get eligibleOutput => speedOutput ?? outputTokens;
  final int cacheWriteTokens;
  final bool cacheWriteSeparateBilling;
  final int reasoningTokens;
  final int waitDurationMs;
  final int outputDurationMs;
  final bool stream;
  final double? estimatedCostOverride;
  final String? currencyOverride;
  final UsageModelPrice? pricing;

  double? get estimatedCost {
    if (estimatedCostOverride != null &&
        currencyOverride != null &&
        currencyOverride!.trim().isNotEmpty) {
      return estimatedCostOverride;
    }
    return pricing?.estimate(
      input: inputTokens,
      cached: cachedInputTokens,
      cacheWrite: cacheWriteTokens,
      cacheWriteSeparateBilling: cacheWriteSeparateBilling,
      output: outputTokens,
    );
  }

  double? get estimatedCacheSavings => pricing?.estimateCacheSavings(
    input: inputTokens,
    cached: cachedInputTokens,
    output: outputTokens,
  );

  String? get currency {
    if (estimatedCostOverride != null &&
        currencyOverride != null &&
        currencyOverride!.trim().isNotEmpty) {
      return currencyOverride!.trim().toUpperCase();
    }
    return estimatedCost == null ? null : pricing?.currency;
  }

  bool get hasSpeedSample =>
      stream && outputDurationMs >= 100 && eligibleOutput > 0;

  double? get tokensPerSecond =>
      hasSpeedSample ? eligibleOutput / (outputDurationMs / 1000.0) : null;

  // Length-prefixed keys avoid merging equal model names from different providers.
  String get modelKey => '${provider.length}:$provider$model';

  /// Presents a readable model name while modelKey retains the exact identity.
  String get label => '$provider · ${formatModelDisplayName(model)}';
}

enum UsageTimelineMetric {
  tokens,
  input,
  output,
  cached,
  requests,
  spend,
  cacheRate,
  averageInput,
  cacheSavings,
  speed;

  bool get isMoney => this == spend || this == cacheSavings;
}

class UsageTimelineSeries {
  const UsageTimelineSeries({
    required this.key,
    required this.label,
    required this.values,
  });

  final String key;
  final String label;
  final List<num?> values;
  num get total => values.fold<num>(0, (sum, value) => sum + (value ?? 0));
}

/// Time buckets chosen for the visible window and available drawing width.
class UsageTimelineData {
  UsageTimelineData({
    required List<UsageTimelineRecord> records,
    required this.start,
    required this.end,
    required this.metric,
    String? currency,
    int targetBucketCount = 120,
    Duration minimumBucketDuration = const Duration(minutes: 1),
  }) {
    bucketMs = intervalFor(
      start,
      end,
      targetBucketCount,
      minimumBucketDuration,
    );
    bucketStart = (start ~/ bucketMs) * bucketMs;
    final count = ((end - bucketStart) / bucketMs).ceil();
    final models = <String, UsageTimelineRecord>{};
    final inWindow = records.where((record) {
      final at = record.occurredAt.millisecondsSinceEpoch;
      return at >= start && at < end;
    }).toList();
    for (final record in inWindow) {
      models[record.modelKey] = record;
    }
    final availableCurrencies =
        inWindow
            .map((record) => record.currency)
            .whereType<String>()
            .toSet()
            .toList()
          ..sort();
    this.currency = currency ?? availableCurrencies.firstOrNull;
    final ordered = models.values.toList()
      ..sort((a, b) => a.label.compareTo(b.label));
    final values = <String, List<num?>>{
      for (final model in ordered)
        model.modelKey: List<num?>.filled(
          count,
          metric == UsageTimelineMetric.cacheRate ||
                  metric == UsageTimelineMetric.averageInput ||
                  metric == UsageTimelineMetric.speed
              ? null
              : 0,
        ),
    };
    final inputs = <String, List<int>>{
      if (metric == UsageTimelineMetric.averageInput ||
          metric == UsageTimelineMetric.cacheRate)
        for (final model in ordered) model.modelKey: List.filled(count, 0),
    };
    final hits = <String, List<int>>{
      if (metric == UsageTimelineMetric.cacheRate)
        for (final model in ordered) model.modelKey: List.filled(count, 0),
    };
    final counts = <String, List<int>>{
      if (metric == UsageTimelineMetric.averageInput)
        for (final model in ordered) model.modelKey: List.filled(count, 0),
    };
    final speedOutput = <String, List<int>>{
      if (metric == UsageTimelineMetric.speed)
        for (final model in ordered) model.modelKey: List.filled(count, 0),
    };
    final speedDurationMs = <String, List<int>>{
      if (metric == UsageTimelineMetric.speed)
        for (final model in ordered) model.modelKey: List.filled(count, 0),
    };
    for (final record in inWindow) {
      final at = record.occurredAt.millisecondsSinceEpoch;
      final index = (at - bucketStart) ~/ bucketMs;
      final row = values[record.modelKey]!;
      inputByModel.update(
        record.modelKey,
        (value) => value + record.inputTokens,
        ifAbsent: () => record.inputTokens,
      );
      final cached = record.cachedInputTokens.clamp(0, record.inputTokens);
      cachedByModel.update(
        record.modelKey,
        (value) => value + cached,
        ifAbsent: () => cached,
      );
      if (record.hasSpeedSample) {
        speedOutputByModel.update(
          record.modelKey,
          (value) => value + record.eligibleOutput,
          ifAbsent: () => record.eligibleOutput,
        );
        speedDurationMsByModel.update(
          record.modelKey,
          (value) => value + record.outputDurationMs,
          ifAbsent: () => record.outputDurationMs,
        );
      }
      if (record.waitDurationMs > 0) {
        _waitSamplesMs.add(record.waitDurationMs);
      }
      if (metric.isMoney) {
        final cost = metric == UsageTimelineMetric.cacheSavings
            ? record.estimatedCacheSavings
            : record.estimatedCost;
        if (cost == null) {
          unpricedRequests += record.requestCount;
          row[index] = null;
        } else if (record.currency == this.currency) {
          if (row[index] != null) row[index] = row[index]! + cost;
          amount += cost;
          amountByModel.update(
            record.modelKey,
            (value) => value + cost,
            ifAbsent: () => cost,
          );
        }
      } else if (metric == UsageTimelineMetric.averageInput) {
        inputs[record.modelKey]![index] += record.inputTokens;
        counts[record.modelKey]![index] += record.requestCount;
      } else if (metric == UsageTimelineMetric.cacheRate) {
        inputs[record.modelKey]![index] += record.inputTokens;
        hits[record.modelKey]![index] += record.cachedInputTokens.clamp(
          0,
          record.inputTokens,
        );
      } else if (metric == UsageTimelineMetric.speed) {
        if (record.hasSpeedSample) {
          speedOutput[record.modelKey]![index] += record.eligibleOutput;
          speedDurationMs[record.modelKey]![index] += record.outputDurationMs;
        }
      } else {
        row[index] =
            row[index]! +
            switch (metric) {
              UsageTimelineMetric.tokens =>
                record.inputTokens + record.outputTokens,
              UsageTimelineMetric.input => record.inputTokens,
              UsageTimelineMetric.output => record.outputTokens,
              UsageTimelineMetric.cached => record.cachedInputTokens.clamp(
                0,
                record.inputTokens,
              ),
              UsageTimelineMetric.requests => record.requestCount,
              _ => 0,
            };
      }
      requestCount += record.requestCount;
    }
    for (final model in ordered) {
      if (metric == UsageTimelineMetric.averageInput) {
        for (var index = 0; index < count; index++) {
          final requests = counts[model.modelKey]![index];
          if (requests > 0) {
            values[model.modelKey]![index] =
                inputs[model.modelKey]![index] / requests;
          }
        }
      }
      if (metric == UsageTimelineMetric.cacheRate) {
        for (var index = 0; index < count; index++) {
          final input = inputs[model.modelKey]![index];
          if (input > 0) {
            values[model.modelKey]![index] =
                hits[model.modelKey]![index] / input * 100;
          }
        }
      }
      if (metric == UsageTimelineMetric.speed) {
        for (var index = 0; index < count; index++) {
          final out = speedOutput[model.modelKey]![index];
          final dur = speedDurationMs[model.modelKey]![index];
          if (dur >= 100 && out > 0) {
            values[model.modelKey]![index] = out / (dur / 1000.0);
          }
        }
      }
    }
    series = [
      for (final model in ordered)
        if ((!metric.isMoney || amountByModel.containsKey(model.modelKey)) &&
            (metric != UsageTimelineMetric.speed ||
                (speedDurationMsByModel[model.modelKey] ?? 0) >= 100))
          UsageTimelineSeries(
            key: model.modelKey,
            label: model.label,
            values: values[model.modelKey]!,
          ),
    ];
  }

  /// Shares the same time grid between SQL grouping and canvas coordinates.
  static int intervalFor(
    int start,
    int end,
    int targetBucketCount,
    Duration minimumBucketDuration,
  ) {
    final target = targetBucketCount.clamp(1, 1440);
    final minimum = math.max(1000, minimumBucketDuration.inMilliseconds);
    final ideal = math.max(minimum, (end - start) / target);
    return const [
          5,
          10,
          15,
          30,
          60,
          120,
          180,
          300,
          600,
          900,
          1800,
          3600,
          7200,
          10800,
          21600,
          43200,
          86400,
        ]
        .map((seconds) => seconds * 1000)
        .firstWhere(
          (milliseconds) => milliseconds >= ideal,
          orElse: () =>
              (ideal / const Duration(days: 1).inMilliseconds).ceil() *
              const Duration(days: 1).inMilliseconds,
        );
  }

  final int start;
  final int end;
  final UsageTimelineMetric metric;
  late final String? currency;
  final inputByModel = <String, int>{};
  final cachedByModel = <String, int>{};
  final amountByModel = <String, double>{};
  final speedOutputByModel = <String, int>{};
  final speedDurationMsByModel = <String, int>{};
  final _waitSamplesMs = <int>[];
  int unpricedRequests = 0;
  double amount = 0;

  double? cacheRateFor(Iterable<String> keys) {
    var input = 0;
    var cached = 0;
    for (final key in keys) {
      input += inputByModel[key] ?? 0;
      cached += cachedByModel[key] ?? 0;
    }
    return input == 0 ? null : cached / input * 100;
  }

  double? speedFor(Iterable<String> keys) {
    var output = 0;
    var durationMs = 0;
    for (final key in keys) {
      output += speedOutputByModel[key] ?? 0;
      durationMs += speedDurationMsByModel[key] ?? 0;
    }
    if (durationMs < 100 || output <= 0) return null;
    return output / (durationMs / 1000.0);
  }

  int? get medianWaitMs => medianLatencyMs(_waitSamplesMs);

  int get bucketMinutes => bucketMs ~/ _minuteMs;
  late final int bucketStart;
  late final List<UsageTimelineSeries> series;
  int requestCount = 0;
  late final int bucketMs;

  int bucketAt(double fraction) {
    final at = start + ((end - start) * fraction.clamp(0, 1)).floor();
    return ((at - bucketStart) ~/ bucketMs).clamp(
      0,
      series.isEmpty ? 0 : series.first.values.length - 1,
    );
  }
}

const _minuteMs = Duration.millisecondsPerMinute;
const _presets = [60, 180, 360, 1440, 10080, 0];

class UsageTimeline extends StatefulWidget {
  const UsageTimeline({
    super.key,
    required this.overview,
    required this.pricing,
    required this.loadWindow,
    this.dateRange,
    this.pricingLoadFailed = false,
  });

  final core.UsageReport overview;
  final UsagePricingIndex pricing;
  final Future<core.UsageReport> Function(int, int, int, List<String>)
  loadWindow;
  final DateTimeRange? dateRange;
  final bool pricingLoadFailed;

  @override
  State<UsageTimeline> createState() => _UsageTimelineState();
}

class _UsageTimelineState extends State<UsageTimeline> {
  UsageTimelineMetric _metric = UsageTimelineMetric.tokens;
  final _hidden = <String>{};
  final _colorIndices = <String, int>{};
  int? _preset = 180;
  late int _historyStart;
  late int _start;
  late int _end;
  int? _selected;
  String _selectedPlot = 'usage-timeline-plot';
  RangeValues? _rangePreview;
  (int, int)? _gestureWindow;
  Future<core.UsageReport>? _query;
  core.UsageReport? _loaded;
  List<UsageTimelineRecord> _records = const [];
  int _gestureStart = 0;
  int _gestureEnd = 0;
  double _gestureX = 0;
  UsageTimelineData? _cachedData;
  UsageTimelineData? _cachedSpend;
  UsageTimelineData? _cachedRate;
  UsageTimelineData? _cachedAverageInput;
  UsageTimelineData? _cachedSavings;
  UsageTimelineData? _cachedSpeed;
  String? _currency;
  int _targetBucketCount = 120;
  List<UsageTimelineRecord>? _insightRecords;
  List<String>? _insightCurrencies;

  int get _upper {
    final now =
        (DateTime.now().millisecondsSinceEpoch ~/ _minuteMs + 1) * _minuteMs;
    final range = widget.dateRange;
    if (range == null) return now;
    final end = range.end.millisecondsSinceEpoch;
    return range.start.millisecondsSinceEpoch < now ? math.min(end, now) : end;
  }

  int get _lower =>
      widget.dateRange?.start.millisecondsSinceEpoch ??
      math.min(_historyStart, _upper - const Duration(days: 1).inMilliseconds);

  @override
  void initState() {
    super.initState();
    if (widget.dateRange != null) _preset = 0;
    _syncRecords();
    _resetWindow();
  }

  @override
  void didUpdateWidget(covariant UsageTimeline oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (identical(oldWidget.overview, widget.overview) &&
        oldWidget.dateRange == widget.dateRange) {
      return;
    }
    _syncRecords();
    if (oldWidget.dateRange != widget.dateRange) {
      _preset = widget.dateRange == null ? 180 : 0;
      _resetWindow();
    } else if (_preset != null) {
      _resetWindow();
    } else {
      _setWindow(_start, _end);
    }
  }

  void _syncRecords() {
    _historyStart = _upper;
    final keys = <String>{};
    for (final record in widget.overview.buckets) {
      keys.add(
        '${record.provider.length}:${record.provider}${record.modelName}',
      );
      _historyStart = math.min(
        _historyStart,
        (record.createdAtMs ~/ _minuteMs) * _minuteMs,
      );
    }
    for (final key in keys.toList()..sort()) {
      _colorIndices.putIfAbsent(key, () => _colorIndices.length);
    }
  }

  Color _colorFor(UsageTimelineSeries series, ColorScheme colors) =>
      _seriesColor(_colorIndices[series.key]!, colors);

  /// Resolves pricing once per returned bucket for all six plots.
  void _applyWindow(core.UsageReport report) {
    if (identical(_loaded, report)) return;
    _loaded = report;
    _records = [for (final row in report.buckets) _plotRecord(row)];
    for (final record in _records) {
      _colorIndices.putIfAbsent(record.modelKey, () => _colorIndices.length);
    }
    _cachedData = null;
    _cachedSpend = null;
    _cachedRate = null;
    _cachedAverageInput = null;
    _cachedSavings = null;
    _cachedSpeed = null;
    _insightRecords = null;
    _insightCurrencies = null;
  }

  /// Preserves request weights when drawing averages from an aggregated row.
  UsageTimelineRecord _plotRecord(core.UsageReportBucket row) {
    final cost = widget.pricing.costForBucket(row);
    return UsageTimelineRecord(
      occurredAt: DateTime.fromMillisecondsSinceEpoch(row.createdAtMs),
      provider: row.provider,
      model: row.modelName,
      inputTokens: row.inputTokens,
      outputTokens: row.outputTokens,
      cachedInputTokens: row.cachedInputTokens,
      cacheWriteTokens: row.billedWrites,
      cacheWriteSeparateBilling: row.billedWrites > 0,
      requestCount: row.requestCount,
      speedOutput: row.speedOutput,
      outputDurationMs: row.speedDurationMs,
      stream: row.speedSamples > 0,
      estimatedCostOverride: cost?.cost,
      currencyOverride: cost?.currency,
      pricing: widget.pricing.forModel(row.provider, row.modelName),
    );
  }

  void _resetWindow() {
    _end = _upper;
    _start = _preset == 0
        ? _lower
        : math.max(_lower, _end - _preset! * _minuteMs);
    _selected = null;
    _query = null;
  }

  void _setWindow(int start, int end) {
    final lower = _lower;
    final upper = _upper;
    final span = (end - start)
        .clamp(math.min(5 * _minuteMs, upper - lower), upper - lower)
        .toInt();
    _start = start.clamp(lower, upper - span).toInt();
    _end = _start + span;
    _preset = null;
    _selected = null;
    _query = null;
  }

  void _zoom(double factor, [double? anchor]) {
    final focal = anchor ?? (_end == _upper ? 1.0 : 0.5);
    final span = _end - _start;
    final nextSpan = (span * factor)
        .round()
        .clamp(5 * _minuteMs, math.max(5 * _minuteMs, _upper - _lower))
        .toInt();
    final start = _start + ((span - nextSpan) * focal).round();
    setState(() => _setWindow(start, start + nextSpan));
  }

  void _pan(int direction) {
    final offset = ((_end - _start) * 0.75 * direction).round();
    setState(() => _setWindow(_start + offset, _end + offset));
  }

  UsageTimelineData get _data => _cachedData ??= UsageTimelineData(
    records: _records,
    start: _start,
    end: _end,
    metric: _metric,
    targetBucketCount: _targetBucketCount,
    minimumBucketDuration: const Duration(seconds: 5),
  );

  Widget _buildInsights(BuildContext context) {
    final l10n = context.l10n;
    final colors = Theme.of(context).colorScheme;
    final inWindow = _insightRecords ??= _records.where((record) {
      final at = record.occurredAt.millisecondsSinceEpoch;
      return at >= _start && at < _end && !_hidden.contains(record.modelKey);
    }).toList();
    final currencies = _insightCurrencies ??=
        inWindow
            .map((record) => record.currency)
            .whereType<String>()
            .toSet()
            .toList()
          ..sort();
    final currency = currencies.contains(_currency)
        ? _currency
        : currencies.firstOrNull;
    if (_cachedSpend?.currency != currency) _cachedSpend = null;
    if (_cachedSavings?.currency != currency) _cachedSavings = null;
    final spend = _cachedSpend ??= UsageTimelineData(
      records: inWindow,
      start: _start,
      end: _end,
      metric: UsageTimelineMetric.spend,
      currency: currency,
      targetBucketCount: _targetBucketCount,
      minimumBucketDuration: const Duration(seconds: 5),
    );
    final rate = _cachedRate ??= UsageTimelineData(
      records: inWindow,
      start: _start,
      end: _end,
      metric: UsageTimelineMetric.cacheRate,
      targetBucketCount: _targetBucketCount,
      minimumBucketDuration: const Duration(seconds: 5),
    );
    final averageInput = _cachedAverageInput ??= UsageTimelineData(
      records: inWindow,
      start: _start,
      end: _end,
      metric: UsageTimelineMetric.averageInput,
      targetBucketCount: _targetBucketCount,
      minimumBucketDuration: const Duration(seconds: 5),
    );
    final savings = _cachedSavings ??= UsageTimelineData(
      records: inWindow,
      start: _start,
      end: _end,
      metric: UsageTimelineMetric.cacheSavings,
      currency: currency,
      targetBucketCount: _targetBucketCount,
      minimumBucketDuration: const Duration(seconds: 5),
    );
    final speedData = _cachedSpeed ??= UsageTimelineData(
      records: inWindow,
      start: _start,
      end: _end,
      metric: UsageTimelineMetric.speed,
      targetBucketCount: _targetBucketCount,
      minimumBucketDuration: const Duration(seconds: 5),
    );
    final keys = rate.series.map((series) => series.key);
    final hitRate = rate.cacheRateFor(keys);
    final speedKeys = speedData.series.map((series) => series.key);
    final avgSpeed = speedData.speedFor(speedKeys);
    final medianWait = _loaded!.medians['total'];
    Widget chart({
      required String title,
      required String summary,
      required String hint,
      required UsageTimelineData data,
      required Color accent,
      Widget? trailing,
    }) {
      return BentoSurfaceCard(
        key: ValueKey('usage-timeline-${data.metric.name}-card'),
        width: double.infinity,
        padding: const EdgeInsets.all(11),
        radius: 14,
        accent: accent,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: [
            Row(
              crossAxisAlignment: CrossAxisAlignment.start,
              children: [
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: [
                      Text(
                        title,
                        style: Theme.of(context).textTheme.labelMedium
                            ?.copyWith(
                              color: colors.onSurfaceVariant,
                              fontWeight: OperitFontWeight.bold,
                            ),
                      ),
                      const SizedBox(height: 2),
                      Text(
                        summary,
                        style: tabularTextStyle(
                          Theme.of(context).textTheme.titleMedium?.copyWith(
                            fontWeight: OperitFontWeight.bold,
                            letterSpacing: -0.3,
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
                ?trailing,
              ],
            ),
            const SizedBox(height: 2),
            Text(
              hint,
              style: tabularTextStyle(
                Theme.of(context).textTheme.labelSmall?.copyWith(
                  color: colors.onSurfaceVariant,
                ),
              ),
            ),
            const SizedBox(height: 6),
            _buildPlot(
              context,
              data,
              data.series,
              height: 165,
              plotKey: 'usage-timeline-${data.metric.name}-plot',
            ),
            AnimatedSwitcher(
              duration: const Duration(milliseconds: 160),
              child:
                  (_selected != null &&
                      _selectedPlot ==
                          'usage-timeline-${data.metric.name}-plot')
                  ? Container(
                      width: double.infinity,
                      margin: const EdgeInsets.only(top: 8),
                      padding: const EdgeInsets.symmetric(
                        horizontal: 10,
                        vertical: 8,
                      ),
                      decoration: BoxDecoration(
                        color: colors.surfaceContainerHighest.withValues(
                          alpha: 0.45,
                        ),
                        borderRadius: BorderRadius.circular(10),
                        border: Border.all(
                          color: colors.outlineVariant.withValues(alpha: 0.3),
                        ),
                      ),
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            '${_dateTime(math.max(_start, data.bucketStart + _selected! * data.bucketMs), seconds: data.bucketMs < _minuteMs)} — ${_dateTime(math.min(_end, data.bucketStart + (_selected! + 1) * data.bucketMs), seconds: data.bucketMs < _minuteMs)}',
                            key: ValueKey(
                              'usage-timeline-${data.metric.name}-detail',
                            ),
                            style: tabularTextStyle(
                              Theme.of(context).textTheme.labelSmall?.copyWith(
                                fontWeight: OperitFontWeight.bold,
                              ),
                            ),
                          ),
                          const SizedBox(height: 4),
                          Wrap(
                            spacing: 12,
                            runSpacing: 4,
                            children: [
                              for (final series in data.series)
                                Row(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    Container(
                                      width: 7,
                                      height: 7,
                                      decoration: BoxDecoration(
                                        shape: BoxShape.circle,
                                        color: _colorFor(series, colors),
                                      ),
                                    ),
                                    const SizedBox(width: 5),
                                    Text(
                                      '${series.label}  ${_measure(series.values[_selected!], data.metric, data.currency)}',
                                      style: tabularTextStyle(
                                        Theme.of(
                                          context,
                                        ).textTheme.bodySmall?.copyWith(
                                          color: _colorFor(series, colors),
                                          fontWeight: OperitFontWeight.bold,
                                        ),
                                      ),
                                    ),
                                  ],
                                ),
                            ],
                          ),
                        ],
                      ),
                    )
                  : const SizedBox.shrink(),
            ),
          ],
        ),
      );
    }

    final spending = chart(
      title: l10n.settingsDataTimelineSpend,
      summary: spend.amountByModel.isEmpty
          ? '—'
          : '${currency ?? ''} ${formatUsageMoney(spend.amount)}',
      hint: widget.pricingLoadFailed
          ? l10n.settingsDataTimelinePricesFailed
          : '${l10n.settingsDataTimelineSpendHint}${spend.unpricedRequests > 0 ? ' · ${l10n.settingsDataTimelineUnpriced(spend.unpricedRequests)}' : ''}',
      data: spend,
      accent: colors.primary,
      trailing: currencies.length < 2
          ? null
          : Container(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 2),
              decoration: BoxDecoration(
                color: colors.surfaceContainerHighest.withValues(alpha: 0.45),
                borderRadius: BorderRadius.circular(10),
                border: Border.all(
                  color: colors.outlineVariant.withValues(alpha: 0.32),
                ),
              ),
              child: DropdownButtonHideUnderline(
                child: DropdownButton<String>(
                  key: const ValueKey('usage-timeline-currency'),
                  value: currency,
                  isDense: true,
                  items: [
                    for (final code in currencies)
                      DropdownMenuItem(value: code, child: Text(code)),
                  ],
                  onChanged: (value) => setState(() {
                    _currency = value;
                    _cachedSpend = null;
                    _cachedSavings = null;
                  }),
                ),
              ),
            ),
    );
    final caching = chart(
      title: l10n.settingsDataTimelineCacheRate,
      summary: hitRate == null ? '—' : '${hitRate.toStringAsFixed(1)}%',
      hint: l10n.settingsDataTimelineCacheRateHint,
      data: rate,
      accent: colors.tertiary,
    );
    final requestSize = chart(
      title: l10n.settingsDataTimelineAverageInput,
      summary: averageInput.requestCount == 0
          ? '—'
          : l10n.settingsDataTimelineTokensPerRequest(
              _compact(
                averageInput.inputByModel.values.fold<int>(
                      0,
                      (sum, input) => sum + input,
                    ) /
                    averageInput.requestCount,
              ),
            ),
      hint: l10n.settingsDataTimelineAverageInputHint,
      data: averageInput,
      accent: colors.secondary,
    );
    final cacheSavings = chart(
      title: l10n.settingsDataTimelineCacheSavings,
      summary: savings.amountByModel.isEmpty
          ? '—'
          : '${currency ?? ''} ${formatUsageMoney(savings.amount)}',
      hint: widget.pricingLoadFailed
          ? l10n.settingsDataTimelinePricesFailed
          : '${l10n.settingsDataTimelineCacheSavingsHint}${savings.unpricedRequests > 0 ? ' · ${l10n.settingsDataTimelineUnknownSavings(savings.unpricedRequests)}' : ''}',
      data: savings,
      accent: const Color(0xFF10B981),
    );
    final speedCard = chart(
      title: l10n.settingsUsageTimelineSpeedTitle,
      summary: avgSpeed == null ? '—' : '${avgSpeed.toStringAsFixed(1)} tok/s',
      hint: avgSpeed == null && medianWait == null
          ? l10n.settingsUsageTimelineNoSpeedData
          : l10n.settingsUsageTimelineSpeedDetail(
              avgSpeed == null ? '—' : '${avgSpeed.toStringAsFixed(1)} tok/s',
              formatLatencyDuration(medianWait),
            ),
      data: speedData,
      accent: const Color(0xFF38BDF8),
    );
    return LayoutBuilder(
      builder: (context, constraints) {
        final wide = constraints.maxWidth >= 1000;
        final width = wide
            ? (constraints.maxWidth - 12) / 2
            : constraints.maxWidth;
        return Wrap(
          spacing: 10,
          runSpacing: 10,
          children: [
            SizedBox(width: width, child: spending),
            SizedBox(width: width, child: caching),
            SizedBox(width: width, child: requestSize),
            SizedBox(width: width, child: cacheSavings),
            SizedBox(width: constraints.maxWidth, child: speedCard),
          ],
        );
      },
    );
  }

  Widget _buildPlot(
    BuildContext context,
    UsageTimelineData data,
    List<UsageTimelineSeries> visible, {
    double height = 200,
    String plotKey = 'usage-timeline-plot',
  }) {
    return LayoutBuilder(
      builder: (context, constraints) {
        final l10n = context.l10n;
        final colors = Theme.of(context).colorScheme;
        final text = Theme.of(context).textTheme;
        final width = constraints.maxWidth;
        final bucketLabel = _bucketLabel(l10n, data);
        final plot = _plotRect(Size(width, height));

        /// Resolves selection using the window updated by preceding wheel events.
        void select(Offset position) {
          if (!plot.contains(position)) return;
          final index = _data.bucketAt((position.dx - plot.left) / plot.width);
          if (index != _selected || _selectedPlot != plotKey) {
            setState(() {
              _selected = index;
              _selectedPlot = plotKey;
            });
          }
        }

        return Semantics(
          label: '${_metricLabel(l10n, data.metric)}, $bucketLabel',
          child: Listener(
            onPointerSignal: (event) {
              if (plotKey == 'usage-timeline-plot' &&
                  event is PointerScrollEvent &&
                  event.scrollDelta.dy != 0 &&
                  plot.contains(event.localPosition)) {
                GestureBinding.instance.pointerSignalResolver.register(event, (
                  _,
                ) {
                  _zoom(
                    event.scrollDelta.dy > 0 ? 1.3 : 1 / 1.3,
                    ((event.localPosition.dx - plot.left) / plot.width).clamp(
                      0,
                      1,
                    ),
                  );
                });
              }
            },
            child: MouseRegion(
              cursor: SystemMouseCursors.precise,
              onHover: (event) => select(event.localPosition),
              onExit: (_) {
                if (_selectedPlot == plotKey) setState(() => _selected = null);
              },
              child: GestureDetector(
                key: ValueKey(plotKey),
                behavior: HitTestBehavior.opaque,
                onTapDown: (event) => select(event.localPosition),
                onLongPressMoveUpdate: (event) => select(event.localPosition),
                onScaleStart: (event) {
                  _gestureWindow = null;
                  _gestureStart = _start;
                  _gestureEnd = _end;
                  _gestureX = event.localFocalPoint.dx;
                },
                onScaleUpdate: (event) {
                  final oldSpan = _gestureEnd - _gestureStart;
                  final span = (oldSpan / event.scale.clamp(0.01, 100)).round();
                  final anchor = ((_gestureX - plot.left) / plot.width).clamp(
                    0,
                    1,
                  );
                  final shift =
                      (event.localFocalPoint.dx - _gestureX) /
                      plot.width *
                      span;
                  final start =
                      _gestureStart +
                      ((oldSpan - span) * anchor - shift).round();
                  _gestureWindow = (start, start + span);
                },
                onScaleEnd: (_) {
                  final window = _gestureWindow;
                  if (window != null)
                    setState(() => _setWindow(window.$1, window.$2));
                },
                child: SizedBox(
                  height: height,
                  width: double.infinity,
                  child: RepaintBoundary(
                    child: CustomPaint(
                      painter: _TimelinePainter(
                        data: data,
                        visible: visible,
                        colors: colors,
                        selected: _selected,
                        colorFor: (series) => _colorFor(series, colors),
                        textDirection: Directionality.of(context),
                        labelStyle: text.labelSmall!.copyWith(
                          color: colors.onSurfaceVariant,
                          fontSize: 10,
                        ),
                      ),
                      child: data.requestCount == 0 || visible.isEmpty
                          ? Center(
                              child: Container(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 14,
                                  vertical: 9,
                                ),
                                decoration: BoxDecoration(
                                  color: colors.surfaceContainerHigh.withValues(
                                    alpha: 0.9,
                                  ),
                                  borderRadius: BorderRadius.circular(12),
                                  border: Border.all(
                                    color: colors.outlineVariant.withValues(
                                      alpha: 0.35,
                                    ),
                                  ),
                                ),
                                child: Row(
                                  mainAxisSize: MainAxisSize.min,
                                  children: [
                                    Icon(
                                      Icons.show_chart_rounded,
                                      size: 16,
                                      color: colors.onSurfaceVariant,
                                    ),
                                    const SizedBox(width: 8),
                                    Flexible(
                                      child: Text(
                                        data.requestCount == 0
                                            ? l10n.settingsDataDetailedStatsNoDataInRange
                                            : visible.isEmpty &&
                                                  data.metric ==
                                                      UsageTimelineMetric
                                                          .spend &&
                                                  data.unpricedRequests > 0
                                            ? l10n.settingsDataTimelineNoPrices
                                            : l10n.settingsDataTimelineSelectModel,
                                        style: text.bodySmall?.copyWith(
                                          color: colors.onSurfaceVariant,
                                        ),
                                      ),
                                    ),
                                  ],
                                ),
                              ),
                            )
                          : null,
                    ),
                  ),
                ),
              ),
            ),
          ),
        );
      },
    );
  }

  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, constraints) {
      final contentWidth = constraints.maxWidth - 32;
      // Use the narrower companion plot to size the shared grid.
      final plotWidth = contentWidth >= 1000
          ? (contentWidth - 12) / 2 - 24 - 56
          : contentWidth - 24 - 56;
      final target = (plotWidth / 8).floor().clamp(24, 160);
      if (target != _targetBucketCount) {
        _targetBucketCount = target;
        _selected = null;
        _query = null;
      }
      final interval = UsageTimelineData.intervalFor(
        _start,
        _end,
        target,
        const Duration(seconds: 5),
      );
      return FutureBuilder<core.UsageReport>(
        future: _query ??= widget.loadWindow(
          _start,
          _end,
          interval,
          _hidden.toList(),
        ),
        builder: (context, result) {
          if (result.hasError) return Text('${result.error}');
          if (!result.hasData)
            return const Center(child: CircularProgressIndicator());
          _applyWindow(result.requireData);
          return _buildContent(context);
        },
      );
    },
  );

  Widget _buildContent(BuildContext context) {
    final l10n = context.l10n;
    final colors = Theme.of(context).colorScheme;
    final text = Theme.of(context).textTheme;
    final data = _data;
    final visible = data.series
        .where((series) => !_hidden.contains(series.key))
        .toList();
    final total = visible.fold<num>(0, (sum, series) => sum + series.total);
    final bucketLabel = _bucketLabel(l10n, data);
    final presetControl = BentoSegmentedControl<int?>(
      compact: true,
      selected: _preset,
      onSelected: (minutes) {
        if (minutes == null) return;
        setState(() {
          _preset = minutes;
          _resetWindow();
        });
      },
      options: [
        for (final minutes in _presets)
          BentoSegmentedOption<int?>(
            value: minutes,
            itemKey: ValueKey('usage-timeline-preset-$minutes'),
            label: minutes == 0
                ? l10n.settingsDataDetailedStatsRangeAll
                : minutes == 10080
                ? l10n.settingsDataDetailedStatsRangeLast7Days
                : l10n.settingsDataTimelineHours(minutes ~/ 60),
          ),
      ],
    );

    return BentoSurfaceCard(
      width: double.infinity,
      padding: const EdgeInsets.all(12),
      radius: 14,
      accent: colors.primary,
      hoverable: false,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          LayoutBuilder(
            builder: (context, constraints) {
              final wideHeader = constraints.maxWidth >= 760;
              final titleBlock = Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    l10n.settingsDataTimelineTitle,
                    style: text.titleSmall?.copyWith(
                      fontWeight: OperitFontWeight.bold,
                    ),
                  ),
                  const SizedBox(height: 2),
                  Text(
                    l10n.settingsDataTimelineHint,
                    style: text.labelSmall?.copyWith(
                      color: colors.onSurfaceVariant,
                    ),
                  ),
                ],
              );
              if (wideHeader) {
                return Row(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  children: [
                    Expanded(child: titleBlock),
                    const SizedBox(width: 10),
                    presetControl,
                  ],
                );
              }
              return Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  titleBlock,
                  const SizedBox(height: 8),
                  presetControl,
                ],
              );
            },
          ),
          const SizedBox(height: 10),
          Wrap(
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: 8,
            runSpacing: 6,
            children: [
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 1),
                decoration: BoxDecoration(
                  color: colors.surfaceContainerHighest.withValues(alpha: 0.45),
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(
                    color: colors.outlineVariant.withValues(alpha: 0.32),
                  ),
                ),
                child: DropdownButtonHideUnderline(
                  child: DropdownButton<UsageTimelineMetric>(
                    key: const ValueKey('usage-timeline-metric'),
                    value: _metric,
                    isDense: true,
                    style: text.labelMedium,
                    items: [
                      for (final metric in UsageTimelineMetric.values.where(
                        (metric) =>
                            !metric.isMoney &&
                            metric != UsageTimelineMetric.averageInput &&
                            metric != UsageTimelineMetric.cacheRate &&
                            metric != UsageTimelineMetric.speed,
                      ))
                        DropdownMenuItem(
                          value: metric,
                          child: Text(_metricLabel(l10n, metric)),
                        ),
                    ],
                    onChanged: (metric) {
                      if (metric == null) return;
                      setState(() {
                        _metric = metric;
                        _cachedData = null;
                      });
                    },
                  ),
                ),
              ),
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                decoration: BoxDecoration(
                  color: colors.primary.withValues(alpha: 0.10),
                  borderRadius: BorderRadius.circular(8),
                  border: Border.all(
                    color: colors.primary.withValues(alpha: 0.24),
                  ),
                ),
                child: Text(
                  '${_number(total)} · $bucketLabel',
                  style: tabularTextStyle(
                    text.labelSmall?.copyWith(
                      color: colors.primary,
                      fontWeight: OperitFontWeight.bold,
                    ),
                  ),
                ),
              ),
              Text(
                '${_dateTime(_start, seconds: data.bucketMs < _minuteMs)} — ${_dateTime(_end, seconds: data.bucketMs < _minuteMs)}',
                style: tabularTextStyle(
                  text.labelSmall?.copyWith(color: colors.onSurfaceVariant),
                ),
              ),
            ],
          ),
          const SizedBox(height: 8),
          _buildPlot(context, data, visible),
          const SizedBox(height: 4),
          Wrap(
            crossAxisAlignment: WrapCrossAlignment.center,
            spacing: 6,
            runSpacing: 6,
            children: [
              Container(
                padding: const EdgeInsets.symmetric(horizontal: 4, vertical: 2),
                decoration: BoxDecoration(
                  color: colors.surfaceContainerHighest.withValues(alpha: 0.36),
                  borderRadius: BorderRadius.circular(9),
                  border: Border.all(
                    color: colors.outlineVariant.withValues(alpha: 0.25),
                  ),
                ),
                child: IconButtonTheme(
                  data: const IconButtonThemeData(
                    style: ButtonStyle(
                      visualDensity: VisualDensity.compact,
                      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                      minimumSize: WidgetStatePropertyAll(Size(28, 28)),
                      fixedSize: WidgetStatePropertyAll(Size(28, 28)),
                      padding: WidgetStatePropertyAll(EdgeInsets.zero),
                    ),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      IconButton(
                        tooltip: l10n.settingsDataTimelineEarlier,
                        onPressed: _start <= _lower ? null : () => _pan(-1),
                        icon: const Icon(Icons.chevron_left, size: 16),
                      ),
                      IconButton(
                        tooltip: l10n.zoomIn,
                        onPressed: _end - _start <= 5 * _minuteMs
                            ? null
                            : () => _zoom(0.5),
                        icon: const Icon(Icons.zoom_in, size: 16),
                      ),
                      IconButton(
                        tooltip: l10n.zoomOut,
                        onPressed: _end - _start >= _upper - _lower
                            ? null
                            : () => _zoom(2),
                        icon: const Icon(Icons.zoom_out, size: 16),
                      ),
                      IconButton(
                        tooltip: l10n.settingsDataTimelineLater,
                        onPressed: _end >= _upper ? null : () => _pan(1),
                        icon: const Icon(Icons.chevron_right, size: 16),
                      ),
                    ],
                  ),
                ),
              ),
              BentoInteractivePill(
                compact: true,
                icon: Icons.update,
                label: l10n.settingsDataTimelineRecent,
                onTap: () => setState(() {
                  _preset = 180;
                  _resetWindow();
                }),
              ),
            ],
          ),
          Semantics(
            label: l10n.settingsDataTimelineRange,
            child: StatefulBuilder(
              builder: (context, updateSlider) {
                final lower = _lower;
                final span = _upper - lower;
                final values =
                    _rangePreview ??
                    RangeValues(
                      ((_start - lower) / span).clamp(0, 1),
                      ((_end - lower) / span).clamp(0, 1),
                    );

                /// Maps a slider position to the shared timeline bounds.
                int timeAt(double fraction) =>
                    lower + (fraction * span).round();

                final seconds = data.bucketMs < _minuteMs;
                return RangeSlider(
                  values: values,
                  labels: RangeLabels(
                    _dateTime(timeAt(values.start), seconds: seconds),
                    _dateTime(timeAt(values.end), seconds: seconds),
                  ),
                  // Keep the six chart aggregates intact while moving a thumb.
                  onChanged: (next) => updateSlider(() => _rangePreview = next),
                  onChangeEnd: (next) => setState(() {
                    _rangePreview = null;
                    _setWindow(timeAt(next.start), timeAt(next.end));
                  }),
                );
              },
            ),
          ),
          AnimatedSwitcher(
            duration: const Duration(milliseconds: 160),
            child: (_selected != null && _selectedPlot == 'usage-timeline-plot')
                ? Container(
                    key: const ValueKey('usage-timeline-detail'),
                    width: double.infinity,
                    padding: const EdgeInsets.all(12),
                    margin: const EdgeInsets.only(bottom: 12),
                    decoration: BoxDecoration(
                      color: colors.surfaceContainerHigh.withValues(
                        alpha: 0.72,
                      ),
                      borderRadius: BorderRadius.circular(12),
                      border: Border.all(
                        color: colors.outlineVariant.withValues(alpha: 0.35),
                      ),
                    ),
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: [
                        Text(
                          '${_dateTime(math.max(_start, data.bucketStart + _selected! * data.bucketMs), seconds: data.bucketMs < _minuteMs)} — ${_dateTime(math.min(_end, data.bucketStart + (_selected! + 1) * data.bucketMs), seconds: data.bucketMs < _minuteMs)}',
                          style: tabularTextStyle(
                            text.labelMedium?.copyWith(
                              fontWeight: OperitFontWeight.bold,
                            ),
                          ),
                        ),
                        const SizedBox(height: 6),
                        Wrap(
                          spacing: 14,
                          runSpacing: 4,
                          children: [
                            for (final series in visible)
                              Row(
                                mainAxisSize: MainAxisSize.min,
                                children: [
                                  Container(
                                    width: 7,
                                    height: 7,
                                    decoration: BoxDecoration(
                                      shape: BoxShape.circle,
                                      color: _colorFor(series, colors),
                                    ),
                                  ),
                                  const SizedBox(width: 6),
                                  Text(
                                    '${series.label}  ${_measure(series.values[_selected!], data.metric, data.currency)}',
                                    style: tabularTextStyle(
                                      text.bodySmall?.copyWith(
                                        color: _colorFor(series, colors),
                                        fontWeight: OperitFontWeight.bold,
                                      ),
                                    ),
                                  ),
                                ],
                              ),
                          ],
                        ),
                      ],
                    ),
                  )
                : const SizedBox.shrink(),
          ),
          Wrap(
            spacing: 6,
            runSpacing: 6,
            children: [
              for (var index = 0; index < data.series.length; index++)
                _buildSeriesTogglePill(context, data.series[index], colors),
            ],
          ),
          const SizedBox(height: 12),
          _buildInsights(context),
        ],
      ),
    );
  }

  Widget _buildSeriesTogglePill(
    BuildContext context,
    UsageTimelineSeries series,
    ColorScheme colors,
  ) {
    final text = Theme.of(context).textTheme;
    final selected = !_hidden.contains(series.key);
    final color = _colorFor(series, colors);
    return FilterChip(
      visualDensity: VisualDensity.compact,
      materialTapTargetSize: MaterialTapTargetSize.shrinkWrap,
      padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 1),
      labelPadding: const EdgeInsets.symmetric(horizontal: 4),
      avatar: Container(
        width: 7,
        height: 7,
        decoration: BoxDecoration(
          shape: BoxShape.circle,
          color: selected
              ? color
              : colors.onSurfaceVariant.withValues(alpha: 0.45),
        ),
      ),
      label: Text(
        '${series.label} · ${_number(series.total)}',
        style: tabularTextStyle(
          text.labelSmall?.copyWith(
            color: selected ? colors.onSurface : colors.onSurfaceVariant,
            fontWeight: selected
                ? OperitFontWeight.bold
                : OperitFontWeight.medium,
          ),
        ),
      ),
      showCheckmark: false,
      selected: selected,
      selectedColor: color.withValues(alpha: 0.14),
      backgroundColor: colors.surfaceContainerHighest.withValues(alpha: 0.35),
      side: BorderSide(
        color: selected
            ? color.withValues(alpha: 0.42)
            : colors.outlineVariant.withValues(alpha: 0.25),
      ),
      shape: RoundedRectangleBorder(borderRadius: BorderRadius.circular(8)),
      onSelected: (next) => setState(() {
        _query = null;
        if (next) {
          _hidden.remove(series.key);
        } else {
          _hidden.add(series.key);
        }
      }),
    );
  }
}

Rect _plotRect(Size size) =>
    Rect.fromLTRB(44, 12, size.width - 12, size.height - 38);

class _TimelinePainter extends CustomPainter {
  const _TimelinePainter({
    required this.data,
    required this.visible,
    required this.colors,
    required this.selected,
    required this.colorFor,
    required this.textDirection,
    required this.labelStyle,
  });

  final UsageTimelineData data;
  final List<UsageTimelineSeries> visible;
  final ColorScheme colors;
  final int? selected;
  final Color Function(UsageTimelineSeries) colorFor;
  final TextDirection textDirection;
  final TextStyle labelStyle;

  @override
  void paint(Canvas canvas, Size size) {
    final plot = _plotRect(size);
    var peak = 0.0;
    var low = 0.0;
    for (final series in visible) {
      for (final value in series.values) {
        if (value != null) {
          peak = math.max(peak, value.toDouble());
          low = math.min(low, value.toDouble());
        }
      }
    }
    final rate = data.metric == UsageTimelineMetric.cacheRate;
    final money = data.metric.isMoney;
    if (peak == 0 && low == 0) peak = money ? 0.001 : 1;
    final targetStep = rate
        ? 25.0
        : math.max(money ? 0.000001 : 1.0, (peak - low) / 4);
    final magnitude = math
        .pow(10, (math.log(targetStep) / math.ln10).floor())
        .toDouble();
    final step = rate
        ? 25.0
        : const [
                1,
                2,
                5,
                10,
              ].firstWhere((value) => value * magnitude >= targetStep) *
              magnitude;
    final minY = rate ? 0.0 : (low / step).floor() * step;
    final maxY = rate ? 100.0 : (peak / step).ceil() * step;
    final gridSteps = ((maxY - minY) / step).round();
    double yAt(num value) =>
        plot.bottom - (value - minY) / (maxY - minY) * plot.height;
    final grid = Paint()
      ..color = colors.outlineVariant.withValues(alpha: 0.28)
      ..strokeWidth = 0.8;
    final style = labelStyle.copyWith(
      fontFeatures: const [FontFeature.tabularFigures()],
    );
    for (var i = 0; i <= gridSteps; i++) {
      final y = plot.bottom - plot.height * i / gridSteps;
      if (i == 0) {
        canvas.drawLine(Offset(plot.left, y), Offset(plot.right, y), grid);
      } else {
        _drawDashedHorizontalLine(canvas, plot.left, plot.right, y, grid);
      }
      _text(
        canvas,
        rate
            ? '${(i * 25)}%'
            : money
            ? _moneyAxis(minY + step * i)
            : _compact(minY + step * i),
        Offset(0, y - 6),
        38,
        style,
        TextAlign.right,
      );
    }
    final tickCount = size.width < 500 ? 3 : 5;
    for (var i = 0; i < tickCount; i++) {
      final fraction = i / (tickCount - 1);
      final at = data.start + ((data.end - data.start) * fraction).round();
      final date = DateTime.fromMillisecondsSinceEpoch(at);
      final label =
          data.end - data.start > const Duration(days: 2).inMilliseconds
          ? '${date.month}/${date.day}\n${_time(date)}'
          : data.end - data.start > const Duration(hours: 12).inMilliseconds
          ? '${date.month}/${date.day} ${_time(date)}'
          : _time(date, seconds: data.bucketMs < _minuteMs);
      final width = math.min(90.0, plot.width / tickCount);
      final x = (plot.left + plot.width * fraction - width / 2).clamp(
        plot.left,
        plot.right - width,
      );
      _text(
        canvas,
        label,
        Offset(x, plot.bottom + 10),
        width,
        style,
        i == 0
            ? TextAlign.left
            : i == tickCount - 1
            ? TextAlign.right
            : TextAlign.center,
      );
    }
    double xAt(int bucket) {
      final bucketStart = data.bucketStart + bucket * data.bucketMs;
      final left = math.max(data.start, bucketStart);
      final right = math.min(data.end, bucketStart + data.bucketMs);
      return plot.left +
          (((left + right) / 2 - data.start) / (data.end - data.start)) *
              plot.width;
    }

    canvas.save();
    canvas.clipRect(plot.inflate(1));
    final isDark = colors.brightness == Brightness.dark;
    for (final series in visible) {
      final points = [
        for (var index = 0; index < series.values.length; index++)
          series.values[index] == null
              ? null
              : Offset(xAt(index), yAt(series.values[index]!)),
      ];
      final color = colorFor(series);
      final strokePath = Path();
      var segStart = -1;
      for (var index = 0; index <= points.length; index++) {
        final hasPoint = index < points.length && points[index] != null;
        if (hasPoint && segStart == -1) {
          segStart = index;
        } else if (!hasPoint && segStart != -1) {
          if (index - segStart >= 2) {
            final segment = points.sublist(segStart, index);
            final curve = buildUsageTimelineCurve(segment);
            strokePath.addPath(curve, Offset.zero);
            final fillPath = curve
              ..lineTo(segment.last!.dx, plot.bottom)
              ..lineTo(segment.first!.dx, plot.bottom)
              ..close();
            canvas.drawPath(
              fillPath,
              Paint()
                ..shader = LinearGradient(
                  begin: Alignment.topCenter,
                  end: Alignment.bottomCenter,
                  colors: [
                    color.withValues(alpha: isDark ? 0.22 : 0.16),
                    color.withValues(alpha: 0.0),
                  ],
                ).createShader(plot),
            );
          }
          segStart = -1;
        }
      }
      canvas.drawPath(
        strokePath,
        Paint()
          ..color = color
          ..style = PaintingStyle.stroke
          ..strokeWidth = 2.2
          ..strokeCap = StrokeCap.round
          ..strokeJoin = StrokeJoin.round,
      );
      final spacing = data.bucketMs / (data.end - data.start) * plot.width;
      for (var index = 0; index < points.length; index++) {
        final point = points[index];
        if (point == null) continue;
        final isolated =
            (index == 0 || points[index - 1] == null) &&
            (index == points.length - 1 || points[index + 1] == null);
        if (isolated ||
            (spacing >= 18 && (series.values[index] != 0 || rate))) {
          canvas.drawCircle(
            point,
            3.5,
            Paint()..color = color.withValues(alpha: 0.2),
          );
          canvas.drawCircle(point, 2.0, Paint()..color = color);
        }
      }
    }
    if (selected != null) {
      final x = xAt(selected!).clamp(plot.left, plot.right);
      _drawDashedVerticalLine(
        canvas,
        x,
        plot.top,
        plot.bottom,
        Paint()
          ..color = colors.primary.withValues(alpha: 0.55)
          ..strokeWidth = 1.1,
      );
      for (final series in visible) {
        if (series.values[selected!] == null) continue;
        final color = colorFor(series);
        final point = Offset(x, yAt(series.values[selected!]!));
        canvas.drawCircle(
          point,
          8,
          Paint()..color = color.withValues(alpha: 0.22),
        );
        canvas.drawCircle(point, 4.6, Paint()..color = colors.surface);
        canvas.drawCircle(point, 3.2, Paint()..color = color);
      }
    }
    canvas.restore();
  }

  void _drawDashedHorizontalLine(
    Canvas canvas,
    double startX,
    double endX,
    double y,
    Paint paint,
  ) {
    const dash = 4.0;
    const gap = 4.0;
    for (var x = startX; x < endX; x += dash + gap) {
      canvas.drawLine(Offset(x, y), Offset(math.min(x + dash, endX), y), paint);
    }
  }

  void _drawDashedVerticalLine(
    Canvas canvas,
    double x,
    double startY,
    double endY,
    Paint paint,
  ) {
    const dash = 4.0;
    const gap = 3.0;
    for (var y = startY; y < endY; y += dash + gap) {
      canvas.drawLine(Offset(x, y), Offset(x, math.min(y + dash, endY)), paint);
    }
  }

  void _text(
    Canvas canvas,
    String text,
    Offset at,
    double width,
    TextStyle style,
    TextAlign align,
  ) {
    final painter = TextPainter(
      text: TextSpan(text: text, style: style),
      textDirection: textDirection,
      textAlign: align,
    )..layout(minWidth: width, maxWidth: width);
    painter.paint(canvas, at);
  }

  @override
  bool shouldRepaint(covariant _TimelinePainter oldDelegate) =>
      oldDelegate.data != data ||
      oldDelegate.selected != selected ||
      oldDelegate.colors != colors ||
      oldDelegate.labelStyle != labelStyle ||
      oldDelegate.textDirection != textDirection ||
      !listEquals(oldDelegate.visible, visible);
}

Color _seriesColor(int index, ColorScheme colors) {
  const hues = [210.0, 28.0, 155.0, 285.0, 350.0, 185.0, 70.0];
  final hue = (hues[index % hues.length] + (index ~/ hues.length) * 17) % 360;
  return HSLColor.fromAHSL(
    1,
    hue,
    0.68,
    colors.brightness == Brightness.dark ? 0.68 : 0.38,
  ).toColor();
}

String _metricLabel(AppLocalizations l10n, UsageTimelineMetric metric) =>
    switch (metric) {
      UsageTimelineMetric.tokens => l10n.settingsDataDetailedStatsTotalTokens,
      UsageTimelineMetric.input => l10n.settingsDataInputTokens,
      UsageTimelineMetric.output => l10n.settingsDataOutputTokens,
      UsageTimelineMetric.cached => l10n.settingsDataDetailedStatsCachedInput,
      UsageTimelineMetric.requests =>
        l10n.settingsDataDetailedStatsRequestsSeries,
      UsageTimelineMetric.spend => l10n.settingsDataTimelineSpend,
      UsageTimelineMetric.cacheRate => l10n.settingsDataTimelineCacheRate,
      UsageTimelineMetric.averageInput => l10n.settingsDataTimelineAverageInput,
      UsageTimelineMetric.cacheSavings => l10n.settingsDataTimelineCacheSavings,
      UsageTimelineMetric.speed => l10n.settingsUsageTimelineSpeedTitle,
    };

String _bucketLabel(AppLocalizations l10n, UsageTimelineData data) =>
    data.bucketMs < _minuteMs
    ? l10n.settingsDataTimelineSecondsBucket(data.bucketMs ~/ 1000)
    : l10n.settingsDataTimelineBucket(data.bucketMinutes);

String _time(DateTime date, {bool seconds = false}) =>
    '${date.hour.toString().padLeft(2, '0')}:${date.minute.toString().padLeft(2, '0')}${seconds ? ':${date.second.toString().padLeft(2, '0')}' : ''}';
String _dateTime(int ms, {bool seconds = false}) {
  final date = DateTime.fromMillisecondsSinceEpoch(ms);
  return '${date.year}/${date.month}/${date.day} ${_time(date, seconds: seconds)}';
}

String _number(num value) => value.toString().replaceAllMapped(
  RegExp(r'(\d)(?=(\d{3})+(?!\d))'),
  (match) => '${match[1]},',
);
String _compact(double value) => value >= 1000000
    ? '${(value / 1000000).toStringAsFixed(1)}M'
    : value >= 1000
    ? '${(value / 1000).toStringAsFixed(1)}k'
    : value.toStringAsFixed(
        value < 4 && value != value.roundToDouble() ? 1 : 0,
      );

String _measure(num? value, UsageTimelineMetric metric, String? currency) {
  if (value == null) return '—';
  if (metric == UsageTimelineMetric.cacheRate) {
    return '${value.toStringAsFixed(1)}%';
  }
  if (metric.isMoney) {
    return '${currency ?? ''} ${formatUsageMoney(value, detailed: true)}';
  }
  if (metric == UsageTimelineMetric.averageInput) {
    return value.toStringAsFixed(1);
  }
  if (metric == UsageTimelineMetric.speed) {
    return '${value.toStringAsFixed(1)} tok/s';
  }
  return _number(value);
}

String _moneyAxis(double value) => value == 0
    ? '0'
    : value.abs() >= 1
    ? value.toStringAsFixed(2)
    : value.abs() >= 0.01
    ? value.toStringAsFixed(3)
    : value.abs() >= 0.001
    ? value.toStringAsFixed(4)
    : value.toStringAsExponential(1);
