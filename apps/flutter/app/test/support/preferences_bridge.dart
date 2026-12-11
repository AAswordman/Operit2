import 'dart:async';
import 'dart:typed_data';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/bridge/OperitRuntimeBridge.dart';
import 'package:operit2/core/link/CoreLinkCodec.dart';
import 'package:operit2/core/link/CoreLinkProtocol.dart';

const _userFile = 'user_preferences.preferences.json';
const _languageFile = 'app_language.preferences.json';
const _zoomFile = 'application_zoom.preferences.json';
const _dockFile = 'sidebar_dock.preferences.json';

/// Supplies exact Core calls and real encoded watch events for preference consumers.
class PreferenceBridge extends OperitRuntimeBridge {
  final valuesByFile = <String, Map<String, Object?>>{
    for (final file in [_userFile, _languageFile, _zoomFile, _dockFile])
      file: <String, Object?>{},
  };
  final List<CoreCallRequest> calls = <CoreCallRequest>[];
  final List<CoreWatchRequest> watchRequests = <CoreWatchRequest>[];
  final Map<CoreWatchRequest, StreamController<CoreEvent>> _watches = {};
  int preferenceWrites = 0;
  String? localZoom;
  int preferenceRemovals = 0;
  Future<void>? nextPreferenceRead;
  Object? watchError;
  Object? readError;
  Object? writeError;

  /// Reports the number of active physical watches after cancellation.
  int get activeWatches => _watches.length;

  /// Publishes a committed peer snapshot without invoking a local preference setter.
  void applyPeerPreferences(String fileName, Map<String, Object?> values) {
    valuesByFile[fileName] = Map<String, Object?>.of(values);
    for (final entry in _watches.entries) {
      if (entry.key.propertyName == 'preferencesFlow' &&
          (entry.key.args as Map)['fileName'] == fileName) {
        entry.value.add(_event(entry.key, 'Changed', values));
      }
    }
  }

  /// Implements only the exact reads and writes required by the cache owners.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    calls.add(request);
    final args = request.args as Map;
    switch (request.methodName) {
      case 'applicationZoomPath':
        expect(request.target, 'core/repository.runtimeStorageRepository');
        return encodeCoreLink({'Ok': 'runtime/client/application_zoom.local'});
      case 'readText':
        expect(request.target, 'core/repository.runtimeStorageRepository');
        expect(args['path'], 'runtime/client/application_zoom.local');
        return encodeCoreLink({'Ok': localZoom});
      case 'writeText':
        expect(request.target, 'core/repository.runtimeStorageRepository');
        expect(args['path'], 'runtime/client/application_zoom.local');
        localZoom = args['content'] as String;
        return encodeCoreLink({'Ok': null});
      case 'getPreferences':
        if (readError case final Object error) throw error;
        final values = valuesByFile[args['fileName']]!;
        final selected = <String, Object?>{
          for (final key in (args['keys'] as List).cast<String>())
            if (values.containsKey(key)) key: values[key],
        };
        final wait = nextPreferenceRead;
        nextPreferenceRead = null;
        await wait;
        return encodeCoreLink({'Ok': selected});
      case 'patchAppearance':
        preferenceWrites++;
        for (final key in (args['removeKeys'] as List).cast<String>()) {
          valuesByFile[_userFile]!.remove(key);
        }
        valuesByFile[_userFile]!.addAll(
          (args['values'] as Map).cast<String, Object?>(),
        );
        return encodeCoreLink({'Ok': null});
      case 'removePreferences':
        preferenceRemovals++;
        for (final key in (args['keys'] as List).cast<String>()) {
          valuesByFile[args['fileName']]!.remove(key);
        }
        return encodeCoreLink({'Ok': null});
      case 'setPreferences':
        if (writeError case final Object error) throw error;
        preferenceWrites++;
        final fileName = args['fileName'] as String;
        applyPeerPreferences(fileName, {
          ...valuesByFile[fileName]!,
          ...(args['values'] as Map).cast<String, Object?>(),
        });
        return encodeCoreLink({'Ok': null});
      default:
        throw StateError(
          'Unexpected Core call: ${request.target}.${request.methodName}',
        );
    }
  }

  /// Opens an ordinary preference watch with an initial committed snapshot.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    watchRequests.add(request);
    if (watchError case final Object error) {
      return Stream<CoreEvent>.error(error);
    }
    expect(request.propertyName, 'preferencesFlow');
    final value = Map<String, Object?>.of(
      valuesByFile[(request.args as Map)['fileName']]!,
    );
    late final StreamController<CoreEvent> controller;
    controller = StreamController<CoreEvent>(
      onListen: () => controller.add(_event(request, 'Snapshot', value)),
      onCancel: () => _watches.remove(request),
    );
    _watches[request] = controller;
    return controller.stream;
  }

  /// Rejects bridge operations outside the preference cache contract.
  @override
  dynamic noSuchMethod(Invocation invocation) => super.noSuchMethod(invocation);
}

/// Encodes a real Link watch payload consumed by generated typed clients.
CoreEvent _event(CoreWatchRequest request, String kind, Object? value) =>
    CoreEvent.raw(
      requestId: request.requestId,
      target: request.target,
      propertyName: request.propertyName,
      kind: kind,
      valueBytes: encodeCoreLink(value),
      decodeValue: (bytes) => decodeCoreLink<Object?>(bytes),
    );
