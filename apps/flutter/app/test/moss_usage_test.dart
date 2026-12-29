import 'dart:async';
import 'dart:convert';
import 'dart:typed_data';

import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/moss/MossConversation.dart';
import 'package:operit2/ui/features/moss/MossRequestEvidence.dart';
import 'package:operit2/ui/features/moss/MossScreen.dart';
import 'package:operit2/ui/features/moss/MossUsageCounts.dart';
import 'package:operit2/ui/features/moss/MossUsageDiagnostics.dart';
import 'package:operit2/ui/features/moss/MossUsagePanel.dart';
import 'package:operit2/ui/features/moss/MossUsageSnapshot.dart';

void main() {
  TestWidgetsFlutterBinding.ensureInitialized();

  test('a complete occurrence total stays separate from the last attempt', () {
    final row = _UsageBridge().toolRequest;
    final sample = _delivery(
      row,
      attempt: 2,
      changes: {
        'backgroundTotals': {
          'last': 2,
          'requests': 5,
          'tokens': {
            'input': 30000,
            'cachedInput': 18000,
            'uncachedInput': 12000,
            'output': 680,
          },
        },
      },
    );
    final usage = MossBackgroundUsage.fromMessage(sample)!;
    expect(usage.allAttempts!.input, 30000);
    expect(usage.requests, 5);
    expect(usage.total!.input, 22000);
    expect(usage.index, 3);
    expect(
      MossBackgroundUsage.fromMessage(_delivery(row, attempt: 4))!.allAttempts,
      isNull,
    );
    expect(
      MossBackgroundUsage.fromMessage(
        _delivery(
          row,
          attempt: 2,
          changes: {
            'backgroundTotals': {
              'last': 1,
              'requests': 5,
              'tokens': {'input': 30000},
            },
          },
        ),
      )!.allAttempts,
      isNull,
    );
  });

  test(
    'window uses the hard model limit, independent of all cumulative counts',
    () {
      final window = MossContextWindow(_summary());
      expect(window.estimate, 12000);
      expect(window.limit, 100000);
      expect(window.fraction, .12);
      expect(window.remaining, 88000);
      expect(MossContextWindow(_summary(limit: 0)).remaining, isNull);
      expect(MossContextWindow(_summary(used: 0)).estimate, isNull);
      expect(MossContextWindow(_summary(used: 0)).fraction, isNull);
      expect(MossContextWindow(_summary(used: 100001)).remaining, 0);
      expect(
        MossContextWindow(_summary(used: 100001)).fraction,
        greaterThan(1),
      );
    },
  );

  test('provider presence is independent of flattened zero fields', () {
    expect(MossUsageCounts.request(null).hasData, isFalse);
    final zero = MossUsageCounts.request(_usage(cached: 0));
    expect(zero.cached, 0);
    expect(zero.hitRate, 0);
    final missing = MossUsageCounts.request(_usage(cached: null));
    expect(missing.cached, isNull);
    expect(missing.uncached, isNull);
    expect(missing.hitRate, isNull);
    final unknown = MossUsageCounts.turn(_reply(1, cached: 0));
    expect(unknown.cached, isNull);
    expect(unknown.uncached, isNull);
    expect(MossUsageCounts.turn(_reply(1, cached: 50000)).hitRate, isNull);
    expect(mossUsageOrigin('observer', ''), MossUsageOrigin.unknown);
  });

  test(
    'delivered usage is independent of the foreground and local ledger',
    () async {
      final bridge = _UsageBridge()..failLedger = true;
      final result = _delivery(bridge.toolRequest);
      bridge.deliveries.add(result);
      final snapshot = await _read(bridge);
      expect(snapshot.requests, isNull);
      expect(snapshot.turns, hasLength(1));
      expect(snapshot.lastClosedTurn!.counts.input, 35842);
      expect(snapshot.lastClosedTurn!.lastRequest, isNull);
      final background = snapshot.latestBackground!;
      expect(background.timestamp, result.timestamp);
      expect(background.usage.worker, 'private-remote');
      expect(background.usage.total!.input, 22000);
      expect(background.usage.total!.output, 503);
      expect(background.usage.total!.cached, 14700);
      expect(background.usage.total!.uncached, 7300);
      expect(background.usage.reported!.input, 14199);
      expect(background.usage.reported!.cached, 11776);
      expect(background.lastRequest!.matches(bridge.toolRequest), isTrue);
      expect(bridge.messageReads, 1);
      expect(bridge.inspections, isEmpty);

      final export = MossUsageDiagnostics(
        snapshot,
        from: _day,
        through: snapshot.capturedAt,
      ).toJson();
      final rows = (export['replyWindow'] as Map)['rows'] as List;
      expect(rows, hasLength(1));
      expect(rows.single['turnTotal']['inputTokens'], 35842);
      expect(jsonEncode(export), isNot(contains('private-')));
    },
  );

  test(
    'the latest visible delivery cannot inherit an older result or intervention',
    () {
      final row = _UsageBridge().toolRequest;
      final first = _delivery(row);
      final latest = _reply(first.timestamp + 1, notice: true);
      final prompt = _reply(
        first.timestamp + 2,
        notice: true,
        usage: _payload(row),
        extra: const {
          'host.moss.intervention': {'taskId': 'private-task'},
        },
      );
      final messages = [prompt, latest, first];
      final background = MossBackgroundSample.latestInWindow(messages)!;
      expect(background.timestamp, latest.timestamp);
      expect(background.usage.hasData, isFalse);
      expect(background.usage.worker, isNull);
      expect(background.lastRequest, isNull);
      expect(MossTurnSample.fromWindow(messages), isEmpty);
      expect(MossBackgroundSample.latestInWindow([prompt]), isNull);
    },
  );

  test('conflicting worker or occurrence cannot supply background totals', () {
    final row = _UsageBridge().toolRequest;
    for (final invalid in [
      {'taskId': 'other-task'},
      {'nodeId': 'other-worker'},
      {'dueAt': 124},
      {'unattended': false},
      {
        'ledger': {'originNodeId': 'other-worker'},
      },
    ]) {
      final sample = MossBackgroundSample.latestInWindow([
        _delivery(row, changes: invalid),
      ])!;
      expect(sample.usage.conflict, isTrue);
      expect(sample.usage.hasData, isFalse);
      expect(sample.lastRequest, isNull);
    }
  });

  test('partial Core counts stay separate from explicit provider zeros', () {
    final row = _UsageBridge().toolRequest;
    final sample = MossBackgroundUsage.fromMessage(
      _delivery(
        row,
        changes: {
          'turn': {'input': 9407, 'cachedInput': -1, 'output': '18'},
          'reportedUsage': {'totalInputTokens': 0, 'cachedInputTokens': 0},
          'request': {'input': 9999, 'output': 444},
        },
      ),
    )!;
    expect(sample.total!.input, 9407);
    expect(sample.total!.cached, isNull);
    expect(sample.total!.uncached, isNull);
    expect(sample.total!.output, isNull);
    expect(sample.reported!.input, 0);
    expect(sample.reported!.cached, 0);
    expect(sample.reported!.uncached, isNull);
    expect(sample.reported!.output, isNull);
    final invalidSplit = MossBackgroundUsage.fromMessage(
      _delivery(
        row,
        changes: {
          'turn': {'input': 10, 'cachedInput': 12, 'uncachedInput': 0},
        },
      ),
    )!;
    expect(invalidSplit.total!.input, 10);
    expect(invalidSplit.total!.cached, isNull);
    expect(invalidSplit.total!.uncached, isNull);
    expect(invalidSplit.total!.hitRate, isNull);
  });

  test(
    'main-runtime reads use the explicit chat and preserve distinct scopes',
    () async {
      final bridge = _UsageBridge();
      final snapshot = await _read(bridge);
      expect(
        bridge.calls.keys,
        unorderedEquals([
          'chatInputMenuSummary',
          'chatModelBinding',
          'bindingRouteStatus',
          'deviceSpaceTopology',
          'getRequestRecordsByChat',
          'chatStateFlow',
          'chatMessagesFlow',
        ]),
      );
      for (final entry in bridge.calls.entries) {
        if (entry.key == 'deviceSpaceTopology') {
          expect(entry.value, isEmpty);
          continue;
        }
        final parameter = entry.key == 'bindingRouteStatus' ? 'key' : 'chatId';
        expect(entry.value, {parameter: mossConversationId});
      }
      expect(snapshot.window!.remaining, 88000);
      expect(snapshot.binding!.modelId, 'configured-model');
      expect(snapshot.route!.activeNodeId, 'private-remote');
      expect(snapshot.deviceNames!['private-remote'], 'private-workstation');
      expect(snapshot.turns, hasLength(1));
      expect(snapshot.lastClosedTurn!.counts.input, 35842);
      expect(snapshot.lastClosedTurn!.counts.uncached, 12930);
      expect(snapshot.requests, hasLength(3));
      expect(snapshot.latestRequest!.id, 'private-tool');
      expect(snapshot.latestRequest!.reportedUsage!.totalInputTokens, 14199);
      expect(snapshot.latestRequest!.reportedUsage!.cachedInputTokens, 11776);
    },
  );

  test(
    'no earlier total is substituted for a missing or off-page final turn',
    () async {
      final bridge = _UsageBridge()..missingFinalUsage = true;
      final latest = (await _read(bridge)).lastClosedTurn!;
      expect(latest.counts.hasData, isFalse);
      bridge.hasNewer = true;
      expect((await _read(bridge)).lastClosedTurn, isNull);
    },
  );

  test('unavailable ledger differs from a readable empty ledger', () async {
    final bridge = _UsageBridge()..failLedger = true;
    final partial = await _read(bridge);
    expect(partial.window!.remaining, 88000);
    expect(partial.requests, isNull);
    final report = MossUsageDiagnostics(
      partial,
      from: _day,
      through: partial.capturedAt,
    );
    expect((report.toJson()['requestLedger'] as Map)['rows'], isNull);
    final coverage = report.toJson()['diagnosticCoverage'] as Map;
    expect(coverage['matchedReceipts'], isNull);
    expect(coverage['totalRequests'], isNull);
    expect(coverage['unverifiedRequests'], isNull);
    expect(coverage['archived'], isNull);
    expect(coverage['evictionMarkerSeen'], isNull);
    expect(coverage['localMatches'], isNull);
    expect(jsonEncode(report.toJson()), isNot(contains('private-error')));
    bridge
      ..failLedger = false
      ..emptyLedger = true;
    final empty = await _read(bridge);
    expect(empty.requests, isEmpty);
    final emptyReport = MossUsageDiagnostics(
      empty,
      from: _day,
      through: empty.capturedAt,
      local: MossLocalDiagnostics.parse(_diagnostics([])),
    );
    final known = emptyReport.toJson()['diagnosticCoverage'] as Map;
    expect(known['matchedReceipts'], 0);
    expect(known['totalRequests'], 0);
    expect(known['unverifiedRequests'], 0);
    expect(known['archived'], isFalse);
    expect(known['complete'], isNull);
  });

  test(
    'JSON preserves UTC boundaries, source, missing evidence and safe IDs',
    () async {
      final snapshot = await _read(_UsageBridge());
      final report = MossUsageDiagnostics(
        snapshot,
        from: _day,
        through: snapshot.capturedAt,
      );
      final json = report.toJson();
      final encoded = jsonEncode(json);
      expect(encoded, isNot(contains('private-')));
      expect(encoded, isNot(contains('configured-model')));
      expect(encoded, isNot(contains('keyFingerprint')));
      expect(json['fromUtcInclusive'], _day.toIso8601String());
      expect(json['capturedAtUtc'], snapshot.capturedAt.toIso8601String());
      final ledger = json['requestLedger'] as Map;
      expect(ledger['firstUtc'], _day.toIso8601String());
      expect(ledger['allNodesComplete'], isNull);
      final rows = ledger['rows'] as List;
      expect(rows, hasLength(2));
      expect(rows.first['origin'], 'local');
      expect(rows.first['originNode'], json['observedOnNode']);
      expect(rows.first['reportedUsage'], isNull);
      expect(rows.last['origin'], 'remote');
      expect(
        rows.last['originNode'],
        (json['routeAtCapture'] as Map)['activeNode'],
      );
      expect(rows.last['reportedUsage']['uncachedInputTokens'], 2423);
      expect(rows.last['reportedUsage']['unreportedAttemptCount'], 1);
      expect(rows.last['source'], 'TOOL_RESULT_RESPONSE');
      final replies = json['replyWindow'] as Map;
      expect(replies['hasOlderHistory'], isTrue);
      expect(replies['hasNewerHistory'], isFalse);
      final turn = (replies['rows'] as List).single;
      expect(turn['selectedVariantIndex'], 1);
      expect(turn['turnTotal']['inputTokens'], 35842);
      expect(turn['turnTotal']['cachedInputTokens'], 22912);
      expect((json['windowAtCapture'] as Map)['estimatedInputTokens'], 12000);
      final past = MossUsageDiagnostics(snapshot, from: _day, through: _day);
      expect(past.requests!.single.id, 'private-first');
      expect(past.toJson()['windowAtCapture'], isNull);
      final historical = (past.toJson()['replyWindow'] as Map)['rows'] as List;
      expect(historical.single['completedAfterRange'], isTrue);
      expect(historical.single['turnTotal'], isNull);
    },
  );

  test(
    'saving uses the existing host picker and handles cancellation',
    () async {
      final original = FileSelectorPlatform.instance;
      addTearDown(() => FileSelectorPlatform.instance = original);
      final selector = _CaptureSelector();
      FileSelectorPlatform.instance = selector;
      final snapshot = await _read(_UsageBridge());
      final report = MossUsageDiagnostics(
        snapshot,
        from: _day,
        through: snapshot.capturedAt,
      );
      expect(await report.save(), isNull);
      expect(selector.name, startsWith('moss-usage-'));
      expect(selector.name, endsWith('.json'));
      expect(selector.mime, 'application/json');
      expect(jsonDecode(utf8.decode(selector.bytes!)), equals(report.toJson()));
    },
  );

  test(
    'only a unique structured receipt can identify a background request',
    () async {
      final snapshot = await _read(_UsageBridge()..localTool = true);
      final latest = snapshot.latestRequest!;
      final record = _payload(latest);
      final local = MossLocalDiagnostics.parse(
        _diagnostics(
          [
            {'startedAtMs': 1},
            record,
          ],
          archived: true,
          evictionSeen: true,
        ),
      );
      final report = MossUsageDiagnostics(
        snapshot,
        from: _day,
        through: snapshot.capturedAt,
        local: local,
      );
      expect(report.matched, [latest]);
      final json = report.toJson();
      final coverage = json['diagnosticCoverage'] as Map;
      expect(coverage['localSource'], 'usage_diagnostics');
      expect(coverage['localReadable'], isTrue);
      expect(coverage['archived'], isTrue);
      expect(coverage['evictionMarkerSeen'], isTrue);
      expect(coverage['complete'], isNull);
      expect(coverage['matchedReceipts'], 1);
      expect(coverage['totalRequests'], 2);
      expect(coverage['unverifiedRequests'], 1);
      expect(coverage['localMatches'], 1);
      expect(coverage['messageMatches'], 0);
      final rows = (json['requestLedger'] as Map)['rows'] as List;
      expect(rows.first['matchedDiagnostic'], isNull);
      final evidence = rows.last['matchedDiagnostic'] as Map;
      expect(evidence['unattended'], isTrue);
      expect(evidence['requestIndex'], 3);
      expect(evidence['userTimestamp'], _day.millisecondsSinceEpoch);
      expect(evidence['turnId'], mossUsageAlias('turnId', 'private-turn'));
      expect(evidence['windowEstimate'], 15003);
      expect(evidence['estimates'], {'toolResults': 101});
      expect(evidence['changes'], {'toolResults': -40});
      expect(evidence['firstBodyMs'], 0);
      expect(evidence['reason'], 'tool_calls');
      expect(jsonEncode(json), isNot(contains('private-')));
      final ledger = Map<String, Object?>.from(record['ledger'] as Map);
      for (final records in [
        [record, record],
        [
          {
            ...record,
            'ledger': {...ledger, 'originNodeId': 'different-node'},
          },
        ],
        [
          {
            ...record,
            'ledger': {...ledger, 'createdAtMs': latest.createdAtMs - 1},
          },
        ],
        [
          {
            ...record,
            'ledger': {...ledger, 'id': 'simultaneous-task'},
          },
        ],
        [
          {...record, 'status': 'FAILED'},
        ],
        [
          {...record, 'source': 'CHAT_RESPONSE'},
        ],
      ]) {
        final invalid = MossLocalDiagnostics.parse(_diagnostics(records));
        expect(invalid.match(latest), isNull);
      }
    },
  );

  test(
    'local diagnostics reject invalid envelopes and never target a peer',
    () async {
      final bridge = _UsageBridge();
      final first = _day.millisecondsSinceEpoch;
      final request = _request('private-first', first);
      bridge.diagnostics = _diagnostics([_payload(request)], archived: true);
      final clients = GeneratedCoreProxyClients(bridge);
      final local = await MossLocalDiagnostics.read(
        clients,
        localNodeId: 'private-local',
        from: _day.toLocal(),
        through: _day,
      );
      expect(local.match(request), isNotNull);
      expect(bridge.inspections.single, {
        'targetNodeId': 'private-local',
        'command': {
          'kind': 'usage_diagnostics',
          'fromMs': first,
          'throughMs': first,
        },
      });
      await expectLater(
        MossLocalDiagnostics.read(
          clients,
          localNodeId: '',
          from: _day,
          through: _day,
        ),
        throwsArgumentError,
      );
      await expectLater(
        MossLocalDiagnostics.read(
          clients,
          localNodeId: 'private-local',
          from: _day.add(const Duration(milliseconds: 1)),
          through: _day,
        ),
        throwsArgumentError,
      );
      expect(bridge.inspections, hasLength(1));
      expect(bridge.calls, isNot(contains('runCoreCommand')));
      for (final invalid in [
        null,
        {'stdout': 'private-content'},
        {'records': [], 'evictionSeen': false},
        {..._diagnostics([]), 'archived': 1},
        {..._diagnostics([]), 'evictionSeen': null},
        _diagnostics([jsonEncode(_payload(request))]),
      ]) {
        expect(
          () => MossLocalDiagnostics.parse(invalid),
          throwsFormatException,
        );
      }
    },
  );

  test(
    'message evidence survives sync without this node having a ledger',
    () async {
      final snapshot = await _read(
        _UsageBridge()
          ..embedUsage = true
          ..failLedger = true,
      );
      final last = snapshot.lastClosedTurn!.lastRequest!;
      expect(snapshot.latestRequest, isNull);
      expect(last.index, 3);
      expect(last.reported!.input, 14199);
      expect(last.reported!.cached, 11776);
      expect(last.details['remainingEstimate'], 84997);
      final report = MossUsageDiagnostics(
        snapshot,
        from: _day,
        through: snapshot.capturedAt,
      );
      final replies = (report.toJson()['replyWindow'] as Map)['rows'] as List;
      expect(replies.single['lastRequest']['requestIndex'], 3);
      expect(jsonEncode(report.toJson()), isNot(contains('private-')));
    },
  );

  test(
    'message and local evidence verify one receipt once, conflicts stay unknown',
    () async {
      final snapshot = await _read(
        _UsageBridge()
          ..localTool = true
          ..embedUsage = true,
      );
      final request = snapshot.latestRequest!;
      final record = _payload(request);
      final report = MossUsageDiagnostics(
        snapshot,
        from: _day,
        through: snapshot.capturedAt,
        local: MossLocalDiagnostics.parse(_diagnostics([record])),
      );
      expect(report.matched, [request]);
      final duplicate = MossUsageDiagnostics(
        snapshot,
        from: _day,
        through: snapshot.capturedAt,
        local: MossLocalDiagnostics.parse(_diagnostics([record, record])),
      );
      expect(duplicate.attribution(request), isNull);
      final conflict = MossUsageDiagnostics(
        snapshot,
        from: _day,
        through: snapshot.capturedAt,
        local: MossLocalDiagnostics.parse(
          _diagnostics([
            {...record, 'unattended': false},
          ]),
        ),
      );
      expect(conflict.attribution(request), isNull);
      expect(conflict.matched, isEmpty);
      expect(conflict.unverifiedRequests, 2);
      final withoutReceipt = MossRequestEvidence.parse({
        ..._payload(request),
        'ledger': null,
      })!;
      expect(withoutReceipt.reported!.input, 14199);
      expect(withoutReceipt.matches(request), isFalse);
      final localEvent = {...record, 'ledger': null};
      final noReceipt = MossLocalDiagnostics.parse(
        _diagnostics([
          localEvent,
          {...localEvent, 'nodeId': 'private-remote'},
          {...localEvent, 'startedAtMs': _day.millisecondsSinceEpoch - 1},
          {
            ...record,
            'ledger': {'id': 'incomplete'},
          },
        ]),
      );
      expect(noReceipt.match(request), isNull);
      final separate = MossUsageDiagnostics(
        snapshot,
        from: _day,
        through: snapshot.capturedAt,
        local: noReceipt,
      );
      expect(separate.withoutReceipt, hasLength(1));
      expect(separate.requests, hasLength(2));
      expect(jsonEncode(separate.toJson()), isNot(contains('private-')));
      final withoutReport = MossRequestEvidence.parse({
        ..._payload(request),
        'reportedUsage': null,
      })!;
      expect(withoutReport.reported, isNull);
      expect(withoutReport.matches(request), isTrue);
      expect(MossRequestEvidence.parse(jsonEncode(_payload(request))), isNull);
    },
  );

  testWidgets(
    'a received snapshot does not wait for the Core to close watches',
    (tester) async {
      final closing = Completer<void>();
      final cancelled = <String>[];
      final bridge = _UsageBridge()
        ..closeWatch = (name) {
          cancelled.add(name);
          return closing.future;
        };
      MossUsageSnapshot? snapshot;
      final pending = _read(bridge).then((value) => snapshot = value);
      try {
        await tester.pump();
        expect(
          cancelled,
          unorderedEquals(['chatMessagesFlow', 'chatStateFlow']),
        );
        expect(snapshot?.lastClosedTurn?.counts.input, 35842);
        expect(snapshot?.latestRequest?.reportedUsage?.totalInputTokens, 14199);
      } finally {
        closing.complete();
        await pending;
      }
    },
  );

  testWidgets(
    'a silent state watch times out and releases only its own source',
    (tester) async {
      final states = StreamController<ChatState>.broadcast();
      addTearDown(states.close);
      final bridge = _UsageBridge()..states = states;
      final pending = _read(bridge);
      await tester.pump();
      expect(states.hasListener, isTrue);
      await tester.pump(const Duration(seconds: 7));
      final snapshot = await pending;
      expect(states.hasListener, isFalse);
      expect(snapshot.hasNewer, isNull);
      expect(snapshot.lastClosedTurn, isNull);
      expect(snapshot.turns!.single.counts.input, 35842);
      expect(snapshot.latestRequest!.reportedUsage!.totalInputTokens, 14199);
      expect(bridge.ledgerReads, 1);
    },
  );

  testWidgets('320px · only the more menu opens the manager and reads once', (
    tester,
  ) async {
    tester.view.physicalSize = const Size(320, 720);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final bridge = _UsageBridge()
      ..embedUsage = true
      ..summary = _summary(
        breakdown: const ContextWindowBreakdown(
          systemPromptTokens: 1000,
          conversationTokens: 2000,
          toolTokens: 9000,
          toolResultTokens: 0,
          fileTokens: 0,
        ),
      );
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: Builder(
            builder: (context) => MossChatHeader(
              title: 'MOSS',
              clients: GeneratedCoreProxyClients(bridge),
              onOpenDeviceSettings: () {},
              onOnboarding: () {},
              onUsage: () => showMossUsage(
                context,
                clients: GeneratedCoreProxyClients(bridge),
                localNodeId: 'private-local',
                openedAt: _day,
              ),
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(bridge.calls, isNot(contains('getRequestRecordsByChat')));
    expect(find.byKey(const ValueKey('moss-context-usage')), findsNothing);
    expect(find.text('上下文管理'), findsNothing);
    await tester.tap(find.byKey(const ValueKey('moss-more-menu-button')));
    await tester.pumpAndSettle();
    expect(find.text('上下文管理'), findsOneWidget);
    expect(bridge.calls, isEmpty);
    await tester.tap(find.byKey(const ValueKey('moss-more-menu-context')));
    // Advance the route and the fake Core responses, then assert loaded data
    // directly. Do not wait for every animation in the application to settle.
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 350));
    await tester.pump();
    expect(find.byType(MossUsagePanel), findsOneWidget);
    expect(bridge.ledgerReads, 1);
    expect(
      find.byWidgetPredicate(
        (w) => w is LinearProgressIndicator && w.value == null,
      ),
      findsNothing,
    );
    expect(
      find.textContaining('configured-model', findRichText: true),
      findsOneWidget,
    );
    expect(find.text('12,000 / 100,000'), findsOneWidget);
    expect(find.text('88,000'), findsOneWidget);
    expect(find.text('12.0%'), findsOneWidget);
    expect(find.text('75.0%'), findsOneWidget);
    expect(find.text('701,136'), findsNothing);
    expect(find.text('主对话 · 上轮累计'), findsNothing);
    final shortcut = find.byKey(const ValueKey('moss-usage-open-requests'));
    await tester.ensureVisible(shortcut);
    await tester.pumpAndSettle();
    await tester.tap(shortcut);
    await tester.pumpAndSettle();
    expect(find.text('35,842'), findsOneWidget);
    expect(find.textContaining('末次请求 #3'), findsOneWidget);
    expect(find.textContaining('发送估算 15,003 / 100,000'), findsOneWidget);
    expect(find.text('首段正文 0 ms'), findsOneWidget);
    expect(find.text('总耗时 16 min 8 s'), findsOneWidget);
    expect(find.text('压缩 1 条旧工具结果'), findsOneWidget);
    final breakdown = find.text('发送时的构成');
    await tester.ensureVisible(breakdown);
    await tester.pumpAndSettle();
    expect(find.text('-40'), findsNothing);
    await tester.tap(breakdown);
    await tester.pumpAndSettle();
    expect(find.text('-40'), findsOneWidget);
    expect(find.text('101'), findsOneWidget);
    expect(find.textContaining('private-text'), findsNothing);
    expect(find.text('与上轮末次请求为同一笔'), findsOneWidget);
    expect(find.text('14,199'), findsOneWidget);
    expect(find.text('2,423'), findsOneWidget);
    expect(find.textContaining('部分尝试未返回用量'), findsOneWidget);
    await _selectTab(tester, 'diagnostics');
    expect(find.byKey(const ValueKey('moss-usage-export')), findsOneWidget);
    expect(bridge.calls, isNot(contains('runCoreCommand')));
    await tester.ensureVisible(find.byKey(const ValueKey('moss-usage-export')));
    await tester.pump(const Duration(seconds: 2));
    await _selectTab(tester, 'requests');
    expect(find.text('-40'), findsOneWidget);
    expect(bridge.ledgerReads, 1);
    expect(bridge.windowReads, 1);
    expect(bridge.inspections, isEmpty);
    await tester.tap(find.byIcon(Icons.close_rounded));
    await tester.pumpAndSettle();
    expect(find.byType(MossUsagePanel), findsNothing);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('320px · check and export only the selected local interval', (
    tester,
  ) async {
    tester.view.devicePixelRatio = 1;
    tester.view.physicalSize = const Size(320, 720);
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final original = FileSelectorPlatform.instance;
    addTearDown(() => FileSelectorPlatform.instance = original);
    final selector = _CaptureSelector();
    FileSelectorPlatform.instance = selector;
    final start = _day.millisecondsSinceEpoch;
    final bridge = _UsageBridge();
    bridge.diagnostics = _diagnostics(
      [
        _payload(_request('private-first', start)),
        _payload(
          bridge.toolRequest,
        ), // A peer receipt cannot be local evidence.
      ],
      archived: true,
      evictionSeen: true,
    );
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: MossUsagePanel(
            clients: GeneratedCoreProxyClients(bridge),
            localNodeId: 'private-local',
            openedAt: _day,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await _selectTab(tester, 'diagnostics');
    final inspect = find.byKey(const ValueKey('moss-usage-inspect'));
    final export = find.byKey(const ValueKey('moss-usage-export'));
    Future<void> tapVisible(Finder finder) async {
      await tester.ensureVisible(finder);
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull, reason: 'Reveal $finder');
      await tester.tap(finder);
      await tester.pumpAndSettle();
    }

    expect(bridge.inspections, isEmpty);
    await tapVisible(inspect);
    final first = bridge.inspections.single;
    expect(first['targetNodeId'], 'private-local');
    final command = first['command'] as Map;
    final end = command['throughMs'] as int;
    expect(command, {
      'kind': 'usage_diagnostics',
      'fromMs': start,
      'throughMs': end,
    });
    expect(find.text('已匹配 1 / 2 · 未核对 1'), findsOneWidget);
    expect(find.text('本机轮转档 · 已读取'), findsOneWidget);
    expect(find.textContaining('早期回执可能缺失'), findsOneWidget);
    expect(tester.takeException(), isNull);

    await tapVisible(find.text('15 min'));
    expect(tester.takeException(), isNull, reason: 'Change the selected interval');
    await _selectTab(tester, 'overview');
    expect(tester.takeException(), isNull, reason: 'Leave diagnostics');
    await _selectTab(tester, 'diagnostics');
    expect(tester.takeException(), isNull, reason: 'Reopen diagnostics');
    expect(bridge.inspections, hasLength(1));
    expect(find.text('本机轮转档 · 已读取'), findsNothing);
    expect(find.textContaining('早期回执可能缺失'), findsNothing);
    expect(inspect, findsOneWidget);
    bridge.diagnostics = _diagnostics([]);
    await tapVisible(export);
    expect(bridge.inspections, hasLength(2));
    expect(bridge.inspections.last, {
      'targetNodeId': 'private-local',
      'command': {
        'kind': 'usage_diagnostics',
        'fromMs': end - const Duration(minutes: 15).inMilliseconds,
        'throughMs': end,
      },
    });
    expect(find.text('本机轮转档 · 未读取'), findsOneWidget);
    final saved = utf8.decode(selector.bytes!);
    final json = jsonDecode(saved) as Map;
    final coverage = json['diagnosticCoverage'] as Map;
    expect(coverage['archived'], isFalse);
    expect(coverage['evictionMarkerSeen'], isFalse);
    expect(coverage['matchedReceipts'], 0);
    expect(
      coverage['totalRequests'],
      (json['requestLedger'] as Map)['returned'],
    );
    expect(coverage['unverifiedRequests'], coverage['totalRequests']);
    expect(coverage['complete'], isNull);
    expect(saved, isNot(contains('private-')));
    expect(bridge.calls, isNot(contains('runCoreCommand')));
    expect(bridge.ledgerReads, 1);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    '320px · background usage names the worker and marks a shared ledger row',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(320, 640);
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final bridge = _UsageBridge();
      bridge.deliveries.add(_delivery(bridge.toolRequest));
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          supportedLocales: AppLocalizations.supportedLocales,
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(
              context,
            ).copyWith(textScaler: const TextScaler.linear(1.5)),
            child: child!,
          ),
          home: Scaffold(
            body: MossUsagePanel(
              clients: GeneratedCoreProxyClients(bridge),
              localNodeId: 'private-local',
              openedAt: _day,
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      await _selectTab(tester, 'requests');
      expect(find.text('主对话 · 上轮累计'), findsOneWidget);
      expect(find.text('35,842'), findsOneWidget);
      expect(find.text('当前窗口 · 最近后台结果'), findsOneWidget);
      expect(
        find.textContaining('执行设备 · 其他节点 · private-workstation'),
        findsOneWidget,
      );
      expect(find.textContaining('后台累计 · 本次执行的 Core 计数'), findsOneWidget);
      expect(find.text('22,000'), findsOneWidget);
      expect(find.text('7,300'), findsOneWidget);
      expect(find.text('末次请求 #3 · 服务商实报'), findsOneWidget);
      expect(find.text('14,199'), findsOneWidget);
      expect(find.text('与后台结果的末次请求为同一笔'), findsOneWidget);
      expect(find.textContaining('private-remote'), findsNothing);
      expect(find.textContaining('private-task'), findsNothing);
      expect(find.textContaining('t/s'), findsNothing);
      await tester.ensureVisible(find.text('末次请求 #3 · 服务商实报'));
      await tester.pumpAndSettle();
      expect(bridge.messageReads, 1);
      expect(bridge.ledgerReads, 1);
      expect(bridge.inspections, isEmpty);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets(
    '320px · a failed ledger read still shows message evidence at large text scale',
    (tester) async {
      tester.view.devicePixelRatio = 1;
      tester.view.physicalSize = const Size(320, 640);
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final bridge = _UsageBridge()
        ..embedUsage = true
        ..failLedger = true;
      await tester.pumpWidget(
        MaterialApp(
          locale: const Locale('zh'),
          localizationsDelegates: AppLocalizations.localizationsDelegates,
          supportedLocales: AppLocalizations.supportedLocales,
          builder: (context, child) => MediaQuery(
            data: MediaQuery.of(
              context,
            ).copyWith(textScaler: const TextScaler.linear(1.5)),
            child: child!,
          ),
          home: Scaffold(
            body: MossUsagePanel(
              clients: GeneratedCoreProxyClients(bridge),
              localNodeId: 'private-local',
              openedAt: _day,
            ),
          ),
        ),
      );
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 350));
      await _selectTab(tester, 'requests');
      expect(find.text('14,199'), findsOneWidget);
      expect(find.text('无法读取，请刷新重试'), findsOneWidget);
      expect(find.textContaining('private-error'), findsNothing);
      await _selectTab(tester, 'diagnostics');
      final export = find.byKey(const ValueKey('moss-usage-export'));
      await tester.ensureVisible(export);
      await tester.pump();
      expect(export.hitTestable(), findsOneWidget);
      expect(bridge.ledgerReads, 1);
      bridge.diagnostics = {'stdout': 'private-error'};
      final inspect = find.byKey(const ValueKey('moss-usage-inspect'));
      await tester.ensureVisible(inspect);
      await tester.pump();
      await tester.tap(inspect);
      await tester.pumpAndSettle();
      expect(find.text('本机诊断不可用，覆盖范围未知'), findsOneWidget);
      expect(find.text('本机轮转档 · 未知'), findsOneWidget);
      expect(find.text('已匹配 — / — · 未核对 —'), findsOneWidget);
      expect(find.textContaining('private-error'), findsNothing);
      expect(bridge.inspections, hasLength(1));
      expect(bridge.calls, isNot(contains('runCoreCommand')));
      bridge.failLedger = false;
      await tester.tap(find.byIcon(Icons.refresh_rounded));
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 350));
      expect(bridge.ledgerReads, 2);
      expect(find.text('诊断摘要'), findsOneWidget);
      await _selectTab(tester, 'requests');
      expect(find.text('与上轮末次请求为同一笔'), findsOneWidget);
      expect(find.text('14,199'), findsOneWidget);
      expect(find.text('无法读取，请刷新重试'), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );

  testWidgets('desktop · unknown and over-limit windows never appear empty', (
    tester,
  ) async {
    final bridge = _UsageBridge()..summary = _summary(limit: 0);
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(
          dialogTheme: const DialogThemeData(
            constraints: BoxConstraints(minWidth: 280, maxWidth: 560),
          ),
        ),
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: MossUsagePanel(
            clients: GeneratedCoreProxyClients(bridge),
            localNodeId: 'private-local',
            openedAt: _day,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    expect(
      tester
          .getSize(find.byKey(const ValueKey('moss-usage-open-requests')))
          .width,
      greaterThan(560),
    );
    expect(find.text('容量信息不完整'), findsOneWidget);
    expect(find.text('12,000 / —'), findsOneWidget);
    expect(find.text('当前快照没有分项估算。'), findsOneWidget);
    bridge.summary = _summary(used: 121000);
    await tester.tap(find.byIcon(Icons.refresh_rounded));
    await tester.pumpAndSettle();
    expect(find.text('121.0%'), findsOneWidget);
    expect(find.text('已达到模型上限'), findsOneWidget);
    expect(find.text('0'), findsOneWidget);
    expect(bridge.windowReads, 2);
    expect(bridge.inspections, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('a shared receipt cannot hide conflicting provider counts', (
    tester,
  ) async {
    final bridge = _UsageBridge();
    bridge.deliveries.add(
      _delivery(
        bridge.toolRequest,
        changes: {
          'reportedUsage': {..._usage().toJson(), 'outputTokens': 483},
          'windowChange': -40,
        },
      ),
    );
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        supportedLocales: AppLocalizations.supportedLocales,
        home: Scaffold(
          body: MossUsagePanel(
            clients: GeneratedCoreProxyClients(bridge),
            localNodeId: 'private-local',
            openedAt: _day,
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    await _selectTab(tester, 'requests');
    expect(find.text('较前一次请求 -40 tokens'), findsOneWidget);
    expect(find.text('与后台结果的末次请求为同一笔'), findsOneWidget);
    expect(find.text('483'), findsOneWidget);
    expect(find.text('372'), findsOneWidget);
    expect(find.text('14,199'), findsNWidgets(2));
    expect(tester.takeException(), isNull);
  });
}

Future<void> _selectTab(WidgetTester tester, String tab) async {
  await tester.tap(find.byKey(ValueKey('moss-usage-$tab')));
  await tester.pumpAndSettle();
}

final _day = DateTime.utc(2025, 1, 2);

Map<String, Object?> _diagnostics(
  List<Object?> records, {
  bool archived = false,
  bool evictionSeen = false,
}) => {'records': records, 'archived': archived, 'evictionSeen': evictionSeen};

Map<String, Object?> _payload(UsageRequestRecord row) => {
  'ledger': {
    'id': row.id,
    'originNodeId': row.originNodeId,
    'createdAtMs': row.createdAtMs,
  },
  'nodeId': row.originNodeId,
  'providerId': 'private-provider-id',
  'modelId': 'private-model',
  'reportedUsage': row.reportedUsage?.toJson(),
  'source': row.source.value,
  'status': row.status.value,
  'turnId': 'private-turn',
  'taskId': 'private-task',
  'stepId': 'private-step',
  'executionId': 'private-execution',
  'userTimestamp': _day.millisecondsSinceEpoch,
  'startedAtMs': row.createdAtMs - 950,
  'firstBodyMs': 0,
  'durationMs': 968602,
  'compactedResults': 1,
  'unattended': true,
  'requestIndex': 3,
  'windowEstimate': 15003,
  'modelLimit': 100000,
  'remainingEstimate': 84997,
  'reason': 'tool_calls',
  'futureField': 'private-content',
  'estimates': {'toolResults': 101, 'memory': 'private-text', 'unexpected': 1},
  'changes': {'toolResults': -40},
  'prefix': {'base': 'private-fingerprint'},
  'request': {'cachedInput': 11776, 'secret': 'private-cached'},
  'turn': {'input': 35842},
};

Future<MossUsageSnapshot> _read(_UsageBridge bridge) =>
    MossUsageSnapshot.read(GeneratedCoreProxyClients(bridge), 'private-local');

ChatInputMenuSummary _summary({
  int used = 12000,
  int limit = 100000,
  ContextWindowBreakdown? breakdown,
}) => ChatInputMenuSummary(
  currentWindowSize: used,
  breakdown: breakdown,
  inputTokenCount: 701136,
  outputTokenCount: 1111,
  cachedInputTokenCount: 600192,
  maxContextTokens: limit,
  summaryThresholdRatio: 0.3,
);

ProviderUsageSnapshot _usage({int? cached = 11776}) => ProviderUsageSnapshot(
  totalInputTokens: 14199,
  cachedInputTokens: cached,
  uncachedInputTokens: cached == null ? null : 14199 - cached,
  outputTokens: 372,
  cacheWriteTokens: null,
  reasoningTokens: null,
  reasoningIncludedInOutput: true,
  cacheWriteSeparateBilling: false,
  attemptCount: 2,
  unreportedAttemptCount: 1,
);

UsageRequestRecord _request(
  String id,
  int timestamp, {
  String chat = mossConversationId,
  FunctionType function = FunctionType.chat,
  bool tool = false,
  bool localTool = false,
}) => UsageRequestRecord(
  id: id,
  chatId: chat,
  providerModel: 'private-provider-model',
  provider: 'private-provider',
  providerId: 'private-provider-id',
  modelName: 'private-model',
  keyId: 'private-key',
  keyFingerprint: 'private-fingerprint',
  createdAtMs: timestamp,
  functionType: function,
  source: tool
      ? UsageRequestSource.toolResultResponse
      : UsageRequestSource.chatResponse,
  originNodeId: tool && !localTool ? 'private-remote' : 'private-local',
  inputTokens: 0,
  outputTokens: 0,
  cachedInputTokens: 0,
  reportedUsage: tool ? _usage() : null,
  status: UsageRequestStatus.completed,
);

ChatMessage _delivery(
  UsageRequestRecord row, {
  int? attempt,
  Map<String, Object?> changes = const {},
}) => _reply(
  _day.millisecondsSinceEpoch + 6000,
  input: 0,
  cached: 0,
  usage: {
    ..._payload(row),
    'dueAt': 123,
    'turn': {
      'input': 22000,
      'cachedInput': 14700,
      'uncachedInput': 7300,
      'output': 503,
    },
    ...changes,
  },
  extra: {
    'host.moss.schedule': {
      'attempt': ?attempt,
      'worker': row.originNodeId,
      'taskId': 'private-task',
      'dueAt': 123,
      'succeeded': true,
    },
  },
);

ChatMessage _reply(
  int timestamp, {
  int input = 35842,
  int cached = 22912,
  bool notice = false,
  Object? usage,
  Map<String, Object?> extra = const {},
}) => ChatMessage(
  sender: 'ai',
  parts: const [],
  timestamp: timestamp,
  roleName: 'private-role',
  pluginExtensions: {
    'private-extension': 'private-body',
    'host.moss.usage': ?usage,
    if (notice) 'host.moss.schedule': {'taskId': 'private-task'},
    ...extra,
  },
  selectedVariantIndex: 1,
  variantCount: 2,
  provider: 'private-provider',
  modelName: 'private-model',
  inputTokens: input,
  outputTokens: 0,
  cachedInputTokens: cached,
  sentAt: timestamp,
  outputDurationMs: 0,
  waitDurationMs: 0,
  completedAt: timestamp + 100,
  displayMode: ChatMessageDisplayMode.normal,
  isFavorite: false,
  contentStream: null,
);

ChatState _chatState(bool loading, {bool hasNewer = false}) => ChatState(
  currentChatId: mossConversationId,
  currentChatTitle: 'private-title',
  currentWorkspacePath: 'private-path',
  isLoading: loading,
  inputProcessingState: InputProcessingState.idle(),
  hasOlderDisplayHistory: true,
  hasNewerDisplayHistory: hasNewer,
  isLoadingDisplayWindow: false,
  pendingQueueMessages: const [],
  isPendingQueueExpanded: false,
  toolPermissionRequests: const [],
);

class _UsageBridge extends OperitRuntimeBridge {
  final calls = <String, Object?>{};
  int ledgerReads = 0;
  int messageReads = 0;
  final deliveries = <ChatMessage>[];
  int windowReads = 0;
  ChatInputMenuSummary summary = _summary();
  StreamController<ChatState>? states;
  Future<void> Function(String)? closeWatch;
  bool missingFinalUsage = false;
  bool embedUsage = false;
  bool hasNewer = false;
  bool emptyLedger = false;
  bool failLedger = false;
  bool localTool = false;
  final inspections = <Map<String, Object?>>[];
  Object? diagnostics = _diagnostics([]);

  UsageRequestRecord get toolRequest => _request(
    'private-tool',
    _day.millisecondsSinceEpoch + 2000,
    tool: true,
    localTool: localTool,
  );

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls[request.methodName] = request.args;
    if (request.methodName == 'manageMossSchedules') {
      expect(request.target, 'core/chatRuntimeHolderMain');
      inspections.add(Map<String, Object?>.from(request.args as Map));
      return encodeCoreLink({'Ok': diagnostics});
    }
    if (request.methodName == 'getRequestRecordsByChat') ledgerReads++;
    if (request.methodName == 'chatInputMenuSummary') windowReads++;
    final start = _day.millisecondsSinceEpoch;
    if (failLedger && request.methodName == 'getRequestRecordsByChat') {
      throw StateError('private-error');
    }
    final value = switch (request.methodName) {
      'chatInputMenuSummary' => summary.toJson(),
      'deviceSpaceTopology' => const RuntimeDeviceSpaceTopology(
        currentDeviceId: 'private-local',
        devices: [
          RuntimeDeviceSpaceDevice(
            deviceId: 'private-remote',
            userName: 'private-user',
            deviceName: 'private-workstation',
            platform: 'Linux',
            model: 'private-device-model',
            coreVersion: null,
            online: false,
            currentIdentity: null,
          ),
        ],
        connections: [],
      ).toJson(),
      'chatModelBinding' => const FunctionModelBinding(
        providerId: 'private-provider-id',
        modelId: 'configured-model',
      ).toJson(),
      'bindingRouteStatus' => const BindingRouteStatus(
        ownerNodeId: 'private-remote',
        ownerPlatform: 'private-platform',
        ownerIsLocal: false,
        ownerReachable: true,
        activeNodeId: 'private-remote',
        activeIsLocal: false,
        generation: 42,
      ).toJson(),
      'getRequestRecordsByChat' => [
        if (!emptyLedger) ...[
          toolRequest.toJson(),
          _request('private-old', start - 1).toJson(),
          _request('private-first', start).toJson(),
          _request('other', start + 3000, chat: 'moss-main-copy').toJson(),
          _request(
            'memory',
            start + 4000,
            function: FunctionType.memory,
          ).toJson(),
        ],
      ],
      _ => throw StateError(request.methodName),
    };
    return encodeCoreLink({'Ok': value});
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    calls[request.propertyName] = request.args;
    if (request.propertyName == 'chatMessagesFlow') messageReads++;
    if (request.propertyName == 'chatStateFlow' && states != null) {
      return states!.stream.map(
        (state) => CoreEvent.raw(
          requestId: request.requestId,
          target: request.target,
          propertyName: request.propertyName,
          kind: 'Snapshot',
          decodeValue: decodeCoreLink<Object?>,
          valueBytes: encodeCoreLink(state.toJson()),
        ),
      );
    }
    final start = _day.millisecondsSinceEpoch;
    final value = switch (request.propertyName) {
      'chatMessagesFlow' => [
        _reply(
          start,
          usage: embedUsage ? _payload(toolRequest) : null,
        ).toJson(),
        if (missingFinalUsage)
          _reply(start + 4000, input: 0, cached: 0).toJson(),
        _reply(start + 5000, notice: true).toJson(),
        for (final delivery in deliveries) delivery.toJson(),
      ],
      'chatStateFlow' => _chatState(false, hasNewer: hasNewer).toJson(),
      _ => throw StateError(request.propertyName),
    };
    final event = CoreEvent.raw(
      requestId: request.requestId,
      target: request.target,
      propertyName: request.propertyName,
      kind: 'Snapshot',
      decodeValue: decodeCoreLink<Object?>,
      valueBytes: encodeCoreLink(value),
    );
    final close = closeWatch;
    if (close == null) return Stream.value(event);
    late final StreamController<CoreEvent> controller;
    controller = StreamController<CoreEvent>(
      onListen: () => controller.add(event),
      onCancel: () => close(request.propertyName),
    );
    return controller.stream;
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();
}

class _CaptureSelector extends FileSelectorPlatform {
  Uint8List? bytes;
  String? name;
  String? mime;

  @override
  Future<FileSaveLocation?> saveFile({
    required XFile file,
    List<XTypeGroup>? acceptedTypeGroups,
    SaveDialogOptions options = const SaveDialogOptions(),
  }) async {
    bytes = await file.readAsBytes();
    name = options.suggestedName;
    mime = file.mimeType;
    return null;
  }
}
