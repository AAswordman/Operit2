import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/model/ApiKeyPoolEditor.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';

/// Builds an imported entry with usage history that editing must preserve.
core.ApiKeyInfo _entry(String id) => core.ApiKeyInfo(
  id: id,
  key: 'fixture-$id',
  name: id,
  isEnabled: true,
  availabilityStatus: core.ApiKeyAvailabilityStatus.untested,
  usageCount: 7,
  lastUsed: 8,
  errorCount: 2,
  priceRate: null,
  maxConcurrentRequests: null,
  spendCap: null,
  protocolFilter: null,
  modelFilters: const <String>[],
);

final _keyInput = find.byKey(const ValueKey('pool-key-input'));

/// Exercises draft edits, eligibility validation, and explicit credential tests.
void main() {
  testWidgets('adding a key produces an enabled list item', (tester) async {
    tester.view.physicalSize = const Size(390, 1000);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final key = GlobalKey<_HarnessState>();
    await tester.pumpWidget(_Harness(key: key, entries: const []));
    await tester.pumpAndSettle();
    final state = key.currentState!;
    expect(state.form.currentState!.validate(), isFalse);
    await tester.pump();
    expect(find.textContaining('Add or enable'), findsOneWidget);
    expect(_keyInput, findsNothing);
    await _addKeys(tester, 'existing-single');
    expect(_keyInput, findsNothing);
    expect(state.entries.single.key, 'existing-single');
    expect(state.entries.single.isEnabled, isTrue);
    expect(state.form.currentState!.validate(), isTrue);
    await tester.tap(find.byTooltip('Stop using this key'));
    await tester.pump();
    expect(state.entries.single.isEnabled, isFalse);
    expect(state.form.currentState!.validate(), isFalse);
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'batch paste deduplicates keys and edits preserve imported metadata',
    (tester) async {
      final key = GlobalKey<_HarnessState>();
      await tester.pumpWidget(
        _Harness(key: key, entries: [_entry('original')]),
      );
      await tester.pumpAndSettle();
      await _addKeys(tester, 'fixture-original\nnew-a\nnew-b\nnew-a\n\n');
      expect(state(key).entries.map((entry) => entry.key), [
        'fixture-original',
        'new-a',
        'new-b',
      ]);

      await tester.tap(find.byKey(const ValueKey('account-row-original')));
      await tester.pumpAndSettle();
      await tester.enterText(_keyInput, 'rotated-key');
      await tester.tap(find.text('Save'));
      await tester.pumpAndSettle();
      final rotated = state(key).entries.first;
      expect(rotated.key, 'rotated-key');
      expect(rotated.id, 'original');
      expect(rotated.usageCount, 0);
      expect(
        rotated.availabilityStatus,
        core.ApiKeyAvailabilityStatus.untested,
      );
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('tapping an account opens its editor and preserves key usage', (
    tester,
  ) async {
    final key = GlobalKey<_HarnessState>();
    await tester.pumpWidget(_Harness(key: key, entries: [_entry('a')]));
    await tester.tap(find.byKey(const ValueKey('account-row-a')));
    await tester.pumpAndSettle();
    await tester.enterText(find.widgetWithText(TextField, 'Key name'), 'Team');
    await tester.tap(find.text('Save'));
    await tester.pumpAndSettle();
    expect(state(key).entries.single.name, 'Team');
    expect(state(key).entries.single.usageCount, 7);
    expect(find.textContaining('Team · •••re-a'), findsOneWidget);
    expect(find.text('Untested'), findsOneWidget);
    expect(find.text('7 / 2'), findsOneWidget);
  });

  testWidgets(
    'immediate sequential probes keep every status and clear marks repairs eligibility',
    (tester) async {
      final key = GlobalKey<_HarnessState>();
      final tested = <String>[];
      await tester.pumpWidget(
        _Harness(
          key: key,
          entries: [_entry('a'), _entry('b')],
          testEntry: (entry) async {
            tested.add(entry.id);
            return core.ApiKeyInfo.fromJson({
              ...entry.toJson(),
              'availabilityStatus': 'UNAVAILABLE',
            });
          },
        ),
      );
      await tester.tap(find.byTooltip('Test untested keys'));
      await tester.pumpAndSettle();
      expect(tested, ['a', 'b']);
      final current = state(key);
      expect(
        current.entries.every(
          (entry) =>
              entry.availabilityStatus ==
              core.ApiKeyAvailabilityStatus.unavailable,
        ),
        isTrue,
      );
      expect(current.form.currentState!.validate(), isFalse);
      await tester.tap(find.byTooltip('Reset key health'));
      await tester.pump();
      expect(current.form.currentState!.validate(), isTrue);
      expect(
        current.entries.every(
          (entry) =>
              entry.availabilityStatus ==
              core.ApiKeyAvailabilityStatus.untested,
        ),
        isTrue,
      );
    },
  );
}

/// Adds keys through the inline composer.
Future<void> _addKeys(WidgetTester tester, String keys) async {
  await tester.tap(find.byTooltip('Add key'));
  await tester.pumpAndSettle();
  await tester.enterText(_keyInput, keys);
  await tester.pump();
  await tester.tap(find.text('Add'));
  await tester.pumpAndSettle();
}

_HarnessState state(GlobalKey<_HarnessState> key) => key.currentState!;

class _Harness extends StatefulWidget {
  /// Creates an editable provider draft for the account widget.
  const _Harness({super.key, required this.entries, this.testEntry});
  final List<core.ApiKeyInfo> entries;
  final Future<core.ApiKeyInfo> Function(core.ApiKeyInfo)? testEntry;

  /// Creates mutable test draft state.
  @override
  State<_Harness> createState() => _HarnessState();
}

class _HarnessState extends State<_Harness> {
  final form = GlobalKey<FormState>();
  late List<core.ApiKeyInfo> entries;

  /// Copies initial imported entries into the editable draft.
  @override
  void initState() {
    super.initState();
    entries = List.of(widget.entries);
  }

  /// Hosts the production account widget with localization and form validation.
  @override
  Widget build(BuildContext context) => OperitTheme(
    initialThemePreferenceSnapshot:
        UserPreferencesManager.defaultThemePreferenceSnapshot,
    initialThemeIsReady: false,
    unconfiguredChildEnabled: true,
    hostInteractionHostsEnabled: false,
    child: MaterialApp(
      locale: const Locale('en'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(
        body: SingleChildScrollView(
          child: Padding(
            padding: const EdgeInsets.all(16),
            child: Form(
              key: form,
              child: ApiKeyPoolEditor(
                entries: entries,
                onChanged: (value) => setState(() => entries = value),
                onTestEntry: widget.testEntry,
              ),
            ),
          ),
        ),
      ),
    ),
  );
}
