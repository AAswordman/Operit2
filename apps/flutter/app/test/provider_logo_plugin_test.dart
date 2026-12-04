import 'dart:typed_data';

import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/ui/features/settings/model/ProviderLogo.dart';

/// Answers a plugin package's manifest logo the way Core does.
class _LogoBridge extends OperitRuntimeBridge {
  final reads = <String>[];

  /// Returns the current Result envelope and the real logo DTO shape.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    if (request.methodName == 'readToolPkgLogoBytes') {
      final args = request.args as Map;
      reads.add(args['packageName'] as String);
      return encodeCoreLink({
        'Ok': <String, Object?>{
          'resourceKey': 'package_logo',
          'mimeType': 'image/svg+xml',
          'fileName': 'logo.svg',
          'bytes': Uint8List.fromList(
            '<svg xmlns="http://www.w3.org/2000/svg" width="8" height="8">'
                    '<rect width="8" height="8" fill="#0EC7A8"/></svg>'
                .codeUnits,
          ),
        },
      });
    }
    throw UnsupportedError('Unexpected Core call: ${request.methodName}');
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      throw UnsupportedError('Watches are not used by this test');

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      watchStream(request).first;

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnsupportedError('Push streams are not used by this test');
}

void main() {
  Future<_LogoBridge> pumpLogo(
    WidgetTester tester, {
    String? packageName,
  }) async {
    final bridge = _LogoBridge();
    await tester.pumpWidget(
      MaterialApp(
        home: Scaffold(
          body: Center(
            child: ProviderLogo(
              providerTypeId: 'workbuddy',
              fallbackName: 'WorkBuddy',
              clients: GeneratedCoreProxyClients(bridge),
              pluginPackageName: packageName,
            ),
          ),
        ),
      ),
    );
    await tester.pumpAndSettle();
    return bridge;
  }

  testWidgets('a plugin provider shows its package logo', (tester) async {
    final bridge = await pumpLogo(tester, packageName: 'com.operit.workbuddy');
    expect(bridge.reads, ['com.operit.workbuddy']);
    expect(find.byType(SvgPicture), findsOneWidget);
  });

  testWidgets('without a package the initial stands for the provider', (
    tester,
  ) async {
    final bridge = await pumpLogo(tester);
    expect(bridge.reads, isEmpty);
    expect(find.byType(SvgPicture), findsNothing);
    expect(find.text('W'), findsOneWidget);
  });

  test("the provider type id names the package behind a plugin provider", () {
    expect(
      ProviderLogo.pluginPackageOf('toolpkg:com.operit.workbuddy:workbuddy'),
      'com.operit.workbuddy',
    );
    expect(
      ProviderLogo.pluginPackageOf('toolpkg:org.vendor-kits:GLM'),
      'org.vendor-kits',
    );
    expect(ProviderLogo.pluginPackageOf('OPENAI'), isNull);
    expect(ProviderLogo.pluginPackageOf('toolpkg:'), isNull);
    expect(ProviderLogo.pluginPackageOf('toolpkg:only-owner'), isNull);
    expect(ProviderLogo.pluginPackageOf('toolpkg::id'), isNull);
    expect(ProviderLogo.pluginPackageOf('toolpkg:owner:'), isNull);
    expect(ProviderLogo.pluginPackageOf(''), isNull);
    expect(ProviderLogo.pluginPackageOf(null), isNull);
  });
}
