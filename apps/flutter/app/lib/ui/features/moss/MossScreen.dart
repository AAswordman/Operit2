// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart';

import '../../../core/bridge/ProxyCoreRuntimeBridge.dart';
import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../l10n/generated/app_localizations.dart';
import '../../main/TopBarController.dart';
import '../chat/screens/AIChatScreen.dart';
import '../chat/viewmodel/ChatMessageLookupRequests.dart';
import 'MossChrome.dart';
import 'MossAvatar.dart';
import 'MossDashboard.dart';
import 'MossConversation.dart';
import 'MossDeployment.dart';
import 'MossPress.dart';
import 'MossSidebar.dart';
import 'MossOnboardingData.dart';
import 'MossReplyActivity.dart';
import 'MossResultCards.dart' show MossFileWorkspace;
import 'MossSetup.dart';
import 'MossUsagePanel.dart';
import 'MossWelcome.dart';

class MossScreen extends StatefulWidget {
  const MossScreen({
    super.key,
    required this.onOpenDeviceSettings,
    this.clients = const GeneratedCoreProxyClients(ProxyCoreRuntimeBridge()),
  });

  final VoidCallback onOpenDeviceSettings;
  final GeneratedCoreProxyClients clients;

  @override
  State<MossScreen> createState() => _MossScreenState();
}

class _MossScreenState extends State<MossScreen> {
  late MossAvatarController _avatar = MossAvatarController(widget.clients);
  Future<String>? _opening;
  Future<String> get _localNode => _opening ??= _openLocal();
  late DateTime _openedAt;
  MossDeployment? _welcome;
  MossSetupProfile? _profile;

  @override
  void initState() {
    super.initState();
    MossProfileEdits.of(widget.clients).addListener(_reloadProfile);
  }

  @override
  void dispose() {
    _avatar.dispose();
    MossProfileEdits.of(widget.clients).removeListener(_reloadProfile);
    super.dispose();
  }

  @override
  void didUpdateWidget(MossScreen oldWidget) {
    super.didUpdateWidget(oldWidget);
    if (widget.clients.bridge != oldWidget.clients.bridge) {
      _avatar.dispose();
      _avatar = MossAvatarController(widget.clients);
      MossProfileEdits.of(oldWidget.clients).removeListener(_reloadProfile);
      MossProfileEdits.of(widget.clients).addListener(_reloadProfile);
      _welcome = null;
      _profile = null;
      _opening = null;
    }
  }

  Future<void> _openUsage() async {
    final original = _localNode;
    final node = await original;
    if (!mounted ||
        original != _localNode ||
        ModalRoute.of(context)?.isCurrent == false) {
      return;
    }
    await showMossUsage(
      context,
      clients: widget.clients,
      localNodeId: node,
      openedAt: _openedAt,
    );
  }

  Future<String> _openLocal() async {
    _openedAt = DateTime.now().toUtc();
    final clients = widget.clients;
    final node = await clients.serverCoreNodeRouter.localNodeId();
    if (!mounted || widget.clients.bridge != clients.bridge) return node;
    await clients.chatRuntimeHolderMain.ensureMossConversation(
      targetNodeId: node,
    );
    if (!mounted || widget.clients.bridge != clients.bridge) return node;
    _avatar.start();
    final (deployment, profile) = await (
      MossDeployment.inspect(clients, node),
      MossSetupProfile.load(clients, node),
    ).wait;
    if (!mounted || widget.clients.bridge != clients.bridge) return node;
    setState(() {
      _profile = profile;
      _welcome = deployment.configured && profile.done ? null : deployment;
    });
    return node;
  }

  Future<void> _reloadProfile() async {
    final clients = widget.clients;
    final original = _localNode;
    if (_profile == null || _welcome != null) return;
    try {
      final next = await MossSetupProfile.load(clients, await original);
      if (mounted && original == _localNode) setState(() => _profile = next);
    } catch (error) {
      if (mounted && original == _localNode) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('$error')));
      }
    }
  }

  Future<void> _reopenOnboarding() async {
    final clients = widget.clients;
    final original = _localNode;
    try {
      final node = await original;
      if (!mounted || original != _localNode) return;
      final (devices, profile) = await (
        MossDeployment.inspect(clients, node),
        MossSetupProfile.load(clients, node),
      ).wait;
      if (!mounted ||
          original != _localNode ||
          ModalRoute.of(context)?.isCurrent == false) {
        return;
      }
      final result = await Navigator.of(context).push<MossSetupProfile>(
        PageRouteBuilder<MossSetupProfile>(
          pageBuilder: (page, _, _) => MossOnboarding(
            initial: devices,
            profile: profile,
            clients: clients,
            onExit: () => Navigator.of(page).pop(),
            onFinished: (saved) => Navigator.of(page).pop(saved),
          ),
        ),
      );
      if (mounted && original == _localNode && result != null) {
        setState(() => _profile = result);
      }
    } catch (error) {
      if (mounted && original == _localNode) {
        ScaffoldMessenger.of(
          context,
        ).showSnackBar(SnackBar(content: Text('$error')));
      }
    }
  }

  @override
  Widget build(BuildContext context) {
    final welcome = _welcome;
    if (welcome != null) {
      return MossOnboarding(
        key: ValueKey(welcome.local),
        initial: welcome,
        profile: _profile!,
        clients: widget.clients,
        onFinished: (profile) {
          setState(() {
            _profile = profile;
            _welcome = null;
          });
        },
      );
    }
    final colors = MossChrome.of(context);
    final theme = Theme.of(context);
    final headerHeight = MossChatHeader.heightOf(context);
    return Theme(
      data: theme.copyWith(
        colorScheme: theme.colorScheme.copyWith(
          primary: colors.accent,
          onPrimary: colors.canvas,
          onSurface: colors.ink,
          onSurfaceVariant: colors.muted,
        ),
        textTheme: theme.textTheme.copyWith(
          bodyMedium: theme.textTheme.bodyMedium?.copyWith(
            color: colors.ink,
            fontSize: 15,
            height: 1.72,
          ),
        ),
      ),
      child: ColoredBox(
        color: colors.canvas,
        child: SafeArea(
          bottom: false,
          left: false,
          right: false,
          child: MossFileWorkspace(
            key: ValueKey(widget.clients.bridge),
            child: Stack(
              fit: StackFit.expand,
              children: [
                FutureBuilder<String>(
                  key: const ValueKey('moss-chat-surface'),
                  future: _localNode,
                  builder: (context, snapshot) {
                    if (snapshot.hasError) {
                      return Center(
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            SelectableText(snapshot.error.toString()),
                            TextButton(
                              onPressed: () {
                                // Start on rebuild so FutureBuilder is listening
                                // even when the bridge rejects immediately.
                                setState(() {
                                  _opening = null;
                                });
                              },
                              child: Text(AppLocalizations.of(context)!.retry),
                            ),
                          ],
                        ),
                      );
                    }
                    if (snapshot.connectionState != ConnectionState.done) {
                      return const Center(child: CircularProgressIndicator());
                    }
                    return MossReplica(
                      nodeId: snapshot.requireData,
                      onActivity: _avatar.reportActivity,
                      headerHeight: headerHeight,
                      greeting: mossOpening(context, _profile!),
                      child: AIChatEmbed(
                        key: ValueKey((
                          widget.clients.bridge,
                          snapshot.requireData,
                        )),
                        chatId: mossConversationId,
                        fixedConversation: true,
                        clients: widget.clients,
                      ),
                    );
                  },
                ),
                Positioned(
                  top: 0,
                  left: 0,
                  right: 0,
                  height: headerHeight + 8,
                  child: IgnorePointer(
                    child: DecoratedBox(
                      decoration: BoxDecoration(
                        gradient: LinearGradient(
                          begin: Alignment.topCenter,
                          end: Alignment.bottomCenter,
                          stops: const [0, .42, 1],
                          colors: [
                            colors.canvas.withValues(alpha: .96),
                            colors.canvas.withValues(alpha: .76),
                            colors.canvas.withValues(alpha: 0),
                          ],
                        ),
                      ),
                    ),
                  ),
                ),
                Positioned(
                  left: 0,
                  right: 0,
                  top: 0,
                  child: MossChatHeader(
                    avatar: _avatar,
                    title: _profile?.assistant ?? 'moss',
                    onOnboarding: _profile == null ? null : _reopenOnboarding,
                    clients: widget.clients,
                    onUsage: _profile == null ? null : _openUsage,
                    onOpenDeviceSettings: widget.onOpenDeviceSettings,
                  ),
                ),
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class MossChatHeader extends StatelessWidget {
  const MossChatHeader({
    super.key,
    this.avatar,
    required this.title,
    required this.clients,
    required this.onUsage,
    required this.onOnboarding,
    required this.onOpenDeviceSettings,
  });
  final String title;
  final MossAvatarController? avatar;

  static const _nameSize = 12.0;

  static double _diameter(BuildContext context) =>
      MediaQuery.sizeOf(context).height < 540 ? 60 : 80;

  // Keep the conversation inset, gradient and floating identity in sync.
  static double heightOf(BuildContext context) =>
      _diameter(context) +
      (MediaQuery.textScalerOf(context).scale(_nameSize) * 1.2).ceil() +
      16;

  final GeneratedCoreProxyClients clients;
  final VoidCallback? onUsage;
  final VoidCallback? onOnboarding;
  final VoidCallback onOpenDeviceSettings;

  String _tr(BuildContext context, String zh, String en, String fr) =>
      switch (Localizations.localeOf(context).languageCode) {
        'zh' => zh,
        'fr' => fr,
        _ => en,
      };

  Future<void> _more(BuildContext context) async {
    final shell = TopBarShellScope.maybeOf(context);
    final colors = Theme.of(context).colorScheme;
    final size = MediaQuery.sizeOf(context);
    final top = MediaQuery.viewPaddingOf(
      Navigator.of(context, rootNavigator: true).context,
    ).top;
    final compact = size.width < 600;
    String tr(String zh, String en, String fr) => _tr(context, zh, en, fr);
    final items = <({String title, Widget icon, VoidCallback tap, String id})>[
      if (onOnboarding != null) ...[
        (
          title: tr(
            '搜索主对话',
            'Search conversation',
            'Rechercher dans la discussion',
          ),
          icon: MossNavIcon.search.draw(colors.onSurfaceVariant),
          id: 'search',
          tap: () => ChatMessageLookupRequests.open(mossConversationId),
        ),
        (
          title: tr('我的收藏', 'Favorites', 'Favoris'),
          icon: const Icon(Icons.bookmark_border_rounded, size: 20),
          id: 'favorites',
          tap: () => ChatMessageLookupRequests.open(
            mossConversationId,
            favoritesOnly: true,
          ),
        ),
      ],
      if (onUsage != null)
        (
          title: mossUsageLabel(context),
          icon: Icon(
            Icons.radar_rounded,
            size: 21,
            color: MossChrome.of(context).accent,
          ),
          id: 'context',
          tap: onUsage!,
        ),
      (
        title: tr('管理设备', 'Manage devices', 'Gérer les appareils'),
        icon: MossNavIcon.devices.draw(colors.onSurfaceVariant),
        id: 'devices',
        tap: onOpenDeviceSettings,
      ),
      if (onOnboarding != null)
        (
          title: mossOnboardingLabel(context),
          icon: const Icon(Icons.auto_awesome_outlined, size: 19),
          id: 'onboarding',
          tap: onOnboarding!,
        ),
      if (shell != null)
        for (final entry in shell.appBarEntries)
          (
            title: entry.title,
            icon: Icon(entry.icon, size: 20),
            id: entry.entryId,
            tap: () => shell.onAppBarEntrySelected(entry),
          ),
    ];
    final chosen = await Navigator.of(context, rootNavigator: true).push<int>(
      RawDialogRoute<int>(
        barrierLabel: MaterialLocalizations.of(
          context,
        ).modalBarrierDismissLabel,
        barrierColor: Colors.black.withValues(alpha: compact ? .28 : .12),
        transitionDuration: MediaQuery.disableAnimationsOf(context)
            ? Duration.zero
            : const Duration(milliseconds: 160),
        pageBuilder: (ctx, _, _) => SafeArea(
          top: false,
          child: Padding(
            padding: EdgeInsets.fromLTRB(
              12,
              compact ? top + 12 : top + ThemeTopBarChrome.toolbarHeight,
              12,
              12,
            ),
            child: Align(
              alignment: compact
                  ? Alignment.bottomCenter
                  : AlignmentDirectional.topEnd,
              child: ConstrainedBox(
                constraints: BoxConstraints(maxWidth: compact ? 440 : 284),
                child: Material(
                  color: colors.surfaceContainerHigh,
                  elevation: 10,
                  shadowColor: Colors.black38,
                  borderRadius: BorderRadius.circular(26),
                  child: SingleChildScrollView(
                    primary: false,
                    padding: const EdgeInsets.all(8),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        if (compact)
                          Container(
                            margin: const EdgeInsets.symmetric(vertical: 7),
                            width: 32,
                            height: 4,
                            decoration: BoxDecoration(
                              borderRadius: BorderRadius.circular(2),
                              color: colors.outlineVariant,
                            ),
                          ),
                        for (final (index, action) in items.indexed) ...[
                          if (action.id == 'devices' && index > 0)
                            Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 14,
                                vertical: 5,
                              ),
                              child: ColoredBox(
                                color: colors.outlineVariant.withValues(
                                  alpha: .54,
                                ),
                                child: const SizedBox(
                                  width: double.infinity,
                                  height: 1,
                                ),
                              ),
                            ),
                          MossPress(
                            key: ValueKey('moss-more-menu-${action.id}'),
                            onTap: () => Navigator.pop(ctx, index),
                            child: Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 14,
                                vertical: 12,
                              ),
                              child: Row(
                                children: [
                                  SizedBox(
                                    width: 22,
                                    child: Center(child: action.icon),
                                  ),
                                  const SizedBox(width: 13),
                                  Expanded(
                                    child: Text(
                                      action.title,
                                      style: TextStyle(
                                        color: colors.onSurface,
                                        fontSize: 15,
                                        fontWeight: FontWeight.w500,
                                      ),
                                    ),
                                  ),
                                ],
                              ),
                            ),
                          ),
                        ],
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    );
    if (context.mounted && chosen != null) items[chosen].tap();
  }

  @override
  Widget build(BuildContext context) {
    final shell = TopBarShellScope.maybeOf(context);
    final colors = Theme.of(context).colorScheme;
    final back = shell?.canGoBack ?? false;
    final showMenu =
        shell != null &&
        (!shell.useTabletLayout || !shell.isTabletSidebarExpanded);
    final desktop = shell?.useTabletLayout ?? false;
    final chrome = MossChrome.of(context);
    Widget floating(Widget child) => DecoratedBox(
      decoration: BoxDecoration(
        borderRadius: BorderRadius.circular(26),
        gradient: LinearGradient(
          begin: Alignment.topLeft,
          end: Alignment.bottomRight,
          colors: chrome.dark
              ? const [Color(0xf6292e36), Color(0xf51c2027)]
              : const [Color(0xfaffffff), Color(0xf5f4f7fb)],
        ),
        border: Border.all(
          color: chrome.dark ? const Color(0x26ffffff) : chrome.edge,
        ),
        boxShadow: [
          BoxShadow(
            color: chrome.dark
                ? const Color(0x43000000)
                : const Color(0x16152c4c),
            offset: const Offset(0, 4),
            blurRadius: 15,
          ),
        ],
      ),
      child: child,
    );
    Widget actionBar(Widget child) => Padding(
      padding: const EdgeInsets.only(
        top: (ThemeTopBarChrome.toolbarHeight - 44) / 2,
      ),
      child: floating(child),
    );

    Widget control(String key, String label, Widget icon, VoidCallback? tap) {
      return Tooltip(
        message: label,
        child: MossPress(
          key: ValueKey(key),
          onTap: tap,
          child: SizedBox.square(dimension: 44, child: Center(child: icon)),
        ),
      );
    }

    return SafeArea(
      bottom: false,
      child: SizedBox(
        key: const ValueKey('moss-transparent-top-bar'),
        height: avatar == null
            ? ThemeTopBarChrome.toolbarHeight
            : heightOf(context),
        child: LayoutBuilder(
          builder: (context, box) {
            final edge = box.maxWidth < 310 ? 2.0 : 10.0;
            final side = back && showMenu ? 88.0 : 44.0;
            final gap = (box.maxWidth - 2 * (edge + side) - 14).clamp(
              0.0,
              280.0,
            );
            return Padding(
              padding: EdgeInsets.symmetric(horizontal: edge),
              child: Stack(
                alignment: Alignment.center,
                children: [
                  if (back || showMenu)
                    Align(
                      alignment: AlignmentDirectional.topStart,
                      child: actionBar(
                        Row(
                          mainAxisSize: MainAxisSize.min,
                          children: [
                            if (back)
                              control(
                                'moss-floating-back-button',
                                MaterialLocalizations.of(
                                  context,
                                ).backButtonTooltip,
                                const Icon(
                                  Icons.arrow_back_ios_new_rounded,
                                  size: 18,
                                ),
                                shell?.onGoBack,
                              ),
                            if (showMenu)
                              control(
                                'moss-floating-sidebar-toggle',
                                desktop
                                    ? _tr(
                                        context,
                                        '展开侧边栏',
                                        'Expand sidebar',
                                        'Développer la barre latérale',
                                      )
                                    : _tr(
                                        context,
                                        '打开侧边栏',
                                        'Open sidebar',
                                        'Ouvrir le menu',
                                      ),
                                MossNavIcon.menu.draw(
                                  colors.onSurface,
                                  size: 23,
                                ),
                                shell.onNavigationButtonPressed,
                              ),
                          ],
                        ),
                      ),
                    ),
                  if (gap >= 44)
                    ConstrainedBox(
                      constraints: BoxConstraints(
                        maxWidth: gap.clamp(44.0, 160.0),
                      ),
                      child: MossPress(
                        key: const ValueKey('moss-identity'),
                        label: _tr(
                          context,
                          'MOSS 快速看板',
                          'MOSS dashboard',
                          'Tableau MOSS',
                        ),
                        onTap: avatar == null
                            ? null
                            : () => showMossDashboard(
                                context,
                                avatar!,
                                title,
                                onOpenDeviceSettings,
                              ),
                        child: Column(
                          mainAxisSize: MainAxisSize.min,
                          mainAxisAlignment: MainAxisAlignment.center,
                          children: [
                            if (avatar != null) ...[
                              MossAvatarSlot(
                                controller: avatar!,
                                size: _diameter(context).clamp(44.0, gap),
                              ),
                              const SizedBox(height: 2),
                            ],
                            floating(
                              Padding(
                                padding: const EdgeInsets.symmetric(
                                  horizontal: 9,
                                  vertical: 2,
                                ),
                                child: Text(
                                  title,
                                  maxLines: 1,
                                  overflow: TextOverflow.ellipsis,
                                  style: Theme.of(context).textTheme.labelMedium
                                      ?.copyWith(
                                        color: chrome.ink,
                                        fontSize: _nameSize,
                                        height: 1.2,
                                        fontWeight: FontWeight.w600,
                                      ),
                                ),
                              ),
                            ),
                          ],
                        ),
                      ),
                    ),
                  Align(
                    alignment: AlignmentDirectional.topEnd,
                    child: actionBar(
                      control(
                        'moss-more-menu-button',
                        _tr(context, '更多操作', 'More options', 'Plus d’options'),
                        MossNavIcon.more.draw(colors.onSurface, size: 22),
                        () => _more(context),
                      ),
                    ),
                  ),
                ],
              ),
            );
          },
        ),
      ),
    );
  }
}
