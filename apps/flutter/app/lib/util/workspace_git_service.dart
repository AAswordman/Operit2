// ignore_for_file: file_names

import 'dart:convert' show jsonDecode;
import 'dart:io' show Platform;

import 'package:flutter/foundation.dart' show kIsWeb;

import '../core/proxy/generated/CoreProxyClients.g.dart';
import '../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;

/// The outcome of one workspace Git operation.
class WorkspaceGitResult {
  const WorkspaceGitResult({required this.ok, required this.message});

  final bool ok;
  final String message;
}

/// Configures and removes plain local Git version control for a workspace.
///
/// All commands run through the workspace owner's authenticated core-command
/// transport, so they target the correct workspace even on a remote device.
/// No credential is ever written to the command line: configuration only sets
/// the identity (name/email) from the signed-in GitHub account, which is public
/// data. Pushing remains the user's responsibility and is never attempted here.
class WorkspaceGitService {
  WorkspaceGitService(this._clients);

  final GeneratedCoreProxyClients _clients;

  /// Runs an arbitrary program inside the given workspace in JSON mode and
  /// returns the structured `{exitCode, stdout, stderr, ...}` payload.
  Future<Map<Object?, Object?>> _exec(
    String workspaceId,
    String program,
    List<String> args,
  ) async {
    final value = await _clients.application.runCoreCommand(
      args: <String>[
        '--json',
        'workspace',
        'exec',
        workspaceId,
        program,
        ...args,
      ],
    );
    if (value is! Map<Object?, Object?>) {
      throw StateError('Invalid core command output');
    }
    // In JSON mode the structured payload is serialized into `stdout`.
    final stdout = value['stdout'];
    if (stdout is Map<Object?, Object?>) return stdout;
    if (stdout is String && stdout.trim().isNotEmpty) {
      final decoded = jsonDecode(stdout);
      if (decoded is Map<Object?, Object?>) return decoded;
    }
    return value;
  }

  /// Runs a git subcommand inside the given workspace.
  Future<Map<Object?, Object?>> _git(
    String workspaceId,
    List<String> args,
  ) => _exec(workspaceId, 'git', args);

  static String _messageOf(Map<Object?, Object?> value) {
    final stderr = value['stderr']?.toString().trim() ?? '';
    if (stderr.isNotEmpty) return stderr;
    return value['stdout']?.toString().trim() ?? '';
  }

  static bool _succeeded(Map<Object?, Object?> value) {
    final exitCode = value['exitCode'];
    if (exitCode is int) return exitCode == 0;
    if (exitCode is num) return exitCode == 0;
    return false;
  }

  /// Whether the workspace directory is already a Git repository.
  Future<bool> isRepository(String workspaceId) async {
    try {
      final value = await _git(
        workspaceId,
        const <String>['rev-parse', '--is-inside-work-tree'],
      );
      return _succeeded(value);
    } catch (_) {
      return false;
    }
  }

  /// Initializes the workspace as a Git repository and stamps the identity of
  /// the signed-in GitHub account (falls back to the login when name is empty).
  Future<WorkspaceGitResult> configure(String workspaceId) async {
    core_proxy.CoreDataPreferencesGitHubAuthPreferencesGitHubUser? user;
    try {
      final auth = _clients.preferencesGitHubAuthPreferences;
      if (await auth.isLoggedIn()) user = await auth.getCurrentUserInfo();
    } catch (_) {
      user = null;
    }

    try {
      final init = await _git(workspaceId, const <String>['init']);
      if (!_succeeded(init)) {
        return WorkspaceGitResult(ok: false, message: _messageOf(init));
      }

      final identity = <String>[];
      if (user != null) {
        final name = user.name?.trim();
        identity.add(name == null || name.isEmpty ? user.login : name);
        final email = user.email?.trim();
        // GitHub may hide the email; a local-only no-reply form keeps commits
        // attributable without leaking a private address.
        identity.add(email == null || email.isEmpty
            ? '${user.login}@users.noreply.github.com'
            : email);
      }
      if (identity.length == 2) {
        final nameResult = await _git(
          workspaceId,
          <String>['config', 'user.name', identity[0]],
        );
        if (!_succeeded(nameResult)) {
          return WorkspaceGitResult(ok: false, message: _messageOf(nameResult));
        }
        final emailResult = await _git(
          workspaceId,
          <String>['config', 'user.email', identity[1]],
        );
        if (!_succeeded(emailResult)) {
          return WorkspaceGitResult(ok: false, message: _messageOf(emailResult));
        }
      }
      return const WorkspaceGitResult(ok: true, message: '');
    } catch (error) {
      return WorkspaceGitResult(ok: false, message: error.toString());
    }
  }

  /// Removes Git version control by deleting the workspace's .git directory.
  ///
  /// The workspace is verified to be a repository first, then a native remove
  /// command is run in the workspace root. A bare `.git` path is used (never a
  /// user-supplied path), so the operation cannot escape the workspace.
  Future<WorkspaceGitResult> remove(String workspaceId) async {
    try {
      if (!await isRepository(workspaceId)) {
        return const WorkspaceGitResult(ok: false, message: 'Not a git repository');
      }
      final List<String> args;
      final String program;
      if (!kIsWeb && Platform.isWindows) {
        program = 'cmd';
        args = const <String>['/c', 'rmdir', '/s', '/q', '.git'];
      } else {
        program = 'rm';
        args = const <String>['-rf', '.git'];
      }
      final value = await _exec(workspaceId, program, args);
      if (!_succeeded(value)) {
        return WorkspaceGitResult(ok: false, message: _messageOf(value));
      }
      return const WorkspaceGitResult(ok: true, message: '');
    } catch (error) {
      return WorkspaceGitResult(ok: false, message: error.toString());
    }
  }
}
