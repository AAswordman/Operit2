import 'dart:async';
import 'package:flutter/widgets.dart';
import 'package:flutter_miuix/miuix.dart';
import '../../core/host/IncomingAttachmentService.dart';
import '../../core/notifications/NotificationActivationService.dart';
import '../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../../l10n/AppLocalization.dart';
import '../features/chat/viewmodel/ChatViewModel.dart';
import 'controls.dart';
import 'frontend.dart';
import 'library.dart';
import 'preferences.dart';
import 'thread.dart';

class MiuixHome extends StatefulWidget {
  const MiuixHome({
    super.key,
    required this.config,
    required this.model,
    this.detached = false,
  });
  final MiuixFrontendConfig config;
  final ChatViewModel model;
  final bool detached;
  @override
  State<MiuixHome> createState() => _MiuixHomeState();
}

class _MiuixHomeState extends State<MiuixHome> {
  Destination tab = Destination.chat;
  final drafts = <String, String>{};
  final replies = <String, ChatUiMessage>{};
  String? id;
  Object? error;
  bool changing = false;
  StreamSubscription<String?>? selection;
  StreamSubscription<List<core.ChatHistoryListItem>>? history;
  List<core.ChatHistoryListItem>? items;
  bool selected = false, resolved = false;
  ChatViewModel get model => widget.model;
  @override
  void initState() {
    super.initState();
    subscribe();
    if (!widget.detached) {
      WidgetsBinding.instance.addPostFrameCallback((_) {
        if (!mounted) return;
        NotificationActivationService.instance.installChatHandler(
          openNotification,
        );
        IncomingAttachmentService.instance.installNavigation(toChat);
      });
    }
  }

  void subscribe() {
    selection = model.watchCurrentChatId().distinct().listen((value) {
      if (!mounted) return;
      setState(() {
        selected = true;
        id = value;
      });
      resolve();
    }, onError: failed);
    if (!widget.detached) {
      history = model.chatCore.chatHistoryListItemsFlow().listen((value) {
        if (!mounted) return;
        setState(() => items = value);
        resolve();
      }, onError: failed);
    }
  }

  void failed(Object e) {
    if (mounted) {
      setState(() => error = e);
    }
  }

  void resolve() {
    final list = items;
    if (resolved || widget.detached || !selected || list == null || changing) {
      return;
    }
    resolved = true;
    if (list.any((entry) => entry.id == id)) return;
    unawaited(select(list.firstOrNull?.id));
  }

  void toChat() {
    if (!mounted) return;
    Navigator.of(context).popUntil((route) => route.isFirst);
    setState(() => tab = Destination.chat);
  }

  Future<void> openNotification(String? target) async {
    if (target == null) {
      toChat();
      return;
    }
    await select(target);
  }

  Future<void> select(String? target) async {
    if (changing) return;
    setState(() => changing = true);
    try {
      if (target == null) {
        await model.chatCore.createNewChat(
          setAsCurrentChat: true,
          sourceChatId: null,
          parentChatId: null,
          workspaceId: null,
          input: null,
        );
      } else if (target != id) {
        await model.chatCore.switchChat(chatId: target);
      }
      if (mounted) {
        toChat();
      }
    } catch (e) {
      failed(e);
    } finally {
      if (mounted) {
        setState(() => changing = false);
      }
    }
  }

  @override
  void dispose() {
    unawaited(selection?.cancel());
    unawaited(history?.cancel());
    if (!widget.detached) {
      NotificationActivationService.instance.clearChatHandler();
      IncomingAttachmentService.instance.clearNavigation();
    }
    super.dispose();
  }

  void changeTab(Destination value) {
    if (tab == value) return;
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() => tab = value);
  }

  @override
  Widget build(BuildContext context) {
    final l = context.l10n;
    final icons = MiuixIcons.os4;
    final theme = MiuixTheme.of(context);
    final tabs = [
      (l.aiChat, icons.messages),
      (l.history, icons.recent),
      (l.tools, icons.layers),
      (l.settings, icons.settings),
    ];
    final keyboard = MediaQuery.viewInsetsOf(context).bottom;
    final title = tab == Destination.chat
        ? items?.where((item) => item.id == id).firstOrNull?.title
        : null;
    final wide = MediaQuery.sizeOf(context).width >= 800 && !widget.detached;
    final body = switch (tab) {
      Destination.chat =>
        id == null
            ? Center(
                child: !selected || changing
                    ? const MiuixCircularProgressIndicator()
                    : MiuixTextButton(
                        l.uiCollapsedDrawerContentTooltip,
                        onPressed: () => select(null),
                      ),
              )
            : ThreadView(
                key: ValueKey(id),
                id: id!,
                model: model,
                drafts: drafts,
                replies: replies,
                detached: widget.detached,
              ),
      Destination.history => HistoryPage(
        items: items,
        model: model,
        select: select,
      ),
      Destination.tools => ToolLibrary(model: model),
      Destination.settings => MiuixPreferences(
        config: widget.config,
        model: model,
      ),
    };
    final bar = Padding(
      padding: const EdgeInsets.fromLTRB(18, 7, 12, 8),
      child: Row(
        children: [
          Expanded(
            child: MiuixText(
              title?.isNotEmpty == true ? title! : tabs[tab.index].$1,
              style: theme.textStyles.title2,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
            ),
          ),
          if (tab == Destination.chat) ...[
            OsAction(
              icons.tune,
              l.settingsModelModelNames,
              () => chooseModel(context, model),
            ),
            const SizedBox(width: 8),
          ],
          if (!widget.detached &&
              (tab == Destination.chat || tab == Destination.history))
            OsAction(
              icons.create,
              l.uiCollapsedDrawerContentTooltip,
              changing ? null : () => select(null),
            ),
        ],
      ),
    );
    return PopScope(
      canPop: tab == Destination.chat,
      onPopInvokedWithResult: (didPop, _) {
        if (!didPop) changeTab(Destination.chat);
      },
      child: MiuixScaffold(
        containerColor: theme.colors.background,
        popupHost: const SizedBox.shrink(),
        contentWindowInsets: EdgeInsets.zero,
        content: (_) => SafeArea(
          child: Padding(
            padding: EdgeInsets.only(bottom: keyboard),
            child: Row(
              children: [
                if (wide)
                  SizedBox(
                    width: 210,
                    child: Column(
                      children: [
                        const SizedBox(height: 24),
                        MiuixText('Operit2', style: theme.textStyles.title1),
                        const SizedBox(height: 24),
                        for (final (i, (label, icon)) in tabs.indexed)
                          MiuixBasicComponent(
                            key: ValueKey(Destination.values[i]),
                            title: label,
                            startAction: MiuixIcon(vector: icon, size: 22),
                            holdDownState: i == tab.index,
                            onClick: () => changeTab(Destination.values[i]),
                          ),
                      ],
                    ),
                  ),
                Expanded(
                  child: Column(
                    children: [
                      bar,
                      if (error != null)
                        MiuixBasicComponent(
                          title: l.retry,
                          summary: error.toString(),
                          onClick: () {
                            selection?.cancel();
                            history?.cancel();
                            setState(() {
                              error = null;
                              resolved = false;
                              selected = false;
                              items = null;
                            });
                            subscribe();
                          },
                        ),
                      Expanded(
                        child: MotionEntrance(
                          key: ValueKey(tab.name),
                          child: body,
                        ),
                      ),
                      if (!wide && !widget.detached && keyboard == 0)
                        Padding(
                          padding: const EdgeInsets.fromLTRB(14, 6, 14, 10),
                          child: _Navigation(tabs, tab, changeTab),
                        ),
                    ],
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

// The package navigation bar looks up Flutter's Material theme for its
// platform. Keep the OS4 glass and press feedback local to this frontend.
class _Navigation extends StatelessWidget {
  const _Navigation(this.tabs, this.active, this.select);
  final List<(String, MiuixVectorIcon)> tabs;
  final Destination active;
  final ValueChanged<Destination> select;

  @override
  Widget build(BuildContext context) {
    final theme = MiuixTheme.of(context);
    final colors = theme.colors;
    final duration = MediaQuery.disableAnimationsOf(context)
        ? Duration.zero
        : const Duration(milliseconds: 280);
    return MiuixGlassPanel(
      shape: const MiuixGlassShape(cornerRadius: 40),
      fill: colors.surface,
      child: Padding(
        padding: const EdgeInsets.all(5),
        child: Stack(
          children: [
            Positioned.fill(
              child: AnimatedAlign(
                alignment: AlignmentDirectional(
                  2 * active.index / (tabs.length - 1) - 1,
                  0,
                ),
                duration: duration,
                curve: MiuixMotion.standardDecelerate,
                child: FractionallySizedBox(
                  widthFactor: 1 / tabs.length,
                  heightFactor: 1,
                  child: DecoratedBox(
                    decoration: BoxDecoration(
                      color: colors.primary.withValues(alpha: .12),
                      borderRadius: BorderRadius.circular(36),
                    ),
                  ),
                ),
              ),
            ),
            Row(
              children: [
                for (final dest in Destination.values)
                  Expanded(
                    child: Semantics(
                      selected: dest == active,
                      child: MiuixPressable(
                        key: ValueKey(dest),
                        onPressed: () => select(dest),
                        feedbackType: MiuixPressFeedbackType.sink,
                        borderRadius: BorderRadius.circular(36),
                        child: Padding(
                          padding: const EdgeInsets.symmetric(
                            vertical: 7,
                            horizontal: 4,
                          ),
                          child: Column(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              MiuixIcon(
                                vector: tabs[dest.index].$2,
                                size: 23,
                                tint: dest == active
                                    ? colors.primary
                                    : colors.onSurface,
                              ),
                              MiuixText(
                                tabs[dest.index].$1,
                                style: theme.textStyles.footnote2,
                                color: dest == active
                                    ? colors.primary
                                    : colors.onSurface,
                                maxLines: 1,
                                overflow: TextOverflow.ellipsis,
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),
              ],
            ),
          ],
        ),
      ),
    );
  }
}
