import 'package:flutter/widgets.dart';

import '../../render/layout/reset_dimension.dart';
import '../options.dart';
import '../syntax_tree.dart';

/// Changes the occupied dimensions of a visible box for smash and lap commands.
class DimensionNode extends SlotableNode<EquationRowNode> {
  final EquationRowNode base;
  final bool zeroWidth;
  final bool zeroHeight;
  final bool zeroDepth;
  final CrossAxisAlignment horizontalAlignment;

  DimensionNode({
    required this.base,
    this.zeroWidth = false,
    this.zeroHeight = false,
    this.zeroDepth = false,
    this.horizontalAlignment = CrossAxisAlignment.center,
  });

  /// Keeps the child visible while overriding its layout dimensions.
  @override
  BuildResult buildWidget(
          MathOptions options, List<BuildResult?> childBuildResults) =>
      BuildResult(
        options: options,
        widget: ResetDimension(
          width: zeroWidth ? 0 : null,
          height: zeroHeight ? 0 : null,
          depth: zeroDepth ? 0 : null,
          horizontalAlignment: horizontalAlignment,
          child: childBuildResults.single!.widget,
        ),
      );

  /// Passes the enclosing style to the visible box.
  @override
  List<MathOptions> computeChildOptions(MathOptions options) => [options];

  /// Exposes the box contents to rendering and selection.
  @override
  List<EquationRowNode> computeChildren() => [base];

  @override
  AtomType get leftType => AtomType.ord;

  @override
  AtomType get rightType => AtomType.ord;

  /// Child style changes are handled by the child result.
  @override
  bool shouldRebuildWidget(MathOptions oldOptions, MathOptions newOptions) =>
      false;

  /// Preserves the box dimensions when replacing its contents.
  @override
  DimensionNode updateChildren(List<EquationRowNode> newChildren) =>
      DimensionNode(
        base: newChildren.single,
        zeroWidth: zeroWidth,
        zeroHeight: zeroHeight,
        zeroDepth: zeroDepth,
        horizontalAlignment: horizontalAlignment,
      );

  /// Serializes the visible contents and dimension overrides.
  @override
  Map<String, Object?> toJson() => super.toJson()
    ..addAll({
      'base': base.toJson(),
      'zeroWidth': zeroWidth,
      'zeroHeight': zeroHeight,
      'zeroDepth': zeroDepth,
      'horizontalAlignment': horizontalAlignment.name,
    });
}
