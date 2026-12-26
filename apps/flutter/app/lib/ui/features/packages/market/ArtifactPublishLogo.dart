import 'package:operit2/l10n/AppLocalization.dart';
// ignore_for_file: file_names

import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import 'package:flutter/material.dart';

import '../components/ExtensionAvatar.dart';
import '../../../common/components/M3LoadingIndicator.dart';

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
    decoration: InputDecoration(
      labelText: context.l10n.uiArtifactPublishLogoLabelText,
      border: OutlineInputBorder(),
    ),
    child: FutureBuilder<core_proxy.ToolPkgLogoBytes?>(
      key: ValueKey(read),
      future: read,
      builder: (context, snapshot) {
        if (snapshot.connectionState != ConnectionState.done) {
          return const SizedBox(
            height: 48,
            child: Center(child: M3LoadingIndicator()),
          );
        }
        if (snapshot.hasError) {
          return Text(context.l10n.uiArtifactPublishLogoBuilder);
        }
        final logo = snapshot.data;
        if (logo == null) {
          return Text(
            '+expr+'
            '+expr+',
          );
        }
        try {
          validatePublishLogo(logo);
        } on StateError {
          return Text(context.l10n.uiArtifactPublishLogoBuilder2);
        }
        return Row(
          children: [
            SizedBox.square(
              dimension: 48,
              child: ExtensionLogoImage(logo: logo),
            ),
            const SizedBox(width: 12),
            Expanded(child: Text(context.l10n.uiArtifactPublishLogoChild)),
          ],
        );
      },
    ),
  );
}
