// ignore_for_file: file_names

import 'dart:convert';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:http/http.dart' as http;
import 'package:operit2/l10n/AppLocalization.dart';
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
const String _contactEmail = 'aaswordsman@operit.app';
final Uri _qqChannelUri = Uri.parse('https://pd.qq.com/g/OperitAI2025/');
const String _qqChannelId = '#腾讯频道：OperitAI2025';

/// A single contributor shown on the contribution star map.
///
/// `badge` is the author-provided role label. Core maintainers keep their
/// original label; entries pulled straight from the leaderboard carry no
/// built-in label and are therefore rendered as a plain contributor.
class _Contributor {
  const _Contributor({
    required this.login,
    required this.contributions,
    required this.badge,
    this.avatarAsset,
    this.avatarUrl,
  });

  final String login;
  final int contributions;
  final _ContributorBadge badge;
  final String? avatarAsset;
  final String? avatarUrl;

  Uri get profileUri => Uri.https('github.com', '/$login');
}

enum _ContributorBadge { core, contributor }

_Contributor _builtInContributor(
  String login,
  int contributions, {
  bool core = false,
}) {
  return _Contributor(
    login: login,
    contributions: contributions,
    badge: core ? _ContributorBadge.core : _ContributorBadge.contributor,
    avatarAsset: 'assets/images/contributors/$login.png',
  );
}

/// 20 statically embedded contributors (top of the repository leaderboard,
/// with the author's original core-maintainer labels). Avatars are cached
/// locally so the wall still renders offline.
final List<_Contributor> _builtInContributors = <_Contributor>[
  _builtInContributor('AAswordman', 1542, core: true),
  _builtInContributor('h4rm00n', 451, core: true),
  _builtInContributor('yizhen47', 176, core: true),
  _builtInContributor('luojiaping', 157, core: true),
  _builtInContributor('AvaEthan', 67, core: true),
  _builtInContributor('XYXinghe', 19, core: true),
  _builtInContributor('YunXi-Aurora', 12),
  _builtInContributor('hanguan512', 11),
  _builtInContributor('peacegm365', 10),
  _builtInContributor('1943767778', 6),
  _builtInContributor('ylh440104', 5),
  _builtInContributor('zojow123', 3),
  _builtInContributor('MimicHunterZ', 3),
  _builtInContributor('codex', 3),
  _builtInContributor('200621', 3),
  _builtInContributor('KsDm', 2),
  _builtInContributor('Veniadmin', 2),
  _builtInContributor('342620', 1),
  _builtInContributor('hzblwhp', 1),
  _builtInContributor('K-S-D-M', 1),
];

const int _maxContributors = 30;

/// Fetches up to [_maxContributors] contributors from GitHub. Returns an empty
/// list on any failure so callers can fall back to the embedded roster.
Future<List<_Contributor>> _fetchLeaderboardContributors() async {
  final uri = Uri.https(
    'api.github.com',
    '/repos/AAswordman/Operit2/contributors',
    <String, String>{'per_page': '$_maxContributors', 'anon': 'false'},
  );
  try {
    final response = await http
        .get(
          uri,
          headers: <String, String>{
            'Accept': 'application/vnd.github+json',
            'User-Agent': 'Operit2-About-Contributors',
          },
        )
        .timeout(const Duration(seconds: 8));
    if (response.statusCode != 200) return const <_Contributor>[];
    final decoded = jsonDecode(response.body);
    if (decoded is! List) return const <_Contributor>[];
    final people = <_Contributor>[];
    for (final raw in decoded) {
      if (raw is! Map<String, dynamic>) continue;
      final login = raw['login'] as String?;
      if (login == null || login.isEmpty) continue;
      final contributions = raw['contributions'] is int
          ? raw['contributions'] as int
          : 0;
      final avatar = raw['avatar_url'] as String?;
      people.add(
        _Contributor(
          login: login,
          contributions: contributions,
          badge: _ContributorBadge.contributor,
          avatarUrl: (avatar == null || avatar.isEmpty) ? null : avatar,
        ),
      );
      if (people.length >= _maxContributors) break;
    }
    return people;
  } catch (_) {
    return const <_Contributor>[];
  }
}

/// Merges built-in contributors with the live leaderboard. Built-in entries
/// keep their author-set labels and local avatars; newcomers are appended and
/// labelled as plain contributors. The result is capped at [_maxContributors]
/// and sorted by contribution count.
List<_Contributor> _mergeContributors(List<_Contributor> leaderboard) {
  final seen = <String>{
    for (final c in _builtInContributors) c.login.toLowerCase(),
  };
  final merged = <_Contributor>[..._builtInContributors];
  for (final person in leaderboard) {
    if (merged.length >= _maxContributors) break;
    final key = person.login.toLowerCase();
    if (!seen.add(key)) continue;
    merged.add(person);
  }
  merged.sort((a, b) => b.contributions.compareTo(a.contributions));
  return merged;
}

String _badgeLabel(_Contributor contributor, AppLocalizations l10n) {
  switch (contributor.badge) {
    case _ContributorBadge.core:
      return l10n.aboutRoleCoreMaintainer;
    case _ContributorBadge.contributor:
      return l10n.aboutRoleContributor;
  }
}

/// Displays Operit2's identity and an explorable contributor star map.
class AboutOperitScreen extends StatelessWidget {
  const AboutOperitScreen({super.key});

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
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

class _AboutHeroContributionStageState
    extends State<_AboutHeroContributionStage>
    with SingleTickerProviderStateMixin {
  late final Future<String> _appVersion;
  late final AnimationController _entranceController;
  late final AnimationController _releaseController;
  double _releaseFrom = 0.0;
  double _releaseTo = 0.0;

  List<_Contributor> _contributors = _builtInContributors;
  String? _hoveredLogin;
  String? _pinnedLogin;
  double _panX = 0.0;
  double _overscroll = 0.0;
  bool _panInitialized = false;
  bool _loadingLeaderboard = true;

  @override
  void initState() {
    super.initState();
    _appVersion = _readAppVersion();
    _entranceController = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 520),
    )..forward();
    _releaseController = AnimationController(
      vsync: this,
      duration: const Duration(milliseconds: 280),
    );
    _loadLeaderboard();
  }

  @override
  void dispose() {
    _entranceController.dispose();
    _releaseController.dispose();
    super.dispose();
  }

  Future<void> _loadLeaderboard() async {
    final fetched = await _fetchLeaderboardContributors();
    if (!mounted) return;
    setState(() {
      if (fetched.isNotEmpty) {
        _contributors = _mergeContributors(fetched);
      }
      _loadingLeaderboard = false;
      _panInitialized = false;
      _panX = 0.0;
      _overscroll = 0.0;
    });
  }

  Future<String> _readAppVersion() async {
    final packageInfo = await PackageInfo.fromPlatform();
    if (packageInfo.version.trim().isEmpty ||
        packageInfo.buildNumber.trim().isEmpty) {
      throw StateError('Application package version or build number is empty.');
    }
    return '${packageInfo.version}+${packageInfo.buildNumber}';
  }

  _Contributor? get _activeContributor {
    final activeLogin = _hoveredLogin ?? _pinnedLogin;
    if (activeLogin == null) return null;
    for (final contributor in _contributors) {
      if (contributor.login == activeLogin) return contributor;
    }
    return null;
  }

  double get _effectiveOverscroll {
    if (_releaseController.isAnimating) {
      return _releaseFrom +
          (_releaseTo - _releaseFrom) *
              Curves.easeOutCubic.transform(_releaseController.value);
    }
    return _overscroll;
  }

  void _togglePinned(String login) {
    setState(() {
      _pinnedLogin = _pinnedLogin == login ? null : login;
    });
  }

  void _handlePanStart() {
    _releaseController.stop();
    _overscroll = 0.0;
  }

  void _handlePanUpdate(DragUpdateDetails details, double maxPan) {
    final dx = details.delta.dx;
    setState(() {
      final raw = _panX + dx;
      if (raw > 0) {
        _panX = 0.0;
        _overscroll = math.min(76.0, _overscroll + dx);
      } else if (raw < -maxPan) {
        _panX = -maxPan;
        _overscroll = math.min(76.0, _overscroll + (-maxPan - raw));
      } else {
        _panX = raw;
        _overscroll = 0.0;
      }
    });
  }

  void _handlePanEnd() {
    final releaseHint = _overscroll >= 34.0;
    if (releaseHint) {
      _overscroll = 0.0;
      _openContributorList();
      return;
    }
    if (_overscroll > 0) {
      _releaseFrom = _overscroll;
      _releaseTo = 0.0;
      _overscroll = 0.0;
      _releaseController
        ..reset()
        ..forward();
    }
  }

  void _openContributorList() {
    final l10n = context.l10n;
    HapticFeedback.lightImpact();
    showModalBottomSheet<void>(
      context: context,
      isScrollControlled: true,
      showDragHandle: true,
      backgroundColor: Theme.of(context).colorScheme.surface,
      builder: (sheetContext) => _ContributorListSheet(
        title: l10n.aboutContributorsListTitle,
        hint: l10n.aboutContributorsListHint,
        contributors: _contributors,
        onSelect: (contributor) {
          Navigator.of(sheetContext).pop();
          _launchExternalUri(context, contributor.profileUri);
        },
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final l10n = context.l10n;
    final radius = BorderRadius.circular(18);

    return OperitGlassSurface(
      color: scheme.surfaceContainerHigh.withValues(
        alpha: isDark ? 0.30 : 0.64,
      ),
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
            final horizontalPad = compact
                ? 12.0
                : (horizontalShowcase ? 24.0 : 20.0);
            final stageWidth = horizontalShowcase
                ? 344.0
                : math.max(240.0, maxWidth - horizontalPad * 2);
            final stageHeight = compact
                ? 198.0
                : (horizontalShowcase ? 240.0 : 254.0);

            final count = _contributors.length;
            final perRow = (count / 2).ceil();
            final slotWidth = compact ? 56.0 : 64.0;
            final contentWidth = (perRow + 1) * slotWidth + 24.0;
            final mapWidth = math.max(stageWidth, contentWidth);
            final maxPan = math.max(0.0, mapWidth - stageWidth);
            if (!_panInitialized) {
              _panX = -maxPan / 2;
              _panInitialized = true;
            }
            _panX = _panX.clamp(-maxPan, 0.0);

            final center = Offset(stageWidth / 2, stageHeight / 2);
            final laneOffset = compact ? 44.0 : (horizontalShowcase ? 50.0 : 56.0);
            final nodeSize = compact ? 26.0 : 32.0;

            final nodePositions = <Offset>[];
            for (var i = 0; i < count; i++) {
              final row = i % 2;
              final col = i ~/ 2;
              final x = 20.0 + col * slotWidth + (row == 1 ? slotWidth * 0.5 : 0);
              final y = center.dy + (row == 0 ? -laneOffset : laneOffset);
              nodePositions.add(Offset(x, y));
            }

            final viewOffset = _panX + _effectiveOverscroll;
            final active = _activeContributor;
            final activeIndex = active == null
                ? null
                : _contributors.indexWhere((c) => c.login == active.login);
            final activeOffset = activeIndex == null ||
                    activeIndex < 0 ||
                    activeIndex >= nodePositions.length
                ? null
                : nodePositions[activeIndex] + Offset(viewOffset, 0);

            final orbitHeader = Column(
              mainAxisSize: MainAxisSize.min,
              children: <Widget>[
                Text(
                  l10n.aboutContributorsWallTitle,
                  textAlign: TextAlign.center,
                  style: theme.textTheme.titleMedium?.copyWith(
                    fontWeight: FontWeight.w700,
                    fontSize: compact ? 14.5 : 15.0,
                    letterSpacing: 0.25,
                    color: scheme.onSurface.withValues(alpha: 0.92),
                  ),
                ),
                const SizedBox(height: 2),
                Text(
                  l10n.aboutContributorsMapHint,
                  textAlign: TextAlign.center,
                  style: theme.textTheme.bodySmall?.copyWith(
                    fontSize: compact ? 10.5 : 11.0,
                    color: scheme.onSurfaceVariant.withValues(alpha: 0.86),
                  ),
                ),
              ],
            );

            final mapCanvas = GestureDetector(
              behavior: HitTestBehavior.opaque,
              onHorizontalDragStart: (_) => _handlePanStart(),
              onHorizontalDragUpdate: (details) =>
                  _handlePanUpdate(details, maxPan),
              onHorizontalDragEnd: (_) => _handlePanEnd(),
              child: ClipRect(
                child: SizedBox(
                  width: stageWidth,
                  height: stageHeight,
                  child: AnimatedBuilder(
                    animation: Listenable.merge(<Listenable>[
                      _entranceController,
                      _releaseController,
                    ]),
                    builder: (context, child) {
                      final intro = Curves.easeOutCubic.transform(
                        _entranceController.value,
                      );
                      final overscroll = _effectiveOverscroll;
                      final offset = _panX + overscroll;
                      return Stack(
                        clipBehavior: Clip.none,
                        children: <Widget>[
                          Positioned.fill(
                            child: RepaintBoundary(
                              child: CustomPaint(
                                painter: _ContributorMapPainter(
                                  center: center,
                                  nodePositions: nodePositions,
                                  panX: offset,
                                  activePoint: activeOffset,
                                  primaryColor: scheme.primary,
                                  outlineColor: scheme.outlineVariant,
                                  isDark: isDark,
                                  introProgress: intro,
                                ),
                              ),
                            ),
                          ),
                          Positioned(
                            left: center.dx - 30,
                            top: center.dy - 30,
                            width: 60,
                            height: 60,
                            child: _CenterLogoMedallion(
                              diameter: 60,
                              highlighted: active != null,
                            ),
                          ),
                          for (var i = 0; i < count; i++)
                            _buildContributorNode(
                              contributor: _contributors[i],
                              index: i,
                              position: nodePositions[i],
                              panX: offset,
                              size: nodeSize,
                              viewportWidth: stageWidth,
                              activeLogin: active?.login,
                              intro: intro,
                            ),
                          if (overscroll > 6)
                            Positioned(
                              left: 0,
                              right: 0,
                              bottom: 2,
                              child: Center(
                                child: Opacity(
                                  opacity: (overscroll / 34).clamp(0.0, 1.0),
                                  child: Container(
                                    padding: const EdgeInsets.symmetric(
                                      horizontal: 12,
                                      vertical: 5,
                                    ),
                                    decoration: BoxDecoration(
                                      color: scheme.primary.withValues(
                                        alpha: isDark ? 0.22 : 0.12,
                                      ),
                                      borderRadius: BorderRadius.circular(999),
                                      border: Border.all(
                                        color: scheme.primary.withValues(
                                          alpha: 0.35,
                                        ),
                                        width: 0.8,
                                      ),
                                    ),
                                    child: Text(
                                      l10n.aboutContributorsReleaseHint,
                                      style: theme.textTheme.labelSmall?.copyWith(
                                        color: scheme.primary,
                                        fontWeight: FontWeight.w800,
                                        fontSize: 10.5,
                                      ),
                                    ),
                                  ),
                                ),
                              ),
                            ),
                        ],
                      );
                    },
                  ),
                ),
              ),
            );

            final floatingBadge = _MaintainerFloatingBadge(
              active: active,
              contributions: active?.contributions,
              pinned: _pinnedLogin != null && _pinnedLogin == active?.login,
              onOpenProfile: active == null
                  ? null
                  : () => _launchExternalUri(context, active.profileUri),
              onClearPin: _pinnedLogin == null
                  ? null
                  : () => setState(() => _pinnedLogin = null),
            );

            final listButton = TextButton.icon(
              onPressed: _openContributorList,
              icon: _loadingLeaderboard
                  ? SizedBox.square(
                      dimension: 13,
                      child: CircularProgressIndicator(
                        strokeWidth: 1.6,
                        color: scheme.primary,
                      ),
                    )
                  : Icon(
                      Icons.format_list_bulleted_rounded,
                      size: 15,
                      color: scheme.primary,
                    ),
              label: Text(
                l10n.aboutContributorsListTitle,
                style: theme.textTheme.labelMedium?.copyWith(
                  color: scheme.primary,
                  fontWeight: FontWeight.w800,
                ),
              ),
              style: TextButton.styleFrom(
                visualDensity: VisualDensity.compact,
                padding: const EdgeInsets.symmetric(horizontal: 10, vertical: 2),
                minimumSize: Size.zero,
                tapTargetSize: MaterialTapTargetSize.shrinkWrap,
              ),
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
                          mapCanvas,
                          const SizedBox(height: 2),
                          floatingBadge,
                          listButton,
                        ],
                      ),
                    ),
                    const Padding(
                      padding: EdgeInsets.symmetric(horizontal: 24),
                      child: _FadeVerticalDivider(height: 240),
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
                  Center(child: mapCanvas),
                  const SizedBox(height: 6),
                  floatingBadge,
                  Center(child: listButton),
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

  Widget _buildContributorNode({
    required _Contributor contributor,
    required int index,
    required Offset position,
    required double panX,
    required double size,
    required double viewportWidth,
    required String? activeLogin,
    required double intro,
  }) {
    final delayFraction = (index * 0.016).clamp(0.0, 0.4);
    final localProgress = Curves.easeOutBack.transform(
      ((intro - delayFraction) / (1.0 - delayFraction)).clamp(0.0, 1.0),
    );
    final opacity = ((intro - delayFraction) / 0.35).clamp(0.0, 1.0);
    final isSelected = activeLogin == contributor.login;
    final hasAnyActive = activeLogin != null;
    final x = position.dx + panX - size / 2;
    final y = position.dy - size / 2;

    // Skip nodes that are far outside the visible viewport.
    if (x < -size * 2 || x > viewportWidth + size) {
      return const SizedBox.shrink();
    }

    return Positioned(
      left: x,
      top: y,
      width: size,
      height: size,
      child: Opacity(
        opacity: opacity,
        child: Transform.scale(
          scale: 0.65 + 0.35 * localProgress,
          child: _ContributorNode(
            key: ValueKey<String>('about-contributor-${contributor.login}'),
            contributor: contributor,
            size: size,
            isActive: isSelected,
            isDimmed: hasAnyActive && !isSelected,
            onHoverChanged: (hovering) {
              setState(() {
                if (hovering) {
                  _hoveredLogin = contributor.login;
                } else if (_hoveredLogin == contributor.login) {
                  _hoveredLogin = null;
                }
              });
            },
            onTap: () => _togglePinned(contributor.login),
          ),
        ),
      ),
    );
  }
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
              alpha: highlighted
                  ? (isDark ? 0.26 : 0.18)
                  : (isDark ? 0.14 : 0.08),
            ),
            blurRadius: highlighted ? 22 : 14,
          ),
        ],
      ),
      child: Center(
        child: OperitLogoMark(size: logoSize, color: scheme.primary),
      ),
    );
  }
}

Widget _contributorAvatar(
  BuildContext context,
  _Contributor contributor,
  double size,
) {
  final fallbackColor = Theme.of(context).colorScheme.onSurfaceVariant;
  final asset = contributor.avatarAsset;
  if (asset != null) {
    return Image.asset(
      asset,
      width: size,
      height: size,
      fit: BoxFit.cover,
      filterQuality: FilterQuality.medium,
      gaplessPlayback: true,
    );
  }
  final url = contributor.avatarUrl;
  if (url != null) {
    return Image.network(
      url,
      width: size,
      height: size,
      fit: BoxFit.cover,
      filterQuality: FilterQuality.medium,
      gaplessPlayback: true,
      errorBuilder: (_, _, _) => Icon(
        Icons.person_rounded,
        size: size * 0.6,
        color: fallbackColor,
      ),
    );
  }
  return Icon(Icons.person_rounded, size: size * 0.6, color: fallbackColor);
}

class _ContributorNode extends StatelessWidget {
  const _ContributorNode({
    super.key,
    required this.contributor,
    required this.size,
    required this.isActive,
    required this.isDimmed,
    required this.onHoverChanged,
    required this.onTap,
  });

  final _Contributor contributor;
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
        : contributor.badge == _ContributorBadge.core
        ? scheme.primary.withValues(alpha: isDark ? 0.50 : 0.42)
        : scheme.outlineVariant.withValues(alpha: isDark ? 0.58 : 0.72);

    return Tooltip(
      message: '@${contributor.login}',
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
            label: contributor.login,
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
                      width: isActive
                          ? 1.85
                          : (contributor.badge == _ContributorBadge.core
                              ? 1.25
                              : 0.9),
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
                    child: _contributorAvatar(context, contributor, size),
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

class _ContributorMapPainter extends CustomPainter {
  const _ContributorMapPainter({
    required this.center,
    required this.nodePositions,
    required this.panX,
    required this.activePoint,
    required this.primaryColor,
    required this.outlineColor,
    required this.isDark,
    required this.introProgress,
  });

  final Offset center;
  final List<Offset> nodePositions;
  final double panX;
  final Offset? activePoint;
  final Color primaryColor;
  final Color outlineColor;
  final bool isDark;
  final double introProgress;

  @override
  void paint(Canvas canvas, Size size) {
    // Ambient radial aura behind the central medallion.
    final haloPaint = Paint()
      ..shader = RadialGradient(
        colors: <Color>[
          primaryColor.withValues(alpha: (isDark ? 0.16 : 0.10) * introProgress),
          primaryColor.withValues(alpha: 0.0),
        ],
        stops: const <double>[0.0, 1.0],
      ).createShader(Rect.fromCircle(center: center, radius: 132));
    canvas.drawRect(Offset.zero & size, haloPaint);

    // Concentric orbital rings around the fixed centre.
    final ringPaint = Paint()
      ..color = primaryColor.withValues(
        alpha: (isDark ? 0.16 : 0.13) * introProgress,
      )
      ..style = PaintingStyle.stroke
      ..strokeWidth = 0.9;
    for (final radius in <double>[46, 78, 112]) {
      canvas.drawOval(
        Rect.fromCenter(
          center: center,
          width: radius * 2.3,
          height: radius * 1.45,
        ),
        ringPaint,
      );
    }

    // Map layer: tethers and halos scroll with the pan offset.
    canvas.save();
    canvas.translate(panX, 0);
    final linkPaint = Paint()
      ..color = outlineColor.withValues(
        alpha: (isDark ? 0.30 : 0.38) * introProgress,
      )
      ..style = PaintingStyle.stroke
      ..strokeWidth = 0.9;
    for (final position in nodePositions) {
      final control = Offset(
        center.dx + (position.dx - center.dx) * 0.45,
        center.dy,
      );
      final path = Path()
        ..moveTo(center.dx, center.dy)
        ..quadraticBezierTo(control.dx, control.dy, position.dx, position.dy);
      canvas.drawPath(path, linkPaint);
    }
    for (final position in nodePositions) {
      final glow = Paint()
        ..shader = RadialGradient(
          colors: <Color>[
            primaryColor.withValues(alpha: (isDark ? 0.16 : 0.12) * introProgress),
            primaryColor.withValues(alpha: 0.0),
          ],
        ).createShader(Rect.fromCircle(center: position, radius: 22));
      canvas.drawCircle(position, 22, glow);
    }
    canvas.restore();

    // Active contributor beam, drawn in viewport coordinates.
    final point = activePoint;
    if (point != null) {
      final delta = point - center;
      final normal = Offset(-delta.dy, delta.dx);
      final control = Offset(
        center.dx + delta.dx * 0.5 + normal.dx * 0.14,
        center.dy + delta.dy * 0.5 + normal.dy * 0.14,
      );
      final beamPath = Path()
        ..moveTo(center.dx, center.dy)
        ..quadraticBezierTo(control.dx, control.dy, point.dx, point.dy);
      final beamPaint = Paint()
        ..shader = LinearGradient(
          colors: <Color>[
            primaryColor.withValues(alpha: 0.12),
            primaryColor.withValues(alpha: 0.78),
          ],
        ).createShader(Rect.fromPoints(center, point))
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1.65
        ..strokeCap = StrokeCap.round;
      canvas.drawPath(beamPath, beamPaint);

      final pulsePaint = Paint()
        ..shader = RadialGradient(
          colors: <Color>[
            primaryColor.withValues(alpha: isDark ? 0.34 : 0.22),
            primaryColor.withValues(alpha: 0.0),
          ],
        ).createShader(Rect.fromCircle(center: point, radius: 26));
      canvas.drawCircle(point, 26, pulsePaint);
    }
  }

  @override
  bool shouldRepaint(covariant _ContributorMapPainter oldDelegate) {
    return oldDelegate.center != center ||
        oldDelegate.panX != panX ||
        oldDelegate.activePoint != activePoint ||
        oldDelegate.primaryColor != primaryColor ||
        oldDelegate.outlineColor != outlineColor ||
        oldDelegate.isDark != isDark ||
        oldDelegate.introProgress != introProgress ||
        oldDelegate.nodePositions.length != nodePositions.length;
  }
}

class _MaintainerFloatingBadge extends StatelessWidget {
  const _MaintainerFloatingBadge({
    required this.active,
    required this.contributions,
    required this.pinned,
    required this.onOpenProfile,
    required this.onClearPin,
  });

  final _Contributor? active;
  final int? contributions;
  final bool pinned;
  final VoidCallback? onOpenProfile;
  final VoidCallback? onClearPin;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final isDark = theme.brightness == Brightness.dark;
    final satin = SettingsSatinPalette.of(theme);
    final l10n = context.l10n;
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
                        child: _contributorAvatar(context, current, 20),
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
                          _badgeLabel(current, l10n),
                          style: theme.textTheme.labelSmall?.copyWith(
                            color: scheme.primary,
                            fontSize: 10,
                            fontWeight: FontWeight.w700,
                          ),
                        ),
                      ),
                      if (contributions != null) ...<Widget>[
                        const SizedBox(width: 5),
                        Text(
                          '$contributions',
                          style: theme.textTheme.labelSmall?.copyWith(
                            color: scheme.onSurfaceVariant,
                            fontSize: 10,
                            fontWeight: FontWeight.w700,
                          ),
                        ),
                      ],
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

class _ContributorListSheet extends StatelessWidget {
  const _ContributorListSheet({
    required this.title,
    required this.hint,
    required this.contributors,
    required this.onSelect,
  });

  final String title;
  final String hint;
  final List<_Contributor> contributors;
  final ValueChanged<_Contributor> onSelect;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);
    final l10n = context.l10n;
    final maxHeight = MediaQuery.of(context).size.height * 0.72;

    return ConstrainedBox(
      constraints: BoxConstraints(maxHeight: maxHeight),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 4, 16, 20),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Row(
              children: <Widget>[
                Icon(Icons.leaderboard_rounded, size: 20, color: scheme.primary),
                const SizedBox(width: 8),
                Expanded(
                  child: Text(
                    title,
                    style: theme.textTheme.titleMedium?.copyWith(
                      fontWeight: FontWeight.w800,
                    ),
                  ),
                ),
              ],
            ),
            const SizedBox(height: 2),
            Padding(
              padding: const EdgeInsets.only(left: 28),
              child: Text(
                hint,
                style: theme.textTheme.bodySmall?.copyWith(
                  color: scheme.onSurfaceVariant,
                ),
              ),
            ),
            const SizedBox(height: 12),
            Flexible(
              child: ListView.separated(
                shrinkWrap: true,
                itemCount: contributors.length,
                separatorBuilder: (_, _) => const SizedBox(height: 6),
                itemBuilder: (context, index) {
                  final contributor = contributors[index];
                  return Container(
                    decoration: BoxDecoration(
                      color: satin.trackFill,
                      borderRadius: BorderRadius.circular(12),
                      border: Border.all(color: satin.trackBorder, width: 0.8),
                    ),
                    child: ListTile(
                      leading: SizedBox(
                        width: 30,
                        child: Text(
                          '${index + 1}',
                          textAlign: TextAlign.center,
                          style: theme.textTheme.titleMedium?.copyWith(
                            color: scheme.primary,
                            fontWeight: OperitFontWeight.bold,
                          ),
                        ),
                      ),
                      title: Row(
                        children: <Widget>[
                          ClipOval(
                            child: _contributorAvatar(context, contributor, 28),
                          ),
                          const SizedBox(width: 10),
                          Expanded(
                            child: Text(
                              '@${contributor.login}',
                              maxLines: 1,
                              overflow: TextOverflow.ellipsis,
                              style: theme.textTheme.bodyMedium?.copyWith(
                                fontWeight: FontWeight.w700,
                              ),
                            ),
                          ),
                        ],
                      ),
                      subtitle: Padding(
                        padding: const EdgeInsets.only(left: 38, top: 2),
                        child: Text(
                          '${contributor.contributions}  ·  ${_badgeLabel(contributor, l10n)}',
                          style: theme.textTheme.bodySmall?.copyWith(
                            color: scheme.onSurfaceVariant,
                          ),
                        ),
                      ),
                      trailing: IconButton(
                        icon: Icon(
                          Icons.open_in_new_rounded,
                          size: 18,
                          color: scheme.primary,
                        ),
                        tooltip: l10n.aboutContributorsOpenProfile,
                        onPressed: () => onSelect(contributor),
                      ),
                      onTap: () => onSelect(contributor),
                    ),
                  );
                },
              ),
            ),
          ],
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
              Icon(Icons.north_east_rounded, size: 11, color: scheme.primary),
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
    final l10n = context.l10n;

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
  const _MissionStatementText({required this.description, this.maxWidth = 540});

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
    final l10n = context.l10n;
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
    final l10n = context.l10n;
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
    final l10n = context.l10n;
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
                        Icon(widget.icon, size: 16, color: scheme.primary),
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

  /// Copies the configured channel identifier for joining outside the app.
  Future<void> _copyQqChannel(BuildContext context) async {
    final l10n = context.l10n;
    await Clipboard.setData(const ClipboardData(text: _qqChannelId));
    if (context.mounted) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(content: Text(l10n.aboutChannelIdCopied(_qqChannelId))),
      );
    }
  }

  /// Keeps primary contacts prominent and social links in a wrapping button row.
  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    final theme = Theme.of(context);
    final scheme = theme.colorScheme;
    final satin = SettingsSatinPalette.of(theme);

    final developerTile = _SatinExternalTile(
      icon: Icons.mail_outline_rounded,
      title: l10n.aboutDeveloper,
      subtitle: _contactEmail,
      onTap: () => _launchExternalUri(
        context,
        Uri(scheme: 'mailto', path: _contactEmail),
      ),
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
    final socialLinks = [
      (
        title: 'Bilibili',
        detail: 'UID 399922717',
        url: 'https://space.bilibili.com/399922717',
        icon: Icon(Icons.smart_display_outlined, size: 16, color: scheme.primary),
      ),
      (
        title: 'X',
        detail: '@OperitAI',
        url: 'https://x.com/OperitAI',
        icon: _XBrandGlyph(size: 14, color: scheme.primary),
      ),
      (
        title: 'Discord',
        detail: 'discord.gg/sWWErVxpD7',
        url: 'https://discord.gg/sWWErVxpD7',
        icon: Icon(Icons.discord_rounded, size: 16, color: scheme.primary),
      ),
    ];

    return SatinSectionCard(
      title: l10n.aboutContact,
      icon: Icons.alternate_email_rounded,
      margin: EdgeInsets.zero,
      children: <Widget>[
        developerTile,
        const SizedBox(height: 8),
        qqChannelTile,
        const SizedBox(height: 6),
        Wrap(
          spacing: 8,
          runSpacing: 4,
          children: <Widget>[
            for (final link in socialLinks)
              Tooltip(
                message: link.detail,
                child: OutlinedButton.icon(
                  onPressed: () =>
                      _launchExternalUri(context, Uri.parse(link.url)),
                  icon: link.icon,
                  label: Text(link.title),
                ),
              ),
          ],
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
    canvas.drawLine(
      const Offset(10.3, 6.8),
      const Offset(8.6, 17.2),
      hashPaint,
    );
    canvas.drawLine(
      const Offset(15.4, 6.8),
      const Offset(13.7, 17.2),
      hashPaint,
    );
    canvas.drawLine(
      const Offset(6.8, 10.0),
      const Offset(17.2, 10.0),
      hashPaint,
    );
    canvas.drawLine(
      const Offset(6.8, 14.2),
      const Offset(17.2, 14.2),
      hashPaint,
    );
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
    final l10n = context.l10n;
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
  final l10n = context.l10n;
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
  final l10n = context.l10n;
  return showDialog<void>(
    context: context,
    builder: (dialogContext) {
      final theme = Theme.of(dialogContext);
      final scheme = theme.colorScheme;
      final satin = SettingsSatinPalette.of(theme);

      return AlertDialog(
        title: Row(
          children: <Widget>[
            Icon(Icons.verified_user_outlined, size: 20, color: scheme.primary),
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
