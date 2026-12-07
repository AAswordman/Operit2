// ignore_for_file: file_names

import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import 'package:flutter/material.dart';

import '../components/ExtensionAvatar.dart';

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

/// Previews exactly the logo bytes used by both publication paths.
class ArtifactPublishLogoPreview extends StatelessWidget {
  /// Creates a preview sharing the selected package's publication read.
  const ArtifactPublishLogoPreview({super.key, required this.read});

  final Future<core_proxy.ToolPkgLogoBytes?> read;

  /// Shows declared logos, read errors and instructions for packages without logos.
  @override
  Widget build(BuildContext context) => InputDecorator(
    decoration: const InputDecoration(
      labelText: '插件 Logo',
      border: OutlineInputBorder(),
    ),
    child: FutureBuilder<core_proxy.ToolPkgLogoBytes?>(
      key: ValueKey(read),
      future: read,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const SizedBox(
            height: 48,
            child: Center(child: CircularProgressIndicator()),
          );
        }
        if (snapshot.hasError) {
          return const Text('Logo 读取失败，无法发布；请检查插件资源后刷新。');
        }
        final logo = snapshot.data;
        if (logo == null) {
          return const Text(
            '尚未声明 Logo。可在 manifest 中设置 logo 为图片资源的 key，'
            '并在 resources 中声明 SVG、PNG、JPEG 或 WebP 图片（不超过 512 KiB）。',
          );
        }
        try {
          validatePublishLogo(logo);
        } on StateError {
          return const Text('Logo 类型或大小不符合发布要求，请修改后刷新。');
        }
        return Row(
          children: [
            SizedBox.square(
              dimension: 48,
              child: ExtensionLogoImage(logo: logo),
            ),
            const SizedBox(width: 12),
            const Expanded(child: Text('此 Logo 会随插件上传，并显示在插件市场中。')),
          ],
        );
      },
    ),
  );
}
