import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/host/RuntimeInputDialog.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';

/// Mounts the same root navigator used by the interactive owner.
Future<void> mount(WidgetTester tester) async {
  await tester.pumpWidget(
    MaterialApp(
      theme: ThemeData(splashFactory: NoSplash.splashFactory),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: SizedBox(key: RuntimeInputDialog.anchor),
    ),
  );
}

const form = {
  'server': 'planner',
  'kind': 'form',
  'data': {
    'message': 'Choose a room',
    'schema': {
      'type': 'object',
      'required': ['count', 'kind'],
      'properties': {
        'count': {'type': 'integer', 'minimum': 1},
        'kind': {
          'type': 'string',
          'enum': ['single', 'double'],
        },
        'note': {'type': 'string'},
      },
    },
  },
};

/// Checks typed responses and that consent cannot be inferred from dismissal.
void main() {
  testWidgets('a validated form returns only entered fields', (tester) async {
    await mount(tester);
    final reply = RuntimeInputDialog.request('form', form);
    await tester.pumpAndSettle();
    expect(find.textContaining('planner'), findsOneWidget);
    await tester.enterText(find.byType(TextFormField).first, '0');
    await tester.tap(find.text('Allow'));
    await tester.pumpAndSettle();
    expect(find.text('Check this value.'), findsOneWidget);
    await tester.enterText(find.byType(TextFormField).first, '2');
    await tester.tap(find.text('double'));
    await tester.tap(find.text('Allow'));
    await tester.pumpAndSettle();
    expect(await reply, {
      'action': 'accept',
      'content': {'count': 2, 'kind': 'double'},
    });
  });
  testWidgets('malformed or sensitive forms are declined before display', (
    tester,
  ) async {
    await mount(tester);
    for (final field in [
      {'type': 'array'},
      {'type': 'string', 'format': 'password'},
    ]) {
      expect(
        await RuntimeInputDialog.request('input', {
          'kind': 'form',
          'data': {
            'message': 'details',
            'schema': {
              'type': 'object',
              'properties': {'item': field},
            },
          },
        }),
        {'action': 'decline'},
      );
    }
    expect(find.byType(AlertDialog), findsNothing);
  });
  for (final action in ['Decline', 'Cancel']) {
    testWidgets('$action never returns partial inputs', (tester) async {
      await mount(tester);
      final reply = RuntimeInputDialog.request('form', form);
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(TextFormField).first, '2');
      await tester.tap(find.text(action));
      await tester.pumpAndSettle();
      expect(await reply, {'action': action.toLowerCase()});
    });
  }
  testWidgets('withdrawal closes only the matching prompt', (tester) async {
    await mount(tester);
    final first = RuntimeInputDialog.request('first', form);
    await tester.pumpAndSettle();
    final second = RuntimeInputDialog.request('second', {
      ...form,
      'server': 'other',
    });
    await tester.pumpAndSettle();
    RuntimeInputDialog.dismiss('first');
    await tester.pumpAndSettle();
    expect(await first, {'action': 'cancel'});
    expect(find.textContaining('other'), findsOneWidget);
    RuntimeInputDialog.dismissAll();
    await tester.pumpAndSettle();
    expect(await second, {'action': 'cancel'});
    expect(find.byType(AlertDialog), findsNothing);
  });
  for (final kind in ['roots', 'sampling', 'result']) {
    testWidgets('$kind times out without consent', (tester) async {
      await mount(tester);
      final reply = RuntimeInputDialog.request('input', {
        'kind': kind,
        'server': 'planner',
        'data': {'preview': 'sample'},
      });
      await tester.pumpAndSettle();
      expect(find.textContaining('sample'), findsOneWidget);
      await tester.pump(const Duration(seconds: 111));
      await tester.pumpAndSettle();
      expect(await reply, {'action': 'cancel'});
    });
  }
}
