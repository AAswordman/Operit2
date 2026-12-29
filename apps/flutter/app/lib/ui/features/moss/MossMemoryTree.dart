// ignore_for_file: file_names
import 'dart:convert';
import 'dart:math' as math;
import 'dart:ui' as ui;

import 'package:flutter/material.dart';
import 'MossPress.dart';
import 'MossMemoryControls.dart';

const _folder = 'assets/images/moss_tree/';
const _unit = 1254.0;
double _curve(double x) {
  final u = x.clamp(0.0, 1.0);
  return u * u * (3 - 2 * u);
}

typedef _Node = ({Offset position, double radius});

class _Vein {
  _Vein(List<double> spec)
    : start = spec[0],
      end = spec[1],
      knots = [
        for (int i = 2; i < spec.length; i += 3)
          (position: Offset(spec[i], spec[i + 1]), radius: spec[i + 2]),
      ] {
    final path = Path()
      ..moveTo(knots.first.position.dx, knots.first.position.dy);
    for (int i = 1; i < knots.length; i++) {
      final a = knots[i - 1].position;
      final b = knots[i].position;
      final left = a + (b - knots[math.max(0, i - 2)].position) / 6;
      final right =
          b - (knots[math.min(knots.length - 1, i + 1)].position - a) / 6;
      path.cubicTo(left.dx, left.dy, right.dx, right.dy, b.dx, b.dy);
    }
    line = path.computeMetrics().first;
    final length = knots.length - 1;
    final count = math.max(8, (line.length / 15).ceil());
    final distances = <double>[0];
    for (int i = 1; i <= length; i++) {
      distances.add(
        distances.last + (knots[i].position - knots[i - 1].position).distance,
      );
    }
    int seg = 1;
    points = List.generate(count + 1, (i) {
      final distance = distances.last * i / count;
      while (seg < length && distance > distances[seg]) {
        seg++;
      }
      final u =
          (distance - distances[seg - 1]) /
          (distances[seg] - distances[seg - 1]);
      final radius = ui.lerpDouble(
        knots[seg - 1].radius,
        knots[seg].radius,
        u,
      )!;
      return (position: point(i / count), radius: radius);
    });
  }
  final double start, end;
  final List<_Node> knots;
  late final List<_Node> points;
  late final ui.PathMetric line;
  Offset point(double t) => line.getTangentForOffset(line.length * t)!.position;

  // A variable-width strip with an independently advancing tip. Both edges
  // follow the same spline, so the bark texture never slides over the roots.
  double reach(double p) => start == 0
      ? .32 + .68 * _curve(p / end)
      : _curve((p - start) / (end - start));
  void grow(Path mask, double growth) {
    final p = reach(growth);
    if (p <= 0) return;
    final n = points.length - 1;
    final k = (n * p).ceil();
    final left = <Offset>[], right = <Offset>[];
    for (int j = 0; j <= k; j++) {
      final idx = math.min(j.toDouble(), p * n);
      final a = points[math.max(0, j - 1)], b = points[j];
      final mix = idx - j + 1;
      final pos = Offset.lerp(a.position, b.position, mix)!;
      final dir = points[math.min(j + 1, n)].position - a.position;
      final t = idx / n;
      final scale = start == 0
          ? (.075 + 1.42 * math.pow(growth, 1.48)) *
                (1 +
                    .68 *
                        _curve((.37 - t) / .35) *
                        _curve((growth - .38) / .48))
          : .14 + .95 * _curve((growth - start) / .64);
      final taper = math.min(1.0, (p - t) * 12 + .12);
      final normal =
          Offset(-dir.dy, dir.dx) /
          math.max(.01, dir.distance) *
          (ui.lerpDouble(a.radius, b.radius, mix)! * scale * taper);
      left.add(pos - normal);
      right.add(pos + normal);
    }
    mask.addPolygon([...left, ...right.reversed], true);
  }
}

class _Branches {
  _Branches(Map<String, dynamic> map)
    : veins = [
        for (final row in map['veins'] as List)
          _Vein((row as List).cast<num>().map((v) => v.toDouble()).toList()),
      ],
      buds = [
        for (final row in map['leaves'] as List)
          (
            at: Offset((row[0] as num).toDouble(), (row[1] as num).toDouble()),
            birth: (row[2] as num) / 1000,
            r: (row[3] as num).toDouble(),
            anchor: Offset(
              (row[4] as num).toDouble(),
              (row[5] as num).toDouble(),
            ),
          ),
      ];
  final List<_Vein> veins;
  final List<({Offset at, double birth, double r, Offset anchor})> buds;
  static Future<_Branches> load(AssetBundle bundle) =>
      bundle.loadStructuredData<_Branches>(
        '${_folder}branches.json',
        (source) async => _Branches(jsonDecode(source) as Map<String, dynamic>),
      );
  Path mask(double p) {
    // The root collar widens along the shore. Only its shallow fan grows
    // sideways; it never produces free-standing roots halfway up the trunk.
    final foot = 35 + 520 * _curve((p + .04) / .86),
        root = 10 + 90 * _curve(p / .74);
    final y = 1198 - 166 * _curve(p / .9);
    final path = Path()
      ..moveTo(594 - root * .68, y)
      ..lineTo(594 + root * .66, y)
      ..cubicTo(594 + root, 1221, 594 + foot * .5, 1187, 594 + foot, 1232)
      ..lineTo(594 + foot, 1254)
      ..lineTo(594 - foot, 1254)
      ..lineTo(594 - foot, 1232)
      ..cubicTo(594 - foot * .48, 1195, 594 - root, 1221, 594 - root * .68, y)
      ..close();
    veins.first.grow(path, p);
    for (final branch in veins.skip(10)) {
      branch.grow(path, p);
    }
    for (final (i, b) in buds.indexed) {
      final f = _curve((p - b.birth + .075) / .191);
      if (f == 0) continue;
      final center = Offset.lerp(b.anchor, b.at, f)!;
      final r = b.r * f;
      path.addOval(
        Rect.fromCenter(center: center, width: 1.66 * r, height: 1.4 * r),
      );
      for (int j = 0; j < 5; j++) {
        final angle = j * math.pi * 2 / 5 + i * 1.65;
        final radius = r * (.25 + .19 * math.pow(math.sin(i + j * 45), 2));
        path.addOval(
          Rect.fromCenter(
            center:
                center +
                Offset(.78 * r * math.cos(angle), .65 * r * math.sin(angle)),
            width: radius * 2,
            height: radius * 1.74,
          ),
        );
      }
    }
    final k = _curve((p - .83) / .17);
    if (k > 0) {
      path.addOval(
        Rect.fromCenter(
          center: const Offset(606, 365),
          width: 1950 * k,
          height: 2040 * k,
        ),
      );
    }
    return path;
  }
}

class _Frame {
  _Frame(Size size, this.p)
    : edge = math.min(
        size.width * .875,
        math.max(1.0, math.min(size.height * .792, size.height * .853 - 64)),
      ),
      base = Offset(size.width * .5, size.height * .853);
  final double p, edge;
  final Offset base;
  // Uniform scale. Tip extension, branch thickening and leaf emergence
  // are independent of the scene scale, all rooted at one point.
  late final double height = edge * (.41 + .59 * math.pow(p, 1.16));
  double get width => height;
  Offset xy(double x, double y) =>
      base + Offset(x - 593, y - 1235) * (height / _unit);
  Offset heart(_Branches rig) {
    final top = rig.veins.first;
    final tip = top.point(top.reach(p));
    return base +
        Offset(17, (tip.dy - 1235) * (1 - .23 * _curve(p / .55))) *
            (height / _unit);
  }

  Rect get bounds => Rect.fromLTWH(xy(0, 0).dx, xy(0, 0).dy, width, height);
  void apply(Canvas c) {
    c.translate(bounds.left, bounds.top);
    c.scale(width / _unit, height / _unit);
  }
}

void _haze(
  Canvas c,
  Offset at,
  double rx,
  double ry,
  Color tint,
  double strength,
) {
  if (strength <= 0 || rx <= 0 || ry <= 0) return;
  final alpha = strength.clamp(0.0, 1.0);
  c.save();
  c.translate(at.dx, at.dy);
  c.scale(rx, ry);
  c.drawCircle(
    Offset.zero,
    1,
    Paint()
      ..shader = ui.Gradient.radial(
        Offset.zero,
        1,
        [
          tint.withValues(alpha: alpha),
          tint.withValues(alpha: alpha * .32),
          tint.withValues(alpha: 0),
        ],
        const [0, .44, 1],
      ),
  );
  c.restore();
}

const _light = Color(0xffffd47a),
    _hot = Color(0xfffff6d9),
    _amber = Color(0xffff9c34);

class _Wood extends CustomPainter {
  _Wood(this.rig, this.p, this.glow);
  final _Branches rig;
  final double p, glow;
  @override
  void paint(Canvas canvas, Size size) {
    final f = _Frame(size, p);
    final hub = f.heart(rig);
    if (glow > 0) {
      final rays = math.Random(39);
      canvas.save();
      canvas.translate(hub.dx, hub.dy);
      canvas.scale(f.width);
      for (int i = 0; i < 17; i++) {
        final tx = (rays.nextDouble() - .5) * .49,
            dx = tx * .91 + .05,
            span = .012 + rays.nextDouble() * .076,
            end = .36 + rays.nextDouble() * .57;
        canvas.drawPath(
          Path()
            ..moveTo(tx, -.09)
            ..lineTo(tx + dx + span, end)
            ..lineTo(tx + dx - span, end)
            ..close(),
          Paint()
            ..shader = ui.Gradient.linear(
              const Offset(0, .04),
              Offset(0, end),
              [
                _light.withValues(alpha: p * .055),
                _light.withValues(alpha: p * .036),
                _light.withValues(alpha: 0),
              ],
              const [0, .36, 1],
            ),
        );
      }
      canvas.restore();
    }
    _haze(canvas, hub, f.width * .88, f.height * .68, _amber, p * .36 * glow);
    _haze(canvas, hub, f.width * .56, f.height * .42, _light, p * .56 * glow);
    _haze(canvas, f.base, f.width * .74, f.height * .1, _amber, .4 * glow);
    _haze(canvas, f.base, f.width * .56, 2.3, _light, .7 * glow);
    _haze(
      canvas,
      f.base.translate(0, 6),
      f.width * .5,
      6,
      const Color(0xff000919),
      .65,
    );
    // Broken trails of warm reflected light, tapering out towards the viewer.
    final rand = math.Random(217);
    final brush = Paint()..strokeCap = StrokeCap.round;
    for (int j = 0; j < 85; j++) {
      final k = rand.nextDouble(), s = rand.nextDouble() - .5;
      final at =
          f.base +
          Offset(
            s * f.width * (.17 + .53 * k),
            size.height * (.012 + k * .132),
          );
      final l = f.width * (.004 + .047 * rand.nextDouble());
      brush
        ..strokeWidth = .35 + rand.nextDouble() * .9
        ..color = _light.withValues(
          alpha:
              ((1 - k) * (.13 + rand.nextDouble() * .55) * (1 - s.abs()) * glow)
                  .clamp(0.0, 1.0),
        );
      canvas.drawLine(at, at + Offset(l, 0), brush);
    }
  }

  @override
  bool shouldRepaint(_Wood old) =>
      p != old.p || glow != old.glow || rig != old.rig;
}

class _GrowthClip extends CustomClipper<Path> {
  const _GrowthClip(this.rig, this.p);
  final _Branches rig;
  final double p;
  @override
  Path getClip(Size size) {
    final matrix = Matrix4.diagonal3Values(
      size.width / _unit,
      size.height / _unit,
      1,
    );
    return rig.mask(p).transform(matrix.storage);
  }

  @override
  bool shouldReclip(_GrowthClip old) => old.p != p || rig != old.rig;
}

/// The young shoots share the adult branch splines. A pair of translucent
/// leaves opens at the stem tip, then smaller leaves unfurl on lateral nodes.
class _Foliage extends CustomPainter {
  _Foliage(this.rig, this.p, this.glow);
  final _Branches rig;
  final double p, glow;
  static final leaf = Path()
    ..moveTo(0, 0)
    ..cubicTo(.34, -.27, .54, -.24, 1, -.055)
    ..cubicTo(.67, .06, .42, .31, 0, 0);
  static final ribs = Path()
    ..moveTo(0, 0)
    ..lineTo(1, -.055);
  @override
  void paint(Canvas c, Size size) {
    final f = _Frame(size, p);
    final mix = 1 - _curve((p - .47) / .31);
    final pen = Paint()
      ..style = PaintingStyle.stroke
      ..strokeCap = StrokeCap.round;
    final vein = Paint()
      ..style = PaintingStyle.stroke
      ..strokeWidth = .012;
    final fill = Paint();
    c.save();
    f.apply(c);
    for (int i = 0; i < rig.veins.length; i++) {
      if (i > 0 && i < 10) continue;
      final v = rig.veins[i], q = v.reach(p);
      if (q <= 0) continue;
      final u = i == 0 ? 1.0 : _curve(q / .19);
      final rand = math.Random(i * 107 + 167);
      pen
        ..color = _light.withValues(alpha: mix * .86 * u)
        ..strokeWidth =
            ((i == 0 ? 2.1 : .93) * f.width / 240 + .41) * _unit / f.width;
      c.drawPath(v.line.extractPath(0, v.line.length * q), pen);
      final count = i == 0 ? 10 : 15;
      for (int j = 0; j < count; j++) {
        final loc = i == 0
            ? 1 - .08 * j
            : math.min(1.0, 1 - .047 * j + rand.nextDouble() * .032);
        final tangent = v.line.getTangentForOffset(v.line.length * q * loc)!;
        final openness = i == 0
            ? _curve((p + .12 - j * .027) / .1)
            : _curve((q + .04 - j * .019) / .28);
        final alpha =
            (i == 0 ? 1 - _curve((p - .145 - j * .007) / .19) : mix) * u;
        final len =
            ((i == 0 ? 110 : 16) + (i == 0 ? 80 : 27) * rand.nextDouble()) *
            (1 - .35 * j / count) *
            openness;
        final turn =
            tangent.vector.direction +
            (j.isEven ? 1 : -1) * (.44 + rand.nextDouble() * .88);
        if (len < .1 || alpha <= 0) continue;
        c.save();
        c.translate(tangent.position.dx, tangent.position.dy);
        c.rotate(turn);
        c.scale(len);
        if (len * f.width / _unit > 5) {
          fill.shader = ui.Gradient.linear(
            const Offset(0, -.18),
            const Offset(0, .16),
            [
              const Color(0xfffff9d2).withValues(alpha: alpha),
              Color(
                j % 3 == 0 ? 0xfffff0b2 : 0xffffce64,
              ).withValues(alpha: alpha),
              const Color(0xffaa611e).withValues(alpha: alpha),
            ],
            const [0, .5, 1],
          );
          c.drawPath(leaf, fill);
          vein.color = _hot.withValues(alpha: alpha);
          c.drawPath(ribs, vein);
          for (int k = 1; k < 7; k++) {
            final d = k * .11;
            c.drawLine(
              Offset(d, -d * .055),
              Offset(d + .14, -.15 * math.sin(d * math.pi)),
              vein,
            );
            c.drawLine(
              Offset(d, -d * .055),
              Offset(d + .105, .1 * math.sin(d * math.pi)),
              vein,
            );
          }
        } else {
          fill
            ..shader = null
            ..color = (j % 3 == 0 ? _hot : _light).withValues(alpha: alpha);
          c.drawPath(leaf, fill);
        }
        c.restore();
      }
      final tip = v.point(q);
      final spread = _curve((p - .14) / .12) * mix * u;
      if (spread > 0) {
        final buds = math.Random(i * 39 + 12);
        for (int n = 0; n < 36; n++) {
          final a = buds.nextDouble() * math.pi * 2;
          final radius = math.pow(buds.nextDouble(), .62) * 49 * spread;
          final length = (5 + buds.nextDouble() * 11) * spread;
          final center =
              tip + Offset(math.cos(a) * radius, math.sin(a) * radius * .72);
          fill
            ..shader = null
            ..color =
                (n % 5 == 0
                        ? _hot
                        : n.isOdd
                        ? _light
                        : _amber)
                    .withValues(alpha: .86 * spread);
          c.save();
          c.translate(center.dx, center.dy);
          c.rotate(a + .7);
          c.drawOval(
            Rect.fromCenter(
              center: Offset.zero,
              width: 2 * length,
              height: .88 * length,
            ),
            fill,
          );
          c.restore();
        }
      }
      _haze(c, tip, _unit * .09, _unit * .085, _light, .23 * mix * u * glow);
    }
    c.restore();
  }

  @override
  bool shouldRepaint(_Foliage old) =>
      old.p != p || old.rig != rig || old.glow != glow;
}

class _Fireflies extends CustomPainter {
  _Fireflies(
    this.rig,
    this.p,
    this.glow,
    this.dust,
    this.fall,
    this.trails,
    this.clock,
  ) : super(repaint: clock);
  final _Branches rig;
  final Animation<double> clock;
  final double p, glow;
  final bool dust, fall, trails;
  @override
  void paint(Canvas c, Size size) {
    final frame = _Frame(size, p);
    final t = clock.value;
    final phase = 2 * math.pi * t;
    final heart = frame.heart(rig);
    final w = frame.width, h = frame.height;
    final land = _curve((p - .05) / .38);
    _haze(
      c,
      frame.base,
      w * .45,
      h * .038,
      const Color(0xff4b3e22),
      .46 * land,
    );
    if (glow > 0) {
      final vol = _curve((p - .32) / .44);
      for (final (ax, ay, r) in const [
        (312.0, 194.0, 182.0),
        (486.0, 325.0, 168.0),
        (804.0, 125.0, 210.0),
        (972.0, 362.0, 195.0),
        (574.0, 174.0, 132.0),
      ]) {
        _haze(
          c,
          frame.xy(ax, ay),
          w * r / _unit,
          h * r * .74 / _unit,
          _light,
          .16 * vol,
        );
      }
      _haze(
        c,
        frame.base.translate(0, -.004 * h),
        w * .58,
        h * .015,
        _light,
        .36 * land,
      );
      _haze(c, frame.base.translate(0, -15), w * .17, h * .078, _amber, .27);
      final source = rig.veins.first.point(.275);
      _haze(
        c,
        frame.xy(source.dx, source.dy),
        w * .11,
        h * .06,
        _light,
        .34 * land,
      );
      _haze(
        c,
        frame.base.translate(0, -h * .39),
        w * .14,
        h * .49,
        _hot,
        .26 * p * glow,
      );
      _haze(c, heart, w * .28, h * .26, _hot, .21 * p * glow);
      _haze(c, heart, w * .63, h * .48, _light, .23 * p * glow);
      _haze(
        c,
        heart,
        w * .125,
        h * .12,
        _hot,
        (.25 + .06 * math.sin(phase * 2)) * p * glow,
      );
    }
    if (trails) {
      final line = Paint()
        ..style = PaintingStyle.stroke
        ..strokeCap = StrokeCap.round;
      c.save();
      frame.apply(c);
      for (final index in const [
        0,
        2,
        3,
        5,
        6,
        10,
        11,
        12,
        16,
        17,
        20,
        23,
        26,
        31,
      ]) {
        final v = rig.veins[index];
        final end =
            v.reach(p) *
            (index > 0 && index < 10 ? _curve((p - .27) / .47) : 1.0);
        if (end <= 0) continue;
        final a = (t * 2 + index * .382) % 1;
        final light = math.sin(a * math.pi) * end;
        final u = a * end;
        final trail = v.line.extractPath(
          v.line.length * math.max(0, u - .16),
          v.line.length * u,
        );
        for (final thickness in const [14.0, 3.4]) {
          line
            ..strokeWidth = thickness
            ..color = (thickness > 5 ? _amber : _hot).withValues(
              alpha: (light * (thickness > 5 ? .2 : .78)).clamp(0.0, 1.0),
            );
          c.drawPath(trail, line);
        }
        final dot = v.point(u);
        _haze(c, dot, 44, 44, _amber, .66 * light);
        c.drawCircle(
          dot,
          3,
          Paint()..color = _hot.withValues(alpha: light.clamp(0.0, 1.0)),
        );
      }
      c.restore();
    }
    if (!dust && !fall) return;
    final rand = math.Random(203);
    final count = (size.shortestSide < 350 ? 60 : 112);
    final brush = Paint();
    for (int i = 0; i < count; i++) {
      final drift = rand.nextDouble() * math.pi * 2;
      final close = i % 8 == 0;
      final rising = !close && i % 3 == 0;
      final travel = (rand.nextDouble() + t * (1 + i % 2)) % 1;
      final x = (rand.nextDouble() - .5) * (close ? 1.12 : 1.54);
      final y = rising ? 1 - travel : .09 + travel * .88;
      final sway = math.sin(phase * 2 + drift) * (close ? .083 : .032);
      final pos =
          frame.base +
          Offset((x + sway) * w, (y - 1) * h * (.25 + .75 * _curve(p / .48)));
      final strength =
          math.sin(travel * math.pi) *
          (.66 + .31 * math.sin(drift + phase * 3));
      final scale = math.max(.6, frame.edge / 500);
      final r = scale * (.55 + rand.nextDouble() * 1.2);
      if (close ? !fall : !dust) continue;
      brush.color = (i % 3 == 0 ? _hot : _light).withValues(alpha: strength);
      if (close) {
        _haze(c, pos, r * 10, r * 8, _amber, strength * .38 * glow);
        c.save();
        c.translate(pos.dx, pos.dy);
        c.rotate(drift + phase * 2);
        c.scale(r * (.36 + math.cos(phase * 3 + drift).abs()), r);
        final leaf = Path()
          ..moveTo(-3, 0)
          ..quadraticBezierTo(-1, -2, 3, 0)
          ..quadraticBezierTo(1, 2, -3, 0);
        c.drawPath(leaf, brush);
        c.restore();
      } else {
        if (i % 6 == 1) {
          _haze(c, pos, r * 7, r * 7, _light, strength * .55 * glow);
        }
        c.drawCircle(pos, r, brush);
      }
    }
  }

  @override
  bool shouldRepaint(_Fireflies old) =>
      old.p != p ||
      old.glow != glow ||
      old.dust != dust ||
      old.fall != fall ||
      old.trails != trails ||
      old.rig != rig ||
      old.clock != clock;
}

/// The debug override belongs to this route. No model call or memory write.
class MossMemoryTree extends StatefulWidget {
  const MossMemoryTree({
    super.key,
    required this.growth,
    required this.debug,
    required this.onHistory,
    required this.toolbar,
    required this.sidebars,
    required this.wide,
  });
  final double growth;
  final Widget toolbar, sidebars;
  final bool wide;
  final bool debug;
  final VoidCallback onHistory;
  @override
  State<MossMemoryTree> createState() => _MemoryTreeState();
}

class _MemoryTreeState extends State<MossMemoryTree>
    with TickerProviderStateMixin, WidgetsBindingObserver {
  late final _clock = AnimationController(
    vsync: this,
    duration: const Duration(seconds: 16),
  );
  late final _age = AnimationController(
    vsync: this,
    duration: const Duration(seconds: 20),
    // Explicit preview playback keeps its timeline even with reduced motion.
    animationBehavior: AnimationBehavior.preserve,
    value: widget.growth,
  );
  AssetBundle? _bundle;
  late Future<_Branches> _model;
  bool _playing = false;
  bool _frozen = false;
  bool _dust = true;
  bool _fall = true;
  bool _trails = true;
  bool _night = true;
  double _intensity = 1;
  bool _reduce = false;
  bool _visible = false;
  bool _started = false;
  bool _running = true;
  bool _focus = false;
  String tr(String zh, String en, String fr) =>
      switch (Localizations.localeOf(context).languageCode) {
        'zh' => zh,
        'fr' => fr,
        _ => en,
      };
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
    _running =
        WidgetsBinding.instance.lifecycleState == AppLifecycleState.resumed;
    _age.addStatusListener(_complete);
  }

  void _complete(AnimationStatus status) {
    if (status == AnimationStatus.completed && _playing && mounted) {
      setState(() => _playing = false);
    }
  }

  @override
  void reassemble() {
    super.reassemble();
    // Flutter evicts changed assets before reassembling the widget tree.
    // Reacquire the parsed paths from the same bundle as the updated image.
    _bundle = null;
  }

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final reduce = MediaQuery.disableAnimationsOf(context);
    if (reduce && !_reduce) {
      _playing = false;
      _frozen = false;
    }
    _reduce = reduce;
    _visible =
        TickerMode.valuesOf(context).enabled &&
        (ModalRoute.isCurrentOf(context) ?? true);
    _animate();
  }

  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _running = state == AppLifecycleState.resumed;
    _animate();
  }

  @override
  void didUpdateWidget(MossMemoryTree oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.debug != oldWidget.debug) {
      _clock.stop();
      _playing = false;
      _frozen = false;
      _focus = false;
      _dust = true;
      _fall = _trails = _night = true;
      _intensity = 1;
      _age.value = widget.growth;
    }
    if (!widget.debug && widget.growth != oldWidget.growth) {
      _age.stop();
      _clock.reset();
      _started = false;
    }
    _animate();
  }

  void _animate() {
    if (!_visible || !_running || _frozen) {
      _clock.stop();
      _age.stop();
      return;
    }
    if (widget.debug) {
      final moving = !_reduce && (_dust || _fall || _trails || _intensity > 0);
      if (!_clock.isAnimating && moving) _clock.repeat();
      if (!moving) _clock.stop();
      if (!_playing) _age.stop();
      if (_playing && !_age.isAnimating) _age.forward();
    } else if (_reduce) {
      _clock.stop();
      _age.value = widget.growth;
    } else {
      if (!_age.isAnimating && _age.value != widget.growth) {
        _age.animateTo(
          widget.growth,
          duration: const Duration(milliseconds: 1150),
          curve: Curves.easeInOutCubic,
        );
      }
      if (!_started) {
        _clock.reset();
        _started = true;
      }
      if (_clock.isAnimating) return;
      if (!_clock.isCompleted) _clock.forward();
    }
  }

  void _change(VoidCallback callback) {
    setState(callback);
    _animate();
  }

  @override
  void dispose() {
    WidgetsBinding.instance.removeObserver(this);
    _clock.dispose();
    _age.dispose();
    super.dispose();
  }

  Widget _toggle(String text, bool active, VoidCallback? tap, {String? id}) =>
      MemoryPill(
        key: id == null ? null : ValueKey(id),
        onPressed: tap,
        selected: active,
        scenic: true,
        icon: active ? const Icon(Icons.check_rounded, size: 15) : null,
        child: Text(text),
      );

  Widget _controls() {
    return Container(
      constraints: const BoxConstraints(maxWidth: 930),
      margin: const EdgeInsets.fromLTRB(12, 0, 12, 10),
      decoration: MemoryInk.shell(radius: 25),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(16, 4, 16, 8),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            AnimatedBuilder(
              animation: _age,
              builder: (context, _) => Row(
                children: [
                  Text(
                    tr('生长预览', 'Growth', 'Aperçu'),
                    style: const TextStyle(color: Colors.white),
                  ),
                  Expanded(
                    child: MemoryRange(
                      key: const ValueKey('moss-tree-age'),
                      value: _age.value,
                      label: tr('树形', 'Growth', 'Arbre'),
                      onChanged: (v) {
                        _change(() {
                          _playing = false;
                          _age.value = v;
                        });
                      },
                    ),
                  ),
                  ExcludeSemantics(
                    child: Text(
                      MemoryRange.percent(_age.value),
                      style: const TextStyle(
                        color: Colors.white,
                        fontFeatures: [ui.FontFeature.tabularFigures()],
                      ),
                    ),
                  ),
                ],
              ),
            ),
            Wrap(
              spacing: 6,
              alignment: WrapAlignment.center,
              children: [
                _toggle(
                  _playing
                      ? tr('暂停生长', 'Stop growth', 'Arrêter')
                      : tr('播放生长', 'Play growth', 'Croissance'),
                  _playing,
                  () => _change(() {
                    if (_playing) {
                      _age.stop();
                      _playing = false;
                    } else {
                      _frozen = false;
                      if (_age.value >= .999) _age.reset();
                      _playing = true;
                    }
                  }),
                  id: 'moss-tree-play',
                ),
                _toggle(
                  _frozen
                      ? tr('继续', 'Resume', 'Reprendre')
                      : tr('定格', 'Freeze', 'Figer'),
                  _frozen,
                  _reduce && !_playing && !_frozen
                      ? null
                      : () => _change(() => _frozen = !_frozen),
                ),
                _toggle(
                  tr('夜雾', 'Valley', 'Vallée'),
                  _night,
                  () => _change(() => _night = !_night),
                ),
                _toggle(
                  tr('流光', 'Sap', 'Sève'),
                  _trails,
                  () => _change(() => _trails = !_trails),
                ),
                _toggle(
                  tr('落叶', 'Leaves', 'Feuilles'),
                  _fall,
                  () => _change(() => _fall = !_fall),
                ),
                _toggle(
                  tr('光尘', 'Dust', 'Poussière'),
                  _dust,
                  () => _change(() => _dust = !_dust),
                ),
                _toggle(
                  tr('光晕', 'Glow', 'Lueur'),
                  _intensity > 0,
                  () => _change(() => _intensity = _intensity > 0 ? 0 : 1),
                ),
                _toggle(
                  tr('放大', 'Enlarge', 'Agrandir'),
                  _focus,
                  () => _change(() => _focus = !_focus),
                ),
                _toggle(
                  tr('还原', 'Reset', 'Rétablir'),
                  false,
                  () => _change(() {
                    _playing = false;
                    _age.value = widget.growth;
                    _focus = false;
                    _frozen = false;
                    _dust = true;
                    _fall = _trails = _night = true;
                    _intensity = 1;
                    _clock.reset();
                  }),
                ),
              ],
            ),
          ],
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final bundle = DefaultAssetBundle.of(context);
    if (!identical(_bundle, bundle)) {
      _bundle = bundle;
      _model = _Branches.load(bundle);
    }
    final scene = LayoutBuilder(
      builder: (context, box) {
        final sceneH = box.maxHeight;
        // Keep the background full-bleed but reserve a clear central stage.
        final stageW = widget.wide && !_focus
            ? box.maxWidth * .55
            : box.maxWidth;
        final h = sceneH;
        final scale = MediaQuery.devicePixelRatioOf(context);
        final nightWidth = memoryNightWidth(
          context,
          Size(box.maxWidth, sceneH),
        );
        final width = math.min(
          1254,
          _focus
              ? 1254
              : (math.min(stageW * .875, h * .792) * scale / 96).ceil() * 96,
        );
        final view = Size(stageW, h);
        return SizedBox(
          height: sceneH,
          width: double.infinity,
          child: ClipRect(
            child: ColoredBox(
              color: _night || Theme.of(context).brightness == Brightness.dark
                  ? const Color(0xff081526)
                  : const Color(0xffe1ecf7),
              child: FutureBuilder<_Branches>(
                future: _model,
                builder: (context, snapshot) {
                  if (snapshot.hasError) {
                    return Center(
                      child: Text(
                        '${snapshot.error}',
                        style: const TextStyle(color: Colors.white),
                      ),
                    );
                  }
                  if (!snapshot.hasData || width <= 0) {
                    return const SizedBox.shrink();
                  }
                  final rig = snapshot.requireData;
                  final scene = Stack(
                    fit: StackFit.expand,
                    children: [
                      if (_night)
                        RepaintBoundary(
                          child: Image.asset(
                            '${_folder}night.webp',
                            cacheWidth: nightWidth,
                            fit: BoxFit.cover,
                            alignment: const Alignment(0, .706),
                            excludeFromSemantics: true,
                            gaplessPlayback: true,
                          ),
                        ),
                      Positioned(
                        top: 0,
                        left: (box.maxWidth - stageW) / 2,
                        width: stageW,
                        height: h,
                        child: AnimatedBuilder(
                          animation: _age,
                          child: Image.asset(
                            '${_folder}world.webp',
                            cacheWidth: width,
                            fit: BoxFit.fill,
                            excludeFromSemantics: true,
                            filterQuality: FilterQuality.medium,
                            gaplessPlayback: true,
                          ),
                          builder: (context, art) {
                            final p = _age.value;
                            final frame = _Frame(view, p);
                            return Stack(
                              fit: StackFit.expand,
                              children: [
                                CustomPaint(painter: _Wood(rig, p, _intensity)),
                                Positioned.fromRect(
                                  rect: frame.bounds,
                                  child: RepaintBoundary(
                                    child: p >= 1
                                        ? art
                                        : ClipPath(
                                            clipper: _GrowthClip(rig, p),
                                            child: art,
                                          ),
                                  ),
                                ),
                                if (p < .78)
                                  CustomPaint(
                                    painter: _Foliage(rig, p, _intensity),
                                  ),
                                RepaintBoundary(
                                  child: IgnorePointer(
                                    child: CustomPaint(
                                      painter: _Fireflies(
                                        rig,
                                        p,
                                        _intensity,
                                        _dust,
                                        _fall,
                                        _trails,
                                        _clock,
                                      ),
                                    ),
                                  ),
                                ),
                              ],
                            );
                          },
                        ),
                      ),
                      if (!widget.debug)
                        Align(
                          alignment: Alignment.center,
                          child: MossPress(
                            key: const ValueKey('moss-tree-history'),
                            sceneGlow: const Color(0xffffd789),
                            label: tr('成长记录', 'Growth history', 'Historique'),
                            onTap: widget.onHistory,
                            child: SizedBox(
                              width: math.min(stageW * .89, h * .83),
                              height: h * .84,
                            ),
                          ),
                        ),
                    ],
                  );
                  return _focus
                      ? InteractiveViewer(
                          minScale: 1,
                          maxScale: 4,
                          child: scene,
                        )
                      : scene;
                },
              ),
            ),
          ),
        );
      },
    );
    final body = Stack(
      fit: StackFit.expand,
      children: [
        scene,
        const IgnorePointer(
          child: DecoratedBox(
            decoration: BoxDecoration(
              gradient: LinearGradient(
                begin: Alignment.topCenter,
                end: Alignment.bottomCenter,
                colors: [
                  Color(0x80030c18),
                  Colors.transparent,
                  Colors.transparent,
                  Color(0x74041120),
                ],
                stops: [0, .18, .8, 1],
              ),
            ),
          ),
        ),
        if (widget.wide && !_focus)
          Positioned.fill(top: 70, bottom: 12, child: widget.sidebars),
        Align(alignment: Alignment.topCenter, child: widget.toolbar),
      ],
    );
    if (widget.wide) {
      return ColoredBox(
        color: const Color(0xff081321),
        child: Column(
          children: [
            Expanded(child: body),
            if (widget.debug)
              ConstrainedBox(
                constraints: BoxConstraints(
                  maxHeight: MediaQuery.sizeOf(context).height * .31,
                ),
                child: SingleChildScrollView(
                  primary: false,
                  child: _controls(),
                ),
              ),
          ],
        ),
      );
    }
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        SizedBox(
          height: (MediaQuery.sizeOf(context).width * .97).clamp(340.0, 430.0),
          child: body,
        ),
        if (widget.debug) _controls(),
        if (!_focus) widget.sidebars,
      ],
    );
  }
}
