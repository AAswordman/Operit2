import 'dart:convert';

import 'package:flutter/services.dart' show rootBundle;

/// One paragraph of a legal agreement body.
///
/// The role decides which text style is applied when rendering, so that
/// translated bodies do not have to duplicate style decisions in code.
class AgreementParagraph {
  const AgreementParagraph({required this.role, required this.text});

  final String role;
  final String text;

  static const String roleHeading = 'heading';
  static const String roleBold = 'bold';
  static const String roleBody = 'body';

  factory AgreementParagraph.fromJson(Map<String, dynamic> json) {
    final role = json['role'];
    final text = json['text'];
    if (text is! String) {
      throw const FormatException('agreement paragraph text must be a string');
    }
    return AgreementParagraph(
      role: role is String && role.isNotEmpty ? role : roleBody,
      text: text,
    );
  }
}

/// A single localized agreement body.
class AgreementBody {
  const AgreementBody({
    required this.locale,
    required this.version,
    required this.paragraphs,
  });

  final String locale;
  final String version;
  final List<AgreementParagraph> paragraphs;

  factory AgreementBody.fromJson(Map<String, dynamic> json) {
    final locale = json['locale'];
    final version = json['version'];
    final paragraphs = json['paragraphs'];
    if (locale is! String || version is! String || paragraphs is! List) {
      throw const FormatException(
        'agreement body is missing locale, version or paragraphs',
      );
    }
    return AgreementBody(
      locale: locale,
      version: version,
      paragraphs: List<AgreementParagraph>.unmodifiable(
        paragraphs.map((entry) {
          if (entry is! Map<String, dynamic>) {
            throw const FormatException('agreement paragraph must be an object');
          }
          return AgreementParagraph.fromJson(entry);
        }),
      ),
    );
  }
}

/// Loads legal agreement bodies from `assets/legal/agreement/`.
///
/// The catalog is the single source of truth for the agreement version and for
/// which locales actually ship a translated body. Language selection is an
/// explicit lookup with [fallbackLocale]: a locale without a translated body
/// falls back to English rather than to Chinese, because showing a Chinese
/// legal text to a user who cannot read it is not informed consent.
class AgreementCatalog {
  AgreementCatalog._({
    required this.currentVersion,
    required this.fallbackLocale,
    required Map<String, List<String>> versions,
    required Map<String, AgreementBody> bodies,
  })  : _versions = versions,
        _bodies = bodies;

  final String currentVersion;

  /// Locale used when the requested language has no translated body.
  final String fallbackLocale;

  /// version -> locales that ship a body for that version.
  final Map<String, List<String>> _versions;

  /// "<version>/<locale>" -> body.
  final Map<String, AgreementBody> _bodies;

  static const String _assetRoot = 'assets/legal/agreement';

  /// Locales with a translated body for the current version.
  List<String> get currentLocales =>
      List<String>.unmodifiable(_versions[currentVersion] ?? const <String>[]);

  /// Resolves the body for [localeName], falling back to [fallbackLocale].
  ///
  /// [localeName] is a canonicalized locale such as `zh-Hans`, `fr` or `en`.
  AgreementBody bodyFor(String localeName) {
    final available = currentLocales;
    for (final candidate in _localeCandidates(localeName)) {
      if (available.contains(candidate)) {
        return _requireBody(currentVersion, candidate);
      }
    }
    return _requireBody(currentVersion, fallbackLocale);
  }

  /// Builds the lookup order for a locale name: exact tag, base language, then
  /// the explicit fallback locale.
  List<String> _localeCandidates(String localeName) {
    final normalized = localeName.replaceAll('_', '-');
    final base = normalized.split('-').first;
    return <String>[
      if (normalized.isNotEmpty) normalized,
      if (base.isNotEmpty && base != normalized) base,
      fallbackLocale,
    ];
  }

  AgreementBody _requireBody(String version, String locale) {
    final key = '$version/$locale';
    final body = _bodies[key];
    if (body == null) {
      throw StateError('agreement body $key is not bundled');
    }
    return body;
  }

  /// Loads the catalog from the bundled assets.
  ///
  /// Only the current version's bodies are read eagerly; older versions stay on
  /// disk so past consents remain auditable.
  static Future<AgreementCatalog> load() async {
    final indexRaw = await rootBundle.loadString('$_assetRoot/index.json');
    final decodedIndex = json.decode(indexRaw);
    if (decodedIndex is! Map<String, dynamic>) {
      throw const FormatException('agreement index must be an object');
    }
    final currentVersion = decodedIndex['currentVersion'];
    final fallbackLocale = decodedIndex['fallbackLocale'];
    final versionsRaw = decodedIndex['versions'];
    if (currentVersion is! String ||
        fallbackLocale is! String ||
        versionsRaw is! Map) {
      throw const FormatException(
        'agreement index is missing currentVersion, fallbackLocale or versions',
      );
    }

    final versions = <String, List<String>>{};
    for (final entry in versionsRaw.entries) {
      final version = entry.key;
      final meta = entry.value;
      if (meta is! Map) {
        throw FormatException('agreement version $version must be an object');
      }
      final localesRaw = meta['locales'];
      if (localesRaw is! List) {
        throw FormatException('agreement version $version is missing locales');
      }
      versions[version] = localesRaw.whereType<String>().toList(growable: false);
    }

    final currentLocales = versions[currentVersion];
    if (currentLocales == null) {
      throw StateError(
        'agreement index does not describe the current version $currentVersion',
      );
    }
    if (!currentLocales.contains(fallbackLocale)) {
      throw StateError(
        'agreement fallback locale $fallbackLocale has no body in $currentVersion',
      );
    }

    final bodies = <String, AgreementBody>{};
    for (final locale in currentLocales) {
      final raw = await rootBundle.loadString(
        '$_assetRoot/$currentVersion/$locale.json',
      );
      final decodedBody = json.decode(raw);
      if (decodedBody is! Map<String, dynamic>) {
        throw FormatException(
          'agreement body $currentVersion/$locale must be an object',
        );
      }
      final body = AgreementBody.fromJson(decodedBody);
      if (body.locale != locale) {
        throw FormatException(
          'agreement body $currentVersion/$locale declares locale ${body.locale}',
        );
      }
      if (body.version != currentVersion) {
        throw FormatException(
          'agreement body $currentVersion/$locale declares version ${body.version}',
        );
      }
      bodies['$currentVersion/$locale'] = body;
    }

    return AgreementCatalog._(
      currentVersion: currentVersion,
      fallbackLocale: fallbackLocale,
      versions: versions,
      bodies: bodies,
    );
  }
}