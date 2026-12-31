import 'dart:convert';
import 'dart:io';

import 'package:flutter/services.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart'
    show UserPreferencesManager;
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart' as core;
import 'package:operit2/ui/features/chat/viewmodel/ChatViewModel.dart';
import 'package:operit2/ui/features/onboarding/OnboardingAgreement.dart';
import 'package:operit2/ui/miuix/controls.dart';
// Same SDK types as the host, including Flutter versions before the split.
// ignore: deprecated_member_use
import 'package:flutter/material.dart' as md;
import 'package:flutter/widgets.dart';
import 'package:flutter_miuix/miuix.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/ui/miuix/frontend.dart';
import 'package:operit2/ui/miuix/reply.dart';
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
  md.NavigationRail,
  md.BottomNavigationBar,
  md.FloatingActionButton,
  md.PopupMenuButton,
  md.MenuItemButton,
  md.DropdownButton,
  md.Slider,
  md.LinearProgressIndicator,
  md.Divider,
  md.SnackBarAction,
  md.PopupMenuItem,
};

void checkNoMaterialTree(WidgetTester tester) {
  // allElements includes offstage routes, overlays and nested navigators.
  for (final element in tester.allElements) {
    final w = element.widget;
    if (_forbidden.contains(w.runtimeType) ||
        w is md.ButtonStyleButton ||
        w is md.InkResponse ||
        w is md.PopupMenuEntry ||
        w is md.PopupMenuButton ||
        w is md.DropdownButton ||
        w is md.ProgressIndicator ||
        w is MiuixGlassNavigationBar ||
        w is MiuixPopupHost) {
      fail('Unexpected ${w.runtimeType}: ${element.debugGetCreatorChain(12)}');
    }
    if (w is Navigator || w is EditableText) {
      expect(ModalRoute.of(element), isNot(isA<md.MaterialPageRoute>()));
      expect(element.findAncestorWidgetOfExactType<md.Material>(), isNull);
    }
  }
  expect(tester.takeException(), isNull);
}

void main() {
  test(
    'Material remains the default; Miuix ignores Material palette data',
    () async {
      expect(ThemePreferenceDefaults.snapshot.usesMiuixEngine, isFalse);
      final theme = OperitThemeController(
        preferencesManager: _Appearance(),
        onChanged: () {},
        saveStartupThemeMode: (_) async {},
      );
      addTearDown(theme.dispose);
      await theme.start();
      expect(theme.themeLoadError, isNull);
      expect(theme.themePreferenceSnapshot.usesMiuixEngine, isTrue);
    },
  );

  test('reply snapshots, rollback and deltas expose only visible text', () {
    final projection = ReplyProjection();
    String? apply(String type, [core.AiResponseEvent? change]) =>
        projection.apply(
          core.MarkdownStreamEvent(
            chatId: 'thread',
            eventType: type,
            value: change == null ? null : jsonEncode(change.toJson()),
          ),
        );
    String? append(
      String text, [
      core.MessagePartKind kind = core.MessagePartKind.markdown,
    ]) => apply(
      'messageEvent',
      core.AiResponseEvent.textDelta(partId: kind.name, kind: kind, text: text),
    );
    expect(apply('messageSnapshotStart'), isNull);
    expect(append('hidden', core.MessagePartKind.thinking), isNull);
    expect(append('Hello'), isNull);
    expect(apply('messageSnapshotEnd'), 'Hello');
    apply('messageEvent', core.AiResponseEvent.checkpoint(value: 'one'));
    expect(append(' draft'), 'Hello draft');
    expect(
      apply('messageEvent', core.AiResponseEvent.restore(value: 'one')),
      'Hello',
    );
    expect(append('!'), 'Hello!');
  });

  testWidgets('first launch only opens chat after saving agreement in Core', (
    tester,
  ) async {
    final model = _Chat();
    final store = model.clients.preferencesPreferenceStorageManager;
    store.accepted = null;
    await tester.pumpWidget(_app(model));
    await tester.pumpAndSettle();
    expect(find.text('用户协议与隐私政策'), findsOneWidget);
    expect(find.byType(EditableText), findsNothing);
    checkNoMaterialTree(tester);
    await tester.tap(find.text('同意'));
    await tester.pumpAndSettle();
    expect(store.accepted, OnboardingAgreement.version);
    expect(
      tester.state<NavigatorState>(find.byType(Navigator)).canPop(),
      isFalse,
    );
    expect(find.byType(EditableText), findsOneWidget);
    checkNoMaterialTree(tester);
  });

  testWidgets('editor selection overlay uses the Miuix toolbar', (
    tester,
  ) async {
    await tester.pumpWidget(_app(_Chat()));
    await tester.pumpAndSettle();
    final editor = find.byType(EditableText);
    await tester.enterText(editor, 'hello world');
    await tester.pumpAndSettle();
    await tester.longPressAt(tester.getTopLeft(editor) + const Offset(10, 10));
    await tester.pumpAndSettle();
    expect(find.text('全选'), findsOneWidget);
    checkNoMaterialTree(tester);
    await tester.tap(find.text('全选'));
    await tester.pumpAndSettle();
    expect(
      tester.widget<EditableText>(editor).controller.selection,
      const TextSelection(baseOffset: 0, extentOffset: 11),
    );
    checkNoMaterialTree(tester);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets(
    'detached chat has no main navigation or Material route fallback',
    (tester) async {
      await tester.pumpWidget(_app(_Chat(), detached: true));
      await tester.pumpAndSettle();
      expect(find.byType(EditableText), findsOneWidget);
      for (final destination in Destination.values) {
        expect(find.byKey(ValueKey(destination)), findsNothing);
      }
      final app = tester.widget<WidgetsApp>(find.byType(WidgetsApp));
      expect(app.routes, isEmpty);
      expect(app.onGenerateRoute, isNull);
      expect(app.onUnknownRoute, isNull);
      expect(
        () => tester
            .state<NavigatorState>(find.byType(Navigator))
            .pushNamed('/settings/material-only'),
        throwsFlutterError,
      );
      await tester.pumpAndSettle();
      checkNoMaterialTree(tester);
    },
  );

  testWidgets(
    'quote, attachment and draft survive a round trip through history',
    (tester) async {
      final model = _Chat()..messages = [_message];
      final messenger = tester.binding.defaultBinaryMessenger;
      messenger.setMockMethodCallHandler(
        SystemChannels.platform,
        (call) async =>
            call.method == 'Clipboard.getData' ? {'text': 'snippet'} : null,
      );
      addTearDown(
        () => messenger.setMockMethodCallHandler(SystemChannels.platform, null),
      );
      await tester.pumpWidget(_app(model));
      await tester.pumpAndSettle();
      await tester.longPress(find.text('original'));
      await tester.pumpAndSettle();
      checkNoMaterialTree(tester);
      await tester.tap(find.text('回复'));
      await tester.pumpAndSettle();
      await tester.tap(
        find.byWidgetPredicate((w) => w is OsAction && w.label == '添加附件'),
      );
      await tester.pumpAndSettle();
      checkNoMaterialTree(tester);
      await tester.tap(find.text('粘贴文本'));
      await tester.pumpAndSettle();
      expect(model.files.single.content, 'snippet');
      await tester.enterText(find.byType(EditableText), 'answer');
      await tester.tap(find.byKey(const ValueKey(Destination.history)));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Test thread'));
      await tester.pumpAndSettle();
      expect(find.text('回复 · original'), findsOneWidget);
      await tester.tap(find.text('snippet.txt'));
      await tester.pumpAndSettle();
      expect(find.text('text/plain · 7 B'), findsOneWidget);
      checkNoMaterialTree(tester);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      await tester.tap(
        find.byWidgetPredicate((w) => w is OsAction && w.primary),
      );
      await tester.pumpAndSettle();
      expect(model.sent, ['thread:answer']);
      expect(model.replyTimestamp, _message.timestamp);
      expect(model.submittedReply, same(_message));
      expect(model.submittedFiles.single.content, 'snippet');
      expect(find.text('回复 · original'), findsNothing);
      expect(find.text('snippet.txt'), findsNothing);
      checkNoMaterialTree(tester);
    },
  );

  testWidgets(
    'wide layout: lock history, filter packages, open details and toggle',
    (tester) async {
      final model = _Chat();
      await tester.pumpWidget(_app(model));
      await tester.pumpAndSettle();
      await tester.tap(find.byKey(const ValueKey(Destination.history)));
      await tester.pumpAndSettle();
      await tester.longPress(find.text('Test thread'));
      await tester.pumpAndSettle();
      checkNoMaterialTree(tester);
      await tester.tap(find.text('锁定'));
      await tester.pumpAndSettle();
      expect(model.chatCore.locked, 'thread');
      await tester.tap(find.byKey(const ValueKey(Destination.tools)));
      await tester.pumpAndSettle();
      await tester.enterText(find.byType(EditableText), 'unmatched');
      await tester.pumpAndSettle();
      expect(find.text('Demo'), findsNothing);
      await tester.enterText(find.byType(EditableText), 'lookup');
      await tester.pumpAndSettle();
      expect(find.text('Demo'), findsOneWidget);
      await tester.tap(
        find.byWidgetPredicate((w) => w is OsAction && w.label == '展开工具详情'),
      );
      await tester.pumpAndSettle();
      expect(find.text('lookup'), findsNWidgets(2));
      checkNoMaterialTree(tester);
      await tester.binding.handlePopRoute();
      await tester.pumpAndSettle();
      await tester.tap(find.byType(MiuixSwitch));
      await tester.pumpAndSettle();
      expect(model.clients.application.packages.enabled, ['demo']);
      expect(
        tester.state<NavigatorState>(find.byType(Navigator)).canPop(),
        isFalse,
      );
      expect(
        tester.widget<MiuixSwitch>(find.byType(MiuixSwitch)).value,
        isTrue,
      );
      checkNoMaterialTree(tester);
    },
  );

  testWidgets('provider sheet hides credentials and asks before deleting', (
    tester,
  ) async {
    final model = _Chat();
    await tester.pumpWidget(_app(model));
    await tester.pumpAndSettle();
    await tester.tap(find.byKey(const ValueKey(Destination.settings)));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('LLM 供应商'));
    await tester.tap(find.text('LLM 供应商'));
    await tester.pumpAndSettle();
    await tester.tap(find.text('Demo provider'));
    await tester.pumpAndSettle();
    expect(
      find.textContaining('private-value', skipOffstage: false),
      findsNothing,
    );
    expect(find.text('1 个 Key'), findsOneWidget);
    checkNoMaterialTree(tester);
    await tester.tap(find.text('删除供应商'));
    await tester.pumpAndSettle();
    expect(model.clients.preferencesModelConfigManager.deleted, isNull);
    checkNoMaterialTree(tester);
    await tester.tap(find.text('删除供应商'));
    await tester.pumpAndSettle();
    expect(model.clients.preferencesModelConfigManager.deleted, 'demo');
  });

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
      for (final destination in [
        Destination.history,
        Destination.tools,
        Destination.settings,
      ]) {
        await tester.tap(find.byKey(ValueKey(destination)));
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
      await tester.tap(find.byKey(const ValueKey(Destination.chat)));
      await tester.pumpAndSettle();
      expect(
        tester.widget<EditableText>(find.byType(EditableText)).controller.text,
        'draft',
      );
      await tester.tap(find.byKey(const ValueKey(Destination.settings)));
      await tester.pumpAndSettle();
      await tester.tap(find.text('Miuix OS4'));
      await tester.pumpAndSettle();
      expect(toggled, isFalse);
      await tester.tap(find.text('Material').last);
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
  test('Only approved non-UI dependencies can enter the Miuix frontend', () {
    const allowed = {
      'package:flutter/gestures.dart',
      'package:flutter/physics.dart',
      'package:flutter/services.dart',
      'package:flutter/widgets.dart',
      'package:flutter_miuix/miuix.dart',
      '../../core/host/IncomingAttachmentService.dart',
      '../../core/host/SelectedFileInput.dart',
      '../../core/notifications/NotificationActivationService.dart',
      '../../core/proxy/generated/CoreProxyModels.g.dart',
      '../../data/preferences/UserPreferencesManager.dart',
      '../../l10n/AppLocalization.dart',
      '../features/chat/viewmodel/ChatViewModel.dart',
      '../features/onboarding/OnboardingAgreement.dart',
    };
    for (final file
        in Directory('lib/ui/miuix')
            .listSync(recursive: true)
            .whereType<File>()
            .where((file) => file.path.endsWith('.dart'))) {
      final source = file.readAsStringSync();
      for (final directive in RegExp(
        r'''\b(?:import|export|part)\s+[^;]+;''',
      ).allMatches(source)) {
        for (final uri in RegExp(
          r'''['"]([^'"]+)['"]''',
        ).allMatches(directive[0]!)) {
          final path = uri[1]!;
          if (path.startsWith('dart:') ||
              !path.contains('/') && !path.contains(':')) {
            continue;
          }
          expect(allowed, contains(path), reason: file.path);
        }
      }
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

class _Appearance extends Fake implements UserPreferencesManager {
  @override
  Future<ThemePreferenceSnapshot> resolveThemePreferenceSnapshot() async =>
      ThemePreferenceSnapshot.fromJson({
        ...ThemePreferenceDefaults.snapshot.toJson(),
        'uiEngine': 'miuix',
        'themePaletteJson': 'invalid',
      });
  @override
  Stream<ThemePreferenceSnapshot> themePreferenceSnapshotFlow() =>
      const Stream.empty();
}

const _message = core.ChatMessage(
  sender: 'user',
  timestamp: 42,
  roleName: '',
  parts: [
    core.MessagePart(
      partId: 'a',
      sequence: 0,
      kind: core.MessagePartKind.markdown,
      content: 'original',
      toolCallId: null,
      toolName: null,
      attributes: {},
    ),
  ],
  pluginExtensions: {},
  selectedVariantIndex: 0,
  variantCount: 1,
  provider: '',
  modelName: '',
  inputTokens: 0,
  outputTokens: 0,
  cachedInputTokens: 0,
  sentAt: 0,
  outputDurationMs: 0,
  waitDurationMs: 0,
  completedAt: 0,
  displayMode: core.ChatMessageDisplayMode.normal,
  isFavorite: false,
  contentStream: null,
);

class _History extends Fake implements GeneratedChatRuntimeHolderMainCoreProxy {
  String? locked;
  @override
  Future<void> updateChatLocked({
    required String chatId,
    required bool locked,
  }) async {
    this.locked = locked ? chatId : null;
  }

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
  Object? accepted = OnboardingAgreement.version;
  @override
  Future<Object?> getPreference({
    required String fileName,
    required String key,
  }) async => accepted;
  @override
  Future<void> setPreference({
    required String fileName,
    required String key,
    required Object? value,
  }) async {
    expect(fileName, 'onboarding_preferences');
    expect(key, 'accepted_agreement_version');
    accepted = value;
  }
}

class _Packages extends Fake
    implements GeneratedApplicationPackageManagerCoreProxy {
  final enabled = <String>[];
  @override
  Future<Map<String, core.ToolPackage>> getTopLevelAvailablePackages() async =>
      const {
        'demo': core.ToolPackage(
          name: 'demo',
          displayName: core.LocalizedText(values: {'en': 'Demo'}),
          description: core.LocalizedText(values: {'zh': '示例'}),
          category: 'test',
          author: [],
          tools: [
            core.PackageTool(
              name: 'lookup',
              description: core.LocalizedText(values: {'en': 'find a value'}),
              parameters: [],
              script: '',
              advice: false,
            ),
          ],
          states: [],
          env: [],
          isBuiltIn: true,
          enabledByDefault: false,
        ),
      };
  @override
  Future<List<String>> getEnabledPackageNames() async => enabled;
  @override
  Future<String> enablePackage({required String packageName}) async {
    enabled.add(packageName);
    return packageName;
  }
}

class _Application extends Fake implements GeneratedApplicationCoreProxy {
  final packages = _Packages();
  @override
  GeneratedApplicationPackageManagerCoreProxy packageManager() => packages;
}

class _Provider extends Fake implements core.ProviderProfile {
  @override
  String get id => 'demo';
  @override
  String get name => 'Demo provider';
  @override
  String get providerTypeId => 'demo';
  @override
  String get endpoint => 'https://example.org';
  @override
  String get apiKey => 'private-value';
  @override
  List<core.ApiKeyInfo> get apiKeyPool => const [];
  @override
  List<core.ModelProfile> get models => const [];
}

class _Providers extends Fake
    implements GeneratedPreferencesModelConfigManagerCoreProxy {
  String? deleted;
  @override
  Future<List<core.ProviderProfile>> getProviderProfiles() async => [
    _Provider(),
  ];
  @override
  Future<core.ProviderProfile> getProviderProfile({
    required String providerId,
  }) async => _Provider();
  @override
  Future<void> deleteProvider({required String providerId}) async {
    deleted = providerId;
  }
}

class _Clients extends Fake implements GeneratedCoreProxyClients {
  @override
  final _Store preferencesPreferenceStorageManager = _Store();
  @override
  final _Application application = _Application();
  @override
  final _Providers preferencesModelConfigManager = _Providers();
}

class _Chat extends Fake implements ChatViewModel {
  final sent = <String>[];
  List<ChatUiMessage> messages = const [];
  List<AttachmentInfo> files = const [], submittedFiles = const [];
  ChatUiMessage? submittedReply;
  int? replyTimestamp;
  bool busy = false;
  @override
  final _Clients clients = _Clients();
  @override
  final _History chatCore = _History();
  @override
  Stream<String?> watchCurrentChatId() => Stream.value('thread');
  @override
  Stream<core.ChatToastEvent?> watchToastEvent() => const Stream.empty();
  @override
  Future<List<AttachmentInfo>> attachments(String? chatId) async => files;
  @override
  Future<void> attachPastedText(String text) async {
    files = [
      AttachmentInfo(
        filePath: 'virtual',
        fileName: 'snippet.txt',
        mimeType: 'text/plain',
        fileSize: text.length,
        content: text,
      ),
    ];
  }

  @override
  Stream<ChatWindowUpdate> watchChatWindow(
    String id, {
    Stopwatch? timer,
    void Function(List<ChatUiMessage>)? onFirstMessages,
  }) => Stream.value((
    messages: messages,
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
  }) async {
    replyTimestamp = replyToMessageTimestamp;
    return null;
  }

  @override
  Future<void> sendUserMessage(
    String text, {
    ChatUiMessage? replyToMessage,
    required String chatIdOverride,
    required List<AttachmentInfo> attachments,
    required bool fromComposer,
  }) async {
    sent.add('$chatIdOverride:$text');
    submittedReply = replyToMessage;
    submittedFiles = attachments;
    files = const [];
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

Widget _app(
  _Chat model, {
  Future<void> Function()? switchBack,
  bool detached = false,
}) => MiuixFrontend(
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
  detachedChat: detached ? model : null,
);
