// ignore_for_file: file_names
import 'dart:async';
import 'dart:isolate';

import 'package:flutter/foundation.dart' show debugPrint, visibleForTesting;
import 'package:flutter/services.dart';

import '../link/CoreLinkCodec.dart';
import '../link/CoreLinkProtocol.dart';
import 'CoreProxy.dart';
import 'CoreByteTransport.dart';
import 'FfiCoreProxy.dart';
import 'FfiCoreTransport.dart';
import 'MethodChannelRuntimeHost.dart';

/// Owns native Core operations and transfers unchanged wire frames to typed consumers.
class BackgroundCoreProxy extends CoreProxy {
  /// Uses the platform host only for lifecycle and descriptor initialization.
  const BackgroundCoreProxy();
  static final _host = MethodChannelRuntimeHost();
  static Future<_CoreWorkerClient>? _opening;

  /// Shares one worker startup and releases failed attempts for subsequent callers.
  Future<_CoreWorkerClient> _worker() {
    final opening = _opening;
    if (opening != null) return opening;
    late final Future<_CoreWorkerClient> pending;
    pending = _CoreWorkerClient.open().catchError((
      Object error,
      StackTrace stack,
    ) {
      if (identical(_opening, pending)) _opening = null;
      Error.throwWithStackTrace(error, stack);
    });
    return _opening = pending;
  }

  /// Releases the connection worker after its native subscriptions have closed.
  Future<void> close() async {
    final opening = _opening;
    _opening = null;
    if (opening != null) await (await opening).close();
  }

  /// Encodes and submits calls on the worker while preserving the indexed wire result.
  @override
  Future<Object> callBytes(CoreCallRequest request) async =>
      (await (await _worker()).request(_WorkerOperation.call, request))!;

  /// Gives control calls the same concurrent worker-owned native submission path.
  @override
  Future<Object> callControlBytes(CoreCallRequest request) =>
      callBytes(request);

  /// Opens an independently cancellable watch without exposing native frames to UI code.
  @override
  Stream<CoreEvent> watchStream(CoreWatchRequest request) async* {
    yield* (await _worker()).watch(request);
  }

  /// Receives one indexed snapshot through the common binary codec.
  @override
  Future<CoreEvent> watchSnapshot(CoreWatchRequest request) async =>
      decodeNativeCoreWatchSnapshotResult(
        (await (await _worker()).request(_WorkerOperation.snapshot, request))!,
      );

  /// Keeps reverse-stream item encoding and native acknowledgements off the UI isolate.
  @override
  Future<CorePushSink> push(CorePushRequest request) async {
    final worker = await _worker();
    final id = await worker.request(_WorkerOperation.pushOpen, request) as int;
    return _WorkerPushSink(worker, id);
  }

  /// Delegates offline maintenance to its independent platform owner.
  @override
  Future<Object?> dataRescue(Map<String, Object?> request) =>
      _host.dataRescue(request);

  /// Reads storage configuration through the platform lifecycle channel.
  @override
  Future<Map<Object?, Object?>> runtimeStorageDefaults() =>
      _host.runtimeStorageDefaults();

  /// Resolves roots through the platform lifecycle channel.
  @override
  Future<Map<Object?, Object?>> runtimeStoragePaths(
    String runtime,
    String workspace,
  ) => _host.runtimeStoragePaths(runtime, workspace);

  /// Installs roots before establishing the worker connection.
  @override
  Future<void> setRuntimeStorageRoots(String runtime, String workspace) =>
      _host.setRuntimeStorageRoots(runtime, workspace);

  /// Reads the bootstrap record outside the active Core connection.
  @override
  Future<String?> runtimeBootstrapRead() => _host.runtimeBootstrapRead();

  /// Writes bootstrap configuration through its platform owner.
  @override
  Future<void> runtimeBootstrapWrite(String content) =>
      _host.runtimeBootstrapWrite(content);

  /// Restarts through the lifecycle owner.
  @override
  Future<void> restartApplication() => _host.restartApplication();

  /// Stops the external gateway through the platform lifecycle owner.
  @override
  Future<void> stopGateway() => _host.stopGateway();

  /// Changes the selected identity without moving the worker's native connection.
  @override
  Future<String?> switchRuntimeIdentity(String runtime, String workspace) =>
      _host.switchRuntimeIdentity(runtime, workspace);
}

enum _WorkerOperation {
  call,
  snapshot,
  watch,
  cancelWatch,
  pushOpen,
  pushItem,
  pushClose,
  close,
}

/// Retains only UI-side futures and stream subscriptions; native ownership stays in the worker.
class _CoreWorkerClient {
  /// Installs the worker mailbox after the explicit readiness handshake.
  _CoreWorkerClient(this._replies);
  late final SendPort _commands;
  final ReceivePort _replies;
  final _ready = Completer<void>();
  final Map<int, Completer<Object?>> _pending = {};
  final Map<int, StreamController<CoreEvent>> _watches = {};
  int _nextId = 0;
  Object? _failure;
  StackTrace? _failureStack;
  bool _closing = false;

  /// Opens the native descriptor on the main platform channel and attaches it in the worker.
  static Future<_CoreWorkerClient> open() async {
    final descriptor = await const MethodChannel(
      'operit/runtime',
    ).invokeMethod<String>('connectCoreFfi');
    if (descriptor == null) throw StateError('Host returned no FFI descriptor');
    final replies = ReceivePort('operit-core-worker-results');
    final client = _CoreWorkerClient(replies);
    replies.listen(client._receive);
    Isolate? isolate;
    try {
      isolate = await Isolate.spawn(
        runCoreWorker,
        (descriptor, replies.sendPort, Isolate.current),
        debugName: 'operit-core-bridge',
        onError: replies.sendPort,
        onExit: replies.sendPort,
        errorsAreFatal: true,
        paused: true,
      );
      // Install the readiness await before the worker can report a startup error.
      isolate.resume(isolate.pauseCapability!);
      await client._ready.future;
      return client;
    } catch (_) {
      isolate?.kill(priority: Isolate.immediate);
      replies.close();
      rethrow;
    }
  }

  /// Sends a value request without serializing protocol bytes on the caller isolate.
  Future<Object?> request(_WorkerOperation operation, Object? payload) {
    if (_failure case final failure?) {
      return Future.error(failure, _failureStack);
    }
    if (_closing && operation != _WorkerOperation.close) {
      return Future.error(StateError('Core connection worker is closing'));
    }
    final id = ++_nextId;
    final reply = Completer<Object?>();
    _pending[id] = reply;
    try {
      _commands.send((id, operation, payload));
    } catch (error, stack) {
      _pending.remove(id);
      reply.completeError(error, stack);
    }
    return reply.future;
  }

  /// Binds one stream generation and cancels that exact worker-owned subscription.
  Stream<CoreEvent> watch(CoreWatchRequest request) {
    final id = ++_nextId;
    late final StreamController<CoreEvent> controller;
    controller = StreamController<CoreEvent>(
      onListen: () {
        if (_failure case final failure?) {
          controller.addError(failure, _failureStack);
          unawaited(controller.close());
          return;
        }
        if (_closing) {
          controller.addError(StateError('Core connection worker is closing'));
          unawaited(controller.close());
          return;
        }
        _watches[id] = controller;
        try {
          _commands.send((id, _WorkerOperation.watch, request));
        } catch (error, stack) {
          _watches.remove(id);
          controller.addError(error, stack);
          unawaited(controller.close());
        }
      },
      onCancel: () async {
        final registered = _watches.remove(id);
        if (registered != null && _failure == null && !_closing) {
          await this.request(_WorkerOperation.cancelWatch, id);
        }
      },
    );
    return controller.stream;
  }

  /// Restores unchanged binary frames and settles their UI-side consumers.
  void _receive(dynamic message) {
    if (message is SendPort) {
      _commands = message;
      _ready.complete();
      return;
    }
    if (message == null || message is List) {
      final error = message == null
          ? StateError('Core connection worker exited')
          : RemoteError(message[0].toString(), message[1].toString());
      final stack = message == null
          ? StackTrace.current
          : StackTrace.fromString(message[1].toString());
      _fail(error, stack);
      if (!_closing) {
        // Reporting bridge failures must not issue another request through Core.
        debugPrint(
          'E/CoreWorker: Core connection worker terminated\n$error\n$stack',
        );
      }
      _replies.close();
      return;
    }
    final (id, kind, value) = message as (int, int, Object?);
    if (kind == 0) {
      final pending = _pending.remove(id);
      try {
        pending?.complete(value is _WorkerFrame ? value.restore() : value);
      } catch (error, stack) {
        pending?.completeError(error, stack);
      }
      return;
    }
    if (kind == 1) {
      try {
        final frame = decodeNativeCoreWatchFrame(
          (value as _WorkerFrame).restore(),
        );
        if (frame.subscriptionId != 'worker-watch-$id') {
          throw StateError('Core worker watch subscription mismatch');
        }
        _watches[id]?.add(frame.event);
      } catch (error, stack) {
        _watches[id]?.addError(error, stack);
      }
      return;
    }
    if (kind == 2) {
      final (failure, trace) = value as (Object, String);
      final error = failure is _WorkerFrame
          ? CoreLinkError.fromJson(
              decodeCoreLink<Map<String, Object?>>(failure.restore()),
            )
          : failure;
      final stack = StackTrace.fromString(trace);
      _pending.remove(id)?.completeError(error, stack);
      _watches[id]?.addError(error, stack);
      return;
    }
    final controller = _watches.remove(id);
    if (controller != null) unawaited(controller.close());
  }

  /// Terminates pending consumers when the connection worker fails.
  void _fail(Object error, StackTrace stack) {
    if (_failure != null) return;
    _failure = error;
    _failureStack = stack;
    if (!_ready.isCompleted) _ready.completeError(error, stack);
    for (final pending in _pending.values) {
      pending.completeError(error, stack);
    }
    _pending.clear();
    for (final watch in _watches.values) {
      watch.addError(error, stack);
      unawaited(watch.close());
    }
    _watches.clear();
  }

  /// Waits for native resource release before closing result delivery ports.
  Future<void> close() async {
    _closing = true;
    try {
      await request(_WorkerOperation.close, null);
    } finally {
      _fail(StateError('Core connection worker is closed'), StackTrace.current);
      _replies.close();
    }
  }
}

/// Serializes reverse-stream item order while the worker owns each native sink.
class _WorkerPushSink extends CorePushSink {
  /// Binds the sink handle returned by the worker.
  _WorkerPushSink(this.worker, this.id);
  final _CoreWorkerClient worker;
  final int id;
  Future<void> _tail = Future.value();
  Future<void>? _closing;

  /// Preserves producer order without performing protocol encoding locally.
  @override
  Future<void> add(Object? value) {
    if (_closing != null) throw StateError('Link push stream is closed');
    return _tail = _tail.then((_) async {
      await worker.request(_WorkerOperation.pushItem, (id, value));
    });
  }

  /// Closes the worker sink after its queued writes complete.
  @override
  Future<void> close() => _closing ??= _close();

  /// Releases the native sink even after a failed write, preserving that failure.
  Future<void> _close() async {
    AsyncError? failure;
    try {
      await _tail;
    } catch (error, stack) {
      failure = AsyncError(error, stack);
    }
    try {
      await worker.request(_WorkerOperation.pushClose, id);
    } catch (error, stack) {
      failure ??= AsyncError(error, stack);
    }
    if (failure != null) {
      Error.throwWithStackTrace(failure.error, failure.stackTrace);
    }
  }
}

/// Transfers binary storage without traversing or re-encoding any result value.
class _WorkerFrame {
  /// Detaches all wire allocations in one contiguous transferable buffer.
  _WorkerFrame(Uint8List bytes) {
    final parts = coreLinkFrameParts(bytes);
    lengths = [for (final part in parts) part.length];
    data = TransferableTypedData.fromList(parts);
  }
  late final List<int> lengths;
  late final TransferableTypedData data;

  /// Restores the original indexed frame for the existing lazy schema readers.
  Uint8List restore() {
    final bytes = data.materialize().asUint8List().asUnmodifiableView();
    var offset = 0;
    return restoreCoreLinkFrame([
      for (final length in lengths)
        Uint8List.sublistView(bytes, offset, offset += length),
    ]);
  }
}

/// Keeps failure diagnostics sendable without retaining worker-native shared allocations.
Object _prepareCoreError(Object error, StackTrace stack) => switch (error) {
  CoreLinkError() => _WorkerFrame(
    encodeCoreLink({
      'code': error.code,
      'message': error.message,
      'details': error.details,
      'location': error.location == null
          ? null
          : {
              'file': error.location!.file,
              'line': error.location!.line,
              'column': error.location!.column,
            },
      'backtrace': error.backtrace,
    }),
  ),
  FormatException() => FormatException(error.message),
  StateError() => StateError(error.message),
  _ => RemoteError(error.toString(), stack.toString()),
};

/// Owns the UI isolate's native connection and releases it when that owner exits.
@visibleForTesting
void runCoreWorker((String, SendPort, Isolate) bootstrap) {
  final (descriptor, replies, owner) = bootstrap;
  final commands = ReceivePort('operit-core-worker-commands');
  owner.addOnExitListener(commands.sendPort);
  late final FfiCoreTransport transport;
  try {
    transport = FfiCoreTransport.fromDescriptor(descriptor);
  } catch (_) {
    owner.removeOnExitListener(commands.sendPort);
    commands.close();
    rethrow;
  }
  final proxy = FfiCoreProxy(transport: transport);
  final watches = <int, StreamSubscription<_WorkerFrame>>{};
  final sinks = <int, CorePushSink>{};

  /// Releases connection-owned work even after the UI isolate has already exited.
  Future<void> close() async {
    owner.removeOnExitListener(commands.sendPort);
    commands.close();
    await transport.close();
  }

  commands.listen((dynamic message) async {
    if (message == null) {
      await close();
      Isolate.exit();
    }
    final (id, operation, payload) =
        message as (int, _WorkerOperation, Object?);
    try {
      Object? result;
      switch (operation) {
        case _WorkerOperation.call:
          final bytes = await proxy.callBytes(payload as CoreCallRequest);
          result = _WorkerFrame(bytes);
        case _WorkerOperation.snapshot:
          result = _WorkerFrame(
            await transport.request(
              CoreTransportOperation.watchSnapshot,
              encodeNativeCoreWatchSnapshotRequest(payload as CoreWatchRequest),
            ),
          );
        case _WorkerOperation.watch:
          final subscription = 'worker-watch-$id';
          watches[id] = transport
              .watch(
                subscription,
                encodeNativeCoreWatchStreamRequest(
                  subscription,
                  payload as CoreWatchRequest,
                ),
              )
              .map(_WorkerFrame.new)
              .listen(
                (event) => replies.send((id, 1, event)),
                onError: (Object error, StackTrace stack) => replies.send((
                  id,
                  2,
                  (_prepareCoreError(error, stack), stack.toString()),
                )),
                onDone: () {
                  watches.remove(id);
                  replies.send((id, 3, null));
                },
              );
          return;
        case _WorkerOperation.cancelWatch:
          await watches.remove(payload as int)?.cancel();
        case _WorkerOperation.pushOpen:
          sinks[id] = await proxy.push(payload as CorePushRequest);
          result = id;
        case _WorkerOperation.pushItem:
          final (sink, value) = payload as (int, Object?);
          await sinks[sink]!.add(value);
        case _WorkerOperation.pushClose:
          await sinks.remove(payload as int)!.close();
        case _WorkerOperation.close:
          try {
            await Future.wait([
              for (final watch in watches.values.toList()) watch.cancel(),
              for (final sink in sinks.values) sink.close(),
            ]);
          } finally {
            await close();
          }
      }
      replies.send((id, 0, result));
      if (operation == _WorkerOperation.close) Isolate.exit();
    } catch (error, stack) {
      replies.send((
        id,
        2,
        (_prepareCoreError(error, stack), stack.toString()),
      ));
      if (operation == _WorkerOperation.close) Isolate.exit();
    }
  });
  replies.send(commands.sendPort);
}
