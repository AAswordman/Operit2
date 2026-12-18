import 'dart:async';
import 'dart:typed_data';
import 'dart:ui' show SemanticsAction, SemanticsActionEvent;

import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart';
import 'package:operit2/ui/features/packages/dialogs/SkillImportDialog.dart';

void main() {
  testWidgets(
    'attachment removal names the selected file and removes only it',
    (tester) async {
      final semantics = tester.ensureSemantics();
      final originalSelector = FileSelectorPlatform.instance;
      FileSelectorPlatform.instance = _ZipSelector();
      addTearDown(() => FileSelectorPlatform.instance = originalSelector);
      try {
        await tester.pumpWidget(
          MaterialApp(
            locale: const Locale('zh'),
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            supportedLocales: AppLocalizations.supportedLocales,
            home: Scaffold(
              body: Builder(
                builder: (context) => TextButton(
                  onPressed: () => showDialog<void>(
                    context: context,
                    builder: (_) => SkillImportDialog(
                      clients: GeneratedCoreProxyClients(
                        _SkillImportBridge([]),
                      ),
                    ),
                  ),
                  child: const Text('Open import'),
                ),
              ),
            ),
          ),
        );
        await tester.tap(find.text('Open import'));
        await tester.pumpAndSettle();
        await tester.tap(
          find.text(
            AppLocalizations.of(
              tester.element(find.byType(SkillImportDialog)),
            )!.skillImportDirect,
          ),
        );
        await tester.pumpAndSettle();
        final l10n = AppLocalizations.of(
          tester.element(find.byType(SkillImportDialog)),
        )!;
        await tester.ensureVisible(find.text(l10n.addAttachment));
        await tester.tap(find.text(l10n.addAttachment));
        await tester.pumpAndSettle();
        final remove = find.byTooltip(l10n.removeAttachment('brief.txt'));
        await tester.ensureVisible(remove);
        await tester.pumpAndSettle();
        expect(remove, findsOneWidget);
        expect(
          tester.getSemantics(remove),
          isSemantics(
            tooltip: l10n.removeAttachment('brief.txt'),
            isButton: true,
            hasEnabledState: true,
            isEnabled: true,
            hasTapAction: true,
          ),
        );
        tester.binding.performSemanticsAction(
          SemanticsActionEvent(
            type: SemanticsAction.tap,
            viewId: tester.view.viewId,
            nodeId: tester.getSemantics(remove).id,
          ),
        );
        await tester.pumpAndSettle();
        expect(find.text('brief.txt'), findsNothing);
        expect(
          find.byTooltip(l10n.removeAttachment('brief.txt')),
          findsNothing,
        );
        expect(find.text('notes.md'), findsOneWidget);
        expect(
          find.byTooltip(l10n.removeAttachment('notes.md')),
          findsOneWidget,
        );
      } finally {
        await tester.pumpWidget(const SizedBox.shrink());
        semantics.dispose();
      }
    },
  );

  testWidgets('ZIP import applies the chosen scope to every new skill', (
    tester,
  ) async {
    final bridge = _SkillImportBridge(['alpha', 'beta']);
    final result = await _importZip(tester, bridge);

    expect(result?.message, bridge.message);
    expect(bridge.scopedSkills, {'alpha': 'space', 'beta': 'space'});
    expect(bridge.scopedSkills, isNot(contains('existing')));
    expect(find.byType(SkillImportDialog), findsNothing);
  });

  testWidgets('partial ZIP success preserves the import report', (
    tester,
  ) async {
    final bridge = _SkillImportBridge(['alpha'])
      ..message = 'Imported 1 skills; failed: 1\nSkill beta already exists';
    final result = await _importZip(tester, bridge);

    expect(result?.message, bridge.message);
    expect(bridge.scopedSkills, {'alpha': 'space'});
  });

  testWidgets('copied skill reports its load error without the description', (
    tester,
  ) async {
    final bridge = _SkillImportBridge([])
      ..message = 'Imported skill: neat-freak - A very long skill description'
      ..loadErrors = {
        'neat-freak': 'Skill content does not match its registered location',
      };
    final result = await _importZip(tester, bridge);

    expect(result, isNull);
    expect(bridge.scopedSkills, isEmpty);
    expect(find.byType(SkillImportDialog), findsOneWidget);
    expect(
      find.textContaining(
        'Skill content does not match its registered location',
      ),
      findsOneWidget,
    );
    expect(find.textContaining('A very long skill description'), findsNothing);
    expect(find.textContaining('Bad state:'), findsNothing);
  });

  testWidgets(
    'success report without a loaded skill stays open with a short error',
    (tester) async {
      final bridge = _SkillImportBridge(
        [],
      )..message = 'Imported skill: neat-freak - A very long skill description';
      final result = await _importZip(tester, bridge);

      expect(result, isNull);
      expect(bridge.scopedSkills, isEmpty);
      expect(find.byType(SkillImportDialog), findsOneWidget);
      expect(find.textContaining('技能文件已导入，但未能加载'), findsOneWidget);
      expect(
        find.textContaining('A very long skill description'),
        findsNothing,
      );
    },
  );

  testWidgets('a ZIP with no imported skills stays open and shows the error', (
    tester,
  ) async {
    final bridge = _SkillImportBridge([])
      ..message = 'No SKILL.md found in the imported zip'
      ..loadErrors = {'unrelated': 'An existing skill is broken'};
    final result = await _importZip(tester, bridge);

    expect(result, isNull);
    expect(bridge.scopedSkills, isEmpty);
    expect(find.byType(SkillImportDialog), findsOneWidget);
    expect(find.textContaining(bridge.message), findsOneWidget);
    expect(find.textContaining('An existing skill is broken'), findsNothing);
  });
}

Future<SkillImportResult?> _importZip(
  WidgetTester tester,
  _SkillImportBridge bridge,
) async {
  final originalSelector = FileSelectorPlatform.instance;
  FileSelectorPlatform.instance = _ZipSelector();
  addTearDown(() => FileSelectorPlatform.instance = originalSelector);
  SkillImportResult? result;
  await tester.pumpWidget(
    MaterialApp(
      locale: const Locale('zh'),
      localizationsDelegates: AppLocalizations.localizationsDelegates,
      supportedLocales: AppLocalizations.supportedLocales,
      home: Scaffold(
        body: Builder(
          builder: (context) => TextButton(
            onPressed: () async {
              result = await showDialog<SkillImportResult>(
                context: context,
                builder: (_) => SkillImportDialog(
                  clients: GeneratedCoreProxyClients(bridge),
                ),
              );
            },
            child: const Text('Open import'),
          ),
        ),
      ),
    ),
  );
  await tester.tap(find.text('Open import'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('ZIP'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('选择 ZIP 文件'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('导入'));
  await tester.pumpAndSettle();
  await tester.tap(find.text('设备空间'));
  await tester.pumpAndSettle();
  return result;
}

class _ZipSelector extends FileSelectorPlatform {
  @override
  Future<XFile?> openFile({
    List<XTypeGroup>? acceptedTypeGroups,
    String? initialDirectory,
    String? confirmButtonText,
  }) async => XFile('/tmp/skills.zip');

  @override
  Future<List<XFile>> openFiles({
    List<XTypeGroup>? acceptedTypeGroups,
    String? initialDirectory,
    String? confirmButtonText,
  }) async => [XFile('/tmp/brief.txt'), XFile('/tmp/notes.md')];
}

class _SkillImportBridge extends OperitRuntimeBridge {
  _SkillImportBridge(this.newSkills);

  final List<String> newSkills;
  final Map<String, String> scopedSkills = {};
  bool imported = false;
  String message = 'Imported 2 skills; failed: 0';
  Map<String, String> loadErrors = {};

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    final Object? result;
    switch (request.methodName) {
      case 'getAvailableSkillPackages':
        result = {
          for (final id in ['existing', if (imported) ...newSkills])
            id: SkillPackage(
              name: id,
              description: '',
              directory: '/operitapp/data/extensions/device/skills/$id',
              skillFile:
                  '/operitapp/data/extensions/device/skills/$id/SKILL.md',
            ).toJson(),
        };
      case 'getSkillLoadErrors':
        result = loadErrors;
      case 'importSkillFromZip':
        expect((request.args as Map)['zipFile'], '/tmp/skills.zip');
        imported = true;
        result = message;
      case 'setExtensionScope':
        final args = request.args as Map;
        expect(args['kind'], 'skill');
        scopedSkills[args['id'] as String] = args['scope'] as String;
        result = null;
      default:
        throw UnsupportedError('Unexpected Core call: ${request.methodName}');
    }
    return encodeCoreLink({'Ok': result});
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      const Stream.empty();
}
