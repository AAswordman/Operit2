// ignore_for_file: file_names

part of 'DrawerContent.dart';

extension _DesktopWorkspaceContent on _DrawerContentState {
  /// Keeps creation above a single list of expanded projects and their groups.
  Widget _desktopWorkspaceContent(BuildContext context, {Widget? tabs}) {
    final sections = _workspaceSections();
    final searching = _searchController.text.trim().isNotEmpty;
    final error = _errorMessage ?? widget.errorMessage;
    final appearance = widget.appearance;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: <Widget>[
        if (tabs != null) _sidebarHeader(tabs),
        RepaintBoundary(
          key: const ValueKey('workspace-create-toolbar'),
          child: Padding(
            padding: const EdgeInsetsDirectional.fromSTEB(14, 12, 12, 8),
            child: Row(
              children: <Widget>[
                Expanded(child: _workspaceCreateBar()),
                const SizedBox(width: 8),
                _ToolbarIconButton(
                  icon: _searchExpanded
                      ? Icons.search_off_rounded
                      : Icons.search_rounded,
                  tooltip: _searchExpanded
                      ? context.l10n.uiDrawerContentTooltip3
                      : context.l10n.uiCollapsedDrawerContentHintText,
                  semanticLabel: context.l10n.uiCollapsedDrawerContentHintText,
                  semanticHint: _searchExpanded
                      ? context.l10n.uiDrawerContentSearchCollapseHint
                      : context.l10n.uiDrawerContentSearchExpandHint,
                  appearance: appearance,
                  active: _searchExpanded,
                  onClick: _toggleSearchExpanded,
                ),
              ],
            ),
          ),
        ),
        AnimatedSize(
          duration: const Duration(milliseconds: 180),
          curve: Curves.easeOutCubic,
          child: _searchExpanded
              ? Padding(
                  padding: const EdgeInsetsDirectional.fromSTEB(14, 0, 12, 8),
                  child: ConversationSearchField(
                    controller: _searchController,
                    appearance: appearance,
                    hintText: context.l10n.uiDrawerContentDesktopHintText,
                  ),
                )
              : const SizedBox.shrink(),
        ),
        if (error != null)
          SidebarStatusText(text: error, appearance: appearance),
        Expanded(
          child: Stack(
            children: <Widget>[
              CustomScrollView(
                controller: _historyScrollController,
                key: const PageStorageKey<String>('desktop-workspace-scroll'),
                primary: false,
                slivers: <Widget>[
                  _workspaceHistorySliver(sections, searching),
                  if (sections.isEmpty && !widget.loading)
                    SliverToBoxAdapter(
                      child: SidebarStatusText(
                        text: searching
                            ? context.l10n.uiDrawerContentText
                            : context.l10n.uiDrawerContentText2,
                        appearance: appearance,
                      ),
                    ),
                  const SliverToBoxAdapter(child: SizedBox(height: 16)),
                ],
              ),
              if (widget.loading && widget.histories.isEmpty && error == null)
                Positioned.fill(
                  child: IgnorePointer(
                    child: Center(
                      child: M3LoadingIndicator(
                        color: appearance.statusAvailableColor,
                      ),
                    ),
                  ),
                ),
            ],
          ),
        ),
      ],
    );
  }
}

/// Connects group members with one light guide beneath the folder icon.
class _DesktopGroupBody extends StatelessWidget {
  /// Draws one segment of a group guide while its row is materialized.
  const _DesktopGroupBody({
    required this.appearance,
    required this.child,
    required this.first,
    required this.last,
  });

  final NavigationDrawerAppearance appearance;
  final Widget child;
  final bool first;
  final bool last;

  /// Joins adjacent row segments without retaining an offscreen group column.
  @override
  Widget build(BuildContext context) => Stack(
    clipBehavior: Clip.none,
    children: <Widget>[
      PositionedDirectional(
        start: 28,
        top: first ? -4 : 0,
        bottom: last ? 6 : 0,
        width: 1,
        child: ColoredBox(color: appearance.itemColor.withValues(alpha: 0.12)),
      ),
      child,
    ],
  );
}
