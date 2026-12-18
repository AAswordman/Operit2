// ignore_for_file: file_names

import 'package:flutter/services.dart';
import 'package:html/dom.dart';
import 'package:html/parser.dart' as html_parser;

/// Installs Dark Reader 4.9.135 in the rendered document to follow the browser
/// color scheme, including pages with hard-coded light colors.
Future<String> applyWorkspaceHtmlPreviewTheme(String html) async {
  final source = await rootBundle.loadString('assets/webview/darkreader.js');
  final document = html_parser.parse(html);
  document.head!.append(
    Element.tag('script')..text = '$source\nDarkReader.auto({});',
  );
  return document.outerHtml;
}
