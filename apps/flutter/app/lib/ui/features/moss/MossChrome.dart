// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:operit_ui/operit_ui.dart' show themeChatContentMaxWidth;

/// Visual tokens shared by the MOSS drawer and its single conversation.
/// No appearance preferences are written when entering or leaving this route.
class MossChrome {
  const MossChrome(this.dark);
  final bool dark;
  static MossChrome of(BuildContext context) =>
      MossChrome(Theme.of(context).brightness == Brightness.dark);

  Color get canvas => dark ? const Color(0xff111316) : Colors.white;
  Color get sidebar => dark ? const Color(0xff16181d) : const Color(0xfff6f7fa);
  Color get ink => dark ? const Color(0xfff2f4fa) : const Color(0xff172336);
  Color get text => dark ? const Color(0xffd2d8e4) : const Color(0xff37465a);
  Color get muted => dark ? const Color(0xff9ca6b7) : const Color(0xff6c798c);
  Color get edge => dark ? const Color(0x15ffffff) : const Color(0xffdfe5ed);
  Color get accent => dark ? const Color(0xff95bfff) : const Color(0xff196dd9);
  Color get selected =>
      dark ? const Color(0xff293852) : const Color(0xffe1edff);
  Color get onSelected =>
      dark ? const Color(0xffdbe9ff) : const Color(0xff135dc0);
  Color get composer =>
      dark ? const Color(0xff1d2026) : const Color(0xfff3f5f8);
  Color get reply => dark ? const Color(0xff22252b) : const Color(0xffeff2f6);
  Color get mine => dark ? const Color(0xff2b4877) : const Color(0xffe1edff);
  Color get file => dark ? const Color(0xff1b1e24) : Colors.white;
  Color get attention =>
      dark ? const Color(0xffffbd75) : const Color(0xffa34c00);
  Color get attentionSurface =>
      dark ? const Color(0xff382b21) : const Color(0xfffff0dc);

  static const maxWidth = themeChatContentMaxWidth;
  static const bubbleInsets = EdgeInsets.symmetric(
    horizontal: 15,
    vertical: 11,
  );
  static const _round = Radius.circular(19);
  static const _corner = Radius.circular(6);
  static const questionShape = BorderRadius.only(
    topLeft: _round,
    topRight: _round,
    bottomLeft: _round,
    bottomRight: _corner,
  );
  static const replyShape = BorderRadius.only(
    topLeft: _round,
    topRight: _round,
    bottomLeft: _corner,
    bottomRight: _round,
  );

  static double bubbleWidth(double width, {required bool user}) =>
      width * (width < 540 ? (user ? .88 : .94) : (user ? .80 : .88));
}

/// Reuses the existing editor, voice input, paste handlers and model picker.
class MossComposerFrame extends StatelessWidget {
  const MossComposerFrame({
    super.key,
    required this.focus,
    required this.builder,
  });
  final FocusNode focus;
  final Widget Function(EdgeInsets insets) builder;

  @override
  Widget build(BuildContext context) {
    final colors = MossChrome.of(context);
    return SafeArea(
      top: false,
      child: LayoutBuilder(
        builder: (context, box) {
          final compact = box.maxWidth < 570;
          final insets = compact
              ? const EdgeInsets.fromLTRB(10, 12, 10, 9)
              : const EdgeInsets.fromLTRB(14, 15, 14, 10);
          return Padding(
            padding: EdgeInsets.fromLTRB(
              compact ? 12 : 18,
              0,
              compact ? 12 : 18,
              compact ? 12 : 16,
            ),
            child: Center(
              heightFactor: 1,
              child: ConstrainedBox(
                constraints: const BoxConstraints(
                  maxWidth: MossChrome.maxWidth,
                ),
                child: ListenableBuilder(
                  listenable: focus,
                  child: Padding(padding: insets, child: builder(insets)),
                  builder: (context, body) => AnimatedContainer(
                    key: const ValueKey('chat.input.surface'),
                    duration: MediaQuery.disableAnimationsOf(context)
                        ? Duration.zero
                        : const Duration(milliseconds: 150),
                    width: double.infinity,
                    decoration: BoxDecoration(
                      color: colors.composer,
                      borderRadius: BorderRadius.circular(27),
                      border: Border.all(
                        color: focus.hasFocus
                            ? colors.accent.withValues(alpha: .5)
                            : colors.edge,
                      ),
                    ),
                    child: body,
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

class MossTimeMarker extends StatelessWidget {
  const MossTimeMarker({super.key, required this.timestamp});
  final int timestamp;
  @override
  Widget build(BuildContext context) {
    final local = MaterialLocalizations.of(context);
    final time = DateTime.fromMillisecondsSinceEpoch(timestamp);
    final day = DateUtils.isSameDay(time, DateTime.now())
        ? switch (Localizations.localeOf(context).languageCode) {
            'zh' => '今天',
            'fr' => 'Aujourd’hui',
            _ => 'Today',
          }
        : local.formatShortDate(time);
    final clock = local.formatTimeOfDay(
      TimeOfDay.fromDateTime(time),
      alwaysUse24HourFormat: MediaQuery.alwaysUse24HourFormatOf(context),
    );
    return Padding(
      padding: const EdgeInsets.only(top: 4, bottom: 16),
      child: Text(
        '$day　$clock',
        textAlign: TextAlign.center,
        style: TextStyle(fontSize: 12, color: MossChrome.of(context).muted),
      ),
    );
  }
}
