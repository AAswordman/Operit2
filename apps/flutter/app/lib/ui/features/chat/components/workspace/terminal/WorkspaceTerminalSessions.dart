// ignore_for_file: file_names

import 'package:operit2/core/bridge/ProxyCoreRuntimeBridge.dart';
import 'package:operit2/core/proxy/generated/CoreProxyClients.g.dart';
import 'package:operit2/core/proxy/generated/CoreProxyModels.g.dart'
    as core_proxy;
import '../WorkspaceArtifactOwner.dart';

/// Adds presentation ownership to the generated Core terminal session state.
class WorkspaceTerminalSessionInfo
    extends core_proxy.RuntimeTerminalSessionInfo {
  /// Creates an owned terminal artifact while retaining the Core session fields.
  const WorkspaceTerminalSessionInfo({
    required super.sessionId,
    required super.sessionName,
    required super.platform,
    required super.terminal,
    required super.terminalType,
    required super.sessionKind,
    required super.workingDir,
    required super.commandRunning,
    this.owner,
  });

  /// Attaches ownership without changing the host's session identifier.
  factory WorkspaceTerminalSessionInfo.fromCore(
    core_proxy.RuntimeTerminalSessionInfo session, {
    WorkspaceArtifactOwner? owner,
  }) => WorkspaceTerminalSessionInfo(
    sessionId: session.sessionId,
    sessionName: session.sessionName,
    platform: session.platform,
    terminal: session.terminal,
    terminalType: session.terminalType,
    sessionKind: session.sessionKind,
    workingDir: session.workingDir,
    commandRunning: session.commandRunning,
    owner: owner,
  );

  final WorkspaceArtifactOwner? owner;
}

/// Adds the terminal title used only by the Flutter presentation layer.
extension WorkspaceTerminalSessionInfoPresentation
    on core_proxy.RuntimeTerminalSessionInfo {
  /// Returns the trimmed title displayed for this terminal session.
  String get title => sessionName.trim();
}

/// Uses the generated Core terminal screen directly in Flutter.
typedef WorkspaceTerminalScreen = core_proxy.RuntimeTerminalScreen;

class WorkspaceTerminalSessions {
  const WorkspaceTerminalSessions({
    this.targetNodeId,
    GeneratedCoreProxyClients clients = const GeneratedCoreProxyClients(
      ProxyCoreRuntimeBridge(),
    ),
  }) : _clients = clients;

  final GeneratedCoreProxyClients _clients;
  final String? targetNodeId;

  GeneratedServicesRuntimeTerminalServiceCoreProxy get _terminal =>
      _clients.servicesRuntimeTerminalService;

  Future<List<WorkspaceTerminalSessionInfo>> listSessions() async {
    return (await _terminal.listTerminalSessions(
      targetNodeId: targetNodeId,
    )).map(WorkspaceTerminalSessionInfo.fromCore).toList(growable: false);
  }

  Stream<List<WorkspaceTerminalSessionInfo>> watchSessions() {
    return _terminal.terminalSessionsFlow().map(
      (sessions) => sessions
          .map(WorkspaceTerminalSessionInfo.fromCore)
          .toList(growable: false),
    );
  }

  /// Returns the host-declared terminal type for manual PTY creation.
  Future<String> defaultTerminalType() {
    return _terminal.defaultTerminalType(targetNodeId: targetNodeId);
  }

  /// Returns every terminal type exposed by the active runtime host.
  Future<core_proxy.RuntimeTerminalInfo> terminalInfo() {
    return _terminal.terminalInfo(targetNodeId: targetNodeId);
  }

  /// Starts a typed PTY session.
  Future<String> startPtySession({
    required String sessionName,
    required String terminal,
    required String terminalType,
    required String workingDirectory,
    required int rows,
    required int columns,
  }) async {
    return _terminal.startTerminalPty(
      targetNodeId: targetNodeId,
      sessionName: sessionName,
      terminal: terminal,
      terminalType: terminalType,
      workingDir: workingDirectory,
      rows: rows,
      cols: columns,
    );
  }

  Future<WorkspaceTerminalScreen> getSessionScreen(String sessionId) async {
    return _terminal.getTerminalSessionScreen(
      sessionId: sessionId,
      targetNodeId: targetNodeId,
    );
  }

  Future<void> inputSession({
    required String sessionId,
    required String input,
  }) async {
    await _terminal.inputTerminalSession(
      sessionId: sessionId,
      input: input,
      targetNodeId: targetNodeId,
    );
  }

  Future<void> closePtySession(String sessionId) {
    return _terminal.closeTerminalPty(
      sessionId: sessionId,
      targetNodeId: targetNodeId,
    );
  }
}
