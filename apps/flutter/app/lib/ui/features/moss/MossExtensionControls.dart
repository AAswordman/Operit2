// ignore_for_file: file_names
part of 'MossExtensions.dart';

class _Page extends StatelessWidget {
  const _Page({
    required this.title, required this.busy, required this.onRefresh, required this.child,
  });
  final String title;
  final bool busy;
  final VoidCallback? onRefresh;
  final Widget child;

  @override
  Widget build(BuildContext context) {
    final colors = MossChrome.of(context);
    return Scaffold(
      backgroundColor: colors.canvas,
      body: SafeArea(
        child: Center(
          child: ConstrainedBox(
            constraints: const BoxConstraints(maxWidth: 960),
            child: Column(
              children: [
                Padding(
                  padding: const EdgeInsets.fromLTRB(8, 8, 8, 4),
                  child: Row(children: [
                    MossPress(
                      label: MaterialLocalizations.of(context).backButtonTooltip,
                      onTap: () => Navigator.maybePop(context),
                      child: Icon(Icons.arrow_back_rounded, color: colors.ink),
                    ),
                    Expanded(child: Text(
                      title, textAlign: TextAlign.center,
                      maxLines: 2, overflow: TextOverflow.ellipsis,
                      style: TextStyle(color: colors.ink, fontSize: 18, fontWeight: FontWeight.w700),
                    )),
                    MossPress(
                      key: const ValueKey('extensions-refresh'),
                      label: _label(context, '刷新', 'Refresh'),
                      onTap: busy ? null : onRefresh,
                      child: Icon(Icons.refresh_rounded, color: busy || onRefresh == null ? colors.muted : colors.accent),
                    ),
                  ]),
                ),
                SizedBox(
                  height: 2,
                  child: busy ? LinearProgressIndicator(color: colors.accent, backgroundColor: colors.edge) : null,
                ),
                Expanded(
                  child: SingleChildScrollView(
                    keyboardDismissBehavior: ScrollViewKeyboardDismissBehavior.onDrag,
                    padding: EdgeInsets.fromLTRB(
                      MediaQuery.sizeOf(context).width < 500 ? 14 : 24, 12,
                      MediaQuery.sizeOf(context).width < 500 ? 14 : 24, 40,
                    ),
                    child: child,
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

class _Panel extends StatelessWidget {
  const _Panel({required this.child});
  final Widget child;
  @override
  Widget build(BuildContext context) {
    final colors = MossChrome.of(context);
    return DecoratedBox(
      decoration: BoxDecoration(
        color: colors.file, borderRadius: BorderRadius.circular(20),
        border: Border.all(color: colors.edge),
      ),
      child: Padding(padding: const EdgeInsets.all(16), child: child),
    );
  }
}

class _Title extends StatelessWidget {
  const _Title(this.text);
  final String text;
  @override
  Widget build(BuildContext context) => Text(
    text, style: TextStyle(
      fontSize: 16, height: 1.35, fontWeight: FontWeight.w600, color: MossChrome.of(context).ink,
    ),
  );
}

class _Note extends StatelessWidget {
  const _Note(this.text);
  final String text;
  @override
  Widget build(BuildContext context) => Text(
    text, style: TextStyle(color: MossChrome.of(context).text, fontSize: 13, height: 1.55),
  );
}

class _Problem extends StatelessWidget {
  const _Problem(this.error);
  final Object error;
  @override
  Widget build(BuildContext context) {
    final colors = MossChrome.of(context);
    return Semantics(
      liveRegion: true,
      child: Container(
        margin: const EdgeInsets.symmetric(vertical: 8),
        padding: const EdgeInsets.all(12),
        decoration: BoxDecoration(
          color: colors.attentionSurface, borderRadius: BorderRadius.circular(14),
        ),
        child: SelectableText('$error', style: TextStyle(color: colors.attention, fontSize: 13, height: 1.5)),
      ),
    );
  }
}

class _Status extends StatelessWidget {
  const _Status(this.text, {this.active = false, this.warning = false});
  final String text;
  final bool active, warning;
  @override
  Widget build(BuildContext context) {
    final colors = MossChrome.of(context);
    return Container(
      decoration: BoxDecoration(
        color: warning ? colors.attentionSurface : active ? colors.selected : colors.composer,
        borderRadius: BorderRadius.circular(11),
      ),
      padding: const EdgeInsets.symmetric(horizontal: 9, vertical: 4),
      child: Text(text, style: TextStyle(
        color: warning ? colors.attention : active ? colors.onSelected : colors.muted,
        fontWeight: FontWeight.w600, fontSize: 12,
      )),
    );
  }
}

class _Button extends StatelessWidget {
  const _Button({
    required this.id, required this.text, required this.icon, required this.onTap,
    this.primary = false,
  });
  final String id, text;
  final IconData icon;
  final VoidCallback? onTap;
  final bool primary;

  @override
  Widget build(BuildContext context) {
    final colors = MossChrome.of(context);
    final tint = onTap == null ? colors.muted : primary ? colors.canvas : colors.accent;
    return MossPress(
      key: ValueKey(id), onTap: onTap,
      child: DecoratedBox(
        decoration: BoxDecoration(
          color: primary ? (onTap == null ? colors.composer : colors.accent) : Colors.transparent,
          borderRadius: BorderRadius.circular(17),
        ),
        child: Padding(
          padding: EdgeInsets.symmetric(horizontal: primary ? 14 : 5, vertical: 9),
          child: Row(mainAxisSize: MainAxisSize.min, mainAxisAlignment: MainAxisAlignment.center, children: [
            Icon(icon, size: 18, color: tint),
            const SizedBox(width: 6),
            Flexible(child: Text(text, style: TextStyle(color: tint, fontSize: 14, fontWeight: FontWeight.w600))),
          ]),
        ),
      ),
    );
  }
}

class _Toggle extends StatelessWidget {
  const _Toggle({
    required this.id, required this.title, required this.description,
    required this.active, required this.onTap,
  });
  final String id, title, description;
  final bool active;
  final VoidCallback? onTap;
  @override
  Widget build(BuildContext context) {
    final colors = MossChrome.of(context);
    final duration = MediaQuery.disableAnimationsOf(context)
        ? Duration.zero : const Duration(milliseconds: 150);
    return MossPress(
      key: ValueKey(id), onTap: onTap, checked: active,
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Row(children: [
            Expanded(child: _Title(title)),
            const SizedBox(width: 12),
            AnimatedContainer(
              duration: duration, width: 42, height: 25, padding: const EdgeInsets.all(3),
              decoration: BoxDecoration(
                color: active ? colors.accent : colors.muted,
                borderRadius: BorderRadius.circular(14),
              ),
              child: AnimatedAlign(
                duration: duration, alignment: active ? Alignment.centerRight : Alignment.centerLeft,
                child: DecoratedBox(
                  decoration: BoxDecoration(color: colors.canvas, shape: BoxShape.circle),
                  child: const SizedBox.square(dimension: 19),
                ),
              ),
            ),
          ]),
          const SizedBox(height: 7),
          _Note(description),
        ],
      ),
    );
  }
}
