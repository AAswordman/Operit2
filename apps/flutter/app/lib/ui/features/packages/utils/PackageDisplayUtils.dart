// ignore_for_file: file_names

import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;

/// Resolves the package label in the requested interface language.
String toolPackageDisplayName(
  core_proxy.ToolPackage package, {
  String languageCode = 'zh',
}) {
  final displayName = localizedText(
    package.displayName,
    languageCode: languageCode,
  ).trim();
  if (displayName.isNotEmpty) {
    return displayName;
  }
  return package.name;
}

String toolPkgContainerDisplayName(core_proxy.ToolPkgContainerRuntime plugin) {
  final displayName = localizedText(plugin.displayName).trim();
  if (displayName.isNotEmpty) {
    return displayName;
  }
  return plugin.packageName;
}

String bundledExternalPackageDisplayName(
  core_proxy.BundledExternalPackageCandidate package,
) {
  final displayName = localizedText(package.displayName).trim();
  if (displayName.isNotEmpty) {
    return displayName;
  }
  return package.packageName;
}

String toolPkgSubpackageDisplayName(
  core_proxy.ToolPkgSubpackageRuntime subpackage,
) {
  final displayName = localizedText(subpackage.displayName).trim();
  if (displayName.isNotEmpty) {
    return displayName;
  }
  return subpackage.packageName;
}

bool toolPkgHasUi(core_proxy.ToolPkgContainerRuntime plugin) {
  return plugin.uiModules.isNotEmpty || plugin.uiRoutes.isNotEmpty;
}

/// Resolves manifest text for the requested language using the manifest defaults.
String localizedText(Object? value, {String languageCode = 'zh'}) {
  if (value == null) {
    return '';
  }
  if (value is String) {
    return value;
  }
  if (value is core_proxy.LocalizedText) {
    return _localizedTextFromMap(value.values, languageCode);
  }
  if (value is Map<Object?, Object?>) {
    final values = value['values'];
    if (values is Map<Object?, Object?>) {
      return _localizedTextFromMap(values, languageCode);
    }
    return _localizedTextFromMap(value, languageCode);
  }
  throw StateError('Unsupported localized text value: ${value.runtimeType}');
}

/// Reads a localized manifest value with its declared default language rules.
String _localizedTextFromMap(
  Map<Object?, Object?> values,
  String languageCode,
) {
  final localized = values[languageCode];
  if (localized is String && localized.trim().isNotEmpty) {
    return localized;
  }
  final defaultValue = values['default'];
  if (defaultValue is String && defaultValue.trim().isNotEmpty) {
    return defaultValue;
  }
  final en = values['en'];
  if (en is String && en.trim().isNotEmpty) {
    return en;
  }
  for (final value in values.values) {
    if (value is String && value.trim().isNotEmpty) {
      return value;
    }
  }
  return '';
}
