import 'dart:typed_data';

import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/gestures.dart';
import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/semantics.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/data/UsageBentoComponents.dart';
import 'package:operit2/ui/features/settings/data/UsageQuotaCenterSection.dart';
import 'package:operit2/ui/features/settings/data/UsageStatisticsDetailScreen.dart';
import 'package:operit2/ui/main/TopBarController.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:operit_ui/operit_ui.dart';

void main() {
  setUpAll(ClientLogger.initialize);
  testWidgets('keeps one shell header and readable metrics on narrow screens', (
    tester,
  ) async {
    await _pumpDashboard(
      tester,
      bridge: _UsageStatisticsBridge(),
      size: const Size(320, 800),
      textScaler: const TextScaler.linear(1.35),
    );
    expect(find.byType(ThemeTopBarChrome), findsOneWidget);
    expect(find.byType(AppBar), findsNothing);
    expect(find.byTooltip('Refresh'), findsNothing);
    expect(find.byTooltip('Reset statistics'), findsNothing);
    final requests = find.byKey(const ValueKey('usage-kpi-requests'));
    final label = find.descendant(
      of: requests,
      matching: find.text('Total requests'),
    );
    expect(
      tester.renderObject<RenderParagraph>(label).didExceedMaxLines,
      isFalse,
    );
    final tokens = find.byKey(const ValueKey('usage-kpi-tokens'));
    expect(
      tester.getTopLeft(requests).dy,
      greaterThan(tester.getBottomLeft(tokens).dy),
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'keeps report text out of the large list item semantics',
    (tester) async {
      await _pumpDashboard(
        tester,
        bridge: _UsageStatisticsBridge(),
        size: const Size(390, 844),
      );
      final metricKeys = [
        'usage-kpi-tokens',
        'usage-kpi-requests',
        'usage-kpi-speed',
        'usage-kpi-spend',
      ];
      final geometryKeys = [...metricKeys, 'usage-heatmap-calendar'];
      final rects = {
        for (final key in geometryKeys)
          key: tester.getRect(find.byKey(ValueKey(key))),
      };
      final semantics = tester.ensureSemantics();
      addTearDown(semantics.dispose);
      await tester.pump();
      for (final key in geometryKeys) {
        expect(tester.getRect(find.byKey(ValueKey(key))), rects[key]);
      }

      final l10n = AppLocalizations.of(
        tester.element(find.byType(UsageStatisticsDetailScreen)),
      )!;
      final titles = [
        l10n.settingsDataDetailedStatsTotalTokens,
        l10n.settingsDataDetailedStatsTotalRequests,
        l10n.settingsUsageKpiThroughput,
        l10n.settingsUsageColSpend,
        l10n.settingsDataDetailedStatsHeatmapTitle,
        l10n.settingsDataTimelineTitle,
      ];

      final owner = tester
          .renderObject(find.byType(UsageStatisticsDetailScreen))
          .owner!
          .semanticsOwner!;

      // Check assembled labels, not just the Semantics widgets' properties.
      void expectNoCrossModuleLabel() {
        void visit(SemanticsNode node) {
          final label = node.getSemanticsData().label;
          expect(
            titles.where(label.contains).length,
            lessThanOrEqualTo(1),
            reason: 'One focus must not announce unrelated report modules: $label',
          );
          node.visitChildren((child) {
            visit(child);
            return true;
          });
        }
        visit(owner.rootSemanticsNode!);
        final content = tester.getSemantics(
          find.byKey(const ValueKey('usage-report-content-semantics')),
        );
        expect(content.getSemanticsData().label, isEmpty);
        expect(content.getSemanticsData().hasAction(SemanticsAction.tap), isFalse);
      }

      final analytics = find.byKey(const ValueKey('usage-tab-analytics'));
      final quotas = find.byKey(const ValueKey('usage-tab-quotas'));
      expect(
        tester.getSemantics(analytics),
        isSemantics(isButton: true, isSelected: true, hasTapAction: true),
      );
      expect(
        tester.getSemantics(quotas),
        isSemantics(isButton: true, isSelected: false, hasTapAction: true),
      );
      await tester.tap(quotas);
      await tester.pumpAndSettle();
      expect(tester.getSemantics(quotas), isSemantics(isSelected: true));
      expect(find.byType(UsageQuotaCenterSection), findsOneWidget);
      await tester.tap(analytics);
      await tester.pumpAndSettle();
      expect(tester.getSemantics(analytics), isSemantics(isSelected: true));
      expectNoCrossModuleLabel();

      final ids = <int>{};
      for (final key in metricKeys) {
        final card = find.byKey(ValueKey(key));
        await tester.ensureVisible(card);
        await tester.pumpAndSettle();
        final node = tester.getSemantics(card);
        expect(ids.add(node.id), isTrue);
        final label = node.getSemanticsData().label;
        final texts = tester.widgetList<Text>(
          find.descendant(of: card, matching: find.byType(Text)),
        );
        for (final text in texts) {
          if (text.data != null) expect(label, contains(text.data!));
        }
        expect(node.rect.size, tester.getSize(card));
        expectNoCrossModuleLabel();
      }

      final requests = find.byKey(const ValueKey('usage-heatmap-metric-requests'));
      await tester.ensureVisible(requests);
      await tester.pumpAndSettle();
      expectNoCrossModuleLabel();
      final requestNode = tester.getSemantics(requests);
      expect(
        requestNode,
        isSemantics(isButton: true, isSelected: false, hasTapAction: true),
      );
      owner.performAction(requestNode.id, SemanticsAction.tap);
      await tester.pumpAndSettle();
      expect(tester.getSemantics(requests), isSemantics(isSelected: true));

      expect(tester.takeException(), isNull);
    },
    semanticsEnabled: false,
  );

  testWidgets('spend KPI distinguishes complete, partial and unknown pricing', (
    tester,
  ) async {
    final priced = {
      ..._UsageStatisticsBridge._records.first,
      'estimatedCost': 0.41,
      'currency': 'USD',
      'reasoningTokens': 1200,
    };
    final unpriced = {
      ..._UsageStatisticsBridge._records.first,
      'id': 'astra',
      'providerModel': 'OPENAI_RESPONSES/gpt-6.3-astra',
      'provider': 'OPENAI_RESPONSES',
      'modelName': 'gpt-6.3-astra',
      'inputTokens': 58000000,
      'cachedInputTokens': 57000000,
      'reasoningTokens': 1200,
    };
    for (final scenario in [
      (records: [priced], label: 'Est. Cost', value: r'$0.41', coverage: 1.0),
      (
        records: [priced, unpriced],
        label: 'Estimated subtotal',
        value: r'$0.41',
        coverage: 0.5,
      ),
      (records: [unpriced], label: 'Est. Cost', value: '—', coverage: 0.0),
    ]) {
      await tester.pumpWidget(const SizedBox.shrink());
      await _pumpDashboard(
        tester,
        bridge: _UsageStatisticsBridge(
          includeDefaultRecords: false,
          extraRecords: scenario.records,
        ),
        size: const Size(1440, 1200),
      );
      final spend = find.byKey(const ValueKey('usage-kpi-spend'));
      expect(
        find.descendant(of: spend, matching: find.text(scenario.label)),
        findsOneWidget,
      );
      expect(
        find.descendant(of: spend, matching: find.text(scenario.value)),
        findsOneWidget,
      );
      final progress = tester.widget<BentoAnimatedProgressBar>(
        find.descendant(
          of: spend,
          matching: find.byType(BentoAnimatedProgressBar),
        ),
      );
      expect(progress.value, scenario.coverage);
      if (scenario.coverage == 0.5) {
        expect(
          find.descendant(
            of: spend,
            matching: find.text(
              '1/2 requests priced · 1 requests have unknown cost',
            ),
          ),
          findsOneWidget,
        );
      } else if (scenario.coverage == 0) {
        expect(
          find.descendant(
            of: spend,
            matching: find.text('No model pricing matched'),
          ),
          findsOneWidget,
        );
      }
      expect(tester.takeException(), isNull);
    }
  });

  testWidgets('exports CSV through the shared file save service', (
    tester,
  ) async {
    final originalSelector = FileSelectorPlatform.instance;
    addTearDown(() => FileSelectorPlatform.instance = originalSelector);
    final selector = _UsageExportFileSelector();
    FileSelectorPlatform.instance = selector;

    await _pumpDashboard(
      tester,
      bridge: _UsageStatisticsBridge(),
      size: const Size(390, 844),
    );
    await tester.tap(find.byKey(const ValueKey('usage-export-menu')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Export CSV table'));
    await tester.pumpAndSettle();

    expect(selector.calls, 1);
    expect(selector.name, 'token-usage-report.csv');
    expect(selector.mimeType, 'text/csv');
    expect(selector.extensions, ['csv']);
    expect(selector.content, contains('id,createdAtMs,provider,providerId'));
    expect(
      selector.content,
      contains(
        ',"OpenAI","p-openai","gpt-5","CHAT","CHAT_RESPONSE","COMPLETED",true,165000,45000',
      ),
    );
    expect(
      find.text('Saved to /exports/token-usage-report.csv'),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
    await tester.pump(const Duration(seconds: 5));
    await tester.pumpAndSettle();
  });

  testWidgets(
    'keeps timeline visible during repeated desktop wheel scrolling',
    (tester) async {
      await _pumpDashboard(
        tester,
        bridge: _UsageStatisticsBridge(),
        size: const Size(1920, 1017),
      );
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: const Offset(100, 100));
      addTearDown(mouse.removePointer);
      final plot = find.byKey(const ValueKey('usage-timeline-plot'));
      for (var i = 0; i < 30; i++) {
        final position = tester.getTopRight(plot) + const Offset(-20, 100);
        await mouse.moveTo(position);
        await tester.pumpAndSettle();
        await tester.sendEventToBinding(
          PointerScrollEvent(
            position: position,
            scrollDelta: Offset(0, i < 15 ? -120 : 120),
          ),
        );
        await mouse.moveTo(position + const Offset(-1, 0));
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
        expect(find.byType(ErrorWidget), findsNothing);
      }
    },
  );

  testWidgets('companion charts pass wheel scrolling to the report', (
    tester,
  ) async {
    await _pumpDashboard(
      tester,
      bridge: _UsageStatisticsBridge(),
      size: const Size(1440, 1000),
    );
    final plot = find.byKey(const ValueKey('usage-timeline-spend-plot'));
    await tester.ensureVisible(plot);
    await tester.pumpAndSettle();
    final before = _plotData(tester);
    final position = tester.getCenter(plot);
    await tester.sendEventToBinding(
      PointerScrollEvent(position: position, scrollDelta: const Offset(0, 100)),
    );
    await tester.pumpAndSettle();
    expect(tester.getCenter(plot).dy, lessThan(position.dy));
    expect(_plotData(tester).start, before.start);
    expect(_plotData(tester).end, before.end);
  });

  testWidgets('previews range changes and updates plots on release', (
    tester,
  ) async {
    await _pumpDashboard(
      tester,
      bridge: _UsageStatisticsBridge(),
      size: const Size(1440, 1000),
    );
    final slider = find.byType(RangeSlider);
    final before = _plotData(tester);
    const next = RangeValues(0.25, 0.75);
    tester.widget<RangeSlider>(slider).onChanged!(next);
    await tester.pump();
    expect(tester.widget<RangeSlider>(slider).values, next);
    expect(_plotData(tester), same(before));
    tester.widget<RangeSlider>(slider).onChangeEnd!(next);
    await tester.pumpAndSettle();
    final after = _plotData(tester);
    expect(after.end, lessThan(before.end));
    expect(_plotData(tester, 'usage-timeline-spend-plot').end, after.end);
  });

  testWidgets('keeps heatmap and one model timeline on phone and desktop', (
    tester,
  ) async {
    for (final size in [const Size(390, 844), const Size(1440, 1000)]) {
      await tester.pumpWidget(const SizedBox.shrink());
      final cardSize = await _pumpDashboard(
        tester,
        bridge: _UsageStatisticsBridge(),
        size: size,
      );
      expect(cardSize.height, greaterThan(92));
      expect(
        find.byKey(const ValueKey('usage-model-composition-card')),
        findsOneWidget,
      );
      expect(find.text('Usage heatmap'), findsOneWidget);
      expect(find.text('Daily usage by calendar year'), findsOneWidget);
      expect(find.text('Tap a cell to view details'), findsOneWidget);
      expect(
        find.byKey(const ValueKey('usage-heatmap-metric-tokens')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('usage-heatmap-metric-requests')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('usage-heatmap-metric-cost')),
        findsOneWidget,
      );
      await tester.ensureVisible(
        find.byKey(const ValueKey('usage-heatmap-metric-requests')),
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('usage-heatmap-metric-requests')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('usage-heatmap-metric-cost')));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('usage-heatmap-metric-tokens')),
      );
      await tester.pumpAndSettle();
      await _scrollToText(tester, 'Model usage over time');
      expect(find.text('3h'), findsOneWidget);
      expect(find.textContaining('min buckets'), findsOneWidget);
      expect(find.textContaining('OpenAI · Gpt 5'), findsWidgets);
      expect(find.text('Daily usage trend'), findsNothing);
      expect(find.text('Function model ranking'), findsNothing);
      expect(tester.takeException(), isNull);
    }
  });

  testWidgets('calendar year usage survives an empty overview range', (
    tester,
  ) async {
    final leapDay = DateTime(2024, 2, 29, 12);
    await _pumpDashboard(
      tester,
      size: const Size(1440, 1000),
      bridge: _UsageStatisticsBridge(
        includeDefaultRecords: false,
        extraRecords: [
          {
            ..._UsageStatisticsBridge._records.first,
            'createdAtMs': leapDay.millisecondsSinceEpoch,
          },
        ],
      ),
    );
    expect(find.text('No data in this range'), findsOneWidget);
    expect(find.text('${DateTime.now().year}'), findsOneWidget);
    await tester.tap(find.byKey(const ValueKey('usage-heatmap-year')));
    await tester.pumpAndSettle();
    await tester.tap(find.text('2024'));
    await tester.pumpAndSettle();

    final calendar = find.byKey(const ValueKey('usage-heatmap-calendar'));
    final card = find.ancestor(
      of: calendar,
      matching: find.byType(BentoSurfaceCard),
    );
    expect(
      tester.getTopRight(calendar).dx,
      closeTo(tester.getTopRight(card).dx - 17, 0.1),
    );
    final dynamic painter = tester.widget<CustomPaint>(calendar).painter;
    expect(painter.days.length, 366);
    final double pitch = painter.cellSize + painter.cellGap;
    final double center = painter.cellSize / 2;
    await tester.tapAt(
      tester.getTopLeft(calendar) +
          Offset(
            8 * pitch + center,
            painter.monthHeaderHeight + 3 * pitch + center,
          ),
    );
    await tester.pumpAndSettle();
    expect(find.textContaining('2024-02-29 · 207K tok'), findsOneWidget);
    expect(find.text('Last 24 hours'), findsOneWidget);

    await _openDateRangeDialog(tester);
    await tester.tap(find.text('All'));
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(find.textContaining('2024-02-29 · 207K tok'), findsOneWidget);
    expect(find.textContaining('1 / 1'), findsOneWidget);
  });

  testWidgets(
    'changes minute scale, inspects values, filters models and changes metric',
    (tester) async {
      await _pumpDashboard(
        tester,
        bridge: _UsageStatisticsBridge(),
        size: const Size(1440, 1100),
      );
      await _openDateRangeDialog(tester);
      await tester.tap(
        find.descendant(
          of: find.byType(AlertDialog),
          matching: find.text('All'),
        ),
      );
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      await _scrollToText(tester, 'Model usage over time');
      await tester.tap(find.text('24h'));
      await tester.pumpAndSettle();
      final day = _plotData(tester);
      expect(day.bucketMinutes, greaterThan(1));
      await tester.tap(find.text('7 days'));
      await tester.pumpAndSettle();
      expect(_plotData(tester).bucketMs, greaterThan(day.bucketMs));
      await tester.tap(find.text('3h'));
      await tester.pumpAndSettle();
      await tester.tap(find.byTooltip('Zoom in'));
      await tester.pumpAndSettle();
      expect(
        tester
            .widget<Semantics>(
              find
                  .ancestor(
                    of: find.byKey(const ValueKey('usage-timeline-preset-180')),
                    matching: find.byType(Semantics),
                  )
                  .first,
            )
            .properties
            .selected,
        isFalse,
      );
      await tester.tap(find.byKey(const ValueKey('usage-timeline-plot')));
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('usage-timeline-detail')),
        findsOneWidget,
      );
      final model = find.ancestor(
        of: find.descendant(
          of: find.byType(FilterChip),
          matching: find.textContaining('OpenAI · Gpt 5'),
        ),
        matching: find.byType(FilterChip),
      );
      await tester.ensureVisible(model);
      await tester.pumpAndSettle();
      await tester.tap(model);
      await tester.pumpAndSettle();
      expect(tester.widget<FilterChip>(model).selected, isFalse);
      final metric = find.byKey(const ValueKey('usage-timeline-metric'));
      await tester.ensureVisible(metric);
      await tester.pumpAndSettle();
      await tester.tap(metric);
      await tester.pumpAndSettle();
      await tester.tap(find.text('Requests').last);
      await tester.pumpAndSettle();
      expect(
        find.descendant(
          of: find.byKey(const ValueKey('usage-timeline-metric')),
          matching: find.text('Requests'),
        ),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'adapts plot density to width and reveals seconds on close zoom',
    (tester) async {
      await _pumpDashboard(
        tester,
        bridge: _UsageStatisticsBridge(),
        size: const Size(1440, 1100),
      );
      await _scrollToText(tester, 'Model usage over time');
      final wide = _plotData(tester);
      tester.view.physicalSize = const Size(390, 844);
      await tester.pumpAndSettle();
      final narrow = _plotData(tester);
      expect(narrow.bucketMs, greaterThan(wide.bucketMs));
      expect(narrow.series.first.total, wide.series.first.total);
      expect(narrow.start, wide.start);
      expect(narrow.end, wide.end);
      await tester.ensureVisible(find.text('3h'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('3h'));
      await tester.pumpAndSettle();
      for (var i = 0; i < 6; i++) {
        await tester.ensureVisible(find.byTooltip('Zoom in'));
        await tester.pumpAndSettle();
        await tester.tap(find.byTooltip('Zoom in'));
        await tester.pumpAndSettle();
      }
      final close = _plotData(tester);
      expect(
        close.end - close.start,
        const Duration(minutes: 5).inMilliseconds,
      );
      expect(close.bucketMs, lessThan(Duration.millisecondsPerMinute));
      expect(find.textContaining('sec buckets'), findsOneWidget);
      for (final key in [
        'usage-timeline-spend-plot',
        'usage-timeline-cacheRate-plot',
        'usage-timeline-averageInput-plot',
        'usage-timeline-cacheSavings-plot',
      ]) {
        final companion = _plotData(tester, key);
        expect(companion.bucketMs, close.bucketMs);
        expect(companion.start, close.start);
        expect(companion.end, close.end);
      }
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'defaults the page header and all statistics to a rolling 24 hours',
    (tester) async {
      final now = DateTime.now();
      Map<String, Object?> extra(int hours, String id) => {
        ..._UsageStatisticsBridge._records.first,
        'id': id,
        'createdAtMs': now
            .subtract(Duration(hours: hours))
            .millisecondsSinceEpoch,
        'inputTokens': 100,
        'outputTokens': 0,
        'cachedInputTokens': 0,
      };
      final bridge = _UsageStatisticsBridge(
        extraRecords: [extra(23, 'inside'), extra(25, 'outside')],
      );
      await _pumpDashboard(
        tester,
        bridge: bridge,
        size: const Size(1440, 1200),
      );
      expect(find.textContaining('Last 24 hours'), findsOneWidget);
      final window = _plotData(tester);
      expect(
        window.end - window.start,
        const Duration(hours: 24).inMilliseconds,
      );
      expect(window.requestCount, 3);
      expect(
        window.inputByModel.values.fold<int>(
          0,
          (int sum, dynamic input) => sum + (input as int),
        ),
        265100,
      );
      expect(window.end, closeTo(now.millisecondsSinceEpoch, 5000));
      await _selectReportAction(tester, 'Refresh');
      expect(find.textContaining('Last 24 hours'), findsOneWidget);
      expect(_plotData(tester).requestCount, 3);
      await _openDateRangeDialog(tester);
      final selected = tester.widget<ListTile>(
        find.ancestor(
          of: find.text('Last 24 hours'),
          matching: find.byType(ListTile),
        ),
      );
      expect(selected.selected, isTrue);
      await tester.tap(find.text('7 days').last);
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      expect(_plotData(tester).requestCount, 4);
      expect(
        bridge.windows.first.$2 - bridge.windows.first.$1,
        const Duration(hours: 24).inMilliseconds,
      );
      expect(
        bridge.windows.last.$1,
        DateTime(
          now.year,
          now.month,
          now.day,
        ).subtract(const Duration(days: 6)).millisecondsSinceEpoch,
      );
      expect(
        bridge.calendarCalls,
        2,
      ); // Initial load and explicit refresh only.
      await _openDateRangeDialog(tester);
      await tester.tap(find.text('30 days').last);
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      final month = _plotData(tester);
      expect(bridge.intervals.last, month.bucketMs);
      expect(month.series.first.values.length, lessThanOrEqualTo(161));
      expect(bridge.detailCalls, 0);
      expect(bridge.fullHistoryCalls, 0);
      expect(bridge.quotaCalls, 0);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'adds request-size and cache-savings insights with signed savings',
    (tester) async {
      await _pumpDashboard(
        tester,
        bridge: _UsageStatisticsBridge(),
        size: const Size(1440, 1200),
      );
      final average = find.byKey(
        const ValueKey('usage-timeline-averageInput-card'),
      );
      final savings = find.byKey(
        const ValueKey('usage-timeline-cacheSavings-card'),
      );
      expect(
        find.descendant(
          of: average,
          matching: find.text('132.5k tokens / request'),
        ),
        findsOneWidget,
      );
      expect(
        find.descendant(of: savings, matching: find.text('USD 0.1350')),
        findsOneWidget,
      );
      await tester.pumpWidget(const SizedBox.shrink());
      await _pumpDashboard(
        tester,
        bridge: _UsageStatisticsBridge(cachePriceMultiplier: 100),
        size: const Size(390, 844),
      );
      await tester.ensureVisible(savings);
      await tester.pumpAndSettle();
      expect(
        _plotData(tester, 'usage-timeline-cacheSavings-plot').amount,
        lessThan(0),
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('pans and pinches the timeline on a phone', (tester) async {
    await _pumpDashboard(
      tester,
      bridge: _UsageStatisticsBridge(),
      size: const Size(390, 844),
    );
    await _scrollToText(tester, 'Model usage over time');
    await tester.tap(find.text('3h'));
    await tester.pumpAndSettle();
    final plot = find.byKey(const ValueKey('usage-timeline-plot'));
    await tester.ensureVisible(plot);
    await tester.pumpAndSettle();
    RangeValues range() =>
        tester.widget<RangeSlider>(find.byType(RangeSlider)).values;
    final before = range();
    await tester.timedDrag(
      plot,
      const Offset(100, 0),
      const Duration(milliseconds: 300),
    );
    await tester.pumpAndSettle();
    expect(range().start, lessThan(before.start));
    final span = range().end - range().start;
    final center = tester.getCenter(plot);
    final left = await tester.createGesture(pointer: 1);
    final right = await tester.createGesture(pointer: 2);
    await left.down(center - const Offset(35, 0));
    await right.down(center + const Offset(35, 0));
    await tester.pump();
    await left.moveTo(center - const Offset(75, 0));
    await right.moveTo(center + const Offset(75, 0));
    await tester.pump();
    await left.up();
    await right.up();
    await tester.pumpAndSettle();
    expect(range().end - range().start, lessThan(span));
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'shows spending and weighted cache-rate curves sharing the minute window',
    (tester) async {
      await _pumpDashboard(
        tester,
        bridge: _UsageStatisticsBridge(),
        size: const Size(1440, 1200),
      );
      await _scrollToText(tester, 'Model usage over time');
      final spend = find.byKey(const ValueKey('usage-timeline-spend-card'));
      final rate = find.byKey(const ValueKey('usage-timeline-cacheRate-card'));
      expect(
        find.descendant(of: spend, matching: find.text('USD 1.2510')),
        findsOneWidget,
      );
      expect(
        find.descendant(of: rate, matching: find.text('24.5%')),
        findsOneWidget,
      );
      dynamic data(String key) {
        final dynamic painter = tester
            .widget<CustomPaint>(
              find.descendant(
                of: find.byKey(ValueKey(key)),
                matching: find.byType(CustomPaint),
              ),
            )
            .painter;
        return painter.data;
      }

      final mainBefore = data('usage-timeline-plot');
      await tester.tap(find.byTooltip('Zoom in'));
      await tester.pumpAndSettle();
      final mainAfter = data('usage-timeline-plot');
      expect(
        mainAfter.end - mainAfter.start,
        lessThan(mainBefore.end - mainBefore.start),
      );
      for (final key in [
        'usage-timeline-spend-plot',
        'usage-timeline-cacheRate-plot',
        'usage-timeline-averageInput-plot',
        'usage-timeline-cacheSavings-plot',
      ]) {
        expect(data(key).start, mainAfter.start);
        expect(data(key).end, mainAfter.end);
        expect(data(key).bucketMs, mainAfter.bucketMs);
      }
      await tester.ensureVisible(
        find.byKey(const ValueKey('usage-timeline-cacheRate-plot')),
      );
      await tester.pumpAndSettle();
      await tester.tap(
        find.byKey(const ValueKey('usage-timeline-cacheRate-plot')),
      );
      await tester.pumpAndSettle();
      expect(
        find.byKey(const ValueKey('usage-timeline-cacheRate-detail')),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'keeps currencies separate and leaves usage available if prices cannot load',
    (tester) async {
      await _pumpDashboard(
        tester,
        bridge: _UsageStatisticsBridge(anthropicCurrency: 'CNY'),
        size: const Size(1440, 1200),
      );
      final spend = find.byKey(const ValueKey('usage-timeline-spend-card'));
      final currency = find.byKey(const ValueKey('usage-timeline-currency'));
      await tester.ensureVisible(currency);
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: spend, matching: find.text('CNY 0.6660')),
        findsOneWidget,
      );
      await tester.tap(currency);
      await tester.pumpAndSettle();
      await tester.tap(find.text('USD').last);
      await tester.pumpAndSettle();
      expect(
        find.descendant(of: spend, matching: find.text('USD 0.5850')),
        findsOneWidget,
      );
      await tester.pumpWidget(const SizedBox.shrink());
      await _pumpDashboard(
        tester,
        bridge: _UsageStatisticsBridge(failPricing: true),
        size: const Size(1440, 1200),
      );
      expect(find.text('Model usage over time'), findsOneWidget);
      expect(
        find.text('Could not load model prices. Refresh to retry.'),
        findsNWidgets(3),
      );
      expect(
        find.byKey(const ValueKey('usage-timeline-cacheRate-plot')),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets(
    'date filter removes older models and refresh keeps the chosen date range',
    (tester) async {
      await _pumpDashboard(
        tester,
        bridge: _UsageStatisticsBridge(),
        size: const Size(1440, 1200),
      );
      await _openDateRangeDialog(tester);
      await tester.tap(find.text('7 days').last);
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      await _scrollToText(tester, 'Model usage over time');
      expect(find.textContaining('OpenAI · Gpt 5'), findsWidgets);
      expect(find.textContaining('LegacyAI · Legacy Model'), findsNothing);
      await _selectReportAction(tester, 'Refresh');
      expect(find.textContaining('LegacyAI · Legacy Model'), findsNothing);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('reset removes saved records only after confirmation', (
    tester,
  ) async {
    final bridge = _UsageStatisticsBridge();
    await _pumpDashboard(tester, bridge: bridge, size: const Size(390, 844));
    await _selectReportAction(tester, 'Reset statistics');
    await tester.tap(find.text('Cancel'));
    await tester.pumpAndSettle();
    expect(bridge.resetCount, 0);
    expect(find.text('Usage heatmap'), findsOneWidget);

    await _selectReportAction(tester, 'Reset statistics');
    await tester.tap(find.widgetWithText(TextButton, 'Reset statistics'));
    await tester.pumpAndSettle();
    expect(bridge.resetCount, 1);
    expect(bridge.lastResetScope, 'LOCAL_ONLY');
    expect(find.text('No detailed usage records yet'), findsOneWidget);
  });

  testWidgets('reset dialog can target all devices in Space', (tester) async {
    final bridge = _UsageStatisticsBridge();
    await _pumpDashboard(tester, bridge: bridge, size: const Size(390, 844));
    await _selectReportAction(tester, 'Reset statistics');
    await tester.pumpAndSettle();
    await tester.tap(find.text('All devices in Space'));
    await tester.pumpAndSettle();
    await tester.tap(find.widgetWithText(TextButton, 'Reset statistics'));
    await tester.pumpAndSettle();
    expect(bridge.resetCount, 1);
    expect(bridge.lastResetScope, 'ALL_DEVICES_IN_SPACE');
  });

  testWidgets(
    'renders speed KPI, speed timeline, attribution tabs and request detail sheet',
    (tester) async {
      final bridge = _UsageStatisticsBridge();
      await _pumpDashboard(
        tester,
        bridge: bridge,
        size: const Size(1440, 1200),
      );

      expect(find.text('57.1 tok/s'), findsWidgets);
      expect(
        find.byKey(const ValueKey('usage-timeline-speed-card')),
        findsOneWidget,
      );
      expect(
        find.byKey(const ValueKey('usage-timeline-speed-plot')),
        findsOneWidget,
      );

      await _scrollToText(tester, 'Request Logs');
      await tester.tap(find.byKey(const ValueKey('usage-attr-tab-sources')));
      await tester.pumpAndSettle();
      expect(find.text('Function models'), findsOneWidget);

      await tester.tap(find.byKey(const ValueKey('usage-attr-tab-devices')));
      await tester.pumpAndSettle();
      expect(find.text('Workstation'), findsOneWidget);
      expect(find.text('Pixel Phone'), findsOneWidget);

      await tester.tap(find.byKey(const ValueKey('usage-attr-tab-logs')));
      await tester.pumpAndSettle();
      await tester.ensureVisible(find.textContaining('OpenAI · Gpt 5').last);
      await tester.pumpAndSettle();
      await tester.tap(find.textContaining('OpenAI · Gpt 5').last);
      await tester.pumpAndSettle();
      expect(find.text('Request Telemetry'), findsOneWidget);
      expect(
        find.descendant(
          of: find.byType(BottomSheet),
          matching: find.textContaining('sk-o...1111'),
        ),
        findsOneWidget,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('a plugin account draws each of its windows as its facts say', (
    tester,
  ) async {
    await _pumpDashboard(
      tester,
      bridge: _UsageStatisticsBridge(),
      size: const Size(1440, 2400),
    );
    await tester.tap(find.byKey(const ValueKey('usage-tab-quotas')));
    await tester.pumpAndSettle();

    final card = find.byKey(const ValueKey('quota-card-p-workbuddy'));
    expect(card, findsOneWidget);
    await tester.ensureVisible(card);
    await tester.pumpAndSettle();
    for (final name in [
      'Credits',
      'Extra credits',
      'Total credits',
      'Prepaid credits',
    ]) {
      expect(
        find.descendant(of: card, matching: find.text(name)),
        findsOneWidget,
      );
    }
    // a wallet with no total is said as what is left; the lapse of the extra credits as a line
    expect(
      find.descendant(of: card, matching: find.text('37.83 credits left')),
      findsOneWidget,
    );
    expect(
      find.descendant(
        of: card,
        matching: find.textContaining('77.23 credits expire'),
      ),
      // the extra credits' line and the whole's, each saying its own
      findsNWidgets(2),
    );
    // only the three windows with a share get a bar
    expect(
      find.descendant(
        of: card,
        matching: find.byType(BentoAnimatedProgressBar),
      ),
      findsNWidgets(3),
    );
    // the package's logo stands for the provider, as the catalog names the package
    expect(
      find.descendant(of: card, matching: find.byType(SvgPicture)),
      findsOneWidget,
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'switches to quota center tab, filters categories, expands key pool and probes',
    (tester) async {
      final bridge = _UsageStatisticsBridge();
      for (final size in [const Size(390, 844), const Size(1440, 1100)]) {
        await tester.pumpWidget(const SizedBox.shrink());
        await _pumpDashboard(tester, bridge: bridge, size: size);
        await tester.tap(find.byKey(const ValueKey('usage-tab-quotas')));
        await tester.pumpAndSettle();

        final deepseekCard = find.byKey(
          const ValueKey('quota-card-p-deepseek'),
        );
        expect(deepseekCard, findsOneWidget);
        final summaryBanner = find.byKey(
          const ValueKey('quota-probe-all-button'),
        );
        final summaryCard = find.ancestor(
          of: summaryBanner,
          matching: find.byType(BentoSurfaceCard),
        );
        final quotaSectionWidth = tester
            .getSize(find.byType(UsageQuotaCenterSection))
            .width;
        expect(
          tester.getSize(summaryCard.first).width,
          moreOrLessEquals(quotaSectionWidth, epsilon: 1.0),
        );
        expect(
          find.descendant(of: deepseekCard, matching: find.text('¥42.50')),
          findsOneWidget,
        );
        expect(find.text('GLM Coding Pro'), findsOneWidget);

        await tester.tap(find.text('2 pool keys'));
        await tester.pumpAndSettle();
        expect(find.textContaining('Primary (sk-d...1111)'), findsOneWidget);

        await _scrollToText(tester, 'Ollama Local');
        expect(
          find.byKey(const ValueKey('quota-card-p-ollama')),
          findsOneWidget,
        );

        await tester.ensureVisible(
          find.byKey(const ValueKey('quota-filter-subscription')),
        );
        await tester.pumpAndSettle();
        await tester.tap(
          find.byKey(const ValueKey('quota-filter-subscription')),
        );
        await tester.pumpAndSettle();
        expect(
          find.byKey(const ValueKey('quota-card-p-zhipu')),
          findsOneWidget,
        );
        expect(
          find.byKey(const ValueKey('quota-card-p-deepseek')),
          findsNothing,
        );

        await tester.ensureVisible(
          find.byKey(const ValueKey('quota-filter-all')),
        );
        await tester.pumpAndSettle();
        await tester.tap(find.byKey(const ValueKey('quota-filter-all')));
        await tester.pumpAndSettle();
        expect(tester.takeException(), isNull);
      }

      await tester.ensureVisible(
        find.byKey(const ValueKey('quota-probe-all-button')),
      );
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey('quota-probe-all-button')));
      await tester.pumpAndSettle();
      expect(bridge.probeAllCount, 1);
    },
  );
}

Future<void> _scrollToText(WidgetTester tester, String text) async {
  await tester.scrollUntilVisible(
    find.text(text),
    260,
    scrollable: find
        .descendant(
          of: find.byType(ListView).first,
          matching: find.byType(Scrollable),
        )
        .first,
  );
  await tester.pumpAndSettle();
}

Future<void> _openDateRangeDialog(WidgetTester tester) async {
  await tester.tap(find.byIcon(Icons.date_range_outlined).first);
  await tester.pumpAndSettle();
}

/// Selects a report action from the shell's overflow menu.
Future<void> _selectReportAction(WidgetTester tester, String action) async {
  await tester.tap(find.byKey(const ValueKey('usage-report-actions-menu')));
  await tester.pumpAndSettle();
  expect(find.text('Refresh'), findsOneWidget);
  expect(find.text('Reset statistics'), findsOneWidget);
  await tester.tap(find.text(action));
  await tester.pumpAndSettle();
}

dynamic _plotData(WidgetTester tester, [String key = 'usage-timeline-plot']) {
  final dynamic painter = tester
      .widget<CustomPaint>(
        find.descendant(
          of: find.byKey(ValueKey(key)),
          matching: find.byType(CustomPaint),
        ),
      )
      .painter;
  return painter.data;
}

/// Pumps the dashboard at one viewport and returns the request metric size.
Future<Size> _pumpDashboard(
  WidgetTester tester, {
  required _UsageStatisticsBridge bridge,
  required Size size,
  TextScaler textScaler = TextScaler.noScaling,
}) async {
  tester.view.devicePixelRatio = 1;
  tester.view.physicalSize = size;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  await tester.pumpWidget(
    OperitTheme(
      initialThemePreferenceSnapshot:
          UserPreferencesManager.defaultThemePreferenceSnapshot,
      initialThemeIsReady: false,
      unconfiguredChildEnabled: true,
      hostInteractionHostsEnabled: false,
      child: _ReportShell(
        textScaler: textScaler,
        child: UsageStatisticsDetailScreen(
          clients: GeneratedCoreProxyClients(bridge),
        ),
      ),
    ),
  );
  await tester.pumpAndSettle();

  final metricSurface = find
      .ancestor(
        of: find.byIcon(Icons.bolt_outlined),
        matching: find.byType(BentoSurfaceCard),
      )
      .first;
  expect(metricSurface, findsOneWidget);
  return tester.getSize(metricSurface);
}

class _ReportShell extends StatefulWidget {
  const _ReportShell({required this.child, required this.textScaler});

  final Widget child;
  final TextScaler textScaler;

  /// Creates a shell that owns the report's shared top bar.
  @override
  State<_ReportShell> createState() => _ReportShellState();
}

class _ReportShellState extends State<_ReportShell> {
  final TopBarController _controller = TopBarController();

  /// Releases the test shell controller.
  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  /// Hosts the dashboard beneath the same chrome used by the main layout.
  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final colors = Theme.of(context).colorScheme;
    return TopBarScope(
      controller: _controller,
      child: MediaQuery(
        data: MediaQuery.of(context).copyWith(textScaler: widget.textScaler),
        child: Scaffold(
          body: Column(
            children: [
              ListenableBuilder(
                listenable: _controller,
                builder: (context, _) => ThemeTopBarChrome(
                  title: ThemeTopBarTitle(
                    primaryText: l10n.settingsUsageReportTitle,
                    contentColor: colors.onSurface,
                  ),
                  navigationIcon: Icons.arrow_back,
                  onNavigationPressed: () {},
                  contentColor: colors.surface,
                  contentForeground: colors.onSurface,
                  actions: _controller.actions?.call(context) ?? const [],
                ),
              ),
              Expanded(child: widget.child),
            ],
          ),
        ),
      ),
    );
  }
}

/// Captures the selected CSV file and the save-dialog contract used by the report.
class _UsageExportFileSelector extends FileSelectorPlatform {
  int calls = 0;
  String? name;
  String? mimeType;
  List<String>? extensions;
  String? content;

  /// Reads the in-memory export and returns a deterministic save destination.
  @override
  Future<FileSaveLocation?> saveFile({
    required XFile file,
    List<XTypeGroup>? acceptedTypeGroups,
    SaveDialogOptions options = const SaveDialogOptions(),
  }) async {
    calls++;
    name = options.suggestedName;
    mimeType = file.mimeType;
    extensions = acceptedTypeGroups?.single.extensions;
    content = await file.readAsString();
    return FileSaveLocation('/exports/token-usage-report.csv');
  }
}

class _UsageStatisticsBridge extends OperitRuntimeBridge {
  _UsageStatisticsBridge({
    this.anthropicCurrency = 'USD',
    this.failPricing = false,
    this.extraRecords = const [],
    this.includeDefaultRecords = true,
    this.cachePriceMultiplier = 1,
  });
  final String anthropicCurrency;
  final bool failPricing;
  final List<Map<String, Object?>> extraRecords;
  final windows = <(int, int)>[];
  final intervals = <int>[];
  int detailCalls = 0;
  int fullHistoryCalls = 0;
  int quotaCalls = 0;
  int calendarCalls = 0;
  final bool includeDefaultRecords;
  final double cachePriceMultiplier;
  int resetCount = 0;
  int probeCount = 0;
  int probeAllCount = 0;
  String? lastResetScope;
  final Map<String, Map<String, Object?>> _savedBudgets = {};
  final Map<String, Map<String, Object?>> _savedConfigs = {};
  static final List<Map<String, Object?>> _records = <Map<String, Object?>>[
    <String, Object?>{
      'id': '1',
      'createdAtMs': DateTime.now()
          .subtract(const Duration(minutes: 20))
          .millisecondsSinceEpoch,
      'providerModel': 'OpenAI/gpt-5',
      'provider': 'OpenAI',
      'modelName': 'gpt-5',
      'functionType': 'CHAT',
      'source': 'CHAT_RESPONSE',
      'chatId': 'work',
      'inputTokens': 165000,
      'outputTokens': 42000,
      'cachedInputTokens': 45000,
      'cacheWriteTokens': 0,
      'reasoningTokens': 0,
      'waitDurationMs': 420,
      'outputDurationMs': 525000,
      'totalDurationMs': 525420,
      'status': 'COMPLETED',
      'originNodeId': 'node-desktop',
      'providerId': 'p-openai',
      'keyId': 'k1',
      'keyFingerprint': 'sk-o...1111',
      'estimatedCost': 0.0,
      'currency': '',
      'stream': true,
    },
    <String, Object?>{
      'id': '2',
      'createdAtMs': DateTime.now()
          .subtract(const Duration(minutes: 40))
          .millisecondsSinceEpoch,
      'providerModel': 'Anthropic/claude-sonnet',
      'provider': 'Anthropic',
      'modelName': 'claude-sonnet',
      'functionType': 'SUMMARY',
      'source': 'SUMMARY_GENERATION',
      'chatId': 'personal',
      'inputTokens': 100000,
      'outputTokens': 28000,
      'cachedInputTokens': 20000,
      'cacheWriteTokens': 5000,
      'reasoningTokens': 1200,
      'waitDurationMs': 640,
      'outputDurationMs': 700000,
      'totalDurationMs': 700640,
      'status': 'COMPLETED',
      'originNodeId': 'node-phone',
      'providerId': 'p-anthropic',
      'keyId': 'k2',
      'keyFingerprint': 'sk-a...2222',
      'estimatedCost': 0.0,
      'currency': '',
      'stream': true,
    },
    <String, Object?>{
      'id': '3',
      'createdAtMs': DateTime.now()
          .subtract(const Duration(days: 60))
          .millisecondsSinceEpoch,
      'providerModel': 'LegacyAI/legacy-model',
      'provider': 'LegacyAI',
      'modelName': 'legacy-model',
      'functionType': 'CHAT',
      'source': 'CHAT_RESPONSE',
      'chatId': 'archive',
      'inputTokens': 1000000,
      'outputTokens': 250000,
      'cachedInputTokens': 200000,
      'cacheWriteTokens': 0,
      'reasoningTokens': 0,
      'waitDurationMs': 0,
      'outputDurationMs': 0,
      'totalDurationMs': 0,
      'status': 'COMPLETED',
      'originNodeId': 'node-desktop',
      'providerId': 'p-legacy',
      'keyId': '',
      'keyFingerprint': '',
      'estimatedCost': 0.0,
      'currency': '',
      'stream': false,
    },
  ];

  static final List<Map<String, Object?>> _mockSnapshots =
      <Map<String, Object?>>[
        <String, Object?>{
          'providerId': 'p-deepseek',
          'providerName': 'DeepSeek',
          'providerType': 'DEEPSEEK',
          'providerTypeId': 'DEEPSEEK',
          'accountKind': 'BALANCE',
          'protocol': 'DEEPSEEK_BALANCE',
          'status': 'OK',
          'plan': null,
          'accountLabel': null,
          'balance': <String, Object?>{
            'currency': 'CNY',
            'totalBalance': 42.5,
            'cashBalance': 32.5,
            'grantedBalance': 10.0,
            'usedAmount': null,
            'dailyUsed': null,
            'monthlyUsed': null,
            'isAvailable': true,
            'isFreeTier': false,
          },
          'windows': const <Object?>[],
          'keySnapshots': <Object?>[
            <String, Object?>{
              'keyId': 'ds-1',
              'keyName': 'Primary',
              'keyFingerprint': 'sk-d...1111',
              'isEnabled': true,
              'status': 'OK',
              'balance': <String, Object?>{
                'currency': 'CNY',
                'totalBalance': 30.0,
                'cashBalance': 20.0,
                'grantedBalance': 10.0,
                'usedAmount': null,
                'dailyUsed': null,
                'monthlyUsed': null,
                'isAvailable': true,
                'isFreeTier': false,
              },
              'windows': const <Object?>[],
              'error': null,
              'asOfMs': 1700000000000,
            },
            <String, Object?>{
              'keyId': 'ds-2',
              'keyName': 'Backup',
              'keyFingerprint': 'sk-d...2222',
              'isEnabled': true,
              'status': 'OK',
              'balance': <String, Object?>{
                'currency': 'CNY',
                'totalBalance': 12.5,
                'cashBalance': 12.5,
                'grantedBalance': null,
                'usedAmount': null,
                'dailyUsed': null,
                'monthlyUsed': null,
                'isAvailable': true,
                'isFreeTier': false,
              },
              'windows': const <Object?>[],
              'error': null,
              'asOfMs': 1700000000000,
            },
          ],
          'consoleUrl': 'https://platform.deepseek.com/usage',
          'error': null,
          'held': false,
          'asOfMs': 1700000000000,
          'probedByNodeId': 'node-desktop',
          'probedByDeviceName': 'Workstation',
        },
        <String, Object?>{
          'providerId': 'p-workbuddy',
          'providerName': 'WorkBuddy',
          'providerType': 'OTHER',
          'providerTypeId': 'toolpkg:com.operit.workbuddy:workbuddy',
          'accountKind': 'SUBSCRIPTION',
          'protocol': 'TOOLPKG_PLUGIN',
          'status': 'OK',
          'plan': 'Pro',
          'accountLabel': '田螺姑娘',
          'balance': null,
          'windows': <Object?>[
            <String, Object?>{
              'name': 'Credits',
              'kind': 'MONTH',
              'display': '1000 / 1000',
              'used': 1000.0,
              'remaining': 0.0,
              'limit': 1000.0,
              'usedPercent': 100.0,
              'unlimited': false,
              'resetsAtMs': DateTime.now()
                  .add(const Duration(days: 20))
                  .millisecondsSinceEpoch,
              'resetSecs': 2592000,
              'spanLabel': null,
              'model': null,
              'unit': 'credits',
              'aside': true,
              'runsOutAtMs': null,
              'runsOut': null,
              'balance': null,
            },
            <String, Object?>{
              'name': 'Extra credits',
              'kind': 'CUSTOM',
              'display': '4955.55 / 6000',
              'used': 4955.55,
              'remaining': 1044.45,
              'limit': 6000.0,
              'usedPercent': 82.6,
              'unlimited': false,
              'resetsAtMs': null,
              'resetSecs': null,
              'spanLabel': null,
              'model': null,
              'unit': 'credits',
              'aside': true,
              'runsOutAtMs': DateTime.now()
                  .add(const Duration(days: 3, hours: 4))
                  .millisecondsSinceEpoch,
              'runsOut': 77.23,
              'balance': null,
            },
            <String, Object?>{
              'name': 'Total credits',
              'kind': 'TOTAL',
              'display': '5955.55 / 7000',
              'used': 5955.55,
              'remaining': 1044.45,
              'limit': 7000.0,
              'usedPercent': 85.1,
              'unlimited': false,
              'resetsAtMs': DateTime.now()
                  .add(const Duration(days: 20))
                  .millisecondsSinceEpoch,
              'resetSecs': 2592000,
              'spanLabel': null,
              'model': null,
              'unit': 'credits',
              'aside': false,
              'runsOutAtMs': DateTime.now()
                  .add(const Duration(days: 3, hours: 4))
                  .millisecondsSinceEpoch,
              'runsOut': 77.23,
              'balance': null,
            },
            <String, Object?>{
              'name': 'Prepaid credits',
              'kind': 'BALANCE',
              'display': '',
              'used': null,
              'remaining': null,
              'limit': null,
              'usedPercent': null,
              'unlimited': false,
              'resetsAtMs': null,
              'resetSecs': null,
              'spanLabel': null,
              'model': null,
              'unit': 'credits',
              'aside': false,
              'runsOutAtMs': null,
              'runsOut': null,
              'balance': 37.83,
            },
          ],
          'keySnapshots': const <Object?>[],
          'consoleUrl': null,
          'error': null,
          'held': false,
          'asOfMs': 1700000000000,
          'probedByNodeId': 'node-desktop',
          'probedByDeviceName': 'Workstation',
        },
        <String, Object?>{
          'providerId': 'p-zhipu',
          'providerName': 'Zhipu GLM',
          'providerType': 'ZHIPU',
          'providerTypeId': 'ZHIPU',
          'accountKind': 'SUBSCRIPTION',
          'protocol': 'ZHIPU_CODING_PLAN',
          'status': 'OK',
          'plan': 'GLM Coding Pro',
          'accountLabel': null,
          'balance': null,
          'windows': <Object?>[
            <String, Object?>{
              'name': '5小时配额',
              'kind': 'HOUR_5',
              'display': '32.0% used',
              'used': 32.0,
              'remaining': 68.0,
              'limit': 100.0,
              'usedPercent': 32.0,
              'unlimited': false,
              'resetsAtMs': null,
              'resetSecs': 3600,
              'spanLabel': null,
              'model': null,
              'unit': '%',
            },
          ],
          'keySnapshots': const <Object?>[],
          'consoleUrl': 'https://bigmodel.cn/finance-center/subscribe/overview',
          'error': null,
          'held': false,
          'asOfMs': 1700000000000,
          'probedByNodeId': 'node-desktop',
          'probedByDeviceName': 'Workstation',
        },
        <String, Object?>{
          'providerId': 'p-ollama',
          'providerName': 'Ollama Local',
          'providerType': 'OLLAMA',
          'providerTypeId': 'OLLAMA',
          'accountKind': 'LOCAL_COMPUTE',
          'protocol': 'LOCAL_COMPUTE',
          'status': 'OK',
          'plan': 'LOCAL',
          'accountLabel': null,
          'balance': null,
          'windows': const <Object?>[],
          'keySnapshots': const <Object?>[],
          'consoleUrl': null,
          'error': null,
          'held': false,
          'asOfMs': 1700000000000,
          'probedByNodeId': 'node-desktop',
          'probedByDeviceName': 'Workstation',
        },
      ];

  /// Returns deterministic token, quota, and Space snapshots through the generated bridge codec.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'readToolPkgLogoBytes') {
      expect((request.args as Map)['packageName'], 'com.operit.workbuddy');
      return encodeCoreLink({
        'Ok': <String, Object?>{
          'resourceKey': 'package_logo',
          'mimeType': 'image/svg+xml',
          'fileName': 'logo.svg',
          'bytes': Uint8List.fromList(
            '<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">'
                    '<rect width="8" height="8" fill="#0EC7A8"/></svg>'
                .codeUnits,
          ),
        },
      });
    }
    final records = <Map<String, Object?>>[
      if (resetCount == 0) ...[
        if (includeDefaultRecords) ..._records,
        ...extraRecords,
      ],
    ];
    switch (request.methodName) {
      case 'getRequestRecordCount':
        return encodeCoreLink({'Ok': records.length});
      case 'getUsageCalendarBuckets':
        calendarCalls++;
        return encodeCoreLink({
          'Ok': [
            for (final row in records) {...row, 'requestCount': 1},
          ],
        });
      case 'getUsageDetails':
      case 'getUsageReport':
        final args = request.args as Map;
        final start = args['startMs'] as int;
        final end = args['endMs'] as int;
        final rows = records.where((row) {
          final time = row['createdAtMs'] as int;
          return time >= start &&
              time <= end &&
              (args['nodeId'] == null || row['originNodeId'] == args['nodeId']);
        }).toList();
        if (request.methodName == 'getUsageDetails') {
          detailCalls++;
          return encodeCoreLink({'Ok': rows});
        }
        final interval = args['bucketMs'] as int;
        if (interval == 0) {
          windows.add((start, end));
        } else {
          intervals.add(interval);
        }
        return encodeCoreLink({
          'Ok': {
            'activeSlots': [
              for (final row in rows) (row['createdAtMs'] as int) ~/ 900000,
            ],
            'uniqueChats': rows.map((r) => r['chatId']).toSet().length,
            'medians': {'total': 420},
            'buckets': [
              for (final row in rows)
                {
                  ...row,
                  'requestCount': 1,
                  'completedCount': row['status'] == 'COMPLETED' ? 1 : 0,
                  'visibleOutput':
                      (row['outputTokens'] as int) -
                      (row['reasoningTokens'] as int),
                  'billedWrites': 0,
                  'speedSamples': row['stream'] == true ? 1 : 0,
                  'speedOutput': row['stream'] == true
                      ? row['outputTokens']
                      : 0,
                  'speedDurationMs': row['stream'] == true
                      ? row['outputDurationMs']
                      : 0,
                },
            ],
          },
        });
      case 'getAllRequestRecords':
        fullHistoryCalls++;
        return encodeCoreLink({'Ok': records});
      case 'resetTokenStatistics':
        resetCount++;
        lastResetScope = 'LOCAL_ONLY';
        return encodeCoreLink({'Ok': null});
      case 'clearUsageStatistics':
      case 'resetUsageStatistics':
        resetCount++;
        final args = request.args == null
            ? const <String, Object?>{}
            : Map<String, Object?>.from(request.args! as Map);
        lastResetScope = args['scope'] as String?;
        return encodeCoreLink({'Ok': null});
      case 'getProviderCatalogEntries':
        return encodeCoreLink({
          'Ok': <Object?>[
            <String, Object?>{
              'providerTypeId': 'toolpkg:com.operit.workbuddy:workbuddy',
              'displayName': 'WorkBuddy-国内版',
              'category': 'plugin',
              'displayNames': <String, String>{'en': 'WorkBuddy (China)'},
              'logoAsset': null,
              'logoColored': false,
              'pluginPackageName': 'com.operit.workbuddy',
              'authMethods': <Object?>[],
              'defaultEndpoint': '',
              'endpointOptions': <Object?>[],
              'operations': <Object?>[],
              'models': <Object?>[],
            },
          ],
        });
      case 'getQuotaCenterState':
        quotaCalls++;
        return encodeCoreLink({
          'Ok': <String, Object?>{
            'snapshots': _mockSnapshots,
            'budgets': _savedBudgets.values.toList(),
            'probeConfigs': _savedConfigs.values.toList(),
          },
        });
      case 'refreshProviderQuota':
        probeCount++;
        return encodeCoreLink({'Ok': _mockSnapshots.first});
      case 'probeAllProviders':
        probeAllCount++;
        return encodeCoreLink({'Ok': _mockSnapshots});
      case 'saveProviderLocalBudget':
        final args = Map<String, Object?>.from(request.args! as Map);
        final budget = Map<String, Object?>.from(args['budget']! as Map);
        _savedBudgets[budget['providerId'] as String] = budget;
        return encodeCoreLink({'Ok': budget});
      case 'deleteProviderLocalBudget':
        final args = Map<String, Object?>.from(request.args! as Map);
        _savedBudgets.remove(args['providerId']);
        return encodeCoreLink({'Ok': null});
      case 'saveProviderProbeConfig':
        final args = Map<String, Object?>.from(request.args! as Map);
        final config = Map<String, Object?>.from(args['config']! as Map);
        _savedConfigs[config['providerId'] as String] = config;
        return encodeCoreLink({'Ok': config});
      case 'deviceSpaceSnapshot':
        return encodeCoreLink({
          'Ok': <String, Object?>{
            'space': <String, Object?>{
              'spaceId': 'space-1',
              'spaceName': 'My Space',
              'spaceRevision': 1,
              'members': <String>['node-desktop', 'node-phone'],
            },
            'topology': <String, Object?>{
              'currentDeviceId': 'node-desktop',
              'devices': <Object?>[
                <String, Object?>{
                  'deviceId': 'node-desktop',
                  'userName': 'User',
                  'deviceName': 'Workstation',
                  'platform': 'windows',
                  'model': 'PC',
                  'coreVersion': '2.0.0',
                  'protocolVersion': 1,
                  'online': true,
                  'relayHops': null,
                  'relayPath': const <String>[],
                  'currentIdentity': null,
                },
                <String, Object?>{
                  'deviceId': 'node-phone',
                  'userName': 'User',
                  'deviceName': 'Pixel Phone',
                  'platform': 'android',
                  'model': 'Pixel',
                  'coreVersion': '2.0.0',
                  'protocolVersion': 1,
                  'online': true,
                  'relayHops': null,
                  'relayPath': const <String>[],
                  'currentIdentity': null,
                },
              ],
              'connections': const <Object?>[],
            },
          },
        });
      case 'getAllModelSummaries':
        return encodeCoreLink({'Ok': <Object?>[]});
      case 'getAllTokenStatsModels':
        if (failPricing) throw StateError('Unavailable pricing');
        return encodeCoreLink({
          'Ok': [
            for (final provider in ['OpenAI', 'Anthropic'])
              <String, Object?>{
                'configId': provider,
                'provider': provider,
                'model': provider == 'OpenAI' ? 'gpt-5' : 'claude-sonnet',
                'billingMode': 'TOKEN',
                'currency': provider == 'Anthropic' ? anthropicCurrency : 'USD',
                'inputPricePerMillion': provider == 'OpenAI' ? 2.0 : 3.0,
                'cachedInputPricePerMillion':
                    (provider == 'OpenAI' ? 0.2 : 0.3) * cachePriceMultiplier,
                'cacheWritePricePerMillion': null,
                'outputPricePerMillion': provider == 'OpenAI' ? 8.0 : 15.0,
                'pricePerRequest': null,
              },
          ],
        });
      default:
        throw StateError('Unexpected Core call: ${request.methodName}');
    }
  }

  /// Rejects client-owned streams because this page only issues one Core call.
  @override
  Future<CorePushSink> push(CorePushRequest request) {
    throw StateError('Unexpected Core push: ${request.methodName}');
  }

  /// Rejects snapshots because this page does not subscribe to Core state.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) {
    throw StateError('Unexpected Core snapshot: ${request.propertyName}');
  }

  /// Rejects streams because this page does not subscribe to Core state.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    throw StateError('Unexpected Core watch: ${request.propertyName}');
  }
}
