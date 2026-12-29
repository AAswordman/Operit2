// ignore_for_file: file_names

import 'dart:async';

import 'package:flutter/material.dart'
    show Theme, Colors, Material, TextField, ScaffoldMessenger, SnackBar;
import 'package:flutter/services.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_svg/flutter_svg.dart';

import '../../../core/proxy/generated/CoreProxyClients.g.dart';
import '../../../core/proxy/generated/CoreProxyModels.g.dart' as core;
import '../../main/TopBarController.dart';
import '../settings/model/ModelSettingsPanel.dart';
import 'MossConversation.dart';
import 'MossAvatar.dart';
import 'MossDeployment.dart';
import 'MossOnboardingData.dart';
import 'MossPress.dart';

part 'MossWelcomeControls.dart';
part 'MossOnboarding.dart';
part 'MossOnboardingIcons.dart';
part 'MossOnboardingPersona.dart';
part 'MossOnboardingSettings.dart';

String _t(BuildContext context, String zh, String en, String fr) =>
    switch (Localizations.localeOf(context).languageCode) {
      'zh' => zh,
      'fr' => fr,
      _ => en,
    };

String mossDeploymentLabel(BuildContext context) =>
    _t(context, '协作设备', 'Devices for MOSS', 'Appareils de MOSS');

String mossOnboardingLabel(BuildContext context) =>
    _t(context, '重新查看引导', 'Review setup', 'Revoir la configuration');

String mossOpening(BuildContext context, MossSetupProfile profile) {
  final template = profile.text(mossGreetingPath);
  return mossGreeting(
    template.isEmpty
        ? _t(
            context,
            '你好，我是 {助手名}。今天想先做点什么？',
            'Hi, I’m {assistant}. What shall we do first?',
            'Bonjour, moi c’est {assistant}. On commence par quoi ?',
          )
        : template,
    profile.assistant,
    profile.text('human/name'),
    _t(context, '你', 'you', 'toi'),
  );
}

/// Use a separate route for editing so the live transcript and its draft stay mounted.
Future<void> openMossDeployment(
  BuildContext context,
  GeneratedCoreProxyClients clients,
) async {
  final navigator = Navigator.of(context);
  final route = ModalRoute.of(context);
  try {
    final local = await clients.serverCoreNodeRouter.localNodeId();
    if (!context.mounted || route?.isCurrent == false) return;
    final data = await MossDeployment.inspect(clients, local);
    if (!context.mounted || route?.isCurrent == false) return;
    await navigator.push<void>(
      PageRouteBuilder<void>(
        pageBuilder: (page, _, _) => MossWelcome(
          initial: data,
          clients: clients,
          onContinue: (_) => Navigator.of(page).pop(),
          onClose: () => Navigator.of(page).pop(),
        ),
        transitionsBuilder: (_, animation, _, child) =>
            FadeTransition(opacity: animation, child: child),
      ),
    );
  } catch (_) {
    if (context.mounted) {
      ScaffoldMessenger.of(context).showSnackBar(
        SnackBar(
          content: Text(
            _t(
              context,
              '无法读取协作设备，请重新打开。',
              'Could not load devices. Reopen device selection.',
              'Impossible de charger les appareils. Rouvrez la sélection.',
            ),
          ),
        ),
      );
    }
  }
}

typedef _Feature = ({_Mark icon, Color tint, String title, String detail});

/// This page only edits the local outbound selection. No pairing or device
/// permission changes take place here.
class MossWelcome extends StatefulWidget {
  const MossWelcome({
    super.key,
    required this.initial,
    required this.clients,
    this.onContinue,
    this.onClose,
    this.initialSelection,
    this.onChoose,
  }) : assert((onContinue == null) != (onChoose == null));

  final MossDeployment initial;
  final GeneratedCoreProxyClients clients;
  final ValueChanged<MossDeployment>? onContinue;
  final VoidCallback? onClose;
  final Set<String>? initialSelection;
  final void Function(MossDeployment, Set<String>)? onChoose;

  @override
  State<MossWelcome> createState() => _MossWelcomeState();
}

class _MossWelcomeState extends State<MossWelcome>
    with SingleTickerProviderStateMixin {
  late MossDeployment _data = widget.initial;
  late final Set<String> _selected = {
    ...(widget.initialSelection ?? _data.selected),
  };
  late bool _multiple = _selected.isNotEmpty;
  late final _intro = AnimationController(
    vsync: this,
    duration: const Duration(milliseconds: 760),
  );
  bool _started = false;
  bool _saving = false;
  bool _reading = false;
  bool _failed = false;
  bool _changed = false;
  int? _feature;

  String tr(String zh, String en, String fr) => _t(context, zh, en, fr);
  bool get _dark => Theme.of(context).brightness == Brightness.dark;
  Color get _ink => _dark ? const Color(0xfff4f7ff) : const Color(0xff172336);
  Color get _muted => _dark ? const Color(0xffaab5c9) : const Color(0xff57677e);
  Color get _accent =>
      _dark ? const Color(0xff80baff) : const Color(0xff0866cd);
  bool get _reduced => MediaQuery.disableAnimationsOf(context);
  bool get _busy => _reading || _saving;

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (_reduced) {
      _intro.value = 1;
    } else if (!_started) {
      _intro.forward();
    }
    _started = true;
  }

  @override
  void dispose() {
    _intro.dispose();
    super.dispose();
  }

  Future<void> _refresh() async {
    if (_busy) return;
    setState(() {
      _reading = true;
      _failed = false;
      _changed = false;
    });
    try {
      final next = await MossDeployment.inspect(widget.clients, _data.local);
      if (!mounted) return;
      if (next.revision != _data.revision) {
        _selected
          ..clear()
          ..addAll(next.selected);
        _multiple = _selected.isNotEmpty;
        _changed = true;
      } else {
        final allowed = next.devices
            .where((p) => p.canExecute)
            .map((p) => p.id)
            .toSet();
        _changed = !_selected.every(allowed.contains);
        _selected.retainAll(allowed);
      }
      _data = next;
    } catch (_) {
      if (mounted) _failed = true;
    } finally {
      if (mounted) setState(() => _reading = false);
    }
  }

  Future<void> _next() async {
    if (_busy || _failed || (_multiple && _selected.isEmpty)) return;
    if (widget.onChoose case final choose?) {
      choose(_data, Set.unmodifiable(_selected));
      return;
    }
    setState(() {
      _saving = true;
      _changed = false;
    });
    try {
      final result = await _data.save(widget.clients, _selected);
      if (mounted) widget.onContinue!(result);
    } catch (_) {
      if (mounted) {
        setState(() {
          _failed = true;
          _saving = false;
        });
      }
    }
  }

  Widget _reveal(double start, Widget child) {
    final eased = _intro.drive(
      CurveTween(
        curve: Interval(start, start + .39, curve: Curves.easeOutCubic),
      ),
    );
    return FadeTransition(
      opacity: eased,
      child: SlideTransition(
        position: Tween<Offset>(
          begin: const Offset(0, .12),
          end: Offset.zero,
        ).animate(eased),
        child: child,
      ),
    );
  }

  TextStyle _style(
    double size, {
    bool muted = false,
    FontWeight weight = FontWeight.w500,
    Color? color,
  }) => TextStyle(
    fontSize: size,
    height: 1.35,
    fontWeight: weight,
    color: color ?? (muted ? _muted : _ink),
  );

  Widget _heading(String text) =>
      Text(text, style: _style(17, weight: FontWeight.w700));

  Widget _features() {
    final features = <_Feature>[
      (
        icon: _Mark.chat,
        tint: const Color(0xff378afa),
        title: tr('随时对话', 'Chat', 'Discussion'),
        detail: tr(
          '从本机开始对话，处理任务时也可以继续问我。',
          'Start here and keep chatting while tasks run.',
          'Discutez ici, même pendant une tâche.',
        ),
      ),
      (
        icon: _Mark.memory,
        tint: const Color(0xffec6392),
        title: tr('长期记忆', 'Memory', 'Mémoire'),
        detail: tr(
          '告诉我你的偏好。你可以随时查看、修改或忘记。',
          'Tell me your preferences. Review, edit or forget them anytime.',
          'Consultez, modifiez ou effacez vos préférences à tout moment.',
        ),
      ),
      (
        icon: _Mark.clock,
        tint: const Color(0xffe89424),
        title: tr('后台任务', 'Tasks', 'Tâches'),
        detail: tr(
          '把长任务交给我，或安排定时执行。结果会回到主对话。',
          'Run long or recurring tasks and receive results in chat.',
          'Les résultats des tâches longues ou planifiées arrivent dans la discussion.',
        ),
      ),
      (
        icon: _Mark.globe,
        tint: const Color(0xff1fb397),
        title: tr('浏览器', 'Browser', 'Navigateur'),
        detail: tr(
          '在支持的设备上打开网页、操作页面并把截图发回对话。',
          'Open and interact with pages on supported devices and get screenshots in chat.',
          'Ouvrez des pages sur les appareils compatibles et recevez des captures.',
        ),
      ),
      (
        icon: _Mark.file,
        tint: const Color(0xff9277ef),
        title: tr('文件交付', 'Files', 'Fichiers'),
        detail: tr(
          '在对话中打开、下载或分享任务生成的文件。',
          'Open, download or share task results directly in chat.',
          'Ouvrez, téléchargez ou partagez les fichiers dans la discussion.',
        ),
      ),
      (
        icon: _Mark.devices,
        tint: const Color(0xff5494db),
        title: tr('设备协作', 'Devices', 'Appareils'),
        detail: tr(
          '对话留在本机，需要其他能力时再调用你选中的设备。',
          'Chat stays here. Selected devices can help when needed.',
          'Discutez ici et faites appel aux appareils choisis si nécessaire.',
        ),
      ),
    ];
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        _heading(tr('认识 MOSS', 'Meet MOSS', 'Découvrir MOSS')),
        const SizedBox(height: 13),
        LayoutBuilder(
          builder: (context, box) {
            final scaled = MediaQuery.textScalerOf(context).scale(14);
            final minWidth =
                40 +
                scaled *
                    (Localizations.localeOf(context).languageCode == 'zh'
                        ? 4
                        : 6);
            final columns = ((box.maxWidth + 9) / (minWidth + 9)).floor().clamp(
              1,
              3,
            );
            final pillWidth = (box.maxWidth - 9 * (columns - 1)) / columns;
            return Wrap(
              spacing: 9,
              runSpacing: 9,
              children: [
                for (final (index, item) in features.indexed)
                  SizedBox(
                    width: pillWidth,
                    child: _Press(
                      key: ValueKey('moss-feature-$index'),
                      selected: _feature == index,
                      onTap: () => setState(
                        () => _feature = _feature == index ? null : index,
                      ),
                      child: _Panel(
                        _feature == index ? _Surface.selected : _Surface.glass,
                        child: Padding(
                          padding: const EdgeInsets.symmetric(
                            horizontal: 7,
                            vertical: 10,
                          ),
                          child: Row(
                            mainAxisSize: MainAxisSize.min,
                            mainAxisAlignment: MainAxisAlignment.center,
                            children: [
                              _Glyph(
                                item.icon,
                                _dark
                                    ? Color.lerp(item.tint, Colors.white, .2)!
                                    : item.tint,
                                19,
                              ),
                              const SizedBox(width: 7),
                              Flexible(
                                child: Text(
                                  item.title,
                                  style: _style(14, weight: FontWeight.w600),
                                ),
                              ),
                            ],
                          ),
                        ),
                      ),
                    ),
                  ),
              ],
            );
          },
        ),
        AnimatedSize(
          duration: _reduced
              ? Duration.zero
              : const Duration(milliseconds: 220),
          curve: Curves.easeOutCubic,
          alignment: Alignment.topLeft,
          child: _feature == null
              ? const SizedBox(width: double.infinity)
              : Semantics(
                  liveRegion: true,
                  child: Padding(
                    padding: const EdgeInsets.only(top: 12),
                    child: Text(
                      features[_feature!].detail,
                      style: _style(14, muted: true),
                    ),
                  ),
                ),
        ),
      ],
    );
  }

  Widget _mode(bool multiple, String text) {
    final chosen = _multiple == multiple;
    return Expanded(
      child: _Press(
        key: ValueKey(multiple ? 'moss-multiple' : 'moss-only-local'),
        selected: chosen,
        onTap: _busy
            ? null
            : () => setState(() {
                _multiple = multiple;
                if (!multiple) _selected.clear();
                _changed = false;
              }),
        child: Center(
          child: Padding(
            padding: const EdgeInsets.symmetric(horizontal: 6, vertical: 8),
            child: Text(
              text,
              textAlign: TextAlign.center,
              style: _style(
                14,
                weight: chosen ? FontWeight.w700 : FontWeight.w500,
                color: chosen ? _ink : _muted,
              ),
            ),
          ),
        ),
      ),
    );
  }

  Widget _selector() => _Panel(
    _Surface.track,
    child: Padding(
      padding: const EdgeInsets.all(4),
      child: Stack(
        children: [
          Positioned.fill(
            child: AnimatedAlign(
              duration: _reduced
                  ? Duration.zero
                  : const Duration(milliseconds: 240),
              curve: Curves.easeOutCubic,
              alignment: _multiple
                  ? Alignment.centerRight
                  : Alignment.centerLeft,
              child: FractionallySizedBox(
                widthFactor: .5,
                heightFactor: 1,
                child: _Panel(
                  _dark ? _Surface.selected : _Surface.glass,
                  child: const SizedBox.expand(),
                ),
              ),
            ),
          ),
          Row(
            children: [
              _mode(false, tr('只有本机', 'This device only', 'Ici uniquement')),
              _mode(
                true,
                tr('多设备协作', 'Multiple devices', 'Plusieurs appareils'),
              ),
            ],
          ),
        ],
      ),
    ),
  );

  Widget _peer(MossPeer peer) {
    final chosen = _selected.contains(peer.id);
    final status = !peer.canExecute
        ? tr('无执行权限', 'No execution access', 'Exécution non autorisée')
        : peer.online
        ? tr('在线', 'Online', 'En ligne')
        : tr('离线', 'Offline', 'Hors ligne');
    return _Press(
      key: ValueKey(('moss-peer', peer.id)),
      checked: chosen,
      onTap: !peer.canExecute || _busy
          ? null
          : () => setState(() {
              if (chosen) {
                _selected.remove(peer.id);
              } else {
                _selected.add(peer.id);
              }
              _changed = false;
            }),
      child: Padding(
        padding: const EdgeInsets.symmetric(vertical: 13, horizontal: 16),
        child: Row(
          children: [
            _Glyph(_Mark.devices, peer.canExecute ? _accent : _muted, 23),
            const SizedBox(width: 13),
            Expanded(
              child: Column(
                crossAxisAlignment: CrossAxisAlignment.start,
                children: [
                  Text(
                    _data.label(peer),
                    style: _style(15, weight: FontWeight.w600),
                  ),
                  const SizedBox(height: 3),
                  Text(
                    [
                      if (peer.platform.trim().isNotEmpty) peer.platform,
                      status,
                    ].join(' · '),
                    style: _style(12.5, muted: true),
                  ),
                ],
              ),
            ),
            const SizedBox(width: 10),
            _Glyph(
              chosen ? _Mark.on : _Mark.off,
              chosen ? const Color(0xff207bf3) : _muted.withValues(alpha: .52),
              24,
            ),
          ],
        ),
      ),
    );
  }

  Widget _devices() {
    final count = _data.devices.length;
    final hint = _multiple
        ? count == 0
              ? tr(
                  '还没有已配对设备。可先选「只有本机」，以后再添加。',
                  'No paired devices. Choose this device only and add others later.',
                  'Aucun appareil associé. Choisissez cet appareil pour commencer.',
                )
              : tr(
                  '勾选可协作的设备。离线设备上线后才能执行。',
                  'Choose devices to help. Offline devices can run tasks when online.',
                  'Cochez les appareils. Ils pourront agir une fois en ligne.',
                )
        : count == 0
        ? tr(
            '无需服务器，之后随时可以添加设备。',
            'No server needed. Add devices later.',
            'Aucun serveur requis. Ajoutez des appareils plus tard.',
          )
        : tr(
            '已发现 $count 台设备，可切换到多设备协作并选择。',
            'Other devices found: $count. Select multiple devices to choose them.',
            'Autres appareils détectés ($count). Choisissez plusieurs appareils pour les sélectionner.',
          );
    return Column(
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        Row(
          children: [
            Expanded(
              child: _heading(
                tr('选择部署方式', 'Choose your setup', 'Choisir la configuration'),
              ),
            ),
            _Press(
              key: const ValueKey('moss-refresh'),
              label: tr('刷新设备', 'Refresh devices', 'Actualiser'),
              onTap: _busy ? null : _refresh,
              child: Center(child: _Glyph(_Mark.refresh, _muted, 19)),
            ),
          ],
        ),
        const SizedBox(height: 4),
        _selector(),
        Padding(
          padding: const EdgeInsets.fromLTRB(3, 11, 3, 0),
          child: Text(
            _reading
                ? tr('正在刷新设备…', 'Refreshing devices…', 'Actualisation…')
                : hint,
            style: _style(13, muted: true),
          ),
        ),
        AnimatedSize(
          duration: _reduced
              ? Duration.zero
              : const Duration(milliseconds: 240),
          alignment: Alignment.topCenter,
          curve: Curves.easeOutCubic,
          child: _multiple && count > 0
              ? Padding(
                  padding: const EdgeInsets.only(top: 14),
                  child: _Panel(
                    _Surface.group,
                    child: Column(
                      children: [
                        for (final (i, peer) in _data.devices.indexed) ...[
                          if (i != 0)
                            Padding(
                              padding: const EdgeInsets.symmetric(
                                horizontal: 16,
                              ),
                              child: ColoredBox(
                                color: _muted.withValues(alpha: .16),
                                child: const SizedBox(
                                  height: 1,
                                  width: double.infinity,
                                ),
                              ),
                            ),
                          _peer(peer),
                        ],
                      ],
                    ),
                  ),
                )
              : const SizedBox.shrink(),
        ),
        const SizedBox(height: 10),
        Padding(
          padding: const EdgeInsets.symmetric(horizontal: 3),
          child: Text(
            tr(
              '这里选择新任务和常规工具的执行设备。扩展服务可单独选设备。同步和已有定时任务不变。',
              'This sets the devices for new tasks and regular tools. Each extension has its own device choice. Sync and existing schedules stay unchanged.',
              'Ce choix concerne les nouvelles tâches et les outils courants. Chaque extension a son propre appareil. La synchronisation et les tâches planifiées restent inchangées.',
            ),
            style: _style(12.5, muted: true),
          ),
        ),
        if (_failed || _changed)
          Semantics(
            liveRegion: true,
            child: Padding(
              padding: const EdgeInsets.only(top: 9),
              child: Text(
                _failed
                    ? tr(
                        '未能核实设备选择，请刷新后重试。',
                        'Could not verify your selection. Refresh and retry.',
                        'Sélection non vérifiée. Actualisez et réessayez.',
                      )
                    : tr(
                        '设备或设置已变化，请重新确认。',
                        'Device selection changed. Please review.',
                        'Sélection modifiée. Vérifiez les appareils.',
                      ),
                style: _style(
                  13,
                  color: _failed
                      ? Theme.of(context).colorScheme.error
                      : _accent,
                ),
              ),
            ),
          ),
      ],
    );
  }

  Widget _continue() {
    final missing = _multiple && _selected.isEmpty;
    final canContinue = !missing && !_busy && !_failed;
    final label = _saving
        ? tr('保存中…', 'Saving…', 'Enregistrement…')
        : missing
        ? tr(
            '请至少选择一台设备',
            'Select at least one device',
            'Sélectionnez un appareil',
          )
        : widget.onClose != null && widget.onChoose == null
        ? tr('保存', 'Save', 'Enregistrer')
        : tr('下一步', 'Next', 'Continuer');
    return _Press(
      key: const ValueKey('moss-welcome-next'),
      onTap: canContinue ? _next : null,
      child: _Panel(
        canContinue ? _Surface.primary : _Surface.disabled,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 20, vertical: 15),
          child: Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              Flexible(
                child: Text(
                  label,
                  textAlign: TextAlign.center,
                  style: _style(
                    16,
                    weight: FontWeight.w700,
                    color: canContinue ? Colors.white : _muted,
                  ),
                ),
              ),
              if (canContinue &&
                  (widget.onClose == null || widget.onChoose != null)) ...[
                const SizedBox(width: 10),
                const _Glyph(_Mark.arrow, Colors.white, 19),
              ],
            ],
          ),
        ),
      ),
    );
  }

  @override
  Widget build(BuildContext context) {
    final shell = TopBarShellScope.maybeOf(context);
    final back =
        widget.onClose ??
        ((shell?.canGoBack ?? false) ? shell?.onGoBack : null);
    final toggle =
        shell != null &&
            (!shell.useTabletLayout || !shell.isTabletSidebarExpanded)
        ? shell.onNavigationButtonPressed
        : null;
    final hasControl = back != null || toggle != null;
    return DefaultTextStyle(
      style: Theme.of(context).textTheme.bodyMedium!,
      child: ColoredBox(
        color: _dark ? const Color(0xff101216) : const Color(0xfff6f7fa),
        child: SafeArea(
          child: LayoutBuilder(
            builder: (context, box) {
              final small = box.maxHeight < 680;
              final size = small ? 82.0 : 108.0;
              return SingleChildScrollView(
                key: const ValueKey('moss-welcome-scroll'),
                primary: false,
                child: ConstrainedBox(
                  constraints: BoxConstraints(minHeight: box.maxHeight),
                  child: Stack(
                    children: [
                      Positioned.fill(
                        child: _DeviceBackdrop(dark: _dark, compact: small),
                      ),
                      Center(
                        child: ConstrainedBox(
                          constraints: const BoxConstraints(maxWidth: 536),
                          child: Padding(
                            padding: EdgeInsets.fromLTRB(
                              box.maxWidth < 380 ? 16 : 24,
                              small ? 8 : 14,
                              box.maxWidth < 380 ? 16 : 24,
                              box.maxWidth >= 820
                                  ? 26
                                  : (box.maxWidth * .21).clamp(0.0, 94.0) + 14,
                            ),
                            child: Column(
                              crossAxisAlignment: CrossAxisAlignment.stretch,
                              children: [
                                SizedBox(
                                  height:
                                      size +
                                      (small ? 20 : 44) +
                                      (widget.onChoose == null ? 0 : 26),
                                  child: Stack(
                                    alignment: Alignment.topCenter,
                                    children: [
                                      Padding(
                                        padding: EdgeInsets.only(
                                          top:
                                              (small ? 8.0 : 20.0) +
                                              (widget.onChoose == null
                                                  ? 0
                                                  : 26),
                                        ),
                                        child: Center(
                                          child: _reveal(
                                            0,
                                            MossWelcomeAvatar(
                                              key: const ValueKey('moss-avatar-slot'),
                                              clients: widget.clients,
                                              size: size,
                                            ),
                                          ),
                                        ),
                                      ),
                                      if (widget.onChoose != null)
                                        const _StepDots(0),
                                      if (hasControl)
                                        PositionedDirectional(
                                          start: 0,
                                          top: 0,
                                          child: _Press(
                                            key: const ValueKey(
                                              'moss-welcome-navigation',
                                            ),
                                            label: back != null
                                                ? tr('返回', 'Back', 'Retour')
                                                : tr(
                                                    '打开侧边栏',
                                                    'Open sidebar',
                                                    'Ouvrir le menu',
                                                  ),
                                            onTap: _saving
                                                ? null
                                                : back ?? toggle,
                                            child: _Panel(
                                              _Surface.glass,
                                              child: SizedBox.square(
                                                dimension: 44,
                                                child: Center(
                                                  child: _Glyph(
                                                    back != null
                                                        ? _Mark.back
                                                        : _Mark.menu,
                                                    _ink,
                                                  ),
                                                ),
                                              ),
                                            ),
                                          ),
                                        ),
                                    ],
                                  ),
                                ),
                                SizedBox(height: small ? 14 : 22),
                                _reveal(
                                  .10,
                                  Column(
                                    children: [
                                      Text(
                                        tr(
                                          '你好，我是 MOSS',
                                          'Hello, I’m MOSS',
                                          'Bonjour, moi c’est MOSS',
                                        ),
                                        textAlign: TextAlign.center,
                                        style: _style(
                                          28,
                                          weight: FontWeight.w700,
                                        ),
                                      ),
                                      const SizedBox(height: 7),
                                      Text(
                                        tr(
                                          '从这台设备开始，按你的方式一起工作。',
                                          'Let’s get started on this device.',
                                          'Commençons ensemble sur cet appareil.',
                                        ),
                                        textAlign: TextAlign.center,
                                        style: _style(14, muted: true),
                                      ),
                                    ],
                                  ),
                                ),
                                SizedBox(height: small ? 24 : 34),
                                _reveal(.23, _features()),
                                SizedBox(height: small ? 14 : 22),
                                _reveal(.40, _devices()),
                                SizedBox(height: small ? 22 : 32),
                                _reveal(.60, _continue()),
                              ],
                            ),
                          ),
                        ),
                      ),
                    ],
                  ),
                ),
              );
            },
          ),
        ),
      ),
    );
  }
}

/// Clip to the gutters before rotating each cell of the transparent atlas.
/// Narrow layouts only use the blank margins above and below the form.
class _DeviceBackdrop extends StatelessWidget {
  const _DeviceBackdrop({required this.dark, required this.compact});
  final bool dark;
  final bool compact;

  @override
  Widget build(BuildContext context) {
    return IgnorePointer(
      child: RepaintBoundary(
        key: const ValueKey('moss-device-backdrop'),
        child: LayoutBuilder(
          builder: (context, box) {
            final width = box.maxWidth;
            final height = box.maxHeight;
            final wide = width >= 820;
            final edge = wide
                ? ((width - 560) / 2).clamp(
                    0.0,
                    (width * .15).clamp(0.0, 216.0),
                  )
                : (width * .21).clamp(0.0, compact ? 64.0 : 94.0);
            final laptop = edge * 2.5;
            final phone = edge * 2.44;
            final desktop = edge * 2.8;
            final alpha = dark ? .35 : .25;
            final header = wide ? height : (compact ? 110.0 : 166.0);
            return Stack(
              clipBehavior: Clip.hardEdge,
              children: [
                _plate(
                  1,
                  side: laptop,
                  area: Rect.fromLTWH(0, 0, edge, header),
                  left: -laptop * .56,
                  top: wide ? height * .09 : -laptop * .065,
                  angle: -.19,
                  origin: const Alignment(.35, -.60),
                  extent: const Alignment(.97, .20),
                  alpha: alpha,
                ),
                _plate(
                  0,
                  side: phone,
                  area: Rect.fromLTWH(width - edge, 0, edge, header),
                  left: width - phone * .516,
                  top: -phone * .135,
                  angle: -.31,
                  origin: const Alignment(.12, -.84),
                  extent: const Alignment(-.36, .34),
                  alpha: alpha,
                ),
                _plate(
                  2,
                  side: desktop,
                  area: Rect.fromLTWH(
                    width - edge,
                    height - (wide ? desktop * .48 : edge),
                    edge,
                    wide ? desktop * .48 : edge,
                  ),
                  left: width - desktop * .38,
                  top: height - desktop * .46,
                  angle: .23,
                  origin: const Alignment(-.14, -.15),
                  extent: const Alignment(-.88, -.80),
                  alpha: alpha * .87,
                ),
              ],
            );
          },
        ),
      ),
    );
  }

  Widget _plate(
    int cell, {
    required Rect area,
    required double side,
    required double left,
    required double top,
    required double angle,
    required Alignment origin,
    required Alignment extent,
    required double alpha,
  }) {
    return Positioned.fromRect(
      rect: area,
      child: ShaderMask(
        blendMode: BlendMode.dstIn,
        shaderCallback: (rect) => LinearGradient(
          begin: cell == 1 ? Alignment.centerLeft : Alignment.centerRight,
          end: cell == 1 ? Alignment.centerRight : Alignment.centerLeft,
          colors: const [Colors.white, Colors.white, Colors.transparent],
          stops: const [0, .58, 1],
        ).createShader(rect),
        child: ClipRect(
          child: Stack(
            clipBehavior: Clip.none,
            children: [
              Positioned(
                left: left - area.left,
                top: top - area.top,
                width: side,
                height: side,
                child: ShaderMask(
                  blendMode: BlendMode.dstIn,
                  shaderCallback: (rect) => LinearGradient(
                    begin: origin,
                    end: extent,
                    colors: [
                      Colors.white.withValues(alpha: alpha),
                      Colors.white.withValues(alpha: alpha * .82),
                      Colors.white.withValues(alpha: alpha * .19),
                      Colors.transparent,
                    ],
                    stops: const [0, .36, .76, 1],
                  ).createShader(rect),
                  child: Transform.rotate(
                    angle: angle,
                    child: ClipRect(
                      child: OverflowBox(
                        minWidth: side * 3,
                        maxWidth: side * 3,
                        minHeight: side,
                        maxHeight: side,
                        alignment: Alignment(cell - 1.0, 0),
                        child: Image.asset(
                          'assets/images/moss_devices.png',
                          excludeFromSemantics: true,
                          fit: BoxFit.fill,
                          filterQuality: FilterQuality.medium,
                        ),
                      ),
                    ),
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );
  }
}
