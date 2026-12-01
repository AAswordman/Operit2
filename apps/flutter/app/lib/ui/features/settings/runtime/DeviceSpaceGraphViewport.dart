// ignore_for_file: file_names

part of 'DeviceSpaceGraph.dart';

/// Owns camera gestures and device lookup; it never changes graph membership or connections.
class _GraphViewport extends StatefulWidget {
  const _GraphViewport({
    required this.layout,
    required this.topology,
    required this.selectedId,
    required this.onSelect,
    required this.child,
  });

  final _GraphLayout layout;
  final generated.RuntimeDeviceSpaceTopology topology;
  final String? selectedId;
  final ValueChanged<String> onSelect;
  final Widget child;

  /// Keeps the camera independent of live connection metadata rebuilds.
  @override
  State<_GraphViewport> createState() => _GraphViewportState();
}

class _GraphViewportState extends State<_GraphViewport> {
  static const _minScale = 0.12;
  static const _maxScale = 2.5;
  final _camera = TransformationController();
  Size? _viewport;
  Map<String, Offset>? _positions;
  String? _inspectedId;

  /// Releases the gesture controller when the topology scene is closed.
  @override
  void dispose() {
    _camera.dispose();
    super.dispose();
  }

  /// Centers one scene coordinate at a bounded scale.
  void _lookAt(Offset point, double scale) {
    final viewport = _viewport;
    if (viewport == null) return;
    final zoom = scale.clamp(_minScale, _maxScale);
    _camera.value = Matrix4.identity()
      ..setEntry(0, 0, zoom)
      ..setEntry(1, 1, zoom)
      ..setEntry(0, 3, viewport.width / 2 - point.dx * zoom)
      ..setEntry(1, 3, viewport.height / 2 - point.dy * zoom);
  }

  /// Focuses a device at a readable scale, including after a whole-network overview.
  void _focus(String id) {
    final point = widget.layout.topology[id];
    if (point == null) return;
    if (id == widget.topology.currentDeviceId) {
      final neighbors = <String>{id};
      for (final edge in widget.topology.connections) {
        if (edge.firstDeviceId == id) neighbors.add(edge.secondDeviceId);
        if (edge.secondDeviceId == id) neighbors.add(edge.firstDeviceId);
      }
      final bounds = _GraphLayout._bounds(
        neighbors.map((node) => widget.layout.topology[node]!),
      ).inflate(widget.layout.metrics.extent * 0.85);
      _lookAt(
        bounds.center,
        math
            .min(
              _viewport!.width / bounds.width,
              (_viewport!.height - 60) / bounds.height,
            )
            .clamp(0.65, 1.0),
      );
      return;
    }
    _lookAt(point, math.max(0.85, _camera.value.getMaxScaleOnAxis()));
  }

  /// Fits the complete scene only when the user explicitly requests an overview.
  void _overview() {
    final viewport = _viewport!;
    _lookAt(
      widget.layout.size.center(Offset.zero),
      math
          .min(
            viewport.width / widget.layout.size.width,
            viewport.height / widget.layout.size.height,
          )
          .clamp(_minScale, 1.0),
    );
  }

  /// Zooms around the current viewport center rather than the scene origin.
  void _zoom(double factor) => _lookAt(
    _camera.toScene(_viewport!.center(Offset.zero)),
    _camera.value.getMaxScaleOnAxis() * factor,
  );

  /// Preserves the inspected location across graph or viewport geometry changes.
  void _synchronizeCamera(Size viewport) {
    final focusChanged =
        _inspectedId != widget.selectedId && widget.selectedId != null;
    _inspectedId = widget.selectedId;
    if (_viewport == viewport &&
        identical(_positions, widget.layout.topology) &&
        !focusChanged) {
      return;
    }
    final first = _viewport == null;
    final oldCenter = first
        ? Offset.zero
        : _camera.toScene(_viewport!.center(Offset.zero));
    final anchor = widget.selectedId ?? widget.topology.currentDeviceId;
    final oldAnchor = _positions?[anchor];
    final nextAnchor = widget.layout.topology[anchor]!;
    final target = first
        ? nextAnchor
        : oldCenter + nextAnchor - (oldAnchor ?? nextAnchor);
    final scale = first ? 0.9 : _camera.value.getMaxScaleOnAxis();
    _viewport = viewport;
    _positions = widget.layout.topology;
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted) return;
      if (first || focusChanged) {
        _focus(anchor);
      } else {
        _lookAt(target, scale);
      }
    });
  }

  /// Searches the current snapshot and selects a result without performing network work.
  Future<void> _search() async {
    final id = await showModalBottomSheet<String>(
      context: context,
      isScrollControlled: true,
      useSafeArea: true,
      constraints: const BoxConstraints(maxWidth: 640),
      builder: (context) =>
          _GraphDeviceSearch(devices: widget.topology.devices),
    );
    if (!mounted || id == null || !widget.layout.topology.containsKey(id)) {
      return;
    }
    widget.onSelect(id);
    _focus(id);
  }

  /// Combines an unconstrained graph scene with a small fixed camera toolbar.
  @override
  Widget build(BuildContext context) {
    final copy = _GraphCopy(context);
    final scheme = Theme.of(context).colorScheme;
    return LayoutBuilder(
      builder: (context, constraints) {
        _synchronizeCamera(Size(constraints.maxWidth, constraints.maxHeight));
        return Stack(
          children: [
            Positioned.fill(
              child: InteractiveViewer(
                transformationController: _camera,
                constrained: false,
                alignment: Alignment.topLeft,
                boundaryMargin: const EdgeInsets.all(double.infinity),
                minScale: _minScale,
                maxScale: _maxScale,
                child: SizedBox.fromSize(
                  size: widget.layout.size,
                  child: widget.child,
                ),
              ),
            ),
            Positioned(
              top: 8,
              right: 8,
              child: Material(
                color: scheme.surfaceContainerHigh.withValues(alpha: 0.96),
                borderRadius: BorderRadius.circular(16),
                child: IconButtonTheme(
                  data: IconButtonThemeData(
                    style: IconButton.styleFrom(
                      fixedSize: const Size.square(44),
                      minimumSize: const Size.square(44),
                      tapTargetSize: MaterialTapTargetSize.shrinkWrap,
                    ),
                  ),
                  child: Row(
                    mainAxisSize: MainAxisSize.min,
                    children: [
                      IconButton(
                        tooltip: copy.searchDevices,
                        onPressed: _search,
                        icon: const Icon(Icons.search_rounded, size: 20),
                      ),
                      IconButton(
                        tooltip: copy.zoomOut,
                        onPressed: () => _zoom(1 / 1.25),
                        icon: const Icon(Icons.remove_rounded, size: 20),
                      ),
                      AnimatedBuilder(
                        animation: _camera,
                        builder: (context, _) => SizedBox(
                          width: 42,
                          child: Text(
                            '${(_camera.value.getMaxScaleOnAxis() * 100).round()}%',
                            textAlign: TextAlign.center,
                            style: Theme.of(context).textTheme.labelSmall,
                          ),
                        ),
                      ),
                      IconButton(
                        tooltip: copy.zoomIn,
                        onPressed: () => _zoom(1.25),
                        icon: const Icon(Icons.add_rounded, size: 20),
                      ),
                      IconButton(
                        tooltip: copy.fitGraph,
                        onPressed: _overview,
                        icon: const Icon(Icons.fit_screen_rounded, size: 20),
                      ),
                      IconButton(
                        tooltip: copy.locateLocal,
                        onPressed: () {
                          widget.onSelect(widget.topology.currentDeviceId);
                          _focus(widget.topology.currentDeviceId);
                        },
                        icon: const Icon(Icons.my_location_rounded, size: 20),
                      ),
                    ],
                  ),
                ),
              ),
            ),
            Positioned(
              left: 12,
              bottom: 8,
              child: IgnorePointer(
                child: Text(
                  copy.canvasHint,
                  style: Theme.of(context).textTheme.labelSmall?.copyWith(
                    color: scheme.onSurfaceVariant,
                  ),
                ),
              ),
            ),
          ],
        );
      },
    );
  }
}

/// Shows a bounded, scrollable device picker instead of labels for an entire network at once.
class _GraphDeviceSearch extends StatefulWidget {
  const _GraphDeviceSearch({required this.devices});
  final List<generated.RuntimeDeviceSpaceDevice> devices;

  /// Keeps the query local to the transient picker.
  @override
  State<_GraphDeviceSearch> createState() => _GraphDeviceSearchState();
}

class _GraphDeviceSearchState extends State<_GraphDeviceSearch> {
  String _query = '';

  /// Filters by displayed name, stable node identity and platform.
  @override
  Widget build(BuildContext context) {
    final copy = _GraphCopy(context);
    final l10n = AppLocalizations.of(context)!;
    final matches =
        widget.devices
            .where(
              (device) => [
                device.deviceName,
                device.deviceId,
                device.platform,
              ].any((field) => field.toLowerCase().contains(_query)),
            )
            .toList()
          ..sort((a, b) => a.deviceName.compareTo(b.deviceName));
    final available = math.max(
      0.0,
      MediaQuery.sizeOf(context).height -
          MediaQuery.viewInsetsOf(context).bottom -
          MediaQuery.paddingOf(context).top -
          24,
    );
    return Padding(
      padding: EdgeInsets.only(bottom: MediaQuery.viewInsetsOf(context).bottom),
      child: SizedBox(
        height: math.min(MediaQuery.sizeOf(context).height * 0.55, available),
        child: Column(
          children: [
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 16, 8, 8),
              child: Row(
                children: [
                  Expanded(
                    child: TextField(
                      autofocus: true,
                      decoration: InputDecoration(
                        labelText: copy.searchDevices,
                        hintText: copy.searchHint,
                        prefixIcon: const Icon(Icons.search_rounded),
                        border: const OutlineInputBorder(),
                      ),
                      onChanged: (value) =>
                          setState(() => _query = value.trim().toLowerCase()),
                    ),
                  ),
                  IconButton(
                    tooltip: MaterialLocalizations.of(
                      context,
                    ).closeButtonTooltip,
                    onPressed: () => Navigator.of(context).pop(),
                    icon: const Icon(Icons.close_rounded),
                  ),
                ],
              ),
            ),
            Expanded(
              child: matches.isEmpty
                  ? Center(child: Text(copy.noMatches))
                  : ListView.builder(
                      itemCount: matches.length,
                      itemBuilder: (context, index) {
                        final device = matches[index];
                        return ListTile(
                          leading: Icon(devicePlatformIcon(device.platform)),
                          title: Text(device.deviceName),
                          subtitle: Text(
                            '${device.online ? l10n.settingsRuntimePairedOnline : l10n.settingsRuntimePairedOffline} · ${device.deviceId}',
                            maxLines: 1,
                            overflow: TextOverflow.ellipsis,
                          ),
                          onTap: () =>
                              Navigator.of(context).pop(device.deviceId),
                        );
                      },
                    ),
            ),
          ],
        ),
      ),
    );
  }
}
