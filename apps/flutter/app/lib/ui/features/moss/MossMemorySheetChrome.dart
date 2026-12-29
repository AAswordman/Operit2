// ignore_for_file: file_names
part of 'MossMemoryPage.dart';

const _subtle = Color(0xffadc3da);
const _fineLine = Color(0x1ccce3ff);
const _frost = Color(0xffedf5ff);
const _coral = Color(0xffffbbb3);

/// Blur the barrier, leaving the content and its text at native resolution.
class _MemoryRoute<T> extends PopupRoute<T> {
  _MemoryRoute(this.child, this.barrierLabel, this.secondary, this.reduced)
    : super(
        filter: ui.ImageFilter.blur(
          sigmaX: secondary ? 4 : 7,
          sigmaY: secondary ? 4 : 7,
        ),
        traversalEdgeBehavior: TraversalEdgeBehavior.closedLoop,
      );

  final Widget child;
  final bool secondary, reduced;
  @override
  final String barrierLabel;
  @override
  bool get barrierDismissible => secondary;
  @override
  Color get barrierColor =>
      secondary ? const Color(0xb3020b19) : const Color(0xa8020a16);
  @override
  Duration get transitionDuration =>
      reduced ? Duration.zero : const Duration(milliseconds: 240);

  @override
  Widget buildPage(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
  ) {
    final theme = Theme.of(context);
    const scheme = ColorScheme.dark(
      primary: MemoryInk.brass,
      surface: Color(0xff12273c),
      onSurface: _frost,
    );
    return Theme(
      data: theme.copyWith(
        colorScheme: scheme,
        textTheme: theme.textTheme.apply(
          bodyColor: _frost,
          displayColor: _frost,
        ),
      ),
      child: Material(
        type: MaterialType.transparency,
        child: AnimatedPadding(
          duration: reduced ? Duration.zero : const Duration(milliseconds: 150),
          curve: Curves.easeOut,
          padding: MediaQuery.viewInsetsOf(context),
          child: MediaQuery.removeViewInsets(
            context: context,
            removeBottom: true,
            child: SafeArea(bottom: secondary, child: child),
          ),
        ),
      ),
    );
  }

  @override
  Widget buildTransitions(
    BuildContext context,
    Animation<double> animation,
    Animation<double> secondaryAnimation,
    Widget child,
  ) {
    final ease = animation.drive(CurveTween(curve: Curves.easeOutCubic));
    return FadeTransition(
      opacity: ease,
      child: SlideTransition(
        position: Tween(
          begin: Offset(
            0,
            !secondary && MediaQuery.sizeOf(context).width <= 480 ? .095 : .02,
          ),
          end: Offset.zero,
        ).animate(ease),
        child: child,
      ),
    );
  }
}

Future<T?> _presentMemory<T>(
  BuildContext context, {
  required Widget child,
  bool secondary = false,
}) {
  FocusScope.of(context).unfocus();
  return Navigator.of(context, rootNavigator: true).push<T>(
    _MemoryRoute<T>(
      child,
      MaterialLocalizations.of(context).modalBarrierDismissLabel,
      secondary,
      MediaQuery.disableAnimationsOf(context),
    ),
  );
}

class _SheetAction extends StatelessWidget {
  const _SheetAction(
    this.label,
    this.tap, {
    super.key,
    this.icon,
    this.gold = false,
    this.danger = false,
    this.compact = false,
    this.selected = false,
    this.expand = false,
  });
  final String label;
  final VoidCallback? tap;
  final IconData? icon;
  final bool gold, danger, compact, selected, expand;
  @override
  Widget build(BuildContext context) {
    final fg = gold
        ? MemoryInk.shadow
        : danger
        ? _coral
        : selected
        ? MemoryInk.brass
        : _frost;
    return MossPress(
      onTap: tap,
      child: Center(
        widthFactor: 1,
        heightFactor: 1,
        child: Opacity(
          opacity: tap == null ? .48 : 1,
          child: Container(
            width: expand ? double.infinity : null,
            constraints: BoxConstraints(
              minHeight: compact ? 34 : 42,
              minWidth: gold && !compact ? 110 : 0,
            ),
            padding: EdgeInsets.symmetric(
              horizontal: compact ? 9 : 16,
              vertical: 7,
            ),
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(32),
              border: Border.all(
                color: gold
                    ? const Color(0x6cfff7dc)
                    : fg.withValues(alpha: .18),
              ),
              gradient: LinearGradient(
                begin: Alignment.topLeft,
                end: Alignment.bottomRight,
                colors: gold
                    ? const [Color(0xffffebbf), Color(0xffefc37c)]
                    : [fg.withValues(alpha: .075), fg.withValues(alpha: .026)],
              ),
              boxShadow: gold
                  ? const [
                      BoxShadow(
                        color: Color(0x22efc277),
                        blurRadius: 18,
                        offset: Offset(0, 5),
                      ),
                    ]
                  : null,
            ),
            child: Row(
              mainAxisSize: MainAxisSize.min,
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                if (icon != null) ...[
                  Icon(icon, color: fg, size: compact ? 15 : 17),
                  const SizedBox(width: 6),
                ],
                Flexible(
                  child: Text(
                    label,
                    textAlign: TextAlign.center,
                    style: TextStyle(
                      color: fg,
                      fontWeight: FontWeight.w500,
                      fontSize: compact
                          ? 12
                          : gold
                          ? 14
                          : 13,
                      height: 1.32,
                    ),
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

class _SheetBlock extends StatelessWidget {
  const _SheetBlock(this.children);
  final List<Widget> children;
  @override
  Widget build(BuildContext context) => DecoratedBox(
    decoration: BoxDecoration(
      color: const Color(0x58071728),
      borderRadius: BorderRadius.circular(19),
      border: Border.all(color: _fineLine),
    ),
    child: Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final (index, child) in children.indexed) ...[
          if (index > 0)
            const Padding(
              padding: EdgeInsets.symmetric(horizontal: 15),
              child: ColoredBox(color: _fineLine, child: SizedBox(height: 1)),
            ),
          child,
        ],
      ],
    ),
  );
}

class _SheetRow extends StatelessWidget {
  const _SheetRow(
    this.icon,
    this.title,
    this.accent, {
    super.key,
    this.value,
    this.tap,
    this.toggled,
  });
  final IconData icon;
  final String title;
  final String? value;
  final Color accent;
  final VoidCallback? tap;
  final bool? toggled;
  @override
  Widget build(BuildContext context) {
    final trailing = value;
    final content = Container(
      padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
      constraints: const BoxConstraints(minHeight: 47),
      child: Row(
        children: [
          Icon(icon, color: accent, size: 17),
          const SizedBox(width: 9),
          Expanded(
            child: Text(
              title,
              style: const TextStyle(
                fontSize: 13.5,
                color: Color(0xffc5d6e8),
                height: 1.4,
              ),
            ),
          ),
          if (trailing != null) ...[
            const SizedBox(width: 6),
            Expanded(
              child: Text(
                trailing,
                textAlign: TextAlign.end,
                style: const TextStyle(
                  fontSize: 13,
                  color: _frost,
                  fontWeight: FontWeight.w500,
                  height: 1.4,
                ),
              ),
            ),
          ],
          if (toggled case final enabled?) ...[
            const SizedBox(width: 8),
            AnimatedContainer(
              duration: MediaQuery.disableAnimationsOf(context)
                  ? Duration.zero
                  : const Duration(milliseconds: 180),
              width: 41,
              height: 24,
              padding: const EdgeInsets.all(3),
              alignment: enabled ? Alignment.centerRight : Alignment.centerLeft,
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(16),
                color: enabled ? accent : const Color(0xff425a71),
              ),
              child: DecoratedBox(
                decoration: BoxDecoration(
                  shape: BoxShape.circle,
                  color: enabled ? const Color(0xff13273d) : _frost,
                ),
                child: const SizedBox.square(dimension: 18),
              ),
            ),
          ] else if (tap != null) ...[
            const SizedBox(width: 7),
            const Icon(Icons.chevron_right_rounded, size: 16, color: _subtle),
          ],
        ],
      ),
    );
    if (tap == null) return content;
    return MossPress(onTap: tap, checked: toggled, child: content);
  }
}

class _SheetHeading extends StatelessWidget {
  const _SheetHeading(this.icon, this.text, this.accent);
  final IconData icon;
  final String text;
  final Color accent;
  @override
  Widget build(BuildContext context) => Semantics(
    header: true,
    child: Row(
      children: [
        Icon(icon, color: accent, size: 18),
        const SizedBox(width: 9),
        Expanded(
          child: Text(
            text,
            style: const TextStyle(
              fontSize: 15,
              height: 1.6,
              fontWeight: FontWeight.w600,
              color: _frost,
            ),
          ),
        ),
      ],
    ),
  );
}

class _SheetHint extends StatelessWidget {
  const _SheetHint(
    this.text,
    this.accent, {
    this.icon = Icons.lock_outline_rounded,
  });
  final String text;
  final Color accent;
  final IconData icon;
  @override
  Widget build(BuildContext context) => Container(
    decoration: BoxDecoration(
      color: accent.withValues(alpha: .075),
      borderRadius: BorderRadius.circular(16),
    ),
    padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 12),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Padding(
          padding: const EdgeInsets.only(top: 2),
          child: Icon(icon, color: accent, size: 16),
        ),
        const SizedBox(width: 8),
        Expanded(
          child: Text(
            text,
            style: const TextStyle(
              color: Color(0xffc6d7ea),
              fontSize: 12.5,
              height: 1.65,
            ),
          ),
        ),
      ],
    ),
  );
}

class _SheetCover extends StatefulWidget {
  const _SheetCover({
    super.key,
    required this.folder,
    required this.title,
    required this.routePath,
    required this.mode,
    required this.status,
    required this.warning,
    required this.source,
    required this.date,
    required this.close,
    required this.learned,
    required this.compact,
    required this.inset,
  });
  final String folder, title, mode;
  final String? status, source, date, routePath;
  final bool warning, learned, compact;
  final VoidCallback? close;
  final double inset;
  @override
  State<_SheetCover> createState() => _SheetCoverState();
}

class _SheetCoverState extends State<_SheetCover>
    with SingleTickerProviderStateMixin {
  late final _motion = AnimationController(
    vsync: this,
    duration: const Duration(seconds: 9),
  );
  bool _started = false;
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (MediaQuery.disableAnimationsOf(context)) {
      _motion.value = 0;
    } else if (!_started) {
      _started = true;
      _motion.forward();
    }
  }

  @override
  void dispose() {
    _motion.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final art = MemoryArtwork.values.byName(widget.folder);
    final accent = art.night;
    final compact = widget.compact;
    final height = compact ? 169.0 : 213.0;
    final status = widget.status;
    final stateColor = widget.warning ? MemoryInk.brass : accent;
    Widget meta(IconData icon, String text) => Row(
      mainAxisSize: MainAxisSize.min,
      children: [
        Icon(icon, size: 14, color: _subtle),
        const SizedBox(width: 5),
        Flexible(
          child: Text(
            text,
            style: TextStyle(
              fontSize: compact ? 11.5 : 12.5,
              color: const Color(0xffc2d3e6),
            ),
          ),
        ),
      ],
    );
    return ClipRect(
      child: Stack(
        children: [
          Positioned.fill(
            child: ExcludeSemantics(
              child: RepaintBoundary(
                child: Stack(
                  fit: StackFit.expand,
                  children: [
                    Image.asset(
                      'assets/images/moss_tree/night.webp',
                      cacheWidth: 1440,
                      alignment: const Alignment(0, .66),
                      fit: BoxFit.cover,
                    ),
                    const DecoratedBox(
                      decoration: BoxDecoration(
                        gradient: LinearGradient(
                          colors: [
                            Color(0xfa102238),
                            Color(0xc110243c),
                            Color(0x300a1e34),
                          ],
                          stops: [0, .4, .83],
                        ),
                      ),
                    ),
                    DecoratedBox(
                      decoration: BoxDecoration(
                        gradient: RadialGradient(
                          center: const Alignment(.53, .05),
                          radius: .95,
                          colors: [
                            accent.withValues(alpha: .26),
                            accent.withValues(alpha: 0),
                          ],
                        ),
                      ),
                    ),
                    LayoutBuilder(
                      builder: (context, bounds) {
                        final size = math.min(
                          compact ? 172.0 : 280.0,
                          bounds.maxWidth * (compact ? .42 : .35),
                        );
                        final right = compact
                            ? math.max(16.0, bounds.maxWidth * .05)
                            : bounds.maxWidth * .105;
                        return Stack(
                          children: [
                            Positioned.fill(
                              child: CustomPaint(
                                painter: _SheetSky(
                                  _motion,
                                  accent,
                                  right + size / 2,
                                ),
                              ),
                            ),
                            Positioned(
                              right: right,
                              width: size,
                              height: bounds.maxHeight,
                              top: 0,
                              child: AnimatedBuilder(
                                animation: _motion,
                                child: RepaintBoundary(
                                  child: SvgPicture.asset(
                                    art.asset,
                                    fit: BoxFit.contain,
                                    excludeFromSemantics: true,
                                    key: ValueKey(
                                      'memory-art-${widget.folder}',
                                    ),
                                  ),
                                ),
                                builder: (_, child) => Transform.translate(
                                  offset: Offset(
                                    0,
                                    math.sin(_motion.value * math.pi * 2) * 2,
                                  ),
                                  child: child,
                                ),
                              ),
                            ),
                          ],
                        );
                      },
                    ),
                    DecoratedBox(
                      decoration: BoxDecoration(
                        gradient: LinearGradient(
                          begin: Alignment.topCenter,
                          end: Alignment.bottomCenter,
                          stops: [compact ? .57 : .78, 1],
                          colors: const [Color(0x000d1d30), Color(0x990d1d30)],
                        ),
                      ),
                    ),
                    Align(
                      alignment: Alignment.bottomCenter,
                      child: Container(
                        height: 1,
                        decoration: BoxDecoration(
                          gradient: LinearGradient(
                            colors: [
                              Colors.transparent,
                              _fineLine,
                              accent.withValues(alpha: .46),
                              Colors.transparent,
                            ],
                            stops: const [0, .12, .77, 1],
                          ),
                        ),
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
          Container(
            constraints: BoxConstraints(minHeight: height),
            padding: EdgeInsets.fromLTRB(
              widget.inset,
              compact ? 13 : 17,
              widget.inset,
              compact ? 21 : 32,
            ),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                Row(
                  children: [
                    Icon(
                      _symbol(widget.folder),
                      size: compact ? 16 : 19,
                      color: accent,
                    ),
                    const SizedBox(width: 9),
                    Expanded(
                      child: Text(
                        '${_folder(context, widget.folder)}  ·  ${widget.mode}',
                        style: TextStyle(
                          fontSize: compact ? 12 : 13.5,
                          height: 1.45,
                          color: const Color(0xffcfdfef),
                          fontWeight: FontWeight.w500,
                        ),
                      ),
                    ),
                    MemoryTool(
                      key: const ValueKey('memory-close'),
                      scenic: true,
                      tooltip: MaterialLocalizations.of(
                        context,
                      ).closeButtonTooltip,
                      icon: const Icon(Icons.close_rounded),
                      onPressed: widget.close,
                    ),
                  ],
                ),
                SizedBox(height: compact ? 11 : 34),
                FractionallySizedBox(
                  widthFactor: compact ? .57 : .59,
                  alignment: AlignmentDirectional.centerStart,
                  child: Semantics(
                    header: true,
                    namesRoute: true,
                    child: Tooltip(
                      message: widget.routePath ?? widget.title,
                      excludeFromSemantics: widget.routePath == null,
                      child: Text(
                        memoryDisplayTitle(widget.title),
                        semanticsLabel: widget.title,
                        maxLines: 3,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: widget.title.length > 24
                              ? (compact ? 19 : 26)
                              : (compact ? 23 : 32),
                          fontWeight: FontWeight.w600,
                          color: const Color(0xfff8fbff),
                          height: 1.28,
                          letterSpacing: .5,
                        ),
                      ),
                    ),
                  ),
                ),
                SizedBox(height: compact ? 13 : 15),
                if (status == null)
                  Text(
                    _label(
                      context,
                      '为 MOSS 留下一条长期记忆',
                      'A lasting note for MOSS',
                      'Une mémoire durable pour MOSS',
                    ),
                    style: const TextStyle(color: _subtle, fontSize: 13),
                  )
                else
                  Wrap(
                    spacing: compact ? 10 : 16,
                    runSpacing: 6,
                    crossAxisAlignment: WrapCrossAlignment.center,
                    children: [
                      Container(
                        padding: const EdgeInsets.symmetric(
                          horizontal: 9,
                          vertical: 4,
                        ),
                        decoration: BoxDecoration(
                          color: stateColor.withValues(alpha: .08),
                          borderRadius: BorderRadius.circular(24),
                          border: Border.all(
                            color: stateColor.withValues(alpha: .27),
                          ),
                        ),
                        child: Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            Container(
                              width: 5,
                              height: 5,
                              decoration: BoxDecoration(
                                shape: BoxShape.circle,
                                color: stateColor,
                                boxShadow: [
                                  BoxShadow(color: stateColor, blurRadius: 6),
                                ],
                              ),
                            ),
                            const SizedBox(width: 6),
                            Flexible(
                              child: Text(
                                status,
                                style: TextStyle(
                                  color: stateColor,
                                  fontSize: compact ? 11 : 12,
                                  height: 1.4,
                                  fontWeight: FontWeight.w500,
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                      if (widget.source case final source?)
                        meta(
                          widget.learned
                              ? Icons.auto_awesome_outlined
                              : Icons.person_outline_rounded,
                          source,
                        ),
                      if (widget.date case final date?)
                        meta(Icons.schedule_rounded, date),
                    ],
                  ),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _SheetSky extends CustomPainter {
  _SheetSky(this.motion, this.tint, this.right) : super(repaint: motion);
  final Animation<double> motion;
  final Color tint;
  final double right;
  @override
  void paint(Canvas canvas, Size size) {
    final center = Offset(size.width - right, size.height * .49);
    final r = math.min(117.0, size.width * .154);
    final pen = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = .85;
    canvas.drawCircle(
      center,
      r * 1.31,
      pen..color = tint.withValues(alpha: .11),
    );
    canvas.drawCircle(center, r, pen..color = tint.withValues(alpha: .19));
    final orbit = Rect.fromCircle(center: center, radius: r * .9);
    for (int i = 0; i < 90; i++) {
      canvas.drawArc(orbit, i * math.pi / 45, .025, false, pen);
    }
    final light = Paint();
    for (int i = 0; i < 25; i++) {
      final angle = math.pi * 2 * (motion.value + i / 8);
      final point =
          center +
          Offset(
            (i * 47 % 99 / 99 - .5) * 3.6 * r,
            (i * 73 % 93 / 93 - .5) * 1.74 * r + 4 * math.sin(angle),
          );
      light.color = tint.withValues(alpha: .63 + .23 * math.cos(angle));
      if (i % 5 == 0) {
        canvas.drawLine(
          point - const Offset(0, 4),
          point + const Offset(0, 4),
          light..strokeWidth = .8,
        );
        canvas.drawLine(
          point - const Offset(3, 0),
          point + const Offset(3, 0),
          light,
        );
      } else {
        canvas.drawCircle(point, i % 3 == 0 ? 1.45 : .8, light);
      }
    }
  }

  @override
  bool shouldRepaint(_SheetSky old) =>
      old.motion != motion || old.tint != tint || old.right != right;
}
