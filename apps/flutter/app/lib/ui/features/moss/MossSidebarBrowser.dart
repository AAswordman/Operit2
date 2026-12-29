// ignore_for_file: file_names

part of 'MossSidebar.dart';

class _SidebarBrowser extends StatefulWidget {
  const _SidebarBrowser({
    required this.browser,
    required this.clients,
    required this.header,
  });

  final MossBrowserController browser;
  final GeneratedCoreProxyClients clients;
  final Widget Function(VoidCallback toggle, Widget chevron) header;

  // The rail and drawer share a route. The drawer mounts after the width
  // animation, so retain the request on that route until it can consume it.
  static const _request = 'moss-sidebar-open-browser';
  static void requestOpen(BuildContext context) {
    PageStorage.of(context).writeState(context, true, identifier: _request);
  }

  @override
  State<_SidebarBrowser> createState() => _SidebarBrowserState();
}

class _SidebarBrowserState extends State<_SidebarBrowser>
    with AutomaticKeepAliveClientMixin {
  bool _expanded = false;
  int _revision = 0;

  @override
  bool get wantKeepAlive => _expanded;

  @override
  void initState() {
    super.initState();
    final bucket = PageStorage.maybeOf(context);
    if (bucket?.readState(context, identifier: _SidebarBrowser._request) ==
        true) {
      bucket!.writeState(context, null, identifier: _SidebarBrowser._request);
      _expanded = true;
      updateKeepAlive();
      _reveal();
    }
  }

  void _reveal() {
    WidgetsBinding.instance.addPostFrameCallback((_) {
      if (!mounted || !_expanded) return;
      Scrollable.ensureVisible(
        context,
        alignment: .15,
        alignmentPolicy: ScrollPositionAlignmentPolicy.keepVisibleAtEnd,
        duration: MediaQuery.disableAnimationsOf(context)
            ? Duration.zero
            : const Duration(milliseconds: 180),
      );
    });
  }

  void _toggle() {
    setState(() => _expanded = !_expanded);
    if (_expanded) _reveal();
    updateKeepAlive();
  }

  @override
  Widget build(BuildContext context) {
    super.build(context);
    final colors = MossChrome.of(context);
    final duration = MediaQuery.disableAnimationsOf(context)
        ? Duration.zero
        : const Duration(milliseconds: 180);
    final browser = widget.browser;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: Semantics(
                expanded: _expanded,
                child: widget.header(
                  _toggle,
                  AnimatedRotation(
                    turns: _expanded ? .25 : 0,
                    curve: Curves.easeOutCubic,
                    duration: duration,
                    child: Icon(
                      Icons.chevron_right_rounded,
                      size: 18,
                      color: _expanded ? colors.accent : colors.muted,
                    ),
                  ),
                ),
              ),
            ),
            if (_expanded)
              Tooltip(
                message: context.l10n.refresh,
                child: MossPress(
                  key: const ValueKey('moss-sidebar-browser-refresh'),
                  onTap: () => setState(() => _revision++),
                  child: Center(
                    child: Icon(
                      Icons.refresh_rounded,
                      size: 18,
                      color: colors.text,
                    ),
                  ),
                ),
              ),
          ],
        ),
        ListenableBuilder(
          listenable: browser,
          builder: (context, _) {
            final recent = browser.selection;
            if (!_expanded && recent == null) return const SizedBox.shrink();
            return Container(
              margin: const EdgeInsetsDirectional.fromSTEB(23, 0, 4, 4),
              padding: const EdgeInsetsDirectional.only(start: 8),
              decoration: BoxDecoration(
                border: BorderDirectional(
                  start: BorderSide(color: colors.edge),
                ),
              ),
              child: _expanded
                  ? _BrowserInventory(
                      key: ValueKey((widget.clients.bridge, _revision)),
                      clients: widget.clients,
                      browser: browser,
                    )
                  : _BrowserWindowRow(
                      key: const ValueKey('moss-sidebar-active-browser'),
                      selection: recent!,
                      browser: browser,
                      clients: widget.clients,
                    ),
            );
          },
        ),
      ],
    );
  }
}

class _BrowserInventory extends StatefulWidget {
  const _BrowserInventory({
    super.key,
    required this.clients,
    required this.browser,
  });

  final GeneratedCoreProxyClients clients;
  final MossBrowserController browser;

  @override
  State<_BrowserInventory> createState() => _BrowserInventoryState();
}

/// Each refresh owns its results. Slow peers never delay the first usable row.
class _BrowserInventoryState extends State<_BrowserInventory> {
  List<WorkspaceArtifactOwner>? _owners;
  bool _discoveryFailed = false;
  final _windows = <String, List<RuntimeDeviceSurface>?>{};

  @override
  void initState() {
    super.initState();
    _discover();
  }

  Future<void> _discover() async {
    try {
      final space = await widget.clients.server.runtimeRemoteLinkService
          .deviceSpaceTopology();
      if (!mounted) return;
      final owners = deviceSurfaceOwners(space, browserWindowsOnly: true);
      setState(() => _owners = owners);
      for (final owner in owners) {
        _readWindows(owner.nodeId);
      }
    } catch (_) {
      if (mounted) setState(() => _discoveryFailed = true);
    }
  }

  Future<void> _readWindows(String nodeId) async {
    try {
      final surfaces = await widget.clients.servicesRuntimeDeviceSurfaceService
          .listDeviceSurfaces(targetNodeId: nodeId);
      final windows = surfaces.where(isChromiumWindow).toList(growable: false);
      if (mounted) setState(() => _windows[nodeId] = windows);
    } catch (_) {
      if (mounted) setState(() => _windows[nodeId] = null);
    }
  }

  @override
  Widget build(BuildContext context) {
    final l10n = context.l10n;
    if (_discoveryFailed) {
      return _BrowserNotice(
        l10n.uiWorkspaceDeviceSurfacePickerBuilder,
        failed: true,
      );
    }
    final owners = _owners;
    if (owners == null) {
      return _BrowserNotice(l10n.uiWorkspaceDeviceSurfacePickerBuilder2);
    }
    if (owners.isEmpty) {
      return _BrowserNotice(
        _text(
          context,
          '暂无在线电脑',
          'No computers online',
          'Aucun ordinateur en ligne',
        ),
      );
    }

    final visible = owners
        .where((owner) => _windows[owner.nodeId]?.isNotEmpty == true)
        .toList();
    final pending = _windows.length < owners.length;
    final failed = [
      for (final owner in owners)
        if (_windows.containsKey(owner.nodeId) &&
            _windows[owner.nodeId] == null)
          owner.deviceName,
    ];
    if (!pending && visible.isEmpty && failed.isEmpty) {
      return _BrowserNotice(
        _text(context, '暂无打开的窗口', 'No open windows', 'Aucune fenêtre ouverte'),
      );
    }
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        for (final owner in visible) ...[
          if (visible.length > 1)
            _BrowserNotice(
              owner.isLocal ? l10n.deviceSpaceLocalDevice : owner.deviceName,
            ),
          for (final window in _windows[owner.nodeId]!)
            _BrowserWindowRow(
              key: ValueKey((owner.nodeId, window.windowId)),
              selection: WorkspaceDeviceSurfaceSelection(owner, window),
              browser: widget.browser,
              clients: widget.clients,
            ),
        ],
        if (pending)
          _BrowserNotice(l10n.uiWorkspaceDeviceSurfacePickerBuilder7),
        if (failed.isNotEmpty)
          Tooltip(
            message: failed.join('\n'),
            child: _BrowserNotice(
              l10n.uiWorkspaceDeviceSurfacePickerBuilder5,
              failed: true,
            ),
          ),
      ],
    );
  }
}

class _BrowserWindowRow extends StatelessWidget {
  const _BrowserWindowRow({
    super.key,
    required this.selection,
    required this.browser,
    required this.clients,
  });

  final WorkspaceDeviceSurfaceSelection selection;
  final MossBrowserController browser;
  final GeneratedCoreProxyClients clients;

  static final _browserSuffix = RegExp(
    r'\s+[-–—]\s+(?:Google Chrome(?: for Testing)?|Chromium)$',
    caseSensitive: false,
  );

  static const _chromeIcon = '''
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24">
  <circle cx="12" cy="12" r="12" fill="#34A853"/>
  <path d="M1.608 6A12 12 0 0 1 22.392 6L12 12l-5.196 3Z" fill="#EA4335"/>
  <path d="M12 6h10.392A12 12 0 0 1 12 24l5.196-9L12 12Z" fill="#FBBC04"/>
  <circle cx="12" cy="12" r="6" fill="white"/>
  <circle cx="12" cy="12" r="4.8" fill="#4285F4"/>
</svg>''';

  @override
  Widget build(BuildContext context) {
    final colors = MossChrome.of(context);
    final surface = selection.surface;
    final rawTitle = surface.title.trim();
    final title = rawTitle.isEmpty ? surface.packageName : rawTitle;
    final current = browser.selection;
    final selected =
        current?.owner.nodeId == selection.owner.nodeId &&
        current?.surface.windowId == surface.windowId;
    final capture = selected ? browser.screenshot : null;
    final size = _sidebarRowSize(context);
    return Row(
      children: [
        Expanded(
          child: Tooltip(
            message: '$title\n${selection.owner.label}',
            child: MossPress(
              minimumSize: size,
              selected: selected,
              onTap: browser.opening
                  ? null
                  : () => browser.openWindow(
                      context,
                      selection,
                      clients: clients,
                    ),
              child: Padding(
                padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
                child: Row(
                  children: [
                    SvgPicture.string(
                      _chromeIcon,
                      key: const ValueKey('moss-browser-chrome-icon'),
                      width: 16,
                      height: 16,
                      excludeFromSemantics: true,
                    ),
                    const SizedBox(width: 8),
                    Expanded(
                      child: Text(
                        title.replaceFirst(_browserSuffix, ''),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                        style: TextStyle(
                          fontSize: 13,
                          height: 1.3,
                          color: selected ? colors.accent : colors.text,
                          fontWeight: selected
                              ? FontWeight.w600
                              : FontWeight.w400,
                        ),
                      ),
                    ),
                    if (selected && capture == null)
                      Icon(Icons.check_rounded, size: 14, color: colors.accent),
                  ],
                ),
              ),
            ),
          ),
        ),
        if (capture != null)
          MossPress(
            minimumSize: size,
            label: _text(
              context,
              '打开截图',
              'Open screenshot',
              'Ouvrir la capture',
            ),
            onTap: () => browser.showScreenshot(context, capture),
            child: Center(
              child: ClipRRect(
                borderRadius: BorderRadius.circular(4),
                child: Image.memory(
                  capture,
                  width: 28,
                  height: 20,
                  cacheWidth: (28 * MediaQuery.devicePixelRatioOf(context))
                      .ceil(),
                  fit: BoxFit.cover,
                  excludeFromSemantics: true,
                ),
              ),
            ),
          ),
      ],
    );
  }
}

class _BrowserNotice extends StatelessWidget {
  const _BrowserNotice(this.message, {this.failed = false});

  final String message;
  final bool failed;

  @override
  Widget build(BuildContext context) {
    final colors = MossChrome.of(context);
    return Padding(
      padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 4),
      child: Text(
        message,
        maxLines: 1,
        overflow: TextOverflow.ellipsis,
        style: TextStyle(
          fontSize: 12,
          height: 1.3,
          color: failed ? colors.attention : colors.muted,
        ),
      ),
    );
  }
}
