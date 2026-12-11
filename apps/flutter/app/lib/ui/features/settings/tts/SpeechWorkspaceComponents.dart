// ignore_for_file: file_names

part of 'TtsSettingsPanel.dart';

/// Shared spacious workspace dialog shell aligned with LLM provider details.
class _SpeechWorkspaceShell extends StatelessWidget {
  const _SpeechWorkspaceShell({
    required this.header,
    required this.body,
    this.actions = const <Widget>[],
    this.toolbar,
    this.footer,
    this.maxWidth = 760,
    this.maxHeight = 700,
  });

  final Widget header;
  final List<Widget> actions;
  final Widget? toolbar;
  final Widget body;
  final Widget? footer;
  final double maxWidth;
  final double maxHeight;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final viewport = MediaQuery.sizeOf(context);
    final dialogWidth = (viewport.width - 32).clamp(320.0, maxWidth).toDouble();
    final dialogHeight =
        (viewport.height - 48).clamp(320.0, maxHeight).toDouble();

    return Dialog(
      constraints: BoxConstraints(maxWidth: dialogWidth),
      insetPadding: const EdgeInsets.all(16),
      child: SizedBox(
        width: dialogWidth,
        height: dialogHeight,
        child: Column(
          crossAxisAlignment: CrossAxisAlignment.stretch,
          children: <Widget>[
            Padding(
              padding: const EdgeInsets.fromLTRB(16, 10, 8, 10),
              child: Row(
                children: <Widget>[
                  Expanded(
                    child: Align(
                      alignment: Alignment.centerLeft,
                      child: header,
                    ),
                  ),
                  for (final action in actions) ...<Widget>[
                    const SizedBox(width: 8),
                    action,
                  ],
                  const SizedBox(width: 4),
                  IconButton(
                    tooltip: MaterialLocalizations.of(context).closeButtonTooltip,
                    style: IconButton.styleFrom(
                      hoverColor: colorScheme.surfaceContainerHighest.withValues(
                        alpha: Theme.of(context).brightness == Brightness.dark
                            ? 0.35
                            : 0.5,
                      ),
                      shape: const CircleBorder(),
                    ),
                    icon: Icon(
                      Icons.close_rounded,
                      size: 18,
                      color: colorScheme.onSurfaceVariant,
                    ),
                    visualDensity: VisualDensity.compact,
                    onPressed: () => Navigator.of(context).pop(),
                  ),
                ],
              ),
            ),
            const Divider(height: 1),
            if (toolbar != null) ...<Widget>[
              toolbar!,
              const Divider(height: 1),
            ],
            Expanded(child: body),
            if (footer != null) ...<Widget>[
              const Divider(height: 1),
              footer!,
            ],
          ],
        ),
      ),
    );
  }
}

class _SpeechHeaderCapsule extends StatelessWidget {
  const _SpeechHeaderCapsule({
    required this.logoId,
    required this.providerType,
    required this.title,
    this.subtitle,
  });

  final String logoId;
  final String providerType;
  final String title;
  final String? subtitle;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final label = subtitle != null && subtitle!.trim().isNotEmpty
        ? '$title · ${subtitle!.trim()}'
        : title;

    return Container(
      padding: const EdgeInsets.fromLTRB(4, 4, 11, 4),
      decoration: ShapeDecoration(
        color: colorScheme.surfaceContainerHighest.withValues(alpha: 0.45),
        shape: StadiumBorder(
          side: BorderSide(
            color: colorScheme.outlineVariant.withValues(alpha: 0.35),
          ),
        ),
      ),
      child: Row(
        mainAxisSize: MainAxisSize.min,
        children: <Widget>[
          _SpeechProviderLogo(
            logoId: logoId,
            providerType: providerType,
            fallbackName: title,
            size: 22,
          ),
          const SizedBox(width: 8),
          Flexible(
            child: Text(
              label,
              maxLines: 1,
              overflow: TextOverflow.ellipsis,
              style: Theme.of(context).textTheme.labelMedium?.copyWith(
                color: colorScheme.onSurface,
                fontWeight: OperitFontWeight.medium,
              ),
            ),
          ),
        ],
      ),
    );
  }
}

class _SpeechCapsuleButton extends StatelessWidget {
  const _SpeechCapsuleButton({
    required this.label,
    required this.onTap,
    this.tooltip,
    this.icon,
    this.loading = false,
    this.primary = false,
    this.destructive = false,
  });

  final String label;
  final VoidCallback? onTap;
  final String? tooltip;
  final IconData? icon;
  final bool loading;
  final bool primary;
  final bool destructive;

  @override
  Widget build(BuildContext context) {
    final colorScheme = Theme.of(context).colorScheme;
    final Color backgroundColor;
    final Color foregroundColor;
    final Color borderColor;
    if (onTap == null) {
      backgroundColor = colorScheme.surfaceContainerHighest.withValues(
        alpha: 0.2,
      );
      foregroundColor = colorScheme.onSurface.withValues(alpha: 0.38);
      borderColor = colorScheme.outlineVariant.withValues(alpha: 0.15);
    } else if (primary) {
      backgroundColor = colorScheme.primaryContainer.withValues(alpha: 0.7);
      foregroundColor = colorScheme.onPrimaryContainer;
      borderColor = colorScheme.primary.withValues(alpha: 0.25);
    } else if (destructive) {
      backgroundColor = colorScheme.error.withValues(alpha: 0.08);
      foregroundColor = colorScheme.error;
      borderColor = colorScheme.error.withValues(alpha: 0.35);
    } else {
      backgroundColor = colorScheme.surfaceContainerHighest.withValues(
        alpha: 0.45,
      );
      foregroundColor = colorScheme.onSurface;
      borderColor = colorScheme.outlineVariant.withValues(alpha: 0.35);
    }

    Widget button = Material(
      color: backgroundColor,
      shape: StadiumBorder(side: BorderSide(color: borderColor)),
      clipBehavior: Clip.antiAlias,
      child: InkWell(
        onTap: onTap,
        customBorder: const StadiumBorder(),
        child: Padding(
          padding: EdgeInsetsDirectional.fromSTEB(
            icon != null || loading ? 8 : 10,
            5,
            10,
            5,
          ),
          child: Row(
            mainAxisSize: MainAxisSize.min,
            children: <Widget>[
              if (loading) ...<Widget>[
                const SizedBox.square(
                  dimension: 14,
                  child: Center(child: M3LoadingIndicator(size: 13)),
                ),
                const SizedBox(width: 4),
              ] else if (icon != null) ...<Widget>[
                Icon(icon, size: 14, color: foregroundColor),
                const SizedBox(width: 4),
              ],
              Flexible(
                child: Text(
                  label,
                  maxLines: 1,
                  overflow: TextOverflow.ellipsis,
                  style: Theme.of(context).textTheme.labelMedium?.copyWith(
                    color: foregroundColor,
                    fontWeight: OperitFontWeight.medium,
                  ),
                ),
              ),
            ],
          ),
        ),
      ),
    );

    if (tooltip != null) {
      button = Tooltip(message: tooltip!, child: button);
    }
    return button;
  }
}
