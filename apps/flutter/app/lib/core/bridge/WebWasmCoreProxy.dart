// ignore_for_file: file_names

import 'dart:async';
import 'dart:convert';
import 'dart:js_interop';
import 'dart:js_interop_unsafe';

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
  Future<Object> callBytes(CoreCallRequest request) async {
    return _invokeCore('call', [
      request.requestId,
      request.target,
      request.methodName,
      request.args,
    ]);
  }

  /// Sends one control call through the browser carrier without decoding its payload.
  @override
  Future<Object> callControlBytes(CoreCallRequest request) async {
    return _invokeCore('controlCall', [
      request.requestId,
      request.target,
      request.methodName,
      request.args,
    ]);
  }

  /// Opens a client-owned Link input stream through the web runtime carrier.
  @override
  Future<CorePushSink> push(CorePushRequest request) async {
    final responseBytes = await _invokeCore('pushOpen', [
      request.requestId,
      request.target,
      request.methodName,
      request.args,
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
    final responseBytes = await _invokeCore('watchSnapshot', [
      request.requestId,
      request.target,
      request.propertyName,
      request.args,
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
    onEvent = ((JSAny? frame) {
      _dispatchWatchFrame(
        controller,
        subscriptionId,
        frame.dartify() as List<Object?>,
      );
    }).toJS;

    controller.onListen = () {
      unawaited(() async {
        try {
          final subscriptionBytes = await _invokeCore('watchStream', [
            subscriptionId,
            request.requestId,
            request.target,
            request.propertyName,
            request.args,
          ], onEvent: onEvent);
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
      final responseBytes = await _invokeCore('pushItem', [
        _pushId,
        sequence,
        args,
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
    final responseBytes = await _invokeCore('pushClose', _pushId);
    decodeNativeCoreVoidResult(responseBytes);
  }
}

int _nextWebWatchSubscriptionIndex = 0;

/// Routes explicit value, error, and terminal notifications from the shared owner.
void _dispatchWatchFrame(
  StreamController<CoreEvent> controller,
  String subscriptionId,
  List<Object?> frame,
) {
  if (controller.isClosed) {
    return;
  }
  try {
    final payload = CoreLinkDecodedValue(frame[1]);
    switch (frame[0]) {
      case 1:
        final eventFrame = decodeNativeCoreWatchFrame(payload);
        if (eventFrame.subscriptionId != subscriptionId) {
          throw CoreLinkError(
            code: 'INVALID_RESPONSE',
            message:
                'web watch subscription id mismatch: ${eventFrame.subscriptionId}',
          );
        }
        controller.add(eventFrame.event);
      case 2:
        decodeNativeCoreVoidResult(payload);
        throw const FormatException('Expected Core watch error');
      case 3:
        unawaited(controller.close());
      default:
        throw FormatException('Unknown Core watch frame kind: ${frame[0]}');
    }
  } catch (error, stackTrace) {
    controller.addError(error, stackTrace);
    unawaited(controller.close());
  }
}

/// Closes one wasm watch subscription and validates its direct acknowledgement.
Future<void> _closeNativeWebWatchStream(String subscriptionId) async {
  final responseBytes = await _invokeCore('closeWatchStream', subscriptionId);
  decodeNativeCoreVoidResult(responseBytes);
}

/// Sends prepared arguments to the existing worker and binds its decoded response.
Future<CoreLinkDecodedValue> _invokeCore(
  String operation,
  Object? payload, {
  JSFunction? onEvent,
}) async {
  await globalContext
      .getProperty<JSPromise<JSAny?>>('__operitRuntimeReady'.toJS)
      .toDart;
  final runtime = globalContext.getProperty<JSObject>(
    '__operitDecodedRuntime'.toJS,
  );
  final result = await runtime.callMethodVarArgs<JSPromise<JSAny?>>(
    'invoke'.toJS,
    [operation.toJS, payload.jsify(), onEvent],
  ).toDart;
  return CoreLinkDecodedValue(result.dartify());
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
