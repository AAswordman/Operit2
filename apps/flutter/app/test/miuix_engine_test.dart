import 'dart:io';
import 'package:flutter/material.dart' as md;
import 'package:flutter/widgets.dart';
import 'package:flutter_miuix/miuix.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/miuix/frontend.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:operit_ui/operit_ui.dart';

const _forbidden = <Type>{
  md.MaterialApp,
  md.Material,
  md.Scaffold,
  md.ScaffoldMessenger,
  md.Theme,
  md.AnimatedTheme,
  md.TextField,
  md.TextFormField,
  md.InputDecorator,
  md.InkWell,
  md.InkResponse,
  md.IconButton,
  md.AlertDialog,
  md.Dialog,
  md.AppBar,
  md.FilledButton,
  md.TextButton,
  md.Switch,
  md.ListTile,
  md.CircularProgressIndicator,
  md.Tooltip,
  md.Card,
  md.SnackBar,
  md.BottomSheet,
  md.NavigationBar,
  md.PopupMenuItem,
};

void checkNoMaterialTree(WidgetTester tester) {
  for (final type in _forbidden) {
    expect(
      find.byType(type, skipOffstage: false),
      findsNothing,
      reason: 'Miuix tree contains forbidden component $type',
    );
  }
  expect(tester.takeException(), isNull);
}

void main() {
  test('Miuix source has no application Material imports', () {
    for (final file
        in Directory('lib/ui/miuix')
            .listSync(recursive: true)
            .whereType<File>()
            .where((file) => file.path.endsWith('.dart'))) {
      final source = file.readAsStringSync();
      expect(
        RegExp(
          r'''(?:import|export)\s+['"]package:flutter/material.dart''',
        ).hasMatch(source),
        isFalse,
        reason: file.path,
      );
    }
  });

  testWidgets('Miuix root does not mount its supplied Material child', (
    tester,
  ) async {
    var suppliedChildBuilt = false;
    final snapshot = ThemePreferenceSnapshot.fromJson({
      ...ThemePreferenceDefaults.snapshot.toJson(),
      'uiEngine': 'miuix',
    });
    await tester.pumpWidget(
      OperitTheme(
        initialThemePreferenceSnapshot: snapshot,
        initialThemeIsReady: true,
        unconfiguredChildEnabled: true,
        child: Builder(
          builder: (_) {
            suppliedChildBuilt = true;
            return const md.Scaffold();
          },
        ),
      ),
    );
    await tester.pump();
    expect(suppliedChildBuilt, isFalse);
    expect(find.byType(MiuixTheme), findsOneWidget);
    checkNoMaterialTree(tester);
  });

  testWidgets('Miuix loading root is a WidgetsApp tree', (tester) async {
    await tester.pumpWidget(
      const MiuixFrontend(
        mode: 'system',
        fontScale: 1,
        ready: false,
        status: 'Loading',
        retry: _noop,
        saveMode: _saveMode,
        saveScale: _saveScale,
        switchToMaterial: _noop,
      ),
    );
    await tester.pump();
    expect(find.byType(WidgetsApp), findsOneWidget);
    expect(find.byType(MiuixTheme), findsOneWidget);
    checkNoMaterialTree(tester);
  });
}

Future<void> _noop() async {}
Future<void> _saveMode(String _) async {}
Future<void> _saveScale(double _) async {}
