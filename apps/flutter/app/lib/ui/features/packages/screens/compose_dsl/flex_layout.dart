// ignore_for_file: file_names

part of '../ToolPkgUiLauncherScreen.dart';

/// Retains Flutter flex sizing while honoring Compose child alignment and z-index.
class _ComposeFlex extends Flex {
  /// Creates a scoped row or column using Flutter's existing flex parent data.
  const _ComposeFlex({
    required super.direction,
    required super.children,
    super.mainAxisSize,
    super.mainAxisAlignment,
    super.crossAxisAlignment,
    super.spacing,
  });

  /// Creates a flex layout with per-child Compose drawing metadata.
  @override
  RenderFlex createRenderObject(BuildContext context) => _ComposeRenderFlex(
    direction: direction,
    mainAxisSize: mainAxisSize,
    mainAxisAlignment: mainAxisAlignment,
    crossAxisAlignment: crossAxisAlignment,
    textDirection: Directionality.of(context),
    spacing: spacing,
  );
}

/// Keeps scoped modifiers on the same render child as Flutter's flex and fit.
class _ComposeFlexParentData extends FlexParentData {
  Object? align;
  double zIndex = 0;
}

/// Binds each instruction's modifiers to its own render box.
class _ComposeFlexChild extends ParentDataWidget<_ComposeFlexParentData> {
  /// Preserves the sibling key outside any Flexible wrapper.
  const _ComposeFlexChild({
    super.key,
    required this.props,
    required super.child,
  });

  final Map<String, Object?> props;

  /// Invalidates layout and its cached paint order together.
  @override
  void applyParentData(RenderObject renderObject) {
    final data = renderObject.parentData! as _ComposeFlexParentData;
    final alignArgs =
        _modifierOpByToken(props['modifier'], 'align')?['args']
            as List<Object?>?;
    final zArgs =
        _modifierOpByToken(props['modifier'], 'zindex')?['args']
            as List<Object?>?;
    final align = props['align'] ?? alignArgs?.firstOrNull;
    final z = _number(props['zIndex'] ?? zArgs?.firstOrNull) ?? 0.0;
    if (data.align == align && data.zIndex == z) return;
    data.align = align;
    data.zIndex = z;
    renderObject.parent?.markNeedsLayout();
  }

  /// Identifies the flex that installs the extended data.
  @override
  Type get debugTypicalAncestorWidgetClass => _ComposeFlex;
}

class _ComposeRenderFlex extends RenderFlex {
  /// Configures standard flex measurement with plugin child metadata.
  _ComposeRenderFlex({
    required super.direction,
    required super.mainAxisSize,
    required super.mainAxisAlignment,
    required super.crossAxisAlignment,
    required super.textDirection,
    super.spacing,
  });

  List<RenderBox>? _paintChildren;

  /// Installs per-child layout metadata for both rows and columns.
  @override
  void setupParentData(RenderBox child) {
    if (child.parentData is! _ComposeFlexParentData) {
      child.parentData = _ComposeFlexParentData();
    }
  }

  /// Applies explicit child alignment after Flutter distributes flex space.
  @override
  void performLayout() {
    _paintChildren = null;
    super.performLayout();
    var child = firstChild;
    while (child != null) {
      final data = child.parentData! as _ComposeFlexParentData;
      final rawAlign = data.align;
      if (rawAlign != null) {
        final token = _normalizeToken(_string(rawAlign));
        var fraction = switch (token) {
          'center' || 'centerhorizontally' || 'centervertically' => 0.5,
          'end' || 'right' || 'bottom' => 1.0,
          'start' || 'left' || 'top' => 0.0,
          _ => throw FormatException(
            'Invalid scoped Compose alignment: $rawAlign',
          ),
        };
        if (direction == Axis.vertical &&
            textDirection == TextDirection.rtl &&
            (token == 'start' || token == 'end')) {
          fraction = 1 - fraction;
        }
        data.offset = direction == Axis.horizontal
            ? Offset(
                data.offset.dx,
                (size.height - child.size.height) * fraction,
              )
            : Offset(
                (size.width - child.size.width) * fraction,
                data.offset.dy,
              );
      }
      child = childAfter(child);
    }
  }

  /// Sorts draw order without disturbing measured positions or keyed elements.
  List<RenderBox> _paintOrder() => _paintChildren ??= _computePaintOrder();

  /// Computes once per layout/metadata change, shared by paint and hit testing.
  List<RenderBox> _computePaintOrder() {
    final entries = <({RenderBox child, double z, int index})>[];
    var child = firstChild;
    var index = 0;
    var ordered = true;
    var previousZ = double.negativeInfinity;
    while (child != null) {
      final z = (child.parentData! as _ComposeFlexParentData).zIndex;
      if (z < previousZ) ordered = false;
      previousZ = z;
      entries.add((child: child, z: z, index: index));
      child = childAfter(child);
      index++;
    }
    if (!ordered) {
      entries.sort((a, b) {
        final order = a.z.compareTo(b.z);
        return order == 0 ? a.index.compareTo(b.index) : order;
      });
    }
    return entries.map((entry) => entry.child).toList(growable: false);
  }

  /// Paints children in stable ascending z-index order.
  @override
  void paint(PaintingContext context, Offset offset) {
    for (final child in _paintOrder()) {
      context.paintChild(
        child,
        offset + (child.parentData! as FlexParentData).offset,
      );
    }
  }

  /// Routes input to the topmost overlapping child first.
  @override
  bool hitTestChildren(BoxHitTestResult result, {required Offset position}) {
    for (final child in _paintOrder().reversed) {
      if (result.addWithPaintOffset(
        offset: (child.parentData! as FlexParentData).offset,
        position: position,
        hitTest: (result, transformed) =>
            child.hitTest(result, position: transformed),
      )) {
        return true;
      }
    }
    return false;
  }
}
