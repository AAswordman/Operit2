// ignore_for_file: file_names

import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit2/l10n/generated/app_localizations.dart';
import 'package:package_info_plus/package_info_plus.dart';
import 'package:url_launcher/url_launcher.dart';
import 'package:operit_ui/operit_ui.dart' show OperitFontWeight;

import '../../../../core/application/OperitBuildIdentity.dart';
import '../../../../core/update/AppUpdateController.dart';
import '../../../../core/update/AppUpdateModels.dart';
import '../../../common/OperitLogoMark.dart';
import '../../../theme/OperitGlassSurface.dart';
import '../../update/AppUpdateBadge.dart';
import '../../update/AppUpdateDialog.dart';
import '../components/SettingsSatinControls.dart';

final Uri _websiteUri = Uri.parse('https://operit.app');
final Uri _wikiUri = Uri.parse('https://luojiaping.github.io/Operit2-wiki/');
final Uri _projectUri = Uri.parse('https://github.com/AAswordman/Operit2');
final Uri _contactUri = Uri.parse('mailto:aaswordsman@foxmail.com');
final Uri _qqChannelUri = Uri.parse('https://pd.qq.com/g/OperitAI2025/');
final Uri _xUri = Uri.parse('https://x.com/OperitAI');
final Uri _discordUri = Uri.parse('https://discord.gg/sWWErVxpD7');
const String _qqChannelId = '#腾讯频道：OperitAI2025';

/// Maintainer and contributor roster sourced from AAswordman/Operit2 GitHub
/// contributors and repository commit history (avatars cached under assets).
class _OperitMaintainer {
  const _OperitMaintainer({
    required this.login,
    required this.core,
    required this.ring,
    required this.angleDeg,
  });

  final String login;
  final bool core;
  final int ring;
  final double angleDeg;

  String get avatarAsset => 'assets/images/contributors/$login.png';

  Uri get profileUri => Uri.https('github.com', '/$login');
}

const List<_OperitMaintainer> _operitMaintainers = <_OperitMaintainer>[
  // Inner semicircular flanks (core maintainers)
  _OperitMaintainer(
    login: 'AAswordman',
    core: true,
    ring: 0,
    angleDeg: 180,
  ),
  _OperitMaintainer(
    login: 'h4rm00n',
    core: true,
    ring: 0,
    angleDeg: 0,
  ),
  _OperitMaintainer(
    login: 'luojiaping',
    core: true,
    ring: 0,
    angleDeg: 138,
  ),
  _OperitMaintainer(
    login: 'yizhen47',
    core: true,
    ring: 0,
    angleDeg: -42,
  ),
  _OperitMaintainer(
    login: 'AvaEthan',
    core: true,
    ring: 0,
    angleDeg: 222,
  ),
  _OperitMaintainer(
    login: 'XYXinghe',
    core: true,
    ring: 0,
    angleDeg: 42,
  ),

  // Outer semicircular flanks (contributors)
  _OperitMaintainer(
    login: 'hanguan512',
    core: false,
    ring: 1,
    angleDeg: 118,
  ),
  _OperitMaintainer(
    login: 'YunXi-Aurora',
    core: false,
    ring: 1,
    angleDeg: -62,
  ),
  _OperitMaintainer(
    login: '200621',
    core: false,
    ring: 1,
    angleDeg: 159,
  ),
  _OperitMaintainer(
    login: 'ylh440104',
    core: false,
    ring: 1,
    angleDeg: -31,
  ),
  _OperitMaintainer(
    login: 'K-S-D-M',
    core: false,
    ring: 1,
    angleDeg: 201,
  ),
  _OperitMaintainer(
    login: 'hzblwhp',
    core: false,
    ring: 1,
    angleDeg: 0,
  ),
  _OperitMaintainer(
    login: 'PlutoZB',
    core: false,
    ring: 1,
    angleDeg: 242,
  ),
  _OperitMaintainer(
    login: 'xinchenok',
    core: false,
    ring: 1,
    angleDeg: 31,
  ),
  _OperitMaintainer(
    login: 'Rilomilo',
    core: false,
    ring: 1,
    angleDeg: 62,
  ),
];

/// Displays Operit2's identity, orbital maintainer contribution wall, update
/// status, ecosystem links, and open-source licensing details.
class AboutOperitScreen extends StatelessWidget {
  const AboutOperitScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final updates =
        AppUpdateScope.maybeOf(context) ?? AppUpdateController.instance;
    return LayoutBuilder(
      builder: (context, constraints) {
        final innerWidth = math.max(0.0, constraints.maxWidth - 32);
        final wideCards = innerWidth >= 900;

        return SingleChildScrollView(
          padding: const EdgeInsets.fromLTRB(16, 12, 16, 20),
          child: Center(
            child: ConstrainedBox(
              constraints: BoxConstraints(
                maxWidth: 1280,
                minHeight: math.max(0.0, constraints.maxHeight - 32),
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  const _AboutHeroContributionStage(),
                  const SizedBox(height: 10),
                  if (updates.enabled)
                    SatinSectionCard(
                      title: l10n.aboutUpdateSection,
                      icon: Icons.system_update_alt_rounded,
                      children: const <Widget>[_AboutUpdateAction()],
                    ),
                  if (wideCards)
                    const Row(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      children: <Widget>[
                        Expanded(
                          child: _ProjectLinksSection(margin: EdgeInsets.zero),
                        ),
                        SizedBox(width: 10),
                        Expanded(child: _SupportSection()),
                      ],
                    )
                  else ...<Widget>[
                    const _ProjectLinksSection(),
                    const _SupportSection(),
                  ],
                  const SizedBox(height: 14),
                  const _CopyrightNotice(),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

class _AboutHeroContributionStage extends StatefulWidget {
  const _AboutHeroContributionStage();

  @override
  State<_AboutHeroContributionStage> createState() =>
      _AboutHeroContributionStageState();
}

class _AboutHeroContributionStageState extends State<_AboutHeroContributionStage>
    with SingleTickerProviderStateMixin {
  late final Future<String> _appVersion;
  late final AnimationController _entranceController;
  String? _hoveredLogin;
  String? _pinnedLogin;

  @override
  void initState() {
    super.initState();
    _appVersion = _readAppVersion();
    _entranceController = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 520),
    )..forward();
  }

  @override
  void dispose() {
    _entranceController.dispose();
    super.dispose();
  }

  Future<String> _readAppVersion() async {
    final packageInfo = await PackageInfo.fromPlatform();
    if (packageInfo.version.trim().isEmpty ||
        packageInfo.buildNumber.trim().isEmpty) {
      throw StateError('Application package version or build number is empty.');
    }
    return '${packageInfo.version}+${packageInfo.buildNumber}';
  }

  _OperitMaintainer? get _activeMaintainer {
    final activeLogin = _hoveredLogin ?? _pinnedLogin;
    if (activeLogin == null) return null;
    for (final maintainer in _operitMaintainers) {
      if (maintainer.login == activeLogin) return maintainer;
    }
    return null;
  }

  void _togglePinned(String login) {
    setState(() {
      _pinnedLogin = _pinnedLogin == login ? null : login;
    });
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final l10n = AppLocalizations.of(context)!;
    final radius = BorderRadius.circular(18);
    final active = _activeMaintainer;

    return OperitGlassSurface(
      color: scheme.surfaceContainerHigh.withValues(alpha: isDark ? 0.30 : 0.64),
      borderRadius: radius,
      border: Border.all(
        color: scheme.onSurface.withValues(alpha: isDark ? 0.085 : 0.09),
        width: 0.9,
      ),
      material: true,
      child: DecoratedBox(
        decoration: BoxDecoration(
          borderRadius: radius,
          gradient: LinearGradient(
            begin: Alignment.topCenter,
            end: Alignment.bottomCenter,
            stops: const <double>[0.0, 0.36, 1.0],
            colors: <Color>[
              Colors.white.withValues(alpha: isDark ? 0.045 : 0.42),
              Colors.transparent,
              scheme.primary.withValues(alpha: isDark ? 0.025 : 0.015),
            ],
          ),
        ),
        child: LayoutBuilder(
          builder: (context, constraints) {
            final maxWidth = constraints.maxWidth;
            final horizontalShowcase = maxWidth >= 740;
            final compact = maxWidth < 430;
            final horizontalPad = compact ? 12.0 : (horizontalShowcase ? 24.0 : 20.0);
            final stageWidth = horizontalShowcase
                ? 344.0
                : math.max(240.0, maxWidth - horizontalPad * 2);
            final stageHeight = compact ? 198.0 : (horizontalShowcase ? 240.0 : 254.0);
            final rxInner = compact
                ? 68.0
                : horizontalShowcase
                ? 76.0
                : (stageWidth * 0.19).clamp(76.0, 92.0);
            final ryInner = compact ? 62.0 : (horizontalShowcase ? 74.0 : 82.0);
            final rxOuter = compact
                ? 114.0
                : horizontalShowcase
                ? 130.0
                : (stageWidth * 0.31).clamp(124.0, 148.0);
            final ryOuter = compact ? 86.0 : (horizontalShowcase ? 106.0 : 114.0);
            final logoDiameter = compact ? 62.0 : (horizontalShowcase ? 72.0 : 78.0);
            final innerAvatarSize = compact ? 28.0 : (horizontalShowcase ? 34.0 : 38.0);
            final outerAvatarSize = compact ? 24.0 : (horizontalShowcase ? 28.0 : 31.0);

            final center = Offset(stageWidth / 2, stageHeight / 2);
            final activeOffset = active == null
                ? null
                : _orbitOffset(
                    center: center,
                    angleDeg: active.angleDeg,
                    rx: active.ring == 0 ? rxInner : rxOuter,
                    ry: active.ring == 0 ? ryInner : ryOuter,
                  );

            final orbitHeader = Center(
              child: Text(
                l10n.aboutContributorsWallTitle,
                textAlign: TextAlign.center,
                style: theme.textTheme.titleMedium?.copyWith(
                  fontWeight: FontWeight.w700,
                  fontSize: compact ? 14.5 : 15.0,
                  letterSpacing: 0.25,
                  color: scheme.onSurface.withValues(alpha: 0.92),
                ),
              ),
            );

            final orbitCanvas = GestureDetector(
              behavior: HitTestBehavior.translucent,
              onTap: _pinnedLogin == null
                  ? null
                  : () => setState(() => _pinnedLogin = null),
              child: SizedBox(
                width: stageWidth,
                height: stageHeight,
                child: AnimatedBuilder(
                  animation: _entranceController,
                  builder: (context, child) {
                    final intro = Curves.easeOutCubic.transform(
                      _entranceController.value,
                    );
                    return Stack(
                      clipBehavior: Clip.none,
                      children: <Widget>[
                        Positioned.fill(
                          child: RepaintBoundary(
                            child: CustomPaint(
                              painter: _OrbitWallPainter(
                                center: center,
                                logoRadius: logoDiameter / 2,
                                rxInner: rxInner,
                                ryInner: ryInner,
                                rxOuter: rxOuter,
                                ryOuter: ryOuter,
                                primaryColor: scheme.primary,
                                outlineColor: scheme.outlineVariant,
                                isDark: isDark,
                                activePoint: activeOffset,
                                introProgress: intro,
                              ),
                            ),
                          ),
                        ),
                        Positioned(
                          left: center.dx - logoDiameter / 2,
                          top: center.dy - logoDiameter / 2,
                          width: logoDiameter,
                          height: logoDiameter,
                          child: _CenterLogoMedallion(
                            diameter: logoDiameter,
                            highlighted: active != null,
                          ),
                        ),
                        for (var i = 0; i < _operitMaintainers.length; i++)
                          _buildMaintainerNode(
                            context: context,
                            maintainer: _operitMaintainers[i],
                            index: i,
                            center: center,
                            rx: _operitMaintainers[i].ring == 0
                                ? rxInner
                                : rxOuter,
                            ry: _operitMaintainers[i].ring == 0
                                ? ryInner
                                : ryOuter,
                            avatarSize: _operitMaintainers[i].ring == 0
                                ? innerAvatarSize
                                : outerAvatarSize,
                            activeLogin: active?.login,
                          ),
                      ],
                    );
                  },
                ),
              ),
            );

            final floatingBadge = _MaintainerFloatingBadge(
              active: active,
              pinned: _pinnedLogin != null && _pinnedLogin == active?.login,
              onOpenProfile: active == null
                  ? null
                  : () => _launchExternalUri(context, active.profileUri),
              onClearPin: _pinnedLogin == null
                  ? null
                  : () => setState(() => _pinnedLogin = null),
            );

            if (horizontalShowcase) {
              return Padding(
                padding: EdgeInsets.fromLTRB(
                  horizontalPad,
                  20,
                  horizontalPad,
                  18,
                ),
                child: Row(
                  crossAxisAlignment: CrossAxisAlignment.center,
                  children: <Widget>[
                    SizedBox(
                      width: stageWidth,
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        children: <Widget>[
                          orbitHeader,
                          const SizedBox(height: 8),
                          orbitCanvas,
                          const SizedBox(height: 4),
                          floatingBadge,
                        ],
                      ),
                    ),
                    const Padding(
                      padding: EdgeInsets.symmetric(horizontal: 24),
                      child: _FadeVerticalDivider(height: 220),
                    ),
                    Expanded(
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.center,
                        children: <Widget>[
                          _IdentityVersionRow(appVersionFuture: _appVersion),
                          const SizedBox(height: 14),
                          _MissionStatementText(
                            description: l10n.aboutAppDescription,
                            maxWidth: 480,
                          ),
                        ],
                      ),
                    ),
                  ],
                ),
              );
            }

            return Padding(
              padding: EdgeInsets.fromLTRB(
                horizontalPad,
                22,
                horizontalPad,
                20,
              ),
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  orbitHeader,
                  const SizedBox(height: 12),
                  Center(child: orbitCanvas),
                  const SizedBox(height: 8),
                  floatingBadge,
                  const SizedBox(height: 12),
                  const _FadeHairlineDivider(),
                  const SizedBox(height: 16),
                  _IdentityVersionRow(appVersionFuture: _appVersion),
                  const SizedBox(height: 10),
                  _MissionStatementText(description: l10n.aboutAppDescription),
                ],
              ),
            );
          },
        ),
      ),
    );
  }

  Widget _buildMaintainerNode({
    required BuildContext context,
    required _OperitMaintainer maintainer,
    required int index,
    required Offset center,
    required double rx,
    required double ry,
    required double avatarSize,
    required String? activeLogin,
  }) {
    final offset = _orbitOffset(
      center: center,
      angleDeg: maintainer.angleDeg,
      rx: rx,
      ry: ry,
    );
    final delayFraction = (index * 0.032).clamp(0.0, 0.45);
    final localProgress = Curves.easeOutBack.transform(
      ((_entranceController.value - delayFraction) / (1.0 - delayFraction))
          .clamp(0.0, 1.0),
    );
    final opacity =
        ((_entranceController.value - delayFraction) / 0.35).clamp(0.0, 1.0);
    final isSelected = activeLogin == maintainer.login;
    final hasAnyActive = activeLogin != null;

    return Positioned(
      left: offset.dx - avatarSize / 2,
      top: offset.dy - avatarSize / 2,
      width: avatarSize,
      height: avatarSize,
      child: Opacity(
        opacity: opacity,
        child: Transform.scale(
          scale: 0.65 + 0.35 * localProgress,
          child: _MaintainerOrbitalNode(
            key: ValueKey<String>('about-maintainer-${maintainer.login}'),
            maintainer: maintainer,
            size: avatarSize,
            isActive: isSelected,
            isDimmed: hasAnyActive && !isSelected,
            onHoverChanged: (hovering) {
              setState(() {
                if (hovering) {
                  _hoveredLogin = maintainer.login;
                } else if (_hoveredLogin == maintainer.login) {
                  _hoveredLogin = null;
                }
              });
            },
            onTap: () => _togglePinned(maintainer.login),
          ),
        ),
      ),
    );
  }
}

Offset _orbitOffset({
  required Offset center,
  required double angleDeg,
  required double rx,
  required double ry,
}) {
  final rad = angleDeg * math.pi / 180.0;
  return Offset(
    center.dx + rx * math.cos(rad),
    center.dy + ry * math.sin(rad),
  );
}

class _CenterLogoMedallion extends StatelessWidget {
  const _CenterLogoMedallion({
    required this.diameter,
    required this.highlighted,
  });

  final double diameter;
  final bool highlighted;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final logoSize = diameter * 0.64;

    return AnimatedContainer(
      duration: const Duration(milliseconds: 220),
      curve: Curves.easeOutCubic,
      width: diameter,
      height: diameter,
      decoration: BoxDecoration(
        shape: BoxShape.circle,
        gradient: RadialGradient(
          colors: <Color>[
            scheme.primaryContainer.withValues(alpha: isDark ? 0.86 : 0.96),
            Color.alphaBlend(
              scheme.primary.withValues(alpha: isDark ? 0.24 : 0.14),
              isDark ? scheme.surfaceContainerHigh : scheme.surface,
            ),
          ],
        ),
        border: Border.all(
          color: scheme.primary.withValues(alpha: highlighted ? 0.62 : 0.34),
          width: highlighted ? 1.5 : 1.0,
        ),
        boxShadow: <BoxShadow>[
          BoxShadow(
            color: scheme.primary.withValues(
              alpha: highlighted ? (isDark ? 0.26 : 0.18) : (isDark ? 0.14 : 0.08),
            ),
            blurRadius: highlighted ? 22 : 14,
          ),
        ],
      ),
      child: Center(
        child: OperitLogoMark(
          size: logoSize,
          color: scheme.primary,
        ),
      ),
    );
  }
}

class _MaintainerOrbitalNode extends StatelessWidget {
  const _MaintainerOrbitalNode({
    super.key,
    required this.maintainer,
    required this.size,
    required this.isActive,
    required this.isDimmed,
    required this.onHoverChanged,
    required this.onTap,
  });

  final _OperitMaintainer maintainer;
  final double size;
  final bool isActive;
  final bool isDimmed;
  final ValueChanged<bool> onHoverChanged;
  final VoidCallback onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;

    final borderColor = isActive
        ? scheme.primary
        : maintainer.core
        ? scheme.primary.withValues(alpha: isDark ? 0.50 : 0.42)
        : scheme.outlineVariant.withValues(alpha: isDark ? 0.58 : 0.72);

    return Tooltip(
      message: '@${maintainer.login}',
      excludeFromSemantics: true,
      waitDuration: const Duration(milliseconds: 350),
      child: MouseRegion(
        cursor: SystemMouseCursors.click,
        onEnter: (_) => onHoverChanged(true),
        onExit: (_) => onHoverChanged(false),
        child: GestureDetector(
          behavior: HitTestBehavior.opaque,
          onTap: onTap,
          child: Semantics(
            button: true,
            label: maintainer.login,
            child: AnimatedOpacity(
              duration: const Duration(milliseconds: 170),
              curve: Curves.easeOut,
              opacity: isDimmed ? 0.50 : 1.0,
              child: AnimatedScale(
                duration: const Duration(milliseconds: 180),
                curve: Curves.easeOutBack,
                scale: isActive ? 1.24 : (isDimmed ? 0.94 : 1.0),
                child: AnimatedContainer(
                  duration: const Duration(milliseconds: 180),
                  curve: Curves.easeOutCubic,
                  width: size,
                  height: size,
                  padding: EdgeInsets.all(isActive ? 2.0 : 1.5),
                  decoration: BoxDecoration(
                    shape: BoxShape.circle,
                    color: isDark
                        ? scheme.surfaceContainerHighest
                        : scheme.surface,
                    border: Border.all(
                      color: borderColor,
                      width: isActive ? 1.85 : (maintainer.core ? 1.25 : 0.9),
                    ),
                    boxShadow: <BoxShadow>[
                      BoxShadow(
                        color: isActive
                            ? scheme.primary.withValues(
                                alpha: isDark ? 0.44 : 0.28,
                              )
                            : Colors.black.withValues(
                                alpha: isDark ? 0.36 : 0.12,
                              ),
                        blurRadius: isActive ? 16 : 7,
                        offset: isActive ? Offset.zero : const Offset(0, 2),
                      ),
                    ],
                  ),
                  child: ClipOval(
                    child: Image.asset(
                      maintainer.avatarAsset,
                      width: size,
                      height: size,
                      fit: BoxFit.cover,
                      filterQuality: FilterQuality.medium,
                      gaplessPlayback: true,
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
  }
}

class _OrbitWallPainter extends CustomPainter {
  const _OrbitWallPainter({
    required this.center,
    required this.logoRadius,
    required this.rxInner,
    required this.ryInner,
    required this.rxOuter,
    required this.ryOuter,
    required this.primaryColor,
    required this.outlineColor,
    required this.isDark,
    required this.activePoint,
    required this.introProgress,
  });

  final Offset center;
  final double logoRadius;
  final double rxInner;
  final double ryInner;
  final double rxOuter;
  final double ryOuter;
  final Color primaryColor;
  final Color outlineColor;
  final bool isDark;
  final Offset? activePoint;
  final double introProgress;

  @override
  void paint(Canvas canvas, Size size) {
    // Layered ambient radial aura behind the central Operit medallion.
    final haloPaint = Paint()
      ..shader = RadialGradient(
        colors: <Color>[
          primaryColor.withValues(
            alpha: (isDark ? 0.20 : 0.11) * introProgress,
          ),
          primaryColor.withValues(
            alpha: (isDark ? 0.06 : 0.03) * introProgress,
          ),
          primaryColor.withValues(alpha: 0.0),
        ],
        stops: const <double>[0.0, 0.52, 1.0],
      ).createShader(
        Rect.fromCenter(
          center: center,
          width: rxOuter * 2.1,
          height: ryOuter * 2.1,
        ),
      );
    canvas.drawRect(Offset.zero & size, haloPaint);

    // Subtle precision reticle ring hugging the central logo medallion.
    final reticlePaint = Paint()
      ..color = primaryColor.withValues(
        alpha: (isDark ? 0.22 : 0.18) * introProgress,
      )
      ..style = PaintingStyle.stroke
      ..strokeWidth = 0.85;
    canvas.drawCircle(center, logoRadius + 10.0, reticlePaint);

    // Semi-enclosing concentric circular left and right arcs with tapered alpha.
    _drawTaperedSideArcs(
      canvas: canvas,
      rx: rxInner,
      ry: ryInner,
      sweepHalfDeg: 56.0 * introProgress,
      maxAlpha: isDark ? 0.34 : 0.26,
      baseColor: primaryColor,
      strokeWidth: 1.15,
      drawAnchors: true,
    );
    _drawTaperedSideArcs(
      canvas: canvas,
      rx: rxOuter,
      ry: ryOuter,
      sweepHalfDeg: 70.0 * introProgress,
      maxAlpha: isDark ? 0.38 : 0.45,
      baseColor: outlineColor,
      strokeWidth: 0.95,
      dashed: true,
    );

    if (activePoint != null) {
      final delta = activePoint! - center;
      final normal = Offset(-delta.dy, delta.dx);
      final control = Offset(
        center.dx + delta.dx * 0.5 + normal.dx * 0.14,
        center.dy + delta.dy * 0.5 + normal.dy * 0.14,
      );
      final tetherPath = Path()
        ..moveTo(center.dx, center.dy)
        ..quadraticBezierTo(
          control.dx,
          control.dy,
          activePoint!.dx,
          activePoint!.dy,
        );
      final beamPaint = Paint()
        ..shader = LinearGradient(
          colors: <Color>[
            primaryColor.withValues(alpha: 0.12),
            primaryColor.withValues(alpha: 0.78),
          ],
        ).createShader(Rect.fromPoints(center, activePoint!))
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.65
        ..strokeCap = StrokeCap.round;
      canvas.drawPath(tetherPath, beamPaint);

      final pulsePaint = Paint()
        ..shader = RadialGradient(
          colors: <Color>[
            primaryColor.withValues(alpha: isDark ? 0.34 : 0.22),
            primaryColor.withValues(alpha: 0.0),
          ],
        ).createShader(Rect.fromCircle(center: activePoint!, radius: 26));
      canvas.drawCircle(activePoint!, 26, pulsePaint);
    }
  }

  void _drawTaperedSideArcs({
    required Canvas canvas,
    required double rx,
    required double ry,
    required double sweepHalfDeg,
    required double maxAlpha,
    required Color baseColor,
    required double strokeWidth,
    bool dashed = false,
    bool drawAnchors = false,
  }) {
    if (sweepHalfDeg <= 1.0) return;
    final rect = Rect.fromCenter(center: center, width: rx * 2, height: ry * 2);
    final sweepRad = sweepHalfDeg * 2 * math.pi / 180.0;
    final rightStart = -sweepHalfDeg * math.pi / 180.0;
    final leftStart = (180.0 - sweepHalfDeg) * math.pi / 180.0;

    Paint createTaperedPaint(double startAngleRad) {
      return Paint()
        ..shader = SweepGradient(
          center: Alignment.center,
          startAngle: 0.0,
          endAngle: sweepRad,
          transform: GradientRotation(startAngleRad),
          colors: <Color>[
            baseColor.withValues(alpha: 0.0),
            baseColor.withValues(alpha: maxAlpha),
            baseColor.withValues(alpha: maxAlpha),
            baseColor.withValues(alpha: 0.0),
          ],
          stops: const <double>[0.0, 0.25, 0.75, 1.0],
        ).createShader(rect)
        ..style = PaintingStyle.stroke
        ..strokeWidth = strokeWidth
        ..strokeCap = StrokeCap.round;
    }

    final rightPaint = createTaperedPaint(rightStart);
    final leftPaint = createTaperedPaint(leftStart);

    if (!dashed) {
      canvas.drawArc(rect, rightStart, sweepRad, false, rightPaint);
      canvas.drawArc(rect, leftStart, sweepRad, false, leftPaint);
    } else {
      const segments = 16;
      final step = sweepRad / segments;
      for (var i = 0; i < segments; i += 2) {
        canvas.drawArc(
          rect,
          rightStart + step * i,
          step * 0.72,
          false,
          rightPaint,
        );
        canvas.drawArc(
          rect,
          leftStart + step * i,
          step * 0.72,
          false,
          leftPaint,
        );
      }
    }

    if (drawAnchors && introProgress > 0.75) {
      final dotPaint = Paint()
        ..color = baseColor.withValues(alpha: maxAlpha * 0.9)
        ..style = PaintingStyle.fill;
      for (final deg in <double>[
        -sweepHalfDeg * 0.85,
        sweepHalfDeg * 0.85,
        180.0 - sweepHalfDeg * 0.85,
        180.0 + sweepHalfDeg * 0.85,
      ]) {
        final pos = _orbitOffset(center: center, angleDeg: deg, rx: rx, ry: ry);
        canvas.drawCircle(pos, 1.8, dotPaint);
      }
    }
  }

  @override
  bool shouldRepaint(covariant _OrbitWallPainter oldDelegate) {
    return oldDelegate.center != center ||
        oldDelegate.logoRadius != logoRadius ||
        oldDelegate.rxInner != rxInner ||
        oldDelegate.ryInner != ryInner ||
        oldDelegate.rxOuter != rxOuter ||
        oldDelegate.ryOuter != ryOuter ||
        oldDelegate.primaryColor != primaryColor ||
        oldDelegate.outlineColor != outlineColor ||
        oldDelegate.isDark != isDark ||
        oldDelegate.activePoint != activePoint ||
        oldDelegate.introProgress != introProgress;
  }
}

class _MaintainerFloatingBadge extends StatelessWidget {
  const _MaintainerFloatingBadge({
    required this.active,
    required this.pinned,
    required this.onOpenProfile,
    required this.onClearPin,
  });

  final _OperitMaintainer? active;
  final bool pinned;
  final VoidCallback? onOpenProfile;
  final VoidCallback? onClearPin;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final l10n = AppLocalizations.of(context)!;
    final current = active;

    return SizedBox(
      height: 34,
      child: Center(
        child: AnimatedSwitcher(
          duration: const Duration(milliseconds: 180),
          switchInCurve: Curves.easeOutCubic,
          switchOutCurve: Curves.easeInCubic,
          transitionBuilder: (child, animation) => FadeTransition(
            opacity: animation,
            child: ScaleTransition(
              scale: Tween<double>(begin: 0.94, end: 1.0).animate(animation),
              child: child,
            ),
          ),
          child: current == null
              ? const SizedBox.shrink(key: ValueKey<String>('badge-empty'))
              : Container(
                  key: ValueKey<String>('badge-${current.login}'),
                  padding: const EdgeInsets.fromLTRB(6, 4, 8, 4),
                  decoration: BoxDecoration(
                    color: satin.primaryFill,
                    borderRadius: BorderRadius.circular(999),
                    border: Border.all(color: satin.primaryBorder, width: 0.85),
                    boxShadow: <BoxShadow>[
                      BoxShadow(
                        color: scheme.primary.withValues(
                          alpha: isDark ? 0.16 : 0.08,
                        ),
                        blurRadius: 12,
                      ),
                    ],
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      ClipOval(
                        child: Image.asset(
                          current.avatarAsset,
                          width: 20,
                          height: 20,
                          fit: BoxFit.cover,
                          gaplessPlayback: true,
                        ),
                      ),
                      const SizedBox(width: 7),
                      Flexible(
                        child: Text(
                          '@${current.login}',
                          maxLines: 1,
                          overflow: TextOverflow.ellipsis,
                          style: theme.textTheme.bodySmall?.copyWith(
                            color: scheme.onSurface,
                            fontWeight: FontWeight.w800,
                            fontSize: 12,
                          ),
                        ),
                      ),
                      const SizedBox(width: 6),
                      Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 6,
                          vertical: 1.5,
                        ),
                        decoration: BoxDecoration(
                          color: scheme.primary.withValues(
                            alpha: isDark ? 0.18 : 0.12,
                          ),
                          borderRadius: BorderRadius.circular(999),
                        ),
                        child: Text(
                          current.core
                              ? l10n.aboutRoleCoreMaintainer
                              : l10n.aboutRoleContributor,
                          style: theme.textTheme.labelSmall?.copyWith(
                            color: scheme.primary,
                            fontSize: 10,
                            fontWeight: FontWeight.w700,
                          ),
                        ),
                      ),
                      const SizedBox(width: 6),
                      _SpotlightActionPill(
                        label: 'GitHub',
                        onTap: onOpenProfile,
                      ),
                      if (pinned && onClearPin != null) ...<Widget>[
                        const SizedBox(width: 3),
                        InkWell(
                          onTap: onClearPin,
                          borderRadius: BorderRadius.circular(999),
                          child: Padding(
                            padding: const EdgeInsets.all(3),
                            child: Icon(
                              Icons.close_rounded,
                              size: 13,
                              color: scheme.onSurfaceVariant,
                            ),
                          ),
                        ),
                      ],
                    ],
                  ),
                ),
        ),
      ),
    );
  }
}

class _FadeVerticalDivider extends StatelessWidget {
  const _FadeVerticalDivider({required this.height});

  final double height;

  @override
  Widget build(BuildContext context) {
    final color = Theme.of(context).colorScheme.outlineVariant;
    return Container(
      width: 1,
      height: height,
      decoration: BoxDecoration(
        gradient: LinearGradient(
          begin: Alignment.topCenter,
          end: Alignment.bottomCenter,
          colors: <Color>[
            color.withValues(alpha: 0.0),
            color.withValues(alpha: 0.36),
            color.withValues(alpha: 0.36),
            color.withValues(alpha: 0.0),
          ],
          stops: const <double>[0.0, 0.22, 0.78, 1.0],
        ),
      ),
    );
  }
}

class _FadeHairlineDivider extends StatelessWidget {
  const _FadeHairlineDivider();

  @override
  Widget build(BuildContext context) {
    final color = Theme.of(context).colorScheme.outlineVariant;
    return Center(
      child: Container(
        height: 1,
        constraints: const BoxConstraints(maxWidth: 460),
        decoration: BoxDecoration(
          gradient: LinearGradient(
            colors: <Color>[
              color.withValues(alpha: 0.0),
              color.withValues(alpha: 0.36),
              color.withValues(alpha: 0.36),
              color.withValues(alpha: 0.0),
            ],
            stops: const <double>[0.0, 0.25, 0.75, 1.0],
          ),
        ),
      ),
    );
  }
}

class _SpotlightActionPill extends StatelessWidget {
  const _SpotlightActionPill({required this.label, required this.onTap});

  final String label;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);

    return Material(
      color: Colors.transparent,
      child: InkWell(
        onTap: onTap,
        borderRadius: BorderRadius.circular(999),
        child: Container(
          padding: const EdgeInsets.symmetric(horizontal: 7, vertical: 2.5),
          decoration: BoxDecoration(
            color: satin.secondaryFill,
            borderRadius: BorderRadius.circular(999),
            border: Border.all(color: satin.primaryBorder, width: 0.75),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              Text(
                label,
                style: theme.textTheme.labelSmall?.copyWith(
                  color: satin.primaryLabelColor,
                  fontWeight: FontWeight.w700,
                  fontSize: 10.5,
                ),
              ),
              const SizedBox(width: 2.5),
              Icon(
                Icons.north_east_rounded,
                size: 11,
                color: scheme.primary,
              ),
            ],
          ),
        ),
      ),
    );
  }
}

class _IdentityVersionRow extends StatelessWidget {
  const _IdentityVersionRow({required this.appVersionFuture});

  final Future<String> appVersionFuture;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);
    final l10n = AppLocalizations.of(context)!;

    return FutureBuilder<String>(
      future: appVersionFuture,
      builder: (context, snapshot) {
        final hasError = snapshot.hasError;
        final versionText = hasError
            ? l10n.aboutReadVersionFailed(snapshot.error.toString())
            : snapshot.connectionState != ConnectionState.done
            ? l10n.aboutReadingVersion
            : l10n.aboutVersion(snapshot.requireData);

        return Wrap(
          alignment: WrapAlignment.center,
          crossAxisAlignment: WrapCrossAlignment.center,
          spacing: 10,
          runSpacing: 6,
          children: <Widget>[
            Text(
              operitAppDisplayName,
              style: theme.textTheme.titleLarge?.copyWith(
                fontWeight: OperitFontWeight.bold,
                letterSpacing: -0.25,
              ),
            ),
            Container(
              padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 4),
              decoration: BoxDecoration(
                color: hasError
                    ? scheme.errorContainer.withValues(alpha: 0.45)
                    : _aboutSurfaceFill(theme, satin, hovered: false),
                borderRadius: BorderRadius.circular(999),
                border: Border.all(
                  color: hasError
                      ? scheme.error.withValues(alpha: 0.5)
                      : satin.trackBorder,
                  width: 0.8,
                ),
              ),
              child: Text(
                versionText,
                style: theme.textTheme.labelSmall?.copyWith(
                  color: hasError ? scheme.error : scheme.onSurfaceVariant,
                  fontWeight: FontWeight.w600,
                  fontSize: 11.5,
                  fontFeatures: const <FontFeature>[
                    FontFeature.tabularFigures(),
                  ],
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

class _MissionStatementText extends StatelessWidget {
  const _MissionStatementText({
    required this.description,
    this.maxWidth = 540,
  });

  final String description;
  final double maxWidth;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;

    return Center(
      child: ConstrainedBox(
        constraints: BoxConstraints(maxWidth: maxWidth),
        child: Text(
          description,
          textAlign: TextAlign.center,
          style: theme.textTheme.bodyMedium?.copyWith(
            color: scheme.onSurface.withValues(alpha: 0.78),
            fontSize: 13.5,
            height: 1.68,
          ),
        ),
      ),
    );
  }
}

/// Presents update discovery and progress using the shared Satin tile language.
class _AboutUpdateAction extends StatelessWidget {
  const _AboutUpdateAction();

  Future<void> _openUpdates(
    BuildContext context,
    AppUpdateController controller,
  ) async {
    if (!controller.visible) await controller.check(force: true);
    if (!context.mounted) return;
    final l10n = AppLocalizations.of(context)!;
    if (controller.visible) {
      await showAppUpdateDialog(context, controller: controller);
    } else if (controller.error == null) {
      ScaffoldMessenger.of(
        context,
      ).showSnackBar(SnackBar(content: Text(l10n.aboutUpToDate)));
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final controller =
        AppUpdateScope.maybeOf(context) ?? AppUpdateController.instance;
    return ListenableBuilder(
      listenable: controller,
      builder: (context, _) {
        final theme = Theme.of(context);
        final scheme = theme.colorScheme;
        final satin = SettingsSatinPalette.of(theme);
        final isDark = theme.brightness == Brightness.dark;
        final checking = controller.phase == AppUpdatePhase.checking;
        final subtitle = checking
            ? l10n.aboutCheckingUpdates
            : controller.visible
            ? controller.busy
                  ? l10n.aboutUpdatingTo(controller.release!.version)
                  : l10n.appUpdateAvailableVersion(controller.release!.version)
            : controller.error != null
            ? l10n.aboutRetryCheck
            : l10n.aboutCheckHint;

        final highlighted = controller.visible;

        return Material(
          color: Colors.transparent,
          child: InkWell(
            onTap: checking ? null : () => _openUpdates(context, controller),
            borderRadius: BorderRadius.circular(11),
            child: AnimatedContainer(
              duration: const Duration(milliseconds: 200),
              decoration: BoxDecoration(
                color: _aboutSurfaceFill(theme, satin, hovered: highlighted),
                borderRadius: BorderRadius.circular(11),
                border: Border.all(
                  color: highlighted ? satin.primaryBorder : satin.trackBorder,
                  width: 0.85,
                ),
              ),
              padding: const EdgeInsets.symmetric(horizontal: 12, vertical: 10),
              child: Row(
                children: <Widget>[
                  Container(
                    width: 32,
                    height: 32,
                    decoration: BoxDecoration(
                      color: scheme.primary.withValues(
                        alpha: isDark ? 0.16 : 0.11,
                      ),
                      borderRadius: BorderRadius.circular(9),
                    ),
                    child: Icon(
                      Icons.system_update_alt_rounded,
                      size: 17,
                      color: scheme.primary,
                    ),
                  ),
                  const SizedBox(width: 11),
                  Expanded(
                    child: Column(
                      crossAxisAlignment: CrossAxisAlignment.start,
                      mainAxisSize: MainAxisSize.min,
                      children: <Widget>[
                        Text(
                          l10n.extensionsCheckUpdates,
                          style: theme.textTheme.bodyMedium?.copyWith(
                            fontWeight: FontWeight.w700,
                            fontSize: 13.5,
                          ),
                        ),
                        const SizedBox(height: 2),
                        Text(
                          subtitle,
                          style: theme.textTheme.bodySmall?.copyWith(
                            color: controller.error != null
                                ? scheme.error
                                : scheme.onSurfaceVariant,
                            fontSize: 12,
                          ),
                        ),
                      ],
                    ),
                  ),
                  const SizedBox(width: 10),
                  checking
                      ? const SizedBox.square(
                          dimension: 16,
                          child: CircularProgressIndicator(strokeWidth: 2),
                        )
                      : Icon(
                          Icons.chevron_right_rounded,
                          size: 18,
                          color: highlighted
                              ? scheme.primary
                              : scheme.onSurfaceVariant,
                        ),
                ],
              ),
            ),
          ),
        );
      },
    );
  }
}

class _ProjectLinksSection extends StatelessWidget {
  const _ProjectLinksSection({this.margin = const EdgeInsets.only(bottom: 10)});

  final EdgeInsetsGeometry margin;

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return SatinSectionCard(
      title: l10n.aboutProject,
      icon: Icons.hub_outlined,
      margin: margin,
      children: <Widget>[
        LayoutBuilder(
          builder: (context, constraints) {
            final sideBySide = constraints.maxWidth >= 280;
            final websiteTile = _SatinExternalTile(
              icon: Icons.language_rounded,
              title: l10n.aboutWebsite,
              subtitle: 'operit.app',
              onTap: () => _launchExternalUri(context, _websiteUri),
            );
            final wikiTile = _SatinExternalTile(
              icon: Icons.menu_book_rounded,
              title: l10n.aboutWiki,
              subtitle: 'luojiaping.github.io/Operit2-wiki',
              onTap: () => _launchExternalUri(context, _wikiUri),
            );

            if (sideBySide) {
              return Row(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: <Widget>[
                  Expanded(child: websiteTile),
                  const SizedBox(width: 10),
                  Expanded(child: wikiTile),
                ],
              );
            }
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                websiteTile,
                const SizedBox(height: 10),
                wikiTile,
              ],
            );
          },
        ),
        const SizedBox(height: 10),
        _MergedSourceLicenseBar(
          sourceTitle: l10n.aboutSource,
          sourceSubtitle: 'github.com/AAswordman/Operit2',
          licenseTitle: l10n.aboutLicenses,
          licenseTag: 'AGPL-3.0',
          onOpenSource: () => _launchExternalUri(context, _projectUri),
          onOpenLicenses: () => _showOpenSourceLicenses(context),
        ),
      ],
    );
  }
}

Color _aboutSurfaceFill(
  ThemeData theme,
  SettingsSatinPalette satin, {
  required bool hovered,
}) {
  if (hovered) return satin.primaryFill;
  final scheme = theme.colorScheme;
  final isDark = theme.brightness == Brightness.dark;
  return isDark
      ? Color.alphaBlend(
          scheme.onSurface.withValues(alpha: 0.025),
          scheme.surfaceContainer.withValues(alpha: 0.72),
        )
      : satin.secondaryFill;
}

class _SatinExternalTile extends StatefulWidget {
  const _SatinExternalTile({
    this.icon,
    this.leading,
    required this.title,
    required this.subtitle,
    required this.onTap,
    this.trailingAction,
  }) : assert(icon != null || leading != null);

  final IconData? icon;
  final Widget? leading;
  final String title;
  final String subtitle;
  final VoidCallback onTap;
  final Widget? trailingAction;

  @override
  State<_SatinExternalTile> createState() => _SatinExternalTileState();
}

class _SatinExternalTileState extends State<_SatinExternalTile> {
  bool _hovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);
    final isDark = theme.brightness == Brightness.dark;

    return MouseRegion(
      cursor: SystemMouseCursors.click,
      onEnter: (_) => setState(() => _hovered = true),
      onExit: (_) => setState(() => _hovered = false),
      child: Material(
        color: Colors.transparent,
        child: InkWell(
          onTap: widget.onTap,
          borderRadius: BorderRadius.circular(11),
          child: AnimatedContainer(
            duration: const Duration(milliseconds: 170),
            curve: Curves.easeOutCubic,
            decoration: BoxDecoration(
              color: _aboutSurfaceFill(theme, satin, hovered: _hovered),
              borderRadius: BorderRadius.circular(11),
              border: Border.all(
                color: _hovered ? satin.primaryBorder : satin.trackBorder,
                width: 0.85,
              ),
            ),
            padding: const EdgeInsets.fromLTRB(12, 11, 12, 11),
            child: Row(
              children: <Widget>[
                AnimatedContainer(
                  duration: const Duration(milliseconds: 170),
                  width: 30,
                  height: 30,
                  decoration: BoxDecoration(
                    color: scheme.primary.withValues(
                      alpha: _hovered
                          ? (isDark ? 0.24 : 0.16)
                          : (isDark ? 0.15 : 0.10),
                    ),
                    borderRadius: BorderRadius.circular(8.5),
                    border: Border.all(
                      color: scheme.primary.withValues(
                        alpha: _hovered
                            ? (isDark ? 0.34 : 0.24)
                            : (isDark ? 0.18 : 0.14),
                      ),
                      width: 0.75,
                    ),
                  ),
                  child: Center(
                    child:
                        widget.leading ??
                        Icon(
                          widget.icon,
                          size: 16,
                          color: scheme.primary,
                        ),
                  ),
                ),
                const SizedBox(width: 10),
                Expanded(
                  child: Column(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Text(
                        widget.title,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodyMedium?.copyWith(
                          fontWeight: FontWeight.w700,
                          fontSize: 13,
                        ),
                      ),
                      const SizedBox(height: 2),
                      Text(
                        widget.subtitle,
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: theme.textTheme.bodySmall?.copyWith(
                          color: scheme.onSurfaceVariant,
                          fontSize: 11.5,
                        ),
                      ),
                    ],
                  ),
                ),
                if (widget.trailingAction != null) ...<Widget>[
                  const SizedBox(width: 6),
                  widget.trailingAction!,
                ],
                const SizedBox(width: 6),
                AnimatedSlide(
                  duration: const Duration(milliseconds: 170),
                  curve: Curves.easeOutCubic,
                  offset: _hovered ? const Offset(0.12, -0.12) : Offset.zero,
                  child: Icon(
                    Icons.north_east_rounded,
                    size: 15,
                    color: _hovered ? scheme.primary : scheme.onSurfaceVariant,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class _MergedSourceLicenseBar extends StatefulWidget {
  const _MergedSourceLicenseBar({
    required this.sourceTitle,
    required this.sourceSubtitle,
    required this.licenseTitle,
    required this.licenseTag,
    required this.onOpenSource,
    required this.onOpenLicenses,
  });

  final String sourceTitle;
  final String sourceSubtitle;
  final String licenseTitle;
  final String licenseTag;
  final VoidCallback onOpenSource;
  final VoidCallback onOpenLicenses;

  @override
  State<_MergedSourceLicenseBar> createState() =>
      _MergedSourceLicenseBarState();
}

class _MergedSourceLicenseBarState extends State<_MergedSourceLicenseBar> {
  bool _sourceHovered = false;
  bool _licenseHovered = false;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);
    final isDark = theme.brightness == Brightness.dark;

    return Container(
      decoration: BoxDecoration(
        color: _aboutSurfaceFill(theme, satin, hovered: false),
        borderRadius: BorderRadius.circular(11),
        border: Border.all(color: satin.trackBorder, width: 0.85),
      ),
      padding: const EdgeInsets.all(4),
      child: Row(
        children: <Widget>[
          Expanded(
            child: MouseRegion(
              cursor: SystemMouseCursors.click,
              onEnter: (_) => setState(() => _sourceHovered = true),
              onExit: (_) => setState(() => _sourceHovered = false),
              child: Material(
                color: Colors.transparent,
                child: InkWell(
                  onTap: widget.onOpenSource,
                  borderRadius: BorderRadius.circular(8),
                  child: AnimatedContainer(
                    duration: const Duration(milliseconds: 170),
                    decoration: BoxDecoration(
                      color: _sourceHovered
                          ? satin.primaryFill.withValues(alpha: 0.72)
                          : Colors.transparent,
                      borderRadius: BorderRadius.circular(8),
                    ),
                    padding: const EdgeInsets.symmetric(
                      horizontal: 8,
                      vertical: 7,
                    ),
                    child: Row(
                      children: <Widget>[
                        Container(
                          width: 28,
                          height: 28,
                          decoration: BoxDecoration(
                            color: scheme.primary.withValues(
                              alpha: isDark ? 0.16 : 0.10,
                            ),
                            borderRadius: BorderRadius.circular(7.5),
                            border: Border.all(
                              color: scheme.primary.withValues(
                                alpha: isDark ? 0.20 : 0.14,
                              ),
                              width: 0.75,
                            ),
                          ),
                          child: Center(
                            child: _GitHubGlyph(
                              size: 15,
                              color: scheme.primary,
                            ),
                          ),
                        ),
                        const SizedBox(width: 9),
                        Expanded(
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.start,
                            mainAxisSize: MainAxisSize.min,
                            children: <Widget>[
                              Text(
                                widget.sourceTitle,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: theme.textTheme.bodyMedium?.copyWith(
                                  fontWeight: FontWeight.w700,
                                  fontSize: 13,
                                ),
                              ),
                              const SizedBox(height: 1),
                              Text(
                                widget.sourceSubtitle,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                                style: theme.textTheme.bodySmall?.copyWith(
                                  color: scheme.onSurfaceVariant,
                                  fontSize: 11.5,
                                ),
                              ),
                            ],
                          ),
                        ),
                        const SizedBox(width: 6),
                        AnimatedSlide(
                          duration: const Duration(milliseconds: 170),
                          offset: _sourceHovered
                              ? const Offset(0.12, -0.12)
                              : Offset.zero,
                          child: Icon(
                            Icons.north_east_rounded,
                            size: 14.5,
                            color: _sourceHovered
                                ? scheme.primary
                                : scheme.onSurfaceVariant,
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
          Container(
            width: 1,
            height: 28,
            margin: const EdgeInsets.symmetric(horizontal: 4),
            color: satin.trackBorder,
          ),
          MouseRegion(
            cursor: SystemMouseCursors.click,
            onEnter: (_) => setState(() => _licenseHovered = true),
            onExit: (_) => setState(() => _licenseHovered = false),
            child: Material(
              color: Colors.transparent,
              child: InkWell(
                onTap: widget.onOpenLicenses,
                borderRadius: BorderRadius.circular(8),
                child: AnimatedContainer(
                  duration: const Duration(milliseconds: 170),
                  decoration: BoxDecoration(
                    color: _licenseHovered
                        ? satin.primaryFill
                        : satin.secondaryFill.withValues(alpha: 0.72),
                    borderRadius: BorderRadius.circular(8),
                    border: Border.all(
                      color: _licenseHovered
                          ? satin.primaryBorder
                          : satin.secondaryBorder,
                      width: 0.75,
                    ),
                  ),
                  padding: const EdgeInsets.symmetric(
                    horizontal: 10,
                    vertical: 7,
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: <Widget>[
                      Icon(
                        Icons.verified_user_outlined,
                        size: 15,
                        color: scheme.primary,
                      ),
                      const SizedBox(width: 6),
                      Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: <Widget>[
                          Text(
                            widget.licenseTitle,
                            style: theme.textTheme.labelSmall?.copyWith(
                              color: scheme.onSurface,
                              fontWeight: FontWeight.w700,
                              fontSize: 11.5,
                            ),
                          ),
                          Text(
                            widget.licenseTag,
                            style: theme.textTheme.labelSmall?.copyWith(
                              color: scheme.primary,
                              fontWeight: FontWeight.w700,
                              fontSize: 10.5,
                              fontFeatures: const <FontFeature>[
                                FontFeature.tabularFigures(),
                              ],
                            ),
                          ),
                        ],
                      ),
                    ],
                  ),
                ),
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _GitHubGlyph extends StatelessWidget {
  const _GitHubGlyph({required this.size, required this.color});

  final double size;
  final Color color;

  @override
  Widget build(BuildContext context) {
    return SizedBox.square(
      dimension: size,
      child: CustomPaint(painter: _GitHubGlyphPainter(color)),
    );
  }
}

class _GitHubGlyphPainter extends CustomPainter {
  const _GitHubGlyphPainter(this.color);

  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final s = size.shortestSide / 24.0;
    canvas.save();
    canvas.scale(s, s);
    final path = Path()
      ..moveTo(12, 1.5)
      ..cubicTo(6.2, 1.5, 1.5, 6.2, 1.5, 12)
      ..cubicTo(1.5, 16.65, 4.52, 20.58, 8.71, 21.98)
      ..cubicTo(9.23, 22.07, 9.42, 21.75, 9.42, 21.48)
      ..lineTo(9.42, 19.72)
      ..cubicTo(6.48, 20.36, 5.86, 18.3, 5.86, 18.3)
      ..cubicTo(5.38, 17.08, 4.69, 16.76, 4.69, 16.76)
      ..cubicTo(3.73, 16.1, 4.76, 16.12, 4.76, 16.12)
      ..cubicTo(5.82, 16.19, 6.38, 17.21, 6.38, 17.21)
      ..cubicTo(7.32, 18.82, 8.85, 18.35, 9.46, 18.08)
      ..cubicTo(9.55, 17.4, 9.83, 16.94, 10.13, 16.68)
      ..cubicTo(7.78, 16.41, 5.31, 15.5, 5.31, 11.45)
      ..cubicTo(5.31, 10.3, 5.72, 9.35, 6.4, 8.61)
      ..cubicTo(6.29, 8.34, 5.93, 7.27, 6.5, 5.82)
      ..cubicTo(6.5, 5.82, 7.39, 5.53, 9.42, 6.9)
      ..cubicTo(10.26, 6.67, 11.17, 6.55, 12.06, 6.55)
      ..cubicTo(12.95, 6.55, 13.86, 6.67, 14.7, 6.9)
      ..cubicTo(16.73, 5.53, 17.61, 5.82, 17.61, 5.82)
      ..cubicTo(18.18, 7.27, 17.82, 8.34, 17.71, 8.61)
      ..cubicTo(18.39, 9.35, 18.8, 10.3, 18.8, 11.45)
      ..cubicTo(18.8, 15.51, 16.33, 16.41, 13.97, 16.67)
      ..cubicTo(14.35, 17, 14.69, 17.65, 14.69, 18.64)
      ..lineTo(14.69, 21.48)
      ..cubicTo(14.69, 21.76, 14.88, 22.08, 15.41, 21.98)
      ..cubicTo(19.59, 20.58, 22.6, 16.65, 22.6, 12)
      ..cubicTo(22.6, 6.2, 17.85, 1.5, 12, 1.5)
      ..close();
    canvas.drawPath(
      path,
      Paint()
        ..color = color
        ..style = PaintingStyle.fill
        ..isAntiAlias = true,
    );
    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant _GitHubGlyphPainter oldDelegate) {
    return oldDelegate.color != color;
  }
}

class _SupportSection extends StatelessWidget {
  const _SupportSection();

  Future<void> _copyQqChannel(BuildContext context) async {
    final l10n = AppLocalizations.of(context)!;
    await Clipboard.setData(const ClipboardData(text: _qqChannelId));
    if (context.mounted) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.aboutChannelIdCopied(_qqChannelId))),
      );
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);

    final developerTile = _SatinExternalTile(
      icon: Icons.mail_outline_rounded,
      title: l10n.aboutDeveloper,
      subtitle: 'aaswordsman@foxmail.com',
      onTap: () => _launchExternalUri(context, _contactUri),
    );
    final qqChannelTile = _SatinExternalTile(
      leading: _QqChannelGlyph(size: 15.5, color: scheme.primary),
      title: l10n.aboutQqChannel,
      subtitle: _qqChannelId,
      onTap: () => _launchExternalUri(context, _qqChannelUri),
      trailingAction: Tooltip(
        message: l10n.aboutCopyChannelId,
        child: Material(
          color: Colors.transparent,
          child: InkWell(
            onTap: () => _copyQqChannel(context),
            borderRadius: BorderRadius.circular(6),
            child: Container(
              padding: const EdgeInsets.all(5),
              decoration: BoxDecoration(
                color: satin.secondaryFill,
                borderRadius: BorderRadius.circular(6),
                border: Border.all(color: satin.secondaryBorder, width: 0.75),
              ),
              child: Icon(
                Icons.copy_rounded,
                size: 12.5,
                color: scheme.onSurfaceVariant,
              ),
            ),
          ),
        ),
      ),
    );
    final xTile = _SatinExternalTile(
      leading: _XBrandGlyph(size: 14, color: scheme.primary),
      title: 'X',
      subtitle: '@OperitAI',
      onTap: () => _launchExternalUri(context, _xUri),
    );
    final discordTile = _SatinExternalTile(
      icon: Icons.discord_rounded,
      title: 'Discord',
      subtitle: 'discord.gg/sWWErVxpD7',
      onTap: () => _launchExternalUri(context, _discordUri),
    );

    return SatinSectionCard(
      title: l10n.aboutContact,
      icon: Icons.alternate_email_rounded,
      margin: EdgeInsets.zero,
      children: <Widget>[
        LayoutBuilder(
          builder: (context, constraints) {
            final twoColGrid = constraints.maxWidth >= 440;
            final compactPair = constraints.maxWidth >= 260;
            if (twoColGrid) {
              return Column(
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: <Widget>[
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Expanded(child: developerTile),
                      const SizedBox(width: 10),
                      Expanded(child: qqChannelTile),
                    ],
                  ),
                  const SizedBox(height: 10),
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Expanded(child: xTile),
                      const SizedBox(width: 10),
                      Expanded(child: discordTile),
                    ],
                  ),
                ],
              );
            }
            return Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              children: <Widget>[
                developerTile,
                const SizedBox(height: 10),
                qqChannelTile,
                const SizedBox(height: 10),
                if (compactPair)
                  Row(
                    crossAxisAlignment: CrossAxisAlignment.start,
                    children: <Widget>[
                      Expanded(child: xTile),
                      const SizedBox(width: 10),
                      Expanded(child: discordTile),
                    ],
                  )
                else ...<Widget>[
                  xTile,
                  const SizedBox(height: 10),
                  discordTile,
                ],
              ],
            );
          },
        ),
      ],
    );
  }
}

class _XBrandGlyph extends StatelessWidget {
  const _XBrandGlyph({required this.size, required this.color});

  final double size;
  final Color color;

  @override
  Widget build(BuildContext context) {
    return SizedBox.square(
      dimension: size,
      child: CustomPaint(painter: _XBrandGlyphPainter(color)),
    );
  }
}

class _XBrandGlyphPainter extends CustomPainter {
  const _XBrandGlyphPainter(this.color);

  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final s = size.shortestSide / 24.0;
    canvas.save();
    canvas.scale(s, s);
    final path = Path()
      ..moveTo(18.244, 2.25)
      ..lineTo(21.552, 2.25)
      ..lineTo(14.325, 10.51)
      ..lineTo(22.827, 21.75)
      ..lineTo(16.17, 21.75)
      ..lineTo(10.956, 14.933)
      ..lineTo(4.99, 21.75)
      ..lineTo(1.68, 21.75)
      ..lineTo(9.41, 12.915)
      ..lineTo(1.254, 2.25)
      ..lineTo(8.08, 2.25)
      ..lineTo(12.793, 8.481)
      ..close()
      ..moveTo(17.083, 19.77)
      ..lineTo(18.916, 19.77)
      ..lineTo(7.084, 4.126)
      ..lineTo(5.117, 4.126)
      ..close()
      ..fillType = PathFillType.evenOdd;
    canvas.drawPath(
      path,
      Paint()
        ..color = color
        ..style = PaintingStyle.fill
        ..isAntiAlias = true,
    );
    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant _XBrandGlyphPainter oldDelegate) {
    return oldDelegate.color != color;
  }
}

class _QqChannelGlyph extends StatelessWidget {
  const _QqChannelGlyph({required this.size, required this.color});

  final double size;
  final Color color;

  @override
  Widget build(BuildContext context) {
    return SizedBox.square(
      dimension: size,
      child: CustomPaint(painter: _QqChannelGlyphPainter(color)),
    );
  }
}

class _QqChannelGlyphPainter extends CustomPainter {
  const _QqChannelGlyphPainter(this.color);

  final Color color;

  @override
  void paint(Canvas canvas, Size size) {
    final s = size.shortestSide / 24.0;
    canvas.save();
    canvas.scale(s, s);
    final ringPaint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.9
      ..strokeCap = StrokeCap.round
      ..isAntiAlias = true;
    // Outer channel badge + crisp slanted # glyph.
    canvas.drawRRect(
      RRect.fromRectAndRadius(
        const Rect.fromLTWH(2.5, 2.5, 19, 19),
        const Radius.circular(6),
      ),
      ringPaint,
    );
    final hashPaint = Paint()
      ..color = color
      ..style = PaintingStyle.stroke
      ..strokeWidth = 1.85
      ..strokeCap = StrokeCap.round
      ..isAntiAlias = true;
    canvas.drawLine(const Offset(10.3, 6.8), const Offset(8.6, 17.2), hashPaint);
    canvas.drawLine(const Offset(15.4, 6.8), const Offset(13.7, 17.2), hashPaint);
    canvas.drawLine(const Offset(6.8, 10.0), const Offset(17.2, 10.0), hashPaint);
    canvas.drawLine(const Offset(6.8, 14.2), const Offset(17.2, 14.2), hashPaint);
    canvas.restore();
  }

  @override
  bool shouldRepaint(covariant _QqChannelGlyphPainter oldDelegate) {
    return oldDelegate.color != color;
  }
}

class _CopyrightNotice extends StatelessWidget {
  const _CopyrightNotice();

  @override
  Widget build(BuildContext context) {
    final l10n = AppLocalizations.of(context)!;
    return Text(
      l10n.aboutCopyright,
      textAlign: TextAlign.center,
      style: Theme.of(context).textTheme.bodySmall?.copyWith(
        color: Theme.of(context).colorScheme.onSurfaceVariant,
      ),
    );
  }
}

class _OpenSourceComponent {
  const _OpenSourceComponent({
    required this.name,
    required this.license,
    required this.description,
  });

  final String name;
  final String license;
  final String description;
}

const List<_OpenSourceComponent> _openSourceComponents = <_OpenSourceComponent>[
  _OpenSourceComponent(
    name: 'Operit2',
    license: 'AGPL-3.0',
    description: 'AI workspace application and runtime.',
  ),
  _OpenSourceComponent(
    name: 'Flutter',
    license: 'BSD-3-Clause',
    description: 'Cross-platform application framework.',
  ),
  _OpenSourceComponent(
    name: 'xterm',
    license: 'MIT',
    description: 'Embedded terminal widget.',
  ),
  _OpenSourceComponent(
    name: 'flutter_math_fork',
    license: 'Apache-2.0',
    description: 'LaTeX and mathematical expression rendering.',
  ),
  _OpenSourceComponent(
    name: 'liquid_glass_widgets',
    license: 'MIT',
    description: 'Glass surface widgets used by the app theme.',
  ),
  _OpenSourceComponent(
    name: 'webview_all',
    license: 'MIT',
    description: 'Cross-platform WebView integration.',
  ),
  _OpenSourceComponent(
    name: 'HarmonyOS Sans SC',
    license: 'HarmonyOS Sans',
    description:
        'Default UI font, used under the HarmonyOS Sans Fonts License Agreement. Copyright 2021 Huawei Device Co., Ltd.',
  ),
];

/// Opens an external URI using the platform handler.
///
/// When no activity can handle the URI (for example no browser or mail app),
/// copies the address to the clipboard and notifies the user instead of
/// surfacing an unhandled platform exception.
Future<void> _launchExternalUri(BuildContext context, Uri uri) async {
  final l10n = AppLocalizations.of(context)!;
  try {
    final launched = await launchUrl(uri, mode: LaunchMode.externalApplication);
    if (!launched) {
      throw StateError('Unable to open $uri');
    }
  } catch (_) {
    await Clipboard.setData(ClipboardData(text: uri.toString()));
    if (context.mounted) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.aboutLinkCopied(uri.toString()))),
      );
    }
  }
}

/// Opens the bundled component license list.
Future<void> _showOpenSourceLicenses(BuildContext context) {
  final l10n = AppLocalizations.of(context)!;
  return showDialog<void>(
    context: context,
    builder: (dialogContext) {
      final theme = Theme.of(dialogContext);
      final scheme = theme.colorScheme;
      final satin = SettingsSatinPalette.of(theme);

      return AlertDialog(
        title: Row(
          children: <Widget>[
            Icon(
              Icons.verified_user_outlined,
              size: 20,
              color: scheme.primary,
            ),
            const SizedBox(width: 8),
            Expanded(child: Text(l10n.aboutLicenses)),
          ],
        ),
        content: SizedBox(
          width: 520,
          child: ListView.separated(
            shrinkWrap: true,
            itemCount: _openSourceComponents.length,
            separatorBuilder: (_, _) => const SizedBox(height: 8),
            itemBuilder: (context, index) {
              final component = _openSourceComponents[index];
              return Container(
                decoration: BoxDecoration(
                  color: satin.trackFill,
                  borderRadius: BorderRadius.circular(10),
                  border: Border.all(color: satin.trackBorder, width: 0.8),
                ),
                padding: const EdgeInsets.symmetric(
                  horizontal: 12,
                  vertical: 9,
                ),
                child: Row(
                  children: <Widget>[
                    Expanded(
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        mainAxisSize: MainAxisSize.min,
                        children: <Widget>[
                          Text(
                            component.name,
                            style: theme.textTheme.bodyMedium?.copyWith(
                              fontWeight: FontWeight.w700,
                            ),
                          ),
                          const SizedBox(height: 2),
                          Text(
                            component.description,
                            style: theme.textTheme.bodySmall?.copyWith(
                              color: scheme.onSurfaceVariant,
                            ),
                          ),
                        ],
                      ),
                    ),
                    const SizedBox(width: 10),
                    Container(
                      padding: const EdgeInsets.symmetric(
                        horizontal: 8,
                        vertical: 3,
                      ),
                      decoration: BoxDecoration(
                        color: satin.primaryFill,
                        borderRadius: BorderRadius.circular(6),
                        border: Border.all(
                          color: satin.primaryBorder,
                          width: 0.75,
                        ),
                      ),
                      child: Text(
                        component.license,
                        style: theme.textTheme.labelSmall?.copyWith(
                          color: satin.primaryLabelColor,
                          fontWeight: OperitFontWeight.bold,
                        ),
                      ),
                    ),
                  ],
                ),
              );
            },
          ),
        ),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: Text(l10n.close),
          ),
        ],
      );
    },
  );
}
