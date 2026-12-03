// ignore_for_file: file_names

import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;

/// Bounds the logo asset loaded by marketplace lists.
const int publishLogoMaxBytes = 512 * 1024;

/// Resolves the asset extension from Core's normalized MIME type.
String _logoExtension(String mimeType) => switch (mimeType) {
  'image/svg+xml' => 'svg',
  'image/png' => 'png',
  'image/jpeg' => 'jpg',
  'image/webp' => 'webp',
  _ => throw StateError('Unsupported package logo MIME type: $mimeType'),
};

/// Validates a declared logo before any release assets are published.
void validatePublishLogo(core_proxy.ToolPkgLogoBytes logo) {
  _logoExtension(logo.mimeType);
  if (logo.bytes.length > publishLogoMaxBytes) {
    throw StateError('Package logo ${logo.fileName} exceeds 512 KiB');
  }
}

/// Names the logo beside its corresponding package asset in the same release.
String publishLogoAssetName(String artifactAssetName, String mimeType) {
  final base = artifactAssetName.replaceFirst(RegExp(r'\.[^.]+$'), '');
  return '$base.logo.${_logoExtension(mimeType)}';
}
