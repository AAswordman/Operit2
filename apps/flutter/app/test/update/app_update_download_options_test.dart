import 'dart:async';
import 'dart:io';
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/logging/ClientLogger.dart';
import 'package:operit2/core/update/AppUpdateController.dart';
import 'package:operit2/core/update/AppUpdateModels.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/features/update/AppUpdateDialog.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
// Uses the platform contract to verify external launch mode without opening a browser.
// ignore: depend_on_referenced_packages
import 'package:url_launcher_platform_interface/url_launcher_platform_interface.dart';

import 'app_update_test.dart' show Backend;

class _Browser extends UrlLauncherPlatform {
  final urls = <String>[];

  /// Leaves link widgets unused in this download-only fixture.
  @override
  Null get linkDelegate => null;

  /// Records external handoff without downloading an installer during widget tests.
  @override
  Future<bool> launchUrl(String url, LaunchOptions options) async {
    expect(options.mode, PreferredLaunchMode.externalApplication);
    urls.add(url);
    return true;
  }
}

class _RestartBackend extends Backend {
  /// Provides an independent transfer after the cancelled attempt has finished.
  @override
  Future<void> cancelDownload() async {
    await super.cancelDownload();
    downloadPending = Completer<String>();
  }
}

/// Runs production update widgets through both download routes and captures their actual rendering.
void main() {
  setUpAll(ClientLogger.initialize);

  test(
    'browser choice stays external across network changes until an explicit in-app start',
    () async {
      final network = StreamController<AppUpdateNetwork>();
      final backend = Backend()..network = network.stream;
      final controller = AppUpdateController(backend: backend);
      await controller.check();
      await controller.prepareBrowserDownload();
      network.add(AppUpdateNetwork.unmetered);
      await Future<void>.delayed(Duration.zero);
      expect(backend.downloads, 0);
      network.add(AppUpdateNetwork.offline);
      network.add(AppUpdateNetwork.unmetered);
      await Future<void>.delayed(Duration.zero);
      expect(backend.downloads, 0);
      await controller.start();
      expect(backend.downloads, 1);
      controller.dispose();
      await network.close();
    },
  );

  test(
    'changing source waits for cancellation and restarts on the pinned transport',
    () async {
      final backend = _RestartBackend()..downloadPending = Completer<String>();
      final controller = AppUpdateController(backend: backend);
      await controller.check();
      final pending = controller.start();
      await Future<void>.delayed(Duration.zero);
      final changing = controller.changeDownloadSource('direct');
      await Future<void>.delayed(Duration.zero);
      expect(backend.selectedSource, 'direct');
      // The first transfer has ended before the second transfer can start.
      await pending;
      backend.downloadPending!.complete('restarted-receipt');
      await changing;
      expect(backend.downloads, 2);
      expect(controller.downloadSource, 'direct');
      controller.dispose();
    },
  );

  testWidgets('complete update flow with quiet source options and browser handoff', (
    tester,
  ) async {
    const output = String.fromEnvironment('UPDATE_FLOW_SCREENSHOT_DIR');
    tester.view.physicalSize = const Size(440, 920);
    tester.view.devicePixelRatio = 1;
    addTearDown(tester.view.resetPhysicalSize);
    addTearDown(tester.view.resetDevicePixelRatio);
    final dispatcher = tester.binding.platformDispatcher;
    dispatcher.localesTestValue = const [Locale('zh')];
    addTearDown(dispatcher.clearLocalesTestValue);
    final previousBrowser = UrlLauncherPlatform.instance;
    final browser = _Browser();
    UrlLauncherPlatform.instance = browser;
    addTearDown(() => UrlLauncherPlatform.instance = previousBrowser);

    if (output.isNotEmpty) {
      await tester.runAsync(() async {
        final font = FontLoader('UpdateFlowChinese')
          ..addFont(
            Future.value(
              ByteData.sublistView(
                await File('C:/Windows/Fonts/msyh.ttc').readAsBytes(),
              ),
            ),
          );
        await font.load();
        final icons = FontLoader('MaterialIcons')
          ..addFont(
            Future.value(
              ByteData.sublistView(
                await File(
                  '.fvm/flutter_sdk/bin/cache/artifacts/material_fonts/MaterialIcons-Regular.otf',
                ).readAsBytes(),
              ),
            ),
          );
        await icons.load();
      });
    }

    final backend = Backend()..downloadPending = Completer<String>();
    final controller = AppUpdateController(backend: backend);
    await controller.check();
    final boundaryKey = GlobalKey();
    late BuildContext appContext;
    await tester.pumpWidget(
      RepaintBoundary(
        key: boundaryKey,
        child: OperitTheme(
          initialThemePreferenceSnapshot:
              UserPreferencesManager.defaultThemePreferenceSnapshot,
          initialThemeMode: ThemeMode.light,
          initialThemeIsReady: false,
          unconfiguredChildEnabled: true,
          hostInteractionHostsEnabled: false,
          child: Builder(
            builder: (context) {
              final theme = Theme.of(context);
              return Theme(
                data: theme.copyWith(
                  textTheme: theme.textTheme.apply(
                    fontFamily: output.isEmpty ? null : 'UpdateFlowChinese',
                  ),
                  dialogTheme: theme.dialogTheme.copyWith(
                    titleTextStyle: theme.dialogTheme.titleTextStyle?.copyWith(
                      fontFamily: output.isEmpty ? null : 'UpdateFlowChinese',
                    ),
                  ),
                  appBarTheme: theme.appBarTheme.copyWith(
                    titleTextStyle: theme.textTheme.titleLarge?.copyWith(
                      fontFamily: output.isEmpty ? null : 'UpdateFlowChinese',
                    ),
                  ),
                ),
                child: Builder(
                  builder: (context) {
                    appContext = context;
                    return Scaffold(
                      appBar: AppBar(title: const Text('Operit')),
                      body: const Center(child: Text('更新流程预览 · 示例版本与进度')),
                    );
                  },
                ),
              );
            },
          ),
        ),
      ),
    );

    /// Captures the production widget tree after animations finish without waiting on transfers.
    Future<void> capture(String name) async {
      await tester.pump();
      await tester.pump(const Duration(milliseconds: 350));
      expect(tester.takeException(), isNull);
      if (output.isEmpty) return;
      final boundary =
          boundaryKey.currentContext!.findRenderObject()!
              as RenderRepaintBoundary;
      await tester.runAsync(() async {
        final image = await boundary.toImage(pixelRatio: 2);
        final bytes = await image.toByteData(format: ui.ImageByteFormat.png);
        await Directory(output).create(recursive: true);
        await File(
          '$output/$name.png',
        ).writeAsBytes(bytes!.buffer.asUint8List());
        image.dispose();
      });
    }

    /// Opens the same confirmation used by automatic update notifications.
    Future<void> openPrompt() async {
      unawaited(
        showAppUpdateDialog(
          appContext,
          controller: controller,
          automatic: true,
        ),
      );
      // Explicit entry also displays the prompt after it has previously been acknowledged.
      await tester.pump();
    }

    await openPrompt();
    expect(find.text('立即更新'), findsOneWidget);
    expect(find.text('下载来源'), findsNothing);
    expect(find.text('在浏览器中下载完整安装包'), findsNothing);
    await capture('01-update-available');
    await tester.tap(find.text('下载选项'));
    await capture('02-download-options');
    await tester.ensureVisible(find.text('下载来源'));
    await tester.tap(find.text('下载来源'));
    await capture('03-source-picker');
    await tester.tap(find.text('GitHub 直连').last);
    await capture('04-source-selected');
    expect(controller.downloadSource, 'direct');
    expect(backend.downloads, 0);

    await tester.tap(find.text('立即更新'));
    await capture('05-full-download');
    expect(backend.downloads, 1);
    expect(backend.selectedSource, 'direct');
    backend.onReconstructing!();
    backend.onPreparationProgress!(
      const AppUpdatePreparationProgress(
        AppUpdatePreparationPhase.verifyingPackage,
        65,
        100,
      ),
    );
    await capture('06-verify-package');
    backend.downloadPending!.complete('fixture-update-receipt');
    await capture('07-ready-to-install');
    expect(backend.installs, 0);
    backend.state = AppUpdateInstallState.permissionRequired;
    await tester.tap(find.text('重启并更新'));
    await capture('08-install-permission');
    backend.state = AppUpdateInstallState.installerOpened;
    await controller.confirmInstall();
    await capture('09-system-installer');
    await tester.tap(find.text('关闭'));
    await tester.pumpAndSettle();
    controller.dispose();

    final externalBackend = Backend()..downloadPending = Completer<String>();
    final external = AppUpdateController(backend: externalBackend);
    await external.check();
    unawaited(external.start());
    await tester.pump();
    unawaited(showAppUpdateDialog(appContext, controller: external));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 350));
    await tester.tap(find.text('下载选项'));
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 350));
    await tester.ensureVisible(find.text('在浏览器中下载完整安装包'));
    await tester.pump();
    await tester.tap(find.text('在浏览器中下载完整安装包'));
    await capture('10-browser-download-handoff');
    expect(browser.urls.single, endsWith('/operit.apk'));
    expect(external.phase, AppUpdatePhase.available);
    expect(externalBackend.installs, 0);
    await tester.tap(find.text('关闭'));
    await tester.pumpAndSettle();
    external.dispose();

    final browserOnlyBackend = Backend();
    final browserOnly = AppUpdateController(backend: browserOnlyBackend);
    await browserOnly.check();
    unawaited(showAppUpdateDialog(appContext, controller: browserOnly));
    await tester.pumpAndSettle();
    expect(browserOnlyBackend.downloads, 0);
    await tester.tap(find.text('下载选项'));
    await tester.pumpAndSettle();
    await tester.ensureVisible(find.text('在浏览器中下载完整安装包'));
    await tester.tap(find.text('在浏览器中下载完整安装包'));
    await tester.pumpAndSettle();
    expect(browser.urls, hasLength(2));
    expect(browserOnlyBackend.downloads, 0);
    await tester.tap(find.text('关闭'));
    await tester.pumpAndSettle();
    browserOnly.dispose();

    final baseBackend = Backend()..mode = AppUpdateMode.needsBase;
    final base = AppUpdateController(backend: baseBackend);
    await base.check();
    await base.start();
    unawaited(showAppUpdateDialog(appContext, controller: base));
    await capture('11-original-installer-choice');
    await tester.tap(find.text('下载选项'));
    await capture('12-original-installer-download-options');
    await tester.tap(find.text('我没安装包了'));
    await capture('13-full-route-ready');
    await tester.tap(find.text('关闭'));
    await tester.pumpAndSettle();
    base.dispose();

    final patchBackend = Backend()
      ..mode = AppUpdateMode.incremental
      ..downloadPending = Completer<String>();
    final patch = AppUpdateController(backend: patchBackend);
    await patch.check();
    unawaited(patch.start());
    await tester.pump();
    unawaited(showAppUpdateDialog(appContext, controller: patch));
    patchBackend.onProgress!(2 * 1024 * 1024, 5 * 1024 * 1024);
    await capture('14-incremental-download');
    patchBackend.onPreparationProgress!(
      const AppUpdatePreparationProgress(
        AppUpdatePreparationPhase.applyingPatch,
        40,
        100,
      ),
    );
    await capture('15-applying-patch');
    patchBackend.onPreparationProgress!(
      const AppUpdatePreparationProgress(
        AppUpdatePreparationPhase.restoringPackage,
        75,
        100,
      ),
    );
    await capture('16-restoring-installer');
    patchBackend.downloadPending!.complete('patch-receipt');
    await tester.pump();
    patchBackend.failInstall = true;
    await patch.confirmInstall();
    await capture('17-install-retry');
    await tester.tap(find.text('关闭'));
    await tester.pumpAndSettle();
    patch.dispose();

    final patchOnlyBackend = Backend();
    final patchOnly = AppUpdateController(backend: patchOnlyBackend);
    await patchOnly.check();
    patchOnly.release = AppUpdateRelease(
      currentVersion: '1.0.0',
      version: '1.1.0',
      releasePageUrl: Uri.parse(
        'https://github.com/AAswordman/Operit2/releases/tag/v1.1.0',
      ),
      fullAvailable: false,
    );
    unawaited(
      showAppUpdateDialog(appContext, controller: patchOnly, automatic: true),
    );
    await tester.pump();
    await tester.pump(const Duration(milliseconds: 350));
    await tester.tap(find.text('下载选项'));
    await capture('18-patch-only-options');
    expect(find.text('在浏览器中下载完整安装包'), findsNothing);
    await tester.tap(find.text('取消'));
    await tester.pumpAndSettle();
    patchOnly.dispose();
    await tester.pumpWidget(const SizedBox.shrink());
  });
}
