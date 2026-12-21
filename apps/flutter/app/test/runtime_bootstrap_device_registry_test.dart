import 'dart:convert';

import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/core/runtime/RuntimeBootstrapModels.dart';

/// The Rust side (apps/cli/src/device_catalog.rs) merges the CLI legacy
/// registry into the shared client bootstrap file and seeds CLI-first
/// devices. These tests pin the Dart-parsing contract of those documents so
/// a CLI-written registry can never crash the GUI bootstrap again.
void main() {
  group('CLI-seeded device registry', () {
    const seededJson = '''
    {
      "confirmed": true,
      "runtimeRoot": "/home/user/.local/share/operit2/runtime",
      "workspaceRoot": "/home/user/.local/share/operit2/workspaces",
      "identities": [
        {"id": "identity-0123456789abcdef0123456789abcdef", "name": "", "createdAt": 1797841866631}
      ],
      "activeIdentityId": "identity-0123456789abcdef0123456789abcdef",
      "updatedAt": 1797841866631
    }
    ''';

    test('parses without optional fields and keeps the empty identity name', () {
      final config = LocalRuntimeStorageConfig.fromJson(
        jsonDecode(seededJson) as Map<String, Object?>,
      );
      expect(config.confirmed, isTrue);
      expect(config.identities, hasLength(1));
      expect(config.identities.single.name, isEmpty,
          reason: 'CLI seeds mirror the Flutter creation flow with an empty name');
      expect(config.activeIdentity.id, config.identities.single.id);
      expect(config.agreementAcceptedVersion, isNull);
      expect(config.chatBackupDirectory, isNull);
    });

    test('round-trips through toJson without dropping CLI identities', () {
      final config = LocalRuntimeStorageConfig.fromJson(
        jsonDecode(seededJson) as Map<String, Object?>,
      );
      final encoded = jsonEncode(config.toJson());
      final reparsed = LocalRuntimeStorageConfig.fromJson(
        jsonDecode(encoded) as Map<String, Object?>,
      );
      expect(reparsed.identities.single.id, config.identities.single.id);
      expect(reparsed.runtimeRoot, config.runtimeRoot);
    });
  });

  group('CLI merge into an existing Flutter registry', () {
    test('keeps flutter-owned fields verbatim and appends the cli identity', () {
      // Mirrors device_catalog.rs::merge_cli_legacy_identities output: the
      // registry unions identity records by id and leaves every other field
      // (confirmed, theme, backup directory, active pointer) untouched.
      final merged = '''
      {
        "confirmed": true,
        "runtimeRoot": "/home/user/.local/share/operit2/runtime",
        "workspaceRoot": "/home/user/.local/share/operit2/workspaces",
        "identities": [
          {"id": "identity-gui", "name": "gui", "createdAt": 1797840807984},
          {"id": "identity-0123456789abcdef0123456789abcdef", "name": "cli", "createdAt": 1792514472668}
        ],
        "activeIdentityId": "identity-gui",
        "startupThemeMode": "dark",
        "chatBackupDirectory": "/backup"
      }
      ''';
      final config = LocalRuntimeStorageConfig.fromJson(
        jsonDecode(merged) as Map<String, Object?>,
      );
      expect(config.identities.map((identity) => identity.name), ['gui', 'cli']);
      expect(config.activeIdentityId, 'identity-gui',
          reason: 'the active pointer is flutter-owned');
      expect(config.chatBackupDirectory, '/backup');
    });

    test('blank registry roots may be filled by the cli data-bearing roots', () {
      // device_catalog.rs::fill_blank_roots_from_cli output shape.
      final filled = '''
      {
        "confirmed": false,
        "runtimeRoot": "/home/user/.local/share/operit2/runtime",
        "workspaceRoot": "/home/user/.local/share/operit2/workspaces",
        "identities": [
          {"id": "identity-0123456789abcdef0123456789abcdef", "name": "", "createdAt": 1792514472668}
        ],
        "activeIdentityId": "identity-0123456789abcdef0123456789abcdef",
        "updatedAt": 1797841866631
      }
      ''';
      final config = LocalRuntimeStorageConfig.fromJson(
        jsonDecode(filled) as Map<String, Object?>,
      );
      // confirmed stays false: the Flutter onboarding contract is flutter-owned.
      expect(config.confirmed, isFalse);
      expect(config.runtimeRoot, isNotEmpty);
    });
  });

  group('agreementAcceptedVersion', () {
    test('is optional and survives a copyWith round-trip', () {
      final config = LocalRuntimeStorageConfig.platformDefault();
      expect(config.agreementAcceptedVersion, isNull);
      final accepted = config.copyWith(agreementAcceptedVersion: '3');
      expect(accepted.agreementAcceptedVersion, '3');
      final encoded = accepted.toJson();
      expect(encoded['agreementAcceptedVersion'], '3');
      expect(
        LocalRuntimeStorageConfig.platformDefault().toJson()
            .containsKey('agreementAcceptedVersion'),
        isFalse,
        reason: 'unset agreement versions must not be written',
      );
    });
  });
}
