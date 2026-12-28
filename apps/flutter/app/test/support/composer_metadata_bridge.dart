import 'dart:async';
import 'dart:typed_data';

import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';

/// Resolves model metadata so diagnostic timers finish within the widget test.
class ComposerMetadataBridge extends OperitRuntimeBridge {
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    switch (request.methodName) {
      case 'getModelBindingForFunction':
      case 'chatModelBinding':
        return encodeCoreLink({
          'Ok': {'providerId': 'fixture', 'modelId': 'test'},
        });
      case 'getAllModelSummaries':
      case 'getProviderProfiles':
      case 'getToolPkgPublicApiOwners':
        return encodeCoreLink({'Ok': []});
      default:
        return Completer<Uint8List>().future;
    }
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) =>
      throw UnimplementedError();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) =>
      throw UnimplementedError();

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) =>
      const Stream<CoreEvent>.empty();
}
