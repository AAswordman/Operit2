import 'dart:ui';

import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit_ui/operit_ui.dart';
import 'package:operit2/core/host/AppToastController.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:operit2/ui/common/ApiErrorText.dart';
import 'package:operit2/ui/common/AppToastHost.dart';
import 'package:operit2/ui/common/MacNoticeScaffoldMessenger.dart';

/// Verifies corner notices and snack-bar redirection.
void main() {
  setUp(AppToastController.instance.reset);

  tearDown(AppToastController.instance.reset);

  for (final initiallyVisible in [false, true]) {
    testWidgets(
      'notice ${initiallyVisible ? "exit" : "entry"} retains the application background and input',
      (tester) async {
        final controller = AppToastController.instance;
        final int? initialNotice = initiallyVisible
            ? controller.show('Already queued')
            : null;
        const mediaKey = ValueKey('background-media');
        await tester.pumpWidget(
          MaterialApp(
            builder: (context, child) => AppToastHost(
              child: LiquidGlassBackdrop(
                background: StatefulBuilder(
                  key: mediaKey,
                  builder: (context, setState) =>
                      const ColoredBox(color: Colors.teal),
                ),
                child: child!,
              ),
            ),
            home: const Scaffold(
              backgroundColor: Colors.transparent,
              body: TextField(),
            ),
          ),
        );
        await _pumpNotice(tester);
        await tester.enterText(find.byType(TextField), 'Keep this draft');
        final backdrop = tester.state(find.byType(LiquidGlassBackdrop));
        final media = tester.state(find.byKey(mediaKey));
        final input = tester.state(find.byType(EditableText));
        final int? queuedNotice;
        if (initialNotice == null) {
          queuedNotice = controller.show('Added to queue');
        } else {
          queuedNotice = null;
          controller.dismiss(initialNotice);
        }
        await _pumpNotice(tester);
        expect(tester.state(find.byType(LiquidGlassBackdrop)), same(backdrop));
        expect(tester.state(find.byKey(mediaKey)), same(media));
        expect(tester.state(find.byType(EditableText)), same(input));
        expect(find.text('Keep this draft'), findsOneWidget);
        final extra = controller.show('Another queued message');
        await _pumpNotice(tester);
        controller.dismiss(extra);
        if (queuedNotice != null) controller.dismiss(queuedNotice);
        await _pumpNotice(tester);
        expect(tester.state(find.byType(LiquidGlassBackdrop)), same(backdrop));
        expect(tester.state(find.byKey(mediaKey)), same(media));
        expect(tester.state(find.byType(EditableText)), same(input));
        expect(tester.takeException(), isNull);
        await tester.pumpWidget(const SizedBox.shrink());
      },
    );
  }

  testWidgets('dismissing a notice during child disposal waits for the frame', (
    tester,
  ) async {
    final controller = AppToastController.instance;
    final notice = controller.show('Chat notice');
    final showChild = ValueNotifier<bool>(true);
    addTearDown(showChild.dispose);
    await tester.pumpWidget(
      MaterialApp(
        home: AppToastHost(
          child: ValueListenableBuilder<bool>(
            valueListenable: showChild,
            builder: (context, visible, child) => visible
                ? _DismissNoticeOnDispose(noticeId: notice)
                : const SizedBox.shrink(),
          ),
        ),
      ),
    );
    await _pumpNotice(tester);
    expect(find.text('Chat notice'), findsOneWidget);

    showChild.value = false;
    await tester.pump();
    expect(tester.takeException(), isNull);
    expect(controller.notices.value, isEmpty);
    await _pumpNotice(tester);
    expect(find.text('Chat notice'), findsNothing);
    expect(tester.takeException(), isNull);
    await tester.pumpWidget(const SizedBox.shrink());
  });

  testWidgets('shows a host notice at the top-right of the window', (
    tester,
  ) async {
    final controller = AppToastController.instance;
    await tester.pumpWidget(
      const MaterialApp(
        home: AppToastHost(child: ColoredBox(color: Colors.white)),
      ),
    );

    controller.show('Frontend toast');
    await _pumpNotice(tester);

    expect(find.text('Frontend toast'), findsOneWidget);
    expect(find.text('Operit'), findsOneWidget);
    expect(find.byIcon(Icons.close), findsOneWidget);
    _expectTopRightNotice(tester, 'Frontend toast');

    await tester.tap(find.byIcon(Icons.close));
    await _pumpNotice(tester);

    expect(find.text('Frontend toast'), findsNothing);
  });

  testWidgets('toast and snack-bar notices are announced as live regions', (
    tester,
  ) async {
    final semantics = tester.ensureSemantics();
    const snackBarMessage = 'Model processing failed';
    const toastMessage = 'Update check completed';
    await tester.pumpWidget(
      MaterialApp(
        theme: ThemeData(
          useMaterial3: false,
          splashFactory: NoSplash.splashFactory,
        ),
        builder: (context, child) => Material(
          child: AppToastHost(child: MacNoticeScaffoldMessenger(child: child!)),
        ),
        home: Scaffold(
          body: Builder(
            builder: (context) => TextButton(
              onPressed: () => ScaffoldMessenger.of(
                context,
              ).showSnackBar(const SnackBar(content: Text(snackBarMessage))),
              child: const Text('Show model error'),
            ),
          ),
        ),
      ),
    );

    await tester.tap(find.text('Show model error'));
    await _pumpNotice(tester);
    expect(
      tester.getSemantics(find.text(snackBarMessage)),
      isSemantics(label: snackBarMessage, isLiveRegion: true),
    );

    AppToastController.instance.reset();
    await _pumpNotice(tester);
    AppToastController.instance.show(toastMessage);
    await _pumpNotice(tester);
    expect(
      tester.getSemantics(find.text(toastMessage)),
      isSemantics(label: toastMessage, isLiveRegion: true),
    );

    AppToastController.instance.reset();
    await _pumpNotice(tester);
    await tester.pumpWidget(const SizedBox.shrink());
    semantics.dispose();
  });

  testWidgets(
    'duplicate package snack bars show localized instructions and retain diagnostics',
    (tester) async {
      const original =
          'COMMAND_ERROR: PACKAGE_ALREADY_EXISTS: com.bluefish.prompt_bubbles';
      final language = ValueNotifier(const Locale('zh'));
      addTearDown(language.dispose);
      await tester.pumpWidget(
        ValueListenableBuilder<Locale>(
          valueListenable: language,
          builder: (context, locale, child) => MaterialApp(
            locale: locale,
            supportedLocales: AppLocalizations.supportedLocales,
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            builder: (context, child) => AppToastHost(child: child!),
            home: MacNoticeScaffoldMessenger(
              child: Scaffold(
                body: Builder(
                  builder: (context) => TextButton(
                    onPressed: () => ScaffoldMessenger.of(
                      context,
                    ).showSnackBar(const SnackBar(content: Text(original))),
                    child: const Text('Install'),
                  ),
                ),
              ),
            ),
          ),
        ),
      );
      await tester.tap(find.text('Install'));
      await _pumpNotice(tester);
      expect(find.text('该扩展已存在，无需重复添加。请到扩展管理中查看。'), findsOneWidget);
      expect(find.textContaining('COMMAND_ERROR'), findsNothing);
      expect(find.textContaining('com.bluefish'), findsNothing);
      expect(AppToastController.instance.notices.value.single.text, original);

      language.value = const Locale('en');
      await tester.pumpAndSettle();
      expect(
        find.textContaining('This extension already exists.'),
        findsOneWidget,
      );
      expect(find.textContaining('COMMAND_ERROR'), findsNothing);
      expect(tester.takeException(), isNull);
      await tester.tap(find.byIcon(Icons.close));
      await _pumpNotice(tester);
    },
  );

  testWidgets(
    'HTTP notices localize on language changes and retain selectable details',
    (tester) async {
      tester.view.physicalSize = const Size(393, 852);
      tester.view.devicePixelRatio = 1;
      addTearDown(tester.view.resetPhysicalSize);
      addTearDown(tester.view.resetDevicePixelRatio);
      const original =
          'request failed: 401 Unauthorized: '
          '{"error":{"message":"Authentication Fails (governor) '
          '(request_id: ea5fd864-18f4-46a2-8c77-c636a35dea70)",'
          '"type":"authentication_error","param":null,'
          '"code":"invalid_request_error"}}';
      final language = ValueNotifier(const Locale('zh'));
      addTearDown(language.dispose);
      await tester.pumpWidget(
        ValueListenableBuilder<Locale>(
          valueListenable: language,
          builder: (context, locale, child) => MaterialApp(
            locale: locale,
            supportedLocales: AppLocalizations.supportedLocales,
            localizationsDelegates: AppLocalizations.localizationsDelegates,
            builder: (context, child) => AppToastHost(child: child!),
            home: const Scaffold(),
          ),
        ),
      );
      final controller = AppToastController.instance;
      controller.show(original);
      await _pumpNotice(tester);
      final body = find.textContaining('HTTP 401：API Key 有误');
      expect(body, findsOneWidget);
      expect(controller.notices.value.single.text, original);
      expect(find.text('展开全文'), findsOneWidget);
      _expectTopRightNotice(tester, tester.widget<Text>(body).data!);

      await tester.tap(find.text('展开全文'));
      await tester.pump();
      final chineseContext = tester.element(find.byType(SelectableText));
      expect(
        tester.widget<SelectableText>(find.byType(SelectableText)).data,
        apiErrorText(original, AppLocalizations.of(chineseContext)!),
      );
      expect(tester.takeException(), isNull);

      language.value = const Locale('en');
      await tester.pumpAndSettle();
      final englishContext = tester.element(find.byType(SelectableText));
      final english = tester.widget<SelectableText>(
        find.byType(SelectableText),
      );
      expect(english.data, startsWith('HTTP 401'));
      expect(
        english.data,
        apiErrorText(original, AppLocalizations.of(englishContext)!),
      );
      expect(english.data, endsWith(original));
      expect(controller.notices.value, hasLength(1));
      expect(find.text('Collapse'), findsOneWidget);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('reasoning_content HTTP 400 notices guide provider selection', (
    tester,
  ) async {
    const original =
        'request failed: 400 Bad Request: '
        '{"error":{"message":"Missing reasoning_content field in the '
        'assistant message at index 2","type":"invalid_request_error"}}';
    await tester.pumpWidget(
      MaterialApp(
        locale: const Locale('zh'),
        supportedLocales: AppLocalizations.supportedLocales,
        localizationsDelegates: AppLocalizations.localizationsDelegates,
        builder: (context, child) => AppToastHost(child: child!),
        home: const Scaffold(),
      ),
    );
    AppToastController.instance.show(original, selectable: true);
    await _pumpNotice(tester);
    await tester.tap(find.text('展开全文'));
    await tester.pump();
    final body = tester.widget<SelectableText>(find.byType(SelectableText));
    expect(body.data, startsWith('HTTP 400：请使用支持思考回传的供应商\n'));
    expect(body.data, contains('DeepSeek、OpenAI 兼容'));
    expect(body.data, endsWith('原始错误：\n$original'));
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'snack bars become top-right notices and leave the bottom empty',
    (tester) async {
      await tester.pumpWidget(
        MaterialApp(
          home: AppToastHost(
            child: MacNoticeScaffoldMessenger(
              child: Scaffold(
                floatingActionButton: FloatingActionButton(
                  onPressed: () {},
                  child: const Icon(Icons.add),
                ),
                body: Builder(
                  builder: (context) {
                    return TextButton(
                      onPressed: () {
                        ScaffoldMessenger.of(
                          context,
                        ).showSnackBar(const SnackBar(content: Text('包已删除')));
                      },
                      child: const Text('notify'),
                    );
                  },
                ),
              ),
            ),
          ),
        ),
      );

      await tester.tap(find.text('notify'));
      await _pumpNotice(tester);

      expect(tester.takeException(), isNull);
      expect(find.byType(SnackBar), findsNothing);
      expect(find.text('包已删除'), findsOneWidget);
      _expectTopRightNotice(tester, '包已删除');

      ScaffoldMessenger.of(
        tester.element(find.text('notify')),
      ).hideCurrentSnackBar();
      await _pumpNotice(tester);

      expect(find.text('包已删除'), findsNothing);
    },
  );

  testWidgets(
    'long notices expand, stay alive, and allow copying the full text',
    (tester) async {
      final controller = AppToastController.instance;
      final message = List.generate(
        40,
        (index) => 'Failure detail $index',
      ).join('\n');
      await tester.pumpWidget(
        MaterialApp(
          builder: (context, child) => AppToastHost(child: child!),
          home: const Scaffold(body: Text('Application')),
        ),
      );
      controller.show(message, duration: const Duration(seconds: 2));
      await _pumpNotice(tester);
      expect(find.text('Expand'), findsOneWidget);
      expect(find.byType(SelectableText), findsNothing);
      final collapsedHeight = tester.getSize(find.text(message)).height;

      await tester.tap(find.text('Expand'));
      await tester.pump();
      expect(find.text('Collapse'), findsOneWidget);
      expect(
        tester.widget<SelectableText>(find.byType(SelectableText)).data,
        message,
      );
      expect(
        tester.getSize(find.byType(SingleChildScrollView)).height,
        greaterThan(collapsedHeight),
      );
      final mouse = await tester.createGesture(kind: PointerDeviceKind.mouse);
      await mouse.addPointer(location: Offset.zero);
      addTearDown(mouse.removePointer);
      await mouse.moveTo(tester.getCenter(find.text('Collapse')));
      await tester.pump();
      await mouse.moveTo(Offset.zero);
      await tester.pump(const Duration(seconds: 3));
      expect(controller.notices.value, hasLength(1));

      await tester.drag(
        find.byType(SingleChildScrollView),
        const Offset(0, -2000),
      );
      await tester.pumpAndSettle();
      expect(tester.takeException(), isNull);
      await tester.tap(find.text('Collapse'));
      await tester.pump();
      expect(find.text('Expand'), findsOneWidget);
      await tester.pump(const Duration(seconds: 3));
      await _pumpNotice(tester);
      expect(controller.notices.value, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('close tooltip works when the host sits above the navigator', (
    tester,
  ) async {
    var taps = 0;
    await tester.pumpWidget(
      MaterialApp(
        builder: (context, child) => AppToastHost(child: child!),
        home: TextButton(
          onPressed: () => taps += 1,
          child: const Text('under'),
        ),
      ),
    );

    AppToastController.instance.show('Frontend toast');
    await _pumpNotice(tester);

    expect(tester.takeException(), isNull);
    expect(find.text('Frontend toast'), findsOneWidget);

    final gesture = await tester.createGesture(kind: PointerDeviceKind.mouse);
    await gesture.addPointer(location: Offset.zero);
    addTearDown(gesture.removePointer);
    await gesture.moveTo(tester.getCenter(find.byIcon(Icons.close)));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 500));

    expect(tester.takeException(), isNull);
    expect(find.text('Close'), findsOneWidget);

    await tester.tap(find.text('under'));
    await tester.pump();
    expect(taps, 1);

    await tester.tap(find.byIcon(Icons.close));
    await _pumpNotice(tester);
    expect(find.text('Frontend toast'), findsNothing);
    expect(tester.takeException(), isNull);
  });
}

/// Advances a notice through its slide animation.
Future<void> _pumpNotice(WidgetTester tester) async {
  await tester.pump();
  await tester.pump();
  await tester.pump(const Duration(milliseconds: 240));
}

/// Checks that a notice sits inside the top-right of the window.
void _expectTopRightNotice(WidgetTester tester, String text) {
  final rect = tester.getRect(find.text(text));
  final window = tester.getSize(find.byType(MaterialApp));
  expect(rect.right, lessThanOrEqualTo(window.width));
  expect(rect.right, greaterThan(window.width - 360));
  expect(rect.top, lessThan(120));
}

/// Matches the chat bridge dismissing its active notice when it is unmounted.
class _DismissNoticeOnDispose extends StatefulWidget {
  const _DismissNoticeOnDispose({required this.noticeId});

  final int noticeId;

  @override
  State<_DismissNoticeOnDispose> createState() =>
      _DismissNoticeOnDisposeState();
}

class _DismissNoticeOnDisposeState extends State<_DismissNoticeOnDispose> {
  @override
  void dispose() {
    AppToastController.instance.dismiss(widget.noticeId);
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => const SizedBox.shrink();
}
