import { SidebarChatTree } from './sidebar-chat-tree';
import { renderGroupAvatar } from './group-avatar';
import type { ComposeDslContext, ComposeLazyItems, ComposeNode } from '../../../../types/v201/compose-dsl';
import type { CharacterSidebarSection, ConversationSidebarGroup, CurrentSidebar, SidebarCatalog, SidebarChatSummary } from './ui-sidebar';
import { text, format } from "./lang.js";

export interface SidebarLayoutState {
  data: SidebarCatalog; query: string; collapsed: string[]; expandedGroups: string[]; previewExtras: Record<string, number>; busy: boolean;
}
export interface SidebarLayoutActions {
  activate(chatId: string): { type: string; chatId: string };
  toggleSection(id: string): Promise<void>;
  toggleGroup(id: string): void;
  /** Sets the number of additional chats in one preview. */
  setPreviewExtra(id: string, count: number): void;
  menu(kind: "group" | "chat" | "ungrouped", id: string): ComposeNode;
  longPress(id: string): void;
  rename(id: string): void;
  /** Requests confirmation for a conversation deletion initiated by a swipe. */
  confirmSwipeDelete(id: string): void;
  drop(chatId: string, scopeId: string, groupId: string | null, targetId?: string): Promise<void>;
  /** Persists a new manual order after one character section is dropped onto another. */
  dropSection(sourceSectionId: string, targetSectionId: string): Promise<void>;
}

/** Declarative drag type for reordering whole character sections, distinct from per-chat drags. */
export const sectionDragType = 'character-sidebar.section';
/** Marks a section-reorder payload so a shared drop target can tell it from a chat-id payload. */
export interface SectionDragData { sectionId: string }
/** Recognizes a role-section payload separately from conversation identities. */
export function isSectionDragData(value: unknown): value is SectionDragData {
  return value !== null && typeof value === 'object' && typeof (value as { sectionId?: unknown }).sectionId === 'string';
}

/** Exact dimensions from the pre-migration native drawer, not browser CSS approximations. */
export const legacySidebarMetrics = Object.freeze({
  categoryStart: 20, categoryEnd: 12, categoryAvatar: 22, categoryRadius: 18,
  groupStart: 46, groupEnd: 12, groupRadius: 12,
  chatStart: 56, chatEnd: 12, chatHeight: 34, chatRadius: 8, railWidth: 20, swipeIconSize: 18,
  createHeight: 34, createRadius: 17, previewLimit: 4, previewStep: 10,
});

type SidebarRowBuilder = () => ComposeNode;

/** Builds the visible hierarchy for the host-owned sidebar scroll surface. */
function sidebarRowBuilders(ctx: ComposeDslContext, current: CurrentSidebar, state: SidebarLayoutState,
  actions: SidebarLayoutActions, defaultAvatar: string | null): SidebarRowBuilder[] {
  const colors = ctx.MaterialTheme.colorScheme, m = legacySidebarMetrics;
  const query = state.query.trim().toLocaleLowerCase();
  const ungroupedName = text("ungrouped");
  /** Matches the already lower-cased query against the localized group name. */
  const ungroupedSearch = ungroupedName.toLocaleLowerCase();
  const collapsed = new Set(query === '' ? state.collapsed : []), expandedGroups = new Set(state.expandedGroups);
  const streaming = new Set(current.chatSidebar.activeStreamingChatIds);
  const muted = colors.onSurfaceVariant.copy({ alpha: 0.80 });
  const rows: SidebarRowBuilder[] = [];
  const tree = new SidebarChatTree(current.chatSidebar.chats);
  const matching = tree.matching(current.chatSidebar.chats, chat => query === '' || chat.title.toLocaleLowerCase().includes(query));
  /** Encodes the exact plugin-owned drag scope without repeating its member directory. */
  function dragType(section: CharacterSidebarSection): string { return 'character-sidebar.chat:' + section.id; }
  /** Creates a fixed-size spacer for the sidebar hierarchy. */
  const gap = (width: number): ComposeNode => ctx.UI.Spacer({ width });

  /** Renders the existing contextual actions within their hover boundary. */
  function more(kind: "chat" | "group", id: string, selected = false): ComposeNode {
    return ctx.UI.HoverOnly({ key: 'sidebar-' + kind + '-menu-' + id + '-visibility', alwaysVisible: selected },
      actions.menu(kind, id));
  }

  /** Renders one aligned conversation row and its independent child expansion control. */
  function chatRow(chat: SidebarChatSummary, section: CharacterSidebarSection, groupId: string | null, depth = 0): ComposeNode {
    const selected = current.chatSidebar.currentChatId === chat.id;
    const titleColor = selected ? colors.onSecondaryContainer : muted;
    const running = streaming.has(chat.id);
    const status = ctx.UI.ActivityDots({ key: 'sidebar-status-' + chat.id, width: 10, height: 13.5,
      running, selected, restingColor: selected ? colors.onSecondaryContainer.copy({ alpha: 0.70 }) : colors.onSurfaceVariant.copy({ alpha: 0.30 }),
      activeColor: colors.primary });
    const content: ComposeNode[] = [ctx.UI.Draggable({ key: 'sidebar-chat-drag-' + chat.id, data: chat.id, dragType: dragType(section), enabled: true,
      feedback: ctx.UI.Row({ width: 220, height: 34, paddingHorizontal: 10, verticalAlignment: 'center', background: colors.surfaceContainerHighest, backgroundShape: { cornerRadius: 8 } },
        ctx.UI.Text({ text: chat.title, weight: 1, maxLines: 1, overflow: 'ellipsis', fontSize: 13, color: colors.onSurface })) }, status), gap(5), ctx.UI.Text({ key: 'sidebar-chat-title-' + chat.id, text: chat.title,
      weight: 1, fontSize: 13, fontWeight: selected ? '600' : '400', maxLines: 1, overflow: 'ellipsis', color: titleColor,
      ...{ letterSpacing: -0.1 } })];
    if (chat.pinned) content.push(gap(5), ctx.UI.Icon({ name: 'PushPin', size: 12, tint: titleColor.copy ? titleColor.copy({ alpha: 0.60 }) : titleColor }));
    if (chat.locked) content.push(gap(5), ctx.UI.Icon({ name: 'Lock', size: 12, tint: titleColor.copy ? titleColor.copy({ alpha: 0.60 }) : titleColor }));
    const children = tree.children.get(chat.id)!;
    if (children.length > 0) {
      const expanded = query !== '' || expandedGroups.has('children:' + chat.id);
      content.push(ctx.UI.IconButton({ key: 'sidebar-children-' + chat.id,
        content: ctx.UI.Icon({ name: expanded ? 'KeyboardArrowUp' : 'KeyboardArrowDown', size: 16, tint: colors.onSurfaceVariant.copy({ alpha: 0.78 }) }),
        width: 22, height: 22, shape: { cornerRadius: 6 },
        tooltip: expanded ? (text("collapseSubChats")) : (format("expandSubChats", children.length)),
        /** Changes presentation without interrupting any running conversation. */
        onClick: () => actions.toggleGroup('children:' + chat.id),
      }));
    }
    content.push(gap(4), more('chat', chat.id, selected));
    const surface = ctx.UI.Row({ key: 'sidebar-chat-hit-' + chat.id, weight: 1, height: 31,
      verticalAlignment: 'center', paddingHorizontal: 6,
      // Keep the hit target stable while the surrounding themed surface changes selection.
      modifier: ctx.Modifier.clip({ cornerRadius: m.chatRadius })
        .combinedClickable({ onClick: () => actions.activate(chat.id), onLongClick: () => actions.longPress(chat.id) }),
    }, content);
    // The plugin composes the rail; the host only understands ordinary Box
    // layout, generic hover styles and implicit visual transitions.
    const indicatorColor = selected ? colors.primary : colors.onSurface.copy({ alpha: 0 });
    const rail = ctx.UI.Box({ key: 'sidebar-chat-rail-' + chat.id, width: m.railWidth,
      height: m.chatHeight, contentAlignment: 'center' }, [
      ctx.UI.Box({ key: 'sidebar-chat-rail-base-' + chat.id, width: 1, height: m.chatHeight,
        backgroundColor: colors.outlineVariant.copy({ alpha: 0.45 }) }),
      ctx.UI.Box({ key: 'sidebar-chat-rail-indicator-' + chat.id, width: selected ? 2 : 1,
        height: selected ? 16 : 0, backgroundColor: indicatorColor, backgroundShape: { cornerRadius: 1.5 },
        animation: { durationMillis: 160, curve: 'easeOutCubic' },
        hoverStyle: { width: 2, height: selected ? 16 : 10,
          backgroundColor: selected ? colors.primary : colors.onSurface.copy({ alpha: 0.55 }) } }),
    ]);
    return ctx.UI.DragTarget({ key: 'sidebar-chat-drop-' + chat.id, acceptedTypes: [dragType(section)],
      excludedData: [chat.id],
      hoverBorderColor: colors.primary.copy({ alpha: 0.55 }), shape: { cornerRadius: 8 }, fillMaxWidth: true,
      onDrop: (id) => actions.drop(String(id), section.id, groupId, chat.id) },
    ctx.UI.HoverRegion({ key: 'sidebar-chat-hover-' + chat.id, fillMaxWidth: true },
    ctx.UI.Row({ key: 'sidebar-chat-' + chat.id, fillMaxWidth: true, height: m.chatHeight,
      paddingStart: m.chatStart + depth * 16, paddingEnd: m.chatEnd, verticalAlignment: 'center' }, [rail, gap(2),
      ctx.UI.HoverRegion({ weight: 1, hoverBackground: colors.onSurfaceVariant.copy({ alpha: 0.07 }), shape: { cornerRadius: m.chatRadius } },
        ctx.UI.SwipeActions({ key: 'sidebar-chat-swipe-' + chat.id, actionThreshold: 0.5,
          height: 31, modifier: ctx.Modifier.clip({ cornerRadius: m.chatRadius }),
          onStartAction: () => actions.rename(chat.id), onEndAction: () => actions.confirmSwipeDelete(chat.id),
          startBackground: ctx.UI.Box({ fillMaxSize: true, paddingStart: 12, background: colors.primary, contentAlignment: 'start' },
            ctx.UI.Icon({ name: 'Edit', size: m.swipeIconSize, width: m.swipeIconSize, height: m.swipeIconSize, tint: colors.onPrimary })),
          endBackground: ctx.UI.Box({ fillMaxSize: true, paddingEnd: 12, background: colors.error, contentAlignment: 'end' },
            ctx.UI.Icon({ name: 'Delete', size: m.swipeIconSize, width: m.swipeIconSize, height: m.swipeIconSize, tint: colors.onError })),
        }, ctx.UI.Card({ key: 'sidebar-chat-surface-' + chat.id, fillMaxSize: true, themeSurface: 'sidebarButton',
          containerColor: colors.secondaryContainer.copy({ alpha: selected ? 0.78 : 0 }),
          shape: { cornerRadius: m.chatRadius },
          border: { width: 1, color: colors.onSecondaryContainer.copy({ alpha: selected ? 0.08 : 0 }) },
        }, surface)))])));
  }

  /** Renders the preview subset and counts hidden chats directly from its size. */
  function chats(values: SidebarChatSummary[], id: string, section: CharacterSidebarSection, groupId: string | null, matchAll = false): SidebarRowBuilder[] {
    const matches = values.filter(chat => tree.roots.has(chat.id) && (matchAll || matching.has(chat.id)));
    const extra = state.previewExtras[id] ?? 0;
    let optional = 0;
    const preview = query !== '' ? matches : matches.filter((chat, index) => {
      if (index < m.previewLimit || chat.pinned || current.chatSidebar.currentChatId === chat.id || streaming.has(chat.id)) return true;
      optional++;
      return optional <= extra;
    });
    const result: SidebarRowBuilder[] = [];
    /** Flattens only visible branches into the existing lazy row surface. */
    function append(chat: SidebarChatSummary, depth: number): void {
      result.push(() => chatRow(chat, section, groupId, depth));
      if (query !== '' || expandedGroups.has('children:' + chat.id)) {
        for (const child of tree.children.get(chat.id)!) {
          if (matchAll || matching.has(child.id)) append(child, depth + 1);
        }
      }
    }
    for (const chat of preview) append(chat, 0);
    const hidden = matches.length - preview.length;
    const expanded = hidden === 0;
    if (optional > 0) result.push(() => ctx.UI.Row({
      key: 'sidebar-preview-' + id, fillMaxWidth: true, paddingStart: m.chatStart, paddingEnd: m.chatEnd, paddingTop: 2,
      height: 34, verticalAlignment: 'center', spacing: 8,
      onClick: () => actions.setPreviewExtra(id, expanded ? 0 : extra + m.previewStep),
    }, [ctx.UI.Icon({ name: expanded ? 'ExpandLess' : 'ExpandMore', size: 18, tint: colors.onSurfaceVariant.copy({ alpha: 0.72 }) }),
      ctx.UI.Text({ text: expanded ? (text("showLess")) : (format("showMore", hidden)), style: 'labelMedium', fontWeight: '600', color: colors.onSurfaceVariant.copy({ alpha: 0.72 }) })]));
    return result;
  }

  /** Renders the character header above its conversation groups. */
  function category(section: CharacterSidebarSection): ComposeNode {
    const sectionCollapsed = collapsed.has(section.id);
    const avatar = section.groupPortrait !== undefined ? renderGroupAvatar(ctx, section.groupPortrait, defaultAvatar, m.categoryAvatar, 'sidebar-avatar-' + section.id) : section.kind === 'card' ? ctx.UI.Image({ key: 'sidebar-avatar-' + section.id,
      uri: section.avatarUri ?? defaultAvatar ?? '', width: m.categoryAvatar, height: m.categoryAvatar, contentScale: 'crop',
      contentDescription: section.title, modifier: ctx.Modifier.clip({ type: 'circle' }) })
      : ctx.UI.Box({ width: m.categoryAvatar, height: m.categoryAvatar, contentAlignment: 'center',
        background: colors.surfaceContainerLow.copy({ alpha: 0.72 }), backgroundShape: { type: 'circle' } },
      ctx.UI.Icon({ name: section.kind === 'group' ? 'Groups' : 'AccountTree', size: 14, tint: colors.onSurfaceVariant }));
    // Only role-card headers participate in manual reordering; role groups keep their member-driven order.
    const reorderable = section.kind === 'card';
    /** Shared drag payload: both the whole-header long press and the handle drag reorder the same section. */
    const sectionDragData = { sectionId: section.id };
    /** Card-shaped feedback shown while a section is dragged. */
    const sectionFeedback = () => ctx.UI.Row({ width: 180, height: 30, paddingHorizontal: 10, verticalAlignment: 'center',
      background: colors.surfaceContainerHighest, backgroundShape: { cornerRadius: 8 } },
      ctx.UI.Text({ text: section.title, weight: 1, maxLines: 1, overflow: 'ellipsis', fontSize: 13, color: colors.onSurface }));
    // The handle sits at the right edge. With the pointer anchor, feedback would
    // start at the handle and paint the card to its right, so the card appears to
    // begin at the right side instead of where it was. Shift the handled feedback
    // left by its own width so the grabbed right edge stays under the pointer.
    const handleFeedback = ctx.UI.Row({ width: 180, height: 30, paddingHorizontal: 10, verticalAlignment: 'center',
      background: colors.surfaceContainerHighest, backgroundShape: { cornerRadius: 8 },
      modifier: ctx.Modifier.offset({ x: -180 }) },
      ctx.UI.Text({ text: section.title, weight: 1, maxLines: 1, overflow: 'ellipsis', fontSize: 13, color: colors.onSurface }));
    // A dedicated immediate Draggable on the icon makes a plain press start the
    // drag; the enclosing header keeps its long-press-only Draggable as before.
    const dragHandle = ctx.UI.Draggable({ key: 'sidebar-section-handle-' + section.id,
      data: sectionDragData, dragType: sectionDragType, enabled: !state.busy,
      feedback: handleFeedback },
      ctx.UI.Tooltip({ message: text("reorderCharacterCard") },
        ctx.UI.Icon({ name: 'DragIndicator', size: 16, tint: colors.onSurfaceVariant.copy({ alpha: 0.5 }) })));
    const header = ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: 'center', height: 24, onClick: () => actions.toggleSection(section.id),
      modifier: ctx.Modifier.clip({ cornerRadius: m.categoryRadius }) }, [avatar, gap(8),
      ctx.UI.Text({ text: section.title, style: 'titleSmall', fontWeight: '700', maxLines: 1, overflow: 'ellipsis',
        modifier: ctx.Modifier.widthIn({ max: 170 }), color: colors.onSurface }), gap(8),
      ctx.UI.Text({ text: String(section.chats.length), style: 'labelSmall', fontWeight: '700', color: colors.onSurfaceVariant.copy({ alpha: 0.64 }) }),
      ctx.UI.GradientRule({ weight: 1, paddingHorizontal: 10, height: 2, startColor: colors.outlineVariant.copy({ alpha: 0.62 }), endColor: colors.outlineVariant.copy({ alpha: 0 }) }),
      ...(reorderable ? [dragHandle] : []),
      ctx.UI.Icon({ name: sectionCollapsed ? 'KeyboardArrowDown' : 'KeyboardArrowUp', size: 18, tint: colors.onSurfaceVariant.copy({ alpha: 0.78 }) }),
    ]);
    const draggableHeader = reorderable ? ctx.UI.Draggable({ key: 'sidebar-section-drag-' + section.id,
      data: sectionDragData, dragType: sectionDragType, enabled: !state.busy, longPress: true,
      feedback: sectionFeedback() }, header) : header;
    return ctx.UI.Column({ key: 'sidebar-section-' + section.id, fillMaxWidth: true,
      paddingStart: m.categoryStart, paddingEnd: m.categoryEnd, paddingTop: 5, paddingBottom: 5 },
      ctx.UI.DragTarget({ key: 'sidebar-category-drop-' + section.id,
        acceptedTypes: reorderable ? [dragType(section), sectionDragType] : [dragType(section)],
        hoverBorderColor: colors.primary.copy({ alpha: 0.55 }), shape: { cornerRadius: m.categoryRadius },
        onDrop: (data) => isSectionDragData(data)
          ? actions.dropSection(data.sectionId, section.id)
          : actions.drop(String(data), section.id, null) },
      draggableHeader));
  }

  /** Uses the shared sidebar material for grouped and ungrouped conversation headers. */
  function groupRow(group: ConversationSidebarGroup, section: CharacterSidebarSection, ungrouped = false): ComposeNode {
    const expanded = !collapsed.has('group:' + group.id);
    const groupBody = ctx.UI.Row({ fillMaxWidth: true, verticalAlignment: 'center', paddingStart: 12, paddingEnd: 8,
      paddingTop: 2, paddingBottom: 2, onClick: () => actions.toggleSection('group:' + group.id) }, [
      ctx.UI.Icon({ name: 'FolderOutlined', size: 16, tint: colors.onSurfaceVariant.copy({ alpha: 0.76 }) }), gap(7),
      ctx.UI.Text({ text: group.name, weight: 1, style: 'labelLarge', fontWeight: '700', maxLines: 1, overflow: 'ellipsis', color: colors.onSurface.copy({ alpha: 1 }) }),
      ...(group.pinned ? [gap(4), ctx.UI.Icon({ name: 'PushPinRounded', size: 12, tint: colors.onSurfaceVariant.copy({ alpha: 0.65 }) })] : []),
      gap(2), ungrouped ? ctx.UI.HoverOnly({ width: 24, height: 24 }, actions.menu('ungrouped', section.id)) : more('group', group.id), gap(2),
      ctx.UI.Icon({ name: expanded ? 'KeyboardArrowUp' : 'KeyboardArrowDown', size: 18, tint: colors.onSurfaceVariant.copy({ alpha: 0.62 }) }),
    ]);
    return ctx.UI.Column({ key: 'sidebar-group-' + group.id, fillMaxWidth: true, paddingStart: m.groupStart,
      paddingEnd: m.groupEnd, paddingTop: 3, paddingBottom: 3 },
      ctx.UI.DragTarget({ key: 'sidebar-group-drop-' + group.id, acceptedTypes: [dragType(section)],
        hoverBorderColor: colors.primary.copy({ alpha: 0.55 }), shape: { cornerRadius: m.groupRadius },
        onDrop: (id) => actions.drop(String(id), section.id, ungrouped ? null : group.id) },
      ctx.UI.HoverRegion({ shape: { cornerRadius: m.groupRadius } },
        ctx.UI.Card({ key: 'sidebar-group-surface-' + group.id, fillMaxWidth: true, themeSurface: 'sidebarButton',
          containerColor: colors.surfaceContainerLow.copy({ alpha: 0.72 }), shape: { cornerRadius: m.groupRadius },
          border: { width: 1, color: colors.outlineVariant.copy({ alpha: 0.24 }) },
        }, groupBody))));
  }

  const sections: CharacterSidebarSection[] = state.data.view === 'characters' ? state.data.sections : state.data.scopes.map(scope => ({
    id: scope.id, title: scope.title, kind: scope.kind ?? 'unbound', selection: scope.ownerSelection, avatarUri: scope.avatarUri ?? null, groupPortrait: scope.groupPortrait,
    chats: [...scope.ungrouped, ...scope.groups.flatMap(group => group.chats)], conversationGroups: scope.groups, ungroupedChats: scope.ungrouped,
  }));
  for (const section of sections) {
    const groups = (section.conversationGroups ?? []).filter(group => group.chats.length === 0 || group.chats.some(chat => tree.roots.has(chat.id)));
    const ungrouped = (section.ungroupedChats ?? section.chats).filter(chat => tree.roots.has(chat.id));
    if (ungrouped.length === 0 && groups.length === 0) continue;
    const categoryMatches = query === '' || section.title.toLocaleLowerCase().includes(query);
    const visibleGroups = groups.filter(group => categoryMatches || group.name.toLocaleLowerCase().includes(query) || group.chats.some(chat => tree.roots.has(chat.id) && matching.has(chat.id)));
    if (!categoryMatches && visibleGroups.length === 0 && !ungrouped.some(chat => matching.has(chat.id))) continue;
    rows.push(() => category(section));
    if (collapsed.has(section.id)) continue;
    for (const group of visibleGroups) {
      rows.push(() => groupRow(group, section));
      if (!collapsed.has('group:' + group.id)) rows.push(...chats(group.chats, group.id, section, group.id, categoryMatches || group.name.toLocaleLowerCase().includes(query)));
    }
    if (ungrouped.length > 0 && (categoryMatches || ungroupedSearch.includes(query) || ungrouped.some(chat => matching.has(chat.id)))) {
      const id = 'ungrouped:' + section.id;
      rows.push(() => groupRow({ id, name: ungroupedName, pinned: ungrouped.every(chat => chat.pinned), displayOrder: 0, chats: ungrouped }, section, true));
      if (!collapsed.has('group:' + id)) rows.push(...chats(ungrouped, id, section, null, categoryMatches || ungroupedSearch.includes(query)));
    }
  }
  if (rows.length === 0) rows.push(() => ctx.UI.Text({ text: query === '' ? (text("noChatsYet")) : (text("noMatchingChats")), height: m.chatHeight, color: muted, fontSize: 12, paddingHorizontal: 20 }));
  return rows;
}

/** Retains lightweight row factories and materializes only the viewport's buffered window. */
export function nativeSidebarItems(ctx: ComposeDslContext, current: CurrentSidebar, state: SidebarLayoutState,
  actions: SidebarLayoutActions, defaultAvatar: string | null): ComposeLazyItems {
  const rows = ctx.useMemo('native-sidebar-row-builders',
    () => sidebarRowBuilders(ctx, current, state, actions, defaultAvatar),
    [current.chatSidebar, state.data, state.query, state.collapsed, state.expandedGroups, state.previewExtras, state.busy,
      defaultAvatar, ctx.MaterialTheme.colorScheme]);
  return ctx.lazyItems({ key: 'native-sidebar-rows', itemCount: rows.length,
    itemExtent: legacySidebarMetrics.chatHeight, initialItemCount: 24, variableExtent: true },
    /** Creates controls and callbacks only for rows entering the live window. */
    index => rows[index]());
}
