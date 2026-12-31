// ignore_for_file: file_names

// The polygon geometry in this file follows the M3 Expressive shape definitions
// from m3e_core (MIT licensed; see m3e_shapes/LICENSE).
import 'dart:math' as math;

import 'package:vector_math/vector_math_64.dart';

import 'm3e_shapes/shapes.dart' show Matrix4PointTransformer;
import 'm3e_shapes/shapes.dart' as polygon;

enum _LoadingShape {
  softBurst,
  c9SidedCookie,
  pentagon,
  pill,
  sunny,
  c4SidedCookie,
  oval,
}

extension on _LoadingShape {
  polygon.RoundedPolygon get polygonShape => switch (this) {
    _LoadingShape.softBurst => _customPolygon([
      const _PointNRound(
        polygon.Point(0.193, 0.277),
        polygon.CornerRounding(radius: 0.053),
      ),
      const _PointNRound(
        polygon.Point(0.176, 0.055),
        polygon.CornerRounding(radius: 0.053),
      ),
    ], 10).normalized(),
    _LoadingShape.c9SidedCookie => polygon.RoundedPolygon.star(
      numVerticesPerRadius: 9,
      innerRadius: 0.8,
      rounding: const polygon.CornerRounding(radius: 0.5),
    ).transformed(
      (Matrix4.identity()..rotateZ(-math.pi / 2)).asPointTransformer(),
    ).normalized(),
    _LoadingShape.pentagon => _customPolygon(
      [
        const _PointNRound(
          polygon.Point(0.5, -0.009),
          polygon.CornerRounding(radius: 0.172),
        ),
        const _PointNRound(
          polygon.Point(1.03, 0.365),
          polygon.CornerRounding(radius: 0.164),
        ),
        const _PointNRound(
          polygon.Point(0.828, 0.97),
          polygon.CornerRounding(radius: 0.169),
        ),
      ],
      1,
      mirroring: true,
    ).normalized(),
    _LoadingShape.pill => _customPolygon(
      [
        const _PointNRound(
          polygon.Point(0.961, 0.039),
          polygon.CornerRounding(radius: 0.426),
        ),
        const _PointNRound(polygon.Point(1.001, 0.428)),
        const _PointNRound(
          polygon.Point(1, 0.609),
          polygon.CornerRounding(radius: 1),
        ),
      ],
      2,
      mirroring: true,
    ).normalized(),
    _LoadingShape.sunny => polygon.RoundedPolygon.star(
      numVerticesPerRadius: 8,
      innerRadius: 0.8,
      rounding: const polygon.CornerRounding(radius: 0.15),
    ).normalized(),
    _LoadingShape.c4SidedCookie => _customPolygon([
      const _PointNRound(
        polygon.Point(1.237, 1.236),
        polygon.CornerRounding(radius: 0.258),
      ),
      const _PointNRound(
        polygon.Point(0.5, 0.918),
        polygon.CornerRounding(radius: 0.233),
      ),
    ], 4).normalized(),
    _LoadingShape.oval => polygon.RoundedPolygon.circle().transformed(
      (Matrix4.identity()
            ..rotateZ(-math.pi / 4)
            ..scaleByVector3(Vector3(1, 0.64, 1)))
          .asPointTransformer(),
    ).normalized(),
  };
}

class _PointNRound {
  const _PointNRound(
    this.point, [
    this.rounding = polygon.CornerRounding.unrounded,
  ]);

  final polygon.Point point;
  final polygon.CornerRounding rounding;
}

polygon.RoundedPolygon _customPolygon(
  List<_PointNRound> points,
  int repetitions, {
  polygon.Point center = const polygon.Point(0.5, 0.5),
  bool mirroring = false,
}) {
  final actualPoints = _repeatPoints(points, repetitions, center, mirroring);
  final vertices = List<double>.filled(actualPoints.length * 2, 0);
  final rounding = List<polygon.CornerRounding>.filled(
    actualPoints.length,
    polygon.CornerRounding.unrounded,
  );
  for (var index = 0; index < actualPoints.length; index++) {
    final point = actualPoints[index];
    vertices[index * 2] = point.point.x;
    vertices[index * 2 + 1] = point.point.y;
    rounding[index] = point.rounding;
  }
  return polygon.RoundedPolygon.fromVertices(
    vertices,
    perVertexRounding: rounding,
    centerX: center.x,
    centerY: center.y,
  );
}

List<_PointNRound> _repeatPoints(
  List<_PointNRound> points,
  int repetitions,
  polygon.Point center,
  bool mirroring,
) {
  final result = <_PointNRound>[];
  if (mirroring) {
    final measures = points.map((point) {
      final offset = point.point - center;
      return (angle: offset.angleRadians, distance: offset.getDistance());
    }).toList();
    final actualRepetitions = repetitions * 2;
    final sectionAngle = math.pi * 2 / actualRepetitions;
    for (var repetition = 0; repetition < actualRepetitions; repetition++) {
      for (var index = 0; index < points.length; index++) {
        final pointIndex = repetition.isEven ? index : points.length - 1 - index;
        if (pointIndex > 0 || repetition.isEven) {
          final angle = sectionAngle * repetition +
              (repetition.isEven
                  ? measures[pointIndex].angle
                  : sectionAngle -
                        measures[pointIndex].angle +
                        2 * measures[0].angle);
          final point = polygon.Point(math.cos(angle), math.sin(angle)) *
                  measures[pointIndex].distance +
              center;
          result.add(_PointNRound(point, points[pointIndex].rounding));
        }
      }
    }
  } else {
    for (var index = 0; index < points.length * repetitions; index++) {
      final point = points[index % points.length].point.rotate(
        (index ~/ points.length) * 360 / repetitions,
        center: center,
      );
      result.add(_PointNRound(point, points[index % points.length].rounding));
    }
  }
  return result;
}

const List<_LoadingShape> _m3ExpressiveLoadingShapes = <_LoadingShape>[
  _LoadingShape.softBurst,
  _LoadingShape.c9SidedCookie,
  _LoadingShape.pentagon,
  _LoadingShape.pill,
  _LoadingShape.sunny,
  _LoadingShape.c4SidedCookie,
  _LoadingShape.oval,
];

List<polygon.RoundedPolygon> createM3ExpressiveLoadingPolygons() =>
    _m3ExpressiveLoadingShapes.map((shape) => shape.polygonShape).toList();
