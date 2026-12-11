import 'dart:convert';
import 'dart:io';

import 'package:flutter_test/flutter_test.dart';

/// Structural checks for the bundled legal agreement assets.
///
/// These run without a Flutter UI, so they catch a half-updated agreement
/// (a new version without bodies, a body missing a locale, mismatched paragraph
/// structure) before it can ship.
void main() {
  const assetRoot = 'assets/legal/agreement';

  Map<String, dynamic> readJson(String path) {
    final file = File(path);
    expect(file.existsSync(), isTrue, reason: 'missing asset: $path');
    final decoded = json.decode(file.readAsStringSync());
    expect(decoded, isA<Map<String, dynamic>>(), reason: '$path must be an object');
    return decoded as Map<String, dynamic>;
  }

  test('index.json declares a current version with a fallback body', () {
    final index = readJson('$assetRoot/index.json');
    final currentVersion = index['currentVersion'];
    final fallbackLocale = index['fallbackLocale'];
    final versions = index['versions'];

    expect(currentVersion, isA<String>());
    expect(fallbackLocale, isA<String>());
    expect(versions, isA<Map<String, dynamic>>());

    final meta = (versions as Map<String, dynamic>)[currentVersion as String];
    expect(meta, isA<Map<String, dynamic>>(), reason: 'index must describe $currentVersion');

    final locales = (meta as Map<String, dynamic>)['locales'];
    expect(locales, isA<List<dynamic>>(), reason: '$currentVersion must list locales');
    expect(
      (locales as List<dynamic>).contains(fallbackLocale),
      isTrue,
      reason: 'fallback locale $fallbackLocale must ship a body for $currentVersion',
    );
  });

  test('every declared locale has a body whose metadata matches its path', () {
    final index = readJson('$assetRoot/index.json');
    final currentVersion = index['currentVersion'] as String;
    final versions = index['versions'] as Map<String, dynamic>;
    final locales = (versions[currentVersion] as Map<String, dynamic>)['locales'] as List<dynamic>;

    for (final locale in locales.whereType<String>()) {
      final body = readJson('$assetRoot/$currentVersion/$locale.json');
      expect(body['locale'], locale, reason: '$currentVersion/$locale.json declares the wrong locale');
      expect(body['version'], currentVersion, reason: '$currentVersion/$locale.json declares the wrong version');
      expect(body['paragraphs'], isA<List<dynamic>>(), reason: '$currentVersion/$locale.json has no paragraphs');
    }
  });

  test('all locales share the same paragraph roles so styles stay aligned', () {
    final index = readJson('$assetRoot/index.json');
    final currentVersion = index['currentVersion'] as String;
    final versions = index['versions'] as Map<String, dynamic>;
    final locales = (versions[currentVersion] as Map<String, dynamic>)['locales'] as List<dynamic>;

    List<String> rolesOf(String locale) {
      final body = readJson('$assetRoot/$currentVersion/$locale.json');
      return (body['paragraphs'] as List<dynamic>)
          .map((entry) => ((entry as Map<String, dynamic>)['role'] as String?) ?? 'body')
          .toList(growable: false);
    }

    final reference = rolesOf(locales.whereType<String>().first);
    expect(reference, isNotEmpty);
    for (final locale in locales.whereType<String>().skip(1)) {
      expect(rolesOf(locale), reference, reason: '$locale paragraph roles differ from the first locale');
    }
  });

  test('no paragraph is empty and every paragraph has text', () {
    final index = readJson('$assetRoot/index.json');
    final currentVersion = index['currentVersion'] as String;
    final versions = index['versions'] as Map<String, dynamic>;
    final locales = (versions[currentVersion] as Map<String, dynamic>)['locales'] as List<dynamic>;

    for (final locale in locales.whereType<String>()) {
      final body = readJson('$assetRoot/$currentVersion/$locale.json');
      for (final entry in body['paragraphs'] as List<dynamic>) {
        final paragraph = entry as Map<String, dynamic>;
        final text = paragraph['text'];
        expect(text, isA<String>(), reason: '$locale has a paragraph without text');
        expect((text as String).trim(), isNotEmpty, reason: '$locale has an empty paragraph');
      }
    }
  });
}