// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';
import 'dart:typed_data';

import '../link/CoreLinkCodec.dart';
import '../link/CoreLinkProtocol.dart';
import 'CoreProxy.dart';

class WebWasmCoreProxy extends CoreProxy {
  const WebWasmCoreProxy();

  /// Calls the independent browser maintenance worker without loading the Core worker.
  @override
  Future<Object?> dataRescue(Map<String, Object?> request) async {
    final ready = globalContext.getProperty<JSPromise<JSAny?>>(
      '__operitDataRescueReady'.toJS,
    );
    await ready.toDart;
    final callback = globalContext.getProperty<JSFunction>(
      '__operitDataRescue'.toJS,
    );
    final promise =
        callback.callAsFunction(null, jsonEncode(request).toJS)
            as JSPromise<JSString>;
    final encoded = (await promise.toDart).toDart;
    final response = jsonDecode(encoded) as Map<String, Object?>;
    if (response['ok'] != true) throw StateError(response['error'] as String);
    return response['value'];
  }

  /// Reads the browser Host's default logical Runtime storage roots.
  @override
  Future<Map<Object?, Object?>> runtimeStorageDefaults() {
    return _invokeStoragePaths('runtimeStorageDefaults', const <JSAny?>[]);
  }

  /// Normalizes explicit logical Runtime roots through the browser Host.
  @override
  Future<Map<Object?, Object?>> runtimeStoragePaths(
    String runtimeRoot,
    String workspaceRoot,
  ) {
    return _invokeStoragePaths('runtimeStoragePaths', <JSAny?>[
      runtimeRoot.toJS,
      workspaceRoot.toJS,
    ]);
  }

  /// Installs identity-isolated logical roots on the browser Host.
  @override
  Future<void> setRuntimeStorageRoots(
    String runtimeRoot,
    String workspaceRoot,
  ) {
    return _invokeVoid('setRuntimeStorageRoots', <JSAny?>[
      runtimeRoot.toJS,
      workspaceRoot.toJS,
    ]);
  }

  /// Reads the browser bootstrap record before Runtime calls are dispatched.
  @override
  Future<String?> runtimeBootstrapRead() {
    return _invokeString('runtimeBootstrapRead', const <JSAny?>[]);
  }

  /// Persists one validated browser bootstrap record.
  @override
  Future<void> runtimeBootstrapWrite(String content) {
    return _invokeVoid('runtimeBootstrapWrite', <JSAny?>[content.toJS]);
  }

  /// Reloads the browser after selecting another bootstrap identity.
  @override
  Future<void> restartApplication() {
    return _invokeVoid('restartApplication', const <JSAny?>[]);
  }

  /// Browser runtimes host no gateway identities; callers keep the reload path.
  @override
  Future<String?> switchRuntimeIdentity(
    String runtimeRoot,
    String workspaceRoot,
  ) async {
    return null;
  }

  /// Browser runtimes host no external gateway; there is nothing to stop.
  @override
  Future<void> stopGateway() async {}

  /// Sends one Core call through the browser carrier without decoding its payload.
  @override
  Future<Uint8List> callBytes(CoreCallRequest request) async {
    return _invokeBytes('call', <JSAny?>[
      encodeNativeCoreCallRequest(request).toBytes().toJS,
    ]);
  }

  /// Sends one control call through the browser carrier without decoding its payload.
  @override
  Future<Uint8List> callControlBytes(CoreCallRequest request) async {
    return _invokeBytes('controlCall', <JSAny?>[
      encodeNativeCoreCallRequest(request).toBytes().toJS,
    ]);
  }

  /// Opens a client-owned Link input stream through the web runtime carrier.
  @override
  Future<CorePushSink> push(CorePushRequest request) async {
    final responseBytes = await _invokeBytes('pushOpen', <JSAny?>[
      encodeNativeCorePushOpenRequest(request).toBytes().toJS,
    ]);
    final pushId = decodeNativeCorePushOpenResult(responseBytes);
    if (pushId != request.requestId) {
      throw CoreLinkError(
        code: 'INVALID_RESPONSE',
        message: 'web push id mismatch: $pushId',
      );
    }
    return _WebCorePushSink(pushId);
  }

  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) async {
    final responseBytes = await _invokeBytes('watchSnapshot', <JSAny?>[
      encodeNativeCoreWatchSnapshotRequest(request).toBytes().toJS,
    ]);
    return decodeNativeCoreWatchSnapshotResult(responseBytes);
  }

  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) {
    final subscriptionId =
        'web-watch-${DateTime.now().microsecondsSinceEpoch}-${_nextWebWatchSubscriptionIndex++}';
    final controller = StreamController<CoreEvent>();
    var openingFailed = false;
    late final JSFunction onEvent;
    onEvent = ((JSUint8Array frameBytes) {
      _dispatchWatchFrame(controller, subscriptionId, frameBytes.toDart);
    }).toJS;

    controller.onListen = () {
      unawaited(() async {
        try {
          final subscriptionBytes = await _invokeBytes('watchStream', <JSAny?>[
            encodeNativeCoreWatchStreamRequest(
              subscriptionId,
              request,
            ).toBytes().toJS,
            onEvent,
          ]);
          final openedSubscriptionId = decodeNativeCoreWatchStreamResult(
            subscriptionBytes,
          );
          if (openedSubscriptionId != subscriptionId) {
            throw CoreLinkError(
              code: 'INVALID_RESPONSE',
              message:
                  'web watch subscription id mismatch: $openedSubscriptionId',
            );
          }
        } catch (error, stackTrace) {
          openingFailed = true;
          if (!controller.isClosed) {
            controller.addError(error, stackTrace);
            await controller.close();
          }
        }
      }());
    };
    controller.onCancel = () async {
      if (!openingFailed) {
        await _closeNativeWebWatchStream(subscriptionId);
      }
    };
    return controller.stream;
  }
}

class _WebCorePushSink implements CorePushSink {
  /// Creates an ordered web push sink.
  _WebCorePushSink(this._pushId);

  final String _pushId;
  Future<void> _tail = Future<void>.value();
  int _sequence = 0;
  bool _closed = false;

  /// Queues one input item on the persistent push carrier.
  @override
  Future<void> add(Object? args) {
    if (_closed) {
      throw StateError('Link push stream is closed');
    }
    final sequence = _sequence++;
    _tail = _tail.then((_) async {
      final responseBytes = await _invokeBytes('pushItem', <JSAny?>[
        encodeNativeCorePushItem(_pushId, sequence, args).toBytes().toJS,
      ]);
      decodeNativeCoreVoidResult(responseBytes);
    });
    return _tail;
  }

  /// Flushes queued items and closes the persistent push stream.
  @override
  Future<void> close() async {
    if (_closed) {
      return;
    }
    _closed = true;
    await _tail;
    final responseBytes = await _invokeBytes('pushClose', <JSAny?>[
      _pushId.toJS,
    ]);
    decodeNativeCoreVoidResult(responseBytes);
  }
}

int _nextWebWatchSubscriptionIndex = 0;

/// Routes explicit value, error, and terminal notifications from the shared owner.
void _dispatchWatchFrame(
  StreamController<CoreEvent> controller,
  String subscriptionId,
  Uint8List frameBytes,
) {
  if (controller.isClosed) {
    return;
  }
  try {
    if (frameBytes.length < 9) {
      throw const FormatException('Truncated Core watch frame');
    }
    final payload = Uint8List.sublistView(frameBytes, 9);
    switch (frameBytes[0]) {
      case 1:
        final frame = decodeNativeCoreWatchFrame(payload);
        if (frame.subscriptionId != subscriptionId) {
          throw CoreLinkError(
            code: 'INVALID_RESPONSE',
            message:
                'web watch subscription id mismatch: ${frame.subscriptionId}',
          );
        }
        controller.add(frame.event);
      case 2:
        decodeNativeCoreVoidResult(payload);
        throw const FormatException('Expected Core watch error');
      case 3:
        unawaited(controller.close());
      default:
        throw FormatException(
          'Unknown Core watch frame kind: ${frameBytes[0]}',
        );
    }
  } catch (error, stackTrace) {
    controller.addError(error, stackTrace);
    unawaited(controller.close());
  }
}

/// Closes one wasm watch subscription and validates its direct acknowledgement.
Future<void> _closeNativeWebWatchStream(String subscriptionId) async {
  final responseBytes = await _invokeBytes('closeWatchStream', <JSAny?>[
    subscriptionId.toJS,
  ]);
  decodeNativeCoreVoidResult(responseBytes);
}

/// Invokes one binary wasm runtime method.
Future<Uint8List> _invokeBytes(String method, List<JSAny?> args) async {
  final value = await _invokeValue(method, args);
  if (value.isA<JSUint8Array>()) {
    return (value as JSUint8Array).toDart;
  }
  throw CoreLinkError(
    code: 'WEB_WASM_BRIDGE_INVALID_RESPONSE',
    message: 'window.__operitRuntime.$method returned a non-binary value',
  );
}

/// Invokes one web Runtime method and returns its JavaScript value.
Future<JSAny?> _invokeValue(String method, List<JSAny?> args) async {
  var runtime = globalContext.getProperty<JSAny?>('__operitRuntime'.toJS);
  if (runtime.isUndefinedOrNull) {
    final ready = globalContext.getProperty<JSAny?>(
      '__operitRuntimeReady'.toJS,
    );
    if (ready.isA<JSPromise<JSAny?>>()) {
      await (ready as JSPromise<JSAny?>).toDart;
      runtime = globalContext.getProperty<JSAny?>('__operitRuntime'.toJS);
    }
  }
  if (runtime.isUndefinedOrNull) {
    throw const CoreLinkError(
      code: 'WEB_WASM_BRIDGE_NOT_INSTALLED',
      message: 'window.__operitRuntime is not installed',
    );
  }
  final promise = (runtime as JSObject).callMethodVarArgs<JSPromise<JSAny?>>(
    method.toJS,
    args,
  );
  final value = await promise.toDart;
  return value;
}

/// Invokes one web Runtime method that must return a string.
Future<String> _invokeString(String method, List<JSAny?> args) async {
  final value = await _invokeValue(method, args);
  if (value.isA<JSString>()) {
    return (value as JSString).toDart;
  }
  throw CoreLinkError(
    code: 'WEB_WASM_BRIDGE_INVALID_RESPONSE',
    message: 'window.__operitRuntime.$method returned a non-string value',
  );
}

/// Invokes one web Runtime method that completes without a response payload.
Future<void> _invokeVoid(String method, List<JSAny?> args) async {
  final value = await _invokeValue(method, args);
  if (!value.isUndefinedOrNull) {
    throw CoreLinkError(
      code: 'WEB_WASM_BRIDGE_INVALID_RESPONSE',
      message: 'window.__operitRuntime.$method returned an unexpected value',
    );
  }
}

/// Invokes one browser storage Host method that returns normalized roots.
Future<Map<Object?, Object?>> _invokeStoragePaths(
  String method,
  List<JSAny?> args,
) async {
  final value = await _invokeValue(method, args);
  if (!value.isA<JSObject>()) {
    throw CoreLinkError(
      code: 'WEB_WASM_BRIDGE_INVALID_RESPONSE',
      message: 'window.__operitRuntime.$method returned a non-object value',
    );
  }
  final object = value as JSObject;
  return <Object?, Object?>{
    'runtimeRoot': _requiredJsStringProperty(object, 'runtimeRoot', method),
    'workspaceRoot': _requiredJsStringProperty(object, 'workspaceRoot', method),
  };
}

/// Reads one required string property from a JavaScript Host response.
String _requiredJsStringProperty(
  JSObject object,
  String property,
  String method,
) {
  final value = object.getProperty<JSAny?>(property.toJS);
  if (value.isA<JSString>()) {
    return (value as JSString).toDart;
  }
  throw CoreLinkError(
    code: 'WEB_WASM_BRIDGE_INVALID_RESPONSE',
    message: 'window.__operitRuntime.$method returned invalid $property',
  );
}
