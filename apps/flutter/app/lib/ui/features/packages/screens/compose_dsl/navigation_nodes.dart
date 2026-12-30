// ignore_for_file: file_names

part of '../ToolPkgUiLauncherScreen.dart';

/// Renders navigation nodes for Compose DSL nodes.
extension _ComposeNavigationNodes on _ComposeProgramExecutorState {
  /// Builds navigation bar for the Compose DSL renderer.
  Widget _navigationBar(BuildContext context) {
    final items = _navigationContentNodes()
        .where(
          (child) =>
              child.type == 'NavigationBarItem' ||
              child.type == 'ShortNavigationBarItem',
        )
        .toList(growable: false);
    final destinations = items
        .map(_navigationDestination)
        .toList(growable: false);
    final selectedIndex = _selectedIndex(items, props['selectedIndex']);
    final contentColor = _color(context, props['contentColor']);
    final bar = NavigationBar(
      selectedIndex: selectedIndex,
      backgroundColor: _color(context, props['containerColor']),
      elevation: _number(props['tonalElevation']),
      destinations: destinations.isEmpty
          ? const <Widget>[
              NavigationDestination(icon: Icon(Icons.widgets), label: ''),
            ]
          : destinations,
      onDestinationSelected: (index) {
        if (index >= 0 && index < items.length) {
          final item = items[index];
          if (item.props['enabled'] != false) {
            _invokeAction(item.props['onClick']);
          }
        }
      },
    );
    if (contentColor == null) return bar;
    return NavigationBarTheme(
      data: NavigationBarTheme.of(context).copyWith(
        iconTheme: WidgetStatePropertyAll(IconThemeData(color: contentColor)),
        labelTextStyle: WidgetStatePropertyAll(
          Theme.of(
            context,
          ).textTheme.labelMedium?.copyWith(color: contentColor),
        ),
      ),
      child: bar,
    );
  }

  /// Maps a destination's interaction state to the native navigation bar.
  NavigationDestination _navigationDestination(_ComposeProgramNode item) {
    return NavigationDestination(
      enabled: item.props['enabled'] != false,
      icon: _navigationItemIcon(item, selected: false),
      selectedIcon: _hasSlotFrom(item, 'selectedIcon')
          ? _navigationItemIcon(item, selected: true)
          : null,
      label: _plainTextFrom(item, 'label') ?? _string(item.props['label']),
    );
  }

  /// Builds navigation rail for the Compose DSL renderer.
  Widget _navigationRail(BuildContext context) {
    if (node.type == 'WideNavigationRail' ||
        node.type == 'ModalWideNavigationRail') {
      return _wideNavigationRail(context);
    }
    final items = _navigationContentNodes()
        .where(
          (child) =>
              child.type == 'NavigationRailItem' ||
              child.type == 'WideNavigationRailItem',
        )
        .toList(growable: false);
    final header = _slotChildren('header');
    final selected = _selectedIndex(items, props['selectedIndex']);
    final color = _color(context, props['contentColor']);
    final icons = color == null ? null : IconThemeData(color: color);
    final labels = color == null
        ? null
        : Theme.of(context).textTheme.labelMedium?.copyWith(color: color);
    return SizedBox(
      height: _navigationRailHeight(items, header),
      child: NavigationRail(
        selectedIndex: items.isEmpty ? null : selected,
        backgroundColor: _color(context, props['containerColor']),
        selectedIconTheme: icons,
        unselectedIconTheme: icons,
        selectedLabelTextStyle: labels,
        unselectedLabelTextStyle: labels,
        leading: header.isEmpty
            ? null
            : Column(mainAxisSize: MainAxisSize.min, children: header),
        labelType: NavigationRailLabelType.all,
        destinations: [
          for (final (index, item) in items.indexed)
            NavigationRailDestination(
              disabled: item.props['enabled'] == false,
              icon: _navigationItemIcon(item, selected: false),
              selectedIcon: _hasSlotFrom(item, 'selectedIcon')
                  ? _navigationItemIcon(item, selected: true)
                  : null,
              label: index == selected || _bool(item.props['alwaysShowLabel'])
                  ? _slotFrom(item, 'label') ??
                        Text(_string(item.props['label']))
                  : const SizedBox.shrink(),
            ),
        ],
        onDestinationSelected: (index) =>
            _invokeAction(items[index].props['onClick']),
      ),
    );
  }

  /// Reads the controlled expansion state from the wide destinations.
  Widget _wideNavigationRail(BuildContext context) {
    final expanded = _navigationContentNodes().any(
      (item) =>
          item.type == 'WideNavigationRailItem' &&
          _bool(item.props['railExpanded']),
    );
    final modal = node.type == 'ModalWideNavigationRail';
    if (modal && !expanded && _bool(props['hideOnCollapse'])) {
      return const SizedBox.shrink();
    }
    final header = _optionalSlot('header');
    return SizedBox(
      width: expanded ? 256 : 96,
      child: Material(
        color: _color(context, props['containerColor']),
        child: Column(
          mainAxisSize: MainAxisSize.min,
          children: [
            if (header != null)
              Padding(
                padding: EdgeInsets.only(
                  top: modal && expanded
                      ? _number(props['expandedHeaderTopPadding']) ?? 0
                      : 0,
                ),
                child: header,
              ),
            Flexible(
              child: Column(
                mainAxisAlignment: _mainAxis(props['verticalArrangement']),
                crossAxisAlignment: CrossAxisAlignment.stretch,
                children: _slotChildren('content', useChildren: true),
              ),
            ),
          ],
        ),
      ),
    );
  }

  /// Places a collapsed destination's label below its icon.
  Widget _collapsedRailItem(Widget icon, bool selected) {
    final colors = Theme.of(context).colorScheme;
    final enabled = _enabled();
    final foreground = !enabled
        ? Theme.of(context).disabledColor
        : selected
        ? colors.onSecondaryContainer
        : colors.onSurfaceVariant;
    return Semantics(
      selected: selected,
      enabled: enabled,
      button: true,
      child: Material(
        color: selected ? colors.secondaryContainer : Colors.transparent,
        shape: const StadiumBorder(),
        child: InkWell(
          customBorder: const StadiumBorder(),
          onTap: enabled ? () => _invokeAction(props['onClick']) : null,
          child: Padding(
            padding: const EdgeInsets.symmetric(vertical: 8),
            child: _withSlotColor(
              context,
              Column(
                mainAxisSize: MainAxisSize.min,
                children: [icon, _slotOrText('label')],
              ),
              foreground,
            ),
          ),
        ),
      ),
    );
  }

  /// Builds navigation item tile for the Compose DSL renderer.
  Widget _navigationItemTile() {
    final selected = _bool(props['selected']);
    final leading = _navigationItemIcon(
      node,
      selected: selected,
      includeBadge: false,
    );
    if (node.type == 'WideNavigationRailItem' &&
        !_bool(props['railExpanded'])) {
      return _collapsedRailItem(leading, selected);
    }
    return ListTile(
      selected: selected,
      leading: node.type == 'NavigationDrawerItem' && !_hasSlot('icon')
          ? null
          : leading,
      title: _slotOrText('label'),
      trailing: _hasSlot('badge') ? _slotInline('badge') : null,
      enabled: _enabled(),
      shape: RoundedRectangleBorder(
        borderRadius: _borderRadius(props['shape']) ?? BorderRadius.zero,
      ),
      onTap: _enabled() ? () => _invokeAction(props['onClick']) : null,
    );
  }

  /// Builds navigation item icon for the Compose DSL renderer.
  Widget _navigationItemIcon(
    _ComposeProgramNode item, {
    required bool selected,
    bool includeBadge = true,
  }) {
    final icon =
        (selected ? _slotFrom(item, 'selectedIcon') : null) ??
        _slotFrom(item, 'icon') ??
        const Icon(Icons.circle_outlined);
    if (!includeBadge || !_hasSlotFrom(item, 'badge')) {
      return icon;
    }
    return Badge(label: _slotFrom(item, 'badge'), child: icon);
  }

  /// Resolves navigation content nodes for the Compose DSL renderer.
  List<_ComposeProgramNode> _navigationContentNodes() {
    final content = node.slots['content'];
    return content != null && content.isNotEmpty ? content : node.children;
  }

  /// Resolves navigation rail height for the Compose DSL renderer.
  double _navigationRailHeight(
    List<_ComposeProgramNode> items,
    List<Widget> header,
  ) {
    final explicit = _number(props['height']);
    if (explicit != null && explicit > 0) {
      return explicit;
    }
    return math.max(
      120,
      72.0 * math.max(1, items.length) + 48.0 * header.length,
    );
  }

  /// Builds scaffold for the Compose DSL renderer.
  Widget _scaffold(BuildContext context) {
    final topBar = _slotChildren('topBar');
    final bottomBar = _slotChildren('bottomBar');
    final snackbarHost = _slotChildren('snackbarHost');
    final contentColor = _color(context, props['contentColor']);
    final content = contentColor == null
        ? _slotOrChildren('content')
        : IconTheme.merge(
            data: IconThemeData(color: contentColor),
            child: DefaultTextStyle.merge(
              style: TextStyle(color: contentColor),
              child: _slotOrChildren('content'),
            ),
          );
    return Material(
      color:
          _color(context, props['containerColor']) ??
          Theme.of(context).colorScheme.surface,
      child: Stack(
        children: <Widget>[
          Column(
            children: <Widget>[
              ...topBar,
              Expanded(child: content),
              ...bottomBar,
            ],
          ),
          if (_hasSlot('floatingActionButton'))
            Positioned(
              right: 16,
              bottom: bottomBar.isEmpty ? 16 : 88,
              child: Column(
                mainAxisSize: MainAxisSize.min,
                crossAxisAlignment: CrossAxisAlignment.end,
                children: _slotChildren('floatingActionButton'),
              ),
            ),
          if (snackbarHost.isNotEmpty)
            Positioned(
              left: 16,
              right: 16,
              bottom: 16,
              child: _slotColumn('snackbarHost'),
            ),
        ],
      ),
    );
  }

  /// Builds drawer sheet for the Compose DSL renderer.
  Widget _drawerSheet(BuildContext context) {
    return Material(
      color:
          _color(context, props['drawerContainerColor']) ??
          Theme.of(context).colorScheme.surface,
      elevation: _number(props['drawerTonalElevation']) ?? 0,
      child: SafeArea(child: _slotOrChildren('content')),
    );
  }

  /// Builds navigation drawer for the Compose DSL renderer.
  Widget _navigationDrawer(BuildContext context) {
    final drawer = _optionalSlot('drawerContent');
    final content = _slotOrChildren('content');
    if (drawer == null) return content;
    final width = _number(props['drawerWidth']) ?? 304;
    if (node.type == 'PermanentNavigationDrawer') {
      return Row(
        crossAxisAlignment: CrossAxisAlignment.stretch,
        children: [
          SizedBox(width: width, child: drawer),
          Expanded(child: content),
        ],
      );
    }
    return _ComposeNavigationDrawer(
      modal: node.type == 'ModalNavigationDrawer',
      gesturesEnabled: props['gesturesEnabled'] != false,
      width: width,
      drawer: drawer,
      content: content,
    );
  }

  /// Builds tab item for the Compose DSL renderer.
  Widget _tabItem(BuildContext context, {required bool leadingIcon}) {
    final selected = _bool(props['selected']);
    final selectedContentColor = _color(context, props['selectedContentColor']);
    final unselectedContentColor = _color(
      context,
      props['unselectedContentColor'],
    );
    final contentColor = selected
        ? selectedContentColor
        : unselectedContentColor;
    final effectiveColor =
        contentColor ??
        (selected
            ? Theme.of(context).colorScheme.primary
            : Theme.of(context).colorScheme.onSurfaceVariant);
    return InkWell(
      onTap: _enabled() ? () => _invokeAction(props['onClick']) : null,
      child: IconTheme.merge(
        data: IconThemeData(color: effectiveColor),
        child: DefaultTextStyle.merge(
          style: TextStyle(color: effectiveColor),
          child: Padding(
            padding: _edgeInsetsFromValue(
              props['contentPadding'] ??
                  (leadingIcon
                      ? const <Object?>[16, 12]
                      : const <Object?>[18, 14]),
            ),
            child: leadingIcon ? _leadingIconTabContent() : _tabContent(),
          ),
        ),
      ),
    );
  }

  /// Builds tab content for the Compose DSL renderer.
  Widget _tabContent() {
    final content = _slotChildren('content', useChildren: true);
    if (content.isNotEmpty) {
      return Column(mainAxisSize: MainAxisSize.min, children: content);
    }
    final text = _plainSlotText('text') ?? _string(props['text']);
    return Text(text);
  }

  /// Builds leading icon tab content for the Compose DSL renderer.
  Widget _leadingIconTabContent() {
    return Row(
      mainAxisSize: MainAxisSize.min,
      children: <Widget>[
        if (_hasSlot('icon')) ...<Widget>[
          _slotInline('icon'),
          const SizedBox(width: 8),
        ],
        if (_hasSlot('text'))
          _slotInline('text')
        else
          Text(_string(props['text'])),
      ],
    );
  }

  /// Builds tab row for the Compose DSL renderer.
  Widget _tabRow(BuildContext context, String type) {
    final contentColor = _color(context, props['contentColor']);
    final tabNodes = _slotNodes('tabs');
    final semanticsLabels = tabNodes
        .map((tab) => _string(tab.props['semanticsLabel']).trim())
        .toList(growable: false);
    final customSemanticsLabels =
        !type.contains('Scrollable') &&
            semanticsLabels.every((label) => label.isNotEmpty)
        ? semanticsLabels
        : null;
    if (!_hasSlot('indicator') && !_hasSlot('divider') && tabNodes.isNotEmpty) {
      return _ComposeNativeTabRow(
        selectedIndex: (_int(props['selectedTabIndex']) ?? 0).clamp(
          0,
          tabNodes.length - 1,
        ),
        scrollable: type.contains('Scrollable'),
        color: _color(context, props['containerColor']),
        contentColor: contentColor,
        semanticsLabels: customSemanticsLabels,
        tabEnabled: [for (final tab in tabNodes) tab.props['enabled'] != false],
        onSelected: (index) {
          final tab = tabNodes[index];
          if (tab.props['enabled'] != false) {
            _invokeAction(tab.props['onClick']);
          }
        },
        tabs: [
          for (var index = 0; index < tabNodes.length; index++)
            Tab(
              child: Builder(
                builder: (context) {
                  final tab = tabNodes[index];
                  final labels =
                      tab.slots['text'] ?? tab.slots['content'] ?? tab.children;
                  return labels.isEmpty
                      ? Text(_string(tab.props['text']))
                      : Column(
                          mainAxisSize: MainAxisSize.min,
                          children: _buildNodeWidgets(
                            labels,
                            pathPrefix: '$nodePath:tabs/$index:label',
                          ),
                        );
                },
              ),
            ),
        ],
      );
    }
    final tabWidgets = _slotChildren('tabs');
    Widget tabs = Row(mainAxisSize: MainAxisSize.min, children: tabWidgets);
    if (type.contains('Scrollable')) {
      final edgePadding = _number(props['edgePadding']) ?? 0;
      tabs = SingleChildScrollView(
        scrollDirection: Axis.horizontal,
        child: Padding(
          padding: EdgeInsets.symmetric(horizontal: edgePadding),
          child: tabs,
        ),
      );
    }
    final tabBand = Stack(
      alignment: Alignment.bottomCenter,
      children: <Widget>[
        tabs,
        if (_hasSlot('indicator')) _slotInline('indicator'),
      ],
    );
    return Material(
      color:
          _color(context, props['containerColor']) ??
          Theme.of(context).colorScheme.surface,
      child: DefaultTextStyle.merge(
        style: TextStyle(color: contentColor),
        child: IconTheme.merge(
          data: IconThemeData(color: contentColor),
          child: Column(
            crossAxisAlignment: CrossAxisAlignment.stretch,
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              tabBand,
              if (_hasSlot('divider'))
                _slotColumn('divider')
              else
                Divider(
                  height: 1,
                  thickness: 1,
                  color: Theme.of(context).colorScheme.outlineVariant,
                ),
            ],
          ),
        ),
      ),
    );
  }
}

/// Keeps drawer visibility local while DSL updates replace either slot.
class _ComposeNavigationDrawer extends StatefulWidget {
  /// Creates a leading drawer that overlays or displaces the main content.
  const _ComposeNavigationDrawer({
    required this.modal,
    required this.gesturesEnabled,
    required this.width,
    required this.drawer,
    required this.content,
  });

  final bool modal;
  final bool gesturesEnabled;
  final double width;
  final Widget drawer;
  final Widget content;

  /// Creates the gesture and animation state for this drawer.
  @override
  State<_ComposeNavigationDrawer> createState() =>
      _ComposeNavigationDrawerState();
}

class _ComposeNavigationDrawerState extends State<_ComposeNavigationDrawer>
    with SingleTickerProviderStateMixin {
  late final _position = AnimationController(
    vsync: this,
    value: 1,
    duration: const Duration(milliseconds: 220),
  );

  /// Releases the drawer ticker.
  @override
  void dispose() {
    _position.dispose();
    super.dispose();
  }

  /// Settles a drag using its logical velocity or the visible fraction.
  void _settle(double velocity) {
    if (velocity.abs() > 365 ? velocity > 0 : _position.value >= 0.5) {
      _position.forward();
    } else {
      _position.reverse();
    }
  }

  /// Keeps the hit region on the visible drawer and the leading screen edge.
  @override
  Widget build(BuildContext context) {
    final direction = Directionality.of(context) == TextDirection.ltr
        ? 1.0
        : -1.0;
    return LayoutBuilder(
      builder: (context, constraints) {
        final width = math.min(widget.width, constraints.maxWidth);
        return AnimatedBuilder(
          animation: _position,
          child: SizedBox(
            width: width,
            height: constraints.hasBoundedHeight ? constraints.maxHeight : null,
            child: Material(child: widget.drawer),
          ),
          builder: (context, child) {
            final sheet = ClipRect(
              child: Align(
                alignment: AlignmentDirectional.topEnd,
                widthFactor: _position.value,
                child: child,
              ),
            );
            return Stack(
              fit: StackFit.passthrough,
              children: [
                if (widget.modal) ...[
                  widget.content,
                  if (!_position.isDismissed)
                    Positioned.fill(
                      child: ModalBarrier(
                        color: Colors.black.withValues(
                          alpha: 0.32 * _position.value,
                        ),
                        dismissible: widget.gesturesEnabled,
                        onDismiss: () => _position.reverse(),
                      ),
                    ),
                  Align(alignment: AlignmentDirectional.topStart, child: sheet),
                ] else
                  Row(
                    crossAxisAlignment: constraints.hasBoundedHeight
                        ? CrossAxisAlignment.stretch
                        : CrossAxisAlignment.start,
                    children: [
                      sheet,
                      Expanded(child: widget.content),
                    ],
                  ),
                if (widget.gesturesEnabled && width > 0)
                  PositionedDirectional(
                    start: 0,
                    top: 0,
                    bottom: 0,
                    width: math.max(24, width * _position.value),
                    child: GestureDetector(
                      behavior: HitTestBehavior.translucent,
                      onHorizontalDragUpdate: (drag) {
                        _position.value += direction * drag.delta.dx / width;
                      },
                      onHorizontalDragEnd: (drag) =>
                          _settle(direction * drag.velocity.pixelsPerSecond.dx),
                      onHorizontalDragCancel: () => _settle(0),
                    ),
                  ),
              ],
            );
          },
        );
      },
    );
  }
}
