import 'package:flutter/widgets.dart';
import 'package:flutter_test/flutter_test.dart';
import 'package:operit2/l10n/AppLocalization.dart';
import 'package:operit2/ui/features/chat/components/workspace/browser/userscripts/WorkspaceUserscriptMetadataParser.dart';

/// Covers the distinction between a generated label and an explicit script name.
void main() {
  test('only generated script titles are translated', () {
    final french = lookupAppLocalizations(const Locale('fr'));
    const unnamed = '// ==UserScript==\n// ==/UserScript==';
    const named = '// ==UserScript==\n// @name 未命名脚本\n// ==/UserScript==';
    for (final (source, displayed) in [
      (unnamed, french.workspaceUserscriptUnnamed),
      (named, '未命名脚本'),
    ]) {
      final metadata = parseWorkspaceUserscriptMetadata(source);
      expect(metadata.name, '未命名脚本');
      expect(workspaceUserscriptDisplayName(metadata, source, french), displayed);
    }
  });
}
