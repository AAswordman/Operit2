// ignore_for_file: file_names
import 'dart:math' as math;
import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'MossChrome.dart';
import 'MossPress.dart';

/// Names match the Core folder IDs, independently of menu order or locale.
enum MemoryArtwork {
  human('moon', Color(0xffaccfff), Color(0xff265f9e)),
  relationship('lantern', Color(0xffe5c898), Color(0xff8e5b18)),
  experiences('folio', Color(0xff9bddd5), Color(0xff226c67)),
  skills('compass', Color(0xffc7bbfa), Color(0xff6656a6)),
  persona('mask', Color(0xfff4b4cf), Color(0xff9b4774)),
  preferences('tuning', Color(0xffacc5ff), Color(0xff49599b)),
  life('tea', Color(0xffb2dba0), Color(0xff426b35)),
  goals('summit', Color(0xffffbe91), Color(0xff965123)),
  current('weather', Color(0xff91d9f4), Color(0xff266484)),
  timeline('hourglass', Color(0xffecd394), Color(0xff835b23)),
  projects('pavilion', Color(0xff9bbfff), Color(0xff365f9c)),
  pending('letter', Color(0xffffb6ae), Color(0xff93463b)),
  devices('screens', Color(0xff85dfda), Color(0xff166b6a)),
  routes('flight', Color(0xffc4baff), Color(0xff6252a1));

  const MemoryArtwork(this._file, this.night, this.day);
  final String _file;
  final Color night, day;
  String get asset => 'assets/images/moss_tree/$_file.svg';
}

// Allow line breaks at path boundaries without changing the stored identifier.
String memoryDisplayTitle(String title) =>
    title.replaceAllMapped(RegExp(r'[_-]'), (match) => '${match[0]}\u200b');

/// The overview keeps its small contour cards. Entries have illustrated plates.
/// Hover, touch and keyboard focus move those layers. No idle ticker per card.
class MossMemoryCard extends StatefulWidget {
  const MossMemoryCard({
    super.key,
    required this.title,
    required this.icon,
    required this.artwork,
    required this.onTap,
    this.note,
    this.status,
    this.alert = false,
    this.scenic = false,
    this.caption,
    this.collection,
    this.timestamp,
    this.evidence,
  }) : assert(
         collection == null ||
             (status != null && note != null && timestamp != null),
       );
  final String title;
  final IconData icon;
  final MemoryArtwork artwork;
  final VoidCallback? onTap;
  final String? note, status;
  final bool alert, scenic;
  final String? caption;
  final String? collection, timestamp, evidence;
  @override
  State<MossMemoryCard> createState() => _MemoryCardState();
}

class _MemoryCardState extends State<MossMemoryCard>
    with SingleTickerProviderStateMixin {
  late final _motion = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 640),
    reverseDuration: const Duration(milliseconds: 420),
  );
  bool _hover = false, _focus = false, _press = false;
  void _animate() {
    if (!mounted) return;
    if (MediaQuery.disableAnimationsOf(context)) {
      _motion.value = 0;
      return;
    }
    if (widget.onTap != null && (_hover || _focus || _press)) {
      _motion.forward();
    } else {
      _motion.reverse();
    }
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (MediaQuery.disableAnimationsOf(context) &&
        (_motion.isAnimating || _motion.value != 0)) {
      _motion.value = 0;
    }
  }

  @override
  void dispose() {
    _motion.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final colors = widget.scenic
        ? const MossChrome(true)
        : MossChrome.of(context);
    final tint = widget.alert
        ? colors.attention
        : colors.dark
        ? widget.artwork.night
        : widget.artwork.day;
    final compact = widget.note == null;
    return RepaintBoundary(
      child: MouseRegion(
        onEnter: (_) {
          _hover = true;
          _animate();
        },
        onExit: (_) {
          _hover = false;
          _animate();
        },
        child: Focus(
          onFocusChange: (v) {
            _focus = v;
            _animate();
          },
          canRequestFocus: false,
          child: Listener(
            onPointerDown: (_) {
              _press = true;
              _animate();
            },
            onPointerCancel: (_) {
              _press = false;
              _animate();
            },
            onPointerUp: (_) {
              _press = false;
              _animate();
            },
            child: MossPress(
              onTap: widget.onTap,
              child: ClipRRect(
                borderRadius: BorderRadius.circular(22),
                child: widget.collection != null
                    ? _record(context, colors, tint)
                    : CustomPaint(
                        painter: _Hills(
                          _motion,
                          tint,
                          colors.dark,
                          widget.artwork.index,
                        ),
                        child: Padding(
                          padding: EdgeInsets.symmetric(
                            horizontal: widget.scenic ? 15 : 17,
                            vertical: compact ? 14 : 15,
                          ),
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            crossAxisAlignment: CrossAxisAlignment.start,
                            children: [
                              Row(
                                children: [
                                  Container(
                                    width: compact ? 35 : 28,
                                    height: compact ? 35 : 28,
                                    alignment: Alignment.center,
                                    decoration: BoxDecoration(
                                      shape: BoxShape.circle,
                                      gradient: LinearGradient(
                                        begin: Alignment.topLeft,
                                        end: Alignment.bottomRight,
                                        colors: [
                                          tint.withValues(alpha: .21),
                                          tint.withValues(alpha: .045),
                                        ],
                                      ),
                                      border: Border.all(
                                        color: tint.withValues(alpha: .26),
                                      ),
                                    ),
                                    child: Icon(
                                      widget.icon,
                                      color: tint,
                                      size: compact ? 18 : 16,
                                    ),
                                  ),
                                  const SizedBox(width: 11),
                                  Expanded(
                                    child: Column(
                                      crossAxisAlignment:
                                          CrossAxisAlignment.start,
                                      children: [
                                        Text(
                                          memoryDisplayTitle(widget.title),
                                          semanticsLabel: widget.title,
                                          maxLines: 1,
                                          overflow: TextOverflow.ellipsis,
                                          style: TextStyle(
                                            color: colors.ink,
                                            fontSize: compact ? 15 : 14,
                                            height: 1.35,
                                            fontWeight: FontWeight.w600,
                                          ),
                                        ),
                                        if (widget.caption
                                            case final String caption) ...[
                                          const SizedBox(height: 4),
                                          Text(
                                            caption,
                                            maxLines: 1,
                                            overflow: TextOverflow.ellipsis,
                                            style: TextStyle(
                                              color: const Color(0xffbbcce0),
                                              fontSize: 12,
                                              height: 1.32,
                                            ),
                                          ),
                                        ],
                                      ],
                                    ),
                                  ),
                                  const SizedBox(width: 5),
                                  Icon(
                                    Icons.chevron_right_rounded,
                                    color: tint.withValues(alpha: .78),
                                    size: 17,
                                  ),
                                ],
                              ),
                              if (!compact) ...[
                                const SizedBox(height: 10),
                                Text(
                                  widget.note!,
                                  style: TextStyle(
                                    color: colors.text,
                                    fontSize: 13.5,
                                    height: 1.52,
                                  ),
                                  maxLines: widget.scenic ? 2 : 4,
                                  overflow: TextOverflow.ellipsis,
                                ),
                                const SizedBox(height: 11),
                                Text(
                                  widget.status!,
                                  maxLines: widget.scenic ? 1 : 2,
                                  overflow: TextOverflow.ellipsis,
                                  style: TextStyle(
                                    fontSize: 11.5,
                                    height: 1.35,
                                    color: tint,
                                    fontWeight: FontWeight.w500,
                                  ),
                                ),
                              ],
                            ],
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

  Widget _record(BuildContext context, MossChrome colors, Color tint) {
    final scale = MediaQuery.textScalerOf(context);
    return LayoutBuilder(
      builder: (context, box) {
        final width = box.maxWidth;
        final narrow = width < 272 || scale.scale(14) > 18;
        return CustomPaint(
          foregroundPainter: _PlateEdge(_motion, tint),
          child: Stack(
            children: [
              Positioned.fill(
                child: ExcludeSemantics(child: _landscape(colors, tint)),
              ),
              Positioned.fill(
                child: IgnorePointer(
                  child: _illustration(colors, width, narrow),
                ),
              ),
              Positioned.fill(
                child: CustomPaint(
                  painter: _Motes(_motion, tint, widget.title.hashCode),
                ),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(19, 16, 19, 13),
                child: Column(
                  crossAxisAlignment: CrossAxisAlignment.start,
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    _badges(colors, tint),
                    const SizedBox(height: 12),
                    FractionallySizedBox(
                      alignment: AlignmentDirectional.centerStart,
                      widthFactor: narrow ? 1 : .68,
                      child: Column(
                        crossAxisAlignment: CrossAxisAlignment.start,
                        children: [
                          Text(
                            memoryDisplayTitle(widget.title),
                            semanticsLabel: widget.title,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                            style: TextStyle(
                              color: colors.ink,
                              fontSize: width >= 420 ? 18 : 17,
                              fontWeight: FontWeight.w600,
                              height: 1.4,
                            ),
                          ),
                          const SizedBox(height: 5),
                          ConstrainedBox(
                            constraints: BoxConstraints(
                              minHeight: scale.scale(14) * 3.1,
                            ),
                            child: Text(
                              widget.note!,
                              maxLines: 3,
                              overflow: TextOverflow.ellipsis,
                              style: TextStyle(
                                color: colors.dark
                                    ? const Color(0xffc2d1e2)
                                    : colors.text,
                                fontSize: 14,
                                height: 1.55,
                              ),
                            ),
                          ),
                        ],
                      ),
                    ),
                    const SizedBox(height: 13),
                    _footer(colors, tint),
                  ],
                ),
              ),
            ],
          ),
        );
      },
    );
  }

  Widget _landscape(MossChrome colors, Color tint) {
    final base = colors.dark
        ? const Color(0xff11243a)
        : const Color(0xfff6f9fc);
    return RepaintBoundary(
      child: Stack(
        fit: StackFit.expand,
        children: [
          ColoredBox(color: base),
          AnimatedBuilder(
            animation: _motion,
            child: Image.asset(
              'assets/images/moss_tree/night.webp',
              cacheWidth: 768,
              alignment: const Alignment(1, .6),
              fit: BoxFit.cover,
              opacity: AlwaysStoppedAnimation(colors.dark ? .76 : .12),
            ),
            builder: (context, child) {
              final p = Curves.easeOutCubic.transform(_motion.value);
              return Transform.translate(
                offset: Offset(-3 * p, 2 * p),
                child: Transform.scale(scale: 1.025 + .02 * p, child: child),
              );
            },
          ),
          DecoratedBox(
            decoration: BoxDecoration(
              gradient: RadialGradient(
                center: const Alignment(.64, -.02),
                radius: .85,
                colors: [
                  tint.withValues(alpha: colors.dark ? .29 : .12),
                  tint.withValues(alpha: 0),
                ],
              ),
            ),
          ),
          DecoratedBox(
            decoration: BoxDecoration(
              gradient: LinearGradient(
                begin: Alignment.bottomCenter,
                end: Alignment.topCenter,
                stops: const [0, .23],
                colors: [
                  colors.dark ? const Color(0xea09192e) : base,
                  base.withValues(alpha: 0),
                ],
              ),
            ),
          ),
          DecoratedBox(
            decoration: BoxDecoration(
              gradient: LinearGradient(
                stops: const [0, .28, .49, .79, 1],
                colors: [
                  base,
                  base.withValues(alpha: .99),
                  base.withValues(alpha: .86),
                  base.withValues(alpha: .30),
                  base.withValues(alpha: .21),
                ],
              ),
            ),
          ),
          DecoratedBox(
            decoration: BoxDecoration(
              gradient: RadialGradient(
                center: Alignment.topLeft,
                radius: 1.2,
                colors: [
                  tint.withValues(alpha: .09),
                  tint.withValues(alpha: 0),
                ],
              ),
            ),
          ),
        ],
      ),
    );
  }

  Widget _illustration(MossChrome colors, double width, bool narrow) {
    final illustrationWidth = math.min(width * (narrow ? .36 : .4), 204.0);
    final inset = width >= 420 ? 0.0 : -.02 * width;
    return LayoutBuilder(
      builder: (context, artBox) {
        final artH = illustrationWidth * 188 / 240;
        return Stack(
          children: [
            Positioned(
              right: inset,
              top: artBox.maxHeight * (narrow ? .30 : .46) - artH / 2,
              width: illustrationWidth,
              height: artH,
              child: AnimatedBuilder(
                animation: _motion,
                child: Opacity(
                  opacity: narrow
                      ? .32
                      : colors.dark
                      ? 1
                      : .7,
                  child: RepaintBoundary(
                    child: SvgPicture.asset(
                      widget.artwork.asset,
                      excludeFromSemantics: true,
                      width: illustrationWidth,
                      height: artH,
                    ),
                  ),
                ),
                builder: (context, child) {
                  final p = Curves.easeOutCubic.transform(_motion.value);
                  return Transform.translate(
                    offset: Offset(-3 * p, -4 * p),
                    child: Transform.rotate(angle: -.035 * p, child: child),
                  );
                },
              ),
            ),
          ],
        );
      },
    );
  }

  Widget _badges(MossChrome colors, Color tint) {
    final accent = TextStyle(
      fontSize: 12.5,
      height: 1.4,
      color: tint,
      fontWeight: FontWeight.w500,
    );
    return Wrap(
      spacing: 11,
      runSpacing: 6,
      crossAxisAlignment: WrapCrossAlignment.center,
      children: [
        Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Container(
              width: 26,
              height: 26,
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(9),
                border: Border.all(color: tint.withValues(alpha: .23)),
                gradient: LinearGradient(
                  begin: Alignment.topLeft,
                  end: Alignment.bottomRight,
                  colors: [
                    tint.withValues(alpha: .17),
                    tint.withValues(alpha: .04),
                  ],
                ),
              ),
              child: Icon(widget.icon, size: 16, color: tint),
            ),
            const SizedBox(width: 8),
            Flexible(child: Text(widget.collection!, style: accent)),
          ],
        ),
        Container(
          padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 3),
          decoration: BoxDecoration(
            color: colors.dark ? const Color(0x8a0c1c30) : colors.canvas,
            border: Border.all(color: tint.withValues(alpha: .24)),
            borderRadius: BorderRadius.circular(18),
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: [
              DecoratedBox(
                decoration: BoxDecoration(color: tint, shape: BoxShape.circle),
                child: const SizedBox.square(dimension: 4),
              ),
              const SizedBox(width: 6),
              Flexible(
                child: Text(
                  widget.status!,
                  style: accent.copyWith(fontSize: 11, height: 1.35),
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }

  Widget _footer(MossChrome colors, Color tint) {
    final muted = colors.dark ? const Color(0xffa8bdd3) : colors.muted;
    final meta = TextStyle(fontSize: 11.5, height: 1.45, color: muted);
    return Row(
      children: [
        Expanded(
          child: Wrap(
            spacing: 14,
            runSpacing: 5,
            crossAxisAlignment: WrapCrossAlignment.center,
            children: [
              Row(
                mainAxisSize: MainAxisSize.min,
                children: [
                  Icon(Icons.schedule_rounded, size: 14, color: muted),
                  const SizedBox(width: 6),
                  Flexible(child: Text(widget.timestamp!, style: meta)),
                ],
              ),
              if (widget.evidence case final evidence?)
                Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    Container(
                      width: 1,
                      height: 12,
                      margin: const EdgeInsets.only(right: 9),
                      color: muted.withValues(alpha: .22),
                    ),
                    Icon(Icons.layers_outlined, size: 15, color: tint),
                    const SizedBox(width: 5),
                    Flexible(child: Text(evidence, style: meta)),
                  ],
                ),
            ],
          ),
        ),
        const SizedBox(width: 6),
        Container(
          width: 26,
          height: 26,
          decoration: BoxDecoration(
            shape: BoxShape.circle,
            color: colors.dark ? const Color(0x9408192b) : colors.canvas,
            border: Border.all(color: tint.withValues(alpha: .25)),
          ),
          child: Icon(Icons.arrow_outward_rounded, size: 15, color: tint),
        ),
      ],
    );
  }
}

class _PlateEdge extends CustomPainter {
  _PlateEdge(this.motion, this.tint) : super(repaint: motion);
  final Animation<double> motion;
  final Color tint;

  @override
  void paint(Canvas canvas, Size size) {
    final p = Curves.easeOutCubic.transform(motion.value);
    final rect = (Offset.zero & size).deflate(.5);
    canvas.drawRRect(
      RRect.fromRectAndRadius(rect, const Radius.circular(21.5)),
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1
        ..shader = LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: [
            tint.withValues(alpha: .37 + p * .25),
            tint.withValues(alpha: .15 + p * .25),
            tint.withValues(alpha: .30 + p * .27),
          ],
        ).createShader(rect),
    );
  }

  @override
  bool shouldRepaint(_PlateEdge old) =>
      old.tint != tint || old.motion != motion;
}

class _Motes extends CustomPainter {
  _Motes(this.motion, this.tint, this.seed) : super(repaint: motion);
  final Animation<double> motion;
  final Color tint;
  final int seed;
  @override
  void paint(Canvas canvas, Size size) {
    final rng = math.Random(seed);
    final p = Curves.easeOutCubic.transform(motion.value);
    final brush = Paint();
    for (var i = 0; i < 13; i++) {
      final v = rng.nextDouble();
      final point = Offset(
        size.width * (.55 + .44 * rng.nextDouble()) + p * v * 5,
        size.height * (.06 + .81 * rng.nextDouble()) - p * (5 + v * 9),
      );
      if (i % 3 == 2) {
        brush.shader = RadialGradient(
          colors: [tint.withValues(alpha: .36), tint.withValues(alpha: 0)],
        ).createShader(Rect.fromCircle(center: point, radius: 6));
        canvas.drawCircle(point, 6, brush);
        brush.shader = null;
      }
      canvas.drawCircle(
        point,
        .45 + .62 * v,
        brush..color = tint.withValues(alpha: .3 + v * .5 + p * .15),
      );
    }
  }

  @override
  bool shouldRepaint(_Motes old) =>
      old.seed != seed || old.tint != tint || old.motion != motion;
}

class _Hills extends CustomPainter {
  _Hills(this.motion, this.tint, this.dark, this.seed) : super(repaint: motion);
  final Animation<double> motion;
  final Color tint;
  final bool dark;
  final int seed;
  @override
  void paint(Canvas canvas, Size size) {
    final p = Curves.easeOutCubic.transform(motion.value);
    final rect = Offset.zero & size;
    final w = size.width, h = size.height;
    canvas.drawRect(
      rect,
      Paint()
        ..shader = LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: dark
              ? const [Color(0xe51b3049), Color(0xdd0b1d30)]
              : const [Color(0xfffcfdff), Color(0xffeff4fa)],
        ).createShader(rect),
    );
    final sun = Offset(w * (.86 - .09 * p), h * (.56 - .12 * p));
    canvas.drawCircle(
      sun,
      w,
      Paint()
        ..shader = RadialGradient(
          colors: [
            tint.withValues(alpha: .115 + p * .12),
            tint.withValues(alpha: 0),
          ],
        ).createShader(Rect.fromCircle(center: sun, radius: w * .65)),
    );
    for (int i = 0; i < 2; i++) {
      final ridge = Path()..moveTo(-2, h);
      for (double x = -2; x < w + 10; x += 3) {
        final v = x / w;
        final a =
            math.sin(8 * v + seed + i * 3 + p * (i + 1)) * .09 +
            .04 * math.sin(18 * v + seed - p * 1.75);
        final y = h * (1.06 - v * v * (.37 - .13 * i + a));
        ridge.lineTo(x, y);
      }
      ridge
        ..lineTo(w + 4, h + 1)
        ..close();
      canvas.drawPath(
        ridge,
        Paint()..color = tint.withValues(alpha: .045 + .035 * i),
      );
      canvas.drawPath(
        ridge,
        Paint()
          ..style = PaintingStyle.stroke
          ..strokeWidth = .85
          ..color = tint.withValues(alpha: .13),
      );
    }
    final random = math.Random(seed + 478);
    for (int k = 0; k < 11; k++) {
      final phase = random.nextDouble();
      final at = Offset(
        w * (.66 + random.nextDouble() * .32) + p * phase * 5,
        h * (.29 + random.nextDouble() * .66) - p * (3 + phase * 11),
      );
      canvas.drawCircle(
        at,
        .6 + phase * .65,
        Paint()..color = tint.withValues(alpha: .17 + phase * .18 + p * .17),
      );
    }
    canvas.drawRRect(
      RRect.fromRectAndRadius(rect.deflate(.5), const Radius.circular(22)),
      Paint()
        ..style = PaintingStyle.stroke
        ..strokeWidth = 1
        ..color = tint.withValues(alpha: .11 + .2 * p),
    );
  }

  @override
  bool shouldRepaint(_Hills old) =>
      seed != old.seed ||
      dark != old.dark ||
      tint != old.tint ||
      motion != old.motion;
}
