import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/features/settings/model/ApiKeyPoolEditor.dart';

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
);

final _findAddInput = find.byKey(const ValueKey('account-add-input'));

/// Exercises draft edits, eligibility validation, and explicit credential tests.
void main() {
  testWidgets('an account list needs one enabled key and adds it inline', (
    tester,
  ) async {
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
    expect(find.textContaining('Enable at least one'), findsOneWidget);
    await tester.enterText(_findAddInput, 'existing-single');
    await _tapAdd(tester);
    await tester.pump();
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
      await tester.enterText(
        _findAddInput,
        'fixture-original\nnew-a\nnew-b\nnew-a\n\n',
      );
      await _tapAdd(tester);
      await tester.pump();
      expect(state(key).entries.map((entry) => entry.key), [
        'fixture-original',
        'new-a',
        'new-b',
      ]);

      await tester.tap(find.byTooltip('Edit key').first);
      await tester.pumpAndSettle();
      await tester.enterText(
        find.byKey(const ValueKey('pool-key-input')),
        'rotated-key',
      );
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

  testWidgets('an account is renamed in place', (tester) async {
    final key = GlobalKey<_HarnessState>();
    await tester.pumpWidget(_Harness(key: key, entries: [_entry('a')]));
    await tester.tap(find.byKey(const ValueKey('account-name-a')));
    await tester.pump();
    await tester.enterText(
      find.byKey(const ValueKey('account-rename-a')),
      'Team',
    );
    await tester.testTextInput.receiveAction(TextInputAction.done);
    await tester.pump();
    expect(state(key).entries.single.name, 'Team');
    expect(state(key).entries.single.usageCount, 7);
    expect(find.text('Team'), findsOneWidget);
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
      await tester.tap(find.text('Test untested keys'));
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
      await tester.tap(find.text('Reset key health'));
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

_HarnessState state(GlobalKey<_HarnessState> key) => key.currentState!;

/// Brings the inline add button into the viewport before tapping it.
Future<void> _tapAdd(WidgetTester tester) async {
  final button = find.byTooltip('Add key');
  await tester.ensureVisible(button);
  await tester.pump();
  await tester.tap(button);
}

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
  Widget build(BuildContext context) => MaterialApp(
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
  );
}
