// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';

import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart'
    show RuntimeDeviceSurface;
import '../../../l10n/AppLocalization.dart';
import '../../main/components/NavigationDrawerAppearance.dart';
import '../chat/components/workspace/WorkspaceArtifactOwner.dart';
import '../chat/components/workspace/device/WorkspaceDeviceSurfacePicker.dart';
import '../chat/viewmodel/ChatMessageLookupRequests.dart';
import '../update/AppUpdateBadge.dart';
import 'MossBrowser.dart';
import 'MossChrome.dart';
import 'MossCodex.dart';
import 'MossConversation.dart';
import 'MossExtensions.dart';
import 'MossMemoryPage.dart';
import 'MossPress.dart';
import 'MossResultCards.dart';
import 'MossScheduleDialog.dart';
import 'MossSetup.dart';
import 'MossTaskGlyph.dart';
import 'MossTaskReceipt.dart';
import 'MossTimeline.dart' show mossClock;
import 'MossWelcome.dart';

part 'MossSidebarActivities.dart';
part 'MossSidebarBrowser.dart';

String _text(BuildContext context, String zh, String en, String fr) =>
    switch (Localizations.localeOf(context).languageCode) {
      'zh' => zh,
      'fr' => fr,
      _ => en,
    };

String mossTasksLabel(BuildContext context) =>
    _text(context, '任务', 'Tasks', 'Tâches');

double _sidebarRowSize(BuildContext context) =>
    Theme.of(context).materialTapTargetSize == MaterialTapTargetSize.shrinkWrap
        ? 32
        : 44;

/// Keep drawings on the same optical grid in the drawer and the compact rail.
enum MossNavIcon {
  conversation(
    '<path d="M20.8 11.4c0 5.1-4.3 8.6-9.1 8.6-1.5 0-2.8-.2-4-.8L3 20.6l1.4-4.5A8 8 0 0 1 3 11.4C3 6.8 7 3.5 12 3.5s8.8 3.3 8.8 7.9Z"/><path d="M8.2 11.7h.1m3.6 0h.2m3.6 0h.1" stroke-width="2.4"/>',
  ),
  tasks(
    '<rect x="3.3" y="3.3" width="17.4" height="17.4" rx="5.6"/><path d="m7.6 12.2 2.9 3 6.1-6.4"/>',
  ),
  results(
    '<path d="M3 8V6a2 2 0 0 1 2-2h4l2.6 3H19a2 2 0 0 1 2 2v8a3 3 0 0 1-3 3H6a3 3 0 0 1-3-3V8Zm0 2h18"/>',
  ),
  agents(
    '<rect x="2.5" y="5" width="19" height="14.5" rx="4.5"/><path d="m7 10 2.5 2.25L7 14.5m5 .1h4.5M12 5V2.8"/>',
  ),
  browser(
    '<circle cx="12" cy="12" r="9"/><path d="M3 12h18M12 3c5 4.8 5 13.2 0 18-5-4.8-5-13.2 0-18Z"/>',
  ),
  memory(
    '<path d="M11 3C8 4 7 5.5 7 8a4.5 4.5 0 0 0-3 7.8A4.4 4.4 0 0 0 11 20V3Zm3 2a4.5 4.5 0 0 1 3.5 4A4.6 4.6 0 0 1 20 17a4 4 0 0 1-6 3M7 13c2 .4 3 1 4 3m3-3c2-.3 3.2-1.6 3.5-4"/>',
  ),
  style(
    '<path d="M3 7h3m5 0h10M3 17h10m5 0h3"/><circle cx="8.5" cy="7" r="2.5"/><circle cx="15.5" cy="17" r="2.5"/>',
  ),
  extensions(
    '<rect x="3" y="3" width="7" height="7" rx="2.2"/><rect x="3" y="14" width="7" height="7" rx="2.2"/><rect x="14" y="14" width="7" height="7" rx="2.2"/><path d="M14 6.5h7m-3.5-3.5v7"/>',
  ),
  devices(
    '<rect x="13.5" y="9" width="8" height="12" rx="2.1"/><path d="M10.5 16H5a2.5 2.5 0 0 1-2.5-2.5V6A2.5 2.5 0 0 1 5 3.5h11A2.5 2.5 0 0 1 18.5 6M8 16v4m-3 0h5.5m6.8-2h.4"/>',
  ),
  search('<circle cx="10.6" cy="10.6" r="6.8"/><path d="m15.8 15.8 4.8 4.8"/>'),
  menu('<path d="M4 7.5h16M4 12h16M4 16.5h10"/>'),
  collapse('<path d="m14.5 6-6 6 6 6"/>'),
  archive('<path d="M3 4h18v4H3zM5 8v12h14V8m-9 4h4"/>'),
  appearance(
    '<circle cx="12" cy="12" r="8.8"/><path d="M12 3.2a8.8 8.8 0 0 0 0 17.6Z" fill="currentColor"/>',
  ),
  settings(
    '<path d="m9 4 1-2h4l1 2 2 1h2l2 3-1 3v2l1 3-2 3h-2l-2 1-1 2h-4l-1-2-2-1H5l-2-3 1-3v-2L3 8l2-3h2Z"/><circle cx="12" cy="12" r="3.5"/>',
  ),
  more('<path d="M5 12h.1m6.8 0h.1m6.8 0h.1" stroke-width="3.6"/>');

  const MossNavIcon(this.path);
  final String path;
  Widget draw(Color color, {double size = 20}) => SvgPicture.string(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-linecap="round" stroke-linejoin="round" stroke-width="1.75">$path</svg>',
    width: size,
    height: size,
    theme: SvgTheme(currentColor: color),
    excludeFromSemantics: true,
  );
}

class MossDrawerHeader extends StatelessWidget {
  const MossDrawerHeader({
    super.key,
    required this.workspaceLabel,
    required this.onWorkspace,
    required this.onMoss,
    required this.onCollapse,
    required this.collapseLabel,
  });
  final String workspaceLabel, collapseLabel;
  final VoidCallback onWorkspace, onMoss;
  final VoidCallback? onCollapse;

  @override
  Widget build(BuildContext context) {
    final colors = MossChrome.of(context);
    final desktop = onCollapse != null;
    Widget mode(String title, bool selected, VoidCallback tap) => Expanded(
      child: MossPress(
        key: ValueKey(
          selected
              ? 'chat-sidebar-tab:native.moss'
              : 'chat-sidebar-workspace-tab',
        ),
        onTap: tap,
        selected: selected,
        label: title,
        child: Center(
          child: Container(
            height: 24,
            alignment: Alignment.center,
            decoration: BoxDecoration(
              borderRadius: BorderRadius.circular(14),
              color: selected ? colors.selected : Colors.transparent,
            ),
            padding: const EdgeInsets.symmetric(horizontal: 3),
            child: FittedBox(
              fit: BoxFit.scaleDown,
              child: Text(
                title,
                maxLines: 1,
                style: TextStyle(
                  fontSize: 11.5,
                  fontWeight: selected ? FontWeight.w700 : FontWeight.w500,
                  color: selected ? colors.onSelected : colors.muted,
                ),
              ),
            ),
          ),
        ),
      ),
    );
    return SizedBox(
      height: desktop ? 76 : 74,
      child: LayoutBuilder(
        builder: (context, box) {
          final narrow = box.maxWidth < 255;
          return Padding(
            padding: EdgeInsetsDirectional.fromSTEB(
              narrow
                  ? 10
                  : desktop
                  ? 20
                  : 18,
              0,
              desktop ? 4 : 13,
              desktop ? 12 : 0,
            ),
            child: Row(
              children: [
                Expanded(
                  child: Align(
                    alignment: AlignmentDirectional.centerStart,
                    child: AppUpdateBadge(
                      child: FittedBox(
                        fit: BoxFit.scaleDown,
                        child: Text(
                          'Operit',
                          maxLines: 1,
                          style: TextStyle(
                            fontSize: 24,
                            letterSpacing: -1.2,
                            fontWeight: FontWeight.w700,
                            color: colors.ink,
                          ),
                        ),
                      ),
                    ),
                  ),
                ),
                const SizedBox(width: 6),
                SizedBox(
                  width: narrow ? 96 : 112,
                  height: 44,
                  key: const ValueKey('chat-sidebar-segmented-switch'),
                  child: Stack(
                    alignment: Alignment.center,
                    children: [
                      Container(
                        height: 30,
                        decoration: BoxDecoration(
                          color: colors.ink.withValues(alpha: .05),
                          borderRadius: BorderRadius.circular(17),
                        ),
                      ),
                      Padding(
                        padding: const EdgeInsets.symmetric(horizontal: 3),
                        child: Row(
                          children: [
                            mode(workspaceLabel, false, onWorkspace),
                            mode('moss', true, onMoss),
                          ],
                        ),
                      ),
                    ],
                  ),
                ),
                if (desktop)
                  Tooltip(
                    message: collapseLabel,
                    child: MossPress(
                      onTap: onCollapse,
                      child: Center(
                        child: MossNavIcon.collapse.draw(colors.muted),
                      ),
                    ),
                  ),
              ],
            ),
          );
        },
      ),
    );
  }
}

class MossDrawerFooter extends StatelessWidget {
  const MossDrawerFooter({
    super.key,
    required this.packages,
    required this.settings,
    required this.onPackages,
    required this.onSettings,
    required this.onTheme,
  });
  final String packages, settings;
  final VoidCallback onPackages, onSettings, onTheme;

  @override
  Widget build(BuildContext context) {
    final palette = MossChrome.of(context);
    Widget item(MossNavIcon icon, String label, VoidCallback action) =>
        Expanded(
          child: Tooltip(
            message: label,
            child: MossPress(
              onTap: action,
              child: Row(
                mainAxisAlignment: MainAxisAlignment.center,
                children: [
                  icon.draw(palette.text, size: 17),
                  const SizedBox(width: 6),
                  Flexible(
                    child: Text(
                      label,
                      maxLines: 1,
                      overflow: TextOverflow.ellipsis,
                      style: TextStyle(color: palette.text, fontSize: 12),
                    ),
                  ),
                ],
              ),
            ),
          ),
        );
    return DecoratedBox(
      decoration: BoxDecoration(
        border: Border(top: BorderSide(color: palette.edge)),
      ),
      child: Padding(
        padding: const EdgeInsets.fromLTRB(12, 4, 12, 12),
        child: Row(
          children: [
            item(MossNavIcon.archive, packages, onPackages),
            item(MossNavIcon.settings, settings, onSettings),
            MossPress(
              onTap: onTheme,
              label: _text(
                context,
                '切换明暗外观',
                'Toggle appearance',
                'Changer de thème',
              ),
              child: Center(child: MossNavIcon.appearance.draw(palette.text)),
            ),
          ],
        ),
      ),
    );
  }
}

class MossSidebarContent extends StatelessWidget {
  const MossSidebarContent({
    super.key,
    required this.clients,
    required this.onOpenMainConversation,
    this.browserController,
  });

  final GeneratedCoreProxyClients clients;
  final VoidCallback? onOpenMainConversation;
  final MossBrowserController? browserController;

  @override
  Widget build(BuildContext context) {
    final browser = browserController ?? MossBrowserController.instance;
    final feed = MossActivityFeed.of(clients);
    final colors = MossChrome.of(context);
    final tint = colors.text;
    final muted = colors.muted;
    String tr(String zh, String en, String fr) => _text(context, zh, en, fr);

    Widget row(
      String key,
      MossNavIcon icon,
      String label,
      VoidCallback? tap, {
      bool selected = false,
      Widget? accessory,
      String? hint,
    }) {
      final foreground = selected ? colors.onSelected : tint;
      final content = MossPress(
        key: ValueKey('moss-sidebar-$key'),
        onTap: tap,
        selected: selected,
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: selected ? colors.selected : Colors.transparent,
            borderRadius: BorderRadius.circular(23),
          ),
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 14, vertical: 10),
            child: Row(
              children: [
                icon.draw(foreground),
                const SizedBox(width: 13),
                Expanded(
                  child: Text(
                    label,
                    maxLines: 1,
                    overflow: TextOverflow.ellipsis,
                    style: TextStyle(
                      color: foreground,
                      fontSize: 14.5,
                      height: 1.4,
                      fontWeight: selected ? FontWeight.w700 : FontWeight.w500,
                    ),
                  ),
                ),
                if (accessory != null) ...[const SizedBox(width: 6), accessory],
              ],
            ),
          ),
        ),
      );
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 1),
        child: hint == null ? content : Tooltip(message: hint, child: content),
      );
    }

    Widget taskCount() {
      final count = feed.items.length;
      final attention = feed.pending;
      if (feed.failed) {
        return Tooltip(
          message: tr(
            '任务状态不可用',
            'Task status unavailable',
            'État indisponible',
          ),
          child: Icon(Icons.info_outline_rounded, size: 16, color: muted),
        );
      }
      if (count == 0) return const SizedBox.shrink();
      final color = attention > 0 ? colors.attention : colors.onSelected;
      return DecoratedBox(
        decoration: BoxDecoration(
          color: attention > 0 ? colors.attentionSurface : colors.selected,
          borderRadius: BorderRadius.circular(12),
        ),
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 2),
          child: Text(
            count > 99 ? '99+' : '$count',
            style: TextStyle(
              fontSize: 12,
              color: color,
              fontWeight: FontWeight.w700,
            ),
          ),
        ),
      );
    }

    return CustomScrollView(
      primary: false,
      key: const PageStorageKey('moss-sidebar-scroll'),
      slivers: [
        SliverPadding(
          padding: const EdgeInsets.fromLTRB(12, 4, 12, 0),
          sliver: SliverList.list(
            children: [
              Row(
                children: [
                  Expanded(
                    child: row(
                      'main-chat',
                      MossNavIcon.conversation,
                      tr('主对话', 'Main conversation', 'Discussion'),
                      onOpenMainConversation,
                      selected: true,
                    ),
                  ),
                  const SizedBox(width: 4),
                  Tooltip(
                    message: tr(
                      '搜索对话与收藏',
                      'Search and favorites',
                      'Recherche et favoris',
                    ),
                    child: MossPress(
                      key: const ValueKey('moss-sidebar-search'),
                      onTap: () {
                        onOpenMainConversation?.call();
                        ChatMessageLookupRequests.open(mossConversationId);
                      },
                      child: Center(
                        child: MossNavIcon.search.draw(tint, size: 19),
                      ),
                    ),
                  ),
                ],
              ),
              ListenableBuilder(
                listenable: feed,
                builder: (_, _) => row(
                  'schedule',
                  MossNavIcon.tasks,
                  mossTasksLabel(context),
                  () => openMossScheduleDialog(context, clients: clients),
                  accessory: taskCount(),
                  hint: mossScheduleLabel(context),
                ),
              ),
              row(
                'results',
                MossNavIcon.results,
                mossDeliveriesLabel(context),
                () => openMossDeliveries(context, clients),
              ),
              row(
                'agents',
                MossNavIcon.agents,
                mossAgentsLabel(context),
                () => openMossCodex(context, clients),
                accessory: Text('Codex', style: TextStyle(color: muted, fontSize: 12)),
              ),
              _SidebarBrowser(
                browser: browser,
                clients: clients,
                header: (toggle, chevron) => row(
                  'browser',
                  MossNavIcon.browser,
                  mossBrowserLabel(context),
                  toggle,
                  accessory: chevron,
                ),
              ),
            ],
          ),
        ),
        _SidebarActivities(feed: feed, clients: clients),
        SliverFillRemaining(
          hasScrollBody: false,
          child: Column(
            mainAxisAlignment: MainAxisAlignment.end,
            crossAxisAlignment: CrossAxisAlignment.stretch,
            children: [
              Padding(
                padding: const EdgeInsets.fromLTRB(24, 24, 24, 10),
                child: ColoredBox(
                  color: colors.edge,
                  child: const SizedBox(height: 1),
                ),
              ),
              Padding(
                padding: const EdgeInsets.fromLTRB(12, 0, 12, 14),
                child: Column(
                  children: [
                    row(
                      'memory',
                      MossNavIcon.memory,
                      mossMemoryLabel(context),
                      () => openMossMemory(context, clients),
                    ),
                    row(
                      'setup',
                      MossNavIcon.style,
                      mossSetupLabel(context),
                      () => showMossSetup(context, clients),
                    ),
                    row(
                      'deployment',
                      MossNavIcon.devices,
                      mossDeploymentLabel(context),
                      () => openMossDeployment(context, clients),
                    ),
                    row(
                      'extensions',
                      MossNavIcon.extensions,
                      mossExtensionsLabel(context),
                      () => openMossExtensions(context, clients),
                    ),
                  ],
                ),
              ),
            ],
          ),
        ),
      ],
    );
  }
}

class MossRailActions extends StatelessWidget {
  const MossRailActions({
    super.key,
    required this.clients,
    required this.appearance,
    required this.onExpandSidebar,
  });
  final GeneratedCoreProxyClients clients;
  final NavigationDrawerAppearance appearance;
  final VoidCallback? onExpandSidebar;
  @override
  Widget build(BuildContext context) {
    Widget item(
      String id,
      String label,
      MossNavIcon icon,
      VoidCallback? action,
    ) {
      return Padding(
        padding: const EdgeInsets.symmetric(vertical: 2),
        child: Center(
          child: Tooltip(
            message: label,
            child: MossPress(
              key: ValueKey('moss-rail-$id'),
              onTap: action,
              child: SizedBox.square(
                dimension: 44,
                child: Center(child: icon.draw(appearance.itemColor)),
              ),
            ),
          ),
        ),
      );
    }

    final expand = onExpandSidebar;
    return Column(
      mainAxisSize: MainAxisSize.min,
      children: [
        item(
          'schedule',
          mossScheduleLabel(context),
          MossNavIcon.tasks,
          () => openMossScheduleDialog(context, clients: clients),
        ),
        item(
          'results',
          mossDeliveriesLabel(context),
          MossNavIcon.results,
          () => openMossDeliveries(context, clients),
        ),
        item(
          'agents',
          mossAgentsLabel(context),
          MossNavIcon.agents,
          () => openMossCodex(context, clients),
        ),
        item(
          'browser',
          mossBrowserLabel(context),
          MossNavIcon.browser,
          expand == null
              ? null
              : () {
                  _SidebarBrowser.requestOpen(context);
                  expand();
                },
        ),
        item(
          'memory',
          mossMemoryLabel(context),
          MossNavIcon.memory,
          () => openMossMemory(context, clients),
        ),
        item(
          'extensions',
          mossExtensionsLabel(context),
          MossNavIcon.extensions,
          () => openMossExtensions(context, clients),
        ),
      ],
    );
  }
}

/// The main view needs one compact return path while the drawer is closed.
class MossTaskPill extends StatelessWidget {
  const MossTaskPill({super.key, required this.clients});
  final GeneratedCoreProxyClients clients;
  @override
  Widget build(BuildContext context) {
    final feed = MossActivityFeed.of(clients);
    return ListenableBuilder(
      listenable: feed,
      builder: (context, _) {
        if (feed.items.isEmpty) return const SizedBox.shrink();
        final waiting = feed.pending;
        final count = waiting > 0 ? waiting : feed.items.length;
        final palette = MossChrome.of(context);
        final color = waiting > 0 ? palette.attention : palette.onSelected;
        final label = waiting > 0
            ? _text(
                context,
                '$count 项待处理',
                '$count need you',
                '$count à traiter',
              )
            : _text(
                context,
                '$count 项后台任务',
                '$count in progress',
                '$count en cours',
              );
        final target = feed.items.length == 1 || waiting == 1
            ? feed.items.first.run
            : null;
        return MossPress(
          key: const ValueKey('moss-task-pill'),
          onTap: () => openMossScheduleDialog(
            context,
            clients: clients,
            initialTask: target,
          ),
          child: Center(
            widthFactor: 1,
            child: DecoratedBox(
              decoration: BoxDecoration(
                color: waiting > 0
                    ? palette.attentionSurface
                    : palette.selected,
                borderRadius: BorderRadius.circular(18),
              ),
              child: Padding(
                padding: const EdgeInsets.symmetric(
                  horizontal: 10,
                  vertical: 7,
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  children: [
                    MossTaskGlyph(
                      feed.items.first.status,
                      color: color,
                      size: 16,
                    ),
                    const SizedBox(width: 5),
                    Flexible(
                      child: Text(
                        label,
                        style: TextStyle(
                          color: color,
                          fontSize: 12,
                          fontWeight: FontWeight.w600,
                        ),
                        maxLines: 1,
                        overflow: TextOverflow.ellipsis,
                      ),
                    ),
                  ],
                ),
              ),
            ),
          ),
        );
      },
    );
  }
}
