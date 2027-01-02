// ignore_for_file: file_names

part of 'DrawerContent.dart';

/// Describes one visible tree row without constructing its controls or render objects.
class _SidebarRow {
  /// Keeps identity independent of position when a directory expands or moves.
  const _SidebarRow(this.id, this.build);

  final String id;
  final Widget Function() build;
}

/// Reuses the workspace trees and activity order for one immutable history list.
class _DrawerHistoryIndex {
  /// Defers indexing until the native conversation tab actually needs it.
  _DrawerHistoryIndex(this.histories);

  final List<core_proxy.ChatHistoryListItem> histories;
  late final parents = {
    for (final chat in histories) chat.id: chat.parentChatId,
  };
  late final byWorkspace = _groupByWorkspace();
  late final recent = _sortByActivity();

  /// Shares a single branch index between search, groups and visible rows.
  Map<String?, ChatHistoryTree> _groupByWorkspace() {
    final grouped = <String?, List<core_proxy.ChatHistoryListItem>>{};
    for (final history in histories) {
      final id = history.workspaceId?.trim();
      grouped
          .putIfAbsent(id == null || id.isEmpty ? null : id, () => [])
          .add(history);
    }
    return grouped.map((id, chats) => MapEntry(id, ChatHistoryTree(chats)));
  }

  /// Breaks equal activity times by canonical order across all workspaces.
  List<core_proxy.ChatHistoryListItem> _sortByActivity() {
    final recent = histories.indexed
        .map(
          (entry) => (
            history: entry.$2,
            updatedAt:
                DateTime.tryParse(entry.$2.updatedAt)?.microsecondsSinceEpoch ??
                0,
            originalOrder: entry.$1,
          ),
        )
        .toList();
    recent.sort((left, right) {
      final activity = right.updatedAt.compareTo(left.updatedAt);
      return activity != 0
          ? activity
          : left.originalOrder.compareTo(right.originalOrder);
    });
    return recent.map((entry) => entry.history).toList(growable: false);
  }
}

extension _LazyWorkspaceContent on _DrawerContentState {
  /// Filters the existing activity order only when a search narrows the list.
  List<core_proxy.ChatHistoryListItem> _recentHistories(
    List<_WorkspaceSection> sections,
    bool searching,
  ) {
    final recent = _historyIndex.recent;
    if (!searching) return recent;
    final visibleIds = <String>{
      for (final section in sections) ...?section.tree?.children.keys,
    };
    return recent
        .where((chat) => visibleIds.contains(chat.id))
        .toList(growable: false);
  }

  /// Builds only the recent-section header; conversation rows belong to the lazy sliver.
  Widget _recentHeader() {
    final appearance = widget.appearance;
    final open =
        _searchController.text.trim().isNotEmpty || !_isCollapsed('recent');
    return Padding(
      key: const ValueKey('recent-history-section'),
      padding: const EdgeInsetsDirectional.fromSTEB(14, 2, 12, 0),
      child: InkWell(
        key: const ValueKey('recent-history-header'),
        borderRadius: BorderRadius.circular(8),
        onTap: () => _toggleSection('recent'),
        child: Padding(
          padding: const EdgeInsetsDirectional.fromSTEB(8, 4, 6, 4),
          child: Row(
            children: <Widget>[
              Expanded(
                child: Text(
                  AppLocalizationContext.current.uiDrawerContentDesktopChild,
                  style: Theme.of(context).textTheme.labelLarge?.copyWith(
                    color: appearance.titleColor,
                    fontSize: 12.5,
                    fontWeight: OperitFontWeight.medium,
                  ),
                ),
              ),
              Icon(
                open ? Icons.expand_less : Icons.expand_more,
                size: 18,
                color: appearance.itemColor.withValues(alpha: 0.7),
              ),
            ],
          ),
        ),
      ),
    );
  }

  /// Shares one recycling sliver across projects, groups, branches, and recent chats.
  Widget _workspaceHistorySliver(
    List<_WorkspaceSection> sections,
    bool searching,
  ) {
    final recent = _recentHistories(sections, searching);
    final rows = <_SidebarRow>[
      if (recent.isNotEmpty) ..._recentHistoryRows(recent, searching),
      if (!widget.conversationsOnly && recent.isNotEmpty && sections.isNotEmpty)
        _SidebarRow('workspace:divider', _sectionDivider),
      for (var index = 0; index < sections.length; index++)
        ..._workspaceSectionRows(
          sections[index],
          searching,
          topPadding: widget.conversationsOnly
              ? (index == 0 && recent.isEmpty ? 2 : 12)
              : (index == 0 ? 0 : 10),
        ),
    ];
    final indices = <String, int>{
      for (var index = 0; index < rows.length; index++) rows[index].id: index,
    };
    return SliverList(
      key: const ValueKey('workspace-history-list'),
      delegate: SliverChildBuilderDelegate(
        (context, index) => KeyedSubtree(
          key: ValueKey(rows[index].id),
          child: rows[index].build(),
        ),
        childCount: rows.length,
        findChildIndexCallback: (key) =>
            key is ValueKey<String> ? indices[key.value] : null,
        addAutomaticKeepAlives: true,
      ),
    );
  }

  /// Exposes the same preview, hover expansion and root placement for all directory headers.
  Widget _directoryDropTarget(
    _WorkspaceSection section,
    Widget header, {
    _NativeWorkspaceGroup? group,
  }) {
    final key = group == null ? section.key : 'group:${group.key}';

    /// Rejects unavailable headings and unchanged root placements.
    bool accepts(core_proxy.ChatHistoryListItem chat) =>
        section.canCreate &&
        !_groupMutationPending &&
        (_workspaceKey(chat) != section.key ||
            chat.parentChatId != null ||
            (section.workspaceId == null &&
                _normalizedGroupName(chat) != group?.name));

    return DragTarget<core_proxy.ChatHistoryListItem>(
      onWillAcceptWithDetails: (details) => accepts(details.data),
      onMove: (details) {
        if (!accepts(details.data) || !_isCollapsed(key)) return;
        _conversationDrag.hover(key, () {
          if (mounted &&
              _isCollapsed(key) &&
              _searchController.text.trim().isEmpty) {
            unawaited(_toggleSection(key));
          }
        });
      },
      onLeave: (_) => _conversationDrag.leave(key),
      onAcceptWithDetails: (details) {
        if (!accepts(details.data)) return;
        unawaited(
          _moveConversationBranch(
            details.data,
            workspaceId: section.workspaceId,
            group: group?.name,
          ),
        );
      },
      builder: (context, candidates, rejected) => DecoratedBox(
        decoration: BoxDecoration(
          borderRadius: BorderRadius.circular(8),
          color: candidates.isEmpty
              ? null
              : Theme.of(context).colorScheme.primary.withValues(alpha: 0.18),
        ),
        child: header,
      ),
    );
  }

  /// Lists workspace chats directly and keeps groups under unbound conversations.
  Iterable<_SidebarRow> _workspaceSectionRows(
    _WorkspaceSection section,
    bool searching, {
    required double topPadding,
  }) sync* {
    final expanded = searching || !_isCollapsed(section.key);
    yield _SidebarRow(
      'header:${section.key}',
      () => Padding(
        padding: EdgeInsets.only(top: topPadding),
        child: _directoryDropTarget(
          section,
          _WorkspaceHeader(
            key: ValueKey('workspace-header:${section.key}'),
            label: section.label,
            subtitle: section.subtitle,
            unbound: section.workspaceId == null,
            flat: widget.conversationsOnly,
            expanded: expanded,
            pinned: _pinnedDirectories.contains(
              SidebarDirectory.workspace(section.workspaceId),
            ),
            appearance: widget.appearance,
            canCreate: section.canCreate,
            onToggleExpanded: () => _toggleSection(section.key),
            onCreateConversation: () => unawaited(
              _createConversation(workspaceId: section.workspaceId),
            ),
            onCreateGroup: section.workspaceId == null
                ? () => unawaited(_createWorkspaceGroup(section))
                : null,
            onTogglePinned: () => unawaited(
              _toggleDirectoryPinned(
                SidebarDirectory.workspace(section.workspaceId),
              ),
            ),
            onSettings: section.workspace == null
                ? null
                : () => unawaited(
                    WorkspaceSettingsDialog.show(
                      context,
                      section.workspace!,
                      _chatCoreProxy,
                    ),
                  ),
            onDelete: section.workspaceId == null
                ? null
                : () => unawaited(_deleteWorkspace(section)),
          ),
        ),
      ),
    );
    if (!expanded) return;
    final tree = section.tree;
    if (tree == null) {
      if (widget.conversationsOnly) {
        yield _SidebarRow(
          'empty:${section.key}',
          () => SidebarStatusText(
            text: AppLocalizationContext.current.uiDrawerContentText2,
            appearance: widget.appearance,
          ),
        );
      }
      return;
    }
    final retained = searching
        ? const <String>{}
        : tree.matching(
            (chat) =>
                chat.pinned ||
                chat.id == widget.currentChatId ||
                widget.attention[chat.id] == DrawerAttention.approval ||
                widget.activeStreamingChatIds.contains(chat.id),
          );
    if (section.workspaceId != null) {
      yield* _workspaceChatRows(
        section.key,
        tree,
        tree.roots,
        retained,
        searching,
        grouped: false,
      );
      return;
    }
    final groups = _nativeGroups(section);
    for (var index = 0; index < groups.length; index++) {
      final group = groups[index];
      final open = searching || !_isCollapsed('group:${group.key}');
      final top = widget.conversationsOnly && index > 0 ? 4.0 : 0.0;
      yield _SidebarRow(
        'group:${group.key}',
        () => Padding(
          padding: EdgeInsets.only(top: top),
          child: _directoryDropTarget(
            section,
            _GroupSectionHeader(
              key: ValueKey('workspace-group:${group.key}'),
              group: group,
              pinned: _pinnedDirectories.contains(group.directory),
              expanded: open,
              compact: widget.conversationsOnly,
              appearance: widget.appearance,
              canCreate: section.canCreate,
              onToggleExpanded: () => _toggleSection('group:${group.key}'),
              onCreateChat: () => unawaited(
                _runGroupMutation(
                  () => _createGroupedConversation(section, group.name),
                ),
              ),
              onCreateGroup: () => unawaited(_createWorkspaceGroup(section)),
              onRename: () => unawaited(_renameWorkspaceGroup(section, group)),
              onTogglePinned: () =>
                  unawaited(_toggleDirectoryPinned(group.directory)),
              onDissolve: () =>
                  unawaited(_dissolveWorkspaceGroup(section, group)),
            ),
            group: group,
          ),
        ),
      );
      if (open) {
        yield* _workspaceChatRows(
          group.key,
          tree,
          group.roots,
          retained,
          searching,
          grouped: true,
        );
      }
    }
  }

  /// Lists one directory's chats and retains desktop guides only for named groups.
  Iterable<_SidebarRow> _workspaceChatRows(
    String directoryKey,
    ChatHistoryTree tree,
    List<core_proxy.ChatHistoryListItem> roots,
    Set<String> retained,
    bool searching, {
    required bool grouped,
  }) sync* {
    final groupIndent = widget.conversationsOnly && grouped ? 20.0 : 0.0;
    final chatIndent = widget.conversationsOnly ? groupIndent : 16.0;
    const initialLimit = _DrawerContentState._previewLimit;
    final extra = _previewExtras[directoryKey] ?? 0;
    var optional = 0;
    final rows = <_SidebarRow>[];

    /// Appends lightweight row factories for expanded descendants in tree order.
    void append(core_proxy.ChatHistoryListItem chat, int depth) {
      final children = tree.children[chat.id]!;
      final open = searching || _expandedChatBranches.contains(chat.id);
      rows.add(
        _SidebarRow(
          'chat:${chat.id}',
          () => Padding(
            padding: EdgeInsetsDirectional.only(start: chatIndent + depth * 16),
            child: _historyRow(
              chat,
              childCount: children.length,
              childrenExpanded: open,
            ),
          ),
        ),
      );
      if (open) {
        for (final child in children) {
          append(child, depth + 1);
        }
      }
    }

    for (final (index, chat) in roots.indexed) {
      // Only the root's own unread or failure badge keeps it in the preview.
      if (!searching &&
          index >= initialLimit &&
          !retained.contains(chat.id) &&
          !_unreadChatIds.contains(chat.id) &&
          widget.attention[chat.id] != DrawerAttention.failed) {
        optional++;
        if (optional > extra) continue;
      }
      append(chat, 0);
    }
    if (optional > 0) {
      final expanded = optional <= extra;
      rows.add(
        _SidebarRow(
          'limit:$directoryKey',
          () => Padding(
            padding: EdgeInsetsDirectional.only(start: chatIndent),
            child: _HistoryLimitButton(
              key: ValueKey('history-limit:$directoryKey'),
              icon: expanded ? Icons.expand_less : Icons.expand_more,
              label: expanded
                  ? AppLocalizationContext.current.noticeCollapse
                  : AppLocalizationContext.current.uiDrawerContentListLabel(
                      (optional - extra).toString(),
                    ),
              desktop: widget.conversationsOnly,
              appearance: widget.appearance,
              onClick: () => _advancePreview(directoryKey, expanded),
            ),
          ),
        ),
      );
    }
    for (var index = 0; index < rows.length; index++) {
      final row = rows[index];
      final first = index == 0, last = index == rows.length - 1;
      yield _SidebarRow(
        row.id,
        () => widget.conversationsOnly && grouped
            ? _DesktopGroupBody(
                appearance: widget.appearance,
                first: first,
                last: last,
                child: row.build(),
              )
            : row.build(),
      );
    }
  }

  /// Virtualizes recent shortcuts independently of the same chats in their projects.
  Iterable<_SidebarRow> _recentHistoryRows(
    List<core_proxy.ChatHistoryListItem> histories,
    bool searching,
  ) sync* {
    yield _SidebarRow('recent:header', _recentHeader);
    if (!searching && _isCollapsed('recent')) return;
    const initialLimit = _DrawerContentState._previewLimit;
    final limit = initialLimit + (_previewExtras[null] ?? 0);
    for (final chat in searching ? histories : histories.take(limit)) {
      yield _SidebarRow(
        'recent:${chat.id}',
        () => _historyRow(chat, recent: true),
      );
    }
    if (!searching && histories.length > initialLimit) {
      final expanded = histories.length <= limit;
      yield _SidebarRow(
        'recent:limit',
        () => _HistoryLimitButton(
          key: const ValueKey('recent-history-limit'),
          icon: expanded ? Icons.expand_less : Icons.expand_more,
          label: expanded
              ? AppLocalizationContext.current.noticeCollapse
              : AppLocalizationContext.current.uiDrawerContentListLabel2(
                  (histories.length - limit).toString(),
                ),
          desktop: widget.conversationsOnly,
          appearance: widget.appearance,
          onClick: () => _advancePreview(null, expanded),
        ),
      );
    }
  }
}
