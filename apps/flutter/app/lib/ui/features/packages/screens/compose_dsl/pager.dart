// ignore_for_file: file_names
part of '../ToolPkgUiLauncherScreen.dart';

class _ComposeNativeTabRow extends StatefulWidget {
  const _ComposeNativeTabRow({
    required this.selectedIndex,
    required this.scrollable,
    required this.tabs,
    required this.onSelected,
    this.semanticsLabels,
    this.tabEnabled = const <bool>[],
    this.color,
    this.contentColor,
  });
  final int selectedIndex;
  final bool scrollable;
  final List<Widget> tabs;
  final ValueChanged<int> onSelected;
  final List<String>? semanticsLabels;
  final List<bool> tabEnabled;
  final Color? color;
  final Color? contentColor;
  @override
  State<_ComposeNativeTabRow> createState() => _ComposeNativeTabRowState();
}

class _ComposeNativeTabRowState extends State<_ComposeNativeTabRow>
    with SingleTickerProviderStateMixin {
  late TabController _controller;
  @override
  void initState() {
    super.initState();
    _controller = TabController(
      length: widget.tabs.length,
      initialIndex: widget.selectedIndex,
      vsync: this,
    );
  }

  @override
  void didUpdateWidget(covariant _ComposeNativeTabRow oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (oldWidget.tabs.length != widget.tabs.length) {
      _controller.dispose();
      _controller = TabController(
        length: widget.tabs.length,
        initialIndex: widget.selectedIndex,
        vsync: this,
      );
    } else if (_controller.index != widget.selectedIndex) {
      _controller.animateTo(widget.selectedIndex);
    }
  }

  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  bool _isTabEnabled(int index) =>
      index >= 0 &&
      index < widget.tabs.length &&
      (widget.tabEnabled.length <= index || widget.tabEnabled[index]);

  @override
  Widget build(BuildContext context) {
    final tabBar = TabBar(
      controller: _controller,
      isScrollable: widget.scrollable,
      labelColor: widget.contentColor,
      tabs: widget.tabs,
      onTap: widget.onSelected,
    );
    final labels = widget.semanticsLabels;
    if (labels == null || labels.length != widget.tabs.length) {
      return Material(color: widget.color ?? Colors.transparent, child: tabBar);
    }
    final selectedIndex = widget.selectedIndex.clamp(0, labels.length - 1);
    return Material(
      color: widget.color ?? Colors.transparent,
      child: Semantics(
        role: SemanticsRole.tabBar,
        container: true,
        explicitChildNodes: true,
        child: Stack(
          children: <Widget>[
            ExcludeFocus(
              child: ExcludeSemantics(child: IgnorePointer(child: tabBar)),
            ),
            Positioned.fill(
              child: Row(
                children: <Widget>[
                  for (var index = 0; index < labels.length; index += 1)
                    Expanded(
                      child: Semantics(
                        role: SemanticsRole.tab,
                        label: labels[index],
                        selected: index == selectedIndex,
                        enabled: _isTabEnabled(index),
                        onTap: _isTabEnabled(index)
                            ? () => widget.onSelected(index)
                            : null,
                        child: ExcludeSemantics(
                          child: InkWell(
                            onTap: _isTabEnabled(index)
                                ? () => widget.onSelected(index)
                                : null,
                            child: const SizedBox.expand(),
                          ),
                        ),
                      ),
                    ),
                ],
              ),
            ),
          ],
        ),
      ),
    );
  }
}

class _ComposePager extends StatefulWidget {
  const _ComposePager({
    required this.currentPage,
    required this.children,
    required this.onPageChanged,
  });
  final int currentPage;
  final List<Widget> children;
  final ValueChanged<int> onPageChanged;
  @override
  State<_ComposePager> createState() => _ComposePagerState();
}

class _ComposePagerState extends State<_ComposePager> {
  late PageController _controller;
  late int _currentPage;
  Object? _pageAnimation;

  /// Starts the pager at the page selected by the plugin.
  @override
  void initState() {
    super.initState();
    _currentPage = widget.currentPage;
    _controller = PageController(initialPage: _currentPage);
  }

  /// Animates new selections without feeding intermediate pages back as targets.
  @override
  void didUpdateWidget(covariant _ComposePager oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.currentPage != oldWidget.currentPage &&
        (widget.currentPage != _currentPage || _pageAnimation != null)) {
      final target = widget.currentPage;
      final animation = Object();
      _pageAnimation = animation;
      WidgetsBinding.instance.addPostFrameCallback((_) async {
        if (!mounted || _pageAnimation != animation) return;
        await _controller.animateToPage(
          target,
          duration: const Duration(milliseconds: 300),
          curve: Curves.ease,
        );
        if (!mounted || _pageAnimation != animation) return;
        _pageAnimation = null;
        widget.onPageChanged(_currentPage);
      });
    }
  }

  /// Reports page changes only when a tab animation does not own the target.
  void _onPageChanged(int page) {
    _currentPage = page;
    if (_pageAnimation == null) widget.onPageChanged(page);
  }

  /// Returns page selection to the user when a drag interrupts an animation.
  bool _onScrollStart(ScrollStartNotification notification) {
    if (notification.depth == 0 && notification.dragDetails != null) {
      _pageAnimation = null;
      if (_currentPage != widget.currentPage) {
        widget.onPageChanged(_currentPage);
      }
    }
    return false;
  }

  /// Releases the page controller when its DSL node leaves the tree.
  @override
  void dispose() {
    _controller.dispose();
    super.dispose();
  }

  /// Keeps page and gesture notifications on the shared Flutter rendering path.
  @override
  Widget build(BuildContext context) =>
      NotificationListener<ScrollStartNotification>(
        onNotification: _onScrollStart,
        child: PageView(
          controller: _controller,
          onPageChanged: _onPageChanged,
          children: widget.children,
        ),
      );
}
