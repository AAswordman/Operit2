// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/rendering.dart';
import 'package:flutter/services.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../theme/OperitTheme.dart';
import '../interactions/MessagePressShield.dart';
import 'MarkdownInlineSpannable.dart';
import 'MarkdownNodeGrouper.dart';
import 'MarkdownSelectionArea.dart';
import 'StreamMarkdownRenderer.dart';
import 'StreamMarkdownRendererState.dart';

const double tableMinColumnWidth = 80;
const double tableMaxColumnWidth = 320;
const double tableCellHorizontalPadding = 8;
const double tableCellVerticalPadding = 8;
const double tableOuterVerticalPadding = 8;
const double tableCornerRadius = 4;
const double tableBorderWidth = 1;
const double tableGridWidth = 0.5;
const double tableLineHeight = markdownLineHeight;

class EnhancedTableBlock extends StatefulWidget {
  /// Renders a selectable table with fixed copy and horizontal scroll controls.
  const EnhancedTableBlock({
    super.key,
    required this.tableText,
    required this.textColor,
    required this.splitMarkdownContent,
  });

  final String tableText;
  final Color textColor;
  final MarkdownContentSplitter splitMarkdownContent;

  /// Keeps the horizontal scroll position while streaming updates the table.
  @override
  State<EnhancedTableBlock> createState() => _EnhancedTableBlockState();
}

class _EnhancedTableBlockState extends State<EnhancedTableBlock> {
  final _scrollController = ScrollController();
  late var _parsed = _parseTable(widget.tableText);
  final _nodes = <String, Future<List<MarkdownNodeStable>>>{};
  var _cells =
      <(String, TextAlign, TextStyle?, Color), _MarkdownTableCellText>{};
  Timer? _copiedResetTimer;
  bool _copied = false;

  /// Clears copy feedback when the source changes during streaming.
  @override
  void didUpdateWidget(covariant EnhancedTableBlock oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.splitMarkdownContent != widget.splitMarkdownContent) {
      _nodes.clear();
      _cells.clear();
    }
    if (oldWidget.tableText != widget.tableText) {
      _parsed = _parseTable(widget.tableText);
      final retained = _parsed.rows.expand((row) => row).toSet();
      _nodes.removeWhere((text, _) => !retained.contains(text));
      _copiedResetTimer?.cancel();
      _copied = false;
    }
  }

  /// Releases scrolling and feedback resources when the table leaves the tree.
  @override
  void dispose() {
    _copiedResetTimer?.cancel();
    _scrollController.dispose();
    super.dispose();
  }

  /// Copies the complete source, retaining table rows and Markdown formatting.
  Future<void> _copyTable() async {
    final source = widget.tableText;
    await Clipboard.setData(ClipboardData(text: source));
    if (!mounted || widget.tableText != source) return;
    _copiedResetTimer?.cancel();
    setState(() => _copied = true);
    _copiedResetTimer = Timer(const Duration(milliseconds: 1500), () {
      if (mounted) setState(() => _copied = false);
    });
  }

  /// Keeps controls outside the scrolling, selectable cell content.
  @override
  Widget build(BuildContext context) {
    final rows = _parsed.rows;
    final alignments = _parsed.alignments;
    final previous = _cells;
    _cells = {};
    if (rows.isEmpty) {
      return const SizedBox.shrink();
    }
    final theme = Theme.of(context);
    final isDark = theme.brightness == Brightness.dark;
    final transparentSurface =
        OperitTheme.of(
          context,
        ).themePreferenceSnapshot.surfaceStyleFor(ThemeSurfaceRegion.card) !=
        ThemeSurfaceStyle.normal;
    final outline = theme.colorScheme.outline.withValues(
      alpha: transparentSurface ? 0.32 : 0.5,
    );
    final grid = theme.colorScheme.outline.withValues(
      alpha: transparentSurface ? 0.22 : 0.35,
    );
    final headerColor = isDark
        ? theme.colorScheme.onSurface.withValues(
            alpha: transparentSurface ? 0.06 : 0.08,
          )
        : theme.colorScheme.surfaceContainerHighest.withValues(
            alpha: transparentSurface ? 0.12 : 0.3,
          );
    final bodyColor = transparentSurface || isDark
        ? Colors.transparent
        : theme.colorScheme.surface;
    final bodyTextStyle = theme.textTheme.bodySmall
        ?.copyWith(color: widget.textColor)
        .merge(
          MarkdownTypography.of(
            context,
            defaultStyle: const TextStyle(height: tableLineHeight),
          ),
        );
    final headerTextStyle = bodyTextStyle?.copyWith(
      fontWeight: OperitFontWeight.bold,
    );
    final maxColumns = rows.fold<int>(
      0,
      (value, row) => row.length > value ? row.length : value,
    );
    const copyButtonSize = 24.0;
    const copyButtonInset = 4.0;

    /// Shares immutable cell configurations while each element owns its gestures.
    Widget cell(int row, int column) {
      final text = column < rows[row].length ? rows[row][column] : '';
      final align = column < alignments.length
          ? alignments[column]
          : TextAlign.left;
      final style = row == 0 ? headerTextStyle : bodyTextStyle;
      final key = (text, align, style, widget.textColor);
      final content = _cells.putIfAbsent(
        key,
        () =>
            previous[key] ??
            _MarkdownTableCellText(
              text: text,
              textAlign: align,
              style: style,
              textColor: widget.textColor,
              nodes: _nodes.putIfAbsent(
                text,
                () => text.isEmpty
                    ? Future.value(const [])
                    : widget
                          .splitMarkdownContent(text)
                          .then(markdownNodesFromEvents),
              ),
            ),
      );
      if (text.isEmpty) return content;
      // Give RenderTable a single, text-sized cell in row coordinates.
      return Align(
        widthFactor: 1,
        alignment: switch (align) {
          TextAlign.right => Alignment.centerRight,
          TextAlign.center => Alignment.center,
          _ => Alignment.centerLeft,
        },
        child: _TableCellSemantics(
          header: row == 0,
          column: column,
          controller: _scrollController,
          child: content,
        ),
      );
    }

    final table = Table(
      key: ValueKey(maxColumns),
      defaultColumnWidth: const _MarkdownTableColumnWidth(),
      border: TableBorder(
        horizontalInside: BorderSide(color: grid, width: tableGridWidth),
        verticalInside: BorderSide(color: grid, width: tableGridWidth),
      ),
      children: <TableRow>[
        for (var rowIndex = 0; rowIndex < rows.length; rowIndex++)
          TableRow(
            decoration: BoxDecoration(
              color: rowIndex == 0 ? headerColor : bodyColor,
            ),
            children: <Widget>[
              for (var columnIndex = 0; columnIndex < maxColumns; columnIndex++)
                ConstrainedBox(
                  constraints: const BoxConstraints(
                    minWidth: tableMinColumnWidth,
                  ),
                  child: Padding(
                    padding: EdgeInsets.fromLTRB(
                      tableCellHorizontalPadding,
                      tableCellVerticalPadding,
                      // Clear the pinned button when the last header is visible.
                      rowIndex == 0 && columnIndex == maxColumns - 1
                          ? copyButtonSize + copyButtonInset * 2
                          : tableCellHorizontalPadding,
                      tableCellVerticalPadding,
                    ),
                    child: cell(rowIndex, columnIndex),
                  ),
                ),
            ],
          ),
      ],
    );
    final colors = theme.colorScheme;
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: tableOuterVerticalPadding),
      child: Stack(
        children: [
          ClipRRect(
            borderRadius: BorderRadius.circular(tableCornerRadius),
            child: DecoratedBox(
              position: DecorationPosition.foreground,
              decoration: BoxDecoration(
                border: Border.all(color: outline, width: tableBorderWidth),
                borderRadius: BorderRadius.circular(tableCornerRadius),
              ),
              child: Padding(
                padding: const EdgeInsets.all(tableBorderWidth),
                child: ColoredBox(
                  color: bodyColor,
                  child: MessagePressShieldRegion(
                    child: ScrollConfiguration(
                      behavior: ScrollConfiguration.of(
                        context,
                      ).copyWith(scrollbars: false),
                      child: ScrollbarTheme(
                        data: ScrollbarTheme.of(context).copyWith(
                          thumbColor: WidgetStateProperty.resolveWith((states) {
                            final active =
                                states.contains(WidgetState.hovered) ||
                                states.contains(WidgetState.dragged);
                            return colors.onSurfaceVariant.withValues(
                              alpha: active ? .76 : .48,
                            );
                          }),
                          trackColor: WidgetStatePropertyAll(
                            colors.onSurface.withValues(alpha: .07),
                          ),
                          trackBorderColor: const WidgetStatePropertyAll(
                            Colors.transparent,
                          ),
                        ),
                        child: MediaQuery.removePadding(
                          context: context,
                          removeLeft: true,
                          removeTop: true,
                          removeRight: true,
                          removeBottom: true,
                          child: Scrollbar(
                            controller: _scrollController,
                            thumbVisibility: true,
                            trackVisibility: true,
                            interactive: true,
                            thickness: 8,
                            radius: const Radius.circular(4),
                            scrollbarOrientation: ScrollbarOrientation.bottom,
                            child: MarkdownSelectionArea(
                              child: SingleChildScrollView(
                                controller: _scrollController,
                                primary: false,
                                scrollDirection: Axis.horizontal,
                                padding: const EdgeInsets.only(bottom: 14),
                                child: table,
                              ),
                            ),
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ),
          ),
          Positioned(
            top: copyButtonInset,
            right: copyButtonInset,
            child: SelectionContainer.disabled(
              child: MessagePressShieldRegion(
                child: IconButton(
                  onPressed: _copyTable,
                  tooltip: MaterialLocalizations.of(context).copyButtonLabel,
                  icon: Icon(
                    _copied ? Icons.check : Icons.content_copy_rounded,
                  ),
                  iconSize: 14,
                  style: IconButton.styleFrom(
                    fixedSize: const Size.square(copyButtonSize),
                    minimumSize: const Size.square(copyButtonSize),
                    padding: EdgeInsets.zero,
                    tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                    foregroundColor: _copied
                        ? colors.primary
                        : colors.onSurfaceVariant,
                    backgroundColor: colors.surfaceContainerLow,
                    side: BorderSide(color: grid),
                    shape: RoundedRectangleBorder(
                      borderRadius: BorderRadius.circular(6),
                    ),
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

/// Binds the semantic cell to its position, independently of cached text.
class _TableCellSemantics extends SingleChildRenderObjectWidget {
  const _TableCellSemantics({
    required this.header,
    required this.column,
    required this.controller,
    required super.child,
  });

  final bool header;
  final int column;
  final ScrollController controller;

  /// Creates the accessibility boundary for this cell.
  @override
  _RenderTableCellSemantics createRenderObject(BuildContext context) =>
      _RenderTableCellSemantics(this);

  /// Refreshes the row and column when the table changes shape.
  @override
  void updateRenderObject(
    BuildContext context,
    _RenderTableCellSemantics renderObject,
  ) {
    renderObject.cell = this;
    renderObject.markNeedsSemanticsUpdate();
  }
}

class _RenderTableCellSemantics extends RenderProxyBox {
  _RenderTableCellSemantics(this.cell);

  _TableCellSemantics cell;

  /// Preserve touch exploration; only reveal targets outside the table viewport.
  void _reveal() {
    final viewport = RenderAbstractViewport.maybeOf(this);
    if (viewport == null) return;
    final bounds = MatrixUtils.transformRect(
      getTransformTo(viewport),
      paintBounds,
    );
    final visible = viewport.paintBounds;
    // Even a partially visible cell can already be under the user's finger.
    // Recentering it on focus moves the content during touch exploration.
    if (bounds.right > visible.left && bounds.left < visible.right) return;
    cell.controller.position.ensureVisible(
      this,
      alignmentPolicy: bounds.right <= visible.left
          ? ScrollPositionAlignmentPolicy.keepVisibleAtStart
          : ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
    );
  }

  /// Keep header spans together and preserve independent actions in body cells.
  @override
  void describeSemanticsConfiguration(SemanticsConfiguration config) {
    super.describeSemanticsConfiguration(config);
    config
      ..isSemanticBoundary = true
      ..isMergingSemanticsOfDescendants = cell.header
      ..isHeader = cell.header
      ..role = cell.header ? SemanticsRole.columnHeader : SemanticsRole.cell
      ..sortKey = OrdinalSortKey(cell.column.toDouble())
      ..onDidGainAccessibilityFocus = _reveal;
  }

  /// Allow traversal across the horizontal clip, but respect vertical clipping.
  @override
  void assembleSemanticsNode(
    SemanticsNode node,
    SemanticsConfiguration config,
    Iterable<SemanticsNode> children,
  ) {
    final clip = node.parentPaintClipRect;
    if (config.isHidden &&
        clip != null &&
        clip.top < node.rect.bottom &&
        clip.bottom > node.rect.top) {
      config = config.copy()..isHidden = false;
    }
    super.assembleSemanticsNode(node, config, children);
  }
}

/// Keeps prose compact while allowing indivisible formulas to fit their column.
class _MarkdownTableColumnWidth extends IntrinsicColumnWidth {
  const _MarkdownTableColumnWidth();

  /// Reserves the minimum content width even beyond the preferred text width.
  @override
  double maxIntrinsicWidth(Iterable<RenderBox> cells, double containerWidth) {
    return math
        .max(
          super.minIntrinsicWidth(cells, containerWidth),
          math.min(
            tableMaxColumnWidth,
            super.maxIntrinsicWidth(cells, containerWidth),
          ),
        )
        .ceilToDouble();
  }
}

({List<List<String>> rows, List<TextAlign> alignments}) _parseTable(
  String tableText,
) {
  final rows = <List<String>>[];
  var alignments = const <TextAlign>[];
  for (final line in tableText.split('\n')) {
    final trimmed = line.trim();
    if (!trimmed.contains('|')) {
      continue;
    }
    final start = trimmed.startsWith('|') ? 1 : 0;
    final end = trimmed.endsWith('|') ? trimmed.length - 1 : trimmed.length;
    final withoutEdges = trimmed.substring(start, end < start ? start : end);
    final cells = withoutEdges.split('|').map((cell) => cell.trim()).toList();
    if (_isSeparatorRow(cells)) {
      if (alignments.isEmpty) {
        alignments = cells.map(_parseCellAlignment).toList(growable: false);
      }
      continue;
    }
    rows.add(cells);
  }
  return (rows: rows, alignments: alignments);
}

bool _isSeparatorRow(List<String> cells) {
  return cells.isNotEmpty &&
      cells.every((cell) {
        var start = cell.startsWith(':') ? 1 : 0;
        final end = cell.endsWith(':') ? cell.length - 1 : cell.length;
        if (start >= end) return false;
        for (; start < end; start++) {
          if (cell.codeUnitAt(start) != 45) return false;
        }
        return true;
      });
}

class _MarkdownTableCellText extends StatefulWidget {
  const _MarkdownTableCellText({
    required this.text,
    required this.textColor,
    required this.style,
    required this.textAlign,
    required this.nodes,
  });

  final String text;
  final Color textColor;
  final TextStyle? style;
  final TextAlign textAlign;
  final Future<List<MarkdownNodeStable>> nodes;

  @override
  State<_MarkdownTableCellText> createState() => _MarkdownTableCellTextState();
}

class _MarkdownTableCellTextState extends State<_MarkdownTableCellText> {
  final MarkdownLinkGestureOwner _gestures = MarkdownLinkGestureOwner();

  @override
  void dispose() {
    _gestures.dispose();
    super.dispose();
  }

  /// Keeps asynchronous snapshots scoped to the cell source they describe.
  @override
  Widget build(BuildContext context) => FutureBuilder<List<MarkdownNodeStable>>(
    key: ValueKey(widget.text),
    future: widget.nodes,
    builder: (context, snapshot) {
      _gestures.beginFrame();
      try {
        final nodes = snapshot.data;
        return Text.rich(
          nodes == null
              ? TextSpan(text: widget.text)
              : buildMarkdownInlineSpannableFromMarkdownNodes(
                  context: context,
                  children: nodes,
                  textColor: widget.textColor,
                  baseStyle: widget.style,
                  gestures: _gestures,
                  // Table formulas align to the line center and need no dry
                  // alphabetic baseline during intrinsic column measurement.
                  inlineMathAlignment: PlaceholderAlignment.middle,
                ),
          textAlign: widget.textAlign,
          style: widget.style,
          strutStyle: StrutStyle.fromTextStyle(
            widget.style ?? const TextStyle(),
          ),
        );
      } finally {
        _gestures.endFrame();
      }
    },
  );
}

TextAlign _parseCellAlignment(String separatorCell) {
  final startsWithColon = separatorCell.startsWith(':');
  final endsWithColon = separatorCell.endsWith(':');
  if (startsWithColon && endsWithColon) {
    return TextAlign.center;
  }
  if (endsWithColon) {
    return TextAlign.right;
  }
  return TextAlign.left;
}
