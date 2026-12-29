// ignore_for_file: file_names

import 'dart:async';
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../main/MainLayoutController.dart';
import '../components/SettingsSatinControls.dart';
import 'PerformanceCapture.dart';

part 'PerformanceDetails.dart';
part 'PerformanceOverview.dart';

enum _Tab { overview, calls, threads, timeline }

/// Controls the selected Core. Leaving this settings category does not stop recording.
class PerformancePanel extends StatefulWidget {
  const PerformancePanel({
    super.key,
    this.clients = const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge()),
  });
  final GeneratedCoreProxyClients clients;

  /// Creates a view-local inspector for the process recording.
  @override
  State<PerformancePanel> createState() => _PerformancePanelState();
}

class _PerformancePanelState extends State<PerformancePanel>
    with WidgetsBindingObserver {
  ProfileRow? _report;
  _Tab _tab = _Tab.overview;
  Timer? _refresh;
  bool _visible = false;
  bool _foreground = true;
  bool _deep = false;
  bool _frozen = false;
  bool _busy = false;
  String? _error;
  int _version = 0;

  bool get _recording => _report?['state'] == 'recording';
  bool get _idle => _report?['state'] == 'idle';

  /// Observes app visibility solely to stop preview traffic in the background.
  @override
  void initState() {
    super.initState();
    WidgetsBinding.instance.addObserver(this);
  }

  /// Refreshes once on re-entry, including when a CLI started or stopped the recorder.
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    final visible = MainScreenActivityScope.isCurrentScreenOf(context);
    if (_visible == visible) return;
    _visible = visible;
    _visibilityChanged();
  }

  /// Suspends polling offstage without changing the Core's sampling policy.
  @override
  void didChangeAppLifecycleState(AppLifecycleState state) {
    _foreground = state == AppLifecycleState.resumed;
    _visibilityChanged();
  }

  /// Maintains at most one scheduled refresh while the inspector is visible.
  void _visibilityChanged() {
    _refresh?.cancel();
    if (_visible && _foreground && !_busy && !_frozen) {
      unawaited(_run('status', automatic: true));
    }
  }

  /// Releases view resources without discarding a session owned by Core.
  @override
  void dispose() {
    _refresh?.cancel();
    WidgetsBinding.instance.removeObserver(this);
    super.dispose();
  }

  /// Ignores late preview responses when the user has issued a newer action.
  Future<void> _run(String action, {bool automatic = false}) async {
    if (_busy) return;
    final version = ++_version;
    _refresh?.cancel();
    final hz = View.of(context).display.refreshRate;
    if (!automatic) setState(() => _busy = true);
    try {
      final report = await readPerformance(
        widget.clients,
        action,
        deep: action == 'start' && _deep,
      );
      if (version != _version) return;
      final frames = ClientFrames.instance;
      frames.sync(report, hz);
      if (!mounted) return;
      report['clientFrames'] = frames.snapshot();
      setState(() {
        _report = report;
        _error = null;
        _frozen = action == 'dump';
        if (action == 'clear') _tab = _Tab.overview;
      });
    } catch (error) {
      if (mounted && version == _version) {
        setState(() => _error = error.toString());
      }
    } finally {
      if (mounted && version == _version) {
        if (!automatic) setState(() => _busy = false);
        _schedule();
      }
    }
  }

  /// Starts the next preview after completion so a slow remote Core cannot build a queue.
  void _schedule() {
    if (_visible && _foreground && _recording && !_frozen && _error == null) {
      _refresh = Timer(
        const Duration(seconds: 2),
        () => _run('status', automatic: true),
      );
    }
  }

  /// Exports the exact frozen view or asks Core for its full current recording.
  Future<void> _export(bool trace) async {
    if (_busy) return;
    _version++;
    _refresh?.cancel();
    setState(() => _busy = true);
    try {
      final report = _frozen || !_recording
          ? _report!
          : await readPerformance(widget.clients, 'export');
      if (!mounted) return;
      if (report['state'] == 'idle') throw StateError(context.l10n.perfIdle);
      if (!_frozen && _recording) {
        report['clientFrames'] = ClientFrames.instance.snapshot();
      }
      final saved = await savePerformance(report, trace: trace);
      if (mounted && saved != null) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text(context.l10n.savedTo(saved))));
      }
    } catch (error) {
      if (mounted) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('$error')));
      }
    } finally {
      if (mounted) {
        setState(() => _busy = false);
        _schedule();
      }
    }
  }

  /// Keeps controls, section switches and long lists on a single lazy scroll surface.
  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    final report = _report;
    if (report == null && _error == null) {
      return const Center(child: CircularProgressIndicator());
    }
    return ListView(
      padding: const EdgeInsets.fromLTRB(12, 12, 12, 32),
      children: [
        if (_error != null)
          SatinSectionCard(
            title: l.perfTitle,
            icon: Icons.error_outline,
            children: [
              SelectableText(_error!),
              const SizedBox(height: 10),
              SatinModalActionButton(
                label: l.retry,
                onPressed: () => _run('status'),
                icon: Icons.refresh,
              ),
            ],
          ),
        if (report != null) ...[
          _controls(context, report),
          if (!_idle) ...[
            SatinSegmentedControl<_Tab>(
              value: _tab,
              items: [
                (value: _Tab.overview, icon: null, label: l.perfOverview),
                (value: _Tab.calls, icon: null, label: l.perfCalls),
                (value: _Tab.threads, icon: null, label: l.perfThreads),
                (value: _Tab.timeline, icon: null, label: l.perfTimeline),
              ],
              onChanged: (value) => setState(() => _tab = value),
            ),
            const SizedBox(height: 10),
          ],
          if (_idle)
            _LifetimeCard(report: report)
          else
            switch (_tab) {
              _Tab.overview => _Overview(report: report),
              _Tab.calls => _CallInspector(report: report),
              _Tab.threads => _ThreadInspector(report: report),
              _Tab.timeline => _Timeline(report: report),
            },
          SatinCollapsibleSectionCard(
            title: l.perfExport,
            icon: Icons.terminal_rounded,
            initiallyExpanded: _idle,
            children: [
              if (!_idle) ...[
                _caption(context, l.perfPrivacy),
                const SizedBox(height: 10),
                _saveButtons(),
                const SizedBox(height: 12),
              ],
              _caption(context, l.perfExternal),
              const SizedBox(height: 8),
              const _CodeBlock(
                'operit2 cli perf start deep\noperit2 cli perf mark\noperit2 cli perf dump --json > snapshot.json\noperit2 cli perf stop --json > report.json',
              ),
              const SizedBox(height: 8),
              _caption(context, l.perfWindow),
            ],
          ),
        ],
      ],
    );
  }

  /// Presents controls for the current session state and makes a captured view explicit.
  Widget _controls(BuildContext context, ProfileRow report) {
    final l = context.l10n;
    final scheme = Theme.of(context).colorScheme;
    final title = _idle
        ? l.perfIdle
        : '${_recording ? l.perfRecording : l.perfStopped}   ${_elapsed(report['elapsedUs'] ~/ 1000)}';
    final samples = profileRows(report, 'samples');
    final issue = report['error'] ?? samples.lastOrNull?['error'];
    return SatinSectionCard(
      title: title,
      icon: _recording
          ? Icons.fiber_manual_record
          : Icons.monitor_heart_outlined,
      action: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          if (_busy)
            const SizedBox.square(
              dimension: 16,
              child: CircularProgressIndicator(strokeWidth: 2),
            ),
          if (!_busy && !_idle)
            PopupMenuButton<bool>(
              tooltip: l.perfExport,
              icon: const Icon(Icons.ios_share_rounded, size: 18),
              onSelected: _export,
              itemBuilder: (_) => const [
                PopupMenuItem(value: false, child: Text('JSON')),
                PopupMenuItem(
                  value: true,
                  child: Text('Perfetto · Trace JSON'),
                ),
              ],
            ),
          IconButton(
            tooltip: l.refresh,
            onPressed: _busy ? null : () => _run('status'),
            icon: const Icon(Icons.refresh_rounded, size: 18),
          ),
        ],
      ),
      children: [
        if (_idle) ...[
          _caption(context, l.perfIntro),
          const SizedBox(height: 8),
          SatinSwitchTile(
            icon: Icons.layers_outlined,
            title: l.perfDeep,
            subtitle: l.perfDeepHint,
            value: _deep,
            onChanged: (v) => setState(() => _deep = v),
          ),
          const SizedBox(height: 10),
        ],
        if (!_idle) ...[
          _Metrics(
            values: [
              (l.perfSamples, '${report['sampleCount']}'),
              (l.perfActive, '${report['active']}'),
              (l.perfCompleted, '${report['completed']}'),
              if (report['dropped'] != 0)
                (l.perfDropped, '${report['dropped']}'),
            ],
          ),
          const SizedBox(height: 10),
          if (_frozen)
            Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: Text(
                l.perfFrozen,
                style: TextStyle(color: scheme.primary, fontSize: 12),
              ),
            ),
          if (issue != null)
            Padding(
              padding: const EdgeInsets.only(bottom: 8),
              child: Text(
                '$issue',
                style: TextStyle(color: scheme.error, fontSize: 12),
              ),
            ),
        ],
        Wrap(
          spacing: 8,
          runSpacing: 8,
          children: [
            if (_idle)
              SatinModalActionButton(
                label: l.perfStart,
                icon: Icons.fiber_manual_record,
                primary: true,
                onPressed: _busy ? null : () => _run('start'),
              ),
            if (_idle && report['lastHeartbeat'] != null)
              SatinModalActionButton(
                label: l.perfReset,
                icon: Icons.delete_outline,
                onPressed: _busy ? null : () => _run('clear'),
              ),
            if (_recording) ...[
              SatinModalActionButton(
                label: l.stop,
                icon: Icons.stop_rounded,
                destructive: true,
                onPressed: _busy ? null : () => _run('stop'),
              ),
              SatinModalActionButton(
                label: _frozen ? l.resume : l.perfDump,
                icon: _frozen
                    ? Icons.play_arrow_rounded
                    : Icons.center_focus_strong,
                primary: true,
                onPressed: _busy
                    ? null
                    : () => _run(_frozen ? 'status' : 'dump'),
              ),
              if (!_frozen)
                SatinModalActionButton(
                  label: l.perfMark,
                  icon: Icons.flag_outlined,
                  tonal: true,
                  onPressed: _busy ? null : () => _run('mark'),
                ),
            ],
            if (!_idle && !_recording) ...[
              _saveButtons(),
              SatinModalActionButton(
                label: l.clear,
                icon: Icons.delete_outline,
                onPressed: _busy ? null : () => _run('clear'),
              ),
            ],
          ],
        ),
        if (!_idle && !_recording)
          Padding(
            padding: const EdgeInsets.only(top: 9),
            child: _caption(context, l.perfPrivacy),
          ),
        if (!_idle && _recording)
          Padding(
            padding: const EdgeInsets.only(top: 9),
            child: _caption(
              context,
              [
                if (report['deep'] == true) l.perfDeep,
                if (samples.lastOrNull?['pid'] != null)
                  'PID ${samples.last['pid']}',
                '${l.perfMark} × ${(report['marks'] as List).length}',
                '${l.perfLastBeat} ${_time(samples.lastOrNull?['atMs'])}',
              ].join('  ·  '),
            ),
          ),
      ],
    );
  }

  /// Offers raw capture data and a timeline that opens directly in Perfetto.
  Widget _saveButtons() => Wrap(
    spacing: 8,
    runSpacing: 8,
    children: [
      SatinModalActionButton(
        label: 'JSON',
        icon: Icons.download_rounded,
        primary: true,
        onPressed: _busy ? null : () => _export(false),
      ),
      SatinModalActionButton(
        label: 'Perfetto',
        icon: Icons.timeline_rounded,
        tonal: true,
        onPressed: _busy ? null : () => _export(true),
      ),
    ],
  );
}

/// Formats a local timestamp for correlation with app logs.
String _time(int? ms) => ms == null
    ? '—'
    : DateTime.fromMillisecondsSinceEpoch(ms).toString().substring(11, 23);

/// Shows hours without wrapping when the process runs for several days.
String _elapsed(int ms) {
  final d = Duration(milliseconds: ms);
  return [
    d.inHours,
    d.inMinutes.remainder(60),
    d.inSeconds.remainder(60),
  ].map((v) => v.toString().padLeft(2, '0')).join(':');
}

/// Preserves microsecond resolution for short calls and shows long waits in seconds.
String _duration(num? us) => switch (us) {
  null => '—',
  >= 1000000 => '${(us / 1000000).toStringAsFixed(2)} s',
  >= 1000 => '${(us / 1000).toStringAsFixed(1)} ms',
  _ => '$us µs',
};

/// Formats a rate relative to one CPU core, including multi-core values above 100%.
String _cpu(num? rate) => rate == null ? '—' : '${rate.toStringAsFixed(1)}%';

/// Distinguishes an absent process memory reading from zero usage.
String _memory(num? bytes) =>
    bytes == null ? '—' : '${(bytes / 1048576).toStringAsFixed(1)} MiB';

/// Uses the settings theme's secondary text for units and measurement notes.
Widget _caption(BuildContext context, String text) => Text(
  text,
  style: Theme.of(context).textTheme.bodySmall?.copyWith(
    color: Theme.of(context).colorScheme.onSurfaceVariant,
    height: 1.4,
  ),
);

/// Reflows the metric strip at narrow widths and with large accessibility text.
class _Metrics extends StatelessWidget {
  const _Metrics({required this.values});
  final List<(String, String)> values;

  /// Sizes columns from the available detail pane instead of the device width.
  @override
  Widget build(BuildContext context) => LayoutBuilder(
    builder: (context, box) {
      final theme = Theme.of(context);
      final columns =
          (box.maxWidth / MediaQuery.textScalerOf(context).scale(88))
              .floor()
              .clamp(1, values.length);
      return Wrap(
        runSpacing: 10,
        children: [
          for (final (name, value) in values)
            SizedBox(
              width: box.maxWidth / columns,
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  _caption(context, name),
                  const SizedBox(height: 2),
                  Text(
                    value,
                    style: theme.textTheme.titleSmall?.copyWith(
                      fontFeatures: const [FontFeature.tabularFigures()],
                      fontWeight: FontWeight.w600,
                    ),
                  ),
                ],
              ),
            ),
        ],
      );
    },
  );
}

class _CodeBlock extends StatelessWidget {
  const _CodeBlock(this.text);
  final String text;

  /// Keeps stack frames and commands selectable on both desktop and touch screens.
  @override
  Widget build(BuildContext context) => Container(
    width: double.infinity,
    padding: const EdgeInsets.all(10),
    decoration: BoxDecoration(
      color: SettingsSatinPalette.of(Theme.of(context)).trackFill,
      borderRadius: BorderRadius.circular(9),
    ),
    child: SelectableText(
      text,
      style: const TextStyle(
        fontFamily: 'monospace',
        fontSize: 11.5,
        height: 1.5,
      ),
    ),
  );
}
