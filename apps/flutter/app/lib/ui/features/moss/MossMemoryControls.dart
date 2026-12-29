// ignore_for_file: file_names
import 'dart:math' as math;

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'MossPress.dart';

/// All interactive surfaces in the memory workspace use these tokens.
/// The scenic layer always uses night ink, even when the sheet is light.
class MemoryInk {
  const MemoryInk(this.night);
  final bool night;
  static MemoryInk of(BuildContext c) =>
      MemoryInk(Theme.of(c).brightness == Brightness.dark);
  Color get base => night ? const Color(0xff0b1523) : const Color(0xfff4f7fb);
  Color get panel => night ? const Color(0xff142438) : const Color(0xffffffff);
  Color get foreground =>
      night ? const Color(0xfff5f7fb) : const Color(0xff1c3048);
  Color get quiet => night ? const Color(0xffb3c4d9) : const Color(0xff526882);
  Color get edge => night ? const Color(0x34bfd9fa) : const Color(0x233f5679);
  Color get gold => night ? const Color(0xfff6d599) : const Color(0xff885417);
  Color get danger => night ? const Color(0xffffb8ad) : const Color(0xffb33628);
  Color get wash => night ? const Color(0x176aa6d8) : const Color(0x0e4073ac);
  static const moon = MemoryInk(true);
  static const brass = Color(0xfff4d290);
  static const shadow = Color(0xff30230e);
  static const glass = Color(0xd3112134);
  static BoxDecoration shell({double radius = 22}) => BoxDecoration(
    border: Border.all(color: const Color(0x38c3dbed)),
    borderRadius: BorderRadius.circular(radius),
    gradient: const LinearGradient(
      begin: Alignment.topLeft,
      end: Alignment.bottomRight,
      colors: [Color(0xda20334b), Color(0xd00b1c2f)],
    ),
    boxShadow: const [
      BoxShadow(color: Color(0x22010409), blurRadius: 19, offset: Offset(0, 6)),
    ],
  );
}

/// The panorama and the tree share the same decoded night sky on wide screens.
class MemoryLandscape extends StatelessWidget {
  const MemoryLandscape({super.key, required this.child, this.scenic = false});
  final Widget child;
  final bool scenic;

  @override
  Widget build(BuildContext context) {
    final ink = scenic ? MemoryInk.moon : MemoryInk.of(context);
    return Stack(
      fit: StackFit.expand,
      children: [
        RepaintBoundary(
          child: LayoutBuilder(
            builder: (context, box) => Stack(
              fit: StackFit.expand,
              children: [
                Image.asset(
                  'assets/images/moss_tree/night.webp',
                  cacheWidth: memoryNightWidth(context, box.biggest),
                  fit: BoxFit.cover,
                  alignment: const Alignment(0, .706),
                  excludeFromSemantics: true,
                  gaplessPlayback: true,
                ),
                DecoratedBox(
                  decoration: BoxDecoration(
                    gradient: LinearGradient(
                      begin: Alignment.topCenter,
                      end: Alignment.bottomCenter,
                      colors: ink.night
                          ? const [
                              Color(0x98061525),
                              Color(0xb0071525),
                              Color(0x55071525),
                            ]
                          : const [
                              Color(0xf9f4f7fb),
                              Color(0xebf4f7fb),
                              Color(0xbfe4eef8),
                            ],
                    ),
                  ),
                ),
              ],
            ),
          ),
        ),
        child,
      ],
    );
  }
}

int memoryNightWidth(BuildContext context, Size size) =>
    (math.max(size.width, size.height * 1672 / 941) *
            MediaQuery.devicePixelRatioOf(context) /
            96)
        .ceil()
        .clamp(1, 16) *
    96;

/// Rows are built on demand. A large text scale reduces the column count
/// without restricting any row to a fixed height.
class MemoryDeck extends StatelessWidget {
  const MemoryDeck({super.key, required this.count, required this.itemBuilder});
  final int count;
  final IndexedWidgetBuilder itemBuilder;

  @override
  Widget build(BuildContext context) => SliverLayoutBuilder(
    builder: (context, box) {
      final scale = (MediaQuery.textScalerOf(context).scale(14) / 14).clamp(
        1,
        2,
      );
      final columns = ((box.crossAxisExtent + 16) / (310 * scale))
          .floor()
          .clamp(1, 3);
      return SliverList.builder(
        itemCount: (count / columns).ceil(),
        itemBuilder: (context, row) => Padding(
          padding: const EdgeInsets.only(bottom: 16),
          child: Row(
            crossAxisAlignment: CrossAxisAlignment.start,
            children: [
              for (var col = 0; col < columns; col++) ...[
                if (col > 0) const SizedBox(width: 16),
                Expanded(
                  child: row * columns + col < count
                      ? itemBuilder(context, row * columns + col)
                      : const SizedBox.shrink(),
                ),
              ],
            ],
          ),
        ),
      );
    },
  );
}

class MemoryPill extends StatelessWidget {
  const MemoryPill({
    super.key,
    required this.onPressed,
    required this.child,
    this.icon,
    this.primary = false,
    this.selected = false,
    this.danger = false,
    this.scenic = false,
    this.tooltip,
  });
  const MemoryPill.icon({
    super.key,
    required this.onPressed,
    required Widget label,
    required this.icon,
    this.primary = false,
    this.selected = false,
    this.danger = false,
    this.scenic = false,
    this.tooltip,
  }) : child = label;
  final Widget? child, icon;
  final bool primary, selected, danger, scenic;
  final String? tooltip;
  final VoidCallback? onPressed;
  @override
  Widget build(BuildContext context) {
    final ink = scenic ? MemoryInk.moon : MemoryInk.of(context);
    final accent = danger ? ink.danger : ink.gold;
    final line = primary
        ? const Color(0x44ffebc1)
        : selected
        ? accent.withValues(alpha: .47)
        : ink.edge;
    final text = primary
        ? (danger ? const Color(0xffffffff) : MemoryInk.shadow)
        : selected || danger
        ? accent
        : ink.foreground;
    final radius = BorderRadius.circular(30);
    final body = Opacity(
      opacity: onPressed == null ? .52 : 1,
      child: MossPress(
        label: tooltip,
        selected: selected,
        onTap: onPressed,
        child: Center(
          widthFactor: 1,
          heightFactor: 1,
          child: AnimatedContainer(
            duration: MediaQuery.disableAnimationsOf(context)
                ? Duration.zero
                : const Duration(milliseconds: 150),
            constraints: const BoxConstraints(minHeight: 37, minWidth: 37),
            padding: EdgeInsets.symmetric(
              horizontal: child == null ? 8 : 14,
              vertical: 8,
            ),
            decoration: BoxDecoration(
              borderRadius: radius,
              border: Border.all(color: line),
              gradient: primary
                  ? LinearGradient(
                      begin: Alignment.topLeft,
                      end: Alignment.bottomRight,
                      colors: danger
                          ? const [Color(0xffa82e30), Color(0xff862531)]
                          : const [Color(0xffffeac0), Color(0xffeac07c)],
                    )
                  : null,
              color: primary
                  ? null
                  : selected
                  ? Color.alphaBlend(accent.withValues(alpha: .14), ink.panel)
                  : scenic
                  ? MemoryInk.glass
                  : ink.panel,
              boxShadow: [
                BoxShadow(
                  color: primary
                      ? const Color(0x24eab15e)
                      : const Color(0x09000916),
                  blurRadius: 11,
                  offset: const Offset(0, 3),
                ),
              ],
            ),
            child: IconTheme(
              data: IconThemeData(color: text, size: 18),
              child: DefaultTextStyle(
                style: TextStyle(
                  fontFamily: Theme.of(
                    context,
                  ).textTheme.labelLarge?.fontFamily,
                  fontFamilyFallback: Theme.of(
                    context,
                  ).textTheme.labelLarge?.fontFamilyFallback,
                  fontSize: 13,
                  fontWeight: FontWeight.w600,
                  color: text,
                  height: 1.28,
                ),
                child: Row(
                  mainAxisSize: MainAxisSize.min,
                  mainAxisAlignment: MainAxisAlignment.center,
                  children: [
                    ?icon,
                    if (icon != null && child != null) const SizedBox(width: 7),
                    if (child != null) Flexible(child: child!),
                  ],
                ),
              ),
            ),
          ),
        ),
      ),
    );
    return tooltip == null ? body : Tooltip(message: tooltip!, child: body);
  }
}

class MemoryTool extends StatelessWidget {
  const MemoryTool({
    super.key,
    required this.tooltip,
    required this.icon,
    required this.onPressed,
    this.scenic = false,
    this.active = false,
  });
  final String tooltip;
  final Widget icon;
  final VoidCallback? onPressed;
  final bool scenic, active;
  @override
  Widget build(BuildContext context) => MemoryPill(
    onPressed: onPressed,
    tooltip: tooltip,
    child: null,
    icon: icon,
    scenic: scenic,
    selected: active,
  );
}

class MemoryPanel extends StatelessWidget {
  const MemoryPanel({
    super.key,
    required this.child,
    this.margin = EdgeInsets.zero,
  });
  final EdgeInsetsGeometry margin;
  final Widget child;
  @override
  Widget build(BuildContext context) {
    final ink = MemoryInk.of(context);
    return Container(
      margin: margin,
      decoration: BoxDecoration(
        color: ink.night ? MemoryInk.glass : ink.panel,
        border: Border.all(color: ink.edge),
        borderRadius: BorderRadius.circular(22),
      ),
      child: child,
    );
  }
}

class MemoryProgress extends StatelessWidget {
  const MemoryProgress({super.key});
  @override
  Widget build(BuildContext context) => const SizedBox(
    height: 2,
    child: LinearProgressIndicator(
      color: MemoryInk.brass,
      backgroundColor: Color(0x244f7baf),
      borderRadius: BorderRadius.all(Radius.circular(4)),
    ),
  );
}

class MemoryBar extends StatelessWidget implements PreferredSizeWidget {
  const MemoryBar({
    super.key,
    required this.title,
    this.actions = const [],
    this.leading,
    this.scenic = false,
  });
  final Widget title;
  final Widget? leading;
  final List<Widget> actions;
  final bool scenic;
  @override
  Size get preferredSize => const Size.fromHeight(68);
  @override
  Widget build(BuildContext context) {
    final ink = scenic ? MemoryInk.moon : MemoryInk.of(context);
    return SafeArea(
      bottom: false,
      child: SizedBox(
        height: 68,
        child: Padding(
          padding: EdgeInsets.symmetric(
            horizontal: MediaQuery.sizeOf(context).width < 460 ? 9 : 22,
          ),
          child: Row(
            children: [
              leading ??
                  MemoryTool(
                    tooltip: MaterialLocalizations.of(
                      context,
                    ).backButtonTooltip,
                    icon: const Icon(
                      Icons.arrow_back_ios_new_rounded,
                      size: 16,
                    ),
                    onPressed: () => Navigator.maybePop(context),
                  ),
              const SizedBox(width: 10),
              Expanded(
                child: DefaultTextStyle(
                  style: TextStyle(
                    fontSize: 18,
                    height: 1.25,
                    fontWeight: FontWeight.w600,
                    color: ink.foreground,
                  ),
                  child: Align(
                    alignment: AlignmentDirectional.centerStart,
                    child: FittedBox(fit: BoxFit.scaleDown, child: title),
                  ),
                ),
              ),
              for (final a in actions) ...[const SizedBox(width: 3), a],
            ],
          ),
        ),
      ),
    );
  }
}

class MemoryOption extends StatelessWidget {
  const MemoryOption({
    super.key,
    required this.title,
    this.subtitle,
    this.leading,
    this.trailing,
    this.onTap,
    this.selected = false,
    this.toggled,
  });
  final Widget title;
  final Widget? subtitle, leading, trailing;
  final VoidCallback? onTap;
  final bool selected;
  final bool? toggled;
  @override
  Widget build(BuildContext context) {
    final ink = MemoryInk.of(context);
    final copy = Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      mainAxisSize: MainAxisSize.min,
      children: [
        DefaultTextStyle(
          style: TextStyle(
            color: selected ? ink.gold : ink.foreground,
            fontSize: 14.5,
            height: 1.38,
            fontWeight: FontWeight.w600,
          ),
          child: title,
        ),
        if (subtitle != null) ...[
          const SizedBox(height: 5),
          DefaultTextStyle(
            style: TextStyle(color: ink.quiet, fontSize: 13, height: 1.5),
            child: subtitle!,
          ),
        ],
      ],
    );
    final content = Container(
      padding: const EdgeInsets.symmetric(horizontal: 16, vertical: 14),
      decoration: BoxDecoration(
        color: selected
            ? Color.alphaBlend(ink.gold.withValues(alpha: .1), ink.panel)
            : ink.night
            ? MemoryInk.glass
            : ink.panel,
        border: Border.all(
          color: selected ? ink.gold.withValues(alpha: .5) : ink.edge,
        ),
        borderRadius: BorderRadius.circular(19),
      ),
      child: IconTheme(
        data: IconThemeData(color: ink.gold, size: 20),
        child: LayoutBuilder(
          builder: (context, c) {
            final wrap = c.maxWidth < 330 && trailing is MemoryPill;
            return Column(
              crossAxisAlignment: CrossAxisAlignment.start,
              mainAxisSize: MainAxisSize.min,
              children: [
                Row(
                  children: [
                    if (leading != null) ...[
                      leading!,
                      const SizedBox(width: 12),
                    ],
                    Expanded(child: copy),
                    if (trailing != null && !wrap) ...[
                      const SizedBox(width: 10),
                      ConstrainedBox(
                        constraints: BoxConstraints(maxWidth: c.maxWidth * .42),
                        child: trailing!,
                      ),
                    ],
                  ],
                ),
                if (wrap) ...[const SizedBox(height: 8), trailing!],
              ],
            );
          },
        ),
      ),
    );
    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 5),
      child: onTap == null
          ? content
          : MossPress(
              onTap: onTap,
              checked: toggled,
              selected: toggled == null ? selected : null,
              child: content,
            ),
    );
  }
}

class MemorySwitch extends StatelessWidget {
  const MemorySwitch({
    super.key,
    required this.title,
    this.subtitle,
    required this.value,
    required this.onChanged,
  });
  final bool value;
  final Widget title;
  final Widget? subtitle;
  final ValueChanged<bool>? onChanged;
  @override
  Widget build(BuildContext context) {
    final ink = MemoryInk.of(context);
    return MemoryOption(
      title: title,
      subtitle: subtitle,
      toggled: value,
      onTap: onChanged == null ? null : () => onChanged!(!value),
      trailing: AnimatedContainer(
        duration: MediaQuery.disableAnimationsOf(context)
            ? Duration.zero
            : const Duration(milliseconds: 165),
        width: 46,
        height: 27,
        padding: const EdgeInsets.all(3),
        decoration: BoxDecoration(
          color: value ? MemoryInk.brass : ink.quiet.withValues(alpha: .27),
          borderRadius: BorderRadius.circular(16),
        ),
        alignment: value ? Alignment.centerRight : Alignment.centerLeft,
        child: DecoratedBox(
          decoration: BoxDecoration(
            shape: BoxShape.circle,
            color: value ? MemoryInk.shadow : ink.panel,
          ),
          child: const SizedBox.square(dimension: 21),
        ),
      ),
    );
  }
}

class MemoryDialog extends StatelessWidget {
  const MemoryDialog({
    super.key,
    required this.title,
    this.content,
    this.actions = const [],
    this.children = const [],
  });
  final Widget title;
  final Widget? content;
  final List<Widget> actions, children;
  @override
  Widget build(BuildContext context) {
    final ink = MemoryInk.of(context);
    return Dialog(
      backgroundColor: Colors.transparent,
      elevation: 0,
      insetPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 24),
      child: ConstrainedBox(
        constraints: const BoxConstraints(maxWidth: 540),
        child: DecoratedBox(
          decoration: BoxDecoration(
            color: ink.base,
            borderRadius: BorderRadius.circular(26),
            border: Border.all(color: ink.edge),
            boxShadow: const [
              BoxShadow(
                color: Color(0x30000a16),
                blurRadius: 28,
                offset: Offset(0, 14),
              ),
            ],
          ),
          child: Padding(
            padding: const EdgeInsets.fromLTRB(20, 21, 20, 16),
            child: Column(
              crossAxisAlignment: CrossAxisAlignment.stretch,
              mainAxisSize: MainAxisSize.min,
              children: [
                DefaultTextStyle(
                  style: TextStyle(
                    color: ink.foreground,
                    fontSize: 18,
                    fontWeight: FontWeight.w600,
                  ),
                  child: title,
                ),
                const SizedBox(height: 14),
                Flexible(
                  child: SingleChildScrollView(
                    child: DefaultTextStyle(
                      style: TextStyle(
                        color: ink.foreground,
                        fontSize: 14,
                        height: 1.55,
                      ),
                      child: Column(
                        mainAxisSize: MainAxisSize.min,
                        crossAxisAlignment: CrossAxisAlignment.stretch,
                        children: [?content, ...children],
                      ),
                    ),
                  ),
                ),
                if (actions.isNotEmpty) ...[
                  const SizedBox(height: 13),
                  Wrap(
                    spacing: 8,
                    runSpacing: 5,
                    alignment: WrapAlignment.end,
                    children: actions,
                  ),
                ],
              ],
            ),
          ),
        ),
      ),
    );
  }
}

class MemoryChoice extends StatelessWidget {
  const MemoryChoice({
    super.key,
    required this.label,
    required this.selected,
    required this.onSelected,
  });
  final Widget label;
  final bool selected;
  final ValueChanged<bool>? onSelected;
  @override
  Widget build(BuildContext context) => MemoryPill(
    selected: selected,
    onPressed: onSelected == null ? null : () => onSelected!(!selected),
    child: label,
  );
}

class MemoryRange extends StatelessWidget {
  const MemoryRange({
    super.key,
    required this.value,
    required this.onChanged,
    required this.label,
  });
  final double value;
  final ValueChanged<double> onChanged;
  final String label;

  static String percent(double value) => '${(value * 100).round()}%';

  @override
  Widget build(BuildContext context) {
    final higher = (value + .01).clamp(0.0, 1.0);
    final lower = (value - .01).clamp(0.0, 1.0);
    void increase() => onChanged(higher);
    void decrease() => onChanged(lower);

    return Semantics(
      container: true,
      enabled: true,
      slider: true,
      label: label,
      value: percent(value),
      increasedValue: percent(higher),
      decreasedValue: percent(lower),
      onIncrease: increase,
      onDecrease: decrease,
      child: CallbackShortcuts(
        bindings: {
          const SingleActivator(LogicalKeyboardKey.arrowLeft): decrease,
          const SingleActivator(LogicalKeyboardKey.arrowRight): increase,
          const SingleActivator(LogicalKeyboardKey.home): () => onChanged(0),
          const SingleActivator(LogicalKeyboardKey.end): () => onChanged(1),
        },
        child: Focus(
          child: Builder(
            builder: (context) => LayoutBuilder(
              builder: (context, box) {
                void setPosition(double x) {
                  final width = (box.maxWidth - 20).clamp(1, double.infinity);
                  onChanged(((x - 10) / width).clamp(0.0, 1.0));
                }

                return MouseRegion(
                  cursor: SystemMouseCursors.click,
                  child: GestureDetector(
                    // Only the slider owns accessibility actions. A synthetic
                    // tap from the gesture layer would jump to its midpoint.
                    excludeFromSemantics: true,
                    behavior: HitTestBehavior.opaque,
                    onTapUp: (e) {
                      Focus.of(context).requestFocus();
                      setPosition(e.localPosition.dx);
                    },
                    onHorizontalDragStart: (e) {
                      Focus.of(context).requestFocus();
                      setPosition(e.localPosition.dx);
                    },
                    onHorizontalDragUpdate: (e) =>
                        setPosition(e.localPosition.dx),
                    child: CustomPaint(
                      size: Size(box.maxWidth, 44),
                      painter: _RangePaint(value, Focus.of(context).hasFocus),
                    ),
                  ),
                );
              },
            ),
          ),
        ),
      ),
    );
  }
}

class _RangePaint extends CustomPainter {
  _RangePaint(this.t, this.focus);
  final double t;
  final bool focus;
  @override
  void paint(Canvas c, Size size) {
    final y = size.height / 2, end = size.width - 10, x = 10 + (end - 10) * t;
    final paint = Paint()
      ..strokeCap = StrokeCap.round
      ..strokeWidth = 3
      ..color = const Color(0x43c9def4);
    c.drawLine(Offset(10, y), Offset(end, y), paint);
    paint.color = MemoryInk.brass;
    c.drawLine(Offset(10, y), Offset(x, y), paint);
    paint
      ..style = PaintingStyle.fill
      ..color = MemoryInk.brass.withValues(alpha: focus ? .30 : .15);
    c.drawCircle(Offset(x, y), 11, paint);
    c.drawCircle(Offset(x, y), 7, paint..color = MemoryInk.brass);
    c.drawCircle(Offset(x, y), 3, paint..color = MemoryInk.shadow);
  }

  @override
  bool shouldRepaint(_RangePaint old) => t != old.t || focus != old.focus;
}

InputDecoration memoryInput(
  BuildContext context, {
  bool scenic = false,
  String? labelText,
  String? hintText,
  String? prefixText,
  String? helperText,
  int? helperMaxLines,
  Widget? prefixIcon,
  Widget? suffixIcon,
  bool alignLabelWithHint = false,
  FloatingLabelBehavior? floatingLabelBehavior,
}) {
  final ink = scenic ? MemoryInk.moon : MemoryInk.of(context);
  OutlineInputBorder line(Color c) => OutlineInputBorder(
    borderSide: BorderSide(color: c),
    borderRadius: BorderRadius.circular(scenic ? 28 : 17),
  );
  return InputDecoration(
    labelText: labelText,
    hintText: hintText,
    prefixText: prefixText,
    helperText: helperText,
    helperMaxLines: helperMaxLines,
    prefixIcon: prefixIcon,
    suffixIcon: suffixIcon,
    prefixIconColor: ink.quiet,
    suffixIconColor: ink.foreground,
    filled: true,
    fillColor: scenic ? MemoryInk.glass : ink.panel,
    alignLabelWithHint: alignLabelWithHint,
    floatingLabelBehavior: floatingLabelBehavior,
    contentPadding: const EdgeInsets.symmetric(horizontal: 16, vertical: 16),
    labelStyle: TextStyle(color: ink.quiet),
    hintStyle: TextStyle(color: ink.quiet),
    prefixStyle: TextStyle(color: ink.quiet),
    helperStyle: TextStyle(color: ink.quiet),
    floatingLabelStyle: TextStyle(color: ink.gold),
    enabledBorder: line(ink.edge),
    focusedBorder: line(ink.gold),
    disabledBorder: line(ink.edge),
    border: line(ink.edge),
  );
}
