import 'dart:ui' show SemanticsHitTestBehavior;

import 'package:flutter/material.dart';
import 'package:flutter_miuix/miuix.dart'
    show MiuixTheme, MiuixBottomSheetDefaults;

import 'ui_engine.dart';

/// Engine-aware modal dialog entry point.
///
/// In the Material engine this forwards every argument unchanged to Flutter's
/// [showDialog]. In the Miuix engine it pushes an independent route owned by
/// the Miuix engine with its own barrier color, scale/fade choreography and
/// safe-area semantics, without Material dialog transitions.
Future<T?> showOperitDialog<T>({
  required BuildContext context,
  required WidgetBuilder builder,
  bool barrierDismissible = true,
  Color? barrierColor,
  String? barrierLabel,
  bool useSafeArea = true,
  bool useRootNavigator = true,
  RouteSettings? routeSettings,
  Offset? anchorPoint,
  TraversalEdgeBehavior? traversalEdgeBehavior,
  bool fullscreenDialog = false,
  bool? requestFocus,
  AnimationStyle? animationStyle,
}) {
  if (!ThemeUiEngineScope.isMiuixOf(context)) {
    return showDialog<T>(
      context: context,
      builder: builder,
      barrierDismissible: barrierDismissible,
      barrierColor: barrierColor,
      barrierLabel: barrierLabel,
      useSafeArea: useSafeArea,
      useRootNavigator: useRootNavigator,
      routeSettings: routeSettings,
      anchorPoint: anchorPoint,
      traversalEdgeBehavior: traversalEdgeBehavior,
      fullscreenDialog: fullscreenDialog,
      requestFocus: requestFocus,
      animationStyle: animationStyle,
    );
  }
  final navigator = Navigator.of(context, rootNavigator: useRootNavigator);
  return navigator.push<T>(
    operitDialogRoute<T>(
      context: context,
      builder: builder,
      navigator: navigator,
      barrierDismissible: barrierDismissible,
      barrierColor: barrierColor,
      barrierLabel: barrierLabel,
      useSafeArea: useSafeArea,
      routeSettings: routeSettings,
      anchorPoint: anchorPoint,
      traversalEdgeBehavior: traversalEdgeBehavior,
      fullscreenDialog: fullscreenDialog,
      requestFocus: requestFocus,
      animationStyle: animationStyle,
    ),
  );
}

/// Allows request owners to remove exactly their own route on timeout.
RawDialogRoute<T> operitDialogRoute<T>({
  required BuildContext context,
  required WidgetBuilder builder,
  required NavigatorState navigator,
  bool barrierDismissible = true,
  Color? barrierColor,
  String? barrierLabel,
  bool useSafeArea = true,
  RouteSettings? routeSettings,
  Offset? anchorPoint,
  TraversalEdgeBehavior? traversalEdgeBehavior,
  bool fullscreenDialog = false,
  bool? requestFocus,
  AnimationStyle? animationStyle,
}) {
  if (!ThemeUiEngineScope.isMiuixOf(context)) {
    return DialogRoute<T>(
      context: context,
      builder: builder,
      settings: routeSettings,
      barrierColor: barrierColor ?? Colors.black54,
      barrierDismissible: barrierDismissible,
      barrierLabel: barrierLabel,
      useSafeArea: useSafeArea,
      anchorPoint: anchorPoint,
      traversalEdgeBehavior: traversalEdgeBehavior,
      fullscreenDialog: fullscreenDialog,
      requestFocus: requestFocus,
      animationStyle: animationStyle,
    );
  }
  final themes = InheritedTheme.capture(from: context, to: navigator.context);
  final motion = OperitUiMotionSpec.miuix;
  final localizations = MaterialLocalizations.of(context);
  return _OperitMiuixDialogRoute<T>(
    builder: builder,
    themes: themes,
    barrierColor: barrierColor ?? MiuixTheme.of(context).colors.windowDimming,
    barrierDismissible: barrierDismissible,
    barrierLabel: barrierLabel ?? localizations.modalBarrierDismissLabel,
    useSafeArea: useSafeArea,
    settings: routeSettings,
    requestFocus: requestFocus,
    traversalEdgeBehavior:
        traversalEdgeBehavior ?? TraversalEdgeBehavior.closedLoop,
    fullscreenDialog: fullscreenDialog,
    anchorPoint: anchorPoint,
    transitionDuration: animationStyle?.duration ?? motion.dialogEnterDuration,
    reverseTransitionDuration:
        animationStyle?.reverseDuration ?? motion.dialogExitDuration,
    curve: animationStyle?.curve ?? motion.dialogEnterCurve,
    reverseCurve: animationStyle?.reverseCurve ?? motion.dialogExitCurve,
  );
}

class _OperitMiuixDialogRoute<T> extends RawDialogRoute<T> {
  _OperitMiuixDialogRoute({
    required WidgetBuilder builder,
    required CapturedThemes themes,
    required super.barrierColor,
    required super.barrierDismissible,
    required super.barrierLabel,
    required bool useSafeArea,
    required super.settings,
    required super.requestFocus,
    required super.traversalEdgeBehavior,
    required super.fullscreenDialog,
    required super.anchorPoint,
    required super.transitionDuration,
    required Duration reverseTransitionDuration,
    required Curve curve,
    required Curve reverseCurve,
  }) : _reverseTransitionDuration = reverseTransitionDuration,
       super(
         pageBuilder: (buildContext, animation, secondaryAnimation) {
           final pageChild = Builder(builder: builder);
           Widget dialog = themes.wrap(pageChild);
           if (useSafeArea) {
             dialog = SafeArea(child: dialog);
           }
           return Semantics(
             hitTestBehavior: SemanticsHitTestBehavior.opaque,
             child: dialog,
           );
         },
         transitionBuilder: (context, animation, secondaryAnimation, child) {
           final motion = OperitUiMotionSpec.miuix;
           return AnimatedBuilder(
             animation: animation,
             child: child,
             builder: (context, child) {
               final isReversing = animation.status == AnimationStatus.reverse;
               final resolved = (isReversing ? reverseCurve : curve).transform(
                 animation.value.clamp(0.0, 1.0),
               );
               return Opacity(
                 opacity: resolved.clamp(0.0, 1.0),
                 child: Transform.translate(
                   offset: Offset(
                     0,
                     motion.dialogEnterOffsetY * (1 - resolved),
                   ),
                   child: Transform.scale(
                     scale:
                         motion.dialogEnterScale +
                         (1 - motion.dialogEnterScale) * resolved,
                     child: child,
                   ),
                 ),
               );
             },
           );
         },
       );

  final Duration _reverseTransitionDuration;

  @override
  Duration get reverseTransitionDuration => _reverseTransitionDuration;
}

/// Engine-aware modal bottom sheet entry point.
///
/// Material delegates to [showModalBottomSheet] unchanged. Miuix uses its own
/// route, Miuix surface colors/corner radius, spring-like slide choreography
/// and drag-to-dismiss behavior.
Future<T?> showOperitModalBottomSheet<T>({
  required BuildContext context,
  required WidgetBuilder builder,
  Color? backgroundColor,
  String? barrierLabel,
  double? elevation,
  ShapeBorder? shape,
  Clip? clipBehavior,
  BoxConstraints? constraints,
  Color? barrierColor,
  bool isScrollControlled = false,
  double scrollControlDisabledMaxHeightRatio = 9.0 / 16.0,
  bool useRootNavigator = false,
  bool isDismissible = true,
  bool enableDrag = true,
  bool? showDragHandle,
  bool useSafeArea = false,
  RouteSettings? routeSettings,
  AnimationController? transitionAnimationController,
  Offset? anchorPoint,
  AnimationStyle? sheetAnimationStyle,
  bool? requestFocus,
}) {
  if (!ThemeUiEngineScope.isMiuixOf(context)) {
    return showModalBottomSheet<T>(
      context: context,
      builder: builder,
      backgroundColor: backgroundColor,
      barrierLabel: barrierLabel,
      elevation: elevation,
      shape: shape,
      clipBehavior: clipBehavior,
      constraints: constraints,
      barrierColor: barrierColor,
      isScrollControlled: isScrollControlled,
      scrollControlDisabledMaxHeightRatio: scrollControlDisabledMaxHeightRatio,
      useRootNavigator: useRootNavigator,
      isDismissible: isDismissible,
      enableDrag: enableDrag,
      showDragHandle: showDragHandle,
      useSafeArea: useSafeArea,
      routeSettings: routeSettings,
      transitionAnimationController: transitionAnimationController,
      anchorPoint: anchorPoint,
      sheetAnimationStyle: sheetAnimationStyle,
      requestFocus: requestFocus,
    );
  }
  assert(debugCheckHasMaterialLocalizations(context));
  final navigator = Navigator.of(context, rootNavigator: useRootNavigator);
  final themes = InheritedTheme.capture(from: context, to: navigator.context);
  final motion = OperitUiMotionSpec.miuix;
  final localizations = MaterialLocalizations.of(context);
  return navigator.push<T>(
    _OperitMiuixModalSheetRoute<T>(
      builder: builder,
      themes: themes,
      barrierColor: barrierColor ?? MiuixTheme.of(context).colors.windowDimming,
      barrierDismissible: isDismissible,
      barrierLabel: barrierLabel ?? localizations.scrimLabel,
      anchorPoint: anchorPoint,
      elevation: elevation ?? 0,
      externalController: transitionAnimationController,
      backgroundColor: backgroundColor,
      shape: shape,
      clipBehavior: clipBehavior ?? Clip.antiAlias,
      constraints: constraints,
      isScrollControlled: isScrollControlled,
      scrollControlDisabledMaxHeightRatio: scrollControlDisabledMaxHeightRatio,
      enableDrag: enableDrag,
      showDragHandle: showDragHandle ?? enableDrag,
      useSafeArea: useSafeArea,
      settings: routeSettings,
      requestFocus: requestFocus,
      transitionDuration:
          sheetAnimationStyle?.duration ?? motion.sheetEnterDuration,
      reverseTransitionDuration:
          sheetAnimationStyle?.reverseDuration ?? motion.sheetExitDuration,
      curve: sheetAnimationStyle?.curve ?? motion.sheetEnterCurve,
      reverseCurve: sheetAnimationStyle?.reverseCurve ?? motion.sheetExitCurve,
    ),
  );
}

class _OperitMiuixModalSheetRoute<T> extends PopupRoute<T> {
  _OperitMiuixModalSheetRoute({
    required WidgetBuilder builder,
    required CapturedThemes themes,
    required this.barrierColor,
    required this.barrierDismissible,
    required this.barrierLabel,
    required this.anchorPoint,
    required this.elevation,
    required this.externalController,
    required this.backgroundColor,
    required this.shape,
    required this.clipBehavior,
    required this.constraints,
    required this.isScrollControlled,
    required this.scrollControlDisabledMaxHeightRatio,
    required this.enableDrag,
    required this.showDragHandle,
    required this.useSafeArea,
    required this.curve,
    required this.reverseCurve,
    required Duration transitionDuration,
    required Duration reverseTransitionDuration,
    super.settings,
    super.requestFocus,
  }) : _builder = builder,
       _themes = themes,
       _transitionDuration = transitionDuration,
       _reverseTransitionDuration = reverseTransitionDuration,
       super(traversalEdgeBehavior: TraversalEdgeBehavior.closedLoop);

  final WidgetBuilder _builder;
  final CapturedThemes _themes;
  @override
  final Color? barrierColor;
  @override
  final bool barrierDismissible;
  @override
  final String? barrierLabel;
  final Offset? anchorPoint;
  final double elevation;
  final AnimationController? externalController;
  @override
  AnimationController createAnimationController() {
    if (externalController == null) return super.createAnimationController();
    willDisposeAnimationController = false;
    return externalController!;
  }

  final Color? backgroundColor;
  final ShapeBorder? shape;
  final Clip clipBehavior;
  final BoxConstraints? constraints;
  final bool isScrollControlled;
  final double scrollControlDisabledMaxHeightRatio;
  final bool enableDrag;
  final bool showDragHandle;
  final bool useSafeArea;
  final Curve curve;
  final Curve reverseCurve;
  final Duration _transitionDuration;
  final Duration _reverseTransitionDuration;

  @override
  Duration get transitionDuration => _transitionDuration;

  @override
  Duration get reverseTransitionDuration => _reverseTransitionDuration;

  @override
  Widget buildPage(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
  ) {
    final colors = MiuixTheme.of(context).colors;
    final effectiveShape =
        shape ??
        const RoundedRectangleBorder(
          borderRadius: BorderRadius.vertical(
            top: Radius.circular(MiuixBottomSheetDefaults.cornerRadius),
          ),
        );
    Widget content = Builder(builder: _builder);
    content = _themes.wrap(content);
    Widget surface = Material(
      color: backgroundColor ?? colors.background,
      surfaceTintColor: Colors.transparent,
      elevation: elevation,
      shape: effectiveShape,
      clipBehavior: clipBehavior,
      child: Column(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          if (showDragHandle)
            Padding(
              padding: const EdgeInsets.only(top: 10, bottom: 6),
              child: Container(
                width: 32,
                height: 4,
                decoration: BoxDecoration(
                  color: MiuixBottomSheetDefaults.dragHandleColor(context),
                  borderRadius: BorderRadius.circular(2),
                ),
              ),
            ),
          Flexible(child: content),
        ],
      ),
    );
    if (enableDrag) {
      surface = _OperitMiuixSheetDragHandle(
        onDismiss: () {
          if (isCurrent) navigator?.maybePop();
        },
        child: surface,
      );
    }
    // Translate the sheet by its own height, including on large displays.
    final slide = AnimatedBuilder(
      animation: animation,
      child: surface,
      builder: (context, child) {
        final isReversing = animation.status == AnimationStatus.reverse;
        final resolved = (isReversing ? reverseCurve : curve).transform(
          animation.value.clamp(0.0, 1.0),
        );
        return FractionalTranslation(
          translation: Offset(0, 1 - resolved),
          child: child,
        );
      },
    );
    final panel = LayoutBuilder(
      builder: (context, bounds) {
        final available = BoxConstraints(
          maxWidth: bounds.maxWidth,
          maxHeight:
              bounds.maxHeight *
              (isScrollControlled ? 1 : scrollControlDisabledMaxHeightRatio),
        );
        final limits =
            (constraints ??
                    const BoxConstraints(
                      maxWidth: MiuixBottomSheetDefaults.maxWidth,
                    ))
                .enforce(available);
        return Align(
          alignment: Alignment.bottomCenter,
          child: ConstrainedBox(
            constraints: limits.tighten(width: limits.maxWidth),
            child: slide,
          ),
        );
      },
    );
    return DisplayFeatureSubScreen(
      anchorPoint: anchorPoint,
      child: Semantics(
        scopesRoute: true,
        namesRoute: true,
        explicitChildNodes: true,
        label: MaterialLocalizations.of(context).bottomSheetLabel,
        child: useSafeArea
            ? SafeArea(bottom: false, child: panel)
            : MediaQuery.removePadding(
                context: context,
                removeTop: true,
                child: panel,
              ),
      ),
    );
  }
}

class _OperitMiuixSheetDragHandle extends StatefulWidget {
  const _OperitMiuixSheetDragHandle({
    required this.onDismiss,
    required this.child,
  });

  final VoidCallback onDismiss;
  final Widget child;

  @override
  State<_OperitMiuixSheetDragHandle> createState() =>
      _OperitMiuixSheetDragHandleState();
}

class _OperitMiuixSheetDragHandleState
    extends State<_OperitMiuixSheetDragHandle> {
  double _dragOffset = 0;
  bool _dragging = false;

  void _reset() => setState(() {
    _dragging = false;
    _dragOffset = 0;
  });

  @override
  Widget build(BuildContext context) {
    return GestureDetector(
      behavior: HitTestBehavior.opaque,
      onVerticalDragCancel: _reset,
      onVerticalDragUpdate: (details) {
        if (details.delta.dy > 0 || _dragOffset > 0) {
          setState(() {
            _dragging = true;
            _dragOffset = (_dragOffset + details.delta.dy).clamp(
              0.0,
              context.size!.height,
            );
          });
        }
      },
      onVerticalDragEnd: (details) {
        final shouldDismiss =
            _dragOffset > context.size!.height * 0.35 ||
            (details.primaryVelocity ?? 0) > 700;
        if (shouldDismiss) {
          widget.onDismiss();
        }
        _reset();
      },
      child: AnimatedContainer(
        duration: _dragging
            ? Duration.zero
            : OperitUiMotionSpec.miuix.resizeHandleDuration,
        curve: OperitUiMotionSpec.miuix.sheetEnterCurve,
        transform: Matrix4.translationValues(0, _dragOffset, 0),
        child: widget.child,
      ),
    );
  }
}
