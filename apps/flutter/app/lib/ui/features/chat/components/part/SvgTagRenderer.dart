// ignore_for_file: file_names

import 'package:flutter/material.dart';
import 'package:flutter_svg/flutter_svg.dart';
import 'package:xml/xml.dart';

import '../../../../common/interactions/MessagePressShield.dart';
import '../../../../common/markdown/MarkdownImagePreview.dart';

import 'package:operit_ui/operit_ui.dart' show showOperitDialog;

/// Renders a complete SVG message tag without interpreting its body as Markdown.
class SvgTagRenderer extends StatelessWidget {
  /// Creates a vector diagram that can be opened in the image preview.
  const SvgTagRenderer({
    super.key,
    required this.xmlContent,
    required this.isStreaming,
    required this.textColor,
  });

  final String xmlContent;
  final bool isStreaming;
  final Color textColor;

  /// Waits for well-formed XML before handing the original source to flutter_svg.
  @override
  Widget build(BuildContext context) {
    final XmlDocument document;
    try {
      document = XmlDocument.parse(xmlContent);
    } on XmlException {
      return isStreaming ? const SizedBox.shrink() : _buildError();
    }
    final title = document.rootElement.getElement('title')?.innerText ?? '';

    /// Keeps SVG attributes, namespaces, and currentColor intact in both views.
    Widget buildPicture() => SvgPicture.string(
      xmlContent,
      theme: SvgTheme(currentColor: textColor),
      semanticsLabel: title.isEmpty ? 'SVG' : title,
      fit: BoxFit.contain,
      errorBuilder: (context, error, stackTrace) => _buildError(),
    );

    return Padding(
      padding: const EdgeInsets.symmetric(vertical: 4),
      child: Center(
        child: MessagePressShieldRegion(
          child: GestureDetector(
            behavior: HitTestBehavior.opaque,
            onTap: () => showOperitDialog<void>(
              context: context,
              useSafeArea: false,
              builder: (_) =>
                  MarkdownImagePreview(alt: title, image: buildPicture()),
            ),
            child: ConstrainedBox(
              constraints: const BoxConstraints(maxHeight: 360),
              child: buildPicture(),
            ),
          ),
        ),
      ),
    );
  }

  /// Marks invalid completed SVG explicitly as an image rendering failure.
  Widget _buildError() => Icon(Icons.broken_image_outlined, color: textColor);
}
