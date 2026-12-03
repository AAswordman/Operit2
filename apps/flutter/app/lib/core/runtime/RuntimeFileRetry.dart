// ignore_for_file: file_names

import 'dart:async';
import 'dart:typed_data';

import 'package:flutter/widgets.dart';

import '../bridge/OperitRuntimeBridge.dart';
import '../logging/ClientLogger.dart';
import '../proxy/generated/CoreProxyClients.g.dart';

final _materializationWatches = <OperitRuntimeBridge, _MaterializationWatch>{};

/// Shares one Core watch per bridge, including its latest revision for late
/// subscribers, and releases the bridge when no failed file view needs it.
class _MaterializationWatch {
  _MaterializationWatch(this.clients) {
    _events = StreamController<int>.broadcast(
      onListen: () {
        try {
          _upstream = clients.application
              .workspaceService()
              .materializedFilesRevisionFlow()
              .listen((revision) {
                _latest = revision;
                _events.add(revision);
              }, onError: _events.addError);
        } catch (error, stackTrace) {
          _events.addError(error, stackTrace);
        }
      },
      onCancel: () {
        _materializationWatches.remove(clients.bridge);
        unawaited(_upstream?.cancel());
        unawaited(_events.close());
      },
    );
  }

  final GeneratedCoreProxyClients clients;
  late final StreamController<int> _events;
  StreamSubscription<int>? _upstream;
  int? _latest;

  Stream<int> get stream => Stream<int>.multi((listener) {
    final subscription = _events.stream.listen(
      listener.add,
      onError: listener.addError,
      onDone: listener.close,
    );
    final latest = _latest;
    if (latest != null) listener.add(latest);
    listener.onCancel = subscription.cancel;
  }).distinct();
}

/// Rebuilds failed file images after local bytes land, without polling or
/// changing their file access policy. Successful views release the watch.
class RuntimeFileRetry extends StatefulWidget {
  const RuntimeFileRetry({
    super.key,
    required this.clients,
    required this.load,
    required this.builder,
  });

  final GeneratedCoreProxyClients clients;
  final Future<Uint8List> Function() load;
  final Widget Function(
    Future<Uint8List> Function() read,
    int revision,
    VoidCallback failed,
    VoidCallback loaded,
  )
  builder;

  @override
  State<RuntimeFileRetry> createState() => _RuntimeFileRetryState();
}

class _RuntimeFileRetryState extends State<RuntimeFileRetry> {
  StreamSubscription<int>? _subscription;
  int _revision = 0;
  bool _failed = false;
  bool _loading = false;
  bool _changedWhileLoading = false;

  Future<Uint8List> _read() async {
    _loading = true;
    _changedWhileLoading = false;
    try {
      return await widget.load();
    } catch (_) {
      _onFailure();
      rethrow;
    } finally {
      _loading = false;
      if (_failed && _changedWhileLoading) _retry();
    }
  }

  void _onFailure() {
    _failed = true;
    // Error/frame builders may run during layout. Install watches outside that
    // frame; their initial snapshot closes the read/subscribe race once.
    scheduleMicrotask(() {
      if (!mounted || !_failed || _subscription != null) return;
      final watch = _materializationWatches.putIfAbsent(
        widget.clients.bridge,
        () => _MaterializationWatch(widget.clients),
      );
      _subscription = watch.stream.listen(
        (_) {
          if (_loading) {
            _changedWhileLoading = true;
          } else if (_failed) {
            _retry();
          }
        },
        onError: (Object error, StackTrace stackTrace) {
          ClientLogger.w(
            'File materialization watch failed',
            tag: 'RuntimeFileRetry',
            error: error,
            stackTrace: stackTrace,
          );
        },
      );
    });
  }

  void _onLoaded() {
    _failed = false;
    final subscription = _subscription;
    _subscription = null;
    unawaited(subscription?.cancel());
  }

  void _retry() {
    if (!mounted) return;
    setState(() {
      _failed = false;
      _revision++;
    });
  }

  @override
  void dispose() {
    unawaited(_subscription?.cancel());
    super.dispose();
  }

  @override
  Widget build(BuildContext context) =>
      widget.builder(_read, _revision, _onFailure, _onLoaded);
}
