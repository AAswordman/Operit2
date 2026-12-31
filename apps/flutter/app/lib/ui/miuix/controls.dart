import 'package:flutter/physics.dart';
import 'package:flutter/widgets.dart';
import 'package:flutter_miuix/miuix.dart';
import '../../l10n/AppLocalization.dart';
import 'editor.dart';

Future<void> guard(
  BuildContext context,
  Future<void> Function() operation,
) async {
  try {
    await operation();
  } catch (error) {
    if (context.mounted) {
      await osSheet<void>(
        context,
        context.l10n.uiDataRescueAppRun2,
        (_) => Text(error.toString()),
      );
    }
  }
}

class MotionEntrance extends StatefulWidget {
  const MotionEntrance({super.key, required this.child, this.sheet = false});
  final Widget child;
  final bool sheet;
  @override
  State<MotionEntrance> createState() => _MotionEntranceState();
}

class _MotionEntranceState extends State<MotionEntrance>
    with SingleTickerProviderStateMixin {
  late final _motion = AnimationController.unbounded(vsync: this);
  bool _started = false;
  @override
  void didChangeDependencies() {
    super.didChangeDependencies();
    if (MediaQuery.disableAnimationsOf(context)) {
      _motion.value = 1;
    } else if (!_started) {
      _motion.animateWith(SpringSimulation(MiuixMotion.bouncySpring, 0, 1, 0));
    }
    _started = true;
  }

  @override
  void dispose() {
    _motion.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => AnimatedBuilder(
    animation: _motion,
    child: widget.child,
    builder: (context, child) {
      final t = _motion.value;
      return Opacity(
        opacity: t.clamp(0, 1),
        child: FractionalTranslation(
          translation: widget.sheet
              ? Offset(0, 1 - t)
              : Offset(.12 * (1 - t), 0),
          child: Transform.scale(scale: .96 + .04 * t, child: child),
        ),
      );
    },
  );
}

class OsAction extends StatelessWidget {
  const OsAction(
    this.icon,
    this.label,
    this.press, {
    super.key,
    this.primary = false,
  });
  final MiuixVectorIcon icon;
  final String label;
  final VoidCallback? press;
  final bool primary;
  @override
  Widget build(BuildContext context) {
    final colors = MiuixTheme.of(context).colors;
    return MiuixPressable(
      semanticLabel: label,
      onPressed: press,
      enabled: press != null,
      feedbackType: MiuixPressFeedbackType.sink,
      borderRadius: BorderRadius.circular(24),
      child: MiuixSurface(
        cornerRadius: 24,
        color: primary ? colors.primary : colors.surfaceContainer,
        child: SizedBox.square(
          dimension: 44,
          child: Center(
            child: MiuixIcon(
              vector: icon,
              size: 23,
              tint: primary ? colors.onPrimary : colors.onSurface,
            ),
          ),
        ),
      ),
    );
  }
}

Future<T?> osSheet<T>(BuildContext context, String title, WidgetBuilder body) {
  final c = MiuixTheme.of(context).colors;
  final reduced = MediaQuery.disableAnimationsOf(context);
  return Navigator.of(context).push<T>(
    PageRouteBuilder<T>(
      opaque: false,
      barrierDismissible: true,
      barrierLabel: context.l10n.close,
      barrierColor: c.windowDimming,
      transitionDuration: reduced
          ? Duration.zero
          : const Duration(milliseconds: 340),
      reverseTransitionDuration: reduced
          ? Duration.zero
          : const Duration(milliseconds: 220),
      transitionsBuilder: (_, animation, secondary, child) => FadeTransition(
        opacity: animation.drive(
          CurveTween(curve: MiuixMotion.standardDecelerate),
        ),
        child: child,
      ),
      pageBuilder: (context, animation, secondary) => SafeArea(
        child: AnimatedPadding(
          duration: const Duration(milliseconds: 180),
          curve: MiuixMotion.standardDecelerate,
          padding: EdgeInsets.fromLTRB(
            10,
            10,
            10,
            MediaQuery.viewInsetsOf(context).bottom + 10,
          ),
          child: Align(
            alignment: Alignment.bottomCenter,
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxWidth: 560),
              child: MotionEntrance(
                sheet: true,
                child: MiuixSurface(
                  color: c.surface,
                  cornerRadius: 32,
                  child: Padding(
                    padding: const EdgeInsets.all(18),
                    child: Column(
                      mainAxisSize: MainAxisSize.min,
                      children: [
                        GestureDetector(
                          behavior: HitTestBehavior.opaque,
                          onVerticalDragEnd: (details) {
                            if ((details.primaryVelocity ?? 0) > 240) {
                              Navigator.of(context).maybePop();
                            }
                          },
                          child: Row(
                            children: [
                              Expanded(
                                child: MiuixText(
                                  title,
                                  style: MiuixTheme.of(
                                    context,
                                  ).textStyles.title3,
                                  maxLines: 2,
                                  overflow: TextOverflow.ellipsis,
                                ),
                              ),
                              OsAction(
                                MiuixIcons.os4.close,
                                context.l10n.close,
                                () => Navigator.of(context).maybePop(),
                              ),
                            ],
                          ),
                        ),
                        const SizedBox(height: 12),
                        Flexible(
                          child: SingleChildScrollView(
                            child: Builder(builder: body),
                          ),
                        ),
                      ],
                    ),
                  ),
                ),
              ),
            ),
          ),
        ),
      ),
    ),
  );
}

Future<bool> confirmAction(
  BuildContext context,
  String title,
  String action,
) async =>
    await osSheet<bool>(
      context,
      title,
      (ctx) => Row(
        children: [
          Expanded(
            child: MiuixTextButton(
              ctx.l10n.cancel,
              onPressed: () => Navigator.pop(ctx, false),
            ),
          ),
          const SizedBox(width: 12),
          Expanded(
            child: MiuixTextButton(
              action,
              colors: MiuixButtonDefaults.buttonColorsPrimary(ctx),
              onPressed: () => Navigator.pop(ctx, true),
            ),
          ),
        ],
      ),
    ) ??
    false;

Future<String?> editValue(
  BuildContext context,
  String label, {
  String initial = '',
  bool secret = false,
}) => osSheet<String>(context, label, (_) => _Entry(label, initial, secret));

class _Entry extends StatefulWidget {
  const _Entry(this.label, this.initial, this.secret);
  final String label, initial;
  final bool secret;
  @override
  State<_Entry> createState() => _EntryState();
}

class _EntryState extends State<_Entry> {
  late final controller = TextEditingController(text: widget.initial);
  @override
  void dispose() {
    controller.dispose();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) => Column(
    children: [
      OsEditor(
        controller,
        widget.label,
        secret: widget.secret,
        autofocus: true,
      ),
      const SizedBox(height: 12),
      MiuixTextButton(
        context.l10n.save,
        onPressed: () {
          if (controller.text.trim().isNotEmpty) {
            Navigator.pop(context, controller.text.trim());
          }
        },
      ),
    ],
  );
}
