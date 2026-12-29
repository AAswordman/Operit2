// ignore_for_file: file_names

part of 'StreamMarkdownRenderer.dart';

class CanvasMarkdownNodeRenderer extends StatelessWidget {
  const CanvasMarkdownNodeRenderer({
    super.key,
    required this.nodeKey,
    required this.node,
    required this.textColor,
    required this.backgroundColor,
    required this.isLastNode,
    required this.splitMarkdownContent,
    this.onLinkClick,
    this.nestedMarkdownEventStream,
    this.animateInitialText = true,
  });

  final String nodeKey;
  final MarkdownNodeStable node;
  final bool animateInitialText;
  final Color textColor;
  final Color backgroundColor;
  final bool isLastNode;
  final MarkdownContentSplitter splitMarkdownContent;
  final void Function(String url)? onLinkClick;
  final Stream<Object>? nestedMarkdownEventStream;

  /// Builds one stable Markdown node without repainting preceding nodes.
  @override
  Widget build(BuildContext context) {
    return _MarkdownText(
      nodeKey: nodeKey,
      text: node.content,
      textColor: textColor,
      backgroundColor: backgroundColor,
      isStreaming: node.isStreaming,
      animateInitialText: animateInitialText,
      isLastNode: isLastNode,
      nodeType: node.type,
      children: node.children,
      headerLevel: node.headerLevel,
      sourcePrefix: node.sourcePrefix,
      nestedMarkdownEventStream: nestedMarkdownEventStream,
      onLinkClick: onLinkClick,
      splitMarkdownContent: splitMarkdownContent,
    );
  }
}

class _ParsedCodeBlock {
  const _ParsedCodeBlock({required this.code, required this.language});

  final String code;
  final String language;
}

/// Reads the two fence lines without splitting and rejoining the whole body.
_ParsedCodeBlock _parseCodeBlock(String text) {
  final source = text.replaceAll('\r\n', '\n');
  final newline = source.indexOf('\n');
  final first = newline < 0 ? source : source.substring(0, newline);
  final opening = RegExp(r'^( {0,3})(`{3,}|~{3,})(.*)$').firstMatch(first);
  if (opening == null ||
      (opening[2]!.startsWith('`') && opening[3]!.contains('`'))) {
    return _ParsedCodeBlock(code: source, language: '');
  }
  final indent = opening.group(1)!.length;
  final fenceLength = opening.group(2)!.length;
  final start = newline < 0 ? source.length : newline + 1;
  var end = source.length;
  final lastEnd = source.endsWith('\n') ? end - 1 : end;
  if (lastEnd > start) {
    final separator = source.lastIndexOf('\n', lastEnd - 1);
    final closing = RegExp(
      r'^ {0,3}(`{3,}|~{3,})[ \t\r]*$',
    ).firstMatch(source.substring(separator + 1, lastEnd));
    if (closing != null &&
        closing[1]![0] == opening[2]![0] &&
        closing.group(1)!.length >= fenceLength) {
      end = separator < start ? start : separator;
    }
  }
  final body = source.substring(start, end);
  return _ParsedCodeBlock(
    code: indent == 0
        ? body
        : body
              .split('\n')
              .map((line) {
                var removed = 0;
                while (removed < indent &&
                    removed < line.length &&
                    line[removed] == ' ') {
                  removed++;
                }
                return line.substring(removed);
              })
              .join('\n'),
    language: opening.group(3)!.trim(),
  );
}

class _MarkdownText extends StatefulWidget {
  const _MarkdownText({
    required this.nodeKey,
    required this.text,
    required this.textColor,
    required this.backgroundColor,
    required this.isStreaming,
    required this.animateInitialText,
    required this.isLastNode,
    required this.nodeType,
    required this.children,
    required this.headerLevel,
    required this.sourcePrefix,
    required this.splitMarkdownContent,
    this.onLinkClick,
    this.nestedMarkdownEventStream,
  });

  final String nodeKey;
  final String text;
  final Color textColor;
  final Color backgroundColor;
  final bool isStreaming;
  final bool animateInitialText;
  final bool isLastNode;
  final MarkdownNodeType nodeType;
  final List<MarkdownNodeStable> children;
  final int? headerLevel;
  final String sourcePrefix;
  final MarkdownContentSplitter splitMarkdownContent;
  final void Function(String url)? onLinkClick;
  final Stream<Object>? nestedMarkdownEventStream;

  @override
  State<_MarkdownText> createState() => _MarkdownTextState();
}

class _MarkdownTextState extends State<_MarkdownText>
    with SingleTickerProviderStateMixin {
  AnimationController? _controller;
  Animation<double>? _revealAnimation;
  int _targetLength = 0;

  bool get _enableTypewriter =>
      widget.isStreaming &&
      !widget.nodeKey.startsWith('static-node-') &&
      widget.isLastNode &&
      (widget.text.isNotEmpty || widget.children.isNotEmpty) &&
      _canTypewriteNode(widget.nodeType);

  /// Starts reveal work only for a node that is actively being typed.
  @override
  void initState() {
    super.initState();
    _syncReveal(null);
  }

  /// Releases completed nodes from reveal work and animates live revisions.
  @override
  void didUpdateWidget(covariant _MarkdownText oldWidget) {
    super.didUpdateWidget(oldWidget);
    _syncReveal(oldWidget);
  }

  /// Counts visible characters only when a node needs a reveal animation.
  void _syncReveal(_MarkdownText? oldWidget) {
    if (!_enableTypewriter) {
      _controller?.stop();
      _revealAnimation = null;
      return;
    }
    final previousAnimation = _revealAnimation;
    final targetLength = _visibleLength(
      previousAnimation == null ? null : oldWidget,
    );
    final previousValue = previousAnimation != null
        ? previousAnimation.value
        : oldWidget == null
        ? 0.0
        : _markdownVisibleLength(oldWidget.text, oldWidget.children).toDouble();
    // Restored text keeps its cursor at the end until the next live delta.
    if (oldWidget == null && !widget.animateInitialText ||
        targetLength < previousValue) {
      _controller?.stop();
      _targetLength = targetLength;
      _revealAnimation = AlwaysStoppedAnimation<double>(
        targetLength.toDouble(),
      );
      return;
    }
    if (previousAnimation != null && targetLength == _targetLength) {
      return;
    }
    _targetLength = targetLength;
    _animateRevealTo(targetLength, previousValue);
  }

  /// Returns the single text run whose graphemes determine the entire reveal.
  String? _singleRun(_MarkdownText node) {
    if (node.children.isEmpty) return node.text;
    if (node.children.length != 1) return null;
    final child = node.children.single;
    return child.children.isEmpty &&
            child.type != MarkdownNodeType.inlineLatex &&
            child.type != MarkdownNodeType.footnoteReference
        ? child.content
        : null;
  }

  /// Counts only the changed suffix, including the cluster across the join.
  int _visibleLength(_MarkdownText? previous) {
    final before = previous == null ? null : _singleRun(previous);
    final after = _singleRun(widget);
    if (before != null &&
        before.isNotEmpty &&
        after != null &&
        after.startsWith(before)) {
      if (after.length == before.length) return _targetLength;
      final start = before.length - before.characters.last.length;
      return _targetLength - 1 + after.substring(start).characters.length;
    }
    return _markdownVisibleLength(widget.text, widget.children);
  }

  /// Allocates an animation controller only after typing actually starts.
  void _animateRevealTo(int targetLength, double previousValue) {
    final controller = _controller ??= AnimationController(
      vsync: this,
      duration: markdownStreamRenderInterval,
    );
    final current = previousValue.clamp(0, targetLength).toDouble();
    _revealAnimation = Tween<double>(
      begin: current,
      end: targetLength.toDouble(),
    ).animate(controller);
    controller.forward(from: 0);
  }

  /// Disposes the controller when this node has owned a live animation.
  @override
  void dispose() {
    _controller?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final reveal = _RevealSegment(animation: _revealAnimation);
    if (widget.nodeType == MarkdownNodeType.plainText &&
        widget.text.trim().isEmpty &&
        !widget.children.any(_hasMarkdownNodeContent)) {
      return const SizedBox.shrink();
    }
    switch (widget.nodeType) {
      case MarkdownNodeType.codeBlock:
        final parsed = _parseCodeBlock(widget.text);
        if (parsed.language.toLowerCase() == 'operit-card') {
          final card = markdownDataCard(parsed.code);
          if (card != null) return card;
        }
        return EnhancedCodeBlock(code: parsed.code, language: parsed.language);
      case MarkdownNodeType.table:
        return EnhancedTableBlock(
          tableText: widget.text,
          textColor: widget.textColor,
          splitMarkdownContent: widget.splitMarkdownContent,
        );
      case MarkdownNodeType.blockQuote:
        return MarkdownBlockQuote(
          child: StreamMarkdownRenderer(
            content: widget.text,
            isStreaming: widget.isStreaming,
            contentStream: widget.nestedMarkdownEventStream,
            rendererId: '${widget.nodeKey}-quote',
            textColor: widget.textColor,
            backgroundColor: widget.backgroundColor,
            selectionRoot: false,
            splitMarkdownContent: widget.splitMarkdownContent,
            onLinkClick: widget.onLinkClick,
          ),
        );
      case MarkdownNodeType.horizontalRule:
        return const MarkdownHorizontalRule();
      case MarkdownNodeType.xmlBlock:
        throw StateError('XML block must be rendered by CustomXmlRenderer');
      case MarkdownNodeType.image:
        return MarkdownImageRenderer(
          imageMarkdown: widget.text.trim(),
          textColor: widget.textColor,
          onOpenLink: widget.onLinkClick,
        );
      case MarkdownNodeType.blockLatex:
        return MarkdownLatexBlock(
          content: widget.text,
          textColor: widget.textColor,
        );
      case MarkdownNodeType.htmlBreak:
        return const SizedBox(height: _markdownParagraphBreakHeight);
      case MarkdownNodeType.header:
        return _MarkdownHeading(
          textKey: '${widget.nodeKey}-text-0',
          text: widget.text,
          color: widget.textColor,
          reveal: reveal,
          children: widget.children,
          headerLevel: widget.headerLevel ?? 1,
          isLastNode: widget.isLastNode,
          onLinkClick: widget.onLinkClick,
        );
      case MarkdownNodeType.footnoteDefinition:
      case MarkdownNodeType.orderedList:
      case MarkdownNodeType.unorderedList:
        return _MarkdownLine(
          textKey: '${widget.nodeKey}-text-0',
          text: widget.text,
          color: widget.textColor,
          reveal: reveal,
          children: widget.children,
          listType: widget.nodeType,
          sourcePrefix: widget.nodeType == MarkdownNodeType.footnoteDefinition
              ? '[${widget.sourcePrefix}]'
              : widget.sourcePrefix,
          isLastNode: widget.isLastNode,
          onLinkClick: widget.onLinkClick,
        );
      default:
        return _MarkdownParagraph(
          textKey: '${widget.nodeKey}-text-0',
          text: widget.text,
          color: widget.textColor,
          reveal: reveal,
          children: widget.children,
          isLastNode: widget.isLastNode,
          onLinkClick: widget.onLinkClick,
        );
    }
  }
}

class _MarkdownLine extends StatelessWidget {
  const _MarkdownLine({
    required this.textKey,
    required this.text,
    required this.color,
    required this.reveal,
    required this.listType,
    required this.sourcePrefix,
    this.children = const [],
    this.isLastNode = false,
    this.onLinkClick,
  });
  final String textKey;
  final String text;
  final Color color;
  final _RevealSegment reveal;
  final MarkdownNodeType listType;
  final String sourcePrefix;
  final List<MarkdownNodeStable> children;
  final bool isLastNode;
  final void Function(String url)? onLinkClick;

  static final _task = RegExp(r'^\[([ xX])\](?:[ \t]+|$)');

  @override
  Widget build(BuildContext context) {
    final style = Theme.of(context).textTheme.bodyMedium
        ?.copyWith(color: color)
        .merge(MarkdownTypography.of(context));
    var indent = 0.0;
    for (final char in sourcePrefix.codeUnits) {
      if (char == 0x20) {
        indent += 8;
      } else if (char == 0x09) {
        indent += 32;
      } else {
        break;
      }
    }
    // Only the leading plain span may contain a task marker. Keep the
    // remaining inline nodes intact, including links and nested emphasis.
    final first = children.firstOrNull;
    final marker =
        listType == MarkdownNodeType.footnoteDefinition ||
            (first != null && first.type != MarkdownNodeType.plainText)
        ? null
        : _task.firstMatch(first?.content ?? text);
    final checked = marker == null ? null : marker[1] != ' ';
    final body = marker == null || first == null
        ? children
        : [
            if (marker.end < first.content.length)
              MarkdownNodeStable(
                type: first.type,
                stableKey: first.stableKey,
                content: first.content.substring(marker.end),
                isStreaming: first.isStreaming,
              ),
            ...children.skip(1),
          ];
    return Semantics(
      container: true,
      checked: checked,
      child: Padding(
        padding: EdgeInsets.only(
          left: indent,
          bottom: isLastNode ? 0 : _markdownListItemBottomPadding,
        ),
        child: Row(
          crossAxisAlignment: CrossAxisAlignment.start,
          children: [
            if (listType == MarkdownNodeType.unorderedList && checked == null)
              Padding(
                padding: const EdgeInsets.only(top: 8, right: 8),
                child: Container(
                  width: 4,
                  height: 4,
                  decoration: BoxDecoration(
                    color: color.withValues(alpha: .7),
                    shape: BoxShape.circle,
                  ),
                ),
              )
            else if (listType != MarkdownNodeType.unorderedList)
              Padding(
                padding: const EdgeInsets.only(right: 4),
                child: Text(
                  sourcePrefix.trim(),
                  style: style,
                  textHeightBehavior: _markdownTextHeightBehavior,
                ),
              ),
            if (checked != null)
              Padding(
                padding: const EdgeInsetsDirectional.only(top: 2, end: 6),
                child: Icon(
                  checked
                      ? Icons.check_box_outlined
                      : Icons.check_box_outline_blank,
                  size: 18,
                  color: checked
                      ? Theme.of(context).colorScheme.primary
                      : color,
                ),
              ),
            Expanded(
              child: _MarkdownRichText(
                key: ValueKey<String>('$textKey-body'),
                text: marker != null && body.isEmpty
                    ? (first?.content ?? text).substring(marker.end)
                    : text,
                color: color,
                animation: reveal.animation,
                children: body,
                onLinkClick: onLinkClick,
                style: style,
                semanticContainer: false,
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _MarkdownHeading extends StatelessWidget {
  const _MarkdownHeading({
    required this.textKey,
    required this.text,
    required this.color,
    required this.reveal,
    this.children = const <MarkdownNodeStable>[],
    this.headerLevel,
    this.isLastNode = false,
    this.onLinkClick,
  });

  final String textKey;
  final String text;
  final Color color;
  final _RevealSegment reveal;
  final List<MarkdownNodeStable> children;
  final int? headerLevel;
  final bool isLastNode;
  final void Function(String url)? onLinkClick;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final effectiveLevel = headerLevel ?? 1;
    final style = _markdownHeaderStyle(theme, effectiveLevel)
        ?.copyWith(color: color, fontWeight: OperitFontWeight.bold)
        .merge(MarkdownTypography.of(context));
    final topPadding = _markdownHeaderTopPadding(effectiveLevel);
    final bottomPadding = isLastNode
        ? 0.0
        : _markdownHeaderBottomPadding(effectiveLevel);

    return Padding(
      padding: EdgeInsets.only(top: topPadding, bottom: bottomPadding),
      child: Semantics(
        container: true,
        header: true,
        child: _MarkdownRichText(
          key: ValueKey<String>(textKey),
          text: text,
          color: color,
          animation: reveal.animation,
          children: children,
          onLinkClick: onLinkClick,
          style: style,
          semanticContainer: false,
        ),
      ),
    );
  }
}

TextStyle? _markdownHeaderStyle(ThemeData theme, int level) {
  return switch (level) {
    1 => theme.textTheme.headlineSmall?.copyWith(fontSize: 24),
    2 => theme.textTheme.titleLarge?.copyWith(fontSize: 21),
    3 => theme.textTheme.titleMedium?.copyWith(fontSize: 18),
    4 => theme.textTheme.titleMedium,
    5 => theme.textTheme.titleSmall,
    _ => theme.textTheme.bodyMedium,
  };
}

double _markdownHeaderTopPadding(int level) {
  return switch (level) {
    1 => 20,
    2 => 16,
    3 => 12,
    _ => 6,
  };
}

double _markdownHeaderBottomPadding(int level) {
  return switch (level) {
    1 || 2 => 8,
    _ => 5,
  };
}

class _MarkdownParagraph extends StatelessWidget {
  const _MarkdownParagraph({
    required this.textKey,
    required this.text,
    required this.color,
    required this.reveal,
    this.children = const <MarkdownNodeStable>[],
    this.isLastNode = false,
    this.onLinkClick,
  });

  final String textKey;
  final String text;
  final Color color;
  final _RevealSegment reveal;
  final List<MarkdownNodeStable> children;
  final bool isLastNode;
  final void Function(String url)? onLinkClick;

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    return Padding(
      padding: EdgeInsets.only(
        bottom: isLastNode ? 0 : _markdownParagraphBottomPadding,
      ),
      child: _MarkdownRichText(
        key: ValueKey<String>(textKey),
        text: text,
        color: color,
        animation: reveal.animation,
        children: children,
        onLinkClick: onLinkClick,
        style: theme.textTheme.bodyMedium
            ?.copyWith(color: color)
            .merge(MarkdownTypography.of(context)),
        splitParagraphs: true,
      ),
    );
  }
}

class _MarkdownRichText extends StatefulWidget {
  const _MarkdownRichText({
    super.key,
    required this.text,
    required this.color,
    required this.style,
    required this.animation,
    this.children = const <MarkdownNodeStable>[],
    this.onLinkClick,
    this.splitParagraphs = false,
    this.semanticContainer = true,
  });

  final String text;
  final Color color;
  final TextStyle? style;
  final bool splitParagraphs;
  final bool semanticContainer;
  final Animation<double>? animation;
  final List<MarkdownNodeStable> children;
  final void Function(String url)? onLinkClick;

  @override
  State<_MarkdownRichText> createState() => _MarkdownRichTextState();
}

class _MarkdownRichTextState extends State<_MarkdownRichText> {
  final MarkdownLinkGestureOwner _gestures = MarkdownLinkGestureOwner();

  // Keep interactive spans mounted as the reveal wrapper is removed.
  final Map<int, GlobalKey> _liveLinkKeys = <int, GlobalKey>{};

  InlineSpan? _span;
  List<_MarkdownTextParagraph> _paragraphs = const [];
  bool? _spanDialogsEnabled;
  bool? _spanSplitParagraphs;
  bool? _spanTracksReveal;
  List<MarkdownNodeStable>? _spanNodes;
  String? _spanText;
  TextStyle? _spanStyle;
  Color? _spanColor;
  ThemeData? _spanTheme;
  void Function(String)? _spanOnLinkClick;

  @override
  void dispose() {
    _gestures.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final dialogsEnabled = MarkdownDialogScope.enabledOf(context);
    if (_span == null ||
        _spanDialogsEnabled != dialogsEnabled ||
        !identical(_spanNodes, widget.children) ||
        _spanText != widget.text ||
        _spanStyle != widget.style ||
        _spanColor != widget.color ||
        _spanTheme != theme ||
        _spanOnLinkClick != widget.onLinkClick ||
        _spanSplitParagraphs != widget.splitParagraphs ||
        _spanTracksReveal != (widget.animation != null)) {
      _gestures.beginFrame();
      try {
        _span = widget.children.isEmpty
            ? TextSpan(text: widget.text, style: widget.style)
            : buildMarkdownInlineSpannableFromMarkdownNodes(
                context: context,
                children: widget.children,
                textColor: widget.color,
                baseStyle: widget.style,
                onLinkClick: widget.onLinkClick,
                gestures: _gestures,
              );
        _paragraphs = _markdownTextParagraphs(
          _span!,
          splitParagraphs: widget.splitParagraphs,
          trackRevealOffsets: widget.animation != null,
        );
        _spanDialogsEnabled = dialogsEnabled;
        _spanSplitParagraphs = widget.splitParagraphs;
        _spanTracksReveal = widget.animation != null;
        _spanNodes = widget.children;
        _spanText = widget.text;
        _spanStyle = widget.style;
        _spanColor = widget.color;
        _spanTheme = theme;
        _spanOnLinkClick = widget.onLinkClick;
      } finally {
        _gestures.endFrame();
      }
    }
    _liveLinkKeys.removeWhere((index, _) => index >= _paragraphs.length);
    if (_paragraphs.isEmpty) return const SizedBox.shrink();
    // Smaller inline code must not shrink lines below the block's line height.
    // Leave forceStrutHeight disabled so larger glyphs and math can still fit.
    final strutStyle = StrutStyle.fromTextStyle(
      widget.style ?? theme.textTheme.bodyMedium ?? const TextStyle(),
    );
    final pressShield = MessagePressShield.maybeOf(context);

    /// Wraps interactive spans so message dragging does not steal link taps.
    Widget wrapWithInteractiveShield(
      Widget child,
      double maxWidth,
      InlineSpan revealSpan,
    ) {
      if (pressShield == null || !_containsInteractiveSpan(revealSpan)) {
        return child;
      }
      return Listener(
        behavior: HitTestBehavior.translucent,
        onPointerDown: (event) {
          final painter = TextPainter(
            text: revealSpan,
            textDirection: Directionality.of(context),
            textScaler: MediaQuery.textScalerOf(context),
            textHeightBehavior: _markdownTextHeightBehavior,
            strutStyle: strutStyle,
          )..layout(maxWidth: maxWidth);
          try {
            if (_isInteractiveSpanHit(
              span: revealSpan,
              painter: painter,
              position: event.localPosition,
            )) {
              pressShield.shieldPointer(event.pointer);
            }
          } finally {
            painter.dispose();
          }
        },
        onPointerUp: (event) => pressShield.unshieldPointer(event.pointer),
        onPointerCancel: (event) => pressShield.unshieldPointer(event.pointer),
        child: child,
      );
    }

    /// Builds completed paragraphs directly and wraps only live text in reveal.
    Widget buildParagraphContent(int index) {
      final paragraph = _paragraphs[index];
      final nextOffset = index + 1 < _paragraphs.length
          ? _paragraphs[index + 1].revealOffset
          : null;
      final animation =
          nextOffset != null && (widget.animation?.value ?? 0) >= nextOffset
          ? null
          : widget.animation;
      if (animation != null && _containsInteractiveSpan(paragraph.span)) {
        _liveLinkKeys.putIfAbsent(index, () => GlobalKey());
      }
      final text = Text.rich(
        paragraph.span,
        key: _liveLinkKeys[index],
        style: widget.style,
        textHeightBehavior: _markdownTextHeightBehavior,
        strutStyle: strutStyle,
      );
      if (animation == null &&
          (pressShield == null || !_containsInteractiveSpan(paragraph.span))) {
        return text;
      }
      return LayoutBuilder(
        builder: (context, constraints) {
          final shielded = wrapWithInteractiveShield(
            text,
            constraints.maxWidth,
            paragraph.span,
          );
          if (animation == null) return shielded;
          return MarkdownTextReveal(
            animation: animation,
            text: paragraph.span.toPlainText(includeSemanticsLabels: false),
            revealOffset: paragraph.revealOffset,
            nextRevealOffset: nextOffset,
            showCursor: true,
            paragraph: shielded,
            cursor: const StreamingCursor(blink: false),
          );
        },
      );
    }

    /// Keeps the paragraph semantics mounted across reveal and static layouts.
    Widget buildParagraph(int index) => Semantics(
      container: widget.semanticContainer,
      child: buildParagraphContent(index),
    );

    if (!widget.splitParagraphs) return buildParagraph(0);
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        for (
          var start = 0;
          start < _paragraphs.length;
          start += _markdownParagraphGroupSize
        )
          _buildParagraphGroup(
            start: start,
            end: (start + _markdownParagraphGroupSize).clamp(
              start,
              _paragraphs.length,
            ),
            paragraphBuilder: buildParagraph,
          ),
      ],
    );
  }
}

const int _markdownParagraphGroupSize = 32;

/// Bounds each paragraph merge group without changing text or selection ownership.
Widget _buildParagraphGroup({
  required int start,
  required int end,
  required Widget Function(int index) paragraphBuilder,
}) {
  final children = <Widget>[];
  for (var index = start; index < end; index++) {
    if (index > 0) {
      children.add(const SizedBox(height: _markdownParagraphBreakHeight));
    }
    children.add(paragraphBuilder(index));
  }
  // A single unbounded merge group makes Flutter compare every paragraph's
  // semantic configuration with every sibling. Explicit child nodes keep
  // reading order and link actions while avoiding that quadratic merge pass.
  return Semantics(
    container: true,
    explicitChildNodes: true,
    child: Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: children,
    ),
  );
}

// Preserve leading at block boundaries as well as between wrapped lines.
// Otherwise adjacent paragraphs, headings and list items lose their line spacing.
const _markdownTextHeightBehavior = TextHeightBehavior();

class _MarkdownTextParagraph {
  const _MarkdownTextParagraph(this.span, this.revealOffset);

  final InlineSpan span;
  final int revealOffset;
}

/// Trims block boundary newlines and replaces internal blank lines with gaps.
/// Slice the existing span tree so emphasis, links, and inline math survive.
List<_MarkdownTextParagraph> _markdownTextParagraphs(
  InlineSpan span, {
  required bool splitParagraphs,
  required bool trackRevealOffsets,
}) {
  final text = span.toPlainText(includeSemanticsLabels: false);
  final start = text.length - text.trimLeft().length;
  final end = text.trimRight().length;
  if (start >= end) return const [];
  MarkdownSpanRangeIndex? ranges;
  final paragraphs = <_MarkdownTextParagraph>[];
  var previousEnd = 0;
  var revealOffset = 0;

  /// Slices a paragraph and tracks grapheme offsets only for live text.
  void append(int from, int to) {
    if (from >= to) return;
    if (trackRevealOffsets) {
      revealOffset += text.substring(previousEnd, from).characters.length;
    }
    paragraphs.add(
      _MarkdownTextParagraph(
        from == 0 && to == text.length
            ? span
            : (ranges ??= MarkdownSpanRangeIndex(span)).slice(from, to),
        revealOffset,
      ),
    );
    if (trackRevealOffsets && to < end) {
      revealOffset += text.substring(from, to).characters.length;
    }
    previousEnd = to;
  }

  var paragraphStart = start;
  if (splitParagraphs) {
    for (final separator in RegExp(
      r'\r?\n[ \t\r]*\n(?:[ \t\r]*\n)*',
    ).allMatches(text.substring(start, end))) {
      append(paragraphStart, start + separator.start);
      paragraphStart = start + separator.end;
    }
  }
  append(paragraphStart, end);
  return paragraphs;
}

class _RevealSegment {
  /// Carries a reveal animation exclusively for actively typed text.
  const _RevealSegment({required this.animation});

  final Animation<double>? animation;
}

/// Reports whether a span tree has an active gesture recognizer.
bool _containsInteractiveSpan(InlineSpan span) {
  if (span is TextSpan) {
    if (span.recognizer != null) {
      return true;
    }
    final children = span.children;
    if (children == null) {
      return false;
    }
    return children.any(_containsInteractiveSpan);
  }
  if (span is WidgetSpan) {
    return false;
  }
  return false;
}

/// Reports whether a pointer position lands on an interactive text span.
bool _isInteractiveSpanHit({
  required InlineSpan span,
  required TextPainter painter,
  required Offset position,
}) {
  final ui.GlyphInfo? glyph = painter.getClosestGlyphForOffset(position);
  if (glyph == null || !glyph.graphemeClusterLayoutBounds.contains(position)) {
    return false;
  }
  final hitSpan = span.getSpanForPosition(
    TextPosition(offset: glyph.graphemeClusterCodeUnitRange.start),
  );
  return hitSpan is TextSpan && hitSpan.recognizer != null;
}

class StreamingCursor extends StatefulWidget {
  const StreamingCursor({super.key, this.blink = true});

  final bool blink;

  @override
  State<StreamingCursor> createState() => _StreamingCursorState();
}

class _StreamingCursorState extends State<StreamingCursor>
    with SingleTickerProviderStateMixin {
  AnimationController? _controller;

  @override
  void initState() {
    super.initState();
    if (widget.blink) {
      _controller = AnimationController(
        vsync: this,
        duration: const Duration(milliseconds: 900),
      )..repeat(reverse: true);
    }
  }

  @override
  void dispose() {
    _controller?.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final color = Theme.of(context).colorScheme.primary;
    return Align(
      alignment: Alignment.centerLeft,
      widthFactor: 1,
      heightFactor: 1,
      child: FadeTransition(
        opacity: _controller == null
            ? const AlwaysStoppedAnimation<double>(0.85)
            : Tween<double>(begin: 0.25, end: 0.85).animate(_controller!),
        child: SizedBox(
          width: 7,
          height: 16,
          child: DecoratedBox(
            decoration: BoxDecoration(
              color: color,
              borderRadius: BorderRadius.circular(2),
            ),
          ),
        ),
      ),
    );
  }
}

class MarkdownHorizontalRule extends StatelessWidget {
  const MarkdownHorizontalRule({super.key});

  @override
  Widget build(BuildContext context) {
    return Divider(
      height: 5,
      thickness: 1,
      color: Theme.of(context).colorScheme.outline.withValues(alpha: 0.5),
    );
  }
}
