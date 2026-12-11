import 'dart:async';
import 'dart:typed_data';

import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/data/preferences/VoiceInputPreferences.dart';

/// In-memory Core preference owner with real generated call/watch decoding.
class VoiceInputPreferenceBridge extends OperitRuntimeBridge {
  final values = <String, Object?>{};
  final writes = <Map<String, Object?>>[];
  final _watches = <CoreWatchRequest, StreamController<CoreEvent>>{};
  Object? readError;
  Object? writeError;
  Future<void>? pendingWrite;

  GeneratedCoreProxyClients get clients => GeneratedCoreProxyClients(this);
  VoiceInputPreferences get preferences => VoiceInputPreferences(clients: clients);
  int get activeWatches => _watches.length;

  void publish(Map<String, Object?> next) {
    values..clear()..addAll(next);
    for (final entry in _watches.entries) {
      entry.value.add(_event(entry.key, 'Changed'));
    }
  }

  CoreEvent _event(CoreWatchRequest request, String kind) => CoreEvent.raw(
    requestId: request.requestId,
    target: request.target,
    propertyName: request.propertyName,
    kind: kind,
    valueBytes: encodeCoreLink(Map<String, Object?>.of(values)),
    decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
  );

  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    final args = request.args as Map;
    expect(args['fileName'], 'user_preferences.preferences.json');
    switch (request.methodName) {
      case 'getPreferences':
        if (readError case final Object error) throw error;
        return encodeCoreLink({'Ok': <String, Object?>{
          for (final key in (args['keys'] as List).cast<String>())
            if (values.containsKey(key)) key: values[key],
        }});
      case 'setPreferences':
        await pendingWrite;
        if (writeError case final Object error) throw error;
        final update = (args['values'] as Map).cast<String, Object?>();
        writes.add(Map<String, Object?>.of(update));
        publish(<String, Object?>{...values, ...update});
        return encodeCoreLink({'Ok': null});
      default:
        throw StateError('Unexpected voice preference call: ${request.methodName}');
    }
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    expect(request.propertyName, 'preferencesFlow');
    expect((request.args as Map)['fileName'], 'user_preferences.preferences.json');
    if (readError case final Object error) return Stream<CoreEvent>.error(error);
    late final StreamController<CoreEvent> controller;
    controller = StreamController<CoreEvent>(
      onListen: () => controller.add(_event(request, 'Snapshot')),
      onCancel: () => _watches.remove(request),
    );
    _watches[request] = controller;
    return controller.stream;
  }

  @override
  Future<CorePushSink> push(CorePushRequest request) => throw UnimplementedError();

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) => throw UnimplementedError();
}