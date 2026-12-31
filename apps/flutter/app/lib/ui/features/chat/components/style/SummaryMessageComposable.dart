// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:flutter/services.dart';
import 'package:operit_ui/operit_ui.dart'
    show OperitFontWeight, showOperitDialog;

import 'package:operit2/l10n/AppLocalization.dart';
import '../../../../common/markdown/StreamMarkdownRenderer.dart';
import '../../../../common/markdown/StreamMarkdownRendererState.dart';
import '../part/StructuredMessagePartRenderer.dart';
import '../part/ThinkToolsXmlNodeGrouper.dart';
import '../../viewmodel/ChatViewModel.dart';
import 'MessageHeaderMetadata.dart';
import 'common/ChatTimelineMarker.dart';

/// Shows generation inline and keeps saved summaries available on demand.
class SummaryMessageComposable extends StatefulWidget {
  const SummaryMessageComposable({
    super.key,
    required this.message,
    this.onDelete,
    this.onEdit,
    this.enableDialog = true,
    this.splitMarkdownContent,
  });

  final ChatUiMessage message;
  final VoidCallback? onDelete;
  final ValueChanged<ChatUiMessage>? onEdit;
  final bool enableDialog;
  final MarkdownContentSplitter? splitMarkdownContent;

  @override
  State<SummaryMessageComposable> createState() =>
      _SummaryMessageComposableState();
}

class _SummaryMessageComposableState extends State<SummaryMessageComposable> {
  final ScrollController _scrollController = ScrollController();
  final _streamState = StreamMarkdownRendererState();
  bool _copied = false;

  @override
  void dispose() {
    _scrollController.dispose();
    super.dispose();
  }

  Future<void> _handleCopy() async {
    final text = widget.message.displayText;
    if (text.isEmpty) return;
    await Clipboard.setData(ClipboardData(text: text));
    if (!mounted) return;
    setState(() {
      _copied = true;
    });
    Future<void>.delayed(const Duration(seconds: 2), () {
      if (mounted) {
        setState(() {
          _copied = false;
        });
      }
    });
  }

  /// Formats the saved summary metrics beside its title.
  String _summaryTitle(AppLocalizations l10n) {
    final hasTiming = widget.message.waitDurationMs > 0;
    final durationSeconds = (widget.message.waitDurationMs / 1000).round();

    final hasTokens =
        widget.message.inputTokens > 0 || widget.message.outputTokens > 0;
    final inputStr = formatCompactTokenCount(widget.message.inputTokens);
    final outputStr = formatCompactTokenCount(widget.message.outputTokens);

    if (hasTiming && hasTokens) {
      return l10n.chatSummaryTimingAndTokens(
        l10n.historyDialogSummary,
        durationSeconds,
        inputStr,
        outputStr,
      );
    } else if (hasTiming) {
      return l10n.chatSummaryTiming(l10n.historyDialogSummary, durationSeconds);
    } else if (hasTokens) {
      return l10n.chatSummaryTokens(
        l10n.historyDialogSummary,
        inputStr,
        outputStr,
      );
    }
    return l10n.historyDialogSummary;
  }

  /// Reveals the summary from the divider while keeping its text at full layout width.
  @override
  Widget build(BuildContext context) {
    final theme = Theme.of(context);
    final l10n = context.l10n;
    final title = l10n.historyDialogSummary;
    final details = _summaryTitle(l10n).substring(title.length);
    return ExpandableTimelineMessage(
      key: ValueKey(widget.message.timestamp),
      name: 'summary',
      enabled: widget.enableDialog,
      live: widget.message.contentStream != null,
      title: (progress) => ClipRect(
        child: Row(
          mainAxisSize: MainAxisSize.min,
          children: [
            Flexible(child: Text(title)),
            if (details.isNotEmpty)
              Flexible(
                flex: 2,
                child: ClipRect(
                  child: Align(
                    widthFactor: 1 - progress,
                    alignment: Alignment.centerLeft,
                    child: Text(details),
                  ),
                ),
              ),
          ],
        ),
      ),
      child: Builder(
        builder: (context) => _buildExpandedContent(context, theme, l10n),
      ),
    );
  }

  /// Keeps the text first and the controls reachable below the scrollable area.
  Widget _buildExpandedContent(
    BuildContext context,
    ThemeData theme,
    AppLocalizations l10n,
  ) {
    final colors = theme.colorScheme;
    final message = widget.message;
    final muted = colors.onSurfaceVariant.withValues(alpha: 0.76);
    final text = message.displayText;
    final hasText = text.trim().isNotEmpty;
    final stats = [
      if (message.waitDurationMs > 0)
        (Icons.schedule_rounded, formatDurationSeconds(message.waitDurationMs)),
      if (message.inputTokens > 0 || message.outputTokens > 0) ...[
        (
          Icons.arrow_upward_rounded,
          formatCompactTokenCount(message.inputTokens),
        ),
        (
          Icons.arrow_downward_rounded,
          formatCompactTokenCount(message.outputTokens),
        ),
      ],
    ];

    return Column(
      mainAxisSize: MainAxisSize.min,
      crossAxisAlignment: CrossAxisAlignment.stretch,
      children: [
        if (hasText || message.contentStream != null)
          Flexible(
            child: _buildSummaryBody(
              text,
              theme,
              theme.textTheme.bodyMedium ?? const TextStyle(),
              colors,
            ),
          ),
        if (message.contentStream == null)
          Padding(
            padding: const EdgeInsetsDirectional.only(start: 8, bottom: 4),
            child: Row(
              children: [
                Expanded(
                  child: Tooltip(
                    message: _summaryTitle(l10n),
                    child: Wrap(
                      spacing: 10,
                      children: [
                        for (final (icon, value) in stats)
                          Row(
                            mainAxisSize: MainAxisSize.min,
                            children: [
                              Icon(icon, size: 13, color: muted),
                              const SizedBox(width: 3),
                              Flexible(
                                child: Text(
                                  value,
                                  style: theme.textTheme.labelSmall?.copyWith(
                                    color: muted,
                                  ),
                                ),
                              ),
                            ],
                          ),
                      ],
                    ),
                  ),
                ),
                if (hasText)
                  TimelineActionButton(
                    icon: _copied
                        ? Icons.check_rounded
                        : Icons.content_copy_rounded,
                    iconColor: _copied ? colors.primary : muted,
                    tooltip: _copied
                        ? l10n.peerQrCopied
                        : MaterialLocalizations.of(context).copyButtonLabel,
                    onPressed: _handleCopy,
                  ),
                if (widget.onEdit != null)
                  TimelineActionButton(
                    icon: Icons.edit_outlined,
                    iconColor: muted,
                    tooltip: l10n.edit,
                    onPressed: () => widget.onEdit!(message),
                  ),
                if (widget.onDelete != null)
                  TimelineActionButton(
                    icon: Icons.delete_outline,
                    iconColor: muted,
                    tooltip: l10n.delete,
                    onPressed: () => _showDeleteConfirmation(context, l10n),
                  ),
              ],
            ),
          ),
      ],
    );
  }

  /// Scrolls only when the summary exceeds the available height.
  Widget _buildSummaryBody(
    String text,
    ThemeData theme,
    TextStyle baseTextStyle,
    ColorScheme colorScheme,
  ) {
    return NotificationListener<ScrollMetricsNotification>(
      onNotification: (notification) {
        if (notification.depth == 0 &&
            widget.message.contentStream != null &&
            _scrollController.hasClients) {
          final position = _scrollController.position;
          if (position.extentAfter > 0) {
            position.jumpTo(position.maxScrollExtent);
          }
        }
        return false;
      },
      child: Scrollbar(
        controller: _scrollController,
        thumbVisibility: true,
        child: SingleChildScrollView(
          controller: _scrollController,
          padding: const EdgeInsets.symmetric(horizontal: 8, vertical: 5),
          child: widget.message.contentStream != null
              ? StreamingStructuredMessageRenderer(
                  parts: widget.message.parts,
                  contentStream: widget.message.contentStream,
                  textColor: colorScheme.onSurface.withValues(alpha: 0.9),
                  backgroundColor: Colors.transparent,
                  showThinkingProcess: false,
                  nodeGrouper: ThinkToolsXmlNodeGrouper(
                    showThinkingProcess: false,
                  ),
                  streamState: _streamState,
                  rendererId: 'summary-${widget.message.timestamp}',
                  markdownTypography: baseTextStyle.copyWith(
                    fontSize: 13.5,
                    height: 1.6,
                  ),
                  splitMarkdownContent: widget.splitMarkdownContent,
                )
              : widget.splitMarkdownContent != null
              ? Theme(
                  data: theme.copyWith(
                    textTheme: theme.textTheme.copyWith(
                      headlineMedium: baseTextStyle.copyWith(
                        fontSize: 14,
                        fontWeight: OperitFontWeight.bold,
                      ),
                      headlineSmall: baseTextStyle.copyWith(
                        fontSize: 13.5,
                        fontWeight: OperitFontWeight.bold,
                      ),
                      titleLarge: baseTextStyle.copyWith(
                        fontSize: 13,
                        fontWeight: OperitFontWeight.bold,
                      ),
                      titleMedium: baseTextStyle.copyWith(
                        fontSize: 12.5,
                        fontWeight: OperitFontWeight.bold,
                      ),
                      titleSmall: baseTextStyle.copyWith(
                        fontSize: 12,
                        fontWeight: OperitFontWeight.bold,
                      ),
                      bodyMedium: baseTextStyle.copyWith(
                        fontSize: 13.5,
                        height: 1.6,
                      ),
                      bodySmall: (theme.textTheme.bodySmall ?? baseTextStyle)
                          .copyWith(fontSize: 11.5, height: 1.4),
                    ),
                  ),
                  child: StreamMarkdownRenderer(
                    content: text,
                    isStreaming: false,
                    textColor: colorScheme.onSurface.withValues(alpha: 0.9),
                    backgroundColor: Colors.transparent,
                    selectionRoot: false,
                    splitMarkdownContent: widget.splitMarkdownContent!,
                  ),
                )
              : SelectableText(
                  text,
                  style: theme.textTheme.bodyMedium?.copyWith(
                    color: colorScheme.onSurface.withValues(alpha: 0.9),
                    height: 1.6,
                    fontSize: 13.5,
                  ),
                ),
        ),
      ),
    );
  }

  /// Confirms removal of this summary before notifying the transcript.
  void _showDeleteConfirmation(BuildContext context, AppLocalizations l10n) {
    showOperitDialog<void>(
      context: context,
      builder: (dialogContext) => AlertDialog(
        title: Text(l10n.confirmDeleteSummary),
        content: Text(l10n.confirmDeleteSummaryMessage),
        actions: <Widget>[
          TextButton(
            onPressed: () => Navigator.of(dialogContext).pop(),
            child: Text(l10n.cancel),
          ),
          FilledButton(
            onPressed: () {
              Navigator.of(dialogContext).pop();
              widget.onDelete?.call();
            },
            style: FilledButton.styleFrom(
              backgroundColor: Theme.of(context).colorScheme.error,
            ),
            child: Text(l10n.delete),
          ),
        ],
      ),
    );
  }
}
