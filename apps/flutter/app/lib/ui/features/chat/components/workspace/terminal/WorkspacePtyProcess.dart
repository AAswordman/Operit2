// ignore_for_file: file_names

import 'dart:async';
import 'dart:typed_data';

import 'package:operit2/core/bridge/ProxyCoreRuntimeBridge.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';

abstract class WorkspacePtyProcess {
  /// Returns the runtime session identifier.
  String get sessionId;

  /// Emits raw terminal output bytes.
  Stream<Uint8List> get output;

  /// Completes when the terminal process exits.
  Future<int> get exitCode;

  /// Writes raw input bytes to the terminal.
  void write(Uint8List data);

  /// Resizes the terminal viewport.
  void resize(int rows, int columns);

  /// Stops local listeners for this terminal process.
  void kill();
}

/// Attaches to an existing workspace PTY session.
WorkspacePtyProcess attachWorkspacePty(
  String sessionId, {
  String? targetNodeId,
  GeneratedCoreProxyClients clients = const GeneratedCoreProxyClients(
    ProxyCoreRuntimeBridge(),
  ),
}) {
  final terminal = clients.servicesRuntimeTerminalService;
  return _BridgeWorkspacePtyProcess(
    terminal,
    sessionId,
    targetNodeId: targetNodeId,
  );
}

class _BridgeWorkspacePtyProcess implements WorkspacePtyProcess {
  /// Creates a process wrapper around a runtime terminal service session.
  _BridgeWorkspacePtyProcess(
    this._terminal,
    this._sessionId, {
    this.targetNodeId,
  });

  /// Starts replay only when the terminal view is ready to receive every byte.
  void _listen() {
    if (_closed) return;
    _outputSubscription = _terminal
        .terminalPtyOutput(targetNodeId: targetNodeId, sessionId: _sessionId)
        .listen(
          _output.add,
          onError: _handleOutputError,
          onDone: _handleOutputDone,
        );
  }

  final GeneratedServicesRuntimeTerminalServiceCoreProxy _terminal;
  final String _sessionId;
  final String? targetNodeId;
  late final _output = StreamController<Uint8List>(onListen: _listen);
  final _exitCode = Completer<int>();
  StreamSubscription<Uint8List>? _outputSubscription;
  Timer? _resizeTimer;
  bool _closed = false;

  /// Returns the runtime session identifier.
  @override
  String get sessionId => _sessionId;

  /// Emits raw terminal output bytes.
  @override
  Stream<Uint8List> get output => _output.stream;

  /// Completes when the terminal process exits.
  @override
  Future<int> get exitCode => _exitCode.future;

  /// Writes raw input bytes to the terminal.
  @override
  void write(Uint8List data) {
    if (_closed) {
      return;
    }
    unawaited(
      _terminal
          .writeTerminalPty(
            targetNodeId: targetNodeId,
            sessionId: _sessionId,
            data: data,
          )
          .catchError((Object error, StackTrace stackTrace) {
            _handleOutputError(error, stackTrace);
            return 0;
          }),
    );
  }

  /// Resizes the terminal viewport.
  @override
  void resize(int rows, int columns) {
    if (_closed) {
      return;
    }
    _resizeTimer?.cancel();
    _resizeTimer = Timer(
      const Duration(milliseconds: 80),
      () => unawaited(
        _terminal
            .resizeTerminalPty(
              targetNodeId: targetNodeId,
              sessionId: _sessionId,
              rows: rows,
              cols: columns,
            )
            .catchError((Object error, StackTrace stackTrace) {
              _handleOutputError(error, stackTrace);
            }),
      ),
    );
  }

  /// Stops local listeners for this terminal process.
  @override
  void kill() {
    if (_closed) {
      return;
    }
    _closed = true;
    unawaited(_outputSubscription?.cancel());
    _resizeTimer?.cancel();
    unawaited(_output.close());
    if (!_exitCode.isCompleted) {
      _exitCode.complete(-1);
    }
  }

  /// Converts stream errors into terminal process completion.
  void _handleOutputError(Object error, StackTrace stackTrace) {
    if (!_closed && !_output.isClosed) {
      _output.addError(error, stackTrace);
    }
    unawaited(_finishWithExit());
  }

  /// Starts process completion when the runtime output stream ends.
  void _handleOutputDone() {
    unawaited(_finishWithExit());
  }

  /// Completes this attachment while leaving host release to the session owner.
  Future<void> _finishWithExit() async {
    if (_closed) {
      return;
    }
    _closed = true;
    _resizeTimer?.cancel();
    try {
      await _outputSubscription?.cancel();
      _outputSubscription = null;
      final code = await _terminal.pollTerminalPtyExit(
        targetNodeId: targetNodeId,
        sessionId: _sessionId,
      );
      await _output.close();
      if (!_exitCode.isCompleted) {
        _exitCode.complete(code ?? -1);
      }
    } catch (error) {
      if (!_output.isClosed) {
        await _output.close();
      }
      if (!_exitCode.isCompleted) {
        _exitCode.complete(-1);
      }
    }
  }
}
