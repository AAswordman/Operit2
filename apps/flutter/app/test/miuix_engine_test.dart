import 'dart:io';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';
import 'package:operit2/ui/features/onboarding/OnboardingAgreement.dart';
import 'package:operit2/ui/miuix/controls.dart';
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
  testWidgets(
    'ready session, navigation, editor and modal trees stay isolated',
    (tester) async {
      tester.view.physicalSize = const Size(390, 844);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      final model = _Chat();
      var toggled = false;
      await tester.pumpWidget(
        _app(
          model,
          switchBack: () async {
            toggled = true;
          },
        ),
      );
      await tester.pumpAndSettle();
      checkNoMaterialTree(tester);
      expect(find.byType(MiuixScaffold), findsOneWidget);
      await tester.enterText(find.byType(EditableText), 'hello');
      await tester.tap(
        find.byWidgetPredicate((w) => w is OsAction && w.primary),
      );
      await tester.pumpAndSettle();
      expect(model.sent, ['thread:hello']);
      await tester.enterText(find.byType(EditableText), 'draft');
      for (final index in [1, 2, 3]) {
        tester
            .widget<MiuixGlassNavigationBar>(
              find.byType(MiuixGlassNavigationBar),
            )
            .onSelect
            ?.call(index);
        await tester.pump();
        await tester.pump(const Duration(milliseconds: 55));
        checkNoMaterialTree(tester);
        await tester.pumpAndSettle();
        checkNoMaterialTree(tester);
      }
      expect(find.byType(MiuixGlassSegmentedTabRow), findsNWidgets(2));
      await tester.tap(find.text('应用语言'));
      await tester.pumpAndSettle();
      checkNoMaterialTree(tester);
      expect(find.text('English'), findsOneWidget);
      await tester.tapAt(const Offset(10, 10));
      await tester.pumpAndSettle();
      tester
          .widget<MiuixGlassSegmentedTabRow>(
            find.byType(MiuixGlassSegmentedTabRow).first,
          )
          .onSelect
          ?.call(0);
      await tester.pumpAndSettle();
      expect(toggled, isTrue);
      await tester.pumpWidget(const SizedBox.shrink());
    },
  );
  testWidgets('busy composer delivers the wait action through Core', (
    tester,
  ) async {
    final model = _Chat()..busy = true;
    await tester.pumpWidget(_app(model));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 800));
    await tester.pump(const Duration(milliseconds: 800));
    await tester.enterText(find.byType(EditableText), 'pending');
    await tester.tap(find.byWidgetPredicate((w) => w is OsAction && w.primary));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 700));
    checkNoMaterialTree(tester);
    await tester.tap(find.text('等待发送'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));
    expect(model.sent, ['wait:pending']);
    await tester.pumpWidget(const SizedBox.shrink());
  });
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

class _History extends Fake implements GeneratedChatRuntimeHolderMainCoreProxy {
  @override
  Stream<List<core.ChatHistoryListItem>> chatHistoryListItemsFlow() =>
      Stream.value(const [
        core.ChatHistoryListItem(
          id: 'thread',
          title: 'Test thread',
          updatedAt: '2026-12-31',
          displayOrder: 0,
          workspaceId: null,
          workspaceName: null,
          locked: false,
          pinned: false,
        ),
      ]);
}

class _Store extends Fake
    implements GeneratedPreferencesPreferenceStorageManagerCoreProxy {
  @override
  Future<Object?> getPreference({
    required String fileName,
    required String key,
  }) async => OnboardingAgreement.version;
}

class _Packages extends Fake
    implements GeneratedApplicationPackageManagerCoreProxy {
  @override
  Future<Map<String, core.ToolPackage>> getTopLevelAvailablePackages() async =>
      {};
  @override
  Future<List<String>> getEnabledPackageNames() async => [];
}

class _Application extends Fake implements GeneratedApplicationCoreProxy {
  @override
  GeneratedApplicationPackageManagerCoreProxy packageManager() => _Packages();
}

class _Clients extends Fake implements GeneratedCoreProxyClients {
  @override
  GeneratedPreferencesPreferenceStorageManagerCoreProxy
  get preferencesPreferenceStorageManager => _Store();
  @override
  GeneratedApplicationCoreProxy get application => _Application();
}

class _Chat extends Fake implements ChatViewModel {
  final sent = <String>[];
  bool busy = false;
  @override
  final clients = _Clients();
  @override
  final chatCore = _History();
  @override
  Stream<String?> watchCurrentChatId() => Stream.value('thread');
  @override
  Stream<core.ChatToastEvent?> watchToastEvent() => const Stream.empty();
  @override
  Future<List<AttachmentInfo>> attachments(String? chatId) async => [];
  @override
  Stream<ChatWindowUpdate> watchChatWindow(
    String id, {
    Stopwatch? timer,
    void Function(List<ChatUiMessage>)? onFirstMessages,
  }) => Stream.value((
    messages: const <ChatUiMessage>[],
    state: core.ChatState(
      currentChatId: id,
      chatExists: true,
      currentChatTitle: 'Test thread',
      currentWorkspacePath: null,
      isLoading: busy,
      inputProcessingState: core.InputProcessingState.idle(),
      hasOlderDisplayHistory: false,
      hasNewerDisplayHistory: false,
      isLoadingDisplayWindow: false,
      pendingQueueMessages: const [],
      isPendingQueueExpanded: false,
      toolPermissionRequests: const [],
    ),
  ));
  @override
  Future<void> dispatchChatInputChanged({
    required String? chatId,
    required String text,
    required int selectionStart,
    required int selectionEnd,
    required int attachmentCount,
  }) async {}
  @override
  Future<ChatInputSubmitDecision?> dispatchChatInputSubmitRequested({
    required String? chatId,
    required String text,
    required int selectionStart,
    required int selectionEnd,
    required List<AttachmentInfo> attachments,
    required int? replyToMessageTimestamp,
  }) async => null;
  @override
  Future<void> sendUserMessage(
    String text, {
    ChatUiMessage? replyToMessage,
    required String chatIdOverride,
    required List<AttachmentInfo> attachments,
    required bool fromComposer,
  }) async {
    sent.add('$chatIdOverride:$text');
  }

  @override
  Future<void> waitForToolMessage({
    required String chatId,
    required String messageText,
    required List<AttachmentInfo> attachments,
    required ChatUiMessage? replyToMessage,
    required bool fromComposer,
  }) async {
    sent.add('wait:$messageText');
  }
}

Widget _app(_Chat model, {Future<void> Function()? switchBack}) =>
    MiuixFrontend(
      mode: 'system',
      locale: const Locale('zh'),
      fontScale: 1,
      ready: true,
      status: '',
      retry: () async {},
      saveMode: (_) async {},
      saveScale: (_) async {},
      switchToMaterial: switchBack ?? () async {},
      model: model,
    );
