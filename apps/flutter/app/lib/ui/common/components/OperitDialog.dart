// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:flutter_miuix/miuix.dart';
import 'package:operit_ui/operit_ui.dart'
    show OperitFontWeight, ThemeUiEngineScope;

class OperitDialogScaffold extends StatelessWidget {
  /// Creates the shared dialog shell with bounded or expanding content.
  const OperitDialogScaffold({
    super.key,
    required this.title,
    required this.child,
    this.actions = const <Widget>[],
    this.icon,
    this.maxWidth = 560,
    this.maxHeight,
    this.expandContent = true,
    this.contentPadding = const EdgeInsets.fromLTRB(24, 16, 24, 20),
    this.actionsPadding = const EdgeInsets.fromLTRB(24, 0, 24, 20),
    this.titleActions = const <Widget>[],
    this.showCloseButton = false,
    this.closeButtonEnabled = true,
    this.onClose,
  });

  final String title;
  final Widget child;
  final List<Widget> actions;
  final Widget? icon;
  final double maxWidth;
  final double? maxHeight;

  /// Whether bounded content fills the available height instead of wrapping.
  final bool expandContent;
  final EdgeInsetsGeometry contentPadding;
  final EdgeInsetsGeometry actionsPadding;
  final List<Widget> titleActions;
  final bool showCloseButton;
  final bool closeButtonEnabled;
  final VoidCallback? onClose;

  /// Builds the common dialog header, flexible content, and action bar.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final colorScheme = theme.colorScheme;
    final dialogTheme = DialogTheme.of(context);
    if (ThemeUiEngineScope.isMiuixOf(context)) {
      final colors = MiuixTheme.of(context).colors;
      return Dialog(
        backgroundColor: Colors.transparent,
        surfaceTintColor: Colors.transparent,
        elevation: 0,
        insetPadding: const EdgeInsets.symmetric(horizontal: 20, vertical: 24),
        constraints: BoxConstraints(maxWidth: maxWidth),
        child: ConstrainedBox(
          constraints: BoxConstraints(
            maxWidth: maxWidth,
            maxHeight: maxHeight ?? double.infinity,
          ),
          child: MiuixSurface(
            color: colors.background,
            cornerRadius: 32,
            border: Border.all(
              color: colors.dividerLine.withValues(alpha: 0.55),
            ),
            shadowElevation: 24,
            child: ClipRRect(
              borderRadius: BorderRadius.circular(32),
              child: Column(
                mainAxisSize: maxHeight == null || !expandContent
                    ? MainAxisSize.min
                    : MainAxisSize.max,
                children: <Widget>[
                  Padding(
                    padding: const EdgeInsets.fromLTRB(24, 22, 12, 12),
                    child: Row(
                      children: <Widget>[
                        if (icon != null) ...<Widget>[
                          MiuixSurface(
                            cornerRadius: 10,
                            color: colors.primaryContainer,
                            child: SizedBox(
                              width: 32,
                              height: 32,
                              child: Center(
                                child: IconTheme.merge(
                                  data: IconThemeData(
                                    color: colors.primary,
                                    size: 18,
                                  ),
                                  child: icon!,
                                ),
                              ),
                            ),
                          ),
                          const SizedBox(width: 12),
                        ],
                        Expanded(
                          child: MiuixText(
                            title,
                            color: colors.onBackground,
                            fontSize: 20,
                            fontWeight: OperitFontWeight.bold,
                            maxLines: 2,
                            overflow: TextOverflow.ellipsis,
                          ),
                        ),
                        for (final action in titleActions) action,
                        if (showCloseButton)
                          MiuixGlassIconButton(
                            onPressed: closeButtonEnabled
                                ? onClose ??
                                      () => Navigator.of(context).maybePop()
                                : null,
                            inheritTopBarMaterial: false,
                            size: 36,
                            tooltip: MaterialLocalizations.of(
                              context,
                            ).closeButtonTooltip,
                            semanticLabel: MaterialLocalizations.of(
                              context,
                            ).closeButtonTooltip,
                            child: MiuixIcon(
                              vector: MiuixIcons.os4.close,
                              size: 18,
                              tint: colors.onSurface,
                            ),
                          ),
                      ],
                    ),
                  ),
                  Flexible(
                    fit: maxHeight != null && expandContent
                        ? FlexFit.tight
                        : FlexFit.loose,
                    child: maxHeight == null
                        ? SingleChildScrollView(
                            primary: false,
                            padding: contentPadding,
                            child: child,
                          )
                        : Padding(padding: contentPadding, child: child),
                  ),
                  if (actions.isNotEmpty)
                    OperitDialogActionBar(
                      padding: actionsPadding,
                      children: actions,
                    ),
                ],
              ),
            ),
          ),
        ),
      );
    }
    final shape =
        dialogTheme.shape ??
        RoundedRectangleBorder(borderRadius: BorderRadius.circular(20));
    return Dialog(
      constraints: BoxConstraints(maxWidth: maxWidth),
      child: ConstrainedBox(
        constraints: BoxConstraints(
          maxWidth: maxWidth,
          maxHeight: maxHeight ?? double.infinity,
        ),
        child: Material(
          color: Colors.transparent,
          shape: shape,
          clipBehavior: Clip.antiAlias,
          child: Column(
            mainAxisSize: maxHeight == null || !expandContent
                ? MainAxisSize.min
                : MainAxisSize.max,
            children: <Widget>[
              Padding(
                padding: const EdgeInsets.fromLTRB(24, 22, 16, 12),
                child: Row(
                  children: <Widget>[
                    if (icon != null) ...<Widget>[
                      IconTheme.merge(
                        data: IconThemeData(color: colorScheme.primary),
                        child: icon!,
                      ),
                      const SizedBox(width: 12),
                    ],
                    Expanded(
                      child: Text(
                        title,
                        maxLines: 2,
                        overflow: TextOverflow.ellipsis,
                        style:
                            dialogTheme.titleTextStyle ??
                            theme.textTheme.titleLarge?.copyWith(
                              fontWeight: OperitFontWeight.bold,
                            ),
                      ),
                    ),
                    for (final action in titleActions) action,
                    if (showCloseButton)
                      IconButton(
                        tooltip: MaterialLocalizations.of(
                          context,
                        ).closeButtonTooltip,
                        onPressed: closeButtonEnabled
                            ? onClose ?? () => Navigator.of(context).maybePop()
                            : null,
                        icon: const Icon(Icons.close),
                      ),
                  ],
                ),
              ),
              Flexible(
                fit: maxHeight != null && expandContent
                    ? FlexFit.tight
                    : FlexFit.loose,
                // Wrap-content dialogs still need a bounded, scrollable body
                // when the window shrinks or the keyboard is visible.
                child: maxHeight == null
                    ? SingleChildScrollView(
                        primary: false,
                        padding: contentPadding,
                        child: child,
                      )
                    : Padding(padding: contentPadding, child: child),
              ),
              if (actions.isNotEmpty) ...<Widget>[
                OperitDialogActionBar(
                  padding: actionsPadding,
                  children: actions,
                ),
              ],
            ],
          ),
        ),
      ),
    );
  }
}

class OperitDialogActionBar extends StatelessWidget {
  const OperitDialogActionBar({
    super.key,
    required this.children,
    this.padding = const EdgeInsets.fromLTRB(24, 12, 24, 20),
  });

  final List<Widget> children;
  final EdgeInsetsGeometry padding;

  @override
  Widget build(BuildContext context) {
    return Padding(
      padding: padding,
      child: Align(
        alignment: AlignmentDirectional.centerEnd,
        child: Wrap(
          spacing: 8,
          runSpacing: 8,
          alignment: WrapAlignment.end,
          children: children,
        ),
      ),
    );
  }
}
