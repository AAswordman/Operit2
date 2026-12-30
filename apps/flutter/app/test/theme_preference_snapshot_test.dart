import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/data/preferences/UserPreferencesManager.dart';
import 'package:operit_ui/operit_ui.dart' as shared_theme;

/// Verifies that a theme snapshot remains identical after window transport.
void main() {
  test(
    'theme preference snapshot survives JSON transport',
    _verifyThemePreferenceSnapshotJsonTransport,
  );
  test('application reuses the shared snapshot type and defaults', () {
    expect(
      identical(
        UserPreferencesManager.defaultThemePreferenceSnapshot,
        shared_theme.ThemePreferenceDefaults.snapshot,
      ),
      isTrue,
    );
    expect(
      UserPreferencesManager.defaultThemePreferenceSnapshot,
      isA<shared_theme.ThemePreferenceSnapshot>(),
    );
  });
  test(
    'Rust saved theme fixture decodes with the current Flutter contract',
    () {
      final json = Map<String, Object?>.from(
        jsonDecode(
              File(
                '../../../core/crates/runtime/application/src/data/preferences/'
                'theme_snapshot_fixture.json',
              ).readAsStringSync(),
            )
            as Map,
      );
      final snapshot = ThemePreferenceSnapshot.fromJson(json);
      expect(snapshot.chatContentHorizontalPadding, 16);
      expect(
        snapshot.chatContentHorizontalPadding,
        shared_theme
            .ThemePreferenceDefaults
            .snapshot
            .chatContentHorizontalPadding,
      );
      for (final entry in json.entries) {
        expect(snapshot.toJson()[entry.key], entry.value, reason: entry.key);
      }
    },
  );
  test('user and AI avatar sizes are independent and default to 32 dp', () {
    final json = UserPreferencesManager.defaultThemePreferenceSnapshot.toJson()
      ..remove('userAvatarSize')
      ..remove('aiAvatarSize');
    final original = ThemePreferenceSnapshot.fromJson(json);
    expect(original.userAvatarSize, 32);
    expect(original.aiAvatarSize, 32);
    json['userAvatarSize'] = 36;
    json['aiAvatarSize'] = 48;
    final saved = ThemePreferenceSnapshot.fromJson(json).toJson();
    expect(saved['userAvatarSize'], 36);
    expect(saved['aiAvatarSize'], 48);
  });
  test('assistant typography and settings spacing survive saved themes', () {
    final json = UserPreferencesManager.defaultThemePreferenceSnapshot.toJson()
      ..remove('chatSettingsButtonRightMargin')
      ..remove('aiMarkdownLineHeight')
      ..remove('aiMarkdownLetterSpacing');
    final defaults = ThemePreferenceSnapshot.fromJson(json);
    expect(defaults.chatSettingsButtonRightMargin, 8);
    expect(defaults.aiMarkdownLineHeight, 1.6);
    expect(defaults.aiMarkdownLetterSpacing, 0.35);
    json.addAll({
      'chatSettingsButtonRightMargin': 17,
      'aiMarkdownLineHeight': 2.2,
      'aiMarkdownLetterSpacing': -0.2,
    });
    final custom = ThemePreferenceSnapshot.fromJson(json);
    expect(custom.chatSettingsButtonRightMargin, 17);
    expect(custom.aiMarkdownLineHeight, 2.2);
    expect(custom.aiMarkdownLetterSpacing, -0.2);
    expect(
      ThemePreferenceSnapshot.fromJson(custom.toJson()).toJson(),
      custom.toJson(),
    );
  });
  test(
    'older themes use the original transcript padding without rewriting JSON',
    () {
      final json =
          UserPreferencesManager.defaultThemePreferenceSnapshot.toJson()
            ..remove('chatContentHorizontalPadding');
      expect(
        ThemePreferenceSnapshot.fromJson(json).chatContentHorizontalPadding,
        16,
      );
      expect(json.containsKey('chatContentHorizontalPadding'), isFalse);
      json['chatContentHorizontalPadding'] = null;
      expect(
        ThemePreferenceSnapshot.fromJson(json).chatContentHorizontalPadding,
        16,
      );
      for (final padding in [0, 24.0, 32]) {
        json['chatContentHorizontalPadding'] = padding;
        expect(
          ThemePreferenceSnapshot.fromJson(json).chatContentHorizontalPadding,
          padding,
        );
      }
    },
  );
}

/// Verifies that JSON encoding retains every theme preference field.
void _verifyThemePreferenceSnapshotJsonTransport() {
  const snapshot = UserPreferencesManager.defaultThemePreferenceSnapshot;

  final decoded = ThemePreferenceSnapshot.fromJson(snapshot.toJson());

  expect(decoded.toJson(), snapshot.toJson());
}
