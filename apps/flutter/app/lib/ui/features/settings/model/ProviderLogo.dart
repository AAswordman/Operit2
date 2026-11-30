// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../../../core/logging/ClientLogger.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../../core/proxy/generated/CoreProxyModels.g.dart' as core_proxy;
import '../../../main/navigation/ToolPkgCatalogChangeBus.dart';
import '../../packages/components/ExtensionAvatar.dart';

/// Maps provider type IDs to their bundled brand logo assets.
const Map<String, String> providerLogoAssets = <String, String>{
  'ALIBABA_TOKEN_PLAN': 'assets/model_logos/ALIYUN.svg',
  'ALIPAY_BAILING': 'assets/model_logos/ALIPAY_BAILING.svg',
  'ALIYUN': 'assets/model_logos/ALIYUN.svg',
  'ANTHROPIC': 'assets/model_logos/ANTHROPIC.svg',
  'ANTHROPIC_GENERIC': 'assets/model_logos/ANTHROPIC_GENERIC.svg',
  'BAICHUAN': 'assets/model_logos/BAICHUAN.svg',
  'BAIDU': 'assets/model_logos/BAIDU.svg',
  'BAILIAN_TOKEN_PLAN': 'assets/model_logos/ALIYUN.svg',
  'DEEPSEEK': 'assets/model_logos/DEEPSEEK.svg',
  'DOUBAO': 'assets/model_logos/DOUBAO.svg',
  'FOUR_ROUTER': 'assets/model_logos/FOUR_ROUTER.svg',
  'GEMINI_GENERIC': 'assets/model_logos/GEMINI_GENERIC.svg',
  'GOOGLE': 'assets/model_logos/GOOGLE.svg',
  'GROQ': 'assets/model_logos/GROQ.svg',
  'HUAWEICLOUD': 'assets/model_logos/HUAWEICLOUD.svg',
  'INFINIAI': 'assets/model_logos/INFINIAI.png',
  'LMSTUDIO': 'assets/model_logos/LMSTUDIO.svg',
  'LOCAL_GATEWAY': 'assets/model_logos/LOCAL_GATEWAY.svg',
  'LONGCAT': 'assets/model_logos/LONGCAT.svg',
  'MIMO': 'assets/model_logos/MIMO.svg',
  'MINIMAX': 'assets/model_logos/MINIMAX.svg',
  'MISTRAL': 'assets/model_logos/MISTRAL.svg',
  'MOONSHOT': 'assets/model_logos/MOONSHOT.svg',
  'NOUS_PORTAL': 'assets/model_logos/NOUS_PORTAL.svg',
  'NOVITA': 'assets/model_logos/NOVITA.svg',
  'NVIDIA': 'assets/model_logos/NVIDIA.svg',
  'OLLAMA': 'assets/model_logos/OLLAMA.svg',
  'OLLAMA_CLOUD': 'assets/model_logos/OLLAMA_CLOUD.svg',
  'OPENAI': 'assets/model_logos/OPENAI.svg',
  'OPENAI_CODEX': 'assets/model_logos/OPENAI_CODEX.svg',
  'OPENAI_GENERIC': 'assets/model_logos/OPENAI_GENERIC.svg',
  'OPENAI_LOCAL': 'assets/model_logos/OPENAI_LOCAL.svg',
  'OPENAI_RESPONSES': 'assets/model_logos/OPENAI_RESPONSES.svg',
  'OPENAI_RESPONSES_GENERIC': 'assets/model_logos/OPENAI_RESPONSES_GENERIC.svg',
  'OPENCODE': 'assets/model_logos/OPENCODE.svg',
  'OPENROUTER': 'assets/model_logos/OPENROUTER.svg',
  'PPINFRA': 'assets/model_logos/PPINFRA.svg',
  'QWEN_CLOUD': 'assets/model_logos/ALIYUN.svg',
  'QWEN_TOKEN_PLAN': 'assets/model_logos/ALIYUN.svg',
  'SILICONFLOW': 'assets/model_logos/SILICONFLOW.svg',
  'STEPFUN': 'assets/model_logos/STEPFUN.svg',
  'TENCENT_CLOUD': 'assets/model_logos/TENCENT_CLOUD.svg',
  'XAI': 'assets/model_logos/XAI.svg',
  'XUNFEI': 'assets/model_logos/XUNFEI.svg',
  'ZHIPU': 'assets/model_logos/ZHIPU.svg',
};

/// Logos that carry brand colors and keep them in both themes.
const Set<String> _coloredLogoProviderTypeIds = <String>{
  'FOUR_ROUTER',
  'INFINIAI',
};

/// Renders a provider logo with an optional circular container and initial fallback.
///
/// A provider the app bundles no brand asset for (one a plugin registers) shows its
/// package's manifest logo when [clients] and [pluginPackageName] are given.
class ProviderLogo extends StatelessWidget {
  const ProviderLogo({
    super.key,
    required this.providerTypeId,
    required this.fallbackName,
    this.size = 42,
    this.contentScale = 0.62,
    this.showBackdrop = true,
    this.clients,
    this.pluginPackageName,
  });

  final String providerTypeId;
  final String fallbackName;
  final double size;
  final double contentScale;
  final bool showBackdrop;

  /// The Core connection a plugin package's logo is read through.
  final GeneratedCoreProxyClients? clients;

  /// The package that registers this provider, as its type id names it.
  final String? pluginPackageName;

  /// The namespace Core puts a plugin provider's type id in: `toolpkg:<package>:<id>`,
  /// where the package and the id hold no colon (ToolPkgAiProviderRegistry).
  static const _pluginNamespace = 'toolpkg:';

  /// The package behind a plugin provider, read from its namespaced type id; null for
  /// the app's own providers.
  static String? pluginPackageOf(String? providerTypeId) {
    if (providerTypeId == null ||
        !providerTypeId.startsWith(_pluginNamespace)) {
      return null;
    }
    final rest = providerTypeId.substring(_pluginNamespace.length);
    final separator = rest.indexOf(':');
    if (separator <= 0 || separator == rest.length - 1) {
      return null;
    }
    return rest.substring(0, separator);
  }

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final asset = providerLogoAssets[providerTypeId];
    final glyphSize = showBackdrop ? size * contentScale : size;
    final packageName = pluginPackageName;
    final clients = this.clients;
    final brand = ProviderBrandLogo(
      asset: asset,
      colored: _coloredLogoProviderTypeIds.contains(providerTypeId),
      name: fallbackName,
      size: glyphSize,
    );
    final child =
        asset == null &&
            clients != null &&
            packageName != null &&
            packageName.isNotEmpty
        ? _PluginPackageLogo(
            clients: clients,
            packageName: packageName,
            size: glyphSize,
            fallback: brand,
          )
        : brand;
    if (!showBackdrop) {
      return SizedBox(
        width: size,
        height: size,
        child: Center(child: child),
      );
    }
    return Container(
      width: size,
      height: size,
      decoration: BoxDecoration(
        shape: BoxShape.circle,
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.7),
        border: Border.all(
          color: colorScheme.outlineVariant.withValues(alpha: 0.42),
        ),
      ),
      alignment: Alignment.center,
      child: child,
    );
  }
}

/// Renders an exact provider brand for message identity without substituting another avatar.
class ProviderIdentityLogo extends StatelessWidget {
  /// Creates a message logo using the configured provider's actual type identifier.
  const ProviderIdentityLogo({
    super.key,
    required this.providerTypeId,
    required this.size,
  });

  final String providerTypeId;
  final double size;

  /// Requires a declared logo and shares the settings renderer's brand color policy.
  @override
  Widget build(BuildContext context) {
    final asset = providerLogoAssets[providerTypeId];
    if (asset == null) {
      throw StateError('Provider logo is not declared: $providerTypeId');
    }
    return Center(
      child: ProviderBrandLogo(
        asset: asset,
        colored: _coloredLogoProviderTypeIds.contains(providerTypeId),
        name: providerTypeId,
        size: size * 0.75,
      ),
    );
  }
}

/// Renders the logo asset and color policy declared by a provider definition.
class ProviderBrandLogo extends StatelessWidget {
  const ProviderBrandLogo({
    super.key,
    required this.asset,
    required this.colored,
    required this.name,
    required this.size,
  });

  final String? asset;
  final bool colored;
  final String name;
  final double size;

  @override
  Widget build(BuildContext context) {
    final asset = this.asset;
    if (asset == null) {
      return SizedBox.square(
        dimension: size,
        child: Center(
          child: _ProviderLogoInitial(name: name, size: size),
        ),
      );
    }
    final monochromeTint = colored
        ? null
        : ColorFilter.mode(
            Theme.of(context).colorScheme.onSurface,
            BlendMode.srcIn,
          );
    if (asset.endsWith('.svg')) {
      return SvgPicture.asset(
        asset,
        width: size,
        height: size,
        fit: BoxFit.contain,
        alignment: Alignment.center,
        colorFilter: monochromeTint,
      );
    }
    final image = Image.asset(
      asset,
      width: size,
      height: size,
      fit: BoxFit.contain,
      alignment: Alignment.center,
    );
    return monochromeTint == null
        ? image
        : ColorFiltered(colorFilter: monochromeTint, child: image);
  }
}

/// A plugin package's logo. It reads it once and again whenever the package catalog
/// changes (a package installed, upgraded or removed), since a package's logo arrives
/// with its version; the brand fallback (the initial) shows until it is in and whenever
/// it can't be read.
class _PluginPackageLogo extends StatefulWidget {
  const _PluginPackageLogo({
    required this.clients,
    required this.packageName,
    required this.size,
    required this.fallback,
  });

  final GeneratedCoreProxyClients clients;
  final String packageName;
  final double size;
  final Widget fallback;

  @override
  State<_PluginPackageLogo> createState() => _PluginPackageLogoState();
}

class _PluginPackageLogoState extends State<_PluginPackageLogo> {
  Future<core_proxy.ToolPkgLogoBytes?>? _read;
  StreamSubscription<void>? _catalogChanges;

  @override
  void initState() {
    super.initState();
    _read = widget.clients.application.packageManager().readToolPkgLogoBytes(
      packageName: widget.packageName,
    );
    _catalogChanges = ToolPkgCatalogChangeBus.listen(_reread);
  }

  @override
  void didUpdateWidget(covariant _PluginPackageLogo oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.clients != widget.clients ||
        oldWidget.packageName != widget.packageName) {
      _reread();
    }
  }

  @override
  void dispose() {
    _catalogChanges?.cancel();
    super.dispose();
  }

  void _reread() {
    setState(() {
      _read = widget.clients.application.packageManager().readToolPkgLogoBytes(
        packageName: widget.packageName,
      );
    });
  }

  @override
  Widget build(BuildContext context) {
    final packageName = widget.packageName;
    return FutureBuilder<core_proxy.ToolPkgLogoBytes?>(
      future: _read,
      builder: (context, snapshot) {
        final logo = snapshot.data;
        if (snapshot.connectionState != ConnectionState.done) {
          return widget.fallback;
        }
        if (snapshot.hasError) {
          // The next catalog change reads again; say why this one failed.
          if (ClientLogger.isInitialized) {
            ClientLogger.w(
              'Plugin provider logo of $packageName could not be read',
              tag: 'ProviderLogo',
              error: snapshot.error,
              stackTrace: snapshot.stackTrace,
            );
          } else {
            debugPrint(
              'Failed to read the logo of $packageName: ${snapshot.error}',
            );
          }
          return widget.fallback;
        }
        if (logo == null) {
          return widget.fallback;
        }
        return SizedBox.square(
          dimension: widget.size,
          child: ExtensionLogoImage(logo: logo),
        );
      },
    );
  }
}

class _ProviderLogoInitial extends StatelessWidget {
  const _ProviderLogoInitial({required this.name, required this.size});

  final String name;
  final double size;

  @override
  Widget build(BuildContext context) {
    final trimmedName = name.trim();
    final initial = trimmedName.isEmpty ? '?' : trimmedName.substring(0, 1);
    return ThemeComposerProviderInitial(
      initial: initial.toUpperCase(),
      size: size,
    );
  }
}
