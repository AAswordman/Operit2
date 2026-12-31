import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter_miuix/miuix.dart' show MiuixMotion, folmeSpring;

import '../model/theme_preference_defaults.dart';

/// Identifies the complete UI engine selected in appearance settings.
enum OperitUiEngine {
  material(ThemePreferenceDefaults.UI_ENGINE_MATERIAL),
  miuix(ThemePreferenceDefaults.UI_ENGINE_MIUIX);

  const OperitUiEngine(this.id);

  /// Stable identifier persisted in the appearance snapshot.
  final String id;

  /// Whether this engine renders the Miuix/HyperOS experience.
  bool get isMiuix => this == OperitUiEngine.miuix;

  /// Resolves a persisted identifier, defaulting to Material for legacy data.
  static OperitUiEngine fromId(String? value) {
    return value == ThemePreferenceDefaults.UI_ENGINE_MIUIX
        ? OperitUiEngine.miuix
        : OperitUiEngine.material;
  }
}

/// Independent motion and geometry tokens owned by one UI engine.
///
/// Widgets consume these tokens instead of branching on engine checks and
/// hard-coded Material constants, so each engine keeps its own timing, curves,
/// spring response and navigation feel.
@immutable
class OperitUiMotionSpec {
  const OperitUiMotionSpec({
    required this.pageTransitionDuration,
    required this.pageTransitionDisabledDuration,
    required this.pageExitFadeDuration,
    required this.phonePageOffset,
    required this.tabletPageOffset,
    required this.pageCurve,
    required this.pageExitCurve,
    required this.pageEnterScale,
    required this.composerResizeDuration,
    required this.composerCollapseDuration,
    required this.composerCurve,
    required this.detailSwitchDuration,
    required this.detailSwitchOffset,
    required this.drawerSpringStiffness,
    required this.drawerSpringDampingRatio,
    required this.drawerPageScaleAmount,
    required this.drawerPageParallax,
    required this.drawerPageVerticalLift,
    required this.drawerPageTiltDegrees,
    required this.drawerPageRadius,
    required this.drawerSurfaceScaleAmount,
    required this.drawerMinOpacity,
    required this.drawerShadowBlur,
    required this.drawerShadowAlpha,
    required this.tabletSidebarWidthDuration,
    required this.tabletSidebarContentDuration,
    required this.tabletSidebarCurve,
    required this.resizeHandleDuration,
    required this.toastEnterDuration,
    required this.toastExitDuration,
    required this.toastFadeDuration,
    required this.toastSlideOffset,
    required this.toastEntryScale,
    required this.toastCurve,
    required this.popupOpenSpring,
    required this.popupCloseSpring,
    required this.popupOpenVelocity,
    required this.popupCloseVelocity,
    required this.dialogEnterDuration,
    required this.dialogExitDuration,
    required this.dialogEnterCurve,
    required this.dialogExitCurve,
    required this.dialogEnterScale,
    required this.dialogEnterOffsetY,
    required this.sheetEnterDuration,
    required this.sheetExitDuration,
    required this.sheetEnterCurve,
    required this.sheetExitCurve,
    required this.routeTransitionDuration,
    required this.routeReverseTransitionDuration,
    required this.routeEnterCurve,
    required this.routeExitCurve,
    required this.routeSlideFraction,
    required this.routeScaleFrom,
  });

  // Page stack (AppContent).
  final Duration pageTransitionDuration;
  final Duration pageTransitionDisabledDuration;
  final Duration pageExitFadeDuration;
  final double phonePageOffset;
  final double tabletPageOffset;
  final Curve pageCurve;
  final Curve pageExitCurve;
  final double pageEnterScale;

  final Duration composerResizeDuration;
  final Duration composerCollapseDuration;
  final Curve composerCurve;

  // Settings detail switch.
  final Duration detailSwitchDuration;
  final double detailSwitchOffset;

  // Memoized drawer spring for PhoneLayout.
  final double drawerSpringStiffness;
  final double drawerSpringDampingRatio;
  final double drawerPageScaleAmount;
  final double drawerPageParallax;
  final double drawerPageVerticalLift;
  final double drawerPageTiltDegrees;
  final double drawerPageRadius;
  final double drawerSurfaceScaleAmount;
  final double drawerMinOpacity;
  final double drawerShadowBlur;
  final double drawerShadowAlpha;

  // Tablet navigation sidebar.
  final Duration tabletSidebarWidthDuration;
  final Duration tabletSidebarContentDuration;
  final Curve tabletSidebarCurve;
  final Duration resizeHandleDuration;

  // Corner notices and snack-bar feedback.
  final Duration toastEnterDuration;
  final Duration toastExitDuration;
  final Duration toastFadeDuration;
  final double toastSlideOffset;
  final double toastEntryScale;
  final Curve toastCurve;

  // Anchored popup menus (InputMenuPopupTransition).
  final SpringDescription popupOpenSpring;
  final SpringDescription popupCloseSpring;
  final double popupOpenVelocity;
  final double popupCloseVelocity;

  // Modal dialogs.
  final Duration dialogEnterDuration;
  final Duration dialogExitDuration;
  final Curve dialogEnterCurve;
  final Curve dialogExitCurve;
  final double dialogEnterScale;
  final double dialogEnterOffsetY;

  // Modal bottom sheets.
  final Duration sheetEnterDuration;
  final Duration sheetExitDuration;
  final Curve sheetEnterCurve;
  final Curve sheetExitCurve;

  // Navigator page routes.
  final Duration routeTransitionDuration;
  final Duration routeReverseTransitionDuration;
  final Curve routeEnterCurve;
  final Curve routeExitCurve;
  final double routeSlideFraction;
  final double routeScaleFrom;

  /// Spring simulation description used when retargeting the drawer.
  SpringDescription get drawerSpring => SpringDescription.withDampingRatio(
    mass: 1.0,
    stiffness: drawerSpringStiffness,
    ratio: drawerSpringDampingRatio,
  );

  /// The original Material engine timing and geometry, preserved verbatim.
  static final OperitUiMotionSpec material = OperitUiMotionSpec(
    pageTransitionDuration: const Duration(milliseconds: 240),
    pageTransitionDisabledDuration: const Duration(milliseconds: 400),
    pageExitFadeDuration: const Duration(milliseconds: 110),
    phonePageOffset: 12,
    tabletPageOffset: 16,
    pageCurve: Curves.easeOutCubic,
    pageExitCurve: Curves.easeOutCubic,
    pageEnterScale: 1.0,
    composerResizeDuration: const Duration(milliseconds: 340),
    composerCollapseDuration: const Duration(milliseconds: 300),
    composerCurve: Curves.easeInOutCubicEmphasized,
    detailSwitchDuration: const Duration(milliseconds: 220),
    detailSwitchOffset: 0.025,
    drawerSpringStiffness: 500,
    drawerSpringDampingRatio: 1.0,
    drawerPageScaleAmount: 0.08,
    drawerPageParallax: 0.82,
    drawerPageVerticalLift: 12,
    drawerPageTiltDegrees: 7,
    drawerPageRadius: 24,
    drawerSurfaceScaleAmount: 0.08,
    drawerMinOpacity: 0.72,
    drawerShadowBlur: 18,
    drawerShadowAlpha: 0.16,
    tabletSidebarWidthDuration: const Duration(milliseconds: 280),
    tabletSidebarContentDuration: const Duration(milliseconds: 160),
    tabletSidebarCurve: Curves.fastOutSlowIn,
    resizeHandleDuration: const Duration(milliseconds: 120),
    toastEnterDuration: const Duration(milliseconds: 240),
    toastExitDuration: const Duration(milliseconds: 240),
    toastFadeDuration: const Duration(milliseconds: 180),
    toastSlideOffset: 1.08,
    toastEntryScale: 1.0,
    toastCurve: Curves.easeOutCubic,
    popupOpenSpring: SpringDescription(
      mass: 1.0,
      stiffness: 420.0,
      damping: 23.0,
    ),
    popupCloseSpring: SpringDescription(
      mass: 1.0,
      stiffness: 620.0,
      damping: 48.0,
    ),
    popupOpenVelocity: 2.2,
    popupCloseVelocity: -1.6,
    dialogEnterDuration: const Duration(milliseconds: 150),
    dialogExitDuration: const Duration(milliseconds: 150),
    dialogEnterCurve: Curves.easeOut,
    dialogExitCurve: Curves.easeOut,
    dialogEnterScale: 1.0,
    dialogEnterOffsetY: 0,
    sheetEnterDuration: const Duration(milliseconds: 250),
    sheetExitDuration: const Duration(milliseconds: 200),
    sheetEnterCurve: Curves.easeOutCubic,
    sheetExitCurve: Curves.easeInCubic,
    routeTransitionDuration: const Duration(milliseconds: 300),
    routeReverseTransitionDuration: const Duration(milliseconds: 300),
    routeEnterCurve: Curves.easeInOut,
    routeExitCurve: Curves.easeInOut,
    routeSlideFraction: 0,
    routeScaleFrom: 1.0,
  );

  /// HyperOS/Miuix motion: snappier decelerating curves, springy drawer,
  /// scale-and-fade surfaces and independent modal choreography.
  static final OperitUiMotionSpec miuix = OperitUiMotionSpec(
    pageTransitionDuration: const Duration(milliseconds: 320),
    pageTransitionDisabledDuration: const Duration(milliseconds: 320),
    pageExitFadeDuration: const Duration(milliseconds: 180),
    phonePageOffset: 22,
    tabletPageOffset: 28,
    pageCurve: const Cubic(0.2, 0.0, 0.0, 1.0),
    pageExitCurve: MiuixMotion.standardAccelerate,
    pageEnterScale: 0.966,
    composerResizeDuration: const Duration(milliseconds: 310),
    composerCollapseDuration: const Duration(milliseconds: 230),
    composerCurve: MiuixMotion.standardDecelerate,
    detailSwitchDuration: const Duration(milliseconds: 300),
    detailSwitchOffset: 0.04,
    // folmeSpring(damping: 0.88, response: 0.42).
    drawerSpringStiffness: math.pow(2.0 * math.pi / 0.42, 2).toDouble(),
    drawerSpringDampingRatio: 0.88,
    drawerPageScaleAmount: 0.06,
    drawerPageParallax: 0.86,
    drawerPageVerticalLift: 6,
    drawerPageTiltDegrees: 0,
    drawerPageRadius: 28,
    drawerSurfaceScaleAmount: 0.06,
    drawerMinOpacity: 0.62,
    drawerShadowBlur: 28,
    drawerShadowAlpha: 0.12,
    tabletSidebarWidthDuration: const Duration(milliseconds: 340),
    tabletSidebarContentDuration: const Duration(milliseconds: 220),
    tabletSidebarCurve: const Cubic(0.2, 0.0, 0.0, 1.0),
    resizeHandleDuration: const Duration(milliseconds: 180),
    toastEnterDuration: const Duration(milliseconds: 320),
    toastExitDuration: const Duration(milliseconds: 220),
    toastFadeDuration: const Duration(milliseconds: 200),
    toastSlideOffset: 0.55,
    toastEntryScale: 0.94,
    toastCurve: MiuixMotion.standardDecelerate,
    popupOpenSpring: folmeSpring(damping: 0.82, response: 0.34),
    popupCloseSpring: folmeSpring(damping: 0.92, response: 0.24),
    popupOpenVelocity: 1.6,
    popupCloseVelocity: -1.2,
    dialogEnterDuration: const Duration(milliseconds: 280),
    dialogExitDuration: const Duration(milliseconds: 200),
    dialogEnterCurve: const Cubic(0.2, 0.0, 0.0, 1.0),
    dialogExitCurve: MiuixMotion.standardAccelerate,
    dialogEnterScale: 0.92,
    dialogEnterOffsetY: 16,
    sheetEnterDuration: const Duration(milliseconds: 360),
    sheetExitDuration: const Duration(milliseconds: 240),
    sheetEnterCurve: const Cubic(0.2, 0.0, 0.0, 1.0),
    sheetExitCurve: MiuixMotion.standardAccelerate,
    routeTransitionDuration: const Duration(milliseconds: 320),
    routeReverseTransitionDuration: const Duration(milliseconds: 260),
    routeEnterCurve: const Cubic(0.2, 0.0, 0.0, 1.0),
    routeExitCurve: MiuixMotion.standardAccelerate,
    routeSlideFraction: 0.06,
    routeScaleFrom: 0.98,
  );

  /// Resolves motion tokens for an engine.
  static OperitUiMotionSpec of(OperitUiEngine engine) =>
      engine.isMiuix ? miuix : material;
}

/// Exposes the selected UI engine and its motion tokens to the subtree.
class ThemeUiEngineScope extends InheritedWidget {
  /// Creates the engine scope for one resolved engine.
  const ThemeUiEngineScope({
    super.key,
    required this.engine,
    required super.child,
  });

  /// Active complete UI engine.
  final OperitUiEngine engine;

  /// Stable engine identifier stored in the appearance snapshot.
  String get uiEngine => engine.id;

  /// Whether the Miuix engine owns this subtree.
  bool get isMiuix => engine.isMiuix;

  /// Motion and geometry tokens for the active engine.
  OperitUiMotionSpec get motion => OperitUiMotionSpec.of(engine);

  /// Looks up the engine scope without failing outside the application root.
  static ThemeUiEngineScope? maybeOf(BuildContext context) {
    return context.dependOnInheritedWidgetOfExactType<ThemeUiEngineScope>();
  }

  /// Resolves the active engine, defaulting to Material outside the root.
  static OperitUiEngine engineOf(BuildContext context) =>
      maybeOf(context)?.engine ?? OperitUiEngine.material;

  /// Reports whether the nearest scope selected the Miuix engine.
  static bool isMiuixOf(BuildContext context) =>
      maybeOf(context)?.isMiuix ?? false;

  /// Resolves motion tokens, defaulting to Material outside the root.
  static OperitUiMotionSpec motionOf(BuildContext context) =>
      maybeOf(context)?.motion ?? OperitUiMotionSpec.material;

  @override
  bool updateShouldNotify(covariant ThemeUiEngineScope oldWidget) {
    return engine != oldWidget.engine;
  }
}
