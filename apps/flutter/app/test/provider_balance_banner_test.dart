import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/data/UsagePricing.dart';
import 'package:operit2/ui/features/settings/data/UsageQuotaCenterSection.dart';
import 'package:operit2/ui/features/settings/model/ApiKeyPoolEditor.dart';
import 'package:operit2/ui/features/settings/model/ProviderBalanceBanner.dart';

Widget _wrapApp({required Locale locale, required Widget child}) {
  return MaterialApp(
    locale: locale,
    localizationsDelegates: AppLocalizations.localizationsDelegates,
    supportedLocales: AppLocalizations.supportedLocales,
    theme: ThemeData.dark(useMaterial3: true),
    home: Scaffold(
      body: SingleChildScrollView(
        child: Padding(padding: const EdgeInsets.all(16), child: child),
      ),
    ),
  );
}

void main() {
  testWidgets(
    'DeepSeek balance card renders cash/granted split and triggers probe',
    (tester) async {
      var probeTapped = 0;
      final pathCtrl = TextEditingController();
      final amountCtrl = TextEditingController(text: 'data.balance');
      final currencyPathCtrl = TextEditingController();
      final currencyCtrl = TextEditingController(text: 'USD');
      addTearDown(() {
        pathCtrl.dispose();
        amountCtrl.dispose();
        currencyPathCtrl.dispose();
        currencyCtrl.dispose();
      });

      const snapshot = core.ProviderQuotaSnapshot(
        providerId: 'deepseek-1',
        providerName: 'deepseek',
        providerType: core.ApiProviderType.deepseek,
        providerTypeId: 'DEEPSEEK',
        accountKind: core.QuotaAccountKind.balance,
        protocol: core.ProviderBalanceProtocol.deepseekBalance,
        status: core.QuotaProbeStatus.ok,
        plan: 'DeepSeek Pay-As-You-Go',
        accountLabel: null,
        balance: core.QuotaBalanceBreakdown(
          currency: 'CNY',
          totalBalance: 42.5,
          cashBalance: 40.0,
          grantedBalance: 2.5,
          usedAmount: null,
          dailyUsed: null,
          monthlyUsed: null,
          isAvailable: true,
          isFreeTier: false,
        ),
        windows: <core.QuotaWindow>[],
        keySnapshots: <core.KeyQuotaSnapshot>[],
        consoleUrl: null,
        error: null,
        held: false,
        asOfMs: 1700000000000,
        probedByNodeId: 'local',
        probedByDeviceName: 'Local',
      );

      await tester.pumpWidget(
        _wrapApp(
          locale: const Locale('zh'),
          child: ProviderBalanceCard(
            providerTypeId: 'DEEPSEEK',
            isLocalProvider: false,
            hasCredentials: true,
            snapshot: snapshot,
            probing: false,
            protocol: core.ProviderBalanceProtocol.auto,
            onProtocolChanged: (_) {},
            customPathController: pathCtrl,
            customAmountPathController: amountCtrl,
            customCurrencyPathController: currencyPathCtrl,
            customCurrencyController: currencyCtrl,
            onProbe: () => probeTapped++,
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('¥42.50'), findsOneWidget);
      expect(find.text('DeepSeek'), findsOneWidget);
      expect(find.textContaining('充值 ¥40.00'), findsOneWidget);
      expect(find.textContaining('赠金 ¥2.50'), findsOneWidget);

      await tester.tap(find.text('查询余额'));
      await tester.pump();
      expect(probeTapped, 1);
    },
  );

  testWidgets(
    'Generic compatible provider configures Sub2API / New-API / Custom JSON and renders windows',
    (tester) async {
      var protocol = core.ProviderBalanceProtocol.auto;
      final pathCtrl = TextEditingController();
      final amountCtrl = TextEditingController(text: 'data.balance');
      final currencyPathCtrl = TextEditingController();
      final currencyCtrl = TextEditingController(text: 'USD');
      addTearDown(() {
        pathCtrl.dispose();
        amountCtrl.dispose();
        currencyPathCtrl.dispose();
        currencyCtrl.dispose();
      });

      const sub2ApiSnapshot = core.ProviderQuotaSnapshot(
        providerId: 'relay-1',
        providerName: 'OpenAI Relay',
        providerType: core.ApiProviderType.openaiGeneric,
        providerTypeId: 'OPENAI_GENERIC',
        accountKind: core.QuotaAccountKind.balance,
        protocol: core.ProviderBalanceProtocol.sub2ApiUsage,
        status: core.QuotaProbeStatus.ok,
        plan: 'Sub2API Relay',
        accountLabel: null,
        balance: core.QuotaBalanceBreakdown(
          currency: 'USD',
          totalBalance: 7.25,
          cashBalance: 7.25,
          grantedBalance: null,
          usedAmount: 12.0,
          dailyUsed: 1.5,
          monthlyUsed: null,
          isAvailable: true,
          isFreeTier: false,
        ),
        windows: <core.QuotaWindow>[
          core.QuotaWindow(
            aside: false,
            runsOutAtMs: null,
            runsOut: null,
            balance: null,
            name: '1 day',
            kind: core.QuotaWindowKind.day1,
            display: '\$285.00 / \$300.00',
            used: 15.0,
            remaining: 285.0,
            limit: 300.0,
            usedPercent: 5.0,
            unlimited: false,
            resetsAtMs: null,
            resetSecs: null,
            spanLabel: '1d',
            model: null,
            unit: 'USD',
          ),
        ],
        keySnapshots: <core.KeyQuotaSnapshot>[],
        consoleUrl: null,
        error: null,
        held: false,
        asOfMs: 1700000000000,
        probedByNodeId: 'local',
        probedByDeviceName: 'Local',
      );

      await tester.pumpWidget(
        _wrapApp(
          locale: const Locale('zh'),
          child: StatefulBuilder(
            builder: (context, setState) => ProviderBalanceCard(
              providerTypeId: 'OPENAI_GENERIC',
              isLocalProvider: false,
              hasCredentials: true,
              snapshot: sub2ApiSnapshot,
              probing: false,
              protocol: protocol,
              onProtocolChanged: (next) => setState(() => protocol = next),
              customPathController: pathCtrl,
              customAmountPathController: amountCtrl,
              customCurrencyPathController: currencyPathCtrl,
              customCurrencyController: currencyCtrl,
              onProbe: () {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('\$7.25'), findsOneWidget);
      expect(find.text('Sub2API'), findsOneWidget);
      expect(find.textContaining('1 day: \$285.00 / \$300.00'), findsOneWidget);

      await tester.tap(find.text('Auto'));
      await tester.pumpAndSettle();

      expect(find.text('Sub2API (/v1/usage)'), findsOneWidget);
      expect(find.text('New-API / One-API (/api/usage/token)'), findsOneWidget);

      await tester.tap(find.text('自定义 HTTP JSON'));
      await tester.pumpAndSettle();
      expect(protocol, core.ProviderBalanceProtocol.customHttpJson);
      expect(find.text('USD / CNY'), findsOneWidget);
    },
  );

  testWidgets(
    'ApiKeyPoolEditor displays per-key balance badge from keySnapshots',
    (tester) async {
      const entry = core.ApiKeyInfo(
        id: 'k1',
        key: 'sk-1234567890abcdef',
        name: 'Main',
        isEnabled: true,
        availabilityStatus: core.ApiKeyAvailabilityStatus.available,
        usageCount: 0,
        lastUsed: 0,
        errorCount: 0,
      );
      const keySnap = core.KeyQuotaSnapshot(
        keyId: 'k1',
        keyName: 'Main',
        keyFingerprint: 'sk-1...cdef',
        isEnabled: true,
        status: core.QuotaProbeStatus.ok,
        balance: core.QuotaBalanceBreakdown(
          currency: 'CNY',
          totalBalance: 12.5,
          cashBalance: 12.5,
          grantedBalance: null,
          usedAmount: null,
          dailyUsed: null,
          monthlyUsed: null,
          isAvailable: true,
          isFreeTier: false,
        ),
        windows: <core.QuotaWindow>[],
        error: null,
        asOfMs: 1700000000000,
      );

      await tester.pumpWidget(
        _wrapApp(
          locale: const Locale('zh'),
          child: ApiKeyPoolEditor(
            entries: const <core.ApiKeyInfo>[entry],
            keySnapshots: const <String, core.KeyQuotaSnapshot>{'k1': keySnap},
            onChanged: (_) {},
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.text('¥12.50'), findsOneWidget);
    },
  );

  testWidgets(
    'Selecting unsupported hides balance on card and excludes provider from Token quota page',
    (tester) async {
      var protocol = core.ProviderBalanceProtocol.auto;
      final pathCtrl = TextEditingController();
      final amountCtrl = TextEditingController(text: 'data.balance');
      final currencyPathCtrl = TextEditingController();
      final currencyCtrl = TextEditingController(text: 'USD');
      addTearDown(() {
        pathCtrl.dispose();
        amountCtrl.dispose();
        currencyPathCtrl.dispose();
        currencyCtrl.dispose();
      });

      const deepseekSnap = core.ProviderQuotaSnapshot(
        providerId: 'ds-1',
        providerName: 'DeepSeek',
        providerType: core.ApiProviderType.deepseek,
        providerTypeId: 'DEEPSEEK',
        accountKind: core.QuotaAccountKind.balance,
        protocol: core.ProviderBalanceProtocol.deepseekBalance,
        status: core.QuotaProbeStatus.ok,
        plan: null,
        accountLabel: null,
        balance: core.QuotaBalanceBreakdown(
          currency: 'CNY',
          totalBalance: 15.0,
          cashBalance: 15.0,
          grantedBalance: null,
          usedAmount: null,
          dailyUsed: null,
          monthlyUsed: null,
          isAvailable: true,
          isFreeTier: false,
        ),
        windows: <core.QuotaWindow>[],
        keySnapshots: <core.KeyQuotaSnapshot>[],
        consoleUrl: null,
        error: null,
        held: false,
        asOfMs: 1700000000000,
        probedByNodeId: 'local',
        probedByDeviceName: 'Local',
      );

      await tester.pumpWidget(
        _wrapApp(
          locale: const Locale('zh'),
          child: StatefulBuilder(
            builder: (context, setState) => ProviderBalanceCard(
              providerTypeId: 'DEEPSEEK',
              isLocalProvider: false,
              hasCredentials: true,
              snapshot: deepseekSnap,
              probing: false,
              protocol: protocol,
              onProtocolChanged: (next) => setState(() => protocol = next),
              customPathController: pathCtrl,
              customAmountPathController: amountCtrl,
              customCurrencyPathController: currencyPathCtrl,
              customCurrencyController: currencyCtrl,
              onProbe: () {},
            ),
          ),
        ),
      );
      await tester.pumpAndSettle();
      expect(find.text('¥15.00'), findsOneWidget);

      await tester.tap(find.text('Auto'));
      await tester.pumpAndSettle();
      await tester.tap(find.text('不查询').last);
      await tester.pumpAndSettle();
      expect(protocol, core.ProviderBalanceProtocol.unsupported);
      expect(find.text('¥15.00'), findsNothing);

      const disabledRelaySnap = core.ProviderQuotaSnapshot(
        providerId: 'relay-off',
        providerName: 'Disabled Relay',
        providerType: core.ApiProviderType.openaiGeneric,
        providerTypeId: 'OPENAI_GENERIC',
        accountKind: core.QuotaAccountKind.unsupported,
        protocol: core.ProviderBalanceProtocol.unsupported,
        status: core.QuotaProbeStatus.unsupported,
        plan: null,
        accountLabel: null,
        balance: null,
        windows: <core.QuotaWindow>[],
        keySnapshots: <core.KeyQuotaSnapshot>[],
        consoleUrl: null,
        error: null,
        held: false,
        asOfMs: 0,
        probedByNodeId: '',
        probedByDeviceName: '',
      );

      await tester.pumpWidget(
        _wrapApp(
          locale: const Locale('zh'),
          child: UsageQuotaCenterSection(
            clients: GeneratedCoreProxyClients(_DummyBridge()),
            quotaState: const core.ProviderQuotaCenterState(
              snapshots: <core.ProviderQuotaSnapshot>[
                deepseekSnap,
                disabledRelaySnap,
              ],
              budgets: <core.ProviderLocalBudget>[],
              probeConfigs: <core.ProviderQuotaProbeConfig>[
                core.ProviderQuotaProbeConfig(
                  providerId: 'relay-off',
                  protocol: core.ProviderBalanceProtocol.unsupported,
                  customPath: null,
                  customAmountJsonPath: null,
                  customCurrencyJsonPath: null,
                  customCurrency: null,
                  preferredProbeNodeId: null,
                ),
              ],
              checkins: <core.ProviderCheckinState>[],
            ),
            records: const <core.UsageRequestRecord>[],
            pricing: UsagePricingIndex(),
            spaceDevices: const <core.RuntimeDeviceSpaceDevice>[],
            localDeviceId: null,
            onStateUpdated: () async {},
          ),
        ),
      );
      await tester.pumpAndSettle();

      expect(find.byKey(const ValueKey('quota-card-ds-1')), findsOneWidget);
      expect(find.byKey(const ValueKey('quota-card-relay-off')), findsNothing);
      expect(find.text('1 项正常 · 共 1 个供应商'), findsOneWidget);
    },
  );
}

class _DummyBridge extends OperitRuntimeBridge {
  @override
  dynamic noSuchMethod(Invocation invocation) => throw UnimplementedError();
}
