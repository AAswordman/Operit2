// ignore_for_file: file_names
part of 'MossWelcome.dart';

class MossOnboarding extends StatefulWidget {
  const MossOnboarding({
    super.key,
    required this.clients,
    required this.initial,
    required this.profile,
    required this.onFinished,
    this.onExit,
  });
  final GeneratedCoreProxyClients clients;
  final MossDeployment initial;
  final MossSetupProfile profile;
  final ValueChanged<MossSetupProfile> onFinished;
  final VoidCallback? onExit;

  @override
  State<MossOnboarding> createState() => _MossOnboardingState();
}

class _MossOnboardingState extends State<MossOnboarding> {
  late MossDeployment deployment = widget.initial;
  late Set<String> peers = deployment.selected;
  late MossSetupProfile profile = widget.profile;
  late int step = deployment.configured && widget.onExit == null ? 1 : 0;
  late bool learning = profile.learning;
  late bool sharing = profile.sharing;
  _PersonDraft? person;
  bool skip = false;
  bool saving = false;
  MossModelKey? model;
  bool modelEdited = false;
  String? worker;

  void setSaving(bool value) => setState(() => saving = value);

  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    person ??= _PersonDraft(context, profile);
  }

  void go(int index) {
    FocusManager.instance.primaryFocus?.unfocus();
    setState(() => step = index);
  }

  void reset(MossSetupProfile next, MossDeployment devices) {
    setState(() {
      profile = next;
      deployment = devices;
      peers = devices.selected;
      learning = next.learning;
      sharing = next.sharing;
      modelEdited = false;
      model = null;
      worker = null;
      skip = false;
      person = _PersonDraft(context, next);
      step = 0;
    });
  }

  @override
  Widget build(BuildContext context) {
    return PopScope(
      canPop: step == 0 && !saving,
      onPopInvokedWithResult: (popped, _) {
        if (!popped && !saving && step > 0) go(step - 1);
      },
      child: switch (step) {
        0 => MossWelcome(
          initial: deployment,
          clients: widget.clients,
          initialSelection: peers,
          onClose: widget.onExit,
          onChoose: (data, selected) {
            deployment = data;
            peers = selected;
            if (!peers.contains(worker) && worker != deployment.local) {
              worker = null;
            }
            if (peers.isEmpty) worker = null;
            go(1);
          },
        ),
        1 => _PersonaPage(
          clients: widget.clients,
          draft: person!,
          onBack: () => go(0),
          onNext: (skipped) {
            skip = skipped;
            go(2);
          },
        ),
        _ => _StartPage(flow: this),
      },
    );
  }
}

class _StepDots extends StatelessWidget {
  const _StepDots(this.index);
  final int index;
  @override
  Widget build(BuildContext context) => Semantics(
    label: _t(
      context,
      '第 ${index + 1} 步，共 3 步',
      'Step ${index + 1} of 3',
      'Étape ${index + 1} sur 3',
    ),
    child: SizedBox(
      height: 44,
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: [
          for (int i = 0; i < 3; i++)
            AnimatedContainer(
              duration: MediaQuery.disableAnimationsOf(context)
                  ? Duration.zero
                  : const Duration(milliseconds: 200),
              margin: const EdgeInsets.symmetric(horizontal: 3),
              width: i == index ? 18 : 6,
              height: 6,
              decoration: BoxDecoration(
                borderRadius: BorderRadius.circular(3),
                color: i == index
                    ? const Color(0xff398eff)
                    : Theme.of(
                        context,
                      ).colorScheme.onSurface.withValues(alpha: .15),
              ),
            ),
        ],
      ),
    ),
  );
}

mixin _FormLook<T extends StatefulWidget> on State<T> {
  String tr(String zh, String en, String fr) => _t(context, zh, en, fr);
  bool get dark => Theme.of(context).brightness == Brightness.dark;
  Color get ink => dark ? const Color(0xfff4f7ff) : const Color(0xff172336);
  Color get muted => dark ? const Color(0xffaab5c9) : const Color(0xff57677e);
  Color get blue => dark ? const Color(0xff80baff) : const Color(0xff0866cd);
  Color get background =>
      dark ? const Color(0xff101216) : const Color(0xfff6f7fa);
  Color get surface => dark ? const Color(0xff202329) : Colors.white;
  Duration get speed => MediaQuery.disableAnimationsOf(context)
      ? Duration.zero
      : const Duration(milliseconds: 220);
  TextStyle type(double size, {Color? color, bool bold = false}) => TextStyle(
    fontSize: size,
    height: 1.42,
    fontWeight: bold ? FontWeight.w700 : FontWeight.w500,
    color: color ?? ink,
  );
  Widget note(String value, {bool center = false}) => Text(
    value,
    style: type(12.5, color: muted),
    textAlign: center ? TextAlign.center : TextAlign.start,
  );
  Widget line([double inset = 46]) => Padding(
    padding: EdgeInsetsDirectional.only(start: inset, end: 16),
    child: ColoredBox(
      color: ink.withValues(alpha: .075),
      child: const SizedBox(width: double.infinity, height: 1),
    ),
  );

  Widget action(
    String label,
    VoidCallback? tap, {
    String? icon,
    Key? key,
  }) => _Press(
    key: key,
    onTap: tap,
    child: Row(
      mainAxisSize: MainAxisSize.min,
      mainAxisAlignment: MainAxisAlignment.center,
      children: [
        if (icon != null) ...[_icon(icon, blue, 16), const SizedBox(width: 5)],
        Flexible(
          child: Text(
            label,
            style: type(13.5, color: tap == null ? muted : blue),
            textAlign: TextAlign.center,
          ),
        ),
      ],
    ),
  );

  Widget heading(String value, {Widget? trailing}) => Padding(
    padding: const EdgeInsets.only(top: 16, bottom: 6),
    child: ConstrainedBox(
      constraints: const BoxConstraints(minHeight: 34),
      child: Row(
        mainAxisAlignment: MainAxisAlignment.spaceBetween,
        children: [
          Flexible(child: Text(value, style: type(17, bold: true))),
          if (trailing != null) ...[
            const SizedBox(width: 8),
            Flexible(child: trailing),
          ],
        ],
      ),
    ),
  );

  Widget primary(String label, VoidCallback? tap, String id) => Padding(
    padding: const EdgeInsets.only(top: 22),
    child: _Press(
      key: ValueKey(id),
      onTap: tap,
      child: _Panel(
        tap == null ? _Surface.disabled : _Surface.primary,
        child: Padding(
          padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 15),
          child: Row(
            mainAxisAlignment: MainAxisAlignment.center,
            children: [
              Flexible(
                child: Text(
                  label,
                  style: type(
                    16,
                    bold: true,
                    color: tap == null ? muted : Colors.white,
                  ),
                  textAlign: TextAlign.center,
                ),
              ),
              if (tap != null) ...[
                const SizedBox(width: 9),
                const _Glyph(_Mark.arrow, Colors.white, 18),
              ],
            ],
          ),
        ),
      ),
    ),
  );

  Widget back(VoidCallback? onBack) => _Press(
    key: const ValueKey('moss-step-back'),
    label: tr('返回', 'Back', 'Retour'),
    onTap: onBack,
    child: _Panel(
      _Surface.glass,
      child: SizedBox.square(
        dimension: 44,
        child: Center(child: _Glyph(_Mark.back, ink)),
      ),
    ),
  );

  Widget page({
    required GeneratedCoreProxyClients clients,
    required int step,
    required String title,
    required String subtitle,
    required VoidCallback? onBack,
    Widget? trailing,
    required List<Widget> children,
  }) {
    return Material(
      color: background,
      child: SafeArea(
        child: LayoutBuilder(
          builder: (context, box) {
            final compact = box.maxHeight < 700;
            final wide = box.maxWidth >= 820;
            return SingleChildScrollView(
              primary: false,
              keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
              key: ValueKey('moss-step-$step'),
              child: ConstrainedBox(
                constraints: BoxConstraints(minHeight: box.maxHeight),
                child: Stack(
                  children: [
                    Positioned.fill(
                      child: _DeviceBackdrop(dark: dark, compact: compact),
                    ),
                    Center(
                      child: ConstrainedBox(
                        constraints: const BoxConstraints(maxWidth: 536),
                        child: Padding(
                          padding: EdgeInsets.fromLTRB(
                            box.maxWidth < 380 ? 16 : 21,
                            compact ? 7 : 16,
                            box.maxWidth < 380 ? 16 : 21,
                            wide
                                ? 32
                                : (box.maxWidth * .21).clamp(0, 94).toDouble() +
                                      12,
                          ),
                          child: Column(
                            crossAxisAlignment: CrossAxisAlignment.stretch,
                            children: [
                              Stack(
                                alignment: Alignment.center,
                                children: [
                                  _StepDots(step),
                                  Align(
                                    alignment: AlignmentDirectional.centerStart,
                                    child: back(onBack),
                                  ),
                                  if (trailing != null)
                                    Align(
                                      alignment: AlignmentDirectional.centerEnd,
                                      child: trailing,
                                    ),
                                ],
                              ),
                              TweenAnimationBuilder<double>(
                                tween: Tween(begin: 0, end: 1),
                                duration: speed,
                                curve: Curves.easeOutCubic,
                                builder: (_, f, child) => Opacity(
                                  opacity: f,
                                  child: Transform.translate(
                                    offset: Offset(0, 10 * (1 - f)),
                                    child: child,
                                  ),
                                ),
                                child: Column(
                                  crossAxisAlignment:
                                      CrossAxisAlignment.stretch,
                                  children: [
                                    Center(
                                      child: MossWelcomeAvatar(
                                        key: const ValueKey('moss-avatar-slot'),
                                        clients: clients,
                                        size: compact ? 60 : step == 1 ? 82 : 74,
                                      ),
                                    ),
                                    SizedBox(height: compact ? 9 : 14),
                                    Text(
                                      title,
                                      style: type(25, bold: true),
                                      textAlign: TextAlign.center,
                                    ),
                                    const SizedBox(height: 5),
                                    Text(
                                      subtitle,
                                      textAlign: TextAlign.center,
                                      style: type(13.5, color: muted),
                                    ),
                                    ...children,
                                  ],
                                ),
                              ),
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
    );
  }

  /// Custom bottom sheet on compact displays, floating panel on a wide canvas.
  Future<R?> sheet<R>(WidgetBuilder content) {
    FocusManager.instance.primaryFocus?.unfocus();
    final bg = background;
    return Navigator.of(context).push<R>(
      RawDialogRoute<R>(
        barrierLabel: tr('关闭', 'Close', 'Fermer'),
        barrierColor: const Color(0x66060d1c),
        transitionDuration: speed,
        transitionBuilder: (_, anim, _, child) => FadeTransition(
          opacity: anim,
          child: SlideTransition(
            position: Tween(
              begin: const Offset(0, .045),
              end: Offset.zero,
            ).animate(anim),
            child: child,
          ),
        ),
        pageBuilder: (ctx, _, _) {
          final compact = MediaQuery.sizeOf(ctx).width < 600;
          return SafeArea(
            child: Padding(
              padding: MediaQuery.viewInsetsOf(ctx),
              child: Align(
                alignment: compact ? Alignment.bottomCenter : Alignment.center,
                child: ConstrainedBox(
                  constraints: const BoxConstraints(maxWidth: 512),
                  child: Material(
                    color: bg,
                    clipBehavior: Clip.antiAlias,
                    borderRadius: BorderRadius.vertical(
                      top: const Radius.circular(29),
                      bottom: Radius.circular(compact ? 0 : 29),
                    ),
                    child: SingleChildScrollView(
                      primary: false,
                      padding: const EdgeInsets.fromLTRB(20, 12, 20, 26),
                      child: Builder(builder: content),
                    ),
                  ),
                ),
              ),
            ),
          );
        },
      ),
    );
  }
}
