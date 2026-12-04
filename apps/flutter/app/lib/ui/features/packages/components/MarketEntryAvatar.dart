// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/foundation.dart';
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';

import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import 'ExtensionAvatar.dart';
import 'StoreVisuals.dart';

/// Displays marketplace logos through the runtime HTTP image host.
class MarketEntryAvatar extends StatelessWidget {
  /// Creates the shared avatar for marketplace cards, rows and entry details.
  const MarketEntryAvatar({
    super.key,
    required this.clients,
    required this.entry,
    this.kind,
    this.size = 40,
  });

  final GeneratedCoreProxyClients clients;
  final core_proxy.MarketEntrySummary entry;
  final StoreKind? kind;
  final double size;

  static final _reads =
      Expando<Map<String, Future<core_proxy.RuntimeImageData>>>();

  /// Shares one logo read across market surfaces on the same Core connection.
  Future<core_proxy.RuntimeImageData> _load(String url) {
    final reads = _reads[clients.bridge] ??= {};
    return reads.putIfAbsent(url, () {
      final read = clients.servicesRuntimeHostInteractionService
          .imageBytes(url: url)
          .first
          .then((data) {
            if (data.error != null) throw StateError(data.error!);
            return data;
          });
      unawaited(
        read.then<void>(
          (bytes) => reads[url] = SynchronousFuture(bytes),
          onError: (Object error, StackTrace stack) {
            reads.remove(url);
            debugPrint('Failed to load market logo $url: $error\n$stack');
          },
        ),
      );
      return read;
    });
  }

  /// Retains the monogram only for entries that declare no logo.
  @override
  Widget build(BuildContext context) {
    final url = entry.logoUrl?.trim();
    return ExtensionAvatar(
      seed: marketEntryAvatarSeed(entry),
      label: entry.title,
      kind: kind,
      size: size,
      logo: url == null || url.isEmpty
          ? null
          : FutureBuilder<core_proxy.RuntimeImageData>(
              key: ValueKey((clients.bridge, url)),
              future: _load(url),
              builder: (context, snapshot) {
                final error = Icon(
                  Icons.broken_image_outlined,
                  color: Theme.of(context).colorScheme.onSurfaceVariant,
                );
                if (snapshot.hasError) return error;
                final data = snapshot.data;
                if (data == null) return const SizedBox.expand();
                final displayUrl = data.displayUrl;
                if (displayUrl != null) {
                  return Image.network(
                    displayUrl,
                    fit: BoxFit.contain,
                    gaplessPlayback: true,
                    webHtmlElementStrategy: WebHtmlElementStrategy.prefer,
                    errorBuilder: (context, failure, stack) => error,
                  );
                }
                final bytes = data.bytes;
                if (Uri.parse(url).path.toLowerCase().endsWith('.svg')) {
                  final color =
                      IconTheme.of(context).color ??
                      Theme.of(context).colorScheme.onSurface;
                  return SvgPicture.memory(
                    resolveSvgCurrentColor(bytes, color),
                    fit: BoxFit.contain,
                    errorBuilder: (context, failure, stack) => error,
                  );
                }
                return Image.memory(
                  bytes,
                  fit: BoxFit.contain,
                  gaplessPlayback: true,
                  errorBuilder: (context, failure, stack) => error,
                );
              },
            ),
    );
  }
}
