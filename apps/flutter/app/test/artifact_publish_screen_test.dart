import 'dart:convert';
import 'dart:typed_data';

import 'package:crypto/crypto.dart' as crypto;
import 'package:flutter/material.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:http/http.dart' as http;
import 'package:http/testing.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit2/ui/features/packages/screens/ArtifactPublishScreen.dart';
import 'package:operit2/ui/features/packages/market/ArtifactPublishLogo.dart';
import 'package:operit2/ui/features/packages/components/ExtensionAvatar.dart';
import 'package:operit2/ui/theme/OperitTheme.dart';
import 'package:operit2/data/preferences/AppLanguage.dart';

/// Exercises the real publish page with the Core ABI and local HTTP responses.
void main() {
  setUp(() => UserPreferencesManager.appLanguage.value = AppLanguage.chinese);
  tearDown(() => UserPreferencesManager.appLanguage.value = AppLanguage.system);
  testWidgets(
    'All platforms follows the individual choices and publishes explicit IDs',
    (tester) async {
      final fixture = _PublishFixture(isToolPkg: true);
      await _mount(tester, fixture);
      final all = find.widgetWithText(FilterChip, '全平台');
      final web = find.widgetWithText(FilterChip, 'Web');
      expect(tester.widget<FilterChip>(all).selected, isFalse);
      await tester.tap(all);
      await _settle(tester);
      expect(
        tester
            .widgetList<FilterChip>(find.byType(FilterChip))
            .where((chip) => chip.selected),
        hasLength(8),
      );
      await tester.tap(web);
      await _settle(tester);
      expect(tester.widget<FilterChip>(all).selected, isFalse);
      await tester.tap(web);
      await _settle(tester);
      expect(tester.widget<FilterChip>(all).selected, isTrue);
      await _selectRelease(tester, fixture);
      await _publish(tester, fixture);
      final args = fixture.registrations.single.args as Map;
      expect(
        args['supported_platforms'],
        unorderedEquals([
          'android',
          'ios',
          'ohos',
          'windows',
          'macos',
          'linux',
          'web',
        ]),
      );
    },
  );

  for (final isToolPkg in [false, true]) {
    final kind = isToolPkg ? 'toolpkg' : 'script';

    testWidgets(
      'Release $kind reads the original VFS path before registering',
      (tester) async {
        final fixture = _PublishFixture(isToolPkg: isToolPkg);
        await _mount(tester, fixture);
        final web = find.widgetWithText(FilterChip, 'Web');
        expect(tester.widget<FilterChip>(web).selected, isToolPkg);
        await tester.tap(web);
        await _settle(tester);
        await _selectRelease(tester, fixture);
        await _publish(tester, fixture);

        expect(find.text('发布完成'), findsOneWidget);
        final args = fixture.registrations.single.args as Map;
        expect(args['supported_platforms'], isToolPkg ? ['android'] : ['web']);
        expect(fixture.releaseReloads, hasLength(1));
        expect(fixture.downloads, hasLength(1));
        _expectOriginalRead(fixture);
        expect(fixture.protectionCalls, isEmpty);
        _expectAssetRegistration(
          fixture.registrations.single,
          fixture,
          bytes: fixture.remoteBytes,
          downloadUrl: fixture.downloadUrl,
        );
        if (isToolPkg) {
          _expectLogoUpload(fixture, direct: false);
        } else {
          expect(fixture.logoUploads, isEmpty);
          expect(fixture.callsNamed('readToolPkgLogoBytes'), isEmpty);
        }
        expect(tester.takeException(), isNull);
      },
    );

    final failures = <_FailureCase>[
      _FailureCase('different local bytes', (fixture) {
        fixture.localBytes = Uint8List.fromList([...fixture.localBytes, 42]);
      }, '与本地插件文件不一致'),
      _FailureCase('Core read rejection', (fixture) {
        fixture.readSuccess = false;
        fixture.readError = 'Fixture VFS access denied';
      }, 'Fixture VFS access denied'),
      _FailureCase(
        'nonbinary Core response',
        (fixture) => fixture.nonbinaryResult = true,
        'Expected MessagePack binary',
      ),
      _FailureCase(
        'asset download failure',
        (fixture) => fixture.downloadStatus = 503,
        'HTTP 503',
        readCount: 0,
      ),
      _FailureCase(
        'asset removed after selection',
        (fixture) => fixture.assetRemovedOnReload = true,
        '所选 GitHub Release 资产不存在',
        readCount: 0,
        downloadCount: 0,
      ),
    ];

    for (final failure in failures) {
      testWidgets('Release $kind blocks registration after ${failure.name}', (
        tester,
      ) async {
        final fixture = _PublishFixture(isToolPkg: isToolPkg);
        failure.configure(fixture);
        await _mount(tester, fixture);
        await _selectRelease(tester, fixture);
        await _publish(tester, fixture);

        expect(fixture.releaseReloads, hasLength(1));
        expect(fixture.downloads, hasLength(failure.downloadCount));
        expect(fixture.binaryReads, hasLength(failure.readCount));
        if (failure.readCount > 0) _expectOriginalRead(fixture);
        expect(fixture.registrations, isEmpty);
        expect(fixture.protectionCalls, isEmpty);
        expect(fixture.uploads, isEmpty);
        expect(find.textContaining(failure.errorText), findsOneWidget);
        expect(find.text('发布完成'), findsNothing);
        expect(find.text('重试市场登记'), findsNothing);
        expect(tester.takeException(), isNull);
      });
    }

    testWidgets('Release $kind continuation uses the existing entry', (
      tester,
    ) async {
      final fixture = _PublishFixture(isToolPkg: isToolPkg);
      await _mount(tester, fixture, continuation: true);
      await _selectRelease(tester, fixture);
      await _publish(tester, fixture, continuation: true);

      expect(find.text('发布完成'), findsOneWidget);
      _expectOriginalRead(fixture);
      expect(fixture.protectionCalls, isEmpty);
      expect(fixture.callsNamed('get_type_page'), isEmpty);
      final request = fixture.registrations.single;
      _expectAssetRegistration(
        request,
        fixture,
        bytes: fixture.remoteBytes,
        downloadUrl: fixture.downloadUrl,
        continuation: true,
      );
      final args = request.args as Map;
      expect(args['entry_id'], 'existing-entry');
      expect(
        args['supported_platforms'],
        isToolPkg ? ['android', 'web'] : null,
      );
      for (final key in [
        'entry_title',
        'entry_description',
        'entry_detail',
        'entry_category_id',
        'entry_allow_public_updates',
      ]) {
        expect(args[key], isNull, reason: 'The entry is locked: $key');
      }
      final title = tester.widget<TextField>(_field('显示名称'));
      expect(title.enabled, isFalse);
      expect(title.controller!.text, 'Locked fixture title');
      expect(tester.takeException(), isNull);
    });

    for (final continuation in [false, true]) {
      testWidgets(
        'Release $kind retries only registration (continuation: $continuation)',
        (tester) async {
          final fixture = _PublishFixture(isToolPkg: isToolPkg)
            ..registrationFailures = 1;
          await _mount(tester, fixture, continuation: continuation);
          await _selectRelease(tester, fixture);
          await _publish(tester, fixture, continuation: continuation);

          expect(fixture.registrations, hasLength(1));
          _expectOriginalRead(fixture);
          expect(
            find.textContaining('Fixture registration unavailable'),
            findsOneWidget,
          );
          final first = fixture.registrations.single;
          final httpCount = fixture.httpRequests.length;
          await _activateHttpButton(tester, fixture, _buttonWithText('重试市场登记'));

          expect(find.text('发布完成'), findsOneWidget);
          expect(fixture.registrations, hasLength(2));
          final retried = fixture.registrations.last;
          expect(retried.methodName, first.methodName);
          expect(retried.args, equals(first.args));
          _expectAssetRegistration(
            retried,
            fixture,
            bytes: fixture.remoteBytes,
            downloadUrl: fixture.downloadUrl,
            continuation: continuation,
          );
          expect(fixture.httpRequests, hasLength(httpCount));
          _expectOriginalRead(fixture);
          expect(fixture.protectionCalls, isEmpty);
          expect(find.text('重试市场登记'), findsNothing);
          expect(tester.takeException(), isNull);
        },
      );
    }

    for (final minify in [false, true]) {
      testWidgets('Direct $kind uploads the Core result (minify: $minify)', (
        tester,
      ) async {
        final fixture = _PublishFixture(isToolPkg: isToolPkg);
        await _mount(tester, fixture);
        if (minify) {
          await tester.tap(find.widgetWithText(SwitchListTile, '压缩并混淆插件脚本'));
          await _settle(tester);
        }
        await _publish(tester, fixture);

        expect(find.text('发布完成'), findsOneWidget);
        expect(fixture.binaryReads, isEmpty);
        expect(fixture.protectionCalls, hasLength(1));
        final args = fixture.protectionCalls.single.args as Map;
        expect(args['sourcePath'], fixture.source.sourcePath);
        expect(args['isToolPkg'], isToolPkg);
        expect(args['packageId'], fixture.source.packageName);
        expect(args['version'], _version);
        expect(args['author'], ['publisher']);
        expect(args['minifyArtifact'], minify);
        expect(fixture.artifactUploads, hasLength(1));
        expect(
          fixture.artifactUploads.single.bodyBytes,
          orderedEquals(fixture.processedBytes),
        );
        expect(
          fixture.processedBytes,
          isNot(orderedEquals(fixture.localBytes)),
        );
        if (isToolPkg) {
          _expectLogoUpload(fixture, direct: true);
        } else {
          expect(fixture.logoUploads, isEmpty);
          expect(fixture.callsNamed('readToolPkgLogoBytes'), isEmpty);
        }
        _expectAssetRegistration(
          fixture.registrations.single,
          fixture,
          bytes: fixture.processedBytes,
          downloadUrl: fixture.directDownloadUrl,
          direct: true,
        );
        expect(tester.takeException(), isNull);
      });
    }
  }

  for (final readmeExists in [false, true]) {
    testWidgets(
      'Direct continuation initializes a zero-size repository (README exists: $readmeExists)',
      (tester) async {
        final fixture = _PublishFixture(isToolPkg: true)
          ..forgeRepoSize = 0
          ..readmeStatus = readmeExists ? 200 : 404;
        await _mount(tester, fixture, continuation: true);
        await _publish(tester, fixture, continuation: true);

        expect(find.text('发布完成'), findsOneWidget);
        expect(fixture.readmeRequests.map((request) => request.method), [
          'GET',
          'PUT',
        ]);
        final body = jsonDecode(fixture.readmeRequests.last.body) as Map;
        if (readmeExists) {
          expect(body['sha'], _readmeSha);
        } else {
          expect(body.containsKey('sha'), isFalse);
        }
        expect(
          utf8.decode(base64Decode(body['content'] as String)),
          '# OperitForge\n\nThis repository stores release assets published from Operit.\n',
        );
        expect(fixture.artifactUploads, hasLength(1));
        _expectLogoUpload(fixture, direct: true);
        _expectAssetRegistration(
          fixture.registrations.single,
          fixture,
          bytes: fixture.processedBytes,
          downloadUrl: fixture.directDownloadUrl,
          direct: true,
          continuation: true,
        );
        expect(tester.takeException(), isNull);
      },
    );
  }

  testWidgets(
    'publish form previews the exact ToolPkg logo before publishing',
    (tester) async {
      final fixture = _PublishFixture(isToolPkg: true);
      await _mount(tester, fixture);
      expect(find.byType(ExtensionLogoImage), findsOneWidget);
      expect(
        tester
            .widget<ExtensionLogoImage>(find.byType(ExtensionLogoImage))
            .logo
            .bytes,
        orderedEquals(fixture.logo!.bytes),
      );
      expect(fixture.callsNamed('readToolPkgLogoBytes'), hasLength(1));
      expect(fixture.httpRequests, isEmpty);
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('Release toolpkg writes the logo beside the verified asset', (
    tester,
  ) async {
    final fixture = _PublishFixture(isToolPkg: true);
    await _mount(tester, fixture);
    await _selectRelease(tester, fixture);
    await _publish(tester, fixture);

    expect(find.text('发布完成'), findsOneWidget);
    expect(fixture.artifactUploads, isEmpty);
    _expectLogoUpload(fixture, direct: false);
    // The logo is written to the author's release only after the asset matched.
    expect(
      fixture.httpRequests.indexOf(fixture.logoUploads.single),
      greaterThan(fixture.httpRequests.indexOf(fixture.downloads.single)),
    );
    expect(tester.takeException(), isNull);
  });

  testWidgets(
    'Toolpkg without a logo publishes without an extra confirmation',
    (tester) async {
      final fixture = _PublishFixture(isToolPkg: true)..logo = null;
      await _mount(tester, fixture);
      await _publish(tester, fixture);
      expect(find.text('发布完成'), findsOneWidget);
      expect(fixture.artifactUploads, hasLength(1));
      expect(fixture.logoUploads, isEmpty);
      expect(fixture.callsNamed('readToolPkgLogoBytes'), hasLength(1));
      expect(tester.takeException(), isNull);
    },
  );

  testWidgets('Toolpkg logo over 512 KiB blocks publishing', (tester) async {
    final fixture = _PublishFixture(isToolPkg: true)
      ..logo = core_proxy.ToolPkgLogoBytes(
        resourceKey: 'package_logo',
        mimeType: 'image/png',
        fileName: 'logo.png',
        bytes: Uint8List(publishLogoMaxBytes + 1),
      );
    await _mount(tester, fixture);
    await _publish(tester, fixture);

    expect(find.textContaining('exceeds 512 KiB'), findsOneWidget);
    expect(fixture.protectionCalls, isEmpty);
    expect(fixture.httpRequests, isEmpty);
    expect(fixture.registrations, isEmpty);
    expect(tester.takeException(), isNull);
  });

  testWidgets('Toolpkg logo read failure stops publishing', (tester) async {
    final fixture = _PublishFixture(isToolPkg: true)..logoReadFails = true;
    await _mount(tester, fixture);
    await _publish(tester, fixture);

    expect(find.textContaining('Fixture logo read unavailable'), findsWidgets);
    expect(fixture.protectionCalls, isEmpty);
    expect(fixture.httpRequests, isEmpty);
    expect(fixture.registrations, isEmpty);
    expect(tester.takeException(), isNull);
  });

  for (final direct in [false, true]) {
    testWidgets(
      'Logo upload failure stops before registration (direct: $direct)',
      (tester) async {
        final fixture = _PublishFixture(isToolPkg: true)
          ..logoUploadStatus = 403;
        await _mount(tester, fixture);
        if (!direct) await _selectRelease(tester, fixture);
        await _publish(tester, fixture);

        expect(
          find.textContaining(
            'GitHub asset upload ${direct ? 'publisher/OperitForge' : 'publisher/fixture-project'}',
          ),
          findsOneWidget,
        );
        expect(find.textContaining('HTTP 403'), findsOneWidget);
        expect(fixture.logoUploads, hasLength(1));
        expect(fixture.registrations, isEmpty);
        expect(find.text('重试市场登记'), findsNothing);
        expect(tester.takeException(), isNull);
      },
    );
  }

  for (final status in [403, 500]) {
    testWidgets('README HTTP $status stops publishing before writing', (
      tester,
    ) async {
      final fixture = _PublishFixture(isToolPkg: true)
        ..forgeRepoSize = 0
        ..readmeStatus = status;
      await _mount(tester, fixture, continuation: true);
      await _publish(tester, fixture, continuation: true);

      expect(find.textContaining('HTTP $status'), findsOneWidget);
      expect(fixture.readmeRequests.map((request) => request.method), ['GET']);
      expect(fixture.httpRequests, hasLength(2));
      expect(fixture.protectionCalls, isEmpty);
      expect(fixture.uploads, isEmpty);
      expect(fixture.registrations, isEmpty);
      expect(tester.takeException(), isNull);
    });
  }

  testWidgets('Direct registration retry does not protect or upload again', (
    tester,
  ) async {
    final fixture = _PublishFixture(isToolPkg: true)..registrationFailures = 1;
    await _mount(tester, fixture);
    await _publish(tester, fixture);

    expect(fixture.protectionCalls, hasLength(1));
    expect(fixture.artifactUploads, hasLength(1));
    expect(fixture.logoUploads, hasLength(1));
    expect(fixture.registrations, hasLength(1));
    expect(
      find.textContaining('Fixture registration unavailable'),
      findsOneWidget,
    );
    final first = fixture.registrations.single;
    final httpCount = fixture.httpRequests.length;
    await _activateHttpButton(tester, fixture, _buttonWithText('重试市场登记'));

    expect(find.text('发布完成'), findsOneWidget);
    expect(fixture.registrations, hasLength(2));
    expect(fixture.registrations.last.args, equals(first.args));
    expect(fixture.httpRequests, hasLength(httpCount));
    expect(fixture.protectionCalls, hasLength(1));
    expect(fixture.artifactUploads, hasLength(1));
    expect(fixture.logoUploads, hasLength(1));
    expect(fixture.binaryReads, isEmpty);
    expect(tester.takeException(), isNull);
  });
}

const _version = '1.2.3';
const _releaseTag = 'v1.2.3';
const _readmeSha = '0123456789abcdef0123456789abcdef01234567';

class _FailureCase {
  const _FailureCase(
    this.name,
    this.configure,
    this.errorText, {
    this.readCount = 1,
    this.downloadCount = 1,
  });

  final String name;
  final void Function(_PublishFixture fixture) configure;
  final String errorText;
  final int readCount;
  final int downloadCount;
}

Finder _field(String label) => find.byWidgetPredicate(
  (widget) => widget is TextField && widget.decoration?.labelText == label,
);

Future<void> _mount(
  WidgetTester tester,
  _PublishFixture fixture, {
  bool continuation = false,
}) async {
  tester.view.physicalSize = const Size(1100, 2800);
  tester.view.devicePixelRatio = 1;
  addTearDown(tester.view.resetPhysicalSize);
  addTearDown(tester.view.resetDevicePixelRatio);
  addTearDown(fixture.client.close);
  await tester.pumpWidget(
    OperitTheme(
      initialThemePreferenceSnapshot:
          UserPreferencesManager.defaultThemePreferenceSnapshot,
      initialThemeIsReady: false,
      unconfiguredChildEnabled: true,
      hostInteractionHostsEnabled: false,
      child: ArtifactPublishScreen(
        clients: GeneratedCoreProxyClients(fixture.bridge),
        publishContext: continuation
            ? ArtifactPublishClusterContext(
                entryId: 'existing-entry',
                projectId: 'existing-project',
                runtimePackageId: fixture.source.packageName,
                lockedDisplayName: 'Locked fixture title',
              )
            : null,
      ),
    ),
  );
  await _settle(tester);
  expect(find.text('加载失败'), findsNothing);
  expect(
    tester.widget<TextField>(_field('简介')).controller!.text,
    'Fixture description',
  );
  expect(tester.takeException(), isNull);
}

Future<void> _selectRelease(
  WidgetTester tester,
  _PublishFixture fixture,
) async {
  await tester.tap(find.text('引用 GitHub Release 资产'));
  await _settle(tester);
  await tester.enterText(
    _field('GitHub 仓库链接'),
    'https://github.com/publisher/fixture-project',
  );
  await _activateHttpButton(tester, fixture, _buttonWithText('读取 Release'));
  expect(fixture.catalogLoads, hasLength(1));
  await tester.tap(find.byType(DropdownButtonFormField<String>).at(1));
  await _settle(tester);
  await tester.tap(find.text(_releaseTag).last);
  await _settle(tester);
  await tester.tap(find.byType(DropdownButtonFormField<String>).at(2));
  await _settle(tester);
  await tester.tap(find.text(fixture.assetName).last);
  await _settle(tester);
}

Future<void> _publish(
  WidgetTester tester,
  _PublishFixture fixture, {
  bool continuation = false,
}) => _activateHttpButton(
  tester,
  fixture,
  _buttonWithText(continuation ? '发布更新版本' : '发布到市场'),
);

/// Runs the rendered button's real callback in the HTTP zone. Flutter gesture
/// callbacks need not retain a Zone, so tapping alone cannot guarantee isolation.
Future<void> _activateHttpButton(
  WidgetTester tester,
  _PublishFixture fixture,
  Finder finder,
) async {
  await tester.ensureVisible(finder);
  final button = tester.widget<ButtonStyleButton>(finder);
  expect(button.onPressed, isNotNull);
  http.runWithClient(button.onPressed!, () => fixture.client);
  await _settle(tester);
}

Future<void> _settle(WidgetTester tester) async {
  await tester.pumpAndSettle(const Duration(milliseconds: 50));
}

/// Matches the rendered button regardless of the `.icon` implementation type.
Finder _buttonWithText(String label) => find.ancestor(
  of: find.text(label),
  matching: find.byWidgetPredicate((widget) => widget is ButtonStyleButton),
);

void _expectOriginalRead(_PublishFixture fixture) {
  expect(fixture.binaryReads, hasLength(1));
  expect(fixture.binaryReads.single.args, {
    'path': fixture.source.sourcePath,
    'directory': null,
    'sourceNode': null,
    'localOnly': false,
    'preferLocal': false,
  });
}

void _expectAssetRegistration(
  CoreCallRequest request,
  _PublishFixture fixture, {
  required Uint8List bytes,
  required String downloadUrl,
  bool direct = false,
  bool continuation = false,
}) {
  expect(
    request.methodName,
    continuation ? 'publish_artifact_version' : 'publish_artifact',
  );
  final args = request.args as Map;
  expect(args['runtime_package_id'], fixture.source.packageName);
  expect(args['version'], _version);
  expect(args['format_ver'], fixture.isToolPkg ? 'toolpkg_v2' : 'script_v2');
  expect(args['asset_kind'], 'github_release_asset');
  expect(args['asset_url'], downloadUrl);
  expect(args['gh_owner'], 'publisher');
  expect(args['gh_repo'], direct ? 'OperitForge' : 'fixture-project');
  expect(args['gh_release_tag'], direct ? fixture.directTag : _releaseTag);
  expect(
    args['asset_name'],
    direct ? fixture.directAssetName : fixture.assetName,
  );
  expect(args['sha256'], crypto.sha256.convert(bytes).toString());
  expect(args['api_version'], fixture.isToolPkg ? '2.0.0' : null);
  expect(args.containsKey('sha'), isFalse);
}

/// Matches the release asset that carries the ToolPkg logo beside the package.
void _expectLogoUpload(_PublishFixture fixture, {required bool direct}) {
  final upload = fixture.logoUploads.single;
  expect(
    upload.url.path,
    direct
        ? '/repos/publisher/OperitForge/releases/401/assets'
        : '/repos/publisher/fixture-project/releases/401/assets',
  );
  expect(
    upload.url.queryParameters['name'],
    direct ? fixture.directLogoAssetName : fixture.releaseLogoAssetName,
  );
  expect(upload.headers['Content-Type'], 'image/svg+xml');
  expect(upload.bodyBytes, orderedEquals(fixture.logo!.bytes));
}

class _PublishFixture {
  _PublishFixture({required this.isToolPkg}) {
    // Deliberately include non-text bytes. The page must transport these bytes,
    // not parse, install, repackage, or register a plugin from their contents.
    localBytes = Uint8List.fromList([0x50, 0x4b, 0x03, 0x04, 0, 127, 255]);
    remoteBytes = Uint8List.fromList(localBytes);
    logo = isToolPkg ? _packageLogo() : null;
    bridge = _PublishBridge(this);
    client = MockClient(_respond);
  }

  final bool isToolPkg;
  late Uint8List localBytes;
  late Uint8List remoteBytes;

  /// Manifest logo Core reports for the ToolPkg source; null declares none.
  core_proxy.ToolPkgLogoBytes? logo;
  bool logoReadFails = false;
  int logoUploadStatus = 201;
  final processedBytes = Uint8List.fromList([99, 111, 114, 101, 0, 255, 42]);
  late final _PublishBridge bridge;
  late final MockClient client;
  final httpRequests = <http.Request>[];
  bool readSuccess = true;
  String? readError;
  bool nonbinaryResult = false;
  int downloadStatus = 200;
  bool assetRemovedOnReload = false;
  int registrationFailures = 0;
  int forgeRepoSize = 1;
  int readmeStatus = 200;

  String get extension => isToolPkg ? 'toolpkg' : 'js';
  String get assetName => 'fixture.$extension';
  String get releaseLogoAssetName => 'fixture.logo.svg';
  String get downloadUrl =>
      'https://github.com/publisher/fixture-project/releases/download/'
      '$_releaseTag/$assetName';
  String get directTag =>
      '${isToolPkg ? 'package' : 'script'}-dev-fixture-v$_version';
  String get directAssetName => 'dev-fixture-v$_version.$extension';
  String get directLogoAssetName => 'dev-fixture-v$_version.logo.svg';
  String get directDownloadUrl =>
      'https://github.com/publisher/OperitForge/releases/download/'
      '$directTag/$directAssetName';

  core_proxy.PublishablePackageSource get source =>
      core_proxy.PublishablePackageSource(
        packageName: 'dev.fixture',
        displayName: 'Fixture artifact',
        description: 'Fixture description',
        author: const ['publisher'],
        sourcePath: '/operitapp/data/extensions/device/packages/$assetName',
        sourceFileName: assetName,
        fileExtension: extension,
        isToolPkg: isToolPkg,
        inferredVersion: _version,
        apiVersion: isToolPkg ? '2.0.0' : null,
        supportedPlatforms: isToolPkg ? const ['android', 'web'] : const [],
      );

  List<CoreCallRequest> callsNamed(String method) =>
      bridge.calls.where((request) => request.methodName == method).toList();
  List<CoreCallRequest> get binaryReads => callsNamed('readFileBytes');
  List<CoreCallRequest> get protectionCalls =>
      callsNamed('protectArtifactFile');
  List<CoreCallRequest> get registrations => bridge.calls
      .where(
        (request) => {
          'publish_artifact',
          'publish_artifact_version',
        }.contains(request.methodName),
      )
      .toList();
  List<http.Request> get catalogLoads => httpRequests
      .where(
        (request) =>
            request.url.path == '/repos/publisher/fixture-project/releases',
      )
      .toList();
  List<http.Request> get releaseReloads => httpRequests
      .where(
        (request) =>
            request.url.path ==
            '/repos/publisher/fixture-project/releases/tags/$_releaseTag',
      )
      .toList();
  List<http.Request> get downloads => httpRequests
      .where((request) => request.url.toString() == downloadUrl)
      .toList();
  List<http.Request> get uploads => httpRequests
      .where((request) => request.url.host == 'uploads.github.com')
      .toList();

  /// Uploads of the package or script asset itself.
  List<http.Request> get artifactUploads => uploads
      .where(
        (request) =>
            (request.url.queryParameters['name'] ?? '').endsWith('.$extension'),
      )
      .toList();

  /// Uploads of the ToolPkg logo placed beside the package.
  List<http.Request> get logoUploads => uploads
      .where(
        (request) =>
            (request.url.queryParameters['name'] ?? '').contains('.logo.'),
      )
      .toList();

  /// Returns README reads and writes in the order sent to GitHub.
  List<http.Request> get readmeRequests => httpRequests
      .where(
        (request) =>
            request.url.path ==
            '/repos/publisher/OperitForge/contents/README.md',
      )
      .toList();

  /// Answers one uploaded asset. The logo gets its own id so tests can tell
  /// the two release entries apart.
  Map<String, Object?> _asset(String name, {bool direct = false}) => {
    'id': name.contains('.logo.') ? 403 : 402,
    'name': name,
    'browser_download_url': direct
        ? 'https://github.com/publisher/OperitForge/releases/download/'
              '$directTag/$name'
        : 'https://github.com/publisher/fixture-project/releases/download/'
              '$_releaseTag/$name',
  };

  Map<String, Object?> _release({bool direct = false, bool removed = false}) =>
      {
        'id': 401,
        'tag_name': direct ? directTag : _releaseTag,
        'name': null,
        'assets': direct || removed ? <Object?>[] : [_asset(assetName)],
      };

  http.Response _json(Object? value, [int status = 200]) => http.Response(
    jsonEncode(value),
    status,
    headers: {'content-type': 'application/json'},
  );

  Future<http.Response> _respond(http.Request request) async {
    httpRequests.add(request);
    final uri = request.url;
    if (request.method == 'GET' &&
        uri.host == 'api.github.com' &&
        uri.path == '/repos/publisher/fixture-project/releases') {
      return _json([_release()]);
    }
    if (request.method == 'GET' &&
        uri.host == 'api.github.com' &&
        uri.path ==
            '/repos/publisher/fixture-project/releases/tags/$_releaseTag') {
      return _json(_release(removed: assetRemovedOnReload));
    }
    if (request.method == 'GET' && uri.toString() == downloadUrl) {
      if (downloadStatus != 200) {
        return http.Response('Fixture download unavailable', downloadStatus);
      }
      return http.Response.bytes(remoteBytes, 200);
    }
    if (request.method == 'GET' &&
        uri.host == 'api.github.com' &&
        uri.path == '/repos/publisher/OperitForge') {
      return _json({
        'size': forgeRepoSize,
        'name': 'OperitForge',
        'html_url': 'https://github.com/publisher/OperitForge',
      });
    }
    if (uri.host == 'api.github.com' &&
        uri.path == '/repos/publisher/OperitForge/contents/README.md') {
      if (request.method == 'GET') {
        return readmeStatus == 200
            ? _json({'sha': _readmeSha})
            : _json({'message': 'Fixture README unavailable'}, readmeStatus);
      }
      if (request.method == 'PUT') {
        final body = jsonDecode(request.body) as Map;
        if (readmeStatus == 200 && body['sha'] != _readmeSha) {
          return _json({'message': 'Invalid request: sha is required'}, 422);
        }
        if (readmeStatus == 404 && body.containsKey('sha')) {
          return _json({'message': 'File does not exist'}, 422);
        }
        return _json({}, readmeStatus == 200 ? 200 : 201);
      }
    }
    if (request.method == 'GET' &&
        uri.host == 'api.github.com' &&
        uri.path == '/repos/publisher/OperitForge/releases/tags/$directTag') {
      return _json({'message': 'Not Found'}, 404);
    }
    if (request.method == 'POST' &&
        uri.host == 'api.github.com' &&
        uri.path == '/repos/publisher/OperitForge/releases') {
      expectSync((jsonDecode(request.body) as Map)['tag_name'], directTag);
      return _json(_release(direct: true), 201);
    }
    if (request.method == 'POST' &&
        uri.host == 'uploads.github.com' &&
        uri.path == '/repos/publisher/OperitForge/releases/401/assets') {
      return _uploadResponse(uri, direct: true);
    }
    if (request.method == 'POST' &&
        uri.host == 'uploads.github.com' &&
        uri.path == '/repos/publisher/fixture-project/releases/401/assets') {
      return _uploadResponse(uri, direct: false);
    }
    throw StateError('Unexpected fixture HTTP: ${request.method} $uri');
  }

  /// Accepts the artifact or its logo, answering with the uploaded asset.
  http.Response _uploadResponse(Uri uri, {required bool direct}) {
    final name = uri.queryParameters['name']!;
    expectSync(
      name == (direct ? directAssetName : assetName) ||
          name == (direct ? directLogoAssetName : releaseLogoAssetName),
      isTrue,
      reason: 'Unexpected uploaded asset name: $name',
    );
    if (name.contains('.logo.') && logoUploadStatus != 201) {
      return _json({
        'message': 'Fixture logo upload unavailable',
      }, logoUploadStatus);
    }
    return _json(_asset(name, direct: direct), 201);
  }
}

/// A small valid SVG, so the form decodes the real preview while the test
/// still checks that the uploaded bytes are exactly what Core reported.
core_proxy.ToolPkgLogoBytes _packageLogo() => core_proxy.ToolPkgLogoBytes(
  resourceKey: 'package_logo',
  mimeType: 'image/svg+xml',
  fileName: 'logo.svg',
  bytes: Uint8List.fromList(
    '<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40">'
            '<rect width="40" height="40" fill="red"/></svg>'
        .codeUnits,
  ),
);

/// Uses generated client decoding, with no permissive fallbacks for Core calls.
class _PublishBridge extends OperitRuntimeBridge {
  _PublishBridge(this.fixture);

  final _PublishFixture fixture;
  final calls = <CoreCallRequest>[];

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request);
    final Object? result;
    switch (request.methodName) {
      case 'get_manifest':
        result = {
          'ok': true,
          'marketVersion': 2,
          'generatedAt': null,
          'types': <Object?>[],
          'formatVersions': <Object?>[],
          'categories': [
            {'id': 'fixture', 'name': 'Fixture category', 'description': null},
          ],
          'states': <Object?>[],
        };
      case 'getPublishablePackageSources':
        result = [fixture.source.toJson()];
      case 'get_current_github_user':
        result = {
          'id': 1,
          'login': 'publisher',
          'name': null,
          'email': null,
          'avatar_url': '',
          'bio': null,
          'public_repos': null,
          'followers': null,
          'following': null,
        };
      case 'get_type_page':
        result = {
          'generatedAt': null,
          'sort': 'updated',
          'page': 1,
          'pageSize': 100,
          'total': 0,
          'items': <Object?>[],
        };
      case 'getCurrentAccessToken':
        result = 'fixture-token';
      case 'readFileBytes':
        expectSync((request.args as Map)['path'], fixture.source.sourcePath);
        if (!fixture.readSuccess) throw StateError(fixture.readError!);
        result = fixture.nonbinaryResult ? 'not binary' : fixture.localBytes;
      case 'protectArtifactFile':
        result = fixture.processedBytes;
      case 'readToolPkgLogoBytes':
        expectSync(
          (request.args as Map)['packageName'],
          fixture.source.packageName,
        );
        if (fixture.logoReadFails) {
          throw StateError('Fixture logo read unavailable');
        }
        final logo = fixture.logo;
        result = logo == null
            ? null
            : {
                'resourceKey': logo.resourceKey,
                'mimeType': logo.mimeType,
                'fileName': logo.fileName,
                'bytes': logo.bytes,
              };
      case 'publish_artifact':
      case 'publish_artifact_version':
        if (fixture.registrationFailures > 0) {
          fixture.registrationFailures--;
          throw StateError('Fixture registration unavailable');
        }
        result = {
          'ok': true,
          'entryId': request.methodName == 'publish_artifact_version'
              ? 'existing-entry'
              : 'new-entry',
          'versionId': 'new-version',
        };
      default:
        throw StateError('Unexpected fixture Core call: ${request.methodName}');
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
      throw UnimplementedError();
}
