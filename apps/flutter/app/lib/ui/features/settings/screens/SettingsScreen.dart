// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart';

import 'package:operit2/l10n/AppLocalization.dart';
import '../../../main/MainLayoutController.dart';
import '../../../main/TopBarController.dart';
import '../../../main/components/TopBarPluginAction.dart';
import '../../../main/components/TopBarTitleText.dart';
import '../../../main/navigation/AppNavigationModels.dart';
import '../../../main/screens/OperitScreens.dart';
import '../../../main/screens/ScreenRouteRegistry.dart';
import '../../../theme/OperitGlassSurface.dart';
import '../../../theme/OperitTheme.dart';
import '../components/SettingsCategoryList.dart';
import '../components/SettingsDetailView.dart';
import '../components/SettingsLayoutMetrics.dart';
import '../models/SettingsModels.dart';

class SettingsScreen extends StatefulWidget {
  const SettingsScreen({super.key, this.initialCategory});

  final SettingsCategory? initialCategory;

  @override
  State<SettingsScreen> createState() => _SettingsScreenState();
}

class _SettingsScreenState extends State<SettingsScreen> {
  late SettingsCategory? _phoneSelectedCategory = widget.initialCategory;
  late SettingsCategory _wideSelectedCategory =
      widget.initialCategory ?? SettingsCategory.model;
  final TopBarController _detailTopBarController = TopBarController();
  TopBarController? _topBarController;
  bool _isCurrentMainScreen = true;
  bool _useWideLayout = false;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    _topBarController = TopBarScope.of(context);
    _isCurrentMainScreen = MainScreenActivityScope.isCurrentScreenOf(context);
    _syncTopBarTitle();
  }

  @override
  void didUpdateWidget(covariant SettingsScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.initialCategory != widget.initialCategory) {
      _phoneSelectedCategory = widget.initialCategory;
      _wideSelectedCategory = widget.initialCategory ?? _wideSelectedCategory;
      _syncTopBarTitle();
    }
  }

  @override
  void dispose() {
    _topBarController?.clearTitleContent(owner: this);
    _detailTopBarController.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    return LayoutBuilder(
      builder: (context, constraints) {
        // Navigation consumes part of the window width. Using MediaQuery here
        // can squeeze the detail pane (including offstage cached pages) to
        // almost zero width and repeatedly fail ExpansionTile layout.
        final useWideLayout = settingsUseWideLayout(constraints.maxWidth);
        if (_useWideLayout != useWideLayout) {
          _useWideLayout = useWideLayout;
          _syncTopBarTitle();
        }
        if (useWideLayout) {
          return _buildWideSettingsLayout(context);
        }

        final selectedCategory = _phoneSelectedCategory;
        final pane = selectedCategory == null
            ? SettingsCategoryList(
                selectedCategory: null,
                onCategorySelected: _openPhoneCategory,
              )
            : SettingsDetailView(
                category: selectedCategory,
                onOpenCategory: _openPhoneCategory,
              );
        if (!ThemeUiEngineScope.isMiuixOf(context)) return pane;
        final motion = ThemeUiEngineScope.motionOf(context);
        return AnimatedSwitcher(
          duration: MediaQuery.disableAnimationsOf(context)
              ? Duration.zero
              : motion.detailSwitchDuration,
          switchInCurve: motion.pageCurve,
          switchOutCurve: motion.pageExitCurve,
          layoutBuilder: (current, previous) => Stack(
            fit: StackFit.expand,
            children: [
              for (final old in previous) IgnorePointer(child: old),
              ?current,
            ],
          ),
          transitionBuilder: (child, animation) => SlideTransition(
            textDirection: Directionality.of(context),
            position: Tween<Offset>(
              begin: Offset(
                child.key == const ValueKey<SettingsCategory?>(null)
                    ? -motion.detailSwitchOffset
                    : motion.detailSwitchOffset,
                0,
              ),
              end: Offset.zero,
            ).animate(animation),
            child: FadeTransition(opacity: animation, child: child),
          ),
          child: KeyedSubtree(
            key: ValueKey<SettingsCategory?>(selectedCategory),
            child: pane,
          ),
        );
      },
    );
  }

  /// Builds the settings panes while preserving the backdrop during motion.
  Widget _buildWideSettingsLayout(BuildContext context) {
    final motion = ThemeUiEngineScope.motionOf(context);
    final l10n = context.l10n;
    final colorScheme = Theme.of(context).colorScheme;
    final topPadding = MediaQuery.paddingOf(context).top;
    final shellScope = TopBarShellScope.maybeOf(context);
    final themeSnapshot = OperitTheme.of(context).themePreferenceSnapshot;
    final backgroundVisible =
        themeSnapshot.useBackgroundImage &&
        themeSnapshot.backgroundImageUri != null &&
        themeSnapshot.backgroundImageUri!.isNotEmpty;
    final transparentSurface =
        (themeSnapshot.surfaceStyleFor(ThemeSurfaceRegion.panel) !=
        ThemeSurfaceStyle.normal);
    final sidebarColor = backgroundVisible
        ? colorScheme.surface.withValues(alpha: 0.72)
        : transparentSurface
        ? colorScheme.surface.withValues(alpha: 0.04)
        : colorScheme.surface;
    final topBarColor =
        themeSnapshot.surfaceStyleFor(ThemeSurfaceRegion.topBar) ==
                ThemeSurfaceStyle.normal &&
            backgroundVisible
        ? Colors.transparent
        : colorScheme.surface;
    return Row(
      children: <Widget>[
        SizedBox(
          width: 260,
          child: OperitGlassSurface(
            color: sidebarColor,
            layer: OperitGlassSurfaceLayer.panel,
            transparentAlpha: 0.035,
            borderRadius: BorderRadius.zero,
            border: Border(
              right: BorderSide(
                color: colorScheme.outlineVariant.withValues(
                  alpha: transparentSurface ? 0.18 : 0.45,
                ),
              ),
            ),
            child: Column(
              children: <Widget>[
                _SettingsSidebarHeader(
                  title: l10n.settings,
                  canGoBack: shellScope?.canGoBack ?? false,
                  onGoBack: shellScope?.onGoBack,
                  topPadding: topPadding,
                  foregroundColor: colorScheme.onSurface,
                ),
                Expanded(
                  child: SettingsCategoryList(
                    selectedCategory: _wideSelectedCategory,
                    onCategorySelected: _selectWideCategory,
                  ),
                ),
              ],
            ),
          ),
        ),
        Expanded(
          child: Column(
            children: <Widget>[
              _buildWideDetailTopBar(
                l10n: l10n,
                colorScheme: colorScheme,
                topBarColor: topBarColor,
                surfaceStyle: themeSnapshot.surfaceStyleFor(
                  ThemeSurfaceRegion.topBar,
                ),
                topPadding: topPadding,
                shellScope: shellScope,
              ),
              Expanded(
                child: TopBarScope(
                  controller: _detailTopBarController,
                  child: AnimatedSwitcher(
                    duration: motion.detailSwitchDuration,
                    switchInCurve: motion.pageCurve,
                    switchOutCurve: ThemeUiEngineScope.isMiuixOf(context)
                        ? motion.pageExitCurve
                        : Curves.easeInCubic,
                    layoutBuilder: (currentChild, previousChildren) {
                      return Stack(
                        fit: StackFit.expand,
                        children: <Widget>[...previousChildren, ?currentChild],
                      );
                    },
                    transitionBuilder: (child, animation) {
                      // Opacity isolates backdrop filters in a transparent saveLayer.
                      // Keep the real background available throughout the transition.
                      return SlideTransition(
                        position: Tween<Offset>(
                          begin: Offset(motion.detailSwitchOffset, 0),
                          end: Offset.zero,
                        ).animate(animation),
                        child: child,
                      );
                    },
                    child: SettingsDetailView(
                      key: ValueKey<SettingsCategory>(_wideSelectedCategory),
                      category: _wideSelectedCategory,
                      onOpenCategory: _selectWideCategory,
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }

  /// Renders the detail pane's own top bar aligned with the left sidebar header.
  Widget _buildWideDetailTopBar({
    required AppLocalizations l10n,
    required ColorScheme colorScheme,
    required Color topBarColor,
    required ThemeSurfaceStyle surfaceStyle,
    required double topPadding,
    required TopBarShellScope? shellScope,
  }) {
    return AnimatedBuilder(
      animation: _detailTopBarController,
      builder: (context, _) {
        final spec = SettingsCategorySpec.of(_wideSelectedCategory, l10n);
        final titleContent = _detailTopBarController.titleContent;
        final actions = _detailTopBarController.actions;
        return ThemeTopBarChrome(
          title:
              titleContent?.content(context) ??
              TopBarTitleText(
                primaryText: spec.title,
                contentColor: colorScheme.onSurface,
              ),
          contentColor: topBarColor,
          surfaceStyle: surfaceStyle,
          contentForeground: colorScheme.onSurface,
          topPadding: topPadding,
          actions: <Widget>[
            if (actions != null) ...actions(context),
            if (shellScope != null)
              TopBarPluginAction(
                entries: shellScope.appBarEntries,
                onSelected: shellScope.onAppBarEntrySelected,
              ),
          ],
        );
      },
    );
  }

  /// Switches panes and removes report actions before the old pane animates out.
  void _selectWideCategory(SettingsCategory category) {
    if (_wideSelectedCategory == category) {
      return;
    }
    if (_isCurrentMainScreen &&
        _wideSelectedCategory == SettingsCategory.usage) {
      _detailTopBarController.clearActions();
    }
    setState(() {
      _wideSelectedCategory = category;
    });
    _syncTopBarTitle();
  }

  void _openPhoneCategory(SettingsCategory category) {
    final entry = ScreenRouteRegistry.toEntry(
      screen: SettingsScreenRoute(category: category),
    );
    AppRouterGateway.navigate(
      routeId: entry.routeId,
      args: entry.args,
      source: entry.source,
    );
  }

  void _syncTopBarTitle() {
    final controller = _topBarController;
    if (controller == null) {
      return;
    }
    if (!_isCurrentMainScreen || _useWideLayout) {
      controller.clearTitleContent(owner: this);
      return;
    }
    final category = _phoneSelectedCategory;
    if (category == null) {
      controller.clearTitleContent(owner: this);
      return;
    }
    final spec = SettingsCategorySpec.of(category, context.l10n);
    controller.setTitleContent(
      TopBarTitleContent(
        (context) => Text(
          spec.title,
          maxLines: 1,
          overflow: TextOverflow.ellipsis,
          style: Theme.of(context).textTheme.titleSmall?.copyWith(
            color: Theme.of(context).colorScheme.onSurface,
            fontWeight: OperitFontWeight.bold,
          ),
        ),
      ),
      owner: this,
    );
  }
}

class _SettingsSidebarHeader extends StatelessWidget {
  const _SettingsSidebarHeader({
    required this.title,
    required this.canGoBack,
    required this.onGoBack,
    required this.topPadding,
    required this.foregroundColor,
  });

  final String title;
  final bool canGoBack;
  final VoidCallback? onGoBack;
  final double topPadding;
  final Color foregroundColor;

  @override
  Widget build(BuildContext context) {
    return SizedBox(
      height: topPadding + ThemeTopBarChrome.toolbarHeight,
      child: Padding(
        padding: EdgeInsets.only(top: topPadding),
        child: Row(
          children: <Widget>[
            if (canGoBack) ...<Widget>[
              const SizedBox(width: 4),
              SizedBox(
                width: 48,
                height: 48,
                child: IconButton(
                  onPressed: onGoBack,
                  icon: Icon(Icons.arrow_back, color: foregroundColor),
                  tooltip: 'Back',
                ),
              ),
            ] else
              const SizedBox(width: 18),
            Expanded(
              child: Text(
                title,
                maxLines: 1,
                overflow: TextOverflow.ellipsis,
                style: Theme.of(context).textTheme.titleMedium?.copyWith(
                  color: foregroundColor,
                  fontWeight: OperitFontWeight.bold,
                ),
              ),
            ),
            const SizedBox(width: 12),
          ],
        ),
      ),
    );
  }
}
