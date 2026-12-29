// ignore_for_file: file_names

import 'dart:collection';
import 'dart:convert';
import 'dart:ui' show FramePhase, FrameTiming;

import 'package:flutter/scheduler.dart';
import 'package:file_selector_platform_interface/file_selector_platform_interface.dart';

import '../../../../core/host/FileSaveService.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';

typedef ProfileRow = Map<String, dynamic>;

/// Reads a list from a versioned Core recording without converting null counters to zero.
List<ProfileRow> profileRows(ProfileRow report, String key) =>
    (report[key] as List?)?.cast<ProfileRow>() ?? const [];

/// Connects to the selected Core through the same authenticated command route as the CLI.
Future<ProfileRow> readPerformance(
  GeneratedCoreProxyClients clients,
  String action, {
  bool deep = false,
}) async {
  final result = await clients.application.runCoreCommand(
    args: ['perf', action, if (deep) 'deep'],
  );
  if (result is! Map || result['stdout'] is! String) {
    throw const FormatException('Invalid profiler response');
  }
  if (result['stderr'] case final String message when message.isNotEmpty) {
    throw StateError(message);
  }
  final report = jsonDecode(result['stdout'] as String);
  if (report is! ProfileRow || report['version'] != 1) {
    throw const FormatException('Unsupported profiler version');
  }
  return report;
}

/// Keeps frame collection alive across settings navigation, independently of Core sampling.
class ClientFrames {
  static final instance = ClientFrames();
  final _slow = Queue<ProfileRow>();
  final _recent = Queue<ProfileRow>();
  int? _session;
  bool _listening = false;
  int _startUs = 0;
  int _budget = 0;
  int _count = 0;
  int _over = 0;
  int _maxBuild = 0;
  int _maxRaster = 0;

  /// Tracks only the local display, preserving a stopped recording until it is cleared.
  void sync(ProfileRow report, double refreshRate) {
    final session = report['startedMs'] as int?;
    final recording = report['state'] == 'recording';
    if (_listening && (!recording || session != _session)) {
      SchedulerBinding.instance.removeTimingsCallback(_onFrames);
      _listening = false;
    }
    if (session != _session) {
      _session = session;
      _recent.clear();
      _slow.clear();
      _count = _over = _maxBuild = _maxRaster = 0;
      _startUs = DateTime.now().microsecondsSinceEpoch;
    }
    if (recording && refreshRate > 0) {
      _budget = (1000000 / refreshRate).round();
      if (!_listening) {
        SchedulerBinding.instance.addTimingsCallback(_onFrames);
        _listening = true;
      }
    }
  }

  /// Captures the two pipeline stages and the wall-clock anchor from each engine batch.
  void _onFrames(List<FrameTiming> frames) {
    for (final frame in frames) {
      final finish = frame.timestampInMicroseconds(
        FramePhase.rasterFinishWallTime,
      );
      if (finish < _startUs) continue;
      final build = frame.buildDuration.inMicroseconds;
      final raster = frame.rasterDuration.inMicroseconds;
      _count++;
      if (build > _maxBuild) _maxBuild = build;
      if (raster > _maxRaster) _maxRaster = raster;
      final row = <String, dynamic>{
        'frame': frame.frameNumber,
        'finishUs': finish,
        'buildUs': build,
        'rasterUs': raster,
        'buildAtUs':
            finish -
            frame.timestampInMicroseconds(FramePhase.rasterFinish) +
            frame.timestampInMicroseconds(FramePhase.buildStart),
        'totalUs': frame.totalSpan.inMicroseconds,
        'budgetUs': _budget,
      };
      if (_recent.length == 600) _recent.removeFirst();
      _recent.add(row);
      if (build > _budget || raster > _budget) {
        _over++;
        if (_slow.length == 120) _slow.removeFirst();
        _slow.add(row);
      }
    }
  }

  /// Takes a stable view for inspection and export while the callback continues running.
  ProfileRow snapshot() => {
    'count': _count,
    'over': _over,
    'budgetUs': _budget,
    'maxBuildUs': _maxBuild,
    'maxRasterUs': _maxRaster,
    'recent': _recent.toList(),
    'slow': _slow.toList(),
  };
}

/// Emits Chrome trace events with separate async call lanes, OS counters and client stages.
ProfileRow performanceTrace(ProfileRow report) {
  final origin = (report['startedMs'] as int) * 1000;
  final frames = report['clientFrames'] as ProfileRow;
  final events = <ProfileRow>[];
  for (final sample in profileRows(report, 'samples')) {
    final args = {
      for (final key in ['cpu', 'rssBytes', 'wasmBytes', 'threadCount'])
        if (sample[key] != null) key: sample[key],
    };
    if (args.isNotEmpty) {
      events.add({
        'ph': 'C',
        'pid': 1,
        'tid': 0,
        'ts': sample['atMs'] * 1000,
        'name': 'Core',
        'args': args,
      });
    }
  }
  for (final event in [
    ...profileRows(report, 'lifecycle'),
    for (final ms in report['marks']) {'name': 'Mark', 'atMs': ms},
  ]) {
    events.add({
      'ph': 'i',
      's': 'p',
      'name': event['name'],
      'pid': 1,
      'tid': 0,
      'ts': event['atMs'] * 1000,
    });
  }
  for (final call in profileRows(report, 'calls')) {
    final start = origin + (call['startUs'] as int);
    final event = <String, dynamic>{
      'pid': 1,
      'tid': call['tid'] ?? 0,
      'name': call['name'],
      'id': call['id'],
      'cat': call['kind'],
    };
    events.add({...event, 'ph': 'b', 'ts': start, 'args': call});
    events.add({
      ...event,
      'ph': 'e',
      'ts': start + (call['durationUs'] as int),
    });
  }
  final rendered = <int>{};
  for (final frame in [
    ...profileRows(frames, 'slow'),
    ...profileRows(frames, 'recent'),
  ]) {
    if (!rendered.add(frame['frame'] as int)) continue;
    events.add({
      'ph': 'X',
      'pid': 2,
      'tid': 1,
      'name': 'Flutter build',
      'ts': frame['buildAtUs'],
      'dur': frame['buildUs'],
    });
    events.add({
      'ph': 'X',
      'pid': 2,
      'tid': 2,
      'name': 'Flutter raster',
      'ts': frame['finishUs'] - frame['rasterUs'],
      'dur': frame['rasterUs'],
    });
  }
  events.sort((a, b) => (a['ts'] as int).compareTo(b['ts'] as int));
  return {'traceEvents': events, 'displayTimeUnit': 'ms'};
}

/// Saves a complete JSON document with the app's cross-platform destination picker.
Future<String?> savePerformance(ProfileRow report, {required bool trace}) {
  final data = trace ? performanceTrace(report) : report;
  return FileSaveService.saveBytes(
    bytes: utf8.encode(jsonEncode(data)),
    name:
        'operit-${trace ? 'trace' : 'performance'}-${report['startedMs']}.json',
    mimeType: 'application/json',
    acceptedTypeGroups: const [
      XTypeGroup(
        label: 'JSON',
        extensions: ['json'],
        mimeTypes: ['application/json'],
        uniformTypeIdentifiers: ['public.json'],
      ),
    ],
  );
}
